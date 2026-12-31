//! Which handles of a widened class are read as the object itself
//! (`crate::viewed_handles`).

use std::collections::HashSet;

use smelt_mir::{LocalId, LocalKind};

use super::*;
use crate::viewed_handles::{built_handles, viewed_handles};

/// The function that makes the assignments `gets` of a case to variables of the types
/// `places` gives, and writes the property of those in `writes`. A closure's assignment
/// is made in a closure of a closure.
fn case_program(case: &serde_json::Value) -> String {
    let [places, gets, writes] = ["places", "gets", "writes"].map(|part| &case[part]);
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
    for place in writes.as_array().into_iter().flatten() {
        let place = place.as_str().unwrap_or_default();
        body.push_str(&format!(
            "  {place}.value = made as {};\n",
            places[place].as_str().unwrap_or_default()
        ));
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

/// The program `source`, lowered.
fn lowered(source: &str) -> Option<smelt_mir::Mir> {
    let mut ctx = HirCtx::new();
    assert!(to_hir(source, FileId(0), &mut ctx).is_ok(), "{source}");
    let mir = smelt_mir::lower_hir(&ctx.krate);
    assert!(mir.is_ok(), "{source}");
    mir.ok()
}

/// Where `mir` keeps a value of another kind that is written to `Cell.value`.
fn written_of(mir: &smelt_mir::Mir) -> Option<&'static str> {
    let cell = mir.classes.first()?;
    let strays = crate::stray_storage::PlannedViews::of(mir).strays;
    Some(if strays.stores(cell.name, cell.fields.first()?.name) {
        "beside"
    } else {
        "field"
    })
}

/// How the variable `place` of `mir` is read.
fn read_of(mir: &smelt_mir::Mir, place: &str) -> Option<&'static str> {
    let widened = mir.classes.iter().map(|class| class.name).collect();
    let viewed = viewed_handles(mir, &widened);
    let built = built_handles(mir, &viewed);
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
fn a_handle_is_read_and_written_as_its_proof_says() {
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
        let program = case_program(case);
        let answer = lowered(&program).and_then(|mir| {
            case["ask"]
                .as_str()
                .map_or_else(|| written_of(&mir), |place| read_of(&mir, place))
        });
        if case["answer"].as_str() != answer {
            wrong.push(format!("{}: {answer:?}\n{program}", case["name"]));
        }
        answers.extend(answer);
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert_eq!(
        answers,
        HashSet::from(["record", "accessor", "field", "beside"])
    );
}
