//! The type arguments the checker resolves, carried to the call that uses them.

use crate::common::{TestResult, ensure, ensure_eq, smelt_in, workspace_root};
use crate::verified_program;
use serde_json::Value;

/// The calls the report attributes.
fn calls(report: &Value) -> TestResult<&Vec<Value>> {
    Ok(report
        .get("calls")
        .and_then(Value::as_array)
        .ok_or("no calls")?)
}

/// One line per stated type argument: `<owner> -> <callee> <parameter> =
/// <type, or why it is not known>`.
fn stated(report: &Value) -> TestResult<Vec<String>> {
    let text = |value: &Value| value.as_str().unwrap_or("?").to_owned();
    let mut lines = Vec::new();
    for call in calls(report)? {
        let target = &call["target"];
        for argument in target["type_arguments"].as_array().into_iter().flatten() {
            let stated = &argument["stated"];
            if stated.is_null() {
                continue;
            }
            let value = match stated.pointer("/type/rust") {
                // The number says when it was interned, not what it is.
                Some(rust) if text(rust).starts_with("SmeltUnion") => "<union>".to_owned(),
                Some(rust) => text(rust),
                None => format!("({})", text(&stated["unresolved"])),
            };
            lines.push(format!(
                "{} -> {} {} = {value}",
                text(&call["owner"]),
                text(&target["name"]),
                text(&argument["parameter"]),
            ));
        }
    }
    lines.sort();
    Ok(lines)
}

/// The union the one generic call in `owner` states for its type parameter.
fn stated_union(report: &Value, owner: &str) -> TestResult<String> {
    let call = calls(report)?
        .iter()
        .find(|call| {
            call.get("owner").and_then(Value::as_str) == Some(owner)
                && call.pointer("/target/name").and_then(Value::as_str) == Some("measure")
        })
        .ok_or_else(|| format!("no call of `measure` in `{owner}`"))?;
    let rust = call
        .pointer("/target/type_arguments/0/stated/type/rust")
        .and_then(Value::as_str)
        .filter(|rust| rust.starts_with("SmeltUnion"))
        .ok_or_else(|| format!("`{owner}` states no union"))?;
    Ok(rust.to_owned())
}

/// Every generic call, construction and generic function used as a value
/// states what each type parameter is: the checker's answer, or why there is
/// none.
///
/// Behaviour, against Node: the program prints what Node prints. Type
/// preservation: the argument is the checker's, so `either<number | string>(1,
/// mixed)` states the union although the call enters `either` erased today, and
/// an `any` is said to be one instead of passing for `unknown`, also beside a
/// real `unknown` (`both`). A type only a
/// type argument names gets no definition, also once a pass has rewritten it
/// (`shape`, whose abstract member becomes its subclasses).
#[test]
fn stated_type_arguments() -> TestResult {
    let program = verified_program("stated_type_arguments", &[])?;
    let fixtures = workspace_root()?.join("crates/smelt-transpiler/tests/fixtures/node-parity");
    let report: Value = serde_json::from_str(&smelt_in(
        &fixtures,
        &[
            "typedness-report",
            "stated_type_arguments.ts",
            "--call-attribution",
            "--format",
            "json",
        ],
    )?)?;
    for owner in ["record", "shape"] {
        let union = stated_union(&report, owner)?;
        ensure(
            !program.contains(&format!("enum {union} ")),
            format!("the crate defines {union}, which only a type argument of `{owner}` names"),
        )?;
    }
    let actual = stated(&report)?;
    let expected: Vec<String> = [
        "both#2 in main -> both A = SmeltUnknown",
        "both#2 in main -> both B = (any-type)",
        "loose -> same T = (any-type)",
        "main -> Box.paired U = bool",
        "main -> either T = <union>",
        "main -> either T = <union>",
        "main -> loose Any0 = (synthesized-parameter)",
        "main -> new Box T = JsString",
        "main -> new Box T = f64",
        "main -> same T = JsString",
        "main -> same T = f64",
        "main -> sized T = (not-instantiated)",
        "main -> sized T = (other-signature)",
        "main -> tagged T = f64",
        "main -> tagged T = f64",
        "main -> tagged Tag = JsString",
        "main -> tagged Tag = bool",
        "main -> twice T = JsString",
        "main -> twice T = f64",
        "record -> measure T = <union>",
        "same#0 in main -> same T = f64",
        "same#1 in main -> same T = JsString",
        "shape -> measure T = <union>",
    ]
    .map(str::to_owned)
    .to_vec();
    ensure_eq(&actual, &expected, format!("{actual:#?}"))
}
