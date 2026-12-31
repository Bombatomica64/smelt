// JavaScript `Math` operations whose Rust spelling disagrees with the specification.

// JavaScript rounds a tie toward +∞; Rust's `f64::round` rounds a tie away
// from zero. They disagree for every negative value whose fraction is
// exactly 0.5 — `Math.round(-1.5)` is `-1` in JavaScript and `-2.0` in
// Rust — which is what made es-toolkit's `round` specs disagree.
//
// Not `(x + 0.5).floor()`: the ECMA-262 note on `Math.round` calls out that
// the naive form is wrong for very large `x`, where adding `0.5` is not
// representable. `floor` is exact at those magnitudes and the fraction is
// then `0`, so the value passes through unchanged.
//
// `-0` is preserved: JavaScript's `Math.round(-0.5)` is `-0`, and
// `Object.is(-0, 0)` is `false`, so a caller that inspects the sign of a
// zero must see the JavaScript answer. NaN and the infinities pass through
// because `floor` already leaves them alone.
// JavaScript `Math.max`/`Math.min` of two numbers. Rust's `f64::max`/`min`
// answer the non-NaN operand and treat `-0` and `+0` as equal; JavaScript
// answers `NaN` when either operand is `NaN`, and orders `-0` below `+0`, so
// `Math.max(-0, 0)` is `+0` and `Math.min(0, -0)` is `-0`.
// @smelt:item smelt_math_max when math_extrema
/// JavaScript `Math.max` of two numbers.
#[allow(dead_code)]
fn smelt_math_max(left: f64, right: f64) -> f64 { if left.is_nan() || right.is_nan() { return f64::NAN; } match left.partial_cmp(&right) { Some(::std::cmp::Ordering::Greater) => left, Some(::std::cmp::Ordering::Less) => right, _ => if left.is_sign_negative() { right } else { left } } }

/// JavaScript `Math.min` of two numbers.
#[allow(dead_code)]
fn smelt_math_min(left: f64, right: f64) -> f64 { if left.is_nan() || right.is_nan() { return f64::NAN; } match left.partial_cmp(&right) { Some(::std::cmp::Ordering::Less) => left, Some(::std::cmp::Ordering::Greater) => right, _ => if left.is_sign_positive() { right } else { left } } }
// @smelt:item-end

// @smelt:item smelt_math_round when math_round
/// JavaScript `Math.round`: a tie rounds toward +∞, not away from zero.
fn smelt_math_round(value: f64) -> f64 { let floor = value.floor(); let rounded = if value - floor >= 0.5 { floor + 1.0 } else { floor }; if rounded == 0.0 && value.is_sign_negative() { -0.0 } else { rounded } }

// @smelt:item-end

// `fmod` finds the remainder one bit at a time, about 200 instructions for a
// product by 48271. Both operands are whole in most programs, and an integer
// division answers the same there. `as i64` is exact for a whole number below
// 2^63, so the round trip tells a fraction, a NaN and an infinity from one; it
// saturates at 2^63, which is therefore no whole number here. The sign bit
// rules out a negative dividend and `-0`, whose remainder may be `-0`.
// @smelt:item smelt_number_remainder when number_remainder
/// JavaScript `dividend % divisor`.
#[inline]
#[expect(clippy::cast_possible_truncation, clippy::cast_precision_loss, clippy::float_cmp, reason = "the exact round trip rejects every lossy cast")]
fn smelt_number_remainder(dividend: f64, divisor: f64) -> f64 {
    let (whole, by) = (dividend as i64, divisor as i64);
    if dividend.is_sign_positive() && whole as f64 == dividend && whole != i64::MAX && by as f64 == divisor && by != 0 { return (whole % by) as f64; }
    dividend % divisor
}

// @smelt:item-end

