//! What each static call decided, once: the type arguments it gives its
//! callee, how each argument crosses into it, and the type it evaluates to.
//!
//! Three parts of a call read that decision: the arguments
//! ([`super::static_call_args`]), the result (`FunctionEmitter::call_result_at`)
//! and the attribution (`super::call_attribution`). Each used to work it out
//! again, which is only right while every one of them asks the same question of
//! the same state. [`super::plan::RepresentationPlan`] now holds one
//! [`CallDecision`] per call, made after the last generic trial, and all of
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
//! While the trials run, which callees are generic is still open, so a trial
//! render decides each part when it asks for it and nothing is kept.
//!
//! # What is not decided here
//!
//! `mut_list_call`'s convert-in-place adapter still matches a mutable list
//! against its parameter itself, and a call it takes does not read
//! [`CallDecision::arguments`].

use std::collections::HashMap;

use super::*;
use crate::emitter::call_generics::CallMonomorphization;
use crate::emitter::inherited_render::{ClassBodyRole, class_bodies};
use crate::emitter::static_call_args::CallArguments;
use crate::emitter::typedness::closure_owners;

/// The scope a call is written in, as far as its decision reads it.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct CallerScope {
    /// The type parameters the caller's Rust can spell, sorted.
    type_params: Vec<Symbol>,
    /// What an inherited copy replaces its base's type parameters with, sorted.
    inherited: Vec<(Symbol, TypeId)>,
    /// Whether the caller is a free function or a closure, which a mismatch
    /// between two renderings of one type can demote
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
    /// its return spells; no other decision reads it.
    dest: Option<TypeId>,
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
/// the callee and the argument types.
pub(crate) fn erased_calls(
    decisions: &CallDecisions,
) -> impl Iterator<Item = (FuncId, impl Iterator<Item = TypeId>)> {
    decisions
        .iter()
        .filter(|(_, decision)| matches!(decision.monomorphization, Ok(None)))
        .map(|(key, _)| (key.callee, key.args.iter().map(|(ty, _)| *ty)))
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

/// Whether some part of some call could not be decided.
pub(super) fn any_failed(decisions: &CallDecisions) -> bool {
    decisions.values().any(|decision| {
        decision.monomorphization.is_err()
            || decision.arguments.is_err()
            || decision.result.is_err()
    })
}

impl FunctionEmitter<'_> {
    /// The key of the call `function(args)` written here.
    fn call_key(
        &self,
        function: &MirFunction,
        args: &[Operand],
        dest_ty: Option<TypeId>,
    ) -> Result<CallKey, EmitError> {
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
        let reads_dest =
            !crate::generic_lifting::return_only_type_params(self.mir, function).is_empty();
        Ok(CallKey {
            scope: CallerScope {
                type_params,
                inherited,
                demotable: matches!(self.function.origin, HirOrigin::Body(_)),
            },
            callee: function.id,
            args: args
                .iter()
                .map(|arg| Ok((self.operand_ty(arg)?, arg.place().is_some())))
                .collect::<Result<_, EmitError>>()?,
            dest: dest_ty.filter(|_| reads_dest),
        })
    }

    /// The plan's decision for the call `function(args)`; `None` while the
    /// plan is still being made.
    fn planned_call(
        &self,
        function: &MirFunction,
        args: &[Operand],
        dest_ty: Option<TypeId>,
    ) -> Result<Option<&CallDecision>, EmitError> {
        let Some(decisions) = self.context.call_decisions.as_ref() else {
            return Ok(None);
        };
        let found = decisions.get(&self.call_key(function, args, dest_ty)?);
        debug_assert!(
            found.is_some(),
            "the plan holds no decision for the call of `{}` in `{}`",
            self.function_rust_name(function).unwrap_or_default(),
            self.function_rust_name(self.function).unwrap_or_default(),
        );
        Ok(found)
    }

    /// The type arguments the call `function(args)` pins on its callee; `None`
    /// when it does not pin all of them and passes erased values instead.
    pub(super) fn call_monomorphization(
        &self,
        function: &MirFunction,
        args: &[Operand],
        dest_ty: Option<TypeId>,
    ) -> Result<Option<CallMonomorphization>, EmitError> {
        // A callee with no Rust generics of its own has nothing to pin.
        if self.callee_free_function_type_params(function).is_empty() {
            return Ok(None);
        }
        match self.planned_call(function, args, dest_ty)? {
            Some(decision) => decision.monomorphization.clone(),
            None => self.decide_call_monomorphization(function, args, dest_ty),
        }
    }

    /// How each argument of `function(args)` crosses into it.
    pub(super) fn call_arguments(
        &self,
        function: &MirFunction,
        args: &[Operand],
        dest_ty: Option<TypeId>,
    ) -> Result<CallArguments, EmitError> {
        if let Some(decision) = self.planned_call(function, args, dest_ty)? {
            return decision.arguments.clone();
        }
        let pinned = self.decide_call_monomorphization(function, args, dest_ty)?;
        self.decide_call_arguments(function, args, pinned.as_ref())
    }

    /// The type the emitted call `function(args)` evaluates to.
    pub(super) fn static_call_result_ty(
        &self,
        function: &MirFunction,
        args: &[Operand],
        dest_ty: TypeId,
    ) -> Result<TypeId, EmitError> {
        let result = match self.planned_call(function, args, Some(dest_ty))? {
            Some(decision) => decision.result.clone(),
            None => self
                .decide_call_monomorphization(function, args, Some(dest_ty))
                .and_then(|pinned| self.decide_call_result(function, args, pinned.as_ref())),
        }?;
        Ok(result.unwrap_or(dest_ty))
    }

    /// Decide every part of one call.
    fn decide_call(
        &self,
        function: &MirFunction,
        args: &[Operand],
        dest_ty: Option<TypeId>,
    ) -> CallDecision {
        let monomorphization = self.decide_call_monomorphization(function, args, dest_ty);
        let pinned = monomorphization.as_ref().map(Option::as_ref);
        CallDecision {
            arguments: pinned
                .map_err(Clone::clone)
                .and_then(|site| self.decide_call_arguments(function, args, site)),
            result: pinned
                .map_err(Clone::clone)
                .and_then(|site| self.decide_call_result(function, args, site)),
            monomorphization,
        }
    }

    /// Decide every static call of this body into `decisions`.
    fn decide_body_calls(&self, decisions: &mut CallDecisions) -> Result<(), EmitError> {
        let mut decide = |callee: &MirFunction, args: &[Operand], dest_ty| {
            decisions
                .entry(self.call_key(callee, args, dest_ty)?)
                .or_insert_with(|| self.decide_call(callee, args, dest_ty));
            Ok::<(), EmitError>(())
        };
        for block in &self.function.blocks {
            let Some(Terminator::Call {
                callee, args, dest, ..
            }) = &block.terminator
            else {
                continue;
            };
            match callee {
                Callee::Static(id, _) => {
                    let Some(function) = self.mir.function(*id) else {
                        continue;
                    };
                    decide(function, args, Some(self.local_decl(*dest)?.ty))?;
                    // Rendered again, erased, where its one reader erases it.
                    if self.function_call_result_dead_when_erased(*dest)? {
                        decide(function, args, Some(self.type_id(Type::Unknown)?))?;
                    }
                }
                Callee::Op(operation, _) => {
                    if let Rvalue::StaticDispatch {
                        receiver,
                        class,
                        member,
                        args: dispatched,
                        ..
                    } = &**operation
                        && let Some(target) =
                            self.static_dispatch_target(receiver.unwrap_or(*class), *member)
                    {
                        decide(target, dispatched, None)?;
                    }
                }
                Callee::Indirect(_) | Callee::Builtin(_) | Callee::BaseInit(_) => {}
            }
        }
        Ok(())
    }
}

