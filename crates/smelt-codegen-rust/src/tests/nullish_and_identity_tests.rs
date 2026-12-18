//! Emitted Rust for four rules about *absence* and *reference identity*.
//!
//! * A list-to-list coercion whose element types render to one Rust type is
//!   not a coercion, so a by-reference argument keeps aliasing the caller's
//!   array.
//! * Reading an erased value into a `String` slot is not the JS `String(x)`
//!   conversion: absence takes the slot's default.
//! * A container of a bare absent value erases it as its own singleton:
//!   `null` and `undefined` are distinct MIR types (`Type::None(Absence)`).
//! * A method reference read off an instance denotes the one prototype method,
//!   so every read links to one canonical identity.
//!
//! The observable values are checked against Node by the
//! `truthiness_absence_identity` fixture.

use super::*;

/// The caller's `unknown[]` and the callee's erased `T[]` are different MIR
/// types and one Rust type, so the callee receives the caller's own list.
#[test]
fn a_by_reference_list_argument_with_identical_element_rendering_is_not_rebuilt() {
    let source = source_for(
        r"
function dropFirst<T>(target: T[]): void {
  target.splice(0, 1);
}
export function useDropFirst(): number {
  const values: unknown[] = [1, 2, 3];
  dropFirst(values);
  return values.length;
}
",
    );
    assert_eq!(
        rust_fn(&source, "use_drop_first"),
        r"fn use_drop_first() -> f64 {
let _smelt_tmp_3: f64;
let mut values: SmeltList<SmeltUnknown> = Into::<SmeltList<_>>::into(SmeltList::from({ let smelt_list_items: Vec<SmeltUnknown> = vec![SmeltUnknown::Number(1.0 as f64), SmeltUnknown::Number(2.0 as f64), SmeltUnknown::Number(3.0 as f64)]; smelt_list_items }));
let _ = { let smelt_mut_call_result = drop_first(&mut values); smelt_mut_call_result };
_smelt_tmp_3 = values.len() as f64;
return _smelt_tmp_3;
}"
    );
}

/// `value as string` is a type assertion, so absence reaching a `String` slot
/// takes the type's default, as the typed side does for the same situation.
#[test]
fn extracting_absence_into_a_string_slot_is_not_the_string_conversion() {
    let source = source_for(
        r"
export function readString(value: unknown): string {
  return value as string;
}
",
    );
    assert_eq!(
        rust_fn(&source, "read_string"),
        r#"fn read_string(value: SmeltUnknown) -> JsString {
let _smelt_tmp_1: JsString = match value.clone() { SmeltUnknown::String(smelt_value) => smelt_value, smelt_other => JsString::from(match smelt_other { SmeltUnknown::String(smelt_value) => smelt_value.to_string(), SmeltUnknown::Symbol(smelt_value) => smelt_symbol_to_string(&smelt_value), SmeltUnknown::Number(smelt_value) => smelt_number_to_string(smelt_value), SmeltUnknown::Bool(smelt_value) => smelt_value.to_string(), SmeltUnknown::Null | SmeltUnknown::Undefined => String::new(), SmeltUnknown::Array(_) | SmeltUnknown::Object(_) => "[object Object]".to_owned(), SmeltUnknown::Function(_) => "function () { [native code] }".to_owned(), SmeltUnknown::Promise(_) => "[object Promise]".to_owned() }) };
return _smelt_tmp_1;
}"#
    );
}

/// A record of `undefined` erases its entries as `SmeltUnknown::Undefined`.
///
/// Expectation corrected 2026-12: the frontend no longer erases a property
/// spelled `undefined` (a spelling special case, `ErasureReason::MissingAnnotation`),
/// so the record is typed `SmeltRecord<JsString, ()>` and crosses into
/// `unknown` through its adapter (old: `SmeltRecord<JsString, SmeltUnknown>`
/// holding `SmeltUnknown::Undefined`). The guarantee is unchanged: each entry
/// erases to `SmeltUnknown::Undefined`; Node parity in the
/// `an_object_literal_holding_undefined_erases_as_undefined` runtime tier.
#[test]
fn an_object_literal_holding_undefined_erases_as_undefined() {
    let source = source_for(
        r"
export function erase(): unknown {
  const holder = { a: undefined };
  return holder;
}
",
    );
    assert_eq!(
        rust_fn(&source, "erase"),
        r#"fn erase() -> SmeltUnknown {
let holder: SmeltRecord<JsString, ()> = SmeltRecord::from([(JsString::from("a"), ())]);
return holder.clone().into_smelt_unknown_with(|smelt_value| { let _ = smelt_value; SmeltUnknown::Undefined });
}"#
    );
}

