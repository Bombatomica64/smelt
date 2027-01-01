//! What JavaScript's operators do to ranges of whole numbers.
//!
//! A [`Range`] claims more than [`Interval`](super::Interval): both ends are
//! there, and the value is a whole number between them and not `-0`. An operator
//! that may give anything else has no range.
//!
//! The rules are proved in `AnTT`: `proofs/src/Int32.antt` has `*`, `%`, `&` and
//! the shifts of an operand of which nothing is known, `proofs/src/Integers.antt`
//! the rest. Both answer the same cases as this module (`docs/antt-proofs.md`). A
//! change to a rule here comes with a change there.

#![expect(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    reason = "ends are within 2^53, so sums and products fit in `i128`; each division is guarded by its divisor"
)]

use super::EXACT_LIMIT;

/// Bits of an int32.
const WORD: i128 = 32;

/// The whole numbers from `lo` to `hi`, both within [`EXACT_LIMIT`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Range {
    /// Smallest value.
    pub(super) lo: i128,
    /// Largest value.
    pub(super) hi: i128,
}

impl Range {
    /// Every value `ToInt32` gives.
    pub(super) const INT32: Self = Self {
        lo: -(1 << 31),
        hi: (1 << 31) - 1,
    };

    /// Every value `ToUint32` gives.
    pub(super) const UINT32: Self = Self {
        lo: 0,
        hi: (1 << 32) - 1,
    };

    /// `lo` to `hi`, unless a value past 2^53 could have been rounded into it.
    pub(super) fn new(lo: i128, hi: i128) -> Option<Self> {
        (-EXACT_LIMIT <= lo && hi <= EXACT_LIMIT).then_some(Self { lo, hi })
    }

    /// The smallest range that holds both.
    pub(super) fn join(self, other: Self) -> Self {
        Self {
            lo: self.lo.min(other.lo),
            hi: self.hi.max(other.hi),
        }
    }

    /// Whether every value of `self` is one of `other`.
    pub(super) const fn is_within(self, other: Self) -> bool {
        other.lo <= self.lo && self.hi <= other.hi
    }

    /// Whether 0 is one of the values.
    const fn contains_zero(self) -> bool {
        self.lo <= 0 && 0 <= self.hi
    }

    /// The ends of all products of a value of each.
    fn products(self, other: Self) -> (i128, i128) {
        let ends = [
            self.lo * other.lo,
            self.lo * other.hi,
            self.hi * other.lo,
            self.hi * other.hi,
        ];
        ends.into_iter()
            .fold((i128::MAX, i128::MIN), |(lo, hi), end| {
                (lo.min(end), hi.max(end))
            })
    }

    /// `a * b`. Zero times a negative number is `-0`.
    pub(super) fn product(self, other: Self) -> Option<Self> {
        if (self.contains_zero() && other.lo < 0) || (other.contains_zero() && self.lo < 0) {
            return None;
        }
        let (lo, hi) = self.products(other);
        Self::new(lo, hi)
    }

    /// `a % b`. The remainder of a negative number may be `-0`, and by zero it is `NaN`.
    pub(super) fn remainder(self, other: Self) -> Option<Self> {
        if self.lo < 0 || other.lo <= 0 {
            return None;
        }
        Self::new(0, self.hi.min(other.hi - 1))
    }

    /// `Math.floor(a / b)`, which is the integer division: below 2^53 the
    /// rounded quotient never reaches a whole number the exact one does not.
    pub(super) fn quotient(self, other: Self) -> Option<Self> {
        if self.lo < 0 || self.hi >= EXACT_LIMIT || other.lo < 1 {
            return None;
        }
        Self::new(self.lo / other.hi, self.hi / other.lo)
    }

    /// `lo` to `hi`, or any int32 where the result may wrap.
    const fn unwrapped(lo: i128, hi: i128) -> Self {
        let exact = Self { lo, hi };
        if exact.is_within(Self::INT32) {
            exact
        } else {
            Self::INT32
        }
    }

    /// `Math.imul(a, b)`.
    pub(super) fn wrapping_product(self, other: Self) -> Self {
        let (lo, hi) = self.products(other);
        Self::unwrapped(lo, hi)
    }

    /// The end of a mask that is an int32 and not negative.
    fn mask(range: Option<Self>) -> Option<i128> {
        range
            .filter(|mask| mask.lo >= 0 && mask.is_within(Self::INT32))
            .map(|mask| mask.hi)
    }

