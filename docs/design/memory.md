# Memory: who owns what in a generated program

Status: rules in force (they describe `main`); §6 (cycle collection) implemented.

A generated program frees memory the way a hand-written Rust program does: by ownership and reference counts
(`Rc`), plus a cycle collector scoped to the types that can form a cycle (§6). JavaScript frees an object when it becomes *unreachable*; reference counting
frees it when its *count reaches zero*. The two agree except on cycles: two values that hold each other are
unreachable together in JavaScript and are never freed with `Rc`. Every leak this project has had is one of
two shapes:

* **a reference cycle**: `Rc` A holds `Rc` B and B holds A (directly, through a closure capture, or through a
  container), so neither count reaches zero;
* **a side table that never forgets**: a `thread_local!` map keyed by an object's id or address holding a value
  of that object, with no rule for removing the entry when the object dies.

This file states which edges are strong and which are weak, who owns closures and listeners, and what a new
feature must do so it does not bring either shape back. `blocker-logs/hono-crud-status.md` §10–§11 record the
two server leaks (10.7 GB and 4.7 GB) that motivated most of it.

## 1. Default ownership: strong, as a hand port would write it

| value | representation | held by |
| --- | --- | --- |
| reference class instance | `Name(Rc<NameShared>)`: a `Cell` per `Copy` field, one `RefCell` for the rest (`record_cell.rs`) | every binding, field, list slot, capture: strong |
| record / interface value at a reference slot | `Rc<RefCell<..>>` or `Rc<dyn ViewTrait>` (`record-identity.md`) | strong |
| list, map, set | `SmeltList` / `SmeltJsMap` / `SmeltJsSet`: `Rc<RefCell<storage>>` | strong |
| erased object / array | `SmeltObject` / `SmeltArray`: `Rc` store | strong |
| closure | `Rc<dyn Fn ..>`; each capture is a strong clone (or a shared capture cell) | strong |
| promise | `SmeltFuture`: shared state + waiter list | strong; waiters are taken (dropped) when it settles |
| timer | entry in `SMELT_TIMERS` | strong until it fires (`setTimeout`) or is cleared |
| module global | lazy `thread_local!` slot | for the whole program, as a JavaScript module binding |

Strong is the default because it is what JavaScript means by holding a reference, and because a weak edge is only
correct when something else is guaranteed to keep the target alive whenever the edge is followed (§2).

A field that is not `Copy` stays in the `RefCell` even when nothing writes it. Taking such fields out by hand saved
no instructions (31 December 2026: orders +0.3 %, depot 0), and they are few: 15 of 192 such fields in hono, 5 of
21 in es-toolkit, 2 of 7 in remeda.

## 2. Weak edges in force (the back-edges)

A weak edge is used only where the source program's reference is a *back-edge*: the target owns, directly or
transitively, the value holding the edge, so the target is alive whenever the edge can be followed. Each rule
below says why that holds and what restores a strong path when it stops holding (an *escape*).

