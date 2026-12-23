// Property tests for the pure runtime helpers.
//
// Each property compares a helper with a specification written here from the
// source language's own definition (ECMA-262, the CPython reference), in exact
// integer arithmetic where the helper uses floats. Do not make a specification
// call the helper, or share its method: a shared mistake would pass.

use ::num_bigint::BigInt;
use ::num_integer::Integer;
use ::num_traits::{FromPrimitive, ToPrimitive};
use proptest::prelude::*;
use proptest::test_runner::RngSeed;

/// The same bounded cases on every run, so a failure in CI is the failure here.
fn fixed_cases(cases: u32) -> ProptestConfig {
    ProptestConfig {
        cases,
        rng_seed: RngSeed::Fixed(0x5e17),
        failure_persistence: None,
        ..ProptestConfig::default()
    }
}

/// Every double, with extra weight where integer conversions change behaviour:
/// near a power of two (the widths' and `i64`'s edges) and just past a half.
fn any_number() -> impl Strategy<Value = f64> {
    prop_oneof![
        4 => any::<u64>().prop_map(f64::from_bits),
        4 => (0_i32..90, -3_i32..=3, any::<bool>()).prop_map(|(exponent, ulps, negative)| {
            let power = 2.0_f64.powi(exponent);
            let near = (0..ulps.abs()).fold(power, |value, _| if ulps < 0 { value.next_down() } else { value.next_up() });
            if negative { -near } else { near }
        }),
        4 => (any::<i64>(), 0_u32..64).prop_map(|(integer, shift)| (integer >> shift) as f64),
        2 => (-600_i32..600).prop_map(|halves| f64::from(halves) / 2.0),
        1 => prop::sample::select(vec![0.0, -0.0, f64::INFINITY, f64::NEG_INFINITY, f64::NAN, f64::MAX, f64::MIN, 5e-324]),
    ]
}

mod integer_conversions {
    use super::*;

    /// ECMA-262 `ToInt8` .. `ToBigUint64` (7.1.6-7.1.16): `truncate(value)
    /// modulo 2^bits`, moved below zero from `2^(bits-1)` when signed; NaN and
    /// the infinities are 0. Exact integers throughout.
    fn specified(value: f64, bits: u32, signed: bool) -> BigInt {
        let integer = BigInt::from_f64(value).unwrap_or_default();
        let modulus = BigInt::from(1) << bits;
        let wrapped = integer.mod_floor(&modulus);
        if signed && wrapped >= (BigInt::from(1) << (bits - 1)) { wrapped - modulus } else { wrapped }
    }

    /// ECMA-262 `ToUint8Clamp` (7.1.12), step by step.
    fn specified_clamp(value: f64) -> f64 {
        if value.is_nan() || value <= 0.0 { return 0.0; }
        if value >= 255.0 { return 255.0; }
        let floor = value.floor();
        if value < floor + 0.5 { return floor; }
        if value > floor + 0.5 { return floor + 1.0; }
        if floor % 2.0 == 0.0 { floor } else { floor + 1.0 }
    }

    /// The integer views: kind, erased element tag, width in bits, signedness.
    fn integer_kinds() -> impl Strategy<Value = (SmeltTypedArrayKind, &'static str, u32, bool)> {
        prop::sample::select(vec![
            (SmeltTypedArrayKind::Int8, "int8", 8, true),
            (SmeltTypedArrayKind::Uint8, "uint8", 8, false),
            (SmeltTypedArrayKind::Int16, "int16", 16, true),
            (SmeltTypedArrayKind::Uint16, "uint16", 16, false),
            (SmeltTypedArrayKind::Int32, "int32", 32, true),
            (SmeltTypedArrayKind::Uint32, "uint32", 32, false),
            (SmeltTypedArrayKind::BigInt64, "bigint64", 64, true),
            (SmeltTypedArrayKind::BigUint64, "biguint64", 64, false),
        ])
    }

    /// The number an erased element holds.
    fn number(value: &SmeltUnknown) -> f64 {
        if let SmeltUnknown::Number(number) = value { *number } else { f64::NAN }
    }

