//! Regression tests: an erased value keeps the runtime shape JavaScript gives it.
//!
//! Two boundaries where the static type says less than the value is:
//!
//! * a function asserted to a signature with FEWER parameters
//!   (`((ctx, next) => ..) as Next`) is still the wider function, so a call
//!   through an erased `Function` must reach every parameter. The typed
//!   `Rc<dyn Fn() -> ..>` the assertion produces has no slot for the extra
//!   arguments — no concrete type, union or scoped generic of the NARROW
//!   signature can carry them — so the adapter records the full-arity erased
//!   callable, and erasing the adapter answers it;
//! * a member read through a string-keyed record view of an erased value
//!   (`(value as { then?: Function }).then`) reads the value's own property
//!   lookup, so a promise's inherited `then` is found; the record is a copy of
//!   OWN entries and cannot carry inherited members.

use super::*;

#[test]
fn an_arity_narrowing_assertion_keeps_the_full_arity_erased_callable() {
    let source = source_for(
        r"
type Next = () => Promise<void>;
function callWith(fn: Function, label: string, next: Next): Promise<void> {
  return fn(label, next);
}
export async function run(): Promise<void> {
  const narrowed = ((label: string, inner: Next) => inner()) as Next;
  await callWith(narrowed, 'x', async () => {});
}
",
    );

    assert!(
        source.contains("fn smelt_register_narrowed_callable<"),
        "the prelude must define the narrowing registry: {source}"
    );
    let registration = source
        .find("smelt_register_narrowed_callable(&smelt_narrowed_callable, ")
        .unwrap_or_else(|| panic!("the narrowing adapter must register its source: {source}"));
    // The registered value is the erased WIDE callable: it forwards both
    // parameters, which the zero-parameter adapter cannot.
    let registered = &source[registration..];
    assert!(
        registered.contains("SmeltUnknown::Function("),
        "the adapter must register an erased function: {registered}"
    );
}

#[test]
fn an_adapter_with_matching_arity_registers_nothing() {
    let source = source_for(
        r"
type Handler = (label: string) => void;
function callWith(fn: Function, label: string): void {
  fn(label);
}
export function run(): void {
  const widened = ((label: string) => { console.log(label); }) as Handler;
  callWith(widened, 'x');
}
",
    );

    assert!(
        !source.contains("smelt_register_narrowed_callable(&smelt_narrowed_callable"),
        "an adapter that drops no parameter must not register: {source}"
    );
}

#[test]
fn a_member_read_through_a_record_view_reads_the_erased_value() {
    let source = source_for(
        r"
export function isThenable(value: unknown): boolean {
  return !!(value as { then?: Function })?.then;
}
",
    );

    // One property read off the erased value, which answers a promise's
    // inherited `then`, instead of a copy of its own entries. `?.` answers
    // `undefined` for a `null` value, and an absent property is the optional
    // slot's `None`. `!!` asks the value read: a `then` of `null` or `0` is
    // there and false.
    assert_eq!(
        rust_items(&source, &["fn is_thenable"]),
        r#"fn is_thenable(value: SmeltUnknown) -> bool {
let _smelt_tmp_1: Option<SmeltUnknown> = Some(value.clone()).filter(|smelt_value| !smelt_unknown_is_nullish(smelt_value)).as_ref().and_then(|_smelt_value| match smelt_get_unknown_field(::std::borrow::Borrow::borrow(&_smelt_value), "then") { SmeltUnknown::Undefined => None, _smelt_field => Some(_smelt_field) });
let _smelt_tmp_2: bool = !(match _smelt_tmp_1.clone() { None => false, Some(SmeltUnknown::Null) | Some(SmeltUnknown::Undefined) => false, Some(SmeltUnknown::Bool(smelt_value)) => smelt_value, Some(SmeltUnknown::Number(smelt_value)) => smelt_value != 0.0 && !smelt_value.is_nan(), Some(SmeltUnknown::String(smelt_value)) => !smelt_value.is_empty(), Some(SmeltUnknown::Symbol(_) | SmeltUnknown::Array(_) | SmeltUnknown::Object(_) | SmeltUnknown::Function(_) | SmeltUnknown::Promise(_)) => true });
let _smelt_tmp_3: bool = !(_smelt_tmp_2);
return _smelt_tmp_3;
}"#
    );
}
