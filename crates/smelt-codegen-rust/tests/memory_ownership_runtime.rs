//! Runtime tier for the ownership rules of `docs/design/memory.md`: what the
//! generated program owns is freed when JavaScript would let it go.
//!
//! Each probe below pins one leak that a generated program used to have, by
//! measuring it deterministically (a table's entry count, or a `Weak` that must
//! be dead after the last strong handle is dropped) rather than by watching
//! RSS:
//!
//! * `Object.create` recorded every created object's prototype in an id-keyed
//!   table that no entry ever left (one entry per call, for the rest of the
//!   program). Entries are now owned by the stores that carry the object's id
//!   and swept with them; a typed copy of the object adopts the entry, so the
//!   prototype stays observable through it after the original is gone.
//! * `request.signal` lived in a table keyed by the request's id, which no
//!   request ever left. It now lives in the request.
//! * A request built with `{ signal }` registered its signal as a dependent of
//!   the source signal, held strongly: a long-lived source (one controller for a
//!   whole server) kept every request's signal. Dependents are now held weakly,
//!   except while they have `abort` listeners (the spec's rule, checked by the
//!   last vitest case through Node as the oracle).
//!
//! * A listener a constructor registers on an emitter in the instance's own
//!   field (`this.em.on('data', () => this.n++)`) made a cycle instance →
//!   emitter → listener → instance (rule W3): the listener now captures the
//!   instance weakly, and another handle on the emitter pins the instance.
//!
//! The vitest fixture is also run on Node by the harness, so the behaviour the
//! fixes must keep is checked against JavaScript, not against the old output.
//!
//! The tier is `#[ignore]`d because it compiles and executes a real crate:
//!
//! ```sh
//! cargo test -p smelt-codegen-rust --test memory_ownership_runtime -- --ignored
//! ```

#![expect(
    clippy::expect_used,
    reason = "runtime tests fail fast on invalid fixture setup"
)]

#[path = "harness/mod.rs"]
mod harness;

use harness::{emit_program, run_generated_tests_plus};
use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

/// Appends the hand-written Rust probe module to the emitted crate's `main.rs`.
fn append_probe(crate_dir: &Path, probe: &str) {
    let main = crate_dir.join("src").join("main.rs");
    let mut source = std::fs::read_to_string(&main).expect("read generated main.rs");
    source.push('\n');
    source.push_str(probe);
    std::fs::write(&main, source).expect("write generated main.rs");
}

/// A fresh scratch directory for one emitted crate.
fn scratch_root() -> PathBuf {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "smelt-memory-ownership-{}-{seq}",
        std::process::id()
    ))
}

/// Emit `source` as a crate, append `probe`, and run the crate's tests.
fn run_fixture(source: &str, crate_name: &str, probe: &str) {
    let root = scratch_root();
    let crate_dir = root.join("crate");
    std::fs::create_dir_all(&crate_dir).expect("create crate dir");
    let outcome = std::panic::catch_unwind(|| {
        emit_program(source, crate_name, &crate_dir);
        append_probe(&crate_dir, probe);
        run_generated_tests_plus(source, probe.matches("#[test]").count(), &crate_dir);
    });
    if std::env::var_os("SMELT_KEEP_RUNTIME_SCRATCH").is_none() {
        drop(std::fs::remove_dir_all(&root));
    }
    if let Err(payload) = outcome {
        std::panic::resume_unwind(payload);
    }
}

/// The JavaScript behaviour the fixes must keep (checked on Node too).
const FIXTURE: &str = r#"
import { test, expect } from "vitest";
import { EventEmitter } from "node:events";

export function createMany(n: number): number {
  const proto = { kind: "p" };
  let seen = 0;
  for (let i = 0; i < n; i++) {
    const o = Object.create(proto);
    o.i = i;
    if (Object.getPrototypeOf(o) === proto) seen++;
  }
  return seen;
}

function nullProtoRecord(): Record<string, number> {
  const o = Object.create(null);
  o.a = 1;
  return o;
}

export function readSignal(url: string): boolean {
  return new Request(url).signal.aborted;
}

let totalHits = 0;

export class Conn {
  em = new EventEmitter();
  hits = 0;
  constructor() {
    this.em.on("data", () => {
      this.hits += 1;
      totalHits += 1;
    });
  }
}

