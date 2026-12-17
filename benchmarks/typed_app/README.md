# A strict TypeScript app that calls remeda and es-toolkit

What does an ordinary typed app pay when it passes its own records to these
libraries? [The app](app/report.ts) turns one month of order, product and customer
exports into a report. [`sales.ts`](app/sales.ts) uses remeda,
[`customers.ts`](app/customers.ts) uses es-toolkit. It has no `any` and no casts.
Both libraries are transpiled from source at the refs in
`.github/compat/libraries.json`.

## Reproduce

```sh
python3 benchmarks/prepare.py --skip-build            # smelt, both libraries, Node and Bun
python3 benchmarks/typed_app/compare.py --build       # build four engines, compare outputs
python3 benchmarks/typed_app/compare.py results.jsonl # compare outputs, then time (~25 min)
python3 benchmarks/typed_app/reached.py               # avoidable erasure on the call paths
```

A [stage](stages) is one app function around one library call. `total` is one
library's whole half, `app/total` the whole app. Each stage runs in its own
process on 10,000 order deliveries, 500 products and 2,400 customer entries from
a seeded [generator](data.ts). The inputs of a stage are built once, before timing.
The runner first compares the complete JSON output of all four engines and does
not time a stage that differs. [The handwritten Rust](reference/src/app.rs) borrows
its inputs and uses enums and integer keys where the app's types allow it.

## Results

Process CPU time in µs per call, median (min–max) of
[five rotated rounds](observations.jsonl) in fresh processes: 500 ms warm-up,
3 s measured. Smelt at `8b23377f4`, Node 22.22.2, Bun 1.4.5 standalone, rustc 1.99.1 without LTO,
Ryzen 7 PRO 8700GE, a shared host with load 7–45. That load explains ranges of
up to 2×. The last columns divide the medians; "–" means the ranges overlap,
so that comparison is inconclusive.

| Stage | Smelt | Smelt wall | Bun | Node | Handwritten Rust | ÷ Bun | ÷ Node | ÷ Rust |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `remeda/uniqueBy` | 74,500 (41,081–81,500) | 87,534 | 1,331 (746–1,565) | 1,696 (935–1,847) | 190 (109–205) | 56× | 44× | 392× |
| `remeda/partition` | 51,471 (27,455–55,652) | 53,060 | 215 (184–266) | 166 (94.7–172) | 16.1 (9.7–16.7) | 240× | 310× | 3,203× |
| `remeda/indexBy` | 14,721 (7,792–16,144) | 15,147 | 491 (338–543) | 363 (226–405) | 343 (187–378) | 30× | 41× | 43× |
| `remeda/sumBy` | 14,293 (9,233–19,239) | 12,670 | 105 (71.1–110) | 152 (107–162) | 4.1 (3.2–4.7) | 136× | 94× | 3,488× |
| `remeda/groupBy` | 20,993 (14,085–24,821) | 21,840 | 133 (105–153) | 146 (112–155) | 134 (92.2–164) | 158× | 144× | 157× |
| `remeda/sortBy` | 182,353 (100,333–215,000) | 195,392 | 2,185 (1,282–2,561) | 4,823 (2,577–6,169) | 186 (120–219) | 83× | 38× | 982× |
| `remeda/difference` | 1,590 (1,255–2,040) | 1,360 | 329 (235–426) | 453 (309–606) | 187 (131–270) | 4.8× | 3.5× | 8.5× |
| `remeda/pipe` | 50,172 (44,091–60,732) | 51,967 | 940 (812–1,237) | 1,446 (733–2,732) | 201 (160–261) | 53× | 35× | 250× |
| `remeda/total` | 397,000 (295,455–425,000) | 404,347 | 6,085 (5,486–8,175) | 8,665 (6,514–11,250) | 1,130 (884–1,301) | 65× | 46× | 351× |
| `es-toolkit/uniqBy` | 130 (95.5–144) | 139 | 124 (98.9–133) | 96.8 (84.1–168) | 54.5 (44.9–92.8) | – | – | 2.4× |
| `es-toolkit/groupBy` | 34,353 (23,594–46,750) | 34,442 | 573 (458–910) | 256 (194–375) | 434 (391–634) | 60× | 134× | 79× |
| `es-toolkit/sumBy` | 301 (209–420) | 247 | 10.4 (7.7–15.2) | 13.0 (9.8–13.7) | 3.9 (2.9–4.5) | 29× | 23× | 77× |
| `es-toolkit/sumBy-small` | 4,550 (2,246–5,635) | 4,571 | 137 (106–167) | 68.8 (46.7–80.8) | 62.8 (32.7–69.2) | 33× | 66× | 72× |
| `es-toolkit/partition` | 85.7 (58.8–115) | 82.7 | 17.5 (12.6–20.3) | 13.5 (8.5–14.2) | 2.5 (1.6–2.9) | 4.9× | 6.3× | 35× |
| `es-toolkit/orderBy` | 14,390 (9,290–21,633) | 14,471 | 585 (489–681) | 715 (690–1,338) | 29.0 (28.5–54.5) | 25× | 20× | 497× |
| `es-toolkit/sortBy` | 146,190 (143,333–254,545) | 143,831 | 6,497 (4,829–11,224) | 8,132 (5,747–11,692) | 1,276 (1,039–1,505) | 23× | 18× | 115× |
| `es-toolkit/countBy` | 88.5 (52.5–106) | 96.5 | 24.0 (12.3–26.0) | 39.0 (22.7–50.2) | 34.0 (26.0–51.4) | 3.7× | 2.3× | 2.6× |
| `es-toolkit/keyBy+difference` | 2,042 (1,226–2,952) | 1,914 | 106 (63.3–116) | 113 (63.0–148) | 74.1 (51.6–111) | 19× | 18× | 28× |
| `es-toolkit/intersection` | 23.2 (16.1–39.8) | 22.1 | 78.4 (50.9–97.2) | 82.8 (49.6–120) | 37.8 (27.7–61.6) | 0.3× | 0.3× | – |
| `es-toolkit/total` | 246,923 (173,333–344,000) | 230,696 | 13,474 (5,732–14,099) | 9,678 (5,414–14,640) | 2,229 (1,679–2,968) | 18× | 26× | 111× |

