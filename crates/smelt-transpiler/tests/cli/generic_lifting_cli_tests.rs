//! Build-and-run tests for which generic free functions keep real Rust
//! generics (`smelt_codegen_rust::generic_lifting`, the generic trial).
//!
//! Each program is valid TypeScript whose output is compared with Node's, and
//! each test pins the emitted signature that the rule decides. They live here
//! rather than in the end-to-end examples because each program needs an
//! erased value by construction (a source `unknown`, or a callee that compares
//! its `T`s), and that corpus must stay free of avoidable erasure.

use crate::common;

use std::fs;

use common::{
    TempProject, TestResult, cargo_run_manifest, ensure, ensure_eq, ensure_node_agrees, smelt,
    utf8_path, workspace_root,
};

/// Build `source` as `src/main.ts`, run it, and return (generated Rust, stdout).
///
/// The generated Rust is the source module (`source_main.rs`, its functions)
/// followed by the entry (`main.rs`, its top-level statements).
fn build_and_run(crate_name: &str, source: &str) -> TestResult<(String, String)> {
    let project = TempProject::new()?;
    let project_path = project.path();
    fs::create_dir_all(project_path.join("src"))?;
    fs::write(
        project_path.join("Smelt.toml"),
        format!(
            r#"[project]
name = "generic-lifting"
version = "0.1.0"

[sources]
entries = ["src/main.ts"]

[output]
target = "./dist"
crate-name = "{crate_name}"
build = true

[runtime]
clone-strategy = "aggressive"
"#
        ),
    )?;
    fs::write(project_path.join("src/main.ts"), source)?;
    let manifest_arg = utf8_path(&project_path.join("Smelt.toml"))?;
    smelt(&["--manifest-path", &manifest_arg, "build"])?;
    let mut generated = fs::read_to_string(project_path.join("dist/src/source_main.rs"))?;
    generated.push_str(&fs::read_to_string(project_path.join("dist/src/main.rs"))?);
    let stdout = cargo_run_manifest(&project_path.join("dist/Cargo.toml"))?;
    Ok((generated, stdout))
}

/// Rule: in the generic trial, a rendered type that mentions no type parameter
/// in scope (`FunctionEmitter::carrier_type_concerns_trial`) and a whole `T`
/// converted to or from the carrier through its declared `IntoSmeltUnknown` /
/// `SmeltFromUnknown` bound no longer count against the body.
///
/// Behaviour: the program prints Node's output. Type preservation: `tagAll`
/// keeps `T` beside its `unknown` values. Before the rule it was emitted as
/// `tag_all(items: SmeltList<SmeltUnknown>, ..) -> SmeltList<SmeltUnknown>`.
#[test]
fn opaque_type_parameter_beside_erased_values() -> TestResult {
    let source = r#"// `T` is only moved: pushed, handed to an `unknown` parameter, parked in an
// `unknown` slot and cast back. The body also holds `unknown` values that have
// nothing to do with `T` (`label`). None of that inspects a `T`, so `tagAll`
// keeps its type parameter; the `unknown` slots convert through the bounds
// every lifted parameter declares (`IntoSmeltUnknown`, `SmeltFromUnknown`).
function describe(value: unknown): string {
  return typeof value === "number" ? `number ${value}` : `other ${String(value)}`;
}

function tagAll<T>(items: readonly T[], label: unknown): T[] {
  const out: T[] = [];
  for (const item of items) {
    console.log(describe(item), describe(label));
    const held: unknown = item;
    out.push(held as T);
  }
  return out;
}

const numbers = tagAll([1, 2], "x");
console.log(numbers[0] + numbers[1]);
const words = tagAll(["a", "b"], 3);
console.log(words.join("-").toUpperCase());
"#;
    let expected =
        "number 1 other x\nnumber 2 other x\n3\nother a number 3\nother b number 3\nA-B\n";
    let (generated, stdout) = build_and_run("opaque_type_parameter_beside_erased_values", source)?;
    ensure(
        generated.contains(r"pub(crate) fn tag_all<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(items: SmeltList<T>, label: SmeltUnknown) -> SmeltList<T> {"),
        format!("missing `pub(crate) fn tag_all<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(items: SmeltList<T>, label: SmeltUnknown) -> SmeltList<T> {{` in:\n{generated}"),
    )?;
    ensure_eq(&stdout, &expected.to_owned(), "unexpected stdout")?;
    ensure_node_agrees(
        &[("main.ts", source)],
        "main.ts",
        expected,
        "opaque_type_parameter_beside_erased_values",
    )
}

/// Rule: a type argument at a position the emitted struct drops
/// (`crate::generic_elision`) is no inference source for a lifted parameter
/// (`generic_lifting::type_param_preserved_in_emitted_type`).
///
/// Behaviour: the program compiles and prints Node's output; before the rule
/// `empty_of<T>(tagged: Tagged) -> SmeltList<T>` was emitted and the erased
/// call in `report` failed with E0282. Type preservation: nothing in the
/// emitted signature can carry `T`, so `emptyOf` keeps the erased signature
/// (a turbofish at pinned call sites is the open follow-up).
#[test]
fn elided_argument_is_no_inference_source() -> TestResult {
    let source = r#"// `Tagged<T>` never stores a `T`, so its emitted struct drops the parameter.
// `emptyOf`'s only `T` in a parameter sits at that dropped position, which
// gives Rust nothing to infer `T` from; at a call whose result is then erased
// a generic `emptyOf<T>` would not compile (E0282). It keeps the erased
// signature instead.
interface Tagged<T> {
  tag: string;
}

function emptyOf<T>(tagged: Tagged<T>): T[] {
  console.log(tagged.tag);
  return [];
}

function report(tagged: Tagged<number>): unknown {
  return emptyOf(tagged);
}

console.log(JSON.stringify(report({ tag: "numbers" })));
"#;
    let expected = "numbers\n[]\n";
    let (generated, stdout) = build_and_run("elided_argument_is_no_inference_source", source)?;
    ensure(
        generated.contains(r"pub(crate) fn empty_of(tagged: Tagged) -> SmeltList<SmeltUnknown> {"),
        format!(
            "missing `pub(crate) fn empty_of(tagged: Tagged) -> SmeltList<SmeltUnknown> {{` in:\n{generated}"
        ),
    )?;
    ensure_eq(&stdout, &expected.to_owned(), "unexpected stdout")?;
    ensure_node_agrees(
        &[("main.ts", source)],
        "main.ts",
        expected,
        "elided_argument_is_no_inference_source",
    )
}

