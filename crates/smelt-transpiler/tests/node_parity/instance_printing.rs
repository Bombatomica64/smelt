//! What `console.log` and the key-listing built-ins show of a class instance.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: instances of generic classes, interfaces and unions
/// print their fields, alone, nested, in containers and inside a generic
/// function, and a `null` in a nullable type argument prints as `null`. They
/// used to print `[object Object]` or Rust's `Debug` text.
///
/// Type preservation, on the same source: the instances keep their type
/// argument, and each generic type draws itself through one generic impl.
#[test]
fn generic_instance_printing() -> TestResult {
    let program = verified_program("generic_instance_printing", &[])?;
    for expected in ["Cell<Option<f64>>", "Chain<Option<f64>>"] {
        ensure(
            program.contains(expected),
            format!("expected `{expected}` in the generated program:\n{program}"),
        )?;
    }
    let impls = program
        .lines()
        .filter(|line| line.contains(" SmeltInspect for Cell<"))
        .count();
    ensure(
        impls == 1,
        format!("`Cell` draws itself through {impls} impls, not one:\n{program}"),
    )
}

/// Behaviour, against Node: `constructor(public tag: string)` declares the
/// instance's first own keys in `console.log`, `JSON.stringify`, `Object.keys`,
/// `Object.entries`, a spread and `for in`, and assigns them after the field
/// initializers ran.
#[test]
fn parameter_property_order() -> TestResult {
    verified_program("parameter_property_order", &[]).map(drop)
}

/// Behaviour, against Node: a property an object literal computes prints as
/// `[Getter]` without running, and the same property of a literal that gives a
/// plain value prints the value. Such a program did not compile.
///
/// Type preservation, on the same source: the property keeps its declared type.
#[test]
fn getter_printing() -> TestResult {
    let program = verified_program("getter_printing", &[])?;
    ensure(
        program.contains("next: SmeltAccessor<f64>"),
        format!("the computed property lost its type:\n{program}"),
    )
}

/// Behaviour, against Node: a property with a getter, a setter or both prints
/// as `[Getter]`, `[Setter]` or `[Getter/Setter]`.
#[test]
fn printed_accessors() -> TestResult {
    verified_program("printed_accessors", &[]).map(drop)
}

/// Behaviour, against Node: a property an interface takes from a getter is read
/// by running the getter when the value is held as `unknown`, whatever Rust
/// calls the interface. Such a program did not compile.
///
/// Type preservation, on the same source: the property keeps its declared type.
#[test]
fn getter_slots_seen_erased() -> TestResult {
    let program = verified_program("getter_slots_seen_erased", &[])?;
    ensure(
        program.contains("size: SmeltAccessor<f64>"),
        format!("the computed property lost its type:\n{program}"),
    )
}

/// Behaviour, against Node: an object found inside itself prints as
/// `[Circular *n]` and starts with `<ref *n>`, whether the cycle runs through
/// class instances, interface records, lists, maps, sets or `unknown` values.
/// It used to be drawn again, level after level, down to the depth limit.
///
/// Type preservation, on the same source: the instances are drawn from their
/// typed fields.
#[test]
fn circular_printing() -> TestResult {
    let program = verified_program("circular_printing", &[])?;
    for expected in ["next: Option<Node1>", "impl SmeltInspect for Node1 {"] {
        ensure(
            program.contains(expected),
            format!("expected `{expected}` in the generated program:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: an instance read back through a getter typed as an
/// interface is that instance, for `===`, `Object.is`, the list searches and
/// the keyed collections. `link.next === link` used to be `false` unless
/// something else in the program made `Link` a shared object, and `includes`
/// never found an instance in a list of the interface.
///
/// Type preservation, on the same source: the getter answers the interface's
/// record, and the class is one shared cell.
#[test]
fn getter_instance_identity() -> TestResult {
    let program = verified_program("getter_instance_identity", &[])?;
    for expected in [
        "fn __smelt_get_next(&self) -> Ring",
        "struct Link(::std::rc::Rc<::std::cell::RefCell<LinkInner>>);",
    ] {
        ensure(
            program.contains(expected),
            format!("expected `{expected}` in the generated program:\n{program}"),
        )?;
    }
    Ok(())
}
