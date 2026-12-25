//! Assertions of a dynamic value to an object type (`value as Options`).

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: `(value as T).member` reads the member of the value
/// itself, absent where the value has none, and fails as Node does where the
/// absent member is used as an object.
#[test]
fn asserted_member_reads() -> TestResult {
    verified_program("asserted_member_reads", &[]).map(drop)
}

/// Behaviour, against Node: a write through an assertion lands on the value,
/// also below its first member, and every other name of the value sees it.
#[test]
fn asserted_member_writes() -> TestResult {
    verified_program("asserted_member_writes", &[]).map(drop)
}

/// Behaviour, against Node: an assertion changes nothing for code that only
/// inspects the value: identity, `in`, `Object.keys`, JSON and printing see
/// the properties it has, not those the type declares.
#[test]
fn asserted_value_inspected() -> TestResult {
    verified_program("asserted_value_inspected", &[]).map(drop)
}

/// Behaviour, against Node: a module-level `const view = value as T` that
/// functions, classes and module objects read is the value, as a local one is.
///
/// Type preservation, on the same source: a member keeps the type `T` declares.
#[test]
fn asserted_module_views() -> TestResult {
    let program = verified_program("asserted_module_views", &[])?;
    let label = generated_fn(&program, "label")?;
    ensure(
        !label.contains("smelt_add"),
        format!("the members are added at their own types:\n{label}"),
    )
}

/// Behaviour, against Node: a member the value lacks is `undefined` where the
/// program only looks at it: left of `||`, in a condition or a `switch`, under
/// `typeof`, compared, searched for in a collection, or not used at all.
///
/// Type preservation, on the same source: what `||` chooses has the type the
/// member is declared at.
#[test]
fn asserted_member_looked_at() -> TestResult {
    let program = verified_program("asserted_member_looked_at", &[])?;
    for typed in [
        "Option<Option<f64>> = match smelt_unknown_absences",
        "Option<Option<SmeltList<f64>>> = match smelt_unknown_absences",
    ] {
        ensure(
            program.contains(typed),
            format!("`||` reads the member at its own type (`{typed}`)"),
        )?;
    }
    Ok(())
}
