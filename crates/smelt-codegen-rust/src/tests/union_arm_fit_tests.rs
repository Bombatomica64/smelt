//! Which arm of a union a value enters (`crate::union_arm_fit`).
//!
//! Requirements, independent of the implementation:
//!
//! * Behaviour: a value enters the arm TypeScript assigns its type to; an arm
//!   whose discriminant differs is one the program narrowed away and throws.
//! * Type preservation: the conversion is spelled between the two generated
//!   types, never through the erased carrier.

use super::*;

/// The conversion `function convert(value: From): To { return value; }` emits.
fn conversion(declarations: &str) -> String {
    let source = source_for(&format!(
        "{declarations}\nexport function convert(value: From): To {{ return value; }}\n"
    ));
    let start = source.find("fn convert").expect("`convert` is emitted");
    let body = source.get(start..).unwrap_or_default();
    body.get(..body.find("\n}").unwrap_or(body.len()))
        .unwrap_or(body)
        .to_owned()
}

/// How many arms of `text` throw.
fn excluded(text: &str) -> usize {
    text.matches("smelt_throw_union_arm(").count()
}

/// Two arms have the same fields and only the literal tells them apart: each
/// is converted once, and neither throws.
#[test]
fn the_discriminant_alone_picks_the_arm() {
    let text = conversion(
        r#"
interface PlainEm { unit: "em"; size: number }
interface PlainPx { unit: "px"; size: number }
interface Px { unit: "px"; size: number; label?: string }
interface Em { unit: "em"; size: number; label?: string }
type From = PlainEm | PlainPx;
type To = Px | Em;"#,
    );
    assert_eq!(excluded(&text), 0, "every arm fits one: {text}");
    assert_eq!(text.matches("=> SmeltUnion").count(), 2, "{text}");
    assert!(!text.contains("SmeltUnknown"), "no erased carrier: {text}");
}

/// The arm with another literal is not the target, though its fields fit.
#[test]
fn another_discriminant_is_excluded() {
    let text = conversion(
        r#"
interface A { k: "a"; v: number }
interface B { k: "b"; v: number }
interface To { k: "a"; v: number }
type From = A | B | To;
export const keep = (value: From): string => value.k;"#,
    );
    assert_eq!(excluded(&text), 1, "only `B` is excluded: {text}");
}

/// A required field the value lacks, and a field at another type, exclude the
/// arm; an optional one it lacks does not.
#[test]
fn required_fields_decide() {
    let text = conversion(
        "
interface Bare { id: number }
interface Text { id: string; name: string }
interface To { id: number; name?: string }
type From = Bare | Text | To;",
    );
    assert_eq!(excluded(&text), 1, "only `Text` is excluded: {text}");
    let text = conversion(
        "
interface Bare { id: number }
interface To { id: number; name: string }
type From = Bare | To;",
    );
    assert_eq!(excluded(&text), 1, "`Bare` lacks `name`: {text}");
}

/// One type whose literals name two arms is split by the value it holds.
#[test]
fn a_literal_union_is_split_at_run_time() {
    let text = conversion(
        r"
interface Half { code: 1 | 2; at: string }
interface One { code: 1; at: string; first?: boolean }
interface Two { code: 2; at: string; second?: boolean }
type From = Half | number;
type To = One | Two | number;",
    );
    assert_eq!(text.matches(" if value.code == ").count(), 1, "{text}");
    assert_eq!(excluded(&text), 0, "`1` and `2` are all there is: {text}");
}

/// Object types that contain themselves are compared once per pair.
#[test]
fn recursive_types_terminate() {
    let text = conversion(
        r#"
interface A { k: "a"; next?: A | L; v: number }
interface L { k: "l" }
interface B { k: "a"; next?: B | M; v: number; extra?: string }
interface M { k: "l"; extra?: string }
type From = A | L;
type To = B | M;"#,
    );
    assert_eq!(excluded(&text), 0, "{text}");
}
