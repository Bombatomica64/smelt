//! Exact rational arithmetic with an instrumentation layer.
//!
//! Every algorithm in this crate computes with [`Rat`], a reduced fraction of two
//! arbitrary-precision integers. Each addition, subtraction, multiplication and
//! division through [`Rat`] (and each integer ring operation that the fraction-free
//! elimination in [`crate::linalg`] records with [`record_int_op`]) bumps a
//! thread-local counter and updates the largest bit length seen. [`measure`] reads
//! those counters around a closure, together with wall time, so a benchmark can
//! report the arithmetic cost and the intermediate bit length of any computation.
//!
//! Comparisons and copies are not counted: the paper's uniform model charges them,
//! but they are bounded by a constant multiple of the counted operations in every
//! algorithm here. The bit length of a fraction `u/v` is `bits(u) + bits(v)`, the
//! reduced-fraction measure the paper uses on rational data.

use std::cell::Cell;
use std::cmp::Ordering;
use std::fmt;
use std::ops::{Add, Div, Mul, Neg, Sub};
use std::str::FromStr;
use std::time::{Duration, Instant};

use num_bigint::{BigInt, Sign};
use num_integer::Integer;
use num_rational::BigRational;
use num_traits::{One, Signed, Zero};

thread_local! {
    /// Arithmetic operations counted on this thread since the innermost [`measure`].
    static OPS: Cell<u64> = const { Cell::new(0) };
    /// Largest operand or result bit length seen since the innermost [`measure`].
    static MAX_BITS: Cell<u64> = const { Cell::new(0) };
}

/// Cost of a measured computation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct OpStats {
    /// Counted scalar operations (rational `+ - * /` and fraction-free integer steps).
    pub ops: u64,
    /// Largest bit length of any counted result.
    pub max_bits: u64,
    /// Wall-clock time of the closure.
    pub elapsed: Duration,
}

/// Runs `f`, returning its result and the operations, bit length and time it used.
///
/// Nested calls compose: the outer measurement includes the inner one.
pub fn measure<T>(f: impl FnOnce() -> T) -> (T, OpStats) {
    let outer_ops = OPS.with(|c| c.replace(0));
    let outer_bits = MAX_BITS.with(|c| c.replace(0));
    let start = Instant::now();
    let value = f();
    let elapsed = start.elapsed();
    let ops = OPS.with(Cell::get);
    let max_bits = MAX_BITS.with(Cell::get);
    OPS.with(|c| c.set(outer_ops.saturating_add(ops)));
    MAX_BITS.with(|c| c.set(outer_bits.max(max_bits)));
    (
        value,
        OpStats {
            ops,
            max_bits,
            elapsed,
        },
    )
}

/// Records one counted operation whose result has `bits` bits.
fn record(bits: u64) {
    OPS.with(|c| c.set(c.get().saturating_add(1)));
    MAX_BITS.with(|c| c.set(c.get().max(bits)));
}

/// Records one integer ring operation (used by fraction-free elimination).
pub fn record_int_op(value: &BigInt) {
    record(value.bits());
}

/// An exact rational number in lowest terms with a positive denominator.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct Rat(BigRational);

impl Rat {
    /// Zero.
    #[must_use]
    pub fn zero() -> Self {
        Self(BigRational::zero())
    }

    /// One.
    #[must_use]
    pub fn one() -> Self {
        Self(BigRational::one())
    }

    /// The integer `value`.
    #[must_use]
    pub fn int(value: i64) -> Self {
        Self(BigRational::from_integer(BigInt::from(value)))
    }

    /// The integer `value`.
    #[must_use]
    pub fn from_bigint(value: BigInt) -> Self {
        Self(BigRational::from_integer(value))
    }

    /// `numer / denom`, or `None` when `denom` is zero.
    #[must_use]
    pub fn frac(numer: BigInt, denom: BigInt) -> Option<Self> {
        if denom.is_zero() {
            return None;
        }
        Some(Self(BigRational::new(numer, denom)))
    }

    /// `numer / denom` for machine integers, or `None` when `denom` is zero.
    #[must_use]
    pub fn ratio(numer: i64, denom: i64) -> Option<Self> {
        Self::frac(BigInt::from(numer), BigInt::from(denom))
    }

