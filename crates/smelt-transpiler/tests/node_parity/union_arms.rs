//! A value of one union in a slot of another.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: an object enters the arm of another union that
/// TypeScript assigns it to. By the discriminant alone when two arms have the
/// same fields, by the fields when there is none, by the run-time value when
/// one type names several arms; with the optional field absent; and inside an
/// array, a function's result and another object.
///
/// Type preservation: each conversion goes arm by arm between the generated
/// structs, never through the erased carrier, and only an arm no target arm
/// takes throws.
#[test]
fn a_value_enters_the_arm_typescript_assigns_it_to() -> TestResult {
    let program = verified_program("union_arm_by_discriminant", &[])?;
    // Each names an arm that enters one of the target's, as the excluded arm.
    for excluded in [
        r#""object | object", "object")"#,
        r#", "Named")"#,
        r#", "Switch")"#,
        r#", "Half")"#,
        r#", "InPx")"#,
        r#", "InEm")"#,
    ] {
        ensure(
            !program.contains(excluded),
            format!("an arm that fits throws, `{excluded}`:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: the object an arm of another union holds is the
/// one that entered it, so a write through the slot reaches the caller, `===`
/// holds, and the object keeps the keys the slot does not declare.
///
/// Type preservation: the two unions' structs share one cell
/// (`structural_views`), so no arm is copied field by field.
#[test]
fn an_object_in_another_unions_arm_is_the_same_object() -> TestResult {
    let program = verified_program("union_arm_keeps_the_object", &[])?;
    ensure(
        !program.contains("RoundInner { kind: smelt_struct_value")
            && !program.contains("BlockInner { kind: smelt_struct_value"),
        format!("no arm is copied:\n{program}"),
    )
}
