# Which values are handed on without a copy

`y = x` in the source shares a value. Rust copies it, moves it or borrows it. `smelt-mir/src/sharing`
decides which, for the whole program at once, so that as few places as possible copy. This page says how
a program is read into the model that the proofs are about ([`antt-proofs.md`](antt-proofs.md), modules
`Sharing`, `Settled` and `Fewest`), and what the model leaves out.

`smelt sharing-report Smelt.toml` prints the numbers for a project (`--library` when other crates call it).
The generated functions take their parameters as the answer says: by value, or by `&`. Every row below is
part of the same table, so a later pass can read it.

## The model

A function has **names** and **sites**. A name is a local, a parameter, or a place that keeps a value. A
site hands the value of one name to another. Two things are decided: whether each name **owns** its value or
is a reference, and whether each site **copies**. A site that does not copy moves into an owner and borrows
into a reference. An argument of a call and the parameter it fills are decided together: a signature
says it for both.

## What each MIR operation becomes

| MIR | Steps |
| --- | --- |
| `y = x`, same type | a site from `x` to `y` |
| any other `y = op(..)` | what the operands say, then a new value for `y` |
| an operand the operation holds on to, or makes its result of | a site into a name of its own that owns |
| a value of a type parameter that the operation asks about | the same: the question is put to the erased value, and the conversion takes it |
| the same value tested for `null` or `undefined`, or looked for among others | a look: its type answers |
| the operand an operation writes into and gives back (`Object.assign(x, ..)`) | a look, the write, then a site into the result |
| any other operand | a look at the name |
| `return x`, `throw x`, `await x` | a site into a name that owns |
| a condition, a `switch` | a look |
| a call of a known function | one site for each argument whose type is the parameter's, the writes, the looks, then the call |
| any other call | a site into a name that owns for each argument, a look at the callee |
| the result of a call, a caught exception | a new value, on that edge only |
| `x.f = v`, `x[i] = v`, `xs.push(v)` | `v` as an operand, then the write (below) |

"Makes its result of" is `xs.concat(ys)`, `xs.slice(i)`, `[...xs]`, `xs.with(i, v)`, `a + b` for the text
`a`, and the values of a set or a map: the emitter takes the contents of a value that nothing else holds. It
reads them where the value is used again, and in a map of texts, whose hidden keys it passes over.

A generic function holds an argument as it is: `string[]` given for a `T[]` has the type of the parameter, once
`T` is what the call makes it. A union given for a bare `T` is erased on the way, so that argument is held.

Which operands an operation holds on to is the table in `sharing/uses.rs`. It names every operation and has
no default row, so a new operation does not compile until it has an answer. A wrong row costs a
copy and changes no result.

**A write through a name** depends on the type:

- **a handle** (a list, a set, a dictionary, a map, a function, an untyped value, a promise, a generator, an
  instance of a class that is emitted as one): every holder sees the write, whether it has its own handle or a
  reference to one. The write is a *look*. Only `x = other` changes such a variable;
- **any other value** is held in the variable itself (a plain record, a tuple). Its holder alone may see
  the write, so it is a *change*: no reference to it may be used afterwards, and no reference may write.

A type is a handle only if `is_handle` in `sharing/signatures.rs` lists it, and that match names every type
too. A change that is taken for a look does not give a wrong value today: the pass lends and moves whole
variables, and rustc refuses to write one that is lent or gone. The row will matter once a pass moves
or lends **inside a field**, behind a handle, where rustc sees no more than the handle.

Which parameters a function writes into is found once, in `written_parameters.rs`. The emitter writes `&mut` by
it and the pass takes its signatures from it. It follows calls, callbacks and the operations that can throw.

## What is settled beforehand

The answer is the cheapest **given these signatures**:

| Parameter | Taken |
| --- | --- |
| of a function that another crate may call: an export of a library | owned |
| of a method that overrides or is overridden, or of a class with an interface | owned |
| of a method named by a protocol, a property or a decorator, or as Python names its own (`__add__`), or called by its name alone | owned |
| of a constructor that a derived class or a class value runs | owned |
| of an `async` function or a generator, whose body outlives the call | owned |
| a rest parameter | owned |
| of a closure, which is called through a value | owned |
| the receiver of a method | by reference |
| a value that is no handle and that the function writes into | by a reference that writes |
| a parameter whose type Rust copies for nothing, or that a closure of the function holds | owned |
| a local that is no parameter | owned |