    /// `2^exp` for any integer exponent.
    #[must_use]
    pub fn pow2(exp: i64) -> Self {
        let magnitude = BigInt::one() << exp.unsigned_abs();
        if exp >= 0 {
            Self::from_bigint(magnitude)
        } else {
            Self(BigRational::new(BigInt::one(), magnitude))
        }
    }

    /// The reduced numerator.
    #[must_use]
    pub const fn numer(&self) -> &BigInt {
        self.0.numer()
    }

    /// The reduced (positive) denominator.
    #[must_use]
    pub const fn denom(&self) -> &BigInt {
        self.0.denom()
    }

    /// Whether the value is zero.
    #[must_use]
    pub fn is_zero(&self) -> bool {
        self.0.is_zero()
    }

    /// Whether the value is strictly positive.
    #[must_use]
    pub fn is_positive(&self) -> bool {
        self.0.is_positive()
    }

    /// Whether the value is strictly negative.
    #[must_use]
    pub fn is_negative(&self) -> bool {
        self.0.is_negative()
    }

    /// Whether the value is an integer.
    #[must_use]
    pub fn is_integer(&self) -> bool {
        self.0.is_integer()
    }

    /// The sign as an ordering against zero.
    #[must_use]
    pub fn sign(&self) -> Ordering {
        match self.numer().sign() {
            Sign::Minus => Ordering::Less,
            Sign::NoSign => Ordering::Equal,
            Sign::Plus => Ordering::Greater,
        }
    }

    /// Absolute value.
    #[must_use]
    pub fn abs(&self) -> Self {
        Self(self.0.abs())
    }

    /// Multiplicative inverse, or `None` for zero.
    #[must_use]
    pub fn recip(&self) -> Option<Self> {
        if self.is_zero() {
            return None;
        }
        let value = self.0.recip();
        record(fraction_bits(&value));
        Some(Self(value))
    }

    /// Exact quotient, or `None` when `rhs` is zero.
    #[must_use]
    pub fn checked_div(&self, rhs: &Self) -> Option<Self> {
        if rhs.is_zero() {
            return None;
        }
        Some(self / rhs)
    }

    /// Largest integer not above the value.
    #[must_use]
    pub fn floor_int(&self) -> BigInt {
        self.0.numer().div_floor(self.0.denom())
    }

    /// Smallest integer not below the value.
    #[must_use]
    pub fn ceil_int(&self) -> BigInt {
        self.0.numer().div_ceil(self.0.denom())
    }

    /// Reduced-fraction bit length `bits(numer) + bits(denom)`.
    #[must_use]
    pub fn bits(&self) -> u64 {
        fraction_bits(&self.0)
    }

    /// The larger of two values.
    #[must_use]
    pub fn max_of(self, other: Self) -> Self {
        if other > self { other } else { self }
    }

    /// The smaller of two values.
    #[must_use]
    pub fn min_of(self, other: Self) -> Self {
        if other < self { other } else { self }
    }

    /// The underlying `num-rational` value.
    #[must_use]
    pub const fn inner(&self) -> &BigRational {
        &self.0
    }
}

/// Bit length of a reduced fraction.
fn fraction_bits(value: &BigRational) -> u64 {
    value.numer().bits().saturating_add(value.denom().bits())
}

/// Wraps a freshly computed fraction, recording the operation.
fn counted(value: BigRational) -> Rat {
    record(fraction_bits(&value));
    Rat(value)
}

/// Implements a counted binary operator for every owned/borrowed combination.
macro_rules! counted_binop {
    ($trait:ident, $method:ident) => {
        impl $trait<&Rat> for &Rat {
            type Output = Rat;
            fn $method(self, rhs: &Rat) -> Rat {
                counted((&self.0).$method(&rhs.0))
            }
        }
        impl $trait<Rat> for Rat {
            type Output = Rat;
            fn $method(self, rhs: Rat) -> Rat {
                counted(self.0.$method(rhs.0))
            }
        }
        impl $trait<&Rat> for Rat {
            type Output = Rat;
            fn $method(self, rhs: &Rat) -> Rat {
                counted(self.0.$method(&rhs.0))
            }
        }
        impl $trait<Rat> for &Rat {
            type Output = Rat;
            fn $method(self, rhs: Rat) -> Rat {
                counted((&self.0).$method(rhs.0))
            }
        }
    };
}

counted_binop!(Add, add);
counted_binop!(Sub, sub);
counted_binop!(Mul, mul);
// Division by zero panics inside `num-rational`; callers that cannot rule it out
// use `Rat::checked_div`.
counted_binop!(Div, div);

