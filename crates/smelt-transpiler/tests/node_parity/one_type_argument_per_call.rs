//! A generic call has one answer for each of its type parameters.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// `T` is the type the checker resolved, and every argument is converted to its
/// parameter at that `T`.
///
/// Rule: a value beside a container that disagrees with it is wrapped into the
/// container's element type; the container itself is handed over as the object
/// it is, never as a converted copy. A method's class parameters come from the
/// receiver, seen as the class that declares the method.
///
/// Behaviour, against Node: a `Map`, a record, a `Set`, an instance and a list
/// of a union written by the callee, a callee that throws, a list of the
/// callee's own generic union, and an inherited setter. On main the callee's
/// writes to the `Map` and the record were lost, and the inherited setter and
/// `fill` were wrong. Type preservation: each of these calls passes its
/// container by its own type and the value as an arm of the union, with nothing
/// erased.
#[test]
fn one_type_argument_per_call() -> TestResult {
    let program = verified_program("one_type_argument_per_call", &[])?;
    for (function, values) in [
        ("put_map(&map, smelt_text!(\"a\").clone(), ", "::M0(1.0)"),
        (
            "put_map(map.clone(), smelt_text!(\"a\").clone(), ",
            "::M0(1.0)",
        ),
        (
            "put_record(&mut record, smelt_text!(\"a\").clone(), ",
            "::M0(1.0)",
        ),
        ("put_set(&mut set, ", "::M0(1.0)"),
        ("put_box(&box_, ", "::M1(smelt_text!(\"z\").clone())"),
        ("put_list(&mut list, ", "::M1(smelt_text!(\"s\").clone())"),
        ("wide.set(", "::M1(smelt_text!(\"a\").clone())"),
        ("either(", "::M0(1.0)"),
    ] {
        let line = program
            .lines()
            .find(|line| line.contains(function))
            .ok_or_else(|| format!("no call `{function}`"))?;
        ensure(
            line.contains(values) && !line.contains("SmeltUnknown"),
            format!("`{function}` passes `{values}` and erases nothing:\n{line}"),
        )?;
    }
    Ok(())
}

/// A parameter the callee erases takes an erased argument, although no other
/// parameter spells it.
#[test]
fn erased_parameter_beside_a_lifted_one() -> TestResult {
    let program = verified_program("erased_parameter_beside_a_lifted_one", &[])?;
    ensure(
        program.contains("fn find_key<Value"),
        "`Value` is lifted and `Obj` is not",
    )
}
