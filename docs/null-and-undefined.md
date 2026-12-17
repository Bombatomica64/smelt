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

This is what a hand port writes: a lookup in a `HashMap<String, Option<T>>` already answers an `Option` around an
`Option`.

## Rules

- `undefined` is always the outer layer, so each type has one spelling (`smelt_hir::type_normalize`).
- A type that admits one of the two never gets the second layer.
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
- Record reads and the `TypeError` follow it with [#677](https://github.com/Bombatomica64/smelt/pull/677), whose
  description lists the remaining differences from Node. On main before it, a missing key can throw at the read or
  become a default value.

## Open

- Reads past the end of an array or a string. They are undecided and need their own decision, because the answer
  affects the cost of every indexed loop.
- A type that admits both, where nothing in the program can tell them apart, could be one `Option<T>`. That needs a
  whole-program proof that includes printing, JSON and `typeof`.
