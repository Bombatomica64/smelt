//! A type is the declaration it comes from, wherever it is used.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: values of types this module never imports, through a
/// generic function of another module: interfaces, aliases, generic aliases,
/// classes, enums, unions, the types of nested namespaces, a default export.
///
/// Type preservation, on the same source: each list is a list of the declared
/// type. No value is erased, none has a record type of its own, and the generic
/// function has one body.
#[test]
fn declared_elsewhere() -> TestResult {
    let program = verified_program("declared_elsewhere", &["model.ts", "part.ts"])?;
    let main = generated_fn(&program, "main")?;
    for list in [
        "order: SmeltList<Order>;",
        "line: SmeltList<Line>;",
        "box_: SmeltList<Box_>;",
        "parcel: SmeltList<Parcel>;",
        "sold: SmeltList<Shop_Order>;",
        "low: SmeltList<Shop_Deep_Order>;",
        "on: SmeltList<Entry>;",
        "good: SmeltList<Pair<f64, Pair<JsString, f64>>>;",
        "inner: SmeltList<Pair<JsString, f64>>;",
        "circles: SmeltList<Circle>;",
    ] {
        ensure(
            main.contains(&format!("let {list}")),
            format!("no `let {list}` in:\n{main}"),
        )?;
    }
    ensure(
        !main.contains("SmeltUnknown") && !main.contains("SmeltRecord"),
        format!("a type is not the declared one:\n{main}"),
    )?;
    let bodies = program.matches("fn partition").count();
    ensure(bodies == 1, format!("{bodies} bodies of `partition`"))
}

/// Behaviour, against Node: interfaces declared more than once, in a module, in a
/// namespace, with type parameters, parents and overloads in the later ones; a
/// class and an enum that share their name with a namespace.
///
/// Type preservation, on the same source: each is one struct with the members of
/// all its declarations.
#[test]
fn merged_interfaces() -> TestResult {
    let program = verified_program("merged_interfaces", &["conf.ts"])?;
    for fields in [
        "struct LocalInner {\n    x: f64,\n    y: f64,\n}",
        "struct Shop_OrderInner {\n    n: f64,\n    ok: bool,\n}",
        "struct Shape_OptsInner {\n    w: f64,\n    ok: bool,\n}",
        "struct ConfInner<T> {\n    id: f64,\n    label: ::std::rc::Rc<dyn Fn() -> JsString>,\n    \
         a: T,\n    b: SmeltList<T>,\n    c: Option<JsString>,\n",
    ] {
        ensure(
            program.contains(fields),
            format!("no `{fields}` in:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: a callback's parameter of a generic class and of a
/// generic interface of another module, whose arguments are object types without
/// a name; the defaults of their type parameters are other types.
///
/// Type preservation, on the same source: the parameter is the declared type at
/// its own argument, not at the default, and nothing is erased.
#[test]
fn anonymous_arguments() -> TestResult {
    let program = verified_program("anonymous_arguments", &["holders.ts"])?;
    let main = generated_fn(&program, "main")?;
    for parameter in [
        "|closure_arg_0: Holder<SmeltRecord",
        "|closure_arg_0: Named<SmeltRecord",
    ] {
        ensure(
            main.contains(parameter),
            format!("no `{parameter}` in:\n{main}"),
        )?;
    }
    ensure(
        !main.contains("SmeltUnknown"),
        format!("a value is erased:\n{main}"),
    )
}
