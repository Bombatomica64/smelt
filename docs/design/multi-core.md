# Large loops on several cores

Status: designed on 1 January 2027, not built. Decided by the project owner after the numbers below: only where the
source has the mark `@parallel`, never by itself. A mark that does not hold is a warning and the ordinary loop.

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
   an object, not a list that is also seen with a wider element type: that is one fact, asked of `WiderLists` (from train 23). A field of an object that holds a number or a boolean (`this.numTiles`) is
   read once before the loop: no turn writes an object, so it stays the same. A getter is refused.
3. **A turn writes only its own locals**, and the variables the loop folds into.
4. **A fold can be cut**, and the turn does not read it otherwise:

| Fold | Where a piece starts | Condition |
| --- | --- | --- |
| `n++`, `n += whole` | -0 | the prover of whole numbers gives the term a range, and at run time the start is whole and start + turns x largest term <= 2^53 |
| `Math.max`, `Math.min` | -Infinity, Infinity | |
| `if (x > best) best = x`, and `<`, `>=`, `<=` | -Infinity, Infinity | only the value, not its place beside it |
| `found = constant` | not set | one constant |
| `out.push(x)`, `map`, `filter` | an empty list | `x` is plain or a new plain object, and `out` is made in this body and has one name |
| `out[i] = x`, `i` the turn | an empty list | `x` is plain, and `out` is none of the lists that a turn reads (below). A list has room for every turn, asked at run time; past the end of a typed array a write does nothing, as in JavaScript |

   A sum of floats is refused, and so is sorting (see the numbers above). A condition at run time that does not hold gives
   the ordinary loop, without a word: it depends on the data.
5. **A turn ends.** Loops inside it count to an end or walk a list; `while` is refused. Functions it calls do not
   call themselves, by any way round. Later turns run that the ordinary loop would never reach.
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

Two lists that are written are compared with each other in the same way. A piece gives its elements, and the main thread
stores them, so a loop that stops early leaves what the ordinary one leaves.

The two large loops of the count, in `ConnectedComponents.ts` of OpenFront, are test shapes, and both are split:

| Loop | Why |
| --- | --- |
| `:318`, `newIds[i] = ids[i] === LAND_MARKER ? LAND_MARKER_WIDE : ids[i]` | `newIds` is made in the body, `ids` is only read, `this.numTiles` is read before the loop |
| `:298`, `ids32[i] = b0 \| (b1 << 8) ..` from `terrain32[i]` | the buffers of `ids32` and `terrain32` are compared at run time |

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
| 2e | A list also seen with a wider element type, erased or not (`WiderLists`) | `` `xs` is also used as a list of another type `` |
| 2f | A getter | `` `total` is a getter, which runs code `` |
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
| 6a | An operation without `any_thread` | `` `Date.now` is not known to work on several threads ``, with the operation's name |
| 6b | A call whose function is not known | `it calls a function that is not known here` |
| 6c | `await`, `yield` | `it waits for something` |
| 6d | A module variable that holds no number or boolean | `` `config` is a variable of the module that holds more than a number or a boolean `` |

`smelt check` gives the same warnings. It runs no back end today, and the rule asks the representation which values hold a
handle. So for a program with a mark, and only for one, `check` also lowers to MIR and decides the plan, without
writing code. In `--message-format json` they are entries as those of an erasure: `category` and `code` `parallel`, `severity` `warning`, `line` and `column` of
the mark, and the text as `message`. `@columns` can use the same way.

The texts say `turn` for one pass of the loop, and use the names of the source. Not a refusal, and without a word, since the data
decides: a sum that could leave 2^53, a list too short for `out[i]`, a written list that is also one that is read, less than 2 ms of work, one processor, and no threads to be had.

## How a loop is split

**A piece is the ordinary loop over a part of the list.** Its code is the code of today with its own fold variables, so a
cheap body keeps its speed. Pieces give what they add, and the main thread puts that together in order.

**A piece that does not reach its end is run again on the main thread**, as the ordinary loop on the real variables,
after the pieces before it were put together. That one sentence covers `throw`, a panic, `break`, `return`, `find`,
`some` and `every`: what the ordinary loop does at that turn happens on the main thread, with the folds as they are
there, which a `catch` may look at. **A worker prints nothing**: the panic hook stays silent on the threads of the pool, and
the main thread prints the error once, when it runs the piece again. A test compares stderr too. Turns have no effect of their own, so running some twice is not seen. Later pieces
are dropped, and those not yet started do not start. (The trial above ran only the failing turn again, which
would have lost the folds.)

**The clock stays.** The marked loop starts on the main thread, in order, in parts of 64 turns, then 128 and so on, and
the rest is split only if the time so far says it will take 2 ms or more, in pieces of 50 us or more. The author knows
that a loop can be large, not that it is so this time; waking the workers costs 200 to 300 us. The clock decides only
where a turn runs, and the proof holds for every cut. In the trial it doubled the time of a cheap body, because the trial
made a `Result` for each turn.

**Measured: pieces as above still cost a cheap body too much.** Generated code changed by hand, no split, processor time, the least
of 137 to 4,000 runs in turns. Nanoseconds for the whole loop, today and in pieces with the clock:

