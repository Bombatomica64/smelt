//! Which Python classes `crate::class_equality` compares by identity.

use super::*;
use crate::class_equality::identity_equal_classes;

/// The classes compared by identity in a program that holds one of each kind
/// and compares only in `body`.
fn identity_equal_in(body: &str) -> Vec<String> {
    let program = format!(
        r"
from dataclasses import dataclass
from typing import Any, TypeVar

T = TypeVar('T')

class Plain:
    def __init__(self, n: int) -> None:
        self.n = n

class Other:
    def __init__(self, n: int) -> None:
        self.n = n

class Own:
    def __init__(self, n: int) -> None:
        self.n = n
    def __eq__(self, other: object) -> bool:
        return True

class Below(Own):
    pass

@dataclass
class Data:
    held: Plain

{body}
"
    );
    let mut ctx = py_frontend::HirCtx::new();
    assert!(
        py_frontend::to_hir(&program, FileId(0), &mut ctx).is_ok(),
        "HIR: {body}"
    );
    let lowered = smelt_mir::lower_hir(&ctx.krate);
    let Ok(mir) = lowered else {
        panic!("MIR: {body}");
    };
    let mut names: Vec<String> = identity_equal_classes(&mir)
        .into_iter()
        .map(|symbol| mir.symbols.get(symbol).unwrap_or("?").to_owned())
        .collect();
    names.sort();
    names
}

/// A comparison reaches the instances in what it compares.
#[test]
fn a_compared_class_without_an_equality_has_an_identity() {
    for body in [
        "def f(a: Plain, b: Plain) -> bool:\n    return a == b",
        "def f(a: Plain, b: Plain) -> bool:\n    return a != b",
        "def f(a: Plain, b: list[Plain]) -> bool:\n    return a in b",
        "def f(a: Plain, b: list[Plain]) -> int:\n    return b.index(a)",
        "def f(a: list[Plain], b: list[Plain]) -> bool:\n    return a == b",
        "def f(a: Data, b: Data) -> bool:\n    return a == b",
    ] {
        assert_eq!(identity_equal_in(body), ["Plain"], "{body}");
    }
}

/// `in` takes an object for equal to itself before it asks its `__eq__`, so
/// the class needs an identity too.
#[test]
fn a_searched_class_with_an_equality_has_an_identity() {
    for body in [
        "def f(a: Own, b: list[Own]) -> bool:\n    return a in b",
        "def f(a: Own, b: list[Own]) -> int:\n    return b.index(a)",
    ] {
        assert_eq!(identity_equal_in(body), ["Own"], "{body}");
    }
}

/// An `Any` and a value of a type parameter may be an instance of any class.
#[test]
fn a_comparison_of_unknown_values_reaches_every_class() {
    for body in [
        "def f(a: Any, b: Any) -> bool:\n    return a == b",
        "def f(a: T, b: T) -> bool:\n    return a == b",
    ] {
        assert_eq!(
            identity_equal_in(body),
            ["Below", "Other", "Own", "Plain"],
            "{body}"
        );
    }
}

/// Nothing is lifted where no instances are compared, nor where `==` only calls
/// the class's `__eq__`.
#[test]
fn an_uncompared_class_stays_a_value() {
    for body in [
        "def f(a: Plain, b: Plain) -> bool:\n    return a.n == b.n",
        "def f(a: Plain | None) -> bool:\n    return a == None",
        "def f(a: Own, b: Own) -> bool:\n    return a == b",
        "def f(a: Below, b: Below) -> bool:\n    return a == b",
    ] {
        assert_eq!(identity_equal_in(body), Vec::<String>::new(), "{body}");
    }
}
