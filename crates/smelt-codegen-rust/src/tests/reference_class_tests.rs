//! Regression tests for reference-class modeling.
//!
//! Covers the classification pass (each rule clause plus the value-class
//! negative), the reference-class emitter shape (handle newtype, identity
//! `Clone`, getter-as-method, narrow borrows), and the escaping-`this` capture.

use super::*;

/// Return the set of reference-class names classified for TypeScript `ts`.
fn reference_class_names(ts: &str) -> Vec<String> {
    let mut ctx = HirCtx::new();
    assert!(to_hir(ts, FileId(0), &mut ctx).is_ok(), "HIR");
    classified_names(&ctx.krate)
}

/// The set of reference-class names classified for Python `py`.
fn py_reference_class_names(py: &str) -> Vec<String> {
    let mut ctx = py_frontend::HirCtx::new();
    assert!(py_frontend::to_hir(py, FileId(0), &mut ctx).is_ok(), "HIR");
    classified_names(&ctx.krate)
}

/// The names of the reference classes of `krate`, sorted.
fn classified_names(krate: &smelt_hir::Crate) -> Vec<String> {
    let mut mir = smelt_mir::lower_hir(krate).expect("MIR lowering");
    smelt_mir::opt::optimize(&mut mir);
    let mut names: Vec<String> =
        classify::reference_classes(&mir, &structural_views::StructuralViews::plan(&mir))
            .into_iter()
            .map(|symbol| mir.symbols.get(symbol).unwrap_or("?").to_owned())
            .collect();
    names.sort();
    names
}

/// A `B` stored in a slot of its base `A` by value is only an `A`, so an `Any`
/// made from that slot could not answer `isinstance(v, B)`. The test makes the
/// hierarchy one of handles; without a test it stays by value (`B` adds no
/// field here, which would make it one by itself: `crate::class_upcasts`).
#[test]
fn a_subclass_asked_of_a_dynamic_value_is_a_reference() {
    let program = |test: &str| {
        format!(
            r"
from typing import Any

class A:
    def __init__(self, n: int) -> None:
        self.n = n

class B(A):
    def doubled(self) -> int:
        return self.n * 2

def ask(v: Any) -> bool:
    return {test}

def run() -> bool:
    a: A = B(1)
    return ask(a)
"
        )
    };
    assert_eq!(
        py_reference_class_names(&program("isinstance(v, B)")),
        vec!["A".to_owned(), "B".to_owned()]
    );
    assert_eq!(
        py_reference_class_names(&program("isinstance(v, int)")),
        Vec::<String>::new()
    );
}

// ---- Classification: each rule clause ------------------------------------

#[test]
fn classifies_method_self_field_mutation_as_reference() {
    // Rule: a non-constructor method assigns to `this.<field>`.
    let names = reference_class_names(
        r"
class Counter {
  count: number;
  constructor() { this.count = 0; }
  increment(): void { this.count = this.count + 1; }
}
function run(): void { const c = new Counter(); c.increment(); }
",
    );
    assert_eq!(names, vec!["Counter".to_owned()]);
}

#[test]
fn classifies_external_field_write_as_reference() {
    // Rule: a source path writes an instance field after construction.
    let names = reference_class_names(
        r"
class Bag {
  value: number;
  constructor() { this.value = 0; }
}
function mutate(bag: Bag): void { bag.value = 5; }
",
    );
    assert_eq!(names, vec!["Bag".to_owned()]);
}

#[test]
fn classifies_escaping_this_capture_as_reference() {
    // Rule: `this` is captured by a closure that escapes the method.
    let names = reference_class_names(
        r"
type Fn = () => void;
class Widget {
  tasks: Fn[];
  constructor() { this.tasks = []; }
  defer(): void {
    const task: Fn = () => { const w = this; };
    this.tasks.push(task);
  }
}
function run(): void { const w = new Widget(); w.defer(); }
",
    );
    assert!(names.contains(&"Widget".to_owned()), "{names:?}");
}

#[test]
fn value_class_constructed_and_read_is_not_reference() {
    // Negative: a class that is only constructed, aliased, and read stays a
    // value class — pure aliasing without mutation is not a trigger.
    let names = reference_class_names(
        r"
class Point {
  x: number;
  y: number;
  constructor(x: number, y: number) { this.x = x; this.y = y; }
  sum(): number { return this.x + this.y; }
}
function run(): number {
  const p = new Point(1, 2);
  const q = p;
  return p.sum() + q.sum();
}
",
    );
    assert!(
        names.is_empty(),
        "value class must not be lifted: {names:?}"
    );
}

