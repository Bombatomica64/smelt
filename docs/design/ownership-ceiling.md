# What ownership inference could gain at most

Status: research, January 2027. Nothing here is implemented. The compiler and the runtime were not changed. All
timings are of generated programs that were edited by hand.

The question: suppose Smelt could prove at compile time that an object

- **(a)** never outlives the frame that makes it, so it can live on the stack,
- **(b)** has exactly one owner for all its life, so `Rc<RefCell<T>>` can be a plain `T`,
- **(c)** is reached here only through a name that borrows from an owner that lives longer, so this name needs no count.

How much time would each proof save, and on which programs?

## 1. Short answer

- **Ownership does not give a factor of two on ordinary programs.** All three proofs together save 28 to 32 % in the two
  larger programs they fit best, 22 % in the small `orders`, 4 to 11 % in two others, and nothing in numeric code.
- **The factor of two is there, but elsewhere.** Four causes gave most of the gain, and none needs an ownership proof:

  | Cause | Program | Gain |
  |---|---|---:|
  | An object literal is built as an untyped record, then read back into its type | `sched` | 4.7 times |
  | Copying a `Map` with text keys compares each key with five internal marker names | `api` | 1.55 times |
  | The tag of a union is a text, and a `switch` on it builds a Rust `String` | `script` | 1.5 times |
  | A `Map` with three entries has a hash table | `script` | 1.1 times alone, 1.7 times after the other steps |

- Reference counts and borrow flags together are 8 to 17 % of the time. That is the most that removing them could give,
  without the allocations.
- Small programs made only of linked nodes are the exception. There, other storage for the nodes saves 14 to 59 %.
  Most real programs are not like that (section 6).

My advice: do the four causes above first. Then prove (c) and the simple part of (a), for callbacks and lists that stay in
the frame. Leave (b) for last.

## 2. Programs

Four programs are new. They are in `benchmarks/ownership_ceiling/programs`, and each has a version written by hand in
`benchmarks/ownership_ceiling/hand`.

| Program | What it does | Why it is typical |
|---|---|---|
| `fleet` | customers, depots, stock, orders that go through states, invoices | the classes, lists and `Map`s of a business service |
| `script` | lexer, parser and interpreter of a small language | a tree of unions, `switch`, nested scopes: compilers, template engines, rule engines |
| `api` | takes JSON requests, checks them, changes a store, answers in JSON | the inside of a web service, without the network |
| `sched` | job queues, a heap of events, an LRU cache | linked objects that change all the time |

I also used the earlier samples `orders`, `depot`, `nums`, `es` (es-toolkit) and `ho` (Hono), and the small class programs of
the index-arena study (`lru`, `bst`, `graph`, `parsecls`, `parsetree`).

Method:

- Cycles and instructions are user mode only, the least of 12 interleaved runs. The output of every variant is compared
  with Node's. The machine was busy (load 10 to 20), so **trust instructions more than cycles**. Between two full sessions
  the gain of one step moved by up to 6 points, and where that matters I give both numbers.
- The cycle collector is measured in another study. My base is therefore the generated program with the collector
  switched off. The `generated` rows show what it costs today.
- Each step is on top of the step before it. A later step would give another number if it came first.

## 3. Ceiling from counting

A copy of each program counted every allocation and every copy and drop of a reference-counted handle. One run proves
nothing. It only shows what a proof could never exceed.

- (a) is the share of all allocations that were counted objects, lists, maps or callbacks and died before the frame that
  made them returned.
- (b) is the share that did not, and never had more than one owner in the heap.
- (c) is the share of all handle copies and drops that were a copy made and given back on the stack. Text is left out.

