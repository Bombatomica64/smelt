//! The type arguments of generic class instances
//! (`lowering/class_type_params.rs`).
use super::*;

/// The declarations every value below is built from.
const DECLARATIONS: &str = py!(r#"
from dataclasses import dataclass
from typing import Any, Generic, TypeVar

T = TypeVar("T")
U = TypeVar("U")

class Box(Generic[T]):
    def __init__(self, value: T) -> None:
        self.value = value

    def get(self) -> T:
        return self.value

    def paired(self, other: U) -> "Pair[T, U]":
        return Pair(self.value, other)

@dataclass
class Pair(Generic[T, U]):
    left: T
    right: U

class Named(Box[T]):
    def label(self) -> str:
        return "named"

class Swapped(Pair[U, T]):
    pass

class Ints(Named[int]):
    pass

class Stack(Generic[T]):
    def __init__(self) -> None:
        self.items: list[T] = []

def wrapped(value: T) -> Box[T]:
    kept = Box(value)
    return kept

"#);

/// The type of the variable `result` after `result = <value>`.
fn type_of(value: &str) -> Result<String, String> {
    let source = format!("{DECLARATIONS}\ndef run() -> None:\n    result = {value}\n");
    let mut ctx = HirCtx::new();
    lower_module(&source, &mut ctx)?;
    local_type(&ctx, "run", "result")
}

/// The type of the local `name` of `function`, as the HIR dump spells it.
fn local_type(ctx: &HirCtx, function: &str, name: &str) -> Result<String, String> {
    let body_id = function_named(ctx, function)?
        .body
        .ok_or("expected a body")?;
    let local = body(ctx, body_id)?
        .locals
        .iter()
        .find(|local| {
            local
                .name
                .is_some_and(|symbol_id| symbol(ctx, symbol_id).ok() == Some(name))
        })
        .ok_or_else(|| format!("expected the local `{name}`"))?;
    Ok(smelt_hir::type_display(&ctx.krate, local.ty))
}

/// A construction has the class's type arguments: from the constructor's
/// arguments, or from the brackets.
#[test]
fn a_construction_solves_the_type_arguments() -> TestResult {
    for (value, expected) in [
        ("Box(1)", "Box<PyInt>"),
        ("Box(\"a\")", "Box<PyStr>"),
        ("Box([1.5])", "Box<List<Float>>"),
        ("Pair(1, \"a\")", "Pair<PyInt, PyStr>"),
        ("Stack[str]()", "Stack<PyStr>"),
        ("Box(Box(1))", "Box<Box<PyInt>>"),
    ] {
        ensure_eq(&type_of(value)?, &expected.to_owned(), value)?;
    }
    Ok(())
}

/// A member has the type its class gives it at the receiver's arguments, also
/// through a subclass that passes them on, swaps them or fixes them.
#[test]
fn a_member_is_seen_from_its_receiver() -> TestResult {
    for (value, expected) in [
        ("Box(1).value", "PyInt"),
        ("Box(\"a\").get()", "PyStr"),
        ("Named(1.5).get()", "Float"),
        ("Ints(3).value", "PyInt"),
        ("Swapped(1, \"a\").left", "PyInt"),
        ("Box(1).paired(\"a\").right", "PyStr"),
    ] {
        ensure_eq(&type_of(value)?, &expected.to_owned(), value)?;
    }
    Ok(())
}

/// A generic function that names its type parameter as the class does still
/// binds the class's parameter: `Box(value)` is a `Box[T]`, not a box of a
/// value of no static type.
#[test]
fn a_parameter_of_the_same_name_binds_the_class_parameter() -> TestResult {
    let mut ctx = HirCtx::new();
    lower_module(DECLARATIONS, &mut ctx)?;
    ensure_eq(
        &local_type(&ctx, "wrapped", "kept")?,
        &"Box<T>".to_owned(),
        "`Box(value)` in `wrapped`",
    )
}
