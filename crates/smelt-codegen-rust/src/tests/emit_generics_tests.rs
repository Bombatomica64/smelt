//! Generated Rust for generic functions and type parameters.
//!
//! A program here that holds no erased value bounds its type parameters
//! `Clone + Default + 'static`: the erasure traits exist only with the erased
//! carrier (`classes::generated_type_param_bounds`). These tests used to pin the
//! full set (`+ IntoSmeltUnknown + SmeltFromUnknown`), which every generic item
//! carried because the carrier was then demanded by any generic item at all;
//! the carrier-free emission is checked against its own text
//! (`crate_builder::emit_root`), so the shorter set cannot reach a body that
//! converts a `T`.

use super::*;

/// A generic erased to SmeltUnknown must not rebuild an array to cross an erased boundary.
#[test]
fn erased_generic_list_arguments_and_returns_do_not_copy_elements() {
    let source = source_for(include_str!("../../tests/fixtures/erased_generic_list.ts"));
    assert!(
        !source.contains(".map(|value| value).collect::<Vec<_>>()"),
        "passing an unknown list to an erased generic must not rebuild its storage"
    );
    for signature in ["fn dispatch(", "fn erase_array("] {
        let body = emitted_function_body(&source, signature);
        assert!(
            body.contains("SmeltUnknown::Array("),
            "the fixture must exercise array erasure: {body}"
        );
        assert!(
            !body.contains("let smelt_values: Vec<_>"),
            "an already-erased array must share storage rather than copy every element: {body}"
        );
        assert!(
            body.contains(&format!(
                "SmeltUnknown::Array({ERASED_GENERIC_ARRAY_ALIAS_FN}("
            )),
            "the alias goes through the named boundary helper the SmeltUnknown report keys on: {body}"
        );
    }
    // The helpers pin `SmeltUnknown` elements, so a crate that reached them
    // with any other element type would not compile.
    assert!(
        source.contains(&format!(
            "fn {ERASED_GENERIC_LIST_ALIAS_FN}(list: impl Into<SmeltList<SmeltUnknown>>) -> SmeltList<SmeltUnknown>"
        )),
        "{source}"
    );
    assert!(
        source.contains(&format!(
            "fn {ERASED_GENERIC_ARRAY_ALIAS_FN}(list: impl Into<SmeltArray>) -> SmeltArray"
        )),
        "{source}"
    );
}

/// An erased generic `T[]` leaving the erased-generic ABI into an `unknown[]`
/// slot takes the named list alias helper: same buffer, no per-element copy.
/// One whose items nothing inspects stays a Rust generic, and links its list.
#[test]
fn erased_generic_list_into_unknown_list_takes_the_alias_helper() {
    let source = source_for(
        r"
export function forward<T>(data: T[]): unknown[] {
  if (data.join() === 'nothing') return [];
  return data
}
export function handOver<T>(data: T[]): unknown[] {
  return data
}
",
    );
    let linked = emitted_function_body(&source, "fn hand_over");
    assert!(
        linked.starts_with("fn hand_over<T: ")
            && linked.contains("into_linked_unknown_list(<T as SmeltFromUnknown>::LIST_ITEM_KIND"),
        "a list of a Rust generic is linked to the `unknown[]` it is: {linked}"
    );
    let body = emitted_function_body(&source, "fn forward");
    assert!(
        body.contains(&format!("{ERASED_GENERIC_LIST_ALIAS_FN}(")),
        "an erased `T[]` already has the `unknown[]` representation: {body}"
    );
    assert!(
        !body.contains("collect::<Vec<_>>()"),
        "an erased `T[]` must reach an `unknown[]` slot without a rebuild: {body}"
    );
}

/// A list argument coerced into an erased callee's `T[]` slot is judged on two
/// scopes: the operand at the caller's own scope, the slot at the callee seam's.
///
/// `Holder<T>` declares a `T` and so does `eraseArray<T>`; type parameters are
/// name-interned, so the caller's scope spells the callee's `T` even though the
/// erased callee's slot is `SmeltList<SmeltUnknown>`. Judging the slot at the
/// caller's scope rebuilds an array that already has the slot's representation
/// (and loses its identity); judging the operand at the callee's scope would
/// alias a real `SmeltList<T>` into a `SmeltList<SmeltUnknown>` slot.
#[test]
fn erased_generic_list_argument_judges_each_side_at_its_own_scope() {
    let source = source_for(include_str!("../../tests/fixtures/erased_generic_list.ts"));
    let method_body = |signature: &str| {
        let start = source
            .find(signature)
            .unwrap_or_else(|| panic!("generated source declares `{signature}`:\n{source}"));
        let rest = source.get(start..).unwrap_or_default();
        let end = rest
            .find("\n    }\n")
            .map_or(rest.len(), |offset| offset.saturating_add(7));
        rest.get(..end).unwrap_or(rest).to_owned()
    };
    let share = method_body("fn share(");
    assert!(
        share.contains("Into::<SmeltList<_>>::into("),
        "an erased array already has the erased slot's representation: {share}"
    );
    assert!(
        !share.contains("collect::<Vec<_>>()"),
        "an erased array must reach an erased slot without a rebuild: {share}"
    );
    let share_own = method_body("fn share_own(");
    assert!(
        !share_own.contains("Into::<SmeltList<_>>::into(")
            && !share_own.contains(ERASED_GENERIC_LIST_ALIAS_FN),
        "the class's own `SmeltList<T>` is not the erased slot's representation: {share_own}"
    );
    assert!(
        share_own.contains("(smelt_value).smelt_into_shared_unknown()"),
        "each `T` element must be converted into the erased slot, keeping a \
         mutable element one object: {share_own}"
    );
}

