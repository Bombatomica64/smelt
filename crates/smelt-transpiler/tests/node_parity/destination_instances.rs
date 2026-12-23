//! Generic calls instantiated at the type their destination asks for.

use crate::common::{TestResult, ensure, ensure_eq, smelt_in, workspace_root};
use crate::verified_program;
use serde_json::Value;

/// The type parameter `parameter` of `callee`, at the first call `owner` makes
/// of it, in an attribution report.
fn type_argument(report: &Value, owner: &str, callee: &str, parameter: &str) -> TestResult<Value> {
    let text =
        |value: &Value, at: &str| value.pointer(at).and_then(Value::as_str).map(str::to_owned);
    report
        .pointer("/calls")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|call| {
            text(call, "/owner").as_deref() == Some(owner)
                && text(call, "/target/name").as_deref() == Some(callee)
        })
        .filter_map(|call| call.pointer("/target/type_arguments")?.as_array())
        .flatten()
        .find(|argument| text(argument, "/parameter").as_deref() == Some(parameter))
        .cloned()
        .ok_or_else(|| format!("no `{parameter}` of `{callee}` in `{owner}`: {report:#}").into())
}

/// The Rust type a call enters `argument` at.
fn entered_at(argument: &Value) -> Option<&str> {
    argument.get("rust").and_then(Value::as_str)
}

/// The call attribution of `fixture`.
fn attribution(fixture: &str) -> TestResult<Value> {
    let fixtures = workspace_root()?.join("crates/smelt-transpiler/tests/fixtures/node-parity");
    Ok(serde_json::from_str(&smelt_in(
        &fixtures,
        &[
            "typedness-report",
            fixture,
            "--call-attribution",
            "--format",
            "json",
        ],
    )?)?)
}

/// Every widened call of the `destination_instances` fixture states its own
/// type and enters its callee at the destination's union.
fn enters_at_the_destination(report: &Value) -> TestResult {
    for (owner, callee, parameter) in [
        ("main", "boxed", "T"),
        ("returned", "boxed", "T"),
        ("declared", "boxed", "T"),
        ("chosen", "boxed", "T"),
        ("fields", "boxed", "T"),
        ("new Shelf", "boxed", "T"),
        ("Shelf.put", "boxed", "T"),
        ("pairs", "pair", "T"),
        ("two", "both", "A"),
        ("lists", "list", "T"),
        ("records", "record", "T"),
        ("direct", "new Box", "T"),
        ("perhaps", "maybe", "T"),
        ("fallback", "later", "T"),
        ("methods", "Box.of", "U"),
        ("methods", "Box.with", "U"),
        ("bounded", "named", "T"),
        ("promised", "boxed", "T"),
    ] {
        let argument = type_argument(report, owner, callee, parameter)?;
        let stated = argument
            .pointer("/stated/type/rust")
            .and_then(Value::as_str);
        ensure(
            matches!(stated, Some("f64" | "JsString")),
            format!("`{callee}` in `{owner}` states its own type: {argument:#}"),
        )?;
        let wider = argument
            .pointer("/destination/taken/rust")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("`{callee}` in `{owner}` is not widened: {argument:#}"))?;
        ensure(
            wider.starts_with("SmeltUnion") && entered_at(&argument) == Some(wider),
            format!("`{callee}` in `{owner}` enters at the union: {argument:#}"),
        )?;
    }
    Ok(())
}

/// A call whose arguments all enter by wrapping builds its object at the
/// destination's type.
///
/// Rule: `boxed(3)` into a `Box<number | string>` is instantiated at `number |
/// string`, every use of `T` together, wherever it goes: a declared local, an
/// argument, a `return`, a field, an optional, another such call, one arm of a
/// conditional. The type the call states stays `number`.
///
/// Behaviour, against Node: the other arm is written afterwards through a
/// second name of the object, and every name sees it. Before, none of these
/// calls compiled (`E0308`). Type preservation: the result has the
/// destination's type, with nothing erased and nothing converted, and a call
/// with no wider destination keeps `Box<f64>`.
#[test]
fn destination_instances() -> TestResult {
    let program = verified_program("destination_instances", &[])?;
    let own = program
        .split("fn own() -> f64 {")
        .nth(1)
        .and_then(|rest| rest.split("\n}").next())
        .ok_or("no `own`")?;
    ensure(
        own.contains("Box_<f64>") && own.contains("boxed(3.0)"),
        format!("`const b = boxed(3)` is a `Box<f64>`:\n{own}"),
    )?;
    ensure(
        program.contains("::M0(3.0), SmeltUnion"),
        "`pair(3, 4)` passes two unions",
    )?;
    ensure_eq(
        &program
            .matches(": Box_<Option<f64>> = boxed(Some(3.0));")
            .count(),
        &2,
        "`undefined` and `null` beside a number are one `Option`",
    )?;

    let report = attribution("destination_instances.ts")?;
    enters_at_the_destination(&report)?;
    let unasked = type_argument(&report, "own", "boxed", "T")?;
    ensure(
        entered_at(&unasked) == Some("f64") && unasked.get("destination").is_none(),
        format!("nothing wider is asked of `own`: {unasked:#}"),
    )
}

