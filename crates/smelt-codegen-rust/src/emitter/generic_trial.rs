//! The generic trial: rendering a function once with its own type parameters
//! kept, to decide whether its Rust definition can stay generic.
//!
//! The signature side of the same decision, the generic-lifting gate, is asked
//! through the [`EmitContext`] (end of this file): whether a type parameter
//! lifts depends on four per-crate tables the context owns (owned callback
//! parameters, the bound-trait plan, carried class type parameters, the
//! erased-argument memo), so callers ask the question and never thread the
//! tables into [`crate::generic_lifting`] themselves.

use super::*;
use std::collections::HashSet;

/// What a generic trial render found ([`FunctionEmitter::renders_real_generics`]).
pub(crate) struct TrialRender {
    /// Whether the body kept every type parameter opaque.
    pub(crate) clean: bool,
    /// The emitter site that first touched the erased carrier, when one did.
    pub(crate) first_touch: Option<&'static std::panic::Location<'static>>,
    /// Whether the body erased a whole own `T` through its bound
    /// ([`EmitContext::bound_conversion`]).
    pub(crate) bound_conversions: bool,
}

/// Why the crate-wide decision left a generic function erased, for the
/// `SMELT_GENERIC_TRIAL_TRACE` report and the call attribution.
#[derive(Clone, Copy)]
pub(crate) struct GenericDemotion {
    /// The emitter site that first touched the carrier in the trial render.
    pub(crate) first_touch: Option<&'static std::panic::Location<'static>>,
    /// The first MIR-level fallback condition that failed.
    pub(crate) fallback: &'static str,
}

/// How the crate-wide generic decision ended, kept to explain it.
///
/// Read only by the call attribution (`super::call_attribution`); the decision
/// itself is [`EmitContext::is_generic_function`].
#[derive(Clone, Default)]
pub(crate) struct GenericDemotions {
    /// Whether the last trial fixed point settled; otherwise its first round's
    /// answer was kept.
    pub(crate) converged: bool,
    /// The functions the trials of that fixed point demoted.
    pub(crate) by_trial: HashMap<FuncId, GenericDemotion>,
}

impl<'mir> FunctionEmitter<'mir> {
    /// An emitter for a generic free function's body-cleanliness trial (see
    /// [`Self::renders_real_generics`] and [`emit_role::OwnGenerics::Trial`]).
    pub(crate) fn for_generic_trial(
        mir: &'mir Mir,
        context: &'mir EmitContext,
        function: &'mir MirFunction,
    ) -> Result<Self, EmitError> {
        let mut emitter = Self::new(mir, context, function)?;
        emitter.role = emit_role::EmitRole::Own {
            generics: emit_role::OwnGenerics::Trial,
        };
        Ok(emitter)
    }

    /// Apply the crate-wide generic decision ([`emit_role::crate_generic_decision`])
    /// to an emitter in the [`emit_role::EmitRole::Own`] role; other roles have
    /// no own generics to decide.
    pub(crate) fn apply_crate_generic_decision(&mut self) {
        if let emit_role::EmitRole::Own { generics } = &mut self.role {
            *generics = emit_role::crate_generic_decision(self.context, self.function);
        }
    }

    /// Force an own item's type parameters out of scope, whatever the crate
    /// decision says (the typedness measurement of closures with no owner).
    pub(crate) fn erase_own_generics(&mut self) {
        self.role = emit_role::EmitRole::Own {
            generics: emit_role::OwnGenerics::Erased,
        };
    }

    /// The free function currently on body-cleanliness trial: this emitter's
    /// own function in the trial role, or the one a closure inherited.
    pub(super) const fn trial_generic_function(&self) -> Option<FuncId> {
        match &self.role {
            emit_role::EmitRole::Own {
                generics: emit_role::OwnGenerics::Trial,
            } => Some(self.function.id),
            emit_role::EmitRole::Closure(scope) => scope.trial_function,
            emit_role::EmitRole::Own { .. }
            | emit_role::EmitRole::InheritedCopy { .. }
            | emit_role::EmitRole::BaseInitializerCopy { .. } => None,
        }
    }