The last row is a limit of the emitter and not of Rust. A reference to a value made on one branch only
(`c ? data : data.toLowerCase()`) needs a hidden variable that keeps the value, which it does not write yet.

A function used as a value is not in the list: its value is a closure that calls it. In an
application nothing is called from outside, so its exports are decided like any other function. Every
name of a generator owns.

## What is outside the model

Each of these is a copy whatever the answer says, or keeps the treatment it has:

- a value read out of a **field or an element** (`xs[0]`, `xs?.[0]` and an item of a pattern alike), or out of a **module variable**, which go on holding it;
- a variable that a **closure** holds too: the closure may write it whenever it runs. This is stricter than Rust
  where nothing uses the variable after the closure is made, and the closure could take it. The MIR of a closure
  does not say so, and the emitter may write one closure twice;
- a parameter taken by **a reference that writes** (`&mut`): the caller's variable counts as changed by
  the call, and the callee hands on copies of it;
- a variable that **may have no value yet**;
- a result that borrows from an argument: every function gives a value of its own.

The report counts the first four by reason.

## How the cheapest answer is found

1. Start with no copy, every open parameter lent and every local owned.
2. Look for clashes. Each needs some choices to be as they are, and so gives a clause: one of them has to be
   different. The path of a clash does not depend on the answer, so a clause holds for every answer.
3. Find the cheapest choices that satisfy the clauses, for each group of choices that have clauses in common.
   A group that takes too many steps is **cut**: it keeps the best answer found so far, or else the first one
   found after that. The other groups are not touched, and `smelt sharing-report` says how many were cut.
4. Look at the functions that changed again, until no clash is left.

Step 3 is a branch and bound. The tests look for the same answers with A* and by trying every answer, on the
shared cases and on random programs.

The best answer is, in this order (decided 28 December 2026):

1. the one with the fewest places in the code that copy;
2. among those, the one whose copies are estimated to run least often;
3. among those, the one with the fewest copies where the program has none today, so that the output does not
   move without a gain;
4. the one found first when the choices are tried in the order of the program.

Nothing depends on a hash order or a clock, so the answer does not change from one run to the next.

The clauses are only part of what a right answer must satisfy, so where no group is cut no right answer costs
less than the last one found. **Nothing relies on this search for soundness**: `settled` checks the final answer, and
`Settled.settled_valid` is about that check. That the answer is the *cheapest* rests on the search,
except in groups with as many conflicts that have no site in common as the answer has copies:
`Fewest.at_least` proves those.

A copy is estimated to run 10 times for each loop around it, times the calls of the function. Functions that call
each other in a circle count as one more loop. The estimate only chooses between answers with as many copies.

## Checks from outside

`smelt copies-report Smelt.toml dist-smelt/src` counts the places that copy, by reason, how often they are
estimated to run, and the `.clone()` calls the generated crate writes. CI refuses a rise of any of the three
totals on es-toolkit, remeda and hono (`blocker-logs/copies-baseline-*.json`).

`scripts/force_copies.py <crate>` takes every copy out of a generated crate, puts back those rustc asks for,
and lists the rest. It knows none of the reasons above, so what it lists is where the compiler could still
do better, or where Rust accepts a program that means something else.

`scripts/forced_parity.py <smelt>` does it for the parity programs and runs each without those copies, and
`scripts/split_copies.py` splits them. That a program prints the same without a copy does not prove the copy
needless: a rule is loosened only with its proof or its exhaustive test, never because of these runs.

## An operand is written once

The pass answers for the uses in MIR, where an operation reads an operand once. That the emitter also *writes* it
once is a duty of each template, and nothing in the emitter checks it. What happens when a template writes it
twice:

- **A value handed over** (its last use): rustc refuses the second move, so the program does not compile. It
  never runs with a wrong value. Two reads of separate parts of one tuple, or one read in each arm, are no
  second move.
- **A type that Rust copies by itself** (`f64`, `bool`): rustc says nothing. Both reads give the same value: the
  operand is a variable, and nothing writes it between two reads of one operation.
- **A call written twice** is not refused, and runs twice. No operand of MIR is a call, so the pass never decides
  about one; but a conversion can be given the text of a call (the answer of a function that is being adapted),
  and one that writes it for each item of a tuple calls it for each. A conversion that reads its input more than
  once binds it to a name first.