#[test]
fn constructor_field_init_alone_is_not_reference() {
    // Negative: a constructor initializing its own instance is construction,
    // not post-construction mutation, so it does not lift the class.
    let names = reference_class_names(
        r"
class Config {
  name: string;
  constructor(name: string) { this.name = name; }
  label(): string { return this.name; }
}
function run(): string { return new Config('a').label(); }
",
    );
    assert!(names.is_empty(), "{names:?}");
}

#[test]
fn structural_interface_field_write_is_a_reference_class() {
    // An object *shape* — an `interface`, or an inline object type literal
    // lowered to a synthetic one — is emitted as a Rust struct exactly like a
    // value class, and is just as wrong by value once a field is written: the
    // caller of `setEra` must observe the write. Shapes therefore classify on
    // the same rule as classes.
    let names = reference_class_names(
        r"
interface Flags { era?: number; }
function setEra(flags: Flags, value: number): void { flags.era = value; }
function run(): number { const f: Flags = {}; setEra(f, 1); return f.era!; }
",
    );
    assert_eq!(names, vec!["Flags".to_owned()]);
}

#[test]
fn structural_interface_read_only_stays_a_value_record() {
    // Negative, and the narrowing that keeps the `Rc` off every option bag: a
    // shape that is only constructed and read is observationally identical by
    // value, so it stays a plain struct.
    let names = reference_class_names(
        r"
interface Flags { era?: number; }
function readEra(flags: Flags): number { return flags.era!; }
function run(): number { const f: Flags = { era: 1 }; return readEra(f); }
",
    );
    assert!(names.is_empty(), "{names:?}");
}

#[test]
fn classifies_identity_comparison_as_reference() {
    // Rule: instances compared by `===` need an identity only a handle has.
    let names = reference_class_names(
        r"
class Point {
  x: number;
  constructor(x: number) { this.x = x; }
}
function same(a: Point, b: Point): boolean { return a === b; }
",
    );
    assert_eq!(names, vec!["Point".to_owned()]);
}

#[test]
fn comparison_against_a_nullish_literal_does_not_lift() {
    // `p === undefined` is a presence test, not an identity comparison.
    let names = reference_class_names(
        r"
class Point {
  x: number;
  constructor(x: number) { this.x = x; }
}
function absent(p: Point | undefined): boolean { return p === undefined; }
",
    );
    assert!(names.is_empty(), "{names:?}");
}

/// The record types of `body`'s program that become handles, given the shapes
/// `P { x }`, `Q { y }`, a `P | string` holder and a `P[]`.
fn compared_records(body: &str) -> Vec<String> {
    reference_class_names(&format!(
        r"
interface P {{ x: number }}
interface Q {{ y: number }}
interface Holder {{ p: P; maybe?: P; either: P | string; q: Q }}
function run(h: Holder, ps: P[], qs: Q[], p: P, name: string): unknown {{ {body} }}
"
    ))
}

#[test]
fn an_identity_operation_lifts_the_type_its_operand_has_wherever_it_is_read() {
    // Rule: the operand's type decides, not where the operand is read from.
    for body in [
        "return h.p === h.p;",
        "return h.maybe === h.p;",
        "return h.either === p;",
        "return Object.is(h.p, p);",
        "return ps[0] !== ps[1];",
        "switch (p) { case ps[0]: return 1; default: return 2; }",
        "return () => h.p === p;",
        "return ps.indexOf(p);",
        "return ps.lastIndexOf(p);",
        "return ps.includes(h.p);",
    ] {
        assert_eq!(compared_records(body), vec!["P".to_owned()], "{body}");
    }
}

