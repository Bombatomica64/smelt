//! Runtime execution tests for the byte-backed host objects, host-constructor
//! identity, and the `arguments` exotic object.
//!
//! Every clone or deep-equality path over binary data needs these: the byte
//! buffers carry real bytes, so `buffer.slice(0)` is a new object of the same
//! identity and `new Uint8Array(arrayBuffer)` views the bytes; `Blob === Blob` holds
//! and a host record's `.constructor` is the constructor; and `arguments` holds its
//! values and enumerates index keys, as `isEqual(toArgs([1, 2, 3]), { 0: 1, 1: 2,
//! 2: 3 })` requires.
//!
//! String-golden tests in `src/tests/part_7_tests.rs` prove the right helpers and
//! markers are *emitted*. Only running the program proves the resulting records
//! carry real bytes, keep distinct identities, and enumerate the right keys.
//!
//! Each case is a TypeScript Vitest test; lowering it emits a `#[test]`, so this
//! tier lowers the program to a crate and runs `cargo test` on it — a green run
//! means every `expect(...)` held at runtime. The tier is `#[ignore]`d because it
//! compiles and executes real crates. Run it explicitly:
//!
//! ```sh
//! cargo test -p smelt-codegen-rust --test runtime_tiers -- --ignored host_representation_runtime::
//! ```

#![expect(
    clippy::expect_used,
    reason = "runtime tests fail fast on invalid fixture setup"
)]

use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

use crate::harness;

use crate::harness::to_hir;
use harness::run_generated_tests;
use smelt_codegen_rust::{CrateKind, EmitOptions, emit_crate};
use smelt_frontend_ts::{HirCtx, scan_written_host_globals};
use smelt_hir::FileId;

/// Lowers `source` through the real pipeline and emits a runnable program crate.
///
/// The host-global override prepass runs first, exactly as the transpiler does
/// it: which host constructors a program REASSIGNS is a whole-program fact, and
/// without it a `globalThis.File = ...` write is not recognized as one.
fn emit_program(source: &str, crate_name: &str, crate_dir: &Path) {
    let mut ctx = HirCtx::new();
    ctx.written_host_globals
        .extend(scan_written_host_globals(source, "<memory>"));
    to_hir(source, FileId(0), &mut ctx).expect("HIR lowering");
    let mut mir = smelt_mir::lower_hir(&ctx.krate).expect("MIR lowering");
    smelt_mir::opt::optimize(&mut mir);
    let options = EmitOptions::new(crate_name.to_owned()).with_crate_kind(CrateKind::Program);
    emit_crate(&mir, crate_dir, &options).expect("crate emission");
}

