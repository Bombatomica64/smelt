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