/// An implicit constructor over a generic base forwards the base constructor's parameters
/// at the derived class's `extends` type arguments: `extends Box<string>` substitutes `T`,
/// so the forwarded parameter is a `JsString`.
#[test]
fn an_implicit_constructor_over_a_generic_base_forwards_typed_parameters() {
    let source = source_for(
        r#"
class Box<T> {
  constructor(public value: T) {}
}
class StringBox extends Box<string> {}
const withArg = new StringBox("value");
"#,
    );

    assert!(
        source.contains("fn new(value: JsString) -> Self"),
        "{source}"
    );
    assert!(
        source.contains("Self::__smelt_init_Box_(this, "),
        "`Box` is renamed `Box_` so it does not shadow Rust's `Box`:\n{source}"
    );
    assert!(
        !source.contains("Self::__smelt_init_Box_(this, SmeltUnknown"),
        "the argument stays at the bound `JsString`:\n{source}"
    );
}

#[test]
fn emits_generic_interface_storage_with_phantom_parameter() {
    let source = source_for(
        r"
interface Boxed<T> {
  value: T;
}
const boxed: Boxed<number> = { value: 1 };
const copied: Boxed<number> = boxed;
console.log(copied.value);
",
    );

    assert_eq!(
        rust_items(&source, &["struct Boxed<T>"]),
        r"struct Boxed<T> {
value: T,
_smelt_phantom: ::std::marker::PhantomData<(T)>,
}"
    );
    assert!(source.contains("boxed: Boxed<f64>"), "{source}");
}

#[test]
fn emits_array_entries_for_guarded_erased_generic() {
    let source = source_for(
        r"
function copy<T>(value: T): unknown[] {
  const copied: unknown[] = [];
  if (Array.isArray(value)) {
    for (const [index, item] of value.entries()) {
      copied[index] = item;
    }
  }
  return copied;
}
",
    );

    // The pairs are made as the loop goes on, from the array itself.
    assert!(source.contains("smelt_index_number(value, "), "{source}");
    assert!(
        !source.contains("Vec<(i64, SmeltUnknown)> = Default::default()"),
        "{source}"
    );
}

/// The bound is a template literal type so that `S` stays erased: a parameter bounded by
/// the bare `string` keyword is a `JsString` (`lowering/ty/primitive_params.rs`, covered by
/// `primitive_bounded_type_param_is_the_primitive`), and this test is about the index read
/// off an ERASED string. It was written with `S extends string` when that erased too.
#[test]
fn emits_runtime_index_for_erased_string_generics() {
    let source = source_for(
        r"
function first<S extends `a${string}`>(value: S): string {
  return value[0];
}
",
    );

    assert!(source.contains("SmeltUnknown::String(value)"), "{source}");
    assert!(source.contains("smelt_index_number(value, "), "{source}");
    assert!(!source.contains("SmeltUnknown::Null.clone()"), "{source}");
}

#[test]
fn adapts_generic_record_fields_with_instantiated_payload_types() {
    let source = source_for(
        r"
type MatchFnResult<T> = { value: T; rest: string };

declare const genericResult: MatchFnResult<unknown>;
const numericResult = genericResult as MatchFnResult<number>;
const value = numericResult.value;
",
    );

    assert!(
        source.contains("SmeltUnknown::Number(value) => value"),
        "{source}"
    );
    assert!(!source.contains("let value: SmeltUnknown"), "{source}");
}

#[test]
fn instantiates_generic_option_defaults_without_leaking_type_params() {
    let source = source_for(
        r"
interface ContextOptions<DateType extends Date = Date> {
  in?: (value: unknown) => DateType;
}

interface ParseOptions<DateType extends Date = Date> extends ContextOptions<DateType> {
  token?: string;
}

interface IsMatchOptions {
  token?: string;
}

function parseValue(options?: ParseOptions<unknown>): unknown {
  return options?.token ?? null;
}

function isMatch(options?: IsMatchOptions): unknown {
  return parseValue(options);
}
",
    );

    assert!(
        source.contains("None::<::std::rc::Rc<dyn Fn(&SmeltUnknown) -> SmeltUnknown>>"),
        "generic callback defaults should use the instantiated option payload: {source}"
    );
    assert!(
        source.contains(
            "ParseOptions { in_: None::<::std::rc::Rc<dyn Fn(&SmeltUnknown) -> SmeltUnknown>>"
        ),
        "struct literal defaults must not leak declaration type parameters: {source}"
    );
}

#[test]
fn emits_spread_sort_for_erased_iterable_generic() {
    let source = source_for(
        r"
type IterableContainer<T> = readonly T[];

const numberComparator = (a: number, b: number): number => a - b;

function sorted<T extends IterableContainer<number>>(data: T): unknown {
  return [...data].sort(numberComparator);
}
",
    );

    // The spread of the erased, list-constrained `data` materializes a fresh,
    // CONCRETE `Vec<f64>` (its `SmeltUnknown` elements unwrapped to the `number`
    // element type from the `IterableContainer<number>` constraint) instead of
    // staying an erased alias. That concrete binding is what lets the following
    // `.sort(cmp)` take the typed in-place path rather than the dynamic path
    // whose sorted result is discarded.
    assert!(source.contains(": SmeltList<f64> ="), "{source}");
    assert!(source.contains(".sort_by(|left, right|"), "{source}");
}

