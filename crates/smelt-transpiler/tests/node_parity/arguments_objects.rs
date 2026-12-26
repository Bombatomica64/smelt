//! Functions that read `arguments`, and functions that count what they were
//! given.

use crate::common::{TestResult, ensure};
use crate::{verified_program, verify_node_parity_with};

/// A function that reads `arguments` lost its defaults, took `undefined` as an
/// empty string or a zero, and counted its parameters instead of the call's
/// arguments; one in a class, a constructor or a callback was refused.
#[test]
fn every_function_has_the_arguments_it_was_called_with() -> TestResult {
    verify_node_parity_with(
        "arguments_list",
        &[
            "functions.ts",
            "object_methods.ts",
            "class_methods.ts",
            "constructors.ts",
            "function_expressions.ts",
            "counted_expressions.ts",
            "receivers.ts",
            "nested_arrows.ts",
            "erased_adapters.ts",
            "values.ts",
            "array_like.ts",
        ],
    )
}

/// `t(1)` and `t(1, undefined)` pass one and two arguments to a tuple of an
/// optional element, through a stored function and a generic one too. A generic
/// function counts them at the list each call takes its `...args: A` at, and has
/// a body with typed parameters for it.
#[test]
fn an_optional_argument_is_counted_when_it_is_given() -> TestResult {
    let program = verified_program(
        "counted_arguments",
        &[
            "optional_tuples.ts",
            "overloaded_tuples.ts",
            "type_parameters.ts",
            "forwarded_type_parameters.ts",
            "forwarders.ts",
            "erased_methods.ts",
            "replaced_functions.ts",
        ],
    )?;
    for signature in [
        "fn t(args: SmeltList<Option<SmeltUnion",
        "fn count_at_0(f_1: ::std::rc::Rc<dyn Fn(SmeltList<Option<SmeltUnion",
        "fn outer_at_0(g: ::std::rc::Rc<dyn Fn(SmeltList<Option<SmeltUnion",
        "fn partial_at_0(fn_: ::std::rc::Rc<dyn Fn(f64, SmeltList<Option<SmeltUnion",
        "fn emitter_at_0(fn_: ::std::rc::Rc<dyn Fn(JsString, f64) -> JsString>)",
    ] {
        ensure(
            program.contains(signature),
            format!("no `{signature}` in:\n{program}"),
        )?;
    }
    Ok(())
}

/// Spreads, `Reflect`, rest callbacks, patterns with defaults and generators
/// give each parameter the argument JavaScript would, evaluated once and in
/// source order; an overload has a body for each number of arguments.
#[test]
fn a_parameter_takes_the_argument_supplied_for_it() -> TestResult {
    let program = verified_program(
        "supplied_arguments",
        &[
            "overloads.ts",
            "tuple_spreads.ts",
            "list_spreads.ts",
            "string_spreads.ts",
            "surplus_spreads.ts",
            "rest_callbacks.ts",
            "constructor_spreads.ts",
            "reflect_apply.ts",
            "reflect_construct.ts",
            "lengths.ts",
            "pattern_defaults.ts",
            "nested_pattern_defaults.ts",
            "patterns.ts",
            "argument_order.ts",
            "generator_defaults.ts",
            "throwing_defaults.ts",
            "rests.ts",
            "defaults.ts",
            "curried.ts",
            "undefined_defaults.ts",
            "overriding_rests.ts",
            "overload_defaults.ts",
        ],
    )?;
    for signature in [
        "fn sum_at_1(d_1: SmeltList<f64>, fn_: Option<::std::rc::Rc<dyn Fn(f64, f64) -> f64>>) -> f64",
        "fn sum_at_2(d_1: SmeltList<f64>, fn_: ::std::rc::Rc<dyn Fn(f64, f64) -> f64>) -> f64",
        "fn two(a_1: JsString, b: Option<f64>, c: Option<f64>) -> JsString",
        "-> SmeltGenerator<f64, JsString, SmeltUnknown>",
        "fn area_overload_0(w: f64) -> JsString",
    ] {
        ensure(
            program.contains(signature),
            format!("no `{signature}` in:\n{program}"),
        )?;
    }
    Ok(())
}
