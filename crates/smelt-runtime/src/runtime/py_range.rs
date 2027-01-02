// A Python `range`: the numbers a `for` loop walks, and the object a program
// holds.
//
// The walk of `range(start, stop, step)` holds its next number, the step and how many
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
    // @smelt:if py_range_object

    //~ How many numbers are left.
    fn count_left(&self) -> SmeltPyInt {
        self.big.as_ref().map_or_else(|| SmeltPyInt::from(self.left.get()), |range| SmeltPyInt::from_big(range.left.borrow().clone().max(::num_bigint::BigInt::ZERO)))
    }
    // @smelt:end
    // @smelt:if split_loops

    //~ The numbers that are left, if there are more than `few` and they are turns of a loop that
    //~ goes up by one from 0 or later.
    fn many_turns(&self, few: usize) -> Option<::std::ops::Range<usize>> {
        let from = usize::try_from(self.next.get()).ok().filter(|_| self.step == 1)?;
        let end = from.checked_add(usize::try_from(self.left.get()).ok()?)?;
        (end - from > few).then_some(from..end)
    }

    //~ Goes on from `turn`, one of those numbers or their end.
    fn go_to(&self, turn: usize) {
        let next = i64::try_from(turn).unwrap_or(i64::MAX);
        self.left.set(self.left.get() - next.abs_diff(self.next.replace(next)));
    }
    // @smelt:end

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

// @smelt:item SmeltPyRangeObject when py_range_object
/// A Python `range` a program holds: its start, stop and step.
//~ Behind a pointer, which tells it from another of the same numbers.
#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct SmeltPyRangeObject(::std::rc::Rc<[SmeltPyInt; 3]>);

impl Default for SmeltPyRangeObject { fn default() -> Self { Self::new(&SmeltPyInt::Small(0), &SmeltPyInt::Small(0), &SmeltPyInt::Small(1)) } }

//~ Two ranges are equal when they are the same numbers.
impl PartialEq for SmeltPyRangeObject { fn eq(&self, other: &Self) -> bool { self.told() == other.told() } }
impl Eq for SmeltPyRangeObject {}
impl ::std::hash::Hash for SmeltPyRangeObject { fn hash<H: ::std::hash::Hasher>(&self, state: &mut H) { self.told().hash(state); } }