#[test]
fn a_class_parameter_compared_by_identity_lifts_what_its_instances_bind() {
    // Rule: `T` stands for the types the values of `Bag<..>` bind it to. A
    // call's own type arguments come from the checker, which this harness does
    // not run: the `identity_operands` parity fixture covers those.
    let names = |member: &str, body: &str| {
        reference_class_names(&format!(
            r"
interface P {{ x: number }}
class Bag<T> {{ constructor(public items: T[]) {{}} {member} }}
type Named = Bag<P>;
function run(ps: P[]): unknown {{ {body} }}
"
        ))
    };
    let compares = "has(item: T): boolean { return this.items.includes(item); }";
    assert!(names(compares, "return new Bag<P>(ps).has(ps[0]!);").contains(&"P".to_owned()));
    // No value has the type `Named` names.
    assert!(!names(compares, "return ps[0]!.x;").contains(&"P".to_owned()));
    // `undefined` is lowered at the type `T`, but it is no object.
    let absence = "gone(item: T): boolean { return item === undefined; }";
    assert!(!names(absence, "return new Bag<P>(ps).gone(ps[0]!);").contains(&"P".to_owned()));
}

#[test]
fn an_erased_operand_lifts_the_type_of_the_values_put_into_it() {
    // Rule: `x` has no record type, but what it was assigned has.
    for body in [
        "const x: unknown = ps[0]; const y: unknown = name; return x === y;",
        "const x: unknown = h.either; const y: unknown = x; const z: unknown = name; return y == z;",
    ] {
        assert_eq!(compared_records(body), vec!["P".to_owned()], "{body}");
    }
    // Negative: the other side cannot be an object.
    for body in [
        "const x: unknown = ps[0]; return x === undefined;",
        "const x: unknown = h.either; return x == name;",
    ] {
        assert!(compared_records(body).is_empty(), "{body}");
    }
}

#[test]
fn an_operation_that_asks_no_identity_lifts_nothing() {
    // Negative: a presence or kind test, a search by predicate, a field read.
    for body in [
        "return h.maybe === undefined;",
        "return h.either === name;",
        "return h.p.x === p.x;",
        "return ps.findIndex((item) => item.x === p.x);",
        "return ps.length === qs.length;",
    ] {
        assert!(compared_records(body).is_empty(), "{body}");
    }
}

// ---- Emitter shape --------------------------------------------------------

#[test]
fn reference_class_emits_handle_newtype_and_identity_clone() {
    let source = source_for(
        r"
class Counter {
  count: number;
  constructor() { this.count = 0; }
  increment(): void { this.count = this.count + 1; }
}
function run(): void { const c = new Counter(); c.increment(); }
",
    );
    // Handle newtype over a shared cell, with a separate inner record.
    assert!(
        source.contains("struct Counter(::std::rc::Rc<::std::cell::RefCell<CounterInner>>);"),
        "{source}"
    );
    assert!(source.contains("struct CounterInner"), "{source}");
    // Hand-written identity `Clone` shares the cell (`Rc::clone`).
    assert!(
        source.contains("fn clone(&self) -> Self")
            && source.contains("Counter(::std::rc::Rc::clone(&self.0))"),
        "{source}"
    );
    // `Default`/`Debug` delegate through the cell.
    assert!(
        source.contains(
            "Counter(::std::rc::Rc::new(::std::cell::RefCell::new(CounterInner::default())))"
        ),
        "{source}"
    );
    assert!(
        source.contains("::std::fmt::Debug::fmt(&*self.0.borrow(), formatter)"),
        "{source}"
    );
}

#[test]
fn reference_class_methods_take_self_and_use_narrow_borrows() {
    let source = source_for(
        r"
class Counter {
  count: number;
  constructor() { this.count = 0; }
  increment(): void { this.count = this.count + 1; }
}
function run(): void { const c = new Counter(); c.increment(); }
",
    );
    // `&self` uniformly (interior mutability), never `&mut self`.
    assert!(source.contains("fn increment(&self)"), "{source}");
    assert!(!source.contains("fn increment(&mut self)"), "{source}");
    // A number is read through a narrow `borrow()`; writes go through a narrow `borrow_mut()`.
    assert!(source.contains("self.0.borrow().count"), "{source}");
    assert!(source.contains("self.0.borrow_mut().count ="), "{source}");
}

#[test]
fn reference_class_getter_lowers_to_a_method_not_a_field() {
    let source = source_for(
        r"
class Counter {
  count: number;
  constructor() { this.count = 0; }
  increment(): void { this.count = this.count + 1; }
  get value(): number { return this.count; }
}
function run(): number { const c = new Counter(); c.increment(); return c.value; }
",
    );
    // The getter is a computed `&self` method; the read dispatches to it.
    assert!(
        source.contains("fn __smelt_get_value(&self) -> f64"),
        "{source}"
    );
    assert!(source.contains(".__smelt_get_value()"), "{source}");
    // The getter is NOT a stored inner field.
    assert!(
        !source.contains("value: f64,"),
        "getter must not become a stored field\n{source}"
    );
}

