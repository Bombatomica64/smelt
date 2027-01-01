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
use smelt_mir::sharing::{Facts, References};
use smelt_mir::split_loops::{Refused as RefusedSplit, SplitLoops};
use smelt_mir::{HirOrigin, Mir, MirFunction};

use super::EmitContext;
use super::absence_policy::AbsencePolicies;
use super::body_analyses::BodyAnalyses;
use super::call_decision::{self, CallDecisions};
use super::carrier_use;
use super::generic_decision::{GenericCandidates, GenericDecision};
use crate::columns::{ListStorage, RefusedColumns};
use crate::list_links::{self, SettledLinks};
use crate::prepared::PreparedProgram;
use crate::runtime_demand::{self, Need, RuntimeDemand};
use crate::startup::Startup;
use crate::stored_shapes::StoredShapes;
use crate::stray_storage::PlannedViews;
use crate::structural_views::StructuralViews;
use crate::{CrateKind, EmitError};

/// The final representation decision of one settled program.
#[derive(Clone)]
pub(crate) struct RepresentationPlan {
    /// Which records are seen as which others ([`SettledProgram::planned_views`]).
    planned_views: PlannedViews,
    /// The lists linked at an erased-element slot ([`crate::list_links::settle`]):
    /// whether the runtime carries [`Need::ListLinks`] or
    /// [`Need::FunctionListLinks`], and which function
    /// types convert both ways for it.
    list_links: SettledLinks,
    /// What the program needs of the runtime beside what its types and
    /// operations say ([`Self::needs_of_generics`]).
    known: RuntimeDemand,
    /// Whether the erased adapter of some method adopts the untyped containers
    /// it is given (`crate::class_proto::adoption`).
    adopts_arguments: bool,
    /// The containers of functions that convert generically.
    stored_shapes: Rc<StoredShapes>,
    /// Which type parameters are Rust generics, and what keeps the others
    /// erased.
    generics: GenericDecision,
    /// The answer before any seam was judged.
    candidates: GenericCandidates,
    /// What was worked out about the program's bodies.
    body_analyses: Rc<BodyAnalyses>,
    /// The parameters taken as a `&T`, and the locals that are views of an
    /// element.
    references: Rc<References>,
    /// How lists of records are stored.
    columns: Rc<ListStorage>,
    /// Which loops marked `@parallel` are split.
    splits: Rc<SplitLoops>,
    /// What each call decided under that set.
    calls: Rc<CallDecisions>,
    /// The type parameters told which absent value their `None` is.
    absences: Rc<AbsencePolicies>,
}

impl RepresentationPlan {
    /// The types marked `@columns` whose lists stay rows.
    pub(crate) fn refused_columns(&self) -> &[RefusedColumns] {
        self.columns.refused()
    }

    /// The marks `@parallel` and their loops that have no effect.
    pub(crate) fn refused_splits(&self) -> &[RefusedSplit] {
        &self.splits.refused
    }

    /// Decide the plan of `mir`, a settled program with these `views` and
    /// [`references`]: once, in the order one answer needs another.
    ///
    /// 1. Which type parameters are Rust generics. The context they are decided
    ///    in is made from the types and operations of the program alone, so this
    ///    cannot depend on the next answer: there is none yet.
    /// 2. Which of them can be `null` or `undefined` themselves, which follows
    ///    from the types each call gives them ([`AbsencePolicies`]).
    /// 3. What the generics need of the erased runtime
    ///    ([`Self::needs_of_generics`]): a `T` that can be absent is asked
    ///    through it.
    /// 4. Everything that depends on whether the program carries it: the live
    ///    views, the linked lists, how an argument crosses a call.
    pub(crate) fn decide(
        mir: &Mir,
        views: &PlannedViews,
        (references, facts): (References, Facts),
        kind: CrateKind,
    ) -> Result<Self, EmitError> {
        let mut undecided = EmitContext::new_with(mir, RuntimeDemand::default(), views)?;
        undecided.body_analyses = Rc::new(BodyAnalyses::with(facts));
        undecided.columns = Rc::new(ListStorage::decide(mir, &undecided, kind));
        undecided.decide_generics(mir)?;
        let has_generics = runtime_demand::has_type_parameters(mir);
        if has_generics {
            undecided.absences = Rc::new(AbsencePolicies::decide(mir, &undecided)?);
        }
        let absences = Rc::clone(&undecided.absences);
        let known = Self::needs_of_generics(mir, &undecided)?;
        let mut context = if undecided.demand.union(known) == undecided.demand {
            undecided
        } else {
            let mut carrying = EmitContext::new_with(mir, known, views)?;
            carrying.generics = undecided.generics;
            carrying.generic_candidates = undecided.generic_candidates;
            carrying.body_analyses = undecided.body_analyses;
            carrying.columns = Rc::new(ListStorage::decide(mir, &carrying, kind));
            carrying
        };
        let is_carried = context.demand.has(Need::Unknown);
        context.absences = Rc::default();
        let mut plan = Self::settle(mir, context, known, views.clone())?;
        plan.references = Rc::new(references);
        if has_generics && !plan.absences.agree_on_the_absent(&absences) {
            return Err(EmitError::new(
                "internal: the settled plan gives other type parameters an absent value than the \
                 decision its runtime was chosen by",
            ));
        }
        if !is_carried && plan.settled_needs().has(Need::Unknown) {
            return Err(EmitError::new(
                "internal: the settled plan needs the erased runtime, which the decisions before \
                 it were made without",
            ));
        }
        Ok(plan)
    }

