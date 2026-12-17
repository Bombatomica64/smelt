# Probe report: hono

- Transpile: **yes** — Rust crate emitted
- Generated `cargo test`: not run (pass `--run-tests`)
- Files scanned: 258 · with blockers: 0
- CI: `.github/workflows/ci.yml`'s `hono` job now hard-gates `smelt build` + `cargo check` on `dist-smelt` (mirroring radash); the test build's error count and results are pinned (`hono-ci-baseline.json`), and the SmeltUnknown and typedness reports block on a rise.


## Phase 4 — Hono v5.0.0-rc.1 (`claude/hono-v5-phase4`)

The probe is pinned to **v5.0.0-rc.1 (`0f5ad7b6`)**. `src/adapter/**` (19 test files, 18 tests that
used to run) moved out of core and leaves the denominator. With `main`'s binary, v5 does not build
(`hono-base.ts`: "Response init is an erased value"). With this branch: **364 passed / 90 failed
of 454** (old pin: 318 / 9 of 327). One previously passing test fails (`timeout::no timeout should
pass`). Five test files are back in scope: `cors`, `pretty-json`, `trailing-slash`, `preset/tiny`
and `utils/cookie`. `cookie.test` had been a 616 MB module; it is now 114 KB, because branch and
`try` continuations rejoin instead of being emitted once per path.

Families, numbers, SmeltUnknown deltas and the remaining queue: `hono-v5-phase4.md`.

## Phase 3 round 3 — the test binary runs to completion (`claude/blocker-logs-hono-current-s5qmdu`)

`cargo test` on `dist-smelt` no longer hangs: **192 passed / 88 failed** of 280 (round 2: 71 passed,
88 not run behind the trie-router hang). Fixed by general rules: block-scoped lexical bindings, a
back-edge requirement for `while` headers plus join-based emission of loop-body branches (which also
cut es-toolkit avoidable erasure 30547 → 27179), `describe.each` rows bound in source order,
presence-preserving `||`/`as` over optional object values, optional-chain narrowing, optional tuple
reads, and a transitive shared-capture check. Examples `122`–`127`.

Details and the next queue (H15–H20): `hono-phase3-round3.md`.

## Phase 3 round 2 — the test binary compiles (`claude/blocker-logs-hono-current-s5qmdu`)

`cargo check --tests` on `dist-smelt`: **402 → 0 errors**. Seven general families (receiver-pinned
class type parameters, class→interface member-wise conversion incl. bound-method slots,
overloaded callable-interface field calls, generic-slot union returns, callbacks into a union's
function arm, unrelated-operand equality matchers, `Response`/`Request.json()`), plus the runtime
blocker behind every app test (a function stored into a callable-interface slot was replaced by
its default). Fixtures: `examples/typescript/end-to-end/121_callback_into_union_function_arm` and the five runtime fixtures under `crates/smelt-transpiler/tests/fixtures/runtime/` (`build_runs_runtime_fixtures`).

| gate | result |
| --- | --- |
| `cargo check --tests` | **0 errors** |
| `cargo test` | compiles; `router/trie-router/node.test.ts` (88 tests) hangs — H8 |
| phase-3 baseline (`--skip __smelt_module_node_test`) | **71 passed / 121 failed / 88 not run** |

Details and the next queue (H8–H14): `hono-phase3-round2.md`.

## Phase 3 overlay pass — the gated build passes again (`worktree-agent-a027ada4a0cd01ce8`)

With the test glob fixed the committed overlay selected 84 test files and `smelt build` aborted
on the first blocker of the test closure (`unresolved class ReadableStream` in
`middleware/body-limit`). The overlay now excludes **64 test files** (79 exclude entries total),
each under a grouped `phase 3 pending` comment naming its family; only test files, so no library
module is pruned. 49 hit a source-lowering blocker (incl. `utils/cookie.test.ts`, the 616 MB
`toThrow` duplication), 14 lower but pulled library modules with generated-Rust errors into the
phase-2 gate (a first cut at 99 modules gave `cargo check` **125 errors**: E0308 59, E0107 53,
E0425 9, E0605 3, E0609 1 — the `Context`/`Context_1` cross-kind collision with type arguments,
`accept`, `basic-auth`, `concurrent`, `cookie`, `serve-static`; that check never finished, stopped
after ~2 h), and 1 (`trailing-slash`) pulls a 3 MB module that OOMs plain `cargo check`.