    proptest! {
        #![proptest_config(fixed_cases(4096))]

        #[test]
        fn an_integer_view_stores_the_value_modulo_its_width(value in any_number(), (kind, tag, bits, signed) in integer_kinds()) {
            let expected = specified(value, bits, signed);
            let stored = SmeltTypedArray::with_elements(kind, &[value]);
            let as_number = expected.to_f64().unwrap_or(f64::NAN);
            prop_assert_eq!(stored.get(0.0), Some(as_number), "the element reads back");
            let mut bytes = expected.mod_floor(&(BigInt::from(1) << bits)).to_bytes_le().1;
            bytes.resize(bits as usize / 8, 0);
            prop_assert_eq!(&stored.to_bytes(), &bytes, "the stored bytes, little-endian");

            let erased = smelt_host_buffer_encode_element(tag, &SmeltUnknown::Number(value));
            let erased_bytes: Vec<f64> = erased.iter().map(number).collect();
            prop_assert_eq!(erased_bytes, bytes.into_iter().map(f64::from).collect::<Vec<_>>(), "the erased codec stores the same bytes");
            prop_assert_eq!(number(&smelt_host_buffer_decode_element(tag, &erased, 0)), as_number, "and reads the same element");
        }

        #[test]
        fn a_clamped_view_saturates_and_rounds_ties_to_even(value in any_number()) {
            let expected = specified_clamp(value);
            let stored = SmeltTypedArray::with_elements(SmeltTypedArrayKind::Uint8Clamped, &[value]);
            prop_assert_eq!(stored.get(0.0), Some(expected), "the typed view");
            let erased = smelt_host_buffer_encode_element("uint8clamped", &SmeltUnknown::Number(value));
            prop_assert_eq!(erased.iter().map(number).collect::<Vec<_>>(), vec![expected], "the erased codec");
        }

        #[test]
        fn bitwise_operators_convert_with_to_int32(left in any_number(), right in any_number()) {
            let answer = |op: &str| number(&smelt_unknown_arithmetic(op, SmeltUnknown::Number(left), SmeltUnknown::Number(right)));
            let (int, uint) = (specified(left, 32, true), specified(left, 32, false));
            let other = specified(right, 32, true);
            //~ `>>>` and `<<` by the count modulo 32, in unbounded integers.
            let count = specified(right, 32, false).mod_floor(&BigInt::from(32)).to_u32().unwrap_or(0);
            let shifted_left = specified((&int << count).to_f64().unwrap_or(f64::NAN), 32, true);
            for (op, expected) in [("|", &int | &other), ("&", &int & &other), ("^", &int ^ &other), ("<<", shifted_left), (">>", &int >> count), (">>>", &uint >> count)] {
                prop_assert_eq!(Some(answer(op)), expected.to_f64(), "{} {} {}", left, op, right);
            }
        }

        #[test]
        fn parse_int_converts_its_radix_with_to_int32(radix in any_number()) {
            //~ ECMA-262 `parseInt` steps 6-9 on "10", whose value is the radix itself.
            let expected = match specified(radix, 32, true).to_i64() {
                Some(0) => Some(10.0),
                Some(base @ 2..=36) => base.to_f64(),
                _ => None,
            };
            let parsed = smelt_parse_int("10", radix);
            prop_assert_eq!((!parsed.is_nan()).then_some(parsed), expected);
        }
    }
}

mod python_slices {
    use super::*;

    /// A slice bound or step: small, or at the ends of `i64`.
    fn bound() -> impl Strategy<Value = i64> {
        prop_oneof![
            4 => -12_i64..=12,
            1 => (0_i64..12).prop_map(|offset| i64::MAX - offset),
            1 => (0_i64..12).prop_map(|offset| i64::MIN + offset),
            1 => any::<i64>(),
        ]
    }

    /// The positions of `xs[start:end:step]` by the language reference: the
    /// `p = i + n*k` with `n >= 0` that stay before `j`, where a negative bound
    /// counts from the end and an out-of-range one is cut to the sequence.
    /// Found by asking of every index whether it is one of them, in `i128`.
    fn specified(len: usize, start: Option<i64>, end: Option<i64>, step: i64) -> Vec<usize> {
        let (len, step) = (len as i128, i128::from(step));
        let from_end = |bound: i64| { let bound = i128::from(bound); if bound < 0 { bound + len } else { bound } };
        let mut positions: Vec<i128> = (0..len).collect();
        if step > 0 {
            let first = start.map_or(0, from_end).max(0);
            positions.retain(|at| *at >= first && (at - first) % step == 0 && end.is_none_or(|end| *at < from_end(end)));
        } else {
            let first = start.map_or(len - 1, from_end).min(len - 1);
            positions.retain(|at| *at <= first && (first - at) % step == 0 && end.is_none_or(|end| *at > from_end(end)));
            positions.reverse();
        }
        positions.into_iter().filter_map(|at| usize::try_from(at).ok()).collect()
    }

