//! Integer range analysis: retype provably integral `number` locals.
//!
//! Design adapted from Bun's `--aot` (oven-sh/bun#45631), the integer-range
//! reasoning of `src/sema/check/aot/integers.rs` ("the compiler works out the
//! range of a loop counter or an index by itself, and keeps it in a register as
//! an integer"). Bun proves ranges on its typed AST; Smelt proves them on MIR,
//! where every definition of a local is an explicit statement and every guard is
//! an explicit `switch` on a comparison.
//!
//! # What is retyped
//!
//! A TypeScript `number` local is an `f64`. A hand-written Rust port would make
//! a loop counter or an index a `usize` (or an `i64` when it can go negative),
//! so `arr[i]` indexes directly instead of round-tripping through `f64`. This
//! pass does that when it can PROVE the change is unobservable:
//!
//! * **Behavioral requirement.** Interval analysis over the control-flow graph
//!   (with branch refinement on `<`, `<=`, `>`, `>=`, `==`, `!=` guards) bounds
//!   every value of the local to `[-2^53, 2^53]`, where `f64` holds each whole
//!   number, and every definition is one of
//!   * an integer constant, a copy of a proven local or a `.length` read;
//!   * `a + b`, `a - b`, `a * b` or `a % b` of proven locals and constants. A
//!     product that may be `-0` (zero times a negative) is not proven, nor a
//!     remainder of a negative number (`-0` again) or by zero (`NaN`);
//!   * `Math.floor(a / b)`, `Math.trunc(a / b)` or `(a / b) | 0` of a dividend
//!     that is not negative and a divisor of one or more;
//!   * a bit operator, a shift or `Math.imul`, whose result is an int32 (a
//!     uint32 for `>>>`) whatever it reads.
//!
//!   Such a value is never `NaN`, `±Infinity`, `-0` or a fraction, so integer
//!   arithmetic agrees with `f64` arithmetic on it, and JavaScript prints it
//!   exactly as Rust prints the integer. A shape that is not provable keeps its
//!   `f64`; the pass never inserts a runtime check. The rules are in
//!   [`arithmetic`] and proved in `AnTT`; [`operations`] picks the integer code.
//! * **Counters.** One that nothing compares, such as `if (ok(x)) found++` in a
//!   walk of a list, is bounded by how often the loops around it can turn
//!   ([`counters`]).
//! * **Parameters.** A parameter counts as defined by the arguments of every
//!   call, where every call is known ([`parameters`]). The index of a callback
//!   that only a list operation calls is one, too ([`callbacks`]). The other
//!   parameters of a closure, and those of an exported function, a method and a
//!   function called as a value keep their type, and so does every result.
//! * **Type-preservation requirement.** The retyped local becomes
//!   [`Type::FixedInt`]: `usize` when every value of it and of every proven
//!   local it is compared or combined with is non-negative (an index counter,
//!   so `arr[i]` and `arr.len()` need no conversion at all), `i64` otherwise (a
//!   counter that steps down to `-1`). Wherever the local meets a `number`
//!   context — an argument, a return, `console.log`, string concatenation, a
//!   template literal, arithmetic with an unproven `number` — the pass inserts an
//!   explicit, exact `ToFloat` conversion temporary, so no consumer outside the
//!   integer-closed forms ever sees the integer type.
//! * **Profit.** A local becomes an integer where a hand-written port would make
//!   it one: it indexes a list, it is a counter, or its operators gain more
//!   than its conversions cost ([`profitable`]).
//!
//! [`check`] then verifies the conclusions once more, without the analysis.
//!
//! The pass only runs on JavaScript-sourced bodies: a Python `float` prints
//! `1.0` where an integer prints `1`, so the "prints identically" half of the
//! behavioral requirement does not hold there.

mod allocated;
mod arithmetic;
mod callbacks;
mod check;
mod counters;
mod loops;
mod operations;
mod parameters;
mod related;
mod values;

use std::collections::{HashMap, HashSet};

use arithmetic::Range;
use counters::Caps;
use operations::{Form, Quotients};
pub(super) use operations::{Steps, read_beside_operands};
use parameters::{Known as KnownParameters, ParameterWidths, Solution};
use related::{Known, Related};
use smelt_hir::{
    BinOp, IntWidth, Language, PrimitiveCastOp, Span, Type, TypeId, TypeInterner, UnaryOp,
};

use self::callbacks::IndexWidth;
use self::values::Values;
use crate::flow_graph::FlowGraph;
use crate::flow_graph::liveness::Liveness;
use crate::{
    BasicBlock, BlockId, Callee, ClosureId, Constant, FuncId, GlobalProjection, LocalDecl, LocalId,
    LocalKind, Mir, MirBody, Operand, Place, Rvalue, Statement, Terminator, int_bools::operand_ty,
};

/// Largest magnitude at which every integer is exactly an `f64`.
const EXACT_LIMIT: i128 = 1 << 53;

/// Upper bound assumed for any `.length`.
///
/// JavaScript caps an array's length at `2^32 - 1`; a string or a Rust
/// collection that large cannot be built in practice. The proof only needs the
/// bound to keep derived values inside [`EXACT_LIMIT`], which `2^32` leaves a
/// `2^21`-fold margin for.
const MAX_LENGTH: i128 = (1 << 32) - 1;

/// Rounds after which a block's entry state is widened instead of joined.
const WIDEN_AFTER: usize = 3;

/// Descending (narrowing) rounds run after the widened fixpoint.
const NARROW_ROUNDS: usize = 3;

/// Hard cap on ascending rounds; widening converges long before it.
const MAX_ROUNDS: usize = 64;

/// MIR pass that retypes provably integral `number` locals to Rust integers.
///
/// See the module documentation for the behavioral and type-preservation
/// requirements it enforces.
#[derive(Debug, Default)]
pub struct IntegerRange;

impl IntegerRange {
    /// Retypes proven locals in every JavaScript function and closure body, and
    /// the parameters whose calls are all known.
    pub fn run(&self, mir: &mut Mir) -> bool {
        let function_lengths: Vec<_> = mir
            .functions
            .iter()
            .map(|function| held_function_lengths(mir, function.as_mir_body()))
            .collect();
        let closure_lengths: Vec<_> = mir
            .closures
            .iter()
            .map(|closure| held_function_lengths(mir, closure.as_mir_body()))
            .collect();
        let Some(position) = mir.types.all().iter().position(|ty| *ty == Type::Float) else {
            return false;
        };
        let float = TypeId(u32::try_from(position).unwrap_or(u32::MAX));
        let callbacks = callbacks::callbacks(mir, float);
        let Mir {
            functions,
            closures,
            types,
            private_functions,
            ..
        } = mir;
        let is_analyzed = |is_generator: bool, language: Language| {
            !is_generator && language == Language::TypeScript
        };
        let (analyzed, opaque): (Vec<_>, Vec<_>) = functions
            .iter()
            .map(|body| {
                (
                    is_analyzed(body.is_generator, body.language),
                    &body.blocks[..],
                )
            })
            .chain(closures.iter().map(|body| {
                (
                    is_analyzed(body.is_generator, body.language),
                    &body.blocks[..],
                )
            }))
            .partition(|(analyzed, _)| *analyzed);
        let known = parameters::known(
            functions,
            private_functions,
            float,
            opaque.into_iter().map(|(_, blocks)| blocks),
            analyzed.into_iter().map(|(_, blocks)| blocks),
        );
        let mut bodies: Vec<BodyMut<'_>> = Vec::new();
        for (function, lengths) in functions.iter_mut().zip(function_lengths) {
            if !is_analyzed(function.is_generator, function.language) {
                continue;
            }
            let own = known.get(&function.id).map_or(&[][..], Vec::as_slice);
            bodies.push(BodyMut {
                function: Some(function.id),
                callback: None,
                excluded: function
                    .params
                    .iter()
                    .copied()
                    .filter(|param| !own.iter().any(|(_, local)| local == param))
                    .chain(lengths)
                    .collect(),
                shared: LocalSet::new(),
                locals: &mut function.locals,
                blocks: &mut function.blocks,
                entry: function.entry,
            });
        }
        for (closure, lengths) in closures.iter_mut().zip(closure_lengths) {
            if !is_analyzed(closure.is_generator, closure.language) {
                continue;
            }
            let captured: LocalSet = closure
                .captures
                .iter()
                .filter_map(|capture| capture.target_local)
                .collect();
            let index = callbacks.get(&closure.id).map(|callback| callback.index);
            bodies.push(BodyMut {
                function: None,
                callback: index.map(|local| (closure.id, local)),
                excluded: closure
                    .params
                    .iter()
                    .copied()
                    .filter(|param| Some(*param) != index)
                    .chain(captured.iter().copied())
                    .chain(lengths)
                    .collect(),
                shared: captured,
                locals: &mut closure.locals,
                blocks: &mut closure.blocks,
                entry: closure.entry,
            });
        }
        let Some(indices) = retype_program(bodies, &known, float, types) else {
            return false;
        };
        callbacks::retype_holders(&callbacks, &indices, functions, closures, types);
        true
    }
}

/// A function's or a closure's body, to retype.
struct BodyMut<'body> {
    /// The function, if the body is not a closure's.
    function: Option<FuncId>,
    /// The closure and its index, if a list operation gives it one.
    callback: Option<(ClosureId, LocalId)>,
    /// Locals that hold a value this pass cannot see.
    excluded: HashSet<LocalId>,
    /// The locals it shares with the body that made it.
    shared: LocalSet,
    /// The body's locals.
    locals: &'body mut Vec<LocalDecl>,
    /// The body's blocks.
    blocks: &'body mut Vec<BasicBlock>,
    /// The entry block.
    entry: BlockId,
}

/// Analyzes every body, then retypes what was proven. Returns the callbacks whose
/// index became an integer, or `None` when nothing changed.
fn retype_program(
    mut bodies: Vec<BodyMut<'_>>,
    known: &KnownParameters,
    float: TypeId,
    types: &mut TypeInterner,
) -> Option<Vec<IndexWidth>> {
    for body in &mut bodies {
        allocated::split_lengths(body, types, float);
    }
    let prepared: Vec<Prepared> = bodies
        .iter()
        .map(|body| Prepared::new(body, float))
        .collect();
    let views: Vec<parameters::Body<'_>> = bodies
        .iter()
        .zip(&prepared)
        .map(|(body, own)| parameters::Body {
            function: body.function,
            index: body.callback.map(|(_, local)| local),
            blocks: body.blocks.as_slice(),
            prepared: own,
        })
        .collect();
    let solutions = parameters::solve(&views, known);
    let broken = parameters::broken_call(&views, known, &solutions);
    debug_assert_eq!(broken, None, "a call breaks the range of a parameter");
    if broken.is_some() {
        return None;
    }
    let integers = parameters::integers(&views, known, &solutions);
    let plans: Vec<Plan> = bodies
        .iter()
        .zip(&prepared)
        .zip(&solutions)
        .map(|((body, own), solution)| Plan::new(body, types, own, solution, &integers))
        .collect();
    drop(views);
    let mut parameter_widths = ParameterWidths::new();
    for (body, plan) in bodies.iter().zip(&plans) {
        let Some(function) = body.function else {
            continue;
        };
        for (position, local) in known.get(&function).into_iter().flatten() {
            if let Some(width) = plan.widths.get(local) {
                parameter_widths.insert((function, *position), *width);
            }
        }
    }
    let indices = bodies
        .iter()
        .zip(&plans)
        .filter_map(|(body, plan)| {
            let (closure, local) = body.callback?;
            let width = *plan.widths.get(&local)?;
            Some(IndexWidth { closure, width })
        })
        .collect();
    let mut changed = false;
    for ((body, plan), own) in bodies.into_iter().zip(&plans).zip(&prepared) {
        changed |= plan.rewrite(body, &own.quotients, &parameter_widths, types);
    }
    changed.then_some(indices)
}

/// A closed integer interval; `None` on a side means unbounded on that side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Interval {
    /// Smallest value, or `None` for negative infinity.
    lo: Option<i128>,
    /// Largest value, or `None` for positive infinity.
    hi: Option<i128>,
}

impl Interval {
    /// The interval holding exactly `value`.
    fn point(value: i128) -> Self {
        Self::new(Some(value), Some(value))
    }

    /// Builds an interval, dropping any bound beyond [`EXACT_LIMIT`].
    ///
    /// A finite bound is therefore always exact in `f64`, which is what lets
    /// refinement trust it.
    fn new(lo: Option<i128>, hi: Option<i128>) -> Self {
        let clamp = |bound: Option<i128>| bound.filter(|value| value.abs() <= EXACT_LIMIT);
        Self {
            lo: clamp(lo),
            hi: clamp(hi),
        }
    }

    /// The smallest interval containing both.
    fn join(self, other: Self) -> Self {
        Self {
            lo: self.lo.zip(other.lo).map(|(a, b)| a.min(b)),
            hi: self.hi.zip(other.hi).map(|(a, b)| a.max(b)),
        }
    }

    /// `self` widened by `next`, with thresholds.
    ///
    /// A bound that moved jumps to the nearest threshold beyond it (the
    /// constants of the body and the length bound, each with small offsets), or
    /// to infinity past the last one. Jumping to a threshold rather than straight
    /// to infinity keeps a counter that an OUTER loop bounds bounded at an inner
    /// loop head, which no descending round could recover afterwards: the inner
    /// loop's own cycle sustains whatever bound it was widened to. `thresholds`
    /// is sorted ascending.
    fn widen(self, next: Self, thresholds: &[i128]) -> Self {
        let lo = match (self.lo, next.lo) {
            (Some(old), Some(new)) if new >= old => Some(old),
            (Some(_), Some(new)) => thresholds
                .partition_point(|threshold| *threshold <= new)
                .checked_sub(1)
                .and_then(|last| thresholds.get(last))
                .copied(),
            _ => None,
        };
        let hi = match (self.hi, next.hi) {
            (Some(old), Some(new)) if new <= old => Some(old),
            (Some(_), Some(new)) => thresholds
                .get(thresholds.partition_point(|threshold| *threshold < new))
                .copied(),
            _ => None,
        };
        Self { lo, hi }
    }

    /// Interval of `a + b`.
    fn add(self, other: Self) -> Self {
        Self::new(
            self.lo.zip(other.lo).map(|(a, b)| a + b),
            self.hi.zip(other.hi).map(|(a, b)| a + b),
        )
    }

    /// Interval of `a - b`.
    fn sub(self, other: Self) -> Self {
        Self::new(
            self.lo.zip(other.hi).map(|(a, b)| a - b),
            self.hi.zip(other.lo).map(|(a, b)| a - b),
        )
    }

    /// Whether both bounds are finite (and hence exact).
    const fn is_bounded(self) -> bool {
        self.lo.is_some() && self.hi.is_some()
    }

    /// Whether the interval holds no value.
    fn is_empty(self) -> bool {
        self.lo.zip(self.hi).is_some_and(|(lo, hi)| lo > hi)
    }

    /// Raises the lower bound to at least `bound`.
    fn at_least(self, bound: Option<i128>) -> Self {
        let lo = match (self.lo, bound) {
            (Some(current), Some(raised)) => Some(current.max(raised)),
            (None, raised) => raised,
            (current, None) => current,
        };
        Self { lo, hi: self.hi }
    }

    /// Lowers the upper bound to at most `bound`.
    fn at_most(self, bound: Option<i128>) -> Self {
        let hi = match (self.hi, bound) {
            (Some(current), Some(lowered)) => Some(current.min(lowered)),
            (None, lowered) => lowered,
            (current, None) => current,
        };
        Self { lo: self.lo, hi }
    }
}

/// What is known about one candidate at one program point.
///
/// Candidates are closed under `+` and `-`, and one that no guard bounds can
/// overflow to an infinity, so `x - x` of it is `NaN`: a value outside every
/// interval, for which `<` and `>=` are both false. Any other operator gives an
/// integer only from operands that are bounded, and otherwise any value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Value {
    /// Holds the value whenever it is not `NaN`.
    range: Interval,
    /// Whether the value may be `NaN`.
    maybe_nan: bool,
    /// Whether the value is a whole number and not `-0`, or else an infinity or
    /// `NaN`. Of any other value nothing is known, its range included.
    whole: bool,
}

impl Value {
    /// A number (never `NaN`) inside `range`.
    const fn number(range: Interval) -> Self {
        Self {
            range,
            maybe_nan: false,
            whole: true,
        }
    }

    /// One of the whole numbers in `range`.
    const fn whole(range: Range) -> Self {
        Self::number(Interval {
            lo: Some(range.lo),
            hi: Some(range.hi),
        })
    }