    /// The type parameters of the functions of `mir` that are no Rust generics.
    pub(crate) fn erased_params(&self, mir: &Mir) -> HashSet<Symbol> {
        self.generics.erased_params(mir)
    }

    /// With `SMELT_GENERIC_DECISION_TRACE` set, print what this plan, the last one of
    /// `mir`, decided.
    pub(crate) fn trace(&self, mir: &Mir) {
        trace_decision("final", Some(self.generics.function_count()));
        self.generics.trace_uses(mir);
    }

    /// What `mir` needs of the runtime for its generic items, which `context`
    /// has decided: a type parameter some use keeps erased is held as the
    /// erased value, a member of one is looked up there, and a body may do to a
    /// value of a type parameter what only an erased copy of it answers.
    fn needs_of_generics(mir: &Mir, context: &EmitContext) -> Result<RuntimeDemand, EmitError> {
        let known = RuntimeDemand::default();
        if context.a_bound_read_is_erased(mir) {
            return Ok(known.with_need(Need::ErasedAnswer));
        }
        if context.demand.has(Need::Unknown) || !runtime_demand::asks_each_operation(mir) {
            return Ok(known);
        }
        let is_needed = !context.generics.borrow().uses().is_empty()
            || !context.absences.is_empty()
            || carrier_use::needs_the_carrier(mir, context)?
            || Self::shares_containers(mir, context)?;
        Ok(if is_needed {
            known.with_need(Need::Unknown)
        } else {
            known
        })
    }

    /// Whether a container of `mir` is one object at two types, which is kept
    /// with an erased view of it: a list the body of a generic item gives at
    /// another type, or a container of functions that converts.
    fn shares_containers(mir: &Mir, context: &EmitContext) -> Result<bool, EmitError> {
        let calls = call_decision::decide_calls(mir, context)?;
        Ok(list_links::settle(mir, context, &calls)?.links
            || StoredShapes::of(mir, context)?.needs_shared_erasure())
    }

    /// Decide the rest of the plan in `context`, whose generics are decided and
    /// whose runtime is the one the program is emitted with.
    fn settle(
        mir: &Mir,
        mut context: EmitContext,
        known: RuntimeDemand,
        planned_views: PlannedViews,
    ) -> Result<Self, EmitError> {
        // Which lists are linked follows from which calls erase their callee's
        // type parameters, and an argument's crossing reads whether it is
        // linked: with a link, the calls are decided again under it. That
        // changes how arguments cross, never which calls erase: the type
        // arguments a call pins are read from the MIR's types, the emitted
        // signatures and the generic functions decided above
        // (`decide_call_monomorphization`), so the links stay settled.
        let mut decided_calls = call_decision::decide_calls(mir, &context)?;
        let list_links = list_links::settle(mir, &context, &decided_calls)?;
        if list_links.needs().next().is_some() || !list_links.functions.is_empty() {
            for need in list_links.needs() {
                context.demand = context.demand.with_need(need);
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
        let splits = Rc::new(crate::split_loops::decide(mir, &context));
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
            planned_views,
            calls,
            absences: Rc::clone(&context.absences),
            generics: context.generics.into_inner(),
            candidates: context.generic_candidates,
            list_links,
            known,
            adopts_arguments,
            stored_shapes,
            body_analyses: context.body_analyses,
            references: Rc::default(),
            columns: context.columns,
            splits,
        })
    }

