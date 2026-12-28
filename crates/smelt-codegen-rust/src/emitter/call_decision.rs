//! What each static call decided, once: the type arguments it gives its
//! callee, how each argument crosses into it, and the type it evaluates to.
//!
//! Three parts of a call read that decision: the arguments
//! ([`super::static_call_args`]), the result (`FunctionEmitter::call_result_at`)
//! and the attribution (`super::call_attribution`). Each used to work it out
//! again, which is only right while every one of them asks the same question of
//! the same state. [`super::plan::RepresentationPlan`] now holds one
//! [`CallDecision`] per call, made after the generics are decided, and all of
//! them read it.
//!
//! # What identifies a call
//!
//! One body is rendered in several places (an inherited copy, a base
//! initializer, a closure inside either, a function value's shared accessor), where the same MIR call can have
//! another answer. So a call is found by what its decision depends on
//! ([`CallKey`]), not by its position: two calls with one key have one answer.
//!
//! # Before the plan
//!
//! While the generics are decided, which callees are generic is still open, so
//! each part is decided when it is asked for and nothing is kept.
//!
//! # Which type arguments
//!
//! The ones the source's checker resolved, where a call states them
//! (`FunctionEmitter::decide_call_monomorphization`): `put<T>(m: Map<string,
//! T>, value: T)` called with a `Map<string, number | string>` and a `1` is
//! `T = number | string`, which neither argument decides alone.
//!
//! A call whose result goes to a place of a wider type is instantiated at that
//! type, where nothing can tell the difference
//! ([`crate::destination_instances`]): `boxed(3)` into a `Box<number |
//! string>`. The call still states `number`; the wider type is an answer of
//! its own (`FunctionEmitter::widened_type_arguments`).

use std::collections::HashMap;

use smelt_hir::TypeArguments;

use super::*;
use crate::emitter::call_generics::CallMonomorphization;
use crate::emitter::inherited_render::{ClassBodyRole, class_bodies};
use crate::emitter::static_call_args::CallArguments;
use crate::emitter::typedness::closure_owners;

/// One static call as it is written: what every part of its decision reads.
#[derive(Clone, Copy)]
pub(super) struct StaticCall<'call> {
    /// The function called.
    pub(super) function: &'call MirFunction,
    /// The arguments passed, a method's receiver first.
    pub(super) args: &'call [Operand],
    /// The type of the place the result goes to, where it is known.
    pub(super) dest: Option<TypeId>,
    /// The type arguments the source's checker resolved.
    pub(super) stated: &'call TypeArguments,
}

/// The scope a call is written in, as far as its decision reads it.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct CallerScope {
    /// The type parameters the caller's Rust can spell, sorted.
    type_params: Vec<Symbol>,
    /// What an inherited copy replaces its base's type parameters with, sorted.
    inherited: Vec<(Symbol, TypeId)>,
    /// Whether the caller is a free function or a closure, where two
    /// renderings of one type can differ
    /// (`FunctionEmitter::argument_renders_alike_across_call`).
    demotable: bool,
}

/// Everything one call's decision depends on, besides the settled program.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) struct CallKey {
    /// The caller's scope.
    scope: CallerScope,
    /// The function called.
    callee: FuncId,
    /// Each argument's type, and whether it is a place rather than a constant.
    args: Vec<(TypeId, bool)>,
    /// The destination's type, for a callee with a type parameter that only
    /// its return spells and for a generic class's constructor; no other
    /// decision reads it.
    dest: Option<TypeId>,
    /// The callee's type parameters the call states a type for
    /// (`FunctionEmitter::stated_type_arguments`).
    stated: Vec<(Symbol, TypeId)>,
    /// The ones the destination has wider (`crate::destination_instances`).
    widened: Vec<(Symbol, TypeId)>,
}

/// One call's decision. A part that cannot be decided keeps its error for the
/// reader that needs that part: a discarded result never asks for its type.
#[derive(Clone)]
pub(crate) struct CallDecision {
    /// The type arguments the call pins, when it pins all of them.
    monomorphization: Result<Option<CallMonomorphization>, EmitError>,
    /// How the arguments cross.
    arguments: Result<CallArguments, EmitError>,
    /// The type the emitted call evaluates to; `None` for a constructor, which
    /// builds its destination's type.
    result: Result<Option<TypeId>, EmitError>,
}

/// The decision of every call the emitted program makes.
pub(crate) type CallDecisions = HashMap<CallKey, CallDecision>;

/// Every call that passes erased values for its callee's type parameters, as
/// the callee, the type parameters the caller's Rust spells and the argument
/// types.
pub(crate) fn erased_calls(
    decisions: &CallDecisions,
) -> impl Iterator<Item = (FuncId, &[Symbol], impl Iterator<Item = TypeId>)> {
    decisions
        .iter()
        .filter(|(_, decision)| matches!(decision.monomorphization, Ok(None)))
        .map(|(key, _)| {
            let args = key.args.iter().map(|(ty, _)| *ty);
            (key.callee, key.scope.type_params.as_slice(), args)
        })
}