/// Returns a unique scratch directory root for this test run.
fn scratch_root() -> PathBuf {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "smelt-host-representation-runtime-{}-{seq}",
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
fn byte_buffer_slice_returns_a_distinct_record_of_the_same_host_kind() {
    // `buffer.slice(0)` is *the* shallow-clone shape for a byte buffer, so it has
    // to answer a new object of the same host identity with the same bytes.
    // A slice must also report *its own* length, not its source's.
    let source = r#"
import { test, expect } from "vitest";
test("ArrayBuffer.slice yields a distinct ArrayBuffer with the same bytes", () => {
  const buffer = new ArrayBuffer(8);
  const cloned = buffer.slice(0);
  expect(cloned).not.toBe(buffer);
  expect(cloned).toEqual(buffer);
  expect(cloned instanceof ArrayBuffer).toBe(true);
  expect(cloned.byteLength).toBe(8);
});
test("SharedArrayBuffer keeps its own byte length", () => {
  const buffer = new SharedArrayBuffer(8);
  expect(buffer.byteLength).toBe(8);
  expect(buffer instanceof SharedArrayBuffer).toBe(true);
});
test("a partial slice reports the sliced length, not the source length", () => {
  const buffer = new ArrayBuffer(8);
  const part = buffer.slice(2, 5);
  expect(part.byteLength).toBe(3);
  expect(buffer.byteLength).toBe(8);
});
test("Buffer.subarray yields a distinct Buffer with the same bytes", () => {
  const buffer = Buffer.from([1, 2, 3]);
  const sub = (buffer as any).subarray();
  expect(sub).not.toBe(buffer);
  expect(sub).toEqual(buffer);
  expect(sub.length).toBe(3);
});
"#;
    run_fixture(source, "smelt_byte_buffer_slice");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn byte_buffer_elements_are_readable_writable_and_viewable() {
    // A byte buffer's indexed slots are its bytes, so the `a[i]` element walk that
    // deep-equality performs over a typed-array-tagged value tells two buffers apart,
    // and `new Uint8Array(arrayBuffer)` views the buffer's bytes.
    let source = r#"
import { test, expect } from "vitest";
test("Buffer index reads see the bytes", () => {
  const buffer = Buffer.from([7, 8, 9]);
  const asAny = buffer as any;
  expect(asAny[0]).toBe(7);
  expect(asAny[2]).toBe(9);
  expect(asAny.length).toBe(3);
});
test("index writes land in the byte storage", () => {
  const buffer = Buffer.from([0, 0, 0]);
  const asAny = buffer as any;
  asAny[1] = 5;
  expect(asAny[1]).toBe(5);
  expect(asAny[0]).toBe(0);
});
test("a typed array over an ArrayBuffer views its bytes", () => {
  const buffer = new ArrayBuffer(4);
  const view = new Uint8Array(buffer);
  expect(view.length).toBe(4);
  expect(view[0]).toBe(0);
});
test("ArrayBuffer.isView distinguishes views from storage", () => {
  expect(ArrayBuffer.isView(new ArrayBuffer(4))).toBe(false);
  expect(ArrayBuffer.isView(new SharedArrayBuffer(4))).toBe(false);
  expect(ArrayBuffer.isView(Buffer.from([1]))).toBe(true);
  expect(ArrayBuffer.isView(new DataView(new ArrayBuffer(4)))).toBe(true);
});
"#;
    run_fixture(source, "smelt_byte_buffer_elements");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn dataview_keeps_its_buffer_offset_and_length() {
    // A `DataView` is a *window* over separate storage, so it must retain the
    // buffer it was built over plus its offset and length — all three of which the
    // reflected clone shape `new Constructor(view.buffer.slice(0))` reads back.
    let source = r#"
import { test, expect } from "vitest";
test("a DataView over a whole buffer reports the full window", () => {
  const buffer = new ArrayBuffer(8);
  const view = new DataView(buffer);
  expect(view.byteOffset).toBe(0);
  expect(view.byteLength).toBe(8);
  expect(view.buffer instanceof ArrayBuffer).toBe(true);
  expect(view instanceof DataView).toBe(true);
});
test("an offset DataView reports its own window", () => {
  const buffer = new ArrayBuffer(8);
  const view = new DataView(buffer, 1, 2);
  expect(view.byteOffset).toBe(1);
  expect(view.byteLength).toBe(2);
});
// The binding is deliberately NOT named `Constructor`: a local with that exact
// name makes the frontend resolve a `.constructor` field read to the key
// `"Constructor"` instead, a pre-existing source-name interning quirk unrelated
// to host representation.
test("the reflected constructor rebuilds a DataView, not a bare copy", () => {
  const view: any = new DataView(new ArrayBuffer(8));
  const Ctor: any = Object.getPrototypeOf(view).constructor;
  const rebuilt: any = new Ctor(view.buffer.slice(0));
  expect(rebuilt).not.toBe(view);
  expect(rebuilt instanceof DataView).toBe(true);
  expect(rebuilt.byteLength).toBe(8);
  expect(rebuilt).toEqual(view);
});
"#;
    run_fixture(source, "smelt_dataview_window");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn host_constructor_values_are_interned_and_reachable_through_constructor() {
    // JavaScript exposes one object per global builtin name, so `Blob === Blob`
    // and `blob.constructor === Blob` both hold. A record literal mints a fresh
    // identity on construction, so building a namespace record per reference made
    // both comparisons false — and a host record answered `undefined` for
    // `.constructor` besides. A plain object answers the `Object` global, as in
    // JavaScript, one interned value, so two plain objects compare as equal instances.
    let source = r#"
import { test, expect } from "vitest";
test("a bare host constructor reference is one object", () => {
  expect((Blob as any) === (Blob as any)).toBe(true);
  expect((ArrayBuffer as any) === (ArrayBuffer as any)).toBe(true);
});
test("a host record's constructor is its own global", () => {
  const blob: any = new Blob(["hello"], { type: "text/plain" });
  expect(blob.constructor === Blob).toBe(true);
  const buffer: any = new ArrayBuffer(4);
  expect(buffer.constructor === ArrayBuffer).toBe(true);
});
test("a plain object's constructor is Object", () => {
  const plain: any = { a: 1 };
  const other: any = { b: 2 };
  expect(plain.constructor === Object).toBe(true);
  expect(plain.constructor === other.constructor).toBe(true);
});
test("a host record does not leak its marker keys", () => {
  const blob: any = new Blob(["hello"]);
  expect(Object.keys(blob).length).toBe(0);
});
"#;
    run_fixture(source, "smelt_host_constructor_identity");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn buffer_from_a_string_holds_the_encoded_bytes() {
    // `Buffer.from(string[, encoding])` is the one byte-buffer constructor form
    // whose source is text: a Buffer built from a string holds that string's
    // encoded bytes (a typed array built from a string has no elements at all).
    let source = r#"
import { test, expect } from "vitest";
test("a buffer from text holds its UTF-8 bytes", () => {
  const buffer: any = Buffer.from("test");
  expect(buffer.length).toBe(4);
  expect(buffer[0]).toBe(116);
  expect(buffer[3]).toBe(116);
});
test("a multi-byte character encodes as several bytes", () => {
  const buffer: any = Buffer.from("é");
  expect(buffer.length).toBe(2);
});
test("an explicit byte-preserving encoding is honored", () => {
  const buffer: any = Buffer.from("ff01", "hex");
  expect(buffer.length).toBe(2);
  expect(buffer[0]).toBe(255);
  expect(buffer[1]).toBe(1);
});
test("a buffer from a byte list keeps that list", () => {
  const buffer: any = Buffer.from([1, 2, 3]);
  expect(buffer.length).toBe(3);
  expect(buffer[1]).toBe(2);
});
"#;
    run_fixture(source, "smelt_buffer_from_text");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn instanceof_reads_the_host_override_slot() {
    // `instanceof` reads its right-hand BINDING, and an overridable host
    // constructor's binding is its override slot. A static marker probe answers
    // for the native builtin only, so a value constructed through an installed
    // override (`globalThis.File = class File extends Blob {}`) was not an
    // instance of the very name that built it. Restoring the slot must put the
    // native answer back, and a subclass instance still satisfies the host base
    // it extends.
    //
    // Corrected expectation (deleted global). Old requirement: `x instanceof
    // File` answered `false` once `globalThis.File = undefined`. New
    // requirement: JavaScript throws `TypeError` ("Right-hand side of
    // 'instanceof' is not callable") for a non-callable right-hand side, which
    // a `try` can catch, and the check works again once the slot is restored
    // (Node agrees). The old expectation encoded Smelt's absent-slot shortcut.
    let source = r#"
import { test, expect } from "vitest";
test("an override class recognizes its own instances", () => {
  const original: any = globalThis.File;
  globalThis.File = class File extends Blob {
    name: string;
    constructor(chunks: any[], filename: string, options?: any) {
      super(chunks, options);
      this.name = filename;
    }
  };
  const file: any = new File(["content"], "example.txt", { type: "text/plain" });
  expect(file instanceof File).toBe(true);
  expect(file instanceof Blob).toBe(true);
  const blob: any = new Blob(["content"]);
  expect(blob instanceof File).toBe(false);
  globalThis.File = original;
});
test("a restored slot answers with the native identity again", () => {
  const native: any = new File(["content"], "example.txt");
  expect(native instanceof File).toBe(true);
});
test("instanceof a deleted global throws a TypeError", () => {
  const original: any = globalThis.File;
  globalThis.File = undefined;
  const blob: any = new Blob(["content"]);
  let caught: any = null;
  try {
    expect(blob instanceof File).toBe(false);
  } catch (error) {
    caught = error;
  }
  expect(caught instanceof TypeError).toBe(true);
  globalThis.File = original;
  expect(blob instanceof File).toBe(false);
});
"#;
    run_fixture(source, "smelt_host_override_instanceof");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn instanceof_a_runtime_value_checks_its_right_hand_side() {
    // `x instanceof f` with `f` known only at run time follows
    // `InstanceofOperator`: a primitive right-hand side throws `TypeError`
    // ("is not an object"), an object with a `[Symbol.hasInstance]` method
    // answers through it, and any other non-callable object throws `TypeError`
    // ("is not callable"); a constructor still walks the prototype chain.
    // Smelt answered `false` for every non-callable value, so a program's
    // `catch` never ran (Node agrees with this fixture).
    let source = r#"
import { test, expect } from "vitest";
class Animal {}
function check(value: any, target: any): boolean {
  return value instanceof target;
}
function thrownName(value: any, target: any): string {
  try {
    check(value, target);
    return "none";
  } catch (error: any) {
    return error instanceof TypeError ? "TypeError" : "other";
  }
}
test("a constructor value still walks the prototype chain", () => {
  expect(check(new Animal(), Animal)).toBe(true);
  expect(check({}, Animal)).toBe(false);
});
test("a primitive right-hand side throws a TypeError", () => {
  expect(thrownName({}, 42)).toBe("TypeError");
  expect(thrownName({}, "Animal")).toBe("TypeError");
  expect(thrownName({}, undefined)).toBe("TypeError");
  expect(thrownName({}, null)).toBe("TypeError");
});
test("a non-callable object throws a TypeError", () => {
  expect(thrownName({}, {})).toBe("TypeError");
  expect(thrownName(new Animal(), [Animal])).toBe("TypeError");
});
test("an object with Symbol.hasInstance answers through it", () => {
  const even: any = { [Symbol.hasInstance]: (value: any) => value % 2 === 0 };
  expect(check(4, even)).toBe(true);
  expect(check(3, even)).toBe(false);
});
"#;
    run_fixture(source, "smelt_instance_of_value_type_error");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn builtin_members_are_first_class_callable_values() {
    // A builtin's members are ordinary properties: `Array.prototype.slice` is a
    // function VALUE long before it is a call, and code stores it, probes it
    // with `typeof`, reads its `length` and invokes it through `.call`. The
    // namespace record modeled none of that, so every such read answered
    // `undefined` and the value silently became a null callback. A member the
    // registry does not model stays `undefined`, which is the honest answer.
    //
    // Corrected expectation: `Array.prototype.flatMap` used to read as
    // `undefined` because the registry lacked it, while JavaScript answers a
    // function of length 1. It is now modeled: a function value that maps each
    // element and flattens one level of array results, propagating the
    // mapper's throw and rejecting a non-callable mapper with `TypeError`
    // (Node agrees). A name arrays really lack still reads `undefined`.
    let source = r#"
import { test, expect } from "vitest";
test("a prototype method is a function value with its arity", () => {
  const slice: any = (Array.prototype as any).slice;
  expect(typeof slice).toBe("function");
  expect(slice.length).toBe(2);
  expect((Array.prototype as any).slice).toBe(slice);
});
test("a prototype method applies to its receiver", () => {
  const slice: any = (Array.prototype as any).slice;
  expect(slice.call([1, 2, 3], 1)).toEqual([2, 3]);
  const join: any = (Array.prototype as any).join;
  expect(join.call([1, 2, 3], "-")).toBe("1-2-3");
  const includes: any = (Array.prototype as any).includes;
  expect(includes.call([1, 2, 3], 2)).toBe(true);
  expect(includes.apply([1, 2, 3], [9])).toBe(false);
});
test("a static function is a value too", () => {
  const isArray: any = (Array as any).isArray;
  expect(typeof isArray).toBe("function");
  expect(isArray([1])).toBe(true);
  expect(isArray(1)).toBe(false);
});
test("flatMap is a function value that flattens one level", () => {
  const flatMap: any = (Array.prototype as any).flatMap;
  expect(typeof flatMap).toBe("function");
  expect(flatMap.length).toBe(1);
  expect((Array.prototype as any).flatMap).toBe(flatMap);
  expect(flatMap.call([1, 2], (n: any) => [n, n * 10])).toEqual([1, 10, 2, 20]);
  expect(flatMap.call([1, 2], (n: any) => [[n]])).toEqual([[1], [2]]);
  expect(flatMap.call(["a", "b"], (s: any, i: any) => s + i)).toEqual(["a0", "b1"]);
  expect(flatMap.call([], (n: any) => [n])).toEqual([]);
});
test("flatMap rejects a non-callable mapper and passes a mapper's throw on", () => {
  const flatMap: any = (Array.prototype as any).flatMap;
  expect(() => flatMap.call([1], 5)).toThrow(TypeError);
  expect(() => flatMap.call([1], () => { throw new RangeError("no"); })).toThrow(RangeError);
});
test("a member arrays do not have stays undefined", () => {
  expect((Array.prototype as any).noSuchMember).toBe(undefined);
});
"#;
    run_fixture(source, "smelt_builtin_member_values");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn arguments_object_carries_values_with_a_non_enumerable_length() {
    // The `arguments` exotic object stores the actual call arguments under index
    // keys and hides `length` from own-key enumeration. Both halves are
    // load-bearing: comparing an `arguments` object against the plain object with
    // the same indexed properties compares their key *sets*, so an enumerable
    // `length` (or missing index keys) breaks the comparison in opposite
    // directions.
    let source = r#"
import { test, expect } from "vitest";
function toArgs(array: unknown[]): any {
  return (function (..._: unknown[]) {
    return arguments;
  })(...array);
}
test("arguments enumerates its index keys and not length", () => {
  const args: any = toArgs([1, 2, 3]);
  expect(Object.keys(args).length).toBe(3);
  expect(args.length).toBe(3);
  expect(args[0]).toBe(1);
  expect(args[2]).toBe(3);
});
test("an empty arguments object has no own keys", () => {
  const args: any = (function () {
    return arguments;
  })();
  expect(Object.keys(args).length).toBe(0);
  expect(args.length).toBe(0);
});
test("arguments tags as Arguments", () => {
  const args: any = toArgs([1]);
  expect(Object.prototype.toString.call(args)).toBe("[object Arguments]");
});
test("positional parameters also become arguments elements", () => {
  function twoParams(a: number, b: number): any {
    const unused = a + b;
    return arguments;
  }
  const args: any = twoParams(4, 5);
  expect(Object.keys(args).length).toBe(2);
  expect(args[0]).toBe(4);
  expect(args[1]).toBe(5);
});
"#;
    run_fixture(source, "smelt_arguments_object");
}