| # | edge | shape in the source | where | escape handling |
| --- | --- | --- | --- | --- |
| W1 | closure → the instance it is stored on | class-field arrow `f = () => this.g()`, or a constructor storing such a closure into `this.f` | `emitter/weak_receiver.rs` | at the instance's last-handle `Drop`, a closure still shared beyond its field pins the instance (`smelt_pin_receiver`); erasing the instance wraps each such field's value to hold the instance; overwriting a shared one through an erased view pins |
| W2 | listener → the emitter it is registered on | `req.on('end', () => use(req))` | `weak_receiver.rs` (`listener_registrations`), `SmeltWeakEmitter` | none needed: a listener runs only when its emitter emits, and the runtime hands no registered listener back out |
| W3 | listener → the instance whose field emitter it is registered on | constructor: `this.em.on('data', () => this.n++)` | `weak_receiver.rs` (`field_emitter_listeners`) | as W1, with the emitter as the field value: another handle on the emitter (its listener list shared) pins at the instance's last drop |
| W4 | erased generator → itself | `[Symbol.iterator]()` answers the generator | `SmeltWeakObject` in the generator's slot | none needed: the slot is in the object it names |
| W5 | callable table `wrapped` origin → the typed closure | erasing a typed closure registers it | `callable_registry.rs` (`SmeltFunctionOrigin`) | the adapter itself captures the origin, so while the adapter can be looked up the origin is alive |
| W6 | source `AbortSignal` → its dependents | `new Request(url, { signal })` | `abort.rs` (`smelt_abort_follower`) | a dependent with `abort` listeners is held strongly until it aborts (the spec's own rule) |
| W7 | self-recursive closure → its own binding cell | `const f = (x) => .. f(x - 1) ..` in a function | `capture_analysis.rs` (`closure_capture_is_non_escaping_self_reference`), `closure_frame.rs`, `CellUpgrade::SelfRecursive` | weak only while the closure value never leaves the frame: in the frame every read of the binding is a call of it (or its own definition's capture); in its own body it is called, or captured by a closure the call creates (a `flatMap` callback, `next` in Hono's `compose`), and a running async body keeps the cell alive across its awaits (`smelt_keep_alive`). A returned closure, or one pushed, stored or passed on, keeps the strong capture (it works, and the cycle collector frees it; §6). Before this branch only closures the MIR escape pass saw *returned* were excluded: `fns.push(f); return fns` panicked on the next recursive call, and es-toolkit's compat `curry` returned its self-reading `wrapper` with a weak self-binding |

Qualification is *structural*, never by name: W1/W3 qualify on "the closure's only use is to be stored into (or
registered on) a field of the instance it captures, in the constructor, and nothing else writes that field". A
closure that does not qualify keeps its strong capture and its cycle, which the collector frees (§6): correctness first.

## 3. Side tables

A runtime `thread_local!` map is a root: everything its values reach lives as long as the entry. So an entry
must die with the object it describes. The forms in force:

* **Address-keyed** (`SmeltAddressTable`, `callable_registry.rs`): the entry owns a `Weak` of the allocation its
  key names, which also reserves the address (no reuse while the entry exists). An amortized sweep at 4× the live
  size removes dead entries and cascades until a pass frees nothing. A value the entry owns that points back at
  the allocation (a constructor identity's `prototype.constructor`) would pin it; the cycle collector follows
  that edge (§6).
* **Id-keyed with owners** (`SMELT_ARRAY_PROPS`, `SMELT_OBJECT_PROTOTYPES`): ids are never reused, but a
  value can be copied into a new store that carries the same id (a typed record recovered from an erased object,
  an erased view of a typed record). The entry lists the stores that carry the id as owners — every constructor
  that builds a store under an existing id adopts the entry — and is swept when all of them are dead. The
  prototype table's owners are liveness tokens (`SmeltFieldStore::smelt_liveness`), so a record of any `K`/`V`
  can adopt without a `'static` bound.
* **Inline in the owner** (preferred when the value has one owner type): `request.signal` lives in the request
  (`SmeltRequest::signal`), a host value's origin in the erased record's `origin` slot. No table, no sweep.
* **Bounded by construction**: interned per-class prototypes and builtin prototypes (one per class), the
  `SMELT_LIVE_KEYS` interned field names (one per distinct key spelling), regex caches keyed by pattern text.
  The regex caches are bounded by the number of *distinct patterns* the program builds; a program that builds a
  pattern per request from request data grows them (not seen in the corpus; noted, not fixed).

A new side table must use one of these forms, and say in its doc comment which one and why.

## 4. Rules for new features

1. **Prefer a plain owner.** If a value has one owner, put it in that owner (a field, a `OnceCell`), not in a table
   keyed by the owner's id.
2. **A closure stored into what it captures is a cycle.** Before emitting one, decide whether the edge is a
   back-edge (§2) and qualify it structurally with escape handling, or keep it strong and check that the cycle plan (§6) traces the shape, with a row in `tests/runtime_tiers/cycle_collection_runtime.rs`.
   Never make a capture weak without a proof that the target is alive whenever the closure can run.
3. **Release continuations at settlement.** A promise, emitter or stream that runs callbacks must drop them when
   they can no longer run (settled, removed, aborted), not when the owner is dropped.
4. **Interning is fine; per-value entries are not.** A table may hold one entry per program-text constant (a
   class, a key spelling, a pattern); an entry per runtime value needs §3.
5. **Measure it.** A leak fix comes with a deterministic probe (an entry count after N iterations, or a `Weak`
   that must be dead after the last strong handle drops), and with the probe's failure checked by restoring the
   leak. The runtime tiers that hold these probes: `tests/runtime_tiers/callable_object_identity_runtime.rs` (W1, W2, W4, W5,
   the address tables), `tests/runtime_tiers/memory_ownership_runtime.rs` (W3, W6, the prototype table, the request signal),
   `tests/runtime_tiers/cycle_collection_runtime.rs` (the collected cycles of §5).

## 5. Cycles reference counting leaks (measured)

Probe program: one TypeScript file per shape, run at N and 4N iterations, peak RSS from `/usr/bin/time -v`
(release build of the generated crate, `main` at `00898cd18` vs this branch). A flat row is freed; a row growing
with N leaks.

| shape | source | main N=20k / 80k | branch N=20k / 80k |
| --- | --- | ---: | ---: |
| `Object.create(proto)` per iteration | side table | 17 / 55 MB | 4.6 / 4.7 MB |
| `new Request(url).signal` per iteration | side table | 21 / 71 MB | 4.2 / 4.2 MB |
| listener on the instance's own field emitter (W3) | cycle | panicked (§7); 37 / 133 MB once the panic is fixed | 4.5 / 4.5 MB |
| record literal whose function field is assigned a closure capturing the record (`b.get = () => b.data`) | cycle | 17 / 58 MB | unchanged; collected by §6 |
| parent ↔ child links (`child.parent = this; this.children.push(child)`) | data cycle | 37 / 134 MB | unchanged; collected by §6 |
| method pushing a closure capturing `this` into `this.handlers` | cycle | 21 / 70 MB | unchanged; collected by §6 |
| closure stored in a `Map` it captures | cycle | 26 / 92 MB | unchanged; collected by §6 |
| erased objects referencing each other (`a.b = b; b.a = a`) | data cycle | 37 / 137 MB | unchanged; collected by §6 |
| self-recursive closure that leaves its frame (returned, or pushed into a returned list) | cycle (W7 keeps it strong) | not measured | unchanged; collected by §6 |
| class-field arrow passed as a callback, bound method, promise chain | — | flat (4.1–4.4 MB) | flat |

The hono_crud servers do not reach any of these: on `main` at `00898cd18`, 100k mixed requests (`GET /todos`,
`/todos/1`, `/todos/abc`, `/nope`, `PATCH /todos/1`) keep the shipped server (Hono 4.13.7, `node:sqlite`) flat at
17–19 MB RSS and the staging server (Hono 5 rc, in-memory store) flat at 10 MB.

Why the remaining rows are not given weak edges: none of them is a back-edge that a structural rule can prove.
`child.parent` may be the only path to the parent (`const c = root.children[0]; root = null; c.parent`), and a
closure pushed into a list can be moved back out (`pop`, `splice`, `shift`) without any handle seeing it, so a
drop-time share check is not sound for containers the way it is for a single field. Making these edges weak would
turn a leak into a wrong answer or a panic, which §4 rule 2 forbids. They are freed by the cycle collector
instead (§6).

## 6. Cycle collection (implemented: P1, `decisions-2026-11.md` §E)

The rows of §5 are ordinary JavaScript: trees with parent links, objects that point at each other, callbacks
that reach their owner. A hand-written Rust port would restructure them (an arena with indices, `Weak` parents
chosen by a human who knows the access pattern); a transpiler cannot know the access pattern. The options were
P1 (synchronous cycle collection), P2 (request-scoped arenas: servers only, unsound for anything a request
stores globally) and P3 (document and warn). P1 was chosen and is in force. P2 was measured on the hono_crud server in
`region-allocation.md`: an allocator-level request region is sound but saves ≤ 2.2 % of instructions at
3.4× peak RSS.

### The algorithm

`crates/smelt-runtime/src/runtime/cycle_collector.rs`: a registry of the objects that may sit on a cycle, and
trial deletion (Bacon and Rajan; CPython does the same) over plain `std::rc::Rc`. No handle type changes, so `Rc<dyn View>`, the
`Weak` back-edges of §2, `Rc::new_cyclic`, downcasts and identity by address all keep working.

* **The registry.** An object of a collected record type is registered when it is made (`smelt_cc_new`): a `Weak`
  handle in a vector of its thread. The object keeps the number of its slot beside its `RefCell`
  (`smelt_slot` in `record_cell.rs`), so an edge to it is read while it is borrowed. When the object dies, the slot's own
  `Drop` gives it back: no memory is held for a dead object, and free slots are chained inside the vector. The
  handles have no `Drop`, so following, copying and dropping them costs what plain `Rc` does.
* **What has no slot.** A closure (`Rc<dyn Fn>`) has no room for one: a closure with a traced capture is registered by its
  address where it is built (`smelt_cc_closure`), with a `Weak` that reserves the address. An erased object or array becomes a
  candidate, by address too, when one of its handles is dropped while others remain (`smelt_cc_release`), in programs
  with an erased cycle only. Recording every one where it is made was not built: with no collector work on a drop
  at all, Hono would save 7.3 % of its instructions and 0.6 % of its cycles, and an array has nowhere to keep a slot (its buffer is a typed
  list's `Rc<RefCell<Vec<..>>>`).
* **Lists and maps** are neither registered nor bigger. In a collection, a buffer or store with one handle is part of the
  value that owns the handle: its edges are its owner's. One with several handles is a node of its own, found
  by address, as is a cell that a closure captures (a closure cannot be cleared, so what it holds has to be). A graph of
  records with lists of their own is therefore collected with plain vectors and no hash map.
* **Collection** runs when the objects made since the last one, less those that died, reach a threshold: 4096, or the
  number of objects that survived, or half the slots, whichever is most. A program whose objects die by counting never gets there.
  Closures and candidates do not say when they die, so they are swept first, and if that halves the count nothing else is done.
  A collection numbers the registered objects, the closures and the shared cells; takes each strong count; and subtracts the
  edges the nodes report. What has a count left, or cannot be read because it is borrowed, is live with everything it reaches.
  The rest is garbage: each garbage cell's traced fields are taken out (`smelt_cc_clear`) into a sink, and dropping the
  sink and the held handles frees the cycle.
* **Safe points.** A collection starts only where an object is made or a closure registered, or where an erased handle is
  dropped. The object being made is held by the frame that makes it, and so is what it was given. A cell that is borrowed
  (`try_borrow` fails) counts as live, clearing touches only garbage (no live value can reach it), and the drop cascade runs only
  generated or runtime `Drop`s. Nothing made or dropped during the cascade starts another collection.
* **The proof.** `proofs/src/Registry.antt` states both directions over any heap and any run: nothing is freed that a reference from
  outside, or one an object does not report, leads to (`freed_is_unreached`); every object nothing leads to is in the registry and is
  freed (`garbage_is_found`); a slot used again never names two live objects (`slots_name_one`). The shared cases are
  `proofs/cases/registry.json`.
* **Closures are verified, not trusted.** A closure's edges are recorded once, at creation, from its
  captures; the runtime keeps them only if the captured cells' strong counts rose by exactly the number of
  recorded edges (otherwise the closure is opaque: it keeps its targets live). An emitter that captured through
  a copy the collector cannot see therefore leaks, never frees a live value. An edge to a closure that is not
  itself registered is dropped at registration: such a closure is never a node, so the edge leads nowhere.
* **A function's own properties.** A function identity (`SmeltFunctionIdentity`, `callable_registry.rs`)
  stores the function's JavaScript properties, and a constructor's `prototype` points back at the function
  through `constructor`. That loop runs through the address-keyed callable table (§3), whose entry lives
  exactly as long as the callable it describes, so the collector reports the entry's identity as an edge of the
  registered closure it describes (`smelt_cc_identity_edge`) and clears a garbage identity's properties. A clone
  held anywhere else (a linked allocation that is not registered, a transient handle) is an external reference.

### Which types are collected

`crates/smelt-codegen-rust/src/cycle_collection.rs` builds the program's ownership graph over types and decides
what is traced; everything else stays exactly as before (byte-identical output).

* **Nodes and edges.** A type owns its parts (`Option`/list → element, `Map` → key and value), a reference class
  handle owns its record, a record owns its field types, *the function type* owns the captures of every closure
  that can outlive its frame (`closure_frame.rs`: a closure only ever called where it is built cannot), through
  a cell when the capture is shared or written after creation, and *an erased value* owns what the program
  writes into erased objects (the written local's type).
* **Early and late references.** A reference made while nothing points to its owner yet (a field a constructor
  stores, a literal's fields, a closure's captures, the value in an `Option`) leads to an older value: it is
  *early*. Every other one is *late*: the elements of a list or map, the content of a capture cell, a property
  of an erased object, and a record field the program can write after something points to the record.
  `cycle_collection/late_writes.rs` decides the last one for the whole program, by the field's name in every
  record, because the write may go through a base class, an interface or an erased view. A write whose field is
  known only at run time (`x[k] = v`, `Object.assign` through an erased view, a property definition) makes
  every field late. A constructor's own writes are late when it uses `this` in a way that may keep it.
* **Cyclic** = a strongly connected component of that graph (or a self-edge) with a late edge inside it: early
  references alone always lead to older values and form no cycle. `proofs/src/Cycle.antt` proves both
  (`early_only`, `plain_sound`), and the shared cases are `proofs/cases/cycles.json`. A binary tree whose nodes
  are only filled by their constructor therefore carries no collector; the same tree with one `node.left = x`
  outside it does.
* **Traced** = every type that reaches a cyclic node and has `SmeltCcTrace` impls (records, lists, maps,
  options, functions `Rc<F>` of any signature, erased values and erased function values, primitives as leaves).
  A garbage record is cleared by taking its whole inner value (`mem::take`, leaving the record's `Default`):
  every field at once, a bare function field included, with no field type spelled a second time.
* **Registered** = cyclic reference records, generic ones included, and the closures above.

Limits, each a leak (never an unsafety): structural views, polymorphic class hierarchies and value structs are not traced; `Set`, tuples and unions are
leaves; mutual recursion between two local closures is found only when one of them leaves its frame. A closure
that captures a callback parameter its generic function only borrows (`&F`) is not registered: it cannot
outlive the frame the borrow lives in, and naming the borrowed capture would cost the function its generics
(es-toolkit's `differenceBy` was emitted erased that way), and so is one capturing an enclosing closure's capture of such a callback (radash's `merge`: its `find` callback inside the `reduce` callback; `binds_borrowed_callback`).

### Evidence

All six cycle rows of §5, and es-toolkit's compat `curry` (a constructor `function` value read through
`instanceof`, whose `prototype.constructor` points back at it: 77 / 302 MB before the identity edge, 63 / 245 MB
on main), are flat with the collector (release build, peak RSS, N = 20k / 80k, output equal to
Node): parent ↔ child 4.1 / 4.2 MB, record function field 6.1 / 6.2 MB, `this.handlers` 5.2 / 5.5 MB, closure in
its `Map` 11.3 / 11.4 MB, self-recursive closure leaving its frame 9.5 / 9.9 MB, erased objects 6.4 / 6.3 MB, compat `curry` 11.3 / 11.4 MB.
CPU (user + system, the minimum of 7 interleaved runs at 80k, main → collector): parent ↔ child 0.12 → 0.22 s,
record function field 0.06 → 0.06 s, `this.handlers` 0.09 → 0.11 s, closure in its `Map` 0.09 → 0.11 s,
self-recursive closure 0.06 → 0.07 s, erased objects 0.22 → 0.16 s (main pays page faults for the memory it
leaks). About 100 ns per freed node. Corpus test suites (generated crates' `cargo test`, the minimum of 3
interleaved runs, main → collector, pass/fail identical): radash 0.12 → 0.13 s, date-fns 0.17 → 0.17 s, remeda
5.89 → 5.78 s, ts-pattern 0.77 → 0.80 s, hono 31.8 → 30.5 s, es-toolkit 0.27 → 0.27 s; typedness and es-toolkit's
avoidable erasure are identical. The shipped hono_crud server carries the collector and stays flat at 13.1–13.3 MB RSS over 200k mixed requests. A program with no provable cycle is byte-identical to its output without
the collector, so it pays nothing.
`tests/runtime_tiers/cycle_collection_runtime.rs` pins each row (peak live heap at N and 4N, counted by a per-thread
allocator); planted defect: `smelt_cc_collect` returning before tracing fails it (parent ↔ child peaks at 3.5 MB at 5k and
14.2 MB at 20k iterations), and dropping the function-identity edge (`smelt_cc_identity_edge`) fails
`a_constructor_prototype_pointing_back_at_its_function_is_freed`. The runtime's unit tests
(`cycle_collector.rs`) cover a reachable cycle surviving, a borrowed cell never being cleared and a capture the
closure does not own not being an edge.

## 7. Defects found on the way (not leaks)

* `this.em.emit(..)` with a listener that writes the instance panicked with "RefCell already borrowed": the
  emitter read out of the field (`x.0.borrow().em.clone()`) was the receiver of the `emit` call, so its `Ref`
  temporary lived across every listener call. Fixed: the emitter is bound in its own statement first
  (`event_emitter_op_expr`), so the borrow ends before any listener runs.
* A self-recursive `const` arrow declared in a loop body or a block (`for (..) { const down = (x) => x <= 0 ? i
  : down(x - 1); .. }`) lowered its self-reference to the unresolved-global fallback and every recursive call
  returned `NaN`. The function-body path reserves the binding before the statement; the nested-block path did
  not. Fixed: a nested block reserves a self-recursive arrow's binding at the block's entry, and the arrow's
  declaration assigns that binding instead of opening a second per-iteration one
  (`predeclare_forward_referenced_locals_where`, `local_arrow_callback_declaration`). Example
  `204_self_recursive_arrow_in_a_block`.

## 8. Review of the A1 design (object-literal methods, `decisions-2026-11.md` §A)

A1 binds each method of an object literal to its object through a `Weak` created by `Rc::new_cyclic`. Measured
against §2 and §4:

* **The back-edge is right**: a method is stored in the object it captures, the W1 shape. A strong capture would
  leak every literal with a method that reads `this`.
* **Escapes must be handled, or a method panics instead of leaking.** The decision keeps the original object as
  `this` for a detached method (`const f = c.inc; f()`) and for a spread copy's methods (`{ ...c }`). With a
  `Weak`, both outlive `c` as soon as `c`'s last handle drops, and the upgrade then fails (a panic, where
  JavaScript would run the method). A1 needs W1's escape handling: a `Drop` on the literal's record handle that
  pins it when a method closure is still shared at the last handle (`SmeltClosureShare`), erasure wrapping each
  method value to hold the object (`smelt_keep_receiver_alive`), and a pin when a shared method field is
  overwritten. With those, a detached method keeps its object alive exactly as JavaScript's strong reference
  would, and the common case (methods only called through the object) is freed.
* **Tests to add with A1**: the §4 rule-5 probe (a `Weak` to the literal is dead after its last handle drops,
  with methods that read `this`), plus a detached method and a spread copy called after the original is
  dropped (they must run, not panic).