| Program | Allocations | Copies and drops | (a) | (b) | (c) | Copies of text | Allocations that are text |
|---|---:|---:|---:|---:|---:|---:|---:|
| `fleet` | 6.5 M | 29.9 M | 23 % | 8 % | 53 % | 33 % | 35 % |
| `script` | 9.5 M | 60.9 M | 26 % | 0 % | 51 % | 44 % | 65 % |
| `api` | 2.0 M | 29.9 M | 15 % | 5 % | 39 % | 41 % | 27 % |
| `sched` | 3.7 M | 30.9 M | 31 % | 0 % | 53 % | 20 % | 17 % |
| `orders` | 0.3 M | 1.5 M | 98 % | 0 % | 0 % | 78 % | 0 % |
| `depot` | 0.2 M | 3.6 M | 0 % | 2 % | 89 % | 6 % | 53 % |
| `nums` | 2 002 | 1 000 | 0 % | 50 % | 0 % | 0 % | 0 % |
| `es` | 9.2 M | 8.3 M | 2 % | 0 % | 34 % | 63 % | 84 % |
| `ho` | 2.1 M | 8.0 M | 46 % | 0 % | 62 % | 12 % | 25 % |
| `lru` | 0.3 M | 64.9 M | 0 % | 0 % | 55 % | 0 % | 0 % |
| `bst` | 0.3 M | 121 M | 0 % | 96 % | 100 % | 0 % | 0 % |
| `graph` | 0.2 M | 30.9 M | 25 % | 25 % | 89 % | 0 % | 0 % |
| `parsecls` | 3.3 M | 29.7 M | 0 % | 100 % | 89 % | 0 % | 0 % |
| `parsetree` | 3.3 M | 23.1 M | 0 % | 100 % | 86 % | 0 % | 0 % |

How to read it:

- Text is often the largest group. In `script`, 62 % of all allocations are temporary Rust `String`s, made by `switch` on a
  text. In `es` 75 % are byte strings; I did not trace each place that makes them.
- In `script` a scope is stored in the inner scope, so it is not (a) by a simple rule. It needs the rule "stored only in
  something that dies earlier".
- In `orders` all orders live in a `Map` that dies with the frame, so they count as (a). The edit that removes their
  count is that of (b).
- A high share is not a large gain. `depot` has 89 % for (c), but 3.6 million cheap operations in 319 million
  instructions: at about 4 instructions each, an estimate, that is under 5 %. The same estimate gives about 3 % for `ho`
  and under 1 % for `es`.

## 4. Measured gain

Millions. Each percentage is against the base, which is the generated program without the collector.

### `fleet`

| Step | Cycles | Instructions | Cycles, against the base |
|---|---:|---:|---:|
| generated | 2486 | 3475 | +81 % |
| base | 1376 | 2752 | |
| (c) borrow names | 1232 | 2561 | -10 % |
| (a) callbacks and lists in the frame | 1060 | 2386 | -23 % |
| (b) stock lines, order lines, lists and maps inside their owner | 929 | 2182 | -32 % |
| counts in a `Map` keyed by an enum, not by its text | 825 | 2074 | -40 % |
| text and number changes in the runtime | 725 | 1669 | -47 % |
| written by hand | 376 | 1042 | -73 % |

In the earlier session (a), (b) and (c) together gave -28 %. In instructions they give -21 %.

### `script`

| Step | Cycles | Instructions | Cycles, against the base |
|---|---:|---:|---:|
| generated | 1494 | 4763 | +25 % |
| base | 1191 | 3884 | |
| (c) borrow tree nodes and names | 999 | 3340 | -16 % |
| (a) scopes, callbacks, argument lists on the stack | 857 | 2955 | -28 % |
| (b) the map of a scope inside the scope | 809 | 2808 | -32 % |
| `switch` on a text without building a `String` | 714 | 2174 | -40 % |
| the tag is the arm of the enum, not a text | 547 | 1406 | -54 % |
| no erased value for arguments | 551 | 1399 | -54 % |
| the map of a scope is a short list | 316 | 980 | -73 % |
| text and number changes in the runtime | 283 | 968 | -76 % |
| written by hand | 259 | 843 | -78 % |

