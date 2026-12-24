# In-bounds list reads and stores

A TypeScript list read `xs[i]` is total: an index outside `0..len` answers `undefined`. The Rust for
that is `xs.borrow().get(i).cloned().unwrap_or_else(|| missing)`. A hand port writes `xs[i]` where the
loop proves the index in range, or `xs[0]` behind `if (xs.length > 0)`. The MIR pass `InBoundsReads` makes that proof, marks the read
`IndexBounds::ProvenInBounds` (printed `xs[i]!inb`), and codegen emits `xs.borrow()[i]`, with
`.clone()` when the element is not a number or a `bool`.

A store `xs[i] = v` is marked by the same rule. In JavaScript a store at `i === xs.length` appends, and one
past it leaves a gap, so only a store to an element the list has is marked. Codegen writes such a store as
`xs[i] = v`, and computes the value before it borrows the list, because the value may read or resize it.
Such a store keeps every length known, so reads after it are marked too.

| Concern | Where |
| --- | --- |
| Pass entry, requirements | `crates/smelt-mir/src/opt/index_bounds/mod.rs` |
| Difference bounds: facts `x - y <= c`, closure, join, widening | `crates/smelt-mir/src/opt/index_bounds/zone.rs` |
| `%`, `&`, `>>` and rounded `/`: which operand the result is not above | `crates/smelt-mir/src/opt/index_bounds/shrink.rs` |
| MIR to facts, kill rules, guards (trusted) | `crates/smelt-mir/src/opt/index_bounds/transfer.rs` |
| Fixpoint and marking | `crates/smelt-mir/src/opt/index_bounds/flow.rs` |
| Proofs of the rules, on a model | `proofs/`, `docs/antt-proofs.md` |
| Codegen | `crates/smelt-codegen-rust/src/emitter/in_bounds.rs` |
| Example, with negative controls | `examples/typescript/end-to-end/207_certified_in_bounds/` |

## Requirements

- **Behavioral.** A read or store is marked only if on every run reaching it the index is an integer with
  `0 <= index <= len - 1`. Then `get(i).cloned().unwrap_or_else(m)` and `[i].clone()` return the same
  value (an in-range hole is the hole value both ways).
- **Type preservation.** No type changes; only the spelling of the read does.
- **Failure mode.** Codegen keeps Rust's checked `[]`, never `get_unchecked`: a wrong fact is a panic,
  never a wrong value or undefined behavior.

## Why it is sound

1. **Variables are integers.** They are the `FixedInt` locals and one length per list local.
   `IntegerRange` retypes a local only after proving every value it takes is an integer in
   `[-2^53, 2^53]`, so `+`, `-` and comparisons on it are exact. A length and a `usize` are never
   negative. A `number` temporary that only ever holds one of these or an integral constant is a
   variable too: that is what `Array(n)` is given. An unproven `number` (`n = 2.5`) is never one.
2. **Facts are true of every run.** `x = c`, `x = y + c` and `x = len xs` say exactly what `x` is.
   `x = a + b` and `x = a - b` say what the bounds of one operand give between `x` and the other. A
   guard `a < b` is `a - b <= -1` on the taken edge and its negation on the other. `a != b` is `a < b`
   where `a <= b` is known, so `xs.length !== 0` leaves at least one element. A constant index is the
   constant itself: `xs[2]` needs `len >= 3`.
   Where `a >= 0`, `r = a % n` has `0 <= r <= a` and `r <= n - 1` if also `n >= 1`; `Math.floor(a / n)` has
   `0 <= r <= a` if also `n >= 1`; `a >> k` and `a >>> k` have `0 <= r <= a`. `r = a & m` has
   `0 <= r <= t` for each operand `t >= 0`, whatever the other is. For `r = Math.floor((a + b) / 2)`, `a - b <= g`
   gives `r <= b + floor(g / 2)` and `r >= a + floor(-g / 2)`, so the middle of a binary search is between
   its bounds. These are about the operators between
   `FixedInt`s, which `IntegerRange` leaves only where Rust's give JavaScript's result: a `NaN`, a `-0` or a
   fraction never gets there. A cast to `i32` is a copy where the value is known to be an int32.
   `Array(n)` has the length `n`; where a negative `n` does not throw, only if `n >= 0` is known.
   Any other definition forgets the variable.
3. **Kill rules (whitelist).** A statement is neutral only if it is a copy, a constant, an operator or
   primitive cast on primitive operands, a rounded number, a `len`, a fresh list literal, or an element read of a list.
   Everything else forgets the length of every list that is not *confined* and of every list it
   is given (`xs[i]` gives the element, not `xs`): a call, an await, a callback, a field read (it may be a getter), a store that
   is not proven in bounds (at the end or past it, it grows the list), `xs.length = n` (it may cut or grow it), and any future `Rvalue` variant. A
   confined list (`list_escape`: one name, and no handle leaves the frame before a move of that name,
   its last use, such as `return xs`) can only change length through a statement naming it. An alias `const ys = xs` makes both non-confined.
   A store asks whether its index is in bounds after what its value does (`xs[i] = xs.pop()`), as
   JavaScript finds the slot last. If it is, it writes in place and no list changes length.
4. **Flags.** `ok = a && b; if (ok)` says both `a` and `b` where `ok` holds, and `a || b` says neither where it
   does not. `if (a && b)` computes a flag in one of two blocks and tests it in a third. An edge into a
   block that only tests such a flag leads on to the side the flag selects, so what `a` and `b` say is
   kept. A flag that a closure captures is no guard: any call may set it.
5. **Merges and loops.** A merge keeps what every incoming state gives. A loop head keeps the facts of
   its first entry that every iteration keeps, and weakens a broken one to `-1`, then `0`, then
   nothing. The last round checked every fact against every incoming edge. A body that does not
   settle in 40 rounds gets no marks. Exception handler entries start from what the types say.

Not proved, and so trusted: points 1 to 4 as the Rust implements them, and that `zone.rs` does what the
model does. The shared cases in `proofs/cases/zones.json` test the last.

## Constant indexes that are not proven

They stay total, but the index needs no conversion: `xs.borrow().get(0)`.

## What is not covered (left total)

Python bodies (a miss must still raise `IndexError`), generators, string reads, reads and
stores with an unproven `number` (`i % xs.length` where no test says the list has an element: it may be `NaN`),
`(lo + hi) >> 1` of a sum that may pass an int32 (JavaScript wraps it), reads inside a fused dictionary update, and lists reached through a field
or a global. A sum of two variables keeps only what their bounds say at that point: a guard after
`end = n - k` that first bounds `k` says nothing about `end`.
