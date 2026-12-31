# Lists of records stored as one array per field

Status: design, 31 December 2026. Decided by the project owner: automatic where the rule below holds, plus a mark in
the source. The compiler does not have it yet.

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

## The rule

A record type is stored as columns, in every list of it in the program, when all of this holds:

1. **No element is ever used whole.** Each use of an element reads fields of it: `xs[i].f`, a loop variable, a
   destructuring pattern, the parameter of a callback given to an array method. An element that is passed on, stored,
   returned, spread, compared, printed, erased or thrown keeps the type as rows.
2. **A record enters a list new**: made by a literal or a constructor for that list, and not named afterwards.
3. **The list itself stays typed**: it is never erased, viewed as a list of another type, or cloned as a value.
4. **It is worth it**: at least two loops read at most half of the fields. The mark replaces this condition, and only
   this one.

One type, one answer: a list of it that crosses a call has the same storage on both sides.

## Why it is safe

`proofs/src/Rows.antt` covers it. A name of an element is the element's position; the proof says when it still finds
its record, whatever happens to the list in between, and that each stored record is what JavaScript's object is. A
record is then split into its fields, which changes nothing that a read of a field can see. Writes to a field are
covered by the proof but are not part of the first version: a record that is written is a shared handle today.

## The mark

In Python a decorator, `@columns`, on the class. In TypeScript a decorator cannot stand on an interface or a type
alias, so it is a tag in the comment above the declaration: `/** @columns */`. `@rows` is the opposite: never store
this type as columns. Where `@columns` stands and the rule does not hold, the compiler reports the use that
prevents it and keeps rows: the program is still accepted.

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