#[test]
fn emits_generic_iterable_spread_concat_through_unknown_lists() {
    let source = source_for(
        r"
function concatImplementation<T1, T2>(arr1: T1, arr2: T2): unknown[] {
  return [...arr1 as unknown[], ...arr2 as unknown[]];
}
",
    );

    // Old requirement: the concatenation is spelled `.iter().cloned().chain(`.
    // New (Dec 11, last-read buffer reuse): an operand read for the last time
    // gives its buffer to the result (`smelt_concat.extend(`), so either
    // spelling of a real concatenation satisfies what this test guards.
    assert!(
        source.contains(".iter().cloned().chain(") || source.contains("smelt_concat.extend("),
        "generic iterable spread concat should not collapse to a default vector: {source}"
    );
    assert!(
        !source.contains("return Default::default();"),
        "generic iterable spread concat should preserve the unknown array values: {source}"
    );
}

#[test]
fn lowers_object_has_own_on_optional_array_and_generic_receivers() {
    // `Object.hasOwn` lowers for an array, an optional record and a generic `T extends object`
    // receiver; the receiver types stay as declared. Behaviour is in the `generics_behaviour`
    // node-parity fixture.
    let source = source_for(
        r"
export function indexPresent(arr: number[], i: number): boolean {
  return Object.hasOwn(arr, i);
}
export function keyPresent(obj?: Record<string, number>, key?: string): boolean {
  return obj != null && key != null && Object.hasOwn(obj, key);
}
export function genericKey<T extends object>(object: T, key: string): boolean {
  return Object.hasOwn(object, key);
}
",
    );

    assert_eq!(
        rust_items(
            &source,
            &["sig index_present", "sig key_present", "sig generic_key"]
        ),
        r"fn index_present(arr: SmeltList<f64>, i: f64) -> bool

fn key_present(obj: Option<SmeltRecord<JsString, f64>>, key: Option<JsString>) -> bool

fn generic_key(object: SmeltUnknown, key: JsString) -> bool"
    );
}

#[test]
fn lowers_for_in_over_generic_object_receiver() {
    // `for...in` over a type-parameter receiver iterates its keys; the signature keeps the
    // concrete `string[]` result. Behaviour is in the `generics_behaviour` node-parity fixture.
    //
    // Old requirement: `keys_of(object: SmeltUnknown)`, because the key walk renders through the
    // erased carrier. New requirement: `keys_of<T>(object: T)`. The walk erases the bare `T`
    // once through `IntoSmeltUnknown` (the boundary adapter every lifted parameter carries) and
    // only reads its keys, so nothing a caller observes changes, and callers keep their concrete
    // argument type. Checked against Node: `keysOf({ a: 1, b: 2 })` prints `a,b` in both.
    let source = source_for(
        r"
export function keysOf<T>(object: T): string[] {
  const out: string[] = [];
  for (const key in object) {
    out.push(key);
  }
  return out;
}
",
    );

    assert_eq!(
        rust_items(&source, &["sig keys_of"]),
        r"fn keys_of<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(object: T) -> SmeltList<JsString>"
    );
}

#[test]
fn record_to_generic_struct_adapter_erases_out_of_scope_type_params() {
    // A record adapted into a parameterized callable interface at a non-generic call site must not
    // spell the interface's own type parameters, which are not in scope there. An interface with
    // several call signatures of different arities stores the erased variadic callable.
    let source = source_for(
        r"
interface CurriedFunction1<T1, R> {
  (): CurriedFunction1<T1, R>;
  (t1: T1): R;
  tag: string;
}
export function makeCurried(): CurriedFunction1<number, string> {
  const built: CurriedFunction1<number, string> = { tag: 'x' } as CurriedFunction1<number, string>;
  return built;
}
",
    );

    let body = rust_fn(&source, "make_curried");
    assert!(
        body.contains("__smelt_call: SmeltErasedFunction"),
        "an overloaded callable interface's slot is the erased variadic callable, leaving no interface type argument to fall out of scope: {body}"
    );
    assert!(
        !body.contains("CurriedFunction1<T1"),
        "a non-generic caller never spells the interface's own `T1`: {body}"
    );
}

#[test]
fn generic_mut_list_forwarded_to_erased_callee_is_linked() {
    // A generic function forwarding its `&mut T[]` into an erased helper hands it the erased list
    // linked to its own, because `&mut` is invariant: what the helper writes is in both. The
    // caller stays generic.
    let source = source_for(
        r#"
function eraseInto(target: unknown[], value: unknown): void {
  target.push(value);
}
export function pushTyped<T>(arr: T[], value: T): T[] {
  eraseInto(arr, value);
  return arr;
}
export function useNums(): number[] {
  const xs: number[] = [1, 2, 3];
  return pushTyped(xs, 4);
}
export function useStrs(): string[] {
  const ys: string[] = [""];
  return pushTyped(ys, "a");
}
"#,
    );

    assert!(
        rust_items(&source, &["sig push_typed"]).starts_with("fn push_typed<T"),
        "the forwarding function must stay generic: {source}"
    );
    let body = rust_fn(&source, "push_typed");
    assert!(
        body.contains("smelt_mut_arg_0")
            && body.contains("into_linked_unknown_list(<T as SmeltFromUnknown>::LIST_ITEM_KIND"),
        "the forwarded &mut list must be linked to the erased one: {body}"
    );
    assert!(
        rust_fn(&source, "use_nums").contains("push_typed(&mut xs, 4.0)"),
        "the value argument binds `T` at its own type, like the list beside it:\n{source}"
    );
}