function detachedEmitter(): EventEmitter {
  const c = new Conn();
  return c.em;
}

function listenThroughRequest(c: AbortController, onAbort: () => void): void {
  const r = new Request("http://example.test/", { signal: c.signal });
  r.signal.addEventListener("abort", onAbort);
}

test("Object.create keeps each object's prototype", () => {
  expect(createMany(3000)).toBe(3000);
});

test("a typed copy keeps an Object.create(null) prototype after the original is gone", () => {
  const r = nullProtoRecord();
  createMany(3000);
  expect(Object.getPrototypeOf(r)).toBe(null);
  expect(r.a).toBe(1);
});

test("a request's signal is one object per request", () => {
  const r = new Request("http://example.test/");
  expect(r.signal === r.signal).toBe(true);
  expect(readSignal("http://example.test/a")).toBe(false);
});

test("a listener may write the instance whose field emitter emits", () => {
  const c = new Conn();
  c.em.emit("data");
  c.em.emit("data");
  expect(c.hits).toBe(2);
});

test("an emitter that outlives its instance still runs the instance's listener", () => {
  const before = totalHits;
  const e = detachedEmitter();
  e.emit("data");
  e.emit("data");
  expect(totalHits - before).toBe(2);
});

test("a dropped request's listened signal still follows its source", () => {
  const c = new AbortController();
  let fired = 0;
  listenThroughRequest(c, () => {
    fired += 1;
  });
  createMany(10);
  c.abort();
  expect(fired).toBe(1);
});
"#;

/// Rust appended to the emitted crate: each leak, measured deterministically.
const PROBE: &str = r#"
#[cfg(test)]
mod smelt_memory_ownership_probe {
    use super::*;

    #[test]
    fn object_create_prototypes_are_swept_with_their_objects() {
        // Every created object is dropped at the end of its iteration, so
        // the amortized sweep (at 4x the live size, at least 256 entries)
        // keeps the table near its floor. Before, it held all 20,000.
        let _ = create_many(20_000.0);
        let entries = smelt_object_prototype_entries();
        assert!(entries <= 1024, "Object.create left {entries} prototype entries for 20,000 dead objects");
    }

    #[test]
    fn a_listener_on_the_instance_s_own_emitter_does_not_keep_it_alive() {
        // W3: the listener captures the instance weakly; with nothing else
        // holding the emitter the instance is freed with its last handle.
        for _ in 0..1000 {
            let conn = Conn::new();
            let weak = ::std::rc::Rc::downgrade(&conn.0);
            drop(conn);
            assert!(weak.upgrade().is_none(), "a Conn leaked through its own emitter's listener");
        }
    }

    #[test]
    fn an_escaped_emitter_keeps_its_instance_alive() {
        // The escape: another handle on the emitter pins the instance at its
        // last drop, so the listener can still run.
        let conn = Conn::new();
        let weak = ::std::rc::Rc::downgrade(&conn.0);
        let emitter = conn.0.borrow().em.clone();
        drop(conn);
        assert!(weak.upgrade().is_some(), "an instance whose emitter escaped was freed");
        drop(emitter);
    }

    #[test]
    fn a_request_signal_is_freed_with_its_request() {
        for _ in 0..1000 {
            let request = SmeltRequest::from_parts("http://example.test/", "GET".to_owned(), SmeltHeaders::new(), SmeltBody::empty());
            let signal = smelt_request_signal_record(&request);
            let weak = signal.downgrade();
            drop(signal);
            drop(request);
            assert!(weak.upgrade().is_none(), "a request's signal outlived the request");
        }
    }

    #[test]
    fn a_long_lived_source_holds_its_dependents_weakly() {
        let source = smelt_abort_signal_record(None);
        for _ in 0..1000 {
            let dependent = smelt_abort_signal_record(None);
            smelt_abort_signal_follow(&source, &dependent);
            let weak = dependent.downgrade();
            drop(dependent);
            assert!(weak.upgrade().is_none(), "a source signal kept a dependent alive");
        }
        let followers = match source.get("__smelt_abort_follows") { Some(SmeltUnknown::Array(values)) => values.into_vec().len(), _ => 0 };
        assert!(followers <= 1, "a source signal kept {followers} dead followers");
    }
}
"#;

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn generated_programs_free_what_javascript_would_collect() {
    run_fixture(FIXTURE, "memory_ownership_runtime", PROBE);
}
