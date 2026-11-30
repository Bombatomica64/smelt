# Certified in-bounds list reads

Opt-in MIR analysis: `[build] certified-bounds = true` in `Smelt.toml`, or
`smelt build --certified-bounds` / `smelt dump-mir --certified-bounds` for one
run (`--certified-bounds=paper` answers the LPs with the paper backend instead
of the reference simplex, for differential testing). Off by default; with it off
the MIR and the generated Rust are byte-identical to a build without this code.

| Concern | Where |
| --- | --- |
| Pass entry, requirements | `crates/smelt-mir/src/opt/index_bounds/mod.rs` |
| Rows, Fourier–Motzkin | `crates/smelt-mir/src/opt/index_bounds/rows.rs` |
| MIR → rows, kill rules, guards (trusted) | `crates/smelt-mir/src/opt/index_bounds/transfer.rs` |
| Fixpoint, Houdini, site queries | `crates/smelt-mir/src/opt/index_bounds/flow.rs` |
| LP + certificate re-check (trust boundary) | `crates/smelt-mir/src/opt/index_bounds/oracle.rs` |
| Certificate checker (trusted) | `crates/smelt-optimization/src/certificates/lp.rs` (`check_implication`, `check_infeasible`) |
| MIR mark | `Place::Index { bounds: IndexBounds }` in `crates/smelt-mir/src/types.rs`, printed `xs[i]!inb` |
| Codegen | `crates/smelt-codegen-rust/src/emitter/in_bounds.rs` |
| Stage timing | `mir.index_bounds` (+ `.lp_solve`, `.certificate_check`) under `SMELT_TIMINGS=1` |
| Certificates sidecar | `<output>/smelt-bounds-certificates.json` (`crates/smelt-transpiler/src/bounds_report.rs`) |
| Example (flag on and off, diffed against Node) | `examples/typescript/end-to-end/207_certified_in_bounds/` |

## What it does