## What could still go

"Fewest" is said of the sites of the model: the places where one variable hands its value to another, given the
signatures above. It says nothing of a copy that is no such site, and those are most of what rustc does not
ask for:

| Copies rustc does not ask for | All | Distinct texts |
| --- | --- | --- |
| a field or an element behind a shared handle | 3,150 | 1,903 |
| a closure's own copy of what it captures | 1,711 | 513 |
| a name in a conversion or in the runtime | 1,655 | 640 |
| the emitter's own, of a variable | 1,220 | 624 |
| a field held in the variable itself | 869 | 487 |
| a value just made, or in brackets | 677 | 300 |
| kept by the pass: captured | 108 | 85 |
| kept by the pass: used again | 75 | 64 |
| kept by the pass: referred | 21 | 16 |
| kept by the pass: signature | 4 | 4 |
| kept by the pass: written | 1 | 1 |

Of 82,034 copies in 1,436 parity programs, 9,491 are not asked for, and no program prints anything else without
them (29 December 2026, `scripts/forced_parity.py`).

- **A name in a conversion.** The name a conversion binds is an owned value (`RustExpr::bound`): its last read gives
  it up. What is left reads the name more than once, or binds a reference, where the copy is of what it refers to.
- **The emitter's own.** The pass keeps no copy of the variable, and the template writes one: most often `Some(x)`
  or a `match` built only to compare, whose Rust takes a value.
- **Used again.** An operation is one step: what it holds on to is handed over first, and what it looks at is
  looked at after. `o.m()` on an untyped `o` reads the function out of `o` and then gives `o` as `this`, so `o`
  counts as used again by the operation itself.
- **Captured.** A variable that a closure holds is copied everywhere, also after its last use. The model does not
  say of a closure whether it took a copy of its own or shares a cell with the variable.
- **Referred.** A value that is only lent, given to a conversion written for a value of one's own.
- **Signature.** A function of the runtime, or one that code out of view may call, says how it takes the value.
- **Written.** A parameter taken by a reference that writes: the function hands on a copy of it.
- **A field held in the variable itself.** Its last read takes it out
  ([`design/move-on-last-use.md`](design/move-on-last-use.md), "A part of a variable"). What is left is lent to a
  function, or read by a conversion. Next: the same clauses, about a path of a name instead of a name.

## Considered, not built: a record copied because nothing can tell

`const p: Plain = raw`, where `raw` has no static type, makes `Plain` a record stored by reference, because `p` is
the object of `raw` (`untyped_builds.rs`). A copy would do where the program cannot tell it from the object. Storage
is chosen per type, so the question is asked of every value of the record in the whole program, and of all it holds.
A copy can be told by:

| What tells it | Where it happens |
| --- | --- |
| 1. a write or a removal of a declared property, on either side | also in callbacks and in code called through a value |
| 2. its identity | `===`, `includes`, a key of a `Map`, `Object.freeze`, `instanceof`, `WeakRef` |
| 3. a read of the whole object | made `unknown`, seen as another type, spread, cloned, printed, as JSON; handed to code outside the program |
| 4. a getter or a `Proxy` | it runs once for a copy, and at each read otherwise; a write to a prototype counts too |
| 5. when a wrong value throws | a copy checks every property at once, the object only the one that is read |

Counted on 29 December 2026, over the records that this rule alone stores by reference:

| Program | In the library | In its tests only | Library records that pass 1 to 4 | Also 5 |
| --- | --- | --- | --- | --- |
| es-toolkit | 1 | 0 | 0 (installs property descriptors) | 0 |
| Hono | 3 | 0 | 2 | 1 |
| Remeda | 1 | 0 | 0 (makes accessors) | 0 |
| date-fns | 1 | 0 | 1 | 0 |
| ts-pattern | 0 | 21 | 0 | 0 |
| radash | 0 | 0 | 0 | 0 |

Row 5 leaves the one record whose only property is `unknown`: a value read out of an untyped object may have a wrong
type in any other. So the fact, with its proof and a table of what each operation observes, would free three records at
most, and one with the timing of errors kept. A use where nobody else holds `raw` is cheaper to see
and can be looked at alone, if building such records ever costs a program time.
