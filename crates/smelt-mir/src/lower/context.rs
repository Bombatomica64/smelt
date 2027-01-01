//! The [`LoweringCtx`] state machine and its construction.
//!
//! A [`LoweringCtx`] carries every piece of mutable state needed to lower one
//! HIR body (a function, method, constructor, module top level, or closure)
//! into a single [`MirFunction`]. It owns the in-progress function, the HIR/MIR
//! local and expression maps, the block cursor, and the control-scope stack
//! (whose push/pop discipline and cursor API live in [`super::scope`]).
//! Expression, statement, place, and closure lowering are implemented as
//! methods on this type in sibling modules; this module owns only the shared
//! state, its two constructors, and the small accessor helpers that every other
//! module builds on (`block`, `hir_expr`, `error`, and friends).

use super::volatile_locals::VolatileLocals;
use std::collections::{HashMap, HashSet};

use smelt_hir::{
    Body, BodyId, ExprId, LocalId as HirLocalId, Span, Stmt as HirStmt, Symbol, TypeId,
};

use crate::{
    BasicBlock, BlockId, FuncId, HirOrigin, LocalDecl, LocalId, LocalKind, MirClosure, MirFunction,
    NegativeIndex, Operand,
};

use super::scope::{ControlScope, HandlerMarks};
use super::{LowerError, function_item_for_body, u32_from_usize, usize_from_u32};