#[allow(dead_code)]
impl SmeltPyRangeObject {
    //~ `range(start, stop, step)` for a step the frontend proved nonzero.
    fn new(start: &SmeltPyInt, limit: &SmeltPyInt, step: &SmeltPyInt) -> Self { Self::of(Self::bound(start), Self::bound(limit), Self::bound(step)) }
    //~ A `bool` counts as the `int` it is.
    // @smelt:if int_bools
    fn bound(given: &SmeltPyInt) -> SmeltPyInt { given.plain() }
    // @smelt:else
//=     fn bound(given: &SmeltPyInt) -> SmeltPyInt { given.clone() }
    // @smelt:end
    fn of(start: SmeltPyInt, limit: SmeltPyInt, step: SmeltPyInt) -> Self { Self(::std::rc::Rc::new([start, limit, step])) }
    //~ `range(start, stop, step)`: a zero step is a `ValueError`.
    fn checked(start: &SmeltPyInt, limit: &SmeltPyInt, step: &SmeltPyInt) -> Result<Self, Box<dyn ::std::error::Error>> {
        SmeltPyRange::checked(start, limit, step).map(|_walk| Self::new(start, limit, step))
    }
    fn start(&self) -> SmeltPyInt { self.0[0].clone() }
    fn stop(&self) -> SmeltPyInt { self.0[1].clone() }
    fn step(&self) -> SmeltPyInt { self.0[2].clone() }
    //~ The numbers a loop walks.
    fn walk(&self) -> SmeltPyRange { SmeltPyRange::new(&self.0[0], &self.0[1], &self.0[2]) }
    fn items(&self) -> SmeltList<SmeltPyInt> {
        let walk = self.walk();
        SmeltList::from(::std::iter::from_fn(|| walk.has_next().then(|| walk.next())).collect::<Vec<_>>())
    }
    //~ How many numbers it is, exact at any size.
    fn count_all(&self) -> SmeltPyInt { self.walk().count_left() }
    //~ `len(r)`, a machine integer.
    fn len(&self) -> Result<i64, Box<dyn ::std::error::Error>> { self.count_all().as_small().ok_or_else(|| smelt_py_overflow_error("Python int too large to convert to C ssize_t")) }
    //~ The number at `position` from the start, which may be outside.
    fn number(&self, position: &SmeltPyInt) -> SmeltPyInt { &self.0[0] + &(position * &self.0[2]) }
    //~ What `==` and `hash` go by: how many numbers, the first, and the step
    //~ between two.
    fn told(&self) -> (SmeltPyInt, Option<SmeltPyInt>, Option<SmeltPyInt>) {
        let count = self.count_all();
        let (first, step) = ((!count.is_zero()).then(|| self.start()), (count > SmeltPyInt::Small(1)).then(|| self.step()));
        (count, first, step)
    }
    //~ `r[i]`, a negative `i` counting from the end.
    fn get(&self, index: i64) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> {
        let count = self.count_all();
        let given = SmeltPyInt::Small(index);
        let position = if index < 0 { &given + &count } else { given };
        if position.is_negative() || position >= count { return Err(smelt_py_index_error("range object index out of range")); }
        Ok(self.number(&position))
    }
    //~ `r[start:stop:step]`: a range too.
    fn slice(&self, start: Option<i64>, end: Option<i64>, stride: Option<i64>) -> Result<Self, Box<dyn ::std::error::Error>> {
        let by = stride.unwrap_or(1);
        if by == 0 { return Err(smelt_py_value_error("slice step cannot be zero")); }
        let count = self.count_all();
        let (low, high) = if by < 0 { (SmeltPyInt::Small(-1), &count - &SmeltPyInt::Small(1)) } else { (SmeltPyInt::Small(0), count.clone()) };
        let place = |bound: i64| { let given = SmeltPyInt::Small(bound); if bound < 0 { (&given + &count).max(low.clone()) } else { given.min(high.clone()) } };
        let (head, tail) = if by < 0 { (&high, &low) } else { (&low, &high) };
        let (from, until) = (start.map_or_else(|| head.clone(), place), end.map_or_else(|| tail.clone(), place));
        Ok(Self::of(self.number(&from), self.number(&until), &self.0[2] * &SmeltPyInt::Small(by)))
    }
    //~ Where `number` is, or `None`.
    fn position(&self, number: &SmeltPyInt) -> Option<SmeltPyInt> {
        let (place, rest) = (number - &self.0[0]).divmod(&self.0[2]).ok()?;
        (rest.is_zero() && !place.is_negative() && place < self.count_all()).then_some(place)
    }
    fn contains(&self, number: &SmeltPyInt) -> bool { self.position(number).is_some() }
    fn count(&self, number: &SmeltPyInt) -> SmeltPyInt { SmeltPyInt::from(self.contains(number)) }
    fn index(&self, number: &SmeltPyInt) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> {
        self.position(number).ok_or_else(|| smelt_py_value_error("range.index(x): x not in range"))
    }
}

impl SmeltPyRepr for SmeltPyRangeObject {
    fn py_repr(&self) -> String {
        let [start, limit, step] = &*self.0;
        if *step == SmeltPyInt::Small(1) { format!("range({start}, {limit})") } else { format!("range({start}, {limit}, {step})") }
    }
}

// @smelt:if js_keyed
impl SmeltKey for SmeltPyRangeObject {
    fn same_key(&self, other: &Self) -> bool { self == other }
    fn key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(self)) }
}
// @smelt:end

// @smelt:if unknown
//~ JavaScript has no such object: it is given the numbers.
impl IntoSmeltUnknown for SmeltPyRangeObject { fn into_smelt_unknown(self) -> SmeltUnknown { self.items().into_smelt_unknown() } }
impl SmeltFromUnknown for SmeltPyRangeObject {
    fn smelt_from_unknown(value: SmeltUnknown) -> Self {
        //~ None is made in JavaScript.
        // @smelt:if py_value
        let value = match smelt_py_carried::<Self>(value) { Ok(carried) => return carried, Err(other) => other };
        // @smelt:end
        drop(value);
        smelt_panic_throw(SmeltPyException::new(&["TypeError", "Exception", "BaseException"], vec![SmeltPyException::arg(&"a range was expected".to_owned())]).into_error())
    }
}
// @smelt:end
// @smelt:item-end
