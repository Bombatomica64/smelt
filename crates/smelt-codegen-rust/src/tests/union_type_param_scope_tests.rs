//! A generic union enum's type parameters at use sites and inside the enum.
//!
//! `SmeltUnionN<T>` declares every free type parameter its members mention.
//! Requirements, independent of the implementation:
//!
//! * Behaviour: unchanged; these are spelling rules only.
//! * Type preservation: a use site passes one argument per declared parameter,
//!   resolved like any other type parameter at that position: spelled where
//!   the enclosing Rust item declares it, `SmeltUnknown` where it does not.
//!   A parameter of an item whose generics are erased used to be spelled raw,
//!   naming a type no item declares (E0425 `cannot find type T`, remeda's
//!   `lazyEmptyEvaluator`).
//! * The own `<T>` of a callable type (Hono's `newRouter: <T>() => Router<T>`)
//!   is no parameter of the enum: a function value has an erased value there.
//! * Inside the enum and its impl blocks, every member renders in the enum's
//!   OWN scope: a list or callable member keeps the enum's `T`, it is not
//!   erased as if it were out of scope.

use super::*;

/// The fixture: a generic-arrow evaluator returning a union of generic
/// aliases, a union whose callable member has its own type parameter, and one
/// whose callable member mentions the parameter of the function that takes it.
const FIXTURE: &str = r#"
type Empty = { done: boolean; next?: undefined };
type Next<T> = { done: boolean; next: T };
type Many<T> = { done: boolean; next: readonly T[] };
type Outcome<T> = Empty | Next<T> | Many<T>;
const EMPTY: Empty = { done: true };
export const emptyOutcome = <T>(): Outcome<T> => EMPTY;
export const emptyRenamed = <R>(): Outcome<R> => EMPTY;

class Box<T> {
  value: T;
  constructor(value: T) { this.value = value; }
}
type Maker = <T>() => Box<T>;
export function pick(m: Maker | string[]): number {
  return Array.isArray(m) ? m.length : 1;
}
export function main(): number {
  const r = emptyOutcome<number>();
  const s = emptyRenamed<string>();
  return r.done || s.done ? 1 : 0;
}

type Init = { status: number };
type InitOrBox = Init | Box<string>;
interface Respond {
  (data: string, status?: number): number;
  (data: string, init?: InitOrBox): number;
}
export function respondWithBox(respond: Respond, box: Box<string>): number {
  return respond("x", box);
}

export function made<T>(make: (() => Box<T>) | T[]): T[] {
  return Array.isArray(make) ? make : [make().value];
}
"#;

/// The generated source from the union enum declaring member `first_member`
/// onward.
fn union_declaration<'a>(source: &'a str, first_member: &str) -> &'a str {
    let member = source
        .find(first_member)
        .unwrap_or_else(|| panic!("a union declares `{first_member}`:\n{source}"));
    let start = source
        .get(..member)
        .and_then(|head| head.rfind("pub enum "))
        .unwrap_or(member);
    source.get(start..).unwrap_or_default()
}

/// An item that declares the parameter spells it in the union, though only
/// its result does; the own parameter of a callable member is erased.
///
/// Old requirement: the enum of `Maker | string[]` declared the `T` of `Maker`,
/// and its use site gave `SmeltUnknown` for it. New requirement: that `T`
/// belongs to the signature, so the enum has no parameter and nothing gives one.
#[test]
fn union_use_site_erases_a_parameter_its_item_does_not_declare() {
    let source = source_for(FIXTURE);
    let evaluator = emitted_function_body(&source, "fn empty_outcome<T: ");
    let signature = evaluator.lines().next().unwrap_or_default();
    assert!(
        signature.contains("<T>") && !signature.contains("SmeltUnknown>"),
        "the evaluator declares `T`, so its union return keeps it: {signature}"
    );
    let pick = emitted_function_body(&source, "fn pick(");
    let picked = pick.lines().next().unwrap_or_default();
    assert!(
        picked.starts_with("fn pick(m: SmeltUnion") && !picked.contains('<'),
        "a callable type's own `<T>` is no parameter of the enum: {picked}"
    );
    let maker = union_declaration(&source, "M1(::std::rc::Rc<dyn Fn() -> Box_<SmeltUnknown>>)");
    let header = maker.lines().next().unwrap_or_default();
    assert!(!header.contains('<'), "the enum has no parameter: {header}");
}