/// Context for lowering a function body from HIR to MIR.
pub(super) struct LoweringCtx<'hir> {
    /// Reference to the HIR crate.
    pub(super) krate: &'hir smelt_hir::Crate,
    /// Mapping of HIR item IDs to MIR function IDs.
    pub(super) item_functions: &'hir HashMap<smelt_hir::ItemId, FuncId>,
    /// Locals that can change while one expression is evaluated.
    pub(super) volatile_locals: &'hir VolatileLocals,
    /// Mapping of mutable-global HIR item IDs to their `Mir::globals` index.
    pub(super) global_ids: &'hir HashMap<smelt_hir::ItemId, u32>,
    /// Source language of every file in the crate, keyed by span `FileId`.
    ///
    /// Read through [`LoweringCtx::negative_index_policy`] so a lowered place
    /// records the indexing rule of the language the expression was written in.
    pub(super) languages: &'hir HashMap<smelt_hir::FileId, smelt_hir::Language>,
    /// Host classes the crate reassigns (`globalThis.File = ...`): an
    /// `instanceof` against one reads a binding that may not be callable, so
    /// [`LoweringCtx::finish_op`] marks it `rebound` (fallible).
    pub(super) rebound_host_classes: &'hir HashSet<Symbol>,
    /// See [`crate::Mir::objects_convert_themselves`].
    pub(super) objects_convert_themselves: bool,
    /// See [`super::unread_descriptions`].
    pub(super) descriptions_are_read: bool,
    /// See [`super::element_absences`].
    pub(super) element_absences: &'hir HashMap<TypeId, TypeId>,
    /// The HIR body being lowered.
    pub(super) body: &'hir Body,
    /// The MIR function being constructed.
    pub(super) function: MirFunction,
    /// MIR closures constructed while lowering this function.
    pub(super) closures: Vec<MirClosure>,
    /// Global closure id offset for closures constructed by this context.
    pub(super) closure_base: usize,
    /// The current block being generated.
    pub(super) current_block: BlockId,
    /// Mapping of HIR local IDs to MIR local IDs.
    pub(super) locals: HashMap<HirLocalId, LocalId>,
    /// Mapping of HIR expression IDs to lowered operands.
    ///
    /// A cached operand is only valid where the block that computed it
    /// dominates the reuse. That holds when each expression id has one parent;
    /// should a frontend share an id between two branches, the second branch
    /// would read a temporary assigned only on the first. That state is not
    /// prevented here but is caught: definite assignment checks every
    /// temporary read, after lowering in debug and test builds and on the
    /// optimized MIR in every build.
    pub(super) exprs: HashMap<ExprId, Operand>,
    /// Lexical control scopes (loops, `try`/`catch` regions) enclosing the
    /// cursor, innermost last. Pushed only through
    /// [`LoweringCtx::with_scope`]; see [`super::scope`].
    pub(super) scopes: Vec<ControlScope>,
    /// The label of the labelled loop whose region is being lowered and whose
    /// loop scope has not been opened yet; the next `lower_loop_body` takes it.
    pub(super) pending_loop_label: Option<Symbol>,
    /// Numeric type used for generated index-based loop counters.
    pub(super) loop_index_ty: TypeId,
    /// `usize`: the index counter of a Python `for` loop
    /// ([`LoweringCtx::lower_for`]).
    pub(super) loop_usize_ty: TypeId,
    /// The runtime range a Python `for` loop walks ([`LoweringCtx::loop_range`]).
    pub(super) loop_range_ty: TypeId,
    /// Boolean type used for generated loop conditions.
    pub(super) loop_bool_ty: TypeId,
    /// The type of the absent value whose use is the refusal of a write
    /// (`keyed_accessors`), where a class has a property with only a getter.
    pub(super) refused_ty: Option<TypeId>,
    /// See [`LoweringShared::thrown_ty`].
    pub(super) thrown_ty: Option<(TypeId, Symbol)>,
    /// See [`LoweringShared::py_thrown_ty`].
    pub(super) py_thrown_ty: Option<TypeId>,
    /// The class or interface bounding each type parameter in scope, by
    /// parameter name: the enclosing class's and the function's own, inherited
    /// by every closure lowered inside the body.
    ///
    /// A member read or method call on a receiver typed by one of these
    /// parameters lowers to `Rvalue::BoundField` / `Rvalue::BoundMethod`, which
    /// name the bound so codegen can dispatch through its generated trait. Only
    /// a declared, non-generic class or interface is recorded (see
    /// [`record_type_param_bounds`]).
    pub(super) type_param_bounds: HashMap<Symbol, Symbol>,
    /// The handler each appended statement runs under (see [`HandlerMarks`]).
    pub(super) handler_marks: HandlerMarks,
    /// The [`HandlerMarks`] of every closure in [`Self::closures`].
    pub(super) closure_handler_marks: Vec<(crate::ClosureId, HandlerMarks)>,
    /// What it reads from its places.
    pub(super) reads: super::PlaceReads,
    /// Those of every closure in [`Self::closures`].
    pub(super) closure_reads: Vec<(crate::ClosureId, super::PlaceReads)>,
    /// The HIR locals of [`Self::body`] that some closure expression in it
    /// captures, computed on first use by [`Self::is_captured_by_closure`].
    pub(super) captured_locals: Option<HashSet<HirLocalId>>,
}

/// Record the class/interface bound of every type parameter in `params` that
/// has one, into `bounds` (see [`LoweringCtx::type_param_bounds`]).
///
/// Only a bound naming a declared, non-generic class or interface item counts,
/// the same rule the TypeScript frontend applies before it types a member
/// through the bound; a builtin bound such as `Date` names no item and keeps
/// the erased member read.
fn record_type_param_bounds(
    krate: &smelt_hir::Crate,
    params: &[smelt_hir::TypeParamDef],
    bounds: &mut HashMap<Symbol, Symbol>,
) {
    for param in params {
        if let Some(constraint) = param.constraint
            && let Some(smelt_hir::Type::Class { name, args }) = krate.types.get(constraint)
            && args.is_empty()
            && krate.items.iter().any(|item| match item {
                smelt_hir::Item::Class(class) => {
                    class.name == *name && class.type_params.is_empty()
                }
                smelt_hir::Item::Interface(interface) => {
                    interface.name == *name && interface.type_params.is_empty()
                }
                smelt_hir::Item::Function(_)
                | smelt_hir::Item::TypeAlias(_)
                | smelt_hir::Item::Const(_)
                | smelt_hir::Item::MutableGlobal(_) => false,
            })
        {
            bounds.insert(param.name, *name);
        }
    }
}

