//! Generic functions returning a union with a type parameter inside a container.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// `(T | number)[]` returned at `T = Tag` holds the instance that was passed.
///
/// Rule: a generic union in a callee's return is the callee's enum at the
/// call's bindings wherever it sits, bare or inside a container, and converts
/// arm by arm there.
///
/// Requirements: Node's output for an array, `Map`, `Record`, `Set`, tuple and
/// promise, instance identity in each, and `T` bound to a union, `| null` and
/// `| undefined`. A `Set` result did not compile before. Type preservation:
/// an array enters `grown` as itself.
#[test]
fn generic_union_containers() -> TestResult {
    let program = verified_program("generic_union_containers", &[])?;
    ensure(
        program.contains("grown(mine.clone(), 5.0)"),
        "an array is passed to `grown` as itself",
    )
}

/// Behaviour, against Node: a function stored in a field of a generic class
/// answers a union of containers of `T`, called off an instance, bound to it,
/// or read into a local.
///
/// Type preservation: the call converts the slot's erased result to the enum
/// of the instance (it did not compile when the slot's type was read as stored).
#[test]
fn a_function_slot_answers_the_union_of_its_instance() -> TestResult {
    let generated = verified_program("generic_slot_answers_a_union", &[])?;
    ensure(
        generated.contains("::from_smelt_unknown((smelt_bound_callee)("),
        format!("the slot's result is not the instance's union:\n{generated}"),
    )
}

/// Behaviour, against Node: a union instantiated at `number | null` prints and
/// serializes `null`, and one at `number | undefined` is `undefined`; `===`
/// between an optional and a present number is not structural (`NaN`).
///
/// Type preservation: both instances share the declared generic enum.
#[test]
fn a_union_instance_keeps_its_absent_value() -> TestResult {
    let generated = verified_program("absent_values_in_a_union_instance", &[])?;
    ensure(
        generated.contains(
            "smelt_value.smelt_inspect_with(smelt_ctx, smelt_depth, &|smelt_value: &Option<f64>",
        ),
        format!("the instance does not draw its own absent value:\n{generated}"),
    )
}

/// Behaviour, against Node: the `null` of a nullable type argument survives the
/// erasure of a recursive type at every depth, on its own, in a list, in a map
/// and in a class, and `undefined` stays `undefined` in the same generic type.
///
/// Type preservation: one enum stores both instances; each erases through one
/// function of its own source type, and not through the enum's impl.
#[test]
fn absent_values_survive_at_any_depth() -> TestResult {
    let generated = verified_program("absent_values_at_any_depth", &[])?;
    ensure(
        generated.contains("fn __smelt_erase_value_"),
        format!("no erasure by the source type:\n{generated}"),
    )
}

/// Behaviour, against Node: a field of a generic record that holds a list or a
/// tuple of `T | string` stays one object, whatever writes to it: the field, a
/// name read from it, an index write or a push.
///
/// Type preservation: the list read from the field has the instance's enum.
#[test]
fn a_union_field_of_a_generic_record_stays_one_object() -> TestResult {
    let generated = verified_program("generic_record_union_fields", &[])?;
    ensure(
        generated.contains("smelt_narrow_linked_list("),
        format!("the list is not narrowed through its link:\n{generated}"),
    )
}