With all steps the generated program is within 10 % of the one written by hand. "No erased value" gained nothing.

### `api`

| Step | Cycles | Instructions | Cycles, against the base |
|---|---:|---:|---:|
| generated | 1524 | 4278 | -3 % (noise) |
| base | 1569 | 4278 | |
| no test for marker names when a `Map` is copied | 1011 | 2294 | -36 % |
| (c) and (a) in `search` and `route` | 947 | 2134 | -40 % |
| answers written from typed values | 933 | 1947 | -41 % |
| the state of a ticket is a number, not a text | 889 | 1913 | -43 % |
| text and number changes in the runtime | 821 | 1577 | -48 % |
| written by hand | 199 | 487 | -87 % |

(b) was not built here. Tickets and comments are under 1 % of the allocations, so it cannot save much there. Fewer cache
misses in the search could add something; I did not measure that.

### `sched`

| Step | Cycles | Instructions | Cycles, against the base |
|---|---:|---:|---:|
| generated | 1101 | 2624 | +18 % |
| base | 936 | 2382 | |
| (c) borrow cursors and arguments | 878 | 2312 | -6 % |
| the event literal built as its type, not as an untyped record | 188 | 568 | -80 % |
| (b) events stored in the list of the heap | 144 | 384 | -85 % |
| text, number and map changes in the runtime | 139 | 397 | -85 % |
| written by hand | 47 | 127 | -95 % |

### `orders`

| Step | Cycles | Instructions | Cycles, against the base |
|---|---:|---:|---:|
| base | 94 | 443 | |
| (b) orders stored in the map | 74 | 333 | -22 % |
| written by hand | 120 | 411 | +27 % |

The generated program is already faster than mine, because mine uses the slower hash of the standard library. (b) is a
real gain here: an order is a small object that is made, stored once and dropped.

### Small programs of linked nodes

These numbers are from the index-arena study (branch-only document `index-arenas.md`), not new. "Counted" is hand-written
with `Rc<RefCell<T>>`. "Owned" keeps all nodes of a group in one vector and names them by position. This is more than
(b): it is a proof about the whole group.

| Program | Base | Counted | Owned | Owned against counted |
|---|---:|---:|---:|---:|
| `bst` | 1699 | 1566 | 1342 | -14 % |
| `lru` | 1138 | 892 | 588 | -34 % |
| `graph` | 1124 | 690 | 293 | -58 % |
| `parsecls` | 897 | 521 | 213 | -59 % |
| `parsetree` | not measured | 447 | 202 | -55 % |

It is not always a gain: `bstsmall` and `bstchurn` became 12 % and 17 % slower in cycles, with fewer instructions.

### The runtime changes alone

Here they are applied directly to the base, with no ownership step.

| Change | `fleet` | `script` | `api` | `sched` |
|---|---:|---:|---:|---:|
| `Map` of at most 8 entries without hash table, no marker test | 0 % | -11 % | -36 % | 0 % |
| the same, plus text and number changes | -11 % | -11 % | -39 % | 0 % |

The text and number changes are: a whole number is written as an integer, and JSON text and UTF-16 are made from runs of
plain characters, not one character at a time. A difference up to 6 % in `sched` is noise; the instructions are the same.

## 5. The gap to hand-written Rust, by cause

Millions of cycles. Each profile sample goes to one cause, found through the chain of inlined functions, innermost first.
Five profiled runs give the shares, and the totals come from section 4. `all` is the last edited step of section 4.

Share of the gap, generated minus written by hand:

| Cause | `fleet` | `script` | `api` | `sched` |
|---|---:|---:|---:|---:|
| allocation | 26 % | 19 % | 13 % | 22 % |
| text | 1 % | 15 % | 49 % | 6 % |
| hash tables | 22 % | 19 % | 1 % | 10 % |
| reference counts | 14 % | 14 % | 7 % | 10 % |
| collector | 13 % | 7 % | 0 % | 3 % |
| erased values | 0 % | 0 % | 10 % | 23 % |
| the program itself | 4 % | 13 % | 1 % | 9 % |
| lists | 4 % | 9 % | 8 % | 4 % |
| borrow flags | 5 % | 3 % | 3 % | 6 % |
| number text | 6 % | 0 % | 1 % | 0 % |
| copying memory | 2 % | 1 % | 2 % | 4 % |
| number rules | 2 % | 1 % | 1 % | 3 % |
| JSON text | 0 % | 0 % | 5 % | 0 % |
| other | 0 % | 0 % | 0 % | 0 % |
| gap, million cycles | 2110 | 1235 | 1325 | 1054 |

The cycles themselves, as generated / base / `all` / written by hand:

| Cause | `fleet` | `script` | `api` | `sched` |
|---|---:|---:|---:|---:|
| allocation | 620 / 321 / 220 / 66 | 240 / 194 / 24 / 10 | 189 / 197 / 170 / 21 | 231 / 196 / 6 / 0 |
| text | 90 / 77 / 80 / 79 | 190 / 176 / 32 / 7 | 694 / 709 / 215 / 48 | 60 / 52 / 0 / 0 |
| hash tables | 540 / 252 / 130 / 84 | 332 / 256 / 11 / 102 | 20 / 16 / 12 / 8 | 129 / 74 / 36 / 19 |
| reference counts | 310 / 216 / 62 / 16 | 169 / 159 / 10 / 0 | 95 / 110 / 50 / 0 | 107 / 100 / 14 / 0 |
| collector | 281 / 0 / 0 / 0 | 88 / 0 / 0 / 0 | 0 / 0 / 0 / 0 | 34 / 0 / 0 / 0 |
| erased values | 0 / 0 / 0 / 0 | 6 / 6 / 0 / 0 | 133 / 137 / 95 / 0 | 238 / 235 / 0 / 0 |
| the program itself | 99 / 53 / 25 / 9 | 273 / 239 / 161 / 112 | 16 / 16 / 16 / 5 | 100 / 86 / 36 / 8 |
| lists | 157 / 112 / 79 / 65 | 118 / 104 / 13 / 9 | 147 / 145 / 68 / 46 | 64 / 66 / 9 / 18 |
| borrow flags | 101 / 66 / 20 / 0 | 39 / 27 / 8 / 2 | 35 / 31 / 40 / 0 | 64 / 60 / 22 / 0 |
| number text | 141 / 161 / 13 / 10 | 0 / 0 / 0 / 0 | 10 / 10 / 2 / 1 | 0 / 0 / 0 / 0 |
| copying memory | 86 / 69 / 52 / 37 | 27 / 15 / 20 / 12 | 69 / 72 / 63 / 36 | 42 / 38 / 0 / 0 |
| number rules | 45 / 36 / 32 / 2 | 11 / 12 / 3 / 4 | 12 / 14 / 8 / 0 | 32 / 28 / 15 / 1 |
| JSON text | 0 / 0 / 0 / 0 | 0 / 0 / 0 / 0 | 102 / 108 / 80 / 32 | 0 / 0 / 0 / 0 |
| other | 16 / 13 / 10 / 8 | 1 / 1 / 0 / 0 | 3 / 3 / 2 / 1 | 1 / 1 / 0 / 0 |
| sum | 2486 / 1376 / 725 / 376 | 1494 / 1191 / 283 / 259 | 1524 / 1569 / 821 / 199 | 1101 / 936 / 139 / 47 |

How to read it:

- **The `collector` row is only its own code.** Its table look-ups, allocations and count changes are in the other rows.
  The real cost is generated minus base: 45 % of `fleet`, 20 % of `script`, 8 to 15 % of `sched`, nothing in `api`.
- **Reference counts** include the wait for memory when a count is the first thing read from an object. Without the count,
  part of that wait moves to the next read.