#[test]
fn value_class_keeps_by_value_struct_emission() {
    let source = source_for(
        r"
class Point {
  x: number;
  y: number;
  constructor(x: number, y: number) { this.x = x; this.y = y; }
  sum(): number { return this.x + this.y; }
}
function run(): number { const p = new Point(1, 2); return p.sum(); }
",
    );
    // A value class keeps the derived by-value struct: no handle, no cell. Its
    // comparable fields also earn a `PartialEq` derive for structural equality.
    assert!(
        source.contains("#[derive(Clone, Debug, Default, PartialEq)]"),
        "{source}"
    );
    assert!(source.contains("struct Point {"), "{source}");
    assert!(!source.contains("struct Point("), "{source}");
    assert!(!source.contains("PointInner"), "{source}");
    assert!(!source.contains("self.0.borrow()"), "{source}");
}

// ---- Escaping-`this` capture ---------------------------------------------

#[test]
fn escaping_this_binds_self_capture_as_cloned_handle() {
    let source = source_for(
        r"
type Fn = () => void;
class Widget {
  tasks: Fn[];
  count: number;
  constructor() { this.tasks = []; this.count = 0; }
  defer(): void {
    const task: Fn = () => { this.count = this.count + 1; };
    this.tasks.push(task);
  }
}
function run(): void { const w = new Widget(); w.defer(); }
",
    );
    // The receiver is bound once as a cloned handle (never an unresolved
    // `smelt_capture_self`), and the escaping closure captures it by clone.
    assert!(
        source.contains(
            "let smelt_capture_self = ::std::rc::Rc::new(::std::cell::RefCell::new(self.clone()));"
        ),
        "{source}"
    );
    assert!(
        source.contains("let smelt_capture_self = smelt_capture_self.clone();"),
        "{source}"
    );
}

#[test]
fn classifies_field_map_mutation_as_reference() {
    // Rule: a non-constructor method mutates a collection field in place
    // (`this.data.set(...)`). The map's `set`/`delete` lower to `&mut`-taking
    // methods on `this.data`, so the class must become a reference class to
    // gain interior mutability; otherwise the `&self` method fails to borrow
    // the field mutably (E0596).
    let names = reference_class_names(
        r"
class Cache {
  data: Map<string, number> = new Map();
  set(key: string, value: number): void { this.data.set(key, value); }
  remove(key: string): void { this.data.delete(key); }
}
function run(): void { const c = new Cache(); c.set('a', 1); }
",
    );
    assert_eq!(names, vec!["Cache".to_owned()]);
}

#[test]
fn classifies_field_array_push_as_reference() {
    // The same rule for an in-place list mutation (`this.items.push(...)`).
    let names = reference_class_names(
        r"
class Stack {
  items: number[] = [];
  push(value: number): void { this.items.push(value); }
}
function run(): void { const s = new Stack(); s.push(1); }
",
    );
    assert_eq!(names, vec!["Stack".to_owned()]);
}

#[test]
fn local_collection_mutation_is_not_reference() {
    // A method mutating a *local* collection (not a field) borrows that local
    // mutably and needs no shared cell, so the class stays a value class.
    let names = reference_class_names(
        r"
class Builder {
  build(): number {
    const local: number[] = [];
    local.push(1);
    return local.length;
  }
}
function run(): void { const b = new Builder(); b.build(); }
",
    );
    assert!(names.is_empty(), "unexpected reference classes: {names:?}");
}

// ---- Equality emission ----------------------------------------------------

#[test]
fn reference_class_emits_identity_partial_eq() {
    // A reference class has JavaScript object identity, so `==`/`toBe` must
    // compare shared cells via `Rc::ptr_eq` rather than the inner record.
    let source = source_for(
        r"
class Box {
  value: number;
  constructor() { this.value = 0; }
}
function mutate(b: Box): void { b.value = 5; }
function run(): boolean { const a = new Box(); const b = new Box(); return a === b; }
",
    );
    assert!(
        source.contains("impl PartialEq for Box"),
        "reference class should implement PartialEq: {source}"
    );
    assert!(
        source.contains("::std::rc::Rc::ptr_eq(&self.0, &other.0)"),
        "reference-class PartialEq should compare identity: {source}"
    );
}

