# LP-backed analysis for Smelt: discovery report and design

Agents D/E/F, discovery phase. Read-only study of the worktree at commit `710519883` (branch
`t3/strongly-polynomial-lp-integration`, == `main` + nothing). Nothing was built. All counts below come
from greps over committed generated artifacts (`examples/**/expected.{rs,mir}`). The es-toolkit,
remeda, hono and date-fns corpora are **not checked out** on this machine (`target/compat-repos` is
absent), so those payoffs are estimated, not measured.

---

## 1. What the MIR looks like today

| Question | Answer, with evidence |
| --- | --- |
| SSA? | **No.** Locals are mutable slots with any number of definitions; `Statement::Assign { dest: LocalId, value: Rvalue }` (`crates/smelt-mir/src/types.rs:1062`). Analyses compute "definition sites per local" themselves (`opt/integer_range.rs:367-376`, `Definitions`). |
| CFG? | **Yes.** `MirFunction.blocks: Vec<BasicBlock>`, each a statement list plus one `Terminator` (`types.rs:704-713`). Terminators: `Goto`, `Call{.., unwind}`, `Await`, `Switch{cond, then, else}`, `Match`, `Return`, `Throw` (`types.rs:1128-1190`). Exception edges are explicit successors (`Terminator::successors`, `types.rs:1193`). |
| Loops? | Not structured: back edges in the CFG (`loop { .. if !c { break; } .. }` in the output). `integer_range.rs:749` computes reverse post-order and widens at re-visited blocks. |
| Guards | Every condition is a `Switch` on a boolean local defined by a `Binary` comparison in the same block; `Analysis::guard` (`integer_range.rs:951`) pattern-matches that. |
| Places | `Place::{Local, Field, Index{base, index: Box<Operand>, negative: NegativeIndex}, Global}` (`types.rs:717-760`). `NegativeIndex::OutOfRange` (JS) vs `FromEnd` (Python) (`types.rs:854`). |
| Numeric types | TS `number` = `Type::Float` = `f64`. Python `int` = `Type::PyInt` = runtime `SmeltPyInt` (`Small(i64)` / `BigInt`) (`crates/smelt-codegen-rust/src/py_int.rs:1-36`). `Type::FixedInt(IntWidth)` = `usize`/`i64`, produced **only** by the `IntegerRange` pass. |
| Existing range analysis | **`IntegerRange`** (`crates/smelt-mir/src/opt/integer_range.rs`, 1887 lines). Non-relational interval domain over i128 with threshold widening (`:169`) + 3 narrowing rounds, branch refinement on `< <= > >= == !=` (`:1070`), plus one weak relational trick: a compared temp `t = base + c` also refines `base` (`Offset`, `:239`, `:1121`). Accepts only defs that are integral constants, copies, `a ± b` of proven locals, and `.length` (`:356-366`); excludes params, closure captures, escaping locals, multiplication, division, unary minus, calls (`:15-27`). Bounds all values to `|x| <= 2^53` (`EXACT_LIMIT`, `:52`), assumes `.length <= 2^32-1` (`MAX_LENGTH`, `:60`). Retypes to `usize` when non-negative, else `i64`, inserting exact `ToFloat` at every `number` context. **TypeScript only** (`:89`, `:105`): Python floats print `1.0`. Runs once, after the fixpoint passes (`opt/mod.rs:155-160`). |
| Other passes | Copy propagation, move-on-last-use, temp elision, list-copy elision, dict entry fusion etc. (`opt/mod.rs:118-131`). `list_escape.rs` classifies list locals Escaping/Aliased/LocalImmutable/LocalMutated, whitelist-style, "unproven ⇒ Escaping" (`list_escape.rs:37-41`, `:129`). No constant folding of index operands, no dead-branch pass, no bounds-check pass. |
| Where bounds checks are emitted | `crates/smelt-codegen-rust/src/emitter/place.rs`. List read: `xs.borrow().get(IDX).cloned().unwrap_or_else(|| MISSING)` (`place.rs:1809`); the index for a `Float` operand is `{ let smelt_normalized = i as i64; usize::try_from(smelt_normalized).unwrap_or(usize::MAX) }` (`place.rs:744-813`); a `FixedInt(Usize)` index is used as is (`emitter/fixed_int.rs:213-228`). Write: `usize::try_from(..).expect("negative index out of bounds")` then a grow-or-set branch (`place.rs:700`). The *miss* value for a `number[]` is the NaN-boxed hole `smelt_number_hole()` (`place.rs:735-741`). |
| Overflow checks | None emitted for `f64`. `FixedInt` arithmetic is plain `+`/`-`, safe because the pass proved `|x| <= 2^53`. `SmeltPyInt` promotes to BigInt on overflow inside the runtime. |
| Compile-stage timing hook | `smelt_mir::compile_observed` reports `mir.optimize` wall time (`crates/smelt-mir/src/compile.rs:60-80`). No options parameter today: a flag must be threaded in. |

