//! Emitted Rust for absence, narrowing and object truthiness.
//!
//! * `value ?? null` on an optional is the optional itself.
//! * A narrowed `Option<fn>` read at its function type unwraps.
//! * An optional read at an erased type parameter keeps its absence as
//!   `SmeltUnknown::Undefined` instead of asserting presence.
//! * A tuple passed where a list is expected collects into a list.
//! * Every object is truthy, maps and lists included.
//! * An all-nullish list instantiates a generic at `Option<JsNull>`, which the
//!   runtime can un-erase into.
//!
//! The values are checked against Node by the `truthiness_absence_identity`
//! fixture; these tests pin the emitted types.

use super::*;

/// `b ?? null` is `b` at its own optional type, for data and for functions.
/// Expectation corrected: it pinned `d.clone().clone().is_some_and(..)`; a second `.clone()` of an
/// owned temporary (and a clone taken only to test an `Option`) computes
/// nothing, so it now pins `d.as_ref().is_some_and(..)`.
///
/// Expectation corrected 2026-12 (bare `null` typed apart from `undefined`):
/// `d` is now `number | null`, the type the source writes, instead of
/// `number | undefined`, so the narrowed read goes through the null-absent
/// optional's read. Old: `d.clone().unwrap_or_else(|| 0.0)` into a temporary,
/// then `+ 1.0`, and a trailing `.clone()` of the already-owned unwrapped
/// callback. New: `d.unwrap_or(0.0) + 1.0` and no trailing clone. The
/// requirement is unchanged: `d` and `backoff` are `b` itself at
/// `Option<..>` (no erasure, no rebuild), and the narrowed read yields the
/// present value; Node parity in `truthiness_absence_identity`.
///
/// Expectation corrected 2026-12 (a truthiness test removes a bare `null`
/// arm too): `if (d)` now narrows `d` to `number` (and `backoff` to its
/// function), so the read is the narrowing's own unwrap into a temporary.
/// That unwrap renders the operand it moves, with no copy: old
/// `d.unwrap_or(0.0) + 1.0` and `backoff.clone().unwrap_or_else(..)`, new
/// `_smelt_tmp_4 = d.unwrap_or(0.0)` then `_smelt_tmp_4 + 1.0`, and
/// `backoff.unwrap_or_else(..)`. The requirement is unchanged.
#[test]
fn a_nullish_fallback_of_null_keeps_the_optional_value() {
    let source = source_for(
        r"
export function keepNumber(b?: number): number {
  const d = b ?? null
  if (d) return d + 1
  return -1
}
export function keepFunction(b?: (count: number) => number): number {
  const backoff = b ?? null
  if (backoff) return backoff(2)
  return -1
}
",
    );
    assert_eq!(
        [
            rust_fn(&source, "keep_number"),
            rust_fn(&source, "keep_function")
        ]
        .join("\n\n"),
        r#"fn keep_number(b: Option<f64>) -> f64 {
let _smelt_tmp_4: f64;
let _smelt_tmp_5: f64;
let _smelt_tmp_6: f64;
let d: Option<f64> = b;
let _smelt_tmp_3: bool = d.as_ref().is_some_and(|smelt_value| *smelt_value != 0.0 && !smelt_value.is_nan());
if _smelt_tmp_3 {
_smelt_tmp_4 = d.expect("optional value was absent after narrowing");
_smelt_tmp_5 = _smelt_tmp_4 + 1.0;
return _smelt_tmp_5;
} else {
_smelt_tmp_6 = -1.0;
return _smelt_tmp_6;
}
}

fn keep_function(b: Option<::std::rc::Rc<dyn Fn(f64) -> f64>>) -> f64 {
let _smelt_tmp_4: ::std::rc::Rc<dyn Fn(f64) -> f64>;
let _smelt_tmp_5: f64;
let _smelt_tmp_6: f64;
let backoff: Option<::std::rc::Rc<dyn Fn(f64) -> f64>> = b;
let _smelt_tmp_3: bool = !(backoff.is_none());
if _smelt_tmp_3 {
_smelt_tmp_4 = backoff.expect("optional value was absent after narrowing");
_smelt_tmp_5 = (_smelt_tmp_4)(2.0);
return _smelt_tmp_5;
} else {
_smelt_tmp_6 = -1.0;
return _smelt_tmp_6;
}
}"#
    );
}