20 of 21 stages return the same output on all engines. `app/total` throws on
Smelt (bug 1) and has no time.

## Typed and erased calls

Counts are from the generated `smelt-typedness.json`, per source file.

| Functions the app calls | Binding in the generated Rust |
| --- | --- |
| remeda: all 11 (`uniqueBy`, `partition`, `indexBy`, `sumBy`, `groupBy`, `sortBy`, `difference`, `pipe`, `entries`, `map`, `take`, and the data-last forms) | erased `fn(SmeltList<SmeltUnknown>)`; `sales.ts` has 53 of 118 values and 15 of 24 calls erased |
| es-toolkit `uniqBy`, `groupBy`, `sumBy`, `partition`, `countBy`, `keyBy`, `difference`, `intersection` | typed generic body, 0 erased values |
| es-toolkit `orderBy`, `sortBy` | erased, 16 of 30 values |

`reached.py` walks the generated Rust from `run_stage` through every function it
mentions. The walk is static, so it can include a branch no input takes. Leaving out
`explicit-any`, it finds 160 avoidable records in 44 functions for remeda (of 1,274 in
the crate) and 35 in 25 functions for es-toolkit (of 387). It prints file, line,
reason and detail of each.

## Bugs

**1. One name exported by two packages binds to the wrong package.** With both
libraries in one crate, the calls in `sales.ts` to remeda's `sumBy`, `groupBy`,
`partition`, `sortBy`, `difference` and `take` reach es-toolkit's functions, and the app
throws `value is not a function`. Minimal case, wrong in 10 of 10 builds:

```ts
// liba/src/pick.ts   export function pick(v: number[]): string { return "a:" + v.length; }
// liba/src/index.ts  export * from "./pick.ts";
// libb/src/pick.ts   export function pick(v: number[]): string { return "b:" + v.length; }
// libb/src/index.ts  export { pick } from "./pick.ts";
// two.ts   import { pick } from "libb"; export const two = (): string => pick([1, 2]);
// one.ts   import { pick } from "liba"; export const one = (): string => pick([1]);
// main.ts  import { two } from "./two.ts"; import { one } from "./one.ts";
console.log(one(), two()); // Node: a:1 b:2   Smelt: b:1 b:2
```

With `export { pick } from` in both packages the result changes from build to build
(6 of 12 wrong). `resolved_module_export_keys` (`crates/smelt-frontend-ts/src/lowering/module_init/module_exports.rs:259`)
does not know what a bare specifier resolved to, and `export *` publishes no exports
(`reexports.rs:104`). `alias_imported_item` (`module_exports.rs:309`) then falls back to
the crate-wide name table, which `visible_items` (`construction.rs:153`) fills by
iterating a hash map. Rule: an import binds through the module its specifier resolved
to, and never through a bare name.

**2. A missing key read from a library's record throws.** remeda's `indexBy` returns an
erased record; a name bound to a read of it takes the checker's type `Product`, which
omits `undefined`, so the read converts first and the test folds to `false`.

```ts
const bySku = indexBy(products, product => product.sku);
const product = bySku["missing"];
if (product === undefined) return -1; // Node: -1   Smelt: expected Product, got undefined
```

`checker_typed_erased_binding` (`stmt/destructuring.rs:747`). Rule: a computed read of a
record stays optional whatever the checker says. `priceOrders` has this code and passes
only because item 2 below leaves `Product` unresolved there.

