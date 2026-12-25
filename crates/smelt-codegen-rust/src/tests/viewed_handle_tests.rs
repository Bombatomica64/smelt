//! Which handles of a widened class are read as the object itself
//! (`crate::viewed_handles`).

use std::collections::HashSet;

use smelt_mir::{LocalId, LocalKind};

use super::*;
use crate::viewed_handles::{built_handles, viewed_handles};

/// The function that makes the assignments `gets` of a case to variables of the types
/// `places` gives. A closure's assignment is made in a closure of a closure.
fn case_program(places: &serde_json::Value, gets: &serde_json::Value) -> String {
    let class = |place: &str| format!("Cell<{}>", places[place].as_str().unwrap_or_default());
    let mut declared = HashSet::new();
    let mut body = String::new();
    for get in gets.as_array().into_iter().flatten() {
        let place = get[0].as_str().unwrap_or_default();
        let ty = class(place);
        let value = match get[1].as_str().unwrap_or_default() {
            "new" => format!(
                "new {ty}(made as {})",
                places[place].as_str().unwrap_or_default()
            ),
            "erased" => format!("(erased as {ty})"),
            source if class(source) == ty => source.to_owned(),
            source => format!("({source} as {ty})"),
        };
        body.push_str(&if get[2] == "closure" {
            format!(
                "  const f = () => {{ const g = () => {{ {place} = {value}; }}; g(); }}; f();\n"
            )
        } else if declared.insert(place) {
            format!("  let {place}: {ty} = {value};\n")
        } else {
            format!("  {place} = {value};\n")
        });
    }
    for place in declared {
        body.push_str(&format!("  console.log({place}.value);\n"));
    }
    format!(
        "class Cell<T> {{ constructor(public value: T) {{}} }}\n\
         export function widest(cell: Cell<unknown>): unknown {{ return cell.value; }}\n\
         export function run(erased: unknown, made: any): void {{\n{body}}}\n"
    )
}

/// How the variable `place` of `program` is read.
fn read_of(program: &str, place: &str) -> Option<&'static str> {
    let mut ctx = HirCtx::new();
    assert!(to_hir(program, FileId(0), &mut ctx).is_ok(), "{program}");
    let lowered = smelt_mir::lower_hir(&ctx.krate);
    assert!(lowered.is_ok(), "{program}");
    let mir = lowered.ok()?;
    let widened = mir.classes.iter().map(|class| class.name).collect();
    let viewed = viewed_handles(&mir, &widened);
    let built = built_handles(&mir, &viewed);
    mir.functions.iter().find_map(|function| {
        let named = |kind: &LocalKind| matches!(kind, LocalKind::UserBinding(name) if mir.symbols.get(*name) == Some(place));
        let at = function.locals.iter().position(|local| named(&local.kind))?;
        let id = LocalId(u32::try_from(at).ok()?);
        let asks = viewed.contains(&function.locals.get(at)?.ty) && !built.contains(&(function.id, id));
        Some(if asks { "accessor" } else { "record" })
    })
}

/// The cases that the model of this rule answers too (`proofs/src/Handles.antt`), each
/// as a program.
#[test]
fn a_handle_is_read_as_its_proof_says() {
    let cases: serde_json::Value =
        serde_json::from_str(include_str!("../../../../proofs/cases/handles.json"))
            .unwrap_or_default();
    let mut answers = HashSet::new();
    let mut wrong = Vec::new();
    for case in cases
        .get("cases")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
    {
        let program = case_program(&case["places"], &case["gets"]);
        let answer = read_of(&program, case["ask"].as_str().unwrap_or_default());
        if case["answer"].as_str() != answer {
            wrong.push(format!("{}: {answer:?}\n{program}", case["name"]));
        }
        answers.extend(answer);
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert_eq!(answers, HashSet::from(["record", "accessor"]));
}
