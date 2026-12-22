//! Array callbacks given as a value: a narrowed name, a member, a choice.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: a callback that is optional or nullable in its
/// declaration and proved present where it is passed (`o.map ? xs.map(o.map)
/// : ..`, `xs.map(o.map!)`, `if (!f) return; xs.some(f)`) is evaluated once
/// and called with the arguments it declares; an absent one throws the
/// `TypeError` Node throws. Such a member used to be called as `null`, and
/// such a name refused.
///
/// Type preservation, on the same source: the callback is called at its own
/// signature, and the mapped list has its result's type.
#[test]
fn selected_callbacks() -> TestResult {
    let program = verified_program("selected_callbacks", &[])?;
    for name in ["kept", "field", "bang", "sorted"] {
        let text = generated_fn(&program, name)?;
        ensure(
            !text.contains("SmeltUnknown"),
            format!("`{name}` calls its callback through an erased value:\n{text}"),
        )?;
    }
    Ok(())
}