/// The class `class` of `krate` and the classes above it, nearest first.
fn lineage(krate: &smelt_hir::Crate, class: Symbol) -> Vec<&smelt_hir::Class> {
    let mut found: Vec<&smelt_hir::Class> = Vec::new();
    let mut pending = vec![class];
    while let Some(name) = pending.pop() {
        let declared = krate.items.iter().find_map(|item| {
            let smelt_hir::Item::Class(candidate) = item else {
                return None;
            };
            (candidate.name == name).then_some(candidate)
        });
        if let Some(item) = declared
            && !found.iter().any(|known| known.name == name)
        {
            found.push(item);
            pending.extend(item.program_bases());
        }
    }
    found
}

/// Crate-wide inputs shared by every body lowered in one `lower_hir` run.
///
/// Grouping these into a single value keeps the [`LoweringCtx`] constructors
/// under a manageable argument count: they carry the interned HIR crate, the
/// item-to-`FuncId` map, the two synthetic loop helper types, and the global
/// closure-id offset that the constructed context should start numbering from.
#[derive(Clone, Copy)]
pub(super) struct LoweringShared<'hir> {
    /// Reference to the HIR crate being lowered.
    pub(super) krate: &'hir smelt_hir::Crate,
    /// Mapping of HIR item IDs to MIR function IDs.
    pub(super) item_functions: &'hir HashMap<smelt_hir::ItemId, FuncId>,
    /// Locals that can change while one expression is evaluated.
    pub(super) volatile_locals: &'hir VolatileLocals,
    /// Mapping of mutable-global HIR item IDs to their `Mir::globals` index.
    pub(super) global_ids: &'hir HashMap<smelt_hir::ItemId, u32>,
    /// Source language of every file in the crate, keyed by span `FileId`.
    pub(super) languages: &'hir HashMap<smelt_hir::FileId, smelt_hir::Language>,
    /// Host classes the crate reassigns (`globalThis.File = ...`): an
    /// `instanceof` against one reads a binding that may not be callable, so
    /// [`LoweringCtx::finish_op`] marks it `rebound` (fallible).
    pub(super) rebound_host_classes: &'hir HashSet<Symbol>,
    /// See [`crate::Mir::objects_convert_themselves`].
    pub(super) objects_convert_themselves: bool,
    /// See [`super::unread_descriptions`].
    pub(super) descriptions_are_read: bool,
    /// See [`super::element_absences`].
    pub(super) element_absences: &'hir HashMap<TypeId, TypeId>,
    /// Numeric type used for generated index-based loop counters.
    pub(super) loop_index_ty: TypeId,
    /// `usize`: the index counter of a Python `for` loop
    /// ([`LoweringCtx::lower_for`]).
    pub(super) loop_usize_ty: TypeId,
    /// The runtime range a Python `for` loop walks ([`LoweringCtx::loop_range`]).
    pub(super) loop_range_ty: TypeId,
    /// Boolean type used for generated loop conditions.
    pub(super) loop_bool_ty: TypeId,
    /// The type of the absent value whose use is the refusal of a write
    /// (`keyed_accessors`), where a class has a property with only a getter.
    pub(super) refused_ty: Option<TypeId>,
    /// The erased type a `finally` clause's rethrown value is held at; `Some`
    /// when the crate has a `try` with a `finally` (see `lower_try_catch`).
    pub(super) thrown_ty: Option<(TypeId, Symbol)>,
    /// The Python exception type a `finally` clause in a Python body holds
    /// its rethrown value at instead: every value a Python `raise` throws is
    /// an exception, so nothing about it needs erasing. `Some` alongside
    /// `thrown_ty`.
    pub(super) py_thrown_ty: Option<TypeId>,
    /// Global closure id offset for closures this context constructs.
    pub(super) closure_base: usize,
}