/// A concrete `Option<Rc<dyn Fn>>` narrowed to its function stays concrete.
///
/// Expectation corrected 2026-12: the trailing `.clone()` of the owned
/// unwrapped callback is gone (see `a_nullish_fallback_of_null_keeps_the_optional_value`).
/// Corrected again 2026-12: the unwrap moves `backoff` instead of copying it
/// first. A presence test proved it, so it unwraps with `expect` and no default
/// callback stands in for it.
#[test]
fn a_narrowed_optional_function_unwraps_to_its_function() {
    let source = source_for(
        r"
export function callIt(b?: (count: number) => number): number {
  const backoff = b ?? null
  if (backoff) return backoff(2)
  return -1
}
",
    );
    assert_eq!(
        rust_fn(&source, "call_it"),
        r#"fn call_it(b: Option<::std::rc::Rc<dyn Fn(f64) -> f64>>) -> f64 {
let _smelt_tmp_4: ::std::rc::Rc<dyn Fn(f64) -> f64>;
let _smelt_tmp_5: f64;
let _smelt_tmp_6: f64;
let backoff: Option<::std::rc::Rc<dyn Fn(f64) -> f64>> = b;
let _smelt_tmp_3: bool = !(backoff.is_none());
if _smelt_tmp_3 {
_smelt_tmp_4 = backoff.expect("optional value was absent after narrowing");
_smelt_tmp_5 = (_smelt_tmp_4)(2.0);
return _smelt_tmp_5;
} else {
_smelt_tmp_6 = -1.0;
return _smelt_tmp_6;
}
}"#
    );
}

/// An optional read at a type parameter keeps an absent value rather than
/// panicking: what the instantiation spells `undefined` as, bound or not.
#[test]
fn an_optional_read_at_a_type_parameter_keeps_undefined() {
    let source = source_for(
        r"
export function orHeld<TDefault extends { size: number }>(value: any, defaultValue?: TDefault): TDefault {
  if (value === null) return defaultValue as TDefault
  return value
}
export function orDefault<TDefault = unknown>(value: any, defaultValue?: TDefault): TDefault {
  if (value === null) return defaultValue as TDefault
  return value
}
",
    );
    assert_eq!(
        rust_fn(&source, "or_default"),
        r"fn or_default<TDefault: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(value: SmeltUnknown, default_value: Option<TDefault>) -> TDefault {
let _smelt_tmp_3: TDefault;
let _smelt_tmp_2: bool = matches!(value, SmeltUnknown::Null);
if _smelt_tmp_2 {
_smelt_tmp_3 = default_value.unwrap_or_else(|| <TDefault as SmeltFromUnknown>::smelt_from_unknown(SmeltUnknown::Undefined));
return _smelt_tmp_3;
} else {
return <TDefault as SmeltFromUnknown>::smelt_from_unknown((value).into_smelt_unknown());
}
}"
    );
    assert_eq!(
        rust_fn(&source, "or_held"),
        r"fn or_held<TDefault: SmeltRecordacfcf51f0cb339dbLike + Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(value: SmeltUnknown, default_value: Option<TDefault>) -> TDefault {
let _smelt_tmp_2: bool = matches!(value, SmeltUnknown::Null);
if _smelt_tmp_2 {
return default_value.unwrap_or_else(|| <TDefault as SmeltFromUnknown>::smelt_from_unknown(SmeltUnknown::Undefined));
} else {
return <TDefault as SmeltFromUnknown>::smelt_from_unknown((value).into_smelt_unknown());
}
}"
    );
}

/// Tuples of any width passed to a list parameter become lists of their elements.
#[test]
fn a_tuple_argument_at_a_list_parameter_is_collected_into_a_list() {
    let source = source_for(
        r"
export function count(keys: string[]): number {
  return keys.length
}
export function useCount(): number {
  const t: [string, string] = ['a', 'b']
  return count([] as []) + count(t)
}
",
    );
    assert_eq!(
        rust_fn(&source, "use_count"),
        r#"fn use_count() -> f64 {
let _smelt_tmp_5: f64;
let t: (JsString, JsString) = (smelt_text!("a").clone(), smelt_text!("b").clone());
let _smelt_tmp_2: () = ();
let _smelt_tmp_3: f64 = count(SmeltList::with_id(smelt_next_object_id(), vec![]));
let _smelt_tmp_4: f64 = count(SmeltList::with_id(smelt_next_object_id(), vec![t.0, t.1]));
_smelt_tmp_5 = _smelt_tmp_3 + _smelt_tmp_4;
return _smelt_tmp_5;
}"#
    );
}

