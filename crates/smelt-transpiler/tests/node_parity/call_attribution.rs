//! Calls explained by `smelt typedness-report --call-attribution`.

use crate::common::{TestResult, ensure, ensure_eq, smelt_in, workspace_root};
use crate::verified_program;
use serde_json::Value;

/// Fails the test when `actual` is not `expected`, showing both.
fn same<T: PartialEq + std::fmt::Debug>(actual: &T, expected: &T) -> TestResult {
    ensure_eq(
        actual,
        expected,
        format!("{actual:#?}\nis not\n{expected:#?}"),
    )
}

/// The functions `calls` enter, each checked to be declared in `program` with
/// the parameters and the result the attribution reports.
fn declared_signatures(calls: &[Value], program: &str) -> TestResult<Vec<String>> {
    let mut declared = Vec::new();
    for call in calls {
        let target = &call["target"];
        if target["kind"] != "function" {
            continue;
        }
        let text = |value: &Value| value.as_str().unwrap_or("?").to_owned();
        let name = text(&target["name"]);
        let parameters = target["parameters"]
            .as_array()
            .ok_or("no parameters")?
            .iter()
            .map(|slot| format!("{}: {}", text(&slot["name"]), text(&slot["rust"])))
            .collect::<Vec<_>>()
            .join(", ");
        let result = text(target.pointer("/result/rust").unwrap_or(&Value::Null));
        let signature = program
            .lines()
            // The program's own function, not a method of that name in the
            // runtime: only a top-level item starts its line.
            .filter(|line| !line.starts_with(char::is_whitespace))
            .find(|line| {
                line.contains(&format!("fn {name}(")) || line.contains(&format!("fn {name}<"))
            })
            .ok_or_else(|| format!("`{name}` is not in the generated crate"))?;
        // A throwing function returns its result in a `Result`.
        ensure(
            signature.contains(&format!("({parameters}) -> "))
                && (signature.ends_with(&format!("-> {result} {{"))
                    || signature.contains(&format!("-> Result<{result}, "))),
            format!("`{name}({parameters}) -> {result}` is not `{signature}`"),
        )?;
        declared.push(name);
    }
    Ok(declared)
}

/// The calls `owner` makes, as `<kind> <metric class> -> <target> <definition>`.
fn made_by(calls: &[Value], owner: &str) -> Vec<String> {
    calls
        .iter()
        .filter(|call| call["owner"] == owner)
        .map(|call| {
            let target = &call["target"];
            format!(
                "{} {} -> {} {}",
                call["kind"].as_str().unwrap_or("?"),
                call["counted"].as_str().unwrap_or("?"),
                target["target"].as_str().unwrap_or("?"),
                target["definition"].as_str().unwrap_or("-"),
            )
        })
        .collect()
}

/// A call's destination and the implementation it enters are typed apart: a
/// typed static call, a closure over its function's type parameter, an erased
/// implementation whose answer lands in a `number`, and a throwing function
/// value called under a handler.
///
/// Behaviour, against Node: the program prints what Node prints. Type
/// preservation: every function signature the attribution reports is the one
/// the generated crate declares, so what it calls typed or erased is what the
/// program runs.
#[test]
fn call_attribution() -> TestResult {
    let program = verified_program("call_attribution", &[])?;
    let fixtures = workspace_root()?.join("crates/smelt-transpiler/tests/fixtures/node-parity");
    let report: Value = serde_json::from_str(&smelt_in(
        &fixtures,
        &[
            "typedness-report",
            "call_attribution.ts",
            "--call-attribution",
            "--format",
            "json",
        ],
    )?)?;
    let calls = report
        .get("calls")
        .and_then(Value::as_array)
        .ok_or("no calls")?;
    let declared = declared_signatures(calls, &program)?;
    for name in ["add", "largest", "repeated", "tag", "parse_port", "attempt"] {
        ensure(
            declared.iter().any(|entered| entered == name),
            format!("no call enters `{name}`: {report}"),
        )?;
    }

    same(
        &made_by(calls, "repeated"),
        &vec!["closure generic -> known generic".to_owned()],
    )?;
    same(
        &made_by(calls, "attempt"),
        &vec!["indirect concrete -> unknown -".to_owned()],
    )?;
    ensure(
        calls
            .iter()
            .any(|call| call["owner"] == "attempt" && call["handled"] == true),
        format!("the call under `try` is handled: {report}"),
    )?;
    for (class, name) in [
        ("static erased -> known erased", "largest"),
        ("static concrete -> known erased", "tag"),
        ("static concrete -> known concrete", "add"),
    ] {
        ensure(
            made_by(calls, "main").contains(&class.to_owned()),
            format!("a call of `{name}` is `{class}`: {report}"),
        )?;
    }
    Ok(())
}
