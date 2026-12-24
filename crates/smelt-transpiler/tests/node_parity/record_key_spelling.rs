//! `record.someKey`: a record is read by the key as the source spells it.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: keys in camel, Pascal, upper and snake case are
/// read, destructured, written and deleted under their own spelling, also
/// through `?.`, on a nested record and on an enum object held in a constant.
/// `r.fooBar` used to look up `foo_bar`, and `r?.missingKey` panicked.
///
/// Type preservation, on the same source: an optional read is a lookup in the
/// record there is, typed `Option<f64>`.
#[test]
fn record_key_spelling() -> TestResult {
    let program = verified_program("record_key_spelling", &[])?;
    let both = generated_fn(&program, "both")?;
    ensure(
        both.contains("\"fooBar\"") && both.contains("\"foo_bar\""),
        format!("the two keys are not read apart:\n{both}"),
    )?;
    let declared = generated_fn(&program, "declared")?;
    ensure(
        declared.matches(".expect(\"missing field\")").count() == 2,
        format!("a key the type declares is read as one that may miss:\n{declared}"),
    )?;
    let maybe = generated_fn(&program, "maybe")?;
    ensure(
        maybe.contains("Option<f64>") && maybe.contains(".get(") && !maybe.contains("expect("),
        format!("`r?.fooBar` is not a lookup:\n{maybe}"),
    )
}
