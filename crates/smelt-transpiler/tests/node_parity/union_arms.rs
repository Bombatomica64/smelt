//! A value of one union in a slot of another.

use crate::common::{TestResult, ensure, ensure_stores, generated_fn, generated_method};
use crate::{build_fixture, run_in_zone, verified_program};

/// Behaviour, against Node: an object enters the arm of another union that
/// TypeScript assigns it to. By the discriminant alone when two arms have the
/// same fields, by the fields when there is none, by the run-time value when
/// one type names several arms; and with the optional field absent where the
/// whole union converts through its run-time value.
///
/// Type preservation: each conversion goes arm by arm between the generated
/// structs, never through the erased carrier, and an arm that
/// enters one of the target's does not throw.
#[test]
fn a_value_enters_the_arm_typescript_assigns_it_to() -> TestResult {
    let program = verified_program("union_arm_by_discriminant", &[])?;
    // Each names an arm that enters one of the target's, as the excluded arm.
    for excluded in [
        r#", "Named")"#,
        r#", "Switch")"#,
        r#", "Half")"#,
        r#", "Metre")"#,
        r#", "Foot")"#,
        r#", "InPx")"#,
        r#", "InEm")"#,
    ] {
        ensure(
            !program.contains(excluded),
            format!("an arm that fits throws, `{excluded}`:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: the object an arm of another union holds is the
/// one that entered it, so a write through the slot reaches the caller, `===`
/// holds, and the object keeps the keys the slot does not declare.
///
/// Type preservation: the two unions' structs share one cell
/// (`structural_views`), so no arm is copied field by field.
#[test]
fn an_object_in_another_unions_arm_is_the_same_object() -> TestResult {
    let program = verified_program("union_arm_keeps_the_object", &[])?;
    ensure(
        !["Round", "Block"].iter().any(|arm| {
            program.contains(&format!("{arm}Inner {{ kind: smelt_struct_value"))
                || program.contains(&format!(
                    "{arm}Shared {{ kind: ::std::cell::Cell::new(smelt_struct_value"
                ))
        }),
        format!("no arm is copied:\n{program}"),
    )
}

/// Behaviour, against Node: an object enters an arm that declares an optional
/// property its type does not as itself, and keeps what is written there.
///
/// Type preservation: its record gets no field for it.
#[test]
fn an_object_enters_an_arm_with_a_property_it_lacks() -> TestResult {
    let program = verified_program("union_arm_lacks_a_property", &[])?;
    ensure_stores(&program, "S1", "k: NOrS, w: JsString,")
}

/// An object that TypeScript assigns to an arm, but that was built with a
/// property of that arm at another type, enters as a copy, as it does alone in a
/// slot of that arm's type: what the callee writes stays in the copy. NOT what
/// Node does (it prints `{"k":"s","w":"a!","extra":4}`).
#[test]
fn an_object_with_a_property_at_another_type_enters_as_a_copy() -> TestResult {
    let (_, project) = build_fixture("union_arm_would_copy", &[])?;
    run_in_zone(
        &project,
        "union_arm_would_copy",
        smelt_stdlib::NODE_PROFILE_TIMEZONE,
        "{\"k\":\"n\",\"v\":1}\n{\"k\":\"s\",\"w\":\"a\",\"extra\":\"x\"}\n",
    )
}

/// Behaviour, against Node: an array literal in a slot whose type has several
/// list arms holds what it was written with, also where the slot's type was
/// computed (an element of a union of tuples). `{ id: 2 }` became `{ id: "2" }`
/// when only the first of the arms was counted.
///
/// Type preservation: the literal's number is written as one.
#[test]
fn an_array_literal_among_list_arms_keeps_its_values() -> TestResult {
    let program = verified_program("array_literal_among_list_arms", &[])?;
    ensure(
        program.contains("(smelt_text!(\"id\").clone(), 2.0)"),
        format!("the number of the literal is not one:\n{program}"),
    )
}

/// Behaviour, against Node: a class body names a class that is declared further
/// down, or its own. `c ? new Step("b") : d ? new Stop() : undefined` there is
/// the object it makes: it was joined at a string, and `new Step("a").next?.name`
/// printed `undefined`. One, two and three such reads follow each other, from
/// either class and from `undefined`.
///
/// Type preservation: the annotation is the union it is after both classes.
#[test]
fn classes_ahead_of_their_declaration() -> TestResult {
    let program = verified_program("classes_ahead", &[])?;
    for name in ["own", "pair", "far", "step"] {
        let text = generated_method(&program, name)?;
        ensure(
            !text.contains("SmeltUnknown"),
            format!("`{name}` answers an erased value:\n{text}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: a generator and an async generator method called
/// through a union of two classes, in one module and across an import cycle that
/// lowers the caller before the classes.
///
/// Type preservation: each class's method is called on its arm.
#[test]
fn generator_methods_of_a_union() -> TestResult {
    let files = ["later.ts", "outcomes.ts", "result.ts"];
    let program = verified_program("union_generators", &files)?;
    let listed = generated_fn(&program, "listed")?;
    ensure(
        listed.contains(".items()") && !listed.contains("into_smelt_unknown"),
        format!("`listed` calls the method of an erased value:\n{listed}"),
    )
}

/// Behaviour, against Node: `"respondWith" in this.#ctx` after a presence test
/// asks the arm the value holds, and a class for its method.
///
/// Type preservation: the optional value is read as present, so the union
/// answers from its arms instead of from an erased copy.
#[test]
fn present_receivers_of_in() -> TestResult {
    let program = verified_program("present_in_receivers", &[])?;
    for name in ["__smelt_get_event", "kind", "has"] {
        let text = generated_method(&program, name)?;
        ensure(
            !text.contains("SmeltUnknown") && !text.contains("smelt_has_property"),
            format!("`{name}` asks an erased value:\n{text}"),
        )?;
    }
    Ok(())
}

/// An interface among the arms of its own list type, or one declared further
/// down, stands beside `null` and `undefined` as any other arm does. Type
/// preservation: the list holds an optional union; before, naming the interface
/// before it was declared erased the list.
#[test]
fn an_interface_is_an_arm_of_its_own_nullable_list() -> TestResult {
    let program = verified_program("recursive_null_unions", &[])?;
    for field in ["items", "later"] {
        ensure(
            program.contains(&format!("    {field}: SmeltList<Option<SmeltUnion")),
            format!("`{field}` is a list of an optional union"),
        )?;
    }
    Ok(())
}

/// An instance whose type is not known enters a union of object types by the methods
/// of its class, its own and the inherited ones, as by its fields.
#[test]
fn class_methods_choose_the_arm() -> TestResult {
    verified_program("class_methods_choose_the_arm", &[]).map(drop)
}
