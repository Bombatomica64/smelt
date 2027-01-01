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
    let (_, body) = source.split_once("fn convert(").unwrap_or_default();
    assert!(!body.is_empty(), "`convert` is emitted: {source}");
    body.get(..body.find("\n}").unwrap_or(body.len()))
        .unwrap_or(body)
        .to_owned()
}

/// How many arms of `text` throw because nothing in the target takes them.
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
interface Px { unit: "px"; size: number }
interface Em { unit: "em"; size: number }
type From = PlainEm | PlainPx;
type To = Px | Em;"#,
    );
    assert_eq!(excluded(&text), 0, "every arm fits one: {text}");
    assert!(
        text.contains("(Px(PxSmeltView::PlainPx(value.0.clone())))"),
        "`px` is `Px`: {text}"
    );
    assert!(
        text.contains("(Em(EmSmeltView::PlainEm(value.0.clone())))"),
        "`em` is `Em`: {text}"
    );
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
/// arm. An optional one it lacks does not: the value enters as the object it is.
/// So does one that code without a type made: the object keeps what it holds
/// there. When an object of its type is built with the property at another type,
/// the value enters as a copy, without the property.
#[test]
fn required_fields_decide() {
    let declarations = "
interface Bare { id: number }
interface Text { id: string; name: string }
interface To { id: number; name?: string }
type From = Bare | Text | To;";
    let text = conversion(declarations);
    assert_eq!(excluded(&text), 1, "only `Text` is excluded: {text}");
    assert!(
        text.contains("=> To(ToSmeltView::Bare(value.0.clone()))"),
        "`Bare` is the same object: {text}"
    );

    let parsed = conversion(&format!(
        "{declarations}\nexport function parsed(text: string): Bare {{ return JSON.parse(text); }}"
    ));
    assert_eq!(excluded(&parsed), 1, "only `Text` is excluded: {parsed}");
    assert!(
        parsed.contains("=> To(ToSmeltView::Bare(value.0.clone()))"),
        "a parsed `Bare` is the same object: {parsed}"
    );

    let hidden = conversion(&format!(
        "interface Own {{ id: number; name: number }}\n{declarations}\n\
         export function hide(own: Own): Bare {{ return own; }}"
    ));
    assert_eq!(excluded(&hidden), 1, "only `Text` is excluded: {hidden}");
    assert!(
        hidden.contains("name: None"),
        "`Bare` has no name: {hidden}"
    );
}

/// A value that lacks a required field is no value of the arm at all.
#[test]
fn a_missing_required_field_excludes() {
    let text = conversion(
        "
interface Bare { id: number }
interface To { id: number; name: string }
type From = Bare | To;",
    );
    assert_eq!(excluded(&text), 1, "`Bare` lacks `name`: {text}");
}

/// A class answers what an interface asks with a method or a getter, its own or
/// inherited, as well as with a field.
#[test]
fn a_class_answers_with_its_methods() {
    let text = conversion(
        "
class Base { hi(): string { return \"hi\"; } }
class Page extends Base { title = \"p\"; get size(): number { return 1; } }
interface To { title: string; size: number; hi(): string }
type From = Page | To;",
    );
    assert_eq!(excluded(&text), 0, "`Page` is a `To`: {text}");
}

/// An arm is converted when the object stays itself: every property the target
/// declares is the value's own.
#[test]
fn an_object_enters_as_itself() {
    let text = conversion(
        "
interface Named { id: number; name: string }
interface To { id: number }
type From = Named | To;",
    );
    assert_eq!(excluded(&text), 0, "{text}");
    assert!(
        text.contains("To(ToSmeltView::Named(value.0.clone()))"),
        "one cell: {text}"
    );
}

/// One type whose literals name two arms is split by the value it holds.
#[test]
fn a_literal_union_is_split_at_run_time() {
    let text = conversion(
        r"
interface Half { code: 1 | 2; at: string }
interface One { code: 1; at: string }
interface Two { code: 2; at: string }
type From = Half | number;
type To = One | Two | number;",
    );
    assert_eq!(text.matches(".code.get() == ").count(), 1, "{text}");
    assert_eq!(excluded(&text), 0, "`1` and `2` are all there is: {text}");
}

/// Object types that contain themselves are compared once per pair, and fit
/// when everything reached through them does.
#[test]
fn recursive_types_terminate() {
    let text = conversion(
        r#"
interface A { k: "a"; next?: A | L; v: number }
interface L { k: "l" }
interface B { k: "a"; next?: B | M; v: number }
interface M { k: "l"; extra?: string }
interface C { k: "a"; next?: C | O; v: number }
interface O { k: "l"; extra: number }
type From = A | C | string;
type To = B | string;"#,
    );
    assert!(
        text.contains("(B(BSmeltView::A("),
        "`A` fits `B`, as the same object: {text}"
    );
    assert_eq!(excluded(&text), 1, "`O` does not fit `L`'s place: {text}");
}

/// Behaviour: a cast that excludes several arms throws with the name of the one
/// the value holds. Size: each projection spells one arm for all of them, so a
/// `switch` over n arms stays linear.
#[test]
fn several_excluded_arms_share_one_that_names_the_value() {
    let source = source_for(
        r#"
interface Circle { kind: "circle"; radius: number }
interface Square { kind: "square"; side: number }
interface Line { kind: "line"; length: number }
export function area(shape: Circle | Square | Line): number {
  switch (shape.kind) {
    case "circle": return shape.radius;
    case "square": return shape.side;
    case "line": return shape.length;
  }
}
"#,
    );
    assert_eq!(
        source
            .matches("smelt_excluded => smelt_throw_union_arm(")
            .count(),
        3,
        "{source}"
    );
    assert_eq!(
        source
            .matches(r#"Self::M0(_) => "Circle", Self::M1(_) => "Square", Self::M2(_) => "Line""#)
            .count(),
        1,
        "{source}"
    );
}
