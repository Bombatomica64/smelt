//! Unions of string literals.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: variables of a union of string literals, with texts from
/// inside and outside the union, beside an absent value, and given to other unions.
///
/// Layout, on the same source: a variable that only texts of its union get into is the
/// enum of that union, and one that any text can get into is a string.
#[test]
fn literal_unions() -> TestResult {
    let modules = ["absences.ts", "conversions.ts", "texts.ts", "variables.ts"];
    let program = verified_program("literal_unions", &modules)?;
    for line in [
        "fn next(mode: Gear) -> Gear {",
        "fn parse(text: JsString) -> Option<Gear> {",
        "return Some(Gear::of_text(&text));",
        // A union given to one that includes it, and the other way after a test.
        "fn widen(mode: Gear) -> AnyGear {",
        "Mode::Fast => Gear::Fast, Mode::Slow => Gear::Slow",
        // The value of `n > 1 ? "fast" : "slow"`.
        "{ Mode::Fast } else { Mode::Slow }",
        // `some(n) ?? "slow"`.
        ".unwrap_or(Mode::Slow)",
        "(m: Option<Option<Mode>>) -> JsString {",
        // The body of the generic function brings in any text.
        "let mut b: JsString;",
    ] {
        ensure(
            program.contains(line),
            format!("the program lacks `{line}`"),
        )?;
    }
    Ok(())
}
