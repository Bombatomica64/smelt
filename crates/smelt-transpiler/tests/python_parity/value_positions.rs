//! Module functions held as values, and union items stored in containers.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against `CPython`: a module function returned (at a `Callable`,
/// at one that may be `None`, from a conditional expression), bound with and
/// without an annotation, passed to a constructor, held in a list, a dict, a
/// tuple and beside a lambda, raising through such a value; items of one arm
/// stored in a list or dict of a union or an optional, the list seen through a
/// second name; and module variables computed by calls beside `import asyncio`.
///
/// Type preservation, on the same source: a held function keeps its own
/// signature, and a container its union's own enum. Nothing is erased.
///
/// Planted defects (2026-12-22, restored after): a module function left as the
/// item it names (MIR refuses it: only a callee can be one), and a stored item
/// passed on at its own type (`numbers.insert(0, 4)` does not compile).
#[test]
fn value_positions() -> TestResult {
    let program = verified_program("value_positions")?;
    for typed in [
        "fn pick(flag: bool) -> Option<::std::rc::Rc<dyn Fn(SmeltPyInt) -> bool>>",
        "fn either(flag: bool) -> ::std::rc::Rc<dyn Fn(SmeltPyInt) -> bool>",
        "fn later(flag: bool) -> Option<::std::rc::Rc<dyn Fn(SmeltPyInt) -> SmeltPyInt>>",
        "let mut numbers: SmeltList<SmeltUnion",
        "let mut mixed: SmeltList<SmeltUnion",
        "let mut gaps: SmeltList<Option<SmeltPyInt>>",
    ] {
        ensure(
            program.contains(typed),
            format!("missing `{typed}`:\n{program}"),
        )?;
    }
    for function in ["functions", "containers"] {
        let body = generated_fn(&program, function)?;
        ensure(
            !body.to_lowercase().contains("smeltunknown") && !body.contains("smelt_unknown"),
            format!("`{function}` erases a value:\n{body}"),
        )?;
    }
    Ok(())
}
