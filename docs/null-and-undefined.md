# `null` and `undefined` in generated Rust

Status: official rule, agreed with the project owner on 2026-12-17. It replaces the earlier preference (2026-10-27)
for one `Option<T>` wherever a type admits either value.

**`undefined` is `None`. It is kept apart from `null` only where the source type admits both.**

| TypeScript | Rust | `None` means |
| --- | --- | --- |
| `T \| undefined`, `x?: T` | `Option<T>` | `undefined` |
| `T \| null` | `Option<T>` | `null`; the compiler's type records which one (`smelt_hir::Absence`) |
| `T \| null \| undefined`, `x?: T \| null` | `Option<Option<T>>` | outer: `undefined`, inner: `null` |
| `record[key]`, key not proven present | `Option<T>` | the key is missing |
| `record[key]`, values may be `null` | `Option<Option<T>>` | outer: the key is missing, inner: a stored `null` |
| `undefined`, `void` (the whole type) | `()` | — |
| `null` (the whole type) | `JsNull` | — |
| `null \| undefined` | `Option<JsNull>` | `undefined` (`Some(JsNull)` is `null`) |

This is what a hand port writes: a lookup in a `HashMap<String, Option<T>>` already answers an `Option` around an
`Option`.

## Rules

- `undefined` is always the outer layer, so each type has one spelling (`smelt_hir::type_normalize`).
- A type that admits one of the two never gets the second layer.
- A type that is exactly `undefined` or exactly `null` is a unit type of its own: `()` and the runtime's `JsNull`.
  The two need different Rust types because the value carries no data, yet a program observes which one it holds
  (`console.log`, `String(x)`, `===`, `typeof`, `JSON.stringify`). A concrete site reads the answer from the static
  type. A generic body instantiated at either (`id(undefined)`, `constant(null)`, `[x]` for `x: T`) can only read it
  from the Rust type, through `SmeltInspect`, `IntoSmeltUnknown` and `SmeltFromUnknown` for `()` and `JsNull`.
  In HIR the bare type is `Type::None(Absence)`. The `null` literal is `Type::NULL`. `undefined`, `void`, a
  function that returns without a value, and Python's `None` are `Type::UNDEFINED`.
- A union with an erased arm (`object | string | null`) is the erased value, which holds `null` and `undefined`
  itself (`SmeltUnknown::Null`/`Undefined`). Its absent arms stay arms and never become optional layers.
- A union of two or more present arms with a bare `null` arm (`string | string[] | fn | null`) keeps that arm as an
  arm. Only an optional layer's `null` (`Option<T>` for `T | null` joined into a wider union) wraps the union in a
  layer. Absent arms come last, `null` before `undefined`, so the annotation and the normalizer give the same union
  one id.
- A record member typed `null` stays `null` (`{ foo: null }` is `SmeltRecord<JsString, JsNull>`).
- Narrowing removes exactly the absent values a test rules out. `x == null`, `x != null` and a truthiness test treat
  both; `x === null` and `x === undefined` treat only the value they name. The branch where `x == null` holds sees
  the absent values `x` admits: `null`, `undefined`, or `null | undefined` (`Option<JsNull>`), so a `null` there
  still prints and compares as `null`. An erased value read at `Option<JsNull>` is `None` only for
  `SmeltUnknown::Undefined`; `SmeltUnknown::Null` is `Some(JsNull)`.