#[test]
fn plain_local_mut_list_argument_to_generic_callee_passes_elements_through() {
    // A concrete local list passed to a mutating generic callee binds `T` from the caller's type:
    // the callee borrows the caller's local directly, with no conversion, copy or write-back. A
    // local borrowed mutably is declared `mut`.
    let source = source_for(
        r"
function dropFirst<T>(arr: T[]): T[] {
  return arr.splice(0, 1);
}
export function useDrop(): number[] {
  const xs: number[] = [1, 2, 3];
  dropFirst(xs);
  return xs;
}
export function useDropStrings(): string[] {
  const ys: string[] = ['a', 'b'];
  dropFirst(ys);
  return ys;
}
",
    );

    assert_eq!(
        rust_items(
            &source,
            &["sig drop_first", "fn use_drop", "fn use_drop_strings"]
        ),
        r#"fn drop_first<T: Clone + Default + 'static>(mut arr: &mut SmeltList<T>) -> SmeltList<T>

fn use_drop() -> SmeltList<f64> {
let mut xs: SmeltList<f64> = SmeltList::from({ let smelt_list_items: Vec<f64> = vec![1.0, 2.0, 3.0]; smelt_list_items });
let _smelt_tmp_2: SmeltList<f64> = { let smelt_mut_call_result = drop_first(&mut xs); smelt_mut_call_result };
return xs;
}

fn use_drop_strings() -> SmeltList<JsString> {
let mut ys: SmeltList<JsString> = SmeltList::from({ let smelt_list_items: Vec<JsString> = vec![smelt_text!("a").clone(), smelt_text!("b").clone()]; smelt_list_items });
let _smelt_tmp_2: SmeltList<JsString> = { let smelt_mut_call_result = drop_first(&mut ys); smelt_mut_call_result };
return ys;
}"#
    );
}

#[test]
fn generic_class_return_of_a_monomorphized_mut_list_call_passes_through() {
    // `Holder<T>` returned from a monomorphized mutating callee is already the destination type,
    // so it passes through unchanged rather than being rebuilt field by field.
    let source = source_for(
        r"
class Holder<T> {
  value: T;
  constructor(value: T) {
    this.value = value;
  }
}
function takeHeld<T>(arr: T[]): Holder<T> {
  return new Holder(arr.splice(0, 1)[0]);
}
export function useTake(): number {
  const ys: number[] = [4, 5];
  const held = takeHeld(ys);
  return held.value + ys.length;
}
",
    );

    assert_eq!(
        rust_items(&source, &["sig take_held", "fn use_take"]),
        r"fn take_held<T: Clone + Default + 'static>(mut arr: &mut SmeltList<T>) -> Holder<T>

fn use_take() -> f64 {
let held: Holder<f64>;
let _smelt_tmp_4: f64;
let _smelt_tmp_5: f64;
let mut ys: SmeltList<f64> = SmeltList::from({ let smelt_list_items: Vec<f64> = vec![4.0, 5.0]; smelt_list_items });
let _smelt_tmp_3: Holder<f64> = { let smelt_mut_call_result = take_held(&mut ys); smelt_mut_call_result };
held = _smelt_tmp_3;
_smelt_tmp_4 = ys.len() as f64;
_smelt_tmp_5 = held.value + _smelt_tmp_4;
return _smelt_tmp_5;
}"
    );
}

/// A generic base's constructor runs over the derived instance. No base value is built, so
/// the base's type arguments never have to fit the derived class's flattened layout.
#[test]
fn generic_base_constructor_runs_over_the_derived_instance() {
    let source = source_for(
        r"
class AppBase<E = string> {
  prefix: string = '';
  handle: (path: string) => string;
  constructor(label: string) {
    this.handle = (path: string) => label + this.prefix + path;
  }
}
class App<E = string> extends AppBase<E> {
  constructor() {
    super('app');
    this.prefix = '/api';
  }
}
console.log(new App<number>().handle('/x'));
",
    );

    assert!(
        source.contains("Self::__smelt_init_AppBase(this, smelt_text!(\"app\").clone())"),
        "{source}"
    );
    assert!(
        source.contains("fn __smelt_init_AppBase(smelt_receiver: Self, label: JsString)"),
        "{source}"
    );
}

/// An unannotated arrow passed to a generic function is contextually typed from the
/// instantiation its sibling arguments imply, not from the callee's raw type parameters, so
/// the call site stays concrete with no erasure round-trip.
#[test]
fn unannotated_arrow_into_generic_callee_stays_concrete() {
    let source = source_for(
        r"
function mapArr<T, U>(arr: T[], fn: (item: T) => U): U[] {
  const out: U[] = [];
  for (const item of arr) { out.push(fn(item)); }
  return out;
}
const nums: number[] = [1, 2, 3];
const doubled = mapArr(nums, (x) => x * 2);
",
    );

    let main_body = source
        .split("fn main()")
        .nth(1)
        .unwrap_or_else(|| panic!("expected a generated `main`:\n{source}"));
    assert!(
        !main_body.contains("SmeltUnknown"),
        "the call site must stay concrete, with no erasure round-trip:\n{source}"
    );
    assert!(
        main_body.contains("|&closure_arg_0: &f64| -> f64"),
        "the arrow parameter must be contextually typed as `f64`:\n{source}"
    );
    assert!(
        main_body.contains("SmeltList<f64>"),
        "the concrete argument must not be re-erased to call the instantiation:\n{source}"
    );
}

