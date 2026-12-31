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
//! [`FunctionEmitter::argument_renders_alike_across_call`] (the erased-copy
//! predicate) *renders types* to compare their spellings, so it must never be
//! reached for an argument an earlier rung would have claimed. Every other
//! predicate is pure apart from returning `Result`, so classifying in this order
//! reaches the same decision at the same cost as the original chain.
//!
//! A member's arguments, a rest function's and a constructor's are decided by
//! their own shorter ladders ([`FunctionEmitter::decide_call_arguments`]), into
//! the same [`StaticArgumentKind`], so one function renders them all.
//!
//! One ladder is still outside: `mut_list_call::static_call_mut_list_adapter`,
//! the convert-in-place adapter, recognisable by the `smelt_mut_call_result`
//! wrapper it emits. It takes most `&mut` LIST arguments before this classifier
//! is reached and carries its own argument loop and its own unifier
//! (`mut_list_adapter_arg`). It is easy to miss because it runs earlier: a
//! precedence test written without accounting for it passes under reversed
//! precedence, because the adapter emitted the call, not this ladder.
//! `static_call_arg_precedence_tests` documents how its fixtures make the
//! adapter decline so the contested argument reaches this classifier.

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
#[derive(Clone)]
pub(super) enum StaticArgumentKind {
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
    ///
    /// A site that monomorphized binds `T` from this argument. A site that
    /// demoted instantiates the callee at `T = SmeltUnknown` in every other
    /// position (callback adapters, the call's own type), so the argument
    /// erases too ([`Self::Erased`]): passing it concrete pinned `T` to its own
    /// type against an adapter built for the erased `T` (radash `iterate(n, acc
    /// => acc + i, 0)`, E0308). An argument that is already erased, or a type
    /// parameter forwarded from the caller (`repeat(x, n - 1)` inside
    /// `repeat<T>`), passes through either way: it pins no concrete type.
    CalleeGeneric {
        /// The argument's own type, which is what it renders at.
        source_ty: TypeId,
    },
    /// 2b. An argument that crosses as the erased carrier: at a bare `T` of a
    ///     call that demoted, in a packed rest list, and at a class parameter
    ///     the receiver holds erased.
    Erased,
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
        /// The callback type the argument is adapted to (a `Type::Function`).
        target_ty: TypeId,
        /// Whether `target_ty` still spells the callee's type parameters, to be
        /// read through this call's bindings.
        under_bindings: bool,
    },
    /// 3a. A borrowed callback parameter that spells type parameters of the
    ///     receiver's class.
    MemberCallback {
        /// The callback type the member called emits.
        target_ty: TypeId,
        /// The type parameters `target_ty` spells, at this call.
        bindings: CalleeTypeParamBindings,
    },
    /// 3b. Callbacks a method's parameter holds behind an absence or in a list
    ///     (`FunctionEmitter::held_callbacks_kind`): adapted to the instantiated
    ///     type, then given the parameters the declaration borrows.
    HeldCallbacks {
        /// The parameter's declared type.
        declared_ty: TypeId,
        /// It with `bindings` applied.
        instantiated_ty: TypeId,
        /// The type parameters `declared_ty` spells, at this call.
        bindings: CalleeTypeParamBindings,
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
    ///     held across an `await`) that mentions one of the callee's own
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
    /// 5a. A parameter that is one of the callee's own generic unions (`Box<T> |
    ///     Record<string, T>`, `SmeltUnion12<T>`) at a call that pinned it.
    ///
    /// The enum at the bound arguments (`SmeltUnion12<f64>`) is the callee's, and
    /// no MIR type names it, so no rung that converts to a type can render it:
    /// the argument is wrapped arm by arm
    /// ([`FunctionEmitter::generic_union_argument_expr`]).
    GenericUnion {
        /// The union as the callee declares it.
        declared_ty: TypeId,
        /// The type arguments of the instance a constructor builds; `None` for
        /// the call's own.
        bindings: Option<CalleeTypeParamBindings>,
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
    ErasedCopy {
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
    /// A member's or a rest function's argument, at a type spelled in the
    /// caller's scope: the parameter with the receiver's, the call's or the
    /// argument's own bindings applied.
    AtType(TypeId),
    /// An argument past a member's parameters, rendered as it stands.
    AsIs,
    /// A callback for a class type parameter this argument (or, for a
    /// constructor, all of them together) binds.
    ClassCallback {
        /// The declared callback type, read through `bindings`.
        target_ty: TypeId,
        /// The class's type parameters at this call.
        bindings: CalleeTypeParamBindings,
    },
}

/// How a call's arguments are laid out in the emitted call.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ArgumentLayout {
    /// One Rust argument per parameter.
    Positional,
    /// The arguments from this index on are packed into one erased list, the
    /// callee's last parameter.
    TrailingRest(usize),
    /// Every argument is packed into the callee's only parameter.
    WholeRest,
}

/// How the arguments of one call cross into the callee.
#[derive(Clone)]
pub(super) struct CallArguments {
    /// How they are laid out.
    pub(super) layout: ArgumentLayout,
    /// How each one crosses, in source order. A method's receiver is not among
    /// them.
    pub(super) kinds: Vec<StaticArgumentKind>,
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
    fn classify_static_call_argument(
        &self,
        function: &MirFunction,
        index: usize,
        arg: &Operand,
        param: Option<LocalId>,
        target_ty: Option<TypeId>,
        free_function_type_params: &HashSet<Symbol>,
        callee_bindings: Option<&CalleeTypeParamBindings>,
    ) -> Result<StaticArgumentKind, EmitError> {
        // Rung 1: extra trailing argument beyond the callee's fixed arity (no
        // rest parameter absorbs it). `tsc` only admits this shape when the
        // callee is erased/`any`-typed, so a genuine over-application is already
        // rejected upstream.
        let Some(target_ty) = target_ty else {
            return Ok(StaticArgumentKind::Surplus);
        };
        // Rung 2: a concrete argument bound to one of the callee's own generic
        // type parameters (`identity(3)` against `x: T`).
        if let Some(Type::TypeParam { name }) = self.mir.types.get(target_ty)
            && free_function_type_params.contains(name)
        {
            let source_ty = self.operand_ty(arg)?;
            if let Some(crate::generic_bindings::TypeParamBinding::Concrete(bound)) =
                callee_bindings.and_then(|bindings| bindings.get(*name))
                && bound != source_ty
            {
                return Ok(StaticArgumentKind::AtType(bound));
            }
            // The caller's own type parameter is a type here like any other.
            let is_a_type =
                !crate::generic_bindings::actual_type_is_erased(self.mir, source_ty, self)
                    || matches!(self.mir.types.get(source_ty), Some(Type::TypeParam { name: own })
                        if self.current_function_type_params().contains(own));
            let pins_a_type = callee_bindings.is_none()
                && is_a_type
                && !self.argument_binds_itself(function, (index, *name), source_ty)?;
            return Ok(if pins_a_type {
                StaticArgumentKind::Erased
            } else {
                StaticArgumentKind::CalleeGeneric { source_ty }
            });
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
            return Ok(StaticArgumentKind::BorrowedCallback {
                target_ty,
                under_bindings: true,
            });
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
        // target so a monomorphizing site does not erase its elements. The
        // instance is interned here when the program writes it nowhere else
        // (`Record<string, number>` of a call that infers its argument).
        if param.is_some_and(|target_param| {
            self.parameter_needs_mutable_reference_in(function, target_param)
        }) {
            if let Some(bindings) = callee_bindings
                && let source_ty = self.operand_ty(arg)?
                && source_ty != target_ty
                && let Some(passed_ty) = self.passed_as_stored(target_ty, source_ty, bindings)
            {
                return Ok(StaticArgumentKind::MutableReference {
                    substituted_target_ty: passed_ty,
                    caller_side: true,
                });
            }
            return Ok(self.mutable_reference_kind(target_ty, callee_bindings));
        }
        // Rung 4b: an owned callback carrying the callee's own generics, or an
        // absence or a list that holds some.
        if let Some(substituted) = callee_bindings.and_then(|bindings| {
            self.instantiated_callback_slot(target_ty, free_function_type_params, bindings)
        }) {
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
        // The same for a type with a union in it, which no substitution names.
        if let Some(bindings) = callee_bindings
            && source_ty != target_ty
            && let Some(passed_ty) = self.passed_as_stored(target_ty, source_ty, bindings)
        {
            return Ok(StaticArgumentKind::MonomorphizingPassthrough {
                source_ty: passed_ty,
            });
        }
        // Rung 5a: a generic union of the callee, which only the call's bindings
        // name.
        if let Some(bindings) = callee_bindings
            && self.type_mentions_any(target_ty, free_function_type_params)
            && self.enters_generic_union(target_ty, source_ty, bindings)
        {
            return Ok(StaticArgumentKind::GenericUnion {
                declared_ty: target_ty,
                bindings: None,
            });
        }
        // Rung 5b for a record that names a type parameter the callee erases beside
        // one it keeps.
        if let Some(bindings) = callee_bindings
            && let Some(record) =
                self.record_with_erased_params(function, target_ty, source_ty, bindings)?
        {
            return Ok(StaticArgumentKind::AtType(record));
        }
        // Rung 5b: the same parameter where the argument is a value of another
        // type, which the call converts to the instantiated one.
        if let Some(bindings) = callee_bindings
            && self.type_mentions_any(target_ty, free_function_type_params)
            && let Some(bound) = crate::generic_bindings::substituted_type_id_interning(
                self.mir, target_ty, bindings,
            )
        {
            return Ok(StaticArgumentKind::AtType(bound));
        }
        // Rung 6: the caller's and the callee's renderings of one shared
        // `TypeId` disagree, so the argument is erased into a
        // copy, which the generic decision allowed here.
        if source_ty == target_ty
            && arg.place().is_some()
            && !self.argument_renders_alike_across_call(
                source_ty,
                target_ty,
                Some(free_function_type_params),
            )?
        {
            return Ok(StaticArgumentKind::ErasedCopy { source_ty });
        }
        // Rung 5a again, for a call that pins nothing: the enum's arms hold the
        // erased carrier at each of the callee's parameters.
        if callee_bindings.is_none()
            && source_ty != target_ty
            && self.mentions_own_type_params(function, target_ty)
            && self.enters_generic_union(target_ty, source_ty, &Self::erased_bindings(function))
        {
            return Ok(StaticArgumentKind::GenericUnion {
                declared_ty: target_ty,
                bindings: None,
            });
        }
        // Rung 6b: a record of the callee's own type parameters, which it erases, or
        // which this call erases (`store<unknown>(holder, "text")`): the caller's record
        // has the types its object was made with.
        if (callee_bindings.is_none()
            || !self.type_mentions_any(target_ty, free_function_type_params))
            && let Some(erased) = self.record_at_erased_params(function, (source_ty, target_ty))?
            && (self.record_in(source_ty) == self.flatten_optional_inner(source_ty)
                || self.keeps_the_record(arg, source_ty, erased))
        {
            return Ok(StaticArgumentKind::AtType(erased));
        }
        // Rung 7: the terminal split.
        if matches!(self.mir.types.get(source_ty), Some(Type::Function(_)))
            && !self.type_accepts_erased_function(target_ty)
        {
            return Ok(StaticArgumentKind::ErasedFunctionDefault { target_ty });
        }
        Ok(StaticArgumentKind::Coerced { target_ty })
    }

    /// The parameter type `target` of `function` with the function's type parameters
    /// erased, where a record of type `source` is that record at other type arguments.
    pub(super) fn record_at_erased_params(
        &self,
        function: &MirFunction,
        (source, target): (TypeId, TypeId),
    ) -> Result<Option<TypeId>, EmitError> {
        if !self.holds_one_type_at_other_arguments(source, target)
            || !self.mentions_own_type_params(function, target)
        {
            return Ok(None);
        }
        let erased = Self::erased_bindings(function).erased_pinned_to(self.type_id(Type::Unknown)?);
        Ok(crate::generic_bindings::substituted_type_id_interning(
            self.mir, target, &erased,
        ))
    }

    /// [`Self::is_one_type_at_other_arguments`], for a record itself or the items of a list.
    fn holds_one_type_at_other_arguments(&self, source: TypeId, target: TypeId) -> bool {
        let item = |ty| match self.mir.types.get(self.flatten_optional_inner(ty)) {
            Some(Type::List(item)) => Some(*item),
            _ => None,
        };
        item(source).zip(item(target)).map_or_else(
            || self.is_one_type_at_other_arguments(source, target),
            |(from, to)| self.holds_one_type_at_other_arguments(from, to),
        )
    }

    /// Whether `source` and `target` are one generic record or class, optional or
    /// not, at different type arguments.
    pub(super) fn is_one_type_at_other_arguments(&self, source: TypeId, target: TypeId) -> bool {
        let named = |ty| match self.mir.types.get(self.flatten_optional_inner(ty)) {
            Some(Type::Class { name, args }) => Some((*name, args.as_slice())),
            _ => None,
        };
        named(source).zip(named(target)).is_some_and(
            |((source_name, source_args), (target_name, target_args))| {
                source_name == target_name && source_args != target_args
            },
        )
    }

    /// `target`, the type of a parameter of a function value, for an argument of type
    /// `source` that is one generic class with it at other type arguments: with the
    /// carrier for each type parameter that this body does not declare (`const act =
    /// store; act<unknown>(holder, "text")`), as the parameter is rendered.
    pub(super) fn erased_instance(
        &self,
        source: TypeId,
        target: TypeId,
    ) -> Result<TypeId, EmitError> {
        if !self.is_one_type_at_other_arguments(source, target) {
            return Ok(target);
        }
        let scope = self.render_scope();
        let mut foreign = HashSet::new();
        crate::generic_bindings::collect_type_param_occurrences(self.mir, target, &mut foreign);
        foreign.retain(|name| !scope.spells(*name));
        if foreign.is_empty() {
            return Ok(target);
        }
        let erased = CalleeTypeParamBindings::all_erased(foreign)
            .erased_pinned_to(self.type_id(Type::Unknown)?);
        Ok(
            crate::generic_bindings::substituted_type_id_interning(self.mir, target, &erased)
                .unwrap_or(target),
        )
    }

    /// Whether `ty`, written in `function`'s signature, names a type parameter
    /// of its own.
    fn mentions_own_type_params(&self, function: &MirFunction, ty: TypeId) -> bool {
        let own = function.type_params.iter().map(|param| param.name);
        self.type_mentions_any(ty, &own.collect())
    }

    /// The bindings of a call that pins none of `function`'s type parameters.
    fn erased_bindings(function: &MirFunction) -> CalleeTypeParamBindings {
        CalleeTypeParamBindings::all_erased(function.type_params.iter().map(|param| param.name))
    }

    /// How an argument crosses into a `&mut` parameter of type `target_ty`, at
    /// a call that pins the callee's type parameters to `callee_bindings`.
    pub(super) fn mutable_reference_kind(
        &self,
        target_ty: TypeId,
        callee_bindings: Option<&CalleeTypeParamBindings>,
    ) -> StaticArgumentKind {
        let substituted = callee_bindings.and_then(|bindings| {
            crate::generic_bindings::substituted_type_id_interning(self.mir, target_ty, bindings)
        });
        StaticArgumentKind::MutableReference {
            substituted_target_ty: substituted.unwrap_or(target_ty),
            caller_side: substituted.is_some(),
        }
    }

    /// Render one classified argument; `None` for one the call does not pass.
    ///
    /// The `match` is exhaustive and has NO wildcard arm on purpose: a wildcard
    /// would reintroduce the silent fallthrough this module exists to remove, by
    /// letting a newly added [`StaticArgumentKind`] variant be rendered by
    /// whichever branch happened to catch it.
    ///
    /// Only [`StaticArgumentKind::Surplus`] renders nothing, so the number of
    /// rendered arguments is not in general the number of classified ones.
    pub(super) fn render_static_call_argument(
        &self,
        kind: &StaticArgumentKind,
        function: &MirFunction,
        arg: &Operand,
        callee_bindings: Option<&CalleeTypeParamBindings>,
    ) -> Result<Option<RustExpr>, EmitError> {
        Ok(Some(match kind {
            StaticArgumentKind::Surplus => return Ok(None),
            StaticArgumentKind::AsIs => self.operand_expr(arg)?,
            StaticArgumentKind::Erased => {
                let _python_crossing =
                    self.python_crossing_because(smelt_hir::ErasureReason::ErasedGeneric);
                self.erase(arg)?
            }
            StaticArgumentKind::AtType(ty)
            | StaticArgumentKind::CalleeGeneric { source_ty: ty }
            | StaticArgumentKind::MonomorphizingPassthrough { source_ty: ty } => {
                self.value_at_type(arg, *ty)?
            }
            StaticArgumentKind::GenericUnion {
                declared_ty,
                bindings: own,
            } => {
                let (value, source_ty) = self.union_argument_value(arg, *declared_ty)?;
                let erased = Self::erased_bindings(function);
                let bindings = own.as_ref().or(callee_bindings).unwrap_or(&erased);
                self.generic_union_argument_expr(&value, source_ty, *declared_ty, bindings)?
                    .ok_or_else(|| {
                        EmitError::new("an argument does not enter its callee's generic union")
                    })?
            }
            StaticArgumentKind::BorrowedCallback {
                target_ty,
                under_bindings,
            } => self.borrowed_function_argument_expr(
                arg,
                *target_ty,
                callee_bindings.filter(|_| *under_bindings),
            )?,
            StaticArgumentKind::MemberCallback {
                target_ty,
                bindings,
            } => self.borrowed_function_argument_expr(arg, *target_ty, Some(bindings))?,
            StaticArgumentKind::ClassCallback {
                target_ty,
                bindings,
            } => self.class_callback_argument_expr(arg, *target_ty, bindings)?,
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
                let scope = self.mutable_target_scope(function, *caller_side);
                self.mutable_reference_argument_expr(arg, *substituted_target_ty, Some(&scope))?
            }
            StaticArgumentKind::OwnedGenericCallback {
                declared_target_ty,
                substituted_target_ty,
            } => self.held_callbacks_expr(
                arg,
                (*declared_target_ty, *substituted_target_ty),
                callee_bindings,
            )?,
            StaticArgumentKind::HeldCallbacks {
                declared_ty,
                instantiated_ty,
                bindings,
            } => self.held_callbacks_expr(arg, (*declared_ty, *instantiated_ty), Some(bindings))?,
            StaticArgumentKind::ErasedCopy { source_ty } => {
                let place = arg.place().ok_or_else(|| {
                    EmitError::new("an argument copied into the erased value is not a place")
                })?;
                self.erased_argument_expr(place, *source_ty)?
            }
            // A record target the function's own `name`/`length` can fill is
            // built from them, and a callable interface holds the function in
            // its slot; any other target keeps its default.
            StaticArgumentKind::ErasedFunctionDefault { target_ty } => {
                let source_ty = self.operand_ty(arg)?;
                if let Some(record) = self.function_record_expr(
                    function_name::FunctionValue::Operand(arg),
                    source_ty,
                    *target_ty,
                )? {
                    record
                } else if let Some(wrapped) = self.callable_interface_from_function_expr(
                    Some(arg),
                    &self.operand_expr(arg)?,
                    (source_ty, *target_ty),
                    &self.callee_parameter_render_scope(function),
                )? {
                    wrapped
                } else {
                    self.default_value(*target_ty)?
                }
            }
            // The target is the CALLEE's declared parameter type, so the
            // render scope is the seam's intersection rather than the
            // caller's own lexical scope (H42).
            StaticArgumentKind::Coerced { target_ty } => {
                // A call that binds none of the callee's own parameters hands
                // it the erased value at each of them.
                let mut kept = self.callee_emitted_type_params(function);
                if callee_bindings.is_none() {
                    for param in self.mir.own_type_params(function) {
                        kept.remove(&param.name);
                    }
                }
                if let Some(view) = self.erased_callee_view_expr(
                    &self.operand_expr(arg)?,
                    self.operand_ty(arg)?,
                    *target_ty,
                    &kept,
                )? {
                    return Ok(Some(view));
                }
                self.value_at_type_in(
                    arg,
                    *target_ty,
                    &self.callee_parameter_render_scope(function),
                )?
            }
        }))
    }

    /// The type parameters a `&mut` parameter's type may spell at a call.
    pub(super) fn mutable_target_scope(
        &self,
        function: &MirFunction,
        caller_side: bool,
    ) -> HashSet<Symbol> {
        if caller_side {
            self.current_function_type_params()
        } else if matches!(
            function.origin,
            HirOrigin::ClassMethod { .. } | HirOrigin::ClassStaticMethod { .. }
        ) {
            self.callee_class_type_params(function)
        } else {
            self.callee_free_function_type_params(function)
        }
    }

    /// [`Self::container_handle_argument`] for an argument classified `kind`.
    fn handle_argument(
        &self,
        kind: &StaticArgumentKind,
        function: &MirFunction,
        args: &[Operand],
        index: usize,
    ) -> Result<Option<RustExpr>, EmitError> {
        let StaticArgumentKind::MutableReference {
            substituted_target_ty,
            caller_side,
        } = kind
        else {
            return Ok(None);
        };
        let scope = self.mutable_target_scope(function, *caller_side);
        self.container_handle_argument(args, index, *substituted_target_ty, Some(&scope))
    }

    /// Render the arguments of a call that `arguments` decided, in order.
    pub(super) fn render_call_arguments(
        &self,
        arguments: &CallArguments,
        function: &MirFunction,
        args: &[Operand],
        callee_bindings: Option<&CalleeTypeParamBindings>,
    ) -> Result<Vec<RustExpr>, EmitError> {
        let mut rendered = Vec::with_capacity(args.len());
        let receiver = usize::from(matches!(function.origin, HirOrigin::ClassMethod { .. }));
        for (index, (kind, arg)) in arguments.kinds.iter().zip(args).enumerate() {
            let param = function.params.get(index.saturating_add(receiver)).copied();
            let omittable = function.rest != Some(index)
                && function
                    .required_params
                    .is_some_and(|required| index >= required);
            let zero_defaulted = if let StaticArgumentKind::AtType(ty)
            | StaticArgumentKind::Coerced { target_ty: ty }
            | StaticArgumentKind::MutableReference {
                substituted_target_ty: ty,
                ..
            } = kind
                && omittable
            {
                self.zero_defaulted_operand(
                    arg,
                    (*ty, omittable),
                    &self.callee_parameter_render_scope(function),
                )?
            } else {
                None
            };
            match zero_defaulted {
                Some(value) if matches!(kind, StaticArgumentKind::MutableReference { .. }) => {
                    rendered.push(RustExpr::loose(format!("&mut ({})", value.delimited())));
                }
                Some(value) => rendered.push(self.given_to(function, param, value)),
                None => {
                    let optional = if let StaticArgumentKind::AtType(ty)
                    | StaticArgumentKind::Coerced { target_ty: ty } = kind
                    {
                        self.present_argument((function, param), arg, *ty)?
                    } else {
                        None
                    };
                    if let Some(value) = optional {
                        rendered.push(value);
                    } else if let Some(value) = self.handle_argument(kind, function, args, index)? {
                        rendered.push(value);
                    } else {
                        let value =
                            self.render_static_call_argument(kind, function, arg, callee_bindings)?;
                        rendered.extend(value.map(|it| self.given_to(function, param, it)));
                    }
                }
            }
        }
        Ok(rendered)
    }

    /// Decide how the arguments of the call `function(args)` cross, for a call
    /// that pins `pinned` on its callee. A method's receiver is `args[0]` and
    /// has no crossing of its own.
    pub(super) fn decide_call_arguments(
        &self,
        call: StaticCall<'_>,
        pinned: Option<&CallMonomorphization>,
    ) -> Result<CallArguments, EmitError> {
        let StaticCall { function, args, .. } = call;
        let positional = |kinds| CallArguments {
            layout: ArgumentLayout::Positional,
            kinds,
        };
        match function.origin {
            HirOrigin::ClassConstructor { .. } => {
                self.constructor_argument_kinds(call).map(positional)
            }
            HirOrigin::ClassMethod { .. } => {
                let (receiver, rest) = args
                    .split_first()
                    .ok_or_else(|| EmitError::new("method call is missing a receiver"))?;
                rest.iter()
                    .zip(1..)
                    .map(|(arg, index)| {
                        self.method_argument_kind(function, receiver, index, arg, pinned)
                    })
                    .collect::<Result<_, _>>()
                    .map(positional)
            }
            HirOrigin::ClassStaticMethod { .. } => (0..args.len())
                .map(|index| self.static_method_argument_kind(call, index, pinned))
                .collect::<Result<_, _>>()
                .map(positional),
            HirOrigin::Body(_) => self.free_call_arguments(function, args, pinned),
        }
    }

    /// [`Self::decide_call_arguments`] for a free function.
    fn free_call_arguments(
        &self,
        function: &MirFunction,
        args: &[Operand],
        pinned: Option<&CallMonomorphization>,
    ) -> Result<CallArguments, EmitError> {
        let layout = self.free_call_layout(function, args)?;
        let free_params = self.callee_free_function_type_params(function);
        let emitted = self.emitted_function_param_types(&self.emitted_signature_key(function)?)?;
        let kinds = args
            .iter()
            .enumerate()
            .map(|(index, arg)| {
                let param = function.params.get(index).copied();
                let local_ty = param
                    .map(|target| Ok(self.function_local_decl(function, target)?.ty))
                    .transpose()?;
                match (layout, param.zip(local_ty)) {
                    (ArgumentLayout::Positional, _) => self.classify_static_call_argument(
                        function,
                        index,
                        arg,
                        param,
                        emitted
                            .as_ref()
                            .and_then(|params| params.get(index).copied())
                            .or(local_ty),
                        &free_params,
                        pinned.map(|call| &call.bindings),
                    ),
                    (ArgumentLayout::TrailingRest(rest), Some((target, target_ty)))
                        if index < rest =>
                    {
                        Ok(self.rest_prefix_argument_kind(function, target, target_ty))
                    }
                    (ArgumentLayout::TrailingRest(_) | ArgumentLayout::WholeRest, _) => {
                        Ok(StaticArgumentKind::Erased)
                    }
                }
            })
            .collect::<Result<_, EmitError>>()?;
        Ok(CallArguments { layout, kinds })
    }

    /// `declared_ty` under `bindings`, where it is a callback, or an absence or a
    /// list that holds some, that spells one of the callee's `own_params`.
    ///
    /// The type is interned here when no earlier phase had a reason to (`(x: T,
    /// i: number) => Promise<R>` at `T = string, R = number`): it is the type the
    /// argument is adapted to. Failing closed instead passed the callback through
    /// unadapted, where a shorter or `async` callback does not fit (E0593).
    pub(super) fn instantiated_callback_slot(
        &self,
        declared_ty: TypeId,
        own_params: &HashSet<Symbol>,
        bindings: &CalleeTypeParamBindings,
    ) -> Option<TypeId> {
        let held_ty = crate::generic_lifting::held_type(self.mir, declared_ty);
        if !matches!(self.mir.types.get(held_ty), Some(Type::Function(_)))
            || !self.type_mentions_any(declared_ty, own_params)
        {
            return None;
        }
        crate::generic_bindings::substituted_type_id_interning(self.mir, declared_ty, bindings)
    }

    /// A fixed argument before a packed erased list: the SECOND, shorter
    /// argument ladder. It has three rungs (borrowed callback, mutable
    /// reference, value) and lacks the callee-generic,
    /// monomorphization-passthrough and demoting-erased ones, so every fixed
    /// argument of such a call crosses at its declared type.
    fn rest_prefix_argument_kind(
        &self,
        function: &MirFunction,
        param: LocalId,
        target_ty: TypeId,
    ) -> StaticArgumentKind {
        if matches!(self.mir.types.get(target_ty), Some(Type::Function(_)))
            && !self
                .function_parameter_requires_owned_in(function, param)
                .unwrap_or(false)
        {
            StaticArgumentKind::BorrowedCallback {
                target_ty,
                under_bindings: false,
            }
        } else if self.parameter_needs_mutable_reference_in(function, param) {
            StaticArgumentKind::MutableReference {
                substituted_target_ty: target_ty,
                caller_side: false,
            }
        } else {
            StaticArgumentKind::AtType(target_ty)
        }
    }

    /// `arg`, which is a callback or holds some, for a parameter declared as
    /// `declared_ty` that is `instantiated_ty` at this call.
    ///
    /// The value is adapted to the instantiated type, then bridged to the
    /// DECLARED slot ABI: a bare `T` parameter is passed by reference (`Fn(&T)`
    /// instantiates to `Fn(&f64)`), while the instantiated `Fn(f64)` alone would
    /// be by value (E0308).
    fn held_callbacks_expr(
        &self,
        arg: &Operand,
        (declared_ty, instantiated_ty): (TypeId, TypeId),
        bindings: Option<&CalleeTypeParamBindings>,
    ) -> Result<RustExpr, EmitError> {
        let value = self.value_at_type(arg, instantiated_ty)?;
        let Some(at_call) = bindings else {
            return Ok(value);
        };
        let caller_scope = self.current_function_type_params();
        let slot = TypeSubstitution::lexical(&caller_scope).with_bindings(at_call);
        self.held_slot_abi_bridge(
            &value,
            (instantiated_ty, &TypeSubstitution::lexical(&caller_scope)),
            (declared_ty, &slot),
        )
    }

    /// Whether the call `function(args)` packs its trailing arguments.
    fn free_call_layout(
        &self,
        function: &MirFunction,
        args: &[Operand],
    ) -> Result<ArgumentLayout, EmitError> {
        let param_ty = |param: &LocalId| Ok(self.function_local_decl(function, *param)?.ty);
        let arg_ty = |index: usize| args.get(index).map(|arg| self.operand_ty(arg)).transpose();
        if let [only] = function.params.as_slice() {
            let holds_a_list =
                args.len() == 1 && arg_ty(0)?.is_some_and(|ty| self.is_unknown_list_type(ty));
            if function.rest == Some(0)
                && self.is_unknown_list_type(param_ty(only)?)
                && !holds_a_list
            {
                return Ok(ArgumentLayout::WholeRest);
            }
        }
        // Only a rest parameter gathers arguments: an untyped argument at a plain
        // `items: unknown[]` is the list itself.
        let Some(rest) = function.rest else {
            return Ok(ArgumentLayout::Positional);
        };
        let gathers = match function.params.get(rest) {
            Some(param) => self.is_unknown_list_type(param_ty(param)?),
            None => false,
        };
        // The frontend packs the arguments of a rest function into one list, and
        // hands a list or a tuple on whole (`f(...items)`, an overload body's
        // `args`): that fills the slot, and is not one item of it.
        let is_last = rest == function.params.len().saturating_sub(1);
        let filled_by_a_list = args.len() == function.params.len()
            && arg_ty(rest)?.is_some_and(|ty| {
                matches!(self.mir.types.get(ty), Some(Type::List(_) | Type::Tuple(_)))
            });
        Ok(
            if gathers && is_last && args.len() >= rest && !filled_by_a_list {
                ArgumentLayout::TrailingRest(rest)
            } else {
                ArgumentLayout::Positional
            },
        )
    }
}
