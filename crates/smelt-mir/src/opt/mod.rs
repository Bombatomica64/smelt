//! MIR optimization passes.
//!
//! This module provides optimization passes that can improve MIR efficiency,
//! including copy propagation and other transformations.

use std::collections::{HashMap, HashSet};

use crate::{LocalId, Mir, MirFunction, Operand, Place, ReadMut, Rvalue, Statement, Terminator};
use shared_locals::SharedLocals;
use smelt_hir::Type;

mod append_in_place;
mod captured_operands;
mod checked_element;
mod decided_branch;
mod dict_default_insert_elision;
mod dict_entry_mutation;
mod dict_entry_update;
mod empty_tests;
mod index_bounds;
mod integer_range;
mod local_use;
pub use local_use::inline_absent_constant_temps;
mod let_temp_elision;
mod list_ascending_fill;
mod list_copy_elision;
mod method_walk_bound;
mod move_on_last_use;
mod overwritten_undefined;
mod owned_on_one_side;
mod plain_text;
mod present_once;
mod proven_unwrap;
mod repeated_test;
mod rest_call_fusion;
mod running_total;
pub mod shared_locals;
mod temp_copy_forwarding;
mod tuple_parts;
mod undeclared_arguments;
mod unobserved_receiver_bind;
mod unread_descriptions;
mod unread_value;

pub use append_in_place::AppendInPlace;
pub use captured_operands::CapturedOperands;
pub use checked_element::CheckedElement;
pub use decided_branch::DecidedBranch;
pub use dict_default_insert_elision::DictDefaultInsertElision;
pub use dict_entry_mutation::DictEntryInPlaceMutation;
pub use dict_entry_update::DictEntryUpdate;
pub use empty_tests::EmptyTests;
pub use index_bounds::InBoundsReads;
pub use integer_range::IntegerRange;
pub use let_temp_elision::LetTempElision;
pub use list_ascending_fill::ListAscendingFill;
pub use list_copy_elision::ListCopyElision;
pub(crate) use list_copy_elision::element_only_consumer;
pub use method_walk_bound::MethodWalkBound;
pub use move_on_last_use::MoveOnLastUse;
pub use overwritten_undefined::OverwrittenUndefined;
pub use owned_on_one_side::OwnedOnOneSide;
pub use plain_text::PlainText;
pub use present_once::PresentOnce;
pub use proven_unwrap::ProvenUnwrap;
pub use repeated_test::RepeatedTest;
pub use rest_call_fusion::RestCallFusion;
pub use running_total::RunningTotal;
pub use temp_copy_forwarding::TempCopyForwarding;
pub use tuple_parts::TupleParts;
pub use undeclared_arguments::UndeclaredArguments;
pub use unobserved_receiver_bind::UnobservedReceiverBind;
pub use unread_descriptions::UnreadDescriptions;
pub(crate) use unread_value::{Effects, capture_types};

/// A MIR optimization pass that transforms the MIR.
///
/// A `Pass` may run any number of times, interleaved with the other fixpoint
/// passes, until none of them changes the MIR: it must be safe to re-run on its
/// own output and must report `true` only when it actually changed something,
/// or the fixpoint in [`optimize`] would not terminate.
pub trait Pass {
    /// Runs the pass on the given MIR. Returns true if the MIR was modified.
    fn run(&self, mir: &mut Mir) -> bool;

    /// The pass's name, for a validation or convergence diagnostic.
    fn name(&self) -> &'static str {
        std::any::type_name::<Self>()
    }

    /// Whether a program can fail to compile or behave otherwise than its source
    /// without this pass, so [`try_optimize_limited`] never leaves it out.
    fn is_required(&self) -> bool {
        false
    }
}

/// Upper bound on [`optimize`]'s fixpoint rounds.
///
/// Every fixpoint pass only ever removes or fuses (a temporary, a copy, a
/// clone), so a real program settles in a handful of rounds; the cap turns a
/// future pair of mutually inverting passes from a compiler hang into an error.
pub const MAX_OPTIMIZE_ROUNDS: usize = 64;

/// What [`OptimizeError::InvalidAfterPass`] names when the MIR was valid after
/// the last pass that said it changed it.
const UNREPORTED_CHANGE: &str = "a pass that reported no change";