/// Guard on the rule above: only a whole `T` converts for free. Handing a
/// generic caller's `SmeltList<T>` to an erased callee's `&mut` list rebuilds
/// the storage, and on a throwing call there is no write-back adapter, so that
/// conversion still demotes the caller.
///
/// Behaviour: the callee's removals reach the caller's list (`numbers 3`); a
/// generic `withoutRepeats` would pass a converted temporary and print
/// `numbers 5`. This is remeda's `dropFirstBy`/`heapMaybeInsert` shape.
#[test]
fn erased_throwing_callee_keeps_mutable_list_caller_erased() -> TestResult {
    let source = r#"// `dropCopiesOfFirst` compares its `T`s, so it keeps the erased signature
// (`&mut SmeltList<SmeltUnknown>`), and it can throw. `withoutRepeats` only
// moves its `T`, but it hands its own list to that callee to be mutated in
// place. On a throwing call there is no write-back adapter, so a generic
// `withoutRepeats` would pass a converted temporary and the removals would be
// lost; it keeps the erased signature instead and borrows `copy` directly.
function dropCopiesOfFirst<T>(list: T[]): void {
  if (list.length === 0) {
    throw new Error("empty list");
  }
  for (let index = list.length - 1; index > 0; index--) {
    if (list[index] === list[0]) {
      list.splice(index, 1);
    }
  }
}

function withoutRepeats<T>(data: readonly T[], label: unknown): T[] {
  const copy = data.slice();
  dropCopiesOfFirst(copy);
  console.log(String(label), copy.length);
  return copy;
}

console.log(withoutRepeats([1, 2, 1, 3, 1], "numbers").join(","));
"#;
    let expected = "numbers 3\n1,2,3\n";
    let (generated, stdout) = build_and_run(
        "erased_throwing_callee_keeps_mutable_list_caller_erased",
        source,
    )?;
    ensure(
        generated.contains(
            r"pub(crate) fn without_repeats(data: SmeltList<SmeltUnknown>, label: SmeltUnknown)",
        ),
        format!(
            "missing `pub(crate) fn without_repeats(data: SmeltList<SmeltUnknown>, label: SmeltUnknown)` in:\n{generated}"
        ),
    )?;
    ensure(
        generated.contains(r"let _ = drop_copies_of_first(&mut copy)?;"),
        format!("missing `let _ = drop_copies_of_first(&mut copy)?;` in:\n{generated}"),
    )?;
    ensure_eq(&stdout, &expected.to_owned(), "unexpected stdout")?;
    ensure_node_agrees(
        &[("main.ts", source)],
        "main.ts",
        expected,
        "erased_throwing_callee_keeps_mutable_list_caller_erased",
    )
}

/// Rule: a place that projects a member off a value whose type is the bare
/// type parameter (`obj[key]` with `obj: T`) inspects that `T` wherever the
/// place appears, a `return` operand included
/// (`generic_lifting::place_projects_into_type_param`), so the parameter does
/// not lift.
///
/// Behaviour: every function compiles and prints Node's output. Before the
/// rule `pluck` was emitted as `pluck<T: ..>(obj: T, key: SmeltUnknown)` with a
/// body that indexed `obj` as the erased carrier: 6 x E0308 on a valid
/// program. Type preservation: `second`, which reads an element out of a
/// `T[]` (a container read), keeps its `T` beside the erased `K`.
///
/// `second`'s `K` is bounded by an object-literal type (`{ tag: string }`),
/// which has no liftable bound trait, so that it stays erased and the
/// partial lift is what the test exercises. It was `K extends string` until
/// a parameter bounded by one primitive keyword started lowering as that
/// primitive (`lowering/ty/primitive_params.rs`), then `K extends
/// PropertyKey` until a key-space bound started lifting with the runtime's
/// `SmeltToPropKey` (`property_key_bound_lifts_with_prop_key_trait`): with
/// either, `second` is fully typed and no longer a partial lift. Old
/// requirement: `second<T>(items, _label: SmeltUnknown)` for a
/// `PropertyKey`-bounded `K`; new: the same signature for a bound that names
/// a member the emitter has no trait for. `second`'s pinned signature is
/// unchanged.
///
/// `pluck`'s `K extends keyof T` is a key space too (`keyof T` lowers to
/// `string`), so it lifts while `T`, read into, stays erased. Old
/// requirement: `pluck(obj: SmeltUnknown, key: SmeltUnknown)`; new:
/// `pluck<K: SmeltToPropKey + ..>(obj: SmeltUnknown, key: K)`, the key
/// crossing into the carrier only for the read itself
/// (`emitter/erased_index.rs`). The member read still makes `T` an
/// inspection, which is what this test pins.
///
/// Why this is not an end-to-end example: `T[K]` has no Rust type, so each
/// member-reading function here is erased by construction, and that corpus
/// must stay free of erased entries.
#[test]
fn member_read_off_a_type_parameter_is_an_inspection() -> TestResult {
    let source = r#"// A member read off a value whose type is a bare type parameter (`obj[key]`
// with `obj: T`) is a lookup on the value, so the function cannot keep `T`
// opaque: every shape below must still compile and print what Node prints.
interface Point {
  x: number;
  y: number;
  label: string;
}

// The read is the returned operand itself.
function pluck<T, K extends keyof T>(obj: T, key: K): T[K] {
  return obj[key];
}

// The read lands in a local first.
function pluckLocal<T, K extends keyof T>(obj: T, key: K): T[K] {
  const value = obj[key];
  return value;
}

// The read goes through an element of a `T[]`.
function firstField<T, K extends keyof T>(items: T[], key: K): T[K] {
  return items[0][key];
}

// The member is written, not read.
function assign<T, K extends keyof T>(obj: T, key: K, value: T[K]): T {
  obj[key] = value;
  return obj;
}

// The read feeds a comparison.
function hasKey<T, K extends keyof T>(obj: T, key: K): boolean {
  return obj[key] !== undefined;
}

// A read off a CONTAINER of `T` stays a move: `T` is still a Rust generic.
function second<T, K extends { tag: string }>(items: T[], _label: K): T {
  return items[1];
}

const point: Point = { x: 1, y: 2, label: "origin" };
console.log(pluck(point, "x"));
console.log(pluck(point, "label"));
console.log(pluckLocal(point, "y"));
console.log(firstField([point], "label"));
const moved = assign(point, "x", 7);
console.log(moved.x, point.x);
console.log(hasKey(point, "y"));
console.log(second([1, 2, 3], { tag: "n" }));
console.log(second(["a", "b"], { tag: "s" }));
"#;
    let expected = "1\norigin\n2\norigin\n7 7\ntrue\n2\nb\n";
    let (generated, stdout) =
        build_and_run("member_read_off_a_type_parameter_is_an_inspection", source)?;
    for signature in [
        r"pub(crate) fn pluck<K: SmeltToPropKey + Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(obj: SmeltUnknown, key: K) -> SmeltUnknown {",
        r"pub(crate) fn second<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(items: SmeltList<T>, _label: SmeltUnknown) -> T {",
    ] {
        ensure(
            generated.contains(signature),
            format!("missing `{signature}` in:\n{generated}"),
        )?;
    }
    ensure_eq(&stdout, &expected.to_owned(), "unexpected stdout")?;
    ensure_node_agrees(
        &[("main.ts", source)],
        "main.ts",
        expected,
        "member_read_off_a_type_parameter_is_an_inspection",
    )
}

