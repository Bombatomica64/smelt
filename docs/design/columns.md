# Lists of records stored as one array per field

Status: built, 31 December 2026. Decided by the project owner: automatic where the rule below holds, plus a mark in
the source.

A `SmeltList<Reading>` is one array of records. A loop that reads one field of a million records loads all of them.
Stored as *columns*, the list is one array for each field, and the loop loads only the field it reads.

## What it gives and costs

Written by hand with `soa-rs`, a record of 8 fields that never changes, ns per record:

| Records | Build, rows | Build, columns | Read one field, rows | Read one field, columns |
| --- | --- | --- | --- | --- |
| 10 | 12 | 23 | 0.48 | 0.40 |
| 1,000 | 10 | 12 | 0.79 | 0.78 |
| 30,000 | 10 | 17 | 0.82 | 0.81 |
| 1,000,000 | 47 | 52 | 1.80 | 0.84 |

So it costs time up to 30,000 records, and at a million it pays off after about 5 full loops.

What Smelt generates, a record of 8 fields, ns per record (minimum of 7 runs, interleaved):

| A million records | Rows | Columns |
| --- | --- | --- |
| Build | 335 | 312 |
| `sum += one.rain` | 1.75 | 0.88 |
| largest of one field, by index | 2.13 | 0.38 |
| count by one field | 1.88 | 0.75 |
| `reduce` over one field | 4.88 | 0.75 |

At 30,000 records the build takes 278 and 240 and the loops are equal or faster. Short lists are slower to build: 224
and 247 at 1,000 records, 189 and 194 at 10.

## The rule

A record type is stored as columns, in every list of it in the program, when all of this holds:

1. **No element is ever used whole.** Each use of an element reads fields of it: `xs[i].f`, a loop variable, a
   destructuring pattern, the parameter of a callback given to an array method. An element that is passed on, stored,
   returned, spread, compared, printed, erased or thrown keeps the type as rows.
2. **A record enters a list new**: made by a literal or a constructor for that list, and not named afterwards.
3. **The list itself stays typed**: it is never erased, viewed as a list of another type, or cloned as a value. It may
   be handed on, kept in a record, a class, a `Map` or a tuple, and be missing (`List | undefined`).
4. **It is worth it**: at least two loops read at most half of the fields. The mark replaces this condition, and only
   this one.

One type, one answer: a list of it that crosses a call has the same storage on both sides.

A record type is an interface, an object type or a class without type parameters and without a base or derived class.
A method of the class may do anything with its own object; calling it on an element uses the element whole.

The crate adds conditions of its own (`smelt-codegen-rust/src/columns.rs`): it is a program and not a library, nothing
that holds such a list becomes a value without a type, the cycle collector does not follow the list, and a Python list
holds only what its type says.

## Why it is safe

`proofs/src/Rows.antt` covers it. A name of an element is the element's position; the proof says when it still finds
its record, whatever happens to the list in between, and that each stored record is what JavaScript's object is. A
record is then split into its fields, which changes nothing that a read of a field can see. Writes to a field are
covered by the proof but are not part of the first version: a record that is written is a shared handle today.

## The mark

A word in the comment directly above the declaration, in both languages:

```ts
/** @columns */
interface Reading { station: number; rain: number; wind: number }
```

```python
# @columns
@dataclass
class Reading: ...
```

`@rows` is the opposite: never store this type as columns. It is a comment and not a decorator because TypeScript has
no decorator for an interface, and in Python a decorator is a function that the program would have to import, so it
would not run without Smelt.

Where `@columns` stands and the rule does not hold, the compiler says what prevents it and where, and keeps rows. The
program is accepted and means the same:

```
warning[columns]: src/main.ts:12:31: lists of `Whole` keep whole records: a record from a list is used whole here, not by its fields
```

## Where it goes

- The fact, conditions 1 to 4: a pass in `smelt-mir`, with the reason and the place of the first use that prevents it.
- The answer: a field of `RepresentationPlan`, since it changes how a list type is spelled.
- The runtime: `SmeltColumns<T>` over `soa-rs`, with the operations the rule allows and no others.
- The emitter: the spelling of the list type, and a field read of an element, which gives a reference.

## Tried and left

Rewriting the program instead, so that a list of records becomes a record of ordinary lists, needs no new runtime type.
Written by hand in TypeScript and compiled today, it is slower than rows in every loop that reads two or more fields
(a million records: 1.5 to 3.3 ns, and 4.8 to 9.0 ns): each list is borrowed and checked on its own, and nothing says
they have the same length. One list with one borrow and one length does not have that cost.
