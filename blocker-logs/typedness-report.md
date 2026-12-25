# Typedness report: methodology

Design adapted from Bun's `--aot` (oven-sh/bun#45631),
`test/aot/typedness/run-typedness.ts` and `typedness.ts`, where each program
has one recorded line ("N layouts, G given, O open, places X of Y, reads A of
B") and may never become less typed than it.

## What is measured

`smelt typedness-report` (and the `smelt-typedness.json` sidecar `smelt build`
writes next to the generated `src/`) measures **optimized MIR**, the input codegen
reads, per source file:

| Kind | Counted |
| --- | --- |
| values | every local of every function and closure: parameters, bindings, temporaries |
| reads | every assignment of a property/element read: `Use` of a field/index place, `OptionalField`, `OptionalIndex`, `ListIndex`, `TupleIndex`, `DictGet`; classified by the type of the local it lands in. A declaration and a later assignment to the local count alike (since 2026-12-24) |
| calls | every `Call` terminator and every `ClosureCall`/`ClosureCallSpread` statement (lowering picks between the two by context: inside a guarded `try` a closure call is a terminator); classified by its result type and, for a call through a value, by the callee value's type (the worse wins). Statements counted since round 6 of TS7 parity phase 2, and those that assign a local declared earlier since 2026-12-24 |

Each entry is:

- **concrete** — its Rust type has no erased part;
- **generic** — it mentions a type parameter the Rust output carries as a real
  generic, with no erased part;
- **erased** — its Rust type mentions `SmeltUnknown` or `SmeltErasedFunction`
  anywhere (so `SmeltList<SmeltUnknown>` is erased: conservative, the metric can
  only under-state typedness).

Typed share = (concrete + generic) / total, per kind.

## Same predicates as codegen

The type of each entry is rendered with `FunctionEmitter::type_text` in an
emitter for its function, after the crate-wide generic decision
(`EmitContext::decide_generics`) is applied exactly as `emit` applies
it. Union concreteness, erased type parameters, unresolved classes, `never`,
Bun's `int32` (`Type::FixedInt` renders `i32`, concrete) and strict JSON decode
targets (concrete records) are therefore decided by the code that decides them
for the generated crate. Closures are rendered in their owning function's
emitter because their bodies are emitted inside it.

## Inputs

- sidecar `.json`, or a directory holding `smelt-typedness.json` (directly or as
  the parent of a `src/` root): every file is a program;
- a manifest (any `.toml`, e.g. `Smelt.toml` or `Smelt-routers.toml`): lowered
  in-process, every source file is a program;
- `.ts`/`.mts`/`.cts`/`.py`: lowered in-process with its local imports; the
  whole crate is one program named by the path as given (how the examples
  corpus is measured without a Rust build).

Any other extension, and any input that fails to lower, stops the report with
an error naming the input. Earlier versions recorded such a program as `null`
and exited 0, so a new example that never lowered entered the baseline
unjudged.

## Which implementation a call enters

The calls row classifies a call by its result. `const n: number = total(xs)`
is a concrete call whether `total` is `fn(SmeltList<f64>) -> f64` or
`fn(SmeltUnknown) -> SmeltUnknown` with the answer converted back, so the row
cannot show that an implementation was erased or became typed again.

`smelt typedness-report --call-attribution <manifest or source>` explains the
same calls instead of counting them. It judges nothing and takes no baseline;
the default report, the sidecar and the baselines do not change with it.

For each call it gives the source position, the body it is in, how MIR spells
it, the argument and result types, the class the calls row counts it under, and
what it enters:

| It enters | Meaning |
| --- | --- |
| concrete, generic | an implementation whose signature has no erased part at this call |
| erased instance | a typed generic definition entered with an erased type argument |
| erased | a definition whose own signature is erased |
| runtime | a builtin or runtime operation of Smelt |
| not known | a function value whose definition was not found (a parameter, a field). This says nothing about how typed it is; the type of the value called is given |

An erased one comes with the first reason and the stage that decided it:
`frontend` (erased before MIR), `lift-gate` (the type parameter cannot be a Rust
generic), `body-use` (a use in the body needs the erased value),
`forwarding` (a caller does not lift the bounded parameter it forwards),
`type-rendering` (no typed Rust spelling) or `call-site` (this call's type
arguments).

- **Same calls**: both reports walk one enumeration
  (`crates/smelt-codegen-rust/src/emitter/call_sites.rs`), and the breakdown
  stops with an error if a file's calls do not add up to its counts. Calls the
  counts leave out (a union's or optional's method, a construction through a
  value) are listed apart.
- **Only final decisions**: it reads settled MIR and the final generic decision,
  so a round of the decision that was not kept leaves no trace.
- **Sections**: `application`, `library` and `test`, divided by `--group`. A
  manifest that takes in packages separates its own code (`application`) from
  theirs (`library`).
- **Sidecars** hold totals only and are shown as totals.
- `--function NAME` lists the calls a function makes and the calls entering it.
  `--format json` writes every call.

```sh
smelt typedness-report Smelt.toml --call-attribution --group 'compat=src/compat/**'
smelt typedness-report Smelt.toml --call-attribution --function pipe
```

Do not use the number of calls entering an erased implementation as a count of
erased results: the two overlap and neither contains the other.

## Ratchet

A program is no less typed than its record when, for values, reads and calls,
`erased(now) <= erased(then)`. The total is judged the same way. New programs
are not judged; a baseline program that is no longer measured is a regression
until it is named with `--retire-program`.
`--fail-on-regression` exits 1 listing each program and kind whose erased count
rose. `--update-baseline` rewrites the baseline taking only records that are no
less typed (Bun's `AOT_PROGRAMS_UPDATE=1`); a program no longer measured keeps
its record until it is retired. The typed share `(concrete+generic)/total` is still reported per kind and
in the change table, as information.

### Why the share no longer judges

- **Old requirement** (Bun's `isNoLessTyped`, used until the let-temp elision
  pass): `erased(now) <= erased(then)` **and**
  `typed(now) * total(then) >= typed(then) * total(now)`.
- **New requirement**: `erased(now) <= erased(then)` only.
- **Evidence**: counts are per MIR entry. MIR lowered every `let x = e` as
  `%t = e; %x = move %t`, so each binding was counted twice. The let-temp
  elision pass (`crates/smelt-mir/src/opt/let_temp_elision.rs`) removes the
  redundant temp; on es-toolkit this lowered the typed share of 115 files while
  no file's erased count rose. The generated Rust lost only a
  `let _smelt_tmp_N = ...;` per binding, its types unchanged. Under the old
  rule that improvement could not be snapshotted, and two records had already
  needed hand edits for the same reason (`ts7-parity-phase2-round2-hono.md`).
- **Why the guarantee is preserved**: the north star asks for as few erased
  values as possible. A value, read or call that loses its type is classified
  erased, so any type loss still raises an erased count and still blocks. What
  the share additionally blocked was only the removal of typed entries, which is
  not a typing regression.

### Corrected expectation: dynamic `+` (2026-11-09)

`--update-baseline` never takes a record whose erased count rose, so this
correction was applied to exactly seven es-toolkit records and the total by
hand, in the commit that changed the lowering, under the verification-contract
rule for a wrong expectation.

- **Old requirement**: `x + y` with an `any` operand and no definite string
  side was typed `number` (the erased-numeric rule), so those values counted as
  concrete.
- **Source evidence**: JavaScript `+` applies `ApplyStringOrNumericBinaryOperator`
  to the run-time values: `(u as any) + 5` is `"t5"` for `u = "t"` and `7` for
  `u = 2`. The `number` typing printed `NaN` for the first. No concrete type,
  union or generic can hold the result, which is a string or a number depending
  on the value, so it is the erased carrier
  (`crates/smelt-transpiler/tests/cli/dynamic_semantics_cli_tests.rs`,
  `dynamic_addition_follows_javascript`).
- **New requirement**: only a genuinely dynamic `+` is erased. A definite
  string side keeps the typed concatenation, two numeric sides the typed
  addition, and a sum the TS7 checker types as `number`, `bigint` or `string` keeps
  that type even when Smelt erased an operand (es-toolkit's
  `end = array.length` parameter).
- **Accepted records** (values erased, before -> after): `combinations.ts`
  10 -> 11 (`indices[j - 1] + 1` over `Array(r)`, an `any[]`), `compat/array/find.ts`
  24 -> 25 (`source.length + fromIndex` with `source: Record<any, any>`),
  `memoize.spec.ts` 55 -> 57 (`a + this.b + this.c` on an untyped `this`),
  `partial.spec.ts` and `partialRight.spec.ts` 115 -> 117 (`a + b + c` with
  `any` parameters), `cloneDeepWith.spec.ts` 95 -> 97 (`v + 1` over an `any`
  array), `mergeWith.spec.ts` 83 -> 84 (`objValue.x + srcValue.x` on `any`);
  total 7964 -> 7975. Every one has an `any` operand whose value decides the
  operation. The examples corpus is unchanged.
- **Why the guarantee is preserved**: these values were not losing a type they
  had: the `number` was wrong for the values the source admits. Any other rise
  still blocks.

### Corrected expectation: object-literal `function` values (2026-11-27)

`--update-baseline` refused the rise, so this correction was applied by hand to
one es-toolkit record and the total, in the commit that changed the lowering
(#534), under the verification-contract rule for a wrong expectation.

- **Old requirement**: a zero-parameter `function` property value whose body is
  a single `return v;` (`{ k: function () { return v; } }`) was collapsed into
  the field value `v`, as if it were a `get` accessor. Its body ran once, while
  the literal was built.
- **Source evidence**: in JavaScript only a `get` accessor runs on the read; a
  `function` value is a function the property holds, so `typeof o.k` is
  `"function"` and the body runs on each `o.k()`. The collapse made
  `{ k: function () { return 1 } }` throw "value is not a function" on `o.k()`,
  and with an explicit `this:` parameter it ran the body inline and kept a no-op
  (node-parity fixture `object_literal_function_values`).
- **New requirement**: the property value always lowers through
  `function_expression_value`, the path the method shorthand takes: reading it
  yields a function, each call runs the body with the object as `this`, and the
  field keeps its contextual function type.
- **Accepted record** (values erased, before -> after):
  `src/predicate/isEqualWith.spec.ts` 405 -> 407; total 6924 -> 6926. The only
  changed source is `let primitive: any; const object = { toString: function ()
  { return primitive; } };` (lines 751-756 at the pinned ref): the function now
  exists as a value, and it and its body's result are typed by the declared
  `any` (`Rc<dyn Fn() -> SmeltUnknown>`). Concrete values stay 1027. Before,
  the field held the `any` itself, which was already erased. No other es-toolkit
  file changes its generated Rust (besides union numbering); the examples corpus
  and the other five pinned corpora are unchanged. The frontend's erasure sidecar
  records that return as `missing-annotation`, because the shared
  function-expression path declines the checker's `any`
  (`checker_function_return_type`); the value it erases is the source `any`.
- **Why the guarantee is preserved**: no value lost a type it had. The two new
  erased values exist because the function the source wrote now exists, and
  their type is the source's `any`, a real dynamic boundary. The es-toolkit
  SmeltUnknown avoidable count fell (12391 -> 12379). Any other rise still blocks.

### Corrected expectation: an exported constant of erased type is its value (2026-12-18)

`--update-baseline` refused the rise, so this correction was applied by hand to one es-toolkit
record and the total, in the commit that changed the lowering (#678). The project owner accepted
the rise on 2026-12-18.

- **Old requirement**: an exported constant whose initializer Smelt types as erased got no module
  slot, and each importer read a stand-in evaluated in its place.
- **Source evidence**: es-toolkit's `src/_internal/globalThis.ts` exports a constant declared
  `typeof globalThis`, built by `||` over the host's global names and an immediately called
  function. Smelt does not model `typeof globalThis`, so the source's own type for it is erased. The
  stand-in printed `function` for `typeof Host` where Node prints `object`, and `Host ===
  globalThis` was `false` (fixture `import-binding/erased-host`, test
  `an_erased_exported_constant_is_its_real_value`).
- **New requirement**: the constant is one slot, set where its declaration runs, and every importer
  reads that value. Its type is the one the source gives it.
- **Accepted record** (values erased, before -> after): `src/_internal/globalThis.ts` 0 -> 1.
  The new value is the slot the module body sets (`RefCell<SmeltUnknown>`). The es-toolkit total
  still fell (6542 -> 6541) with the rest of #678. The SmeltUnknown counts carry the same slot
  (recorded in `smelt-unknown-report.md`). No other program's record rose in hono, es-toolkit
  or remeda.
- **Why the guarantee is preserved**: no value lost a type it had: the stand-in that the importer
  read before was not the value at all. Any other rise still blocks.

### Corrected expectation: an exported binding is created once (2026-12-18)

`--update-baseline` refused the rise, so this correction was applied by hand to one es-toolkit
record, one remeda record and the es-toolkit total, in the commit that changed the lowering. The
project owner accepted both rises on 2026-12-18.

- **Old requirement**: an importer of an exported constant whose initializer runs code
  (`export const args = toArgs([1, 2, 3])`) evaluated the initializer again in its own place, so
  the effects ran once per reader and the erased call was counted in each importer.
- **Source evidence**: an ES module evaluates each declaration once and every importer reads that
  binding (fixtures `import-binding/exported-once`, `exported-once-any`, `exported-awaited`,
  `exported-in-changing`, each compared with Node).
- **New requirement**: the binding is one slot, set where its declaration runs, and every reader
  reads it. The erased value now belongs to the declaring module.
- **Accepted records** (erased, before -> after): es-toolkit `src/compat/_internal/args.ts` values
  0 -> 1 and calls 0 -> 1 (the `toArgs` result, an `arguments` object, in its slot), total values
  6541 -> 6542; remeda `packages/remeda/test/typesDataProvider.ts` values 3 -> 5 (the locals of
  `Object.values(TYPES_DATA_PROVIDER)`, counted before in its first reader). In exchange
  es-toolkit's `isEqualWith.spec.ts` calls 9 -> 5, `isFunction.spec.ts` and `isSymbol.spec.ts`
  calls 1 -> 0 (total calls 1055 -> 1050), and remeda's `src/isArray.test.ts` values 10 -> 8. No
  other record rose in hono, es-toolkit or remeda.
- **Why the guarantee is preserved**: no value lost a type it had. The same erased values moved to
  the module that makes them, and the copies each importer made are gone. Any other rise still
  blocks.

### Corrected expectation: `typeof x === "object"` keeps a type-parameter arm (2026-12-18)

`--update-baseline` refused the rise, so this correction was applied by hand to three es-toolkit
records and the total, in the commit that changed the lowering (#693). Lorenzo, the project owner,
accepted the three rises on 2026-12-18; typing these functions needs their `T` lifted to a Rust
generic, a separate project.

- **Old requirement**: a `typeof x === "object"` guard (an `if` or a `switch` arm) narrowed a union
  to the arms whose static kind is `"object"`, and dropped an arm of a type parameter.
- **Source evidence**: an unconstrained `T` (or `Partial<T>`) may be an array, a record or a class
  instance, and TypeScript keeps it in the object branch. Dropping it read
  `isPlainObject<T>([1, 2, 3])` at its record arm: remeda's `isPlainObject` answered `true` for an
  array, and `mergeDeep` merged arrays as records (6 remeda tests). It was hidden until #693, because
  the inverse of `data === null` on a union without a `null` arm re-asserted the whole union and
  overwrote the `typeof` narrowing. In es-toolkit's compat `dropRightWhile`, `findLastIndex` and
  `some`, the `case 'object'` arm read a `Partial<T>` predicate at the `[keyof T, unknown]` tuple
  type. Fixture `typeof_object_generic_arm` (Node parity; planting the old rule fails both its `if`
  and its `switch` lines).
- **New requirement**: the object branch keeps every arm that may answer `"object"`, including an
  erased arm and a type-parameter arm. A union with a type-parameter arm is stored erased, as
  everywhere else.
- **Accepted record** (values erased, before -> after): `src/compat/array/dropRightWhile.ts`
  29 -> 32, `src/compat/array/findLastIndex.ts` 43 -> 45, `src/compat/array/some.ts` 54 -> 56. The
  es-toolkit total still fell with the rest of #693 (values 6542 on main at #698 -> 6513; remeda
  6787 -> 6783). No other program's record rose in hono, es-toolkit or remeda.
- **Why the guarantee is preserved**: no value lost a type it had: the tuple type the predicate
  was read at was not its type. Any other rise still blocks.

### Assignments count like declarations (2026-12-24)

A change of what is counted, not a corrected expectation: no type changed.

- **Old requirement**: a statement's read or call counted only in `Statement::Assign`, the form of a
  declaration. `Statement::AssignPlace` to a local, the form of a later assignment, did not count.
- **Evidence**: which of the two MIR holds depends on where a declaration is placed. #897 turns
  `let req; req = create_request(..)` into `let req = create_request(..)`; eight erased calls of
  hono's `body.test.ts` then entered the count although their types were the same before.
- **New requirement**: both count (`Statement::assigned_local`). A value stored straight into a
  field or an entry still does not.
- **Accepted records** (erased, both numbers on main at 46b5331c6): es-toolkit
  `src/compat/array/reduce.ts` and `reduceRight.ts` calls 0 -> 1, `src/function/flow.ts` calls
  1 -> 2, `src/function/retry.ts` reads 2 -> 3; remeda `src/pipe.ts` calls 3 -> 4; hono
  `src/router/trie-router/node.test.ts` reads 396 -> 397, `src/utils/body.test.ts` calls 57 -> 65.
  The examples' and Python baselines hold no erased count that moves. The three library baselines
  were re-snapshotted whole at that commit, so records that main had already lowered are tightened
  too.
- **Why the guarantee is preserved**: the count only gains entries. The generated crates are
  byte-identical, and no count of any program falls.

| Baseline | Corpus | CI |
| --- | --- | --- |
| `typedness-baseline.json` | `examples/typescript/end-to-end/*/input.ts` | blocking |
| `typedness-baseline-es-toolkit.json` | es-toolkit build sidecar | blocking |
| `typedness-baseline-python.json` | `examples/python/end-to-end/*/input.py` and the Python parity fixtures, except the four that need definition-time specialization (`functools_basics`, `module_entry_and_definition_output`, `sweep_semantics`, `writes_through_module_globals`; in-process lowering does not run the host-Python guest) | blocking |
| `typedness-baseline-remeda.json` | remeda build sidecar | blocking |
| `typedness-baseline-hono.json` | hono build sidecar | blocking |

The sidecar names the files the manifest's `[sources] test-globs` selected, so the report also
totals library files and test files apart; `--group NAME=GLOB` divides each further, as in
[`smelt-unknown-report.md`](smelt-unknown-report.md#library-files-and-test-files). The ratchet
judges each file and the total, not those rows.

### Remeda re-snapshot when its gate became blocking (2026-12-17)

The remeda report was advisory until this date, and 36 program/kind records had risen on `main`
without anyone seeing it. This is not a corrected expectation: the records below are typing losses
that were accepted unreviewed, and the re-snapshot only fixes the level from which the gate blocks.

`--update-baseline` keeps each file's lowest record, so the old total (8,490 erased values) was a
sum of minima taken at different times. The measured total fell almost throughout: 10,953 (Oct 30),
10,156 (Nov 5), 9,770 (Nov 9), 8,774 now, the lowest measured so far.

Each rise was attributed by comparing `main`'s CI measurements before and after a merge. The
attribution is to the PR, not to a line in it. Counts are erased values unless marked; a figure in
brackets is the level right after the PR, where later work lowered it again.

| PR | Records that rose |
| --- | --- |
| #311 | `flat.ts` calls 5 -> 6; `intersection.ts` 15 -> 17, calls 2 -> 3; `take.ts` calls 3 -> 4 |
| #312 | `isNot.test.ts` calls 2 -> 4; `mergeAll.test.ts` 7 -> 9; `partialBind.ts` and `partialLastBind.ts` 8 -> 9; `purry.ts` 7 -> 8; `sortedIndexBy.test.ts` and `sortedLastIndexBy.test.ts` 50 -> 54 (67); `sumBy.ts` 13 -> 14; `toCamelCase.ts` reads 2 -> 4, calls 1 -> 3; `toTitleCase.ts` reads 1 -> 2, calls 1 -> 2; `funnel.test.ts` 90 -> 91 |
| #317 | `debounce.test.ts` 127 -> 177 (180); `funnel.remeda-debounce.test.ts` 163 -> 202 (216); `funnel.test.ts` 91 -> 239 (244) |
| #352 | `setPath.test.ts` 36 -> 38 |
| #354 | `addProp.test.ts` 10 -> 12; `conditional.ts` reads 5 -> 7; `internal/purryOrderRules.ts` reads 13 -> 14 |
| #442 | `firstBy.test.ts` 152 -> 154; `fromEntries.test.ts` 40 -> 45; `fromKeys.ts` 11 -> 13, reads 0 -> 2 |
| #478 | `sample.test.ts` 66 -> 67 |
| #487 | `test/typesDataProvider.ts` 0 -> 3 |
| #517 | `partialBind.test.ts` and `partialLastBind.test.ts` 0 -> 12, calls 0 -> 6; `randomBigInt.ts` 2 -> 3 |
| #521 | `randomInteger.test.ts` 14 -> 19 |
| #584 | `clone.ts` 37 -> 38 |
| #588 | `randomBigInt.ts` 3 -> 4 |

## Callback keys in the benchmark build

In the [record pipeline experiment](../benchmarks/pipeline/README.md), the
es-toolkit benchmark sidecar moved 12 values, one read and two calls from
erased to generic relative to `1916bb37e`. All changes were in `uniqBy` and
`unionBy`. Erased totals fell from 954 to 942 values, 155 to 154 reads and
116 to 114 calls. The full CI corpus includes callers outside the supported
key shapes. Its before and after sidecars were byte-identical.

## Inline record values in Map.set

For the [order event replay](../benchmarks/order_events/README.md), the
`orders.ts` projection at `dde00cc40` had 51 concrete and one erased value.
With contextual typing at insertion it has 51 concrete and zero erased
values. The erased temporary disappeared. All 20 reads and one call remain
concrete. Across the projection and its driver, erased values fell from two
to one. The pinned 744-file es-toolkit sidecar is byte-identical.

## Arguments a call extends

A literal passed where the callee returns that argument intersected with another type
(`Object.assign`, es-toolkit's `merge`, `mergeWith` and `toMerged`, all `T & S`) keeps the
dictionary instead of a struct, because the result may be the argument with keys added. es-toolkit's
`merge.spec.ts` (80 -> 87 erased values), `mergeWith.spec.ts` (77 -> 84) and `toMerged.spec.ts`
(81 -> 93 values, 11 -> 16 reads) became less typed. Re-measured on main after #690, the total went
from 6,492 to 6,513 erased values and from 935 to 940 erased reads. `findKey.spec.ts` (11 -> 10),
`omitBy.spec.ts` and `pickBy.spec.ts` (11 -> 9 values, 1 -> 0 calls) gained, from their empty
literals. The struct was unsound for a later read of the target. Lorenzo accepted these rises on
2026-12-19; typing the grown dictionary (an open record) is the follow-up that brings them back down. Remeda's `hasProp.test.ts`
(22 -> 24) is `Object.assign(Object.create(null) as Record<string, unknown>, { a: 1 })`: the
result is now the target, typed as the source declares it, where the target used to be cast to
the source's record type, which built a copy.
Remeda's two `funnel.lodash-debounce` tests gain one value each from an empty literal.

The follow-up types the grown dictionary as an open record wherever a record holds what the callee
writes: new keys go to its open shape, and no declared key changes type. `merge.spec.ts` goes from
87 to 85 erased values (total 6,513 -> 6,511). Other literals in the `merge`, `mergeWith` and
`toMerged` specs keep the dictionary: their merged sources give a declared key another type, which
no struct field holds. Typing them needs the field widened to the merged value types.

The merged record type closes the rest: a declared key a callee merges with a value of another
type is typed for both (`a: number[] | null`, nested records of both shapes' keys, optional for
`undefined`), and `toEqual` on two values of one object-literal record type compares them typed.
es-toolkit goes from 6,506 to 6,456 erased values and from 940 to 935 erased reads:
`merge.spec.ts` 85 -> 76, `mergeWith.spec.ts` 84 -> 77, `toMerged.spec.ts` 93 -> 75 values and
16 -> 11 reads, all at or below their pre-#691 counts (80, 77, 81/11); `clone.spec.ts` 60 -> 58,
`omitBy.spec.ts` and `pickBy.spec.ts` 9 -> 3, `pick.spec.ts` 8 -> 6. Remeda goes from 6,623 to
6,584 erased values: `setPath.test.ts` 34 -> 16, `evolve.test.ts` 78 -> 66, `mergeDeep.test.ts`
31 -> 27, `clone.test.ts` 129 -> 127, `swapProps.test.ts` 7 -> 5 and `hasProp.test.ts` 24 -> 23.
`hasProp.test.ts` stays one above its pre-#691 22: the 22 came from casting the target to the
source's record type, a copy that broke the result's identity. Hono is unchanged.

## Limits

- Counts are per MIR entry, not per source expression: an optimization that
  removes temporaries changes totals and shares; the ratchet judges only the
  erased count, which such an optimization can only keep or lower.
- The measurement does not compile the Rust; it predicts it with the emitter's
  own type rendering.