impl Neg for Rat {
    type Output = Self;
    fn neg(self) -> Self {
        Self(-self.0)
    }
}

impl Neg for &Rat {
    type Output = Rat;
    fn neg(self) -> Rat {
        Rat(-&self.0)
    }
}

impl From<i64> for Rat {
    fn from(value: i64) -> Self {
        Self::int(value)
    }
}

impl From<BigInt> for Rat {
    fn from(value: BigInt) -> Self {
        Self::from_bigint(value)
    }
}

impl fmt::Display for Rat {
    /// Formats as `"n"` for integers and `"n/d"` otherwise (the fixture format).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.is_integer() {
            write!(f, "{}", self.0.numer())
        } else {
            write!(f, "{}/{}", self.0.numer(), self.0.denom())
        }
    }
}

impl fmt::Debug for Rat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// Why a string is not an exact rational in the fixture format.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ParseRatError(pub String);

impl fmt::Display for ParseRatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "not an exact rational: {}", self.0)
    }
}

impl std::error::Error for ParseRatError {}

impl FromStr for Rat {
    type Err = ParseRatError;

    /// Parses `"-3"`, `"7/2"`: an integer, or a fraction with a positive denominator.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let fail = || ParseRatError(text.to_owned());
        let (numer_text, denom_text) = text.split_once('/').unwrap_or((text, "1"));
        let numer = parse_integer(numer_text).ok_or_else(fail)?;
        let denom = parse_integer(denom_text).ok_or_else(fail)?;
        if !denom.is_positive() {
            return Err(fail());
        }
        Ok(Self(BigRational::new(numer, denom)))
    }
}

/// Parses an optionally signed decimal integer with no surrounding space.
fn parse_integer(text: &str) -> Option<BigInt> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    BigInt::from_str(text).ok()
}

impl serde::Serialize for Rat {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> serde::Deserialize<'de> for Rat {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}

/// Dot product of two equally long vectors.
#[must_use]
pub fn dot(lhs: &[Rat], rhs: &[Rat]) -> Rat {
    lhs.iter().zip(rhs).fold(Rat::zero(), |acc, (a, b)| {
        if a.is_zero() || b.is_zero() {
            acc
        } else {
            acc + a * b
        }
    })
}

/// Parses a slice of fixture strings.
///
/// # Errors
/// Returns the first string that is not an exact rational.
pub fn parse_vec(items: &[&str]) -> Result<Vec<Rat>, ParseRatError> {
    items.iter().map(|text| text.parse()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_prints_fixture_format() {
        let half: Rat = "7/2".parse().expect("7/2 parses");
        assert_eq!(half.to_string(), "7/2", "fractions keep the slash form");
        let reduced: Rat = "6/4".parse().expect("6/4 parses");
        assert_eq!(reduced.to_string(), "3/2", "parsing reduces");
        assert!("1/0".parse::<Rat>().is_err(), "zero denominator rejected");
        assert!(
            "1/-2".parse::<Rat>().is_err(),
            "negative denominator rejected"
        );
        assert!("1.5".parse::<Rat>().is_err(), "decimals rejected");
        assert!(" 1".parse::<Rat>().is_err(), "spaces rejected");
    }

    #[test]
    fn measure_counts_operations_and_bits() {
        let (sum, stats) = measure(|| {
            let a = Rat::int(3);
            let b = Rat::pow2(40);
            let product = &a * &b;
            product + a
        });
        assert_eq!(sum, Rat::int(3) * Rat::pow2(40) + Rat::int(3), "value");
        assert_eq!(stats.ops, 2, "two counted operations");
        assert!(stats.max_bits >= 41, "2^40 * 3 has at least 41 bits");
    }

    #[test]
    fn nested_measure_composes() {
        let (_, outer) = measure(|| {
            let (_, inner) = measure(|| Rat::one() + Rat::one());
            assert_eq!(inner.ops, 1, "inner sees its own op");
            Rat::one() * Rat::int(2)
        });
        assert_eq!(outer.ops, 2, "outer includes the inner op");
    }

    #[test]
    fn floor_and_ceil_handle_negatives() {
        let value: Rat = "-7/2".parse().expect("parses");
        assert_eq!(value.floor_int(), BigInt::from(-4_i32), "floor of -3.5");
        assert_eq!(value.ceil_int(), BigInt::from(-3_i32), "ceil of -3.5");
    }
}