- **Allocation** is the largest or second largest cause in every program. Only part of it is objects. Text, untyped
  records and growing buffers are the rest.
- **Hash tables** cost most in `script` and `fleet`. In `script` nearly all of it went away with short lists.
- **Text** is half the gap in `api`, mostly the marker test. After all steps it still costs 4 times what it costs by hand:
  text is UTF-16 inside and UTF-8 in JSON, and `JSON.parse` builds an untyped tree before the typed value.

Where a factor of two could come from, per program:

| Program | Gap | Largest causes |
|---|---:|---|
| `fleet` | 6.6 times | collector (1.8 times alone), then allocation and hash tables. Ownership gives 1.5 times |
| `script` | 5.8 times | tags as text and hash tables for small maps (each about 1.5 times), then ownership (1.5 times) |
| `api` | 7.7 times | the marker test (1.55 times); the rest is JSON through untyped values, UTF-16 and allocation |
| `sched` | 23 times | one untyped object literal (4.7 times); then the links between objects, which the hand version replaces with positions |

## 6. How often the patterns occur in real sources

A count over nine open-source projects, 494,541 lines. The table leaves out the two physics engines (planck and cannon),
which would dominate it: seven projects, 459,151 lines.

| Pattern | Places |
|---|---:|
| creates an object that needs a count (its fields change, or it is compared by identity) | 389 |
| creates an object that is already a plain struct today | 10,782 |
| of the 389: never leaves the frame (a) | 41 |
| of the 389: stored once (b) | 163 |
| of the 389: stored once, then used through the first name | 5 |
| of the 389: returned to the caller | 86 |
| of the 389: stored twice | 9 |
| of the 389: leaves in another way | 85 |
| names for such objects | 286 |
| of these, names that only borrow (c) | 120 |
| loops that walk `node = node.next` | 1 (36 with planck) |
| callbacks | 13,168 |
| of these, given directly to a method of an array or a map | 5,101 |
| list literals | 8,255 |
| of these, stay in the frame | 1,566 |
| `switch` on a field that is a union of texts | 37 |

- **Few places need a count at all.** Most objects are plain structs already, so most code gets nothing from (b).
- **Callbacks and lists are the common case.** The simple part of (a) is the one that fits most code.
- The count reads the syntax and follows a few levels of calls. It is an estimate of places, not of time.

## 7. Rules to prove, ordered by measured gain

1. **(c) A name that only borrows.** Gain: 16 to 19 % in `script`, 8 to 10 % in `fleet`, 1 to 6 % in `sched`.
   Claim: while the name is used, its owner is alive and the slot it was read from is not written.
   Must refuse:
   - a write, in the same range, to the list, map or field the name came from, also through a call or a callback
   - an `await` or a `yield` in the range
   - a name that is captured by a closure that lives on, stored, returned or compared later
   - a cursor `node = node.next` over nodes in `Rc<RefCell<T>>`. Safe Rust has to keep the borrow of every node passed, so
     the loop cannot be written without a count. It becomes possible only after (b), or with positions
2. **(b) One owner for life.** Gain: 22 % in `orders`, 9 to 14 % in `fleet`, 3 to 4 % in `script`, 5 % in `sched`.
   Claim: the object is stored in exactly one place, and every other name for it is a borrow by rule 1.
   Must refuse:
   - a second store, or a store in a loop that can run twice for the same object
   - a move between containers while a name for the object is used
   - comparison by identity with another name, use as a `Map` or `Set` key, capture by a closure that lives on
   - conversion to an erased value, and a container that is itself shared and can give the object away
3. **(a) Dies with the frame.** Gain: 7 to 13 % in `fleet`, 10 to 12 % in `script`.
   Claim: no store outlives the frame. The simple part is a callback given to an array method, and a list that is only
   read and iterated. The harder part is an object stored only in something that dies earlier, such as a scope in an
   inner scope.
   Must refuse:
   - a callee that keeps the argument, or whose body is not known
   - return, throw, capture by a closure that lives on, `await`
   - recursion through a value of unknown size on the stack