    /// What the decisions of [`Self::settle`] need of the runtime. None may be
    /// the first to need the erased runtime: the answers before it read whether
    /// the program carries it.
    fn settled_needs(&self) -> RuntimeDemand {
        let links = self.list_links.needs().map(|need| (true, need));
        [
            (self.adopts_arguments, Need::ArgumentAliases),
            (!self.absences.is_empty(), Need::Absences),
        ]
        .into_iter()
        .chain(links)
        .filter(|(is_needed, _)| *is_needed)
        .fold(RuntimeDemand::default(), |needs, (_, need)| {
            needs.with_need(need)
        })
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

/// What the cheapest answer refers to ([`smelt_mir::sharing`]). Of the parameters
/// only those of the functions whose every call is written by
/// [`super::FunctionEmitter::given_to`]: free ones and static methods.
///
/// With it what it was found from, which rendering asks too. That a part of a
/// variable is moved and not copied changes none of it.
pub(crate) fn references(
    mir: &Mir,
    views: &StructuralViews,
    kind: CrateKind,
) -> (References, Facts) {
    let handles = crate::classify::reference_classes(mir, views);
    let library = kind == CrateKind::Library;
    let facts = Facts::of(mir, &handles);
    let mut found = References::of(mir, &handles, library, &facts).unwrap_or_default();
    found.lent.retain(|(id, _)| {
        mir.function(*id).is_some_and(|function| {
            matches!(
                function.origin,
                HirOrigin::Body(_) | HirOrigin::ClassStaticMethod { .. }
            )
        })
    });
    (found, facts)
}

/// With `SMELT_GENERIC_DECISION_TRACE` set, print one line per decision made.
///
/// A build prints exactly one `final` line. A `provisional` one is an
/// argument-list settlement round.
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

/// With `SMELT_GENERIC_DECISION_TRACE` set, say what in `function` makes the
/// program carry the erased runtime.
pub(super) fn trace_carrier(function: &str, why: std::fmt::Arguments<'_>) {
    if std::env::var_os("SMELT_GENERIC_DECISION_TRACE").is_none() {
        return;
    }
    #[expect(
        clippy::print_stderr,
        reason = "SMELT_GENERIC_DECISION_TRACE is an opt-in developer trace"
    )]
    {
        eprintln!("the erased runtime is needed by {function}: {why}");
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
        Self::for_emission(program.mir(), program.plan(), Startup::default())
    }

    /// A context to emit `mir` from under `plan`, with the module bodies
    /// `startup` run first.
    pub(crate) fn for_emission(
        mir: &Mir,
        plan: &RepresentationPlan,
        startup: Startup,
    ) -> Result<Self, EmitError> {
        let mut context = EmitContext::new_with(mir, plan.known, &plan.planned_views)?;
        context.generics.get_mut().clone_from(&plan.generics);
        context.generic_candidates = Rc::clone(&plan.candidates);
        context.body_analyses = Rc::clone(&plan.body_analyses);
        context.references = Rc::clone(&plan.references);
        context.columns = Rc::clone(&plan.columns);
        context.splits = Rc::clone(&plan.splits);
        context.demand = context.demand.union(plan.settled_needs());
        context
            .linked_functions
            .clone_from(&plan.list_links.functions);
        context.stored_shapes = Rc::clone(&plan.stored_shapes);
        context.call_decisions = Some(Rc::clone(&plan.calls));
        context.absences = Rc::clone(&plan.absences);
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
        Self::decide_with(mir, &PlannedViews::of(mir))
    }

    /// [`Self::decide`], with these `views` of the records of `mir`.
    pub(crate) fn decide_with(mir: &'mir Mir, views: &PlannedViews) -> Result<Self, EmitError> {
        let context = EmitContext::new_with(mir, RuntimeDemand::default(), views)?;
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

    /// The type parameters of the functions of the program that are no Rust generics.
    pub(crate) fn erased_params(&self) -> HashSet<Symbol> {
        self.context.generics.borrow().erased_params(self.mir)
    }

    /// What keeps `param` of `function` erased; see
    /// [`EmitContext::own_param_demotion`].
    pub(crate) fn type_param_refusal(&self, function: &MirFunction, param: Symbol) -> &'static str {
        self.context.own_param_demotion(self.mir, function, param).1
    }
}