    /// Return whether this generic free function's body keeps every type
    /// parameter opaque, so the function can emit real Rust generics.
    ///
    /// Trial-renders the body with the type parameters in scope and reads whether
    /// the render touched the erased carrier ([`EmitContext::note_carrier_use`]).
    /// A clean body (pure passthrough) touches nothing and keeps its generics; a
    /// body that inspects, compares, or erases a `T`-typed value falls back to
    /// full erasure. A thrown payload and a mutable-list adapter are real dynamic
    /// boundaries and do not count ([`EmitContext::carrier_boundary`]). The scratch
    /// declared-locals state is reset afterwards so the real emit renders from a
    /// clean slate. The caller only invokes this for signature-generic-safe
    /// functions, so the type parameters are in scope during the trial.
    pub(crate) fn renders_real_generics(&self) -> Result<TrialRender, EmitError> {
        let mut body = String::new();
        // The crate-wide set grows from empty, so a self-recursive function
        // would never see itself as generic and its recursive call would erase
        // its own `T` (`mk(x.into_smelt_unknown())` inside `mk<T>`), failing
        // its own trial forever. The trial asks "does the body stay clean IF
        // this function is generic", so it assumes exactly that.
        // That assumption is this emitter's role (`OwnGenerics::Trial`, see
        // `FunctionEmitter::for_generic_trial`).
        //
        // The rendered text is never emitted, so everything the render mints into the shared context (accessors, hoisted helpers,
        // erasure records) is rolled back when the checkpoint drops.
        {
            let _trial = self.context.checkpoint();
            self.context.take_carrier_touched();
            self.context.take_bound_conversion_used();
            self.emit_body(&mut body)?;
        }
        let first_touch = self.context.carrier_first_touch();
        let touched_carrier = self.context.take_carrier_touched();
        let bound_conversions = self.context.take_bound_conversion_used();
        self.reset_body_emission_state();
        // A partial lift is governed by `classes::type_param_only_moved`, which
        // asks MIR whether each *lifted* parameter is ever inspected. The carrier
        // record cannot be used there: the parameters that did not lift render as
        // `SmeltUnknown` by design, so they touch the carrier legitimately and
        // would demote the whole function, which is the all-or-nothing behaviour
        // per-parameter lifting exists to remove. A parameter only an owned
        // callback infers is judged the same way: its callback crosses erased
        // seams through the carrier by design.
        let liftable = self.context.liftable_type_params(self.mir, self.function);
        if self
            .context
            .lift_judged_by_mir_opacity(self.mir, self.function, &liftable)
        {
            return Ok(TrialRender {
                clean: !liftable.is_empty(),
                first_touch: None,
                bound_conversions: false,
            });
        }
        Ok(TrialRender {
            clean: !touched_carrier,
            first_touch: first_touch.filter(|_| touched_carrier),
            bound_conversions,
        })
    }

