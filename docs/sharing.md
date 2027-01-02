# Which values are handed on without a copy

`y = x` in the source shares a value. Rust copies it, moves it or borrows it. `smelt-mir/src/sharing`
decides which, for the whole program at once, so that as few places as possible copy. This page says how
a program is read into the model that the proofs are about ([`antt-proofs.md`](antt-proofs.md), modules
`Sharing`, `Settled` and `Fewest`), and what the model leaves out.

`smelt sharing-report Smelt.toml` prints the numbers for a project (`--library` when other crates call it).
The generated functions take their parameters as the answer says: by value, or by `&`. A local that is given an
element of a list, or a field of a record, is a reference to it where the answer says so. Every row below is part of the same table, so a later
pass can read it.

## The model

A function has **names** and **sites**. A name is a local, a parameter, or a place that keeps a value. A
site hands the value of one name to another. Two things are decided: whether each name **owns** its value or
is a reference, and whether each site **copies**. A site that does not copy moves into an owner and borrows
into a reference. An argument of a call and the parameter it fills are decided together: a signature
says it for both.

What a name holds has **parts**: a field of a record that is no handle, an item of a tuple, and the parts of those. A
part is a path of fields, and every step names one: the empty path is the whole. A site hands on a part as it does a
whole value: `name = user.name` moves the name out, borrows it, or copies it. Two parts beside each other have
nothing to do with one another. A part and what is around it do: after a part has been moved out, the whole cannot be
used, and neither can what is further in. Storing a part (`user.name = v`) gives it back, and asks that nothing around it
is gone, as rustc does (E0382).

What is behind a handle is no part of the variable that holds the handle. Someone else may have the handle too, so
nothing is moved out from behind it. That also leaves out every type with a `Drop`, whose fields Rust does not let go
(E0509): the generated ones are all handles.

A site can also take an **element** from behind a handle: `item = xs[i]`. Without a copy the name it fills is a
**guard**, a reference to the element where it is (`Ref` in the Rust). Others hold the list too and may write it, so
the program says at which steps they may (`ends`), and no guard may be used after one. An element is never moved out. The
variable a guard was reached through stays as it is while the guard is used: another list is not put in it, and it is
not given away. That holds along the whole way, for an element of an element too, and a guard is not replaced by one that was
reached through itself (`node = node.children[0]` in a loop copies the handle).

The **value a `Map` has for a key** is taken in the same way: `order = orders.get(id)`. There may be none, so the name it
fills holds a value or nothing, and the generated variable is an `Option<Ref<V>>`. The value itself, `order` after
`if (order === undefined) return`, is a part of that name: a site hands it on, to a reference or to the parameter of a
function that only looks at it. One that a program keeps, or needs after the `Map` may be written, is copied at the lookup.

## What each MIR operation becomes

| MIR | Steps |
| --- | --- |
| `y = x`, `y = x.f` and `y = t[0]` of a tuple, same type; the first value of `y` or a later one | a site from the variable, or that part of it, to `y` |
| `y = xs[i]`, an element of the type of `y` | an element from `xs` to `y`, at a site |
| `y = m.get(k)` of a `Map` in TypeScript, `y` of the type of its values or `undefined` | an element from `m` to `y`, at a site |
| `z = y` for such a `y`, `z` of the type of the values | a site from `y` to `z` |
| `y = x` narrowed to some records of its union, only to read one field that each of them stores (`arm_fields.rs`) | a look at `x`, then a new value for `y`: the field |
| any other `y = op(..)` | what the operands say, then a new value for `y` |
| an operand the operation holds on to, or makes its result of | a site into a name of its own that owns |
| a value of a type parameter that the operation asks about | the same: the question is put to the erased value, and the conversion takes it |
| the same value tested for `null` or `undefined`, or looked for among others | a look: its type answers |
| the operand an operation writes into and gives back (`Object.assign(x, ..)`) | a look, the write, then a site into the result |
| any other operand | a look at the name |
| `return x`, `throw x`, `await x` | a site into a name that owns |
| a condition, a `switch` | a look |
| a call of a known function | one site for each argument whose type is the parameter's, the writes, the looks, then the call. For `xs[i]` the site takes an element |
| anything that may write the list `xs`, or waits | the end of the elements taken from `xs`, before its operands and again before its looks |
| any other call | a site into a name that owns for each argument, a look at the callee |
| the result of a call, a caught exception | a new value, on that edge only |
| `x.f = v`, `f` a part of `x` | `v` as an operand, then a store into that part |
| any other `x.f = v`, `x[i] = v`, `xs.push(v)` | `v` as an operand, then the write (below) |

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
  the write, so it is a *change* of the part that is written: no reference into that part, or to what is around it, may be
  used afterwards, and no reference may write.