/// Whether two decisions of one program erase the same calls.
pub(super) fn erase_the_same_calls(left: &CallDecisions, right: &CallDecisions) -> bool {
    let erased = |decisions: &CallDecisions, key: &CallKey| {
        decisions
            .get(key)
            .is_some_and(|decision| matches!(decision.monomorphization, Ok(None)))
    };
    left.keys()
        .chain(right.keys())
        .all(|key| erased(left, key) == erased(right, key))
}

impl FunctionEmitter<'_> {
    /// The static call `callee(args)` makes; `None` for a callee of any other
    /// kind.
    pub(super) fn static_call_of<'call>(
        &'call self,
        callee: &'call Callee,
        args: &'call [Operand],
        dest: Option<TypeId>,
    ) -> Result<Option<StaticCall<'call>>, EmitError> {
        let Callee::Static(id, stated) = callee else {
            return Ok(None);
        };
        let function = self
            .mir
            .function(*id)
            .ok_or_else(|| EmitError::new("call references an unknown function"))?;
        Ok(Some(StaticCall {
            function,
            args,
            dest,
            stated,
        }))
    }

    /// The key of `call`, written here.
    fn call_key(&self, call: StaticCall<'_>) -> Result<CallKey, EmitError> {
        let function = call.function;
        let mut type_params: Vec<Symbol> =
            self.current_function_type_params().into_iter().collect();
        type_params.sort_unstable_by_key(|name| name.0);
        let mut inherited: Vec<(Symbol, TypeId)> = self
            .role
            .inherited_type_args()
            .iter()
            .map(|(name, ty)| (*name, *ty))
            .collect();
        inherited.sort_unstable_by_key(|(name, _)| name.0);
        let reads_dest = matches!(function.origin, HirOrigin::ClassConstructor { .. })
            && !self.mir.own_type_params(function).is_empty()
            || !crate::generic_lifting::return_only_type_params(self.mir, function).is_empty();
        Ok(CallKey {
            scope: CallerScope {
                type_params,
                inherited,
                demotable: matches!(self.function.origin, HirOrigin::Body(_)),
            },
            callee: function.id,
            args: call
                .args
                .iter()
                .map(|arg| Ok((self.operand_ty(arg)?, arg.place().is_some())))
                .collect::<Result<_, EmitError>>()?,
            dest: call.dest.filter(|_| reads_dest),
            stated: self.stated_type_arguments(call),
            widened: self.widened_type_arguments(call).unwrap_or_default(),
        })
    }

    /// The plan's decision for `call`; `None` while the plan is still being
    /// made.
    fn planned_call(&self, call: StaticCall<'_>) -> Result<Option<&CallDecision>, EmitError> {
        let Some(decisions) = self.context.call_decisions.as_ref() else {
            return Ok(None);
        };
        let found = decisions.get(&self.call_key(call)?);
        debug_assert!(
            found.is_some(),
            "the plan holds no decision for the call of `{}` in `{}`",
            self.function_rust_name(call.function).unwrap_or_default(),
            self.function_rust_name(self.function).unwrap_or_default(),
        );
        Ok(found)
    }

    /// The type arguments `call` pins on its callee; `None` when it does not
    /// pin all of them and passes erased values instead.
    pub(super) fn call_monomorphization(
        &self,
        call: StaticCall<'_>,
    ) -> Result<Option<CallMonomorphization>, EmitError> {
        // A callee with no Rust generics of its own has nothing to pin.
        if self
            .callee_free_function_type_params(call.function)
            .is_empty()
        {
            return Ok(None);
        }
        match self.planned_call(call)? {
            Some(decision) => decision.monomorphization.clone(),
            None => self.decide_call_monomorphization(call),
        }
    }

    /// How each argument of `call` crosses into its callee.
    pub(super) fn call_arguments(&self, call: StaticCall<'_>) -> Result<CallArguments, EmitError> {
        if let Some(decision) = self.planned_call(call)? {
            return decision.arguments.clone();
        }
        let pinned = self.decide_call_monomorphization(call)?;
        self.decide_call_arguments(call, pinned.as_ref())
    }

    /// The type the emitted `call` evaluates to, whose result goes to a
    /// `dest_ty`.
    pub(super) fn static_call_result_ty(
        &self,
        call: StaticCall<'_>,
        dest_ty: TypeId,
    ) -> Result<TypeId, EmitError> {
        // Which method a copied body enters follows from the receiver, which the
        // plan's key does not hold.
        if let Some(answered) = self.copied_call_answer(call.function, call.args)? {
            return if call.function.is_async && !call.function.is_generator {
                self.type_id(Type::Future(answered))
            } else {
                Ok(answered)
            };
        }
        let result = match self.planned_call(call)? {
            Some(decision) => decision.result.clone(),
            None => self
                .decide_call_monomorphization(call)
                .and_then(|pinned| self.decide_call_result(call, pinned.as_ref())),
        }?;
        Ok(result.unwrap_or(dest_ty))
    }

    /// Decide every part of one call.
    fn decide_call(&self, call: StaticCall<'_>) -> CallDecision {
        let monomorphization = self.decide_call_monomorphization(call);
        let pinned = monomorphization.as_ref().map(Option::as_ref);
        CallDecision {
            arguments: pinned
                .map_err(Clone::clone)
                .and_then(|site| self.decide_call_arguments(call, site)),
            result: pinned
                .map_err(Clone::clone)
                .and_then(|site| self.decide_call_result(call, site)),
            monomorphization,
        }
    }

    /// Every static call this body makes.
    pub(super) fn static_calls(&self) -> Result<Vec<StaticCall<'_>>, EmitError> {
        let mut calls = Vec::new();
        for block in &self.function.blocks {
            let Some(Terminator::Call {
                callee, args, dest, ..
            }) = &block.terminator
            else {
                continue;
            };
            match callee {
                Callee::Static(id, stated) => {
                    let Some(function) = self.mir.function(*id) else {
                        continue;
                    };
                    let call = StaticCall {
                        function,
                        args,
                        dest: Some(self.local_decl(*dest)?.ty),
                        stated,
                    };
                    calls.push(call);
                    // Rendered again, erased, where its one reader erases it.
                    if self.function_call_result_dead_when_erased(*dest)? {
                        calls.push(StaticCall {
                            dest: Some(self.type_id(Type::Unknown)?),
                            ..call
                        });
                    }
                }
                Callee::Op(operation, _) => {
                    if let Rvalue::StaticDispatch {
                        receiver,
                        class,
                        member,
                        args: dispatched,
                        type_args: stated,
                        ..
                    } = &**operation
                        && let Some(target) =
                            self.static_dispatch_target(receiver.unwrap_or(*class), *member)
                    {
                        calls.push(StaticCall {
                            function: target,
                            args: dispatched,
                            dest: None,
                            stated,
                        });
                    }
                }
                Callee::Indirect(_) | Callee::Builtin(_) | Callee::BaseInit(_) => {}
            }
        }
        Ok(calls)
    }
}