/// A constrained type parameter is generic beside its siblings, whatever one call gives it.
///
/// Corrected expectation. Old requirement: `K` erases, as the record the call's callback answers
/// is not of the type of its bound. New requirement: that call alone is made at the erased value.
#[test]
fn constrained_type_param_is_generic_whatever_a_call_gives_it() {
    let source = source_for(
        r"
function pickFirst<T, K extends { tag: string }>(arr: T[], key: (item: T) => K, fallback: T): T {
  if (arr.length > 0) { return arr[0]; }
  return fallback;
}
const nums: number[] = [1, 2, 3];
const v = pickFirst(nums, (n) => ({ tag: n > 1 ? 'big' : 'small' }), 0);
",
    );

    let signature = rust_items(&source, &["sig pick_first"]);
    assert!(
        signature.contains("K: SmeltRecord")
            && signature.contains(
                "F0: Fn(&T) -> K + ?Sized>(arr: &SmeltList<T>, key: &F0, fallback: T) -> T"
            ),
        "{signature}"
    );
}

/// A callback whose only home for `T` is its *return* lifts as `&F0` with an
/// `F0: Fn() -> R<T>` bound whatever the return's shape: `() => T[]` always
/// did, and `() => Generator<T>` must too.
///
/// Old requirement: the signature check read only the parameter text
/// (`mk: &F0`), so a body judged through MIR (a `for...of` over the
/// generator) was demoted to `&dyn Fn() -> SmeltGenerator<SmeltUnknown, ..>`
/// for lack of a spelled `T`. New requirement: the `F{n}` bound spells the type
/// parameters its callback carries, the same as a value parameter does, since
/// the caller's closure pins them through it.
#[test]
fn callback_returning_a_generator_lifts_like_one_returning_an_array() {
    let source = source_for(
        r"
function headOf<T>(mk: () => T[]): T { return mk()[0]; }
function firstK<T>(mk: () => Generator<T>, k: number): T[] {
  const out: T[] = [];
  for (const x of mk()) { if (out.length >= k) break; out.push(x); }
  return out;
}
function* nat(): Generator<number> { let i = 0; while (true) { yield i++; } }
console.log(headOf(() => [3, 4]));
console.log(firstK(nat, 3).join(','));
",
    );

    assert_eq!(
        rust_items(&source, &["sig head_of", "sig first_k"]),
        r"fn head_of<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static, F0: Fn() -> SmeltList<T> + ?Sized>(mk: &F0) -> T

fn first_k<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static, F0: Fn() -> SmeltGenerator<T, (), SmeltUnknown> + ?Sized>(mk: &F0, k: f64) -> Result<SmeltList<T>, Box<dyn std::error::Error>>"
    );
    // The call site binds `T = f64` from the generator argument and passes it
    // straight through, with no erasure round-trip of the result.
    let main_body = source
        .split("fn main()")
        .nth(1)
        .unwrap_or_else(|| panic!("expected a generated `main`:\n{source}"));
    assert!(
        main_body.contains(": SmeltList<f64> = first_k("),
        "the call site must bind `T` from the generator's yield type:\n{source}"
    );
}

/// A type parameter whose TEXT is asked inside a closure body, of an element that may be
/// missing, does not lift even when the enclosing function body only moves it: only the
/// erased carrier has the text of a missing one.
///
/// The closure used to ask `typeof item === 'string'`. That question is now a scalar
/// inspection answered on an erased copy (`crate::generic_inspection`, covered by
/// `scalar_inspection_of_a_type_param_keeps_it_generic`), and so is a comparison with an
/// element (`an_element_compared_inside_a_closure_keeps_the_type_param`).
///
/// Old requirement: the whole function erased, `K extends PropertyKey` included
/// (`fn scan(arr: SmeltList<SmeltUnknown>, key: &dyn Fn(&SmeltUnknown) -> SmeltUnknown)`).
/// New requirement: `K`, a key space, lifts with `SmeltToPropKey`, and a lift with such a
/// parameter is judged per parameter (`crate::type_param_uses`), so the
/// `T` asked for its text still erases alone, which is what this test pins.
#[test]
fn type_param_inspected_inside_a_closure_does_not_lift() {
    // The generic parameter list must be absent and the inspected `T` must not reach the
    // parameters.
    let source = source_for(
        r"
function scan<T, K extends PropertyKey>(arr: T[], key: (item: T) => K): T[] {
  const out: T[] = [];
  arr.forEach((item) => { const last = arr[9]; if (String(last) === 'a') { out.push(item); } });
  return out;
}
const r = scan(['a', 'b'], (s) => 'k');
",
    );

    assert_eq!(
        rust_items(&source, &["sig scan"]),
        r"fn scan<K: SmeltToPropKey + Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static, F0: Fn(&SmeltUnknown) -> K + ?Sized>(arr: &SmeltList<SmeltUnknown>, key: &F0) -> SmeltList<SmeltUnknown>"
    );
}

/// An element compared inside a closure body is held as an option, which says whether it is
/// there, so the function keeps its type parameter.
///
/// Old requirement: the comparison erased `T`, since a missing element was a default in a
/// typed list.
#[test]
fn an_element_compared_inside_a_closure_keeps_the_type_param() {
    let source = source_for(
        r"
function scan<T>(arr: T[]): T[] {
  const out: T[] = [];
  arr.forEach((item) => { if (item === arr[0]) { out.push(item); } });
  return out;
}
const r = scan(['a', 'b']);
",
    );

    assert_eq!(
        rust_items(&source, &["sig scan"]),
        r"fn scan<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(arr: &SmeltList<T>) -> SmeltList<T>"
    );
}

