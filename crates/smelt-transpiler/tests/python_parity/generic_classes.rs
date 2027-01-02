//! Classes and protocols with type parameters.

use super::class_methods_across_modules::verified_modules;
use crate::common::{TestResult, ensure, generated_fn, smelt, utf8_path};
use crate::{python_fixtures, verified_program, verified_source};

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

/// What a class takes from a generic base is typed in the class itself.
///
/// Rule: `class IntBox(Box[int])` calling `super().put(n)` has its own copy of
/// `Box[T].put`, and every `T` in it is the `int` of `IntBox`. It was filed with
/// the base's `T`, which the class does not declare, so what reads the program
/// saw values of no known type. The constructor of a dataclass `Count(Box[int])`
/// likewise takes the base's `value: T` as an `int`.
#[test]
fn what_a_generic_base_gives_has_the_types_of_the_class() -> TestResult {
    for name in ["generic_class_members", "dataclass_equality_by_class"] {
        let fixture = utf8_path(&python_fixtures()?.join(format!("{name}.py")))?;
        let text = smelt(&["typedness-report", &fixture, "--format", "json"])?;
        let report: serde_json::Value = serde_json::from_str(&text)?;
        for kind in ["values", "reads", "calls"] {
            let erased = report
                .pointer(&format!("/total/{kind}/erased"))
                .and_then(serde_json::Value::as_u64);
            ensure(
                erased == Some(0),
                format!("{name}: {kind} without a static type: {erased:?}"),
            )?;
        }
    }
    Ok(())
}

/// Behaviour, against `CPython`: a class method and an override of a generic
/// class, called on the class and on an instance held at it, in a class that
/// fixes the type parameter.
/// Types: the copy in that class takes the type it fixes.
#[test]
fn classes_that_fix_a_type_parameter() -> TestResult {
    let program = verified_program("classes_that_fix_a_type_parameter")?;
    ensure(
        program.contains("fn of(x: SmeltPyInt) -> Seq<SmeltPyInt>") && program.contains("fn of<T"),
        format!("`of` is not typed in:\n{program}"),
    )
}

/// The same for a class method another module writes.
#[test]
fn class_methods_at_type_arguments() -> TestResult {
    verified_modules("class_methods_at_type_arguments")
}

/// Behaviour, against `CPython`: `==` of two values of a type parameter, alone and in
/// containers, and the searches of a list for one.
///
/// Type preservation: where the bodies ask no more of them, the program has no untyped
/// value.
#[test]
fn type_parameters_compared() -> TestResult {
    let program = verified_program("type_parameters_compared")?;
    for runtime in ["enum SmeltPyValue", "enum SmeltUnknown"] {
        ensure(
            !program.contains(runtime),
            format!("comparing two values of a type parameter takes `{runtime}`"),
        )?;
    }
    ensure(
        program.contains("<T: Clone + Default + PartialEq + "),
        "a type parameter does not say that its values have a `==`",
    )
}

/// Behaviour, against `CPython`: a container finds the same object without asking an
/// `__eq__` that denies it, and `==` asks the left value.
#[test]
fn type_parameters_compared_by_identity_first() -> TestResult {
    verified_program("type_parameters_compared_by_identity_first").map(drop)
}

/// Behaviour, against `CPython`: a container finds the same `nan`.
#[test]
fn type_parameters_that_are_nan() -> TestResult {
    verified_program("type_parameters_that_are_nan").map(drop)
}

/// Behaviour, against `CPython`: a list and a tuple with the same `nan` are equal, where
/// the generic body compares only values.
#[test]
fn type_parameters_that_hold_nan() -> TestResult {
    verified_program("type_parameters_that_hold_nan").map(drop)
}

/// Behaviour, against `CPython`: tuples of seven to twelve items that hold a type
/// parameter, written and compared.
///
/// Type preservation: they are as typed as the short ones.
#[test]
fn long_tuples_of_type_parameters() -> TestResult {
    let program = verified_program("long_tuples_of_type_parameters")?;
    ensure(
        !program.contains("enum SmeltPyValue") && !program.contains("enum SmeltUnknown"),
        "a long tuple of a type parameter takes the untyped runtime",
    )
}
