# Erasure reasons

Design adapted from Bun's `--aot` (oven-sh/bun#45631), `src/sema/aot_rules.rs`
and `docs/bundler/aot-adoption.mdx`.

When Smelt cannot carry a value's static type into Rust it gives the value
`Type::Unknown`, emitted as the tagged runtime value `SmeltUnknown`. Every place
that makes that decision now names **why**, at the decision, and records it
with the source span it was lowering:

- TypeScript frontend: `ModuleBuilder::erase(reason)` / `erase_at(reason, span, detail)`
  (`crates/smelt-frontend-ts/src/lowering/erasure.rs`). The span is the
  innermost type annotation, expression or statement being lowered (the
  *anchor*), or a finer span the site passes explicitly. A site that only
  compares against `unknown`, or rebuilds a type whose erasure was already
  decided upstream, uses `unknown_type()`, which records nothing.
- Python frontend: `erase(reason, span, detail)` in `lowering/type_helpers.rs`.
- Rust backend: `rust_type` records the five erasures only codegen decides
  (`crates/smelt-codegen-rust/src/emitter/backend_erasure.rs`). Their span is
  the owning function's body (the entry block), because `rust_type` renders a
  `TypeId`, not a local; the detail names the type parameter, class or union.

Records live in `smelt_hir::Crate::erasures` (frontends) and are returned by
`smelt_codegen_rust::emit_crate_with_modules_reporting` (backend).

## Reasons and classes