/// Why [`try_optimize`] stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum OptimizeError {
    /// A round still changed the MIR after [`MAX_OPTIMIZE_ROUNDS`] rounds.
    DidNotConverge {
        /// The passes that changed the MIR in the last round.
        changing: Vec<&'static str>,
    },
    /// A pass left MIR that fails validation (checked after every pass that
    /// changed it, in debug and test builds).
    InvalidAfterPass {
        /// The pass that ran last, `"lowering"` for the input itself, or
        /// [`UNREPORTED_CHANGE`].
        pass: &'static str,
        /// What the validator reported.
        errors: Vec<crate::ValidationError>,
    },
}

impl std::fmt::Display for OptimizeError {
    /// Names the failure and the passes involved.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DidNotConverge { changing } => write!(
                formatter,
                "MIR optimization did not converge in {MAX_OPTIMIZE_ROUNDS} rounds; still changing: {}",
                changing.join(", ")
            ),
            Self::InvalidAfterPass { pass, errors } => {
                write!(formatter, "MIR is invalid after {pass}:")?;
                for error in errors {
                    write!(formatter, "\n  {}", error.message)?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for OptimizeError {}

/// Copy propagation optimization that eliminates alias assignments.
#[derive(Debug, Default)]
pub struct CopyPropagation;

impl Pass for CopyPropagation {
    /// Applies the pass to `mir`, returning true if it was modified.
    fn run(&self, mir: &mut Mir) -> bool {
        let facts = SharedLocals::of(mir);
        let empty = HashSet::new();
        let mut changed = false;
        for (index, function) in mir.functions.iter_mut().enumerate() {
            let shared = facts.of_function(index).unwrap_or(&empty);
            changed |= propagate_function(function, shared, &mir.types);
        }
        changed
    }
}

/// The passes [`optimize`] re-runs until a whole round changes nothing.
fn fixpoint_passes() -> Vec<Box<dyn Pass>> {
    vec![
        Box::<DecidedBranch>::default(),
        Box::<RepeatedTest>::default(),
        Box::<CopyPropagation>::default(),
        Box::<MoveOnLastUse>::default(),
        Box::<LetTempElision>::default(),
        Box::<TempCopyForwarding>::default(),
        Box::<ListCopyElision>::default(),
        Box::<ListAscendingFill>::default(),
        Box::<RestCallFusion>::default(),
        Box::<DictEntryInPlaceMutation>::default(),
        Box::<DictEntryUpdate>::default(),
        Box::<DictDefaultInsertElision>::default(),
        Box::<UnobservedReceiverBind>::default(),
        Box::<CheckedElement>::default(),
    ]
}

/// Optimizes the MIR.
///
/// [`UnreadDescriptions`] runs once, before anything reads the functions it
/// drops, [`UndeclaredArguments`] once, on the callbacks as lowering builds them,
/// [`MethodWalkBound`] once, on the loops,
/// [`ProvenUnwrap`] and [`PresentOnce`] once, on the reads as the source wrote
/// them, [`TupleParts`] once, so that the rest sees the parts as locals, the
/// fixpoint passes until a round changes nothing, then [`RunningTotal`],
/// [`OverwrittenUndefined`], [`AppendInPlace`], [`IntegerRange`],
/// [`CapturedOperands`], [`OwnedOnOneSide`], [`MoveOnLastUse::settled`],
/// [`InBoundsReads`] and [`EmptyTests`] once each.
///
/// [`OverwrittenUndefined`] comes after the fixpoint because the passes there
/// fold a temporary into the assignment of a declared local, and it turns such
/// assignments into the local's definitions. [`AppendInPlace`] reads the settled
/// shape of a text append, and splits a store in two where the fixpoint passes
/// only remove statements.
/// [`InBoundsReads`] needs the integers [`IntegerRange`] found, and a mark holds
/// only where the read stays, which [`CapturedOperands`] changes. [`EmptyTests`]
/// is last: it moves no read, and it removes lengths the others learn from.
///
/// The ordering is structural: [`IntegerRange`] is not a [`Pass`], so putting it
/// into the fixpoint is a type error. It reasons about the final shape of every
/// body (copy propagation can merge the locals it would otherwise prove
/// separately), and nothing in the fixpoint passes creates new integer-provable
/// `number` locals from a retyped one.
///
/// After every pass the capture table's `source_local`s are re-derived from
/// their construction sites (a pass may rewrite a captured operand; see
/// [`crate::sync_capture_sources`]) and the name/call index is dropped, so no
/// pass reads facts another pass made stale. In debug and test builds the MIR
/// is also validated after every pass that changed it, so a pass that breaks an
/// invariant is named instead of surfacing passes later, and once at the end,
/// for a pass that changed it without saying so.
///
/// # Errors
///
/// [`OptimizeError::DidNotConverge`] after [`MAX_OPTIMIZE_ROUNDS`] changing
/// rounds, in every build profile; [`OptimizeError::InvalidAfterPass`] in debug
/// and test builds.
pub fn try_optimize(mir: &mut Mir) -> Result<(), OptimizeError> {
    run_pipeline(mir, &mut PassBudget::unlimited())
}

/// [`try_optimize`] stopped after `limit` changes made by optional passes: a
/// pass run that leaves the MIR as it was costs nothing. Returns the pass behind
/// each counted change, in order.
///
/// A test hook, for bisecting wrong output to the pass that introduced it
/// (`smelt-codegen-rust`'s `random_programs` test). Any prefix of the pipeline
/// must give a program that compiles and behaves as the source does; the passes
/// that does not hold without ([`Pass::is_required`]) run whatever the limit.
///
/// # Errors
///
/// As [`try_optimize`].
#[doc(hidden)]
pub fn try_optimize_limited(
    mir: &mut Mir,
    limit: usize,
) -> Result<Vec<&'static str>, OptimizeError> {
    let mut budget = PassBudget {
        limit: Some(limit),
        applied: Vec::new(),
    };
    run_pipeline(mir, &mut budget)?;
    Ok(budget.applied)
}

/// How many more changes the pipeline may make, and the ones it made.
struct PassBudget {
    /// The most changes to make; `None` for no limit.
    limit: Option<usize>,
    /// The pass behind each change made so far.
    applied: Vec<&'static str>,
}

impl PassBudget {
    /// The budget of every real compilation.
    const fn unlimited() -> Self {
        Self {
            limit: None,
            applied: Vec::new(),
        }
    }

    /// Whether no further pass may run.
    fn is_spent(&self) -> bool {
        self.limit.is_some_and(|limit| self.applied.len() >= limit)
    }

    /// Runs `pass`: a required one always, an optional one unless the budget is
    /// spent. Returns whether it changed the MIR.
    fn run_pass(&mut self, mir: &mut Mir, pass: &dyn Pass) -> Result<bool, OptimizeError> {
        let run = |program: &mut Mir| pass.run(program);
        if pass.is_required() {
            run_checked(mir, pass.name(), run)
        } else {
            self.run(mir, pass.name(), run)
        }
    }

    /// Runs one optional pass, unless the budget is spent. Returns whether it
    /// changed the MIR.
    fn run(
        &mut self,
        mir: &mut Mir,
        name: &'static str,
        pass: impl FnOnce(&mut Mir) -> bool,
    ) -> Result<bool, OptimizeError> {
        if self.is_spent() {
            return Ok(false);
        }
        let changed = run_checked(mir, name, pass)?;
        if changed {
            self.applied.push(name);
        }
        Ok(changed)
    }
}

/// Runs one pass, then re-establishes and checks the MIR's invariants. Returns
/// whether the pass changed the MIR.
fn run_checked(
    mir: &mut Mir,
    name: &'static str,
    pass: impl FnOnce(&mut Mir) -> bool,
) -> Result<bool, OptimizeError> {
    let changed = pass(mir);
    if changed {
        after_pass(mir);
        check_after(mir, name)?;
    }
    Ok(changed)
}

/// The whole pipeline, as far as `budget` allows.
fn run_pipeline(mir: &mut Mir, budget: &mut PassBudget) -> Result<(), OptimizeError> {
    check_after(mir, "lowering")?;
    // Part of what the MIR means, not an optimization, so no budget skips it.
    run_checked(mir, "int_bools", crate::int_bools::settle)?;
    budget.run_pass(mir, &UnreadDescriptions)?;
    budget.run_pass(mir, &UndeclaredArguments)?;
    budget.run_pass(mir, &MethodWalkBound)?;
    budget.run_pass(mir, &ProvenUnwrap)?;
    budget.run_pass(mir, &PresentOnce)?;
    budget.run_pass(mir, &TupleParts)?;
    run_fixpoint(mir, &fixpoint_passes(), budget)?;
    budget.run_pass(mir, &RunningTotal)?;
    budget.run_pass(mir, &OverwrittenUndefined)?;
    // Reads the definitions of texts before the next pass appends to them in place.
    budget.run_pass(mir, &PlainText)?;
    budget.run_pass(mir, &AppendInPlace)?;
    budget.run(mir, "IntegerRange", |program| IntegerRange.run(program))?;
    budget.run_pass(mir, &CapturedOperands)?;
    budget.run_pass(mir, &OwnedOnOneSide)?;
    budget.run_pass(mir, &MoveOnLastUse::settled())?;
    budget.run(mir, "InBoundsReads", |program| InBoundsReads.run(program))?;
    budget.run_pass(mir, &EmptyTests)?;
    check_after(mir, UNREPORTED_CHANGE)
}

/// Run `passes` in order, over and over, until each has run without a change
/// since the last change, for at most [`MAX_OPTIMIZE_ROUNDS`] rounds.
fn run_fixpoint(
    mir: &mut Mir,
    passes: &[Box<dyn Pass>],
    budget: &mut PassBudget,
) -> Result<(), OptimizeError> {
    let mut changing = Vec::new();
    let mut unchanged = 0;
    after_pass(mir);
    for _ in 0..MAX_OPTIMIZE_ROUNDS {
        changing.clear();
        for pass in passes {
            let changed = budget.run_pass(mir, pass.as_ref())?;
            if changed {
                changing.push(pass.name());
                unchanged = 0;
            } else {
                unchanged += 1;
            }
            if unchanged == passes.len() {
                return Ok(());
            }
        }
        if changing.is_empty() {
            return Ok(());
        }
    }
    Err(OptimizeError::DidNotConverge { changing })
}

/// [`try_optimize`] for callers that treat a failure as a bug: the test
/// harnesses that build MIR by hand.
///
/// # Panics
///
/// When [`try_optimize`] fails. The compiler itself calls [`try_optimize`]
/// through [`crate::compile`], which reports the failure as an error.
#[expect(
    clippy::panic,
    reason = "the harness entry point: a failure here is a compiler bug the test must surface"
)]
pub fn optimize(mir: &mut Mir) {
    if let Err(error) = try_optimize(mir) {
        panic!("{error}");
    }
}

