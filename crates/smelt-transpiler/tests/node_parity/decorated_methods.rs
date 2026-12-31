//! Method decorators, called where the class is evaluated.
//!
//! Node does not run decorator syntax. Beside each `<name>.ts` stands
//! `<name>.mjs`, what `tsc --target es2022` makes of it: Node runs that one.

use std::fs;

use crate::common::{TestResult, ensure, ensure_node_agrees, workspace_root};
use crate::{build_fixture, run_in_zone, verified_program};

/// The generated sources of fixture `name` and its `modules`, whose output is
/// checked against its golden, and the golden against Node.
pub(super) fn verified_decorators(name: &str, modules: &[&str]) -> TestResult<String> {
    let fixtures = workspace_root()?.join("crates/smelt-transpiler/tests/fixtures/node-parity");
    let expected = fs::read_to_string(fixtures.join(format!("{name}.stdout")))?;
    let mut compiled = vec![(
        "main.mjs".to_owned(),
        fs::read_to_string(fixtures.join(format!("{name}.mjs")))?,
    )];
    for module in modules {
        let file = module.replace(".ts", ".mjs");
        let text = fs::read_to_string(fixtures.join(name).join(&file))?;
        compiled.push((file, text));
    }
    let sources: Vec<(&str, &str)> = compiled
        .iter()
        .map(|(file, text)| (file.as_str(), text.as_str()))
        .collect();
    ensure_node_agrees(&sources, "main.mjs", &expected, name)?;
    let (_, project) = build_fixture(name, modules)?;
    let zone = smelt_stdlib::NODE_PROFILE_TIMEZONE;
    run_in_zone(&project, name, zone, &expected)?;
    Ok(fs::read_dir(project.path().join("dist/src"))?
        .map(|entry| fs::read_to_string(entry?.path()))
        .collect::<Result<Vec<_>, _>>()?
        .join("\n"))
}

/// Decorator expressions run as they stand, their calls from the last to the
/// first, before the static blocks; each replacement keeps its own count.
#[test]
fn decorators_are_called_in_the_order_of_the_specification() -> TestResult {
    verified_decorators("decorated_methods", &[]).map(drop)
}

/// A decorator that returns nothing costs its method nothing: the call goes to
/// the method and to no slot.
#[test]
fn a_method_whose_decorator_returns_nothing_is_called_directly() -> TestResult {
    let program = verified_decorators("decorated_method_notes", &[])?;
    ensure(
        program.contains("= self._undecorated_run"),
        format!("the method is not called directly in:\n{program}"),
    )
}

/// The functions a decorator stores are the methods, called on an instance
/// after the class is evaluated.
#[test]
fn a_route_table_holds_the_decorated_methods() -> TestResult {
    verified_decorators("decorated_route_table", &[]).map(drop)
}

/// `addInitializer`: of a static method with the class, of an instance method
/// with each instance, before its fields, a base class's first.
#[test]
fn an_initializer_runs_with_the_class_or_the_instance() -> TestResult {
    verified_decorators("decorated_initializers", &[]).map(drop)
}

/// Decorators from another module, on every kind of method.
#[test]
fn every_kind_of_method_takes_an_imported_decorator() -> TestResult {
    verified_decorators("decorated_method_kinds", &["tools.ts"]).map(drop)
}

/// One table for two classes, a decorator that returns a method or nothing,
/// and `context.access.get`.
#[test]
fn two_classes_register_in_one_table() -> TestResult {
    verified_decorators("decorated_registries", &[]).map(drop)
}

/// A replacement declared as a function in the decorator.
#[test]
fn a_decorator_returns_a_function_it_declares() -> TestResult {
    verified_decorators("decorated_method_functions", &[]).map(drop)
}

/// A decorated method writes its instance's fields and answers the instance.
#[test]
fn a_decorated_method_changes_its_own_instance() -> TestResult {
    verified_decorators("decorated_shared_instances", &[]).map(drop)
}

/// Behaviour: the instance a call names reaches the method, whichever it is.
///
/// Type preservation: the slot is a function of the method's own types, and the
/// method takes the instance the call carries, not one made of an erased view.
#[test]
fn a_decorated_method_runs_on_the_instance_of_its_call() -> TestResult {
    let program = verified_decorators("decorated_method_receivers", &[])?;
    ensure(
        program.contains("smelt_frame_this.instance::<Counter>()"),
        format!("the method does not take the instance itself in:\n{program}"),
    )?;
    ensure(
        program.contains("RefCell<::std::rc::Rc<dyn Fn(f64) -> f64>>"),
        format!("no slot has the method's type in:\n{program}"),
    )
}

/// A program with types of its own by the names of the library's contexts, or
/// with such a name in a comment or a text, keeps its own and gets none of the
/// library's.
#[test]
fn a_program_keeps_its_own_decorator_contexts() -> TestResult {
    let program = verified_program("own_decorator_contexts", &["other.ts"])?;
    ensure(
        !program.contains("ClassAccessorDecoratorContext"),
        format!("the library's contexts are in:\n{program}"),
    )
}

/// A decorated method taken as a value keeps the replacement of its own class.
#[test]
fn a_decorated_method_value_is_the_one_its_instance_had() -> TestResult {
    verified_decorators("decorated_overridden_methods", &[]).map(drop)
}
