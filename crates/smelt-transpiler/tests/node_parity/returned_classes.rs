//! Classes declared in a function: each evaluation of the declaration is
//! another class (`decls::evaluation_statics`), wherever its value goes.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: `instanceof`, `constructor`, `===`, `name` and
/// `length` of a class a function returns, by itself or in an object.
///
/// Type preservation, on the same source: an instance is the class's struct,
/// built directly.
#[test]
fn returned_classes_are_one_per_call() -> TestResult {
    let program = verified_program("returned_classes", &[])?;
    ensure(
        program.contains(": Local__smelt_statics = (make)("),
        format!("the returned class is not typed:\n{program}"),
    )
}

/// The class leaves in a list, a `Map`, a variable, an argument, an alias, a
/// `yield`, a conditional and a closure.
#[test]
fn class_values_told_apart() -> TestResult {
    verified_program("class_values_told_apart", &[]).map(drop)
}

/// The class passed, stored and returned where `new (..) => Shape` is
/// expected: with a captured binding, a constructor that throws, one that
/// keeps the caller's list, and an ordinary class beside it.
///
/// Type preservation, on the same source: the slot is a typed function, not
/// an erased value.
#[test]
fn returned_classes_at_constructor_types() -> TestResult {
    let program = verified_program("returned_classes_at_constructor_types", &[])?;
    ensure(
        program.contains("Rc<dyn Fn(f64) -> Shape>, side: f64) -> Shape"),
        format!("the constructor parameter is not typed:\n{program}"),
    )
}

/// `x.constructor` is the class of the call that made `x`: compared, called
/// with `new`, used as a `Map` key, on a subclass and among erased values.
#[test]
fn constructors_of_returned_classes() -> TestResult {
    verified_program("constructors_of_returned_classes", &[]).map(drop)
}

/// The class and its instances through `any` and in erased lists, and a
/// module's class extending one, with static fields and without.
#[test]
fn returned_classes_as_any() -> TestResult {
    verified_program("returned_classes_as_any", &[])?;
    verified_program("returned_plain_classes_as_any", &[]).map(drop)
}

/// A generic class that captures a binding of its function.
#[test]
fn returned_generic_classes() -> TestResult {
    verified_program("returned_generic_classes", &[]).map(drop)
}

/// A class its function only constructs carries nothing per evaluation: no
/// use tells two evaluations apart.
#[test]
fn classes_only_constructed_are_plain() -> TestResult {
    let program = verified_program("classes_only_constructed", &[])?;
    ensure(
        !program.contains("__smelt_statics"),
        format!("a class used only with `new` has a frame:\n{program}"),
    )
}

/// An abstract class made per call, tested with `instanceof` and held where
/// `abstract new () => object` is expected, and one between two classes whose
/// inherited static constructs `this`.
#[test]
fn returned_abstract_classes() -> TestResult {
    verified_program("returned_abstract_classes", &[]).map(drop)
}

/// `globalThis.File = class File extends Blob {..}` in a function: `new File`
/// constructs the class of the last call.
#[test]
fn host_class_replaced_per_call() -> TestResult {
    verified_program("host_class_replaced_per_call", &[]).map(drop)
}

/// The arguments of `new (...args) => Shape` reach the constructor of the class
/// held there by position: with a rest on either side, both or neither,
/// defaults, `any` and `unknown`, for a class made per call, a module's class
/// and a built-in one.
///
/// Type preservation, on the same source: the class builds its struct from
/// numbers, not from erased values.
#[test]
fn arguments_of_classes_at_constructor_types() -> TestResult {
    let program = verified_program("constructor_type_arguments", &[])?;
    ensure(
        program.contains("Rc<dyn Fn(SmeltList<f64>) -> Shape>")
            && program.contains("Rc<dyn Fn(f64, SmeltList<f64>) -> Shape>"),
        format!("the constructor parameters are not typed:\n{program}"),
    )
}

/// `make().length`, `new (make().Box)()` and calls nested in them run `make`
/// once each, for a class held typed and for one held erased.
#[test]
fn class_values_are_evaluated_once() -> TestResult {
    verified_program("class_values_evaluated_once", &[]).map(drop)
}

/// `new C(..)` and `new C(...list)` where `C` is a value: a class with a rest, with
/// an inherited constructor, inside its own body, a plain function, a member and a
/// module's binding. A class expression made per call keeps the name it was given,
/// also where another class has it.
#[test]
fn classes_constructed_through_values() -> TestResult {
    verified_program("classes_constructed_through_values", &[]).map(drop)
}

/// Behaviour, against Node: a class made inside a function is not the class of
/// the same name the module declares, in whichever order the two come.
#[test]
fn inner_classes_named_like_module_classes() -> TestResult {
    verified_program("same_named_inner_classes", &[]).map(drop)
}

/// Behaviour, against Node: a private static of a class made again by each call is
/// that class's own, by its name, by `this` and by a parameter, in methods, in
/// arrows and compound writes; on the class of another call it throws.
#[test]
fn private_statics_are_of_the_class_each_call_makes() -> TestResult {
    verified_program("private_statics_per_evaluation", &[]).map(drop)
}

/// Behaviour, against Node: a static method run on a subclass writes the static of
/// the class it names, and reads what the call that made its class closed over.
#[test]
fn an_inherited_static_method_keeps_the_statics_it_names() -> TestResult {
    verified_program("statics_per_evaluation", &[]).map(drop)
}

/// Behaviour, against Node: a class is given as a value to a function that a static
/// or a field holds, as to any other function. A generic one is constructed there
/// without types, and one made on each call is the one of that call. Neither
/// program compiled. The same call hands an iterable over as one.
#[test]
fn classes_given_to_held_functions() -> TestResult {
    verified_program("classes_given_to_held_functions", &[]).map(drop)
}
