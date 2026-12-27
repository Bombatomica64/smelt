//! The crate-wide representation plan: which free functions are emitted with
//! real Rust generics, decided by [`super::generic_decision`],
//! and two answers that follow from it: whether a call links a typed list to an
//! erased one, and what each call decides ([`super::call_decision`]).
//!
//! The decision is asked for twice, by readers with different needs, and each
//! gets its own type:
//!
//! - [`RepresentationPlan`] is the FINAL answer for a settled program. Only
//!   [`crate::PreparedProgram`] holds one, and everything that reads or writes
//!   the finished program (measurement, call attribution, emission, erasure
//!   records) renders in a [`PlannedContext`], which only a prepared program
//!   can make.
//! - [`ProvisionalPlan`] is an answer about a program that is still being
//!   rewritten (`crate::argument_lists`). It borrows the MIR it judged, so a
//!   rewrite of that MIR does not compile while the answer can still be read,
//!   and it cannot make a [`PlannedContext`].

use std::collections::HashSet;
use std::ops::Deref;
use std::rc::Rc;

use smelt_hir::Symbol;
use smelt_mir::{Mir, MirFunction};

use super::EmitContext;
use super::absence_policy::AbsencePolicies;
use super::body_analyses::BodyAnalyses;
use super::call_decision::{self, CallDecisions};
use super::generic_decision::{GenericCandidates, GenericDecision};
use crate::EmitError;
use crate::list_links::{self, SettledLinks};
use crate::prepared::PreparedProgram;
use crate::runtime_demand::{self, GenericsCarrier, Need, RuntimeDemand};
use crate::startup::Startup;
use crate::stored_shapes::StoredShapes;

/// The final representation decision of one settled program.
#[derive(Clone)]
pub(crate) struct RepresentationPlan {
    /// The lists linked at an erased-element slot ([`crate::list_links::settle`]):
    /// whether the runtime carries [`Need::ListLinks`], and which function
    /// types convert both ways for it.
    list_links: SettledLinks,
    /// Whether a member is read through the bound of an erased parameter.
    erases_bound_reads: bool,
    /// Whether the erased adapter of some method adopts the untyped containers
    /// it is given (`crate::class_proto::adoption`).
    adopts_arguments: bool,
    /// The containers of functions that convert generically.
    stored_shapes: Rc<StoredShapes>,
    /// The runtime the calls were decided against; see [`Self::carrier`].
    carrier: GenericsCarrier,
    /// Which type parameters are Rust generics, and what keeps the others
    /// erased.
    generics: GenericDecision,
    /// The answer before any seam was judged.
    candidates: GenericCandidates,
    /// What was worked out about the program's bodies.
    body_analyses: Rc<BodyAnalyses>,
    /// What each call decided under that set.
    calls: Rc<CallDecisions>,
    /// The type parameters told which absent value their `None` is.
    absences: Rc<AbsencePolicies>,
}

impl RepresentationPlan {
    /// Decide the plan of `mir`, a settled program.
    ///
    /// How an argument crosses into a call depends on what the runtime
    /// carries. A program whose generic items or converting views are its only
    /// reason to carry the erased runtime is therefore decided without it
    /// first. When a call cannot be decided so, or a type parameter stays
    /// erased, that attempt is abandoned and the program is decided with the
    /// carrier. The plan keeps which runtime
    /// answered: an emission retried with the carrier decides again with it
    /// ([`Self::with_the_carrier`]), because the live views and the linked
    /// functions exist only in a program that carries it.
    pub(crate) fn decide(mir: &Mir) -> Result<Self, EmitError> {
        let plan = Self::decide_with_the_runtime_needed(mir)?;
        trace_decision("final", Some(plan.generics.function_count()));
        plan.generics.trace_uses(mir);
        Ok(plan)
    }