// @smelt:item smelt_py_floor_div_int when python_division
/// Python `int // int`: the quotient rounded toward negative infinity.
fn smelt_py_floor_div_int(lhs: i64, rhs: i64) -> i64 { let quotient = lhs.wrapping_div(rhs); if lhs.wrapping_rem(rhs) != 0 && (lhs < 0) != (rhs < 0) { quotient - 1 } else { quotient } }
/// Python `int % int`: the remainder takes the sign of the divisor.
fn smelt_py_mod_int(lhs: i64, rhs: i64) -> i64 { let remainder = lhs.wrapping_rem(rhs); if remainder != 0 && (remainder < 0) != (rhs < 0) { remainder + rhs } else { remainder } }
/// Python `float % float`: CPython's `float_rem`, sign of the divisor, and a zero
/// result keeps it too.
fn smelt_py_mod_float(lhs: f64, rhs: f64) -> f64 { let remainder = lhs % rhs; if remainder == 0.0 { 0.0_f64.copysign(rhs) } else if (remainder < 0.0) != (rhs < 0.0) { remainder + rhs } else { remainder } }
/// Python `float // float`: CPython's `float_floor_div`, exact where `(a / b).floor()`
/// is not (`1.0 // 0.1` is `9.0`).
fn smelt_py_floor_div_float(lhs: f64, rhs: f64) -> f64 { let mut remainder = lhs % rhs; let mut quotient = (lhs - remainder) / rhs; if remainder != 0.0 && (remainder < 0.0) != (rhs < 0.0) { remainder += rhs; quotient -= 1.0; } let _ = remainder; if quotient == 0.0 { return 0.0_f64.copysign(lhs / rhs); } let floored = quotient.floor(); if quotient - floored > 0.5 { floored + 1.0 } else { floored } }
/// Python `float / float`, the unchecked half of a checked true division.
fn smelt_py_true_div(lhs: f64, rhs: f64) -> f64 { lhs / rhs }
/// Run a Python division, raising `ZeroDivisionError` on a zero divisor.
fn smelt_py_checked_division<T: PartialEq + Default>(lhs: T, rhs: T, divide: fn(T, T) -> T) -> Result<T, Box<dyn ::std::error::Error>> { if rhs == T::default() { return Err(SmeltPyException::new(&["ZeroDivisionError", "ArithmeticError", "Exception", "BaseException"], vec![SmeltPyException::arg(&"division by zero".to_owned())]).into_error()); } Ok(divide(lhs, rhs)) }

// @smelt:item-end

// @smelt:item smelt_py_unpack when python_unpack
/// The items of Python's `a, b = items`: exactly `N`, or a `ValueError`, which
/// says how many there are when `counted`.
fn smelt_py_unpack<T: Clone, const N: usize>(items: &[T], counted: bool) -> Result<[T; N], Box<dyn ::std::error::Error>> {
    <[T; N]>::try_from(items.iter().take(N + 1).cloned().collect::<Vec<_>>()).map_err(|taken| smelt_py_value_error(&match (taken.len() < N, counted) {
        (true, _) => format!("not enough values to unpack (expected {N}, got {})", items.len()),
        (false, true) => format!("too many values to unpack (expected {N}, got {})", items.len()),
        (false, false) => format!("too many values to unpack (expected {N})"),
    }))
}
// @smelt:if iterator_result
/// The same of a generator, which goes on no further than one item too many.
#[allow(dead_code)]
fn smelt_py_unpack_steps<T: Clone, R: Clone + Default, S, const N: usize>(items: &SmeltGenerator<T, R, S>) -> Result<[T; N], Box<dyn ::std::error::Error>> {
    let mut taken = Vec::with_capacity(N + 1);
    while taken.len() <= N && let SmeltGeneratorResult::Yielded(item) = items.try_resume(SmeltGeneratorCommand::Next(None))? { taken.push(item); }
    smelt_py_unpack(&taken, false)
}
// @smelt:end

// @smelt:item-end

// @smelt:item smelt_py_list_read when python_list_read
/// Python's `xs[i]`: a negative `i` counts from the end, and an `i` out of range
/// raises `IndexError`.
fn smelt_py_list_read<T: Clone>(list: &SmeltList<T>, index: i64) -> Result<T, Box<dyn ::std::error::Error>> { /*@if py_wide*/if list.is_linked() { let item = smelt_py_linked_read(list, index)?; return Ok(item); } /*@end*/let items = list.borrow(); let at = if index < 0 { index.saturating_add(i64::try_from(items.len()).unwrap_or(i64::MAX)) } else { index }; usize::try_from(at).ok().and_then(|at| items.get(at).cloned()).ok_or_else(|| smelt_py_index_error("list index out of range")) }
// @smelt:if py_wide
/// [`smelt_py_list_read`] of a list that may hold an item of another type, which
/// raises only when it is the one read.
#[cold]
fn smelt_py_linked_read<T: Clone>(list: &SmeltList<T>, index: i64) -> Result<T, Box<dyn ::std::error::Error>> {
    let at = if index < 0 { index.saturating_add(i64::try_from(list.len()).unwrap_or(i64::MAX)) } else { index };
    usize::try_from(at).ok().and_then(|at| list.get_index(at)).ok_or_else(|| smelt_py_index_error("list index out of range"))
}
// @smelt:end

// @smelt:item-end

// @smelt:item smelt_py_key_error when python_dict_read
/// The `KeyError` of a missing `d[key]`, whose one argument is the key.
fn smelt_py_key_error<K: SmeltPyRepr>(key: &K) -> Box<dyn ::std::error::Error> { SmeltPyException::new(&["KeyError", "LookupError", "Exception", "BaseException"], vec![SmeltPyException::arg(key)]).into_error() }

// @smelt:item-end