**Pre-existing correctness bug found while reading (not executed, evident from the emitted text):**
`f64 as i64` truncates and saturates, and NaN becomes 0. So a JS read `xs[1.5]` addresses slot 1,
`xs[NaN]` slot 0, `xs[-0.5]` slot 0; JavaScript answers `undefined` for all three (non-canonical numeric
property keys). `place.rs:793-797` (`OutOfRange` arm). A fix is a fractional/NaN test before the cast
(`if i.fract() != 0.0 || i.is_nan() { usize::MAX }`). Worth a 5-line regression example; independent of
this project but it is exactly the kind of f64-vs-integer gap the analysis below must not inherit.

## 2. Payoff measurements (committed generated output, 180 `expected.rs`, 191 `expected.mir`)

| Pattern | Count | Files | Meaning |
| --- | ---: | ---: | --- |
| f64 index normalization `let smelt_normalized = X as i64` | 113 | 35 | index is still `f64` |
| … of which X is a literal (`0.0 as i64`, destructuring/tuple reads) | 88 | | constant folding fixes these, **no LP needed** |
| … of which X is a variable | 25 | ~10 | params (`siftDown(heap, index)`), `Math.floor` results, `index*2+1`, postfix-update temps, callback args |
| List read with an integer local index `.get(i).cloned().unwrap_or_else(..)` | 68 | 44 | `IntegerRange` already made `i` a `usize`, but the miss path stays: **bounds-check-elimination target** |
| `usize` / `i64` locals in MIR | 169 / 6 | | what `IntegerRange` currently proves |
| `char_at(` string index reads | 464 | | UTF-16 string reads, `.unwrap_or_default()` miss path; strings are immutable, so length facts never need killing |
| Multiplications in MIR (` * `) | 80 | | most are float math; a few are index arithmetic (heap `2*i+1`) |
| `numeric_floor` / `numeric_max` | 1 / 2 | | floor-of-midpoint and clamp shapes are rare in examples; expected more in remeda/es-toolkit (`sortedIndex`-style binary search, `chunk`/`slice` clamps): **unverified, corpora absent** |

Honest scale check: `benchmarks/FINDINGS.md` attributes the 1.1x–28,930x gap against V8 to whole-collection
clones in loops, rebuilt module consts, erasure and Map deep clones, **not** to index checks. A bounds
analysis will not move those headline numbers; it is a precision/quality feature (a hand port would write
`xs[i]`), and a micro-benchmark win on index-heavy loops. Say so in any PR.

## 3. Opportunities, ranked by benefit × feasibility × (1 − soundness risk)

1. **Certified in-bounds element access** (relational, LP/Farkas). Prove `0 <= i <= len(xs) - 1` at a
   `Place::Index` read/write, then emit `xs.borrow()[i].clone()` / a plain store instead of the
   `get(..).unwrap_or_else(missing)` / grow branch. Needs relational facts the interval domain cannot hold
   (`i < L` where `L` is a symbolic length; `2*idx + 1 < L ⇒ idx < L`; `lo <= mid <= hi`). 68 list sites +
   up to 464 string sites in examples. Feasible: small LPs, existing pass structure to copy. Risk: medium
   (aliasing of `SmeltList` = `Rc<RefCell<Vec>>`), contained by kill rules + keeping Rust's own `[]` check
   (a wrong fact panics, never reads wrong data). **Top recommendation.**