/// Rule (`smelt_codegen_rust::generic_inspection::reinterprets_type_param`):
/// a body that hands a `T` value, narrowed by `Array.isArray`, to a callback
/// reading it as `T[]` reinterprets its `T` and stays erased, although the
/// guard alone is a scalar inspection that would keep `T` generic.
///
/// Behaviour: the program prints Node's output for a `T` instantiated with
/// `number[]` (the nested lists are walked, not rebuilt as empty lists).
/// Type preservation: `depthFirst` is erased, and `countArrays`, which only
/// asks the guard, keeps its `T`.
///
/// Planted defect: with `reinterprets_type_param` answering `false`,
/// `depthFirst` lifts and prints `0` for the nested input.
#[test]
fn narrowed_type_parameter_read_as_a_container_stays_erased() -> TestResult {
    let source = r"// `item` is a `T`; after the guard TypeScript lets it be passed as a `T[]`.
function depthFirst<T>(items: readonly T[]): number {
  let leaves = 0;
  const visit = (arr: readonly T[]) => {
    for (const item of arr) {
      if (Array.isArray(item)) {
        visit(item);
      } else {
        leaves += 1;
      }
    }
  };
  visit(items);
  return leaves;
}

// Only the guard: `T` stays a Rust generic.
function countArrays<T>(items: readonly T[]): number {
  let arrays = 0;
  for (const item of items) {
    if (Array.isArray(item)) {
      arrays += 1;
    }
  }
  return arrays;
}

const nested: number[][] = [[1, 2], [3], []];
console.log(depthFirst(nested), depthFirst([1, 2, 3]));
console.log(countArrays(nested), countArrays([1, 2, 3]));
";
    let expected = "3 3\n3 0\n";
    let (generated, stdout) = build_and_run(
        "narrowed_type_parameter_read_as_a_container_stays_erased",
        source,
    )?;
    for signature in [
        r"pub(crate) fn depth_first(items: SmeltList<SmeltUnknown>) -> f64 {",
        r"pub(crate) fn count_arrays<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(items: SmeltList<T>) -> f64 {",
    ] {
        ensure(
            generated.contains(signature),
            format!("missing `{signature}` in:\n{generated}"),
        )?;
    }
    ensure_eq(&stdout, &expected.to_owned(), "unexpected stdout")?;
    ensure_node_agrees(
        &[("main.ts", source)],
        "main.ts",
        expected,
        "narrowed_type_parameter_read_as_a_container_stays_erased",
    )
}

/// Rule (`smelt_codegen_rust::generic_inspection`): a scalar inspection of an
/// OPTIONAL type parameter value (`value?: T`) is answered on the erased copy
/// of the whole optional, so an absent argument, a falsy one and a present
/// one each answer as JavaScript does and the function keeps its `T`.
///
/// Behaviour: stdout equals Node's, including a class instance (recovering a
/// `T` from `undefined` for the absent side of the test would panic there).
/// Type preservation: both signatures keep `T`.
///
/// Why this is not in example `202_inspected_type_parameter_stays_generic`:
/// a call passing a plain `T` where the parameter is `T | undefined` does not
/// monomorphize today (the call site instantiates `T` at the erased value),
/// which is avoidable erasure the examples corpus may not hold. The
/// definition is what this rule is about; the call site is a separate gap.
#[test]
fn optional_type_parameter_is_inspected_through_its_erased_copy() -> TestResult {
    let source = r"class Box {
  constructor(public size: number) {}
}
function describe<T>(value?: T): string {
  return value ? 'set' : 'unset';
}
function isGiven<T>(value?: T): boolean {
  return value !== undefined;
}
const box = new Box(2);
console.log(describe<number>(), describe(0), describe(1), describe('x'), describe(box));
console.log(isGiven<string>(), isGiven(0), isGiven(''), isGiven(box));
";
    let expected = "unset unset set set set\nfalse true true true\n";
    let (generated, stdout) = build_and_run(
        "optional_type_parameter_is_inspected_through_its_erased_copy",
        source,
    )?;
    for signature in [
        r"pub(crate) fn describe<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(value: Option<T>) -> JsString {",
        r"pub(crate) fn is_given<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(value: Option<T>) -> bool {",
    ] {
        ensure(
            generated.contains(signature),
            format!("missing `{signature}` in:\n{generated}"),
        )?;
    }
    ensure_eq(&stdout, &expected.to_owned(), "unexpected stdout")?;
    ensure_node_agrees(
        &[("main.ts", source)],
        "main.ts",
        expected,
        "optional_type_parameter_is_inspected_through_its_erased_copy",
    )
}

