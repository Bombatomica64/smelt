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
        "fn sides(shape: Option<Shape>) -> f64",
        "fn count(shape: Option<Shape>) -> f64",
        "fn named(shape: Option<Shape>) -> f64",
        "fn beside(shape: Option<Shape>) -> f64",
        "fn half(shape: Option<Shape>) -> f64",
        "fn title(shape: Option<Named>) -> JsString",
        "fn inherited(shape: Option<Named>) -> f64",
        "fn sum(shape: Shape) -> f64",
    ];
    ensure(
        typed.iter().all(|signature| program.contains(signature)),
        format!("a member of a class lowered later is erased:\n{program}"),
    )
}