| gate | result |
| --- | --- |
| `smelt build` | passes — 63 modules, **211 `#[test]`** in 10 test modules |
| `cargo check` (no tests) | **0 errors**, 438 warnings, 40 s |
| `cargo build` | links (`hono_probe`) |
| `cargo check --tests` (limit 30 min) | finished in 3 min 38 s: **402 errors** — E0308 285, E0609 69, E0615 26, E0560 22 |
| `cargo test --no-fail-fast` | did not compile |
| phase-3 baseline | **0 passed / 0 failed / 211 total (test binary does not compile)** |
| SmeltUnknown (advisory, `smelt-unknown-baseline-hono.json`) | 101488 total, avoidable **8278** |

Details: `hono-tests.md`; round-2 family queue: `hono-phase3-round2-brief.md`.

## Phase 3 round 1 (the test closure) — `worktree-agent-aabf2b588e2283140`

The test glob was dead (`src/**/*.test.ts` under `roots = ["src"]` matches paths relative to the
root, so it could never match); `smelt build`/`probe` now warn about a glob that matches nothing.
With tests actually selected, the closure reports **66 files with blockers (30 of them test
files), 140 diagnostics, 45 classes** — the phase-3 "→ 0" target is a multi-round campaign.

Two defects were fixed and are why that number is trustworthy now: a frontend panic
(`current_statement_block` carried into a closure body) used to abort the whole diagnostic pass at
`src/jsx/dom/render.ts`, and 87 of the 101 test files never import from `vitest` (`globals: true`),
so they were not test modules at all and their `expect(...)` lowered to an assertion that could not
fail. Generated `#[test]` count on the buildable slice: **9 → 315**.

Blocking round 2: sequential `expect(..).toThrow()` assertions duplicate the rest of the function
each, so 12 of them in `src/utils/cookie.test.ts` emit a 616 MB / 9.5 M-line module and rustc is
OOM-killed. Full inventory and the family table: `hono-phase3-round1.md` (+
`hono-phase3-round1-families.md`).
## Whole-crate `cargo check` (round 34 merged, head `76bda3df`) — PHASE 2 COMPLETE

