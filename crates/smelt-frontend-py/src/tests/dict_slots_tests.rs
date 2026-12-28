//! The class of the `dict` that a function returns.
use super::*;
use ruff_python_ast::{Expr, Stmt};

/// The class that the last function of `source` returns, after the pass.
fn returned_class(source: &str) -> Result<String, String> {
    let parsed = ruff_python_parser::parse_module(source).map_err(|error| error.to_string())?;
    let mut body = parsed.into_syntax().body;
    crate::dict_slots::declare_held_classes(&mut body);
    let function = body.iter().rev().find_map(Stmt::as_function_def_stmt);
    match function.and_then(|function| function.returns.as_deref()) {
        Some(Expr::Subscript(declared)) => Ok(declared
            .value
            .as_name_expr()
            .map_or_else(String::new, |name| name.id.to_string())),
        _ => Err("the last function returns no subscript".to_owned()),
    }
}

#[test]
fn a_value_from_outside_keeps_its_class() -> TestResult {
    let own = "from collections import Counter\ndef own(flag: bool) -> dict[str, int]:\n    given = Counter('a')\n    return given\n";
    ensure(
        returned_class(own)? == "Counter",
        "a function returns the class of its own variable",
    )?;
    for (what, source) in [
        (
            "a parameter",
            "from collections import Counter\ndef keep(given: dict[str, int], fresh: bool) -> dict[str, int]:\n    if fresh:\n        given = Counter('a')\n    return given\n",
        ),
        (
            "a keyword-only parameter",
            "from collections import Counter\ndef keep(*, given: dict[str, int]) -> dict[str, int]:\n    if len(given) == 0:\n        given = Counter('a')\n    return given\n",
        ),
        (
            "a variable of the module",
            "from collections import Counter\ngiven: dict[str, int] = {}\ndef keep(fresh: bool) -> dict[str, int]:\n    global given\n    if fresh:\n        given = Counter('a')\n    return given\n",
        ),
    ] {
        ensure(returned_class(source)? == "dict", what)?;
    }
    Ok(())
}
