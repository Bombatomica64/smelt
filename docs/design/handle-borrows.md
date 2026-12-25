# Handle borrows and unshared values

Status: accepted, 2026-12-23. A1 and A2 are implemented (`smelt-mir/src/borrow_region.rs`,
`emitter/held_borrow.rs`). The rest is not.

Two facts, each computed once by an analysis in `smelt-mir`, kept in `RepresentationPlan` (`emitter/plan.rs`), and
read at one place in codegen. No check in the emitter decides anything, and trial rendering (#707) is not involved.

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

**Recount after A2, 2026-12-25.** "Field reads repeated in one function" was no measure of A3: nearly all of
date-fns's and hono's 1,205 are one read per statement that also makes a call. What A3 without calls can use is a
straight run of statements with no call and no field write that reads one object at least twice:

| | radash | remeda | es-toolkit | date-fns | hono | ts-pattern |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| such runs | 0 | 1 | 2 | 39 | 31 | 5 |

Still a text count and an upper bound: generated union arms and `Option` closures are in it.

Reading:

- **Unshared object types are few in the libraries**: at most 67 of 169. Most of radash's 13 are types declared in
  test suites, and date-fns's 33 are mostly its parser classes. The count sees no aliasing through views, so the
  real number is lower.
- **The large pool is list locals that are already proven**: 1,961 buffers in five libraries, of which 216 are
  `Vec`s. The proof exists; `vec_list_locals` cannot spell most of their uses. Many are built only to be handed
  over, where a `Vec` gains nothing, so the useful part is not known yet.
- **No list parameter is both read and written in place**, so `&mut Vec<T>` has no candidates in this count.

## Part A

### A1: no write-back of a handle (a correctness fix)

`this.items.push(x)` lowers to: copy the field's handle, push through it, store the handle back. For a list field
the store is never needed, since both handles name one buffer. It is also wrong when the argument replaces the field:

```ts
add() { this.items.push(this.refill()); }   // refill() { this.items = [10, 20]; return 3; }
```

Node pushes to the old array and keeps the new one (`10,20`). The generated `add` stores the old handle back, which
undoes `refill` (confirmed). `this.items[0] = this.refill()` has the same store. The rule needs no region: *a receiver whose
representation is a shared handle is never stored back.* A list field is always a `SmeltList`. Dictionaries and sets
follow once the plan answers for them; value representations keep the write-back.

This step is not part of this work: #702 fixes it as its own commit, with its other edits of `lower_mutation_receiver`
and `place_base_local`. A2 starts from the `main` that has it.

### A2: use the field in place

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

The rule needs to know that the field holds a shared handle, so the answer is a fact of the plan, not a pass in
`opt/`. A pass there may only prepare the MIR in a form that stays true after every later pass.

### A3: one borrow over a region

Regions, largest first: the body, a loop, a loop body, a straight run of statements. A guard is a Rust `let` in that
scope, so an early return or an unwind ends it.

- **Shared guard** on object `o`: no statement in the region may write any field of an object that may be `o`. Two
  shared guards may name one object, so no distinctness is needed.
- **Exclusive guard** on `o`: in addition, no other access in the region may reach `o` except through the guard.
- Never held across: `await`, `yield`, a getter or setter, a dispatched or unknown callee, a statement that may run
  a callback which can reach the object. Start with no calls. Then allow static callees whose summary writes no
  field of a type that may alias.
- *May be `o`*: same class, a class related by inheritance, or a type joined to it by a structural view. Erased
  values may be anything. A base-class handle (`Rc<dyn ..SmeltCell>`) may be any object of its hierarchy. Freshly built, unpublished objects are distinct from everything else.

Ways to reach or write the object that name no field of it, each a write for this rule unless proven otherwise:

| Way | Rule |
| --- | --- |
| a write through an erased live view | a store through an erased value or a structural view may write any object that has such a view |
| `console.log`, `JSON.stringify`, text conversion | may run a getter, `toJSON` or `toString`: source code, unless the static type has none of them. An erased argument always may |
| a base-class handle of the same object | aliases through the hierarchy, as above |
| `finally` | its blocks are in the region on every path that reaches them, the exceptional ones included |
| a panic caught by `try` | a guard must end inside the `try` it starts in, or the handler counts as part of the region. Unwinding drops a guard that lives inside |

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

- **Analysis**: new `smelt-mir/src/borrow_region.rs`, with the effect summaries of `list_borrow.rs` extended by the
  `(class, field)` pairs a body may write. Existing list answers must not change.
- **Handle types** are an argument. `smelt-mir` cannot ask codegen, so `classify.rs` makes the set and passes it in.
  `list_borrow/element_local.rs` gets the same set: today it counts a field write through an element
  (`a = bodies[i]; a.vx = ..`) as needing a copy, which a handle does not.
- **When**: at the end of `RepresentationPlan::decide_with`, after the last MIR rewrite, in one field beside `calls`
  and `absences`. A fact computed earlier, in `opt/`, would go stale. The trials that run before it find no region
  and render the clone.
- **Key**: function or closure, and MIR site. Where codegen finds no answer it takes the clone, as today.
- **Use**: one new module, `emitter/held_borrow.rs`, asked by the field-place renderer.

### The second check, and how a failure shows

A separate function walks each region again, sharing no code with the analysis that chose it beyond the MIR walk, and
returns the regions that fail with the site and the reason.

- **Built without debug assertions** (the published `smelt`): the failed region is dropped and the clone is rendered.
  An optimization never fails a user's build.
- **Built with debug assertions**: the failure is an emission error naming the function, the site and the reason.

No option is needed. `plan.rs` already checks itself this way, with `debug_assert!`. CI's tests, examples and all six
corpora run `target/debug/smelt`, so a failure fails the job that hit it; only the published binary is a release
build. A unit test plants a wrong region and expects the check to name it and the drop to leave the clone, so the
release path is tested too.

## Part B

"Never shared" fails on any of: two live names where either writes; `===`, `is`, a Map, Set or WeakMap key; a
closure capture; storage in a container that is itself shared; an erased position; a structural view; a base slot
(#831); a module-level constant object; `this` leaving the constructor; a generator or async body. Anything not
modelled counts as shared.

1. **B1, list locals already proven.** Extend the spellings of `vec_list_locals` (`for` loops, `map`, `join`, `includes`,
   spread), only for lists where a `Vec` saves something measurable. No new proof. First measure which of the 1,745
   those are.
2. **B2, list parameters only read: `&[T]`.** At most 89 in the libraries and 46 in the examples. The callee neither
   writes nor keeps the list, *and* nothing it runs may write it, since the caller lends its borrow. That is fact A
   over the callee's body. An exported function, or one used as a value, keeps its signature.
3. **B3, object types.** Last, and after #717. If the measured gain looks too small for the cost, the numbers go to
   Lorenzo, who decides whether to drop it. `classify.rs` stays the one place that decides; the new fact is an input that can
   withdraw the "is mutated" trigger only. Every other trigger stands, and so does every exported type.

```rust
// before: struct Counter(Rc<RefCell<CounterInner>>);  fn bump(&self) { let v = self.0.borrow().n + 1.0; self.0.borrow_mut().n = v; }
// after:  struct Counter { n: f64 }                   fn bump(&mut self) { self.n += 1.0; }
```

### Exported types stay as they are

An exported type keeps exactly the form it has today. That form can already depend on mutations inside the program
(`classify.rs` has no notion of "exported"); this work neither changes that nor adds to it.

*Exported* is everything reachable from an entry module's exports: fields, parameters, results, type arguments, base
classes, and the types reached through an exported function value or class. MIR has no mark for it, so the frontends
have to carry the entry modules' exports into MIR. `reachable_types.rs` already closes a set of types over their
parts, but its seeds are every type position of the program. It needs a second entry point seeded with the exports
alone, which then also follows method signatures, base classes, and the fields of non-generic classes and interfaces:
today those come in as seeds, not through the closure. A type the closure cannot follow counts as exported.

## Files and open work

| Step | Files | Also changed by |
| --- | --- | --- |
| A2 | `smelt-mir/src/borrow_region.rs` (new), `lib.rs`; `emitter/{plan,place,list_mutation,held_borrow}.rs`; a field in `emitter/mod.rs` | `emitter/mod.rs`: #799, #772, `t3/706-live-record-arguments` |
| A3 | `smelt-mir/src/{borrow_region,list_borrow}.rs`, `list_borrow/element_local.rs`; `emitter/{held_borrow,element_ref,place,plan}.rs` | none found |
| B1 | `emitter/vec_list_locals.rs`, `emitter/list_query.rs` | `t3/absent-writes-throw` (both), list preallocation (`list_query.rs`) |
| B2 | the export mark (frontends, HIR, MIR), `reachable_types.rs`, `smelt-mir/src/list_escape/summary.rs`, `emitter/{function_item,static_call_args}.rs` | #799, `t3/706-live-record-arguments` (`static_call_args.rs`) |
| B3 | `classify.rs`, `reference_storage.rs`, `emitter/place.rs` | #831, #824, #772, `fix/const-object-identity`, `t3/706-live-record-arguments` |

`move_on_last_use.rs` and `cycle_collection.rs` are not touched. A held guard is safe with the cycle collector: it
treats a borrowed cell as live (`memory.md`, §6).

## Evidence each step brings

- **AnTT** (A3, B2, B3): `Borrow.antt`, over a heap of cells with borrow flags and a trace of reads and writes. For
  A: a region the rule accepts never meets a taken flag and ends in the same heap as access by access. For B: when
  at most one live name exists, copying on transfer and sharing give the same reads. Shared cases in
  `proofs/cases/borrows.json`, run by both sides. The translation from MIR to a trace stays trusted.
- **Planted defects**: ignore a callee's write; treat two parameters as distinct; miss a view as an alias; keep a guard
  across a callback; skip `===`; let a guard outlive its `try`; treat an erased store as harmless.
- **Parity fixtures** against Node and CPython, one negative control per way to a second name: alias, parameter
  passed twice, list slot, map value, capture, field of another object, view, erased live view,
  base slot, getter, `toJSON` under `JSON.stringify`, callback, `finally`, a caught panic.
- **Random programs** aimed at aliasing: the generator needs classes with list fields and two names for one object.
- Sites, generated lines, and minimum CPU time over interleaved builds, before and after.

## Order

1. A2 (done).
2. A3 for regions without calls. Then measure and report, and stop until told to go on.
3. A3 with callee summaries.
4. B1, B2, and B3 last.
