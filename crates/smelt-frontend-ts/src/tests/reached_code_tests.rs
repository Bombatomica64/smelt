//! What a program reaches of the published code of its packages.

use smelt_ts_model::AskedBy;

use crate::{ProgramModule, Reached, reached_code};

/// What is left of `package`, and of `deep`, which it can import, under a program `main`.
fn left_of(main: &str, package: &str, deep: &str) -> Result<[String; 2], String> {
    let module = |path: &str, source, published, imports| ProgramModule {
        path: path.to_owned(),
        source,
        published,
        evaluated: true,
        imports,
    };
    let to = |name, path: &str| vec![(name, AskedBy::Import, path.to_owned())];
    let reached = reached_code(&[
        module("main.ts", main, false, to("pkg", "pkg.js")),
        module("pkg.js", package, true, to("./deep.js", "deep.js")),
        module("deep.js", deep, true, Vec::new()),
    ]);
    let text = |part: &Reached, source: &str| match part {
        Reached::Whole => source.to_owned(),
        Reached::Part(text) => text.split_whitespace().collect::<Vec<_>>().join(" "),
        Reached::Nothing => String::new(),
    };
    match reached.as_slice() {
        [Reached::Whole, own, other] => Ok([text(own, package), text(other, deep)]),
        other => Err(format!("the program's own module is {other:?}")),
    }
}

/// A function is kept when something reached names it, in its own module or through
/// another, and its place in the text stays.
#[test]
fn what_is_named_is_kept() -> Result<(), String> {
    let [own, deep] = left_of(
        "import { a } from 'pkg'; a();",
        "import { b, c } from './deep.js'; export function a() { return own(b); } function own(x) { return x; } export function d() { return c; }",
        "export const b = 1; export function c() {}",
    )?;
    ensure!(
        own.contains("function a()") && own.contains("function own("),
        "{own}"
    );
    ensure!(!own.contains("function d("), "{own}");
    ensure!(
        deep.contains("const b") && !deep.contains("function c"),
        "{deep}"
    );
    Ok(())
}

/// A statement that may do something when its module runs is kept though nothing names
/// it, with what it calls; one that does nothing is not.
#[test]
fn what_runs_with_the_module_is_kept() -> Result<(), String> {
    let [own, deep] = left_of(
        "import 'pkg';",
        "import './deep.js'; const quiet = { a: 1 }; export const marked = /* @__PURE__ */ made(); function made() {}",
        "const list = []; function note(x) { list.push(x); } note(1); globalThis.seen = true; class Plain {} Array.prototype.own = 1;",
    )?;
    ensure!(!own.contains("quiet"), "{own}");
    ensure!(
        own.contains("marked") && own.contains("function made"),
        "{own}"
    );
    for kept in [
        "list = []",
        "function note",
        "note(1)",
        "globalThis.seen",
        "Array.prototype.own",
    ] {
        ensure!(deep.contains(kept), "`{kept}` is left out: {deep}");
    }
    ensure!(!deep.contains("Plain"), "{deep}");
    Ok(())
}

/// Every name can be meant by one that is computed, or by the module as a value.
#[test]
fn a_module_taken_whole_is_kept_whole() -> Result<(), String> {
    let package = "export function a() {} export function b() {}";
    for (main, both) in [
        ("import * as all from 'pkg'; all.a();", false),
        ("import * as all from 'pkg'; all[String(all)]();", true),
        ("import * as all from 'pkg'; console.log(all);", true),
        ("export * from 'pkg';", true),
    ] {
        let [own, _] = left_of(main, package, "")?;
        ensure!(
            own.contains("function a") && own.contains("function b") == both,
            "`{main}` leaves {own}"
        );
    }
    Ok(())
}