/// Re-establish the facts every pass may have made stale: capture sources
/// derived from their sites, and the lazily built name/call index.
fn after_pass(mir: &mut Mir) {
    // A pass that settles a branch strands the block it no longer takes.
    crate::reachability::remove_unreachable_blocks(mir);
    // One that drops a closure's construction strands its table entry.
    crate::remove_unconstructed_closures(mir);
    crate::sync_capture_sources(mir);
    mir.clear_index();
}

/// Validate `mir` after `pass` in debug and test builds.
///
/// Release builds validate once, after optimization, in [`crate::compile`].
fn check_after(mir: &Mir, pass: &'static str) -> Result<(), OptimizeError> {
    if cfg!(any(debug_assertions, test)) {
        let errors = crate::validate(mir);
        if !errors.is_empty() {
            return Err(OptimizeError::InvalidAfterPass { pass, errors });
        }
    }
    Ok(())
}

/// Propagates copies within a function. Returns true if the function was modified.
///
/// `shared` are the locals a closure can write: a copy of one is a snapshot, not an
/// alias, since the source can change at any later call, and a copy into one is a
/// variable of its own. So is a variable that starts anew on each iteration
/// ([`Statement::StorageLive`]): closures keep the one they captured, where its
/// source may be one variable for the whole loop. And so is a copy a closure
/// captured whose source is assigned again after that (Python's `lambda i=i: i`
/// in a comprehension, where `i` is one variable): the closure would see it.
fn propagate_function(
    function: &mut MirFunction,
    shared: &HashSet<LocalId>,
    types: &smelt_hir::TypeInterner,
) -> bool {
    let mut aliases = HashMap::new();
    let mutated = mutated_locals(function);
    let assigned_counts = function.assignment_counts();
    let unwind_written = unwind_written_locals(function);
    let started: HashSet<LocalId> = function
        .blocks
        .iter()
        .flat_map(|block| &block.statements)
        .filter_map(|stmt| match stmt {
            Statement::StorageLive(local) => Some(*local),
            Statement::Assign { .. }
            | Statement::AssignPlace { .. }
            | Statement::DictEntryUpdate { .. } => None,
        })
        .collect();

    for block in &function.blocks {
        for stmt in &block.statements {
            if let Statement::Assign {
                dest,
                value: Rvalue::Use(Operand::Copy(Place::Local(source))),
            } = stmt
                && !mutated.contains(dest)
                && !mutated.contains(source)
                && !shared.contains(source)
                && !shared.contains(dest)
                && !started.contains(dest)
                && assigned_counts.get(dest) == Some(&1)
                && !unwind_written.contains(dest)
                && !function.is_temp(*source)
                && !is_function_local(function, types, *dest)
                && !is_function_local(function, types, *source)
                && locals_have_same_type(function, *dest, *source)
                && !crate::capture_paths::reassigned_after(&function.blocks, *source, |statement| {
                    captures_local(statement, *dest)
                })
            {
                aliases.insert(*dest, resolve_alias(&aliases, *source));
            }
        }
    }

    if aliases.is_empty() {
        return false;
    }

    let mut changed = false;
    for block in &mut function.blocks {
        for stmt in &mut block.statements {
            changed |= rewrite_statement(stmt, &aliases);
        }
        if let Some(terminator) = &mut block.terminator {
            changed |= rewrite_terminator(terminator, &aliases);
        }
    }

    if changed {
        let sources: HashSet<LocalId> = aliases.into_values().collect();
        for block in &mut function.blocks {
            for stmt in &mut block.statements {
                statement_moves_to_copies(stmt, |local| sources.contains(&local));
            }
            if let Some(terminator) = &mut block.terminator {
                terminator.reads_mut(|operand| {
                    move_to_copy(operand, |local| sources.contains(&local));
                });
            }
        }
    }
    changed
}