#[test]
fn value_class_derives_partial_eq() {
    // A value class with only comparable fields derives structural `PartialEq`
    // so generated structural comparisons (`toEqual`, `assert_eq!`)
    // type-check. The comparison is the deep `toEqual`: `!=` and `!==` on two
    // instances both compare identity in JavaScript, which lifts the class to
    // a handle (`classifies_identity_comparison_as_reference`).
    let source = source_for(
        r#"
import { test, expect } from "vitest";

class Point {
  x: number;
  constructor(x: number) { this.x = x; }
}
test("points", () => { const p = new Point(1); const q = new Point(1); expect(p).toEqual(q); });
"#,
    );
    assert!(
        source.contains("#[derive(Clone, Debug, Default, PartialEq)]"),
        "value class should derive PartialEq: {source}"
    );
}

#[test]
fn value_class_with_callback_field_skips_partial_eq() {
    // A `dyn Fn` field has no `PartialEq`, so the derive must be withheld to
    // keep the generated struct valid.
    let source = source_for(
        r"
class Handler {
  cb: () => void;
  constructor(cb: () => void) { this.cb = cb; }
}
function run(): void { const h = new Handler(() => {}); }
",
    );
    let struct_index = source
        .find("struct Handler")
        .expect("Handler struct should be emitted");
    let derive_window = &source[struct_index.saturating_sub(120)..struct_index];
    assert!(
        !derive_window.contains("PartialEq"),
        "callback-field class must not derive PartialEq: {derive_window}"
    );
}

#[test]
fn reference_class_erased_to_object_reads_through_borrow() {
    // A reference class stores its fields inside the shared `Rc<RefCell<Inner>>`
    // cell. Erasing an instance to a plain object (here via `JSON.stringify`)
    // must read each field through `.0.borrow()` and clone it out, never a
    // direct named-field access against the tuple-struct handle (was E0609 /
    // E0507 in the record round-trip and object-spread paths).
    let source = source_for(
        r#"
class Counter {
  value: number;
  label: string;
  constructor() { this.value = 0; this.label = "x"; }
  bump(): void { this.value = this.value + 1; }
}
function dump(c: Counter): unknown { return c; }
"#,
    );
    assert!(
        source.contains("struct Counter(::std::rc::Rc<::std::cell::RefCell<CounterInner>>)"),
        "Counter should be a reference-class handle newtype: {source}"
    );
    assert!(
        source.contains(".0.borrow().value") && source.contains(".0.borrow().label"),
        "erased reference-class fields must be read through .0.borrow(): {source}"
    );
    assert!(
        !source.contains("smelt_object_value.value"),
        "erasure must not access newtype fields directly: {source}"
    );
}

#[test]
fn readonly_constructor_parameter_property_declares_field() {
    // `constructor(readonly innerError: ...)` is a parameter property even with
    // no explicit accessibility modifier: it must declare a public instance
    // field and assign the argument into it, so later `.innerError` reads have a
    // concrete field (was E0609 on the erased/accessed field).
    let source = source_for(
        r"
class FetcherError {
  constructor(readonly innerError: number) {}
}
function read(e: FetcherError): number { return e.innerError; }
",
    );
    assert!(
        source.contains("inner_error"),
        "readonly parameter property should declare an inner_error field: {source}"
    );
}

#[test]
fn erased_reference_instance_narrows_back_to_the_same_handle() {
    // The erased view is a live view of the handle, and narrowing it back yields
    // that handle before it would rebuild a copy from the fields; `===` on two
    // handles compares the shared cell.
    let source = source_for(
        r"
class Ctx {
  res: string;
  constructor() { this.res = 'init'; }
}
function roundTrip(value: unknown): unknown { return value; }
function run(): boolean {
  const c = new Ctx();
  const back = roundTrip(c) as Ctx;
  back.res = 'written';
  return back === c;
}
",
    );
    assert!(
        source.contains("origin: Option<Box<dyn ::std::any::Any>>"),
        "{source}"
    );
    assert!(
        source.contains("impl SmeltLiveObject for Ctx {"),
        "{source}"
    );
    assert!(source.contains(".smelt_with_live(self)"), "{source}");
    assert!(
        source.contains(
            "match smelt_record_map.smelt_origin() { Some(smelt_origin) => smelt_origin, None =>"
        ),
        "{source}"
    );
    assert!(
        source.contains("back == Some(Some(c))")
            && source.contains("::std::rc::Rc::ptr_eq(&self.0, &other.0)"),
        "{source}"
    );
}