    /// The range, when the value is certain to be a whole number between two ends.
    fn whole_range(self) -> Option<Range> {
        if !self.whole || self.maybe_nan {
            return None;
        }
        Range::new(self.range.lo?, self.range.hi?)
    }

    /// Any value at all.
    const fn any() -> Self {
        Self {
            range: Interval { lo: None, hi: None },
            maybe_nan: true,
            whole: false,
        }
    }

    /// Whether every value of `other` is one of `self`.
    fn contains(self, other: Self) -> bool {
        if !self.whole {
            return true;
        }
        let (outer, inner) = (self.range, other.range);
        other.whole
            && (self.maybe_nan || !other.maybe_nan)
            && (inner.is_empty()
                || (outer
                    .lo
                    .is_none_or(|end| inner.lo.is_some_and(|lo| end <= lo))
                    && outer
                        .hi
                        .is_none_or(|end| inner.hi.is_some_and(|hi| hi <= end))))
    }

    /// The value of `a + b`; adding opposite infinities gives `NaN`.
    fn add(self, other: Self) -> Self {
        if !self.whole || !other.whole {
            return Self::any();
        }
        let (left, right) = (self.range, other.range);
        let opposite =
            (left.lo.is_none() && right.hi.is_none()) || (left.hi.is_none() && right.lo.is_none());
        Self {
            range: left.add(right),
            maybe_nan: self.maybe_nan || other.maybe_nan || opposite,
            whole: true,
        }
    }

    /// The value of `a - b`; subtracting equal infinities gives `NaN`.
    fn sub(self, other: Self) -> Self {
        if !self.whole || !other.whole {
            return Self::any();
        }
        let (left, right) = (self.range, other.range);
        let equal =
            (left.lo.is_none() && right.lo.is_none()) || (left.hi.is_none() && right.hi.is_none());
        Self {
            range: left.sub(right),
            maybe_nan: self.maybe_nan || other.maybe_nan || equal,
            whole: true,
        }
    }

    /// The smallest value containing both.
    fn join(self, other: Self) -> Self {
        if !self.whole || !other.whole {
            return Self::any();
        }
        Self {
            range: self.range.join(other.range),
            maybe_nan: self.maybe_nan || other.maybe_nan,
            whole: true,
        }
    }

    /// `self` widened by `next`; see [`Interval::widen`].
    fn widen(self, next: Self, thresholds: &[i128]) -> Self {
        if !self.whole || !next.whole {
            return Self::any();
        }
        Self {
            range: self.range.widen(next.range, thresholds),
            maybe_nan: self.maybe_nan || next.maybe_nan,
            whole: true,
        }
    }
}

/// What is known at one program point; `None` when it is unreachable.
type State = Option<Values>;

/// Per local, the range of all its values.
type Hulls = HashMap<LocalId, Interval>;

/// Each candidate's definition sites.
type Definitions = HashMap<LocalId, Vec<Definition>>;

/// `(compared, base, offset)`: a compared local that equals `base + offset`.
type Offset = (LocalId, LocalId, i128);

/// A set of locals.
type LocalSet = HashSet<LocalId>;

/// Joins two candidate values.
fn join_value(left: Option<Value>, right: Option<Value>) -> Option<Value> {
    match (left, right) {
        (Some(left), Some(right)) => Some(left.join(right)),
        (value, None) | (None, value) => value,
    }
}

/// Joins two states.
fn join_state(left: &State, right: &State) -> State {
    match (left, right) {
        (Some(left), Some(right)) => Some(left.merged(right, join_value)),
        (Some(state), None) | (None, Some(state)) => Some(state.clone()),
        (None, None) => None,
    }
}

/// Widens one candidate's value by the next one.
fn widen_value(old: Option<Value>, next: Option<Value>, thresholds: &[i128]) -> Option<Value> {
    match (old, next) {
        (Some(old), Some(next)) => Some(old.widen(next, thresholds)),
        (value, None) | (None, value) => value,
    }
}

/// Widens `old` by `next`, candidate by candidate.
fn widen_state(old: &State, next: &State, thresholds: &[i128]) -> State {
    match (old, next) {
        (Some(old), Some(next)) => {
            Some(old.merged(next, |old, next| widen_value(old, next, thresholds)))
        }
        (_, next) => next.clone(),
    }
}

/// The candidates of one body and their positions in [`Values`].
struct Candidates {
    /// Candidate locals, by position.
    locals: Vec<LocalId>,
    /// Position of each candidate.
    index: HashMap<LocalId, usize>,
}

impl Candidates {
    /// Builds the index for `locals`.
    fn new(locals: Vec<LocalId>) -> Self {
        let index = locals
            .iter()
            .enumerate()
            .map(|(position, local)| (*local, position))
            .collect();
        Self { locals, index }
    }

    /// Whether `local` is a candidate.
    fn contains(&self, local: LocalId) -> bool {
        self.index.contains_key(&local)
    }
}

/// An integer constant usable in an integer-closed operation, if `constant` is one.
///
/// Excludes `-0`, fractions, non-finite values and anything beyond
/// [`EXACT_LIMIT`].
fn integral_constant(constant: &Constant) -> Option<i128> {
    match constant {
        Constant::Float(value)
            if value.is_finite()
                && value.fract() == 0.0
                && !(*value == 0.0 && value.is_sign_negative())
                && value.abs() <= 9_007_199_254_740_992.0 =>
        {
            // In range and integral, so the conversion is exact.
            #[expect(
                clippy::cast_possible_truncation,
                reason = "value is integral and within 2^53, so it converts exactly"
            )]
            Some(*value as i128)
        }
        Constant::Bool(_)
        | Constant::Int(_)
        | Constant::Float(_)
        | Constant::BigInt(_)
        | Constant::PyInt(_)
        | Constant::String(_)
        | Constant::StringUnits(_)
        | Constant::Variant(..)
        | Constant::Symbol(_)
        | Constant::Undefined
        | Constant::None
        | Constant::Declined => None,
    }
}

/// Whether `operand` is a candidate local or an integral constant.
fn is_integer_operand(operand: &Operand, candidates: &Candidates) -> bool {
    match operand {
        Operand::Const(constant) => integral_constant(constant).is_some(),
        Operand::Copy(_) | Operand::Move(_) => operand
            .local()
            .is_some_and(|local| candidates.contains(local)),
    }
}

/// Whether `op` is a comparison whose integer and `f64` meanings agree.
const fn is_comparison(op: BinOp) -> bool {
    op.is_comparison()
}

/// One definition site of a local inside a body.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Definition {
    /// Block holding the definition.
    block: usize,
    /// Statement index inside the block.
    statement: usize,
}

/// What the analysis of one body starts from.
struct Prepared {
    /// Locals whose values are tracked.
    candidates: Candidates,
    /// Each one's definition sites.
    definitions: Definitions,
    /// The divisions that a later statement rounds.
    quotients: Quotients,
    /// Per candidate: whether it is a user binding (implicitly `0` on entry).
    user_bindings: Vec<bool>,
    /// Widening thresholds, sorted ascending; see [`Interval::widen`].
    thresholds: Vec<i128>,
    /// Entry block index.
    entry: usize,
    /// What is read after the start of each block.
    live: Liveness,
}

impl Prepared {
    /// Finds the candidates of `body`.
    fn new(body: &BodyMut<'_>, float: TypeId) -> Self {
        let mut excluded = body.excluded.clone();
        collect_escaping_locals(body.blocks, &mut excluded);
        let initial: Vec<LocalId> = body
            .locals
            .iter()
            .enumerate()
            .filter(|(_, decl)| decl.ty == float)
            .filter_map(|(index, _)| u32::try_from(index).ok().map(LocalId))
            .filter(|local| !excluded.contains(local))
            .collect();
        let quotients = read_beside_operands(body.blocks, body.locals, BinOp::Div);
        let (candidates, definitions) =
            definition_closed_candidates(body.blocks, initial, &quotients);
        let user_bindings = candidates
            .locals
            .iter()
            .map(|local| {
                body.locals
                    .get(local.index())
                    .is_some_and(|decl| matches!(decl.kind, LocalKind::UserBinding(_)))
            })
            .collect();
        let thresholds = if candidates.locals.is_empty() {
            Vec::new()
        } else {
            widening_thresholds(body.blocks)
        };
        Self {
            candidates,
            definitions,
            quotients,
            user_bindings,
            thresholds,
            entry: body.entry.index(),
            live: Liveness::of_terminators(body.blocks, body.locals.len()),
        }
    }

    /// The analysis of `blocks` when the parameters hold `parameters` on entry.
    fn analysis<'body>(
        &'body self,
        blocks: &'body [BasicBlock],
        parameters: &'body HashMap<LocalId, Value>,
    ) -> Analysis<'body> {
        Analysis {
            blocks,
            candidates: &self.candidates,
            entry: self.entry,
            user_bindings: &self.user_bindings,
            parameters,
            thresholds: &self.thresholds,
            quotients: &self.quotients,
            live: &self.live,
            caps: None,
        }
    }
}

/// What to retype in one body, and the integer code of each definition.
struct Plan {
    /// The retyped locals and their widths.
    widths: HashMap<LocalId, IntWidth>,
    /// The integer code of each definition.
    forms: Forms,
    /// The retyped locals that only hold what an array can have as its length.
    lengths: LocalSet,
}

impl Plan {
    /// Decides what to retype, and checks it (see [`check`]).
    fn new(
        body: &BodyMut<'_>,
        types: &TypeInterner,
        prepared: &Prepared,
        solution: &Solution,
        integers: &HashSet<(FuncId, usize)>,
    ) -> Self {
        let nothing = Self {
            widths: HashMap::new(),
            forms: Forms::new(),
            lengths: LocalSet::new(),
        };
        let (locals, blocks) = (body.locals.as_slice(), body.blocks.as_slice());
        let Prepared {
            candidates,
            definitions,
            quotients,
            ..
        } = prepared;
        if candidates.locals.is_empty() {
            return nothing;
        }
        let uncapped = prepared.analysis(blocks, &solution.entry);
        let (mut hulls, mut forms) = uncapped.definition_hulls(&solution.states, definitions, None);
        let counted = {
            let unbounded = counters::Found {
                states: &solution.states,
                hulls: &hulls,
            };
            counters::settle(body, types, prepared, &uncapped, &unbounded)
        };
        let analysis = uncapped.under(counted.as_ref().map(|found| &found.caps));
        let states = counted
            .as_ref()
            .map_or(&solution.states, |found| &found.states);
        if counted.is_some() {
            (hulls, forms) = analysis.definition_hulls(states, definitions, None);
        }
        let mut accepted = accepted_locals(blocks, definitions, &hulls, quotients, &mut forms);
        let (indexed, mut reassigned) = useful_locals(blocks, locals, types, definitions);
        let graph = FlowGraph::of_terminators(blocks, body.entry.index());
        let depths = loops::depths(blocks, &graph.predecessors(), &graph.reverse_post_order());
        let stepped = stepped_locals(blocks, definitions, &depths);
        let related = if related::is_wanted(&indexed, prepared, &accepted)
            && let Some(settled) = related::settle(
                body,
                types,
                prepared,
                &analysis,
                &counters::Found {
                    states,
                    hulls: &hulls,
                },
            )
            && settled.accepted.len() > accepted.len()
        {
            (hulls, forms, accepted) = (settled.hulls, settled.forms, settled.accepted);
            Some(settled.related)
        } else {
            None
        };
        if accepted.is_empty() {
            return nothing;
        }
        // A parameter already has the value of the call.
        reassigned.extend(
            solution
                .entry
                .keys()
                .filter(|parameter| definitions.contains_key(*parameter)),
        );
        let compared = compared_lengths(blocks, definitions, &accepted);
        let lengths = accepted
            .iter()
            .copied()
            .filter(|local| hulls.get(local).is_some_and(|hull| holds_lengths(*hull)))
            .collect();
        let widths = choose_widths(
            blocks,
            &accepted,
            &hulls,
            &Definers {
                forms: &forms,
                quotients,
                depths: &depths,
                parameters: &solution.entry,
                index: body.callback.map(|(_, local)| local),
                integers,
                lengths: &lengths,
            },
            [&indexed, &reassigned, &stepped, &compared],
        );
        let claims = check::Claims {
            states,
            definitions,
            hulls: &hulls,
            forms: &forms,
            widths: &widths,
            related: related.as_ref(),
        };
        let defect = claims.defect(&analysis);
        debug_assert_eq!(defect, None, "the range analysis contradicts itself");
        if defect.is_some() {
            return nothing;
        }
        Self {
            widths,
            forms,
            lengths,
        }
    }

    /// Retypes the locals of `body`. Returns whether anything changed.
    fn rewrite(
        &self,
        body: BodyMut<'_>,
        quotients: &Quotients,
        parameters: &ParameterWidths,
        types: &mut TypeInterner,
    ) -> bool {
        let float = types.intern(Type::Float);
        let BodyMut { locals, blocks, .. } = body;
        let calls_retyped = blocks.iter().any(|block| {
            matches!(&block.terminator, Some(Terminator::Call { callee: Callee::Static(callee, _), args, .. })
                if (0..args.len()).any(|position| parameters.contains_key(&(*callee, position))))
        });
        if self.widths.is_empty() && !calls_retyped {
            return false;
        }
        // The rewrite turns integral `Float` constants into `Constant::Int`,
        // whose operand type the emitter looks up as `Type::Int`.
        types.intern(Type::Int);
        // Interned in local order, not `widths`' hash order: a new width's
        // `TypeId` is its position in the table, which must not depend on hash
        // iteration.
        let mut ordered: Vec<(LocalId, IntWidth)> = self
            .widths
            .iter()
            .map(|(local, width)| (*local, *width))
            .collect();
        ordered.sort_by_key(|(local, _)| local.0);
        let retyped: Vec<(LocalId, TypeId)> = ordered
            .into_iter()
            .map(|(local, width)| (local, types.intern(Type::FixedInt(width))))
            .collect();
        let Some(span) = blocks.first().map(|block| block.span) else {
            return false;
        };
        let mut rewriter = Rewriter {
            locals,
            widths: &self.widths,
            float,
            types,
            forms: &self.forms,
            lengths: &self.lengths,
            quotients,
            parameters,
            span,
        };
        let divided = divided_quotients(blocks, &self.forms, quotients, |local| {
            self.widths.contains_key(&local)
        });
        for (index, block) in blocks.iter_mut().enumerate() {
            rewriter.rewrite_block(index, block, &divided);
        }
        for (local, ty) in retyped {
            if let Some(decl) = locals.get_mut(local.index()) {
                decl.ty = ty;
            }
        }
        true
    }
}

/// Candidates whose integer representation is what a hand-written port would use.
///
/// A group of connected proven locals is retyped only when one of them is a
/// list index (`xs[i]` then indexes with the integer directly) or when it is a
/// counter: some member is reassigned and some member is stepped with `+`/`-`
/// inside a loop, which carries it as an integer. A constant that is only printed,
/// fed to `number` arithmetic, or merely reassigned another constant would
/// gain conversions and nothing else, so it keeps its `number` type.
///
/// Returns the list-indexed locals and the reassigned locals.
fn useful_locals(
    blocks: &[BasicBlock],
    locals: &[LocalDecl],
    types: &TypeInterner,
    definitions: &Definitions,
) -> (LocalSet, LocalSet) {
    let reassigned: HashSet<LocalId> = definitions
        .iter()
        .filter(|(_, sites)| sites.len() > 1)
        .map(|(local, _)| *local)
        .collect();
    let mut useful: HashSet<LocalId> = HashSet::new();
    let is_list = |base: LocalId| {
        locals
            .get(base.0 as usize)
            .is_some_and(|decl| matches!(types.get(decl.ty), Some(Type::List(_))))
    };
    let record_place = |place: &Place, useful: &mut HashSet<LocalId>| {
        if let Place::Index { base, index, .. } = place
            && is_list(*base)
            && let Some(local) = index.local()
        {
            useful.insert(local);
        }
    };
    for block in blocks {
        for statement in &block.statements {
            match statement {
                Statement::Assign { value, .. } | Statement::DictEntryUpdate { value, .. } => {
                    value.reads(|operand| {
                        if let Operand::Copy(place) | Operand::Move(place) = operand {
                            record_place(place, &mut useful);
                        }
                    });
                }
                Statement::AssignPlace { place, value } => {
                    record_place(place, &mut useful);
                    value.reads(|operand| {
                        if let Operand::Copy(place) | Operand::Move(place) = operand {
                            record_place(place, &mut useful);
                        }
                    });
                }
                Statement::StorageLive(_) => {}
            }
        }
        let terminator_operands: Vec<&Operand> = match &block.terminator {
            Some(Terminator::Call { args, .. }) => args.iter().collect(),
            Some(
                Terminator::Await {
                    future: operand, ..
                }
                | Terminator::Switch { cond: operand, .. }
                | Terminator::Match {
                    scrutinee: operand, ..
                }
                | Terminator::Return(operand)
                | Terminator::Throw(operand),
            ) => vec![operand],
            _ => Vec::new(),
        };
        for operand in terminator_operands {
            if let Operand::Copy(place) | Operand::Move(place) = operand {
                record_place(place, &mut useful);
            }
        }
        if let Some(Terminator::Call {
            callee: Callee::Op(op, _),
            ..
        }) = &block.terminator
        {
            op.reads(|operand| {
                if let Operand::Copy(place) | Operand::Move(place) = operand {
                    record_place(place, &mut useful);
                }
            });
        }
    }
    (useful, reassigned)
}