    /// [`Self::decide`], untraced.
    fn decide_with_the_runtime_needed(mir: &Mir) -> Result<Self, EmitError> {
        if runtime_demand::may_do_without_the_carrier(mir) {
            match Self::decide_with(mir, GenericsCarrier::Speculative) {
                // A type parameter that a use keeps erased is held as the
                // carrier, and a call that failed may have failed for want of
                // it.
                Ok(plan)
                    if plan.generics.uses().is_empty()
                        && !call_decision::any_failed(&plan.calls) =>
                {
                    return Ok(plan);
                }
                Ok(_) | Err(_) => trace_decision("abandoned", None),
            }
        }
        Self::with_the_carrier(mir)
    }

    /// Decide the plan of a program that carries the erased runtime.
    pub(crate) fn with_the_carrier(mir: &Mir) -> Result<Self, EmitError> {
        Self::decide_with(mir, GenericsCarrier::Always)
    }

    /// Decide the plan against the runtime `carrier` gives the program.
    fn decide_with(mir: &Mir, carrier: GenericsCarrier) -> Result<Self, EmitError> {
        let mut context = EmitContext::new_with(mir, carrier, RuntimeDemand::default())?;
        context.decide_generics(mir)?;
        // A bound member of an erased value is looked up on the carrier.
        let erases_bound_reads = context.a_bound_read_is_erased(mir);
        if erases_bound_reads {
            context = EmitContext::new_with(mir, carrier, bound_read_needs(true))?;
            context.decide_generics(mir)?;
        }
        // Which lists are linked follows from which calls erase their callee's
        // type parameters, and an argument's crossing reads whether it is
        // linked: with a link, the calls are decided again under it. That
        // changes how arguments cross, never which calls erase: the type
        // arguments a call pins are read from the MIR's types, the emitted
        // signatures and the generic functions decided above
        // (`decide_call_monomorphization`), so the links stay settled.
        let mut decided_calls = call_decision::decide_calls(mir, &context)?;
        let list_links = list_links::settle(mir, &context, &decided_calls)?;
        if list_links.links || !list_links.functions.is_empty() {
            if list_links.links {
                context.demand = context.demand.with_need(Need::ListLinks);
            }
            context.linked_functions.clone_from(&list_links.functions);
            let linked = call_decision::decide_calls(mir, &context)?;
            debug_assert!(
                call_decision::erase_the_same_calls(&decided_calls, &linked),
                "linking the program's lists changes which calls erase"
            );
            decided_calls = linked;
        }
        let stored_shapes = Rc::new(StoredShapes::of(mir, &context)?);
        let adopts_arguments = stored_shapes.needs_shared_erasure()
            || crate::class_proto::program_adopts_arguments(mir, &context);
        let calls = Rc::new(decided_calls);
        context.call_decisions = Some(Rc::clone(&calls));
        context.absences = Rc::new(AbsencePolicies::decide(mir, &context)?);
        if !context.absences.is_empty() {
            let decided = AbsencePolicies::clone(&context.absences);
            context.absences = Rc::new(decided.with_definitions(mir, &context)?);
        }
        Ok(Self {
            calls,
            absences: Rc::clone(&context.absences),
            generics: context.generics.into_inner(),
            candidates: context.generic_candidates,
            list_links,
            erases_bound_reads,
            adopts_arguments,
            stored_shapes,
            carrier,
            body_analyses: context.body_analyses,
        })
    }

    /// The runtime the plan was decided against. Under
    /// [`GenericsCarrier::Speculative`] no call needed the erased carrier, so
    /// the program may be emitted without it; under
    /// [`GenericsCarrier::Always`] it may not.
    pub(crate) const fn carrier(&self) -> GenericsCarrier {
        self.carrier
    }

    /// The type parameters told which absent value their `None` is.
    #[cfg(test)]
    pub(crate) fn absences(&self) -> &AbsencePolicies {
        &self.absences
    }

    /// Which type parameters are Rust generics.
    #[cfg(test)]
    pub(crate) const fn generics(&self) -> &GenericDecision {
        &self.generics
    }
}

