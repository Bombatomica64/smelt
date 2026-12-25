# Optional fields that store their key presence (decision B1)

Status: implemented. Decision record: `docs/design/decisions-2026-11.md` §B.

## Problem

JavaScript tells `{}` from `{ type: undefined }`. A plain read cannot (`v.type` is `undefined` for both), but every
construct that looks at keys can: `'type' in v`, `Object.keys`/`entries`/`values`, a spread or a rest pattern,
`hasOwnProperty`/`Object.hasOwn`, `for…in`, and `JSON.stringify` with a replacer function (called once per own key).

Smelt stores an optional property `f?: T` as an `Option<T>`, the idiomatic port of `T | undefined`. `None` keeps the
value and drops the key, so the two objects above were the same value. That is why a union with an optional
discriminant (`{ type?: 'one' } | { type: 'two' }`) stayed erased: typing its arms as records made ts-pattern's
issue-#278 spec fail (`match(input).with({ type: undefined }, …)` must match `{ type: undefined }` and not `{}`).

## Representation

Only an optional field whose presence the program observes is stored differently, as a three-state enum from the
runtime (`crates/smelt-runtime/src/runtime/presence.rs`):

```rust
enum SmeltPresence<T> {
    Absent,                // the record has no such key
    Present(Option<T>),    // None: the key holds `undefined`
}
```

A required field that admits `undefined` (`f: T | undefined`) is a key every value has, so it is an `Option<T>` whose
`None` is a present `undefined`: `Object.keys`, `in`, a spread and `console.log` list it. A value the checker did not
check against the type can lack the key all the same (`{} as R`, `JSON.parse(text) as R`, a type predicate, `delete
r.f`); `TsTypeFacts::member_may_be_missing` finds the members such values reach, and they are treated as optional ones
from there on.

Every other optional field stays `Option<T>`. The field's value type does not change: HIR and MIR still type it
`T | undefined`, and every read sees an `Option<T>` place, so no operation on the value needs to know.

| Operation | Rust |
| --- | --- |
| read `r.f` | `*r.f.value()` (`&Option<T>`; absent and `undefined` read alike) |
| write `r.f = v` | `*r.f.value_mut() = v` (the key becomes present) |
| `delete r.f` | `r.f = SmeltPresence::Absent` |
| literal `{ f: v }` / `{}` | `SmeltPresence::Present(v)` / `SmeltPresence::Absent` |
| `'f' in r`, `Object.hasOwn(r, 'f')` | `r.f.is_present()` |
| erasure to `SmeltUnknown` | absent key omitted; `Present(None)` erases to the key holding `undefined` |
| recovery from `SmeltUnknown` | a key the object carries is `Present`, even when it holds `undefined` |
| typed spread `{ ...a, ...b }` | `b.f.clone().or(a.f.clone())` (the last source carrying the key wins) |
| a value from a plain `Option` (another record's `Option` field) | `SmeltPresence::from_option(v)`: `None` is absent; `Present(v)` when that field is required |
| `console.log(r)` | the key is printed (as `undefined` when empty) exactly when present |
| default (`Default`, an adapter that has no key) | `Absent` |

A field read is a place (`*r.f.value()`), so borrows, clones and in-place mutations of the value work unchanged.

## The whole-program fact

`smelt_mir::presence::observed_fields` runs once at the end of HIR→MIR lowering and stores the sorted
`(record, field)` pairs in `Mir::presence_fields`. Candidates are the optional fields (`f?: T`, or a required one that
admits `undefined` and that a value can lack: `MirField::optional`)
of object shapes (interfaces, type aliases, type literals). Class fields are never candidates: a class instance owns
every declared field.

Each observing construct is one MIR operation: `DictContainsKey` (`in`, `hasOwnProperty`, `Object.hasOwn`,
`Reflect.has`), `DictProjection` (`Object.keys`/`values`/`entries`/`Reflect.ownKeys`, `for…in`), `DictAssign`,
`DictUpdate`, `DictCopy`, `CallableObjectAssign` (spreads, rest patterns, `Object.assign`), `RecordSpread` (a typed
spread), `StructuredClone`, and `JsonStringify` with a replacer function. `JSON.stringify` without a replacer does
not observe presence: it omits an `undefined`-valued key, so both values print alike. The pass reads the static type
of the value each operation observes:

- a record, a union of records, or an optional of either: the observed records' optional fields are marked, the
  tested one for a literal key (`'type' in v`) or every one for an enumeration;
- an erased type (`unknown`, a type parameter, a dictionary): the operation observes whatever reaches it, so the
  optional fields (by the same key rule) of every record whose values reach an erased slot are marked, together with
  the records nested in them, which their erased form carries. A value reaches an erased slot when it is assigned to
  an erased local, passed to an erased parameter, returned at an erased return type, stored into an erased property
  of a record literal, or read by any other operation that involves an erased type (a push into an `unknown[]`).

This is how ts-pattern's spec holds: `match(input)` takes a type parameter, and its matcher tests `k in value` on an
erased value, so `Input`'s arms reach an erased slot and `type` keeps its presence.

The scan is flow-insensitive and over-approximates; a field it marks without need still behaves as JavaScript does,
only with the three-state storage.

## Narrowing by an optional discriminant

A union is discriminated when every object-literal arm has a literal-typed property and at least one has a required
one (`crates/smelt-frontend-ts/src/lowering/ty/annotations.rs`), so `{ type?: 'one' } | { type: 'two' }` keeps both
arms as records. Narrowing (`lowering/narrowing/member_guards.rs`, extending #553):

- `v.type === 'two'` keeps the arms admitting `'two'`;
- `v.type !== 'one'` (and the `else` of `=== 'one'`) no longer rules out an arm whose discriminant may be absent,
  since an absent field equals no literal;
- `v.type === undefined` keeps the arms whose field may read `undefined` (optional, admitting `undefined`, or not
  declared); `v.type !== undefined` keeps the arms that declare the field. Loose `==`/`!=` with `undefined` also
  match `null` and do not narrow.

## Limits

- Key order: a record lists its keys in declaration order. JavaScript lists them in insertion order, so a key written
  after construction (`w.mode = …` on `{ n: 5 }`) is last in Node and in its declared place here. Unchanged by B1.
- `console.log` and `util.inspect` are not observation sites; they print a presence field's key when present and an
  `Option` field's key only when it holds a value.
- A present `undefined` reaching a plain `Option` field (a spread into a record whose field is not observed) becomes
  absent there: that field's storage cannot hold the difference, and no construct observes it.
- A record that keeps a typed JSON decode's undeclared properties (`docs/json-entry-decoding.md`) lists them after its
  declared keys, with the same presence rule for the declared ones.

## Verification

- Node parity: `crates/smelt-transpiler/tests/fixtures/node-parity/optional_discriminant_presence.ts` (literals, writes,
  `delete`, spreads, `for…in`, `Object.keys`, `Object.hasOwn`, a dynamic-key matcher over an erased view, narrowing
  by `===`/`!==`/`=== undefined`), with a type-preservation check on the generated program.
- Acceptance: ts-pattern's pin holds at 437 passed / 1 failed with the issue-#278 suite typed.