- A function that returns without a value returns `undefined` in TypeScript and `None` in Python, also when its
  return type is erased (`SmeltUnknown::Undefined`, never the erased type's default `Null`).
- The specialization manifest (schema 2) records `null` and `undefined` as separate kinds (`StaticType::Null` /
  `Undefined`, `GraphValueKind::Null` / `Undefined`). A decorated static holding `undefined` stays `undefined`.
- An absent value the source type does not mention is never replaced by a default. Where JavaScript needs an object
  (`x.name`, `x()`, `[...x]`), the generated code throws a `TypeError`.

## Reading an absent value at a type without `undefined`

Status: decided by the project owner on 2026-12-18.

**Smelt refuses a program in which a read can find a module binding `undefined` at a place whose type does not
admit `undefined`.** It never puts a made-up value there (`NaN`, `0`, `""`, `{}`, `[]`). Where Smelt can give the
right behaviour (the value, a `ReferenceError`, or the `TypeError` JavaScript throws when it needs an object), it does
that instead, and refuses only where the only other choice would be a made-up value.

The reads it refuses are the ones the early-read analysis (`ModuleGraph::early_reads`) finds can run while the
binding is still `undefined`:

- a hoisted `var` read before its declaration runs;
- a top-level `let x: T;` read after its declaration and before the first top-level statement that assigns it
  (`x = v;`, not inside a condition or a function).

A function reads a binding when it is called, and the analysis counts it as called from the first place the module
body names it (calls it, passes it, stores it). The read is refused when its value goes to a parameter, a return
value or an assignment whose type has no `undefined` (`SmeltError::absent_read`, code `smelt::absent-read`). The
error points at the read, names the binding and where it is declared, and says that the read can run before the
binding is assigned.

```ts
function f(): number { return x; }
console.log(f());      // Node: undefined; Smelt used to print NaN
var x = 5;
```

```text
error[smelt::absent-read]: `x` (declared at line 3, column 5) can be read here before it is assigned: the read finds
`undefined`, which the type it is read at does not admit
```

```ts
let total: number;
function report(): number { return total; }
console.log(report()); // Node: undefined; Smelt used to print NaN
total = 3;
```

Not refused, because the read either cannot find `undefined` or is read at a type that admits it:

- `let x: number; x = 3;` and then a function that reads `x` is called;
- a function that reads `x` and is called only after `var x = 5` or `x = 3` has run;
- `function f(): number | undefined { return x; }`, and `console.log(x)`, `typeof x` or `x === undefined` inside a
  function called early: each prints or answers `undefined`, as Node does.

`crates/smelt-frontend-ts/src/tests/absent_read_tests.rs` tests the refusals, and
`crates/smelt-transpiler/tests/fixtures/node-parity/absent_read_near_misses.ts` checks the cases above against Node.

Still undecided or not covered:

- A class `static n: number;` with no initializer, read at `number` before anything assigns it, still prints `NaN`.
  Nothing yet tracks when a static field is first assigned, so refusing it would also refuse programs that assign it
  before any read.
- Reads past the end of an array or a string (see **Open**).
- `record[key]` that is not proven present is `V | undefined` ([#677](https://github.com/Bombatomica64/smelt/pull/677)).

## Why not something else

- **One `Option<T>` for both** gives wrong results without an error. A cache that stores `null` for "looked up, not
  found" repeats the lookup every time, because `cache[key] === undefined` becomes true. `{ a: null }` and `{}`
  serialize alike.
- **A three-state enum** (`Undefined`, `Null`, `Value`) carries the same information, loses the standard `Option`
  methods, and puts a Smelt-only type in the generated code.

## Status

- Declared types follow the rule. `crates/smelt-transpiler/tests/cli/null_undefined_cli_tests.rs` checks them
  against Node.
- Bare `undefined` and `null` values follow the rule at concrete and generic sites (2026-12-18).
  `crates/smelt-transpiler/tests/fixtures/node-parity/bare_undefined_values.ts` checks them against Node.
  Before this, both were `()` and a generic body printed and erased every bare absent value as `null`.
- Record reads and the `TypeError` follow it with [#677](https://github.com/Bombatomica64/smelt/pull/677), whose
  description lists the remaining differences from Node. On main before it, a missing key can throw at the read or
  become a default value.

## Open

- Reads past the end of an array or a string. They are undecided and need their own decision, because the answer
  affects the cost of every indexed loop.
- A type that admits both, where nothing in the program can tell them apart, could be one `Option<T>`. That needs a
  whole-program proof that includes printing, JSON and `typeof`.