2. **IntegerRange definition-form extensions** (intervals, no LP; prerequisite of 1 for the 25 variable
   f64 index sites): `Math.floor(x / c)` for proven-integer `x` and positive integer constant `c`;
   `x * c` with `c > 0` integer constant (or both factors proven `>= 0`); int32 results of `| & ^ >> >>> <<`;
   interprocedural parameter facts for module-private, non-escaping functions whose every call site passes a
   proven integer; constant-index folding (88 sites). Low risk if each form carries its lemma (below).
3. **Python `int` → `i64` for bounded counters** (`for i in range(len(xs))`): removes the `Small/Big`
   branch per op. Interval domain suffices; LP only for sums of bounded variables. Python corpus is 12
   examples: low measured payoff. Semantics: floor-div/mod on `i64` must use `div_euclid`-style floor
   semantics for negative divisors (Python `-7 // 2 == -4`); only accept when the interval proves both
   operands' signs or use explicit floor helpers; bound `|x| < 2^63`.
4. **Dead-branch detection**: a `Switch` whose guard (or its negation) is Farkas-infeasible under the
   certified invariant. Reuses 1's machinery at zero extra cost; payoff small (generated `loop`/`break`
   shapes rarely have provably dead guards); report count only, then decide.
5. **Loop bounds / ranking functions** (Podelski–Rybalchenko via Farkas). Mathematically clean, but Smelt
   has **no consumer**: Rust doesn't need termination proofs, and `Vec::with_capacity` pre-sizing needs an
   *exact* trip count plus a push-per-iteration proof. Tooling-only (a "this loop terminates" report). Defer.
6. **Overflow / narrower-width analysis** (`i32`): no benefit on 64-bit targets; `FixedInt` arithmetic is
   already proven exact under `2^53`. Skip.

### Semantics guards every rule above must state

- **JS numbers.** All LP facts are about locals that `IntegerRange` (or its extensions) has *already* proven
  integer-valued with `|x| <= 2^53`, never NaN/±∞/−0/fractional. On that set f64 `+ - < <= == floor(x/c)`
  coincide with integer arithmetic, so a linear fact over the rationals about those integers is a fact about
  the runtime f64 values. **No invariant over unproven floats is ever produced** (that would need outward
  rounding and buys nothing here).
- **Integrality cuts.** A strict guard `x < y` becomes `x - y <= -1` only when both sides are proven
  integers. `m = floor(s / 2)` becomes `2m <= s <= 2m + 1` (valid over the integers; the real relaxation of
  these rows over-approximates the integer state set, so any implication proven over the reals holds).
- **Lemma for `floor(x / c)`** (`x` integer, `|x| <= 2^53`, `c` positive integer): if `x/c` is an integer it
  is exactly representable; otherwise its distance to the nearest integer is `>= 1/c`, and the f64 rounding
  error is `<= 2^-53 |x/c| < 1/c`, so `floor(fl(x/c)) = floor(x/c)`; the result is never −0 (it would need
  `x = -0`). Property-test at `x ∈ {±2^53, ±(2^53-1), 0, ±1}`, `c ∈ {1,2,3,7,2^26+1}`.
- **Lemma for `x * c`**: −0 arises only from `0 * negative`; with `x` never −0 and `c > 0`, or both factors
  `>= 0`, the product is never −0; magnitude bound from the interval product, rejected above `2^53`.