/// The program of [`any_parameter_passed_along_is_an_implicit_generic`].
const ANY_PARAMETERS_SOURCE: &str = r#"function sink(x: any, label: string): string {
  return x.length === 0 ? label : label + String(x);
}
function forward(x: any, label: string): string {
  return sink(x, label);
}
function variadic(target: any, ...rest: any[]): number {
  console.log(sink(target, "v"));
  return rest.length;
}
function holder<T>(v: T, w: any): T[] {
  const out: T[] = [v];
  console.log(w == null);
  return out;
}
function rebind(x: any): string {
  x = sink(x, "r");
  return sink(x, "again");
}
function isNothing(x: any): boolean {
  return x === undefined;
}
export function main(): void {
  const n = 5;
  console.log(forward(n, "a"));
  console.log(forward("s", "b"));
  const xs = [1, 2];
  console.log(holder(n, xs).length);
  console.log(variadic(n, 1, 2));
  console.log(rebind(7));
  console.log(isNothing(undefined), isNothing(null), isNothing(3));
}
main();
"#;

/// Rule: an `any` parameter the body only passes along is an implicit type
/// parameter (`docs/design/any-as-generic.md`,
/// `smelt_codegen_rust::settle_implicit_generics`).
///
/// Behaviour: the program prints Node's output, including `null` and
/// `undefined` kept apart and an `any` reassigned or inspected in the body.
/// Type preservation:
/// - `forward` (hands `x` to an erased callee), `holder` (beside a declared
///   `T`, asks only `w == null`) and `variadic` (a rest list beside it) take
///   `x` as a Rust generic, and their callers pass `5`, `"s"` and `[1, 2]`
///   at their own types, not through the erased carrier;
/// - `sink` (`x.length` reads into the value) and `rebind` (reassigns `x`) keep
///   `SmeltUnknown`;
/// - `isNothing` keeps `SmeltUnknown`: a caller passes `undefined`, and a
///   generic `()` would lose `undefined` against `null`.
#[test]
fn any_parameter_passed_along_is_an_implicit_generic() -> TestResult {
    let source = ANY_PARAMETERS_SOURCE;
    let expected = "a5\nbs\nfalse\n1\nv5\n2\nagainr7\ntrue false false\n";
    let (generated, stdout) = build_and_run("any_parameter_passed_along", source)?;
    let bounds = "Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static";
    for signature in [
        format!("pub(crate) fn forward<Any0: {bounds}>(x: Any0, label: JsString) -> JsString {{"),
        format!(
            "pub(crate) fn holder<T: {bounds}, Any0: {bounds}>(v: T, w: Any0) -> SmeltList<T> {{"
        ),
        format!(
            "pub(crate) fn variadic<Any0: {bounds}>(target: Any0, rest: SmeltList<SmeltUnknown>) -> f64 {{"
        ),
        "pub(crate) fn sink(x: SmeltUnknown, label: JsString) -> JsString {".to_owned(),
        "pub(crate) fn rebind(mut x: SmeltUnknown) -> JsString {".to_owned(),
        "pub(crate) fn is_nothing(x: SmeltUnknown) -> bool {".to_owned(),
        "forward(n, JsString::from(\"a\"))".to_owned(),
        "holder(n, xs)".to_owned(),
    ] {
        ensure(
            generated.contains(&signature),
            format!("missing `{signature}` in:\n{generated}"),
        )?;
    }
    ensure_eq(&stdout, &expected.to_owned(), "unexpected stdout")?;
    ensure_node_agrees(
        &[("main.ts", source)],
        "main.ts",
        expected,
        "any_parameter_passed_along_is_an_implicit_generic",
    )
}

/// Rule: a generator step's `done` reads the step's tag, never the `T` it
/// carries (`generic_lifting::rvalue_preserves_opacity`), so a body that
/// loops `for...of` over a `Generator<T>` only moves its `T`s and keeps them
/// generic beside the erased values its iterator close holds (the `any` slots
/// of `Generator<T, any, any>`, the pending thrown value).
///
/// Behaviour: the program prints Node's output on the `break`, `throw` and
/// generator-failure paths, `finally` blocks included. Type preservation:
/// each function keeps `T`. Before the rule all three were emitted as
/// `(xs: SmeltGenerator<SmeltUnknown, (), SmeltUnknown>, ..)` with an erased
/// result. Calling a generic throwing function from a `try` whose result is
/// discarded panicked the emitter (the throwing-call site coerced from the
/// declared return, `SmeltList<SmeltUnknown>`, where the call evaluates to the
/// monomorphized `SmeltList<f64>`).
#[test]
fn generator_loop_keeps_type_parameter() -> TestResult {
    let fixtures = workspace_root()?.join("crates/smelt-transpiler/tests/fixtures/generic-lifting");
    let source = fs::read_to_string(fixtures.join("generator_loop.ts"))?;
    let expected = fs::read_to_string(fixtures.join("generator_loop.stdout"))?;
    let (generated, stdout) = build_and_run("generator_loop_keeps_type_parameter", &source)?;
    for signature in [
        r"pub(crate) fn first_k<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(xs: SmeltGenerator<T, (), SmeltUnknown>, k: f64) -> Result<SmeltList<T>, Box<dyn std::error::Error>> {",
        r"pub(crate) fn collect_until_throw<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(xs: SmeltGenerator<T, (), SmeltUnknown>, stop: f64) -> Result<SmeltList<T>, Box<dyn std::error::Error>> {",
        r"pub(crate) fn last_of<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(xs: SmeltGenerator<T, (), SmeltUnknown>, fallback: T) -> Result<T, Box<dyn std::error::Error>> {",
    ] {
        ensure(
            generated.contains(signature),
            format!("missing `{signature}` in:\n{generated}"),
        )?;
    }
    ensure_eq(&stdout, &expected, "unexpected stdout")?;
    ensure_node_agrees(
        &[("main.ts", source.as_str())],
        "main.ts",
        &expected,
        "generator_loop_keeps_type_parameter",
    )
}