/// Decide every static call the program emitted under `context` makes.
pub(super) fn decide_calls(mir: &Mir, context: &EmitContext) -> Result<CallDecisions, EmitError> {
    let mut decisions = CallDecisions::new();
    for_each_emitted_body(mir, context, |emitter, _| {
        for call in emitter.static_calls()? {
            decisions
                .entry(emitter.call_key(call)?)
                .or_insert_with(|| emitter.decide_call(call));
        }
        Ok(())
    })?;
    Ok(decisions)
}

/// Visit every body the program emitted under `context` renders, with the
/// emitter it renders in and the function it is part of: each function's own
/// body, each copy a class re-emits, and the closures of both.
pub(super) fn for_each_emitted_body(
    mir: &Mir,
    context: &EmitContext,
    mut visit: impl FnMut(&FunctionEmitter<'_>, FuncId) -> Result<(), EmitError>,
) -> Result<(), EmitError> {
    let mut closures: HashMap<usize, Vec<&MirClosure>> = HashMap::new();
    let owners = closure_owners(mir);
    for closure in &mir.closures {
        if let Some(owner) = owners.get(&closure.id) {
            closures.entry(*owner).or_default().push(closure);
        }
    }
    // No body constructs an item's declared value: it is rendered with the
    // item's wrappers.
    for (key, declared) in &mir.declared_item_values {
        let owner = mir
            .closures
            .iter()
            .filter(|closure| closure.function_item_key == Some(*key))
            .find_map(|closure| owners.get(&closure.id));
        if let (Some(owner), Some(closure)) = (owner, mir.closures.get(declared.closure.index())) {
            closures.entry(*owner).or_default().push(closure);
        }
    }
    let mut enter = |emitter: &FunctionEmitter<'_>| {
        let owner = emitter.function.id;
        visit(emitter, owner)?;
        for closure in closures.get(&owner.index()).into_iter().flatten() {
            let function = FunctionEmitter::closure_function(mir, closure, None)?;
            visit(
                &emitter.child_for_closure(&function, &closure.captures)?,
                owner,
            )?;
            // The wrapper of a function read as a value is rendered again in
            // that function's shared accessor, a module-level item no type
            // parameter is in scope of.
            if closure.function_item_key.is_some() {
                let _module_level = HoistedModuleItemScope::enter(emitter);
                visit(
                    &emitter.child_for_closure(&function, &closure.captures)?,
                    owner,
                )?;
            }
        }
        Ok::<(), EmitError>(())
    };
    for function in &mir.functions {
        let mut emitter = FunctionEmitter::new(mir, context, function)?;
        emitter.apply_crate_generic_decision();
        enter(&emitter)?;
    }
    for class in &mir.classes {
        for body in class_bodies(mir, context, class)? {
            // The class's own methods are among the functions above, except one
            // that runs an ancestor's body on this class's receiver.
            if !matches!(
                (&body.role, &body.function),
                (ClassBodyRole::Own, std::borrow::Cow::Borrowed(_))
            ) {
                enter(&FunctionEmitter::for_class_body(
                    mir, context, &body, class.name,
                )?)?;
            }
        }
    }
    Ok(())
}