/// An argument that may be `null` enters the wider type like any other value.
///
/// Rule: `noted(value)` with a `number | null` into a `Box<number | string |
/// null>` is instantiated at the wider type, and the callee is told that the
/// absent value of its `T` is `null`. One that only moves its `T` is told
/// nothing.
///
/// Behaviour, against Node: the callee reads `null` where `null` was given and
/// `undefined` where `undefined` was, and a string written afterwards through a
/// second name of the box is seen by both. Before, none of these calls compiled
/// (`E0308`). Type preservation: the result has the destination's type, with
/// nothing erased.
#[test]
fn destination_instances_null() -> TestResult {
    let program = verified_program("destination_instances_null", &[])?;
    let null = "SmeltNullAbsence<SmeltOwnAbsence>";
    for (callee, policy, calls) in [
        ("noted", null.to_owned(), 1),
        ("passed", null.to_owned(), 1),
        ("filled", null.to_owned(), 1),
        ("noted", "SmeltOwnAbsence".to_owned(), 1),
        ("passed", format!("SmeltUndefinedAbsence<{null}>"), 2),
    ] {
        ensure_eq(
            &program
                .matches(&format!(" = {callee}::<_, {policy}>("))
                .count(),
            &calls,
            format!("widened calls of `{callee}` told `{policy}`:\n{program}"),
        )?;
    }
    let report = attribution("destination_instances_null.ts")?;
    for (owner, callee) in [
        ("maybe_null", "boxed"),
        ("noted_null", "noted"),
        ("passed_null", "passed"),
        ("filled_null", "filled"),
        ("noted_undefined", "noted"),
        ("null_into_both", "passed"),
        ("undefined_into_both", "passed"),
    ] {
        let argument = type_argument(&report, owner, callee, "T")?;
        let wider = argument
            .pointer("/destination/taken/rust")
            .and_then(Value::as_str);
        ensure(
            wider.is_some_and(|rust| rust.contains("SmeltUnion")) && entered_at(&argument) == wider,
            format!("`{callee}` in `{owner}` enters at the union: {argument:#}"),
        )?;
    }
    Ok(())
}

/// An object that is exactly one arm of the wider union enters it as itself.
///
/// Rule: `boxed(xs)` with a `number[]` into a `Box<number[] | string>` is
/// instantiated at the union, and the arm holds the caller's handle. An object
/// that would have to be converted keeps the call as it was.
///
/// Behaviour, against Node, for a list, a record, a dictionary, a class
/// instance and a `Map`: a write through the original shows in the box and the
/// other way round, and the two are `===`. Before, none of these calls compiled
/// (`E0308`). Type preservation: the box is the destination's, with nothing
/// erased.
#[test]
fn destination_instances_object_arm() -> TestResult {
    verified_program("destination_instances_object_arm", &[])?;
    let report = attribution("destination_instances_object_arm.ts")?;
    for (owner, callee) in [
        ("lists", "boxed"),
        ("points", "boxed"),
        ("dictionaries", "boxed"),
        ("instances", "noted"),
        ("maps", "noted"),
        ("absent", "noted"),
        ("fallback", "maybe"),
        ("both", "boxed"),
    ] {
        let argument = type_argument(&report, owner, callee, "T")?;
        let wider = argument
            .pointer("/destination/taken/rust")
            .and_then(Value::as_str);
        ensure(
            wider.is_some_and(|rust| rust.contains("SmeltUnion")) && entered_at(&argument) == wider,
            format!("`{callee}` in `{owner}` enters at the union: {argument:#}"),
        )?;
    }
    Ok(())
}

/// A call whose argument would not enter by wrapping keeps its own instance,
/// and the report says why.
#[test]
fn destination_instances_kept() -> TestResult {
    let report = attribution("destination_instances_kept.ts")?;
    let container = "a parameter holds it inside another type";
    let bound = "the wider type does not satisfy its bound";
    for (owner, callee, reason) in [
        (
            "object",
            "boxed",
            "an argument is an object of another type than the wider one holds",
        ),
        ("list", "first", container),
        ("callback", "made", container),
        ("instance", "again", container),
        ("rest", "many", container),
        ("consumer", "seen", container),
        ("bound_union", "limited", bound),
        ("bound_sized", "sized", bound),
    ] {
        let argument = type_argument(&report, owner, callee, "T")?;
        ensure_eq(
            &argument
                .pointer("/destination/kept/reason")
                .and_then(Value::as_str),
            &Some(reason),
            format!("`{callee}` in `{owner}`: {argument:#}"),
        )?;
    }
    for (owner, own) in [
        ("same", "f64"),
        ("read", "f64"),
        ("twice", "f64"),
        ("asserted", "SmeltUnknown"),
    ] {
        let argument = type_argument(&report, owner, "boxed", "T")?;
        ensure(
            entered_at(&argument) == Some(own) && argument.get("destination").is_none(),
            format!("`{owner}` asks for nothing wider: {argument:#}"),
        )?;
    }
    Ok(())
}