/// Rule (#616): a generic callee's callback slot binds its type parameters
/// from the callback whatever spells the generator it returns.
///
/// - An inline `function*` lowers at the checker's return
///   (`Generator<string, void, unknown>`), not at the slot's unbound
///   `Generator<T>` (`function_expression_value`): its yields are `JsString`.
/// - A callback exact wherever its slot spells a parameter, and differing
///   only in a returned generator's other channels (`() => nat()` at `() =>
///   Iterator<T>`), pins those parameters, and the adapter converts the rest
///   (`call_generics::callback_matches_where_bound`).
///
/// The program declares no `() => Iterator<number>` type of its own, so the
/// adapter's target `SmeltGenerator<f64, (), ()>` is interned at the call
/// site (`substituted_param_ty`).
///
/// Behaviour: Node's output. Type preservation: each call binds `T` at the
/// concrete type with no `SmeltUnknown` round-trip. Before the rule the inline
/// generator yielded `SmeltUnknown` and its call went through
/// `smelt_alias_erased_generic_list`, `step_it` was instantiated at `T =
/// SmeltUnknown` and its list converted back to `f64`, and the record literal
/// was refused.
#[test]
fn generator_callbacks_bind_at_their_call_sites() -> TestResult {
    let source = r#"function firstK<T>(mk: () => Generator<T>, k: number): T[] {
  const out: T[] = [];
  for (const x of mk()) { if (out.length >= k) break; out.push(x); }
  return out;
}
function stepIt<T>(mk: () => Iterator<T>, n: number): T[] {
  const it = mk();
  const out: T[] = [];
  for (let i = 0; i < n; i++) { const r = it.next(); if (r.done) break; out.push(r.value); }
  return out;
}
function* nat(): Generator<number> { let i = 0; while (true) { yield i++; } }
const words = firstK(function* () { yield "a"; yield "b"; }, 5);
console.log(words.join(","), words[1].toUpperCase());
const steps = stepIt(() => nat(), 4);
console.log(steps.join(","), steps[3] + 0.5);
"#;
    let expected = "a,b B\n0,1,2,3 3.5\n";
    let (generated, stdout) =
        build_and_run("generator_callbacks_bind_at_their_call_sites", source)?;
    let main_body = generated
        .split("fn main()")
        .nth(1)
        .ok_or_else(|| format!("no `fn main()` in:\n{generated}"))?;
    for needle in [
        ": SmeltList<JsString> = first_k(",
        ": SmeltList<f64> = step_it(",
    ] {
        ensure(
            main_body.contains(needle),
            format!("missing `{needle}` in:\n{main_body}"),
        )?;
    }
    for line in main_body
        .lines()
        .filter(|line| line.contains("first_k(") || line.contains("step_it("))
    {
        ensure(
            !line.contains("SmeltUnknown::Number")
                && !line.contains("smelt_alias_erased_generic_list"),
            format!("a generator callback call round-trips through `SmeltUnknown`:\n{line}"),
        )?;
    }
    ensure_eq(&stdout, &expected.to_owned(), "unexpected stdout")?;
    ensure_node_agrees(
        &[("main.ts", source)],
        "main.ts",
        expected,
        "generator_callbacks_bind_at_their_call_sites",
    )
}

/// Rule (#616): a record member declared `() => Iterator<T>` takes a function
/// returning a `Generator<T>` (`function_value_adapts_generator_to`), whose
/// resume channel differs; the backend's function-shape adapter views each
/// generator it returns at the declared type (`SmeltGenerator::adapt`).
///
/// Behaviour: Node's output, a `finally` included. Type preservation: the
/// literal is the `Seq` struct, its member the typed `() ->
/// SmeltGenerator<f64, (), ()>`. Before the rule the literal was refused with
/// a diagnostic.
#[test]
fn symbol_iterator_member_takes_a_generator_function() -> TestResult {
    let source = r#"type Seq = { [Symbol.iterator]: () => Iterator<number> };
function* upTo3(): Generator<number> { try { yield 1; yield 2; yield 3; } finally { console.log("done"); } }
const direct: Seq = { [Symbol.iterator]: upTo3 };
const wrapped: Seq = { [Symbol.iterator]: () => upTo3() };
let sum = 0;
for (const x of direct) sum += x;
for (const x of wrapped) { if (x > 1) break; sum += x * 10; }
console.log(sum);
"#;
    let expected = "done\ndone\n16\n";
    let (generated, stdout) =
        build_and_run("symbol_iterator_member_takes_a_generator_function", source)?;
    ensure(
        generated.contains(
            "__smelt_symbol_iterator: ::std::rc::Rc<dyn Fn() -> SmeltGenerator<f64, (), ()>>,",
        ),
        format!("the record member is not the typed iterator function in:\n{generated}"),
    )?;
    ensure_eq(
        &generated
            .matches(": Seq = Seq { __smelt_symbol_iterator:")
            .count(),
        &2,
        "both literals build the `Seq` struct",
    )?;
    ensure_eq(&stdout, &expected.to_owned(), "unexpected stdout")?;
    ensure_node_agrees(
        &[("main.ts", source)],
        "main.ts",
        expected,
        "symbol_iterator_member_takes_a_generator_function",
    )
}

