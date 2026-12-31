//! Records and classes that hold themselves at a larger type argument each time.
//!
//! Rust lays out one struct for each instance, and `interface Nest<T> { next?: Nest<T[]> }`
//! has no end of them. The parameter that grows has no type of its own there; everything
//! else keeps its type.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Checks that `program` has each of `declared`, a declaration or a field.
fn ensure_declared(program: &str, declared: &[&str]) -> TestResult {
    for line in declared {
        ensure(
            program
                .lines()
                .any(|own| own.trim_start().starts_with(line)),
            format!("no `{line}` in:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: an object is one, whichever of its types it is read and written
/// at.
///
/// Type preservation: the parameter `K` beside the one that grows stays, and a field holds
/// the struct itself.
#[test]
fn endless_interfaces() -> TestResult {
    let program = verified_program("endless_interfaces", &[])?;
    ensure_declared(
        &program,
        &[
            "struct Nest(",
            "next: Option<Nest>",
            "struct Level<K>(",
            "key: K,",
            "below: Option<Level<K>>",
            "next: Option<Deep>",
            "right: Option<Right>",
            "left: Option<Left>",
            "next: Option<Opened>",
            "next: Option<Merged>",
            "held: Option<Deeper>",
        ],
    )
}

/// Type preservation: a class whose method answers a larger instance holds none, so it stays
/// generic.
#[test]
fn endless_classes() -> TestResult {
    let program = verified_program("endless_classes", &[])?;
    ensure_declared(
        &program,
        &[
            "struct Tower(",
            "up: Option<Tower>",
            "inner: SmeltList<Wrapped>",
            "struct Seq<T> {",
            "items: SmeltList<T>",
        ],
    )
}

/// Behaviour, against Node: through generic functions and callbacks, declared in a function,
/// and read from a text, where a value of the wrong type throws at the read that needs it.
///
/// Type preservation: another interface of the same name in another function stays generic.
#[test]
fn endless_instances_in_functions() -> TestResult {
    let program = verified_program("endless_instances_in_functions", &[])?;
    ensure_declared(
        &program,
        &[
            "next: Option<Nest>",
            "pair: ::std::rc::Rc<dyn Fn() -> Chain>",
            "next: Option<Local>",
            "value: T,",
            "other: f64,",
        ],
    )
}

/// An argument that does not mention the parameter, or that goes to a type which does not
/// come back, ends.
///
/// Type preservation: nothing in these is erased.
#[test]
fn growing_arguments_that_end() -> TestResult {
    let program = verified_program("growing_arguments_that_end", &[])?;
    ensure_declared(
        &program,
        &[
            "struct Ends<T>(",
            "next: Option<Ends<SmeltList<JsString>>>",
            "held: Option<Held<SmeltList<T>>>",
            "item: U,",
        ],
    )
}

/// Behaviour, against Node: an interface, and one in another module that it goes through; an
/// imported class.
///
/// Type preservation: a field holds the struct itself.
#[test]
fn endless_modules() -> TestResult {
    let program = verified_program("endless_modules", &["other.ts"])?;
    ensure_declared(
        &program,
        &[
            "right: Option<Right>",
            "left: Option<Left>",
            "under: Option<Tree>",
        ],
    )
}
