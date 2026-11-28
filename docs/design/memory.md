# Memory: who owns what in a generated program

Status: rules in force (they describe `main` after the branch that added this file), plus one open proposal (§6)
that needs the project owner's review before any implementation.

A generated program frees memory the way a hand-written Rust program does: by ownership and reference counts
(`Rc`), with no tracing collector. JavaScript frees an object when it becomes *unreachable*; reference counting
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
| reference class instance | `Name(Rc<RefCell<NameInner>>)` | every binding, field, list slot, capture: strong |
| record / interface value at a reference slot | `Rc<RefCell<..>>` or `Rc<dyn ViewTrait>` (`record-identity.md`) | strong |
| list, map, set | `SmeltList` / `SmeltJsMap` / `SmeltJsSet`: `Rc<RefCell<storage>>` | strong |
| erased object / array | `SmeltObject` / `SmeltArray`: `Rc` store | strong |
| closure | `Rc<dyn Fn ..>`; each capture is a strong clone (or a shared capture cell) | strong |
| promise | `SmeltFuture`: shared state + waiter list | strong; waiters are taken (dropped) when it settles |
| timer | entry in `SMELT_TIMERS` | strong until it fires (`setTimeout`) or is cleared |
| module global | lazy `thread_local!` slot | for the whole program, as a JavaScript module binding |

Strong is the default because it is what JavaScript means by holding a reference, and because a weak edge is only
correct when something else is guaranteed to keep the target alive whenever the edge is followed (§2).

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
| W7 | self-recursive closure → its own binding cell | `const f = (x) => .. f(x - 1) ..` in a function | `capture_analysis.rs` (`closure_capture_is_non_escaping_self_reference`), `CellUpgrade::SelfRecursive` | weak only while the closure value never leaves the frame: in the frame every read of the binding is a call of it (or its own definition's capture); in its own body it is called, or captured by a closure the call creates (a `flatMap` callback, `next` in Hono's `compose`), and a running async body keeps the cell alive across its awaits (`smelt_keep_alive`). A returned closure, or one pushed, stored or passed on, keeps the strong capture (it works, and leaks; §5). Before this branch only closures the MIR escape pass saw *returned* were excluded: `fns.push(f); return fns` panicked on the next recursive call, and es-toolkit's compat `curry` returned its self-reading `wrapper` with a weak self-binding |

Qualification is *structural*, never by name: W1/W3 qualify on "the closure's only use is to be stored into (or
registered on) a field of the instance it captures, in the constructor, and nothing else writes that field". A
closure that does not qualify keeps its strong capture and its cycle (§5): correctness first.

## 3. Side tables

A runtime `thread_local!` map is a root: everything its values reach lives as long as the entry. So an entry
must die with the object it describes. The forms in force:

* **Address-keyed** (`SmeltAddressTable`, `callable_registry.rs`): the entry owns a `Weak` of the allocation its
  key names, which also reserves the address (no reuse while the entry exists). An amortized sweep at 4× the live
  size removes dead entries and cascades until a pass frees nothing.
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
   back-edge (§2) and qualify it structurally with escape handling, or keep it strong and list the shape in §5.
   Never make a capture weak without a proof that the target is alive whenever the closure can run.
3. **Release continuations at settlement.** A promise, emitter or stream that runs callbacks must drop them when
   they can no longer run (settled, removed, aborted), not when the owner is dropped.
4. **Interning is fine; per-value entries are not.** A table may hold one entry per program-text constant (a
   class, a key spelling, a pattern); an entry per runtime value needs §3.
5. **Measure it.** A leak fix comes with a deterministic probe (an entry count after N iterations, or a `Weak`
   that must be dead after the last strong handle drops), and with the probe's failure checked by restoring the
   leak. The runtime tiers that hold these probes: `tests/callable_object_identity_runtime.rs` (W1, W2, W4, W5,
   the address tables), `tests/memory_ownership_runtime.rs` (W3, W6, the prototype table, the request signal).

## 5. Cycles that still leak (measured)