## Worklist

Shares are from `perf record` (user CPU clock, 999 Hz) on a build with line tables.
Frontend paths are under `crates/smelt-frontend-ts/src/lowering/`. "Effect" is
measured only where it says so. The corpora a fix would change are estimates.

| # | Root cause and rule | Stages | Corpora |
| ---: | --- | --- | --- |
| 1 | **remeda calls never reach a typed body.** Erasing the arguments, rebuilding the result and dropping the erased copies is about 90% of `sumBy`, `partition` and `groupBy`. (a) Facts about overloads stop at `export *` and bare specifiers, the cause of bug 1. (b) `type_params_inferable_from_values` (`decls/overload_bodies.rs:177`) rejects a type parameter found only in a callback's result, which drops `groupBy`, `indexBy` and `map`; es-toolkit's same signature is already emitted as `F: Fn(&T) -> K`. (c) `settled_overload_body` (`:135`) drops a body that forwards to an erased helper: `uniqueBy`, `partition`, `difference`. (d) Overloads with a rest parameter (`sortBy`) never fit (`:284`), and `pipe` fails at `functions[index]` on a tuple (`ty/annotations/type_queries.rs:491`). Erasure. | all remeda | remeda, other overloaded libraries |
| 2 | **A statement `import type` leaves the interface unresolved.** `visit_manifest_source` (`crates/smelt-transpiler/src/manifest.rs:736`) orders modules by value imports only, so the importer is lowered before the module that declares the type. Field reads become `by-name` erasure, and object literals and loops over a record's list are rebuilt as erased objects. Rule: type imports order modules too, and are the first edge cut in a cycle. Effect, measured on a copy with plain `import`: avoidable records outside the libraries fall from 59 to 10 (remeda half) and 51 to 8 (es-toolkit half); `es-toolkit/sumBy` runs 5× faster, `partition` 3×. Needs bug 2 fixed first: the remeda half then throws. Erasure. | app code everywhere | every corpus that uses `import type` |
| 3 | **A callback inside an erased value rebuilds the record on every call.** `sortBy(sales, [sale => …])` builds a new `Sale` from the erased object per comparison: 64% of `remeda/sortBy`, 62% of `remeda/pipe`, 40% of `es-toolkit/sortBy`, in `__smelt_from_unknown_record_N`, emitted by `crates/smelt-codegen-rust/src/emitter/coercion/record_adapter.rs:964`. Rule: an erased copy of a record keeps its typed origin until it is written, as functions and shared records already do. Erasure. | sorts, pipe, `uniqueBy`, `partition` | all |
| 4 | **`Array<((item: T) => unknown) \| keyof T>` erases the whole sort.** `type_param_refusal` (`crates/smelt-codegen-rust/src/generic_lifting.rs:864`): "a callback position the renderer cannot express". A field criterion is then a string lookup per comparison (42% of `orderBy`). Rule: lower a `keyof T` or selector union to an enum of typed selectors. The two sorts are about 80% of `es-toolkit/total`. Erasure. | `orderBy`, `sortBy` | es-toolkit |
| 5 | **Inserting a numeric key out of order rebuilds the key index**, so grouping by customer id is quadratic. 78% of `es-toolkit/groupBy` is `SmeltFieldStore::reindex` (`crates/smelt-runtime/src/runtime/field_store.rs:294`), called by `insert`. Effect, measured by shifting positions in the generated crate: 21.2 ms to 6.9 ms. Runtime data structure. | `groupBy` | none in output, the runtime text in all |
| 6 | **One linked list slows every list.** After any typed list is viewed as `unknown[]`, each `len` and element read does a hash lookup: 73% of `es-toolkit/sumBy`, 63% of `partition` (`smelt_list_sync`, `crates/smelt-runtime/src/runtime/live_container.rs:363`). Here the benchmark's own generator creates the link, because of item 2. Rule: keep the link state on the list. Runtime check. | all typed list loops | all that link lists |
| 7 | **Callbacks take records by value.** `sale => sale.revenueCents` becomes `Fn(Sale)` and its adapter clones the record per element (`spent_by`, `sales_by_customer`; `crates/smelt-codegen-rust/src/emitter/coercion/function_adapter.rs:1058`). Rule: borrow a parameter that is only read. Cloning. | typed es-toolkit stages | all |

Item 5 and the link lookup of item 6 are not erasure: their callers are typed
generic Rust. `uniqBy` and `intersection` show what a typed binding already gives:
no measurable difference from Bun, and 3× less CPU time.

## Not checked

- `app/total` has no Smelt time, and no combined effect of these fixes is measured.
- Effects of items 1, 3, 4 and 7 are profile shares, not trials.
- Memory, startup, other input sizes and LTO builds were not measured.
- CI does not build this benchmark, like its siblings in this directory.
