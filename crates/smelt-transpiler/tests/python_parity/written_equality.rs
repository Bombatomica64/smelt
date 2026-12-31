//! `==` by a class's own `__eq__`, keys by its `__hash__`, and tests of the
//! class itself.

use crate::common::{TestResult, ensure, generated_method, smelt, utf8_path};
use crate::{python_fixtures, verified_program};

/// Behaviour, against `CPython`: `==`, `!=`, `in`, `index`, `count`, `remove`
/// and the `==` of lists, tuples, dicts and dataclasses run the `__eq__` the
/// class writes, and take one object for equal to itself in a container.
///
/// Type preservation: two operands of one class compare as `&Self`, and the
/// `__eq__` for any object is gone where nothing can ask it.
#[test]
fn a_written_eq_answers_every_comparison() -> TestResult {
    let program = verified_program("written_equality")?;
    ensure(
        generated_method(&program, "src_smelt_equals")?.starts_with(", other: Point) -> bool"),
        "the operand of `==` lost its class",
    )?;
    ensure(
        !program.contains("other: SmeltPyValue") && !program.contains("other: &SmeltPyValue"),
        "an `__eq__` nothing asks is kept",
    )?;
    verified_program("equality_inside_dataclasses")?;
    verified_program("equality_in_methods").map(drop)
}

/// An `__eq__` that raises does so out of `==`, `in`, `index`, `remove` and
/// the `==` of a container around it, and an `except` there catches it. So does
/// the one `@dataclass` generates when a compared field has no value.
#[test]
fn an_eq_that_raises_is_caught() -> TestResult {
    for name in [
        "equality_that_raises",
        "equality_that_raises_in_containers",
        "equality_of_unset_fields",
    ] {
        verified_program(name)?;
    }
    Ok(())
}

/// The operand of the class below answers first, `NotImplemented` asks the
/// other one, and two that both decline are equal when they are one object.
#[test]
fn a_subclass_answers_first() -> TestResult {
    verified_program("equality_of_subclasses")?;
    verified_program("equality_of_a_second_base")?;
    verified_program("equality_by_exact_class").map(drop)
}

/// An operand that is no instance of a related class: a `str`, `None`, an
/// unrelated class, a member of a union, a value declared `object`.
#[test]
fn an_eq_can_take_another_type_for_equal() -> TestResult {
    for name in [
        "equality_with_other_types",
        "equality_with_none_and_strangers",
        "equality_of_dynamic_values",
        "equality_with_an_object",
    ] {
        verified_program(name)?;
    }
    Ok(())
}

/// Instances as dict keys and set items: by the class's `__hash__` and
/// `__eq__`, by the fields of a frozen dataclass, and by identity. A method that
/// raises does so out of the store and the lookup.
#[test]
fn instances_are_keys_by_their_own_hash() -> TestResult {
    for name in [
        "written_hash",
        "hash_of_subclasses",
        "hash_that_raises",
        "frozen_dataclass_keys",
        "identity_keys",
        "hash_that_raises_for_an_object",
    ] {
        verified_program(name)?;
    }
    Ok(())
}

/// A container takes an item that is the object looked for before it asks
/// `==`, which a dataclass asks of its fields. The right operand is asked first
/// when its class is below the left one's.
#[test]
fn containers_find_an_object_by_identity() -> TestResult {
    for name in [
        "equality_that_denies_itself",
        "dataclass_fields_that_deny_equality",
        "reflected_equality_of_objects",
    ] {
        verified_program(name)?;
    }
    Ok(())
}

/// The `__eq__` of a named tuple, an `IntEnum` or an `Enum` is asked before the builtin
/// type's `==`, which answers what it declines.
#[test]
fn a_written_eq_comes_before_the_builtin_one() -> TestResult {
    verified_program("written_equality_of_builtin_values").map(drop)
}

/// A named tuple and the plain tuple of its fields find each other in a list, a tuple, a
/// set and a dictionary.
#[test]
fn named_tuples_among_plain_tuples() -> TestResult {
    verified_program("named_tuples_among_plain_tuples").map(drop)
}

/// `hash()` gives the number `CPython` does, also where only running tells what
/// the value is.
#[test]
fn hash_of_builtins() -> TestResult {
    verified_program("hash_of_builtins")?;
    verified_program("hash_of_dynamic_values").map(drop)
}

/// `__hash__ = Base.__hash__`, `object.__hash__` or `None`, and the fields
/// `field(hash=..)` puts in the generated one or leaves out.
#[test]
fn hash_by_another_rule() -> TestResult {
    verified_program("hash_of_another_class")?;
    verified_program("hash_of_a_builtin_class")?;
    verified_program("dataclass_field_hash").map(drop)
}

/// `type(x) is C` holds for instances of exactly `C`, and `isinstance` with a
/// tuple for those of every class in it.
#[test]
fn tests_of_an_instances_class() -> TestResult {
    verified_program("exact_class_tests")?;
    verified_program("instance_of_several_classes").map(drop)
}

/// Neither the comparisons nor the hashes cost a value its static type where
/// the source gives it one.
#[test]
fn comparisons_keep_the_types() -> TestResult {
    for name in [
        "written_equality",
        "equality_that_raises",
        "equality_of_unset_fields",
        "written_hash",
        "hash_of_subclasses",
        "frozen_dataclass_keys",
        "identity_keys",
        "hash_of_builtins",
        "instance_of_several_classes",
        "shared_dict_of_optional_key",
    ] {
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