/// Whether `statement` makes a closure that captures `local`.
fn captures_local(statement: &Statement, local: LocalId) -> bool {
    matches!(statement, Statement::Assign { value: Rvalue::Closure { captures, .. }, .. }
        if captures.iter().any(|capture| matches!(capture, Operand::Copy(Place::Local(read)) | Operand::Move(Place::Local(read)) if *read == local)))
}

/// Turns every move of a local `reads_later` names back into a copy.
///
/// A pass that redirects a later read to a local gives that local a new last
/// read, so a move [`MoveOnLastUse`] made in an earlier round is no longer one;
/// that pass derives the move again from the read that is now the last.
fn statement_moves_to_copies(statement: &mut Statement, reads_later: impl Fn(LocalId) -> bool) {
    statement.reads_mut(|read| {
        if let ReadMut::Operand(operand) = read {
            move_to_copy(operand, &reads_later);
        }
    });
}

/// [`statement_moves_to_copies`] for one operand.
fn move_to_copy(operand: &mut Operand, reads_later: impl Fn(LocalId) -> bool) {
    if let Operand::Move(Place::Local(local)) = *operand
        && reads_later(local)
    {
        *operand = Operand::Copy(Place::Local(local));
    }
}

/// Return whether copy propagation can preserve the assignment's type semantics.
fn locals_have_same_type(function: &MirFunction, left: LocalId, right: LocalId) -> bool {
    let left_ty = function
        .locals
        .get(usize::try_from(left.0).unwrap_or(usize::MAX))
        .map(|decl| decl.ty);
    let right_ty = function
        .locals
        .get(usize::try_from(right.0).unwrap_or(usize::MAX))
        .map(|decl| decl.ty);
    left_ty.is_some() && left_ty == right_ty
}