/// A scalar inspection of a bare `T` value keeps `T` generic (`crate::generic_inspection`):
/// absence, `typeof` (directly and as a guard inside a closure) and truthiness. Copies of two
/// values say whether they are equal (`asks_of_copies`). The text of a list of `T` reads its
/// items, and keeps the function erased.
///
/// Corrected expectation: `same` used to be the erased one; a copy of an object is a handle on
/// it, so the copies are identical where the values are.
///
/// Planted defect: with `is_scalar_inspection` answering `false`, `is_nil`, `kind`, `truthy`
/// and `strings` lose their generics and this test fails.
#[test]
fn scalar_inspection_of_a_type_param_keeps_it_generic() {
    let source = source_for(
        r"
export function isNil<T>(value: T): boolean { return value == null; }
export function kind<T>(value: T): string { return typeof value; }
export function truthy<T>(value: T, fallback: T): T { return value ? value : fallback; }
export function strings<T>(items: T[]): T[] {
  const out: T[] = [];
  items.forEach((item) => { if (typeof item === 'string') { out.push(item); } });
  return out;
}
export function same<T>(left: T, right: T): boolean { return left === right; }
export function text<T>(items: T[]): string { return items.join(); }
console.log(isNil(1), kind(2), truthy(0, 3), strings(['a']).length, same(1, 2), text([1]));
",
    );

    assert_eq!(
        rust_items(
            &source,
            &[
                "sig is_nil",
                "sig kind",
                "sig truthy",
                "sig strings",
                "sig same",
                "sig text"
            ]
        ),
        r"fn is_nil<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(value: T) -> bool

fn kind<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(value: T) -> JsString

fn truthy<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(value: T, fallback: T) -> T

fn strings<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(items: SmeltList<T>) -> SmeltList<T>

fn same<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(left: T, right: T) -> bool

fn text(items: SmeltList<SmeltUnknown>) -> JsString"
    );
    // The absent side of the test is never recovered as a `T`.
    assert!(source.contains("value.smelt_is_nullish()"), "{source}");
}

/// The text of a bare `T` value is a question too: `String(x)`, a template, and `+` with a string
/// beside it. `x + x` is arithmetic on what the `T` holds and keeps the function erased.
///
/// Planted defect: accepting `+` without a string beside the `T` makes `doubled` generic.
#[test]
fn the_text_of_a_type_param_keeps_it_generic_and_addition_does_not() {
    let source = source_for(
        r"
export function text<T>(value: T): string { return String(value); }
export function labelled<T>(value: T): string { return 'v' + value; }
export function doubled(value: any) { return value + value; }
console.log(text(1), labelled(2), doubled(3));
",
    );

    assert_eq!(
        rust_items(&source, &["sig text", "sig labelled", "sig doubled"]),
        r"fn text<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(value: T) -> JsString

fn labelled<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(value: T) -> JsString

fn doubled(value: SmeltUnknown) -> SmeltUnknown"
    );
}

/// A function asks for the text of its `T` typed only when no `T` it holds can be missing.
///
/// Each function below makes a missing element one way (a read past the end, a callee, a callee
/// that fills its argument, a record key put in a `T`, a gap, an unknown function's answer). The element is `undefined` in JavaScript and a default in a
/// typed list, so they stay erased. A read inside its bounds and a closure's own answer are there.
#[test]
fn the_text_of_a_type_param_beside_a_missing_element_stays_erased() {
    let source = source_for(
        r#"
interface Slot<T> { v: T }
function first<T>(items: T[]): T { return items[0]; }
function fill<T>(slot: Slot<T>, items: T[]): void { slot.v = items[0]; }
function read<T>(items: T[]): string { const item = items[0]; return String(item); }
function call<T>(items: T[]): string { return String(first(items)); }
function refilled<T>(items: T[], one: T): string { const slot: Slot<T> = { v: one }; fill(slot, items); return String(slot.v); }
function keyed<T>(items: Record<string, T>, one: T): string { let item = one; item = items["k"]; return String(item); }
function pushed<T>(items: Record<string, T>): string { const all: T[] = []; all.push(items["k"]); let out = ""; for (const item of all) out += String(item); return out; }
function recorded<T>(items: Record<string, T>): string { const slot: Slot<T> = { v: items["k"] }; return String(slot.v); }
function handed<T>(items: Record<string, T>): string { return honest(items) + String(same(items["k"])); }
function same<T>(value: T): T { return value; }
function honest<T>(items: Record<string, T>): string { const item = items["k"]; return String(item); }
function gap<T>(one: T): string { const items: T[] = []; items[2] = one; let all = ""; for (const item of items) all += String(item); return all; }
function ordered<T>(one: T): number { const items: T[] = []; items[2] = one; items.sort(); return items.length; }
function whole<T>(items: T[]): number { items.sort(); return items.length; }
function given<T>(items: T[], pick: (items: T[]) => T): string { return String(pick(items)); }
function beside<T, K>(items: T[], key: K): string { console.log(first(items)); return String(key); }
function looped<T>(items: T[]): string { let all = ""; for (const item of items) all += String(item); return all; }
function present<T>(item?: T): string { if (item === undefined) return "none"; const found: T = item; return String(found); }
function forced<T>(item?: T): string { const found: T = item!; return String(found); }
function own<T>(one: T): string { const get = () => one; return String(get()); }
console.log(read(["a"]), call(["a"]), refilled(["a"], "b"), keyed({ k: "a" }, "b"), pushed({ k: "a" }), honest({ k: "a" }), recorded({ k: "a" }), handed({ k: "a" }), gap("a"));
console.log(given(["a"], (items) => items[0]), beside(["a"], 1), looped(["a"]), ordered("a"), whole(["a"]), own("a"), present("a"), forced("a"));
"#,
    );

    for name in [
        "read", "call", "refilled", "keyed", "pushed", "recorded", "gap", "ordered", "given",
        "forced",
    ] {
        assert!(
            !source.contains(&format!("fn {name}<")),
            "`{name}` is generic:\n{source}"
        );
    }
    // `beside` prints a missing `T`, and asks for the text of its `key`, which no
    // missing element reaches.
    assert!(
        source.contains("fn beside<K: ")
            && source.contains("(items: &SmeltList<SmeltUnknown>, key: K) -> JsString"),
        "`beside` is not generic over its key alone:\n{source}"
    );
    // `handed` gives a missing element to `same`. It is generic where the checker says at
    // which type (`a_tested_element_of_a_type_parameter_is_an_option`), which nothing does here.
    for name in ["looped", "own", "honest", "present"] {
        assert!(
            source.contains(&format!("fn {name}<T: ")),
            "`{name}` is erased:\n{source}"
        );
    }
}