/// Rule: a type parameter whose only home is the promise a callback returns
/// (`f: (x: T) => Promise<R>`, `run: () => Promise<T>`) is inferred through an
/// owned callback (`generic_lifting::type_param_inferable_through_callback`):
/// the call site adapts the argument to the instantiated slot
/// (`emitter::static_call_args`, rung 4b), so an `async` arrow, a shorter
/// arrow and a sync arrow returning a promise all bind it
/// (`generic_bindings::same_call_protocol`, `throws_alike`). The frontend
/// types an `async` arrow from its body when its contextual return
/// `Promise<R>` names the callee's parameter (`closure_contextual_return`).
/// A lift with such a parameter is judged by MIR opacity, not by the carrier
/// trial (`generic_lifting::lift_judged_by_mir_opacity`): `mapLimited` hands
/// its owned callback to an erased function, which touches the carrier without
/// inspecting an `R`.
///
/// Behaviour: the program prints Node's output, the retry path that throws
/// twice included. Type preservation: `mapAsync` keeps `R` and `retry` keeps
/// `T`, and the callers read `number[]`, `string[]` and `string`. Before the
/// rule `map_async` lifted only `T` with `f: .. -> SmeltFuture<SmeltUnknown>`,
/// `retry` was emitted fully erased, and `lengths` and `value` were
/// `SmeltList<SmeltUnknown>` and `SmeltUnknown` (`map_limited` lifted `T`
/// only; judged by the trial with `R` lifted, it lost both); with the callee
/// generic but the binding refused, each call instantiated `SmeltUnknown` and
/// converted the lists on the way in and out.
#[test]
fn async_callback_return_binds_type_parameter() -> TestResult {
    let fixtures = workspace_root()?.join("crates/smelt-transpiler/tests/fixtures/generic-lifting");
    let source = fs::read_to_string(fixtures.join("async_callback_return.ts"))?;
    let expected = fs::read_to_string(fixtures.join("async_callback_return.stdout"))?;
    let (generated, stdout) = build_and_run("async_callback_return_binds_type_parameter", &source)?;
    for line in [
        r"pub(crate) async fn map_async<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static, R: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(xs: SmeltList<T>, f: ::std::rc::Rc<dyn Fn(&T, f64) -> SmeltFuture<R>>) -> Result<SmeltList<R>, Box<dyn std::error::Error>> {",
        r"pub(crate) async fn retry<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(run: ::std::rc::Rc<dyn Fn() -> SmeltFuture<T>>, attempts: f64) -> Result<T, Box<dyn std::error::Error>> {",
        "let lengths: SmeltList<f64>;",
        "let tagged: SmeltList<JsString>;",
        "let doubled: SmeltList<f64>;",
        "let value: JsString;",
        "let total: f64;",
        r"pub(crate) async fn map_limited<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static, R: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(xs: SmeltList<T>, mut f: ::std::rc::Rc<dyn Fn(&T, f64) -> SmeltFuture<R>>, limit: Option<f64>) -> Result<SmeltList<R>, Box<dyn std::error::Error>> {",
        "let sizes: SmeltList<f64>;",
        "let labels: SmeltList<JsString>;",
        // Each call instantiates the slot concretely; an erased instantiation
        // (`map_async::<SmeltUnknown, SmeltUnknown>`, the lists converted on
        // the way in and out) keeps the lines above but drops these.
        "::std::rc::Rc<dyn Fn(&JsString, f64) -> SmeltFuture<f64>> =",
        "::std::rc::Rc<dyn Fn(&JsString, f64) -> SmeltFuture<JsString>> =",
        "::std::rc::Rc<dyn Fn() -> SmeltFuture<JsString>> =",
    ] {
        ensure(
            generated.contains(line),
            format!("missing `{line}` in:\n{generated}"),
        )?;
    }
    ensure_eq(&stdout, &expected, "unexpected stdout")?;
    ensure_node_agrees(
        &[("main.ts", source.as_str())],
        "main.ts",
        &expected,
        "async_callback_return_binds_type_parameter",
    )
}

/// The program of [`throwing_callbacks_bind_non_throwing_slots`].
const THROWING_CALLBACKS_SOURCE: &str = r#"function callIt<T>(mk: () => T): T { return mk(); }
function guarded<T>(mk: () => T, fallback: T): T {
  try { return mk(); } catch (e) { console.log("inner", (e as Error).message); return fallback; }
}
function mapAll<T>(xs: string[], f: (s: string, i: number) => T): T[] { return xs.map((s, i) => f(s, i)); }
function stepIt<T>(mk: () => Iterator<T>, n: number): T[] {
  const it = mk();
  const out: T[] = [];
  for (let i = 0; i < n; i++) { const r = it.next(); if (r.done) break; out.push(r.value); }
  return out;
}
function boom(x: number): number { if (x > 5) throw new Error("too big " + x); return x * 2; }
class Parser {
  static parse(s: string): number { const n = Number(s); if (Number.isNaN(n)) throw new RangeError("bad " + s); return n; }
}
function* nat(): Generator<number> { let i = 0; while (true) { yield i++; } }
type Seq = { [Symbol.iterator]: () => Iterator<number> };
const seq: Seq = { [Symbol.iterator]: () => nat() };
try { console.log(callIt(() => boom(9))); } catch (e) { console.log("outer", (e as Error).message); }
console.log(callIt(() => boom(2)) + 0.5);
console.log(guarded(() => boom(9), -1), guarded(() => Parser.parse("x"), -2), guarded(() => boom(3), -1));
try { console.log(mapAll(["1", "x"], Parser.parse)); } catch (e) { console.log("outer", (e as Error).name, (e as Error).message); }
console.log(mapAll(["2", "3"], Parser.parse).join(","));
const steps = stepIt(() => seq[Symbol.iterator](), 3);
console.log(steps.join(","), steps[2] + 0.5);
"#;