| Turns | `map` | `push` | Count over records | Largest | Bytes into a wider array |
| --- | --- | --- | --- | --- | --- |
| 10 | 23, 17 | 75, 77 | 7, 9 | 3, 6 | 15, 15 |
| 64 | 32, 28 | 106, 108 | 33, 49 | 16, 41 | 25, 25 |
| 100 | 41, 82 | 201, 237 | 48, 134 | 28, 90 | 25, 73 |
| 1,000 | 310, 453 | 1,011, 1,122 | 820, 1,083 | 423, 741 | 76, 211 |
| 30,000 | 7,732, 8,127 | 22,690, 23,012 | 43,093, 37,960 | 13,665, 20,742 | 1,715, 2,000 |
| 1,000,000 | 382,689, 382,220 | 880,449, 946,649 | not run | 506,789, 793,989 | 62,071, 62,970 |

Two causes, as far as the numbers tell:

- The clock takes about 40 to 50 ns as soon as a loop has more than 64 turns, and up to some 140 ns at 1,000. That is a large part of a loop of 100 ns, and
  nothing at 300,000 turns.
- `max` is 50 % slower at every length. Probably its fold is kept in memory, through the closure of the piece, and no longer in a register.

Not tried yet: a piece copies the fold into a variable of its own and stores it back at its end; and a body without a loop
or a call reads no clock below some 16,000 turns, as it cannot reach 2 ms there. The second costs one comparison of the length.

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

- A pool of our own, made when the first loop is split: a program that never has 2 ms of work starts no thread. `rayon`'s
  shared pool panics if threads cannot be started; ours answers an error, and the loop then runs as an ordinary one.
- The number is `available_parallelism`, but **at most 8**, since a container without a limit sees the whole
  machine. With 1, there is no pool. `RAYON_NUM_THREADS`, which `rayon` reads itself, replaces both.
- It is asked once, when the pool is made. A limit that is changed while the program runs is not noticed.
- Nothing here sees how busy the other processors are. That is for the author to know, and the reason for a mark.

## The proof: `proofs/src/Split.antt`

A turn is a function of what the loop reads, the place and the folds before it. It gives new folds and goes on, or it
stops (`throw`, `break`, `return`). Nothing is said of the values: lists, lengths, starts and cuts are variables.

- `Turn`, `Ordinary`: the run of a list of turns, one after the other, up to the first that stops.
- `Cut`: any way to write the turns as pieces one after another. `cut_same`: running piece after piece on the real
  folds is the ordinary loop.
- `Fold`: an operation with a start `e`, where `e + x = x` and `(a + b) + c = a + (b + c)`. `piece_sound`: where no turn of a
  piece stops, folding it from `e` and adding that is running it on the real folds.
- `split_sound`: take the first piece that stops, add the pieces before it, run it on the real folds. The result is that
  of the ordinary loop, for every cut, whatever the later pieces do. No order of the pieces is assumed, as a turn reads nothing that another writes.
- One instance of `Fold` for each line of the table: `count_fold`, `extreme_fold` (with NaN, and with 0 above -0 as
  `Math.max` has it), `first_best_fold` and `last_best_fold` (`>` keeps the first of equal values, `>=` the last), `flag_fold`, `append_fold`.
- `objects_sound`: making the objects afterwards, in order, gives the ids that the ordinary loop gives, up to a renaming that no
  comparison sees. 
- `apart_sound`: for every pair of a written and a read storage that the decision or the comparison says differ, a turn reads nothing that
  another turn writes. This is what `split_sound` takes for granted of a turn. `shared_differs`: with one storage for both, a cut changes the result.
- `whole_sound`: with terms in `[lo, hi]`, a whole start and the test at run time, no sum on the way leaves 2^53, so the
  sum of doubles is the exact one. On top of `Integers`. `float_differs`: one sum of doubles that a cut changes.
- `allowed_sound`: where a body and all it may call are made of allowed operations, a run of it writes only its own locals and
  reads the same on a worker that got the module variables it reads. On top of `Calls`. `missed_differs`: one variable that
  was not copied is enough for the two to differ.
- `ends_sound`: a turn of counted loops and calls without a cycle has finitely many steps.

`proofs/cases/split.json` has the shared cases: bodies with the answer and the reason, and cuts with their result.
Tested and not proved: that the operations marked `any_thread` do what the model says, that the clock only chooses a
cut, and `rayon` itself.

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
| `proofs/src/Split.antt`, `proofs/cases/split.json`, `docs/antt-proofs.md` | | 400 |

About 3,000 lines, which is also the limit. It stands on the branch of that mark (#1102). `integer_range*`, `cycle_collector.rs`, `cycle_collection.rs`
and the `Drop` of handles are not touched; the range of a term is only asked for.

Without a mark the pass returns at once, nothing else of the output depends on it, and `rayon` is not in `Cargo.toml`. The
job `corpus-identity` in CI checks that on the corpora, and a test on the command line checks it for marks that fail.

## Order of building

It lands after #1102 and train 22. It is not built unless a marked loop that is not split loses no more than about 5 % on
any of the five bodies above from 1,000 turns on, and a body that cannot reach 2 ms at its length reads no clock.

1. Mark, rule and warnings, nothing split.
2. `Split.antt` with its shared cases.
3. Counted loops and walks of lists, with counts, extremes, flags, `map`, `filter`, `push` and `out[i]`, on lists and typed arrays.
4. New plain objects: 4f, 4g and `objects_sound`. Until then a turn that gives one is refused: `a turn gives a new object, which cannot be split yet`.

## Open questions

1. The prover of whole numbers is asked for the range of a term. Epic #702 and the work on `integer_range` may change what it answers.
