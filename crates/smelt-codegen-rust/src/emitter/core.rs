//! The function emitter itself: how one is built for a function, closure or
//! generated item, and the MIR, local and symbol lookups every shard shares.

use super::*;
use crate::emitter::local_binding::{CellUpgrade, LocalBinding, SharedCell};
use crate::emitter::local_declaration::predeclared_locals_for_function;
use crate::emitter::{
    claimed_answer, code_unit_locals, keyed_record, typeof_str_locals, vec_list_locals,
};
use crate::rust::RustExpr;
use crate::rust::RustType;
use std::borrow::Cow;

impl<'mir> FunctionEmitter<'mir> {
    /// Creates a new function emitter for the given MIR and function.
    pub(crate) fn new(
        mir: &'mir Mir,
        context: &'mir EmitContext,
        function: &'mir MirFunction,
    ) -> Result<Self, EmitError> {
        let none_ty = context.none_ty;
        let unknown_ty = mir
            .types
            .all()
            .iter()
            .enumerate()
            .find_map(|(id, ty)| {
                (*ty == Type::Unknown)
                    .then(|| compact_index(id, "type index does not fit u32").map(TypeId))
            })
            .transpose()?
            .unwrap_or(none_ty);
        let bindings = Self::local_bindings(mir, context, function)?;
        let declared_locals = function.params.iter().copied().collect();
        let folded_throw_payloads = throw::folded_throw_payload_locals(mir, function);
        let predeclared_locals = predeclared_locals_for_function(mir, function)
            .difference(&folded_throw_payloads)
            .copied()
            .collect();
        let mut emitter = Self {
            bindings,
            mutable_locals: assigned_locals(mir, context, function),
            declared_locals: RefCell::new(declared_locals),
            predeclared_locals,
            static_typeof_str_locals: typeof_str_locals::static_typeof_str_locals(mir, function),
            code_unit_locals: code_unit_locals::code_unit_locals(mir, function),
            piece: RefCell::new(None),
            vec_list_locals: context
                .frame_owned_lists(mir, function.id)
                .map_or_default(|owned| {
                    let has_strays = context.demand().has(Need::PyWide);
                    let mut plain =
                        vec_list_locals::vec_list_locals(mir, function, owned, has_strays);
                    // Columns are only stored in their own container.
                    let holds_columns = |local: &LocalId| {
                        let at = usize::try_from(local.0).unwrap_or(usize::MAX);
                        let ty = function
                            .locals
                            .get(at)
                            .and_then(|decl| mir.types.get(decl.ty));
                        matches!(ty, Some(Type::List(item))
                            if context.columns.stored_record(mir, *item).is_some())
                    };
                    plain.retain(|local| !holds_columns(local));
                    plain
                }),
            keyed_locals: keyed_record::keyed_locals(mir, context, function),
            folded_throw_payloads,
            ..Self::bare(mir, context, function, none_ty, unknown_ty)
        };
        emitter.by_reference_param_locals = function
            .params
            .iter()
            .copied()
            .filter(|param| emitter.lends_parameter(function, *param))
            .collect();
        emitter.predeclare_viewed_lists();
        let parts = emitter.part_references();
        emitter.by_reference_param_locals.extend(parts);
        emitter.stage_last_uses_of_views();
        Ok(emitter)
    }