/// Accepted locals that only hold the `.length` of a local, or one checked for an
/// allocation, and are only read by that and by comparisons between integers: `xs.length === 0` is `xs.len() == 0`, and no
/// use needs a conversion. A value read out of a field or a list is left out: when
/// its type is not known it may be a function, whose length is an `f64`
/// ([`held_function_lengths`]).
fn compared_lengths(
    blocks: &[BasicBlock],
    definitions: &Definitions,
    accepted: &LocalSet,
) -> LocalSet {
    let mut lengths: LocalSet = definitions
        .iter()
        .filter(|(local, sites)| {
            accepted.contains(local)
                && sites.iter().all(|site| {
                    let block = blocks.get(site.block);
                    matches!(
                        block.and_then(|found| found.statements.get(site.statement)),
                        Some(
                            Statement::Assign {
                                value: Rvalue::Len { operand }
                                    | Rvalue::ArrayLength { length: operand },
                                ..
                            } | Statement::AssignPlace {
                                value: Rvalue::Len { operand },
                                ..
                            }
                        ) if operand.local().is_some()
                    )
                })
        })
        .map(|(local, _)| *local)
        .collect();
    for block in blocks {
        for statement in &block.statements {
            if let Statement::Assign { value, .. } = statement
                && (accepted_comparison(value, accepted).is_some()
                    || allocated_length(value).is_some())
            {
                continue;
            }
            statement.read_locals(|local| {
                lengths.remove(&local);
            });
        }
        if let Some(terminator) = &block.terminator {
            terminator.reads(|operand| {
                operand.read_locals(&mut |local| {
                    lengths.remove(&local);
                });
            });
            if let Terminator::Call {
                callee: Callee::Op(op, _),
                ..
            } = terminator
            {
                op.read_locals(|local| {
                    lengths.remove(&local);
                });
            }
        }
    }
    lengths
}

/// The local that gives a new list its length.
const fn allocated_length(value: &Rvalue) -> Option<LocalId> {
    if let Rvalue::ListFromLength { length, .. }
    | Rvalue::ListWithCapacity {
        capacity: length, ..
    } = value
    {
        length.local()
    } else {
        None
    }
}

/// Whether every number of `hull` is the length of some array.
fn holds_lengths(hull: Interval) -> bool {
    hull.lo.is_some_and(|lo| lo >= 0) && hull.hi.is_some_and(|hi| hi <= MAX_LENGTH)
}

/// What the statement at `site` assigns.
fn defined_value(blocks: &[BasicBlock], site: Definition) -> Option<&Rvalue> {
    match blocks.get(site.block)?.statements.get(site.statement)? {
        Statement::Assign { value, .. } | Statement::AssignPlace { value, .. } => Some(value),
        Statement::DictEntryUpdate { .. } | Statement::StorageLive(_) => None,
    }
}

/// Candidates defined at least once as `a + b` or `a - b` inside a loop. Outside
/// one, a sum counts nothing: `x = -7; ..; return x + 6` is no counter.
fn stepped_locals(
    blocks: &[BasicBlock],
    definitions: &Definitions,
    depths: &[u32],
) -> HashSet<LocalId> {
    definitions
        .iter()
        .filter(|(_, sites)| {
            sites.iter().any(|site| {
                depths.get(site.block).is_some_and(|depth| *depth > 0)
                    && matches!(
                        defined_value(blocks, *site),
                        Some(Rvalue::Binary {
                            op: BinOp::Add | BinOp::Sub,
                            ..
                        })
                    )
            })
        })
        .map(|(local, _)| *local)
        .collect()
}

/// The widening thresholds of a body: `0`, the length bound and every integral
/// constant it mentions, each with offsets up to two either way.
fn widening_thresholds(blocks: &[BasicBlock]) -> Vec<i128> {
    let mut bases = vec![0, MAX_LENGTH];
    let mut record = |operand: &Operand| {
        if let Operand::Const(constant) = operand
            && let Some(value) = integral_constant(constant)
        {
            bases.push(value);
        }
    };
    for block in blocks {
        for statement in &block.statements {
            if let Statement::Assign { value, .. } | Statement::AssignPlace { value, .. } =
                statement
            {
                value.reads(&mut record);
            }
        }
    }
    let mut thresholds: Vec<i128> = bases
        .into_iter()
        .flat_map(|base| (-2..=2).map(move |offset| base + offset))
        .filter(|value| value.abs() <= EXACT_LIMIT)
        .collect();
    thresholds.sort_unstable();
    thresholds.dedup();
    thresholds
}

/// Adds every local a closure captures, or a non-local definition binds, to `excluded`.
///
/// A captured local can be written by the closure where this analysis cannot
/// see it; a call result, an awaited value, a caught exception and a fused
/// dictionary entry are produced by code outside the integer-closed forms.
fn collect_escaping_locals(blocks: &[BasicBlock], excluded: &mut HashSet<LocalId>) {
    for block in blocks {
        for statement in &block.statements {
            match statement {
                Statement::Assign { value, .. } | Statement::AssignPlace { value, .. } => {
                    if let Rvalue::Closure { captures, .. } = value {
                        excluded.extend(captures.iter().filter_map(Operand::local));
                    }
                }
                Statement::DictEntryUpdate { current, value, .. } => {
                    excluded.insert(*current);
                    if let Rvalue::Closure { captures, .. } = value {
                        excluded.extend(captures.iter().filter_map(Operand::local));
                    }
                }
                Statement::StorageLive(_) => {}
            }
        }
        if let Some(
            Terminator::Call { dest, unwind, .. } | Terminator::Await { dest, unwind, .. },
        ) = &block.terminator
        {
            excluded.insert(*dest);
            if let Some(local) = unwind.and_then(|handler| handler.exception_local) {
                excluded.insert(local);
            }
        }
    }
}

/// The locals of `body` given the length of a function, or of what may be one,
/// wherever it is held: a local, a field or an element. A function keeps its
/// parameter count as an `f64`. A place whose type is not known may hold one.
fn held_function_lengths(mir: &Mir, body: MirBody<'_>) -> LocalSet {
    body.blocks
        .iter()
        .flat_map(|block| &block.statements)
        .filter_map(|statement| match statement {
            Statement::Assign {
                dest,
                value: Rvalue::Len { operand },
            }
            | Statement::AssignPlace {
                place: Place::Local(dest),
                value: Rvalue::Len { operand },
            } => Some((*dest, operand)),
            Statement::Assign { .. }
            | Statement::AssignPlace { .. }
            | Statement::DictEntryUpdate { .. }
            | Statement::StorageLive(_) => None,
        })
        .filter(|(_, operand)| {
            let mut ty = operand_ty(mir, body, operand).and_then(|found| mir.types.get(found));
            while let Some(Type::Optional(inner, _)) = ty {
                ty = mir.types.get(*inner);
            }
            ty.map_or_else(
                || operand.place().is_some(),
                |held| matches!(held, Type::Function(_)),
            )
        })
        .map(|(dest, _)| dest)
        .collect()
}

/// Narrows `initial` to locals whose every definition is an integer form over candidates.
///
/// Returns the surviving candidates together with each one's definition sites.
fn definition_closed_candidates(
    blocks: &[BasicBlock],
    initial: Vec<LocalId>,
    quotients: &Quotients,
) -> (Candidates, Definitions) {
    let mut current = initial;
    loop {
        let candidates = Candidates::new(current.clone());
        let mut definitions: Definitions = HashMap::new();
        let mut rejected = HashSet::new();
        for (block_index, block) in blocks.iter().enumerate() {
            for (statement_index, statement) in block.statements.iter().enumerate() {
                let (dest, value) = match statement {
                    Statement::Assign { dest, value }
                    | Statement::AssignPlace {
                        place: Place::Local(dest),
                        value,
                    } => (*dest, value),
                    Statement::AssignPlace { .. }
                    | Statement::DictEntryUpdate { .. }
                    | Statement::StorageLive(_) => continue,
                };
                if !candidates.contains(dest) {
                    continue;
                }
                if operations::is_integer_definition(value, &candidates, quotients) {
                    definitions.entry(dest).or_default().push(Definition {
                        block: block_index,
                        statement: statement_index,
                    });
                } else {
                    rejected.insert(dest);
                }
            }
        }
        if rejected.is_empty() {
            return (candidates, definitions);
        }
        current.retain(|local| !rejected.contains(local));
    }
}

/// The interval analysis of one body.
#[derive(Clone, Copy)]
struct Analysis<'body> {
    /// The body's blocks.
    blocks: &'body [BasicBlock],
    /// Locals whose values are tracked.
    candidates: &'body Candidates,
    /// Entry block index.
    entry: usize,
    /// Per candidate: whether it is a user binding (implicitly `0` on entry).
    user_bindings: &'body [bool],
    /// The value of each parameter among the candidates, on entry.
    parameters: &'body HashMap<LocalId, Value>,
    /// Widening thresholds, sorted ascending; see [`Interval::widen`].
    thresholds: &'body [i128],
    /// The divisions that a later statement rounds.
    quotients: &'body Quotients,
    /// What is read after the start of each block.
    live: &'body Liveness,
    /// The counters that their steps bound, once known.
    caps: Option<&'body Caps>,
}

