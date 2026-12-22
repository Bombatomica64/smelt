//! Generic functions whose type parameters an optional callback spells.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: an optional callback given, omitted, passed as
/// `undefined`, as `null`, or as a value that may be absent; one that throws;
/// one only compared, forwarded, or kept for later; the same function called at
/// two types; and `null` and `undefined` returned for an absent `T`, which stay
/// apart. The same for methods, of a generic class and of their own.
///
/// Type preservation, on the same source: every such function is emitted
/// generic, its callback slot typed by its own parameters. A parameter only an
/// omitted callback spells is named by that call's `None`, so the others stay
/// concrete.
///
/// Planted defects, each seen failing here: `null` stored at `T | undefined` no
/// longer keeps a function erased (`early(none) ?? 5` prints `NaN`); the two
/// absent values taken for one when `T` is bound (`wrap` and `tell` lose
/// `null`); an omitted callback that does not name its parameter (does not
/// compile).
#[test]
fn optional_callback_generics() -> TestResult {
    let program = verified_program("optional_callback_generics", &[])?;
    for name in [
        "first",
        "first_or_null",
        "either",
        "forwarded",
        "convert",
        "mapped",
        "maybe",
        "last_or",
        "found",
        "keep",
    ] {
        ensure(
            program.contains(&format!("pub(crate) fn {name}<T: ")),
            format!("`{name}` lost its type parameter:\n{program}"),
        )?;
    }
    for slot in [
        "pred: Option<::std::rc::Rc<dyn Fn(&T) -> bool>>",
        "pred: Option<Option<::std::rc::Rc<dyn Fn(&T) -> bool>>>",
        "change: Option<::std::rc::Rc<dyn Fn(&T) -> U>>",
    ] {
        ensure(
            program.contains(slot),
            format!("missing the slot `{slot}`:\n{program}"),
        )?;
    }
    ensure(
        program.contains("fn early(items: SmeltList<SmeltUnknown>)"),
        format!("`early` cannot tell its `null` from `undefined`:\n{program}"),
    )?;
    ensure(
        program.contains("= first(items, pred);"),
        format!("a forwarded callback is wrapped again:\n{program}"),
    )?;
    ensure(
        program.contains(", None::<::std::rc::Rc<dyn Fn(&JsString) -> SmeltUnknown>>)"),
        format!("the call that omits `change` erases more than `U`:\n{program}"),
    )
}