#[test]
fn program_without_reference_classes_has_no_origin_slot() {
    let source = source_for(
        r"
class Point {
  x: number;
  constructor(x: number) { this.x = x; }
}
function erase(p: Point): unknown { return p; }
",
    );
    assert!(!source.contains("smelt_with_origin"), "{source}");
    assert!(
        !source.contains("origin: Option<Box<dyn ::std::any::Any>>"),
        "{source}"
    );
}

// ---- Classification: by-value containment cycles --------------------------

/// A shape that contains itself by value (directly, through `Option`, a union
/// arm, or a by-value generic argument) is lifted, since a by-value Rust struct
/// cannot hold itself (E0072). A shape that reaches itself only through a
/// collection, which is already a shared handle, stays a value struct.
#[test]
fn classifies_by_value_cycles_as_reference_and_nothing_else() {
    let names = reference_class_names(
        r#"
interface L { name: string; o?: O }
interface O { id: number; l?: L }
interface Tree { value: number; kids: Tree[]; parent?: Tree }
interface Leaf { kind: "leaf"; n: number }
interface Node { kind: "node"; left: Shape; right: Shape }
type Shape = Leaf | Node;
interface Link<T> { value: T; next?: Link<T> }
interface Wrap<T> { inner: T }
interface Doll { size: number; nested?: Wrap<Doll> }
interface Holder<T> { items: T[] }
interface Forest { name: string; trees: Holder<Forest> }
interface Plain { kids: Plain[]; label: string }
class Chain { constructor(public label: string, public prev?: Chain) {} }
function run(): void {
  const l: L = { name: "a" };
  const t: Tree = { value: 1, kids: [] };
  const s: Shape = { kind: "leaf", n: 1 };
  const k: Link<string> = { value: "x" };
  const d: Doll = { size: 1 };
  const f: Forest = { name: "f", trees: { items: [] } };
  const p: Plain = { kids: [], label: "p" };
  const c = new Chain("c");
}
"#,
    );
    assert_eq!(
        names,
        ["Chain", "Doll", "L", "Link", "Node", "O", "Tree"]
            .map(str::to_owned)
            .to_vec(),
        "cycle members are lifted; Forest/Holder/Plain (cycles through a list), Leaf and Wrap stay values"
    );
}

/// Rule: a type argument is stored by value where the shape stores the
/// parameter by value, also when only a later turn of the shape's own recursion
/// does (`Turn<A, B>` holds a `B` in its second level).
#[test]
fn a_parameter_held_a_turn_later_counts_as_held_by_value() {
    let names = reference_class_names(
        "interface Turn<A, B> { now: A; next: Turn<B, A>[]; other?: Swap<B, A> }
interface Swap<A, B> { now: B; back?: Turn<A, B> }
interface Doll { size: number; nested?: Turn<number, Doll> }
function run(): void { const doll: Doll = { size: 1 }; }
",
    );
    assert!(names.contains(&"Doll".to_owned()), "{names:?}");
}

/// The arms of a recursive union all refer to each other, so a walk of every
/// path through them would take 30! steps.
#[test]
fn a_recursive_union_of_many_arms_is_classified() {
    let arms: Vec<String> = (0..30_u8).map(|arm| format!("A{arm}")).collect();
    let declared: Vec<String> = arms
        .iter()
        .map(|arm| format!("interface {arm} {{ k: '{arm}'; o: E }}"))
        .collect();
    let interfaces = declared.join("\n");
    let union = arms.join(" | ");
    let names = reference_class_names(&format!(
        "interface Leaf {{ k: 'leaf'; v: number }}\n{interfaces}\ntype E = Leaf | {union};\nfunction run(e: E): void {{ console.log(e, JSON.stringify(e)); const back = JSON.parse('') as E; }}\n"
    ));
    assert_eq!(names.len(), 30, "every arm but the leaf holds the union");
}

// ---- Classification: an object shape handed to an erased or map slot ------

