//! Runtime execution tests for stdlib seams whose defects produced Rust
//! that compiled cleanly and then did the wrong thing at run time.
//!
//! 1. **A fallible stdlib operation must be catchable.** `JSON.parse` was
//!    emitted as an infallible `serde_json::from_str(..).expect(..)`. A
//!    statement carries no unwind edge, so the parse could never reach an
//!    enclosing `try`: MIR dropped the `catch` block for want of a predecessor,
//!    and a JavaScript-catchable `SyntaxError` became a process abort.
//!
//! 2. **`Reflect.ownKeys` reports symbol keys.** It was lowered as
//!    `Object.keys`, whose projection deliberately filters the `__smelt_symbol:`
//!    storage keys out, and typed `List<string>` — which also const-folded every
//!    consumer's `typeof key === 'string'` guard.
//!
//! 3. **JavaScript and Rust regex syntax differ.** A JavaScript character class
//!    containing a bare `[` does not compile as Rust, and an uncompilable
//!    pattern used to make `replace`/`split`/`matchAll` return their input
//!    unchanged — a silent no-op that looked like a passing program.
//!
//! 4. **A replacement string is a pattern.** `$&`, `` $` ``, `$'`, `$$`, `$n`
//!    and `$<name>` stand for parts of the match; the runtime pushed the
//!    replacement text verbatim, so `'\\$&'` inserted the two characters `$&`.
//!
//! 5. **JSON enters typed code at its declared type.** A `JSON.parse` /
//!    `json()` value flowing into a declared type is decoded strictly into
//!    that type's concrete Rust storage and a mismatch throws a catchable
//!    `TypeError` (Bun `--aot`'s typed entry check, oven-sh/bun#45631); the
//!    lenient coercion it replaced defaulted or NaN-ed the wrong value with no
//!    error. See `docs/json-entry-decoding.md`.
//!
//! Each case is a TypeScript Vitest test: lowering emits a `#[test]`, and a
//! green `cargo test` on the generated crate means every `expect(...)` held.
//! None of these can be pinned by a string golden — cases 1 and 3 need the
//! program to actually run to show the wrong control flow, and cases 2 and 4
//! need the real runtime values.
//!
//! The tier is `#[ignore]`d because it compiles and executes real crates. Run it
//! explicitly:
//!
//! ```sh
//! cargo test -p smelt-codegen-rust --test runtime_tiers -- --ignored stdlib_boundary_runtime::
//! ```

#![expect(
    clippy::expect_used,
    reason = "runtime tests fail fast on invalid fixture setup"
)]

use crate::harness;

use harness::{emit_program, run_generated_tests};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

/// Returns a unique scratch directory root for this test run.
fn scratch_root() -> PathBuf {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "smelt-stdlib-boundary-runtime-{}-{seq}",
        std::process::id()
    ))
}