- **Length symbols and aliasing.** `L_xs` (the current `Vec` length of list local `xs`) is a variable of the
  LP. It is **killed** (havoced, all rows mentioning it dropped) at any statement/terminator not in a
  whitelist of length-neutral forms: arithmetic, comparisons, copies of non-list values, `Len`, element
  reads, element *stores proven in-bounds*. Every `Call`, `Await`, `GeneratorYield`, closure call, list
  callback, property read that may run a getter, any list-mutating rvalue on *any* list (two `SmeltList`
  locals may share a buffer; `list_escape` can later refine "any list" to "an aliased or escaping list"),
  and `arr.length = k` kill all `L_*`. Whitelist style, like `list_escape.rs:43-55`: an unknown `Rvalue`
  variant kills. String lengths (`JsString` immutable) are killed only by reassignment of the string local.
- **Exceptions / evaluation order.** Facts flow along the CFG including unwind edges (`successors()` already
  lists them); a kill at a `Call` covers both its normal and unwind successor. Operand evaluation order is
  already explicit in MIR statements.
- **Dynamic dispatch / closures.** Captured or escaping integer locals are already excluded by
  `IntegerRange` (`collect_escaping_locals`, `:619`); the new analysis only uses its accepted set.
- **Python.** Excluded from rule 1 for `FromEnd` sites in v1 (the normalized index `len + i` is a second
  affine form; supportable later). Python `IndexError` must stay raised on a miss, so for Python the
  transformation is only the removal of the normalization branch, never of the error.

## 4. Design: certified relational facts (features 1 + 2)

### 4.1 Placement

- `crates/smelt-mir/src/opt/integer_range.rs` — extend definition forms (feature 2). Split the new forms
  into `opt/integer_range/forms.rs` (each form + its lemma doc + its unit test), keeping the 1887-line file
  from growing (AGENTS.md "put new code in existing focused modules").
- `crates/smelt-mir/src/opt/index_bounds/` (new pass, feature 1), run after `IntegerRange` in
  `try_optimize` (`opt/mod.rs:155`), only when `OptimizeOptions::certified_bounds` is on:
  - `affine.rs` — affine forms over `{proven int locals} ∪ {L_xs} ∪ {1}` with `i128`/rational coefficients;
    translation of MIR definitions and guards into rows (equalities for `t = a + b`, `t = c*a`, floor pairs,
    guard rows on edges).
  - `candidates.rs` — candidate invariant rows per loop head: every guard row in the body, every
    definition equality, every interval bound from `IntegerRange`'s hulls, and pairwise differences
    `x - y <= ?` between variables that meet in a guard (octagon-lite templates).
  - `houdini.rs` — inductive strengthening: at each loop head keep a conjunction of candidates; for each
    candidate row `t·x <= d` and each incoming edge, solve `max t·x'` s.t. (head conjunction ∧ path
    transfer). Drop the candidate if the optimum exceeds `d` or the LP is unbounded; repeat until stable
    (at most `#candidates` rounds; greatest fixpoint of a conjunctive candidate set is inductive).
  - `facts.rs` — at each `Place::Index` on a `List`/`String` base with a proven-integer index, ask the two
    implications `state ⇒ -i <= 0` and `state ⇒ i - L_xs <= -1`.
  - `certificate.rs` — certificate records and the **re-check** call (see 4.3).