/// `!items` on a list is never true, so its branch goes; `!obj` on a record parameter tests
/// the absent value a caller may hand it.
#[test]
fn a_list_is_truthy_and_a_tested_record_may_be_absent() {
    let source = source_for(
        r"
export function size<TKey extends string | number | symbol, TValue>(obj: Record<TKey, TValue>): number {
  if (!obj) return -1
  return Object.keys(obj).length
}
export function size2(obj: Record<string, number>): number {
  if (!obj) return -1
  return Object.keys(obj).length
}
export function itemCount(items: number[]): number {
  if (!items) return -1
  return items.length
}
",
    );
    // `size`'s value parameter is unconstrained, so only its guard is pinned.
    assert!(
        rust_fn(&source, "size").contains("let _smelt_tmp_1: bool = !(obj.is_some());"),
        "{source}"
    );
    assert_eq!(
        [rust_fn(&source, "size2"), rust_fn(&source, "item_count")].join("\n\n"),
        r#"fn size2(obj: Option<SmeltRecord<JsString, f64>>) -> f64 {
let _smelt_tmp_2: f64;
let _smelt_tmp_3: SmeltRecord<JsString, f64>;
let _smelt_tmp_4: Vec<JsString>;
let _smelt_tmp_5: f64;
let _smelt_tmp_1: bool = !(obj.is_some());
if _smelt_tmp_1 {
_smelt_tmp_2 = -1.0;
return _smelt_tmp_2;
} else {
_smelt_tmp_3 = obj.expect("optional value was absent after narrowing");
_smelt_tmp_4 = Into::<Vec<_>>::into(_smelt_tmp_3.keys().filter(|smelt_key| !smelt_key.starts_with("__smelt_symbol") && smelt_is_for_in_record_key(&_smelt_tmp_3, smelt_key)).collect::<Vec<_>>());
_smelt_tmp_5 = _smelt_tmp_4.len() as f64;
return _smelt_tmp_5;
}
}

fn item_count(items: SmeltList<f64>) -> f64 {
let _smelt_tmp_3: f64;
_smelt_tmp_3 = items.len() as f64;
return _smelt_tmp_3;
}"#
    );
}

/// An all-nullish array literal instantiates a generic at a typed nullish
/// element, never at `SmeltUnknown`.
///
/// Expectation corrected 2026-12: `null` is now `JsNull`, distinct from
/// `undefined`'s `()`, so `null | undefined` is `Option<JsNull>` (old:
/// `Option<()>`, whose present unit was read as `null`). The requirement is
/// unchanged: a typed list the runtime can un-erase into, now through
/// `SmeltFromUnknown for JsNull`.
///
/// Corrected expectation: this test used to require the collapsed unit type
/// (`SmeltList<()>`), which cannot hold both values of `[null, undefined,
/// null]`: Node answers `uniq(..).length === 2`, and the unit list answered 1
/// (es-toolkit's `uniq` spec). The literal now takes `null | undefined`'s
/// optional, `Option<()>` (present unit is `null`), as the annotation
/// `(null | undefined)[]` already did, so the requirement it guards -- a typed
/// list the runtime can un-erase into -- still holds, at the type that keeps
/// the two values apart (`fixtures/node-parity/null_undefined_inferred_joins`).
#[test]
fn an_all_nullish_list_instantiates_a_generic_at_unit() {
    let source = source_for(
        r"
export function uniq<T>(arr: readonly T[]): T[] { return Array.from(new Set(arr)) }
console.log(uniq([null, undefined, null]).length)
",
    );
    assert!(
        source.contains("impl SmeltFromUnknown for JsNull"),
        "{source}"
    );
    // The result is read only by `.length` in its own frame, so it is held
    // in a plain `Vec` (`emitter::vec_list_locals`) taken from `uniq`'s list.
    assert!(
        source.contains(": Vec<Option<JsNull>> = Into::<Vec<_>>::into(uniq("),
        "{source}"
    );
    assert!(
        !source.contains("SmeltList<SmeltUnknown> = uniq(")
            && !source.contains("Vec<SmeltUnknown> = Into::<Vec<_>>::into(uniq("),
        "{source}"
    );
}
