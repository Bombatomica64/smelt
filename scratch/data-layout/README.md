Data layout measurements, 28 December 2026. Base: smelt binary of look-only (c716bb2b7b), rustc 1.100.1, cachegrind + dhat.
depot/, orders/: programs. hand/gen.py: layouts of depot. hand/orders.py: layouts of orders. hand/runtime.py: string variants
of any crate. hand/census.py: what is allocated. facts/: exhaustive searches. results.txt: library rows and scans.

## Agreed with shared-reads (container-reads thread)
- They own every read while a handle exists; I turn a record type's handle into a row after their merge.
- Reads alone, instructions: orders -5.2% (-8.1% on orders-lit), depot -2.5% (-3.1% on depot-lit); with narrowed `kind` read in place / elements lent to callbacks: orders -7.8% (-12.9%), depot -5.3% (-6.0%). o1-ref and h1-ref are full rewrites: do not quote 71 -> 51 ms as reads alone.
- Clones that vanish with the handle (mine later): depot `item = items[i]` in closeDay, stockValue, countBelowReorder, reorder, zoneTotals, trade, receive; `order = orders[i]`; orders `order = map.get(id)`.
- Fact: `list_borrow/element_local.rs` `writes_between`, `check_range_site`, `list_borrow.rs` `ReqKey`. They extend it to the last use and to fields. The statement of the last use counts (`m[1] = x`); on a path `o.f[0]` every cell counts.
- Holding an element by reference is not always cheaper: es-toolkit `uniqWith` +1.8%.

## Enums (B): the proof, 29 December 2026
- proofs/src/Variants.antt, checked with no hole or axiom; VariantsTry.antt has six cases. Not in the repository's proofs/ until the Rust rule exists.
- `variants_sound`: with cells (storage), homes (the slot they are made at) and hand-overs at another type, a slot the plan answers `variants` for only ever holds texts of its union. `spelled_back`, `same_variant`: the enum gives its text back, and `===`, `switch` and keys agree with the text.
- A record handed to code that only reads strings does not spoil it, also when that code gets other records. A write there, a cast back or a made-up default does.
- Needed from Core's fact, per slot: what makes and writes it (defaults Smelt makes up included), and at which other slots its storage may be seen.
- Lorenzo, 29 Dec: exported functions show the enum.
