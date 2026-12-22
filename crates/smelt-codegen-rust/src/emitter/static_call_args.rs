//! The static-call argument ladder, as a total function.
//!
//! Emitting one argument of a direct (`Callee::Static`) call is a choice between
//! eight mutually exclusive outcomes. Precedence between them must be explicit,
//! not encoded by the source order of a chain of branches, where a later branch
//! can silently claim an argument an earlier branch owns.
//!
//! This module makes the ladder total. [`StaticArgumentKind`] names every
//! outcome, [`FunctionEmitter::classify_static_call_argument`] is the ONE place
//! that decides which one applies, and
//! [`FunctionEmitter::render_static_call_argument`] dispatches through an
//! exhaustive `match` with no wildcard arm, so a seventh renderer added later
//! cannot be bolted on at the wrong rung: it must become a variant, must be
//! given a documented position in the classifier, and must be handled at every
//! dispatch site or the crate does not compile.
//!
//! The classifier evaluates its predicates strictly in precedence order and
//! short-circuits, which matters for cost as well as for meaning:
//! [`FunctionEmitter::argument_renders_alike_across_call`] (the demoting-erased
//! predicate) *renders types* to compare their spellings, so it must never be
//! reached for an argument an earlier rung would have claimed. Every other
//! predicate is pure apart from returning `Result`, so classifying in this order
//! reaches the same decision at the same cost as the original chain.
//!
//! There is a SECOND, shorter argument ladder in the same emitter: the
//! rest-parameter pre-pass in [`super::call`], which renders the fixed arguments
//! that precede a trailing erased-list parameter. It has only three rungs
//! (borrowed callback, mutable reference, value) and deliberately lacks the
//! callee-generic, monomorphization-passthrough and demoting-erased rungs, so it
//! is NOT the same function and cannot share this classifier without changing
//! emitted bytes.
//!
//! And a THIRD: `call::static_call_mut_list_adapter`, the convert-in-place
//! adapter, recognisable by the `smelt_mut_call_result` wrapper it emits. It
//! intercepts most `&mut` LIST arguments before this classifier is ever reached
//! and carries its own argument loop and its own unifier
//! (`mut_list_adapter_arg`). It is easy to miss precisely because it runs
//! earlier: a precedence test written without accounting for it passes under
//! reversed precedence, because the adapter — not this ladder — emitted the
//! call. `static_call_arg_precedence_tests` documents how its fixtures make the
//! adapter decline so the contested argument actually reaches this classifier.
//!
//! Two untotalized ladders remain, then, not one. Neither can share this
//! classifier byte-inertly; both are named here so the next person does not
//! have to rediscover them.

use super::call_generics::CallMonomorphization;
use super::*;
use crate::generic_bindings::{CalleeTypeParamBindings, substitution_matches};
use crate::type_substitution::TypeSubstitution;