    proptest! {
        #![proptest_config(fixed_cases(4096))]

        #[test]
        fn a_slice_picks_the_positions_of_the_reference(len in 0_usize..9, start in prop::option::of(bound()), end in prop::option::of(bound()), step in bound()) {
            let positions = smelt_py_slice_positions(len, start, end, step).ok();
            prop_assert_eq!(positions, (step != 0).then(|| specified(len, start, end, step)));
        }

        #[test]
        fn a_slice_assignment_replaces_the_positions_the_slice_reads(len in 0_usize..9, start in prop::option::of(bound()), end in prop::option::of(bound()), step in prop::option::of(bound()), count in 0_usize..6) {
            let before: Vec<usize> = (0..len).collect();
            let items: Vec<usize> = (100..100 + count).collect();
            let mut list = before.clone();
            let assigned = smelt_py_slice_assign(&mut list, start, end, step, items.clone()).is_ok();
            let step = step.unwrap_or(1);
            let positions = if step == 0 { Vec::new() } else { specified(len, start, end, step) };
            if step == 1 {
                //~ A plain slice may change the length; an empty one inserts at its start.
                let at = start.map_or(0, |start| { let start = i128::from(start); (if start < 0 { start + len as i128 } else { start }).clamp(0, len as i128) }) as usize;
                let mut expected = before[..at].to_vec();
                expected.extend(&items);
                expected.extend(&before[at + positions.len()..]);
                prop_assert!(assigned, "a plain slice takes any number of items");
                prop_assert_eq!(list, expected);
            } else if step == 0 || positions.len() != items.len() {
                prop_assert!(!assigned, "a zero step or a length mismatch is a ValueError");
                prop_assert_eq!(list, before, "and changes nothing");
            } else {
                let mut expected = before;
                for (at, item) in positions.into_iter().zip(items) { expected[at] = item; }
                prop_assert!(assigned, "one item per position");
                prop_assert_eq!(list, expected);
            }
        }
    }
}

mod number_text {
    use super::*;

    /// A finite double other than a zero.
    fn finite() -> impl Strategy<Value = f64> {
        prop_oneof![
            any_number(),
            //~ Dyadic fractions of 53 bits: the ties between two shortest texts.
            (1_u64 << 52..1_u64 << 53, 1_i32..24).prop_map(|(integer, bits)| integer as f64 / 2.0_f64.powi(bits)),
            //~ Short decimals around the layouts' edges, `1e-7` and `1e21`.
            (1_u32..100_000, -30_i32..30).prop_map(|(digits, exponent)| format!("{digits}e{exponent}").parse().unwrap_or(1.0)),
        ]
        .prop_filter("finite and not zero", |value| value.is_finite() && *value != 0.0)
    }

    /// The significant digits of decimal text, without the zeros around them.
    fn significant(text: &str) -> String {
        let mantissa = text.split('e').next().unwrap_or("");
        let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
        digits.trim_matches('0').to_owned()
    }

    /// Checks that `text` holds the fewest digits that still read back as
    /// `value`, and among those the ones closest to it, the even ones on a tie.
    fn check_shortest(text: &str, value: f64) -> Result<(), TestCaseError> {
        let digits = significant(text);
        //~ The exact value rounded half to even. Below a power of two the
        //~ doubles are denser and it may be another number; `text` is then the
        //~ only candidate, and reads back, as the caller checks.
        let rounded = |count: usize| format!("{value:.*e}", count.saturating_sub(1));
        let closest = rounded(digits.len());
        if closest.parse() == Ok(value) {
            prop_assert_eq!(&significant(&closest), &digits, "the closest {} digits", digits.len());
        }
        if digits.len() > 1 {
            prop_assert_ne!(rounded(digits.len() - 1).parse(), Ok(value), "one digit fewer is another number");
        }
        Ok(())
    }

