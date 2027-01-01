# Records stored in the list that keeps them: not built

Decided on 31 December 2026. A record that is written after it is made is a shared handle
(`Rc<RefCell<..>>`). When one list or map keeps it and nothing else does, it could live there directly, and a
name of an element would be its position. `proofs/src/Rows.antt` proves the rule. The compiler does not have it,
because few programs would gain.

Records that are never written are already stored directly.

| Program | Lines | Object types | Written after creation | Of those: in a list or map, one owner |
| --- | --- | --- | --- | --- |
| Actual (loot-core) | 68,042 | 4,614 | 49 | 13 |
| Ghostfolio (api) | 45,439 | 4,139 | 88 | 3 |
| Medusa (modules) | 105,583 | 7,499 | 65 | 11 |
| OpenFront (engine) | 44,006 | 1,002 | 26 | 6 |
| cannon-es | 14,522 | 196 | 34 | 1 |
| planck.js | 20,981 | 211 | 53 | 2 |
| Excalidraw (packages) | 163,908 | 6,409 | 108 | 9 |
| changesets | 9,860 | 656 | 10 | 0 |
| RSSHub | 497,803 | 48,133 | 101 | 11 |

The count comes from a script over the TypeScript checker and is approximate in both directions. The records that
matter most in the game and the physics engines (players, contacts, vectors) have several holders, so the rule
cannot apply to them.

In date-fns, ts-pattern, hono, remeda, radash and es-toolkit, the compiler itself was asked which records are shared
only because they are written. The only ones kept in a list or map are remeda's callable object, which Smelt makes up,
and es-toolkit's `ImmutableCache`.

A field read in a loop written by hand was about 2 times faster with short lists, and 4 to 6 times faster with
200,000 records or more. A program that updates large lists of records would be a reason to look again.

The proof is used for something else: lists stored as one array per field ([`columns.md`](columns.md)).
