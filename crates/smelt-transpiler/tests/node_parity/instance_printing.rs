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
