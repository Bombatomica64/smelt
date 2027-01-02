# Large loops on several cores

Status: decided by the project owner after the numbers below: only where the source has the mark `@parallel`, never by
itself. A mark that does not hold is a warning and the ordinary loop. Built so far: counted loops with sums and with `out[i] = x`,
over lists of numbers and booleans, whose turns may call functions ([Order of building](#order-of-building)). The
other loops that fulfil the rule get the warning `such a loop cannot be split yet`.

A marked loop whose turns do not depend on each other runs on several cores, with the crate `rayon`, and nothing that
can be seen changes.

## Which loops there are

17 sources in TypeScript (11 applications, es-toolkit, hono, remeda, radash, the samples): 1.14 million lines, 10,190
loops and calls of `map`, `filter`, `sort` and the like.

| | Loops |
| --- | --- |
| Qualify: plain data, independent turns, a result that can be split | 124 |
| Of these, not inside another one and not over a few constants | 104 |
| es-toolkit, hono, remeda | 4, 0, 2 |
| The rest, by the first reason | objects 3,612, no type 2,256, text 1,477, not a list 1,108, others 1,613 |

Most of the 104 sort or filter a few indices, months or layout positions. Reading them, two have a length that grows
into the millions: `ConnectedComponents.ts:298` and `:318` of OpenFront, once for a map, a few operations for each tile.
None has a body that is expensive. `median` and `percentile` of es-toolkit sort what the caller gives.

If objects and texts could cross threads (`Arc` and a lock in place of `Rc` and `RefCell`, paid by every program), at
most 2,907 would qualify. That count is an upper bound: it does not ask whether the objects are written elsewhere.

Few programs have such loops, hence a mark and nothing automatic. The count reads the types of the source and is not the rule below. Python sources were not counted.

## What it gives

Generated Rust changed by hand, 4 threads, a server with load 19 to 34 on 16 processors. Elapsed time is the least of
3 to 60 runs in turns; processor time is the mean. The workers sleep before each run, as they do in a program.
Microseconds, one core and four:

| | 1,000 | 30,000 | 1,000,000 |
| --- | --- | --- | --- |
| `map`, cheap (`x * 1.5 + 2`) | 0.8, 25 | 14, 51 | 530, 862 |
| `map`, 0.6 us a turn | 637, 278 | 18,691, 4,841 | 619,791, 160,548 |
| Count over records | 2.6, 19 | 163, 83 | 6,180, 1,548 |
| Count over columns | 3.1, 21 | 116, 44 | 6,382, 428 |
| `some`, no match | 0.8, 21 | 14, 38 | 419, 214 |
| `find`, match at place 10 | 0.1, 18 | 0.1, 17 | 0.1, 36 |
| Largest | 0.5, 18 | 15, 37 | 544, 234 |
| `filter` with `%` | 54, 101 | 1,956, 1,129 | 61,977, 19,395 |
| Sort numbers | 15, 32 | 830, 2,033 | 39,339, 35,326 |
| Sort records by a number | 39, 48 | 4,501, 4,888 | 165,698, 115,767 |

- **Waking the workers costs about 20 to 30 us of waiting and 200 to 300 us of processor time**, each time.
- Break-even in elapsed time is a loop of about 50 us: 3,000 turns of 16 ns, 1,000 of 50 ns, 100 of 600 ns. For the
  cheap `map` it is never reached, up to a million: the memory is the limit.
- To get 2 to 3.5 times the speed for less than 20 % more processor time, a loop has to take about 2 ms.
- Sorting is not worth it. `rayon`'s stable sort is older than the one in `std`: numbers gain nothing and take 2.3 times
  the processor time, records gain 1.0 to 1.4 times for 1.3 to 1.4 times.
- The count over columns gains more than four times because the version by hand also has no branch to mispredict. That part needs
  no threads.

A short program pays for starting the pool, against one that does nothing (0.81 ms, 0.74 ms of processor time):
2 threads 0.95 and 1.01, 4 threads 1.06 and 1.41, 16 threads 1.57 and 3.48. `rayon` adds 141 KB to the program and 5.6 s
to a clean build.

### Where the cores are busy

Microseconds for a request, elapsed and processor time, without a test of the size:

| | `map`, 1,000 turns, 0.13 ms | cheap `map`, 30,000 | `map`, 30,000 turns, 4 ms |
| --- | --- | --- | --- |
| 1 process on 4 cores | 132, 132 to 56, 183 | 9, 9 to 29, 69 | 4,057, 4,056 to 1,138, 4,310 |
| 4 processes on 4 cores | 140, 139 to 154, 159 | 9, 9 to 46, 43 | 4,495, 4,494 to 4,256, 4,577 |
| 1 process on 1 core, 4 threads | 132, 132 to 146, 146 | 9, 9 to 40, 40 | 4,525, 4,525 to 4,450, 4,450 |

A full server gains nothing and pays 2 % on large loops and 14 % on small ones.

## The mark

```ts
// @parallel
for (const s of samples) if (score(s) > limit) hits++;

/** @parallel */
export function scores(xs: number[]): number[] { return xs.map((x) => score(x)); }
```

```python
# @parallel
out = [score(x) for x in samples]
```

It is a word at the start of a line of the comment directly above, as `@columns`, so Node and Python run the source
unchanged. It may stand above:

- **a statement**: a `for` loop, or any statement with a call of an array method, or in Python a comprehension;
- **a function or method**, also one written `const f = (..) => ..`.

It speaks of the outermost loops and calls in what it stands above, not of those inside them or in functions called. A
mark inside an expression, such as between two calls of a chain, is not one: put the call in a statement of its own.

Each of them that stays on one core gives a warning at the mark, with the place that prevents it. So does a mark above
something without any loop, and one that stands above no statement or function:

```
warning[parallel]: src/main.ts:8:1: the loop at 9:1 stays on one core: `total` adds numbers that may not be whole, and such a sum depends on the order; a count or a largest value can be split (10:3)
warning[parallel]: src/main.ts:20:1: there is no loop below this mark
```

A build passes either way, and a program whose marks all fail is, byte for byte, the program without marks.

### How it is read

`column_marks.rs` becomes `marks.rs`: `ends_with_mark(text, word)` is the one reader of both marks. A function is an item
with a span, as a record type is, so it is found in the same way. A statement has no span in HIR: when a front end
lowers one that holds a candidate, it asks the same reader about the text in front, and notes the loop in the body. MIR keeps that
on the head of the loop, as it does `method_walk`. A callback needs no note: its closure has a span, and it is marked if
that lies in a marked statement or function. A stray mark is found by looking at the comments the two parsers report,
so that text in a string is not taken for one.

## The rule

A marked loop is split when all of this holds. Each line is one reason in the warning.

1. **It walks a list or counts** from a start to an end that the loop does not change.
2. **What it reads is plain**: numbers, booleans, and lists of them or of records stored without a handle; also
   columns and typed arrays. A list, or the buffer of a typed array, is borrowed once for the whole loop. Not text, not
   an object. A list that is also seen with a wider element type is found before the loop. A field of an object that holds a number or a boolean (`this.numTiles`) is
   read once before the loop: no turn writes an object, so it stays the same. A getter is refused.
3. **A turn writes only its own locals**, and the variables the loop folds into.
4. **A fold can be cut**, and the turn does not read it otherwise:

| Fold | Where a piece starts | Condition |
| --- | --- | --- |
| `n++`, `n += whole` | -0 | the terms are whole numbers by how they are made; at run time the start is whole, and it and the sizes of all terms together stay below 2^53 |
| `Math.max`, `Math.min` | -Infinity, Infinity | |
| `if (x > best) best = x`, and `<`, `>=`, `<=` | -Infinity, Infinity | only the value, not its place beside it |
| `found = constant` | not set | one constant |
| `out.push(x)`, `map`, `filter` | an empty list | `x` is plain or a new plain object, and `out` is made in this body and has one name |
| `out[i] = x`, `i` the turn | its part of the list | `x` is plain, and `out` is none of the lists that a turn reads (below). A list has room for every turn, asked at run time; past the end of a typed array a write does nothing, as in JavaScript |

   A sum of floats is refused, and so is sorting (see the numbers above). A condition at run time that does not hold gives
   the ordinary loop, without a word: it depends on the data.
5. **A turn ends.** Loops inside it count to an end or walk a list; `while` is refused. Functions it calls do not
   call themselves, by any way round. Where the loop can stop early, a later piece may be in a turn that the ordinary loop
   never reaches, and that turn may have years of work: see [Stopping the other pieces](#stopping-the-other-pieces).
   There a turn may not call a function with a loop in it.
6. **It does only what may be done on another thread**, and so does all it calls.

**New plain objects.** Where `x` is an object literal or a record built in the turn, with only numbers and booleans in its
fields, the worker gives the fields and the main thread makes the objects, in order, so their ids are its own. Nothing else of the
turn may name the object. Making a million of them takes about 0.3 s on the main thread ([columns](columns.md): 335 ns for
a record of 8 fields), so this gains only where the turn itself takes longer than that. Every other result with a handle is refused.

**What is written is not what is read.** A loop that writes `out[i]` while a turn reads `xs` is split only if the two
are different storage. For each such pair, of lists or typed arrays alike, there are three answers:

- *Different*, known at compile time: one of them is made in this body and has no other name, or the two cannot be the same
  kind of storage. Nothing is asked.
- *The same*, known at compile time: `out[i] = out[i - 1] + 1`. The loop is refused.
- *Not known*: the program compares the two before the loop, by the address of what they store in. For a typed array that is its
  buffer, so two views of one buffer are the same whatever part they show. Different gives the split, the same gives the ordinary loop.

Two lists that are written are compared with each other in the same way. Each piece writes into its own
part of the list, as `split_at_mut` gives it.

The two large loops of the count, in `ConnectedComponents.ts` of OpenFront, are test shapes, and both are split:

| Loop | Why |
| --- | --- |
| `:318`, `newIds[i] = ids[i] === LAND_MARKER ? LAND_MARKER_WIDE : ids[i]` | `newIds` is made in the body, `ids` is only read, `this.numTiles` is read before the loop |
| `:298`, `ids32[i] = b0 \| (b1 << 8) ..` from `terrain32[i]` | the buffers of `ids32` and `terrain32` are compared at run time |

### Functions that a turn calls

They fulfil the same rule as the turn. Most need no change: they get numbers and give one. A list is different, since a
function takes it by its handle, and a handle stays on its thread. For `score(rows, i)` the function is therefore written a
second time, as `smelt_slice_score`, which takes `&[T]`. The ordinary one stays as it is for all other calls.

There is a second one only for a function that a marked loop calls with a list from outside the turn, and only if

- the function only reads the list and keeps no name of it: `ReadOnlyArguments`, which the borrows of lists ask too;
- it uses the list for nothing but an element, its length, and calls of functions for which the same holds;
- each of its lists comes from outside the turn, with the same type.

Otherwise the loop stays on one core: ``a turn gives the list `xs` to `place`, which cannot be split yet``. `slice_sound` proves that the two
answer the same, and `written_differs` that they would not if the function wrote the list.

### What is allowed

A new fact of an entry in `op_table.rs`, `any_thread(condition)`, beside `side_effect` and `fallible`:

```text
NumericPow { base: one, exponent: one } any_thread(true) => ..
```

`op_any_thread!` answers **false** for an entry without the fact, so a new operation is refused until somebody writes it.
For the variants that MIR writes by hand, and for statements and terminators, the match has no `_`: a new one does
not compile without an answer. The reason names the operation by the name `dump-mir` has for it.

The first list has arithmetic and comparisons, `Math.*` but `random`, conversions between numbers, reads of an element, a
length or a field, the loops and array methods on plain data, records without a handle, and direct calls of functions that
pass the same rule. What makes the value of a `throw` is allowed on a way that only leads to it, since that value is
thrown away on the worker. Everything else is refused: text, `Date.now`, random numbers, regular expressions, output,
`await`, `any`, a call that is not known.

Types are checked by the same pass and more strictly than `Send` and `Sync`, because a mark must never give a program
that `rustc` refuses. Those two stay as a second check, and there is no `unsafe impl`.

### Variables of a module

They are `thread_local!`, and a worker sees their starting value without any error. Tried on generated code, with
`let scale = 2` raised to 3 at the start: the main thread reads 3, a worker reads 2. A loop may read those that hold a
number or a boolean, in the loop or in functions it calls; the pass collects them. The main thread reads each once
before the loop, and **a worker stores those values into its own cells at the start of every piece**. So the code of
the functions does not change. `LocalKey::set` does not run the starting expression on the worker, which could print or
throw. A module list read in the loop itself is borrowed before it. Any other use is refused, and so is a write.

Other state of a thread in the runtime, which `Send` and `Sync` do not see either:

| State | On a worker | So |
| --- | --- | --- |
| `SMELT_NEXT_OBJECT_ID` | counts from 1 again | only in values that are thrown away |
| `SMELT_PANIC_CATCH_DEPTH`, `SMELT_PANIC_VALUE`, Python's exceptions | a thrown value is lost | the piece is run again on the main thread |
| The store of a Python function with a cache | never kept | refused |
| A faked clock, `SMELT_THIS`, replaced host functions | the real one, or none | refused |
| Side tables by address, links between lists | empty | refused |
| Literals, compiled patterns, the collator | right, built again | refused with text |

A test walks the runtime items that the allowed operations name, and fails if one of them reaches a `thread_local!` that
is not in a list with its reason.

### Every refusal and its text

A warning is `warning[parallel]: <file>:<line>:<column of the mark>: ` and one of these. A reason comes as `the loop at <line>:<column> stays
on one core: <reason> (<line>:<column> of what prevents it)`. Where that is in a function the loop calls, the reason begins
with ``it calls `score`, and there `` and the place is the one in that function. The first reason found is given.

| No. | Case | Text |
| --- | --- | --- |
| M | No loop, array method or comprehension in what stands below the mark, or nothing below it | `there is no loop below this mark` |
| 1a | `while`, `do`, a `for` that does not count | `it does not count to an end, and walks no list` |
| 1b | `Map`, `Set`, text, an iterator | `it walks something other than a list` |
| 1c | The body changes the counter, the end or the list | ``a turn changes `xs`, which says how long the loop goes on`` |
| 1d | `sort`, `toSorted`, `sorted` | `a sort gains nothing on several cores` |
| 2a | Text is read from outside the turn | `` `name` is text, which cannot be used on several threads `` |
| 2b | An object is read other than by a field of 2. | `` `user` is an object, which cannot be used on several threads `` |
| 2c | `any`, `unknown` | `` `x` has no type ``, and where the trace of [erasure origins](../erasure-origins.md) knows the place: `` `x` has no type since 4:9 `` |
| 2d | A type parameter kept as a generic | `` `x` is of type `T`, which may be an object `` |
| 2f | A getter | `` `total` is a getter, which runs code `` |
| 2g | A list of Python's `int` in a program where one may be a member of an `IntEnum`, which is an object | `` `xs` holds objects, which cannot be used on several threads `` |
| 2h | A list is given to a function that cannot take a slice | ``a turn gives the list `xs` to `place`, which cannot be split yet`` |
| 3a | A write to an object, a list or a `Map` from outside the turn | ``a turn writes `cart`, which others can see`` |
| 3b | A write to a module variable | ``a turn writes `calls`, a variable of the module`` |
| 3c | A variable that is no fold, a place kept beside the best value | `` `last` goes from one turn to the next `` |
| 4a | A sum with no proof that the terms are whole | `` `total` adds numbers that may not be whole, and such a sum depends on the order; a count or a largest value can be split `` |
| 4b | The turn reads the fold | ``a turn reads `total`, which the turns add to`` |
| 4c | Two kinds of fold on one variable, two constants | `` `state` is changed in more than one way `` |
| 4d | `out.push(x)`, and `out` comes from outside or has another name | `` `out` may be a list that is used elsewhere `` |
| 4e | `out[i]` is written, and a turn reads `out` | ``a turn reads `out`, which another turn may write`` |
| 4f | The result is text, a list, a function or an object with one in it | `a turn gives text, which cannot leave its thread`, and so for `a list`, `a function`, `an object that holds more than numbers and booleans` |
| 4g | The new object has another name in the turn | `the object that a turn gives is also used in the turn` |
| 5a | `while` or another loop without a fixed end, inside | `a loop in it may not end` |
| 5b | Recursion | `` `walk` calls itself `` |
| 5c | The loop can stop early, and a turn calls a function with a loop in it | ``the loop can stop early, and `score` has a loop that could not be told to stop`` |
| 6a | An operation without `any_thread` | `` `Date.now` is not known to work on several threads ``, with the operation's name |
| 6b | A call whose function is not known | `it calls a function that is not known here` |
| 6c | `await`, `yield` | `it waits for something` |
| 6d | A module variable that holds no number or boolean | `` `config` is a variable of the module that holds more than a number or a boolean `` |
| N | Nothing prevents it, but such loops are not built yet | `such a loop cannot be split yet` |

`smelt check` gives the same warnings. It runs no back end today, and the rule asks the representation which values hold a
handle. So for a program with a mark, and only for one, `check` also lowers to MIR and decides the plan, without
writing code. In `--message-format json` they are entries as those of an erasure: `category` and `code` `parallel`, `severity` `warning`, `line` and `column` of
the mark, and the text as `message`. `@columns` can use the same way.

The texts say `turn` for one pass of the loop, and use the names of the source. Not a refusal, and without a word, since the data
decides: a sum that could leave 2^53, a list too short for `out[i]` (in Python also for `xs[i]`), a written list that is also one that
is read, a list with a view at another type, a `range` that does not go up by one from 0 or later, less than 200 us of work, one
processor, and no threads to be had.

### What a piece holds borrowed

A piece borrows each list that it reads or writes for the whole loop. So nothing in a turn may write a list that is read, or
touch one that is written. Every way to do that, and where it is decided:

| Way | Decided by |
| --- | --- |
| The turn reads the list it writes by the same variable, property or module variable | the rule (4e, `stores` in `folds.rs`) |
| Another variable for the same list, or two written lists that are one | `Rc::ptr_eq` before the loop (`stores_apart`) |
| The same list at another type (`unknown[]`, Python's `Sequence[float]` of a `list[int]`): a write to one is a write to both, and bringing them in step may throw | no list with such a view has a piece (`smelt_is_unlinked`, before the loop) |
| `cart.items[i]`, `grid[1][i]`, `table[i]` of the module: the turn takes the list itself each time | no piece (`piece.rs`): N. `const items = cart.items` before the loop is a list like another, and holds no borrow of `cart` |
| A function that the turn calls writes the list | 2h, by `ReadOnlyArguments` |
| A function that the turn calls reaches the list through a variable of the module | 6d; a write is 3b |
| A function inside the turn that captured the list | 2h |
| `toString`, `valueOf`, a getter, an item whose field leads back | no such value in a turn: a piece has only numbers and booleans, in lists of such (2a to 2f) |
| A borrow around the loop, as of a walk over the list that the turns write | the ordinary loop is in the same place and writes the same lists, so the walk has given back what it held (`list_borrow.rs`) |

## How a loop is split

**The loop of today stays, and a step stands before it.** The step runs turns in pieces and leaves the variables as the loop
would have them, and the loop goes on from there, most often with no turn left. A piece is the turn of the source with variables
of its own by the same names. With `smelt_split` in the runtime:

1. **Few turns: nothing happens** but one comparison of the length. Few are as many as cannot take 200 us: that time divided by the
   cost of the operations in a turn, each taken at the dearest that was measured of its kind: 5 ns for a plain one (a read far
   from the last, 4.5), 120 for `%` and the functions of `Math` (`Math.tan` of a large number, 115). A call costs what its function does.
   These are derived, not tuned. With a loop in the turn, or in what it calls, or a product of two `int`s of Python, nobody knows, and few are 2.
2. **The first turns run here**, in parts that grow, and the clock is read after each. The first part is 1/64 of the few.
3. **Once the rest takes 200 us or more, it goes to the other threads**, as far as the last part tells: eight pieces for each thread,
   none under 50 us. The clock decides only where a turn runs, and the proof holds for every cut.

**A piece on the main thread goes on from the real sum**, so it is the ordinary loop, also where the sum rounds. **One on another
thread starts from nothing** and also adds up how large its terms are. The main thread puts those sums together only if the start and all
sizes stay below 2^53; otherwise the loop runs the turns again from where the main thread stopped, in order. Writes of `out[i]` are then done twice
with the same values.

A float sum with one term under a condition (`if (x > 3) n += x`) is added one turn later, without the condition, with -0 where
there is none: a choice between two sums would make each turn wait for the one before.

**Loops that can stop early** are not built yet: a turn that leaves the loop, or anything in it or in what it calls that may throw. The plan: a piece that
does not reach its end is run again on the main thread, as the ordinary loop on the real variables, after the pieces before it
were put together. That covers `throw`, a panic, `break`, `return`, `find`, `some` and `every`, with the sums as they are there, which
a `catch` may look at. A worker prints nothing. Later pieces are dropped.

### Why 200 us, and what it costs

From 200 us on the split gains time in most of the loops that were measured, and the project owner chose that limit. It costs
processor time:

- A cheap sum of 100,000 numbers takes up to 80 % more processor time with 4 threads, and about twice as much with 8. For a turn with `Math.sin` it is
  within 35 % from 30,000 turns on.
- A cheap sum under a condition, with 100,000 turns, can lose about 10 % of its time too (62 to 69 us), since it never comes to a split
  and its first parts are short.

Times against the loop without a mark, on generated code, 4 threads: a sum of 100,000 numbers 0.94 to 1.16 times as fast, of 10 million 2.7 to 3.0;
`Math.sin` 1.9 to 2.9 and 3.5 to 3.7. Filling a list gains more (5 to 10 times), because the step borrows each list once and the loop does at every turn.

Loops that call functions, against the same loop without a mark (two runs for each number of threads, on a busy machine with 16 processors):

| Turn | Turns | 2 threads | 4 threads |
| --- | --- | --- | --- |
| `if (score(xs[i], k) > 9) n++`, numbers only | 1,000 | 1.0 | 1.0 |
| | 100,000 | 3.7 to 4.0 | 3.8 to 4.0 |
| | 10 million | 7.5 to 7.6 | 13.2 to 13.8 |
| `out[i] = mean(xs, i, 16)`, a list and a loop | 1,000 | 3.5 to 4.0 | 3.0 to 4.0 |
| | 100,000 | 4.0 to 7.0 | 9.0 to 11.0 |
| | 10 million | 4.6 to 6.8 | 9.1 to 9.4 |
| `out[i] = next(xs, i)`, a list | 1,000 | 0.9 to 1.0 | 1.0 |
| | 100,000 | 3.6 to 3.8 | 3.8 |
| | 10 million | 4.1 to 5.8 | 4.8 to 5.4 |

More than the number of threads, since the piece also borrows each list once, which the loop does at each read. With 10 turns, `mean` takes 70 to
80 ns in place of 40 to 70: nobody knows how long its loop takes, so the clock is read after the first turn.

Python's `int`, microseconds for one loop, the best of 7 runs with a load of 26 on the machine:

| Loop | Turns | No mark | Mark, 1 thread | Mark, 4 threads |
| --- | --- | --- | --- | --- |
| `s += x` | 10 | 0.043 | 0.040 | 0.040 |
| | 1,000 | 3.3 | 2.9 | 2.9 |
| | 100,000 | 332 | 332 | 170 |
| | 1 million | 3,348 | 3,322 | 1,011 |
| | 100,000, past 64 bits | 3,341 | 3,574 | 1,112 |
| `out[i] = xs[i] * 2 + i` | 10 | 0.101 | 0.126 | 0.126 |
| | 1,000 | 10.5 | 8.0 | 8.0 |
| | 100,000 | 981 | 729 | 353 |
| | 1 million | 10,440 | 8,893 | 2,374 |
| | 100,000, past 64 bits | 11,071 | 11,695 | 5,848 |

On one thread the numbers past 64 bits are 6 to 7 % slower in the program with the mark, which has the `Arc`.

### The numbers that led here

They were measured on code changed by hand, with a limit of 2 ms in place of 200 us.

Generated code changed by hand, processor time, the least of 34 to 53,000 runs in turns. Nanoseconds for the whole loop, today
and with the above, and in brackets the percent, in a second run too from 1,000 turns on. The limit is 80,000 turns for the
count, 133,000 for the largest, 100,000 for `map`, `push` and the bytes:

| Turns | `map` | `push` | Count over records | Largest | Bytes into a wider array | Inner loop of 3 rounds | Call |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 10 | 26, 28 (+8.1) | 84, 83 (-1.5) | 8, 9 (+10.8) | 5, 6 (+13.9) | 18, 18 (-2.8) | 30, 96 (+215.1) | 21, 90 (+338.4) |
| 100 | 59, 62 (+5.2) | 275, 279 (+1.2) | 51, 50 (-0.7) | 36, 38 (+4.1) | 37, 37 (+0.2) | 308, 441 (+43.2) | 275, 390 (+41.9) |
| 1,000 | 354, 357 (+0.8; +0.4) | 1,074, 1,071 (-0.3; +0.4) | 873, 808 (-7.4; -0.9) | 510, 510 (+0.1; +0.2) | 116, 117 (+0.2; -0.4) | 2,470, 2,613 (+5.8; +12.7) | 2,975, 3,097 (+4.1; +4.0) |
| 3,000 | 1,025, 1,029 (+0.4; +0.2) | 2,920, 2,926 (+0.2; +0.3) | 2,886, 2,814 (-2.5; -2.0) | 1,664, 1,664 (+0.0; +0.1) | 277, 278 (+0.3; +0.6) | 7,295, 7,417 (+1.7; +11.4) | 8,372, 8,488 (+1.4; +1.3) |
| 10,000 | 2,982, 2,985 (+0.1; +0.2) | 9,372, 9,410 (+0.4; +1.0) | 9,310, 9,242 (-0.7; -1.9) | 5,382, 5,385 (+0.0; +0.0) | 820, 825 (+0.6; +0.9) | 24,435, 24,838 (+1.6; +10.9) | 29,635, 29,895 (+0.9; +0.5) |
| 100,000 | 39,080, 40,370 (+3.3; +2.5) | 106,730, 112,850 (+5.7; +1.5) | 600,049, 628,239 (+4.7; +6.2) | 54,340, 54,380 (+0.1; +0.2) | 6,880, 7,180 (+4.4; +4.5) | 240,990, 225,850 (-6.3; +11.1) | 298,840, 299,519 (+0.2; +0.2) |
| 300,000 | 99,070, 98,950 (-0.1; -8.1) | 286,900, 291,979 (+1.8; +6.2) | 1,884,607, 1,975,338 (+4.8; +5.3) | 163,510, 164,100 (+0.4; +0.3) | 20,350, 21,309 (+4.7; -12.4) | 911,679, 997,329 (+9.4; +19.9) | 895,289, 899,509 (+0.5; +0.5) |
| 1,000,000 | 502,050, 526,980 (+5.0; +8.6) | 1,132,488, 1,184,538 (+4.6; +1.7) | 6,522,934, 6,896,163 (+5.7; +7.2) | 549,019, 555,140 (+1.1; +0.5) | 81,970, 81,520 (-0.5; +5.4) | 3,236,116, 3,595,207 (+11.1; +13.9) | 3,049,717, 3,065,286 (+0.5; +0.4) |

- **Below the limit** the first five lose at most 1.0 % from 1,000 turns on, and at most 4 ns below.
- **Above it** they lose up to 8.6 %, and most often 2 to 6 %. The count is the steadiest, 5 to 7 %. In time that is at most 0.1 ms, since a loop over 2 ms is
  split. (The count at 1,000,000 would be.)
- **With an inner loop or a call** a short loop pays 65 to 70 ns once, which for 3 turns is 7 ns against 72, the worst in percent, and up to 200 ns at 300 turns. From
  1,000 turns on the call pays 0 to 4 %. The inner loop swings from -6 to +20 % between two runs of the same
  program, and today's own time moves by 20 % as well. Its machine code is the same in both but for registers, so this is not understood.

Found on the way, and the reason for the shape:

- `max` carried its fold twice, once through a slow copy made of masks. With a variable of its own in the piece it is one `maxsd`, as today.
- A clock in the same function as the loop makes `rustc` keep the fold in memory for the whole function, as no such register outlives a call.
  So a piece is a function of its own, and so is the clock. That alone did not cure the count, which lost 17 to 36 %: below the
  limit the loop of today in its own place did. What is left above the limit is not explained; two copies of today's
  loop also differ by up to 8 % at 10,000 turns, as its branches depend on random data.
- A list taken out of its variable is copied in a block, after which its pointer is read again at each `push`: 10 to 15 %. So a piece starts a
  list of its own and copies the short front into it.
- What a piece reads is copied into its locals first.

### Stopping the other pieces

The main thread must wait for every piece that has started, as they borrow its lists. If turn 5 throws while turn 900 counts
to 10^15, a program that ended at once would hang. Only loops that can stop early have this: with a `break`, a `return`,
`find`, `some`, `every`, or anything that may throw or panic. In all others the ordinary loop runs every turn too.

So such a loop has one number that all pieces see: the first piece that stopped. A worker gives up its piece when that
number is lower than its own. It looks between two turns, and in every loop inside the turn after each 1,024 rounds.
Only workers look: the code for the main thread has no flag, so a loop that is not split pays nothing.

What it costs in an inner loop, in percent of that loop without it, processor time:

| Body, rounds | Every round, 32 | 1,000 | 100,000 | Each 1,024 rounds, 32 | 1,000 | 100,000 |
| --- | --- | --- | --- | --- | --- | --- |
| Sum | 59 | 1 | 0 | 1 | 0 | 0 |
| Largest | 76 | 3 | 0 | 2 | 0 | 0 |
| Count of bytes, as a float | 139 | 92 | 138 | 48 | 0 | 24 |
| Count of bytes, as an integer | 45 | 57 | 58 | 0 | 0 | 0 |
| `Math.sin` | 0 | 1 | not run | 0 | 0 | not run |

Every round stops `rustc` from using the wide registers, so it is each 1,024 rounds. The 48 % are 3 ns.

A function that is called cannot see the number without a second copy of it, so a turn that calls one with a loop is refused (5c), in
loops that can stop early only. A second copy for workers would lift that. Decided: no second copy for now, and the refusal is a
warning as all others.

A marked loop reached inside a piece runs on its worker as an ordinary one.

### How many threads

`rayon` takes what `std::thread::available_parallelism` says, once, when the pool starts. Tested with real limits
(`systemd-run --user` and Docker, control groups v2, 16 processors):

| Limit | Threads |
| --- | --- |
| None | 16 |
| Quota of 0.5, 1 or 1.5 processors | 1 |
| Quota of 2 or 2.5 | 2 |
| Quota of 3, 10 or 30 | 3, 10, 16 |
| Quota of 2 on the group above only | 2 |
| Quota of 4, tied to 2 processors | 2 |
| A share only (`--cpu-shares`, a request without a limit in Kubernetes) | 16 |
| `RAYON_NUM_THREADS=3` with a quota of 2 | 3 |
| Quota of 3, and no more threads allowed (`--pids-limit`) | `rayon`'s shared pool panics |

So a quota is followed, rounded down, and a container below 2 processors never splits. Control groups v1 were not tested.

Decided:

- A pool of our own, made when the first loop is split: a program that never has 200 us of work in a marked loop starts no thread. `rayon`'s
  shared pool panics if threads cannot be started; ours answers an error, and the loop then runs as an ordinary one.
- The number is `available_parallelism`, but **at most 8**, since a container without a limit sees the whole
  machine. With 1, there is no pool. `RAYON_NUM_THREADS`, which `rayon` reads itself, replaces both.
- It is asked once, when the pool is made. A limit that is changed while the program runs is not noticed.
- Nothing here sees how busy the other processors are. That is for the author to know, and the reason for a mark.

## The proof: `proofs/src/Split.antt`

A turn is code that reads elements, writes elements, reads and sets variables, adds terms and may leave the loop. What it does next
may depend on all that it read, so the values are any that a program may have. Lists, lengths, starts, cuts and the number of pieces are variables too.

- `Lets` is the rule: a turn does not leave the loop, reads by no name that the turns write by, writes only at its own
  number, and reads no variable that an earlier turn may have set. `Loop.apart` and `Ready` are the questions asked before the
  loop: the lists are different ones, and each has an element where Python or the write needs one.
- `rule_sound`: then the ordinary loop ends, throws nothing, and has the lists and the sum that the pieces give, for any cut.
  `worker_ends`: every piece comes to its end. Where the rule or a question says no, the ordinary loop runs, with its errors.
- `woven_sound`: the writes of the pieces may come in any order.
- `again_sound`: where a sum could have rounded, the ordinary loop does the turns once more on the lists already written, and
  comes to the same.
- `whole_sound`: where the sizes of all terms stay below 2^53, no step of the sum rounded. `rounds_apart`: without that
  question the sums can differ.
- `split_sound` and the `*_fold`: the same for turns that can stop, and for each line of the table of folds. Most have no piece yet.
- `slice_sound`: a function that gets a list as a slice answers what the one with the handle does, if it writes the list by no
  name.
- `reads_written_differs`, `written_differs`: a turn or a function that the rule refuses, and that does give another result.

Not in the model, and tested: how the names that a turn reads and writes are found in the source (`tests.rs` has a case for each
refusal), that the generated piece is that turn, that the operations marked `any_thread` do what the model says, and `rayon`. The
clock only chooses a cut. Nothing is said about time.

## Where it goes

| File | Change | Lines, about |
| --- | --- | --- |
| `smelt-hir/src/marks.rs` (was `column_marks.rs`), `krate.rs`, `body.rs` | both marks, notes on loops, stray marks | 120 |
| `smelt-hir/src/op_table.rs` | the fact `any_thread` and its macro | 70 |
| `smelt-frontend-ts`, `smelt-frontend-py`: lowering of statements | ask for the mark, hand over the comments | 80 |
| `smelt-mir/src/split_loops.rs` and its tests; `types.rs`, `lower/stmt.rs`, `traversal.rs` | the rule and its reasons, the note on the head of a loop, the hand-written variants | 900 |
| `smelt-codegen-rust`: `split_loops.rs`, `emitter/control_flow.rs`, `emitter/list_query.rs`, `emitter/plan.rs`, `runtime_demand.rs` | what holds no handle, the answer in `RepresentationPlan`, a piece, new objects, typed arrays, the demand | 600 |
| `smelt-runtime/src/runtime/split.rs`, `source.rs`, `lib.rs`, `order.rs`; `Cargo.toml` | clock, pool, pieces | 200 |
| `smelt-stdlib/src/deps.rs` | `rayon`, only with the demand | 10 |
| `smelt-transpiler`: `lowering.rs`, `pipeline.rs` | read the marks, print the warnings | 50 |
| Fixtures and tests for Node, Python and the command line | each fold, each way to stop, each reason | 550 |
| `proofs/src/Split.antt`, `docs/antt-proofs.md` | | 1,200 |

About 3,000 lines, which is also the limit. It stands on the branch of that mark (#1102). `integer_range*`, `cycle_collector.rs`, `cycle_collection.rs`
and the `Drop` of handles are not touched; the range of a term is only asked for.

Without a mark the pass returns at once, nothing else of the output depends on it, and `rayon` is not in `Cargo.toml`. The
job `corpus-identity` in CI checks that on the corpora, and a test on the command line checks it for marks that fail.

## Order of building

It starts after train 22 is in main, on one branch and in one pull request with all four steps: none that only warns.

The condition was: a marked loop that is not split loses no more than about 5 % on any of the five bodies above from 1,000 turns
on, and a body that cannot reach 2 ms at its length reads no clock. The second holds. The first holds up to the limit of 80,000 to
133,000 turns; above it the worst was 8.6 %, and the project owner accepted that for marked loops.

1. Mark, rule and warnings, nothing split.
2. `Split.antt`.
3. Counted loops and walks of lists, with counts, extremes, flags, `map`, `filter`, `push` and `out[i]`, on lists and typed arrays.
4. New plain objects: 4f, 4g and `objects_sound`. Until then a turn that gives one is refused: `a turn gives a new object, which cannot be split yet`.

Built: 1; 2; of 3, counted loops and Python's `range` with sums and `out[i]`, over lists, with calls. Python's `int` has an `Arc` in place of
an `Rc` for what is past 64 bits, only in a program with a split loop. A mark on `map`, `filter` or a loop with `push` warns (N) and runs on one core. Next, in this order, once decided: `map`, `filter`, `push`.

The swing of the inner loop is measured once more, on the generated code and not on code changed by hand, and the result goes into
the pull request as it is.

## Open questions

1. The prover of whole numbers is asked for the range of a term. Epic #702 and the work on `integer_range` may change what it answers.
