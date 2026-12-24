//! `instanceof` for every host class with a typed form.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: a value answers alike alone, beside `null`, beside
/// both absences and in a union. `RegExp | string`, `WeakMap | string` and
/// `Square | null` asked for `Shape` answered `false`, and so did an `Error`
/// slot that holds a `TypeError`; an operand whose type settles the answer was
/// not evaluated.
///
/// Type preservation: a typed value is asked by its type, in a union and behind
/// an absence too, and never erased for it.
#[test]
fn a_class_answers_alike_in_every_form() -> TestResult {
    let program = verified_program("instance_table", &[])?;
    for name in [
        "promise_nu_own",
        "reg_exp_s_own",
        "map_n_own",
        "uint8_array_s_own",
        "blob_file_nu_own",
    ] {
        let body = program
            .split_once(&format!("fn {name}("))
            .and_then(|(_, rest)| rest.split_once("\n}\n"))
            .map_or("", |(own, _)| own);
        ensure(
            !body.is_empty() && !body.contains("SmeltUnknown"),
            format!("`{name}` asks an erased value:\n{body}"),
        )?;
    }
    Ok(())
}
