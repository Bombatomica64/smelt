//! Properties of [`Interval`] and the operations the range analysis builds on it.
//!
//! An interval stands for the integers a `number` local may hold, and the program
//! computes on them in `f64`. So the specification is `f64` arithmetic on chosen
//! members, near zero and on both sides of the 2^53 edge, and an exhaustive
//! enumeration of small intervals for how tight each answer is.

use std::cmp::Ordering;

use proptest::prelude::*;
use proptest::test_runner::RngSeed;

use smelt_hir::BinOp;

use super::{EXACT_LIMIT, Interval, Value, compared, join_value, negate};

/// The same bounded cases on every run, so a failure in CI is the failure here.
fn fixed_cases(cases: u32) -> ProptestConfig {
    ProptestConfig {
        cases,
        rng_seed: RngSeed::Fixed(0x5e17),
        failure_persistence: None,
        ..ProptestConfig::default()
    }
}

/// A comparison and the orderings of its operands it holds for.
type Comparison = (BinOp, fn(Ordering) -> bool);

/// The comparisons a guard may test, one per spelling of each relation.
const COMPARISONS: [Comparison; 12] = [
    (BinOp::Lt, Ordering::is_lt),
    (BinOp::Lte, Ordering::is_le),
    (BinOp::Gt, Ordering::is_gt),
    (BinOp::Gte, Ordering::is_ge),
    (BinOp::Eq, Ordering::is_eq),
    (BinOp::StrictEq, Ordering::is_eq),
    (BinOp::JsStrictEq, Ordering::is_eq),
    (BinOp::JsLooseEq, Ordering::is_eq),
    (BinOp::NotEq, Ordering::is_ne),
    (BinOp::StrictNotEq, Ordering::is_ne),
    (BinOp::JsStrictNotEq, Ordering::is_ne),
    (BinOp::JsLooseNotEq, Ordering::is_ne),
];

/// An interval's smallest and largest value, without the ones it does not keep.
type Bounds = (Option<i128>, Option<i128>);

/// `value` as the program holds it: the nearest `f64`.
#[expect(
    clippy::as_conversions,
    clippy::cast_precision_loss,
    reason = "rounding to the nearest double is what is being modelled"
)]
const fn double(value: i128) -> f64 {
    value as f64
}

/// The integer an integral `f64` holds.
#[expect(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    reason = "every double here is integral and far below 2^127"
)]
const fn integer(value: f64) -> i128 {
    value as i128
}

/// Whether `interval` admits `value`.
fn contains(interval: Interval, value: i128) -> bool {
    interval.lo.is_none_or(|lo| lo <= value) && interval.hi.is_none_or(|hi| value <= hi)
}

/// An integer some `f64` holds: small, at a 2^53 edge, or far beyond it.
fn member() -> impl Strategy<Value = i128> {
    prop_oneof![
        3 => -8_i128..=8,
        2 => (-8_i128..=8).prop_map(|offset| EXACT_LIMIT + offset),
        2 => (-8_i128..=8).prop_map(|offset| offset - EXACT_LIMIT),
        1 => -EXACT_LIMIT..=EXACT_LIMIT,
        1 => -(1_i128 << 100)..=(1_i128 << 100),
    ]
    .prop_map(|value| integer(double(value)))
}

/// An interval, open on either side at times, with one of its members.
fn interval_and_member() -> impl Strategy<Value = (Interval, i128)> {
    ([member(), member(), member()], any::<[bool; 2]>()).prop_map(
        |(mut values, [bounded_below, bounded_above])| {
            values.sort_unstable();
            let [lo, inside, hi] = values;
            let interval = Interval::new(bounded_below.then_some(lo), bounded_above.then_some(hi));
            (interval, inside)
        },
    )
}

/// A short bounded interval whose members can all be enumerated.
fn short_interval() -> impl Strategy<Value = (i128, i128)> {
    let near = prop::sample::select(vec![0, EXACT_LIMIT - 8, -EXACT_LIMIT + 4]);
    (near, -4_i128..=4, 0_i128..=4).prop_map(|(center, offset, length)| {
        let lo = center + offset;
        (lo, lo + length)
    })
}

/// The smallest and largest of `values`, without the bounds beyond 2^53 that
/// [`Interval`] does not keep; `None` when there are no values.
fn hull(values: impl IntoIterator<Item = i128>) -> Option<Bounds> {
    let mut sorted: Vec<i128> = values.into_iter().collect();
    sorted.sort_unstable();
    let kept = |bound: &i128| {
        (-EXACT_LIMIT..=EXACT_LIMIT)
            .contains(bound)
            .then_some(*bound)
    };
    Some((kept(sorted.first()?), kept(sorted.last()?)))
}

/// An interval's bounds, `None` when it holds no value.
fn bounds(interval: Interval) -> Option<Bounds> {
    (!interval.is_empty()).then_some((interval.lo, interval.hi))
}

