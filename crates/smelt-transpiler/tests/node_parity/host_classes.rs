//! The classes of the built-in modules, by whatever name an import gives them.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: a class of a built-in module read off its namespace
/// or under another name is that class: constructed, asked for with
/// `instanceof`, and its statics called.
///
/// Type preservation, on the same source: the values are of the class.
#[test]
fn host_classes() -> TestResult {
    let program = verified_program("host_classes", &[])?;
    ensure(
        program.matches("= SmeltEventEmitter::new();").count() == 2
            && program.contains(": SmeltUrl = "),
        format!("a class of a built-in module is not itself:\n{program}"),
    )
}
