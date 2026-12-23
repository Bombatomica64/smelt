# Handle borrows and unshared values

Status: proposal, 2026-12-23. Nothing here is implemented. Code starts from a `main` that has #831, #824,
`fix/const-object-identity` and `t3/706-live-record-arguments`.

Two facts, each computed once by an analysis in `smelt-mir`, stored in the representation plan (#706), and read at
one place in codegen. No check in the emitter decides anything, and trial rendering (#707) is not involved.

| | Fact | Used for |
| --- | --- | --- |
| A | *undisturbed*: in this region nothing writes this object or list | one borrow, no handle clone |
| B | *never shared*: no second live name for this value | a plain value, `&[T]` or `&mut` instead of `Rc<RefCell<_>>` |

## Counts

Main `e50c5308d`; libraries are the CI corpus output. A-rows and parameters are text counts over generated Rust, so
upper bounds. List locals come from `smelt list-escape-report` (a binary of `t3/706-live-record-arguments`), non-test.

| | radash | remeda | es-toolkit | date-fns | hono | ts-pattern | examples |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| A: field handle cloned to use it | 3 | 0 | 8 | 0 | 19 | 0 | 45 |
| A: field reads repeated in one function | 12 | 0 | 23 | 755 | 450 | 42 | 269 |
| A: of those, function writes no object field | 12 | 0 | 19 | 748 | 314 | 42 | 135 |
| B: list buffers already proven frame-owned | 164 | 601 | 738 | 225 | 233 | timed out | not run |
| B: of those, emitted as `Vec` today | 6 | 49 | 118 | 8 | 35 | timed out | not run |
| B: list parameters | 41 | 296 | 197 | 6 | 20 | 4 | 78 |
| B: of those, only read in place | 2 | 25 | 54 | 4 | 4 | 0 | 46 |
| B: handle types (test types included) | 17 | 9 | 22 | 63 | 25 | 33 | 89 |
| B: of those, no visible sign of sharing | 13 | 6 | 10 | 33 | 4 | 1 | 38 |

Reading:

- **Unshared object types are few in the libraries**: at most 67 of 169. Most of radash's 13 are types declared in
  test suites, and date-fns's 33 are mostly its parser classes. The count sees no aliasing through views, so the
  real number is lower.
- **The large pool is list locals that are already proven**: 1,961 buffers in five libraries, of which 216 are
  `Vec`s. The proof exists; `vec_list_locals` cannot spell most of their uses. Many are built only to be handed
  over, where a `Vec` gains nothing, so the useful part is not known yet.
- **No list parameter is both read and written in place**, so `&mut Vec<T>` has no candidates in this count.

## Part A

### Step 1: no write-back of a handle (a correctness fix)

`this.items.push(x)` lowers to: copy the field's handle, push through it, store the handle back. For a list field
the store is never needed, since both handles name one buffer. It is also wrong when the argument replaces the field:

```ts
add() { this.items.push(this.refill()); }   // refill() { this.items = [10, 20]; return 3; }
```

Node pushes to the old array and keeps the new one (`10,20`). The generated `add` stores the old handle back, which
undoes `refill`. `this.items[0] = this.refill()` has the same store. The rule needs no region: *a receiver whose
representation is a shared handle is never stored back.* A list field is always a `SmeltList`. Dictionaries and sets
follow once the plan answers for them; value representations keep the write-back.

### Step 2: use the field in place

```rust
// before
_t5 = Into::<SmeltList<_>>::into(self.0.borrow().items.clone());
_t6 = { let v = item; _t5.borrow_mut().push(v); _t5.len() as f64 };
self.0.borrow_mut().items = Into::<SmeltList<_>>::into(_t5);
// after
self.0.borrow().items.borrow_mut().push(item);
```

Rule: between the read of the field and the use, nothing writes that field, and the operation itself runs no source
code. Otherwise the clone stays: it is what keeps the old array alive.

### Step 3: one borrow over a region

Regions, largest first: the body, a loop, a loop body, a straight run of statements. A guard is a Rust `let` in that
scope, so an early return or an unwind ends it.

- **Shared guard** on object `o`: no statement in the region may write any field of an object that may be `o`. Two
  shared guards may name one object, so no distinctness is needed.
- **Exclusive guard** on `o`: in addition, no other access in the region may reach `o` except through the guard.
- Never held across: `await`, `yield`, a getter or setter, a dispatched or unknown callee, a statement that may run
  a callback which can reach the object. Start with no calls. Then allow static callees whose summary writes no
  field of a type that may alias.
- *May be `o`*: same class, a class related by inheritance, or a type joined to it by a structural view. Erased
  values and `dyn` handles may be anything. Freshly built, unpublished objects are distinct from everything else.

```rust
// trees, before                                  // after
let l = self.0.borrow().left.clone();             let this = self.0.borrow();
let r = self.0.borrow().right.clone();            let l = &this.left; let r = &this.right;
```

This one holds a shared guard across the recursive `check()`, so it needs callee summaries.

**`nbody` will not reach its hand-edited figure.** Holding `a` and `b` mutably needs `bodies[i]` and `bodies[j]` to be
different objects. `i != j` does not give that: the caller may put one object in twice. It gets shared guards on the
runs of reads, an exclusive guard in the last loop, and no handle clone per element (1.10x measured alone).

A plain list loop is held only where it removes code; it gives no speed.

### Where it lives

- Fact: new `smelt-mir/src/borrow_region.rs`, with the effect summaries of `list_borrow.rs` extended by the
  `(class, field)` pairs a body may write. Existing list answers must not change.
- Check: the region is walked again by separate code before rendering, and a region that fails is a compiler error.
- Element views (`a = bodies[i]`): `list_borrow/element_local.rs` counts a field write through the element as
  needing a copy. For a handle it does not; the plan supplies which types are handles.
- Use: one new module, `emitter/held_borrow.rs`, asked by the field-place renderer.

## Part B

"Never shared" fails on any of: two live names where either writes; `===`, `is`, a Map, Set or WeakMap key; a
closure capture; storage in a container that is itself shared; an erased position; a structural view; a base slot
(#831); a module-level constant object; `this` leaving the constructor; a generator or async body. Anything not
modelled counts as shared.

1. **List locals already proven.** Extend the spellings of `vec_list_locals` (`for` loops, `map`, `join`, `includes`,
   spread). No new proof. First measure how many of the 1,745 are worth it.
2. **List parameters only read: `&[T]`.** At most 89 in the libraries and 46 in the examples. The callee neither
   writes nor keeps the list, *and* nothing it runs may write it, since the caller lends its borrow. That is fact A
   over the callee's body.
3. **Object types.** After #717. `classify.rs` stays the one place that decides; the new fact is an input that can
   withdraw the "is mutated" trigger only. Every other trigger stands.

```rust
// before: struct Counter(Rc<RefCell<CounterInner>>);  fn bump(&self) { let v = self.0.borrow().n + 1.0; self.0.borrow_mut().n = v; }
// after:  struct Counter { n: f64 }                   fn bump(&mut self) { self.n += 1.0; }
```

### Question for Lorenzo: exported types

An exported type must not change form because of what the program does inside. Step 3 needs that rule to be
enforced, and today it is not: `classify.rs` decides from mutations anywhere in the program and has no notion of
"exported". Options: leave exported types as they are now and apply step 3 only to types no entry module exports
(needs an "exported" mark in MIR), or drop step 3. Step 2 has the same question for exported functions' signatures.

## Files and open work

| Step | Files | Also changed by |
| --- | --- | --- |
| A1 | `smelt-mir/src/lower/{expr,place,stmt,mod}.rs` | `fix/const-object-identity` (first three), #827, #830, #832 (`stmt.rs`), `t3/absent-writes-throw` (`expr.rs`) |
| A2 | new pass in `smelt-mir/src/opt/`, `opt/mod.rs`; receivers in `emitter/place.rs`, `emitter/list_mutation.rs` | `opt/mod.rs`: list preallocation, string building, overwritten defaults, random programs |
| A3 | `smelt-mir/src/{borrow_region,list_borrow}.rs`, `list_borrow/element_local.rs`; `emitter/{held_borrow,element_ref,place,plan}.rs`; a field in `emitter/mod.rs` | `emitter/mod.rs`: #799, #772, `t3/706-live-record-arguments` |
| B1 | `emitter/vec_list_locals.rs`, `emitter/list_query.rs` | `t3/absent-writes-throw` (both), list preallocation (`list_query.rs`) |
| B2 | `smelt-mir/src/list_escape/summary.rs`, `emitter/{function_item,static_call_args}.rs` | #799, `t3/706-live-record-arguments` (`static_call_args.rs`) |
| B3 | `classify.rs`, `reference_storage.rs`, `emitter/place.rs` | #831, #824, #772, `fix/const-object-identity`, `t3/706-live-record-arguments` |

`move_on_last_use.rs` and `cycle_collection.rs` are not touched. A held guard is safe with the cycle collector: it
treats a borrowed cell as live (`memory.md`, §6).

## Evidence each step brings

- **AnTT** (A3, B2, B3): `Borrow.antt`, over a heap of cells with borrow flags and a trace of reads and writes. For
  A: a region the rule accepts never meets a taken flag and ends in the same heap as access by access. For B: when
  at most one live name exists, copying on transfer and sharing give the same reads. Shared cases in
  `proofs/cases/borrows.json`, run by both sides. The translation from MIR to a trace stays trusted.
- **Planted defects**: ignore a callee's write; treat two parameters as distinct; miss a view as an alias; keep a guard
  across a callback; skip `===`.
- **Parity fixtures** against Node and CPython, one negative control per way to a second name: alias, parameter
  passed twice, list slot, map value, capture, field of another object, view, base slot, getter, callback, `finally`.
- **Random programs** aimed at aliasing: the generator needs classes with list fields and two names for one object.
- Sites, generated lines, and minimum CPU time over interleaved builds, before and after.

## Order

A1 on its own first, as a bug fix. Then A2, A3 without calls, A3 with summaries, B1, B2, and B3 after the answer above.