impl Analysis<'_> {
    /// The same analysis, where `caps` bound the counters.
    const fn under<'caps>(&'caps self, caps: Option<&'caps Caps>) -> Analysis<'caps> {
        Analysis { caps, ..*self }
    }

    /// Restricts `values` to what a counter can hold where `statement`, about to
    /// run, steps it.
    fn before(&self, statement: &Statement, values: &mut Values) {
        if let Some(caps) = self.caps {
            caps.before(self, statement, values);
        }
    }

    /// `state`, with each counter within its bounds.
    fn confined(&self, mut state: State) -> State {
        if let Some(caps) = self.caps {
            caps.confine(self, &mut state);
        }
        state
    }

    /// What the candidate at `position` holds on entry to the body.
    ///
    /// MIR treats a user binding as defined on entry (it is declared with its
    /// type's default, `0` for a number), so its entry value is `[0, 0]`; a
    /// parameter holds what the calls give it, and a temporary nothing until
    /// its definition.
    fn initial_value(&self, position: usize) -> Option<Value> {
        let local = self.candidates.locals.get(position)?;
        let is_binding = self.user_bindings.get(position) == Some(&true);
        self.parameters
            .get(local)
            .copied()
            .or_else(|| is_binding.then(|| Value::number(Interval::point(0))))
    }

    /// What is known on entry to the body.
    fn initial_state(&self) -> Values {
        (0..self.candidates.locals.len())
            .filter(|position| self.is_read_after(self.entry, *position))
            .map(|position| (position, self.initial_value(position)))
            .collect()
    }

    /// Whether the candidate at `position` can be read after the start of `block`
    /// before it is written again.
    fn is_read_after(&self, block: usize, position: usize) -> bool {
        self.candidates
            .locals
            .get(position)
            .zip(u32::try_from(block).ok())
            .is_some_and(|(local, index)| self.live.at_entry(BlockId(index), *local))
    }

    /// `state` where it enters `block`: of what nothing reads any more, nothing
    /// is kept.
    fn entering(&self, block: BlockId, mut state: State) -> (usize, State) {
        let target = block.index();
        if let Some(values) = &mut state {
            values.retain(|position| self.is_read_after(target, position));
        }
        (target, state)
    }

    /// Computes every block's entry state: widened ascending iteration to a
    /// post-fixpoint, then a few descending rounds to recover loop bounds.
    fn solve(&self) -> Vec<State> {
        let graph = FlowGraph::of_terminators(self.blocks, self.entry);
        let order = graph.reverse_post_order();
        let predecessors = graph.predecessors();
        let predecessors_of = |block: usize| predecessors.get(block).map_or_default(Vec::as_slice);
        let mut entry_states: Vec<State> = vec![None; self.blocks.len()];
        for round in 0..MAX_ROUNDS {
            let mut changed = false;
            for &block in &order {
                let incoming = self.incoming_state(block, &entry_states, predecessors_of(block));
                let next = self.confined(if round >= WIDEN_AFTER {
                    widen_state(&entry_states[block], &incoming, self.thresholds)
                } else {
                    join_state(&entry_states[block], &incoming)
                });
                if next != entry_states[block] {
                    entry_states[block] = next;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
            if round + 1 == MAX_ROUNDS {
                // Did not converge: assume nothing anywhere.
                return vec![Some(Values::default()); self.blocks.len()];
            }
        }
        for _ in 0..NARROW_ROUNDS {
            for &block in &order {
                let incoming = self.incoming_state(block, &entry_states, predecessors_of(block));
                entry_states[block] = self.confined(incoming);
            }
        }
        // A block no edge reaches is still emitted, and could be entered in a
        // way MIR does not spell as an edge; assume nothing about it, so a
        // definition there is never trusted to be bounded.
        let reached: HashSet<usize> = order.iter().copied().collect();
        for (block, state) in entry_states.iter_mut().enumerate() {
            if !reached.contains(&block) {
                *state = Some(Values::default());
            }
        }
        entry_states
    }

    /// Join of every edge state flowing into `block` under `entry_states`.
    ///
    /// Only `block`'s `predecessors` can have an edge into it, so only their
    /// exit states are computed: visiting every block of the function for
    /// every block was quadratic in the function's size each round.
    fn incoming_state(
        &self,
        block: usize,
        entry_states: &[State],
        predecessors: &[usize],
    ) -> State {
        let mut incoming = if block == self.entry {
            Some(self.initial_state())
        } else {
            None
        };
        for &predecessor in predecessors {
            let Some(state) = entry_states.get(predecessor) else {
                continue;
            };
            if state.is_none() {
                continue;
            }
            for (successor, edge) in self.edge_states(predecessor, state) {
                if successor == block {
                    incoming = join_state(&incoming, &edge);
                }
            }
        }
        incoming
    }

    /// The state after `block`'s statements, starting from `state`.
    fn exit_state(&self, block: usize, state: &State) -> State {
        let mut state = state.clone()?;
        for statement in &self.blocks[block].statements {
            self.apply(statement, &mut state);
        }
        Some(state)
    }

    /// Applies one statement's effect on candidate values.
    fn apply(&self, statement: &Statement, state: &mut Values) {
        let (dest, value) = match statement {
            Statement::Assign { dest, value }
            | Statement::AssignPlace {
                place: Place::Local(dest),
                value,
            } => (*dest, value),
            Statement::AssignPlace { .. }
            | Statement::DictEntryUpdate { .. }
            | Statement::StorageLive(_) => return,
        };
        if let Some(&position) = self.candidates.index.get(&dest) {
            self.before(statement, state);
            let given = self.evaluate(value, state).map(|(result, _)| result);
            state.set(position, given);
        }
    }

    /// Value of an integer definition form under `state`, and the integer code
    /// that computes it; `None` while an operand holds nothing yet.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "of any other definition nothing is known"
    )]
    fn evaluate(&self, value: &Rvalue, state: &Values) -> Option<(Value, Form)> {
        if let Some(quotient) = operations::rounded_quotient(value, self.quotients) {
            let dividend = self.operand_value(&quotient.lhs, state)?.whole_range();
            let divisor = self.operand_value(&quotient.rhs, state)?.whole_range();
            let quotient_range = dividend.zip(divisor).and_then(|(a, b)| a.quotient(b));
            // `| 0` cuts a quotient that is no int32, and rounding does not.
            let cuts = matches!(value, Rvalue::Binary { .. });
            if let Some(range) =
                quotient_range.filter(|whole| !cuts || whole.is_within(Range::INT32))
            {
                return Some((Value::whole(range), Form::Quotient));
            }
        }
        Some(match value {
            Rvalue::Use(operand) => (self.operand_value(operand, state)?, Form::Plain),
            Rvalue::Binary { op, lhs, rhs } => operations::binary(
                *op,
                self.operand_value(lhs, state)?,
                self.operand_value(rhs, state)?,
            ),
            Rvalue::Len { .. } | Rvalue::ArrayLength { .. } => (
                Value::number(Interval::new(Some(0), Some(MAX_LENGTH))),
                Form::Plain,
            ),
            _ => (Value::any(), Form::Number),
        })
    }

    /// Value of a candidate local or integral constant; `None` when the local
    /// holds nothing yet. Anything else may be any value.
    fn operand_value(&self, operand: &Operand, state: &Values) -> Option<Value> {
        if let Operand::Const(constant) = operand {
            return Some(
                integral_constant(constant)
                    .map_or_else(Value::any, |value| Value::number(Interval::point(value))),
            );
        }
        match operand
            .local()
            .and_then(|local| self.candidates.index.get(&local))
        {
            Some(&position) => state.get(position),
            None => Some(Value::any()),
        }
    }

    /// The state along each outgoing edge of `block`.
    ///
    /// A `switch` on a comparison of candidates and constants refines both
    /// edges; an edge whose refinement is empty is unreachable. A throw leaves
    /// through the terminator, after every statement, so a handler sees the
    /// same state as the normal edge.
    fn edge_states(&self, block: usize, entry_state: &State) -> Vec<(usize, State)> {
        let exit = self.exit_state(block, entry_state);
        let Some(terminator) = &self.blocks[block].terminator else {
            return Vec::new();
        };
        if let Terminator::Switch {
            cond,
            then_block,
            else_block,
        } = terminator
            && let Some(guard) = self.guard(block, cond)
        {
            return vec![
                self.entering(*then_block, self.refine(&exit, &guard, true)),
                self.entering(*else_block, self.refine(&exit, &guard, false)),
            ];
        }
        terminator
            .successors()
            .into_iter()
            .map(|successor| self.entering(successor, exit.clone()))
            .collect()
    }

    /// The comparison a `switch` condition tests.
    ///
    /// The condition must be defined in the same block by a comparison (through
    /// any number of `!`), and neither compared operand may be redefined between
    /// that comparison and the `switch`.
    fn guard(&self, block: usize, cond: &Operand) -> Option<Guard> {
        let statements = &self.blocks[block].statements;
        let mut target = cond.local()?;
        let mut negated = false;
        let mut cursor = statements.len();
        loop {
            let (position, value) = statements[..cursor].iter().enumerate().rev().find_map(
                |(position, statement)| match statement {
                    Statement::Assign { dest, value } if *dest == target => Some((position, value)),
                    Statement::AssignPlace {
                        place: Place::Local(dest),
                        value,
                    } if *dest == target => Some((position, value)),
                    Statement::Assign { .. }
                    | Statement::AssignPlace { .. }
                    | Statement::DictEntryUpdate { .. }
                    | Statement::StorageLive(_) => None,
                },
            )?;
            match value {
                Rvalue::Unary {
                    op: UnaryOp::Not,
                    operand,
                } => {
                    target = operand.local()?;
                    negated = !negated;
                    cursor = position;
                }
                Rvalue::Binary { op, lhs, rhs }
                    if is_comparison(*op)
                        && is_integer_operand(lhs, self.candidates)
                        && is_integer_operand(rhs, self.candidates) =>
                {
                    let compared: Vec<LocalId> =
                        [lhs, rhs].into_iter().filter_map(Operand::local).collect();
                    let redefined = statements[position + 1..].iter().any(|statement| {
                        matches!(statement,
                            Statement::Assign { dest, .. }
                            | Statement::AssignPlace { place: Place::Local(dest), .. }
                                if compared.contains(dest))
                    });
                    if redefined {
                        return None;
                    }
                    let offsets = compared
                        .iter()
                        .filter_map(|local| self.offset_of(&statements[..position], *local))
                        .filter(|(_, base, _)| {
                            !statements.iter().skip(position).any(|statement| {
                                matches!(statement,
                                    Statement::Assign { dest, .. }
                                    | Statement::AssignPlace { place: Place::Local(dest), .. }
                                        if dest == base)
                            })
                        })
                        .collect();
                    return Some(Guard {
                        op: *op,
                        negated,
                        lhs: lhs.clone(),
                        rhs: rhs.clone(),
                        offsets,
                    });
                }
                _ => return None,
            }
        }
    }

    /// `(compared, base, offset)` when `compared` was last defined in
    /// `statements` as `base + offset` (or `base - c`) for a candidate `base`
    /// that still holds the value the definition read: neither the definition
    /// itself (`i = i - 1`) nor a later statement redefines it.
    fn offset_of(&self, statements: &[Statement], compared: LocalId) -> Option<Offset> {
        let (position, value) = statements.iter().enumerate().rev().find_map(
            |(position, statement)| match statement {
                Statement::Assign { dest, value }
                | Statement::AssignPlace {
                    place: Place::Local(dest),
                    value,
                } if *dest == compared => Some((position, value)),
                Statement::Assign { .. }
                | Statement::AssignPlace { .. }
                | Statement::DictEntryUpdate { .. }
                | Statement::StorageLive(_) => None,
            },
        )?;
        let (base, offset) = match value {
            Rvalue::Binary {
                op: BinOp::Add,
                lhs,
                rhs: Operand::Const(constant),
            }
            | Rvalue::Binary {
                op: BinOp::Add,
                lhs: Operand::Const(constant),
                rhs: lhs,
            } => (lhs.local()?, integral_constant(constant)?),
            Rvalue::Binary {
                op: BinOp::Sub,
                lhs,
                rhs: Operand::Const(constant),
            } => (lhs.local()?, -integral_constant(constant)?),
            _ => return None,
        };
        if !self.candidates.contains(base) {
            return None;
        }
        let redefined = statements[position..].iter().any(|statement| {
            matches!(statement,
                Statement::Assign { dest, .. }
                | Statement::AssignPlace { place: Place::Local(dest), .. } if *dest == base)
        });
        (!redefined).then_some((compared, base, offset))
    }

    /// `state` restricted to the values where the guard's comparison is `sense`.
    ///
    /// A compared temporary that is `base + offset` also bounds `base`, so
    /// `i + 1 < xs.length` bounds `i` itself.
    ///
    /// Only `!=` holds for a `NaN`. So where an ordering or `==` holds, both
    /// operands are numbers; where `!=` holds or an ordering fails, an operand
    /// that may be `NaN` is a reason of its own, and nothing is learned.
    fn refine(&self, state: &State, guard: &Guard, sense: bool) -> State {
        let mut state = state.clone()?;
        let (lhs, rhs) = (&guard.lhs, &guard.rhs);
        let holds = sense != guard.negated;
        let op = if holds { guard.op } else { negate(guard.op) };
        let (Some(left_value), Some(right_value)) = (
            self.operand_value(lhs, &state),
            self.operand_value(rhs, &state),
        ) else {
            return Some(state);
        };
        let nan_explains = op.is_negated_equality() || (!holds && !op.is_equality());
        if nan_explains && (left_value.maybe_nan || right_value.maybe_nan) {
            return Some(state);
        }
        let (left, right) = compared(op, left_value.range, right_value.range);
        if left.is_empty() || right.is_empty() {
            return None;
        }
        // The bounds of `compared` are for whole numbers: `x < 5` leaves 4.5.
        let sides = [
            (lhs, left, left_value.whole),
            (rhs, right, right_value.whole),
        ];
        for (operand, refined, _) in sides.into_iter().filter(|(.., whole)| *whole) {
            if let Some(&position) = operand
                .local()
                .and_then(|local| self.candidates.index.get(&local))
            {
                state.set(position, Some(Value::number(refined)));
            }
        }
        for (compared, base, offset) in &guard.offsets {
            let (Some(&compared), Some(&base)) = (
                self.candidates.index.get(compared),
                self.candidates.index.get(base),
            ) else {
                continue;
            };
            let (Some(compared), Some(current)) = (state.get(compared), state.get(base)) else {
                continue;
            };
            if !compared.whole || !current.whole {
                continue;
            }
            // A sum that rounds to `2^53` can be any of its neighbours; below
            // that the addition was exact.
            let shifted = |bound: Option<i128>| {
                bound
                    .filter(|value| value.abs() < EXACT_LIMIT)
                    .map(|value| value - offset)
            };
            let refined = current
                .range
                .at_least(shifted(compared.range.lo))
                .at_most(shifted(compared.range.hi));
            if refined.is_empty() {
                return None;
            }
            state.set(base, Some(Value::number(refined)));
        }
        Some(state)
    }

    /// Applies one statement to what is known.
    fn advance(&self, statement: &Statement, known: &mut Known, related: Option<&Related>) {
        match related {
            Some(found) => found.apply(self, statement, known),
            None => self.apply(statement, &mut known.values),
        }
    }

    /// The value of each candidate that `statement`, about to run, computes with.
    fn operands_at(
        &self,
        statement: &Statement,
        known: &Known,
        related: Option<&Related>,
    ) -> Values {
        let mut positions: Vec<usize> = Vec::new();
        let mut read = |local: LocalId| positions.extend(self.candidates.index.get(&local));
        statement.read_locals(&mut read);
        if let Statement::Assign { value, .. } | Statement::AssignPlace { value, .. } = statement
            && let Some(quotient) = operations::rounded_quotient(value, self.quotients)
        {
            [&quotient.lhs, &quotient.rhs]
                .into_iter()
                .filter_map(Operand::local)
                .for_each(read);
        }
        related.map_or_else(
            || {
                positions
                    .iter()
                    .map(|position| (*position, known.values.get(*position)))
                    .collect()
            },
            |found| found.narrowed(self, known, &positions),
        )
    }

    /// Per candidate that is never `NaN`: the join of the intervals of all its
    /// reachable definitions.
    ///
    /// A user binding also includes its implicit entry value `0`, a parameter
    /// what the calls give it. Also the
    /// integer code of each reachable definition. What `related` knows narrows the
    /// operands.
    fn definition_hulls(
        &self,
        entry_states: &[State],
        definitions: &Definitions,
        related: Option<&Related>,
    ) -> (Hulls, Forms) {
        let mut forms = Forms::new();
        // Each block is swept once, stopping at its definitions in statement
        // order: replaying the prefix per definition is quadratic in a long block.
        let mut by_block: HashMap<usize, Vec<DefinitionStop>> = HashMap::new();
        let mut values: Vec<Vec<DefinitionValue>> =
            Vec::with_capacity(self.candidates.locals.len());
        for (position, local) in self.candidates.locals.iter().enumerate() {
            let local_definitions = definitions.get(local).map_or(&[][..], Vec::as_slice);
            values.push(vec![None; local_definitions.len()]);
            for (ordinal, definition) in local_definitions.iter().enumerate() {
                by_block.entry(definition.block).or_default().push((
                    definition.statement,
                    position,
                    ordinal,
                ));
            }
        }
        for (block, mut stops) in by_block {
            let Some(state) = entry_states[block].clone() else {
                continue;
            };
            let mut known = Known::at(block, state, related);
            stops.sort_unstable();
            let statements = &self.blocks[block].statements;
            let mut swept = 0;
            for (statement, position, ordinal) in stops {
                for earlier in &statements[swept..statement] {
                    self.advance(earlier, &mut known, related);
                }
                swept = statement;
                let stop = &statements[statement];
                let mut operands = self.operands_at(stop, &known, related);
                self.before(stop, &mut operands);
                values[position][ordinal] = Some(match stop {
                    Statement::Assign { value, .. } | Statement::AssignPlace { value, .. } => {
                        self.evaluate(value, &operands).map(|(result, form)| {
                            forms.insert(Definition { block, statement }, form);
                            result
                        })
                    }
                    Statement::DictEntryUpdate { .. } | Statement::StorageLive(_) => None,
                });
            }
        }
        let mut hulls = HashMap::new();
        for (position, local) in self.candidates.locals.iter().enumerate() {
            let mut hull = self.initial_value(position);
            for value in values[position].iter().flatten() {
                hull = join_value(hull, *value);
            }
            if let Some(hull) = hull
                && !hull.maybe_nan
                && hull.whole
            {
                hulls.insert(*local, hull.range);
            }
        }
        (hulls, forms)
    }
}

/// The integer code of each definition of a candidate that can be reached.
type Forms = HashMap<Definition, Form>;

/// What [`choose_widths`] knows of the definitions.
struct Definers<'body> {
    /// The integer code of each definition of a candidate.
    forms: &'body Forms,
    /// The divisions that a later statement rounds.
    quotients: &'body Quotients,
    /// How many loops each block is in.
    depths: &'body [u32],
    /// The parameters among the candidates.
    parameters: &'body HashMap<LocalId, Value>,
    /// The one of them that a list operation gives.
    index: Option<LocalId>,
    /// The parameters of the program that are integers in every call.
    integers: &'body HashSet<(FuncId, usize)>,
    /// The accepted locals that only hold what an array can have as its length.
    lengths: &'body LocalSet,
}

impl Definers<'_> {
    /// The operands a definition computes with, and its form.
    fn operands<'value>(
        &'value self,
        site: Definition,
        value: &'value Rvalue,
    ) -> (Form, Vec<&'value Operand>) {
        let form = self.forms.get(&site).copied().unwrap_or(Form::Plain);
        (form, operations::operands(value, form, self.quotients))
    }
}

/// A definition's statement, then its candidate's position and its ordinal there.
type DefinitionStop = (usize, usize, usize);

/// One definition's interval: `None` until a reachable sweep has evaluated it.
type DefinitionValue = Option<Option<Value>>;

/// A `switch` condition resolved to the comparison it tests.
struct Guard {
    /// The comparison.
    op: BinOp,
    /// Whether an odd number of `!` stands between it and the switch.
    negated: bool,
    /// Left compared operand.
    lhs: Operand,
    /// Right compared operand.
    rhs: Operand,
    /// `(compared, base, offset)`: a compared local that equals `base + offset`.
    offsets: Vec<Offset>,
}

/// `left` and `right` restricted to the pairs of values `left op right` holds
/// for; an operator that compares nothing leaves both as they are.
fn compared(op: BinOp, left: Interval, right: Interval) -> (Interval, Interval) {
    let one = Some(1);
    let minus = |bound: Option<i128>| bound.zip(one).map(|(a, b)| a - b);
    let plus = |bound: Option<i128>| bound.zip(one).map(|(a, b)| a + b);
    match op {
        BinOp::Lt => (left.at_most(minus(right.hi)), right.at_least(plus(left.lo))),
        BinOp::Lte => (left.at_most(right.hi), right.at_least(left.lo)),
        BinOp::Gt => (left.at_least(plus(right.lo)), right.at_most(minus(left.hi))),
        BinOp::Gte => (left.at_least(right.lo), right.at_most(left.hi)),
        BinOp::Eq | BinOp::StrictEq | BinOp::JsStrictEq | BinOp::JsLooseEq => {
            let both = left.at_least(right.lo).at_most(right.hi);
            (both, both)
        }
        BinOp::NotEq | BinOp::StrictNotEq | BinOp::JsStrictNotEq | BinOp::JsLooseNotEq => {
            (exclude_point(left, right), exclude_point(right, left))
        }
        BinOp::Add
        | BinOp::Sub
        | BinOp::Mul
        | BinOp::Div
        | BinOp::Rem
        | BinOp::And
        | BinOp::Or
        | BinOp::Shl
        | BinOp::Shr
        | BinOp::UShr
        | BinOp::BitAnd
        | BinOp::BitOr
        | BinOp::BitXor
        | BinOp::IMul => (left, right),
    }
}

/// Shrinks `value` by one at a bound equal to the single value `other` holds.
fn exclude_point(value: Interval, other: Interval) -> Interval {
    let (Some(lo), Some(hi)) = (other.lo, other.hi) else {
        return value;
    };
    if lo != hi {
        return value;
    }
    let mut value = value;
    if value.lo == Some(lo) {
        value.lo = Some(lo + 1);
    }
    if value.hi == Some(lo) {
        value.hi = Some(lo - 1);
    }
    value
}

/// The comparison that holds exactly when `op` does not, for operands that are not `NaN`.
const fn negate(op: BinOp) -> BinOp {
    match op.negated() {
        Some(negated) => negated,
        None => op,
    }
}

