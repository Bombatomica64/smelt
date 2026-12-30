//! Which lists a program takes out of erased values (`crate::list_links`).

use std::collections::HashSet;

use super::*;
use crate::list_links::elements_crossing_from;

/// The types of a case and its casts as TypeScript source.
fn case_program(case: &serde_json::Value) -> String {
    let mut program = String::new();
    let names = |parts: &serde_json::Value| -> Vec<String> {
        let parts = parts.as_array().into_iter().flatten();
        parts
            .filter_map(|part| part.as_str().map(str::to_owned))
            .collect()
    };
    for (name, shape) in case["types"].as_object().into_iter().flatten() {
        if name == "unknown" {
            continue;
        }
        program.push_str(&if let Some(item) = shape["list"].as_str() {
            format!("type {name} = {item}[];\n")
        } else if shape["union"].is_array() {
            format!("type {name} = {};\n", names(&shape["union"]).join(" | "))
        } else {
            let fields: String = names(&shape["record"])
                .iter()
                .enumerate()
                .map(|(at, part)| {
                    // A record that holds itself ends somewhere.
                    let end = if part == name { " | undefined" } else { "" };
                    format!(" p{at}: {part}{end};")
                })
                .collect();
            format!("interface {name} {{{fields} }}\n")
        });
    }
    for (at, cast) in case["casts"].as_array().into_iter().flatten().enumerate() {
        let (source, target) = (
            cast[0].as_str().unwrap_or_default(),
            cast[1].as_str().unwrap_or_default(),
        );
        program.push_str(&format!(
            "export function cast{at}(value: {source}, read: {target}): void {{ console.log(value, read); }}\n"
        ));
    }
    program
}

/// Make the second parameter of each `cast` function of `mir` the first one, cast.
fn cast_the_first_parameters(mir: &mut smelt_mir::Mir) {
    for function in &mut mir.functions {
        let &[value, read] = function.params.as_slice() else {
            continue;
        };
        let target = usize::try_from(read.0)
            .ok()
            .and_then(|at| function.locals.get(at));
        let (Some(target), Some(block)) =
            (target.map(|local| local.ty), function.blocks.first_mut())
        else {
            continue;
        };
        let value = smelt_mir::Rvalue::UnknownCast {
            value: smelt_mir::Operand::Copy(smelt_mir::Place::Local(value)),
            target,
        };
        let cast = smelt_mir::Statement::Assign { dest: read, value };
        block.statements.insert(0, cast);
    }
}

/// What codegen answers for a case.
fn answer(case: &serde_json::Value) -> Option<&'static str> {
    let program = case_program(case);
    let mut ctx = HirCtx::new();
    let lowered = to_hir(&program, FileId(0), &mut ctx);
    assert!(lowered.is_ok(), "{lowered:?}\n{program}");
    let mut mir = smelt_mir::lower_hir(&ctx.krate).ok()?;
    cast_the_first_parameters(&mut mir);
    let is_erased = |ty| matches!(mir.types.get(ty), Some(smelt_hir::Type::Unknown));
    let elements = elements_crossing_from(&mir, &is_erased);
    let mut kinds = elements
        .iter()
        .filter_map(|element| mir.types.get(*element));
    Some(if kinds.any(|kind| *kind == smelt_hir::Type::Float) {
        "linked"
    } else {
        "copied"
    })
}

/// The cases that the model of this rule answers too (`proofs/src/Crossed.antt`), each
/// as a program.
#[test]
fn a_cast_takes_lists_as_the_proof_says() {
    let cases: serde_json::Value =
        serde_json::from_str(include_str!("../../../../proofs/cases/crossed.json"))
            .unwrap_or_default();
    let mut answers = HashSet::new();
    let mut wrong = Vec::new();
    for case in cases["cases"].as_array().into_iter().flatten() {
        let found = answer(case);
        if case["answer"].as_str() != found {
            wrong.push(format!(
                "{}: {found:?}\n{}",
                case["name"],
                case_program(case)
            ));
        }
        answers.extend(found);
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert_eq!(answers, HashSet::from(["linked", "copied"]));
}
