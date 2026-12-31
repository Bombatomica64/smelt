//! Classes that hold themselves at a larger type argument each time.
//!
//! Rust lays out one struct for each instance, and a `Nest[T]` whose `under` is a
//! `Nest[list[T]]` has no end of them. The parameter that grows has no type of its own there;
//! everything else keeps its type. The TypeScript side is `node_parity/endless_instances.rs`.

use super::class_methods_across_modules::verified_modules;
use crate::common::{TestResult, ensure_declared};
use crate::verified_program;

/// Behaviour, against `CPython`: an object is one, whichever of its types it is read and
/// written at, through static and class methods, a subclass, and a use before the class.
///
/// Type preservation: a field holds the struct itself, also of two classes that hold each
/// other, and a class whose method answers a larger instance holds none, so it stays generic. A static
/// method has a type parameter of its own.
#[test]
fn endless_classes() -> TestResult {
    let program = verified_program("endless_classes")?;
    ensure_declared(
        &program,
        &[
            "struct Nest(",
            "under: Option<Nest>",
            "children: SmeltList<Tree>",
            "up: Option<Tower>",
            "fn last<T",
            "right: Option<Right>",
            "left: Option<Left>",
            "struct Seq<T>(",
            "items: SmeltList<T>",
        ],
    )
}

/// Behaviour, against `CPython`: the text and the `==` of a dataclass.
///
/// Type preservation: the parameter `K` beside the one that grows stays.
#[test]
fn endless_dataclasses() -> TestResult {
    let program = verified_program("endless_dataclasses")?;
    ensure_declared(
        &program,
        &[
            "struct Level<K>(",
            "key: K,",
            "below: Option<Level<K>>",
            "notes: SmeltList<K>",
        ],
    )
}

/// Behaviour, against `CPython`: a class of another module, and a class below it.
#[test]
fn an_endless_class_of_another_module() -> TestResult {
    verified_modules("endless_class_of_another_module")
}

/// Behaviour, against `CPython`: a generic dataclass that holds itself, at the same type
/// argument, compares with `==`: stored by value and behind a handle, in lists, dictionaries,
/// tuples, and through another class.
///
/// Type preservation: each stays generic.
#[test]
fn generic_dataclasses_that_hold_themselves() -> TestResult {
    let program = verified_program("generic_dataclasses_that_hold_themselves")?;
    ensure_declared(
        &program,
        &["struct Tree<K>", "struct Room<K>", "struct Node<K>"],
    )
}