/// The erasure of `Many<R>` reads its `next` field as `SmeltList<R>`, the
/// field at the value's own type argument, not the declaration's `T[]`
/// judged against a scope that declares `R` and not `T`.
#[test]
fn union_member_fields_erase_at_the_member_type_arguments() {
    // The check reads the `Many<R>` arm of the union's `IntoSmeltUnknown`
    // impl, where the field is erased. It used to slice the text up to the end
    // of the FIRST impl after the enum (its `Clone`), which holds no erasure,
    // so the negative assertion below could not fail.
    let source = source_for(FIXTURE);
    let declaration = union_declaration(&source, "M2(Many<R>)");
    let erasure = declaration
        .split_once("IntoSmeltUnknown for ")
        .map_or("", |(_, rest)| rest);
    let many_arm = erasure
        .lines()
        .find(|line| line.trim_start().starts_with("Self::M2(value)"))
        .unwrap_or_default();
    assert!(
        many_arm.contains("(\"next\".to_owned()"),
        "the `Many<R>` erasure arm writes its `next` field: {erasure}"
    );
    assert!(
        !many_arm.contains(crate::ERASED_GENERIC_ARRAY_ALIAS_FN),
        "`Many<R>.next` is a `SmeltList<R>` in the enum's scope: {many_arm}"
    );
}

/// A value of an arm of a union that a callable interface merges into
/// another union (`status?: number` and `init?: InitOrBox` into
/// `number | InitOrBox`, given a `Box<string>`) injects into its own arm.
///
/// Old requirement: the merged type kept `InitOrBox` as a nested union arm,
/// and the box was wrapped twice (inner union, then outer). New requirement:
/// type normalization flattens a union arm that is itself a union (the
/// invariant the union emitter documents and every `typeof`/arm-projection
/// rule reads only the top-level arms of), so `number | Init | Box<string>`
/// holds the box in its own arm, wrapped once.
#[test]
fn value_injects_through_a_nested_union_member() {
    let source = source_for(FIXTURE);
    let caller = emitted_function_body(&source, "fn respond_with_box(");
    assert!(
        caller.contains("::M2(box_") && !caller.contains("::M1(SmeltUnion"),
        "the box is wrapped once, in the flattened union's own arm: {caller}"
    );
}

/// Inside the enum, members keep the enum's own parameter: a callable member
/// recovers through the adapter at `T`, and a `T[]` field erases as an
/// in-scope generic list, not through the erased-generic alias helper.
#[test]
fn union_enum_members_render_in_the_enum_scope() {
    let source = source_for(FIXTURE);
    let maker = union_declaration(&source, "M0(::std::rc::Rc<dyn Fn() -> Box_<T>>)");
    assert!(
        !maker.contains("<::std::rc::Rc<dyn Fn() -> Box_<T>> as SmeltFromUnknown>"),
        "an `Rc<dyn Fn>` member has no `SmeltFromUnknown`: {maker}"
    );
    let recovery = maker
        .find("fn from_smelt_unknown")
        .and_then(|at| maker.get(at..))
        .unwrap_or_default();
    let recovery = recovery
        .get(..recovery.find("\n}\n").unwrap_or(recovery.len()))
        .unwrap_or(recovery);
    assert!(
        recovery.contains("smelt_typed_callable::<dyn Fn() -> Box_<T>>(")
            && !recovery.contains("Box_<SmeltUnknown>"),
        "the callable member's adapter keeps the enum's `T`: {recovery}"
    );
    let outcome = union_declaration(&source, "M2(Many<T>)");
    let outcome = outcome
        .get(
            ..outcome
                .find("\nimpl")
                .and_then(|first| {
                    outcome
                        .get(first..)
                        .and_then(|rest| rest.find("\n}\n"))
                        .map(|end| first + end)
                })
                .unwrap_or(outcome.len()),
        )
        .unwrap_or(outcome);
    assert!(
        !outcome.contains(crate::ERASED_GENERIC_ARRAY_ALIAS_FN),
        "`Many<T>.next` is a `SmeltList<T>` in the enum's scope: {outcome}"
    );
}
