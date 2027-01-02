# Corpus libraries: the tests that still fail, and why

Every pinned library in `.github/workflows/ci.yml` runs its own test suite through
Smelt. This file lists each test that still fails at the pins, with its root cause,
split into two kinds:

- **Smelt gap**: valid, type-correct TypeScript whose generated Rust behaves
  differently from Node. These are bugs or unmodeled features, to be fixed by a
  general rule.
- **Outside the supported subset**: the test only passes in JavaScript because it
  puts a value its declared type cannot hold (`as any`, `as unknown as T`,
  `@ts-ignore`, `@ts-expect-error`, an index read past the end typed as the element
  type), or because it needs a host feature the target does not have (a browser
  environment, `node:vm`, V8 stack text). Policy: these stay unsupported; widening
  a typed parameter to `SmeltUnknown` to make them pass is forbidden
  (`docs/zero-avoidable-erasure.md`, "Adding an erasure").

The pins and README table carry the counts; this file carries the reasons.

## es-toolkit

| Test | Kind | Cause |
| --- | --- | --- |
| `at` should return undefined for non-integer indices | outside the subset | `result[i] = arr[index]` reads past the end (`index` is `Infinity`) into a `T[]`; the declared element type `string` cannot hold `undefined` (TypeScript's unchecked indexed access). |
| `zipObject` creates an object from two arrays of keys and values | outside the subset | `values[i]` past the end stored into `Record<P, V>` with `V = number`: same unchecked indexed access. |
| `zipWith` zips multiple arrays with the given combine function | outside the subset | `arr[i]` past the end passed to a combine callback whose parameter is `string`; expects the text `'undefined'`. Same family. |
| `isBrowser` should return true in browser environment | outside the subset | the spec runs under `@vitest-environment happy-dom` (a DOM `window`/`document`); the target is not a browser. |
| `isPlainObject` should return true for cross-realm plain objects | outside the subset | `runInNewContext('({})')` from `node:vm` evaluates source text in a new realm. |
| `set/filter` (×2), `set/keyBy`, `set/map` (×2), `map/filter`, `map/keyBy`: seven tests whose result holds objects | Smelt gap | `toEqual` on a `Set` or a `Map` compares the objects inside by identity; deep equality (`SmeltDeepEq`) has no rule for either collection. |
| `set/forEach` should work with various value types | Smelt gap | `new Set(['hello', 42, true, obj, arr])` takes its element type from the first element alone, so the other values are converted to text. |

Fixed since: `memoize` should work with an immutable cache implementation. A class
instance at a method-bearing interface slot converts to the interface's record with
its getters as live accessors and its methods bound to it, and an object literal built
as a map hands each value to the record field it lands in through that conversion
(`docs/design/record-identity.md` step 8).

Fixed in this round: `flatten` NaN depth and `mergeWith` `null` customizer result
(null/undefined joins, union recovery), `uniq([null, undefined])` (array literal of
both nullish values), `delay`/`timeout` clearing their timer through a
`vi.spyOn(globalThis, 'clearTimeout')` spy.

## hono

| Test | Kind | Cause |
| --- | --- | --- |
| `mount` Basic: should return responses from AnotherApp | outside the subset | the `/undefined` route returns `undefined as unknown as Response`; the declared return type `Response \| Promise<Response>` cannot hold `undefined`. |
| `mount` used as `app.use()` middleware: should fall through | outside the subset | same `undefined as unknown as Response`. |
| `mount` with fetch: should handle Env and ExecutionContext | outside the subset | passes strings for `waitUntil`/`passThroughOnException` under `@ts-ignore` where the `ExecutionContext` type declares functions. |
| `secure-headers` CSP nonce (×6) and combined modes (×3) | outside the subset | `headersToSet.push([.., value as string])` in `secure-headers.ts`, where `value` is a `string[]`: the asserted type `string` cannot hold it. |
| `secure-headers` Remove X-Powered-By | Smelt gap | the text of the response is not the one the handler gave; the cause is not known yet. |
| `prepared-router` empty init params, one static path | outside the subset | `(0, eval)(serializeInitParams(params))` evaluates source text. |
| `prepared-router` paths with params, wildcard, complex path | Smelt gap | `toEqual` on records that hold tuples with a `RegExp`; the cause is not known yet. |

Fixed in this round: pretty-json (×3, `||` over a nullable primitive union or an
erased value tested presence instead of truthiness), RegExpRouter (×4, a union of
record arms recovered every erased object into its first record arm).

## radash

All six failures are outside the subset (`blocker-logs/globals-suite-failures.md`
sections A, A2, A3, D): `boil` with `{} as any` for an array, `inRange` with
`null as any`, `omit` with `null as unknown as []`, `diff` with a `null` root cast to
`unknown[]`, and two `AggregateError` tests asserting V8 stack text
(`at fakeMicrotask`).

## ts-pattern

| Test | Kind | Cause |
| --- | --- | --- |
| `types` issue #73 should enforce the handler as the right type | outside the subset | the chain is written under `@ts-expect-error` (`.with(true, f)` with a handler of the wrong type) and asserts the runtime throw the mistyped handler causes. |

## remeda, date-fns

No failing tests.
