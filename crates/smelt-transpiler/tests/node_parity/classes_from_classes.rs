//! Classes that extend a class their function is given, or one evaluated less often
//! than they are.

use crate::common::{TestResult, ensure, generated_fn};
use crate::{verified_program, verify_node_parity_with};

/// Behaviour: a function that extends the class it is given makes, for each class,
/// one with the members, the statics and the constructor of that class, another one
/// at each call.
///
/// Type preservation: each class the function is given has a type of its own.
#[test]
fn a_function_extends_the_class_it_is_given() -> TestResult {
    let program = verified_program("classes_made_from_known_classes", &[])?;
    ensure(
        program.contains("struct Tagged(") && program.contains("struct TaggedSmelt"),
        format!("the two classes of `Tagged` are not two types in:\n{program}"),
    )
}

/// Behaviour: the function may be given a class that another function declares, or
/// one of the runtime.
///
/// Type preservation: the class it makes is a type, whose field is a number.
#[test]
fn a_function_extends_a_local_class() -> TestResult {
    let program = verified_program("classes_made_from_local_classes", &[])?;
    ensure(
        program.contains("code: f64,"),
        format!("the class of `Coded` has no number `code` in:\n{program}"),
    )
}

/// Behaviour: what the function declares may have the name of the class it is given.
#[test]
fn a_function_declares_the_name_of_its_class() -> TestResult {
    verify_node_parity_with("classes_made_from_classes_of_shared_names", &[])
}

/// Behaviour: the function, the class it is given and the class that extends the
/// result may be in different modules.
#[test]
fn a_function_of_another_module_extends_a_class() -> TestResult {
    verify_node_parity_with("classes_made_in_another_module", &["lib.ts"])
}

/// Behaviour: a class made at each evaluation reads the statics of the class it
/// extends, changes only its own, and is another class than that of the evaluation
/// before.
///
/// Type preservation: the statics of the base are fields of a type.
#[test]
fn each_evaluation_inherits_statics() -> TestResult {
    let program = verified_program("statics_inherited_by_each_evaluation", &[])?;
    ensure(
        program.contains("struct Log__smelt_staticsInner"),
        format!("the statics of `Log` have no type in:\n{program}"),
    )
}

/// Behaviour: that holds for a base of another module, with static getters and
/// setters, and for the class held as `any`.
#[test]
fn each_evaluation_inherits_statics_of_another_module() -> TestResult {
    verify_node_parity_with("statics_inherited_across_modules", &["base.ts"])
}

/// Behaviour: a `const` that holds the class a call makes is that class in every
/// function, beside a type of the same name, and prints as it.
///
/// Type preservation: a function reads the field of its instances as a number.
#[test]
fn a_constant_holds_the_class_a_call_makes() -> TestResult {
    let program = verified_program("classes_held_by_constants", &[])?;
    ensure(
        generated_fn(&program, "later")?.contains("-> f64"),
        format!("`later` answers no number in:\n{program}"),
    )
}

/// Behaviour: the name of a class expression is bound inside the class only: a
/// `const` or type of that name around it keeps its own meaning. A made class
/// fills a slot of a constructor type in a list, a tuple and beside a spread.
///
/// Type preservation: a function constructs the class the `const` holds.
#[test]
fn a_constant_has_the_name_of_its_class() -> TestResult {
    let program = verified_program("constants_named_as_their_class", &[])?;
    let area = generated_fn(&program, "area")?;
    ensure(
        area.contains("SMELT_GLOBAL_BOX") && !area.contains("SmeltUnknown"),
        format!("`area` does not construct the class `Box` holds in:\n{area}"),
    )
}

/// Behaviour: an argument that says the class by a call runs at its place among the
/// others, at each call of the function.
///
/// Type preservation: the function is one copy, however the class is said.
#[test]
fn an_argument_that_says_the_class_runs() -> TestResult {
    let program = verified_program("classes_given_by_calls", &[])?;
    let copies = program.matches("fn tagged_point").count();
    ensure(
        copies == 1,
        format!("{copies} copies of `Tagged` for `Point` in:\n{program}"),
    )
}

/// Behaviour: a static field of a class made at each evaluation is what its name
/// reads and writes, typed and through `any`, and not the accessor it inherits.
///
/// The value of the class then has nothing of that accessor.
#[test]
fn a_static_field_stands_in_front_of_an_accessor() -> TestResult {
    let program = verified_program("statics_over_inherited_accessors", &[])?;
    let hides = (program.split("__smelt_static_get").skip(1)).all(|hook| {
        let arms = hook.split("=> SmeltUnknown::Undefined").next();
        arms.is_some_and(|own| own.matches("\"label\" =>").count() <= 1)
    });
    ensure(
        hides && program.contains("__smelt_static_get"),
        format!("a class has the field and the accessor it hides in:\n{program}"),
    )
}