A type is a handle only if `is_handle` in `sharing/signatures.rs` lists it, and that match names every type
too. A change that is taken for a look does not give a wrong value: the pass moves and lends only what a variable
holds itself, and rustc refuses to write a part that is lent or gone.

Which parameters a function writes into is found once, in `written_parameters.rs`. The emitter writes `&mut` by
it and the pass takes its signatures from it. It follows calls, callbacks and the operations that can throw.

## What is trusted

`settled` checks the answer against the steps. It cannot see a step that the translation left out. For most steps
rustc would refuse the program that comes of it. **One is different**: where the translation does not say that a
statement may write a list, the program is accepted, compiles, and stops with "already borrowed" when it runs. So
where a part ends is a promise of the translation:

- it comes from one place, `ListWrites` in `list_borrow/list_writes.rs`;
- the answer there is "may be written" unless the analysis shows otherwise. A call it cannot follow, a callback
  not all of whose values are known, a getter or a setter, a conversion that runs program code, an `await` and a
  `yield` end every part they could reach;
- a store counts unless the type of what it is made through rules a list out: `any`, `unknown`, a union, a tuple and
  an interface that an array fits may all name one (`Analysis::may_be_list`, a match over every type);
- each operation says which program code it may run: a generator's step, the callback of `replace`, a getter that a
  spread or `Object.values` reads, a listener. That is the fact `runs` of the operation table (`smelt-hir/src/op_table.rs`),
  which an operation added later does not compile without. The lowering asks the same fact when it decides which reads
  cannot wait for a later operand, and `program_code/rules.rs` says for both whether the types let it run;
- two variables may hold one list unless what made each says that they do not. Their types are not asked: a push into
  `row`, an element of `rows`, counts as a write of `rows` too, so `row` is a copy there (of the handle, not of the list).

`scripts/list_view_cases.py` writes a program for each way to write a list, in each place where an element is in use or no
longer is, and one for each way to name the list and each operation that runs program code. The parity tests
`lists_written_while_viewed` and `lists_written_by_any_name` run them all against Node. With one of those ways left out of
`ListWrites`, some of them stop with "already borrowed", or rustc refuses them.

A `Map` ends the same way. `ListWrites::and_maps` runs the same analysis once more, counting the writes to `Map`s (`set`,
`delete`, `clear`) in place of those to lists (`Written::Collections`), so a call, a callback, another name and a wait
answer as they do there. The parity test `map_value_in_place` writes a `Map` in each of those ways, before and after the
last use of a value.

The random programs check the same promise on shapes nobody wrote down (`tests/random_programs`, `Stmt::Hold`,
`Stmt::Last` and, for a `Map`, `Stmt::Look`). Seeds of the first 256 that fail when one part is left out:

| Left out | Failing seeds | First |
| --- | --- | --- |
| `ListWrites`: a write by a call | 4 | 29 |
| `ListWrites`: a write by a closure | 3 | 111 |
| `ListWrites`: a write by an operation that is assigned | 13 | 30 |
| `ListWrites`: the list's variable is replaced | 2 | 30 |
| `ListWrites`: a store into the list | 0 (2 of 1,024) | 309 |
| `runs`: a closure is called | 3 | 111 |
| `runs`: a callback is called | 3 | 53 |
| `give_back_before` | 13 | 29 |
| `give_back_after` | 3 | 29 |
| `arm_fields`: the arm is read once | 1 | 78 |
| `arm_fields`: every arm stores the field | 0 of 1,024 | none |

The last of these changes the generated Rust of many programs and the output of none: the emitter asks the same question again
in `union_projection.rs`.

For a `Map`, of the first 512:

| Left out | Failing seeds | First |
| --- | --- | --- |
| `ListWrites::and_maps`: every write | 83 | 14 |
| the same: a write by a call | 2 | 377 |
| the same: a write by any other statement | 32 | 14 |
| `give_back_before` and `give_back_after` of a value | 8 | 74 |
| the end after `c ? a : b` whose branches use the value last, and `check_given_back` | 1 | 391 |

The unit test `a_value_used_after_its_map_is_written_is_copied` has each way to write a `Map` in turn, a call among them.

## Where a view gives its list back

A guard borrows the list for as long as the variable holds it, which can be longer than it is used. If nothing writes the
list until the variable is assigned again or the function ends, it stays. Otherwise the generated code writes `drop(item)`
after the last use (`sharing/views.rs`, by the rule of `loan.rs`, which `Loan` proves). That needs a statement, a call or
a jump to stand there, and every way there to hold the guard:

