//! Packages that publish JavaScript and declarations, and no source.

use super::project_resolution::{agrees_with_node, generated, installed_project};
use crate::common::{TestResult, ensure};

/// What the functions of `measure` are generated with: the types of its declarations,
/// and no type where the code itself doesn't show that the answer has the declared one.
const MEASURED: [&str; 8] = [
    "fn total(list: &SmeltList<f64>) -> f64",
    "fn area(__param0: &SmeltRecord",
    "fn keep<T: ",
    "fn sum_all(__smelt_arguments: SmeltList<SmeltUnknown>) -> SmeltUnknown",
    "fn spare(left: f64, right: f64, seen: &Option<SmeltUnknown>) -> f64",
    "fn widest(drawn: &SmeltList<Shape>, options: Option<WidestOptions<f64>>) -> f64",
    "fn shape() -> Shape",
    "fn grow(&self, by: f64) -> Gauge",
];

/// Rule: the published JavaScript of a package is compiled with the types of its
/// declarations, and only what the program reaches.
///
/// Behaviour, against Node: parameters with defaults and patterns, `arguments`, a
/// parameter the declaration leaves out, a named one in place of a declared rest, a
/// class with private fields, and identity through the package. The statements of every
/// module it loads run, in Node's order, also of one nothing is used from.
///
/// Type preservation, on the same source: see [`MEASURED`]. `unused`, which names a
/// function that isn't there, is not generated.
#[test]
fn published_package() -> TestResult {
    let place = ("node_modules/measure", "measure");
    let project = installed_project("published_package", &[], place)?;
    agrees_with_node(project.path(), "published_package", &[])?;
    let program = generated(project.path())?;
    for typed in MEASURED {
        ensure(
            program.contains(typed),
            format!("the package has no `{typed}`:\n{program}"),
        )?;
    }
    ensure(
        !program.contains("with_no_such_name") && !program.contains("fn unused(value"),
        "a function nothing reaches is generated",
    )
}

/// Rule: a result of a package that isn't what its declaration says throws a catchable
/// `TypeError` where the call answers, for a primitive and for a list. An object crosses
/// as the object it is, and a wrong field is read where it is used. A use that takes any
/// value reads what Node reads.
///
/// Behaviour, against Node: the lines that differ are those throws. Functions, arrows,
/// `async` ones, a getter, a method, a static one and a constant.
///
/// Type preservation, on the same source: a list it gives is the typed one, the same
/// object on both sides.
#[test]
fn published_claims() -> TestResult {
    let place = ("node_modules/claims", "claims");
    let project = installed_project("published_claims", &[], place)?;
    agrees_with_node(project.path(), "published_claims", &[])?;
    let program = generated(project.path())?;
    for typed in [
        "fn count(text: bool) -> SmeltUnknown",
        "fn names(wrong: bool) -> SmeltList<JsString>",
        "fn pair() -> Pair",
        "fn rows(box_: &SmeltUnknown) -> SmeltList<f64>",
    ] {
        ensure(
            program.contains(typed),
            format!("the package has no `{typed}`:\n{program}"),
        )?;
    }
    Ok(())
}

/// Rule: the types of a published file are looked for where TypeScript looks: what
/// `types` or a condition of `exports` names, the same path below that folder for a file
/// inside the package, then `@types`. A package with none is compiled untyped.
///
/// Behaviour, against Node: each of them, and a call marked `@__PURE__` that does
/// something, which runs.
///
/// Type preservation, on the same source: what each kind declares is what its functions
/// are generated with.
#[test]
fn published_declarations() -> TestResult {
    let project = installed_project("published_declarations", &[], ("node_modules", "modules"))?;
    agrees_with_node(project.path(), "published_declarations", &[])?;
    let program = generated(project.path())?;
    for typed in [
        "fn scaled(box_: &Box_, by: f64) -> Box_",
        "fn twice(n: f64) -> f64",
        "fn label(item: &Named",
        "fn half(n: f64) -> f64",
        "fn shout(text: &JsString) -> JsString",
        "fn plain(text: JsString) -> JsString",
        "let mut words: SmeltList<JsString>",
        "fn pair(a: JsString) -> JsString",
        "fn join(list: &SmeltList<JsString>) -> JsString",
        "fn echo<Any0: ",
    ] {
        ensure(
            program.contains(typed),
            format!("the packages have no `{typed}`:\n{program}"),
        )?;
    }
    Ok(())
}