/// Per-function identity and signature inputs for [`LoweringCtx::new`].
///
/// These are the fields that distinguish a top-level or item body from the
/// shared crate frame in [`LoweringShared`]: the target `FuncId`, the source
/// body, its name, return type, structural owner, and async-ness.
#[derive(Clone, Copy)]
pub(super) struct FunctionSpec {
    /// The MIR function id to assign to the lowered body.
    pub(super) function_id: FuncId,
    /// The HIR body id backing this function.
    pub(super) body_id: BodyId,
    /// The function's interned name symbol.
    pub(super) name: Symbol,
    /// The (already future-unwrapped) MIR return type.
    pub(super) return_ty: TypeId,
    /// Structural owner (module, constructor, or class method).
    pub(super) owner: smelt_hir::FunctionOwner,
    /// Whether the source function is `async`.
    pub(super) is_async: bool,
}

/// Mapping from HIR local ids to their allocated MIR local ids.
type LocalMap = HashMap<HirLocalId, LocalId>;

/// Build the HIR-to-MIR local map for `body`, pushing param locals in order.
///
/// Both constructors need the same walk: every HIR local becomes a MIR local,
/// parameters are tagged [`LocalKind::Param`] and listed in `function.params`
/// in `body.params` order (a parameter a frontend adds after the body's other
/// locals, such as a Python exception constructor's leading hidden `args`,
/// keeps the position it was given), and the HIR-to-MIR id mapping is
/// returned for later expression lowering.
fn build_locals(
    function: &mut MirFunction,
    body: &Body,
    types: &smelt_hir::TypeInterner,
) -> Result<LocalMap, LowerError> {
    let mut locals = HashMap::new();
    for (idx, local) in body.locals.iter().enumerate() {
        let hir_local = HirLocalId(u32_from_usize(idx, "HIR local index does not fit in u32")?);
        let is_param = body.params.contains(&hir_local);
        let kind = if is_param {
            LocalKind::Param { symbol: local.name }
        } else {
            local.name.map_or(LocalKind::Temp, LocalKind::UserBinding)
        };
        // A local of a mapped type (`Partial<T>`) is stored as its base. The
        // HIR type keeps the mapped type for the kind tests that narrow it;
        // the storage, and every operation on it, is the base's.
        let mir_local = function.push_local(LocalDecl {
            ty: types.stored(local.ty),
            kind,
            span: local.span,
            init: crate::LocalInit::Definite,
        });
        locals.insert(hir_local, mir_local);
    }
    for param in &body.params {
        if let Some(mir_local) = locals.get(param) {
            function.params.push(*mir_local);
        }
    }
    Ok(locals)
}