Probe program: one TypeScript file per shape, run at N and 4N iterations, peak RSS from `/usr/bin/time -v`
(release build of the generated crate, `main` at `00898cd18` vs this branch). A flat row is freed; a row growing
with N leaks.

| shape | source | main N=20k / 80k | branch N=20k / 80k |
| --- | --- | ---: | ---: |
| `Object.create(proto)` per iteration | side table | 17 / 55 MB | 4.6 / 4.7 MB |
| `new Request(url).signal` per iteration | side table | 21 / 71 MB | 4.2 / 4.2 MB |
| listener on the instance's own field emitter (W3) | cycle | panicked (§7); 37 / 133 MB once the panic is fixed | 4.5 / 4.5 MB |
| record literal whose function field is assigned a closure capturing the record (`b.get = () => b.data`) | cycle | 17 / 58 MB | unchanged |
| parent ↔ child links (`child.parent = this; this.children.push(child)`) | data cycle | 37 / 134 MB | unchanged |
| method pushing a closure capturing `this` into `this.handlers` | cycle | 21 / 70 MB | unchanged |
| closure stored in a `Map` it captures | cycle | 26 / 92 MB | unchanged |
| erased objects referencing each other (`a.b = b; b.a = a`) | data cycle | 37 / 137 MB | unchanged |
| self-recursive closure that leaves its frame (returned, or pushed into a returned list) | cycle (W7 keeps it strong) | not measured | unchanged |
| class-field arrow passed as a callback, bound method, promise chain | — | flat (4.1–4.4 MB) | flat |

The hono_crud servers do not reach any of these: on `main` at `00898cd18`, 100k mixed requests (`GET /todos`,
`/todos/1`, `/todos/abc`, `/nope`, `PATCH /todos/1`) keep the shipped server (Hono 4.13.7, `node:sqlite`) flat at
17–19 MB RSS and the staging server (Hono 5 rc, in-memory store) flat at 10 MB.

Why the remaining rows are not given weak edges: none of them is a back-edge that a structural rule can prove.
`child.parent` may be the only path to the parent (`const c = root.children[0]; root = null; c.parent`), and a
closure pushed into a list can be moved back out (`pop`, `splice`, `shift`) without any handle seeing it, so a
drop-time share check is not sound for containers the way it is for a single field. Making these edges weak would
turn a leak into a wrong answer or a panic, which §4 rule 2 forbids.

## 6. Proposal (needs review): collect the cycles reference counting cannot

**Not implemented. Stop here for the owner's decision.**

The rows of §5 are ordinary JavaScript: trees with parent links, objects that point at each other, callbacks
that reach their owner. A hand-written Rust port would restructure them (an arena with indices, `Weak` parents
chosen by a human who knows the access pattern). A transpiler cannot know the access pattern, so the options are:

* **P1, synchronous cycle collection over reference cells (recommended).** Bacon–Rajan trial deletion, the
  algorithm CPython and `bacon-rajan-cc` use: when a reference cell's strong count is decremented to a non-zero
  value, it becomes a *candidate root*; periodically (amortized, like the side-table sweeps) the collector
  subtracts internal references by tracing candidates' fields and frees the subgraphs whose counts reach zero.
  It needs a `Trace` impl for every generated reference type (derivable: the emitter already knows every field
  type) and a different handle type (`Cc<RefCell<T>>` instead of `Rc<RefCell<T>>`) only for classes and records
  the emitter finds on a possible cycle (a field type that can reach its own type, or a closure field). Acyclic
  types keep plain `Rc`, so programs without cycles pay nothing. Cost: a representation change for cyclic types,
  a dependency (or ~600 lines of runtime), and pause times bounded by the candidate set.
* **P2, request-scoped arenas.** Allocate every value created while serving a request in an arena freed when the
  response is sent. Fits servers only, and is unsound for anything the request stores globally (caches, the
  todos array).
* **P3, document and stop.** Keep §5 as the profile's limits and reject (at build time, as a warning) the
  shapes a structural check can detect (`x.f = this` into a value `this` also stores).

Recommendation: P1, scoped to the types the emitter can prove cyclic. It is the only option that keeps
JavaScript's semantics for every row of §5 without a human choosing which edge is weak.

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