    /// `a & b`, where either may be any number: a mask bounds the result alone.
    pub(super) fn masked(left: Option<Self>, right: Option<Self>) -> Self {
        let hi = match (Self::mask(left), Self::mask(right)) {
            (Some(one), Some(other)) => one.min(other),
            (Some(only), None) | (None, Some(only)) => only,
            (None, None) => return Self::INT32,
        };
        Self { lo: 0, hi }
    }

    /// `a | b` and `a ^ b`: no bit above the highest one of either operand.
    pub(super) fn either_bits(self, other: Self) -> Self {
        if self.lo < 0 || other.lo < 0 {
            return Self::INT32;
        }
        let highest = self.hi.max(other.hi);
        let bits = highest.cast_unsigned().bit_width();
        Self::unwrapped(0, (1 << bits) - 1)
    }

    /// `a << count`.
    pub(super) fn shifted_left(self, count: i128) -> Self {
        self.wrapping_product(Self::power_of_two(count))
    }

    /// The factor by which `<< count` multiplies.
    pub(super) const fn power_of_two(count: i128) -> Self {
        let factor = 1 << count.rem_euclid(WORD);
        Self {
            lo: factor,
            hi: factor,
        }
    }

    /// `a >> count` of an int32, and `a >>> count` of a uint32. `None` is a
    /// count of which nothing is known: any shift moves a value towards 0 or -1.
    pub(super) fn shifted_right(self, count: Option<i128>) -> Self {
        count.map_or_else(
            || Self {
                lo: self.lo.min(0),
                hi: self.hi.max(0),
            },
            |known| {
                let bits = known.rem_euclid(WORD);
                Self {
                    lo: self.lo >> bits,
                    hi: self.hi >> bits,
                }
            },
        )
    }
}

#[cfg(test)]
mod tests {
    //! The cases shared with `AnTT`, and every rule against `f64` arithmetic.

    use super::Range;
    use proptest::prelude::*;
    use proptest::test_runner::RngSeed;
    use serde_json::Value as Json;

    /// The cases of `proofs/cases/<name>.json`.
    fn cases(name: &str) -> Vec<Json> {
        // Tests run in the package folder.
        let path = format!("../../proofs/cases/{name}.json");
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let file: Json = serde_json::from_str(&text).unwrap_or_default();
        let found = file["cases"].as_array().cloned().unwrap_or_default();
        assert!(!found.is_empty(), "{path} has no case to run");
        found
    }

    /// A range of a case; `null` is none.
    fn range(value: &Json) -> Option<Range> {
        let end = |index: usize| value[index].as_i64().map(i128::from);
        Some(Range {
            lo: end(0)?,
            hi: end(1)?,
        })
    }

    /// The operations of the cases that this module has a rule for.
    const OPERATIONS: [&str; 11] = [
        "mul",
        "rem",
        "and",
        "shr",
        "ushr",
        "quotient",
        "imul",
        "or",
        "xor",
        "shifted_left",
        "shifted_right",
    ];

    /// Whether this module has a rule for the case's operation.
    fn has_rule(case: &Json) -> bool {
        case["op"]
            .as_str()
            .is_some_and(|op| OPERATIONS.contains(&op))
    }

    /// The Rust rule's answer to a case of one of [`OPERATIONS`].
    fn answer(case: &Json) -> Option<Range> {
        let (left, right) = (range(&case["left"]), range(&case["right"]));
        let shift = case["shift"].as_i64().map(i128::from);
        match case["op"].as_str()? {
            "mul" => left.zip(right).and_then(|(a, b)| a.product(b)),
            "rem" => left.zip(right).and_then(|(a, b)| a.remainder(b)),
            "and" => Some(Range::masked(left, right)),
            // In `int32.json` the rule does not look at what is shifted.
            "shr" => Some(Range::INT32.shifted_right(shift)),
            "ushr" => Some(Range::UINT32.shifted_right(shift)),
            "quotient" => left?.quotient(right?),
            "imul" => Some(left?.wrapping_product(right?)),
            "or" | "xor" => Some(left?.either_bits(right?)),
            "shifted_left" => Some(left?.shifted_left(shift?)),
            "shifted_right" => Some(left?.shifted_right(shift)),
            _ => None,
        }
    }

    #[test]
    fn the_rules_answer_the_cases_of_the_model() {
        for case in cases("integers") {
            assert!(has_rule(&case), "{case}");
            assert_eq!(answer(&case), range(&case["result"]), "{case}");
        }
        let mut ran = 0_usize;
        for case in cases("int32") {
            if has_rule(&case) {
                assert_eq!(answer(&case), range(&case["result"]), "{case}");
                ran += 1;
            }
        }
        assert!(ran >= 20, "only {ran} cases of int32.json ran");
    }