/// Emit `source` as a crate and run its generated Vitest tests.
fn run_fixture(source: &str, crate_name: &str) {
    let root = scratch_root();
    let crate_dir = root.join("crate");
    std::fs::create_dir_all(&crate_dir).expect("create crate dir");
    let outcome = std::panic::catch_unwind(|| {
        emit_program(source, crate_name, &crate_dir);
        run_generated_tests(source, &crate_dir);
    });
    // The scratch root holds the emitted crate (its build lives in the
    // harness shared target directories); it is removed on the FAILURE path
    // too, rather than left behind in `/tmp` once per failing case.
    // `SMELT_KEEP_RUNTIME_SCRATCH=1` keeps it for a debugging session.
    if std::env::var_os("SMELT_KEEP_RUNTIME_SCRATCH").is_none() {
        drop(std::fs::remove_dir_all(&root));
    }
    if let Err(payload) = outcome {
        std::panic::resume_unwind(payload);
    }
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn a_malformed_json_document_is_caught_not_aborted() {
    // The `catch` arm is the assertion: if the parse cannot throw, MIR has no
    // edge into the arm and the arm is gone, so `isJson('nope')` answers `true`
    // (or the process aborts on the `.expect`). Nothing about this is visible in
    // the emitted text alone -- the program has to run.
    let source = r#"
import { test, expect } from "vitest";

function isJson(value: string): boolean {
  try {
    JSON.parse(value);
    return true;
  } catch {
    return false;
  }
}

function parseKind(value: string): string {
  try {
    const parsed = JSON.parse(value);
    return typeof parsed;
  } catch (error) {
    return "threw";
  }
}

test("a malformed JSON document is caught, not aborted", () => {
  expect(isJson("{}")).toBe(true);
  expect(isJson("[1,2]")).toBe(true);
  expect(isJson("invalid json")).toBe(false);
  expect(isJson("")).toBe(false);
  expect(parseKind("{}")).toBe("object");
  expect(parseKind("oops")).toBe("threw");
});
"#;
    run_fixture(source, "smelt_json_parse_catchable");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn own_keys_reports_string_and_symbol_keys() {
    // A symbol-keyed property IS stored, so `Reflect.ownKeys` must report it and
    // its element type must stay dynamic enough for the caller's `typeof` test
    // to be a real test. The string/symbol counts are what a `List<string>`
    // element type cannot produce.
    let source = r#"
import { test, expect } from "vitest";

function keyKinds(value: object): string {
  let strings = 0;
  let symbols = 0;
  for (const key of Reflect.ownKeys(value)) {
    if (typeof key === "string") {
      strings += 1;
    } else {
      symbols += 1;
    }
  }
  return `${strings}/${symbols}`;
}

test("Reflect.ownKeys reports string and symbol keys", () => {
  const marker = Symbol("marker");
  expect(keyKinds({ a: 1, b: 2 })).toBe("2/0");
  expect(keyKinds({ [marker]: 1 })).toBe("0/1");
  expect(keyKinds({ a: 1, [marker]: 2 })).toBe("1/1");
  expect(keyKinds({})).toBe("0/0");
  // `Object.keys` is the string half only -- the two are not interchangeable.
  expect(Object.keys({ a: 1, [marker]: 2 }).length).toBe(1);
});
"#;
    run_fixture(source, "smelt_reflect_own_keys");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn a_javascript_character_class_compiles_as_rust() {
    // `[\\^$.*+?()[\]{}|]` is a valid JavaScript class whose bare `[` opens a
    // NESTED class in Rust, leaving the outer one unterminated. Because an
    // uncompilable pattern used to make `replace` return its input, the wrong
    // answer was "the input", which reads as a plausible result.
    let source = r#"
import { test, expect } from "vitest";

function escapeRegExp(value: string): string {
  return value.replace(/[\\^$.*+?()[\]{}|]/g, "\\$&");
}

function bracketsOnly(value: string): string {
  return value.replace(/[\[\]]/g, "-");
}

function literalBracket(value: string): string {
  return value.replace(/[a[b]/g, "*");
}

test("a JavaScript character class compiles as Rust", () => {
  expect(escapeRegExp("^$.*+?()[]{}|\\")).toBe("\\^\\$\\.\\*\\+\\?\\(\\)\\[\\]\\{\\}\\|\\\\");
  expect(escapeRegExp("abc")).toBe("abc");
  expect(bracketsOnly("a[b]c")).toBe("a-b-c");
  expect(literalBracket("a[bc")).toBe("***c");
});
"#;
    run_fixture(source, "smelt_regex_character_class");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn an_asymmetric_matcher_answers_for_itself_at_every_nesting_depth() {
    // `expect.arrayContaining(..)` is a matcher VALUE. `expect` in a value
    // position used to lower to an EMPTY record, so the member read
    // `arrayContaining` answered `undefined`, the emitted fallback callback
    // returned `null`, and the assertion became `array == null`. The nesting
    // cases are the reason the deep equality must consult the marker at every
    // level rather than only at the top.
    let source = r#"
import { test, expect, vi } from "vitest";

test("an asymmetric matcher answers for itself", () => {
  expect([1, 2, 3]).toEqual(expect.arrayContaining([3, 1]));
  expect([1]).not.toEqual(expect.arrayContaining([9]));
  expect([1, 2, 3]).toEqual(expect.not.arrayContaining([9]));
  expect({ a: 1, b: 2 }).toEqual(expect.objectContaining({ a: 1 }));
  expect({ a: 1 }).not.toEqual(expect.objectContaining({ a: 2 }));
  expect("hello world").toEqual(expect.stringContaining("lo wo"));
  expect("hello").toEqual(expect.stringMatching(/^h.*o$/));
  expect(1.001).toEqual(expect.closeTo(1, 2));
  expect(2).not.toEqual(expect.closeTo(1, 2));
  expect("anything").toEqual(expect.anything());
  expect(null).not.toEqual(expect.anything());
  expect(7).toEqual(expect.any(Number));
  expect("s").toEqual(expect.any(String));
  expect(7).not.toEqual(expect.any(String));
});

test("a nested asymmetric matcher answers for its own part of the value", () => {
  expect({ id: 4, name: "x" }).toEqual({ id: expect.any(Number), name: "x" });
  expect({ id: "4" }).not.toEqual({ id: expect.any(Number) });
  expect([1, "a"]).toEqual([expect.any(Number), expect.anything()]);
  expect({ tags: ["a", "b"] }).toEqual({ tags: expect.arrayContaining(["b"]) });
});

test("a mock call assertion consults the matcher too", () => {
  const spy = vi.fn();
  spy(41, "text");
  expect(spy).toHaveBeenCalledWith(expect.any(Number), expect.anything());
  expect(spy).toHaveBeenCalledWith(41, expect.stringContaining("ex"));
});

test("an ordinary deep equality is unchanged", () => {
  expect({ a: [1, { b: 2 }] }).toEqual({ a: [1, { b: 2 }] });
  expect({ a: 1 }).not.toEqual({ a: 1, b: 2 });
  expect([1, 2]).not.toEqual([2, 1]);
});
"#;
    run_fixture(source, "smelt_asymmetric_matchers");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn a_spy_replaces_the_member_records_calls_and_forwards_to_the_original() {
    // `vi.spyOn` used to lower to an inert `null`, so nothing was installed and
    // nothing recorded: `spy.mock.calls` read off `null` and coerced to the
    // empty list. All three halves of a spy are asserted here, because a spy
    // that records without forwarding breaks the code under test and a spy that
    // forwards without recording tells the test nothing.
    //
    // Both a plain user object and a host `AbortSignal` are covered: the second
    // is the case that needs the member read and the spy to agree on how a
    // synthesized host method resolves.
    let source = r#"
import { test, expect, vi } from "vitest";

test("a spy over a plain object records, forwards and restores", () => {
  let calls = 0;
  // The receiver is erased, which is what puts the member read on the dynamic
  // path a spy can intercept. A statically typed method call is emitted as a
  // direct call to the method and never consults the member at all -- a
  // separate rule about how `recv.m(..)` lowers, not about spies.
  const target: any = {
    greet(name: string): string {
      calls += 1;
      return `hi ${name}`;
    },
  };
  const original = target.greet;
  const spy = vi.spyOn(target, "greet");
  const answer = target.greet("ada");

  // Forwarded: the original ran and produced its value.
  expect(answer).toBe("hi ada");
  expect(calls).toBe(1);
  // Recorded: the call the program made is the call the spy saw.
  expect(spy.mock.calls.length).toBe(1);
  expect(spy.mock.calls[0][0]).toBe("ada");

  spy.mockRestore();
  target.greet("bob");
  expect(calls).toBe(2);
});

test("a spy over a host method sees the registrations library code makes", () => {
  const controller = new AbortController();
  const spy = vi.spyOn(controller.signal, "addEventListener");
  let aborted = 0;
  controller.signal.addEventListener("abort", () => {
    aborted += 1;
  });

  expect(spy.mock.calls.length).toBe(1);
  expect(spy.mock.calls[0][0]).toBe("abort");
  // Forwarding means the real registration happened, so aborting still fires.
  controller.abort();
  expect(aborted).toBe(1);
});

test("vi.restoreAllMocks puts every spied member back", () => {
  let calls = 0;
  const target: any = { value(): number { calls += 1; return 1; } };
  const spy = vi.spyOn(target, "value");
  target.value();
  expect(spy.mock.calls.length).toBe(1);
  vi.restoreAllMocks();
  target.value();
  // The member is the original again, so the spy records nothing more while
  // the original still runs.
  expect(spy.mock.calls.length).toBe(1);
  expect(calls).toBe(2);
});
"#;
    run_fixture(source, "smelt_vitest_spy_on");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn a_replacement_string_expands_its_dollar_patterns() {
    // ECMA-262 `GetSubstitution`. Pushing the replacement verbatim inserted the
    // literal characters `$&` / `$1`, which no static check can see.
    let source = r#"
import { test, expect } from "vitest";

test("a replacement string expands its dollar patterns", () => {
  expect("a-b".replace(/-/g, "$&$&")).toBe("a--b");
  expect("ab".replace(/(a)(b)/, "$2$1")).toBe("ba");
  expect("x".replace(/x/, "$$")).toBe("$");
  expect("abc".replace(/b/, "[$`|$']")).toBe("a[a|c]c");
  expect("2024".replace(/(?<year>\d{4})/, "y=$<year>")).toBe("y=2024");
  // A group number past the last group stays literal, as does any other `$x`.
  expect("ab".replace(/(a)/, "$2")).toBe("$2b");
  expect("ab".replace(/a/, "$z")).toBe("$zb");
});
"#;
    run_fixture(source, "smelt_regex_replacement_patterns");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn a_bounded_repetition_with_a_large_upper_bound_still_compiles() {
    // JavaScript imposes no size limit on a `RegExp`. Rust's `regex` crate
    // defaults to a 10 MiB compiled program because it is written to accept
    // patterns from untrusted input -- and `X{0,N}` for a large `N`, the
    // idiomatic JavaScript way to write a repetition that cannot be made to
    // backtrack forever, expands to roughly `N` copies of `X` and blows that
    // budget. The pattern below is remeda's `stringToPath` scanner, which pairs
    // four such bounds with named groups and a sticky flag; over the default
    // budget the engine reported it as a SYNTAX error, so a perfectly
    // well-formed pattern behaved as if it could not be parsed.
    //
    // Nothing about this is visible in the emitted text: the pattern is
    // translated at emit time and the budget only decides whether the automaton
    // can be built, so the program has to run.
    let source = r#"
import { test, expect } from "vitest";

const PATH_RE =
  /\.{0,4096}(?<propName>[^.[\]]+)|\['(?<quoted>.{0,4096}?)'\]|\["(?<doubleQuoted>.{0,4096}?)"\]|\[(?<unquoted>.{0,4096}?)\]/uy;

function firstProp(path: string): string {
  PATH_RE.lastIndex = 0;
  const match = PATH_RE.exec(path);
  if (match === null) {
    return "";
  }
  const groups = match.groups!;
  return groups.propName ?? groups.quoted ?? groups.doubleQuoted ?? groups.unquoted ?? "";
}

test("a bounded repetition with a large upper bound compiles and matches", () => {
  expect(firstProp("alpha.beta")).toBe("alpha");
  expect(firstProp("['quoted']")).toBe("quoted");
  expect(firstProp('["double"]')).toBe("double");
  expect(firstProp("[12]")).toBe("12");
  expect(firstProp("")).toBe("");
});
"#;
    run_fixture(source, "smelt_regex_large_bounded_repetition");
}

/// Shared TypeScript declarations for the strict JSON entry-decode cases.
///
/// The shapes cover every decodable family `emitter::json_decode` handles:
/// nested interfaces, an optional property, a nullable property, a literal
/// union reached through an alias, a discriminated union of interfaces, a
/// `Record`, a tuple, a recursive interface and an `unknown` leaf. `VALID`
/// matches `Order` and also carries an undeclared `extra` property.
const JSON_DECODE_DECLARATIONS: &str = r#"
interface Circle { kind: "circle"; r: number }
interface Square { kind: "square"; side: number }
type Shape = Circle | Square;
type Mode = "fast" | "slow";
interface Tree { value: number; children: Tree[] }
interface Point { x: number; y: number }
interface Order {
  id: number;
  note?: string;
  discount: number | null;
  mode: Mode;
  shapes: Shape[];
  totals: Record<string, number>;
  range: [number, number];
  tree: Tree;
  meta: unknown;
}

function decodeOrder(text: string): Order {
  return JSON.parse(text);
}

function failure(text: string): string {
  try {
    const order: Order = JSON.parse(text);
    return "decoded " + order.id;
  } catch (error) {
    if (error instanceof TypeError) {
      return "TypeError: " + (error as Error).message;
    }
    return "other: " + (error as Error).name;
  }
}

function width(point: Point): number {
  return point.x;
}

function passed(text: string): string {
  try {
    return "passed " + width(JSON.parse(text) as Point);
  } catch (error) {
    return (error as Error).name + ": " + (error as Error).message;
  }
}

const VALID = '{"id":7,"discount":null,"mode":"fast","shapes":[{"kind":"square","side":3},{"kind":"circle","r":1.5}],"totals":{"a":1,"b":2},"range":[1,9],"tree":{"value":1,"children":[{"value":2,"children":[]}]},"meta":{"any":[1,"x"]},"extra":true}';

function withField(field: string): string {
  return VALID.replace('"id":7,', field);
}
"#;

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn json_matching_a_declared_type_decodes_into_concrete_values() {
    // The behavioral half of the strict-decode rule: JSON that matches the
    // declared type yields the values Node yields (every expectation below was
    // checked against `node --experimental-transform-types`) -- through a
    // return type, an annotation, a tuple annotation and `JSON.parse<T>`.
    // The last `point` line keeps a property the type does not declare, as
    // Node does (`crate::json_extras` in the code generator). Corrected
    // requirement: it used to expect `{"x":1,"y":2}` (the key dropped, as
    // `Bun.validate` drops it) and was listed as an open Node defect; under
    // structural typing a `Point` still owns `z`, so Node's
    // `{"x":1,"y":2,"z":3}` is the requirement.
    let source = format!(
        r#"
import {{ test, expect }} from "vitest";
{JSON_DECODE_DECLARATIONS}
test("JSON matching a declared type decodes", () => {{
  const order = decodeOrder(VALID);
  expect(order.id).toBe(7);
  expect(order.note).toBe(undefined);
  expect(order.mode).toBe("fast");
  expect(order.shapes.length).toBe(2);
  const first = order.shapes[0];
  if (first.kind === "square") {{
    expect(first.side).toBe(3);
  }} else {{
    expect("circle").toBe("square");
  }}
  expect(order.totals["b"]).toBe(2);
  expect(order.range[1]).toBe(9);
  expect(order.tree.children[0].value).toBe(2);
  expect(order.tree.children[0].children.length).toBe(0);
  const pair: [string, boolean] = JSON.parse('["a",true]');
  expect(pair[0]).toBe("a");
  expect(pair[1]).toBe(true);
  expect(JSON.parse<number[]>("[1,2,3]").length).toBe(3);
  const point: Point = JSON.parse('{{"x":1,"y":2,"z":3}}');
  expect(JSON.stringify(point)).toBe('{{"x":1,"y":2,"z":3}}');
}});
"#
    );
    run_fixture(&source, "smelt_json_decode_valid");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn json_not_matching_a_declared_type_throws_a_catchable_type_error() {
    // The Bun-aligned divergence: Node carries each wrong value silently (it
    // prints `decoded 7` / `decoded undefined` for every line); the decoder
    // throws a catchable `TypeError` naming the expected type, the received
    // value and the path. Each line is one mismatch class a broken decoder
    // would let through: kind (string for number), missing required property,
    // `null` where only `undefined` is admitted, nullable kind, literal value,
    // nested kind inside a union arm, no union arm, record value, tuple arity,
    // recursive element, top-level kind -- and a malformed document still
    // throws the parse's `SyntaxError`, not a `TypeError`.
    let source = format!(
        r#"
import {{ test, expect }} from "vitest";
{JSON_DECODE_DECLARATIONS}
test("JSON not matching a declared type throws a catchable TypeError", () => {{
  expect(failure(VALID)).toBe("decoded 7");
  expect(failure(withField('"id":"7",'))).toBe('TypeError: expected number, got string "7" at .id');
  expect(failure(withField(""))).toBe("TypeError: expected number, got undefined at .id");
  expect(failure(withField('"id":7,"note":null,'))).toBe("TypeError: expected string | undefined, got null at .note");
  expect(failure(VALID.replace('"discount":null', '"discount":"5"'))).toBe('TypeError: expected number | null, got string "5" at .discount');
  expect(failure(VALID.replace('"fast"', '"medium"'))).toBe('TypeError: expected "fast" | "slow", got string "medium" at .mode');
  expect(failure(VALID.replace('"side":3', '"side":"3"'))).toBe('TypeError: expected number, got string "3" at .shapes[0].side');
  expect(failure(VALID.replace('{{"kind":"square","side":3}}', '{{"kind":"hexagon"}}'))).toBe("TypeError: expected Circle | Square, got object at .shapes[0]");
  expect(failure(VALID.replace('"b":2', '"b":true'))).toBe("TypeError: expected number, got boolean true at .totals.b");
  expect(failure(VALID.replace("[1,9]", "[1,9,10]"))).toBe("TypeError: expected [number, number], got array of length 3 at .range");
  expect(failure(VALID.replace('"value":2', '"value":null'))).toBe("TypeError: expected number, got null at .tree.children[0].value");
  expect(failure("[1]")).toBe("TypeError: expected Order, got array");
  expect(failure("{{nope")).toBe("other: SyntaxError");
  // Into a parameter that has room for an unchecked `null`: the type is still
  // named as the source writes it.
  expect(passed('{{"x":1,"y":"2"}}')).toBe('TypeError: expected number, got string "2" at .y');
  expect(passed("5")).toBe("TypeError: expected Point, got number 5");
}});
"#
    );
    run_fixture(&source, "smelt_json_decode_mismatch");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn a_decoded_record_keeps_the_keys_its_type_does_not_declare() {
    // Under structural typing a value decoded into `Point` still owns the
    // keys `Point` does not name, and every construct that enumerates own
    // keys sees them (`crate::json_extras` in the code generator). Every
    // expectation is Node's. `Point` and `Box` stay by-value records (the
    // hidden extras field: re-serializing, spreads into the same and into a
    // wider record, deep equality, structured clone, an erased view);
    // `Tagged` is enumerated, so it is a live record whose open shape keeps
    // the decoded object's keys in their JSON order.
    let source = r#"
import { test, expect } from "vitest";

interface Point { x: number; y: number }
interface Labeled { x: number; y: number; label?: string }
interface Tagged { id: number; tag: string }
interface Box { point: Point; tags: Tagged[] }

function decodePoint(text: string): Point {
  return JSON.parse(text);
}

function erasedText(value: unknown): string {
  return JSON.stringify(value);
}

const BOX = '{"point":{"x":1,"y":2,"q":[1,"a"]},"tags":[{"id":1,"tag":"a","extra":null}],"more":{"n":1}}';

test("a decoded record keeps the keys its type does not declare", () => {
  const point = decodePoint('{"x":1,"y":2,"z":3}');
  expect(JSON.stringify(point)).toBe('{"x":1,"y":2,"z":3}');
  const copy: Point = { ...point };
  expect(JSON.stringify(copy)).toBe('{"x":1,"y":2,"z":3}');
  const moved: Point = { ...point, x: 5, y: 6 };
  expect(JSON.stringify(moved)).toBe('{"x":5,"y":6,"z":3}');
  const labeled: Labeled = { ...point };
  expect(JSON.stringify(labeled)).toBe('{"x":1,"y":2,"z":3}');
  expect(point).toEqual(decodePoint('{"x":1,"y":2,"z":3}'));
  expect(point).not.toEqual(decodePoint('{"x":1,"y":2,"z":4}'));
  expect(point).not.toEqual(decodePoint('{"x":1,"y":2}'));
  const box: Box = JSON.parse(BOX);
  expect(JSON.stringify(box)).toBe(BOX);
  expect(JSON.stringify(structuredClone(box))).toBe(BOX);
  expect(erasedText(box)).toBe(BOX);
  const plain: Point = { x: 1, y: 2 };
  expect(JSON.stringify(plain)).toBe('{"x":1,"y":2}');
});

test("an enumerated decoded record lists the undeclared keys in JSON order", () => {
  const box: Box = JSON.parse(BOX);
  const tagged = box.tags[0];
  expect(Object.keys(tagged)).toEqual(["id", "tag", "extra"]);
  expect(Object.values(tagged).length).toBe(3);
  const seen: string[] = [];
  for (const key in tagged) {
    seen.push(key);
  }
  expect(seen.join(",")).toBe("id,tag,extra");
  const reordered: Tagged = JSON.parse('{"extra":1,"tag":"b","id":2}');
  expect(Object.keys(reordered).join(",")).toBe("extra,tag,id");
  const ordered: Tagged = JSON.parse('{"id":2,"tag":"b","extra":1}');
  const spread: Tagged = { ...ordered, id: 3 };
  expect(JSON.stringify(spread)).toBe('{"id":3,"tag":"b","extra":1}');
});
"#;
    run_fixture(source, "smelt_json_decode_extras");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn a_json_body_read_decodes_into_its_declared_type() {
    // `await response.json()` / `await request.json()` flowing into a declared
    // type is the same entry boundary as `JSON.parse`: a matching body decodes,
    // a mismatching one rejects with a catchable `TypeError`.
    let source = r#"
import { test, expect } from "vitest";

interface Point { x: number; y: number }

async function readResponse(body: string): Promise<string> {
  try {
    const point: Point = await new Response(body).json();
    return "ok " + (point.x + point.y);
  } catch (error) {
    return (error as Error).name + ": " + (error as Error).message;
  }
}

async function readRequest(body: string): Promise<string> {
  const request = new Request("http://example.test/", { method: "POST", body });
  try {
    const point: Point = await request.json();
    return "ok " + (point.x + point.y);
  } catch (error) {
    return (error as Error).name + ": " + (error as Error).message;
  }
}

test("a json() body read decodes into its declared type", async () => {
  expect(await readResponse('{"x":1,"y":2}')).toBe("ok 3");
  expect(await readResponse('{"x":1,"y":"2"}')).toBe('TypeError: expected number, got string "2" at .y');
  expect(await readRequest('{"x":3,"y":4}')).toBe("ok 7");
  expect(await readRequest('{"x":3}')).toBe("TypeError: expected number, got undefined at .y");
});
"#;
    run_fixture(source, "smelt_json_body_decode");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn json_decodes_an_int32_slot_as_a_whole_number_in_range() {
    // Where item 1 (typed JSON decode) meets item 6b (Bun's `int32`): Bun's
    // validator "checks an `int32` property as a whole number in range", and
    // smelt stores the slot as a Rust `i32`. A whole number in range decodes;
    // a fraction, a value past 2^31 - 1 and `-0` (which an `i32` cannot hold)
    // throw a catchable `TypeError` naming `int32`.
    let source = r#"
import { test, expect } from "vitest";
import type { int32 } from "bun";

interface Cell { column: int32; label: string }

function read(text: string): string {
  try {
    const cell: Cell = JSON.parse(text);
    return "ok " + (cell.column + 1) + " " + cell.label;
  } catch (error) {
    return (error as Error).name + ": " + (error as Error).message;
  }
}

test("JSON decodes an int32 slot as a whole number in range", () => {
  expect(read('{"column":7,"label":"a"}')).toBe("ok 8 a");
  expect(read('{"column":-2147483648,"label":"b"}')).toBe("ok -2147483647 b");
  expect(read('{"column":1.5,"label":"c"}')).toBe("TypeError: expected int32, got number 1.5 at .column");
  expect(read('{"column":2147483648,"label":"d"}')).toBe("TypeError: expected int32, got number 2147483648 at .column");
  expect(read('{"column":-0,"label":"e"}')).toBe("TypeError: expected int32, got number -0 at .column");
});
"#;
    run_fixture(source, "smelt_json_decode_int32");
}