/// Return whether a local has a function type that must not be clone-propagated.
fn is_function_local(
    function: &MirFunction,
    types: &smelt_hir::TypeInterner,
    local: LocalId,
) -> bool {
    function
        .locals
        .get(usize::try_from(local.0).unwrap_or(usize::MAX))
        .is_some_and(|decl| matches!(types.get(decl.ty), Some(Type::Function(_))))
}

/// Returns locals that are mutated after initialization.
fn mutated_locals(function: &MirFunction) -> HashSet<LocalId> {
    let mut locals = HashSet::new();
    for block in &function.blocks {
        for stmt in &block.statements {
            match stmt {
                Statement::AssignPlace { place, .. } => match place {
                    Place::Local(local) | Place::Field { base: local, .. } => {
                        locals.insert(*local);
                    }
                    Place::Index { base, .. } => {
                        locals.insert(*base);
                    }
                    // The write target is a `thread_local!` cell, so no local
                    // is written through this place.
                    Place::Global { .. } => {}
                },
                // The fused entry update writes through its container, so the
                // container is mutated and must never become a copy-propagation
                // alias source.
                Statement::DictEntryUpdate { base, .. } => {
                    locals.insert(*base);
                }
                Statement::Assign { .. } | Statement::StorageLive(_) => {}
            }
        }
    }
    locals
}