impl<'hir> LoweringCtx<'hir> {
    /// Creates a new lowering context for a function body.
    pub(super) fn new(
        shared: LoweringShared<'hir>,
        spec: FunctionSpec,
        body: &'hir Body,
    ) -> Result<Self, LowerError> {
        let FunctionSpec {
            function_id,
            body_id,
            name,
            return_ty,
            owner,
            is_async,
        } = spec;
        let span = body
            .blocks
            .get(usize_from_u32(
                body.root.0,
                "HIR block index does not fit in usize",
            )?)
            .map(|block| block.span)
            .ok_or_else(|| LowerError {
                message: "HIR block index should be valid".to_owned(),
                span: None,
            })?;
        let origin = match owner {
            smelt_hir::FunctionOwner::Module => HirOrigin::Body(body_id),
            smelt_hir::FunctionOwner::Constructor { class } => HirOrigin::ClassConstructor {
                class,
                body: body_id,
            },
            smelt_hir::FunctionOwner::ClassMethod { class, method } => HirOrigin::ClassMethod {
                class,
                method,
                body: body_id,
            },
            smelt_hir::FunctionOwner::ClassStaticMethod { class, method } => {
                HirOrigin::ClassStaticMethod {
                    class,
                    method,
                    body: body_id,
                }
            }
        };
        // A mapped return type is returned as its base, as locals are stored
        // (`build_locals`).
        let stored_return_ty = shared.krate.types.stored(return_ty);
        let mut function = MirFunction::new(function_id, name, origin, stored_return_ty, span);
        // A body comes from exactly one source file, so the language's absent
        // spelling is decided once per body rather than at each site that
        // stringifies an `Optional`.
        function.language = language_of(shared.languages, span);
        function.is_async = is_async;
        function.is_generator = body.is_generator();
        if let Some(hir_function) = function_item_for_body(shared.krate, body_id) {
            function.is_test = hir_function.is_test;
            function.rest = hir_function.rest;
            function.required_params = hir_function.required_params;
            function.length = hir_function.length;
            // Propagate a generic free function's declared type parameters so
            // codegen can emit real Rust generics rather than erasing `T` to
            // `SmeltUnknown`.
            function.type_params.clone_from(&hir_function.type_params);
        }
        let locals = build_locals(&mut function, body, &shared.krate.types)?;
        let mut type_param_bounds = HashMap::new();
        let owning_class = match owner {
            smelt_hir::FunctionOwner::Module => None,
            smelt_hir::FunctionOwner::Constructor { class }
            | smelt_hir::FunctionOwner::ClassMethod { class, .. }
            | smelt_hir::FunctionOwner::ClassStaticMethod { class, .. } => Some(class),
        };
        // A base's method that its subclass holds names the base's parameters.
        for class_item in owning_class
            .map(|class| lineage(shared.krate, class))
            .into_iter()
            .flatten()
            .rev()
        {
            record_type_param_bounds(
                shared.krate,
                &class_item.type_params,
                &mut type_param_bounds,
            );
        }
        if let Some(hir_function) = function_item_for_body(shared.krate, body_id) {
            record_type_param_bounds(
                shared.krate,
                &hir_function.type_params,
                &mut type_param_bounds,
            );
        }

        let mut ctx = Self::from_parts(shared, body, function, locals);
        ctx.type_param_bounds = type_param_bounds;
        Ok(ctx)
    }

    /// Creates a lowering context for a nested closure body.
    pub(super) fn new_closure(
        shared: LoweringShared<'hir>,
        body_id: BodyId,
        body: &'hir Body,
        return_ty: TypeId,
        span: Span,
    ) -> Result<Self, LowerError> {
        let mut function = MirFunction::new(
            FuncId(u32::MAX),
            Symbol(u32::MAX),
            HirOrigin::Body(body_id),
            shared.krate.types.stored(return_ty),
            span,
        );
        function.language = language_of(shared.languages, span);
        // The body says whether it is `async`; the closure's type may be a
        // contextual `(n) => Promise<T>`, which does not.
        function.is_async = body.async_state_machine().is_some();
        function.is_generator = body.is_generator();
        let locals = build_locals(&mut function, body, &shared.krate.types)?;

        Ok(Self::from_parts(shared, body, function, locals))
    }

    /// Assemble a context from a prepared function and local map.
    ///
    /// Both constructors converge here once they have built the `MirFunction`
    /// skeleton and the HIR-to-MIR local map, so the shared-frame fields are
    /// unpacked in exactly one place.
    fn from_parts(
        shared: LoweringShared<'hir>,
        body: &'hir Body,
        function: MirFunction,
        locals: LocalMap,
    ) -> Self {
        Self {
            krate: shared.krate,
            item_functions: shared.item_functions,
            volatile_locals: shared.volatile_locals,
            global_ids: shared.global_ids,
            languages: shared.languages,
            rebound_host_classes: shared.rebound_host_classes,
            objects_convert_themselves: shared.objects_convert_themselves,
            descriptions_are_read: shared.descriptions_are_read,
            element_absences: shared.element_absences,
            body,
            function,
            closures: Vec::new(),
            closure_base: shared.closure_base,
            current_block: BlockId(0),
            locals,
            exprs: HashMap::new(),
            scopes: Vec::new(),
            pending_loop_label: None,
            loop_index_ty: shared.loop_index_ty,
            loop_usize_ty: shared.loop_usize_ty,
            loop_range_ty: shared.loop_range_ty,
            loop_bool_ty: shared.loop_bool_ty,
            refused_ty: shared.refused_ty,
            thrown_ty: shared.thrown_ty,
            py_thrown_ty: shared.py_thrown_ty,
            type_param_bounds: HashMap::new(),
            handler_marks: HandlerMarks::default(),
            closure_handler_marks: Vec::new(),
            reads: super::PlaceReads::default(),
            closure_reads: Vec::new(),
            captured_locals: None,
        }
    }