Orchestrator measurement, clean clone at `eebdf7be…` + `.github/compat/hono/.`, fresh full-feature
binary, repo-root absolute `--manifest-path`: 33 modules, **0 errors** (418 warnings), and
`cargo build` on `dist-smelt` **links** (`hono_probe` binary produced). Round 34 landed: nested
function declaration hoisting + self-reference (K, `hono-round34-hoisting.md`), synthesized
function-value name scope and symbol-keyed base-class chains incl. polymorphic-`this` inherited
copies (L, `hono-round34-scoping.md`), transitive closure captures through nested function
declarations + HIR frame-locality validation + distinct capture aliases (M,
`hono-round34-captures.md`). Erasure: examples avoidable 0; es-toolkit ratchet 31645 → **31431**;
remeda advisory 24873 → 24167. Phase 3 (Hono's own tests) is in progress: `hono-phase3-round1-brief.md`.

## Whole-crate `cargo check` (round 33 partial merge, head `39c9be73`)

Orchestrator measurement, clean clone, fresh full-feature binary, repo-root `--manifest-path`:
33 modules, **3 errors**: E0425 `dispatch` (nested function declaration hoisting), E0425
`__smelt_fn_value_627` (synthesized name scope), E0609 `router` on `Hono` (import-aliased base
class). Round 33 agent J landed both ABI/clone items (6 errors). Agent I's hoisting commit
`a6b308a2` is on `origin/worktree-agent-aefb17f85813045db` (plus a WIP checkpoint `afaf178e`) and
is NOT merged: it raises the es-toolkit ratchet by 4 (`curry.rs`: the self-recursive closure knot
`Rc<RefCell<SmeltErasedFunction>>` is erased where the closure type is concrete). Next session:
type the knot at the closure's own `Rc<dyn Fn..>` before merging, then items 2 and 3 of
`hono-round33-brief.md`, then `hono-phase3-brief.md`.

## Whole-crate `cargo check` (round 32 merged head `b291fc07`)

Orchestrator measurement, clean clone, fresh full-feature binary, repo-root `--manifest-path`:
33 modules, **9 errors** (E0308 3, E0507 2, E0425 2, E0609 1), from 45. Uncarried generic-class
type parameters are now elided (`generic_elision.rs`). Owners: `hono-round33-brief.md`.

## Whole-crate `cargo check` (round 31 merged head `bec88f30`)

Orchestrator measurement, clean clone, fresh full-feature binary, repo-root `--manifest-path`:
33 modules, **45 errors** (E0308 35, E0631 5, E0425 2, E0609 1, E0271 1), from 90. Two clusters
remain — uncarried generic-class type parameters (~29) and emitter singletons (~16); owners in
`hono-round32-brief.md`.

## Whole-crate `cargo check` (round 30 merged head `06c69924`)

Orchestrator measurement, clean clone, fresh full-feature binary, repo-root `--manifest-path`:
33 modules, **90 errors** (E0308 51, E0277 24, E0631 5, E0382 5, E0425 2, E0609 1, E0599 1,
E0271 1), from 329 at the start of round 30 (the 329 counts 10 E0282s the round-29 table
omitted). Families and owners for round 31: `hono-round31-brief.md`.

## Whole-crate `cargo check` (round 29 merged head `c2f22267`)

Measured by the orchestrator from a clean `dist-smelt` with a freshly built full-feature binary:
33 emitted modules, **319 errors** (E0107 136, E0308 134, E0609 17, E0121 10, E0382 8, E0277 5,
E0063 5, E0425 2, E0599 1, E0271 1). Round 29's "the crate does not emit" report did not
reproduce; the per-family breakdown and owners are in `hono-round30-brief.md`.

## Whole-crate `cargo check` (round 28, after the cross-kind type-name ruling)

Committed overlay, fresh clone at the pinned ref, full-feature `smelt`: the complete closure (258
files) transpiles and the crate is emitted. `cargo check` on `dist-smelt`: **326 errors**, down from
883 — 74% of the previous total was one wrongly resolved type name (H71,
`hono-h71-cross-kind-type-name-collision.md` (in git history)).

| code | round 27 | round 28 |
| --- | ---: | ---: |
| E0609 (no field) | 437 | 17 |
| E0107 (generic argument count) | 222 | 136 |
| E0308 (mismatched types) | 135 | 138 |
| E0599 (no method) | 33 | 1 |
| E0277 (trait bound) | 29 | 7 |
| E0560 (struct field does not exist) | 12 | 0 |
| E0382 (use of moved value) | 8 | 8 |
| E0121 (type placeholder) | 4 | 10 |
| E0425 (unresolved name) | 2 | 2 |
| E0063 (missing field) | 1 | 5 |
| E0271 (associated type mismatch) | 0 | 1 |
| other | 1 | 1 |

E0107's CAUSE changed: all 136 that remain are `struct takes 3 generic arguments but 1 generic
argument was supplied` — `Context<E>` written against
`class Context<E extends Env = any, P extends string = any, I extends Input = {}>`. That is the
**type-parameter-defaults** family (a type reference that omits trailing type arguments takes the
declaration's defaults) and it is now the largest single family in the crate.

This table, not the router slice, is phase 2's metric from here on.