/// The locals an unwind edge writes: the exception local of each call or
/// await handler. Such a local has a definition `assignment_counts` does not
/// see, so a single statement assigning it does not make it an alias.
fn unwind_written_locals(function: &MirFunction) -> HashSet<LocalId> {
    function
        .blocks
        .iter()
        .filter_map(|block| match &block.terminator {
            Some(
                Terminator::Call {
                    unwind: Some(handler),
                    ..
                }
                | Terminator::Await {
                    unwind: Some(handler),
                    ..
                },
            ) => handler.exception_local,
            _ => None,
        })
        .collect()
}

/// Resolves a local to its canonical alias target.
fn resolve_alias(aliases: &HashMap<LocalId, LocalId>, local: LocalId) -> LocalId {
    let mut current = local;
    let mut seen = HashSet::new();
    while let Some(next) = aliases.get(&current).copied() {
        if !seen.insert(current) {
            break;
        }
        current = next;
    }
    current
}

/// Rewrites everything a statement reads using alias mappings. Returns true if
/// modified.
///
/// A statement's own definition needs no exclusion here: an alias key is assigned
/// exactly once, by the copy that created it, so nothing else defines it.
fn rewrite_statement(statement: &mut Statement, aliases: &HashMap<LocalId, LocalId>) -> bool {
    let mut changed = false;
    statement.reads_mut(|read| match read {
        ReadMut::Base(local) => {
            let resolved = resolve_alias(aliases, *local);
            changed |= resolved != *local;
            *local = resolved;
        }
        ReadMut::Operand(operand) => changed |= rewrite_operand(operand, aliases),
    });
    changed
}

/// Rewrites operands in a terminator using alias mappings. Returns true if modified.
fn rewrite_terminator(terminator: &mut Terminator, aliases: &HashMap<LocalId, LocalId>) -> bool {
    let mut changed = false;
    terminator.reads_mut(|operand| changed |= rewrite_operand(operand, aliases));
    changed
}

/// Rewrites an operand using alias mappings. Returns true if modified.
///
/// The rewritten operand is always a COPY of the alias target, whatever the
/// original read was. A `move %dest` (made by [`MoveOnLastUse`] in an earlier
/// round) is a last use of `%dest`, not of its source: the source may well be
/// read again later, so rewriting it to `move %source` would move a value that
/// is still live. A copy is correct at any position, and
/// [`MoveOnLastUse`] re-derives the move from the source's own last use in the
/// next round, so the hazard cannot be produced rather than being checked for.
fn rewrite_operand(operand: &mut Operand, aliases: &HashMap<LocalId, LocalId>) -> bool {
    let (Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local))) = operand else {
        return false;
    };
    let resolved = resolve_alias(aliases, *local);
    if resolved == *local {
        return false;
    }
    *operand = Operand::Copy(Place::Local(resolved));
    true
}

#[cfg(test)]
mod fixpoint_tests {
    //! The optimizer's own guarantees: it terminates (C10) and its alias
    //! rewrite never moves a value that is still live (C11).

    use smelt_hir::{
        BodyId, FileId, OriginalNameTable, Span, Symbol, SymbolInterner, Type, TypeInterner,
    };

    use super::{CopyPropagation, OptimizeError, Pass, PassBudget, run_fixpoint};
    use crate::{
        FuncId, HirOrigin, LocalDecl, LocalId, LocalKind, Mir, MirFunction, Operand, Place, Rvalue,
        Statement, Terminator,
    };

    /// Flips one global's type id between two values: with [`Unflip`], a pair
    /// that never settles.
    struct Flip;
    /// Undoes [`Flip`].
    struct Unflip;

