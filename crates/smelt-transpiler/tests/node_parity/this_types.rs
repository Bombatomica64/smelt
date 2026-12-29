//! `this` as a type: the receiver's own type, not the class that declares the
//! member.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Runs `fixture` against Node and checks that its program holds every one of
/// `typed`.
fn verified_with(fixture: &str, typed: &[&str]) -> TestResult {
    verified_modules_with(fixture, &[], typed)
}

/// [`verified_with`] for a fixture that imports `modules`.
fn verified_modules_with(fixture: &str, modules: &[&str], typed: &[&str]) -> TestResult {
    let program = verified_program(fixture, modules)?;
    for expected in typed {
        ensure(
            program.contains(expected),
            format!("expected `{expected}` in the generated program:\n{program}"),
        )?;
    }
    Ok(())
}

/// A chain that starts on a subclass and passes through inherited methods
/// reaches the subclass's own methods, on one object.
#[test]
fn a_fluent_chain_stays_at_the_receivers_type() -> TestResult {
    verified_with("this_fluent_chains", &[": Gen<f64> = ", ": Paged = "])
}

/// `this` as a parameter, a property, a list element, a nullable result and the
/// value of a promise.
#[test]
fn this_is_the_receivers_type_in_every_position() -> TestResult {
    verified_with(
        "this_type_positions",
        &[": Tagged = ", ": Named<JsString> = "],
    )
}

/// The receiver is held at the base type and the object is of a subclass that
/// overrides the method.
#[test]
fn an_override_runs_and_answers_the_same_object() -> TestResult {
    verified_with(
        "this_through_a_base_type",
        &[
            "static SMELT_GLOBAL_SECURE_0: ::std::cell::RefCell<Secure>",
            "fn on(&self, name: JsString) -> Secure {",
        ],
    )
}

/// No annotation: some paths return `this`, the others `null`, a string or
/// `undefined`.
#[test]
fn an_inferred_result_with_this_on_some_paths() -> TestResult {
    verified_with("this_inferred_results", &[])
}

/// A generic class used at two type arguments, and a generic subclass.
#[test]
fn a_generic_receiver_keeps_its_type_arguments() -> TestResult {
    verified_with(
        "this_generic_classes",
        &[": Box_<f64> = ", ": Big<JsString> = "],
    )
}

/// `this is Sub`, `asserts this is Sub`, and a subclass of `Error`.
#[test]
fn a_predicate_on_this_narrows_the_receiver() -> TestResult {
    verified_with("this_type_predicates", &[": Round = ", ": Fatal = "])
}

/// The same views written without `this`: main printed a wrong value or did not
/// compile them.
#[test]
fn a_covariant_override_of_a_generic_class() -> TestResult {
    verified_with("covariant_generic_overrides", &[])
}

/// The base class, the subclass and the caller are in three modules.
#[test]
fn this_across_modules() -> TestResult {
    verified_modules_with(
        "this_across_modules",
        &["query.ts", "select.ts"],
        &[": Paged = "],
    )
}

/// Behaviour, against Node: `this` compared, tested, printed, turned into text
/// and looked up, in a method, a getter and a closure inside a method.
///
/// Type preservation, on the same source: a method takes `&self` or `&mut self`,
/// so what only looks at `this` takes `self`, not a reference to it.
#[test]
fn this_where_it_is_only_looked_at() -> TestResult {
    let program = verified_program("receiver_looks", &[])?;
    ensure(
        !program.contains("SmeltInspect::smelt_console_text(&self)"),
        format!("a reference to the receiver's reference:\n{program}"),
    )
}
