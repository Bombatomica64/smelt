# SmeltUnknown usage metric

_Produced by `smelt smelt-unknown-report` (crate `smelt-transpiler`, module `unknown_report`)._

This report quantifies how much generated Rust falls back to the erased
`SmeltUnknown` tagged value, so the reduction expected from concrete unions,
generics, and flow narrowing (PR #47 wave) is a measured number rather than a
projection.

## What it measures

The tool scans generated `.rs` files and counts every `SmeltUnknown` occurrence,
classifying each into one of three categories:

- **Runtime prelude** — the fixed `SmeltUnknown` enum, its trait impls, and the
  `smelt_*` helper functions emitted into every crate. Shared scaffolding, not
  program-specific erasure. The emitter writes a stable sentinel comment
  (`// @smelt:prelude-end — generated program below`) between this prelude and
  the program body; the scanner treats everything above it as prelude
  authoritatively. A module file of a multi-file crate carries no prelude at
  all and opens with a `// source: <file>` header (`MODULE_SOURCE_HEADER`, relative to `Smelt.toml`);
  every line of such a file is program code, so a program item whose name the
  emitter minted (a module global's `smelt_global_init__x__0`) is measured like
  any other. Only output that carries neither sentinel falls back to the
  per-line `fn smelt_*` heuristics. (Before 2026-11, module files went through
  that heuristic and their global initializers were counted as prelude.)
- **Legitimate boundary** — genuine dynamic edges: erased closures/interop
  (`SmeltUnknown::Function`), promises (`SmeltUnknown::Promise`), explicit
  boundary adapters (`IntoSmeltUnknown` / `into_smelt_unknown`), and runtime
  narrowing guards. These are sanctioned uses of `SmeltUnknown`.
- **Avoidable erasure** — everything else: program value storage, function
  signatures, and collections where a concrete type, a generated union, or a
  scoped generic could have carried the static shape. **This is the number the
  metric is designed to drive down.**

Heuristics are conservative: an ambiguous occurrence is counted as
*avoidable*, so the metric never hides erasure — the worst case is
over-reporting, which is safe for a gate that must not silently regress. The
classification rules live and are documented in
`crates/smelt-transpiler/src/unknown_report/classify.rs`
(`classify_occurrences`), the scoping of a boundary marker in
`crates/smelt-transpiler/src/unknown_report/scope.rs`.

## Methodology

Counting is textual and deterministic:

1. Roots are expanded to a sorted, de-duplicated list of `.rs` files
   (directories walked recursively; `target/` skipped).
2. Each line is scanned for `SmeltUnknown` and `SmeltErasedFunction` tokens
   (see "Erased callables" below), and each token is classified on its own
   (see "Per-token classification" below). Pure
   fallibility-annotation spellings — the `Ok::<SmeltUnknown, Box<dyn
   std::error::Error>>` return turbofish and `-> Result<SmeltUnknown, ...>`
   return annotations — are stripped before counting: they annotate types, not
   erased values, so wrapping a function in `Result` stays count-neutral.
3. Occurrences are grouped by a normalized *shape* (string/char literals →
   `"S"`/`'C'`, digit runs → `N`, whitespace collapsed; identifiers kept), then
   sorted by count descending with category and shape as tie-breakers.

Because it needs no compiler, the scan works on any generated crate — even ones
that do not yet type-check — and diffs cleanly between runs.

### Reproducing

```sh
# Human-readable report for a generated crate or corpus directory:
smelt smelt-unknown-report path/to/generated/src

# Machine-readable baseline (also the format `--baseline` consumes):
smelt smelt-unknown-report examples --format json --output blocker-logs/smelt-unknown-baseline.json

# Regression view against the committed baseline (exits 0 whatever it finds):
smelt smelt-unknown-report examples --baseline blocker-logs/smelt-unknown-baseline.json

# The gate CI runs (exits 1 on a regression, see "Regression gating"):
smelt smelt-unknown-report examples --baseline blocker-logs/smelt-unknown-baseline.json --fail-on-regression

# Re-snapshot after avoidable erasure fell:
smelt smelt-unknown-report examples --baseline blocker-logs/smelt-unknown-baseline.json --update-baseline
```

Paths in examples are recorded relative to the working directory, so a corpus
scanned from the repo root produces a byte-identical baseline on any machine.

### Erased callables (method change, 2026-11)

`SmeltErasedFunction` is the dedicated carrier of an erased callable (a
function value typed `any` or `(...args: unknown[]) => unknown`): its parameter
and return types are as gone as a `SmeltUnknown`'s. Until 2026-11 the scan
counted only the `SmeltUnknown` token, so a slot declared `let f:
SmeltErasedFunction;` or a callable object's `__smelt_call:
SmeltErasedFunction` field was invisible to the ratchet. Each
`SmeltErasedFunction` token now counts as one erased value, classified by the
same line rules: building the carrier (`SmeltErasedFunction { callback: .. }`)
is the boundary `SmeltUnknown::Function` is, and storage is avoidable.

This changes what the ratchet measures. Every baseline was re-snapshotted in
the commit that made the change, so totals before and after it are not
comparable: the jump at that commit is the newly counted erased callables, not
a regression. The examples corpus has none, so its invariant (0 avoidable) is
unchanged.

### Per-token classification (method change, 2026-12)

Until 2026-12 a line was classified as a whole: if any boundary marker
appeared on it, every erased token on it counted as a legitimate boundary. A
line like `let _smelt_tmp: SmeltUnknown = to_merged(value.into_smelt_unknown());`
therefore hid the avoidable `SmeltUnknown` local behind the adapter it was
built from, and one adapter call in a long expression covered every erased
type, constructor and argument around it.

Each erased token is now classified by itself. A boundary marker covers:

- the comma- or semicolon-separated item of the innermost bracket group that
  holds it (`()`, `[]`, `{}`, generic `<..>`, closure `|..|`; string and char
  literals skipped);
- climbing out through groups that pass the value through unchanged: a
  parenthesized expression, a `SmeltUnknown::Tag(..)` carrier constructor,
  `Some`/`Ok`/`Err`/`Rc::new`/`Box::new`/`RefCell::new`, a block's tail.
  Each climb adds only the enclosing frame, never a sibling item;
- along a `let` on the same line, in both directions: a local bound from a
  boundary makes its later uses on the line boundaries, and the `let` (or
  closure parameter) of a local the boundary consumes whole is covered too;
  a helper local whose every use sits inside covered spans is covered.

Two marker kinds keep the line-wide reach: a tag pattern
(`SmeltUnknown::Tag(x) =>`, the narrowing guard reads the whole arm head), and
the statement markers that name a whole item (`fn smelt_erase_field_..`, a
thrown string, an own symbol-key value), which govern their top-level
statement.

A token covered by no marker is avoidable. A line with no marker is all
avoidable, exactly as before, so the per-token legitimate count is a subset of
the per-line one by construction (`per_token_never_broadens_a_marker_free_line`
in `unknown_report/tests.rs`). The taxonomy, the marker list and the prelude
rules are unchanged; totals and prelude counts are identical under both
methods.

This moves tokens from legitimate to avoidable and never back. All four
baselines were re-snapshotted in the commit that made the change; the line and
token totals of every corpus on the same generated crate are in that commit's
pull request. The examples corpus stayed at 0 avoidable: its only tokens the
per-token method exposed (a loose `==` through the erased carrier, an erased
`flat()` helper) were lowered to typed code first (#627).

## Baselines

There is one committed baseline per corpus. The current counts are in the SmeltUnknown table of
the root `README.md`; the gating policy is in `docs/zero-avoidable-erasure.md`.

| Baseline | Corpus scanned in CI | CI step |
| --- | --- | --- |
| `smelt-unknown-baseline.json` | `examples` (the whole checked-in example tree) | `corpus` job, blocking, `--fail-on-regression` |
| `smelt-unknown-baseline-es-toolkit.json` | es-toolkit's generated `dist-smelt/src` | `es-toolkit-regression` job, blocking, `--fail-on-regression` |
| `smelt-unknown-baseline-remeda.json` | Remeda's generated `dist-smelt/src` | `remeda-regression` job, blocking, `--fail-on-regression` |
| `smelt-unknown-baseline-hono.json` | Hono's generated `dist-smelt/src` | `hono` job, blocking, `--fail-on-regression` |

All four run in CI's full mode (pushes to `main`, nightly, manual dispatch, PRs labelled
`run-regressions`). es-toolkit, Remeda and Hono each emit a whole Rust crate, which those jobs
build and scan. A missing crate or baseline file fails the step.

The Remeda and Hono reports were advisory until 2026-12-17. Remeda's baseline had gone stale
meanwhile: it recorded 15,961 avoidable occurrences and `main` measured 15,962. It was snapshotted
in #660 from 15,959 measured on `main` plus that PR's own change. #653 (a clone and loop pass) had
raised the count by 7: `pipe.rs` +5, where a union field read builds its entries inline as
`Vec<(String, SmeltUnknown)>`, and `conditional.rs` +2, where a `smelt_adapter` closure over
`&SmeltUnknown` is bound. #671 lowered it by 4 (`difference.rs`). The re-snapshot accepts the one
remaining occurrence; the two #653 shapes are avoidable and stay counted.

#677 raised Remeda's avoidable count by 1, from 12,631 to 12,632 on main `6432f1a42`; the owner approved the rise on
2026-12-18. A record read by a key that may be missing is now `Option<V>`, as Node's `undefined`
requires. In `funnel.reference-batch.test.ts` the resolver `(response, _, word) => response[word]`
reads a `Record<string, number>`, and `batch` takes its result through a type parameter that is
erased at that call. The `Option<f64>` therefore enters the erased slot as
`map_or(SmeltUnknown::Undefined, |value| SmeltUnknown::Number(value))`, one erased token more than
main's `SmeltUnknown::Number(value)`. Main's form turned a missing key into a number; the new
one keeps `undefined`. The token stays counted as avoidable: it goes once `batch` keeps its
type parameter at that call. The same change lowered es-toolkit and Hono by 1 each.

Instantiating overload implementations at the signatures their calls resolve to
(`decls/overload_bodies.rs`) lowered avoidable erasure from 15,072 to 12,691 (Remeda) and from
13,058 to 12,679 (es-toolkit), and both baselines were re-snapshotted with it. Legitimate
boundaries rose (Remeda 36,575 -> 48,358, es-toolkit 29,822 -> 30,444): a typed body converting a
value from a real boundary (a JSON-like test value, `pipe`'s operations) is counted where its typed
destination is, and there are now more typed destinations. In library files, 12 avoidable records
are new, all `erased-generic` from the backend: a typed body (`all_pass_at_0(data: f64, ..)`) calls
an implementation whose generics the emitter already erases (a list of callbacks, the lazy
`purryFromLazy` helpers), so the call carries the erased `T`. No file became less typed.

Typing `NoInfer<T>`, template-literal and string-mapping types, and explicit type arguments
precisely lowered Remeda's avoidable erasure from 12,688 to 12,631, and its erased values and calls
by 55 and 22. Remeda's baselines were re-snapshotted with it. Legitimate boundaries rose by 649
(48,073 -> 48,722). Most of the rise is in `prop_test`, `countBy_test`, `mapKeys_test` and
`addProp_test`: `prop`'s overloads return `NoInfer<Prop<T, Key>>`, which is now typed, so the tests'
JSON-like values are converted where they reach that typed result. es-toolkit's avoidable count
rose by one (12,741 -> 12,742), and that is accepted. The occurrence is in `src/object/mergeWith.ts:77`,
`mergeWith<any, S[keyof T]>([], sourceValue, merge)`. The explicit `any` makes the `target`
parameter erased. An erased parameter is no shape to lower an argument into
(`hint_preserves_argument_shape`), so `[]` is built as a `SmeltList<SmeltUnknown>` and converted at
the `any` boundary, like any argument passed to an `any` parameter. Before, the literal was typed by
the callee's own uninstantiated `T`, a type parameter leaking into the caller (`#1: T = []` in the
HIR). The erased destination is the source's own `any`; it was there before and is unchanged.

In #678 one es-toolkit slot adds 2 avoidable occurrences and 1 legitimate boundary, a rise the
project owner accepted on 2026-12-18 (the totals still fell with the rest of #678: avoidable
12,713 -> 12,706, legitimate 29,925 -> 29,916). `src/_internal/globalThis.ts` exports a
constant declared `typeof globalThis` and built by `||` over `globalThis`, `window`, `self`,
`global` and an immediately called function. Smelt does not model `typeof globalThis`, so the
source's own type for the value is erased. Before #678 no slot was made for an erased type, and an
importer read a stand-in instead of the value: `typeof` printed `function` where Node prints
`object`, and `=== globalThis` was false (fixture `import-binding/erased-host`). The value now
lives in one `SmeltUnknown` slot, the occurrences are that slot and its initializer, and they stay
counted as avoidable until `typeof globalThis` has a type.

Corrected expectation: calling a nested record's hoisted conversion helper instead of inlining it
raised Hono's avoidable count by 4, from 9,117 to 9,121 on main `4c7ce17a2`. The project owner
approved it on 2026-12-18 as a recount. No token was added: the same text is in main's output, and only its
class changed. The four tokens are:

- the `Hono` class tag `SmeltUnknown::String("Hono".into())`, pushed as `__smelt_class` when a
  `Hono` instance is erased, on the two long lines of `main.rs` that build that erased object;
- the erased options object `SmeltUnknown::Object(SmeltObject::new(smelt_object_entries))` passed
  to `mount`, on two lines of the output for `src/middleware/mount/index.test.ts`.

On main each of those lines also held a full inlined conversion of a nested record
(`ExecutionContext`, `HonoRequest`, about 100 KB on the `main.rs` lines). Per-token classification
covers a token only through boundary markers on its own line (see "Per-token classification"
above), and that inlined text supplied the marker that covered these four tokens. Calling the
helper removes the inlined text from the line, so each token is judged on its own and counts as
avoidable, as the same tokens already do on sibling lines that never held an inlined conversion.
Replacing the inlined text with the helper call in main's own line flips exactly that token
(27 -> 28 avoidable on one `main.rs` line). The same change lowered Hono's legitimate boundaries
from 36,647 to 33,750 and Remeda's from 48,670 to 48,557, and cut generated output by 3.7 MB
across the CI corpora.

Instantiating an overload that returns a generic function (`take(n): <T>(array: T) => T[number][]`)
at the instance its value is used at lowered Remeda's avoidable erasure from 12,631 to 12,512 (12,500 once rebased on #684 after #683/#689,
with the two follow-up fixes), and its erased values and calls by 138 and 107. es-toolkit's fell from
12,742 to 12,717 (12,714 to 12,689 after the same rebase) and its erased
values by 15, because an argument is no longer typed by a bare type parameter of its callee
(`apply(["x"], f)` built `["x"]` as an `A`, which demoted `apply` at every call). Both libraries'
baselines were re-snapshotted with it. Remeda's legitimate boundaries rose by 649
(48,722 -> 49,371), for two reasons, and no erasure moved into ordinary data flow for either. First,
each data-last call (`mean()`, `times(fn)`) now reaches a typed body, whose typed function value is
converted where it enters `pipe`'s erased list of operations: `mean_at_2()` returns
`Rc<dyn Fn(&SmeltList<f64>) -> Option<f64>>` where `mean_870()` returned a `SmeltUnknown` outright.
Second, a plain function returning a generic function (`identity(): <T>(x: T) => T`) is still
erased, because Rust codegen binds a callee's generics from its arguments only, and its value is
converted at the typed parameter it now reaches (`times_at_3`).
Re-snapshotted on main after #693 and #695 (2026-12-18), same causes: Remeda avoidable
12,605 -> 12,475, legitimate 48,670 -> 49,429 (+759), erased values and calls by 145 and 107;
es-toolkit avoidable 12,592 -> 12,567, erased values and calls by 15 and 2. No program's record rose.
Re-snapshotted again on main `280ce855f` (after #700, #694, #701 and #696), same causes: Remeda
avoidable 12,578 -> 12,448, legitimate 48,170 -> 48,929 (+759), erased values and calls by 145 and
107; es-toolkit avoidable 12,580 -> 12,555, legitimate +1, erased values and calls by 15 and 2.
Hono and the examples are unchanged. No program's record rose.

A type parameter only a plain function's return names now lifts to a Rust generic that each call
names in a turbofish (`take::<f64>(2.0)`, `emptyOf::<JsString>()`), when every call's destination
binds it; one reached through an alias (`wrapper(): Wrap`) is the declaration's too, where it used
to leak into each call's type as a `T` nothing bound, and a function adapter between two spellings
of one Rust type is no longer built. es-toolkit's avoidable erasure fell from 12,555 to 12,466.
Remeda's generated Rust holds 26 fewer `SmeltUnknown` (63,704 -> 63,678), and no file holds more,
but its avoidable count rose from 12,448 to 12,477 (legitimate fell from 48,929 to 48,874). That rise
is a reattribution with no new erasure, and it is textual (`unknown_report/classify.rs`). Skipping an
adapter whose source and target render identically removed no-op `SmeltFromUnknown` and
`smelt_into_shared_unknown` conversions. Those conversions were the boundary markers that made 30
unchanged `SmeltUnknown` tokens on their lines count as legitimate: `times_test.rs` +15,
`pullObject_test.rs` +12 and `map_test.rs` +3, while `identity_test.rs` loses one token that is
really gone. An earlier version of this entry put the rise on `unfilled-generic` records at
`identity()` calls ("`times(identity())` is 20 of them"); that was wrong. The raised baseline is
that reattribution. `identity` itself stays erased: its body returns
`identityImplementation`, a constant typed by the generic alias, as a value.
Only a parameter no SOURCE parameter names binds from the checker's result: `invert<K, V>(obj:
Record<K, V>): Record<V, K>` stores its keys as property keys, and the `K` TypeScript binds from
them (`1 | 2` for `{ 1: 'a' }`) only holds through `Object.keys(obj) as K[]`. es-toolkit's
`invert` specs convert the result to `K`'s `PropertyKey` union again, where they converted it to
the claimed `JsString` or `f64` through a longer match. On main after #687 those specs call a
per-call instance (`invert_at_0(SmeltPropKeyRecord<f64>) -> SmeltPropKeyRecord<JsString>`), so
this no longer moves a count. es-toolkit's legitimate count rises by 5 (30,088 -> 30,093): the
newly lifted `setWith<R>` and `conforms<T>` signatures and the `impl<R: ...>` blocks of `R`'s
union carry the lifted bounds (+14), and `cloneDeepWith`'s call sites erase 9 fewer. Hono's
avoidable count falls by 3 (9,113 -> 9,110): two `unfilled-generic` records and one
`erased-generic` record at the `getRouterName(app)` test call sites close. Typedness: es-toolkit
erased values 6,494 -> 6,492 (generic +2); remeda erased values 6,625 -> 6,624 and 50 values and
24 calls move from generic to concrete. Hono, the examples and Python are unchanged.

An unannotated empty object literal (`const plain = {}`) whose uses keep it typed is its own
record with no field, where it was a `SmeltRecord<JsString, SmeltUnknown>`; `holder = { inner: {} }`
holds it in a field. A literal passed where the callee returns that argument intersected with
another type (`Object.assign(t, s): T & U`, es-toolkit's `merge`, `mergeWith` and `toMerged`:
`(target: T, source: S): T & S`) now keeps the dictionary: the result may be the argument itself
with keys added (`merge` writes `source`'s keys into `target`), which no struct holds, and the
signature cannot say which callees copy first. That raises es-toolkit's avoidable count from
12,466 to 12,534 (re-measured on main after #690). The `merge`, `mergeWith` and `toMerged` specs,
whose literal targets and sources were structs, account for +69, and shapes shared across files whose
recorded example lies elsewhere for +7. Empty literals that are now the no-field record
(`flattenObject`, `findKey` and `omitBy` specs) account for -8. Legitimate falls from 30,093 to
29,583, because those specs no longer decode structs from `SmeltUnknown`, so the total falls by 442
(45,229 -> 44,787). The raised baseline is that correction, accepted by Lorenzo on 2026-12-19; typing the grown
dictionary (an open record) is the follow-up that brings it back down. Remeda's avoidable count
falls from 12,477 to 12,473 (legitimate +1, total 63,678 -> 63,675).
Merged with main after #728-#731, legitimate counts rise by es-toolkit +48 (29,583 -> 29,631), remeda
+30 (48,875 -> 48,905) and hono +114 (33,755 -> 33,869): main alone measures the same +48, +30
and +114 against its own baselines (function values keeping their length through every handle
(#728/#731) register it in more statements), which main's re-snapshots did not record. Avoidable
counts are unchanged by the merge. `Object.assign` onto a
dictionary of another value type now writes into the target, where it merged into a copy and
dropped every added key.

The grown dictionary is now typed where a record can hold what the callee writes. A record is an
open object at run time: its struct holds the declared keys, and its open shape
(`SmeltOpenShape::extras`) holds any NEW key a callee adds, of any value type. The checker's
instantiated `T & S` at the call says what the callee may write. If every merged member lists its
properties and none gives a declared key another type, the literal keeps its struct again;
otherwise it keeps the dictionary, as after #691. A struct field cannot hold a value of another
type: `merge({ a: null }, { a: [1] })` failed three `merge.spec` tests at run time when the
declined literals were structs. A literal whose values share one type becomes its own record
struct when the callee adds keys of another value type, which its dictionary could not hold:
`Object.assign({ k: 1 }, { label: "two" })` stored `NaN`. `Object.assign` onto a record struct now
writes through the record's erased view, where it wrote the declared fields only and dropped
every added key. es-toolkit's avoidable count falls from 12,534 to 12,530 and legitimate rises from
29,631 to 29,633 (`merge.spec`). Total: 44,835 -> 44,833. Remeda and hono are unchanged. Most of
#691's rise remains: those specs merge declared keys with values of other types (`{ a: null }`
with `{ a: [1, 2, 3] }`, nested objects of other shapes, `undefined`). Typing them needs the
field widened to the merged value types.

A callback stored as one arm of a union parameter (`test: ((item: T) => boolean) | [number]`) no
longer keeps `T` from lifting (#734). es-toolkit's avoidable count stays at 12,530; legitimate rises
from 29,633 to 29,674 (+41): the `IntoSmeltUnknown` / `from_smelt_unknown` adapters of one new
generated enum, `dropRightWhile`'s `string | number | symbol | T` temporary, now typed except for its
`T` arm. Remeda and hono are unchanged. The `erased-union` record of that temporary leaves
`smelt-erasure.json`; radash's `zipToObject` lifts `K` (four `erased-generic` records fewer).

A declared key a callee merges with a value of another type is now typed for both: the literal's
record struct is built from the call's instantiated `T & S`, each field widened to its own and its
merged types together (`merge({ a: null }, { a: [1, 2, 3] })` gives `a: number[] | null`, a nested
object of another shape gives a nested record of both shapes' keys, and `undefined` makes the field
optional). Only keys the checker does not list keep the dictionary. A record held in a field of a
record seen through an erased view is now a reference record, so `merge` writing `target.a.b`
through the view writes the caller's record and not a copy. A field-less record arm of a union
decoded from `SmeltUnknown` now adopts the object through the record's own adapter, where it built
an empty record and dropped the keys. `toEqual` on two values of one object-literal record type
compares them typed (`SmeltDeepEq`, or through their live views) and no longer erases both
operands; nominal classes still erase. `Object.assign` onto a dictionary converts each entry as it
copies it, with no copy of the whole source at the target's type in between. es-toolkit's
avoidable count falls from 12,513 to 12,411 (-102: the `merge`, `mergeWith` and `toMerged` specs'
targets, sources and results are typed records again; -83 of it is erased dictionary literals and
locals now typed, -19 the erased calls they crossed). Legitimate rises from 29,587 to 30,829
(+1,242), all of it boundary code, measured per file and per shape against main: (b) +1,202 is the
generated adapters of the newly typed types: 31 more record types carry the full set (62, was 31:
`smelt_field_set` with one checked arm per field, `smelt_field_get`, `smelt_field_entries`, the live
view, `into_smelt_unknown`, `smelt_from_unknown`), 15 more `__smelt_from_unknown_record_N` decoders
(54, was 39) and 7 more concrete unions with their `from_smelt_unknown` / `into_smelt_unknown`
(66, was 59); (a) +40 is the same calls as before, relabelled: es-toolkit's `any`-typed `merge`,
`mergeWith`, `toMerged`, `omitBy` and `pickBy` now take a typed record through
`into_smelt_unknown` and give it back through the record's `smelt_from_unknown`, where they took
and gave an erased dictionary counted avoidable; (c) real new erasure is zero: no new value is
typed `SmeltUnknown`. The typedness report agrees: erased values 6,506 -> 6,456 (-50), erased
reads 940 -> 935. Total: 42,100 -> 43,240. Remeda's avoidable count falls from 12,469 to 12,432 (-37,
`evolve`, `setPath`, `mergeDeep`, `swapProps` tests) and legitimate from 48,906 to 48,593 (-313).
Hono's avoidable count is unchanged at 7,526; legitimate rises from 33,077 to 33,099 (+22): the
records held by a viewed record's fields are now references, which re-shapes their generated
erased views. Remeda's `hasProp.test.ts` keeps one erased value more than before #691 (23, not 22):
the `Object.assign` result is the `Record<string, unknown>` target itself; the 22 came from a cast
of the target to the source's record type, a copy that broke the result's identity.
A union field read is narrowed to the checker's type at the read only when flow analysis narrowed
it: a type equal to the property's declared type on the receiver is no narrowing, so a merged
field (`label: string | number` where TypeScript still declares `label: string`) keeps its union
at the read, where it was asserted to `string` and panicked on the number. The corpora are
unchanged by it. The examples corpus's legitimate count rises from 7,696 to 7,788 (+92, avoidable
stays 0): in `209_json_typed_writer` and `211_nested_record_field_shares_its_name` the records held
by a viewed record's fields are now reference records, and each gains the live erased view's typed
field setter (`smelt_field_set`, one checked arm per field: +36 string, +24 number and +19 object
field arms, +6 setters; the other +7 are view construction and decoding statements, net of the
copies they replace).
A union value converted to a type that excludes the arm it holds (a merged field read at the type
TypeScript declares, `target.label.toUpperCase()` on the number `Object.assign` wrote) throws
JavaScript's `TypeError` through the panic route (`smelt_throw_union_arm`, message `Smelt union
cast: expected <type>, got <type>`) where it aborted with `unreachable!`. It adds no `SmeltUnknown`:
the corpora's counts are unchanged by it, and their generated code differs from main only in the
excluded arms' text (`_ => unreachable!(..)` becomes one `M<i>(_) => smelt_throw_union_arm(..)`
per excluded arm), the runtime item (only in a crate that writes such an arm: the emitter records
the need as it writes one, and the prelude is settled after the last body), and inside `try` the one conversion that drops an arm in
es-toolkit's `unset` (`path as PropertyKey`, in three files), which now runs on the handler's unwind
edge so that its throw reaches the `catch`, beside the merged-record change above.

The example programs are small and hand-audited, so the examples corpus holds **zero** avoidable
erasure, and any appearing there is a lowering regression with a readable reproduction.

## Callback keys in the benchmark build

In the [record pipeline experiment](../benchmarks/pipeline/README.md), scanning
the 210 generated es-toolkit files before harness injection gave 1,702 avoidable
occurrences, down from 1,721 at `1916bb37e`. Legitimate boundaries stayed at
3,977 and runtime occurrences at 2,029. Only `uniqBy` and `unionBy` changed.
The 744-file CI build includes additional callers that prevent the lift. The
two compiler revisions produced identical CI reports (13,143 avoidable), so
the committed CI baseline stays unchanged.

## Borrowing rows and discarding unused map handles

On the pinned 744-file es-toolkit corpus, the compiler at `fa13894db`
emitted 13,143 avoidable occurrences. The borrowing pass emits 13,078.
Discarding the result of a map update removes temporaries whose types
previously repeated an erased argument. The typedness sidecar is unchanged.
Both scans have 30,144 legitimate boundary and 2,660 runtime occurrences.
The refreshed baseline includes earlier changes since the prior snapshot,
which recorded 13,159 avoidable occurrences.

## Inline record values in Map.set

The [order event benchmark](../benchmarks/order_events/README.md) emits three
Rust files. Relative to `dde00cc40`, avoidable occurrences fell from eight
to four, legitimate boundary occurrences from 461 to 428, and runtime
occurrences stayed at 1,691. The map receives a concrete order without a
dynamic dictionary adapter. The es-toolkit CI report stayed byte-identical
at 13,078 avoidable occurrences and the examples gate stayed at zero.

## Regression gating

Without `--fail-on-regression`, `--baseline` only adds a "Change vs baseline" section and the
command exits 0. With it, the command exits 1 when:

- avoidable erasure rose above the baseline's total, or
- the scan cannot judge the baseline's corpus: it found no `.rs` file, or it scanned more than
  10% fewer files than the baseline did (`coverage_loss` in
  `crates/smelt-transpiler/src/unknown_report/baseline.rs`).

A rise in *legitimate-boundary* occurrences never fails the gate, so a documented boundary
adapter does not block CI. `--update-baseline` rewrites the baseline only when the scan did not
lose coverage. Enforcement policy, including when a rise may be reclassified, lives in
`docs/zero-avoidable-erasure.md`.

## Erasure reasons (decision-time records)

When a `smelt-erasure.json` sidecar sits beside the scanned `src/` (written by
`smelt build`) or is passed with `--erasure <path>`, the report adds an
"Avoidable erasure by reason and source line" section: every erasure decision
the frontends and the backend recorded, counted by reason, and the avoidable
ones grouped by source line. The per-generated-line classification above is
unchanged, so the three baselines keep their meaning; baselines written without
a sidecar parse unchanged (`erasure` is optional). Reasons, classes and
severities: `docs/erasure-reasons.md`.

## Library files and test files

The sidecar also names each source file the build lowered and whether the manifest's
`[sources] test-globs` selected it as a test. With it the report adds a table with one row for
library files and one for test files: avoidable occurrences, records, avoidable records, avoidable
records other than `explicit-any` (the number a milestone of
[`docs/zero-avoidable-erasure.md`](../docs/zero-avoidable-erasure.md) needs at zero), and the
records per reason. Occurrences in generated files that come from no single source file
(the crate root) are reported on a line of their own, so the rows add up to the total.

- A file name is never used to guess the kind. A helper that only tests import, such as Remeda's
  `packages/remeda/test/`, is a library file unless a test-glob selects it.
- `--group NAME=GLOB` (repeatable) divides each kind by source path. The first matching group
  wins, the remainder is `ungrouped`, and a group that matches no file is an error. CI passes
  `--group 'compat=src/compat/**'` for es-toolkit.
- The gate still judges the total. A sidecar without the file list (written before 2026-12-17)
  is read as before, without the split.

**Precise explicit type arguments, rebased on #684 after #683/#689 (es-toolkit 12,713 → 12,714, remeda 12,688 → 12,631).**
The one new avoidable occurrence is in `mergeWith`: `mergeWith<any, S[keyof T]>(targetValue, sourceValue, merge)`
now lowers the `Array.isArray`-narrowed `targetValue` at the explicitly instantiated `any` parameter, so the list the
narrowing materialized is erased again (`merge_with(SmeltUnknown::Array(..), SmeltUnknown::Array(..), ..)`, three
sites, against two of the old one-sided shape). Passing the original erased value instead of re-erasing the narrowed
list would remove it.