/// Decide every static call the program emitted under `context` makes: each
/// function's own body, each copy a class re-emits, and the closures of both.
pub(super) fn decide_calls(mir: &Mir, context: &EmitContext) -> Result<CallDecisions, EmitError> {
    let mut decisions = CallDecisions::new();
    let mut closures: HashMap<usize, Vec<&MirClosure>> = HashMap::new();
    let owners = closure_owners(mir);
    for closure in &mir.closures {
        if let Some(owner) = owners.get(&closure.id) {
            closures.entry(*owner).or_default().push(closure);
        }
    }
    let mut decide = |emitter: &FunctionEmitter<'_>| {
        emitter.decide_body_calls(&mut decisions)?;
        for closure in closures
            .get(&emitter.function.id.index())
            .into_iter()
            .flatten()
        {
            let function = FunctionEmitter::closure_function(mir, closure, None)?;
            let decide_closure = |calls: &mut CallDecisions| {
                emitter
                    .child_for_closure(&function, &closure.captures)?
                    .decide_body_calls(calls)
            };
            decide_closure(&mut decisions)?;
            // The wrapper of a function read as a value is rendered again in
            // that function's shared accessor, a module-level item no type
            // parameter is in scope of.
            if closure.function_item_key.is_some() {
                let _module_level = HoistedModuleItemScope::enter(emitter);
                decide_closure(&mut decisions)?;
            }
        }
        Ok::<(), EmitError>(())
    };
    for function in &mir.functions {
        let mut emitter = FunctionEmitter::new(mir, context, function)?;
        emitter.apply_crate_generic_decision();
        decide(&emitter)?;
    }
    for class in &mir.classes {
        for body in class_bodies(mir, context, class)? {
            // The class's own methods are among the functions above.
            if !matches!(body.role, ClassBodyRole::Own) {
                decide(&FunctionEmitter::for_class_body(
                    mir, context, &body, class.name,
                )?)?;
            }
        }
    }
    Ok(decisions)
}
