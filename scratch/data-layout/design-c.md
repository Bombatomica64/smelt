# C: a record kept in one list or Map is stored there directly (draft, 29 Dec 2026)

**Today.** `classify.rs::reference_classes` lifts a record type to a handle (`Name(Rc<RefCell<NameInner>>)`) when any of
about 15 triggers holds. A type lifted *only* by field writes is the candidate: every other trigger (identity comparison,
class keys, views, presence fields, virtual slots, statics, exceptions, lossy upcasts, object text) needs one shared object.

**New answer per type: value | row | handle.** `row` = a plain struct in its container; a local that names an element holds
where it is (container, index), not the element. Every access goes through the container: `items.borrow()[i].qty`.

**The type is a row when, for every value of it in the program:**
1. it is made by a literal or constructor and stored at most once (one `push`/`set`/element), its name not used as an
   owner afterwards; a value never stored stays a plain local;
2. it is never erased, compared by `===`, captured by a closure, thrown, or held in a field of another object;
3. every other name of it is a loan of one container: `xs[i]`, `map.get(k)`, a loop variable, a callback's element;
4. a loan is not used after a write that may move or replace elements of that container under ANY of its names
   (set, removal, reorder, `clear`). A push keeps loans valid: they are indices, not references;
5. a temporary list of loans (`[...L]`, `L.filter(..)`) is a loan of all of them, by rule 4.
Joins of branches only lose facts. Searched: 428,028 states to depth 9 (`facts/inline.py`); each clause dropped = counterexample.

**Where.** Fact: a pass in `smelt-mir` beside `sharing/`, reading its operation table (`uses.rs`: held or looked at) and
`list_borrow::writes_between`, with "which writes end a loan" passed in. Answer: a new field of `RepresentationPlan`, decided
before generics, since it changes a type's Rust spelling. Emitter: only `place.rs` (read/write of a loan) and the binding
of a loan read the answer.

**Proof (AnTT), new module.** Statement: for every program that passes the check and every run, each usable name reads what
the JavaScript heap reads. Model = the state of `inline.py` with lists of any length; the invariant is its `ok`.

**Open.** (a) `list.map(x => ({...x}))`-like callbacks: element lent by index or by `&`? (b) Map: index of `IndexMap`
moves on `shift_remove`; the key is stable, costs a hash per access. (c) async bodies: a loan across `await` = kill.
(d) which measured types qualify: list the sites, send them to shared-reads.