/// Rule (#616's last leftover): a callback that may throw, at a callback slot
/// that does not, binds the slot's type parameters
/// (`generic_bindings::callback_has_slot_convention`). The throw channel is no
/// type position: the call-site adapter routes the error through the panic
/// channel a non-throwing callee reports throws on (`smelt_panic_throw`).
///
/// Behaviour: Node's output for a throwing arrow, named function, static
/// method reference and record-member call, each with the throw caught by the
/// callee's caller, caught by the callee's own `try` (with the thrown value's
/// message), and not thrown at all; a shorter callback too. Type
/// preservation: every call binds `T` concretely. Before the rule each was
/// instantiated at `T = SmeltUnknown`, its callback's return erased
/// (`SmeltUnknown::Number(..)`) and the result converted back.
#[test]
fn throwing_callbacks_bind_non_throwing_slots() -> TestResult {
    let source = THROWING_CALLBACKS_SOURCE;
    let expected = "outer too big 9\n4.5\ninner too big 9\ninner bad x\n-1 -2 6\nouter RangeError bad x\n2,3\n0,1,2 2.5\n";
    let (generated, stdout) = build_and_run("throwing_callbacks_bind_non_throwing_slots", source)?;
    let main_body = generated
        .split("fn main()")
        .nth(1)
        .ok_or_else(|| format!("no `fn main()` in:\n{generated}"))?;
    let calls: Vec<&str> = main_body
        .lines()
        .filter(|line| {
            ["call_it(", "guarded(", "map_all(", "step_it("]
                .iter()
                .any(|callee| line.contains(callee))
        })
        .collect();
    ensure_eq(&calls.len(), &8, "one line per generic call")?;
    for line in calls {
        ensure(
            line.contains("smelt_panic_throw") && !line.contains("SmeltUnknown"),
            format!("a throwing callback's call is not bound concretely:\n{line}"),
        )?;
    }
    for needle in [
        ": SmeltList<f64> = step_it(",
        "move || -> SmeltGenerator<f64, (), ()> {",
        "move |smelt_arg0: JsString, smelt_arg1: f64| -> f64 {",
    ] {
        ensure(
            main_body.contains(needle),
            format!("missing `{needle}` in:\n{main_body}"),
        )?;
    }
    ensure_eq(&stdout, &expected.to_owned(), "unexpected stdout")?;
    ensure_node_agrees(
        &[("main.ts", source)],
        "main.ts",
        expected,
        "throwing_callbacks_bind_non_throwing_slots",
    )
}

/// A type parameter bounded by a key space (`K extends PropertyKey`,
/// `P extends PropertyKey`) is a Rust generic carrying the runtime's
/// `SmeltToPropKey`, the trait every property key (string, number, symbol)
/// implements, and each call binds it to the key type its callback or list
/// supplies.
///
/// Requirements: `groupBy`/`keyBy`/`countBy`/`zipObject`/`firstKey` keep `T`,
/// `K`, `P` and `V` generic, as does `describeAll`, which hands each `K` to
/// a `PropertyKey` parameter; a call passes its typed list and a callback
/// returning the concrete key (`-> JsString` for `n % 2 ? "odd" : "even"`,
/// `-> f64` for `s.length`); output matches Node, numeric keys enumerated as
/// ascending integer strings before string keys, a symbol key readable back.
///
/// Before: the bound had no liftable trait, so every such parameter erased
/// (`group_by(xs: SmeltList<SmeltUnknown>, key: &dyn Fn(&SmeltUnknown) ->
/// SmeltUnknown)`) and each call converted its list into and out of the
/// carrier.
#[test]
fn property_key_bound_lifts_with_prop_key_trait() -> TestResult {
    let fixtures = workspace_root()?.join("crates/smelt-transpiler/tests/fixtures/generic-lifting");
    let source = fs::read_to_string(fixtures.join("property_key_bound.ts"))?;
    let expected = fs::read_to_string(fixtures.join("property_key_bound.stdout"))?;
    let (generated, stdout) =
        build_and_run("property_key_bound_lifts_with_prop_key_trait", &source)?;
    let bounds = "Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static";
    for line in [
        format!(
            "pub(crate) fn group_by<T: {bounds}, K: SmeltToPropKey + {bounds}, F0: Fn(&T) -> K + ?Sized>(xs: SmeltList<T>, key: &F0) -> SmeltPropKeyRecord<SmeltList<T>> {{"
        ),
        format!(
            "pub(crate) fn key_by<T: {bounds}, K: SmeltToPropKey + {bounds}, F0: Fn(&T) -> K + ?Sized>(xs: SmeltList<T>, key: &F0) -> SmeltPropKeyRecord<T> {{"
        ),
        format!(
            "pub(crate) fn count_by<T: {bounds}, K: SmeltToPropKey + {bounds}, F0: Fn(&T) -> K + ?Sized>(xs: SmeltList<T>, key: &F0) -> SmeltPropKeyRecord<f64> {{"
        ),
        format!(
            "pub(crate) fn zip_object<P: SmeltToPropKey + {bounds}, V: {bounds}>(keys: SmeltList<P>, values: SmeltList<V>) -> SmeltPropKeyRecord<V> {{"
        ),
        format!(
            "pub(crate) fn first_key<K: SmeltToPropKey + {bounds}>(ks: SmeltList<K>) -> Option<K> {{"
        ),
        // Handing a `K` to a `PropertyKey` parameter erases it through its
        // bound (`emitter/union.rs`, `inject_union_value`); a `K` passed as
        // if it were already the carrier does not compile.
        format!(
            "pub(crate) fn describe_all<K: SmeltToPropKey + {bounds}>(keys: SmeltList<K>) -> SmeltList<JsString> {{"
        ),
        // The callback's body binds K: the call adapts it at the concrete key
        // type, not at the bound's `string | number | symbol`.
        "move |smelt_arg0: &f64| -> JsString {".to_owned(),
        "move |smelt_arg0: &JsString| -> f64 {".to_owned(),
        "= first_key(".to_owned(),
        // A `K` value keys the record through its own bound, not through
        // the erased carrier (`k.clone().into_smelt_unknown()`).
        "out.entry_or_insert(SmeltToPropKey::smelt_to_prop_key(&(k.clone())),".to_owned(),
    ] {
        ensure(
            generated.contains(&line),
            format!("missing `{line}` in:\n{generated}"),
        )?;
    }
    ensure_eq(&stdout, &expected, "unexpected stdout")?;
    ensure_node_agrees(
        &[("main.ts", source.as_str())],
        "main.ts",
        &expected,
        "property_key_bound_lifts_with_prop_key_trait",
    )
}

