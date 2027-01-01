//! Unions of string literals.

use crate::common::{TestResult, ensure, some_record_stores};
use crate::{verified_program, verify_decided_difference, verify_node_parity};

/// Behaviour, against Node: variables of a union of string literals, with texts from
/// inside and outside the union, beside an absent value, and given to other unions.
///
/// Layout, on the same source: a variable that only texts of its union get into is the
/// enum of that union, and one that any text can get into is a string.
#[test]
fn literal_unions() -> TestResult {
    let modules = [
        "absences.ts",
        "arms.ts",
        "classes.ts",
        "conversions.ts",
        "inside.ts",
        "operations.ts",
        "promises.ts",
        "records.ts",
        "shapes.ts",
        "texts.ts",
        "variables.ts",
        "wrong_text.ts",
    ];
    let program = verified_program("literal_unions", &modules)?;
    for line in [
        "(mode: Gear) -> Gear {",
        "fn parse(text: JsString) -> Option<Gear> {",
        "return Some(Gear::of_text(&text));",
        // A union given to one that includes it, and the other way after a test.
        "fn widen(mode: Gear) -> AnyGear {",
        "Mode::Fast => Gear::Fast, Mode::Slow => Gear::Slow",
        // The value of `n > 1 ? "fast" : "slow"`.
        "{ Mode::Fast } else { Mode::Slow }",
        // `some(n) ?? "slow"`.
        ".unwrap_or(Mode::Slow)",
        // `o?.mode`.
        ": Option<Mode> = o.as_ref()",
        "(m: Option<Option<Mode>>) -> JsString {",
        // The body of the generic function brings in any text.
        "let mut b: JsString;",
        // Properties a constructor stores.
        "fn new(mode: Mode, speed: Option<Mode>) -> Self {",
        // One that a derived constructor gives to `super`.
        "JsString, gear: Mode) -> Self {",
        // What tells the records of a union apart.
        "kind: CircleOrRectOrSquare,",
        // What only one of them has.
        "pace: Pace,",
        "pace: Option<Pace>,",
        "tint: RoseOrTeal,",
        "level: HiOrLo,",
        // Inside other types.
        "modes: SmeltList<Mode>,",
        "by: SmeltJsMap<Mode, f64>,",
        "pick: Option<::std::rc::Rc<dyn Fn(Mode, f64) -> Mode>>,",
        "set: SmeltJsSet<Key>,",
        "pair: (Mode, Key),",
        // An abstract method and the one that answers it.
        "fn kind(&self, k: Key) -> Mode {",
        "fn turns() -> SmeltGenerator<Mode, (), SmeltUnknown> {",
    ] {
        ensure(
            program.contains(line) || some_record_stores(&program, line),
            format!("the program lacks `{line}`"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: each way a text from outside the union gets into a variable,
/// a property, a list, a map, a parameter or a type argument of a union.
#[test]
fn literal_union_casts() -> TestResult {
    verify_node_parity("literal_union_casts")
}

/// Behaviour, against Node: a value of a union as the key a generic function takes, one
/// by one and from a tuple that is spread into the call.
#[test]
fn literal_union_keys() -> TestResult {
    verify_node_parity("literal_union_keys")
}

/// Which text tells a record of a union apart is checked where it is parsed, also when
/// the property is an enum with the texts of all of them.
#[test]
fn literal_union_from_json() -> TestResult {
    verify_decided_difference("literal_union_from_json")
}
