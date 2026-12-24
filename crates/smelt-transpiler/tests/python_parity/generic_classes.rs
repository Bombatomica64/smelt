//! Classes and protocols with type parameters.

use crate::common::{TestResult, ensure, generated_fn};
use crate::{verified_program, verified_source};

/// Generic classes in values of no static type: an `Any`, and a slot that names
/// the class without its arguments.
const HELD_WITHOUT_ARGUMENTS: &str = r#"from dataclasses import dataclass
from typing import Any, Generic, TypeVar

T = TypeVar("T")


class Plain(Generic[T]):
    def __init__(self, v: T) -> None:
        self.v = v

    def get(self) -> T:
        return self.v


@dataclass
class Data(Generic[T]):
    v: T
    n: int = 0


def held(item: T) -> Any:
    return Data(item)


def bare(plain: Plain) -> None:
    print(plain.v, plain.get())


a: Any = Data([1.5], 1)
b: Any = Data([1.5], 1)
p: Any = Plain(1)
q: Any = Plain(1)
print(a == b, p == q, p == p)
print(held(1) == held(1), held(1) == held(2), held("a") == held("a"), held([1]) == held([1.0]))
bare(Plain(3))
bare(Plain("x"))
"#;

/// A value of a generic class has the type its class gives at its own type
/// arguments, and those come from the constructor's arguments, from the
/// brackets, or from the slot the value goes in.
///
/// Rule: `class Box(Generic[T])` is one Rust struct `Box<T>`. `Box(3)` is a
/// `Box[int]`, so `b.value` is an `int`; a class seen through a subclass keeps
/// what the subclass said of it (`class Ints(Box[int])`). It used to be a class
/// with no arguments, whose `T` members had no type: `Box("a").get().upper()`
/// was refused.
///
/// Requirements: `CPython`'s output; type preservation: the functions below take
/// the struct at its argument, and nothing in them is erased.
#[test]
fn generic_classes() -> TestResult {
    let program = verified_program("generic_classes")?;
    for (function, signature) in [
        ("describe", "Box_<SmeltPyInt>"),
        ("grow", "Box_<SmeltList<String>>"),
        ("shape", "Box_<SmeltPyInt>"),
    ] {
        let body = generated_fn(&program, function)?;
        ensure(
            body.contains(signature)
                && !body.contains("SmeltUnknown")
                && !body.contains("SmeltPyValue"),
            format!("`{function}` takes the class at its type argument:\n{body}"),
        )?;
    }
    Ok(())
}

/// `==` of two instances of a generic class is identity, and of two of a
/// generic dataclass the comparison of their fields, also where the code
/// comparing them knows them only at a type parameter.
#[test]
fn generic_class_equality() -> TestResult {
    verified_program("generic_class_equality").map(drop)
}

/// The same `==`, and the members, of instances held in an `Any` or under the
/// class's bare name.
#[test]
fn generic_classes_held_without_their_arguments() -> TestResult {
    verified_source(
        "generic classes without their arguments",
        HELD_WITHOUT_ARGUMENTS,
        "True False True\nTrue False True True\n3 3\nx x\n",
    )
    .map(drop)
}

/// A class conforms to a protocol at the arguments the slot gives it:
/// `Fixed[int]` is a `Source[int]`, also for the members the protocol takes
/// from another one.
#[test]
fn generic_protocols() -> TestResult {
    let program = verified_program("generic_protocols")?;
    let body = generated_fn(&program, "read")?;
    ensure(
        !body.contains("SmeltUnknown") && !body.contains("SmeltPyValue"),
        format!("the protocol's member keeps its type:\n{body}"),
    )
}

/// What the members of a generic class hold, take and make has the type
/// arguments of the instance, inherited members included.
#[test]
fn the_members_of_a_generic_class_keep_its_type_arguments() -> TestResult {
    verified_program("generic_class_members").map(drop)
}
