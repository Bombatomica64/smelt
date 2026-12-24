// The numbers of a Python `range` a `for` loop walks.
//
// `range(start, stop, step)` holds its next number, the step and how many
// numbers are left. In practice every range fits machine words, so a turn is one
// test, one addition and one subtraction. A range with a bound past `i64` keeps
// its own `BigInt`s behind a pointer, which the loop looks at only once no
// machine number is left, and does its own arithmetic: another caller of
// `SmeltPyInt`'s operators would cost the program's hot loops their inlined copy.

// @smelt:item SmeltPyRange when py_range
/// The numbers of a Python `range(start, stop, step)` still to come.
#[allow(dead_code)]
struct SmeltPyRange {
    next: ::std::cell::Cell<i64>,
    step: i64,
    left: ::std::cell::Cell<u64>,
    //~ The range itself when a bound or the step is past `i64`; `left` is then 0.
    big: Option<Box<SmeltPyBigRange>>,
}

/// A `range` with a bound past `i64`.
#[allow(dead_code)]
struct SmeltPyBigRange {
    next: ::std::cell::RefCell<::num_bigint::BigInt>,
    step: ::num_bigint::BigInt,
    left: ::std::cell::RefCell<::num_bigint::BigInt>,
}

#[allow(dead_code)]
impl SmeltPyRange {
    //~ `range(start, stop, step)` for a step the frontend proved nonzero.
    fn new(start: &SmeltPyInt, limit: &SmeltPyInt, step: &SmeltPyInt) -> Self {
        let (Some(next), Some(last), Some(step_by)) = (start.as_small(), limit.as_small(), step.as_small()) else {
            return Self::from_big(SmeltPyBigRange::new(start.to_big(), &limit.to_big(), step.to_big()));
        };
        let distance = if step_by < 0 { i128::from(next) - i128::from(last) } else { i128::from(last) - i128::from(next) };
        let left = u64::try_from(distance).map_or(0, |distance| distance.div_ceil(step_by.unsigned_abs()));
        Self { next: next.into(), step: step_by, left: left.into(), big: None }
    }

    //~ `range(start, stop, step)`: a zero step is a `ValueError`.
    fn checked(start: &SmeltPyInt, limit: &SmeltPyInt, step: &SmeltPyInt) -> Result<Self, Box<dyn ::std::error::Error>> {
        if step.is_zero() {
            return Err(smelt_py_value_error("range() arg 3 must not be zero"));
        }
        Ok(Self::new(start, limit, step))
    }

    #[cold]
    fn from_big(range: SmeltPyBigRange) -> Self {
        Self { next: 0.into(), step: 0, left: 0.into(), big: Some(Box::new(range)) }
    }

    #[inline]
    fn has_next(&self) -> bool {
        self.left.get() > 0 || self.big.as_ref().is_some_and(|range| range.has_next())
    }

    //~ The next number of a range that has one.
    #[inline]
    fn next(&self) -> SmeltPyInt {
        if let (0, Some(range)) = (self.left.get(), &self.big) {
            return range.next();
        }
        let number = self.next.get();
        self.left.set(self.left.get().wrapping_sub(1));
        self.next.set(number.wrapping_add(self.step));
        SmeltPyInt::Small(number)
    }

    //~ `reversed(r)`: the same numbers from the last to the first. The last one is
    //~ between the bounds, so arithmetic that wraps on the way comes back to it.
    fn reversed(&self) -> Self {
        if let Some(range) = &self.big {
            return Self::from_big(range.reversed());
        }
        let last = self.next.get().wrapping_add(self.step.wrapping_mul(self.left.get().wrapping_sub(1).cast_signed()));
        Self { next: last.into(), step: self.step.wrapping_neg(), left: self.left.clone(), big: None }
    }
}

#[allow(dead_code)]
impl SmeltPyBigRange {
    #[cold]
    fn new(next: ::num_bigint::BigInt, limit: &::num_bigint::BigInt, step: ::num_bigint::BigInt) -> Self {
        let left = ::num_integer::Integer::div_ceil(&(limit - &next), &step);
        Self { next: next.into(), step, left: left.into() }
    }

    #[cold]
    #[inline(never)]
    fn has_next(&self) -> bool {
        *self.left.borrow() > ::num_bigint::BigInt::ZERO
    }

    #[cold]
    #[inline(never)]
    fn next(&self) -> SmeltPyInt {
        *self.left.borrow_mut() -= 1_u8;
        let following = &*self.next.borrow() + &self.step;
        SmeltPyInt::from_big(self.next.replace(following))
    }

    #[cold]
    fn reversed(&self) -> Self {
        let last = &*self.next.borrow() + &self.step * (&*self.left.borrow() - 1_u8);
        Self { next: last.into(), step: -&self.step, left: self.left.clone() }
    }
}
// @smelt:item-end