    /// With `SMELT_GENERIC_TRIAL_TRACE` set, print the demotion-reason line
    /// for a generic function the crate-wide decision left erased: the
    /// function, the emitter site that first touched the carrier in its trial
    /// render, and the first MIR-level fallback condition that did not rescue
    /// it ([`GenericDemotion`]). Printed once, after the fixed point settles,
    /// so a function the fallback lifts is never reported. A developer aid
    /// like `SMELT_STRUCT_VIEW_TRACE`: sorting the lines by reason ranks the
    /// demotion causes across a corpus.
    pub(crate) fn trace_generic_trial_demotion(
        mir: &Mir,
        function: &MirFunction,
        demotion: &GenericDemotion,
    ) {
        if std::env::var_os("SMELT_GENERIC_TRIAL_TRACE").is_none() {
            return;
        }
        let name = mir.symbols.get(function.name).unwrap_or("<anonymous>");
        let site = demotion.first_touch.map_or_else(
            || "<unknown site>".to_owned(),
            |location| format!("{}:{}", location.file(), location.line()),
        );
        #[expect(
            clippy::print_stderr,
            reason = "SMELT_GENERIC_TRIAL_TRACE is an opt-in developer trace"
        )]
        {
            eprintln!(
                "generic-trial demoted {name}: carrier first touched at {site}; fallback: {}",
                demotion.fallback
            );
        }
    }

    /// In a generic trial, the carrier boundary of one MIR statement whose
    /// locals all have types that mention none of the type parameters in
    /// scope ([`Self::trial_boundary_over`]).
    pub(super) fn trial_boundary_for_statement(
        &self,
        statement: &Statement,
    ) -> Result<Option<CarrierBoundary<'mir>>, EmitError> {
        if self.trial_generic_function().is_none() {
            return Ok(None);
        }
        let mut locals: Vec<LocalId> = statement.defs().into_iter().collect();
        statement.read_locals(|local| locals.push(local));
        self.trial_boundary_over(&locals)
    }

    /// [`Self::trial_boundary_for_statement`] for a call terminator: its
    /// callee, arguments and destination.
    pub(super) fn trial_boundary_for_call(
        &self,
        terminator: &Terminator,
        dest: LocalId,
    ) -> Result<Option<CarrierBoundary<'mir>>, EmitError> {
        if self.trial_generic_function().is_none() {
            return Ok(None);
        }
        let mut locals = vec![dest];
        terminator.read_locals(|local| locals.push(local));
        self.trial_boundary_over(&locals)
    }

    /// Opens a carrier boundary for MIR that touches only `locals`, when no
    /// local's type mentions a type parameter in scope.
    ///
    /// The rule: in a generic trial, a statement or call whose every local
    /// (destination, operands, projection bases and indices, closure
    /// captures) has a type that mentions none of the function's type
    /// parameters does not count its uses of the erased carrier against the
    /// function. Such a statement is the truthiness or the kind of an
    /// `unknown` value, a key read off an `any`, arithmetic on an erased
    /// number: values the erased function holds as well.
    ///
    /// Why it is sound. Type preservation: no rendered type in such a
    /// statement spells a `T`, so its text is the same whether the function
    /// is generic or erased, and the carrier use in it is a genuine dynamic
    /// value, never the reason a generic rendering fails
    /// ([`Self::carrier_type_concerns_trial`] states the same rule for a
    /// rendered type). Behaviour: a `T` value can only enter or leave the
    /// carrier through a local whose type mentions `T` (the value itself, a
    /// container or callback of it, the destination it is recovered into), so
    /// every conversion between a `T` and the carrier still records its use,
    /// and the trial's other checks (whole-`T` bound conversions, erased seams
    /// that would copy a container of `T`) still judge it.
    ///
    /// The rule leans on every such `T` site counting itself: before it, an
    /// unrelated touch elsewhere in the body demoted the function and hid a
    /// site that did not. Two such sites count now: an optional-chained
    /// member read off a `T` (the read is the carrier's own) and an optional
    /// `T` parameter read at `T` (its absence is `undefined` only in the
    /// carrier, so the render requests the demotion outright).
    fn trial_boundary_over(
        &self,
        locals: &[LocalId],
    ) -> Result<Option<CarrierBoundary<'mir>>, EmitError> {
        let scope = self.current_function_type_params();
        if scope.is_empty() {
            return Ok(None);
        }
        for local in locals {
            let ty = self.local_decl(*local)?.ty;
            if scope
                .iter()
                .any(|name| crate::generic_bindings::type_param_occurs(self.mir, ty, *name))
            {
                return Ok(None);
            }
        }
        Ok(Some(self.context.carrier_boundary()))
    }

    /// Whether a call to the free function `id` renders against its generic
    /// signature: the crate-wide decision, or the function currently on trial
    /// (see [`Self::trial_generic_function`]).
    pub(super) fn callee_emits_generics(&self, id: FuncId) -> bool {
        self.trial_generic_function() == Some(id) || self.context.is_generic_function(id)
    }

    /// Whether every type parameter of this function is spelled by one of its
    /// emitted parameter types, so a caller's arguments pin it.
    ///
    /// A parameter MIR still mentions can vanish from the rendered signature
    /// (an alias whose own parameter is elided), and a generic no argument
    /// names is `E0282` at every call site.
    ///
    /// A return type MIR spells with a parameter must also render with it: a
    /// union return that collapses to `SmeltUnknown` would erase the `T` the
    /// caller expects back, so such a function stays erased whole.
    pub(crate) fn signature_spells_own_type_params(&self) -> Result<bool, EmitError> {
        // A borrowed callback parameter renders as `&F{n}`; the type
        // parameters it carries are spelled by its `F{n}: Fn(..) -> R`
        // bound, which a caller's closure pins just as an argument does.
        let mut params = self.param_decls_text(0)?;
        for bound in self.callback_generic_bounds_text()? {
            params.push_str(", ");
            params.push_str(&bound);
        }
        let returned = self.return_type(self.function.return_ty)?.into_string();
        let words_of = |text: &str| -> HashSet<String> {
            text.split(|ch: char| !(ch.is_alphanumeric() || ch == '_'))
                .map(str::to_owned)
                .collect()
        };
        let param_words = words_of(&params);
        let return_words = words_of(&returned);
        Ok(self.function.type_params.iter().all(|type_param| {
            let Some(name) = self.mir.symbols.get(type_param.name) else {
                return false;
            };
            let ident = crate::names::type_param(name);
            let return_mentions =
                self.type_param_reaches_rust(self.function.return_ty, type_param.name);
            param_words.contains(ident.as_str())
                && (!return_mentions || return_words.contains(ident.as_str()))
        }))
    }

    /// Whether the type parameter `name` occurs in `ty` at a position its
    /// Rust type spells, so that binding it changes the rendered type.
    ///
    /// [`crate::generic_bindings::type_param_occurs`] answers for MIR, where a
    /// `T` can sit where no Rust type reads it: in the arguments of a class
    /// the program does not define (a type-level intersection such as hono's
    /// `JSONRespondReturn<T, U> = Response & TypedResponse<..>`, which renders
    /// as the erased carrier whatever its arguments are, see
    /// `Self::class_rust_type`) or at a class parameter position its
    /// declaration elides (`crate::generic_elision`). Such a return type renders
    /// the same at every instantiation, so a caller reads back exactly the type
    /// the generic definition returns, and the `T` it mentions is not one the
    /// caller expects back. Every other occurrence counts, a union's arms
    /// included (a union renders as one generated enum or the carrier, and
    /// which one can depend on the arms a binding substitutes).
    fn type_param_reaches_rust(&self, ty: TypeId, name: Symbol) -> bool {
        let Some(kind) = self.mir.types.get(ty) else {
            return false;
        };
        if let Type::TypeParam { name: found } = kind {
            return *found == name;
        }
        if let Type::Class { name: class, args } = kind {
            // A Python collection spells its arguments
            // (`SmeltPyDeque<T>`); an undecidable name counts as spelled.
            if self
                .py_collection_rust_name(*class)
                .map_or(true, |found| found.is_some())
            {
                return args
                    .iter()
                    .any(|arg| self.type_param_reaches_rust(*arg, name));
            }
            let defined = self.mir.has_class(*class)
                || self
                    .mir
                    .interfaces
                    .iter()
                    .any(|interface| interface.name == *class);
            if !defined {
                return false;
            }
            let positions = (0..args.len()).collect::<Vec<_>>();
            return self
                .context
                .type_param_elision()
                .retain_carried(*class, positions)
                .into_iter()
                .filter_map(|index| args.get(index))
                .any(|arg| self.type_param_reaches_rust(*arg, name));
        }
        kind.children()
            .any(|child| self.type_param_reaches_rust(child, name))
    }

    /// Whether this body's absent constant (`null`, Python's `None`) stored at
    /// `ty`, an optional of one of the type parameters in `own`, would read
    /// back as the other absent value.
    ///
    /// An `Option<T>` has one `None`, and the optional's type says which
    /// absent value it is ([`smelt_hir::Absence`]). `null` at `T | null` is
    /// that value, and so is Python's `None`, the only one Python has, so
    /// neither loses anything (radash's `draw([]) === null`). `null` stored
    /// where the type says `undefined` does: only the erased
    /// `Option<SmeltUnknown>` holds it apart (`Some(SmeltUnknown::Null)`).
    fn null_reads_back_undefined(&self, ty: TypeId, own: &[Symbol]) -> bool {
        let Some(&Type::Optional(inner, slot)) = self.mir.types.get(ty) else {
            return false;
        };
        slot == smelt_hir::Absence::Undefined
            && Constant::None.absence(self.function.language) == Some(smelt_hir::Absence::Null)
            && matches!(self.mir.types.get(inner), Some(Type::TypeParam { name }) if own.contains(name))
    }

    /// Whether the body stores or returns a `null` at an optional of one of its
    /// own type parameters that says `undefined`, anywhere (its closures
    /// included), where an `Option<T>` would forget which one it was
    /// ([`Self::null_reads_back_undefined`]). Such a function stays erased
    /// whichever trial would otherwise lift it.
    pub(crate) fn stores_null_at_own_optional(&self) -> bool {
        let own: Vec<Symbol> = self
            .function
            .type_params
            .iter()
            .map(|type_param| type_param.name)
            .collect();
        let null_into_own_optional = |ty: TypeId| self.null_reads_back_undefined(ty, &own);
        let return_ty = self.body_return_ty();
        let mut pending: Vec<(&[LocalDecl], &[BasicBlock], bool)> =
            vec![(&self.function.locals, &self.function.blocks, true)];
        let mut seen: HashSet<smelt_mir::ClosureId> = HashSet::new();
        while let Some((locals, blocks, top_level)) = pending.pop() {
            for block in blocks {
                for statement in &block.statements {
                    let Statement::Assign { dest, value } = statement else {
                        continue;
                    };
                    if let Rvalue::Closure { id, .. } = value
                        && seen.insert(*id)
                        && let Some(closure) = self
                            .mir
                            .closures
                            .iter()
                            .find(|candidate| candidate.id == *id)
                    {
                        pending.push((&closure.locals, &closure.blocks, false));
                    }
                    if matches!(value, Rvalue::Use(Operand::Const(Constant::None)))
                        && usize::try_from(dest.0)
                            .ok()
                            .and_then(|index| locals.get(index))
                            .is_some_and(|decl| null_into_own_optional(decl.ty))
                    {
                        return true;
                    }
                }
                if top_level
                    && matches!(
                        &block.terminator,
                        Some(Terminator::Return(Operand::Const(Constant::None)))
                    )
                    && null_into_own_optional(return_ty)
                {
                    return true;
                }
            }
        }
        false
    }

    /// Whether every seam where an own type parameter meets the erased
    /// carrier keeps the value's identity and presence, the precondition for
    /// lifting a body whose render touched the carrier
    /// ([`crate::generic_lifting::type_params_stay_opaque`] answers the rest).
    ///
    /// Only a bare `T` (or an optional one) crosses into the carrier whole,
    /// through `IntoSmeltUnknown`. A container of `T` does not: erasing a
    /// `SmeltList<T>` builds a new `SmeltArray` of erased elements (same id,
    /// separate storage), so a push through the erased copy is lost to the
    /// caller, while the erased function shares the one buffer. So these seams
    /// keep the function erased:
    /// - a `T`-container returned, stored or computed into a type that holds
    ///   the carrier (`T[]` returned as `unknown` or `unknown[]`);
    /// - a `T`-container handed to an erased callee's parameter that holds
    ///   the carrier or the callee's own (erased) type parameter, unless the
    ///   callee only reads it ([`smelt_mir::ReadOnlyArguments`]);
    /// - an erased container recovered where a `T`-container is wanted
    ///   (`key(group)` of a `new Array(n)` handed to a `(vals: T[]) => K`
    ///   callback): `SmeltFromUnknown` builds a new buffer, which only a list
    ///   this body minted itself and never names again cannot tell apart;
    /// - a whole erased value returned at, or stored into a handed-on local
    ///   of, a type that structures an own `T` (`new Impl(x) as any` returned
    ///   as `Matcher<T>`): the rebuilt structure is a snapshot, not the object;
    /// - `null` stored or returned at `T | undefined`, which would read back as
    ///   `undefined` ([`Self::null_reads_back_undefined`]);
    /// - an optional `T` asserted to be a bare `T` (`defaultValue as T`, with
    ///   no presence test proving it, [`smelt_mir::narrowing`]): an erased `T`
    ///   carries an absence as `undefined`, a real `T` cannot hold it at all.
    pub(crate) fn erased_seams_keep_identity(&self) -> Result<bool, EmitError> {
        let own: Vec<Symbol> = self
            .function
            .type_params
            .iter()
            .map(|type_param| type_param.name)
            .collect();
        let mentions_own = |ty: TypeId| {
            own.iter()
                .any(|name| crate::generic_bindings::type_param_occurs(self.mir, ty, *name))
        };
        // A value whose type mentions an own parameter other than as a bare
        // (possibly optional) `T`: a container that erasing would copy.
        let own_container = |ty: TypeId| mentions_own(ty) && !whole_erased_slot(self.mir, ty);
        let holds_carrier =
            |ty: TypeId| crate::generic_lifting::type_mentions_unknown(self.mir, ty);
        let return_ty = self.body_return_ty();
        // The return type as Rust spells it. A `T` MIR mentions only where no
        // Rust type reads it (`Self::type_param_reaches_rust`) leaves a return
        // type that renders as the erased carrier at every instantiation: a
        // returned own container is erased (copied) there, and a returned
        // erased value is handed back as it is, rebuilding no `T` structure.
        let return_reaches_own = own
            .iter()
            .any(|name| self.type_param_reaches_rust(return_ty, *name));
        let return_structures_own = return_reaches_own && !whole_erased_slot(self.mir, return_ty);
        let return_erases = if mentions_own(return_ty) {
            !return_reaches_own
        } else {
            holds_carrier(return_ty)
        };
        let null_into_own_optional = |ty: TypeId| self.null_reads_back_undefined(ty, &own);
        let mut pending: Vec<(&[LocalDecl], &[BasicBlock], BodyOwner)> = vec![(
            &self.function.locals,
            &self.function.blocks,
            BodyOwner::Function(self.function.id),
        )];
        let mut seen: HashSet<smelt_mir::ClosureId> = HashSet::new();
        while let Some((locals, blocks, owner)) = pending.pop() {
            let top_level = matches!(owner, BodyOwner::Function(_));
            let local_ty = |local: LocalId| -> Option<TypeId> {
                usize::try_from(local.0)
                    .ok()
                    .and_then(|index| locals.get(index))
                    .map(|decl| decl.ty)
            };
            let operand_ty =
                |operand: &Operand| -> Option<TypeId> { operand.local().and_then(local_ty) };
            // An erased container (`unknown[]`) local, and whether this body
            // minted every buffer it holds and names it whole at most once:
            // then a recovered copy of it at that one use is unobservable.
            // Only a list has a buffer to share; an erased callable recovered
            // at a typed signature is wrapped, not copied.
            let erased_container = |local: LocalId| {
                local_ty(local).is_some_and(|ty| {
                    let list = smelt_hir::type_normalize::peel_optional(&self.mir.types, ty).0;
                    matches!(self.mir.types.get(list), Some(Type::List(_))) && holds_carrier(list)
                })
            };
            let mut fresh_defs: HashMap<LocalId, bool> = HashMap::new();
            let mut whole_reads: HashMap<LocalId, usize> = HashMap::new();
            // Locals some site reads whole other than a fresh copy or a length:
            // a site that can keep, mutate or compare the buffer itself.
            let mut handed_on: HashSet<LocalId> = HashSet::new();
            let whole_local = Operand::local;
            for block in blocks {
                for statement in &block.statements {
                    // An equality test or a negation reads presence or
                    // identity, which an identity-keeping copy (`with_id`)
                    // answers the same.
                    let only_copies = match statement {
                        Statement::Assign { value, .. } => {
                            smelt_mir::rvalue_mints_fresh_list(value)
                                || matches!(
                                    value,
                                    Rvalue::Len { .. }
                                        | Rvalue::FunctionName { .. }
                                        | Rvalue::Unary {
                                            op: smelt_hir::UnaryOp::Not,
                                            ..
                                        }
                                        | Rvalue::Binary {
                                            op: smelt_hir::BinOp::Eq
                                                | smelt_hir::BinOp::NotEq
                                                | smelt_hir::BinOp::StrictEq
                                                | smelt_hir::BinOp::StrictNotEq
                                                | smelt_hir::BinOp::JsStrictEq
                                                | smelt_hir::BinOp::JsStrictNotEq,
                                            ..
                                        }
                                )
                        }
                        // A store into a container or a whole-binding rebind
                        // keeps what it reads; a fused entry update reads only
                        // scalars, which hold no buffer.
                        Statement::AssignPlace { .. }
                        | Statement::DictEntryUpdate { .. }
                        | Statement::StorageLive(_) => false,
                    };
                    statement.reads(|read| {
                        if let Read::Operand(operand) = read
                            && let Some(local) = whole_local(operand)
                        {
                            let count = whole_reads.entry(local).or_default();
                            *count = count.saturating_add(1);
                            if !only_copies {
                                handed_on.insert(local);
                            }
                        }
                    });
                    match statement {
                        Statement::Assign { dest, value } => {
                            let fresh = smelt_mir::rvalue_mints_fresh_list(value);
                            let entry = fresh_defs.entry(*dest).or_insert(true);
                            *entry &= fresh;
                        }
                        Statement::AssignPlace {
                            place: Place::Local(dest),
                            ..
                        }
                        | Statement::DictEntryUpdate { current: dest, .. } => {
                            fresh_defs.insert(*dest, false);
                        }
                        // A projected write defines no local, and a fresh binding
                        // cell defines no value.
                        Statement::AssignPlace { .. } | Statement::StorageLive(_) => {}
                    }
                }
                if let Some(terminator) = &block.terminator {
                    // A branch reads only truthiness, and a callee that only
                    // reads an argument keeps and changes nothing of it.
                    let branches = matches!(
                        terminator,
                        Terminator::Switch { .. } | Terminator::Match { .. }
                    );
                    let read_only_args: HashSet<usize> = if let Terminator::Call {
                        callee: Callee::Static(callee),
                        args,
                        ..
                    } = terminator
                    {
                        (0..args.len())
                            .filter(|index| {
                                self.context
                                    .read_only_arguments(self.mir)
                                    .argument_is_read_only(*callee, *index, args.len())
                            })
                            .collect()
                    } else {
                        HashSet::new()
                    };
                    let call_args: Vec<&Operand> = if let Terminator::Call { args, .. } = terminator
                    {
                        args.iter().collect()
                    } else {
                        Vec::new()
                    };
                    terminator.reads(|operand| {
                        if let Some(local) = whole_local(operand) {
                            let count = whole_reads.entry(local).or_default();
                            *count = count.saturating_add(1);
                            let read_only = call_args.iter().enumerate().any(|(index, arg)| {
                                std::ptr::eq(*arg, operand) && read_only_args.contains(&index)
                            });
                            if !branches && !read_only {
                                handed_on.insert(local);
                            }
                        }
                    });
                    if let Terminator::Call { dest, .. } | Terminator::Await { dest, .. } =
                        terminator
                    {
                        fresh_defs.insert(*dest, false);
                    }
                }
            }
            // A destination this body defines (not a parameter or capture,
            // which the caller still names).
            let dest_is_local_copy = |local: LocalId| fresh_defs.contains_key(&local);
            // The values stored into each local by element or field writes
            // (`result[i] = row`).
            let mut stored_into: HashMap<LocalId, Vec<Operand>> = HashMap::new();
            for block in blocks {
                for statement in &block.statements {
                    if let Statement::AssignPlace {
                        place: Place::Index { base, .. } | Place::Field { base, .. },
                        value,
                    } = statement
                    {
                        value.reads(|operand| {
                            stored_into.entry(*base).or_default().push(operand.clone());
                        });
                    }
                    // A push stores its item into the list as an element
                    // write does.
                    if let Statement::Assign {
                        value: Rvalue::ListPush { list, item },
                        ..
                    } = statement
                        && let Some(base) = whole_local(list)
                    {
                        stored_into.entry(base).or_default().push(item.clone());
                    }
                }
            }
            // A list nothing but this body ever names: every buffer it holds
            // was minted here, it is named whole at most once (the use being
            // judged), and every list stored into it is unshared too. A copy
            // of it at that one use (a `SmeltFromUnknown` recovery) cannot be
            // told from the list itself; element VALUES that are not lists
            // cross whole, as every bare `T` does.
            let is_list_local = |local: LocalId| {
                local_ty(local).is_some_and(|ty| {
                    let list = smelt_hir::type_normalize::peel_optional(&self.mir.types, ty).0;
                    matches!(self.mir.types.get(list), Some(Type::List(_)))
                })
            };
            let unshared = |root: LocalId| {
                let mut worklist = vec![root];
                let mut visited: HashSet<LocalId> = HashSet::new();
                while let Some(local) = worklist.pop() {
                    if !visited.insert(local) {
                        continue;
                    }
                    if !fresh_defs.get(&local).copied().unwrap_or(false)
                        || whole_reads.get(&local).copied().unwrap_or(0) > 1
                    {
                        return false;
                    }
                    for operand in stored_into.get(&local).into_iter().flatten() {
                        if let Some(element) = whole_local(operand)
                            && is_list_local(element)
                        {
                            worklist.push(element);
                        }
                    }
                }
                true
            };
            // A whole read of an erased container at a site that also carries
            // an own `T` (its destination, or another operand) may recover it
            // into a `T`-container.
            let recovers_shared = |operands: &[Operand], dest: Option<LocalId>| {
                // A recovered copy only ever copied again (`Array.from` of it)
                // or measured is never observed as a buffer of its own.
                if let Some(copy) = dest
                    && dest_is_local_copy(copy)
                    && !handed_on.contains(&copy)
                {
                    return false;
                }
                let involves_own = dest.and_then(local_ty).is_some_and(mentions_own)
                    || operands
                        .iter()
                        .any(|operand| operand_ty(operand).is_some_and(mentions_own));
                involves_own
                    && operands.iter().any(|operand| {
                        let (Operand::Copy(Place::Local(local))
                        | Operand::Move(Place::Local(local))) = operand
                        else {
                            return false;
                        };
                        erased_container(*local) && !unshared(*local)
                    })
            };
            for block in blocks {
                if let Some(terminator) = &block.terminator {
                    let mut operands: Vec<Operand> = Vec::new();
                    terminator.reads(|operand| operands.push(operand.clone()));
                    let dest = terminator.defs();
                    if !matches!(terminator, Terminator::Return(_))
                        && recovers_shared(&operands, dest)
                    {
                        return Ok(false);
                    }
                }
                for statement in &block.statements {
                    let Statement::Assign { dest, value } = statement else {
                        continue;
                    };
                    // A rvalue minting a fresh list (`Array.from`, a spread
                    // copy) copies in JavaScript too, so recovering into its
                    // result hides nothing.
                    // A whole erased value (`unknown`, `any`) read into a
                    // structure mentioning an own `T` (`x as T[]`, an object
                    // `as Matcher<T>`) is rebuilt by `SmeltFromUnknown`; only
                    // a local copy nothing hands on cannot tell.
                    if let Some(dest_ty) = local_ty(*dest)
                        && own_container(dest_ty)
                        && !matches!(
                            value,
                            Rvalue::Len { .. }
                                | Rvalue::FunctionName { .. }
                                | Rvalue::Closure { .. }
                        )
                        && !smelt_mir::rvalue_mints_fresh_list(value)
                        && handed_on.contains(dest)
                    {
                        let mut recovers_whole = false;
                        value.reads(|operand| {
                            recovers_whole |=
                                whole_local(operand).and_then(local_ty).is_some_and(|ty| {
                                    crate::generic_lifting::type_is_erased_whole(self.mir, ty)
                                });
                        });
                        if recovers_whole {
                            return Ok(false);
                        }
                    }
                    if !matches!(
                        value,
                        Rvalue::Len { .. } | Rvalue::FunctionName { .. } | Rvalue::Closure { .. }
                    ) && !smelt_mir::rvalue_mints_fresh_list(value)
                    {
                        let mut operands: Vec<Operand> = Vec::new();
                        value.reads(|operand| operands.push(operand.clone()));
                        // A push writes its item into the list, exactly as the
                        // element store `list[i] = item` does (a projected
                        // write, never judged here): the list is mutated in
                        // place, not read into a `T`-container.
                        if let Rvalue::ListPush { list, .. } = value {
                            operands.retain(|operand| operand != list);
                        }
                        if recovers_shared(&operands, Some(*dest)) {
                            return Ok(false);
                        }
                    }
                    if let Rvalue::Closure { id, .. } = value
                        && seen.insert(*id)
                        && let Some(closure) = self
                            .mir
                            .closures
                            .iter()
                            .find(|candidate| candidate.id == *id)
                    {
                        pending.push((&closure.locals, &closure.blocks, BodyOwner::Closure(*id)));
                    }
                    let Some(dest_ty) = local_ty(*dest) else {
                        continue;
                    };
                    if matches!(value, Rvalue::Use(Operand::Const(Constant::None)))
                        && null_into_own_optional(dest_ty)
                    {
                        return Ok(false);
                    }
                    if let Rvalue::Use(operand) = value
                        && let Some(source) = operand_ty(operand)
                        && let Some(Type::Optional(inner, _)) = self.mir.types.get(source)
                        && *inner == dest_ty
                        && matches!(self.mir.types.get(dest_ty), Some(Type::TypeParam { .. }))
                        && mentions_own(dest_ty)
                        && operand.local().is_none_or(|local| {
                            self.context.asserts_optional(self.mir, owner, local)
                        })
                    {
                        return Ok(false);
                    }
                    // A length or a closure capture reads the container
                    // itself, never converting it.
                    if matches!(
                        value,
                        Rvalue::Len { .. } | Rvalue::FunctionName { .. } | Rvalue::Closure { .. }
                    ) || !holds_carrier(dest_ty)
                        || mentions_own(dest_ty)
                    {
                        continue;
                    }
                    let mut copies = false;
                    value.reads(|operand| {
                        copies |= operand_ty(operand).is_some_and(own_container);
                    });
                    if copies {
                        return Ok(false);
                    }
                }
                match &block.terminator {
                    Some(Terminator::Return(Operand::Const(Constant::None)))
                        if top_level && null_into_own_optional(return_ty) =>
                    {
                        return Ok(false);
                    }
                    Some(Terminator::Return(operand))
                        if top_level
                            && return_erases
                            && operand_ty(operand).is_some_and(own_container) =>
                    {
                        return Ok(false);
                    }
                    // The reverse: an erased value returned at a return type
                    // that structures an own `T` is rebuilt for the caller, who
                    // no longer shares it with whatever else holds it.
                    Some(Terminator::Return(operand))
                        if top_level
                            && return_structures_own
                            && operand_ty(operand).is_some_and(holds_carrier)
                            && !whole_local(operand).is_some_and(unshared) =>
                    {
                        return Ok(false);
                    }
                    Some(Terminator::Call {
                        callee: Callee::Static(callee),
                        args,
                        dest,
                        ..
                    }) => {
                        let Some(callee_fn) = usize::try_from(callee.0)
                            .ok()
                            .and_then(|index| self.mir.functions.get(index))
                        else {
                            continue;
                        };
                        // A generic callee is instantiated at this site unless
                        // the site demotes (a packed rest, an unpinned
                        // parameter), which passes erased values exactly as an
                        // erased callee takes them.
                        if self.callee_emits_generics(*callee)
                            && self
                                .static_call_monomorphization(
                                    callee_fn,
                                    args,
                                    self.local_decl(*dest).ok().map(|local| local.ty),
                                )?
                                .is_some()
                        {
                            continue;
                        }
                        let read_only = self.context.read_only_arguments(self.mir);
                        for (index, (arg, param)) in args.iter().zip(&callee_fn.params).enumerate()
                        {
                            let Some(param_ty) = usize::try_from(param.0)
                                .ok()
                                .and_then(|slot| callee_fn.locals.get(slot))
                                .map(|decl| decl.ty)
                            else {
                                continue;
                            };
                            let erases = holds_carrier(param_ty)
                                || callee_fn.type_params.iter().any(|type_param| {
                                    crate::generic_bindings::type_param_occurs(
                                        self.mir,
                                        param_ty,
                                        type_param.name,
                                    )
                                });
                            // A callee that only reads the argument (keeps no
                            // handle, never writes through it) cannot tell the
                            // list from its identity-keeping erased copy.
                            // The copy is unobservable when nothing else names
                            // the list, when the callee only reads it, or when
                            // the callee hands it back only as its result and
                            // that result goes nowhere that could keep or
                            // change it (`headToolkit(toArray(arr))`).
                            let unobservable = whole_local(arg).is_some_and(unshared)
                                || read_only.argument_is_read_only(*callee, index, args.len())
                                || (read_only.argument_only_returned_unmutated(
                                    *callee,
                                    index,
                                    args.len(),
                                ) && !handed_on.contains(dest));
                            if erases && operand_ty(arg).is_some_and(own_container) && !unobservable
                            {
                                return Ok(false);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        Ok(true)
    }
}

/// Whether a value of type `ty` crosses the erased seam whole, rebuilding no
/// structure around a type parameter: `unknown`, a type parameter, an
/// optional of either, or a union each of whose arms is one of those or a
/// scalar (`T | string`, `T | number | null`).
///
/// A bare `T` crosses through `IntoSmeltUnknown` / `SmeltFromUnknown` as
/// itself. A union of such arms is a generic enum (`SmeltUnionN<T>`) whose
/// recovery from the carrier picks one arm by the value's run-time tag and
/// recovers that arm whole: the `T` arm as a bare `T`, a scalar arm by value
/// (it has no identity a copy could lose). A container of `T` (`T[]`,
/// `Box<T>`) or a union holding one is rebuilt element by element, which is
/// a snapshot of the object, not the object.
fn whole_erased_slot(mir: &Mir, ty: TypeId) -> bool {
    let payload = smelt_hir::type_normalize::peel_optional(&mir.types, ty).0;
    match mir.types.get(payload) {
        Some(Type::Unknown | Type::TypeParam { .. }) => true,
        Some(Type::Union(members)) => members.iter().all(|member| {
            whole_erased_slot(mir, *member)
                || matches!(
                    mir.types.get(*member),
                    Some(
                        Type::Bool
                            | Type::Int
                            | Type::PyInt
                            | Type::Float
                            | Type::FixedInt(_)
                            | Type::BigInt
                            | Type::String
                            | Type::PyStr
                            | Type::Symbol
                            | Type::PropKey
                            | Type::None(_)
                            | Type::Never
                    )
                )
        }),
        _ => false,
    }
}

/// The generic-lifting gate, answered from the context's own tables.
impl EmitContext {
    /// Keep why the trials of the fixed point that just ended demoted each
    /// function, replacing what an earlier fixed point recorded.
    pub(super) fn record_trial_demotions(
        &self,
        converged: bool,
        trials: &HashMap<FuncId, TrialOutcome>,
    ) {
        let by_trial = trials
            .iter()
            .filter_map(|(id, outcome)| Some((*id, outcome.demotion?)))
            .collect();
        self.generic_demotions.replace(GenericDemotions {
            converged,
            by_trial,
        });
    }

    /// The type parameters of `function` that lift to real Rust generics
    /// (see [`crate::generic_lifting::liftable_type_params`]).
    pub(crate) fn liftable_type_params(
        &self,
        mir: &Mir,
        function: &MirFunction,
    ) -> HashSet<Symbol> {
        crate::generic_lifting::liftable_type_params(
            mir,
            function,
            &self.owned_callback_params,
            &self.bound_traits,
            &self.type_param_elision,
            &self.erased_arguments,
        )
    }

    /// Whether the lift of `lifted` is judged per parameter by MIR opacity
    /// rather than by the body-cleanliness trial (see
    /// [`crate::generic_lifting::lift_judged_by_mir_opacity`]).
    pub(crate) fn lift_judged_by_mir_opacity(
        &self,
        mir: &Mir,
        function: &MirFunction,
        lifted: &HashSet<Symbol>,
    ) -> bool {
        crate::generic_lifting::lift_judged_by_mir_opacity(
            mir,
            function,
            &self.owned_callback_params,
            &self.type_param_elision,
            lifted,
        )
    }

    /// Why `name` of `function` does not lift (see
    /// [`crate::generic_lifting::type_param_refusal`]).
    pub(crate) fn type_param_refusal(
        &self,
        mir: &Mir,
        function: &MirFunction,
        name: Symbol,
    ) -> Option<&'static str> {
        crate::generic_lifting::type_param_refusal(
            mir,
            function,
            &self.owned_callback_params,
            &self.bound_traits,
            &self.type_param_elision,
            &self.erased_arguments,
            name,
        )
    }

    /// Whether `function` declares any real Rust generic of its own (see
    /// [`crate::generic_lifting::function_emits_rust_generics`]).
    pub(crate) fn function_emits_rust_generics(&self, mir: &Mir, function: &MirFunction) -> bool {
        crate::generic_lifting::function_emits_rust_generics(
            mir,
            function,
            &self.owned_callback_params,
            &self.bound_traits,
            &self.type_param_elision,
            &self.erased_arguments,
        )
    }

    /// The generated `F{n}` generic of each borrowed callback parameter of
    /// `function` (see [`crate::generic_lifting::callback_generic_params`]).
    pub(crate) fn callback_generic_params(
        &self,
        mir: &Mir,
        function: &MirFunction,
    ) -> Result<Vec<(LocalId, String)>, EmitError> {
        crate::generic_lifting::callback_generic_params(
            mir,
            function,
            &self.owned_callback_params,
            &self.bound_traits,
            &self.type_param_elision,
            &self.erased_arguments,
            &self.names,
        )
    }

    /// The `<..>` entries `function` declares for its lifted type parameters,
    /// each with the bounds a generated type parameter carries in this crate
    /// (see [`crate::generic_lifting::function_impl_generics_list`]).
    pub(crate) fn function_impl_generics_list(
        &self,
        mir: &Mir,
        function: &MirFunction,
    ) -> Result<Vec<String>, EmitError> {
        crate::generic_lifting::function_impl_generics_list(
            mir,
            function,
            &self.owned_callback_params,
            &self.bound_traits,
            &self.type_param_elision,
            &self.erased_arguments,
            crate::classes::generated_type_param_bounds(&self.demand),
            &self.map_key_bounds,
        )
    }

    /// Whether `function` owns the callback held in its parameter `local`
    /// (the ownership fixpoint, `compute_owned_callback_params`).
    pub(crate) fn owns_callback_param(&self, function: FuncId, local: LocalId) -> bool {
        self.owned_callback_params.contains(&(function, local))
    }
}