| Reason | Class | Decided where | Meaning |
| --- | --- | --- | --- |
| `source-unknown` | legitimate | TS annotations | the source says `unknown` |
| `explicit-any` | avoidable | TS annotations, `as any` | the author opted out with `any`; also the parameters of functions defined in an object literal cast `as any`, which callers reach only through `any` (`unchecked_params`); also an unannotated closure's return the checker infers as `any` from a body returning an `any` value (`checker_function_returns_any`); a module function's plain `x: any` parameter is an implicit type parameter where the body only passes it along, and is recorded (by the backend, detail `AnyN of f: ..`) only where it stays erased (`docs/design/any-as-generic.md`) |
| `unfilled-generic` | avoidable | TS generics | a type argument is unfilled or defaults to `any` |
| `type-level` | avoidable | TS annotations | conditional/indexed/mapped types, intersections with a member that is not a record, mixed-arity function unions Smelt does not evaluate |
| `unmodeled-type` | avoidable | TS | `symbol`, callable-object surfaces |
| `open-layout` | legitimate | TS annotations | `object`, `{}`, index signatures with open values (Bun's open-layout) |
| `missing-annotation` | avoidable | TS/Python | no annotation and failed inference (`[]`, `new Map()`, unannotated params/returns, `*args`); an unannotated callback with no contextual signature first takes the checker's inferred return when its body's own inference leaves it erased; a function of any kind that returns an object literal takes the record the checker infers (`lowering/inferred_results.rs`) |
| `untyped-builtin` | avoidable | TS stdlib | a builtin whose TS result type is precise but Smelt does not model yet |
| `external-type` | legitimate | TS stdlib | `JSON.parse`, `Response.json()`: data from outside the type system (Bun's external-type) |
| `untyped-package` | legitimate | TS imports | a value from a module Smelt has no types for (Bun's untyped-package) |
| `by-name` | avoidable | TS references | globals, `this`, `require`, members of unknown layout (Bun's by-name) |
| `dynamic-operator` | avoidable | TS operators | an operator that widens non-erased operands (mixed literals, `?:`, `||`, spread) |
| `runtime-narrowing` | legitimate | TS guards | the value is inspected through runtime narrowing (Bun's can-throw) |
| `test-harness` | legitimate | TS testing | `vi.fn()`, matchers: compared dynamically by the test runtime |
| `dynamic-metadata` | legitimate | Python/TS specialization | dynamic metadata the source language makes dynamic |
| `endless-instances` | legitimate | all frontends | a type parameter of a record or class that holds itself at a larger type argument each time (`interface Nest<T> { next?: Nest<T[]> }`), which has no finite set of Rust types |
| `erased-generic` | avoidable | codegen | a type parameter no Rust generic carries here; the detail names whose parameter it is and why it did not lift (see "Demotion reasons") |
| `erased-union` | avoidable | codegen | a union that is not a concrete generated union |
| `unresolved-class` | avoidable | codegen | a class type naming no lowered class |
| `never-value` | avoidable | codegen | `never` rendered as the tagged value |
| `unclassified` | avoidable | anywhere | a site with no reason yet (default `warn`) |

The class follows the `SmeltUnknown boundaries` policy: legitimate when the
**source** type is itself dynamic, avoidable when the source has a static shape
Smelt failed to carry. Unknown names in a stale sidecar count as avoidable.
`smelt_hir::erasure` tests pin the table (`reason_classes_follow_policy`).

### `type-level` on an indexed access a call evaluates

`T[K]` and `T[keyof T]` in the declared return of a function or an overload
signature are evaluated by each call that binds `T`
(`crates/smelt-frontend-ts/src/lowering/ty/deferred_index.rs`). Where the
record sits follows what is emitted erased:

- a function with a body is emitted with the access erased, so the record
  stays at its annotation, whether or not its calls evaluate;
- an overload signature emits nothing, so it has no record for such an access.
  The record is made at each call that selects the overload and cannot
  evaluate it (detail `indexed access not evaluable at this call`), and at an
  unannotated implementation that takes the overload's erased return (detail
  `indexed access in the overload return an implementation inherits`).

So an overload nothing calls contributes no `type-level` record for the
access, and a fall in this count is not by itself a gain in typed values: the
typedness report measures that.

## Demotion reasons (`erased-generic` detail)

An `erased-generic` record's detail says which function's type parameter was
erased and why (`emitter/backend_erasure.rs`, `erased_generic_detail`):

- `T of f: <reason>`: `f`'s own parameter. The reason is the first check of the
  lift gate it fails (`generic_lifting::type_param_refusal`, which mirrors
  `signature_type_params`): a call site passes an erased argument at a
  type-parameter position; a callback-only parameter is unpinned at a call
  site; a bounded parameter without a liftable bound trait; no inference
  source in the emitted signature; a callback position the renderer cannot
  express; a virtual slot or constructor. When the gate allows it, the reason
  is that of the first use in the body that needs the erased value
  (`type_param_uses::UseReason`): a member read, an inspection, a map key, a
  container copied into an erased value. `SMELT_GENERIC_DECISION_TRACE=1`
  prints the place of each one.
- `T of callee g: unbound at this caller`: a callee's parameter reaching this
  body unbound, named when exactly one static callee declares a parameter of
  that name.
- `T: a call site left the callee's parameter unpinned` (rendering a callee
  under call-site bindings), `T: in a closure of a function that does not lift
  it`, and `T: another function's parameter ..` for the rest.

Ranking a sidecar by the reason after the colon, and the `of callee` names by
count, gives the demotion report: which callees to make liftable first.
Records are deduplicated by span, reason and detail, so one function erasing
two callees' `T` keeps two records where it kept one before.

## Severities

`allow` (record only), `warn` (print `warning[erasure/<reason>]: file:line:col: message`),
`deny` (print `error[erasure/<reason>]` and fail). Defaults follow Bun's table:
everything `allow`, except `unclassified = "warn"`, which marks a Smelt gap.

```toml
[erasure]
default = "allow"
explicit-any = "warn"

[[erasure.scope]]
paths = ["src/core/**"]
missing-annotation = "deny"
```

CLI: `smelt build|check --erasure <reason>[:<glob>]=<level>` (repeatable, `all`
for every reason). Settings apply in order — reason defaults, manifest
`default`, manifest reasons, manifest scopes, CLI flags — and the last match
wins. `check` sees frontend reasons only (the backend runs in `build`).
`check --message-format json` adds `category: "erasure"` diagnostics with
`code: "erasure/<reason>"` and a `severity` field (`warning`/`error`); lowering
diagnostics omit `severity` as before.

## Sidecar and report

`smelt build` writes `<output>/smelt-erasure.json`: every record resolved to
`file` (manifest-relative), `line`, `column`, `reason`, `class`, `origin`
(`frontend`/`backend`), `detail`, `severity`, sorted and deduplicated, plus
per-reason totals; it is rewritten only when its bytes change. Its `files` field
lists every source file the build lowered, library files and test files
(`[sources] test-globs`) apart, so the report can divide the records by kind.
`smelt smelt-unknown-report` reads a sidecar beside (or inside) a scanned
directory, or one passed with `--erasure <path>`, and adds an "Avoidable erasure
by reason and source line" section (and an `erasure` object in JSON). The
report's own per-token classification of the generated Rust
(`blocker-logs/smelt-unknown-report.md`) is unchanged by the sidecar; the
section explains it, it does not replace it.

### A write through an already-erased receiver

`receiver.key = value` where the receiver's static type is already erased
(`this` erased by the receiver channel, a source `unknown`, an erased local) is
emitted as a dispatch on the receiver's runtime kind: `match &mut receiver {
SmeltUnknown::Object(smelt_map) => put, Array => named property, Function =>
function property, other => fresh object }`. The value written enters the
carrier there, because the receiver holds only carrier values. The report
classifies that dispatch and the value's conversion as a legitimate boundary,
the write-side twin of `smelt_get_unknown_field` (a read by name off an erased
receiver), with the marker `boundary::ERASED_PROPERTY_WRITE`.

The condition is that the receiver was erased upstream: the dispatch exists
only for an erased receiver, and the receiver's own erasure is classified where
it is declared (legitimate for `smelt_frame_this`, avoidable for an erased
local that could have been typed). A write to a typed receiver, `this` of a
class included, is a field assignment and never reaches the marker, so an
erased value stored into a typed field stays avoidable
(`erased_receiver_property_write_is_a_boundary` in
`crates/smelt-transpiler/src/unknown_report/tests.rs`).

## Limits

- A record means the decision was made; a speculative lowering whose result is
  discarded can still leave its record (over-reporting, never hiding).
- Backend records are attributed to the function, not the local.
- `check` cannot report backend reasons.