/// A type parameter bounded by `object` (an open bound: it names no member
/// and lowers to the erased carrier) lifts like an unconstrained one when
/// the body only moves its values, and its presence does not demote the
/// function's other parameters.
///
/// Requirements: `firstOf` and `keysOf` keep `T` generic (`Option<T>`, the
/// caller's `User` flowing through typed); `mapValues`, whose body reads a
/// member off its `T` (still an inspection, so `T` erases), keeps `V`
/// generic; output matches Node.
///
/// Before: `T extends object` refused the lift ("bounded parameter without
/// a liftable bound trait"), so `first_of(xs: SmeltList<SmeltUnknown>) ->
/// Option<SmeltUnknown>`. Lifting it without judging the function by MIR
/// opacity would erase `mapValues`' `V` together with its inspected `T`.
#[test]
fn object_bound_lifts_like_unconstrained() -> TestResult {
    let fixtures = workspace_root()?.join("crates/smelt-transpiler/tests/fixtures/generic-lifting");
    let source = fs::read_to_string(fixtures.join("object_bound.ts"))?;
    let expected = fs::read_to_string(fixtures.join("object_bound.stdout"))?;
    let (generated, stdout) = build_and_run("object_bound_lifts_like_unconstrained", &source)?;
    let bounds = "Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static";
    for line in [
        format!("pub(crate) fn first_of<T: {bounds}>(xs: SmeltList<T>) -> Option<T> {{"),
        format!("pub(crate) fn keys_of<T: {bounds}>(obj: T) -> SmeltList<JsString> {{"),
        format!(
            "pub(crate) fn map_values<V: {bounds}, F0: Fn(&SmeltUnknown, JsString) -> V + ?Sized>(obj: SmeltUnknown, f: &F0) -> SmeltRecord<JsString, V> {{"
        ),
        ": Option<User> = first_of(".to_owned(),
    ] {
        ensure(
            generated.contains(&line),
            format!("missing `{line}` in:\n{generated}"),
        )?;
    }
    ensure_eq(&stdout, &expected, "unexpected stdout")?;
    ensure_node_agrees(
        &[("main.ts", source.as_str())],
        "main.ts",
        &expected,
        "object_bound_lifts_like_unconstrained",
    )
}

/// A key-bounded parameter in a program with no symbol, record or other
/// property-key use still finds its `SmeltToPropKey` bound: the runtime's
/// symbol tier, which defines the trait, is demanded by the bound itself.
///
/// Requirement: `pass<K extends string | number>(k: K): K` lifts as
/// `K: SmeltToPropKey` and the crate compiles and matches Node. Before the
/// demand, the bound named a trait the trimmed runtime did not emit
/// (`cannot find trait SmeltToPropKey in this scope`).
#[test]
fn key_bound_alone_demands_its_trait() -> TestResult {
    let source = "function pass<K extends string | number>(k: K): K {\n  return k;\n}\nconsole.log(pass(4), pass(\"q\"));\n";
    let expected = "4 q\n";
    let (generated, stdout) = build_and_run("key_bound_alone_demands_its_trait", source)?;
    let line = "pub(crate) fn pass<K: SmeltToPropKey + Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(k: K) -> K {";
    ensure(
        generated.contains(line),
        format!("missing `{line}` in:\n{generated}"),
    )?;
    ensure_eq(&stdout.as_str(), &expected, "unexpected stdout")?;
    ensure_node_agrees(
        &[("main.ts", source)],
        "main.ts",
        expected,
        "key_bound_alone_demands_its_trait",
    )
}

/// Rule (`generic_lifting::body_only_moves`): an optional-chain member read
/// off a value typed as a bare type parameter (`key?.valueOf()` with
/// `key?: K`, `args[0]?.valueOf()` with `args: [key?: K]`) inspects that
/// `K`, as a projected place (`obj.name`) does; the optional chain lowers to
/// its own `OptionalField` rvalue, which the rule did not look at.
///
/// Behaviour: both functions compile and print Node's output. Before, an
/// unconstrained `describe2<K>` lifted `K` and its body read the member
/// through `Borrow<SmeltUnknown>` on a `&K` (E0277, also on main); an open
/// `K extends object` bound (now lifted like no bound) hit the same in
/// ts-pattern's `P.map`. Type preservation: `K` erases in both, the only
/// rendering that answers a member read.
#[test]
fn optional_chain_member_read_inspects_the_type_parameter() -> TestResult {
    let source = r#"function describe<K extends object>(...args: [key?: K]): string {
  if (args.length === 1) return "got " + args[0]?.valueOf();
  return "none";
}
function describe2<K>(key?: K): string {
  return "got " + key?.valueOf();
}
console.log(describe([1, 2]), describe(), describe2(5), describe2("s"));
"#;
    let expected = "got 1,2 none got 5 got s\n";
    let (generated, stdout) = build_and_run(
        "optional_chain_member_read_inspects_the_type_parameter",
        source,
    )?;
    for line in [
        "pub(crate) fn describe(args__0: Option<SmeltUnknown>) -> JsString {",
        "pub(crate) fn describe2(key: Option<SmeltUnknown>) -> JsString {",
    ] {
        ensure(
            generated.contains(line),
            format!("missing `{line}` in:\n{generated}"),
        )?;
    }
    ensure_eq(&stdout.as_str(), &expected, "unexpected stdout")?;
    ensure_node_agrees(
        &[("main.ts", source)],
        "main.ts",
        expected,
        "optional_chain_member_read_inspects_the_type_parameter",
    )
}
