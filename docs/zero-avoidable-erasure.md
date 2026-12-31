# Project goal: zero avoidable `SmeltUnknown`

Status: long-term goal, agreed with the project owner on 2026-12-17.

**Every value whose source type has a static shape keeps that shape in the generated Rust.** The tagged runtime
value `SmeltUnknown` (and its callable form `SmeltErasedFunction`) remains only where the source itself is
dynamic. This is the north star of the [`README.md`](../README.md) stated as a number that can reach zero.

## What counts

| Erasure | Counts towards zero? |
| --- | --- |
| A reason classed `avoidable` in [`erasure-reasons.md`](erasure-reasons.md), other than `explicit-any` | Yes. Every milestone needs these at zero. |
| `explicit-any`: the author wrote `any` | Yes, and it stays classed avoidable, but it does not block a milestone. |
| A reason classed `legitimate`: source `unknown`, `JSON.parse`, runtime narrowing, open layouts | No. A hand-written port would hold a dynamic value there too. |

An `any` that is only passed along already becomes a generic
([`design/any-as-generic.md`](design/any-as-generic.md)). An `any` the code inspects is dynamic by its author's
choice, and forcing it to zero would mean guessing a type.

The goal is met by better lowering, never by moving a reason or a generated line from avoidable to legitimate.
Reclassifying needs the project owner's decision.

## Adding an erasure

`SmeltUnknown` is for real dynamic boundaries: source `unknown`, erased interop, JSON and plugin values, values
narrowed at run time. It is never a way to make generated Rust compile, reconcile union arms, or skip flow narrowing
or a typed adapter. A source `unknown` that is only type-level plumbing keeps its concrete or generic shape.

A change that introduces or widens one names the boundary in a comment, adds a regression test showing that concrete
types, unions or scoped generics cannot represent the value, and reports any net increase in its pull request.
Conversions are explicit adapters (`IntoSmeltUnknown`, checked casts, guards).

## How it is measured

- **Erasure records by reason** (`smelt-erasure.json`, one record per decision) decide whether a milestone is
  met, because they are the only measure that tells `explicit-any` from the rest.
- **Avoidable occurrences** ([`smelt-unknown-report.md`](../blocker-logs/smelt-unknown-report.md)) and **erased
  values, reads and calls** ([`typedness-report.md`](../blocker-logs/typedness-report.md)) are the ratchets.
  They may only fall.
- Library code and test code are counted separately: both reports have a row for each, and a test file is one the
  manifest's `test-globs` select. Users ship library code, so it comes first. `--group NAME=GLOB` separates a part of
  a library, as CI does for es-toolkit's `compat/`.

## Milestones

1. **Typed apps.** A strict TypeScript app that calls remeda and es-toolkit on its own record types has no
   avoidable erasure on its call paths, inside the library functions it reaches included.
2. **Library code.** remeda, and es-toolkit without `compat/`, reach zero in their library files.
3. **Hono.** Its library files reach zero, starting with router registration, which still erases handlers.
4. **The rest.** es-toolkit `compat/`, then the libraries' test files.

The ratchets block on every corpus from the start, so progress on one milestone cannot undo another.

## Starting point (2026-12-17, committed baselines)

| Corpus | Avoidable occurrences | Avoidable records | of which `explicit-any` | Largest other reasons |
| --- | ---: | ---: | ---: | --- |
| examples | 0 | not recorded | not recorded | none |
| es-toolkit | 13,078 | 3,447 | 1,159 | `erased-generic` 727, `by-name` 297, `type-level` 264 |
| remeda | 15,961 | 2,533 | 26 | `erased-generic` 803, `type-level` 505, `erased-union` 426 |
| hono | 9,143 | 2,223 | 561 | `type-level` 643, `erased-union` 278, `erased-generic` 240 |

Erased values by kind of file, from the typedness baselines:

| Files | Erased values |
| --- | ---: |
| es-toolkit library without `compat/` | 953 of 2,803 (34%) |
| es-toolkit `compat/` library | 2,549 of 6,180 (41%) |
| es-toolkit tests | 3,217 of 12,547 (26%) |
| remeda library | 1,618 of 3,705 (44%) |
| remeda tests | 6,872 of 18,440 (37%) |
| hono library | 653 of 4,212 (16%) |
| hono tests | 3,784 of 13,674 (28%) |

The remeda rows come from a baseline that was already stale; `main` measured 1,617 of 3,716 and 7,157 of 18,629
that day, and the baseline was re-snapshotted when its gate became blocking
([why](../blocker-logs/typedness-report.md#remeda-re-snapshot-when-its-gate-became-blocking-2026-12-17)).

What a milestone needs at zero, avoidable records other than `explicit-any`, in library files:

| Library files | Records |
| --- | ---: |
| es-toolkit without `compat/` | 342 |
| es-toolkit `compat/` | 952 |
| remeda | 1,130 |
| hono | 1,022 |

Current counts are in the README's tables; this section is a dated snapshot and is not updated.

## Places to speed up: writes through `any`

A property that code without types may write can hold a value its field cannot. Such a property is written
through a setter that checks the value, a value that does not fit is kept beside the object, and the object is
shared (`untyped_names.rs`, `stray_storage.rs`). A program without such a write pays nothing. Least CPU time,
30 December 2026:

| Program | Before | With the check |
| --- | ---: | ---: |
| writes `(o as any)[key] = v` in a loop | 73 ms | 165 ms |
| builds many records of a type that is written through `any`, and reads them | 141 ms | 735 ms |

Before, the second program printed a wrong sum.

- **The computed write.** The setter compares the key, as text, with each property's name, then checks the value.
- **The many records.** Each record is an allocation of its own, because the untyped code and the typed code must
  see one object. A record that no untyped code can reach could stay a plain value: today the *type* is marked, and
  with it every record of the type and of the types it meets.
- **date-fns** is the same question in size: one computed write in `setDefaultOptions` marks 229 of its 236 groups
  of types, about 8,000 generated lines.

## Order of work

Take the largest non-`any` reason on the current milestone's files and fix it with a general rule. A type
parameter that does not survive to Rust (`erased-generic`) comes first: its record names the callee to make
liftable, and one lifted callee types every caller. Each change follows
[`verification-and-audit.md`](verification-and-audit.md) and re-snapshots the baselines it improves.
