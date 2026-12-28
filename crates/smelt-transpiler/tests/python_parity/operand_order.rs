//! What a write names, and when.

use crate::common::{TestResult, ensure, generated_fn};
use crate::{verified_program, verify_python_parity};

/// An assignment evaluates its value first, then the object and the key, and
/// an augmented one reads its target before the value.
#[test]
fn assignment_order() -> TestResult {
    verify_python_parity("assignment_order")
}

/// A list, a dictionary, a set or an object changed in place through a field
/// leaves the field alone: it keeps what an argument put there.
#[test]
fn shared_receivers() -> TestResult {
    verify_python_parity("shared_receivers")
}

/// A property runs at its own place among the operands around it: before the
/// `int` sum a later argument is.
#[test]
fn getter_order() -> TestResult {
    let program = verified_program("getter_order")?;
    let beside = generated_fn(&program, "beside")?;
    ensure(
        beside
            .split_once("m.__smelt_get_next()")
            .is_some_and(|(before, after)| !before.contains("(&n)") && after.contains("(&n)")),
        format!("the property runs after the `int` sum beside it:\n{beside}"),
    )
}

/// An attribute read through a union runs the property of the class that has one
/// and reads the attribute of the class that stores it. It was refused.
#[test]
fn union_attributes() -> TestResult {
    verify_python_parity("union_attributes")
}

/// A class body that names a class declared further down, or its own: the
/// conditional it returns is the object made, at the declared union.
#[test]
fn classes_ahead_of_their_declaration() -> TestResult {
    verify_python_parity("classes_ahead")
}

/// `a if p else b if q else None` has the union of its members beside one
/// `None`. The inner `b | None` made the outer conditional an erased value.
#[test]
fn nested_conditionals() -> TestResult {
    let program = verified_program("nested_conditionals")?;
    for name in ["pet", "none_first", "both", "word"] {
        let body = generated_fn(&program, name)?;
        ensure(
            !body.contains("SmeltUnknown"),
            format!("`{name}` erases a branch:\n{body}"),
        )?;
    }
    Ok(())
}

/// `a < b` and `a != b` ask the right operand first when its class is below
/// that of the left one as the program runs, and the left one otherwise: every
/// pair of five related classes, operands with effects, a bounded type
/// parameter, `sorted`, and values of no static type.
#[test]
fn the_classes_at_run_time_say_which_operand_is_asked() -> TestResult {
    let program = verified_program("order_by_run_time_class")?;
    let compare = generated_fn(&program, "compare")?;
    ensure(
        compare.contains("smelt_lt("),
        format!("`a < b` does not ask the method that chooses:\n{compare}"),
    )?;
    for name in ["older", "first"] {
        ensure(
            program.contains(&format!("fn {name}<")),
            format!("`{name}` is no longer generic"),
        )?;
    }
    Ok(())
}

/// A class that inherits `<` hands its instances to a method declared for the
/// class above, a second base included.
#[test]
fn an_inherited_order_takes_the_class_above() -> TestResult {
    let program = verified_program("orders_a_subclass_inherits")?;
    ensure(
        program.contains("fn first<"),
        "`first` is no longer generic",
    )?;
    ensure(
        !program.contains("__lt__(smelt_py_value_read("),
        "the operand of an inherited `<` is read as a value of any type",
    )
}

/// Narrowing an instance held by value to its subclass kept its `str` and lost
/// its `int`.
#[test]
fn a_narrowed_instance_keeps_its_fields() -> TestResult {
    let program = verified_program("a_narrowed_instance_keeps_its_fields")?;
    let show = generated_fn(&program, "show")?;
    ensure(
        !show.contains("SmeltUnknown") && !show.contains("into_smelt_unknown"),
        format!("the instance is erased to be narrowed:\n{show}"),
    )
}

/// A class whose orders ask one of two operands by their classes keeps every
/// method the program gives it. The first one was lost where the ones added
/// took its place.
#[test]
fn methods_beside_order_methods() -> TestResult {
    verify_python_parity("methods_beside_order_methods")
}