    /// The one place every [`FunctionEmitter`] field is initialized.
    ///
    /// Answers an emitter with no per-function analysis (no local names, no
    /// declared or mutable locals) in the [`emit_role::EmitRole::Own`] role.
    /// [`FunctionEmitter::new`] fills the analysis in on top of it; the
    /// synthetic type-rendering emitters ([`Self::type_renderer`]) use it as is.
    /// `unknown_ty` types the synthetic local answered for a missing local.
    fn bare(
        mir: &'mir Mir,
        context: &'mir EmitContext,
        function: &'mir MirFunction,
        none_ty: TypeId,
        unknown_ty: TypeId,
    ) -> Self {
        Self {
            mir,
            context,
            function,
            bindings: HashMap::new(),
            binding_uses: local_binding::SharedBindingUses::default(),
            mutable_locals: HashSet::new(),
            declared_locals: RefCell::new(HashSet::new()),
            predeclared_locals: HashSet::new(),
            deferred_capture_cells: RefCell::new(HashSet::new()),
            receiver_snapshot_slots: std::cell::OnceCell::new(),
            static_typeof_str_locals: HashSet::new(),
            code_unit_locals: HashMap::new(),
            vec_list_locals: HashSet::new(),
            piece: RefCell::new(None),
            keyed_locals: HashMap::new(),
            list_body: (function.id != FuncId::SYNTHETIC)
                .then_some(smelt_mir::BodyKey::Function(function.id)),
            closure: None,
            statement: std::cell::Cell::default(),
            element_views: ::std::cell::OnceCell::new(),
            given_back: ::std::cell::OnceCell::new(),
            compared_lists: ::std::cell::OnceCell::new(),
            claimed_answers: claimed_answer::ClaimedAnswers::default(),
            copies_elements: std::cell::Cell::new(false),
            named_fields: ::std::cell::OnceCell::new(),
            union_projections: ::std::cell::OnceCell::new(),
            enumeration: ::std::cell::OnceCell::new(),
            folded_throw_payloads: HashSet::new(),
            borrowed_callback_locals: HashSet::new(),
            by_reference_param_locals: HashSet::new(),
            in_closure: false,
            last_closure_return: RefCell::new(None),
            settles_returns: function.is_async
                && !function.is_generator
                && !matches!(function.origin, HirOrigin::ClassConstructor { .. })
                && !matches!(mir.types.get(function.return_ty), Some(Type::Future(_))),
            caches: render_state::AnalysisCaches::default(),
            conversions: render_state::ConversionGuards::default(),
            none_ty,
            unknown_local: LocalDecl {
                ty: unknown_ty,
                kind: LocalKind::Temp,
                span: Span {
                    file: FileId(0),
                    start: 0,
                    end: 0,
                },
                init: smelt_mir::LocalInit::Definite,
            },
            role: emit_role::EmitRole::Own {
                generics: emit_role::OwnGenerics::Declared,
            },
            method_name: None,
            declared_slot_abi: std::cell::Cell::new(false),
            recovers_type_params: std::cell::Cell::new(false),
            hoisted_module_item: std::cell::Cell::new(false),
            inherited_bound_suspended: std::cell::Cell::new(false),
            flow: flow_state::ControlFlowState::default(),
        }
    }

    /// A synthetic emitter used only to render types (and default values) at
    /// crate level, outside any real function.
    ///
    /// Its `function` is `mir.functions.first()` and both its `none_ty` and its
    /// missing-local type are `ty`, exactly as the three hand-written literals
    /// this replaced spelled them; see the TODO(plan-197) note in
    /// [`Self::type_text_for_with_context`] for why the foreign function is
    /// kept.
    pub(crate) fn type_renderer(
        mir: &'mir Mir,
        context: &'mir EmitContext,
        ty: TypeId,
    ) -> Result<Self, EmitError> {
        let function = mir
            .functions
            .first()
            .ok_or_else(|| EmitError::new("MIR has no functions"))?;
        Ok(Self::bare(mir, context, function, ty, ty))
    }

