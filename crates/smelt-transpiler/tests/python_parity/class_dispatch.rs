//! Static and class methods, properties and attributes found by the class of
//! the instance, through a base type and through a protocol.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: a static or class method called through an
/// instance held at a base type is the one of the instance's class, `cls` is
/// the class it was called on, and what it stores is stored there.
#[test]
fn a_class_method_is_of_the_class_called_on() -> TestResult {
    for name in [
        "abstract_class_methods",
        "class_method_through_instance",
        "class_methods_of_a_subclass",
        "class_methods_overridden",
        "cls_of_the_class_called_on",
        "static_methods_by_class",
    ] {
        verified_program(name)?;
    }
    Ok(())
}

/// Behaviour, against `CPython`: a property of a class below answers for an
/// attribute of the base, read and stored through the base type, in the base's
/// methods and in its constructor. One without a setter raises.
#[test]
fn a_property_stands_for_an_attribute_of_a_base() -> TestResult {
    for name in [
        "property_of_a_narrower_type",
        "property_of_a_second_base",
        "property_over_an_unset_attribute",
        "property_stored_by_a_base_constructor",
        "property_with_shared_values",
        "property_without_a_setter",
    ] {
        verified_program(name)?;
    }
    Ok(())
}

/// Type preservation: a subclass of `Box[str]` that has a property for the
/// attribute is constructed from a `str`, not from any value.
#[test]
fn a_property_over_a_generic_attribute_has_the_type_the_class_gives_it() -> TestResult {
    let program = verified_program("property_over_a_generic_attribute")?;
    let (_, words) = program.split_once("impl Words {").unwrap_or_default();
    ensure(
        words.trim_start().starts_with("fn new(item: String)"),
        "the constructor of `Words` takes an erased item",
    )
}

/// Type preservation: the accessors a base gets have the attribute's own type,
/// and an attribute no property stands for stays a plain field.
#[test]
fn only_an_attribute_with_a_property_below_gets_accessors() -> TestResult {
    let program = verified_program("property_over_an_attribute")?;
    ensure(
        program.contains("fn __smelt_get_size_of_Base(&self) -> SmeltPyInt"),
        "the base reads its attribute as a field, or at another type",
    )?;
    let of_dataclass = verified_program("property_over_a_dataclass_field")?;
    ensure(
        of_dataclass.contains("__smelt_get_x_of_Point"),
        "the overridden field has no accessor",
    )?;
    ensure(
        !of_dataclass.contains("__smelt_get_y_of_Point"),
        "a field nothing overrides got an accessor",
    )
}

/// Behaviour, against `CPython`: a protocol reads and stores an attribute that
/// is a property of the class, or that the instance has not got yet, and may
/// ask for a property itself.
#[test]
fn a_protocol_attribute_may_be_a_property() -> TestResult {
    for name in [
        "protocol_attribute_from_a_property",
        "protocol_attribute_stores",
        "protocol_attribute_without_a_value",
        "protocol_properties",
    ] {
        verified_program(name)?;
    }
    Ok(())
}

/// Behaviour, against `CPython`: what an inherited method or property declared
/// `-> Self` returns has the members of the class it was called on.
#[test]
fn self_is_the_class_called_on() -> TestResult {
    verified_program("methods_that_return_self")?;
    verified_program("self_of_nested_classes")?;
    let program = verified_program("self_of_every_kind")?;
    for signature in [
        "fn add(&self, part: String) -> Loud {",
        "fn add(&self, part: String) -> Louder {",
        "fn twin(&self) -> Builder {",
        "fn maybe(&self, flag: bool) -> Option<Builder> {",
        "fn __enter__(&self) -> Loud {",
        "fn make() -> Louder {",
        "fn push(&self, item: T) -> Counted<T> {",
        "fn push(&self, item: SmeltPyInt) -> Ints {",
    ] {
        ensure(
            program.contains(signature),
            format!("an instance returned as `Self` lost its type: no `{signature}`"),
        )?;
    }
    // Only what `__exit__(self, *args: object)` receives are values of no static
    // type: three `None`, or the class, the exception and the traceback.
    let mut script = program
        .split_once("\nfn main() -> Result<(), Box<dyn std::error::Error>> {\n")
        .and_then(|(_, rest)| rest.split("\n}\n").next())
        .ok_or("the script has no `main`")?
        .to_owned();
    for given in [
        "()",
        "__smelt_exit_type",
        "__smelt_exception.clone()",
        "__smelt_exit_traceback",
    ] {
        script = script.replace(&format!("into_py_value({given})"), "");
    }
    ensure(
        !script.contains("into_py_value"),
        "the script passes an instance as a value of no static type",
    )
}

/// Behaviour, against `CPython`: a method of a base calls the override of the
/// instance, whose return type may be narrower and whose parameters wider.
#[test]
fn a_base_method_calls_an_override_of_other_types() -> TestResult {
    verified_program("overrides_of_a_narrower_type")?;
    verified_program("overrides_called_by_a_base")?;
    Ok(())
}

/// Behaviour, against `CPython`: `type(x).__name__` of a class written in
/// another one is `Plain`, of a value typed as the class and of one held as an
/// `object`; `Outer.Plain` is its `__qualname__`.
///
/// Planted defect (2026-12-27, restored after): the whole name, which prints
/// `Outer.Plain` for the `object`.
#[test]
fn names_of_nested_classes() -> TestResult {
    verified_program("names_of_nested_classes")?;
    Ok(())
}

/// `a + b` of values of no static type asks `b.__radd__` first where the class
/// of `b` is below that of `a` and has another one.
#[test]
fn reflected_methods_of_subclasses() -> TestResult {
    verified_program("reflected_methods_of_subclasses").map(drop)
}

/// The default runs even when a field is present. Only an `AttributeError`
/// from the lookup selects it.
#[test]
fn getattr_with_properties() -> TestResult {
    verified_program("getattr_properties").map(drop)
}

/// Construction copies the mapping. Mutations stay local, and an instance
/// keeps its class and dictionary ancestry across an object boundary.
#[test]
fn dictionary_subclasses() -> TestResult {
    verified_program("dict_subclasses").map(drop)
}

/// Check the ancestry paths shared with the `DictBase` proof.
#[test]
fn dictionary_bases() -> TestResult {
    use std::fmt::Write as _;

    let document: serde_json::Value =
        serde_json::from_str(include_str!("../../../../proofs/cases/dict_base.json"))?;
    let cases = document
        .get("cases")
        .and_then(serde_json::Value::as_array)
        .ok_or("missing classes")?;
    let mut source = String::new();
    let mut expected = String::new();
    for (index, case) in cases.iter().enumerate() {
        let mut parent = case["root"].as_str().ok_or("missing base")?.to_owned();
        for level in 0..case["depth"].as_u64().ok_or("missing depth")? {
            let name = format!("Child{index}_{level}");
            writeln!(source, "class {name}({parent}):\n    pass")?;
            parent = name;
        }
        writeln!(source, "print(isinstance({parent}(), dict))")?;
        expected.push_str(if case["answer"] == true {
            "True\n"
        } else {
            "False\n"
        });
    }
    crate::verified_source("dictionary_bases", &source, &expected).map(drop)
}