/// Candidates whose every definition is bounded in the exact range and computed
/// from accepted locals.
///
/// JavaScript's bit operators give an int32 from any number, so one that reads
/// something else is no reason to reject its result: it keeps the operator on
/// `number`s ([`Form::Number`] in `forms`).
fn accepted_locals(
    blocks: &[BasicBlock],
    definitions: &Definitions,
    hulls: &Hulls,
    quotients: &Quotients,
    forms: &mut Forms,
) -> HashSet<LocalId> {
    let mut accepted: HashSet<LocalId> = hulls
        .iter()
        .filter(|(_, hull)| hull.is_bounded())
        .map(|(local, _)| *local)
        .collect();
    loop {
        let mut rejected: Vec<LocalId> = Vec::new();
        for local in &accepted {
            for site in definitions.get(local).into_iter().flatten() {
                let Some(value) = defined_value(blocks, *site) else {
                    continue;
                };
                let form = forms
                    .entry(*site)
                    .or_insert_with(|| operations::unreached_form(value, quotients));
                let reads_rejected = *form != Form::Number
                    && operations::operands(value, *form, quotients)
                        .into_iter()
                        .any(|operand| match operand {
                            Operand::Const(constant) => integral_constant(constant).is_none(),
                            Operand::Copy(_) | Operand::Move(_) => {
                                operand.local().is_none_or(|read| !accepted.contains(&read))
                            }
                        });
                if !reads_rejected {
                    continue;
                }
                if matches!(value, Rvalue::Binary { op, .. } if operations::is_bit_operation(*op)) {
                    *form = Form::Number;
                } else {
                    rejected.push(*local);
                }
            }
        }
        if rejected.is_empty() {
            return accepted;
        }
        for local in rejected {
            accepted.remove(&local);
        }
    }
}

/// Union-find root of `local`.
fn find(parents: &mut HashMap<LocalId, LocalId>, local: LocalId) -> LocalId {
    let parent = *parents.entry(local).or_insert(local);
    if parent == local {
        return local;
    }
    let root = find(parents, parent);
    parents.insert(local, root);
    root
}

/// Merges the union-find groups of `left` and `right`.
fn union(parents: &mut HashMap<LocalId, LocalId>, left: LocalId, right: LocalId) {
    let (left, right) = (find(parents, left), find(parents, right));
    parents.insert(left, right);
}

/// Chooses each accepted local's Rust width.
///
/// Locals that are combined (`a + b`, a copy) or compared with each other share
/// one width so every integer-closed operation is between equal Rust types. The
/// group is `usize` when every value of every member is non-negative and no
/// member meets a negative constant, else `i64`. Groups that are neither
/// list-indexed, counters (see [`useful_locals`]), made of [`compared_lengths`]
/// nor [`profitable`] are left out.
fn choose_widths(
    blocks: &[BasicBlock],
    accepted: &HashSet<LocalId>,
    hulls: &Hulls,
    definers: &Definers<'_>,
    [indexed, reassigned, stepped, lengths]: [&HashSet<LocalId>; 4],
) -> HashMap<LocalId, IntWidth> {
    let mut parents: HashMap<LocalId, LocalId> = HashMap::new();
    let mut signed_roots: HashSet<LocalId> = HashSet::new();
    let mut signed_members: Vec<LocalId> = accepted
        .iter()
        .copied()
        .filter(|local| {
            hulls
                .get(local)
                .is_some_and(|hull| hull.lo.is_none_or(|lo| lo < 0))
        })
        .collect();
    for (block_index, block) in blocks.iter().enumerate() {
        for (statement_index, statement) in block.statements.iter().enumerate() {
            let (dest, value) = match statement {
                Statement::Assign { dest, value }
                | Statement::AssignPlace {
                    place: Place::Local(dest),
                    value,
                } => (*dest, value),
                Statement::AssignPlace { .. }
                | Statement::DictEntryUpdate { .. }
                | Statement::StorageLive(_) => continue,
            };
            if accepted.contains(&dest) {
                let site = Definition {
                    block: block_index,
                    statement: statement_index,
                };
                let (form, operands) = definers.operands(site, value);
                if !form.shares_width() {
                    continue;
                }
                let steps = matches!(
                    form,
                    Form::Direct {
                        op: BinOp::Add | BinOp::Sub,
                        ..
                    }
                );
                for operand in operands {
                    if let Some(read) = operand.local() {
                        union(&mut parents, dest, read);
                    } else if !steps && negative_constant_magnitude(operand).is_some() {
                        // `i + -1` is `i - 1`; nothing else drops a sign.
                        signed_members.push(dest);
                    }
                }
                continue;
            }
            if let Some((lhs, rhs)) = accepted_comparison(value, accepted) {
                let locals: Vec<LocalId> = [&lhs, &rhs]
                    .into_iter()
                    .filter_map(Operand::local)
                    .collect();
                if let [left, right] = locals[..] {
                    union(&mut parents, left, right);
                }
                let negative_constant = [&lhs, &rhs].into_iter().any(|operand| {
                    matches!(operand, Operand::Const(constant)
                        if integral_constant(constant).is_some_and(|number| number < 0))
                });
                if negative_constant {
                    signed_members.extend(locals);
                }
            }
        }
    }
    for local in signed_members {
        let root = find(&mut parents, local);
        signed_roots.insert(root);
    }
    let mut roots_of = |set: &HashSet<LocalId>| -> HashSet<LocalId> {
        set.iter()
            .filter(|local| accepted.contains(local))
            .map(|local| find(&mut parents, *local))
            .collect()
    };
    let stepped_roots = roots_of(stepped);
    let mut useful_roots = roots_of(indexed);
    useful_roots.extend(
        roots_of(reassigned)
            .into_iter()
            .filter(|root| stepped_roots.contains(root)),
    );
    let members: Vec<(LocalId, LocalId)> = accepted
        .iter()
        .map(|local| (*local, find(&mut parents, *local)))
        .collect();
    let mixed_roots: HashSet<LocalId> = members
        .iter()
        .filter(|(local, _)| !lengths.contains(local))
        .map(|(_, root)| *root)
        .collect();
    useful_roots.extend(
        members
            .iter()
            .map(|(_, root)| *root)
            .filter(|root| !mixed_roots.contains(root)),
    );
    useful_roots.extend(profitable(blocks, &members, definers));
    members
        .into_iter()
        .filter(|(_, root)| useful_roots.contains(root))
        .map(|(local, root)| {
            let width = if signed_roots.contains(&root) {
                IntWidth::I64
            } else {
                IntWidth::Usize
            };
            (local, width)
        })
        .collect()
}

/// The groups whose operators gain more than their conversions cost.
///
/// A gain is an operator that is cheaper on integers ([`Form::gain`]), a cost is
/// a read of a member where a `number` is wanted, and passing a member to an
/// integer parameter saves one; each counts eight times as much per loop around
/// it.
fn profitable(
    blocks: &[BasicBlock],
    members: &[(LocalId, LocalId)],
    definers: &Definers<'_>,
) -> HashSet<LocalId> {
    let roots: HashMap<LocalId, LocalId> = members.iter().copied().collect();
    let divided = divided_quotients(blocks, definers.forms, definers.quotients, |local| {
        roots.contains_key(&local)
    });
    let mut scores: HashMap<LocalId, i64> = HashMap::new();
    let mut score = |local: LocalId, block: usize, points: i64| {
        if let Some(root) = roots.get(&local) {
            let depth = definers.depths.get(block).copied().unwrap_or(0).min(8);
            let total = scores.entry(*root).or_default();
            *total = total.saturating_add(points.saturating_mul(8_i64.saturating_pow(depth)));
        }
    };
    for (block_index, block) in blocks.iter().enumerate() {
        for (statement_index, statement) in block.statements.iter().enumerate() {
            let site = Definition {
                block: block_index,
                statement: statement_index,
            };
            if divided.contains(&site) {
                continue;
            }
            let mut reads_number = true;
            if let Statement::Assign { value, .. } | Statement::AssignPlace { value, .. } =
                statement
            {
                if let Some(dest) = statement.defs()
                    && roots.contains_key(&dest)
                {
                    let (form, operands) = definers.operands(site, value);
                    if operands.iter().any(|operand| operand.local().is_some()) {
                        score(dest, block_index, form.gain());
                    }
                    reads_number = form == Form::Number;
                } else if let Rvalue::Binary { op, lhs, rhs } = value
                    && is_comparison(*op)
                {
                    let is_integer = |operand: &Operand| match operand {
                        Operand::Const(constant) => integral_constant(constant).is_some(),
                        Operand::Copy(_) | Operand::Move(_) => operand
                            .local()
                            .is_some_and(|local| roots.contains_key(&local)),
                    };
                    reads_number = !is_integer(lhs) || !is_integer(rhs);
                } else if let Some(length) = allocated_length(value) {
                    reads_number = !definers.lengths.contains(&length);
                }
            }
            if reads_number {
                statement.read_locals(|local| score(local, block_index, -1));
            }
        }
        if let Some(Terminator::Call {
            callee: Callee::Static(callee, _),
            args,
            ..
        }) = &block.terminator
        {
            for (position, arg) in args.iter().enumerate() {
                // Here it is a `number` that would be converted.
                let is_integer = definers.integers.contains(&(*callee, position));
                let points = if is_integer { 1 } else { -1 };
                arg.read_locals(&mut |local| score(local, block_index, points));
            }
        } else if let Some(terminator) = &block.terminator {
            terminator.reads(|operand| {
                operand.read_locals(&mut |local| score(local, block_index, -1));
            });
        }
    }
    // A call may have to convert the argument. That is counted here, once. A list
    // operation has the integer, and would have to convert it to a `number`.
    for parameter in definers.parameters.keys() {
        let points = if Some(*parameter) == definers.index {
            1
        } else {
            -1
        };
        score(*parameter, usize::MAX, points);
    }
    scores
        .into_iter()
        .filter(|(_, total)| *total > 0)
        .map(|(root, _)| root)
        .collect()
}

/// The operands of a comparison that stays integer-closed after retyping.
///
/// Both sides must be accepted locals or integral constants, and at least one
/// side an accepted local.
fn accepted_comparison(value: &Rvalue, accepted: &HashSet<LocalId>) -> Option<(Operand, Operand)> {
    let Rvalue::Binary { op, lhs, rhs } = value else {
        return None;
    };
    let is_integer = |operand: &Operand| match operand {
        Operand::Const(constant) => integral_constant(constant).is_some(),
        Operand::Copy(_) | Operand::Move(_) => operand
            .local()
            .is_some_and(|local| accepted.contains(&local)),
    };
    let any_local = [lhs, rhs]
        .into_iter()
        .any(|operand| operand.local().is_some());
    (is_comparison(*op) && is_integer(lhs) && is_integer(rhs) && any_local)
        .then(|| (lhs.clone(), rhs.clone()))
}

/// The divisions that the statements which round them now do themselves.
fn divided_quotients(
    blocks: &[BasicBlock],
    forms: &Forms,
    quotients: &Quotients,
    is_retyped: impl Fn(LocalId) -> bool,
) -> HashSet<Definition> {
    let mut divided = HashSet::new();
    for (site, form) in forms {
        let is_kept = blocks
            .get(site.block)
            .and_then(|block| block.statements.get(site.statement)?.defs())
            .is_some_and(&is_retyped);
        if *form == Form::Quotient
            && is_kept
            && let Some(value) = defined_value(blocks, *site)
            && let Some(quotient) = operations::rounded_quotient(value, quotients)
        {
            divided.insert(Definition {
                block: quotient.block,
                statement: quotient.statement,
            });
        }
    }
    divided
}

/// Rewrites one body after the widths are chosen.
struct Rewriter<'body> {
    /// The body's locals; conversion temporaries are appended.
    locals: &'body mut Vec<LocalDecl>,
    /// Retyped locals and their widths.
    widths: &'body HashMap<LocalId, IntWidth>,
    /// The interned `Float` type.
    float: TypeId,
    /// The crate's types, to recognize list bases.
    types: &'body mut TypeInterner,
    /// The integer code of each definition.
    forms: &'body Forms,
    /// The accepted locals that only hold what an array can have as its length.
    lengths: &'body LocalSet,
    /// The divisions that a later statement rounds.
    quotients: &'body Quotients,
    /// The parameters of the program that became integers.
    parameters: &'body ParameterWidths,
    /// Where the block being rewritten is in the source.
    span: Span,
}

