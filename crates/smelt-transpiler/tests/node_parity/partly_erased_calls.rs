//! Calls of generic functions of which some type parameters are untyped in Rust,
//! and functions with types of their own where the slot has untyped ones.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour: a record is given for a parameter that names one type parameter
/// the function keeps and one it only prints.
///
/// Type preservation: the function takes the record at the type it keeps, and
/// the caller converts to that, not to a record that is untyped throughout. The
/// member that names only the kept one is passed as it is, without an adapter.
#[test]
fn a_type_parameter_is_kept_beside_an_erased_one() -> TestResult {
    let program = verified_program("type_parameters_kept_beside_erased", &[])?;
    ensure(
        program.contains("context: Ctx<This, SmeltUnknown>)"),
        format!("`field` does not keep `This` alone in:\n{program}"),
    )?;
    ensure(
        program.contains("{ has: smelt_struct_value.has, get: {"),
        format!("`has`, which names only `This`, is adapted in:\n{program}"),
    )
}

/// Behaviour: a function expression with declared parameters is stored where the
/// slot's parameters are `any`, and reads its arguments as an arrow does.
///
/// Type preservation: its body is typed by its own parameters.
#[test]
fn a_function_expression_keeps_its_declared_parameters() -> TestResult {
    let program = verified_program("functions_at_untyped_parameters", &[])?;
    let typed = program.matches("|closure_arg_0: Person|").count();
    ensure(
        typed == 2,
        format!("{typed} of the two functions of a `Person` are typed in:\n{program}"),
    )
}

/// Behaviour: an object with an untyped member is given to a generic function,
/// for whose type parameter the checker then takes `any`. The object is made at
/// the untyped type, also where the parameter stands in an object within it.
#[test]
fn an_object_is_made_where_a_type_parameter_is_any() -> TestResult {
    verified_program("objects_where_a_type_parameter_is_any", &[]).map(drop)
}