    /// Whether the body being lowered declares `local` unassigned at its
    /// block's entry (`smelt_hir::Body::unassigned_lets`).
    pub(super) fn hir_body_declares_unassigned(&self, local: HirLocalId) -> bool {
        self.body.unassigned_lets.contains(&local)
    }

    /// Whether some closure expression of the body being lowered captures the
    /// HIR local `local`.
    pub(super) fn is_captured_by_closure(&mut self, local: HirLocalId) -> bool {
        let body = self.body;
        self.captured_locals
            .get_or_insert_with(|| {
                body.exprs
                    .iter()
                    .filter_map(|expr| {
                        if let smelt_hir::ExprKind::Closure(closure) = &expr.kind {
                            Some(closure)
                        } else {
                            None
                        }
                    })
                    .flat_map(|closure| closure.captures.iter().map(|capture| capture.source_local))
                    .collect()
            })
            .contains(&local)
    }

    /// Whether the cursor is inside a loop of the body being lowered, so a
    /// statement here can run more than once per call.
    pub(super) fn in_loop(&self) -> bool {
        self.scopes
            .iter()
            .any(|scope| matches!(scope, ControlScope::Loop(_)))
    }

    /// The language of the file at `span`.
    ///
    /// The span names the file and the file names the frontend. A synthesized
    /// span with no source module comes from the TypeScript-shaped paths.
    pub(super) fn source_language(&self, span: Span) -> smelt_hir::Language {
        language_of(self.languages, span)
    }

    /// The negative-index rule that applies to an expression at `span`.
    ///
    /// Python counts a negative subscript back from the end; JavaScript treats
    /// it as a property key that addresses no element. The span names the file,
    /// and the file names the frontend that produced the expression, so this is
    /// the one point where the two rules are told apart. A span whose file is
    /// not in the table belongs to a synthesized expression with no source
    /// module; those come from the TypeScript-shaped lowering paths, so
    /// [`NegativeIndex::OutOfRange`] is the safe default -- it never invents a
    /// slot that the source did not address.
    pub(super) fn negative_index_policy(&self, span: Span) -> NegativeIndex {
        match self.source_language(span) {
            smelt_hir::Language::Python => NegativeIndex::FromEnd,
            smelt_hir::Language::TypeScript => NegativeIndex::OutOfRange,
        }
    }

    /// Allocates a new temporary local variable, stored as locals are
    /// (`build_locals`): a mapped type as its base.
    pub(super) fn push_temp(&mut self, ty: TypeId, span: Span) -> LocalId {
        self.function.push_local(LocalDecl {
            ty: self.krate.types.stored(ty),
            kind: LocalKind::Temp,
            span,
            init: crate::LocalInit::Definite,
        })
    }

    /// Returns a reference to the current block.
    pub(super) fn block(&self) -> Result<&BasicBlock, LowerError> {
        let block_index = usize_from_u32(
            self.current_block.0,
            "MIR block index does not fit in usize",
        )?;
        self.function
            .blocks
            .get(block_index)
            .ok_or_else(|| self.error("MIR block index should be valid", None))
    }

