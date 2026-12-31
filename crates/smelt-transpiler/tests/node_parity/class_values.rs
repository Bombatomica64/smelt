//! Classes held as values, and classes whose names or statics meet those of the
//! generated program.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour: a class may have the name of a parameter or a variable of the
/// generated program, or one that differs from another class's in its first
/// letter alone.
///
/// Type preservation: each stays a type of its own.
#[test]
fn a_class_is_named_in_small_letters() -> TestResult {
    let program = verified_program("classes_named_in_small_letters", &[])?;
    ensure(
        program.contains("struct F {") && !program.contains("struct f"),
        format!("the class `f` is not a type `F` in:\n{program}"),
    )
}
