# Large loops on several cores

Status: measured on 1 January 2027, not built. Recommendation: do not build it. The project owner decides.

The idea: a large loop whose turns do not depend on each other runs on all cores, by itself, with the crate `rayon`,
and nothing that can be seen changes.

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

The count reads the types of the source and is not the rule below. Python sources were not counted.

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

A full server gains nothing and pays 2 % on large loops and 14 % on small ones. With one processor there must be no pool.
`rayon` asks `std` for the number of processors, which its documentation says follows affinity and the quota of a
container; that was not tested here. A container with no quota sees every processor of the machine, so the pool needs a
limit of its own. With a quota, a burst on several cores uses the quota up sooner (not measured).

## The rule, if it is built

A loop may be split when all of this holds:

1. **What it reads is plain**: lists of numbers and booleans, records of those, columns. They are borrowed once, for the
   whole loop.
2. **A turn writes only what is its own**: its locals, objects it makes and drops, its place in the result.
3. **The result can be put together**: `map` and `filter` in order, a count, a sum proved whole and within 2^53 at
   every step, `min` and `max`, `some`, `every`, `find`. Not a sum of floats. `min` and `max` go through `smelt_math_min` and
   `smelt_math_max`, which decide NaN and -0. Not sorting.
4. **A turn ends**, and calls nothing recursive. In order, `find` or an error stops before a later turn that never ends;
   split, the program would hang. `ConnectedComponents.ts:59` has such a loop, `while (parents[root] !== root)`. A
   worker's stack is also smaller than the main one.
5. **No state of a thread is touched**, see below.

**Errors.** A turn that fails only notes its place. The earliest place wins, and that turn is run again on the main
thread, which makes the error there: it holds `Rc` handles and may not cross. Pieces after a known failure stop. By hand,
1,000 runs with many failing turns each gave the error of the loop in order.

**When to split.** The body's cost in the source decides first: a turn of a few operations is never split, and keeps
the code it has today. Otherwise the first turns run in order with a clock; the rest is split only if it will take
2 ms or more, in pieces of 50 us or more. This test costs at most 6 % of a small loop from 16 ns a turn on. On a cheap body it doubled the
time, hence the first condition. The trial split from 0.4 ms on: 3.5 times as fast at 6.5 ms, 1.6 times at 0.5 ms.

### State that belongs to a thread

`Send` and `Sync` do not see this, so **the Rust compiler accepts a wrong program**. Every variable of a module that is
not a constant is a `thread_local!`. Tried on generated code, with `let scale = 2` raised to 3 at the start: the main
thread reads 3, a worker reads 2, without an error. A split loop has to read such values before it starts.

The runtime has the same in about 50 places. What a body of numbers can reach:

| State | On a worker |
| --- | --- |
| Variables of a module, and modules loaded on demand | their starting value: wrong |
| `SMELT_NEXT_OBJECT_ID` | counts from 1 again: two objects with one identity |
| `SMELT_PANIC_CATCH_DEPTH`, `SMELT_PANIC_VALUE`, Python's handled and parked exceptions | a thrown value is lost |
| The store of a Python function with a cache | calculated again, and never kept |
| A faked `Date.now` or timer clock, `SMELT_THIS`, replaced host functions | the real one, or none |
| Side tables by address: properties and prototypes of arrays, objects, functions; links between lists | empty |
| Literals, compiled patterns, the collator | right, but built again for each thread |
| `Math.random` | no state of its own, but the order of the numbers is seen: refused |

So the rule would list what a turn may do, and refuse the rest: a new operation of the op table is refused until
somebody says it may run on a worker.

### The proof it needs (not written)

`proofs/src/Split.antt`, for a turn that is a function from what the loop reads and its index to a value or an error:

- `split_sound`: for every way to cut the turns into pieces and every order the pieces run in, the result is that of the loop in order.
- `fold_sound`: the same for a fold whose operation is associative and has a neutral element, with one instance for
  each operation of condition 3. `float_sum_differs`: one cut of a sum of doubles is enough for the two to differ.
- `earliest_sound`: the error is that of the first turn that fails, also where later pieces were stopped.
- `first_match`: `find` and `some` answer as in order.

That a turn is such a function is the decision itself: the model has a list of allowed operations, as `Calls` has of writes.

### Where it would go

The fact in a pass of `smelt-mir`, next to `list_borrow.rs`, whose effects of calls it uses. The answer in
`RepresentationPlan`. One function in `smelt-runtime` for the clock, the pieces and the errors, and `rayon` only in
programs with such a loop.

## Recommendation

| | For | Against |
| --- | --- | --- |
| On by itself | 2 to 3.5 times for a loop of numbers over 2 ms | none such in the sources counted; threads in production nobody asked for; a mistake in the list of allowed operations gives a wrong result without an error |
| With a mark, as `@columns` | the author knows that the loop is large and the server has free cores | the same rule, proof and runtime work, for a user who does not exist yet |
| **Not now** | no cost | a number-heavy program stays on one core |

Not now. If a program with such loops turns up, build it with the mark and not by itself.
