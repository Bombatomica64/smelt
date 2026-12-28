//! Generic functions called at types that hold `null` or `undefined`.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Rule: a `T` a call gives an absent value is asked for it at run time, and
/// the program carries what the question needs.
///
/// Behaviour, against Node: `??`, a comparison with `null` or `undefined`, a
/// default, a field, a `Map`, `find`, `pop`, a closure and a generator over a
/// `T` that is a number, a union, a boolean, a record, a list, a tuple or a
/// function, with either absence or both. Type preservation: each function
/// stays generic, but the three a call gives a function type.
///
/// Before, the runtime was chosen while no `T` was known to be absent, and a
/// `??` whose other side is a bare `T` compared types that differ (`E0308`).
#[test]
fn a_generic_function_meets_the_absence_its_type_argument_holds() -> TestResult {
    let program = verified_program("absent_type_arguments", &[])?;
    for name in [
        "f1", "f2", "f3", "f4", "f6", "f7", "f9", "f10", "f11", "f12", "f13", "f14", "f15",
    ] {
        ensure(
            program.contains(&format!("fn {name}<T: ")),
            format!("`{name}` is not generic:\n{program}"),
        )?;
    }
    Ok(())
}
