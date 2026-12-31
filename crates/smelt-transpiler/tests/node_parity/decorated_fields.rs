//! Decorators of fields, getters and setters, and `accessor` fields.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour: a class that has the members of an interface is given for a
/// parameter the interface bounds.
///
/// Type preservation: it implements the trait of the bound, so the call is made
/// at the class and answers it.
#[test]
fn a_class_with_the_members_of_a_bound_implements_it() -> TestResult {
    let program = verified_program("classes_with_the_members_of_a_bound", &[])?;
    for class in ["Person", "Robot", "Declared"] {
        ensure(
            program.contains(&format!("impl NamedLike for {class} ")),
            format!("{class} does not implement the bound in:\n{program}"),
        )?;
    }
    Ok(())
}