- a `return`, a `break` or a `continue` leaves by its own way, and the guard is given back on each;
- a throw that the same function catches has no such place. The guard counts as used in the handler too. If that handler, or what
  follows it, writes the list, the local owns a copy: that choice is settled and the answer is looked for again;
- a view of an element of a view borrows both lists (or the `Map` and the list). The inner one is given back first;
- after a loop that fills a view, the view may not be there: the loop may not have run. A name that may refer to it can still
  be used (`let row = first; for (const one of items) row = one;`), and the view counts as used for as long. If the list is
  written then, the local owns a copy.

The emitter may write some statements as one. Where a choice becomes `let text = if c { .. } else { .. }`, the guard is given
back after it. For any other, `check_given_back` finds the end that was not written, and the body is written again with
copies. Every body goes through it (`emit_blocks`).

## Two names for one element

A name owns or refers in the whole function. `const key = keys[i]` can be needed after `key(a)`, which may write `keys`,
while the other side of the `if` only reads `a[key]`: with one name every run pays for the copy. So before the
translation, two passes over the MIR write the program with two names, as a hand port would
(`let key = key.clone();` at the start of the one side):

- `RepeatedTest` joins two `if`s in a row on one flag, so that the sides stay apart;
- `OwnedOnOneSide` gives the side in which the list may be written (`ListWrites`) a name of its own, if nothing else
  needs the element for longer than a look. A branch without an `else` gets an empty one: `else { drop(key); }`.
  Where the other sides only throw, or the copy costs no more than a reference (`copy_costs`), one name is enough.

They change no answer and need no trust: `other = key` is a site like any other, and the search decides which of the two
own.

## References to a part of a variable

`const name = user.name` becomes `let name = &user.name` where `user` keeps the name for as long as it is used, also
through a name for something in between (`home = &user.home`, `street = &home.street`), in a loop, or one of two values.
Such a local gives nothing back at its end. Two more rules of the generated code hold (`sharing/views/parts.rs`), and
where one does not, the local is settled to own and the answer is looked for again:

- a reference has no value of its own, so a local that is given a copy on some way owns on every way;
- the program moves a variable where it reads it last. Where the answer copies there, because a reference is still
  used, nothing tells the emitter to: such a variable is not referred to.

The emitter (`part_ref.rs`) binds `&` only where a copy would cost something and both variables are plain bindings.
Elsewhere the local takes the part out if it is the last to need it (`leaving` in `sharing/check.rs`, `last_need` of the
proofs), and keeps a copy otherwise, and so does each that is reached through it. A method's `self` is not referred to as a
whole: a method that a subclass inherits is written for the subclass.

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
| a local that is only ever given an element of a list | open: a guard, or an owner |
| a local that is only ever given a variable or a part of one | open: a reference, or an owner |
| any other local | owned |

The last row is a limit of the emitter and not of Rust. A reference to a value made on one branch only
(`c ? data : data.toLowerCase()`) needs a hidden variable that keeps the value, which it does not write yet.

A function used as a value is not in the list: its value is a closure that calls it. In an
application nothing is called from outside, so its exports are decided like any other function. Every
name of a generator owns.

## What is outside the model

Each of these is a copy whatever the answer says, or keeps the treatment it has:

- a value read out of a **field behind a handle**, a dictionary or a **module variable**, which go on holding it, and an
  element (`xs[0]`, `xs?.[0]` and an item of a pattern alike) that goes to a place that keeps it: an element is never
  moved out, so there is nothing to decide;
- a variable that a **closure** holds too: the closure may write it whenever it runs. This is stricter than Rust
  where nothing uses the variable after the closure is made, and the closure could take it. The MIR of a closure
  does not say so, and the emitter may write one closure twice;
- a parameter taken by **a reference that writes** (`&mut`): the caller's variable counts as changed by
  the call, and the callee hands on copies of it;
- a variable that **may have no value yet**;
- a result that borrows from an argument: every function gives a value of its own.

The report counts the first four by reason.

## How the cheapest answer is found

1. Start with no copy, and a reference wherever one is possible. A name that is only given values which nothing
   needs again (`const { home } = load()`) owns them: the move is free, and a reference to a part of the value then
   needs no other variable to stay.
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
3. among those, the one that copies least: `user.home.street` and not `user.home`. The size of a value is the
   number of texts, handles and the like in it (`sharing/size.rs`);
4. among those, the one with the fewest copies where the program has none today, so that the output does not
   move without a gain. Of two such places the copy is where a value is kept, not where a name is bound. An element
   is the exception to the first: it is copied where it is kept and not where it is read, unless every way on from
   the read keeps it. An argument for a parameter that may be taken by reference is not kept;
