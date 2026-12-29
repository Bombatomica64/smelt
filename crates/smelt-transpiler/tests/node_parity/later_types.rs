//! Types used above, or in a module lowered before, what declares them.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: the members of a class read by a module that imports
/// only its type, and so lowers before it.
///
/// Type preservation, on the same source: a field an initializer types, a getter
/// and what a subclass inherits have the types the checker gives them.
#[test]
fn later_classes() -> TestResult {
    let program = verified_program("later_classes", &["reads.ts", "shapes.ts"])?;
    let typed = [
        "fn sides(shape: &Option<Shape>) -> f64",
        "fn count(shape: &Option<Shape>) -> f64",
        "fn named(shape: &Option<Shape>) -> f64",
        "fn beside(shape: &Option<Shape>) -> f64",
        "fn half(shape: &Option<Shape>) -> f64",
        "fn title(shape: &Option<Named>) -> JsString",
        "fn inherited(shape: &Option<Named>) -> f64",
        "fn sum(shape: &Shape) -> f64",
    ];
    ensure(
        typed.iter().all(|signature| program.contains(signature)),
        format!("a member of a class lowered later is erased:\n{program}"),
    )
}

/// Behaviour, against Node: an object type written above the alias it names.
///
/// Type preservation, on the same source: it is one struct, whose field has the
/// alias's type. None is left of the lowering that did not know the alias yet.
#[test]
fn later_aliases() -> TestResult {
    let program = verified_program("later_aliases", &[])?;
    ensure(
        program.contains("    unit: JsString,") && !program.contains("    unit: SmeltUnknown,"),
        format!("a struct with an unknown field is left:\n{program}"),
    )
}

/// Behaviour, against Node: a union of object types written above the alias one
/// names. The union of the lowering that did not know the alias is still
/// declared, so its records are too.
#[test]
fn later_union_aliases() -> TestResult {
    verified_program("later_union_aliases", &[]).map(drop)
}
