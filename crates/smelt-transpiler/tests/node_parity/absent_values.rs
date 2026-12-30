//! `null` and `undefined` where a value crosses between types.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: a `number | null` given to a `T | undefined`, a
/// `number | undefined` given to a `T | null`, a type with both, and the same
/// for results, keep the absent value they hold. A `null` used to arrive as
/// `undefined`, and an `undefined` result as `NaN`.
///
/// Type preservation, on the same source: the caller's values keep their
/// types; `lastOf`'s result is stored with a layer for each absent value.
#[test]
fn absence_across_generic_calls() -> TestResult {
    let program = verified_program("absence_across_generic_calls", &[])?;
    ensure(
        program.contains(": Option<Option<f64>> = match last_of("),
        format!("the result is stored at its own type:\n{program}"),
    )
}

/// Behaviour, against Node: `Number`, `String`, `Boolean`, a template and `+`
/// on a value that may be `null`, `undefined` or both. `Number(null)` is `0`
/// and `Number(undefined)` is `NaN`; a value admitting both used to convert to
/// `0` even when it was present.
#[test]
fn absent_primitive_conversions() -> TestResult {
    verified_program("absent_primitive_conversions", &[]).map(|_| ())
}

/// Behaviour, against Node: an object an `any` brings in may hold a value in a
/// property typed only `undefined` or `null`. The conversion does not throw, and
/// the value is there for `Object.keys` and `JSON.stringify`.
///
/// Type preservation, on the same source: the property keeps its unit type, and
/// the value stays beside the object.
#[test]
fn absent_property_keeps_a_value() -> TestResult {
    let program = verified_program("absent_property_keeps_a_value", &[])?;
    ensure(
        program
            .contains("smelt_stray_keep(&smelt_cell, &smelt_object, &[(\"error\", false, true)])")
            && program.contains(
                "smelt_stray_keep(&smelt_cell, &smelt_object, &[(\"rest\", true, false)])",
            ),
        format!("the value is not kept beside the object:\n{program}"),
    )
}

/// Behaviour, against Node: `a ?? b` where `b` may be absent too. The result is
/// `null` or `undefined` as `b` is, a chain goes on to its next fallback, and a
/// fallback is evaluated only when it is needed. A `T | null | undefined`
/// fallback used to lose its `null`, and `a ?? b ?? c` threw, even with `a`
/// present.
#[test]
fn absent_fallbacks() -> TestResult {
    verified_program("absent_fallbacks", &[]).map(|_| ())
}

/// Behaviour, against Node: `===` and `==` on numbers and strings that may be
/// absent. `NaN` equals nothing, `===` tells `null` from `undefined` and `==`
/// does not, and `??` on a property that is only absent answers the fallback.
///
/// Type preservation, on the same source: the values are compared as `Option`s,
/// never erased.
#[test]
fn optional_scalar_equality() -> TestResult {
    let program = verified_program("optional_scalar_equality", &[])?;
    ensure(
        program.contains("bool = a == b;")
            && program.contains("bool = a.clone().flatten() == b.clone().flatten();")
            && [
                "same", "differ", "loose", "mixed", "self_", "apart", "either", "against",
            ]
            .iter()
            .map(|name| generated_fn(&program, name))
            .all(|body| body.is_ok_and(|text| !text.contains("smelt_js_loose_eq("))),
        format!("optional values are not compared as they are:\n{program}"),
    )
}

/// Behaviour, against Node: two references that may be absent are `===` when
/// they are one object, in both orders, under `!==`, in a `switch` and as the
/// key of a `Map` or the member of a `Set`.
///
/// Type preservation, on the same source: the identities are read off the typed
/// handles, never off an erased copy.
#[test]
fn optional_reference_equality() -> TestResult {
    let program = verified_program("optional_reference_equality", &[])?;
    let maps = generated_fn(&program, "maps")?;
    ensure(
        maps.contains("smelt_left_value.id == smelt_right_value.id")
            && !maps.contains("into_smelt_unknown"),
        format!("two optional maps are not compared by identity:\n{maps}"),
    )
}

/// Behaviour, against Node: `===` on unions that may be absent, and `includes`
/// on a list of them.
///
/// Type preservation, on the same source: a union compares arm by arm.
#[test]
fn optional_union_equality() -> TestResult {
    let program = verified_program("optional_union_equality", &[])?;
    let scalars = generated_fn(&program, "scal")?;
    ensure(
        scalars.contains("::M1(smelt_right_value))) => smelt_left_value == smelt_right_value")
            && !scalars.contains("into_smelt_unknown"),
        format!("two optional unions are not compared arm by arm:\n{scalars}"),
    )
}