    /// An emitter for a closure body rendered inline inside this emitter.
    ///
    /// `function` is the closure's synthetic [`MirFunction`] and `captures`
    /// pairs each enclosing local with the closure local receiving it. The child
    /// inherits, as one [`emit_role::ClosureScope`]: the type parameters in
    /// scope here (already gated by this emitter's erasure decision and
    /// hoisting state), the inherited-copy
    /// substitution meant for closures, and the base-initializer receiver
    /// mapped through `captures`. Nothing else of this emitter's role carries
    /// over: the closure's own function declares no type parameters, so an own
    /// generic decision or a hoisting flag could only gate an empty set.
    pub(crate) fn child_for_closure<'c>(
        &'c self,
        function: &'c MirFunction,
        closure: &MirClosure,
    ) -> Result<FunctionEmitter<'c>, EmitError>
    where
        'mir: 'c,
    {
        let captures = &closure.captures;
        let base_initializer =
            self.role
                .base_initializer()
                .map(|parent| emit_role::BaseInitializerReceiver {
                    owner: parent.owner,
                    receivers: captures
                        .iter()
                        .filter(|capture| parent.receivers.contains(&capture.source_local))
                        .filter_map(|capture| capture.target_local)
                        .collect(),
                });
        let scope = emit_role::ClosureScope {
            enclosing_type_params: self.current_function_type_params(),
            absence_params: self.absence_params(),
            absent_params: self.absent_params(),
            stated_bounds: self.stated_bounds(),
            inherited_type_args: self.role.closure_inherited_type_args().clone(),
            base_initializer,
            copied_receiver: self.captured_copied_receiver(captures),
        };
        let mut child = FunctionEmitter::new(self.mir, self.context, function)?;
        child.role = emit_role::EmitRole::Closure(scope);
        child.closure = Some(closure.id);
        child.binding_uses = std::rc::Rc::clone(&self.binding_uses);
        Ok(child)
    }

    /// An emitter for a generated module-level item that declares exactly
    /// `type_params` (a generic union enum `SmeltUnionN<T, ..>` and its impl
    /// blocks), rendering in that item's scope rather than `function`'s.
    ///
    /// `function` only supplies the emitter's MIR context; none of its own
    /// generics, locals or erasure decisions apply to the item. Every render
    /// inside the item (member types, `IntoSmeltUnknown` and
    /// `from_smelt_unknown` bodies) spells exactly `type_params`, which the
    /// item's `impl<..>` header declares, and erases any other parameter.
    /// The scope is carried by the [`emit_role::EmitRole::Closure`] role,
    /// whose `enclosing_type_params` is precisely "the parameters the
    /// enclosing Rust output declares".
    pub(crate) fn for_generated_item(
        mir: &'mir Mir,
        context: &'mir EmitContext,
        function: &'mir MirFunction,
        type_params: HashSet<Symbol>,
    ) -> Result<Self, EmitError> {
        let mut emitter = Self::new(mir, context, function)?;
        emitter.role = emit_role::EmitRole::Closure(emit_role::ClosureScope {
            enclosing_type_params: type_params,
            absence_params: HashSet::new(),
            absent_params: HashSet::new(),
            stated_bounds: HashMap::new(),
            inherited_type_args: HashMap::new(),
            base_initializer: None,
            copied_receiver: None,
        });
        Ok(emitter)
    }

    /// An emitter for an `impl` of the class or interface `record`, which
    /// declares the record's type parameters and the policy each carries
    /// ([`super::absence_policy`]).
    pub(crate) fn for_record_item(
        mir: &'mir Mir,
        context: &'mir EmitContext,
        function: &'mir MirFunction,
        record: Symbol,
    ) -> Result<Self, EmitError> {
        let type_params = crate::structural_views::record_type_params(mir, record)
            .into_iter()
            .collect::<HashSet<_>>();
        let mut emitter = Self::for_generated_item(mir, context, function, type_params.clone())?;
        if let emit_role::EmitRole::Closure(scope) = &mut emitter.role {
            let absences = &context.absences;
            scope.absence_params = absences.carried_by_record(record).iter().copied().collect();
            scope.absent_params = type_params
                .into_iter()
                .filter(|name| absences.absent_in_a_record(*name))
                .collect();
        }
        Ok(emitter)
    }

    /// An emitter for an absence policy over `type_params`, each of which
    /// carries one of its own ([`super::absence_policy`]).
    pub(crate) fn for_policy(
        mir: &'mir Mir,
        context: &'mir EmitContext,
        function: &'mir MirFunction,
        type_params: HashSet<Symbol>,
    ) -> Result<Self, EmitError> {
        let mut emitter = Self::for_generated_item(mir, context, function, type_params.clone())?;
        if let emit_role::EmitRole::Closure(scope) = &mut emitter.role {
            scope.absence_params = type_params;
        }
        Ok(emitter)
    }

    /// Builds a stable Rust binding for every MIR local in a function.
    ///
    /// Every name is claimed from one body scope (see
    /// [`crate::names::RustNames::body_scope`]): a source spelling is escaped
    /// away from the emitter's `smelt_*` template temporaries and runtime
    /// helpers, and no local takes the name of a crate function or type the
    /// body could refer to, so a parameter `fooBar` cannot shadow the function
    /// `foo_bar` it calls. The emitter's own names (`_smelt_tmp_N`, `arg_N`,
    /// the receiver) are minted into the same scope, so they never clash
    /// with a source local either.
    fn local_bindings(
        mir: &'mir Mir,
        context: &'mir EmitContext,
        function: &'mir MirFunction,
    ) -> Result<HashMap<LocalId, LocalBinding>, EmitError> {
        let mut bindings = HashMap::new();
        let mut scope = context.names().body_scope();
        let mut next_arg = 0usize;

        for (idx, local) in function.locals.iter().enumerate() {
            let local_id = LocalId(compact_index(idx, "local index does not fit u32")?);
            let name = match local.kind {
                LocalKind::Param { symbol } => {
                    if matches!(function.origin, HirOrigin::ClassMethod { .. })
                        && function.params.first() == Some(&local_id)
                    {
                        // An async method is emitted as a synchronous
                        // `fn(&self) -> SmeltFuture<T>` whose body runs inside a
                        // moved `async` block (see `emit_method`). The moved block
                        // cannot borrow `&self`, so the receiver is cloned once
                        // into an owned `self_owned` handle and every body
                        // reference renders through that name instead of `self`.
                        let binding = if function.is_async || function.is_generator {
                            LocalBinding::SelfOwned
                        } else {
                            LocalBinding::Receiver
                        };
                        scope.hold(&binding.text());
                        bindings.insert(local_id, binding);
                        continue;
                    } else if let Some(name) = symbol
                        .and_then(|param_symbol| crate::names::Spelling::of(mir, param_symbol))
                        .filter(|name| !name.text().is_empty())
                    {
                        scope.claim(name)
                    } else if matches!(
                        function.origin,
                        HirOrigin::ClassConstructor { .. } | HirOrigin::ClassMethod { .. }
                    ) {
                        scope.claim_minted(&format!("arg_{}", local_id.0))
                    } else {
                        let name = scope.claim_minted(&format!("arg_{next_arg}"));
                        next_arg = next_arg
                            .checked_add(1)
                            .ok_or_else(|| EmitError::new("argument index overflowed usize"))?;
                        name
                    }
                }
                LocalKind::Temp => scope.claim_minted(&format!("_smelt_tmp_{}", local_id.0)),
                LocalKind::UserBinding(symbol) => {
                    let name = crate::names::Spelling::of(mir, symbol)
                        .ok_or_else(|| EmitError::new("local has unknown symbol"))?;
                    scope.claim(name)
                }
            };
            bindings.insert(local_id, LocalBinding::Plain(name.as_str().to_owned()));
        }

        Ok(bindings)
    }

    /// Renders a read of a local through shared closure storage.
    ///
    /// Shared captures live in `Rc<RefCell<T>>`, so a read expands to
    /// `(*smelt_capture_x.borrow())`. The returned `Ref` guard is a temporary
    /// that Rust keeps alive to the end of the FULL enclosing statement, so if
    /// this text were interpolated into a statement that also invokes a closure
    /// re-borrowing the same cell, the nested `borrow_mut` would panic with
    /// "already borrowed" — a RefCell double-borrow crash single-threaded JS
    /// never produces.
    ///
    /// The optimizer's `CapturedOperands` pass prevents it: a statement that
    /// runs a closure reads no captured variable a closure writes. It binds such
    /// an operand to a temporary first, so the guard drops before the call
    /// starts. A value a call returns has its own temporary already. Callers
    /// must preserve this: do not add a read of a shared capture to a statement
    /// that evaluates a call. See the regression test
    /// `shared_capture_borrow_never_spans_a_sibling_closure_call`.
    pub(super) fn local_value(&self, local: LocalId) -> Result<RustExpr, EmitError> {
        if let Some(field) = self.named_field_expr(local)? {
            return Ok(field);
        }
        if self.local_is_maybe_unbound(local)? {
            return self.binding_value(local, false);
        }
        if let Some(row) = self.row_value(local)? {
            return Ok(row);
        }
        // An element view binding reads as the slot it views
        // (`emitter::element_ref`).
        if self.is_looked_up(local) {
            return self.local_expr(local);
        }
        if self.is_element_view(local) {
            return Ok(RustExpr::viewed(self.local_expr(local)?.tight()));
        }
        match self.local_shared_cell(local)? {
            Some(cell) => Ok(cell.read_expr()),
            None => self.local_expr(local),
        }
    }

    /// The shared cell a local is read and written through, when it has one.
    ///
    /// A capture of an enclosing shared cell carries the cell in its binding; a
    /// local of this frame that lives in shared storage reaches its own cell once
    /// that cell is declared.
    pub(super) fn local_shared_cell(
        &self,
        local: LocalId,
    ) -> Result<Option<SharedCell>, EmitError> {
        if let Some(cell) = self.local_binding(local)?.shared_cell() {
            return Ok(Some(cell.clone()));
        }
        if self.local_uses_shared_capture_storage(local) && self.is_local_declared(local) {
            return Ok(Some(SharedCell::named(
                &self.local_name(local)?,
                CellUpgrade::Strong,
            )));
        }
        Ok(None)
    }

    /// Renders a mutable receiver or assignment through shared closure storage.
    ///
    /// Shared captures live in `Rc<RefCell<T>>`, so a write/receiver expands to
    /// `(*smelt_capture_x.borrow_mut())`. The returned `RefMut` guard lives to
    /// the end of the FULL enclosing statement; if that statement also invoked
    /// a closure re-borrowing the same cell, the nested borrow would panic with
    /// "already borrowed". The pass named on [`Self::local_value`] prevents this
    /// for operands, and every call is a separate temporary's statement, so an assignment target's `borrow_mut` guard only ever
    /// coexists with already-evaluated value operands (e.g.
    /// `(*smelt_capture_count.borrow_mut()) = _smelt_tmp_N;`), never with a live
    /// call. Callers must not construct a single statement that both takes this
    /// mutable borrow and evaluates a call.
    pub(super) fn local_mut_value(&self, local: LocalId) -> Result<RustExpr, EmitError> {
        if let Some(field) = self.named_field_expr(local)? {
            return Ok(field);
        }
        if self.local_is_maybe_unbound(local)? {
            return self.binding_value(local, true);
        }
        match self.local_shared_cell(local)? {
            Some(cell) => {
                self.binding_uses.record_mut_borrow(&cell);
                Ok(cell.write_expr())
            }
            None => self.local_expr(local),
        }
    }

    /// Resolve a MIR function by stable function id.
    pub(super) fn function_by_id(&self, function_id: FuncId) -> Option<&MirFunction> {
        id_index(function_id.0, "function index does not fit usize")
            .ok()
            .and_then(|index| self.mir.functions.get(index))
    }

    /// The Rust type text of a local's shared capture cell contents.
    ///
    /// Every capture-cell declaration spells the local's type; for the receiver
    /// of a base initializer copy that is `Self` (see
    /// [`Self::is_base_initializer_receiver`]).
    pub(super) fn capture_cell_type(
        &self,
        local: LocalId,
        ty: TypeId,
    ) -> Result<RustType, EmitError> {
        if self.is_base_initializer_receiver(local) {
            return Ok(RustType::raw("Self"));
        }
        self.rendered_type(ty)
    }

    /// Gets the entry block of the function.
    pub(super) fn entry_block(&self) -> Result<&BasicBlock, EmitError> {
        self.block(self.function.entry)
    }

    /// Gets a basic block by ID.
    pub(super) fn block(&self, block: smelt_mir::BlockId) -> Result<&BasicBlock, EmitError> {
        self.function
            .blocks
            .get(id_index(block.0, "block index does not fit usize")?)
            .ok_or_else(|| EmitError::new("terminator references an unknown block"))
    }

    /// Gets the declaration of a local by ID.
    pub(super) fn local_decl(&self, local: LocalId) -> Result<&LocalDecl, EmitError> {
        Ok(self
            .function
            .locals
            .get(id_index(local.0, "local index does not fit usize")?)
            .unwrap_or(&self.unknown_local))
    }

    /// Marks a MIR local as introduced in the current generated Rust function.
    pub(super) fn mark_local_declared(&self, local: LocalId) {
        self.declared_locals.borrow_mut().insert(local);
    }

    /// Returns whether a MIR local has already been introduced in Rust output.
    pub(super) fn is_local_declared(&self, local: LocalId) -> bool {
        self.declared_locals.borrow().contains(&local)
    }

    /// Open a nested Rust local-declaration scope.
    ///
    /// Generated Rust has lexical scopes for branches, loops, and closures, so
    /// a local declared inside one must not count as declared in a later
    /// sibling or outer scope. The returned guard remembers the declared set as
    /// it is now: [`DeclaredLocalsScope::reset`] restores it between sibling
    /// branches, [`DeclaredLocalsScope::close`] at the scope's end, and dropping
    /// the guard restores it too, so an early `?` (whose error a caller may
    /// catch and fall back from) cannot leak the branch's declarations.
    pub(super) fn declared_scope(&self) -> DeclaredLocalsScope<'_> {
        DeclaredLocalsScope {
            declared: &self.declared_locals,
            snapshot: Some(self.declared_locals.borrow().clone()),
        }
    }

    /// Gets the declaration of a local owned by another MIR function.
    ///
    /// MIR local IDs are scoped to their function. Call emission uses this when
    /// adapting arguments to a callee's parameter types, because looking those
    /// IDs up in the caller's local table can silently pick an unrelated local.
    pub(super) fn function_local_decl<'a>(
        &self,
        function: &'a MirFunction,
        local: LocalId,
    ) -> Result<&'a LocalDecl, EmitError> {
        function
            .locals
            .get(id_index(local.0, "local index does not fit usize")?)
            .ok_or_else(|| EmitError::new("callee local reference out of bounds"))
    }

    /// How a local is bound in the generated Rust scope.
    pub(super) fn local_binding(&self, local: LocalId) -> Result<&LocalBinding, EmitError> {
        self.bindings
            .get(&local)
            .ok_or_else(|| EmitError::new(format!("local {} has no Rust binding", local.0)))
    }

    /// The Rust text of a local's binding, for output that names it.
    ///
    /// Rendering is what counts as a use (see [`BindingUses`]); a question about
    /// the binding asks [`Self::local_binding`] instead.
    ///
    /// [`BindingUses`]: local_binding::BindingUses
    pub(super) fn local_expr(&self, local: LocalId) -> Result<RustExpr, EmitError> {
        let binding = self.local_binding(local)?;
        self.binding_uses.record(binding);
        let expr = binding.expr();
        Ok(if self.binds_borrowed_callback(local)? {
            expr.borrowed_callback()
        } else if self.local_is_vec_list(local) {
            expr.plain_vec()
        } else if self.by_reference_param_locals.contains(&local) {
            RustExpr::reference(expr.into_string())
        } else if expr.is_receiver() {
            RustExpr::receiver(self.receiver_lending())
        } else if matches!(binding, LocalBinding::Plain(_))
            && self.parameter_needs_mutable_reference(local)
        {
            // A closure takes a parameter it writes into as a handle of its own.
            RustExpr::unique_reference(expr.into_string())
        } else {
            expr
        })
    }

    /// The Rust name a local is bound to, recording the use.
    pub(super) fn local_name(&self, local: LocalId) -> Result<Cow<'_, str>, EmitError> {
        let binding = self.local_binding(local)?;
        self.binding_uses.record(binding);
        Ok(binding.text())
    }

    /// How the source language of the body being emitted spells an absent value.
    ///
    /// Decided during MIR lowering from the body's own file (`MirFunction::
    /// absent`), because a crate can mix TypeScript and Python modules and the
    /// two disagree: stringifying an `Optional` that holds nothing is
    /// `undefined` in JavaScript and `None` in Python. Every site that renders
    /// an absent or null value as text asks here rather than hard-coding a
    /// word.
    pub(super) fn absent_spelling(&self) -> AbsentSpelling {
        self.function.absent()
    }

    /// Whether `ty` is a bare absent type: exactly `undefined` (or `void`),
    /// exactly `null`, or Python's `None`.
    pub(super) fn is_bare_absent(&self, ty: TypeId) -> bool {
        self.mir.types.get(ty).is_some_and(Type::is_bare_absent)
    }

    /// Which absent value the `None` of the optional type `ty` is: the tag of
    /// its outer layer, or the one value of a bare `null`/`undefined` type;
    /// `undefined` for any other type.
    pub(super) fn optional_absence(&self, ty: TypeId) -> smelt_hir::Absence {
        match self.mir.types.get(ty) {
            Some(Type::Optional(_, absence) | Type::None(absence)) => *absence,
            _ => smelt_hir::Absence::Undefined,
        }
    }

    /// The word the source prints for the `None` of the optional type `ty`:
    /// `null` for a TypeScript `T | null`, the language's absent word
    /// otherwise.
    pub(super) fn absent_text_of(&self, ty: TypeId) -> &'static str {
        self.absent_spelling().text_for(self.optional_absence(ty))
    }

    /// Gets the Rust-facing rendering of a symbol.
    ///
    /// A source name that is not a valid Rust spelling is case-folded when it is
    /// interned (`camelCase` -> `camel_case`), so this is the *generated* name,
    /// not the one the source wrote. Use [`Self::symbol_source_name`] whenever
    /// the answer is compared against a JavaScript key.
    pub(super) fn symbol_name(&self, symbol: Symbol) -> Result<&str, EmitError> {
        self.mir
            .symbols
            .get(symbol)
            .ok_or_else(|| EmitError::new("MIR references an unknown symbol"))
    }

    /// Gets the original source spelling of a symbol when runtime object keys
    /// need JavaScript names rather than Rust-safe normalized identifiers.
    pub(super) fn symbol_source_name(&self, symbol: Symbol) -> Result<&str, EmitError> {
        self.mir
            .names
            .get(symbol)
            .or_else(|| self.mir.symbols.get(symbol))
            .ok_or_else(|| EmitError::new("MIR references an unknown symbol"))
    }
}