/// The other direction of the same recovery: a `null` literal keeps its tag.
///
/// Expectation corrected 2026-12 (old: the typed record was erased by an
/// inline `{ let smelt_record = ..; SmeltUnknown::Object(SmeltObject::with_id(..)) }`
/// rebuild; new: it crosses through its explicit adapter, `.into_smelt_unknown_with(..)` handed the `null` erasure). The
/// guarantee pinned here is unchanged: the held `null` erases to `SmeltUnknown::Null`. The adapter body is the inline
/// rebuild (same id, same per-element erasure); Node parity in
/// `typed_container_erasure_adapter`.
///
/// Expectation corrected 2026-12 (bare `null` typed apart from `undefined`):
/// the record is `SmeltRecord<JsString, JsNull>` holding `JsNull` (old:
/// `SmeltRecord<JsString, ()>` holding `()`, which only the defining literal
/// could tell apart from `undefined`). The erasure is unchanged.
#[test]
fn an_object_literal_holding_null_still_erases_as_null() {
    let source = source_for(
        r"
export function erase(): unknown {
  const holder = { a: null };
  return holder;
}
",
    );
    assert_eq!(
        rust_fn(&source, "erase"),
        r#"fn erase() -> SmeltUnknown {
let holder: SmeltRecord<JsString, JsNull> = SmeltRecord::from([(JsString::from("a"), JsNull)]);
return holder.clone().into_smelt_unknown_with(|smelt_value| { let _ = smelt_value; SmeltUnknown::Null });
}"#
    );
}

/// A method reference captures its receiver, so each read is a fresh `Rc`;
/// every read links to one canonical id per (defining class, method).
#[test]
fn a_class_method_reference_links_one_canonical_identity() {
    let source = source_for(
        r"
class Greeter {
  greet(): string {
    return 'hi';
  }
}
export function methodOf(greeter: Greeter): unknown {
  return greeter.greet;
}
",
    );
    assert_eq!(
        rust_fn(&source, "method_of"),
        r#"fn method_of(greeter: Greeter) -> SmeltUnknown {
return ({ let smelt_receiver = greeter.clone(); let smelt_method: ::std::rc::Rc<dyn Fn(Vec<SmeltUnknown>) -> Result<SmeltUnknown, Box<dyn std::error::Error>>> = ::std::rc::Rc::new(move |smelt_args: Vec<SmeltUnknown>| Ok::<SmeltUnknown, Box<dyn std::error::Error>>(SmeltUnknown::String((smelt_receiver.greet()).into()))); smelt_link_function_identity_key(&smelt_method, smelt_method_identity("Greeter::greet")); smelt_register_function_length_once(&smelt_method, 0.0); SmeltUnknown::Function(smelt_method) }).clone();
}"#
    );
}

/// A keyed read that resolves to no property is `undefined`.
#[test]
fn an_absent_key_on_a_class_receiver_reads_as_undefined() {
    let source = source_for(
        r"
class Holder {
  value = 1;
}
export function readMissing(holder: Holder): unknown {
  return (holder as any)['nope'];
}
",
    );
    assert_eq!(
        rust_fn(&source, "read_missing"),
        r#"fn read_missing(holder: Holder) -> SmeltUnknown {
let _smelt_tmp_1: SmeltUnknown = { let smelt_object_value = holder; let smelt_struct_value = smelt_object_value.clone(); let mut smelt_object_entries = Vec::<(String, _)>::new(); smelt_object_entries.push(("value".to_owned(), SmeltUnknown::Number(smelt_object_value.value as f64))); smelt_object_entries.push(("__smelt_class".to_owned(), SmeltUnknown::String("Holder".into()))); SmeltUnknown::Object(SmeltObject::new(smelt_object_entries)) };
return match _smelt_tmp_1.clone() {
SmeltUnknown::Array(smelt_values) => smelt_get_array_field(&smelt_values, &JsString::from("nope").clone()),
SmeltUnknown::Object(smelt_values) => smelt_get_object_field(&smelt_values, &JsString::from("nope").clone()),
smelt_receiver @ SmeltUnknown::Function(_) => smelt_get_unknown_field(&smelt_receiver, &JsString::from("nope").clone()),
smelt_receiver => smelt_get_unknown_field(&smelt_receiver, &JsString::from("nope").clone()),
};
}"#
    );
}
