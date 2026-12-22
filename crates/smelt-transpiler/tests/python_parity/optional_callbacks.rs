//! Generic functions whose type parameters an optional callback spells.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: a `Callable[[T], ..] | None` parameter given a
/// function, omitted, passed as `None` (by position and by keyword) or as a
/// value that may be `None`; a callback that raises; the same function called
/// at two types; and `None` returned, or stored first, for an absent `T`.
///
/// Type preservation, on the same source: every such function is emitted
/// generic, its callback slot typed by its own parameters, and its absent
/// result is `None`, never a `T` made from an erased `null`.
///
/// Planted defect, seen failing here: `None` stored as JavaScript's `null` is
/// (a present value), which prints `0` for an absent `int`.
#[test]
fn optional_callback_generics() -> TestResult {
    let program = verified_program("optional_callback_generics")?;
    for name in [
        "first",
        "forwarded",
        "convert",
        "mapped",
        "maybe",
        "last_or",
        "found",
    ] {
        ensure(
            program.contains(&format!("pub(crate) fn {name}<T: ")),
            format!("`{name}` lost its type parameter:\n{program}"),
        )?;
    }
    for slot in [
        "pred: Option<::std::rc::Rc<dyn Fn(&T) -> bool>>",
        "change: Option<::std::rc::Rc<dyn Fn(&T) -> U>>",
    ] {
        ensure(
            program.contains(slot),
            format!("missing the slot `{slot}`:\n{program}"),
        )?;
    }
    ensure(
        !program.contains("smelt_from_unknown((SmeltUnknown::Null)"),
        format!("`None` is stored as a present value:\n{program}"),
    )
}
