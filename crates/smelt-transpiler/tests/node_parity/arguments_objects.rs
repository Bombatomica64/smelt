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

/// A record whose member takes `...args: A` keeps `A` as its own type
/// parameter, the tuple of the arguments, when every use of the record says
/// which; a record that holds another passes its own on, and so does a generic
/// function that hands its callback to another. A list some use leaves open has
/// the arguments packed.
#[test]
fn a_record_keeps_the_argument_list_of_its_members() -> TestResult {
    let program = verified_program(
        "argument_list_records",
        &[
            "handles.ts",
            "relays.ts",
            "nested.ts",
            "forwarders.ts",
            "open_lists.ts",
            "erased_views.ts",
            "unnamed_lists.ts",
            "unnamed_rests.ts",
            "any_lists.ts",
        ],
    )?;
    for signature in [
        "    call: ::std::rc::Rc<dyn Fn(A) -> ()>,",
        "    send: ::std::rc::Rc<dyn Fn(A) -> JsString>,",
        "    alter: ::std::rc::Rc<dyn Fn(JsString, A) -> JsString>,",
        "    first: Sender<A>,",
        "let first: Sender<(f64,)>;",
        "(cb: ::std::rc::Rc<dyn Fn(A) -> ()>) -> Handle<A> {",
        "(f: ::std::rc::Rc<dyn Fn(A) -> JsString>) -> Pair<A> {",
        "(f: ::std::rc::Rc<dyn Fn(A) -> JsString>) -> ::std::rc::Rc<dyn Fn(A) -> JsString> {",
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
            "function_rests.ts",
            "getter_receivers.ts",
            "tuple_counts.ts",
            "optional_calls.ts",
            "list_records.ts",
            "list_index_records.ts",
            "joined_lists.ts",
            "answered_functions.ts",
            "generator_patterns.ts",
        ],
    )?;
    for signature in [
        "fn sum_at_1(d: SmeltList<f64>, fn_: Option<::std::rc::Rc<dyn Fn(f64, f64) -> f64>>) -> f64",
        "fn sum_at_2(d: SmeltList<f64>, fn_: ::std::rc::Rc<dyn Fn(f64, f64) -> f64>) -> f64",
        "fn two(a: &JsString, b: Option<f64>, c: Option<f64>) -> JsString",
        "-> SmeltGenerator<f64, JsString, SmeltUnknown>",
        "fn area_overload_0(w_1: f64) -> JsString",
    ] {
        ensure(
            program.contains(signature),
            format!("no `{signature}` in:\n{program}"),
        )?;
    }
    Ok(())
}

/// `Object.assign`, a computed key on an `any`, a literal and a descriptor store
/// a function that no statement names the field of. The call then finds it, and
/// `name` and `length` are its own. A field that nothing of this gets to keeps
/// the plain call.
#[test]
fn a_function_stored_without_types_is_the_one_called() -> TestResult {
    let program = verified_program(
        "functions_stored_without_types",
        &[
            "assigned.ts",
            "computed.ts",
            "statics.ts",
            "literals.ts",
            "defined.ts",
            "copied.ts",
            "known.ts",
        ],
    )?;
    for text in [
        "fn closed(field: &Closed) -> ",
        "({ let smelt_field = field.0.borrow().murmur.clone(); smelt_field })(smelt_text!(\"a\").clone(), None);",
    ] {
        ensure(
            program.contains(text),
            format!("no `{text}` in:\n{program}"),
        )?;
    }
    Ok(())
}

/// A call through the base class gives an override with a rest list, or one that
/// reads `arguments`, the arguments the call has: also for an async method, a
/// generator, a generic method, a base of another module, and in a `try`.
#[test]
fn an_override_counts_the_arguments_of_a_call_through_its_base() -> TestResult {
    let program = verified_program(
        "overrides_that_count",
        &[
            "methods.ts",
            "generic_methods.ts",
            "imported_bases.ts",
            "imported_async.ts",
            "counted_base.ts",
            "plain_base.ts",
            "caught.ts",
        ],
    )?;
    for signature in [
        "fn __smelt_say_given_1(&self, text: JsString) -> JsString",
        "fn __smelt_later_given_1(&self, text: JsString) -> SmeltFuture<JsString>",
        "fn say(&self, text: JsString, times: Option<f64>) -> JsString",
    ] {
        ensure(
            program.contains(signature),
            format!("no `{signature}` in:\n{program}"),
        )?;
    }
    Ok(())
}