    impl Pass for Flip {
        fn run(&self, mir: &mut Mir) -> bool {
            mir.globals
                .iter_mut()
                .for_each(|global| global.ty = smelt_hir::TypeId(1));
            true
        }
    }

    impl Pass for Unflip {
        fn run(&self, mir: &mut Mir) -> bool {
            mir.globals
                .iter_mut()
                .for_each(|global| global.ty = smelt_hir::TypeId(0));
            true
        }
    }

    /// An empty program with one global and two types.
    fn program() -> Mir {
        let mut types = TypeInterner::default();
        types.intern(Type::Float);
        types.intern(Type::String);
        let mut mir = Mir::new(
            types,
            SymbolInterner::default(),
            OriginalNameTable::default(),
        );
        mir.globals.push(crate::MirGlobal {
            name: Symbol(0),
            ty: smelt_hir::TypeId(0),
            init: crate::MirGlobalInit::Constant(crate::Constant::Float(0.0)),
        });
        mir
    }

    /// Two mutually inverting passes are an error after the round cap, not a
    /// hang (C10).
    #[test]
    fn mutually_inverting_passes_do_not_hang() {
        let mut mir = program();
        let passes: Vec<Box<dyn Pass>> = vec![Box::new(Flip), Box::new(Unflip)];
        let result = run_fixpoint(&mut mir, &passes, &mut PassBudget::unlimited());
        assert!(
            matches!(result, Err(OptimizeError::DidNotConverge { .. })),
            "{result:?}"
        );
    }

    /// `%1 = copy %0; %2 = [items]` after [`CopyPropagation`]: the list's items.
    #[expect(
        clippy::indexing_slicing,
        clippy::panic,
        reason = "test fixtures unwrap and index their own known-good shapes"
    )]
    fn propagated_items(items: Vec<Operand>) -> Vec<Operand> {
        let span = Span::new(FileId(0), 0, 0);
        let float = smelt_hir::TypeId(0);
        let mut mir = program();
        let mut function = MirFunction::new(
            FuncId(0),
            Symbol(0),
            HirOrigin::Body(BodyId(0)),
            float,
            span,
        );
        for kind in [
            LocalKind::UserBinding(Symbol(1)),
            LocalKind::UserBinding(Symbol(2)),
            LocalKind::Temp,
        ] {
            function.locals.push(LocalDecl {
                ty: float,
                kind,
                span,
                init: crate::LocalInit::Definite,
            });
        }
        let local = |index| Place::Local(LocalId(index));
        function.blocks[0].statements = vec![
            Statement::Assign {
                dest: LocalId(1),
                value: Rvalue::Use(Operand::Copy(local(0))),
            },
            Statement::Assign {
                dest: LocalId(2),
                value: Rvalue::List(items),
            },
        ];
        function.blocks[0].terminator = Some(Terminator::Return(Operand::Copy(local(2))));
        mir.push_function(function);
        assert!(CopyPropagation.run(&mut mir));
        let Some(Statement::Assign {
            value: Rvalue::List(propagated),
            ..
        }) = mir.functions[0].blocks[0].statements.get(1)
        else {
            panic!("the list statement survives");
        };
        propagated.clone()
    }

    /// `copy %n`.
    fn copy(local: u32) -> Operand {
        Operand::Copy(Place::Local(LocalId(local)))
    }

    /// `move %n`.
    fn moved(local: u32) -> Operand {
        Operand::Move(Place::Local(LocalId(local)))
    }

    /// `%1 = copy %0; f(move %1); g(copy %0)`: rewriting the alias must give
    /// `f(copy %0)`, not `f(move %0)`, since `%0` is read again (C11).
    #[test]
    fn an_alias_rewrite_never_moves_its_source() {
        assert_eq!(
            propagated_items(vec![moved(1), copy(0)]),
            [copy(0), copy(0)]
        );
    }

    /// `%1 = copy %0; f(move %0); g(copy %1)`: the alias read is now a later
    /// read of `%0`, which must still hold its value there.
    #[test]
    fn an_alias_rewrite_keeps_its_source_alive() {
        assert_eq!(
            propagated_items(vec![moved(0), copy(1)]),
            [copy(0), copy(0)]
        );
    }
}