/// Rule: an object shape whose value reaches a slot typed `unknown`, a type
/// parameter or `Record<K, V>` is a reference record, because that slot holds
/// the caller's object and what it does with it is not visible in the shape's
/// own typed uses (`classify::collect_view_flow_triggers`).
#[test]
fn classifies_a_shape_handed_to_an_erased_or_map_slot_as_reference() {
    for callee in [
        "function take(value: unknown): void {}",
        "function take(value: Record<string, unknown>): void {}",
        "function take(value: Record<string, number>): void {}",
        "function take<T>(value: T): T { return value; }",
    ] {
        let names = reference_class_names(&format!(
            "type Size = {{ width: number; height: number }};\n{callee}\nfunction run(): void {{ const size: Size = {{ width: 1, height: 2 }}; take(size); }}\n"
        ));
        assert_eq!(names, vec!["Size".to_owned()], "{callee}");
    }
    // An assignment and a return into such a slot are the same flow.
    let names = reference_class_names(
        "type Size = { width: number; height: number };\nfunction erase(): unknown { const size: Size = { width: 1, height: 2 }; return size; }\n",
    );
    assert_eq!(names, vec!["Size".to_owned()]);
}

/// Rule: a shape put into an erased CONTAINER by a collection operation is a
/// reference record too: the container holds the caller's object, which
/// `indexOf`, `has` and a later write through an element must find again
/// (`classify::for_each_record_beside_an_erased_container`). The same
/// operation on a container of the shape's own type is not a flow.
#[test]
fn classifies_a_shape_put_into_an_erased_container_as_reference() {
    for body in [
        "const all: unknown[] = []; all.push(size);",
        "const seen = new Set<unknown>(); seen.add(size);",
        "const all: Record<string, unknown>[] = [size];",
        "const bag: Record<string, unknown> = {}; bag['k'] = size;",
    ] {
        let names = reference_class_names(&format!(
            "type Size = {{ width: number; height: number }};\nfunction run(): void {{ const size: Size = {{ width: 1, height: 2 }}; {body} }}\n"
        ));
        assert_eq!(names, vec!["Size".to_owned()], "{body}");
    }
    for body in [
        "const all: Size[] = []; all.push(size);",
        "const text = JSON.stringify(size);",
        "const all: Size[] = [size];",
    ] {
        let names = reference_class_names(&format!(
            "type Size = {{ width: number; height: number }};\nfunction run(): void {{ const size: Size = {{ width: 1, height: 2 }}; {body} }}\n"
        ));
        assert!(names.is_empty(), "{body}: {names:?}");
    }
}

/// A generic shape handed to such a slot keeps the by-value struct: its erased
/// view is the snapshot, so there is nothing to share, and its instantiations
/// convert field by field (`collect_view_flow_triggers`).
#[test]
fn a_generic_shape_handed_to_an_erased_slot_stays_a_value_record() {
    let names = reference_class_names(
        "interface Holder<T> { value: T; label: string }
function take(value: unknown): void {}
function run(): void { const holder: Holder<number> = { value: 1, label: 'a' }; take(holder); }
",
    );
    assert!(names.is_empty(), "{names:?}");
}

/// A shape that only ever meets its own type keeps the by-value struct: the
/// trigger must not lift what nothing can observe.
#[test]
fn a_shape_that_stays_at_its_own_type_is_a_value_record() {
    let names = reference_class_names(
        "type Size = { width: number; height: number };\nfunction area(size: Size): number { return size.width * size.height; }\nfunction run(): number { const size: Size = { width: 1, height: 2 }; return area(size); }\n",
    );
    assert!(names.is_empty(), "{names:?}");
}

/// A class whose instances are compared as the interface they answer is shared,
/// however the comparison reaches them: read through a getter, or converted to
/// two of the interface's records. The record names the instance by its cell.
#[test]
fn an_instance_compared_as_its_interface_is_shared() {
    let program = |body: &str| {
        reference_class_names(&format!(
            "interface Ring {{ next: Ring; n: number }}\nclass Link {{ constructor(public n: number) {{}} get next(): Ring {{ return this; }} }}\nfunction run(link: Link): void {{ {body} }}\n"
        ))
    };
    for body in [
        "console.log(link.next === link);",
        "const left: Ring = link; const right: Ring = link; console.log(left === right);",
        "const rings: Ring[] = [link]; console.log(rings.includes(link));",
    ] {
        let names = program(body);
        assert!(names.contains(&"Link".to_owned()), "{body}: {names:?}");
    }
    // The getter answers the instance itself as a `Ring`, a view of it.
    let names = program("link.next.n = 2; console.log(link.n);");
    assert!(names.contains(&"Link".to_owned()), "{names:?}");
}