5. the one found first when the choices are tried in the order of the program.

Nothing depends on a hash order or a clock, so the answer does not change from one run to the next.

The clauses are only part of what a right answer must satisfy, so where no group is cut no right answer costs
less than the last one found. "Right" is what `settled` accepts, and that depends on **how many fields deep the notes
go**: further in, a note stands for all that is inside, so two parts beside each other count as one. A deeper note can
accept an answer with fewer copies, and never refuses one. The notes go 3 fields deep (`EXACT_FIELDS`).
`smelt sharing-report` looks for the answer again with 12, and `copies_by_depth` says how many copies fewer that has: none in
es-toolkit, remeda, hono and the application of the corpora, and none in any parity program (29 December 2026). **Nothing relies on this search for soundness**: `settled` checks the final answer, and
`Settled.settled_valid` is about that check. That the answer is the *cheapest* rests on the search,
except in groups with as many conflicts that have no site in common as the answer has copies:
`Fewest.at_least` proves those.

A copy is estimated to run 10 times for each loop around it, times the calls of the function. Functions that call
each other in a circle count as one more loop. The estimate only chooses between answers with as many copies.

## What "fewest" covers

`Fewest.at_least` and the search are about the sites of the model. For elements, those are the reads into a name of the
element's type and the arguments of known functions. Left out:

- **an element that goes straight to a place that keeps it** (`out.push(xs[i])`). It is a copy in any answer, so there is nothing to
  choose. `smelt copies-report` counts it, as `Container`;
- **an element of a list the function alone has** (`Vec` in the Rust), one held in a variable that a closure shares, and one whose
  type Rust copies for less than a borrow costs. The model may say "in place"; the emitter copies
  (`element_ref.rs`, `binds_element_view`);
- **a value reached by a field behind a handle, or by a key**: `o.f`, `items[id]`, `row[0].name` as a value. Each read is a copy from `Container`.

## Checks from outside

`smelt copies-report Smelt.toml dist-smelt/src` counts the places that copy, by reason, how often they are
estimated to run, and the `.clone()` calls the generated crate writes. The estimate is of the copies between
names, an element read into one among them; a copy straight out of a container into a container is not in it. CI refuses a
rise of any of the three totals on es-toolkit, remeda and hono (`blocker-logs/copies-baseline-*.json`).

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
| a field or an element behind a shared handle | 3,142 | 1,904 |
| a name in a conversion or in the runtime | 1,643 | 638 |
| the emitter's own, of a variable | 1,059 | 574 |
| a field held in the variable itself | 857 | 486 |
| a value just made, or in brackets | 666 | 299 |
| a closure's own copy of what it captures | 140 | 84 |
| kept by the pass: used again | 75 | 64 |
| kept by the pass: referred | 20 | 15 |
| kept by the pass: captured | 13 | 12 |
| kept by the pass: signature | 4 | 4 |
| kept by the pass: written | 1 | 1 |

Of 79,441 copies in 1,437 parity programs, 7,620 are not asked for, and no program prints anything else without
them (29 December 2026, `scripts/forced_parity.py`).

- **A name in a conversion.** The name a conversion binds is an owned value (`RustExpr::bound`): its last read gives
  it up. What is left reads the name more than once, or binds a reference, where the copy is of what it refers to.
- **The emitter's own.** The pass keeps no copy of the variable, and the template writes one: most often `Some(x)`
  or a `match` built only to compare, whose Rust takes a value.
- **Used again.** An operation is one step: what it holds on to is handed over first, and what it looks at is
  looked at after. `o.m()` on an untyped `o` reads the function out of `o` and then gives `o` as `this`, so `o`
  counts as used again by the operation itself.
- **Captured.** A closure takes a variable that the body is done with, and the body's own last read of one takes it
  too ([`design/move-on-last-use.md`](design/move-on-last-use.md), "A captured variable"). What is left is a variable
  that a closure or the body changes, which they share: a read copies what the cell holds.
- **A closure's own copy.** About half of what is left are names inside the runtime's own templates.
- **Referred.** A value that is only lent, given to a conversion written for a value of one's own.
- **Signature.** A function of the runtime, or one that code out of view may call, says how it takes the value.
- **Written.** A parameter taken by a reference that writes: the function hands on a copy of it.
- **A field held in the variable itself.** Its last read takes it out
  ([`design/move-on-last-use.md`](design/move-on-last-use.md), "A part of a variable"). What is left is lent to a
  function, or read by a conversion.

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