/// Return every block control can pass to from `block`: its terminator's
/// successors, plus the handler and cleanup blocks of each `yield` inside a
/// `try`, which run when the consumer throws into or returns from the
/// generator and which the emitter inlines at the `yield` itself.
pub(super) fn flow_successors(block: &BasicBlock) -> Vec<smelt_mir::BlockId> {
    let mut successors = block
        .terminator
        .as_ref()
        .map_or_default(Terminator::successors);
    for statement in &block.statements {
        if let Some(Rvalue::GeneratorYield {
            unwind, cleanup, ..
        }) = statement.value()
        {
            successors.extend(unwind.iter().map(|handler| handler.catch_block));
            successors.extend(cleanup.iter().map(|finally| finally.block));
        }
    }
    successors
}

/// A nested Rust local-declaration scope opened by
/// [`FunctionEmitter::declared_scope`].
///
/// Every success path ends it explicitly: [`Self::close`] restores the set it
/// captured, [`Self::keep`] leaves the current declarations in place (the
/// region continued in the same Rust scope, e.g. a `match` whose continuation
/// is emitted after it with no join). Dropping it without either — an early
/// `?` — restores the captured set, so an error a caller catches and falls
/// back from cannot leak the abandoned region's declarations.
pub(super) struct DeclaredLocalsScope<'e> {
    /// The emitter's declared-locals set.
    declared: &'e RefCell<HashSet<LocalId>>,
    /// The set as it was when the scope opened; `None` once kept.
    snapshot: Option<HashSet<LocalId>>,
}

impl DeclaredLocalsScope<'_> {
    /// Restore the captured set and keep the scope open (between siblings).
    pub(super) fn reset(&self) {
        if let Some(snapshot) = &self.snapshot {
            self.declared.borrow_mut().clone_from(snapshot);
        }
    }

    /// Restore the captured set and end the scope.
    pub(super) fn close(mut self) {
        if let Some(snapshot) = self.snapshot.take() {
            *self.declared.borrow_mut() = snapshot;
        }
    }

    /// End the scope keeping the declarations made inside it.
    pub(super) fn keep(mut self) {
        self.snapshot = None;
    }
}

impl Drop for DeclaredLocalsScope<'_> {
    /// Restore the captured set when the scope was abandoned by an early exit.
    fn drop(&mut self) {
        if let Some(snapshot) = self.snapshot.take() {
            *self.declared.borrow_mut() = snapshot;
        }
    }
}
