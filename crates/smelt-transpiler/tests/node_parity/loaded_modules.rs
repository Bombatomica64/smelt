//! Modules evaluated when code asks for them: `import("./m")`, and
//! `import x = require("./m")` after code that runs. What evaluates first is
//! checked as far as Smelt promises it: a module runs after the code that runs
//! when it is asked for, not at which microtask.

use std::fs;
use std::process::Command;

use crate::common::{
    TempProject, TestResult, ensure, ensure_eq, generated_fn, node_runs_typescript,
    with_generated_binary,
};
use crate::{build_fixture, verified_program};

/// Behaviour, against Node: what a namespace got from `import("./m")` gives, by
/// each way to it: a variable, a parameter, a field, an element, a value of a
/// map, `?.`, a destructuring, a `then` and a `Promise.all`. A reassigned export
/// is seen to change; a class, a generic function and a default are read as any
/// other export; the object itself has the keys Node lists.
///
/// Type preservation, on the same source: a class, a list and a number read off
/// a namespace have their declared types, so has the namespace, and a type named
/// by `import("./m").T` is that type.
#[test]
fn loaded_module_values() -> TestResult {
    let program = verified_program(
        "loaded_module_values",
        &[
            "log.ts", "dep.ts", "lazy.ts", "eager.ts", "plain.ts", "shape.ts", "other.ts",
            "types.ts",
        ],
    )?;
    ensure(
        [
            "    let m: LazyModule = ",
            "    let n: f64;",
            ": Shape = Shape::new(3.0);",
        ]
        .iter()
        .all(|typed| program.contains(typed)),
        format!("a value of a namespace is not of its declared type:\n{program}"),
    )?;
    let load = generated_fn(&program, "load")?;
    ensure(
        load.contains("Result<ShapeModule, ") && !load.contains("SmeltUnknown"),
        format!("a namespace is not returned as such:\n{load}"),
    )?;
    let value = generated_fn(&program, "value")?;
    ensure(
        value.contains("(c: C) -> f64") && !program.contains("__smelt_module_types::types()"),
        format!("a type of a module is erased, or evaluates it:\n{value}"),
    )
}

/// Behaviour, against Node: the namespace got from `import("./m")` where a value
/// of another type is wanted, by itself or inside a promise, a function or a
/// collection. It has every export, a class, an enum, a generic function and a
/// namespace included; and it is one object per module, `import * as` included,
/// so a write inside an export is seen through each.
///
/// Type preservation, on the same source: the struct of the module has the
/// exports as its fields, at their own types.
#[test]
fn loaded_module_objects() -> TestResult {
    let program = verified_program(
        "loaded_module_objects",
        &[
            "lit.ts",
            "shapes.ts",
            "plain.ts",
            "deep.ts",
            "inner.ts",
            "m.ts",
        ],
    )?;
    let fields = program
        .split_once("struct LitModuleInner {")
        .and_then(|(_, rest)| rest.split_once('}'))
        .map(|(fields, _)| fields)
        .ok_or("no struct for the module")?;
    ensure(
        fields.contains("a: JsString") && !fields.contains("SmeltUnknown"),
        format!("the exports are not fields of their own types:\n{fields}"),
    )?;
    ensure(
        program.contains("    deep: DeepNamespace,"),
        "an exported namespace is not a field of its own type",
    )
}

/// Behaviour, against Node: `import * as ns` used as a value is one object, in a
/// program that asks for no module too. A write inside an export is seen by
/// every reader of it, `ns.export` included.
///
/// Type preservation, on the same source: a parameter of its type takes the
/// struct of the exports.
#[test]
fn namespace_objects() -> TestResult {
    let program = verified_program("namespace_objects", &["lit.ts"])?;
    let take = generated_fn(&program, "take")?;
    ensure(
        take.contains("n: LitNamespace") && !take.contains("SmeltUnknown"),
        format!("a namespace is not taken as its struct:\n{take}"),
    )
}