/// The single outcome that renders one argument of a static call.
///
/// The variants are listed in PRECEDENCE order: when an argument satisfies the
/// conditions of more than one, the earliest variant wins, and each variant's
/// docstring says why it outranks the ones below it. Reversing any two of them
/// is a miscompile, not a style change.
pub(super) enum StaticArgumentKind<'arg> {
    /// 1. A surplus trailing argument: the callee has no parameter at this
    ///    position and no rest parameter absorbs it.
    ///
    /// Outranks everything below because there is no target type at all, and
    /// every lower rung is a statement *about* the target type. This is the one
    /// variant that renders NOTHING: JavaScript ignores surplus positional
    /// arguments, and the operand has already been evaluated into a temporary
    /// before the call, so its side effects survive without being forwarded.
    Surplus,
    /// 2. The target is one of the callee's own free type parameters (`x: T` of
    ///    `function identity<T>(x: T)`).
    ///
    /// Outranks the rungs below because a bare `T` target is not a type to
    /// coerce toward: Rust binds `T` *from* this argument. Coercing would erase
    /// the argument and pin `T = SmeltUnknown`. It cannot conflict with the
    /// borrowed-callback rung below it — that rung claims only `Type::Function`
    /// targets, and a bare `Type::TypeParam` target is not one.
    CalleeGeneric {
        /// The callee's declared parameter type (a bare `Type::TypeParam`).
        target_ty: TypeId,
    },
    /// 3. A borrowed callback parameter: a `Type::Function` target the callee
    ///    does not require by value.
    ///
    /// Outranks the monomorphization passthrough (rung 5), and the order is
    /// load-bearing — it is the first shipped defect this module exists to make
    /// unrepeatable. Once a callback-bearing callee can emit real generics, a
    /// pinned call site satisfies `substitution_matches` for an `Fn(T)` target
    /// too, so the passthrough would claim the callback and render it as an
    /// owned `Rc<closure>` value against a `&dyn Fn` parameter (`E0308`). The
    /// passthrough exists for value parameters; this rung owns EVERY borrowed
    /// callback, pinned or not.
    BorrowedCallback {
        /// The callee's declared parameter type (a `Type::Function`).
        target_ty: TypeId,
    },
    /// 4. A `&mut` value parameter: the callee mutates it through a mutable
    ///    reference, so a reference must be passed, not a value.
    ///
    /// Also outranks the monomorphization passthrough, and for the same reason —
    /// the second shipped defect. A parameter can be BOTH a monomorphizing
    /// composite (`xs: T[]` -> `SmeltList<T>`) and in `mutable_params`; the
    /// passthrough would claim it and render it by value against a
    /// `&mut SmeltList<f64>` parameter (`E0308`). The two rungs that need a
    /// specific *reference* form run first; the passthrough takes what is left.
    MutableReference {
        /// The target with this call site's bindings applied, NOT the declared
        /// type. A monomorphizing site instantiates `&mut SmeltList<T>` as
        /// `&mut SmeltList<f64>`, so rendering against the declared
        /// `SmeltList<T>` would erase every element and hand the callee a
        /// `Vec<SmeltUnknown>` where it declared `Vec<f64>` (`E0308`). Falls
        /// back to the declared type at a site that did not monomorphize.
        substituted_target_ty: TypeId,
        /// Whether `substituted_target_ty` is the CALLER-side instantiation
        /// (this call site's bindings applied) rather than the callee's
        /// declared type. Type-parameter symbols belong to their declaring
        /// function, so a lifted caller forwarding its own `T` binds the
        /// callee's `T` to the caller's: the substituted target spells the
        /// caller's `T` and is compared in the caller's scope, not the callee's.
        caller_side: bool,
    },
    /// 4b. An OWNED callback parameter (`Rc<dyn Fn(&T) -> ..>`, stored or
    ///     held across an `await`), or an optional one (`Option<Rc<..>>`), that mentions one of the callee's own
    ///     generics, at a call site that pinned them.
    ///
    /// The callee carries `T` in its owned slot
    /// (`generic_lifting::owned_callback_param_is_liftable`), so the argument
    /// is adapted to the slot INSTANTIATED at this call site
    /// (`Rc<dyn Fn(&f64) -> ..>`), rendered in the caller's scope. The terminal
    /// rung would adapt it to the declared `Fn(&T)` in the callee's scope, where
    /// `T` is not spellable and erases (`Fn(&SmeltUnknown)`, E0631).
    OwnedGenericCallback {
        /// The callee's declared callback type (`Fn(&T)`), whose ABI the
        /// emitted slot keeps.
        declared_target_ty: TypeId,
        /// The same type with this call site's bindings applied.
        substituted_target_ty: TypeId,
    },
    /// 5. A composite VALUE parameter that mentions one of the callee's own
    ///    generics (`arr: T[]` -> `SmeltList<T>`), instantiated at this call
    ///    site to the concrete argument shape.
    ///
    /// Rendered at the argument's OWN concrete type (`SmeltList<f64>`) so Rust
    /// binds `T = f64` from it; coercing to the declared `SmeltList<T>` would
    /// erase every element and clash with the monomorphization (`E0308`).
    /// Outranks the two rungs below because it is the more specific statement:
    /// they describe what to do with a target the call site did NOT pin.
    /// `substitution_matches` is the whole test — for a target mentioning no
    /// type parameter it degenerates to `source == target`, which the
    /// classifier's own `source_ty != target_ty` guard already excluded.
    MonomorphizingPassthrough {
        /// The argument's own type, which is what it renders at.
        source_ty: TypeId,
    },
    /// 5b. An optional VALUE parameter that mentions one of the callee's own
    ///     generics (`other?: T`), at a call site that pinned them, given an
    ///     argument that is not that optional already: a present value or a
    ///     bare absent one.
    ///
    /// Rendered at the instantiated optional (`Some(4.0)`, `None`) in the
    /// caller's scope; the terminal rung would erase it at the declared
    /// `Option<T>`. Below rung 5, which passes an exact optional through.
    OptionalGeneric {
        /// The callee's declared optional type (`Option<T>`).
        declared_target_ty: TypeId,
        /// The declared optional with this call site's bindings applied.
        substituted_target_ty: TypeId,
    },
    /// 6. An argument whose source and target are the same `TypeId` but whose
    ///    two SIDES render as different Rust types.
    ///
    /// MIR type identity is not Rust type identity: [`smelt_hir::Symbol`] is
    /// name-interned, so a *lifted* caller's `SmeltList<T>` local and a
    /// *demoted* callee's declared `T[]` parameter are one `TypeId` rendering as
    /// `SmeltList<T>` and `SmeltList<SmeltUnknown>` (`E0308`). Outranks the
    /// terminal rung because the terminal rung's `value_at_type` passes an
    /// argument straight through whenever the two `TypeId`s are equal, which is
    /// precisely the case that is wrong here. Its predicate,
    /// [`FunctionEmitter::argument_renders_alike_across_call`], renders types to
    /// compare them, so the classifier must reach it only after rungs 1-5 have
    /// declined.
    DemotingErased {
        /// The caller-side place, which the demotion signal is spelled from.
        place: &'arg Place,
        /// The argument's own type, equal to the target's `TypeId`.
        source_ty: TypeId,
    },
    /// 7a. An erased-function source handed to a target that will not accept
    ///     one, which is emitted as the target's default value.
    ///
    /// The terminal rung's first half. It is below everything above it because
    /// every rung above it describes a target that CAN receive this argument;
    /// this one is the admission that no value of the source can be spelled at
    /// the target.
    ErasedFunctionDefault {
        /// The callee's declared parameter type, whose default value is emitted.
        target_ty: TypeId,
    },
    /// 7b. The ordinary case: coerce the argument to the callee's declared
    ///     parameter type.
    ///
    /// The terminal rung's second half and the ladder's default outcome. Every
    /// variant above it is an exception to it.
    Coerced {
        /// The callee's declared parameter type, which the argument coerces to.
        target_ty: TypeId,
    },
}

