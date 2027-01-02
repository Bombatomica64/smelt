# Packages from npm

A package that publishes JavaScript and declarations is compiled like the program's own code: the file Node would run,
with the types of its declarations. Nothing is downloaded, and only the test libraries Smelt has a model of (Vitest,
chai, fast-check) are known by name. A typed version named in `[packages.<name>]` goes before it, and so does a module
Smelt has itself.

```js
export function clamp(value, bounds) { return Math.min(value, bounds.end); }        // index.js
```
```ts
export declare function clamp(value: number, bounds: Bounds): number;               // index.d.ts
```
```rust
pub(crate) fn clamp(value: f64, bounds: &Bounds) -> f64
```

| Step | Where |
| --- | --- |
| The declared types are written into the JavaScript, each on its own line | `smelt-frontend-ts/src/published_types.rs` |
| What the program does not reach is blanked out | `smelt-frontend-ts/src/reached_code.rs` |
| The checker says which declared types the code contradicts or does not show | `smelt-ts-types/src/contradicted_types.rs` |
| Those places become untyped, and each call is checked | `smelt-frontend-ts/src/untyped_places.rs` |

## What is compiled

A function, class or constant is compiled when the program reaches it. The statements of every module the package loads
run as in Node, in Node's order, also those of a module nothing is used from. Only a statement known to do nothing, such
as a function declaration or a constant made of a literal, waits for something to name it. If a reached function uses
something Smelt lacks, the build stops with the message and its place, as in the program's own code.

A comment such as `/* @__PURE__ */` is not believed: Node runs the call.

## Where the types are

As in TypeScript, in this order:

1. what the `types` of the package's `exports` condition, or of its `package.json`, names; for a file inside the package
   the same path below that folder (`dist/lib/math.js`, `dist/types/lib/math.d.ts`);
2. the `.d.ts` beside the JavaScript;
3. `@types/<name>`.

A file with none is compiled untyped, and the build names it: `note: "geom" declares no types for index.js: what it gives
there is any`.

What no declaration names is `any`: a parameter of a function that is not exported, `let found = {}`.

## The declaration is a claim

Nobody checked the JavaScript against its `.d.ts`, so the code decides what happens:

- **A slot that is given something else** (`this.size = "3"` where `size: number` is declared) is untyped.
- **A result that the body does not show.** A primitive or a list that may be something else is checked at each call. A
  wrong one throws a `TypeError` that can be caught, where JavaScript goes on with the wrong value:
  `expected number, got a string`. A use that takes any value (`console.log(count())`, `===`, `typeof`) reads what
  JavaScript reads. See the claims in [`null-and-undefined.md`](null-and-undefined.md).
- **An object, a list or a map is the same object on both sides**, never a converted copy. Identity and writes stay. A
  wrong field is read by the rule for a value of type `any`.

Decided by the project owner on 2026-12-31.

## Not covered

- A class or a function declared with several overloads is called through them, but its body is untyped.
- The types of an unexported function do not follow from its calls.
- A package that ships its TypeScript, or names it in a source map, is still compiled from its JavaScript.
- Declarations bundled into one file for several JavaScript files type only the file the package's entry leads to.
- CommonJS: `exports.add = ..` declares no export, so an import of it does not check.