/// Behaviour, against Node: a module asked for runs once, its imports first,
/// after the code that runs then; not again when the start of the program ran
/// it. A second request while it awaits waits for the same evaluation. What it
/// throws is one object for every importer, now and later. A cycle goes on
/// without the module that runs, whose bindings then throw a `ReferenceError`
/// when read, through the namespace too.
#[test]
fn loaded_module_states() -> TestResult {
    let program = verified_program(
        "loaded_module_states",
        &[
            "log.ts",
            "both.ts",
            "root.ts",
            "d1.ts",
            "d2.ts",
            "d3.ts",
            "d4.ts",
            "d5.ts",
            "reject.ts",
            "bad.ts",
            "uses-bad.ts",
            "tla.ts",
            "cycle-a.ts",
            "cycle-b.ts",
            "self-seen.ts",
            "sees.ts",
            "take.ts",
        ],
    )?;
    let take = generated_fn(&program, "take")?;
    ensure(
        take.contains("m: SelfSeenModule") && !take.contains("SmeltUnknown"),
        format!("a parameter that is a namespace is not one:\n{take}"),
    )
}

/// Behaviour, against Node: `import x = require("./m")` after code that runs
/// evaluates the module where it stands, once, with what it requires in turn;
/// what it throws reaches the code that asked for the requiring module.
///
/// Type preservation, on the same source: a class of a required module is that
/// class.
#[test]
fn late_requires() -> TestResult {
    let program = verified_program(
        "late_requires",
        &[
            "log.cts",
            "obj.cts",
            "cyc.cts",
            "bad.cts",
            "uses-bad.cts",
            "use.cts",
            "part.cts",
            "other.cts",
            "ns.ts",
        ],
    )?;
    let required = generated_fn(&program, "use_")?;
    ensure(
        required.contains(": C = C::new(before);"),
        format!("a class of a required module is not the declared one:\n{required}"),
    )
}

/// Behaviour, against Node: a module that awaits at top level and is imported by
/// a statement. Those it blocks wait for it, and its siblings do not.
///
/// Type preservation, on the same source: what it exports has its type.
#[test]
fn awaited_imports() -> TestResult {
    let program = verified_program("awaited_imports", &["deep.ts", "mid.ts", "side.ts"])?;
    ensure(
        !generated_fn(&program, "deep")?.contains("SmeltUnknown"),
        format!("an awaited export is erased:\n{program}"),
    )
}

/// How a program ended: its exit code and what it printed.
type Outcome = (Option<i32>, String);

/// The exit code and standard output of `command`.
fn outcome(command: &mut Command) -> TestResult<Outcome> {
    let output = command.output()?;
    Ok((output.status.code(), String::from_utf8(output.stdout)?))
}

/// Check how fixture `name`, which imports `module`, ends: with `code` after
/// printing `stdout`, in Node and in the generated program.
fn verify_end(name: &str, module: &str, code: i32, stdout: &str) -> TestResult {
    let expected = (Some(code), stdout.to_owned());
    let (files, project) = build_fixture(name, &[module])?;
    if node_runs_typescript() {
        let sources = TempProject::new()?;
        fs::create_dir_all(sources.path())?;
        for (file, text) in &files {
            fs::write(sources.path().join(file), text)?;
        }
        let mut node = Command::new("node");
        node.args(["--experimental-transform-types", "--no-warnings"])
            .arg(sources.path().join("main.ts"));
        ensure_eq(&outcome(&mut node)?, &expected, format!("Node on {name}"))?;
    }
    with_generated_binary(&project.path().join("dist/Cargo.toml"), |binary| {
        ensure_eq(&outcome(&mut Command::new(binary))?, &expected, name)
    })
}

/// Behaviour, against Node: a module that imports the entry waits for it, so an
/// entry that awaits such a module never goes on, and the program ends with
/// code 13.
#[test]
fn an_entry_that_waits_for_its_importer_never_ends() -> TestResult {
    verify_end("unfinished_import", "back.ts", 13, "main starts\n")
}

/// Behaviour, against Node: an error of a module nobody waits for ends the
/// program, as any rejection nobody handles.
#[test]
fn the_error_of_a_module_nobody_waits_for_ends_the_program() -> TestResult {
    verify_end("uncaught_import", "bad.ts", 1, "before\nafter\n")
}