- `smelt-optimization` (Agent A's crate) supplies the LP solver and the standalone checker. `smelt-mir`
  depends on it **only through the checker** in default builds; the solver sits behind the opt-in feature.
- MIR change: `Place::Index` gains `bounds: IndexBounds` with `IndexBounds::{Total, ProvenInBounds}`
  (default `Total`, serialized, shown in `format_compact` as `%0[copy %2]!inb`). This is what a hand port
  expresses with `xs[i]` vs `xs.get(i)`; a side table keyed by statement positions would go stale under any
  later pass. Validation (`validate/operands.rs`) checks `ProvenInBounds` only on list/string bases with a
  `FixedInt` index.
- Codegen: `emitter/place.rs` — a focused helper `in_bounds_read_expr` (new module
  `emitter/in_bounds.rs`, documented) emitting `xs.borrow()[i].clone()` for reads and a plain indexed
  store for writes. **Never `get_unchecked`**: Rust's own `[]` check stays, so an unsound fact becomes a
  panic, not a wrong value or UB. LLVM can then drop that check when the loop condition reads the same
  borrow; measured, not assumed.

### 4.2 LP query shapes (canonical form of CONVENTIONS.md: max cᵀx, Ax <= b, x free)

- Columns `n` = proven-int locals live at the loop head + length symbols of lists/strings indexed in the
  body (+ primed copies for the transfer in an inductiveness query). Examples corpus: `sum_pairs` n=2
  (`i`, `L_xs`), `grid` n=4, heap `siftDown` n=4 (`index`, `left`, `L_heap`, …), binary search n=4
  (`lo`, `hi`, `mid`, `L`). Expect `n <= 12`, `m <= 40` per query.
- Queries per function: `Σ_loops (#candidates × #incoming edges × Houdini rounds) + 2 × #index sites`.
  Typical 10–100; small LPs, so even the dense exact rational solver should be well under a millisecond each.
  The strongly polynomial bound matters only as a worst-case compile-time guarantee (no coefficient-size
  blow-up from widened constants such as `2^53`); state that, don't oversell it.
- Implication query `P ⇒ t·x <= d` is posed as `max t·x s.t. P`: answer `optimal` with value `v <= d`, and
  the dual `y >= 0, Aᵀy = t, bᵀy = v` *is* the Farkas proof of the implication. If `P` is infeasible
  (unreachable point), the `infeasible` certificate (`y >= 0, Aᵀy = 0, bᵀy < 0`) proves it, and the
  site's branch is dead (feature 4, report-only).

### 4.3 Certificates and the checker (trust boundary)

- A fact is used **only** after the in-compiler checker verifies its certificate with exact rationals:
  `y >= 0`, `Aᵀy = t`, `bᵀy <= d` (or the infeasible form). The checker is the ~100-line standalone
  checker from `smelt-optimization` (no solver code shared), so the trusted base of the optimization is:
  (a) the MIR→rows translation in `affine.rs`, (b) the kill whitelist, (c) the checker. The LP solver,
  candidate generation and Houdini are untrusted.
- For inductiveness, the certificate per (candidate, edge) proves `Inv ∧ Transfer ⇒ row'`; the whole
  invariant is accepted only if every (row, edge) certificate checks, plus entry-edge certificates.
- `smelt build` with the flag writes `<output>/smelt-bounds-certificates.json`: one record per fact in
  the CONVENTIONS.md LP fixture format (`kind: "lp"`, `A`, `b`, `c`, outcome + `y`), plus the MIR site
  (`function`, `block`, `statement`, `local`). The Go checker (Agent B/C) can replay the file offline: a
  second, independent implementation re-checking every fact the compiler used.
- A checker rejection is a compiler bug in the untrusted part: the fact is dropped (site stays `Total`),
  a `debug_assert!`-style counter increments, and tests assert the counter is zero.

### 4.4 Flag

`smelt.toml` `[build] certified-bounds = true` (and `--certified-bounds`), threaded as an
`OptimizeOptions` argument into `smelt_mir::compile_observed` → `opt::try_optimize`. Off by default until
the soundness suite below and two clean audits pass. Cargo feature `lp-bounds` on `smelt-mir` gates the
solver dependency; the checker is always compiled (cheap) so certificates from a file can be verified.

### 4.5 Requirements (docs/verification-and-audit.md)

- **Behavioral:** a site is marked `ProvenInBounds` only if on every execution reaching it the index is an
  integer in `[0, len - 1]`; then `get(i).cloned().unwrap_or_else(missing)` and `[i].clone()` return the
  same value (an in-bounds hole is returned as the hole value by both), and the write's grow branch is dead.
  Program output is identical with the flag on and off.
- **Type preservation:** no type changes; element type, `FixedInt` widths and `SmeltUnknown` counts are
  untouched (typedness and smelt-unknown baselines must be byte-identical with the flag on).

### 4.6 Tests that prove soundness

- Unit tests per lemma (floor, multiply, bitwise int32) on boundary inputs (±2^53, 0, −1, ±(2^31)).
- New end-to-end examples `examples/typescript/end-to-end/NNN_certified_in_bounds/` with flag on:
  `sumPairs`, `grid`, heap `siftDown` (coefficient 2), binary search midpoint (floor pair), string scan,
  plus **negative controls that must stay `Total`**: `i <= xs.length`, a callback that `pop()`s the list
  between guard and read, `xs.length = 0` inside the loop, an alias `const ys = xs; ys.pop()`, a getter
  that mutates, a param index without the interprocedural fact, `xs[1.5]`. `expected.stdout` compared to
  Node; `expected.mir` shows `!inb` exactly where intended.
- **Planted defects** (each must turn a test red, then be reverted; record the result in the PR):
  1. drop the `Call` kill → the pop-in-callback control is marked in-bounds (MIR snapshot diff) and panics
     at runtime;
  2. emit `x - y <= 0` for a strict `<` (lose the cut) → expected `!inb` disappears (precision test);
  3. emit the cut for a non-integer operand (Float param) → `i < n` with `n = 2.5` control is marked
     in-bounds wrongly;
  4. corrupt one multiplier in a certificate (flip a sign) → checker rejects, counter > 0, test fails;
  5. make the checker skip `y >= 0` → a fuzzed negative-multiplier certificate is accepted (checker unit
     test must catch this).
- Differential fuzz (CI runner, not this server): random small TS loops over arrays with random guards,
  flag on/off, outputs compared with Node.

### 4.7 Measuring

- Compile time: add `mir.index_bounds` to `compile_observed`'s labels; report per corpus: #LPs, max/median
  `(m, n)`, solver time, checker time, total `mir.optimize` delta (flag on vs off). Accept if < 5 % of
  `mir.optimize` on es-toolkit/remeda.
- Coverage: new `smelt bounds-report` counting index sites `Total` vs `ProvenInBounds` per program;
  snapshot as a ratchet that may only rise (same mechanism as the typedness ratchet).
- Speed: benchmarks defined *before* implementing (verification doc): micro cases `sumPairs`, `grid`,
  heap sort, binary search, string scan at n = 10^6, generated Rust flag on vs off vs Node, via
  `benchmarks/run.py`; plus the existing es-toolkit/remeda cases (expected ≈ neutral, see §2).

## 5. Tropical feasibility (Cor. 12) and games

- **Tropical / max-plus:** the only Smelt shapes that are genuinely min/max-affine are index clamps,
  `end = Math.min(start + size, len)`, `Math.max(0, k)` (slice/chunk-style code). Their exact description
  is tropical (`end <= len ∧ end <= start+size ∧ (end >= len ∨ end >= start+size)`), but the consumer
  (bounds checks) only needs the *upper* bounds, which are the convex half and fit the ordinary LP rows.
  Difference constraints (the zone part) are shortest paths, solved by Bellman–Ford/Floyd–Warshall without
  any tropical LP. Verdict: **mathematically applicable to clamps, no measurable benefit**; examples
  contain 2 `numeric_max` sites total.
- **Games (mean-payoff, parity, stochastic):** Smelt has no two-player or stochastic semantics in its
  pipeline: no adversarial environment model, no ω-regular property checking, no scheduling. Verdict:
  **mathematically inapplicable**. (A parity-game encoding of interprocedural type inference or of
  borrow/clone placement would be a research project with no identified payoff.)

## 6. Open items for the implementer

- Verify the remeda/es-toolkit binary-search and clamp counts once the corpora are checked out
  (`smelt smelt-unknown-report`-style scan of the generated crates for `.get(..).unwrap_or_else` with an
  integer index, and `numeric_floor`).
- Decide the `Place::Index` field change with the MIR owners (touches `validate`, `format`, every place
  walker; mechanical but wide).
- Fix the `xs[1.5]` / `xs[NaN]` truncation bug first (separate PR), so the f64 index path is correct
  before facts are layered on the integer one.