/// A type parameter moved into an `unknown[]` slot still lifts.
///
/// Old requirement: `collect` stayed erased, because the erased list could not reach the
/// `Fn(SmeltList<T>)` bound (es-toolkit's `unzipWith` failed to compile that way). New
/// requirement: `collect<T, F0: Fn(&SmeltList<T>)>`. Each bare `T` crosses into the
/// `unknown[]` slot through `IntoSmeltUnknown`, and the erased list is recovered at the
/// callback through `SmeltFromUnknown`. `group` is a fresh local the body never reads after
/// handing it on, so the recovered copy is unobservable. Checked against Node: a callback that
/// keeps and mutates its argument sees the same lengths in both.
///
/// Old requirement for `K extends PropertyKey`: erased (`-> SmeltUnknown`, `SmeltList<
/// SmeltUnknown>`). New requirement: a key space lifts with `SmeltToPropKey`
/// (`bound_traits::constraint_is_property_key`), so `K` is generic beside `T`.
#[test]
fn type_param_moved_into_an_erased_container_lifts() {
    let source = source_for(
        r"
function collect<T, K extends PropertyKey>(rows: T[][], key: (vals: T[]) => K): K[] {
  const out: K[] = [];
  for (let i = 0; i < rows.length; i++) {
    const group = new Array(rows.length);
    for (let j = 0; j < rows.length; j++) { group[j] = rows[j][i]; }
    out.push(key(group));
  }
  return out;
}
const r = collect([[1, 2]], (v) => 'k');
",
    );

    assert_eq!(
        rust_items(&source, &["sig collect"]),
        r"fn collect<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static, K: SmeltToPropKey + Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static, F0: Fn(&SmeltList<T>) -> K + ?Sized>(rows: &SmeltList<SmeltList<T>>, key: &F0) -> SmeltList<K>"
    );
}

/// A generic call signature stores its callable at the CONSTRAINT of each of
/// its own type parameters: an `Rc<dyn Fn>` cannot be generic, so
/// `<K extends string>(key: K): K` is `Fn(String) -> String`, and a generic
/// arrow or function-type annotation follows the same rule.
#[test]
fn generic_call_signature_is_stored_at_its_constraints() {
    let source = source_for(
        "interface Picker {
  <K extends string>(key: K): K;
}
class Holder {
  pick: Picker = <K extends string>(key: K): K => key;
  direct: <K extends string>(key: K) => K = <K extends string>(key: K): K => key;
}
const holder = new Holder();
const picked: string = holder.pick('a') + holder.direct('b');
",
    );

    assert!(
        source.contains("__smelt_call: ::std::rc::Rc<dyn Fn(JsString) -> JsString>"),
        "the call signature erases K to its constraint:\n{source}"
    );
    assert!(
        source.contains("direct: ::std::rc::Rc<dyn Fn(JsString) -> JsString>"),
        "a generic function-type annotation follows the same rule:\n{source}"
    );
    assert!(
        !source.contains("&SmeltUnknown| {"),
        "no generic closure may take its argument as SmeltUnknown:\n{source}"
    );
}

#[test]
fn a_generic_class_spells_its_derived_impls_instead_of_deriving_them() {
    // `#[derive(Clone)]` on a generic struct generates `impl<T: Clone>`, which cannot satisfy a
    // field whose type is another generated class. The impls are spelled out with a field-type
    // `where` clause, and `Default` takes the crate's generated bound set because a field default
    // can delegate to another generated class.
    let source = source_for(
        r"
class Leaf<T> {
  items: T[] = [];
}
class Trunk<T> {
  leaf: Leaf<T> = new Leaf<T>();
}
export function hold<T>(trunk: Trunk<T>): Trunk<T> {
  return trunk;
}
",
    );

    assert!(
        source.contains("struct Trunk<T>"),
        "the fixture must produce a generic class: {source}"
    );
    assert!(
        !source.contains(
            "#[derive(Clone, Debug, Default, PartialEq)]\n#[allow(dead_code)]\nstruct Trunk<T>"
        ),
        "a generic value class must not rely on the derives: {source}"
    );
    for spelled in [
        "impl<T> Clone for Trunk<T>",
        "impl<T> PartialEq for Trunk<T>",
    ] {
        assert!(
            source.contains(spelled),
            "expected a spelled-out `{spelled}` impl: {source}"
        );
    }
    assert!(
        source.contains("impl<T: Clone + Default + 'static> Default for Trunk<T>"),
        "a generic value class takes the generated bound set on `Default`: {source}"
    );
}