impl FunctionEmitter<'_> {
    /// Classify one argument of a static call into the single kind that renders
    /// it.
    ///
    /// This is the ladder. The rungs are tested in [`StaticArgumentKind`]'s
    /// declaration order and the first match wins; see each variant's docstring
    /// for why it outranks the rungs below it. `target_ty` is `None` for a
    /// surplus trailing argument, `param` is the callee's `LocalId` for this
    /// position when it has one, and `callee_bindings` is this call site's
    /// monomorphization (`None` when the site did not pin the callee).
    ///
    /// Predicates are evaluated lazily in rung order: nothing an earlier rung
    /// would have claimed pays for a later rung's predicate. That is a
    /// correctness-neutral cost property for the pure predicates, and a real
    /// cost property for rung 6, whose predicate renders types.
    pub(super) fn classify_static_call_argument<'arg>(
        &self,
        function: &MirFunction,
        index: usize,
        arg: &'arg Operand,
        param: Option<LocalId>,
        target_ty: Option<TypeId>,
        free_function_type_params: &HashSet<Symbol>,
        callee_bindings: Option<&CalleeTypeParamBindings>,
    ) -> Result<StaticArgumentKind<'arg>, EmitError> {
        // Rung 1: extra trailing argument beyond the callee's fixed arity (no
        // rest parameter absorbs it). `tsc` only admits this shape when the
        // callee is erased/`any`-typed, so a genuine over-application is already
        // rejected upstream.
        let Some(target_ty) = target_ty else {
            return Ok(StaticArgumentKind::Surplus);
        };
        // Rung 2: a concrete argument bound to one of the callee's own generic
        // type parameters (`identity(3)` against `x: T`).
        if matches!(
            self.mir.types.get(target_ty),
            Some(Type::TypeParam { name })
                if free_function_type_params.contains(name)
        ) {
            return Ok(StaticArgumentKind::CalleeGeneric { target_ty });
        }
        // Rung 3: a borrowed callback parameter, which the borrowed-callback
        // renderer reborrows as `&dyn Fn(..)` while resolving the callee's type
        // parameters through this call site's bindings.
        if matches!(self.mir.types.get(target_ty), Some(Type::Function(_)))
            && param.is_some_and(|target_param| {
                !self
                    .function_parameter_requires_owned_in(function, target_param)
                    .unwrap_or(false)
            })
        {
            return Ok(StaticArgumentKind::BorrowedCallback { target_ty });
        }
        // Seam 4 (`emitter::seam_assertions`): reaching here means the
        // borrowed-callback rung declined this argument, so one of the
        // value-shaped rungs below will claim it. A parameter the callee
        // declares behind an `F{n}` bound cannot survive that.
        #[cfg(debug_assertions)]
        self.debug_assert_callback_generic_arg_is_borrowed(function, index, param, target_ty);
        #[cfg(not(debug_assertions))]
        let _ = index;
        // Rung 4: a `&mut` value parameter, rendered against the SUBSTITUTED
        // target so a monomorphizing site does not erase its elements.
        if param.is_some_and(|target_param| {
            self.parameter_needs_mutable_reference_in(function, target_param)
        }) {
            let substituted = callee_bindings.and_then(|bindings| {
                crate::generic_bindings::substituted_type_id(self.mir, target_ty, bindings)
            });
            return Ok(StaticArgumentKind::MutableReference {
                substituted_target_ty: substituted.unwrap_or(target_ty),
                caller_side: substituted.is_some(),
            });
        }
        // Rung 4b: an owned callback carrying the callee's own generics.
        let target_payload = smelt_hir::type_normalize::peel_optional(&self.mir.types, target_ty).0;
        if matches!(self.mir.types.get(target_payload), Some(Type::Function(_)))
            && free_function_type_params
                .iter()
                .any(|name| crate::generic_bindings::type_param_occurs(self.mir, target_ty, *name))
            // The instantiated slot is interned here when no earlier phase
            // had a reason to (`(x: T, i: number) => Promise<R>` at `T =
            // string, R = number`): it is the type the argument is adapted to.
            // Failing closed instead passed the callback through unadapted
            // (rung 5), where a shorter or `async` callback does not fit the
            // slot (E0593).
            && let Some(substituted) = callee_bindings.and_then(|bindings| {
                crate::generic_bindings::substituted_type_id_interning(
                    self.mir, target_ty, bindings,
                )
            })
        {
            return Ok(StaticArgumentKind::OwnedGenericCallback {
                declared_target_ty: target_ty,
                substituted_target_ty: substituted,
            });
        }
        let source_ty = self.operand_ty(arg)?;
        // Rung 5: a composite value parameter this call site monomorphizes at
        // the concrete argument shape.
        if let Some(bindings) = callee_bindings
            && source_ty != target_ty
            && substitution_matches(self.mir, target_ty, source_ty, bindings)
        {
            return Ok(StaticArgumentKind::MonomorphizingPassthrough { source_ty });
        }
        // Rung 5b: an optional value parameter at a pinned call site.
        if matches!(self.mir.types.get(target_ty), Some(Type::Optional(..)))
            && free_function_type_params
                .iter()
                .any(|name| crate::generic_bindings::type_param_occurs(self.mir, target_ty, *name))
            && let Some(substituted_target_ty) = callee_bindings.and_then(|bindings| {
                crate::generic_bindings::substituted_type_id_interning(
                    self.mir, target_ty, bindings,
                )
            })
        {
            return Ok(StaticArgumentKind::OptionalGeneric {
                declared_target_ty: target_ty,
                substituted_target_ty,
            });
        }
        // Rung 6: the caller's and the callee's renderings of one shared
        // `TypeId` disagree, so emit the demotion signal instead of a
        // pass-through the caller's body-cleanliness trial would never see.
        if source_ty == target_ty
            && let Operand::Copy(place) | Operand::Move(place) = arg
            && !self.argument_renders_alike_across_call(
                source_ty,
                target_ty,
                Some(free_function_type_params),
            )?
        {
            return Ok(StaticArgumentKind::DemotingErased { place, source_ty });
        }
        // Rung 7: the terminal split.
        if matches!(self.mir.types.get(source_ty), Some(Type::Function(_)))
            && !self.type_accepts_erased_function(target_ty)
        {
            return Ok(StaticArgumentKind::ErasedFunctionDefault { target_ty });
        }
        Ok(StaticArgumentKind::Coerced { target_ty })
    }

    /// Render one classified static-call argument into `rendered_args`.
    ///
    /// The `match` is exhaustive and has NO wildcard arm on purpose: a wildcard
    /// would reintroduce the silent fallthrough this module exists to remove, by
    /// letting a newly added [`StaticArgumentKind`] variant be rendered by
    /// whichever branch happened to catch it.
    ///
    /// Note that this pushes ZERO strings for [`StaticArgumentKind::Surplus`],
    /// so the number of rendered arguments is not in general the number of
    /// classified ones.
    pub(super) fn render_static_call_argument(
        &self,
        kind: StaticArgumentKind<'_>,
        function: &MirFunction,
        arg: &Operand,
        free_function_type_params: &HashSet<Symbol>,
        callee_bindings: Option<&CalleeTypeParamBindings>,
        rendered_args: &mut Vec<String>,
    ) -> Result<(), EmitError> {
        match kind {
            StaticArgumentKind::Surplus => {}
            // A site that monomorphized binds `T` from this argument. A site
            // that demoted instantiates the callee at `T = SmeltUnknown` in
            // every other position (callback adapters, the call's own type),
            // so the argument erases too: passing it concrete pinned `T` to
            // its own type against an adapter built for the erased `T`
            // (radash `iterate(n, acc => acc + i, 0)`, E0308). An argument
            // that is already erased, or a type parameter forwarded from the
            // caller (`repeat(x, n - 1)` inside `repeat<T>`), passes through as
            // before: it pins no concrete type.
            StaticArgumentKind::CalleeGeneric { .. }
                if callee_bindings.is_none()
                    && !crate::generic_bindings::actual_type_is_erased(
                        self.mir,
                        self.operand_ty(arg)?,
                        &|name| self.is_union_arm_param(name),
                    ) =>
            {
                rendered_args.push(self.erase(arg)?.into_string());
            }
            StaticArgumentKind::CalleeGeneric { target_ty } => {
                rendered_args.push(
                    self.callee_generic_argument_expr(
                        arg,
                        function,
                        target_ty,
                        free_function_type_params,
                    )?
                    .into_string(),
                );
            }
            StaticArgumentKind::BorrowedCallback { target_ty } => {
                rendered_args.push(
                    self.borrowed_function_argument_expr(arg, target_ty, callee_bindings)?
                        .into_string(),
                );
            }
            StaticArgumentKind::MutableReference {
                substituted_target_ty,
                caller_side,
            } => {
                // A caller-side target names the caller's type parameters
                // (`heapify`'s `T[]` with its `T` bound to the lifted caller's
                // `T`). Rendered under the callee's emission scope those are
                // not spellable and erase, which reported a spurious
                // `SmeltList<T>` vs `SmeltList<SmeltUnknown>` mismatch and
                // demoted every lifted caller that forwards a mutable list to a
                // lifted callee.
                let caller_scope;
                let scope = if caller_side {
                    caller_scope = self.current_function_type_params();
                    &caller_scope
                } else {
                    free_function_type_params
                };
                rendered_args.push(
                    self.mutable_reference_argument_expr(arg, substituted_target_ty, Some(scope))?
                        .into_string(),
                );
            }
            StaticArgumentKind::OwnedGenericCallback {
                declared_target_ty,
                substituted_target_ty,
            }
            | StaticArgumentKind::OptionalGeneric {
                declared_target_ty,
                substituted_target_ty,
            } => {
                let rendered = self.owned_callback_at_instance(
                    arg,
                    declared_target_ty,
                    substituted_target_ty,
                    callee_bindings,
                )?;
                rendered_args.push(rendered.into_string());
            }
            StaticArgumentKind::MonomorphizingPassthrough { source_ty } => {
                rendered_args.push(self.value_at_type(arg, source_ty)?.into_string());
            }
            StaticArgumentKind::DemotingErased { place, source_ty } => {
                rendered_args.push(
                    self.demoting_erased_argument_expr(place, source_ty)?
                        .into_string(),
                );
            }
            // A record target the function's own `name`/`length` can fill is
            // built from them; any other target keeps its default.
            StaticArgumentKind::ErasedFunctionDefault { target_ty } => {
                let source_ty = self.operand_ty(arg)?;
                let value = match self.function_record_expr(Some(arg), source_ty, target_ty)? {
                    Some(record) => record,
                    None => self.default_value(target_ty)?,
                };
                rendered_args.push(value.into_string());
            }
            StaticArgumentKind::Coerced { target_ty } => {
                // The target is the CALLEE's declared parameter type, so the
                // render scope is the seam's intersection rather than the
                // caller's own lexical scope (H42).
                rendered_args.push(
                    self.value_at_type_in(
                        arg,
                        target_ty,
                        &self.callee_parameter_render_scope(function),
                    )?
                    .into_string(),
                );
            }
        }
        Ok(())
    }

    /// The argument `arg` at an owned callback slot, required or optional,
    /// declared `declared_ty` and instantiated `substituted_ty` by this call.
    ///
    /// The value is adapted to the instantiated type, then bridged to the
    /// DECLARED slot ABI: a bare `T` parameter is passed by reference (`Fn(&T)`
    /// instantiates to `Fn(&f64)`), while the instantiated `Fn(f64)` alone
    /// would be by value (E0308). An optional slot bridges the callback inside
    /// its `Some`.
    pub(super) fn owned_callback_at_instance(
        &self,
        arg: &Operand,
        declared_ty: TypeId,
        substituted_ty: TypeId,
        bindings: Option<&CalleeTypeParamBindings>,
    ) -> Result<RustExpr, EmitError> {
        let value = self.optional_argument_at(arg, declared_ty, substituted_ty, bindings)?;
        let (Some(instance), Operand::Copy(_) | Operand::Move(_)) = (bindings, arg) else {
            return Ok(value);
        };
        let caller_scope = self.current_function_type_params();
        let value_side = TypeSubstitution::lexical(&caller_scope);
        let slot = TypeSubstitution::lexical(&caller_scope).with_bindings(instance);
        self.optional_slot_abi_bridge(&value, (substituted_ty, &value_side), (declared_ty, &slot))
    }

    /// `arg` at a parameter declared `declared` and instantiated `target` by
    /// `bindings`, an absent constant at an optional one as
    /// [`Self::absent_argument`] spells it.
    fn optional_argument_at(
        &self,
        arg: &Operand,
        declared: TypeId,
        target: TypeId,
        bindings: Option<&CalleeTypeParamBindings>,
    ) -> Result<RustExpr, EmitError> {
        if let Operand::Const(constant) = arg
            && let Some(absence) = constant.absence(self.function.language)
            && matches!(self.mir.types.get(target), Some(Type::Optional(..)))
        {
            return self.absent_argument(declared, absence, bindings);
        }
        self.value_at_type(arg, target)
    }

    /// The value a call passes for an optional parameter it omits, when the
    /// declared type `target` spells type parameters the callee emits
    /// (`own`, bound by `pinned`; `class`, bound by the receiver). `None` when
    /// the parameter is required, spells none of them, or spells an `own` one
    /// at a call that leaves them erased: its default then names the erased
    /// type itself.
    pub(super) fn omitted_generic_argument(
        &self,
        target: TypeId,
        own: &HashSet<Symbol>,
        class: &HashSet<Symbol>,
        pinned: Option<&CallMonomorphization>,
    ) -> Result<Option<RustExpr>, EmitError> {
        let spells_own = self.type_mentions_any(target, own);
        if !matches!(self.mir.types.get(target), Some(Type::Optional(..)))
            || (spells_own && pinned.is_none())
            || !(spells_own || self.type_mentions_any(target, class))
        {
            return Ok(None);
        }
        self.absent_argument(
            target,
            smelt_hir::Absence::Undefined,
            pinned.map(|instance| &instance.bindings),
        )
        .map(Some)
    }

    /// The argument of a method's optional parameter that spells the method's
    /// own type parameters, at a call that pinned them; `None` for any other
    /// parameter or call.
    pub(super) fn optional_argument_at_pinned_call(
        &self,
        arg: &Operand,
        declared_ty: TypeId,
        pinned: Option<&CallMonomorphization>,
    ) -> Result<Option<RustExpr>, EmitError> {
        if !matches!(self.mir.types.get(declared_ty), Some(Type::Optional(..))) {
            return Ok(None);
        }
        let Some((bindings, substituted_ty)) = pinned.and_then(|instance| {
            crate::generic_bindings::substituted_type_id_interning(
                self.mir,
                declared_ty,
                &instance.bindings,
            )
            .filter(|substituted_ty| *substituted_ty != declared_ty)
            .map(|substituted_ty| (&instance.bindings, substituted_ty))
        }) else {
            return Ok(None);
        };
        self.owned_callback_at_instance(arg, declared_ty, substituted_ty, Some(bindings))
            .map(Some)
    }

    /// [`Self::slot_abi_bridge`] through the optional layers of a slot.
    fn optional_slot_abi_bridge(
        &self,
        value: &RustExpr,
        (from_ty, from_env): (TypeId, &TypeSubstitution<'_>),
        (to_ty, to_env): (TypeId, &TypeSubstitution<'_>),
    ) -> Result<RustExpr, EmitError> {
        let (Some(&Type::Optional(from_payload, _)), Some(&Type::Optional(to_payload, _))) =
            (self.mir.types.get(from_ty), self.mir.types.get(to_ty))
        else {
            // A callable already at the declared ABI (a caller's own `Fn(&T)`
            // handed on) is passed as it is.
            return if self.slot_abi_bridge_needed((from_ty, from_env), (to_ty, to_env))? {
                self.slot_abi_bridge(value, (from_ty, from_env), (to_ty, to_env))
            } else {
                Ok(value.clone())
            };
        };
        let callback = RustExpr::path("smelt_optional_callback");
        let bridged = self.optional_slot_abi_bridge(
            &callback,
            (from_payload, from_env),
            (to_payload, to_env),
        )?;
        if bridged == callback {
            return Ok(value.clone());
        }
        Ok(value.postfix(format!(
            ".map(|smelt_optional_callback| {})",
            bridged.delimited()
        )))
    }
}