impl Rewriter<'_> {
    /// Whether `local` was retyped.
    fn is_retyped(&self, local: LocalId) -> bool {
        self.widths.contains_key(&local)
    }

    /// Whether `operand` is a retyped local or an integral constant.
    fn is_integer_side(&self, operand: &Operand) -> bool {
        match operand {
            Operand::Const(constant) => integral_constant(constant).is_some(),
            Operand::Copy(_) | Operand::Move(_) => {
                operand.local().is_some_and(|local| self.is_retyped(local))
            }
        }
    }

    /// Whether `value` compares retyped locals and integral constants only
    /// (at least one local), so it stays an integer comparison.
    fn is_integer_comparison(&self, value: &Rvalue) -> bool {
        matches!(value, Rvalue::Binary { op, lhs, rhs }
            if is_comparison(*op)
                && self.is_integer_side(lhs)
                && self.is_integer_side(rhs)
                && (lhs.local().is_some() || rhs.local().is_some()))
    }

    /// Rewrites every statement and the terminator of the block at `index`,
    /// without the divisions in `divided`.
    fn rewrite_block(
        &mut self,
        index: usize,
        block: &mut BasicBlock,
        divided: &HashSet<Definition>,
    ) {
        self.span = block.span;
        let statements = std::mem::take(&mut block.statements);
        let mut rewritten = Vec::with_capacity(statements.len());
        for (position, mut statement) in statements.into_iter().enumerate() {
            let site = Definition {
                block: index,
                statement: position,
            };
            if divided.contains(&site) {
                continue;
            }
            let mut prelude = Vec::new();
            self.rewrite_statement(site, &mut statement, &mut prelude);
            rewritten.extend(prelude);
            rewritten.push(statement);
        }
        if let Some(terminator) = &mut block.terminator {
            let mut prelude = Vec::new();
            self.rewrite_terminator(terminator, &mut prelude);
            rewritten.extend(prelude);
        }
        block.statements = rewritten;
    }

    /// Rewrites one statement, pushing any conversion it needs onto `prelude`.
    fn rewrite_statement(
        &mut self,
        site: Definition,
        statement: &mut Statement,
        prelude: &mut Vec<Statement>,
    ) {
        match statement {
            Statement::Assign { dest, value }
            | Statement::AssignPlace {
                place: Place::Local(dest),
                value,
            } if self.is_retyped(*dest) => {
                let width = self.widths[dest];
                if matches!(value, Rvalue::Len { .. } | Rvalue::ArrayLength { .. }) {
                    // The measured value is a container, but it may be an
                    // element read whose index needs the usual treatment.
                    self.rewrite_rvalue(value, prelude);
                } else {
                    let form = self.forms.get(&site).copied().unwrap_or(Form::Plain);
                    self.rewrite_integer_definition(value, form, width, prelude);
                }
            }
            Statement::Assign { value, .. } if self.is_integer_comparison(value) => {
                if let Rvalue::Binary { lhs, rhs, .. } = value {
                    integer_constant_operand(lhs);
                    integer_constant_operand(rhs);
                }
            }
            Statement::Assign { value, .. } => self.rewrite_rvalue(value, prelude),
            Statement::AssignPlace { place, value } => {
                self.rewrite_place(place, prelude);
                self.rewrite_rvalue(value, prelude);
            }
            Statement::DictEntryUpdate {
                index,
                default,
                value,
                ..
            } => {
                self.rewrite_number_operand(index, prelude);
                self.rewrite_number_operand(default, prelude);
                self.rewrite_rvalue(value, prelude);
            }
            Statement::StorageLive(_) => {}
        }
    }

    /// Rewrites an integer definition to the code its form names.
    fn rewrite_integer_definition(
        &mut self,
        value: &mut Rvalue,
        form: Form,
        width: IntWidth,
        prelude: &mut Vec<Statement>,
    ) {
        if let Some(result) = constant_result(value, form, self.quotients) {
            *value = Rvalue::Use(Operand::Const(Constant::Int(result)));
            return;
        }
        match form {
            Form::Plain => {
                if let Rvalue::Use(operand) = value {
                    integer_constant_operand(operand);
                }
            }
            Form::Direct { op, count } => {
                if let Rvalue::Binary {
                    op: source,
                    lhs,
                    rhs,
                } = value
                {
                    if let Some(kept) = operations::unchanged_operand(op, lhs, rhs) {
                        *value = Rvalue::Use(kept.clone());
                        return;
                    }
                    *source = op;
                    if let Some(bits) = count {
                        *rhs = Operand::Const(Constant::Int(bits));
                    }
                    if width == IntWidth::Usize {
                        subtract_negative_constant(source, lhs, rhs);
                    }
                    integer_constant_operand(lhs);
                    integer_constant_operand(rhs);
                }
            }
            Form::Unsigned { count } => {
                if let Rvalue::Binary { op, lhs, rhs } = value {
                    integer_constant_operand(lhs);
                    integer_constant_operand(rhs);
                    *op = BinOp::Shr;
                    *lhs = if let Operand::Const(Constant::Int(word)) = lhs {
                        Operand::Const(Constant::Int(*word & i64::from(u32::MAX)))
                    } else {
                        let word = Rvalue::Binary {
                            op: BinOp::BitAnd,
                            lhs: lhs.clone(),
                            rhs: Operand::Const(Constant::Int(i64::from(u32::MAX))),
                        };
                        self.temporary(width, word, prelude)
                    };
                    if let Some(bits) = count {
                        *rhs = Operand::Const(Constant::Int(bits));
                    }
                }
            }
            Form::Quotient => {
                if let Some(quotient) = operations::rounded_quotient(value, self.quotients) {
                    let (mut lhs, mut rhs) = (quotient.lhs.clone(), quotient.rhs.clone());
                    integer_constant_operand(&mut lhs);
                    integer_constant_operand(&mut rhs);
                    *value = Rvalue::Binary {
                        op: BinOp::Div,
                        lhs,
                        rhs,
                    };
                }
            }
            Form::Int32 => self.rewrite_wrapping(value, prelude),
            Form::Number => self.rewrite_rvalue(value, prelude),
        }
    }

    /// Computes a bit operation on `i32`s and widens the result. With an operand
    /// that did not become an integer, it stays the operator on `number`s.
    fn rewrite_wrapping(&mut self, value: &mut Rvalue, prelude: &mut Vec<Statement>) {
        let Rvalue::Binary { op, lhs, rhs } = value else {
            return;
        };
        if !self.is_integer_side(lhs) || !self.is_integer_side(rhs) {
            self.rewrite_rvalue(value, prelude);
            return;
        }
        if let Some(kept) = operations::unchanged_operand(*op, lhs, rhs) {
            // `x | 0` only cuts `x` to 32 bits.
            let word = Rvalue::PrimitiveCast {
                op: PrimitiveCastOp::ToInt32,
                operand: kept.clone(),
            };
            *value = Rvalue::PrimitiveCast {
                op: PrimitiveCastOp::ToInt32,
                operand: self.temporary(IntWidth::I32, word, prelude),
            };
            return;
        }
        let is_shift = matches!(op, BinOp::Shl | BinOp::Shr);
        let word = self.int32_operand(lhs, operations::int32_constant, prelude);
        let other = if is_shift {
            self.int32_operand(rhs, operations::shift_count, prelude)
        } else {
            self.int32_operand(rhs, operations::int32_constant, prelude)
        };
        let Some((left, right)) = word.zip(other) else {
            debug_assert!(false, "an integer operand has no 32 bits");
            self.rewrite_rvalue(value, prelude);
            return;
        };
        let wrapped = Rvalue::Binary {
            op: *op,
            lhs: left,
            rhs: right,
        };
        *value = Rvalue::PrimitiveCast {
            op: PrimitiveCastOp::ToInt32,
            operand: self.temporary(IntWidth::I32, wrapped, prelude),
        };
    }

    /// An integer operand as an `i32`; `constant` says which one a constant is.
    fn int32_operand(
        &mut self,
        operand: &Operand,
        constant: operations::Low,
        prelude: &mut Vec<Statement>,
    ) -> Option<Operand> {
        if let Operand::Const(value) = operand {
            return constant(value).map(Operand::Const);
        }
        let word = Rvalue::PrimitiveCast {
            op: PrimitiveCastOp::ToInt32,
            operand: operand.clone(),
        };
        Some(self.temporary(IntWidth::I32, word, prelude))
    }

    /// A read of a fresh integer temporary that holds `value`.
    fn temporary(
        &mut self,
        width: IntWidth,
        value: Rvalue,
        prelude: &mut Vec<Statement>,
    ) -> Operand {
        let ty = self.types.intern(Type::FixedInt(width));
        let dest = LocalId(u32::try_from(self.locals.len()).unwrap_or(u32::MAX));
        self.locals.push(LocalDecl {
            ty,
            kind: LocalKind::Temp,
            span: self.span,
            init: crate::LocalInit::Definite,
        });
        prelude.push(Statement::Assign { dest, value });
        Operand::Move(Place::Local(dest))
    }

    /// Rewrites every operand of a non-integer rvalue.
    fn rewrite_rvalue(&mut self, value: &mut Rvalue, prelude: &mut Vec<Statement>) {
        if let Rvalue::ListFromLength {
            length,
            length_checked: checked,
        }
        | Rvalue::ListWithCapacity {
            capacity: length,
            capacity_checked: checked,
        } = value
            && length
                .local()
                .is_some_and(|local| self.is_retyped(local) && self.lengths.contains(&local))
        {
            // An integer that is a length needs no check, and no conversion.
            *checked = false;
            return;
        }
        value.reads_mut(|operand| self.rewrite_number_operand(operand, prelude));
    }

    /// Rewrites one operand in a `number` context.
    ///
    /// A retyped local is replaced by a fresh `Float` temporary holding its
    /// exact conversion; an element read keeps a retyped index on a list.
    fn rewrite_number_operand(&mut self, operand: &mut Operand, prelude: &mut Vec<Statement>) {
        match operand {
            Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local))
                if self.is_retyped(*local) =>
            {
                let converted = self.converted(*local, prelude);
                *operand = Operand::Move(Place::Local(converted));
            }
            Operand::Copy(place) | Operand::Move(place) => self.rewrite_place(place, prelude),
            Operand::Const(_) => {}
        }
    }

    /// Rewrites the index operand inside a place.
    ///
    /// A list element index is an integer context (the emitter turns a
    /// `FixedInt` index straight into a `usize`); any other indexed container
    /// (a dictionary keyed by `number`, a global) gets the `f64` it expects.
    fn rewrite_place(&mut self, place: &mut Place, prelude: &mut Vec<Statement>) {
        match place {
            Place::Index { base, index, .. } => {
                let base_is_list = self.base_is_list(*base);
                match index.as_mut() {
                    Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local))
                        if self.is_retyped(*local) && base_is_list => {}
                    other @ (Operand::Copy(_) | Operand::Move(_) | Operand::Const(_)) => {
                        self.rewrite_number_operand(other, prelude);
                    }
                }
            }
            Place::Global {
                projection: GlobalProjection::Index { index, .. },
                ..
            } => self.rewrite_number_operand(index, prelude),
            Place::Local(_) | Place::Field { .. } | Place::Global { .. } => {}
        }
    }

    /// Whether `base` is a list local.
    fn base_is_list(&self, base: LocalId) -> bool {
        self.locals
            .get(base.0 as usize)
            .is_some_and(|decl| matches!(self.types.get(decl.ty), Some(Type::List(_))))
    }

    /// Rewrites the operands a terminator reads in `number` contexts.
    fn rewrite_terminator(&mut self, terminator: &mut Terminator, prelude: &mut Vec<Statement>) {
        match terminator {
            Terminator::Call { args, callee, .. } => {
                if let Callee::Static(function, _) = callee {
                    for (position, arg) in args.iter_mut().enumerate() {
                        match self.parameters.get(&(*function, position)) {
                            Some(width) => self.rewrite_argument(arg, *width, prelude),
                            None => self.rewrite_number_operand(arg, prelude),
                        }
                    }
                    return;
                }
                match callee {
                    Callee::Indirect(operand) => {
                        self.rewrite_number_operand(operand, prelude);
                    }
                    Callee::Op(op, _) => {
                        op.reads_mut(|operand| self.rewrite_number_operand(operand, prelude));
                    }
                    Callee::Static(_, _) | Callee::Builtin(_) | Callee::BaseInit(_) => {}
                }
                for arg in args {
                    self.rewrite_number_operand(arg, prelude);
                }
            }
            Terminator::Await {
                future: operand, ..
            }
            | Terminator::Switch { cond: operand, .. }
            | Terminator::Match {
                scrutinee: operand, ..
            }
            | Terminator::Return(operand)
            | Terminator::Throw(operand) => self.rewrite_number_operand(operand, prelude),
            Terminator::Goto(_) => {}
        }
    }

    /// Rewrites the argument for a parameter that is an integer of `width`.
    ///
    /// The range of the parameter covers it, so a conversion is exact.
    fn rewrite_argument(
        &mut self,
        arg: &mut Operand,
        width: IntWidth,
        prelude: &mut Vec<Statement>,
    ) {
        if arg.local().and_then(|local| self.widths.get(&local)) == Some(&width) {
            return;
        }
        integer_constant_operand(arg);
        if !matches!(arg, Operand::Const(Constant::Int(_))) {
            if arg.local().is_none() {
                self.rewrite_number_operand(arg, prelude);
            }
            let converted = Rvalue::PrimitiveCast {
                op: PrimitiveCastOp::ToInt32,
                operand: arg.clone(),
            };
            *arg = self.temporary(width, converted, prelude);
        }
    }

    /// A fresh `Float` temporary assigned the exact conversion of `local`.
    fn converted(&mut self, local: LocalId, prelude: &mut Vec<Statement>) -> LocalId {
        let span = self.locals[local.0 as usize].span;
        let temp = LocalId(u32::try_from(self.locals.len()).unwrap_or(u32::MAX));
        self.locals.push(LocalDecl {
            ty: self.float,
            kind: LocalKind::Temp,
            span,
            init: crate::LocalInit::Definite,
        });
        prelude.push(Statement::Assign {
            dest: temp,
            value: Rvalue::PrimitiveCast {
                op: PrimitiveCastOp::ToFloat,
                operand: Operand::Copy(Place::Local(local)),
            },
        });
        temp
    }
}

/// What an operator on two constants gives. Rust would have no type for them.
fn constant_result(value: &Rvalue, form: Form, quotients: &Quotients) -> Option<i64> {
    let constant = |operand: &Operand| match operand {
        Operand::Const(constant) => integral_constant(constant),
        Operand::Copy(_) | Operand::Move(_) => None,
    };
    let [lhs, rhs] = operations::operands(value, form, quotients)[..] else {
        return None;
    };
    // A count that is known may still be read from a local.
    let right = form.count().map(i128::from).or_else(|| constant(rhs))?;
    let result = check::expected(form, value, constant(lhs)?, right);
    i64::try_from(integral_constant(&Constant::Float(result))?).ok()
}

/// Writes `a + -1` as `a - 1`, and `a - -1` as `a + 1`, for a type without a sign.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "no other operator takes a constant's sign"
)]
fn subtract_negative_constant(op: &mut BinOp, lhs: &mut Operand, rhs: &mut Operand) {
    let opposite = match op {
        BinOp::Add => BinOp::Sub,
        BinOp::Sub => BinOp::Add,
        _ => return,
    };
    if let Some(magnitude) = negative_constant_magnitude(rhs) {
        *op = opposite;
        *rhs = Operand::Const(Constant::Int(magnitude));
    } else if *op == BinOp::Add
        && let Some(magnitude) = negative_constant_magnitude(lhs)
    {
        *op = BinOp::Sub;
        *lhs = std::mem::replace(rhs, Operand::Const(Constant::Int(magnitude)));
    }
}

/// Replaces an integral `Float` constant operand by the equal `Int` constant.
fn integer_constant_operand(operand: &mut Operand) {
    if let Operand::Const(constant) = operand
        && let Some(value) = integral_constant(constant)
        && let Ok(value) = i64::try_from(value)
    {
        *constant = Constant::Int(value);
    }
}

/// The magnitude of a negative integral constant operand.
fn negative_constant_magnitude(operand: &Operand) -> Option<i64> {
    let Operand::Const(constant) = operand else {
        return None;
    };
    let value = match constant {
        Constant::Int(value) => i128::from(*value),
        other @ (Constant::Bool(_)
        | Constant::Float(_)
        | Constant::BigInt(_)
        | Constant::PyInt(_)
        | Constant::String(_)
        | Constant::StringUnits(_)
        | Constant::Variant(..)
        | Constant::Symbol(_)
        | Constant::Undefined
        | Constant::None
        | Constant::Declined) => integral_constant(other)?,
    };
    (value < 0).then(|| i64::try_from(-value).ok()).flatten()
}

#[cfg(test)]
#[expect(
    clippy::arithmetic_side_effects,
    reason = "the specification adds integers below 2^101 in `i128`"
)]
mod interval_properties;

#[cfg(test)]
mod tests {
    //! Behavioral and type-preservation checks for [`super::IntegerRange`].
    //!
    //! Each positive test pins the retyped local's width and the integer-closed
    //! forms it appears in; each negative test pins a shape the analysis must
    //! NOT prove, so it keeps its `f64`.

    use super::Interval;
    use crate::{format_compact, lower_hir, opt, validate};
    use smelt_frontend_ts::{HirCtx, to_hir};
    use smelt_hir::FileId;

