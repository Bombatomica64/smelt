//! The classes of the built-in modules, by whatever name an import gives them.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: a class of a built-in module read off its namespace
/// or under another name is that class: constructed, asked for with
/// `instanceof`, and its statics called.
///
/// Type preservation, on the same source: the values are of the class.
#[test]
fn host_classes() -> TestResult {
    let program = verified_program("host_classes", &[])?;
    ensure(
        program.matches("= SmeltEventEmitter::new();").count() == 2
            && program.contains(": SmeltUrl = "),
        format!("a class of a built-in module is not itself:\n{program}"),
    )
}

/// Behaviour, against Node: the `name` of a built-in constructor, read off the
/// constructor or off what holds it, is a text.
#[test]
fn built_in_constructor_names() -> TestResult {
    let program = verified_program("built_in_constructor_names", &[])?;
    ensure(
        program.contains(".name())"),
        format!("the name of a constructor is not read off its type:\n{program}"),
    )
}

/// Behaviour, against Node: a class or an enum declared in a function or a block
/// has a built-in's name there and only there. Outside it the name is the
/// built-in, in the same module and next to an import of a class of that name.
///
/// Type preservation, on the same source: what is built outside is the runtime's.
#[test]
fn local_built_in_names() -> TestResult {
    let program = verified_program("local_built_in_names", &["shapes.ts"])?;
    ensure(
        program.contains("let url: SmeltUrl;")
            && program.contains("let counts: SmeltJsMap<JsString, f64>;"),
        format!("a built-in is not itself beside a local class of its name:\n{program}"),
    )
}

/// Behaviour, against Node: a quote in a regular expression and one in a `${..}`
/// open no text, so what follows is no decorator and the build needs no `tsc`.
#[test]
fn quotes_in_patterns() -> TestResult {
    verified_program("quotes_in_patterns", &[]).map(drop)
}

/// Behaviour, against Node: a class field holds an instance of each built-in
/// class, given by its initializer or by the constructor, in a base class and in
/// the one that extends it, and each instance of the class has its own.
///
/// Type preservation, on the same source: the field is of the class.
#[test]
fn host_class_fields() -> TestResult {
    let program = verified_program("host_class_fields", &[])?;
    ensure(
        program.contains("struct Derived {\n    u: SmeltUrl,\n    v: SmeltUrl,"),
        format!("a field is not of its built-in class:\n{program}"),
    )
}

/// Behaviour, against Node: `Response.json`, `Response.redirect` and
/// `Response.error`, what each refuses, and the `type`, `url` and `redirected` of a
/// response, read at its type, as `any` and through `?.`. The headers of a redirect
/// and of an error refuse a change. Cookies are joined with `; `.
#[test]
fn responses_made_by_static_members() -> TestResult {
    verified_program("responses_made_by_static_members", &[]).map(drop)
}

/// Behaviour, against Node: a spread, `Array.from`, a pattern and an `Iterable`
/// parameter take the entries of headers, of a query and of a form. `Array.from` gave
/// `[]` and a spread threw. A header's value may be of any type.
///
/// Type preservation, on the same source: the entries are pairs of texts.
#[test]
fn headers_queries_and_forms_iterated() -> TestResult {
    let program = verified_program("headers_queries_and_forms_iterated", &[])?;
    ensure(
        !program.contains("smelt_untyped_items(smelt_not_null("),
        format!("the entries are read from an erased value:\n{program}"),
    )
}

/// Behaviour, against Node: reading the body of a response that is there takes the
/// turn of an `await`, so what follows the call runs first.
#[test]
fn bodies_read_a_turn_later() -> TestResult {
    verified_program("bodies_read_a_turn_later", &[]).map(drop)
}