    /// `value` as the program holds it.
    #[expect(
        clippy::as_conversions,
        clippy::cast_precision_loss,
        reason = "every value here is within 2^53"
    )]
    const fn double(value: i128) -> f64 {
        value as f64
    }

    /// JavaScript's `ToInt32`.
    #[expect(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "this is the conversion of the specification"
    )]
    fn to_int32(value: f64) -> i32 {
        (value.trunc().rem_euclid(4_294_967_296.0) as u32).cast_signed()
    }

    /// Whether `value`, as JavaScript computed it, is one that `range` claims.
    fn holds(claim: Option<Range>, value: f64) -> bool {
        claim.is_none_or(|range| {
            value.fract() == 0.0_f64
                && !(value == 0.0_f64 && value.is_sign_negative())
                && double(range.lo) <= value
                && value <= double(range.hi)
        })
    }

    /// The edges that some rule turns on.
    const EDGES: &[i128] = &[
        0,
        32,
        1 << 31,
        -(1 << 31),
        1 << 32,
        -(1 << 32),
        1 << 53,
        -(1 << 53),
    ];

    /// A whole number, often near one of [`EDGES`].
    fn member() -> impl Strategy<Value = i128> {
        let edge = prop::sample::select(EDGES);
        prop_oneof![
            3 => -9_i128..=9,
            3 => (edge, -3_i128..=3).prop_map(|(at, offset)| at + offset),
            1 => -super::EXACT_LIMIT..=super::EXACT_LIMIT,
        ]
        .prop_map(|value| value.clamp(-super::EXACT_LIMIT, super::EXACT_LIMIT))
    }

    /// A range with one of its members.
    fn range_and_member() -> impl Strategy<Value = (Range, i128)> {
        [member(), member(), member()].prop_map(|mut values| {
            values.sort_unstable();
            let [lo, inside, hi] = values;
            (Range { lo, hi }, inside)
        })
    }

    proptest! {
        #![proptest_config(ProptestConfig {
            cases: 8192,
            rng_seed: RngSeed::Fixed(0x5e17),
            failure_persistence: None,
            ..ProptestConfig::default()
        })]

        /// What `f64` arithmetic gives for two members is in the range of the result.
        #[test]
        fn a_result_in_doubles_is_in_the_range(
            (left, a) in range_and_member(),
            (right, b) in range_and_member(),
        ) {
            let (x, y) = (double(a), double(b));
            prop_assert!(holds(left.product(right), x * y), "{a} * {b}");
            prop_assert!(holds(left.remainder(right), x % y), "{a} % {b}");
            prop_assert!(holds(left.quotient(right), (x / y).floor()), "floor({a} / {b})");
            if let Some(range) = left.quotient(right) {
                let exact = a / b;
                prop_assert!(range.lo <= exact && exact <= range.hi);
                prop_assert_eq!(double(exact).to_bits(), (x / y).floor().to_bits());
            }

            let (m, n) = (to_int32(x), to_int32(y));
            let count = n.cast_unsigned() % 32;
            let known = (right.lo == right.hi).then_some(b);
            let int32 = |value: i32| f64::from(value);
            prop_assert!(holds(Some(left.wrapping_product(right)), int32(m.wrapping_mul(n))), "imul({a}, {b})");
            prop_assert!(holds(Some(Range::masked(Some(left), Some(right))), int32(m & n)), "{a} & {b}");
            prop_assert!(holds(Some(Range::masked(None, Some(right))), int32(m & n)), "{a} & {b}, {a} unknown");
            prop_assert!(holds(Some(left.either_bits(right)), int32(m | n)), "{a} | {b}");
            prop_assert!(holds(Some(left.either_bits(right)), int32(m ^ n)), "{a} ^ {b}");
            prop_assert!(holds(Some(left.shifted_left(b)), int32(m << count)), "{a} << {b}");
            if left.is_within(Range::INT32) {
                prop_assert!(holds(Some(left.shifted_right(known)), int32(m >> count)), "{a} >> {b}");
            }
            if left.is_within(Range::UINT32) {
                let shifted = f64::from(m.cast_unsigned() >> count);
                prop_assert!(holds(Some(left.shifted_right(known)), shifted), "{a} >>> {b}");
            }
        }
    }
}
