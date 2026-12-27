//! The shared cases of `proofs/cases/calls.json`, which `AnTT` runs on its model
//! of [`Effect`](super::Effect) (`docs/antt-proofs.md`): what a call may do to
//! the lists its caller holds.
//!
//! Each case becomes a TypeScript program with the same calls and writes, so the
//! facts asked for here are the ones real MIR gives.

use std::fmt::Write as _;

use serde_json::Value;

use super::Analysis;
use crate::BodyKey;
use crate::test_programs::lowered;

/// The cases, as `AnTT` reads them.
const CASES: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../proofs/cases/calls.json"
));

/// A number of a case.
fn index(value: &Value) -> Result<usize, String> {
    value
        .as_u64()
        .and_then(|number| usize::try_from(number).ok())
        .ok_or_else(|| format!("{value} is not a position"))
}

/// The items of an array of a case.
fn items(value: &Value) -> Result<&[Value], String> {
    value
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| format!("{value} is not an array"))
}

/// The statement of one step, in a function over the lists `l0`, `l1`, ...
fn statement(step: &Value) -> Result<String, String> {
    if step.as_str() == Some("closure") {
        return Ok("const run = (): void => {}; run();".into());
    }
    if let Some(list) = step.get("write") {
        return Ok(format!("l{}.push(1);", index(list)?));
    }
    let [callee, passed] = items(&step["call"])? else {
        return Err(format!("{step} is not a call"));
    };
    let lists = items(passed)?
        .iter()
        .map(|list| Ok(format!("l{}, ", index(list)?)))
        .collect::<Result<String, String>>()?;
    Ok(format!(
        "if (turns > 0) {{ f{}({lists}turns - 1); }}",
        index(callee)?
    ))
}

/// The program of a case whose functions take two lists.
fn program(functions: &Value) -> Result<String, String> {
    let mut source = String::new();
    for (position, statements) in items(functions)?.iter().enumerate() {
        let body = items(statements)?
            .iter()
            .map(statement)
            .collect::<Result<Vec<_>, _>>()?
            .join(" ");
        writeln!(
            source,
            "export function f{position}(l0: number[], l1: number[], turns: number): void {{ {body} }}"
        )
        .map_err(|error| error.to_string())?;
    }
    Ok(source)
}

/// What the analysis answers to a case.
fn answer(case: &Value) -> Result<&'static str, String> {
    let mir = lowered(&program(&case["functions"])?)?;
    let first = mir
        .functions
        .iter()
        .find(|function| mir.symbols.get(function.name) == Some("f0"))
        .ok_or("no function f0")?;
    let mut analysis = Analysis::new(&mir);
    analysis.solve_effects();
    let effect = analysis
        .effects
        .get(&BodyKey::Function(first.id))
        .ok_or("no effect for f0")?;
    let happens = if case["ask"].as_str() == Some("closure") {
        effect.calls_closure
    } else {
        effect.mut_params.contains(&index(&case["ask"])?)
    };
    Ok(if happens || !effect.top.is_empty() {
        "writes"
    } else {
        "keeps"
    })
}

#[test]
fn the_shared_call_cases_hold() -> Result<(), String> {
    let cases: Value = serde_json::from_str(CASES).map_err(|error| error.to_string())?;
    let mut wrong = Vec::new();
    for case in items(cases.get("cases").ok_or("no cases")?)? {
        let found = answer(case)?;
        if Some(found) != case["answer"].as_str() {
            wrong.push(format!("{}: {found}", case["name"]));
        }
    }
    if wrong.is_empty() {
        Ok(())
    } else {
        Err(wrong.join("\n"))
    }
}
