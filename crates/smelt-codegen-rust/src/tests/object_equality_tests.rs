//! How Python's `==` compares an instance of a class with a value of another type
//! (`emitter::object_equality`).

use std::collections::HashSet;

use super::*;
use crate::emitter::object_equality::{ObjectEquality, may_differ_from_itself, object_equality};

/// The classes of a case as Python source: each with the `__eq__` that the case says.
fn case_program(case: &serde_json::Value) -> String {
    let mut program = "from dataclasses import dataclass\nfrom enum import IntEnum\nfrom typing import NamedTuple, TypedDict\n".to_owned();
    for (name, bases) in case["classes"].as_object().into_iter().flatten() {
        let named = bases.as_array().into_iter().flatten();
        let written: Vec<&str> = named
            .filter_map(serde_json::Value::as_str)
            .map(|base| match base {
                "tuple" => "NamedTuple",
                "int" => "IntEnum",
                class => class,
            })
            .collect();
        let member = match written.as_slice() {
            ["NamedTuple"] => "n: int\n\n    ",
            ["IntEnum"] => "N = 1\n\n    ",
            _ => "",
        };
        let says = case
            .pointer(&format!("/says/{name}"))
            .and_then(serde_json::Value::as_str);
        let (decorator, above, body) = match says.unwrap_or_default() {
            "fields" => ("@dataclass\n", written, "n: int".to_owned()),
            "dict" => ("", vec!["TypedDict"], "n: int".to_owned()),
            "tuple" => ("", vec!["NamedTuple"], "n: int".to_owned()),
            "int" => ("", vec!["IntEnum"], "N = 1".to_owned()),
            "written" => (
                "",
                written,
                "def __eq__(self, other: object) -> bool:\n        return True".to_owned(),
            ),
            "relatives" => (
                "",
                written,
                format!(
                    "{member}def __eq__(self, other: object) -> bool:\n        return isinstance(other, {name})"
                ),
            ),
            _ => ("", written, "pass".to_owned()),
        };
        program.push_str(&format!(
            "\n\n{decorator}class {name}({}):\n    {body}\n",
            above.join(", ")
        ));
    }
    // A program that asks what these cases ask.
    program.push_str("\n\ndef asked(one: int, other: float) -> bool:\n    return one == other\n");
    program
}

/// What codegen answers for a case.
fn answer(case: &serde_json::Value) -> Option<&'static str> {
    let program = case_program(case);
    let mut ctx = smelt_frontend_py::HirCtx::new();
    let lowered = smelt_frontend_py::to_hir(&program, FileId(0), &mut ctx);
    assert!(lowered.is_ok(), "{lowered:?}\n{program}");
    let mut mir = smelt_mir::lower_hir(&ctx.krate).ok()?;
    // The program need not name a class of the library.
    let library = [
        ("range", smelt_stdlib::PY_RANGE_OBJECT_CLASS_NAME),
        ("tuple[int, ...]", smelt_stdlib::PY_TUPLE_CLASS_NAME),
        ("Counter", smelt_stdlib::PY_COUNTER_CLASS_NAME),
    ]
    .map(|(name, class)| (name, mir.symbols.intern(class)));
    let number = smelt_hir::TypeId(0);
    let type_of = |place: &serde_json::Value| {
        let name = place.as_str()?;
        match name {
            "int" => return Some(smelt_hir::Type::PyInt),
            "dict" => return Some(smelt_hir::Type::Dict(number, number)),
            "tuple" => return Some(smelt_hir::Type::Tuple(vec![number])),
            _ => {}
        }
        if let Some((_, class)) = library.iter().find(|(known, _)| *known == name) {
            return Some(smelt_hir::Type::Class {
                name: *class,
                args: vec![number],
            });
        }
        let mut classes = mir.classes.iter();
        let class = classes.find(|class| mir.symbols.get(class.name) == Some(name))?;
        Some(smelt_hir::Type::Class {
            name: class.name,
            args: Vec::new(),
        })
    };
    let by_value = |class| {
        let name = mir.symbols.get(class);
        let listed = case["by_value"].as_array().into_iter().flatten();
        listed.into_iter().any(|held| held.as_str() == name)
    };
    let is_handle = |class| !by_value(class);
    if let Some(slot) = type_of(&case["slot"]) {
        return Some(if may_differ_from_itself(&mir, is_handle, &slot) {
            "differs"
        } else {
            "itself"
        });
    }
    let of_pair = |at| type_of(case.pointer(at)?);
    let (one, other) = (of_pair("/pair/0")?, of_pair("/pair/1")?);
    let equality = object_equality(&mir, is_handle, &one, &other);
    Some(match equality {
        ObjectEquality::Never => "never",
        ObjectEquality::SameObject => "object",
        ObjectEquality::Asks => "asks",
    })
}

/// The cases that the model of this rule answers too (`proofs/src/Objects.antt`), each
/// as a program.
#[test]
fn two_objects_compare_as_the_proof_says() {
    let cases: serde_json::Value =
        serde_json::from_str(include_str!("../../../../proofs/cases/objects.json"))
            .unwrap_or_default();
    let mut answers = HashSet::new();
    let mut wrong = Vec::new();
    for case in cases
        .get("cases")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
    {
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
    let all = ["never", "object", "asks", "itself", "differs"];
    assert_eq!(answers, HashSet::from(all));
}

/// `==` of one object twice asks an `__eq__` that the program writes, which Rust's `==`
/// of its class does not: a type parameter of such a program carries Python's own.
#[test]
fn a_written_equality_keeps_the_bound_of_python() {
    let program = |written: &str| {
        source_for_py(&format!(
            "class Size:\n    def __init__(self, n: int) -> None:\n        self.n = n\n{written}\n\ndef same[T](left: T, right: T) -> bool:\n    return left == right\n\n\nsize = Size(1)\nprint(same(size, size))\n"
        ))
    };
    let bound = "fn same<T: Clone + Default + PartialEq + 'static>";
    let silent = program("");
    assert!(silent.contains(bound), "{silent}");
    let written = program(
        "\n    def __eq__(self, other: \"Size\") -> bool:\n        return self.n != other.n\n",
    );
    assert!(!written.contains(bound), "{written}");
    assert!(written.contains(".smelt_eq("), "{written}");
}
