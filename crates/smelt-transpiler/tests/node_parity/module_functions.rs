//! Functions held by the bindings of a module: arrows and function expressions
//! called above their declaration, and values another expression made.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: a module arrow applies the default of a parameter with
/// no annotation for a missing argument and `undefined`: a number, string, regular
/// expression, date, map, instance, object, list, URL, function, and a pattern's.
///
/// Type preservation, on the same source: such a parameter has the type the same one
/// has in a function declaration, a class or a nested arrow; none is erased.
#[test]
fn module_arrow_defaults() -> TestResult {
    let program = verified_program("module_arrow_defaults", &[])?;
    for name in [
        "one", "four", "five", "six", "spread", "whole", "taken", "parts", "declared",
    ] {
        let text = generated_fn(&program, name)?;
        ensure(
            text.lines()
                .next()
                .is_some_and(|signature| !signature.contains("SmeltUnknown")),
            format!("`{name}` erases its signature:\n{text}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: `toString` of a symbol is its text. Types: it answers
/// a string.
#[test]
fn symbol_to_string() -> TestResult {
    let program = verified_program("symbol_to_string", &[])?;
    let text = generated_fn(&program, "p")?;
    ensure(
        text.lines()
            .next()
            .is_some_and(|signature| signature.contains("-> JsString")),
        format!("`p` does not answer a string:\n{text}"),
    )
}

/// Behaviour, against Node: a parameter whose default is a host object (`URL`,
/// `Headers`, `Request`, a typed array) reads that default when the argument is
/// omitted or `undefined`, in a function, an arrow and a method.
///
/// Types: each such parameter keeps the host class's own Rust type.
#[test]
fn host_default_parameters() -> TestResult {
    let program = verified_program("host_default_parameters", &[])?;
    for (name, parameter) in [
        ("a", "Option<SmeltUrl>"),
        ("b", "Option<SmeltHeaders>"),
        ("c", "Option<SmeltRequest>"),
        ("d", "Option<SmeltResponse>"),
        ("f", "Option<SmeltTypedArray>"),
    ] {
        let text = generated_fn(&program, name)?;
        ensure(
            text.lines()
                .next()
                .is_some_and(|signature| signature.contains(parameter)),
            format!("`{name}` does not take `{parameter}`:\n{text}"),
        )?;
    }
    // Only the module's own body calls `arrow`, which is a closure there.
    ensure(
        program.contains(
            "let arrow: ::std::rc::Rc<dyn Fn(Option<SmeltHeaders>, Option<SmeltResponse>) -> JsString>",
        ),
        "`arrow` does not take its host classes".to_owned(),
    )
}

/// Behaviour, against Node: each prints and throws what Node does. One module per
/// form, and two that import each other's arrow. Types: the arrows of the cycle are
/// plain functions with their declared types.
#[test]
fn module_functions_match_node() -> TestResult {
    let program = verified_program(
        "module_functions",
        &[
            "ahead.ts",
            "bindings.ts",
            "blocks.ts",
            "constants.ts",
            "cycles.ts",
            "early.ts",
            "expressions.ts",
            "forms.ts",
            "held.ts",
            "inferred.ts",
            "later.ts",
            "made.ts",
            "ping.ts",
            "pong.ts",
            "receivers.ts",
            "self_named.ts",
            "taken.ts",
            "unions.ts",
            "wrapped.ts",
            "writes.ts",
        ],
    )?;
    // Recursion through an import cycle is a call of a plain function.
    let serve = generated_fn(&program, "serve")?;
    ensure(
        serve.contains("n: f64) -> JsString") && serve.contains("rally("),
        format!("an exported arrow of a cycle is not a function:\n{serve}"),
    )
}