    /// The cases [`Interval`] shares with its `AnTT` model
    /// (`proofs/cases/intervals.json`, format in `docs/antt-proofs.md`).
    #[test]
    fn intervals_answer_the_shared_cases() {
        // Tests run in the package folder.
        let path = "../../proofs/cases/intervals.json";
        let text = std::fs::read_to_string(path).unwrap_or_default();
        let file: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
        let ends = |value: &serde_json::Value| {
            Interval::new(
                value
                    .get(0)
                    .and_then(serde_json::Value::as_i64)
                    .map(i128::from),
                value
                    .get(1)
                    .and_then(serde_json::Value::as_i64)
                    .map(i128::from),
            )
        };
        let mut ran = 0_usize;
        for case in file
            .get("cases")
            .into_iter()
            .filter_map(serde_json::Value::as_array)
            .flatten()
        {
            let (left, right) = (ends(&case["left"]), ends(&case["right"]));
            let result = match case["op"].as_str() {
                Some("add") => left.add(right),
                Some("sub") => left.sub(right),
                Some("join") => left.join(right),
                Some("widen") => {
                    let thresholds: Vec<i128> = case["thresholds"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(serde_json::Value::as_i64)
                        .map(i128::from)
                        .collect();
                    left.widen(right, &thresholds)
                }
                other => {
                    assert_eq!(other, Some("mul"), "only the product is not in `Interval`");
                    continue;
                }
            };
            assert_eq!(result, ends(&case["result"]), "{case}");
            ran += 1;
        }
        assert!(ran > 0, "{path} has no case to run");
    }

    /// Lowers `source` to optimized, validated MIR text.
    fn optimized(source: &str) -> String {
        let mut ctx = HirCtx::new();
        to_hir(source, FileId(0), &mut ctx)
            .unwrap_or_else(|error| panic!("HIR lowering failed: {error:?}"));
        let mut mir =
            lower_hir(&ctx.krate).unwrap_or_else(|error| panic!("MIR lowering failed: {error:?}"));
        opt::optimize(&mut mir);
        let errors = validate(&mir);
        assert!(errors.is_empty(), "invalid MIR: {errors:?}");
        format_compact(&mir)
    }

    /// Only the length says how far `index` goes where it steps, and nothing reads
    /// that length any more there.
    #[test]
    fn index_below_a_length_that_is_no_longer_read_is_usize() {
        let output = optimized(
            "function f(data: number[], keep: (item: number) => boolean): number { let index = 0; \
             while (index < data.length && keep(data[index]!)) { index += 1; } return index; }",
        );
        assert_eq!(binding_type(&output, "f", "index"), "usize", "{output}");
    }

    /// Every constant is a threshold the index is widened to, one each round. With
    /// too many the rounds run out and no state says anything, but the length is
    /// still what its definition gives.
    #[test]
    fn index_below_a_length_beside_many_constants_is_usize() {
        let constants: Vec<String> = (1..=24_u8).map(|k| format!("{k}00 + held")).collect();
        let output = optimized(&format!(
            "function f(rows: number[], held: number): number[] {{ \
             for (const row of rows) {{ console.log(row); }} return [{}]; }}",
            constants.join(", ")
        ));
        assert!(output.contains("!inb"), "{output}");
    }

    /// The same walk up to a bound that can be any number: its range has no end to
    /// give.
    #[test]
    fn index_below_an_unknown_bound_that_is_no_longer_read_stays_float() {
        let output = optimized(
            "export function f(data: number[], end: number, keep: (item: number) => boolean): \
             number { let index = 0; \
             while (index < end * 2 && keep(data[index]!)) { index += 1; } return index; }",
        );
        assert_eq!(binding_type(&output, "f", "index"), "Float", "{output}");
    }

    /// A retyped local read twice by one multi-argument op (`out.push(j, j)`)
    /// optimizes to valid MIR and keeps its integer type. The frontend once
    /// stored every push but the last in the body's ENTRY block, so the first
    /// `j` was read before the loop assigned it; this pass then converted that
    /// read and the validator rejected the function.
    #[test]
    fn multi_argument_push_of_a_retyped_loop_local_is_valid() {
        let output = optimized(
            "function f(): number[] { let i = 0; const out: number[] = []; \
             while (i < 5) { const j = i; out.push(j, j); i = i + 2; } return out; }",
        );
        assert_eq!(binding_type(&output, "f", "j"), "usize", "{output}");
        let body = output
            .split("\n\n")
            .find(|chunk| chunk.trim_start().starts_with("fn f "))
            .unwrap_or_default();
        assert_eq!(body.matches("list_extend").count(), 1, "{body}");
        assert!(!body.contains("binding_check"), "{body}");
    }

    /// The declared type of the user binding `name` in the MIR text of `function`.
    fn binding_type(output: &str, function: &str, name: &str) -> String {
        let header = format!("fn {function} ");
        let body = output
            .split("\n\n")
            .find(|chunk| chunk.trim_start().starts_with(&header))
            .unwrap_or_else(|| panic!("no function {function} in:\n{output}"));
        let needle = format!(" user {name}: ");
        let line = body
            .lines()
            .find(|line| line.contains(&needle))
            .unwrap_or_else(|| panic!("no binding {name} in {function}:\n{body}"));
        line.split(&needle)
            .nth(1)
            .unwrap_or_default()
            .trim()
            .to_owned()
    }

    #[test]
    fn index_counter_bounded_by_length_is_usize() {
        let output = optimized(
            "function total(xs: number[]): number {\n  let s = 0;\n  for (let i = 0; i < xs.length; i++) {\n    s += xs[i];\n  }\n  return s;\n}\nconsole.log(total([1, 2]));\n",
        );
        assert_eq!(binding_type(&output, "total", "i"), "usize", "{output}");
        assert_eq!(binding_type(&output, "total", "s"), "Float", "{output}");
        // The index is the integer itself, and the length is compared as one.
        assert!(output.contains("copy %0[copy %2]"), "{output}");
        assert!(output.contains("= copy %2 < move %3"), "{output}");
        assert!(output.contains("= move %2 + 1\n"), "{output}");
        assert!(!output.contains("primitive_cast_float copy %2"), "{output}");
    }

    /// A `forEach` whose callback may add to its list stops at the starting
    /// length as well ([`crate::opt::method_walk_bound`]); its counter and both
    /// lengths stay integers.
    #[test]
    fn counter_of_a_for_each_that_adds_to_its_list_is_usize() {
        let output = optimized(
            "function grow(xs: number[]): void {\n  xs.forEach((x) => {\n    xs.push(x);\n  });\n}\nconsole.log(grow([1, 2]));\n",
        );
        let body = output
            .split("\n\n")
            .find(|chunk| chunk.trim_start().starts_with("fn grow "))
            .unwrap_or_default();
        assert_eq!(body.matches(": usize").count(), 3, "{body}");
        assert_eq!(body.matches(" < ").count(), 2, "{body}");
        assert!(!body.contains("primitive_cast_float"), "{body}");
    }

    /// A `catch` that rejoins the loop keeps the counter's bounds: a throw
    /// carries the values of the block it leaves, not arbitrary ones.
    #[test]
    fn counter_of_a_loop_with_a_rejoining_catch_is_usize() {
        let output = optimized(
            "function risky(n: number): number { if (n > 2) throw new Error('big'); return n; }\n\
             function total(xs: number[]): number { let s = 0; \
             for (let i = 0; i < xs.length; i++) { try { s += risky(xs[i]); } catch { s -= 1; } } \
             return s; }\nconsole.log(total([1, 5]));\n",
        );
        assert_eq!(binding_type(&output, "total", "i"), "usize", "{output}");
    }

    /// A counter the `try` steps below zero before the throw keeps its sign,
    /// one the handler moves without a bound keeps its `f64`, and a value
    /// computed after the `catch` rejoins counts what the throw left behind.
    #[test]
    fn counter_moved_around_a_throw_keeps_what_the_handler_can_see() {
        let output = optimized(
            "function risky(n: number): number { if (n > 2) throw new Error('big'); return n; }\n\
             function signed(xs: number[]): number { let s = 0; \
             for (let i = 0; i < xs.length; i++) { let j = i; \
             try { j = j - 1; risky(i); j = j + 1; } catch { s += 1; } if (j >= 0) { s += xs[j]; } } \
             return s; }\n\
             function unbounded(xs: number[]): number { let i = 0; let s = 0; \
             while (s < 9) { try { s += risky(xs[i]); } catch { i = i + 1; } } return i; }\n\
             function after(xs: number[]): number { let s = 0; \
             for (let i = 0; i < xs.length; i++) { let j = i; \
             try { j = j - 1; risky(xs[i]); j = j + 2; } catch { s += 1; } \
             const before = j - 1; if (before >= 0) { s += xs[before]; } } \
             return s; }\n\
             console.log(signed([1, 5]), unbounded([1, 5]), after([1, 5]));\n",
        );
        assert_eq!(binding_type(&output, "after", "before"), "i64", "{output}");
        assert_eq!(binding_type(&output, "signed", "j"), "i64", "{output}");
        assert_eq!(binding_type(&output, "unbounded", "i"), "Float", "{output}");
    }

    #[test]
    fn counter_stepping_down_to_minus_one_is_i64() {
        let output = optimized(
            "function rev(xs: string[]): string {\n  let out = \"\";\n  for (let i = xs.length - 1; i >= 0; i--) {\n    out += xs[i];\n  }\n  return out;\n}\nconsole.log(rev([\"a\"]));\n",
        );
        assert_eq!(binding_type(&output, "rev", "i"), "i64", "{output}");
    }

    #[test]
    fn offset_guard_bounds_the_base_counter() {
        let output = optimized(
            "function pairs(xs: number[]): number {\n  let t = 0;\n  for (let i = 0; i + 1 < xs.length; i++) {\n    t += xs[i] * xs[i + 1];\n  }\n  return t;\n}\nconsole.log(pairs([1, 2, 3]));\n",
        );
        assert_eq!(binding_type(&output, "pairs", "i"), "usize", "{output}");
    }

    #[test]
    fn nested_counters_and_steps_greater_than_one() {
        let output = optimized(
            "function grid(rows: number[][]): number {\n  let acc = 0;\n  for (let r = 0; r < rows.length; r++) {\n    const row = rows[r];\n    for (let c = 0; c < row.length; c += 2) {\n      acc += row[c];\n    }\n  }\n  return acc;\n}\nconsole.log(grid([[1]]));\n",
        );
        assert_eq!(binding_type(&output, "grid", "r"), "usize", "{output}");
        assert_eq!(binding_type(&output, "grid", "c"), "usize", "{output}");
    }

    #[test]
    fn number_context_uses_get_an_exact_conversion() {
        let output = optimized("for (let i = 0; i < 3; i++) {\n  console.log(i, \"i=\" + i);\n}\n");
        assert_eq!(binding_type(&output, "main", "i"), "usize", "{output}");
        assert!(
            output.contains("primitive_cast_float copy %0"),
            "a number context reads the counter through ToFloat:\n{output}"
        );
    }

    /// `i = i - 1; if (i >= 0)` tests the stepped `i`: the guard says nothing
    /// about the value the step read, which no longer exists.
    #[test]
    fn guard_after_a_step_does_not_shift_the_stepped_counter() {
        let output = optimized(
            "function down(xs: number[]): number { let i = 3; let s = 0; \
             do { i--; s += xs[i] ?? 100; } while (i >= 0); return s; }\n\
             function two(): number { let n = 5; let c = 0; \
             do { n -= 2; c++; } while (n > 0); return n * 100 + c; }\n\
             function out(): number { let k = 3; \
             while (true) { k -= 1; if (k < 0) break; } return k; }\n\
             console.log(down([1]), two(), out());\n",
        );
        assert_eq!(binding_type(&output, "down", "i"), "i64", "{output}");
        assert_eq!(binding_type(&output, "two", "n"), "i64", "{output}");
        assert_eq!(binding_type(&output, "out", "k"), "i64", "{output}");
    }

    /// The same mistake on the upper side made a reachable edge look dead, so
    /// the definition behind it was not counted.
    #[test]
    fn guard_after_a_step_keeps_the_edge_reachable() {
        let output = optimized(
            "function f(xs: number[]): number { let i = 0; let k = 0; i++; \
             if (i < 2) { k = k - 1; } return (xs[k] ?? 100) + k; }\n\
             console.log(f([1]));\n",
        );
        assert_eq!(binding_type(&output, "f", "k"), "i64", "{output}");
    }

    /// `i === i + 2` never holds. The second check once took the two sides for
    /// unrelated values, and refused to retype the body.
    #[test]
    fn guard_on_a_local_and_its_own_sum_is_no_contradiction() {
        let output = body(
            "let s = 0; for (let i = 0; i < 9; i++) { let k = 0; if (i === i + 2) { k = k - 1; } if (i + 1 >= i + 3) { k = k - 1; } if (i < 2 + i) { k = k + 1; } s += xs[k]; } return s;",
        );
        assert_eq!(binding_type(&output, "f", "i"), "usize", "{output}");
    }

    /// `x - x` of an overflowing `x` is `NaN`: neither `n < 5` nor `n >= 5`
    /// holds, so the inner definition runs.
    #[test]
    fn guard_on_a_possible_nan_refines_only_the_edge_where_it_holds() {
        let output = optimized(
            "function f(xs: number[]): number { let x = 1; \
             for (let r = 0; r < 1100; r++) x = x + x; \
             const n = x - x; let k = 0; \
             if (!(n < 5)) { if (!(n >= 5)) { k = k - 1; } } \
             return (xs[k] ?? 100) + k; }\nconsole.log(f([1]));\n",
        );
        assert_eq!(binding_type(&output, "f", "k"), "i64", "{output}");
    }

    /// A length that is only compared is compared as the integer it is; one that
    /// is also printed keeps its `number` type.
    #[test]
    fn length_that_is_only_compared_is_usize() {
        let output = optimized(
            "function empty(xs: number[]): boolean { return xs.length === 0; }\n\
             function told(xs: number[]): number { const n = xs.length; \
             if (n > 2) { return n; } return 0; }\n\
             console.log(empty([1]), told([1]));\n",
        );
        assert!(output.contains(" temp: usize"), "{output}");
        assert_eq!(binding_type(&output, "told", "n"), "Float", "{output}");
    }

    /// A function keeps its parameter count as an `f64`: neither a comparison nor
    /// a loop bound makes an integer of it, nor of a field that may hold one.
    #[test]
    fn length_of_a_function_stays_float() {
        let output = optimized(
            "type Fn = (...args: any[]) => any;\n\
             function curried(use: Fn): boolean { return use.length === 0 || use.length === 1; }\n\
             function looped(use: Fn): number { let s = 0; \
             for (let i = 0; i < use.length; i++) { s += 2; } return s; }\n\
             function held(box: { use: Fn }): boolean { return box.use.length === 0; }\n\
             function heldLoop(box: { use: Fn }): number { let s = 0; \
             for (let i = 0; i < box.use.length; i++) { s += 2; } return s; }\n\
             class Held { constructor(public use: Fn) {} }\n\
             function heldDown(box: Held): number { let s = 0; let n = box.use.length; \
             while (n > 0) { n = n - 1; s += 2; } return s; }\n\
             function listed(uses: Fn[]): number { let s = 0; \
             for (let i = 0; i < uses[0].length; i++) { s += 2; } return s; }\n\
             interface Base { use: Fn }\n\
             interface Derived extends Base { name: string }\n\
             function inherited(box: Derived): number { let s = 0; \
             for (let i = 0; i < box.use.length; i++) { s += 2; } return s; }\n\
             function paired(pair: [Fn, string]): number { let s = 0; \
             for (let i = 0; i < pair[0].length; i++) { s += 2; } return s; }\n\
             console.log(inherited({ use: () => 1, name: \"n\" }), paired([() => 1, \"n\"]));\n\
             console.log(curried(() => 1), looped(() => 1), held({ use: () => 1 }));\n\
             console.log(heldLoop({ use: () => 1 }), heldDown(new Held(() => 1)), listed([() => 1]));\n",
        );
        for name in [
            "curried",
            "looped",
            "held",
            "held_loop",
            "held_down",
            "listed",
            "inherited",
            "paired",
        ] {
            let header = format!("fn {name} ");
            let body = output
                .split("\n\n")
                .find(|chunk| chunk.trim_start().starts_with(&header))
                .unwrap_or_default();
            assert!(body.contains("= len "), "{name}:\n{output}");
            for line in body.lines().filter(|line| line.contains("= len ")) {
                let length = line.split('=').next().unwrap_or_default().trim();
                assert!(
                    body.lines().any(|decl| {
                        let mut words = decl.split_whitespace();
                        words.any(|word| word == length) && decl.ends_with(": Float")
                    }),
                    "{name}: {length} in:\n{output}"
                );
            }
        }
    }

    #[test]
    fn unguarded_increment_stays_float() {
        let output = optimized(
            "export function f(limit: number): number {\n  let i = 0;\n  while (true) {\n    i++;\n    if (i > limit) {\n      break;\n    }\n  }\n  return i;\n}\nconsole.log(f(3));\n",
        );
        assert_eq!(binding_type(&output, "f", "i"), "Float", "{output}");
    }

    #[test]
    fn multiplication_by_a_negative_stays_float() {
        let output = optimized(
            "function f(): number {\n  let sign = 1;\n  for (let k = 0; k < 4; k++) {\n    sign *= -1;\n  }\n  return sign;\n}\nconsole.log(f());\n",
        );
        assert_eq!(binding_type(&output, "f", "sign"), "Float", "{output}");
        assert_eq!(binding_type(&output, "f", "k"), "usize", "{output}");
    }

    /// `-1 * 0` is `-0` in JavaScript (`console.log` prints `-0`), which no
    /// integer can hold: a product of proven counters must not be proven.
    #[test]
    fn product_that_can_be_negative_zero_stays_float() {
        let output = optimized(
            "let z = 0;\nfor (let k = 0; k < 3; k++) {\n  const m = k - 1;\n  z = m * k;\n  console.log(z);\n}\n",
        );
        assert_eq!(binding_type(&output, "main", "z"), "Float", "{output}");
        assert_eq!(binding_type(&output, "main", "k"), "i64", "{output}");
    }

    #[test]
    fn division_stays_float() {
        let output = optimized(
            "function f(): number {\n  let h = 64;\n  while (h > 1) {\n    h = h / 2;\n  }\n  return h;\n}\nconsole.log(f());\n",
        );
        assert_eq!(binding_type(&output, "f", "h"), "Float", "{output}");
    }

    #[test]
    fn closure_captured_counter_stays_float() {
        let output = optimized(
            "function f(xs: number[]): number {\n  let seen = 0;\n  let i = 0;\n  while (i < xs.length) {\n    xs.forEach(() => {\n      seen = seen + i;\n    });\n    i++;\n  }\n  return seen;\n}\nconsole.log(f([1]));\n",
        );
        assert_eq!(binding_type(&output, "f", "i"), "Float", "{output}");
    }

    #[test]
    fn counter_from_an_arbitrary_number_stays_float() {
        let output = optimized(
            "export function f(start: number, xs: number[]): number {\n  let i = start;\n  let acc = 0;\n  while (i < xs.length) {\n    acc += xs[i];\n    i++;\n  }\n  return acc;\n}\nconsole.log(f(0, [1]));\n",
        );
        assert_eq!(binding_type(&output, "f", "i"), "Float", "{output}");
    }

    /// Every call of a function that no other module can reach is known.
    #[test]
    fn parameter_takes_the_range_of_every_call() {
        let source = "function f(start: number, xs: number[]): number { let i = start; \
             let acc = 0; while (i < xs.length) { acc += xs[i]; i++; } return acc; }\n\
             console.log(f(0, [1]), f(SECOND, [1]));\n";
        let whole = optimized(&source.replace("SECOND", "2"));
        assert!(whole.contains("param start: usize"), "{whole}");
        assert_eq!(binding_type(&whole, "f", "i"), "usize", "{whole}");
        let fraction = optimized(&source.replace("SECOND", "0.5"));
        assert!(fraction.contains("param start: Float"), "{fraction}");
        assert_eq!(binding_type(&fraction, "f", "i"), "Float", "{fraction}");
    }

    /// The type of the parameter `name` of the closure in `source`.
    fn closure_parameter(source: &str, name: &str) -> String {
        let output = optimized(&format!(
            "declare function use_it(value: any): void;\n\
             export function f(xs: number[], ys: number[]): unknown {{ {source} }}\n"
        ));
        let needle = format!(" param {name}: ");
        let line = output
            .split("\n\n")
            .filter(|chunk| chunk.trim_start().starts_with("closure "))
            .find_map(|chunk| chunk.lines().find(|line| line.contains(&needle)));
        // No type is the whole text, which a failed comparison shows.
        line.and_then(|found| found.split(&needle).nth(1))
            .map_or_else(|| output.clone(), |ty| ty.trim().to_owned())
    }

    /// A position says nothing of the length the callback leaves the list with.
    #[test]
    fn index_of_a_callback_is_not_in_bounds() {
        let output = format_compact(&crate::testing::optimized(
            "export function f(xs: number[]): number[] { \
             return xs.map((x, i) => { xs.length = 1; return xs[i]! + x; }); }\n",
        ));
        assert!(output.contains("param i: usize"), "{output}");
        assert!(!output.contains("!inb"), "{output}");
    }

    /// The index a list operation gives its callback is a position. It stays a
    /// `number` where the callback only computes with one.
    #[test]
    fn index_of_a_callback_is_an_integer() {
        for (source, ty) in [
            ("return xs.map((x, i) => x + ys[i]!);", "usize"),
            ("return xs.filter((x, i) => i % 2 === 0);", "usize"),
            ("return xs.findIndex((x, i) => i === 3);", "usize"),
            ("return xs.reduce((a, x, i) => a + ys[i]!, 0);", "usize"),
            ("return xs.reduceRight((a, x, i) => a + ys[i]!);", "usize"),
            (
                "return Array.from({ length: 3 }, (_, i) => xs[i]!);",
                "usize",
            ),
            (
                "const g = (x: number, i: number): number => ys[i]!; return xs.map(g);",
                "usize",
            ),
            ("return xs.map((x, i) => ys[i - 1] ?? 0);", "i64"),
            (
                "return xs.map((x, i) => { i--; return ys[i] ?? 0; });",
                "i64",
            ),
            ("return xs.map((x, i) => i / 2);", "Float"),
            ("return xs.map((x, i) => -i);", "Float"),
            (
                "return xs.map((x, i) => { i += 0.5; return ys[i] ?? 0; });",
                "Float",
            ),
            (
                "return xs.map((x, i) => { if (x > 1) i = x; return ys[i] ?? 0; });",
                "Float",
            ),
        ] {
            assert_eq!(closure_parameter(source, "i"), ty, "{source}");
        }
    }

    /// An accumulator is what the callback returned before, or the seed.
    #[test]
    fn accumulator_of_a_callback_stays_float() {
        for method in ["reduce", "reduceRight"] {
            let source = format!("return xs.{method}((a, x, i) => ys[a]! + ys[i]!, 0.5);");
            assert_eq!(closure_parameter(&source, "a"), "Float", "{method}");
            assert_eq!(closure_parameter(&source, "i"), "usize", "{method}");
        }
    }

    /// A closure that anything but the one list operation can call may be given
    /// any number.
    #[test]
    fn index_of_a_closure_with_another_use_stays_float() {
        let made = "const g = (x: number, i: number): number => ys[i] ?? x;";
        for other in [
            "const held = { g }; return [xs.map(g), held];",
            "let last: (x: number, i: number) => number = g; return [xs.map(g), last(0, 0.5)];",
            "return [xs.map(g), g(0, 0.5)];",
            "return [xs.map(g), ys.map(g)];",
            "const run = (h: (x: number, i: number) => number): number => h(0, 0.5); return [xs.map(g), run(g)];",
            "const loose: any = g; return [xs.map(g), loose(0, 0.5)];",
            "use_it(g); return xs.map(g);",
            "const later = (): number => g(0, 0.5); return [xs.map(g), later()];",
            "return g(0, 0.5);",
            "return g;",
        ] {
            let source = format!("{made} {other}");
            assert_eq!(closure_parameter(&source, "i"), "Float", "{source}");
        }
        let chosen = "const g = xs.length > 1 ? (x: number, i: number) => ys[i]! : (x: number, i: number) => x; return xs.map(g);";
        assert_eq!(closure_parameter(chosen, "i"), "Float", "{chosen}");
    }

    /// `for (const [i, x] of xs.entries())` counts as `for (let i = 0; ..)` does.
    #[test]
    fn index_of_an_entries_loop_is_an_integer() {
        for (head, ty) in [
            ("const [i, x] of xs.entries()", "usize"),
            ("const i of xs.keys()", "usize"),
            ("const [i] of xs.entries()", "usize"),
        ] {
            let output = body(&format!(
                "let s = 0; for ({head}) {{ s += xs[i]!; }} return s;"
            ));
            assert_eq!(binding_type(&output, "f", "i"), ty, "{output}");
            assert!(!output.contains("tuple"), "{output}");
        }
        let fraction =
            body("let s = 0; for (let [i, x] of xs.entries()) { i += 0.5; s += i + x; } return s;");
        assert_eq!(binding_type(&fraction, "f", "i"), "Float", "{fraction}");
    }

    /// A function that another module, or a caller this pass cannot see, may give
    /// any number keeps its parameter, whatever the visible call passes.
    #[test]
    fn parameter_of_a_function_others_can_call_stays_float() {
        let private = "function f(at: number, xs: number[]): number { return xs[at + 1]; }";
        let call = "console.log(f(2, [1]));";
        let parameter = |source: String| {
            let output = optimized(&source);
            let line = output.lines().find(|line| line.contains(" param at: "));
            line.unwrap_or_default().to_owned()
        };
        assert!(
            parameter(format!("{private}\n{call}\n")).ends_with("usize"),
            "every call is known"
        );
        for open in [
            format!("export {private}\n{call}\n"),
            format!("{private}\n{call}\nexport {{ f }};\n"),
            format!("{private}\n{call}\nexport {{ f as other }};\n"),
            format!("{private}\n{call}\nexport default f;\n"),
            format!("export default {private}\n{call}\n"),
            format!("{private}\n{call}\nexport const held = {{ f }};\n"),
            format!("{private}\n{call}\nexport const held = f;\n"),
            format!("{private}\n{call}\nexport const held = {{ f, count: 1 }};\n"),
            format!(
                "{private}\n{call}\nexport function outer(): number {{ return 1; }}\nouter.helper = f;\n"
            ),
            format!("{private}\n{call}\nconsole.log([0.5].map((at) => f(at, [1])));\n"),
            format!(
                "{private}\n{call}\nfunction run(g: typeof f): number {{ return g(0.5, [1]); }}\nconsole.log(run(f));\n"
            ),
            format!("{private}\n{call}\nconsole.log(f.call(null, 0.5, [1]));\n"),
        ] {
            let found = parameter(open.clone());
            assert!(found.ends_with("Float"), "{found} in:\n{open}");
        }
    }

    #[test]
    fn guard_against_an_unproven_number_stays_float() {
        let output = optimized(
            "export function f(n: number): number {\n  let i = 0;\n  while (i < n) {\n    i++;\n  }\n  return i;\n}\nconsole.log(f(2.5));\n",
        );
        assert_eq!(binding_type(&output, "f", "i"), "Float", "{output}");
    }

    #[test]
    fn reassigned_constant_without_a_step_keeps_its_number_type() {
        let output = optimized("let n = 1;\nn = 6;\nconsole.log(n);\n");
        assert_eq!(binding_type(&output, "main", "n"), "Float", "{output}");
    }

    /// A sum outside a loop counts nothing, and the result is read as a number.
    #[test]
    fn sum_outside_a_loop_is_no_counter() {
        let output =
            body("let start = -7; if (n > 2) { start = 0; } const end = start + 6; return end;");
        assert_eq!(binding_type(&output, "f", "start"), "Float", "{output}");
        assert_eq!(binding_type(&output, "f", "end"), "Float", "{output}");
    }

    #[test]
    fn constant_that_is_only_printed_keeps_its_number_type() {
        let output = optimized("let count = 42;\nconsole.log(count);\n");
        assert_eq!(binding_type(&output, "main", "count"), "Float", "{output}");
    }

    /// The optimized MIR text of a function with parameters `n: number`, of
    /// which nothing is known, and `xs: number[]`.
    fn body(statements: &str) -> String {
        let source =
            format!("export function f(n: number, xs: number[]): number {{ {statements} }}\n");
        optimized(&source)
    }

    /// A ring buffer: `(i + 1) % size` is an index, and never `NaN` under the guard `i < size`.
    #[test]
    fn remainder_of_a_counter_is_an_index() {
        let output = body(
            "let s = 0; const size = xs.length; for (let i = 0; i < size; i++) { const j = (i + 1) % size; s += xs[j]; } return s;",
        );
        assert_eq!(binding_type(&output, "f", "j"), "usize", "{output}");
        assert_eq!(binding_type(&output, "f", "i"), "usize", "{output}");
    }

    /// `-1` and `-4` arrive as operators on `1` and `4`.
    #[test]
    fn negative_literals_are_integers() {
        let output = body(
            "let s = 0; for (let i = 1; i < 9; i++) { for (let d = -1; d <= 1; d++) { s += xs[i + d]; } const word = i & -4; s += xs[word]; } return s;",
        );
        assert_eq!(binding_type(&output, "f", "d"), "i64", "{output}");
        assert_eq!(binding_type(&output, "f", "word"), "i64", "{output}");
        assert!(!output.contains("primitive_cast_float"), "{output}");
    }

    /// `-0` is no integer.
    #[test]
    fn negative_zero_literal_stays_float() {
        let output = body("let at = -0; at = at + 1; at = -0; return xs[at];");
        assert_eq!(binding_type(&output, "f", "at"), "Float", "{output}");
    }

    /// `| 0` of an int32 is nothing at all, and of a wider integer one conversion.
    #[test]
    fn or_zero_computes_nothing() {
        let output = body(
            "let s = 0; for (let i = 0; i < 9; i++) { const same = i | 0; const cut = (i * 1000000000) | 0; s += xs[same] + xs[cut]; } return s;",
        );
        assert_eq!(binding_type(&output, "f", "same"), "usize", "{output}");
        assert_eq!(binding_type(&output, "f", "cut"), "i64", "{output}");
        assert!(!output.contains(" | "), "{output}");
    }

    /// Rust would give two bare constants the type `i32`, and refuse a count of 33.
    #[test]
    fn operators_on_constants_are_computed() {
        let output = body(
            "let at = 4294967297 >>> 1; at = at + (Math.imul(5, 2147483647) & 7); let s = 0; for (let i = 0; i < 9; i++) { const w = (i * 1000000000) << 33; s += xs[w] + xs[at]; } return s;",
        );
        assert!(output.contains(" = 0\n"), "{output}");
        assert!(output.contains(" << 1\n"), "{output}");
        for unfolded in ["4294967297", "2147483647", "33"] {
            assert!(!output.contains(unfolded), "{output}");
        }
    }

    /// The count is a local that holds a constant, so the shift is one of constants
    /// once the count is written out; a constant past 32 bits is cut to them.
    #[test]
    fn constant_shifted_by_a_known_local_is_computed() {
        let output = body(
            "let count = 30; let at = 2147483648 >>> count; let s = xs[at]; for (let i = 0; i < 9; i++) { const w = 4294967299 >>> i; s += xs[w]; } return s;",
        );
        assert!(output.contains(" = 2\n"), "{output}");
        assert!(!output.contains("2147483648"), "{output}");
        assert!(output.contains(" = 3 >> copy"), "{output}");
        assert!(!output.contains(" & "), "{output}");
    }

    /// The recursion passes the parameter on as the integer it is, and the
    /// division moves into the rounding: no conversion is left.
    #[test]
    fn recursive_parameter_that_is_divided_is_an_integer() {
        let output = optimized(
            "function digits(n: number): number { return n < 10 ? 1 : 1 + digits(Math.floor(n / 10)); }\n\
             console.log(digits(1234567));\n",
        );
        assert!(output.contains("param n: usize"), "{output}");
        assert!(!output.contains("primitive_cast_float"), "{output}");
    }

    /// `-1 % 3` is `-1`, and `-3 % 3` is `-0`.
    #[test]
    fn remainder_of_a_negative_counter_stays_float() {
        let output = body(
            "let s = 0; for (let i = -3; i < 3; i++) { const j = i % 3; s += xs[j]; } return s;",
        );
        assert_eq!(binding_type(&output, "f", "j"), "Float", "{output}");
    }

    /// `i % 0` is `NaN`, where an integer remainder panics.
    #[test]
    fn remainder_by_a_possible_zero_stays_float() {
        let output = body(
            "let s = 0; for (let i = 0; i < 9; i++) { const j = i % xs.length; s += xs[j]; } return s;",
        );
        assert_eq!(binding_type(&output, "f", "j"), "Float", "{output}");
    }

    #[test]
    fn product_of_counters_is_an_index() {
        let output = body(
            "let s = 0; for (let y = 0; y < 10; y++) { for (let x = 0; x < 20; x++) { const at = y * 20 + x; s += xs[at]; } } return s;",
        );
        assert_eq!(binding_type(&output, "f", "at"), "usize", "{output}");
    }

    /// The product passes 2^53, where doubles round.
    #[test]
    fn repeated_multiplication_stays_float() {
        let output = body("let p = 1; for (let i = 0; i < 40; i++) { p = p * 3; } return xs[p];");
        assert_eq!(binding_type(&output, "f", "p"), "Float", "{output}");
    }

    /// The division moves into the rounding, and leaves no `f64` behind.
    #[test]
    fn rounded_quotient_is_an_integer_division() {
        for rounded in ["Math.floor((lo + hi) / 2)", "Math.trunc((lo + hi) / 2)"] {
            let output = body(&format!(
                "let lo = 0; let hi = xs.length; while (lo < hi) {{ const mid = {rounded}; if (xs[mid] < n) {{ lo = mid + 1; }} else {{ hi = mid; }} }} return lo;"
            ));
            assert_eq!(binding_type(&output, "f", "mid"), "usize", "{output}");
            assert!(!output.contains("numeric_floor"), "{output}");
        }
    }

    /// `| 0` cuts to 32 bits, which a sum of two lengths may pass.
    #[test]
    fn quotient_that_is_no_int32_wraps() {
        let output = body(
            "let lo = 0; let hi = xs.length; while (lo < hi) { const mid = (lo + hi) >> 1; if (xs[mid] < n) { lo = mid + 1; } else { hi = mid; } } return lo;",
        );
        assert_eq!(binding_type(&output, "f", "mid"), "i64", "{output}");
        assert!(output.contains("i32"), "{output}");
    }

    /// Bit operators give an int32 whatever they read, `n` included.
    #[test]
    fn mask_of_any_number_is_an_index() {
        let output = body("const slot = n & 15; return xs[slot];");
        assert_eq!(binding_type(&output, "f", "slot"), "usize", "{output}");
        let signed = body("const slot = n & -16; return xs[slot];");
        assert_eq!(binding_type(&signed, "f", "slot"), "i64", "{signed}");
    }

    /// One conversion in, one out, and nothing gained.
    #[test]
    fn int32_that_only_meets_numbers_keeps_its_number_type() {
        let output = body("const word = n | 0; return word + 0.5;");
        assert_eq!(binding_type(&output, "f", "word"), "Float", "{output}");
    }

    /// `p` may be any number, so `0 <= p && p < 10` leaves 4.5, of which the remainder is no index.
    #[test]
    fn guard_on_a_value_that_may_be_a_fraction_proves_nothing() {
        let output = body(
            "let p = 1; for (let i = 0; i < 40; i++) { p = p * 3; } if (p >= 0 && p < 10) { const j = p % 4; return xs[j]; } return 0;",
        );
        assert_eq!(binding_type(&output, "f", "j"), "Float", "{output}");
    }
}