A TypeScript list read `xs[i]` lowers to a total read: an index outside
`0..len` answers `undefined` (the element type's missing value), so the Rust is
`xs.borrow().get(i).cloned().unwrap_or_else(|| missing)`. A hand port writes
`xs[i]` where the loop proves the index in range. The pass proves exactly that,
marks the read `IndexBounds::ProvenInBounds`, and codegen emits
`xs.borrow()[i].clone()`.

## Requirements (docs/verification-and-audit.md)

- **Behavioral.** A read is marked only if on every run reaching it the index is
  an integer with `0 <= index <= len - 1`. Then `get(i).cloned().unwrap_or_else(m)`
  and `[i].clone()` return the same value (an in-range hole is the hole value
  both ways). Program output is identical with the flag on and off; the example
  checks it against the same `expected.stdout` and against Node.
- **Type preservation.** No type changes: element types, `FixedInt` widths and
  erasures are untouched; only the spelling of the read changes.
- **Failure mode.** Codegen keeps Rust's checked `[]` (never `get_unchecked`):
  a wrong fact is a panic, never a wrong value or undefined behavior.

## Soundness argument

1. **Variables are integers.** The LP variables are `FixedInt` locals and one
   length `L_xs` per list local. `IntegerRange` retypes a local only after
   proving every value it takes is an integer in `[-2^53, 2^53]`, and the
   generated Rust holds it in a machine integer, so `+`, `-` and comparisons on
   it are exact. `L_xs` is the `Vec` length, `0 <= L_xs <= 2^32 - 1` (axiom), and
   a `usize` local is `>= 0` by its type (axiom). No row is ever produced over an
   unproven `number` (`n = 2.5` stays unrelated to anything).
2. **Rows are true of every run.** Definitions `x = c | y | a ± b | len xs`
   become equalities after projecting the old `x` out (exact Fourier–Motzkin;
   a self-referencing `i = i + 1` goes through a scratch column). A guard
   `a < b` on integer operands becomes `a - b <= -1` on the taken edge (integer
   operands make the shift exact) and its negation on the other; `!=` adds
   nothing. Any other definition projects the variable out.
3. **Kill rules (whitelist).** A statement is neutral only if it is a copy, a
   constant, a binary/unary operator or primitive cast on primitive operands, a
   `len`, a fresh list literal, or an element read of a list. Everything else,
   every call, await, callback, field read (getter), store, `length = k`, and any
   future `Rvalue` variant, is opaque: it projects out the length of every list
   that is not *confined* and of every list the statement names. A confined list
   (`list_escape`: `LocalImmutable`/`LocalMutated`, one name for its whole
   lifetime and no handle leaving the frame) can only change length through a
   statement naming it. Aliases (`const ys = xs`) make both non-confined.
4. **Merges and loops.** A merge keeps the rows of any incoming state that every
   incoming state implies. A loop head (target of a retreating edge in reverse
   post-order; every cycle has one) fixes its candidate rows on first entry and
   keeps those every incoming state still implies (Houdini); the set only
   shrinks, so the iteration terminates (40-round cap: a body that does not
   converge gets no marks), and the last round re-certified every kept row
   against every incoming edge, so the result is inductive. Exception handler
   entries start from "nothing known"; blocks no edge reaches get no marks.
5. **Certificates.** Every implication the analysis uses, at merges, at loop
   heads and at sites, is answered by an untrusted LP (`max c^T x s.t. A x <= b`)
   and accepted only if the standalone checker verifies the dual multipliers:
   `y >= 0`, `A^T y = c`, `b^T y <= d`. Then `c^T x = y^T A x <= y^T b <= d` on
   every state. A site fact additionally refuses vacuous (unreachable) answers.
   The trusted base is therefore the row translation and kill rules
   (`transfer.rs`), the projection (`rows.rs`) and the checker; the simplex, the
   paper backend, candidate selection and Houdini are untrusted.

## Guards (tests)

- Unit tests (`index_bounds/tests.rs`): forward loop, reverse loop (`i64`
  counter), hoisted length with pushes to another confined list, offset guard
  (`i + 1 < xs.length` proves `xs[i]` and `xs[i + 1]`), the paper solver proving
  the same reads; negative controls that must stay total: `i <= xs.length`, a
  callback between guard and read, `xs.length = 0`, an alias `ys.pop()`, a
  mutating getter, an `n = 2.5` bound; a corrupted solver whose every certificate
  is rejected (`rejected > 0`, nothing marked).
- Checker unit tests (`certificates/lp.rs`): a negative multiplier that satisfies
  `A^T y = c` and `b^T y <= d` for a false implication must be rejected.
- End-to-end example 207: flag-off goldens, flag-on goldens
  (`expected.certified.{mir,rs}`), the same stdout with the flag on, Node parity;
  its negative controls read past the end at run time, so a wrong mark panics.
- Validation: a `ProvenInBounds` read on anything but a list base with a
  `FixedInt` index is a MIR validation error.

## What is not covered (left total)

Python bodies (a miss must still raise `IndexError`), generators, string reads,
element stores (`xs[i] = v` keeps its grow-or-set branch and kills lengths),
reads with an unproven `number` or a constant index, `Math.floor` midpoints and
multiplications (binary search, `2 * i + 1`: not integer forms `IntegerRange`
proves today), reads inside a fused dictionary update, and lists reached through
a field or a global. Integer tightening (`2x <= 3` to `x <= 1`) is not used.

## Measured (2026-11-29, examples corpus, debug `smelt`, loaded shared machine)

Correctness and coverage (TypeScript end-to-end corpus, 181 programs):

- Flag off: `dump-mir` equals every committed `expected.mir` and the generated
  Rust equals every committed `expected.rs` (181/181 each): default output is
  byte-identical.
- Flag on: 77 list reads have a `FixedInt` index (the candidates); 73 are
  proven in bounds, in 44 programs. Of the 4 left, 3 are the negative controls
  of example 207, and one is `this.methods[i]` in example 126: the list is
  re-read through a field after the guard, and a field read is opaque (it
  could be a getter), so the guard's length says nothing about it. For scale, the corpus
  MIR has 166 list element places in all; 75 have a constant index and ~16 an
  unproven `number` index, both out of scope (see above).
- 355 LPs, the largest 21 rows x 5 columns; 0 certificates rejected, 0 solver
  errors, no body gave up.

Compile time (`SMELT_TIMINGS=1`, summed over the 181 builds): `mir.index_bounds`
0.67 s in all (LP solving 0.33 s, certificate checking 0.01 s; the rest is
`list_escape` and the dataflow), against `mir.optimize` 6.6–8.4 s for the same
builds (run-to-run noise on this machine is larger than the difference). The
slowest program (`153_this_param_function_as_method`) spends 0.23 s.

Runtime (separate from correctness): an index-heavy micro-benchmark (forward
sum, reverse scan and adjacent pairs over a 10^6-element list, 100 rounds,
release build, 15 alternating runs): median 283 ms with the flag, 285 ms
without; no measurable difference. Both print Node's checksum. The element
read cost is dominated by the `Rc<RefCell<Vec>>` borrow, and LLVM already folds
much of the `get` miss path; the gain of the analysis is the precision of the
emitted code (`xs[i]` where a hand port writes it), not speed, as the design
anticipated.
