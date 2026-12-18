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