/// With `SMELT_GENERIC_DECISION_TRACE` set, print one line per decision made.
///
/// A build prints exactly one `final` line. A `provisional` one is an
/// argument-list settlement round; an `abandoned` one found that the program
/// needs the erased runtime and answered nothing.
fn trace_decision(kind: &str, generic: Option<usize>) {
    if std::env::var_os("SMELT_GENERIC_DECISION_TRACE").is_none() {
        return;
    }
    let count = generic.map_or_else(String::new, |count| format!(", {count} generic functions"));
    #[expect(
        clippy::print_stderr,
        reason = "SMELT_GENERIC_DECISION_TRACE is an opt-in developer trace"
    )]
    {
        eprintln!("generic decision: {kind}{count}");
    }
}

/// What reads through the bounds of erased parameters need of the runtime.
fn bound_read_needs(erased: bool) -> RuntimeDemand {
    if erased {
        RuntimeDemand::default().with_need(Need::ErasedAnswer)
    } else {
        RuntimeDemand::default()
    }
}

/// A fresh [`EmitContext`] that reads a program's final plan.
///
/// Everything that must agree with the emitted crate takes one, so none of it
/// can render before the plan is made, or against another.
pub(crate) struct PlannedContext(EmitContext);

impl PlannedContext {
    /// A context to read `program` with: no output is written from it.
    pub(crate) fn for_reading(program: &PreparedProgram<'_>) -> Result<Self, EmitError> {
        Self::for_emission(
            program.mir(),
            program.plan(),
            GenericsCarrier::Always,
            Startup::default(),
        )
    }

    /// A context to emit `mir` from under `plan`, with the runtime `carrier`
    /// gives it and the module bodies `startup` run first.
    pub(crate) fn for_emission(
        mir: &Mir,
        plan: &RepresentationPlan,
        carrier: GenericsCarrier,
        startup: Startup,
    ) -> Result<Self, EmitError> {
        let mut context =
            EmitContext::new_with(mir, carrier, bound_read_needs(plan.erases_bound_reads))?;
        context.generics.get_mut().clone_from(&plan.generics);
        context.generic_candidates = Rc::clone(&plan.candidates);
        context.body_analyses = Rc::clone(&plan.body_analyses);
        if plan.list_links.links {
            context.demand = context.demand.with_need(Need::ListLinks);
        }
        if plan.adopts_arguments {
            context.demand = context.demand.with_need(Need::ArgumentAliases);
        }
        context
            .linked_functions
            .clone_from(&plan.list_links.functions);
        context.stored_shapes = Rc::clone(&plan.stored_shapes);
        context.call_decisions = Some(Rc::clone(&plan.calls));
        context.absences = Rc::clone(&plan.absences);
        if !plan.absences.is_empty() {
            context.demand = context.demand.with_need(Need::Absences);
        }
        if startup.has_states() {
            context.demand = context.demand.with_need(Need::ModuleState);
        }
        context.set_startup(startup);
        Ok(Self(context))
    }
}

impl Deref for PlannedContext {
    type Target = EmitContext;

    fn deref(&self) -> &EmitContext {
        &self.0
    }
}

/// The decision about a program that is still being rewritten.
///
/// Good for choosing the next rewrite of `mir` and for nothing else; see the
/// module docs.
pub(crate) struct ProvisionalPlan<'mir> {
    /// The program judged, borrowed for as long as the answer can be read.
    mir: &'mir Mir,
    /// The context the decision was made in.
    context: EmitContext,
}

impl<'mir> ProvisionalPlan<'mir> {
    /// Decide `mir` as it stands.
    pub(crate) fn decide(mir: &'mir Mir) -> Result<Self, EmitError> {
        let context = EmitContext::new(mir)?;
        context.decide_generics(mir)?;
        trace_decision(
            "provisional",
            Some(context.generics.borrow().function_count()),
        );
        Ok(Self { mir, context })
    }

    /// The type parameters `function` keeps as real Rust generics.
    pub(crate) fn lifted_type_params(&self, function: &MirFunction) -> HashSet<Symbol> {
        self.context.lifted_type_params(function.id)
    }

    /// What keeps `param` of `function` erased; see
    /// [`EmitContext::own_param_demotion`].
    pub(crate) fn type_param_refusal(&self, function: &MirFunction, param: Symbol) -> &'static str {
        self.context.own_param_demotion(self.mir, function, param).1
    }
}