proptest! {
    #![proptest_config(fixed_cases(1024))]

    /// `a + b` and `a - b`, rounded as `f64` rounds them, stay inside, and a
    /// finite bound is one `f64` holds exactly.
    #[test]
    fn sums_and_differences_contain_their_members(
        (left, a) in interval_and_member(),
        (right, b) in interval_and_member(),
    ) {
        let sum = left.add(right);
        let difference = left.sub(right);
        prop_assert!(contains(sum, integer(double(a) + double(b))), "{} + {} in {:?}", a, b, sum);
        prop_assert!(contains(difference, integer(double(a) - double(b))), "{} - {} in {:?}", a, b, difference);
        for bound in [sum.lo, sum.hi, difference.lo, difference.hi].into_iter().flatten() {
            prop_assert!(bound.abs() <= EXACT_LIMIT, "the bound {} is exact", bound);
        }
    }

    /// A join holds everything either side holds.
    #[test]
    fn a_join_contains_both_sides(
        (left, a) in interval_and_member(),
        (right, b) in interval_and_member(),
        (left_nan, right_nan) in any::<(bool, bool)>(),
    ) {
        let joined = left.join(right);
        prop_assert!(contains(joined, a) && contains(joined, b), "{} and {} in {:?}", a, b, joined);
        let one = Some(Value { range: left, maybe_nan: left_nan, whole: true });
        let other = Some(Value { range: right, maybe_nan: right_nan, whole: true });
        let either = Value { range: joined, maybe_nan: left_nan || right_nan, whole: true };
        prop_assert_eq!(join_value(one, other), Some(either), "a `NaN` on either side is kept");
        prop_assert_eq!(join_value(one, None), one, "no value adds nothing");
        prop_assert_eq!(join_value(None, other), other, "no value adds nothing");
    }

    /// Widening holds both sides, and a chain of widenings stops: each bound
    /// moves at most once per threshold and once more to infinity.
    #[test]
    fn widening_contains_both_sides_and_stops(
        (start, inside) in interval_and_member(),
        steps in prop::collection::vec(interval_and_member(), 1..24),
        mut thresholds in prop::collection::vec(member(), 0..5),
    ) {
        thresholds.sort_unstable();
        let mut seen = vec![inside];
        let mut current = start;
        let mut moves = 0;
        for (next, value) in steps {
            seen.push(value);
            let widened = current.widen(next, &thresholds);
            moves += usize::from(widened.lo != current.lo) + usize::from(widened.hi != current.hi);
            current = widened;
            for held in &seen {
                prop_assert!(contains(current, *held), "{} in {:?}", held, current);
            }
        }
        prop_assert!(moves <= 2 * (thresholds.len() + 1), "{} moves", moves);
    }

    /// A pair the guard lets through stays in the refined intervals, on the
    /// branch where the comparison holds and on the other one.
    #[test]
    fn a_guard_keeps_every_pair_it_lets_through(
        (left, a) in interval_and_member(),
        (right, b) in interval_and_member(),
        (op, holds) in prop::sample::select(COMPARISONS.to_vec()),
    ) {
        let taken = if holds(a.cmp(&b)) { op } else { negate(op) };
        let (refined_left, refined_right) = compared(taken, left, right);
        prop_assert!(contains(refined_left, a), "{} {:?} {}: {:?}", a, taken, b, refined_left);
        prop_assert!(contains(refined_right, b), "{} {:?} {}: {:?}", a, taken, b, refined_right);
    }

    /// On short intervals every answer is the hull of the enumerated results:
    /// it holds them and nothing further out.
    #[test]
    fn short_intervals_get_the_tightest_answer(
        left in short_interval(),
        right in short_interval(),
        (op, holds) in prop::sample::select(COMPARISONS.to_vec()),
    ) {
        let interval = |(lo, hi)| Interval::new(Some(lo), Some(hi));
        let pairs = || (left.0..=left.1).flat_map(|a| (right.0..=right.1).map(move |b| (a, b)));
        let (whole_left, whole_right) = (interval(left), interval(right));
        prop_assert_eq!(bounds(whole_left.add(whole_right)), hull(pairs().map(|(a, b)| a + b)), "add");
        prop_assert_eq!(bounds(whole_left.sub(whole_right)), hull(pairs().map(|(a, b)| a - b)), "sub");
        let both = (left.0..=left.1).chain(right.0..=right.1);
        prop_assert_eq!(bounds(whole_left.join(whole_right)), hull(both), "join");

        let kept: Vec<(i128, i128)> = pairs().filter(|(a, b)| holds(a.cmp(b))).collect();
        let (refined_left, refined_right) = compared(op, whole_left, whole_right);
        if kept.is_empty() {
            prop_assert!(refined_left.is_empty() || refined_right.is_empty(), "no pair satisfies {:?}", op);
        } else {
            prop_assert_eq!(bounds(refined_left), hull(kept.iter().map(|pair| pair.0)), "left of {:?}", op);
            prop_assert_eq!(bounds(refined_right), hull(kept.iter().map(|pair| pair.1)), "right of {:?}", op);
        }
    }
}
