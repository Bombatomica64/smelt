//! Members a program adds to a built-in's prototype: `Array.prototype.last = ..`.
//! Each is a function that takes its receiver, and a call the checker resolves to
//! one calls that function.

use std::fs;

use serde_json::Value;

use crate::common::{TempProject, TestResult, ensure, ensure_eq, generated_fn, smelt_in};
use crate::{verified_program, verify_node_parity};

/// How the functions of `prototype_members` start: with the types their
/// interfaces declare.
const SIGNATURES: &[(&str, &str)] = &[
    ("array_last", "(receiver: &SmeltList<T>) -> Option<T> {"),
    (
        "array_put",
        "(mut receiver: &mut SmeltList<T>, items: SmeltList<T>) -> f64 {",
    ),
    (
        "array_cut",
        "(receiver: &SmeltList<T>, from: f64, to: Option<f64>) -> SmeltList<T> {",
    ),
    ("array_sum", "(receiver: &SmeltList<f64>) -> f64 {"),
    (
        "array_chunk",
        "(receiver: &SmeltList<T>, size: f64) -> SmeltList<SmeltList<T>> {",
    ),
    (
        "array_before",
        "(receiver: SmeltList<T>, x: T) -> SmeltList<T> {",
    ),
    ("array_second", "(receiver: &SmeltList<T>) -> Option<T> {"),
    ("string_cap", "(receiver: &JsString) -> JsString {"),
    ("number_clamp", "(receiver: f64, lo: f64, hi: f64) -> f64 {"),
    ("date_day", "(receiver: &SmeltDate) -> f64 {"),
    (
        "reg_exp_hits",
        "(receiver: &SmeltRegExp, text: &JsString) -> bool {",
    ),
    (
        "set_add_all",
        "(mut receiver: &mut SmeltJsSet<T>, values: SmeltList<T>) -> SmeltJsSet<T> {",
    ),
];