/// Behaviour: the class made of a generic class is as generic as that one.
///
/// Type preservation: its fields have the types of the arguments, so that a function
/// of the base class reads a number from it.
#[test]
fn a_function_extends_a_generic_class() -> TestResult {
    let program = verified_program("classes_made_from_generic_classes", &[])?;
    ensure(
        program.contains("first::<f64>(") || program.contains("number: f64"),
        format!("the first of the pair is no number in:\n{program}"),
    )
}

/// Behaviour: a function that answers the one that makes the class runs once, at its
/// own call, and the class reads what it holds.
#[test]
fn an_answered_function_extends_the_class_it_is_given() -> TestResult {
    verify_node_parity_with("classes_made_by_answered_functions", &[])
}

/// Behaviour: a class that extends the one a copy makes is given to the next copy.
#[test]
fn a_function_extends_a_class_made_by_it() -> TestResult {
    verify_node_parity_with("classes_made_from_made_subclasses", &[])
}

/// How often `program` declares a function whose name starts with one of `names`.
fn declared(program: &str, names: &[&str]) -> usize {
    (names.iter())
        .map(|name| program.matches(&format!("fn {name}")).count())
        .sum()
}

/// Behaviour: a call that may give one of several classes extends the one it gives: an
/// item of a list, what a condition, a variable or a parameter holds, a value nothing
/// is known of. No class at all throws what Node throws, where the class is made.
///
/// Type preservation: a call that says its class still calls the copy for it, and each
/// class has one copy.
#[test]
fn a_function_chooses_the_class_it_is_given() -> TestResult {
    let program = verified_program("classes_chosen_when_it_runs", &["mixins.ts"])?;
    let copies = declared(&program, &["tagged_", "loud_", "twice_", "maybe_"]);
    ensure(
        copies == 12 && generated_fn(&program, "tagged_a")?.contains("Tagged__smelt_statics"),
        format!("{copies} copies, not one for each class, in:\n{program}"),
    )
}

/// Behaviour: the class may be one that such a function made itself, from a list of
/// them, and each is another class.
///
/// Each function has one copy for each class it can be given, and no more.
#[test]
fn a_function_chooses_among_made_classes() -> TestResult {
    let program = verified_program("classes_chosen_among_made_classes", &[])?;
    let copies = declared(&program, &["m_", "n_"]);
    ensure(
        copies == 7,
        format!("{copies} copies, not one for each class, in:\n{program}"),
    )
}

/// Behaviour: a function that another one answers chooses too, and that one runs once
/// for all the classes its answer is given.
#[test]
fn an_answered_function_chooses_the_class_it_is_given() -> TestResult {
    verify_node_parity_with("classes_chosen_by_answered_functions", &[])
}

/// Behaviour: each of the classes a function may choose has its statics, evaluated in
/// the order of the calls, and its name.
///
/// Type preservation: the statics of each are fields of a type.
#[test]
fn each_chosen_class_has_its_statics() -> TestResult {
    let program = verified_program("statics_of_chosen_classes", &[])?;
    for copy in ["marked_a", "marked_b"] {
        let made = generated_fn(&program, copy)?;
        ensure(
            made.contains("loud.set(true)") && made.contains("order.set("),
            format!("`{copy}` evaluates no statics in:\n{made}"),
        )?;
    }
    Ok(())
}

/// Behaviour: a class made at each evaluation is still that class in a variable, a list
/// or a parameter of a constructor type, whatever arguments the type says.
///
/// Lifetime, on the same source: the identity such a function shares does not hold the
/// class value, which holds its constructor and so the identity: nothing would free the
/// class of an evaluation.
#[test]
fn an_evaluated_class_is_itself_at_a_constructor_type() -> TestResult {
    let program = verified_program("evaluated_classes_at_constructor_slots", &[])?;
    let holds =
        |line: &str| line.contains("smelt_class_identity(") && line.contains("__smelt_class_frame");
    ensure(
        program.contains("smelt_made_class_identity(&") && !program.lines().any(holds),
        "the identity of a made class holds its class value",
    )
}

/// Behaviour: an object may have a class that `Object.defineProperty` gave it, and the
/// function still extends that one.
#[test]
fn a_function_chooses_a_class_of_a_defined_property() -> TestResult {
    verify_node_parity_with("classes_chosen_from_defined_properties", &[])
}