    /// ECMA-262 `Number::toString` (6.1.6.1.20) with radix 10.
    fn check_javascript(value: f64) -> Result<(), TestCaseError> {
        let text = smelt_number_to_string(value);
        prop_assert_eq!(text.parse(), Ok(value), "the text reads back in Rust");
        prop_assert_eq!(smelt_string_to_number(&text).to_bits(), value.to_bits(), "and through `Number(text)`");
        prop_assert_eq!(smelt_parse_float(text.as_str()).to_bits(), value.to_bits(), "and through `parseFloat`");
        check_shortest(&text, value)?;
        prop_assert_eq!(significant(&smelt_number_to_exponential(value, None)), significant(&text), "`toExponential()` has the same digits");
        let exponential = value.abs() >= 1e21 || value.abs() < 1e-6;
        prop_assert_eq!(text.contains('e'), exponential, "the layout of {}", text);
        if exponential {
            let (mantissa, exponent) = text.trim_start_matches('-').split_once('e').unwrap_or_default();
            let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, "1"));
            prop_assert!(whole.len() == 1 && whole != "0" && !fraction.ends_with('0'), "the mantissa of {}", text);
            prop_assert!(exponent.starts_with(['+', '-']) && !exponent[1..].starts_with('0'), "the exponent of {}", text);
        } else if let Some((_, fraction)) = text.split_once('.') {
            prop_assert!(!fraction.is_empty() && !fraction.ends_with('0'), "no trailing zeros in {}", text);
        }
        Ok(())
    }

    /// `CPython`'s `float.__repr__`: the shortest digits, always marked as a
    /// float, with an exponent of two digits or more below 1e-4 and from 1e16.
    fn check_python(value: f64) -> Result<(), TestCaseError> {
        let text = smelt_py_float_repr(value);
        prop_assert_eq!(text.parse(), Ok(value), "the text reads back");
        check_shortest(&text, value)?;
        let exponential = value.abs() >= 1e16 || value.abs() < 1e-4;
        prop_assert_eq!(text.contains('e'), exponential, "the layout of {}", text);
        if exponential {
            let exponent = text.split_once('e').map_or("", |(_, exponent)| exponent);
            prop_assert!(exponent.starts_with(['+', '-']) && exponent.len() >= 3, "the exponent of {}", text);
        } else {
            prop_assert!(text.contains('.'), "{} is marked as a float", text);
        }
        Ok(())
    }

    proptest! {
        #![proptest_config(fixed_cases(4096))]

        #[test]
        fn a_number_prints_its_shortest_text(value in finite()) {
            check_javascript(value)?;
        }

        #[test]
        fn a_python_float_prints_its_shortest_text(value in finite()) {
            check_python(value)?;
        }

        /// A safe integer prints exactly in every radix, and `parseInt` reads it back.
        #[test]
        fn a_safe_integer_round_trips_in_every_radix(integer in -(1_i64 << 53)..=(1_i64 << 53), shift in 0_u32..53, radix in 2_u32..=36) {
            let integer = integer >> shift;
            let text = smelt_number_to_string_radix(integer as f64, radix);
            prop_assert_eq!(i64::from_str_radix(&text, radix), Ok(integer), "{}", text);
            prop_assert_eq!(smelt_parse_int(text.as_str(), f64::from(radix)), integer as f64, "{}", text);
        }
    }

    /// Every power of two: the doubles below it are twice as dense, so the
    /// digits closest to it may read back as another number (2^-24).
    #[test]
    fn a_power_of_two_prints_its_shortest_text() -> Result<(), TestCaseError> {
        for power in ::std::iter::successors(Some(f64::from_bits(1)), |power| Some(power * 2.0)).take_while(|power| power.is_finite()) {
            check_javascript(power)?;
            check_python(power)?;
        }
        Ok(())
    }

    /// The values the round trips leave out.
    #[test]
    fn the_values_without_digits_print_their_names() {
        assert_eq!([0.0, -0.0, f64::INFINITY, f64::NEG_INFINITY, f64::NAN].map(smelt_number_to_string), ["0", "0", "Infinity", "-Infinity", "NaN"]);
        assert_eq!([0.0, -0.0, f64::INFINITY, f64::NEG_INFINITY, f64::NAN].map(smelt_py_float_repr), ["0.0", "-0.0", "inf", "-inf", "nan"]);
    }
}