/// Behaviour, against Node: members of every built-in that has literals, methods
/// or a constructor, made by an assignment, `??=`, `Object.defineProperty` and
/// the three ways to ask whether there is one already, in this module and in
/// another; called on a value, an optional one, a literal and the elements of a
/// callback; ones that take the place of the built-in's own, typed as the library
/// declares that; and several from one `Object.assign` or `defineProperties`.
///
/// Type preservation, on the same source: the receiver, the parameters and the
/// result have the types the interface declares where the function states none,
/// `this` as a result included, and a call passes its values as they are. A
/// member that every run has installed is called without a check.
#[test]
fn prototype_members() -> TestResult {
    let program = verified_program("prototype_members", &["extend.ts", "math.ts", "use.ts"])?;
    for (name, signature) in SIGNATURES {
        let function = generated_fn(&program, name)?;
        ensure(
            function
                .lines()
                .next()
                .is_some_and(|line| line.ends_with(signature)),
            format!("`{name}` does not have the types its interface declares:\n{function}"),
        )?;
    }
    for call in [
        ": Option<f64> = array_last(",
        "= array_put(&mut xs, ",
        "array_cut(xs.clone(), 1.0, None::<f64>)",
        "= string_cap(&JsString::from(\"abc\"))",
    ] {
        ensure(
            program.contains(call),
            format!("no direct call `{call}`:\n{program}"),
        )?;
    }
    for name in [
        "[1, 2, 3].last",
        "[1, 2, 3].sum",
        "\\\"abc\\\".cap",
        "xs.put",
    ] {
        ensure(
            !program.contains(&format!("\"{name} is not a function\"")),
            format!("`{name}` is always there, and is checked"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: members with type parameters of their own beside
/// those of the built-in, which call each other.
///
/// Type preservation, on the same source: each function has type parameters of its
/// own, though the interface that declares two of them spells theirs once.
#[test]
fn prototype_members_generic() -> TestResult {
    let program = verified_program("prototype_members_generic", &[])?;
    for (name, signature) in [
        (
            "map_keyed",
            "(receiver: &SmeltJsMap<K, V>) -> SmeltList<K> {",
        ),
        (
            "map_pick",
            "(receiver: &SmeltJsMap<K, V>, k: &K) -> Option<V> {",
        ),
        (
            "array_both",
            "(receiver: &SmeltList<T>, o: SmeltList<U>) -> SmeltList<(T, U)> {",
        ),
    ] {
        let function = generated_fn(&program, name)?;
        ensure(
            function.contains(signature),
            format!("`{name}` is not generic as its interface is:\n{function}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: a call before the member is installed throws the
/// `TypeError` Node throws, which can be caught, and `typeof`, `in` and `!` say
/// the same. An import cycle, a branch not taken, a function called later, a
/// second assignment, one that reads what is around it and a module that code
/// asks for each decide it.
#[test]
fn prototype_members_missing() -> TestResult {
    let program = verified_program("prototype_members_missing", &["a.ts", "b.ts", "late.ts"])?;
    ensure(
        program.contains("xs.last is not a function"),
        format!("a call that can run first is not checked:\n{program}"),
    )
}

/// Behaviour, against Node: a value without a type has the members too, `for..in`
/// lists those assigned and not those defined, `Object.prototype` gives its own
/// to every object that has none by that name, `delete` takes one away, and
/// `JSON.stringify` calls an added `toJSON`.
#[test]
fn prototype_members_erased() -> TestResult {
    let program = verified_program("prototype_members_erased", &[])?;
    let own = generated_fn(&program, "array_self")?;
    ensure(
        own.contains("(mut receiver: &mut SmeltList<T>) -> SmeltList<T> {"),
        format!("a member read without a type loses its own:\n{own}"),
    )
}

/// The names a case lists.
fn names(value: &Value) -> TestResult<Vec<&str>> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .map(|name| {
            name.as_str()
                .ok_or_else(|| format!("{name} is no name").into())
        })
        .collect()
}

/// A case of `installed.json` as a program: `handed` takes each function that
/// is named, and the one the case asks about calls the member.
fn installed_case(case: &Value) -> TestResult<String> {
    let assign = "Array.prototype.last = function <T>(this: T[]) { return this[0]; };";
    let run = names(&case["run"])?;
    let mut lines = vec![
        "declare global { interface Array<T> { last(): T | undefined } }".to_owned(),
        "const handed: (() => void)[] = [];".to_owned(),
    ];
    lines.extend(run.iter().map(|step| match *step {
        "assign" => assign.to_owned(),
        named => format!("handed.push({named});"),
    }));
    if !run.contains(&"assign") {
        lines.push(format!("function never() {{ {assign} }}"));
    }
    for (name, body) in case["functions"].as_object().into_iter().flatten() {
        lines.push(format!("function {name}() {{"));
        for named in names(body)? {
            lines.push(format!("handed.push({named});"));
        }
        if case["ask"] == name.as_str() {
            lines.push("console.log([1].last());".to_owned());
        }
        lines.push("}".to_owned());
    }
    lines.push("export {};\n".to_owned());
    Ok(lines.join("\n"))
}

/// What a project of `files` and the entries `entries` generates.
fn generated(files: &[(&str, &str)], entries: &str) -> TestResult<String> {
    let project = TempProject::new()?;
    let root = project.path();
    fs::create_dir_all(root.join("src"))?;
    fs::write(
        root.join("Smelt.toml"),
        format!(
            "[project]\nname = \"installed\"\nversion = \"0.1.0\"\n\n[sources]\nentries = {entries}\n\n\
             [output]\ntarget = \"./dist\"\ncrate-name = \"installed\"\nbuild = false\n"
        ),
    )?;
    for (file, text) in files {
        fs::write(root.join("src").join(file), text)?;
    }
    smelt_in(root, &["build"])?;
    Ok(fs::read_dir(root.join("dist/src"))?
        .map(|entry| fs::read_to_string(entry?.path()))
        .collect::<Result<Vec<_>, _>>()?
        .join("\n"))
}

/// A module that two entries evaluate and only one of them with the assignment
/// can call a member that is not there. With that one entry alone it cannot.
#[test]
fn a_member_that_another_entry_does_not_install_is_checked() -> TestResult {
    let files = [
        (
            "main.ts",
            "import \"./install.ts\";\nimport { total } from \"./total.ts\";\nconsole.log(total([1]));\n",
        ),
        (
            "other.ts",
            "import { total } from \"./total.ts\";\nconsole.log(total([2]));\n",
        ),
        (
            "total.ts",
            "export function total(xs: number[]) { return xs.sum(); }\n",
        ),
        (
            "install.ts",
            "declare global { interface Array<T> { sum(this: number[]): number } }\n\
             Array.prototype.sum = function (this: number[]) { return this.length; };\nexport {};\n",
        ),
    ];
    let text = "\"xs.sum is not a function\"";
    let both = generated(&files, "[\"src/main.ts\", \"src/other.ts\"]")?;
    ensure(
        both.contains(text),
        format!("`other.ts` calls what nothing installs, unchecked:\n{both}"),
    )?;
    let one = generated(&files, "[\"src/main.ts\"]")?;
    ensure(
        !one.contains(text),
        format!("`main.ts` always installs it, and the call is checked:\n{one}"),
    )
}

/// The receiver of an added member is the object it is called on, at every type its
/// `this` can be declared at, with and without parameters beside it.
#[test]
fn an_added_member_gets_the_object_it_is_called_on() -> TestResult {
    verify_node_parity("prototype_member_receivers")
}

/// Whether a call asks if its member is installed is what `AnTT` computes with
/// the rule that is proved (`proofs/src/Installed.antt`), on each shared case.
#[test]
fn a_member_is_checked_as_its_proof_says() -> TestResult {
    let cases: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../proofs/cases/installed.json"
    )))?;
    let listed = cases
        .get("cases")
        .and_then(Value::as_array)
        .ok_or("no cases")?;
    ensure(!listed.is_empty(), "no cases")?;
    for case in listed {
        let program = installed_case(case)?;
        let text = generated(&[("main.ts", &program)], "[\"src/main.ts\"]")?;
        let answer = if text.contains("\"[1].last is not a function\"") {
            "checked"
        } else {
            "direct"
        };
        ensure_eq(
            &answer,
            &case["answer"].as_str().unwrap_or_default(),
            format!("{}:\n{program}", case["name"]),
        )?;
    }
    Ok(())
}
