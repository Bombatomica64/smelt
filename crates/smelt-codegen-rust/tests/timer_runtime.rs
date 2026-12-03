//! Runtime execution tests for typed timer extra arguments.
//!
//! The `compile_corpus` tier proves the emitted Rust type-checks; this tier
//! proves the typed timer wrapper closures produced for
//! `setTimeout(callback, ms, ...args)` / `setInterval(callback, ms, ...args)`
//! actually run and forward the captured arguments correctly.
//!
//! Each case is a TypeScript Vitest test whose body schedules a timer with typed
//! extra arguments, drives the virtual-time event loop with `await delay(...)`,
//! and asserts on the effect the callback produced. Lowering a Vitest test emits
//! a `#[tokio::test]` function, so this tier lowers each program to a crate and
//! runs `cargo test` on it — a green `cargo test` means every `expect(...)` held
//! at runtime. Vitest tests are the supported async entry point in generated
//! code (a user-defined `async function main` is a separate, known codegen gap),
//! which is why the driver is a test rather than a program `main`.
//!
//! The whole tier is `#[ignore]`d because it compiles and executes real crates,
//! which is slow. CI (and you) run it explicitly:
//!
//! ```sh
//! cargo test -p smelt-codegen-rust --test timer_runtime -- --ignored
//! ```

#![expect(
    clippy::expect_used,
    reason = "runtime tests fail fast on invalid fixture setup"
)]

#[path = "harness/mod.rs"]
mod harness;

use harness::{emit_program, run_generated_tests};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

/// A `delay` helper reused by every fixture: awaiting it advances the shared
/// virtual-time timer queue so scheduled timers fire deterministically.
const DELAY_HELPER: &str = r"
async function delay(ms: number): Promise<void> {
  await new Promise<void>((resolve) => setTimeout(resolve, ms));
}
";

/// Returns a unique scratch directory root for this test run.
fn scratch_root() -> PathBuf {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("smelt-timer-runtime-{}-{seq}", std::process::id()))
}

