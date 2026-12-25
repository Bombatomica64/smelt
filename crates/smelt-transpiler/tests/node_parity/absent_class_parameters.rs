//! Generic classes whose type parameter can be `null` or `undefined`.
//!
//! A class that asks which absent value a `T` holds takes one more type
//! parameter, which says it (`SmeltAbsence`). It follows from the class's type
//! arguments alone.

use crate::common::{TestResult, ensure};
use crate::{verified_program, verify_node_parity};

/// Methods that compare, print, default and swap a `T` that is `null` or
/// `undefined`, also in a list, in another generic class's method and through
/// generic functions.
///
/// Type preservation, on the same source: the value stays an `Option`.
#[test]
fn a_class_tells_which_absent_value_it_holds() -> TestResult {
    let program = verified_program("absent_class_values", &[])?;
    ensure(
        program.contains("Cell<Option<f64>, SmeltNullAbsence<SmeltOwnAbsence>>"),
        format!("`Cell<number | null>` is not typed:\n{program}"),
    )
}

/// Methods that answer `this`, called one after another.
#[test]
fn a_class_with_absent_values_answers_this() -> TestResult {
    verify_node_parity("absent_class_chains")
}

/// An optional constructor parameter and an optional field of type `T`.
#[test]
fn a_class_parameter_can_also_be_left_out() -> TestResult {
    verify_node_parity("absent_class_options")
}

/// `Cell<number | null>` written in two modules is one type: a value of it is
/// returned, stored, listed and compared across them.
#[test]
fn an_absent_class_argument_is_one_type_in_every_module() -> TestResult {
    verified_program("absent_class_modules", &["cell.ts"]).map(drop)
}

/// Generic functions hand an instance on, a subclass and a class of two
/// parameters that swaps them included.
#[test]
fn generic_functions_forward_a_class_with_absent_values() -> TestResult {
    verify_node_parity("absent_class_forwarding")
}

/// Fields that add an absent value of their own to `T`.
#[test]
fn a_class_stores_absent_values_beside_its_parameter() -> TestResult {
    verify_node_parity("absent_class_stores")
}

/// A class's methods called inside the class itself, on an instance of other
/// type arguments: `first.addAll(items)` on a `Shelf<U>` is a `Shelf<U>`.
#[test]
fn a_class_uses_other_instances_of_itself() -> TestResult {
    let program = verified_program("own_class_receivers", &[])?;
    let shelf = program
        .split("impl<T")
        .find(|part| part.contains("fn add_all"));
    ensure(
        shelf.is_some_and(|part| {
            // The methods, without the erased view a value of the class has.
            part.split("fn __smelt_proto_entries")
                .next()
                .is_some_and(|body| !body.contains("Shelf<SmeltUnknown>"))
        }),
        format!("a result in the class body is erased:\n{program}"),
    )
}
