# Typed field names

A field name used as a value keeps the record typed:

```ts
function orderRows<T>(rows: T[], key: keyof T): T[] { … rows[i][key] … }
orderRows(sales, "qty");
```

A developer who ports this by hand writes an enum for the names and a `match` for the read.
Smelt does the same. The rule is about `keyof T` and `item[key]`; no library is named.

## Why

Least CPU time in ms of 10 interleaved runs (Node: 5). The typed programs are the generated
ones, changed by hand as this design would write them. Each printed what Node prints.

| Program | Node | Before | Typed, `<` on erased values | `<` typed too |
|---|---:|---:|---:|---:|
| es-toolkit `orderBy`, 40 calls | 247 | 501 | 85 | 49 |
| own `sortRows<T>(rows, key: keyof T)` and `column` | 647 | 3744 | 499 | 255 |
| es-toolkit `sortBy` and `pick` | 717 | 8379 | 2369 | 1957 |
| own `groupByName` and `total`, one key from JSON | 237 | 5040 | 379 | 160 |

`compareValues` of es-toolkit takes `any`, so its sorts keep the erased `<`. The hand-made
version leaves out how it ranks `null`, so the real sorts are a little slower.

A read by a `match` on text instead of the enum took 294 ms against 101 for the first
program, and 2276 against 592 for the second (another, busier run).

## The steps

1. **Match on the enum.** *Built.* `item[key]` with an enum key is a `match` with one arm for
   each text of the enum and no other, for a read and for a write.
2. **`keyof T` is a noted set in an instance.** *Built.* HIR keeps `string`; the names stand beside it
   as a note of literal texts (`smelt_hir::literal_texts`), which the MIR makes an enum of
   (`smelt_mir::literal_variants`). Instances at two types share source positions, so a note
   names its body too. A list `["price", "id"]` becomes a list of the enum.
3. **When a function gets an instance.** *Built.* A generic function asks for one when its body
   reads or writes a `T` at a `keyof T`, also where its calls are typed without (`total<T>(rows:
   T[], key: keyof T): number`). A call asks for none where `T` is a dictionary: it has no fields.
4. **`T[K]`.** *Built.* The read has the type that the call's signature gives (`number` for `"qty"`),
   and matches only the fields of that type. That type is in the key of the instance already,
   so `K` need not be.
5. **Callbacks or names.** A parameter with `unknown` inside is instantiated at the type of
   the argument. With names only, the callback branch goes. With both, the list is an enum of
   a name or a callback with its real result. Where the body adds to the list there is no
   instance.

## What step 3 costs

Three functions called with two record types: 3 bodies became 7 at 10 calls and 8 at 100 and at
400. Where each of 400 calls has a record type of its own, there are 400 bodies, and the compiler
takes 4.45 s of CPU time instead of 2.90 (one run each).

Three libraries gain no body: es-toolkit, remeda and radash. Their functions that newly ask
(`pick`, `sortKeys` and the like) build an object key by key, and their bodies are refused. The
compiler executes 0.09 % more instructions for es-toolkit and 1.1 % more for radash.

A wider rule, any access to a `T` by a key that is not a number, asked for 18 more bodies in
es-toolkit and gained none, there or in the fixtures. It was left out.

A refused body leaves nothing in the program. Its types are not declared and do not count in the
numbers of generated names (`smelt-hir/src/tried_types.rs`), and a record without a name is named
by how its types are spelled.

## A key that names no field

`JSON.parse(text) as keyof Row` can be any text. JavaScript then reads `undefined` and a write
adds a property, and so must Smelt. Where a call of a generic function is not shown to give the
name of a field, it tests its key (`smelt-mir/src/lower/passes/tested_keys.rs`): the name of a
field of the type that the call reads goes to the typed body, any other text to the erased one.
A list of names is not tested item by item, because a later write may add another, so such a
call goes to the erased body.

An object made by an assertion can lack a field (`{} as { name: string }`), and that field is a
`string | undefined` although the call claims a `string`. Where the type of the key at a call
has the name of such a field, the call asks for no typed body and keeps the erased one.

The erased body answers a value without a type. Where its call was lowered for a number, a text
or a boolean, the answer is read as one. A value that type has no room for, `undefined` or one
of another type, throws a `TypeError`; Node goes on with the value.

In a function that is not generic there is one body, so the read and the write answer:

- A read gives `undefined` where its type has room for it. Where it has none it throws a
  `TypeError`; Node reads `undefined` there.
- A write is never dropped. The object keeps the value, also where its type has type
  parameters (`Pair<T>`). Only an object with a call signature (`{ (n: number): number; level:
  number }`) has no place for it, so the write throws a `TypeError`; Node adds the property.
- A write of a value that the named field cannot hold throws a `TypeError`; Node stores it.

## What does not change

- A getter under the key runs, and so does a setter. They are functions of the class, so a
  write compares the key with their names before the `match`
  (`smelt-mir/src/lower/keyed_accessors.rs`).
- A property with only a getter refuses the write.
- A sort calls its comparator in the same order.
- Where `T` is erased at the caller, or a record has an index signature or undeclared
  properties, the erased function stays.

## What stays erased

- `pick`: it starts from `{}` and adds one field at a time, and a struct cannot start empty.
- Keys from `Object.keys(row)` inside the function.
- The values inside `compareValues`, which takes `any`.

Python has names written in the source (`attrgetter("price")`, `getattr(x, "price")`) typed
already. `getattr(x, name)` with a variable is not supported.
