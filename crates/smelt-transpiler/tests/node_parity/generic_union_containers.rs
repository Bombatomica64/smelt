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
/// Type preservation: the function read off an instance answers the generic enum
/// at the instance's argument, and its result is not converted (it did not
/// compile when the slot's type was read as stored).
#[test]
fn a_function_slot_answers_the_union_of_its_instance() -> TestResult {
    let generated = verified_program("generic_slot_answers_a_union", &[])?;
    let main = generated.split("\nfn main").nth(1).unwrap_or_default();
    ensure(
        main.contains("let found: SmeltUnion")
            && main.contains("let smelt_bound: ::std::rc::Rc<dyn Fn(JsString) -> SmeltUnion")
            && !main.contains("from_smelt_unknown((smelt_bound_callee)("),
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

/// Behaviour, against Node: what is read from a field `T | string` of a generic
/// record is the object the record holds, whatever writes to it, also when the
/// record was built by a function that has returned, is a constant of the module
/// read in a function, or was never named. The same for a list of `T | string`.
///
/// Type preservation: the fields hold the generic enum, and no read of one is
/// converted from the carrier. What the program does convert is the argument of
/// a function that `JSON.stringify` erased, and the value written back in the
/// arm that a narrowing has excluded.
#[test]
fn a_union_field_of_a_generic_record_stays_one_object() -> TestResult {
    let generated = verified_program("generic_record_union_fields", &[])?;
    let main = generated.split("\nfn main").nth(1).unwrap_or_default();
    let reads_are_typed = main.split("from_smelt_unknown(").skip(1).all(|converted| {
        converted.starts_with("(smelt_args.get(") || converted.starts_with("smelt_erased)")
    });
    ensure(
        generated.contains("held: SmeltUnion") && !main.is_empty() && reads_are_typed,
        format!("a field is read through the carrier:\n{generated}"),
    )
}

/// Behaviour, against Node: the field `T | string` at a generic record, a `Map`,
/// a `Set`, a dictionary and a function is the value that was stored, also for a
/// generic function that writes to it.
///
/// Type preservation: one generic enum stores the field at every instance.
#[test]
fn a_union_field_shares_every_kind_of_object() -> TestResult {
    let generated = verified_program("generic_union_field_instances", &[])?;
    let held = generated
        .split("struct SlotInner<")
        .nth(1)
        .and_then(|record| record.split("held: ").nth(1))
        .unwrap_or_default();
    ensure(
        held.starts_with("SmeltUnion"),
        format!("the field is not the generic enum:\n{generated}"),
    )
}

/// Behaviour, against Node: an element that is not there reads as `undefined`
/// in a generic function and in a method of a generic class, for a list of
/// `Dog | T`, `T | string` and `T[] | string`.
///
/// Type preservation: the union of a record's field keeps its enum in a generic
/// function, where the arm of the erased parameter holds `undefined`.
#[test]
fn a_missing_element_of_a_union_reads_as_undefined() -> TestResult {
    verified_program("generic_union_missing_elements", &[])?;
    let generated = verified_program("generic_union_missing_field_elements", &[])?;
    ensure(
        generated.contains("(SmeltUnknown::Undefined))")
            && generated.contains("many: SmeltList<SmeltUnion"),
        format!("the field's enum does not say `undefined`:\n{generated}"),
    )
}

/// Behaviour, against Node: a list, a `Map` and a `Set` that a generic function
/// hands to an `unknown` parameter are the caller's, whoever writes to them, and
/// so is the list in an optional `T[] | string` field.
#[test]
fn a_container_a_generic_body_erases_stays_one_object() -> TestResult {
    verified_program("generic_body_shares_containers", &[]).map(drop)
}

/// Behaviour, against Node: a list of lists, of maps and of records that hold
/// functions, handed to generic functions, next to containers a generic body
/// shares: each stays the caller's object and each function keeps its identity.
///
/// Type preservation: the containers hold the function type, not the carrier.
#[test]
fn a_list_of_function_containers_stays_the_callers() -> TestResult {
    let generated = verified_program("function_containers_shared", &[])?;
    ensure(
        generated
            .contains("let mut groups: SmeltList<SmeltList<::std::rc::Rc<dyn Fn(f64) -> f64>>>")
            && generated
                .contains("SmeltList<SmeltJsMap<JsString, ::std::rc::Rc<dyn Fn(f64) -> f64>>>"),
        format!("the containers do not hold functions:\n{generated}"),
    )
}