#[test]
/// A self-recursive generic free function keeps its type parameter: its own
/// recursive call pins `T` to itself, which starts out generic like the function.
fn self_recursive_generic_function_keeps_its_type_parameter() {
    let source = source_for(
        r"
export function repeat<T>(x: T, n: number): T { return n > 0 ? repeat(x, n - 1) : x; }
",
    );

    assert_eq!(
        rust_items(&source, &["fn repeat"]),
        r"fn repeat<T: Clone + Default + 'static>(x: T, n: f64) -> T {
let mut _smelt_tmp_3: T;
let _smelt_tmp_4: f64;
let _smelt_tmp_2: bool = n > 0.0;
if _smelt_tmp_2 {
_smelt_tmp_4 = n - 1.0;
let _smelt_tmp_5: T = repeat(x, _smelt_tmp_4);
_smelt_tmp_3 = _smelt_tmp_5;
} else {
_smelt_tmp_3 = x;
}
return _smelt_tmp_3;
}"
    );
}

/// A function type parameter bounded by one primitive keyword is that primitive
/// (`smelt_frontend_ts::lowering::ty::primitive_params`); `PropertyKey`, `keyof T` and a union
/// of primitives are outside that rule.
///
/// Old requirement: those three kept the erased value (`fn keyed(key: SmeltUnknown) ->
/// SmeltUnknown`). New requirement: each is a key space and lifts as a generic carrying the
/// runtime's `SmeltToPropKey` (`bound_traits::constraint_is_property_key`), since every type
/// it admits is a property key that trait converts; still not the primitive itself, because
/// a union bound admits several.
///
/// Planted defect: with `primitive_bounded_params` returning no parameter, `echo`, `twice`,
/// `flip` and `bump` take and return `SmeltUnknown` and this test fails.
#[test]
fn primitive_bounded_type_param_is_the_primitive() {
    let source = source_for(
        r"
export function echo<S extends string>(text: S): S { return text; }
export function twice<N extends number>(value: N): N[] { return [value, value]; }
export function flip<B extends boolean>(flag: B): boolean { return !flag; }
export function bump<I extends bigint>(value: I): bigint { return value + 1n; }
export function keyed<K extends PropertyKey>(key: K): K { return key; }
export function either<U extends string | number>(value: U): U { return value; }
export function member<T, K extends keyof T>(key: K): K { return key; }
",
    );

    assert_eq!(
        rust_items(
            &source,
            &[
                "sig echo",
                "sig twice",
                "sig flip",
                "sig bump",
                "sig keyed",
                "sig either",
                "sig member"
            ]
        ),
        r"fn echo(text: JsString) -> JsString

fn twice(value: f64) -> SmeltList<f64>

fn flip(flag: bool) -> bool

fn bump(value: ::num_bigint::BigInt) -> ::num_bigint::BigInt

fn keyed<K: SmeltToPropKey + Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(key: K) -> K

fn either<U: SmeltToPropKey + Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(value: U) -> U

fn member<K: SmeltToPropKey + Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(key: K) -> K"
    );
}

/// A whole `T` erased through its `IntoSmeltUnknown` bound by the rendered
/// erasure (`erase_value`) does not keep `T` erased, as it
/// does not through the operand erasure (`erase`): `flatMapAll` erases the
/// `U` elements of a fresh list handed once to a reading callee, which no
/// caller can observe, so `T` and `U` stay generic. So they do where the body
/// also keeps the list (`mapAndKeep` hands `out` to a callee that stores it,
/// then returns it): the stored list is linked to the returned one.
#[test]
fn bound_erasure_of_a_whole_type_parameter_keeps_generics() {
    let source = source_for(
        r"
function flattenAll(values: unknown[]): unknown[] {
  const out: unknown[] = [];
  for (const v of values) out.push(v);
  return out;
}
export function flatMapAll<T, U>(arr: readonly T[], f: (item: T, index: number, array: readonly T[]) => U): unknown[] {
  return flattenAll(arr.map((item: T, index: number) => f(item, index, arr)));
}
const kept: unknown[][] = [];
function keep(values: unknown[]): void {
  kept.push(values);
}
export function mapAndKeep<T, U>(arr: readonly T[], f: (item: T) => U): U[] {
  const out = arr.map(f);
  keep(out);
  return out;
}
",
    );
    let flat = emitted_function_body(&source, "fn flat_map_all");
    assert!(
        flat.starts_with("fn flat_map_all<T"),
        "a body that only erases whole type-parameter values keeps its generics: {flat}"
    );
    let kept = emitted_function_body(&source, "fn map_and_keep");
    let signature = kept.lines().next().unwrap_or_default();
    assert!(
        signature.starts_with("fn map_and_keep<T: ")
            && signature.contains("(arr: SmeltList<T>, f: &F0) -> SmeltList<U>")
            && kept.contains("into_linked_unknown_list(<U as SmeltFromUnknown>::LIST_ITEM_KIND"),
        "a list the body keeps is linked where it is stored erased: {kept}"
    );
}
