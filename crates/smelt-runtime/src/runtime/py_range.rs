// Python's `range`: the immutable sequence a `for` loop over one walks.
//
// `range(start, stop, step)` holds its first number, the step and how many
// numbers there are; a number is computed from its position. In practice every
// range fits machine words, so an item is one multiplication and one addition.
// A range with a bound past `i64` keeps its own `BigInt`s behind a pointer, out
// of the loop's way, and does its own arithmetic: another caller of
// `SmeltPyInt`'s operators would cost the program's hot loops their inlined copy.

// @smelt:item SmeltPyRange when py_range
/// Python's `range(start, stop, step)`.
#[allow(dead_code)]
struct SmeltPyRange {
    first: i64,
    step: i64,
    //~ `usize::MAX` for a longer range, whose end no loop reaches.
    count: usize,
    //~ The range itself when a bound or the step is past `i64`.
    big: Option<Box<SmeltPyBigRange>>,
}

/// A `range` with a bound past `i64`.
#[allow(dead_code)]
struct SmeltPyBigRange {
    first: ::num_bigint::BigInt,
    step: ::num_bigint::BigInt,
    count: ::num_bigint::BigInt,
}

#[allow(dead_code)]
impl SmeltPyRange {
    //~ `range(start, stop, step)` for a step the frontend proved nonzero.
    fn new(start: &SmeltPyInt, stop: &SmeltPyInt, step: &SmeltPyInt) -> Self {
        let (Some(first), Some(last), Some(step_by)) = (start.as_small(), stop.as_small(), step.as_small()) else {
            return Self::from_big(SmeltPyBigRange::new(start.to_big(), &stop.to_big(), step.to_big()));
        };
        let distance = if step_by < 0 { i128::from(first) - i128::from(last) } else { i128::from(last) - i128::from(first) };
        let count = u64::try_from(distance).map_or(0, |distance| distance.div_ceil(step_by.unsigned_abs()));
        Self { first, step: step_by, count: usize::try_from(count).unwrap_or(usize::MAX), big: None }
    }

    //~ `range(start, stop, step)`: a zero step is a `ValueError`.
    fn checked(start: &SmeltPyInt, stop: &SmeltPyInt, step: &SmeltPyInt) -> Result<Self, Box<dyn ::std::error::Error>> {
        if step.is_zero() {
            return Err(smelt_py_value_error("range() arg 3 must not be zero"));
        }
        Ok(Self::new(start, stop, step))
    }

    #[cold]
    fn from_big(range: SmeltPyBigRange) -> Self {
        let count = usize::try_from(&range.count).unwrap_or(usize::MAX);
        Self { first: 0, step: 0, count, big: Some(Box::new(range)) }
    }

    fn len(&self) -> usize {
        self.count
    }

    //~ The number at a position below `len`.
    #[inline]
    fn item(&self, at: usize) -> SmeltPyInt {
        match &self.big {
            Some(range) => range.item(at),
            None => SmeltPyInt::Small(self.small_item(at)),
        }
    }

    //~ Exact for a position below `len`: that number is between the bounds, and
    //~ arithmetic that wraps on the way there comes back to it.
    #[allow(clippy::cast_possible_wrap, reason = "the arithmetic is modulo 2^64")]
    fn small_item(&self, at: usize) -> i64 {
        self.first.wrapping_add(self.step.wrapping_mul(at as i64))
    }

    //~ `reversed(r)`: the same numbers from the last to the first.
    fn reversed(&self) -> Self {
        match &self.big {
            Some(range) => Self::from_big(range.reversed()),
            None => Self { first: self.small_item(self.count.saturating_sub(1)), step: self.step.wrapping_neg(), count: self.count, big: None },
        }
    }
}

#[allow(dead_code)]
impl SmeltPyBigRange {
    #[cold]
    fn new(first: ::num_bigint::BigInt, stop: &::num_bigint::BigInt, step: ::num_bigint::BigInt) -> Self {
        let count = ::num_integer::Integer::div_ceil(&(stop - &first), &step).max(::num_bigint::BigInt::ZERO);
        Self { first, step, count }
    }

    #[cold]
    #[inline(never)]
    fn item(&self, at: usize) -> SmeltPyInt {
        SmeltPyInt::from_big(&self.first + &self.step * at)
    }

    #[cold]
    fn reversed(&self) -> Self {
        Self { first: &self.first + &self.step * (&self.count - 1_u8), step: -&self.step, count: self.count.clone() }
    }
}
// @smelt:item-end