4. **A group of nodes with one owner** (positions in a vector). Gain: 14 to 59 % in five small programs, a loss in two.
   Not measured in a larger program. Must refuse a node that is reachable from outside the group after the group dies.

These four are general, and none of them reaches 2 times on a larger program. By the rules of the repository each needs
an AnTT proof.

What needs no ownership proof, in order of gain:

1. Build an object literal directly as the type it is used at. In `sched` the cause is one field: `this.idle.pop()!` keeps
   its `undefined` in spite of the `!`, and the whole literal becomes an untyped record.
2. Do not test keys for marker names when the key type of a `Map` is text. Someone has to check first why the test is
   there.
3. Use the arm of the enum as the tag of a union. Do not build a `String` for a `switch`.
4. Give small `Map`s no hash table. The limit of 8 is a guess that I did not tune.
5. Key a `Map` by the enum when the key is a union of texts.
6. Write whole numbers as integers, and convert plain characters in runs.
7. Decode `JSON.parse` directly into the type. Not measured. In `api` erased values are still 95 of 821 million cycles
   after all steps.

## 8. What gains nothing

- Ownership in `nums`: it has 2,002 allocations and 1,000 count operations in all.
- Ownership in `es`: at most 2 % of its allocations and about 1 % of its instructions. Its time goes to erased values.
- Passing call arguments in `script` without an erased value.
- Small maps without a hash table in `fleet`, `api` and `sched`, where the busy maps are large or have number keys.

## 9. Not measured, or unsure

- Each step was edited by hand in one program at a time. A prover that refuses more will gain less. These are ceilings.
- I did not edit `depot`, `es` or `ho`. Their rows in section 3 are counts, and the percentages under them are estimates.
  `ho` has the highest share for (a) of the larger programs (46 % of allocations) and 27 % of its time in the C library, so
  it is the best one to edit next.
- (c) and (a) in `api` were measured together, and (b) not at all.
- The steps without proof were not measured alone in `script`, except the map change. With a different order the shares
  move between the steps; the total stays.
- The split by cause follows function names. Code of the program itself and inlined code without a name can land in the
  wrong row. I trust it to about 5 points.
- The four programs are mine. They follow common patterns, but nobody runs them in production.
- The generated code came from a compiler built on 31 December 2026. I did not build the current `main`.

## 10. Compiler problems found on the way

- An interface named `Response` in the program is taken for the built-in `Response` of `fetch`, and the generated crate does
  not compile. I renamed it in `api`.
- `items[0]` of an empty list of objects gives a default object, not `undefined`. This is the open point about reads past
  the end. `sched` tests the length first.
- The `!` after `pop()` described in section 7.

## 11. How to repeat a number

Everything is in `benchmarks/ownership_ceiling`. The scripts expect a copy of `tools`, `hand` and the programs under
`~/scratch/ownership-ceiling`, with a Cargo workspace in `b` and the output of Node in `ts/<program>/node.out`.

1. `smelt build` each program into `ts/<program>/dist`.
2. `mk.py gen` and `mk.py nocc` make the two starting crates. `ladder_<program>.py` makes the steps, and `runtime.py` the
   runtime changes. Each edit checks that it finds the text it replaces, so another compiler version stops it.
3. `build.sh <crate>...` builds, `bench.py 12 <program> <variant>...` times, `split.py <program> <variant>...` makes section 5.
4. `census.sh` makes section 6; its results are in `census`.

The counting version of section 3 is not in the repository, because its allocator needs `unsafe`. It replaced `Rc` and
`Weak` with types that note, for each allocation, the highest strong count, the most owners in the heap, the frame that
made it and whether that frame had returned when it died. An allocator around the system's counted the rest.
