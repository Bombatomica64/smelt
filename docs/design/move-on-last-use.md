# Move on last use

A hand port of TypeScript to Rust passes a value on by moving it at its last read and
borrows it wherever it is only inspected. Smelt's source languages have reference
semantics and a collector, so HIR→MIR lowering reads every value as `copy`, and a `copy`
of a place renders as `.clone()`. This page states the rule that turns those copies into
moves and borrows, where each half lives, and what guarantees it.

## The rule, in two layers

**MIR decides ownership** (`crates/smelt-mir/src/opt/move_on_last_use.rs`). A read
`copy %x` becomes `move %x` when `%x` is dead on every path out of that program point.
Liveness is a backward dataflow over the CFG of every function **and every closure body**:

* every terminator edge, per edge: a call's or await's destination is written only on its
  normal edge, so its unwind edge keeps the *old* value live (`xs = grow(xs)` in a `try`
  whose `catch` reads `xs` keeps the argument a copy);
* a generator `yield` statement's catch and finally continuations, which no terminator
  spells (`gen.throw()` resumes in `catch`, `gen.return()` runs `finally`);
* loop back-edges (a value read by the next iteration stays live).

A parameter is convertible like any other local. A capture of a closure body is never
moved: the environment outlives one call, and the next call reads it again. The operand
must be a bare local read exactly once in its statement.

**A captured variable**, in the body that makes the closure. What the closure has of it
depends on what happens to it once the closure is made:

| After the closure is made | The closure has | The closure's own copy | The body's last read |
| --- | --- | --- | --- |
| nobody assigns it | the value | goes, if the body does not read it again | a move |
| a closure assigns it (`SharedLocals`) | a cell, shared with the body | goes, if the body does not read it again | a copy of what the cell holds |
| the body assigns it (`capture_paths::reassigned_after`) | the same cell | stays: the body needs its handle | a copy of what the cell holds |

The first row rests on the proof that a closure may copy the variable at all
(`copied_sound` in `Captures.antt`): from then on it is the closure's own, and the body's
variable is one more local. Only the settled run says so, the last one: an earlier pass
that takes a move for the end of a variable would forget the closure.

**The emitter honours it** (`crates/smelt-codegen-rust/src/emitter`):

* a closure starts with a line for each variable it copies (`let x = x.clone();`), and
  none for one it takes, or for a number, which `move` copies (`taken_captures.rs`);
* a list operation, or a text's replacer, writes the closure it calls in its own place,
  and the closure has no variable then. What it captured is read there, later than MIR
  says. If the body can have given one of them up by then, the operation names the
  closure's variable;
* an owned use takes the owned read `operand_expr`: a `move` is the place itself, a `copy`
  one `.clone()` and never two (`RustExpr::cloned_value` collapses a second copy). The
  optional unwrap after narrowing (`x.expect(..)`), `??` (`x.unwrap_or(..)`, `x.or(..)`) go
  through it, so a narrowed optional's last read is unwrapped in place;
* a read-only use reads the place without copying: type-tag and presence tests
  (`x.is_none()`, `matches!(x, ..)`), `== Some(..)`, the borrowed right side of a string
  `+` (`a + &b`);
* a `move` Rust cannot take still copies: a place behind a shared capture cell, a
  possibly-unbound binding, a binding the function only borrows (a `&self` receiver, a
  parameter spelled `name: &T` or `name: &mut T`). An owned parameter (`name: T`) moves at
  its last read like a local.

## A part of a variable

`const words = card.words` takes the list out of `card` when nothing reads `card.words` again, although
`card.title` is still to be read. The sharing answer decides it (`docs/sharing.md`): a site that hands a part to an
owner without a copy moves it, and so does the site of a reference that is the last to need the part, for the locals
that cannot be a reference in the generated code. `crates/smelt-mir/src/sharing/moves.rs` then writes the moves into the
program that is emitted. A read of the whole variable, a call of a function found in it included, is a read of each part.

| Where the part is read | What the Rust does |
| --- | --- |
| in a loop, from a variable each turn makes or writes again | moves it out |
| in a loop, and the next turn reads the same variable | copies it |
| in a `try` whose `catch` or `finally` reads it | copies it |
| a closure holds the variable, or the body is the closure's | copies it: the closure reads it whenever it runs |
| in an object behind a handle (`Rc`), so in every one with a `Drop` | copies it: the object keeps its field |
| through a getter, or a name that a getter has anywhere in the program | runs the getter |
| a list pushed to and put back (`store_back`) | copies the handle: the emitter leaves the write out |

Rust takes no part out of a type with a `Drop`. Smelt writes one only for the object behind a handle, never for
a record or a tuple held by value. A mistake in the rule is a use of a moved value, so the program does not
compile; `Settled.settled_valid` and `Settled.last_need` of the proofs are the rule itself.

## Requirements

*Behaviour.* JavaScript values are either immutable (strings, numbers) or shared handles
(`Rc` lists, maps, records, promises, class instances). Moving a handle instead of cloning
it hands over the same object, so the program cannot observe the difference — **provided
no later read of the moved binding exists**. Rust's borrow checker rejects any such read
(use after move), so an unsound move is a compile error, never a changed value; a move
of a value type that is later read cannot compile either. The liveness above exists so
that valid source never produces that compile error.

*Type preservation.* The rule changes no type: `move` and `copy` of a place have the
place's type; a borrow is used only where the consumer takes `&T` (methods on `&self`,
`==`, `matches!`). A by-reference parameter is dereferenced (`(*name)`) where a `T` is
compared, never borrowed twice.

## Evidence

* `smelt-mir` unit tests (`move_on_last_use_*` in `crates/smelt-mir/src/lib.rs`): earlier
  reads stay copies, loop-carried values stay copies, a closure temporary moves, a closure
  body never moves what it captured, a call argument its `catch` reads stays a copy, a value a `yield`'s
  `catch` reads stays a copy, a parameter moves at its last read.
* Planted defect (2026-12-04): dropping the `yield` catch/finally edges from liveness makes
  `move_on_last_use_keeps_a_value_a_yields_catch_block_reads` fail (`len move %0` before
  the yield); restored, it passes.
* Node parity fixture `move_on_last_use` (`crates/smelt-transpiler/tests/fixtures/node-parity`):
  loop back-edges, captures read across calls, `finally`, a throwing call redefining its
  own argument inside `try`, a generator resumed into `catch`, `await`, short-circuit,
  switch fallthrough, aliasing through a field and an element, `this`, narrowed
  optionals — compiled and diffed line by line against Node.
* Node parity fixture `closure_captures`: a closure that is the last reader, that is not,
  that shares a variable with the body or a sibling, made in a loop, a branch or a `try`,
  inside another, async or a generator, called by a list or a replacer.
* Node parity fixture `given_up_parts`: each row of the table above, with the text of the Rust.

## Not covered yet

A borrowed parameter (`&self`, `&T`, `&mut T`) is still copied at its last read; a hand
port would pass the borrow on where the callee takes one. A narrowed
optional read several times is copied at every read but the last; a hand port binds it
once (`if let Some(current) = current`). Field and element projections are never moved
(Rust cannot move out of a borrowed place).