/// Behaviour, against Node: `===` on `unknown` values that may be absent: an
/// absence equals an `unknown` that holds the same absence and no other.
///
/// Type preservation, on the same source: the values are compared where they
/// are, neither copied nor converted.
#[test]
fn optional_erased_equality() -> TestResult {
    let program = verified_program("optional_erased_equality", &[])?;
    for name in [
        "one_same",
        "other_differs",
        "two_same",
        "nulls_same",
        "apart_same",
        "maybe_same",
        "own_same",
    ] {
        let body = generated_fn(&program, name)?;
        let comparison = body.lines().find(|line| line.contains(".js_strict_eq("));
        ensure(
            comparison.is_some_and(|line| !line.contains(".clone()") && !line.contains("map_or(")),
            format!("`{name}` does not compare its values in place:\n{body}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: `includes` finds an absence and `NaN`, `indexOf` and
/// `lastIndexOf` find an absence and not `NaN`, and an object is found by its
/// identity.
#[test]
fn optional_list_search() -> TestResult {
    verified_program("optional_list_search", &[]).map(|_| ())
}

/// Behaviour, against Node: a `Map` key and a `Set` member that may be absent
/// are found by identity, a present one and an absence alike.
///
/// Type preservation, on the same source: the map keeps its typed key.
#[test]
fn optional_collection_keys() -> TestResult {
    let program = verified_program("optional_collection_keys", &[])?;
    ensure(
        program.contains("SmeltJsMap<Option<Box_>, JsString>"),
        format!("the key of the map is not typed:\n{program}"),
    )
}

/// Behaviour, against Node: a record made from an `any` lists the properties its
/// type does not declare, as an argument, a field, a returned value, an element and
/// a record with a function, and a write through either name reaches both.
///
/// Type preservation, on the same source: the record stores what it declares.
#[test]
fn a_record_from_any_keeps_its_undeclared_properties() -> TestResult {
    let program = verified_program("record_from_any_keeps_properties", &[])?;
    ensure(
        program.contains("struct PlainInner {\n    size: f64,\n}"),
        "`Plain` stores its one property",
    )
}

/// Behaviour, against Node: an erased object read at a type parameter is the one
/// object the call's record is, with a property typed only `undefined` or `null`
/// that holds a number, with a function nobody typed, and when it is a record of
/// another type already.
///
/// Type preservation, on the same source: each record stores what it declares.
#[test]
fn a_record_from_any_at_a_type_parameter() -> TestResult {
    let program = verified_program("record_from_any_at_a_type_parameter", &[])?;
    for fields in [
        "struct CutInner {\n    a: f64,\n    gone: Option<()>,\n}",
        "struct EmptyInner {\n    a: f64,\n    gone: JsNull,\n}",
        "struct PlainInner {\n    size: f64,\n}",
    ] {
        ensure(
            program.contains(fields),
            format!("the program lacks\n{fields}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: `==` between an object that may be `null` and one
/// that may be `undefined` holds when both are absent, `===` does not; two
/// present ones are equal when they are one object. Classes, lists, functions,
/// unions, maps and type parameters.
///
/// Type preservation, on the same source: no side is erased to be compared.
#[test]
fn loose_absent_objects() -> TestResult {
    let program = verified_program("loose_absent_objects", &[])?;
    for name in ["classes", "lists", "functions", "maps"] {
        let text = generated_fn(&program, name)?;
        ensure(
            !text.contains("into_smelt_unknown") && !text.contains("smelt_js_loose_eq"),
            format!("`{name}` compares erased copies:\n{text}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: the record a function was made into is loosely equal
/// to that function, to nothing else with its members, and to `undefined` when
/// it is `null`. Type preservation: neither side is erased to be compared.
#[test]
fn function_records_loosely_absent() -> TestResult {
    let program = verified_program("function_records_loosely_absent", &[])?;
    let text = generated_fn(&program, "records")?;
    ensure(
        !text.contains("into_smelt_unknown") && !text.contains("smelt_js_loose_eq"),
        format!("`records` erases a side to compare it:\n{text}"),
    )
}

/// Behaviour, against Node: `== null` and `== undefined` hold for both absences where
/// the type is a union with `object`, as `===`, `??`, `?.`, `!`, `typeof` and `switch`
/// tell them apart.
///
/// The literal used to be converted to the type of the value beside it, and `null` was
/// then compared with an `undefined` as two values: the guard was skipped.
#[test]
fn absences_of_a_union_with_object() -> TestResult {
    verified_program("absences_of_a_union_with_object", &[]).map(drop)
}

/// Behaviour, against Node: the same of a type parameter, a list, a map, a function, a
/// field, an element, a result and an omitted argument.
#[test]
fn absences_of_wider_unions() -> TestResult {
    verified_program("absences_of_wider_unions", &[]).map(drop)
}

/// Behaviour, against Node: two values of which each may be `undefined`, `null`,
/// either or neither compare as JavaScript compares them under `===`, `==` and
/// `Object.is`, for numbers, text and objects.
#[test]
fn absences_compared() -> TestResult {
    verified_program("absences_compared", &[]).map(drop)
}