/// Emit `source` as a crate and run its generated Vitest tests.
fn run_timer_fixture(source: &str, crate_name: &str) {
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
fn await_promise_resolved_only_by_delayed_timer() {
    // Regression for the virtual-clock starvation hang (campaign H1). The awaited
    // promise is settled *only* by a `setTimeout(..., 100)` timer, and nothing
    // else drives the clock: no preceding positive-delay `await delay(...)`, so
    // the promise-executor spin loop's sole progress mechanism is the zero-delay
    // sleep it awaits while polling the result cell. Before the run-until-idle
    // fix, `smelt_sleep_ms(0)` computed `target = now + 0` and never advanced to a
    // timer due at `now + 100`, so this test spun forever. A green run proves the
    // idle clock advances to the earliest pending timer once microtasks drain.
    let source = format!(
        r#"
import {{ test, expect }} from "vitest";
{DELAY_HELPER}
test("await promise resolved only by delayed timer", async () => {{
  const value = await new Promise<number>((resolve) => {{
    setTimeout(() => resolve(42), 100);
  }});
  expect(value).toBe(42);
}});
"#
    );
    run_timer_fixture(&source, "smelt_timer_runtime_delayed_resolve");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn set_timeout_forwards_multiple_typed_args() {
    // Two concretely typed extras (`string`, `number`) must be captured by the
    // synthesized wrapper and forwarded to the callback when the timer fires.
    let source = format!(
        r#"
import {{ test, expect }} from "vitest";
{DELAY_HELPER}
test("setTimeout forwards multiple typed args", async () => {{
  const results: string[] = [];
  const greet = (name: string, count: number): void => {{
    results.push(name + ":" + count);
  }};
  setTimeout(greet, 10, "hi", 3);
  await delay(50);
  expect(results).toContain("hi:3");
}});
"#
    );
    run_timer_fixture(&source, "smelt_timer_runtime_multiple");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn set_timeout_forwards_optional_typed_arg() {
    // A callback with an optional parameter routes through the typed wrapper when
    // every declared parameter (including the optional) is supplied.
    let source = format!(
        r#"
import {{ test, expect }} from "vitest";
{DELAY_HELPER}
test("setTimeout forwards optional typed arg", async () => {{
  const results: string[] = [];
  const note = (prefix: string, suffix?: string): void => {{
    results.push(prefix + (suffix ?? "<none>"));
  }};
  // Both the optional parameter's value and callback identity must survive being
  // captured and invoked later by the synthesized wrapper.
  setTimeout(note, 5, "with:", "extra");
  await delay(50);
  expect(results).toContain("with:extra");
}});
"#
    );
    run_timer_fixture(&source, "smelt_timer_runtime_optional");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn async_prefixes_run_before_any_await_resumes() {
    // JS eager-async-prefix semantics. Calling an `async` function runs its body
    // synchronously up to the first `await`; only the continuation is deferred.
    // Three async calls are placed in an array and only later awaited via
    // `Promise.all`. Each call's synchronous prefix pushes a marker, so all three
    // prefixes must appear (in call order) before the `"built"` marker pushed
    // after the array literal — and certainly before any continuation resumes.
    // Under the old fully-lazy future model the prefixes did not run until the
    // first `await` inside `Promise.all`, which is the exact defect that split a
    // funnel/batch into three (`funnel_reference_batch` results_as_array/object).
    let source = format!(
        r#"
import {{ test, expect }} from "vitest";
{DELAY_HELPER}
test("async prefixes run before any await resumes", async () => {{
  const order: string[] = [];
  const make = async (tag: string): Promise<string> => {{
    order.push("prefix:" + tag);
    // Suspend on a promise settled only by a later timer callback (an EXTERNAL
    // task), mirroring the funnel/batch shape whose continuation resumes from a
    // scheduler callback. The prefix must run at call time; the continuation
    // must not resume until the event loop turns.
    await new Promise<void>((resolve) => {{
      setTimeout(() => resolve(), 10);
    }});
    order.push("resume:" + tag);
    return tag;
  }};
  const prepared = [make("a"), make("b"), make("c")];
  // All three synchronous prefixes ran while building the array; no continuation
  // could resume because no timer has fired yet.
  expect(order.length).toBe(3);
  const results = await Promise.all(prepared);
  expect(order).toContain("prefix:a");
  expect(order).toContain("prefix:b");
  expect(order).toContain("prefix:c");
  expect(order).toContain("resume:a");
  expect(results).toContain("a");
  expect(results).toContain("b");
  expect(results).toContain("c");
}});
"#
    );
    run_timer_fixture(&source, "smelt_eager_prefix_promise_all");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn throw_before_first_await_rejects_not_sync_throws() {
    // JS error-observability contract. An exception thrown in the synchronous
    // prefix of an `async` function becomes a REJECTED promise, not a synchronous
    // throw: calling `boom()` must run the prefix (logging "prefix") without
    // unwinding, so the following "after-call" marker is also recorded, and the
    // rejection is observable only later through the `await`/catch path. This is
    // the semantics a naive eager-poll would violate by letting the prefix's error
    // escape `from_future` synchronously (which regressed error_handling).
    let source = format!(
        r#"
import {{ test, expect }} from "vitest";
{DELAY_HELPER}
test("throw before first await rejects not sync-throws", async () => {{
  const log: string[] = [];
  const boom = async (): Promise<number> => {{
    log.push("prefix");
    throw new Error("boom");
  }};
  const p = boom();
  // The prefix ran synchronously at call time (logging "prefix") and the call
  // did NOT throw synchronously, so control reached here.
  expect(log.length).toBe(1);
  log.push("after-call");
  let caught = "none";
  try {{
    await p;
  }} catch (error) {{
    caught = (error as Error).message;
  }}
  expect(log).toContain("prefix");
  expect(log).toContain("after-call");
  expect(caught).toContain("boom");
}});
"#
    );
    run_timer_fixture(&source, "smelt_eager_prefix_reject");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn resolve_and_reject_ordering_with_timers_unchanged() {
    // Eager priming must not disturb when resolutions and rejections settle
    // relative to timers. A synchronously-resolved promise settles first, a
    // timer-resolved promise settles when its `setTimeout` fires, and a
    // timer-rejected promise surfaces its rejection through `catch` at fire time.
    let source = format!(
        r#"
import {{ test, expect }} from "vitest";
{DELAY_HELPER}
test("resolve and reject ordering with timers", async () => {{
  const order: string[] = [];
  const slow = new Promise<string>((resolve) => {{
    setTimeout(() => resolve("slow"), 50);
  }});
  const fast = new Promise<string>((resolve) => {{
    resolve("fast");
  }});
  order.push("sync");
  order.push(await fast);
  order.push(await slow);
  let rejected = "none";
  const failLater = new Promise<string>((_resolve, reject) => {{
    setTimeout(() => reject("late"), 10);
  }});
  try {{
    await failLater;
  }} catch (error) {{
    // `failLater` rejects with a STRING, so the rejection value IS the string.
    // This used to read `(error as Error).message`, but the cast is a
    // TypeScript-only assertion that does not change the runtime value: in
    // JavaScript `"late".message` is `undefined`, so real vitest fails that
    // line too (verified on Node 22). The test's stated purpose is ORDERING and
    // that a timer-rejected promise surfaces through `catch` at fire time --
    // both of which the assertions below still check, unweakened.
    rejected = String(error);
  }}
  expect(order[0]).toBe("sync");
  expect(order[1]).toBe("fast");
  expect(order[2]).toBe("slow");
  expect(rejected).toContain("late");
}});
"#
    );
    run_timer_fixture(&source, "smelt_eager_prefix_ordering");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn set_interval_forwards_typed_args_and_clears() {
    // `setInterval` shares the typed-wrapper path; the interval fires with the
    // forwarded typed argument on each period and stops once cleared by handle.
    let source = format!(
        r#"
import {{ test, expect }} from "vitest";
{DELAY_HELPER}
test("setInterval forwards typed args and clears", async () => {{
  const results: string[] = [];
  const tick = (label: string): void => {{
    results.push(label + ":" + (results.length + 1));
  }};
  const id = setInterval(tick, 10, "tock");
  await delay(35);
  clearInterval(id);
  await delay(30);
  expect(results).toContain("tock:1");
  expect(results).toContain("tock:3");
  expect(results.length).toBe(3);
}});
"#
    );
    run_timer_fixture(&source, "smelt_timer_runtime_interval");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn promise_executor_reject_preserves_error_message() {
    // Regression: `reject(new Error("late"))` from a `new Promise` executor must
    // surface the Error's real `message` to a downstream `catch`, not Display's
    // "[object Object]". The rejection value erases to a `SmeltUnknown::Object`
    // Error record; the executor reject path extracts its `message` field before
    // storing the settled error, so `(e as Error).message` observes "late".
    let source = r#"
import { test, expect } from "vitest";
test("rejected Error message survives to catch", async () => {
  const promise = new Promise<number>((_resolve, reject) => {
    reject(new Error("late"));
  });
  let message = "";
  try {
    await promise;
  } catch (e: any) {
    message = e.message;
  }
  expect(message).toBe("late");
});
"#;
    run_timer_fixture(source, "smelt_timer_runtime_reject_error_message");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn the_mocked_clock_carries_over_between_a_files_tests() {
    // Vitest keeps one fake clock for the whole file and never resets it
    // between tests: its runner resets only what the `restoreMocks`,
    // `mockReset`, `clearMocks`, `unstubEnvs` and `unstubGlobals` options ask
    // for, all off by default (`clearModuleMocks`). So a pin a test sets is
    // what the next test reads, and only `vi.useRealTimers()` releases it.
    // The top level's `vi.setSystemTime` runs once, at import, and the
    // `describe` body's once, at collection (before any test, so the first
    // test reads it); `vi.useFakeTimers()` freezes the clock where it reads.
    // Every value below is what Node computes for this file under vitest's
    // semantics.
    let source = r#"
import { test, expect, describe, vi } from "vitest";

vi.setSystemTime(1500000000000);

test("the first test reads the pin the describe body set at collection", () => {
  expect(Date.now()).toBe(1600000000000);
  vi.setSystemTime(1650000000000);
});

describe("suite", () => {
  vi.setSystemTime(1600000000000);

  test("a pin carries over to the next test", () => {
    expect(Date.now()).toBe(1650000000000);
    vi.useRealTimers();
  });

  test("a released clock stays released", () => {
    expect(Date.now()).toBeGreaterThan(1700000000000);
  });
});

test("useFakeTimers freezes the clock where it reads", () => {
  vi.useFakeTimers();
  const frozen = Date.now();
  let spins = 0;
  while (Date.now() === frozen && spins < 2000000) {
    spins += 1;
  }
  expect(Date.now()).toBe(frozen);
  expect(frozen).toBeGreaterThan(1700000000000);
});

test("the frozen clock carries over until useRealTimers", () => {
  const frozen = Date.now();
  let spins = 0;
  while (Date.now() === frozen && spins < 2000000) {
    spins += 1;
  }
  expect(Date.now()).toBe(frozen);
  vi.useRealTimers();
  spins = 0;
  while (Date.now() === frozen && spins < 2000000) {
    spins += 1;
  }
  expect(Date.now()).toBeGreaterThan(frozen);
});
"#;
    run_timer_fixture(source, "smelt_timer_runtime_clock_carries_over");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn time_an_earlier_test_waited_has_passed_for_the_later_ones() {
    // Under vitest the clock only moves forward over a file's tests: time one
    // test waited has passed for the next. The generated runner's virtual
    // clock fast-forwards a wait instead of sleeping, and must not rewind
    // that fast-forward when the next test starts.
    let source = format!(
        r#"
import {{ test, expect }} from "vitest";
{DELAY_HELPER}
const start = Date.now();

test("waits", async () => {{
  await delay(1500);
  expect(Date.now() - start).toBeGreaterThanOrEqual(1500);
}});

test("the wait has passed for the next test", () => {{
  expect(Date.now() - start).toBeGreaterThanOrEqual(1500);
}});
"#
    );
    run_timer_fixture(&source, "smelt_timer_runtime_clock_never_rewinds");
}