    /// Returns a mutable reference to the current block.
    pub(super) fn block_mut(&mut self) -> Result<&mut BasicBlock, LowerError> {
        let block_index = usize_from_u32(
            self.current_block.0,
            "MIR block index does not fit in usize",
        )?;
        // Every statement lowering appends goes through here, so this is where
        // the handler it runs under is written down (see `HandlerMarks`).
        let handler = self.current_exception_handler();
        let block = self.current_block;
        let at = self
            .function
            .blocks
            .get(block_index)
            .map_or(0, |current| current.statements.len());
        self.handler_marks.record(block, at, handler);
        self.function
            .blocks
            .get_mut(block_index)
            .ok_or_else(|| LowerError {
                message: "MIR block index should be valid".to_owned(),
                span: None,
            })
    }

    /// Returns a reference to a MIR local declaration.
    pub(super) fn mir_local(&self, local: LocalId) -> Result<&LocalDecl, LowerError> {
        let local_index = usize_from_u32(local.0, "MIR local index does not fit in usize")?;
        self.function
            .locals
            .get(local_index)
            .ok_or_else(|| self.error("MIR local index should be valid", None))
    }

    /// Returns a HIR item by ID.
    pub(super) fn hir_item(
        &self,
        item_id: smelt_hir::ItemId,
    ) -> Result<&smelt_hir::Item, LowerError> {
        let item_index = usize_from_u32(item_id.0, "HIR item index does not fit in usize")?;
        self.krate
            .items
            .get(item_index)
            .ok_or_else(|| self.error("HIR item index should be valid", None))
    }

    /// Returns a HIR block by ID.
    pub(super) fn hir_block(
        &self,
        block_id: smelt_hir::BlockId,
    ) -> Result<&smelt_hir::Block, LowerError> {
        let block_index = usize_from_u32(block_id.0, "HIR block index does not fit in usize")?;
        self.body
            .blocks
            .get(block_index)
            .ok_or_else(|| self.error("HIR block index should be valid", None))
    }

    /// Returns a HIR statement by ID.
    pub(super) fn hir_stmt(&self, stmt_id: smelt_hir::StmtId) -> Result<&HirStmt, LowerError> {
        let stmt_index = usize_from_u32(stmt_id.0, "HIR statement index does not fit in usize")?;
        self.body
            .stmts
            .get(stmt_index)
            .ok_or_else(|| self.error("HIR statement index should be valid", None))
    }

    /// Returns a HIR expression by ID.
    pub(super) fn hir_expr(&self, expr_id: ExprId) -> Result<&smelt_hir::Expr, LowerError> {
        let expr_index = usize_from_u32(expr_id.0, "HIR expr index does not fit in usize")?;
        self.body
            .exprs
            .get(expr_index)
            .ok_or_else(|| self.error("HIR expr index should be valid", None))
    }

    /// Returns a HIR pattern by ID.
    pub(super) fn hir_pattern(
        &self,
        pattern_id: smelt_hir::PatternId,
    ) -> Result<&smelt_hir::Pattern, LowerError> {
        let pattern_index =
            usize_from_u32(pattern_id.0, "HIR pattern index does not fit in usize")?;
        self.body
            .patterns
            .get(pattern_index)
            .ok_or_else(|| self.error("HIR pattern index should be valid", None))
    }

    /// Creates a lowering error with optional span information.
    pub(super) fn error(&self, message: impl Into<String>, error_span: Option<Span>) -> LowerError {
        let mut message_text = message.into();
        if let Some(span_value) = error_span
            && let Some(module) = self
                .krate
                .modules
                .iter()
                .find(|module| module.source.file == span_value.file)
        {
            message_text = format!("{message_text} at {}", module.source.path);
        }
        LowerError {
            message: message_text,
            span: error_span,
        }
    }
}

/// The language of the file at `span`.
///
/// The free-function twin of [`LoweringCtx::source_language`], which cannot be
/// used while the `MirFunction` is still being built: both body constructors
/// need the answer before a `LoweringCtx` exists.
pub(super) fn language_of(
    languages: &HashMap<smelt_hir::FileId, smelt_hir::Language>,
    span: Span,
) -> smelt_hir::Language {
    languages
        .get(&span.file)
        .copied()
        .unwrap_or(smelt_hir::Language::TypeScript)
}
