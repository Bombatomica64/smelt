//! Members named by a constant key in brackets.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: `h["run"]`, and `h[KEY]` with a constant of this
/// module, of another one or of an enum, are the property `h.run`, whether it
/// is read, written, updated, called, deleted or destructured, on interfaces,
/// class instances (accessors and private members too) and unions. A write used
/// to be dropped, and a `delete` through a constant refused.
///
/// Type preservation, on the same source: nothing is read off an erased copy of
/// the object, and a destructured member keeps its type.
#[test]
fn constant_bracket_keys() -> TestResult {
    let program = verified_program("constant_bracket_keys", &["names.ts"])?;
    let user_code = program
        .lines()
        .filter(|line| !line.trim_start().starts_with("fn smelt_"))
        .filter(|line| line.contains("smelt_get_unknown_field(&IntoSmeltUnknown"))
        .collect::<Vec<_>>();
    ensure(
        user_code.is_empty(),
        format!(
            "a member is read off an erased copy:\n{}",
            user_code.join("\n")
        ),
    )?;
    ensure(
        program.contains("let picked: Option<::std::rc::Rc<dyn Fn(f64) -> f64>>"),
        format!("the destructured member lost its type:\n{program}"),
    )
}

/// A key that is evaluated keeps its effect: `s[key()]` calls `key` once, though
/// its type names one property.
#[test]
fn evaluated_bracket_keys() -> TestResult {
    verified_program("evaluated_bracket_keys", &[]).map(|_| ())
}
