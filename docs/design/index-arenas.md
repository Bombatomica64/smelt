# Nodes in one list, linked by numbers (index arenas)

Status: research, 1 January 2027. Measured by hand, nothing built. Recommendation in §7: do not build arenas now;
make the cycle collector's queue cheap instead.

Today an object that can be shared is an `Rc<RefCell<..>>`. A tree, a linked list or a graph is then one allocation
per node, a counter change per copied handle, and a borrow check per read. A person porting such a program often puts
the nodes in one `Vec<Node>` and links them by `u32`. `===` is then a comparison of two numbers.

This is not the arena per web request of [`region-allocation.md`](region-allocation.md). It is one arena per type of
node, owned by what the nodes belong to.

## 1. What was measured

Nine TypeScript programs, each written as a person would write it. Smelt's output was compared with Rust written by
hand. Every version prints what Node prints.

| Program | What it does |
| --- | --- |
| `bst`, `bstsmall` | binary search tree: insert, look up, remove; 100,000 keys, or 500 keys many times |
| `bstchurn` | a tree of about 50,000 nodes, then 1.5 million removals and insertions |
| `lru`, `lruchurn` | `Map` and doubly linked list, 20,000 entries; mostly hits, or mostly new keys |
| `graph`, `graphchurn` | breadth-first walk: one graph 30 times, or 200 graphs built, walked once and dropped |
| `parsetree`, `parsecls` | a parser that builds a tree and drops it; without and with a `parent` link |

| Version | What it is |
| --- | --- |
| today | Smelt's output, as generated |
| no collector | today's without the cycle collector. Not a candidate: it leaks (254 MB in `parsecls`). It shows what the collector costs |
| clean `Rc` | by hand, still one `Rc<RefCell<..>>` per node, no needless clones, `Weak` for `parent` |
| arena | by hand, `Vec<Node>` and `u32`, no slot is ever given back |
| arena + sweep | the same; unreachable slots are found and used again (§3) |
| counted slots | the same `Vec`, one per thread, a count in each slot |

**Arena against clean `Rc` is the gain of the layout.** Arena against today also contains what any careful rewrite
gains, so it must not be quoted as the gain of arenas.

Cycles in user space, in millions; the minimum of 10 interleaved runs on the shared server:

| Program | today | today + mimalloc | no collector | clean `Rc` | arena | arena + sweep | arena against clean `Rc` |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `bst` | 3894 | 4257 | 1699 | 1566 | 1342 | 1395 | -14 % |
| `bstsmall` | 2257 | 2230 | 1134 | 1031 | 1153 | 1156 | +12 % |
| `bstchurn` | 8763 | 8224 | 3160 | 2703 | 3165 | 2611 | +17 %, with sweep -3 % |
| `lru` | 3001 | 2886 | 1138 | 892 | 588 | 571 | -34 % |
| `lruchurn` | 3608 | 3278 | 1603 | 1177 | 869 | 931 | -26 %, with sweep -21 % |
| `graph` | 3271 | 3162 | 1124 | 690 | 293 | | -58 % |
| `graphchurn` | 1352 | 1200 | 470 | 405 | 335 | | -17 % |
| `parsecls` | 3485 | 3064 | 897 | 521 | 213 | | -59 % |
| `parsetree` | 961 | 812 | (has none) | 447 | 202 | | -55 % |

Peak memory in MB (one run each; the smallest program here takes 2.3):

| Program | today | today + mimalloc | clean `Rc` | arena | arena + sweep |
| --- | ---: | ---: | ---: | ---: | ---: |
| `bst` | 28.3 | 36.0 | 7.9 | 4.3 | 4.4 |
| `bstchurn` | 24.9 | 45.7 | 5.2 | 20.1 | 4.8 |
| `lru` | 14.6 | 41.5 | 6.9 | 11.6 | 6.5 |
| `lruchurn` | 15.4 | 25.7 | 7.8 | 49.3 | 7.9 |
| `graph` | 25.4 | 38.2 | 12.3 | 7.8 | |
| `graphchurn` | 6.8 | 18.0 | 2.7 | 2.4 | |
| `parsecls` | 8.1 | 23.4 | 2.5 | 2.5 | |
| `parsetree` | 2.8 | 6.6 | 2.5 | 2.5 | |

mimalloc's peaks moved by up to 1.5 times from run to run.

What the numbers say:

- **The layout is a real gain where a program mostly walks or builds and drops**: graphs, lists and parsers, 17 to
  59 %. For search trees it is between -14 and +12 %: there the time goes to waiting for the next node and to
  comparing, not to counting.
- **The allocator is not the answer.** mimalloc changes today's output by +9 to -17 %, and takes 1.3 to 2.9 times the
  memory.
- **The largest cost today is neither the layout nor the allocator. It is the cycle collector's queue** (§2).

## 2. What the collector costs, and a cheaper queue

Eight of the nine programs have a type that could form a cycle, so its handles tell the collector each time one is
dropped while others remain (`smelt_cc_release`). Most of these programs never make a garbage cycle. They pay half to
three quarters of their time anyway ("no collector" above).

A profile shows where. For each dropped handle the collector asks "is this object queued already?", and the answer is
a look-up in a `HashSet` of addresses. In `bst`, `bstchurn` and `graph` that insert and the drop around it are 56 to
64 % of all samples. A walk down a tree drops a handle at every step, so it pays a hash look-up at every step; in `bst`
the cache misses are twice those without the collector. The queue also takes most of the memory: 28 MB against 8.

The queue already leaves a mark on the object: it holds a `Weak`. With the question put to `Rc::weak_count` in place
of the `HashSet`, and nothing else changed:

@@WK@@

The same change for a Hono server answering 5,000 requests in process (`ho`): @@HO@@

**What a real change needs.** `weak_count` is exact only for a type nothing else holds weakly. Weak back-edges
(`memory.md` §2) and the address tables (§3 there) also hold `Weak`s, and an object held by one of those would never
be queued, which leaks. Two ways to be exact:

1. a `Cell<bool>` beside the `RefCell`, the "buffered" bit of Bacon and Rajan. Exact for every type. It costs 8 bytes
   per traced object;
2. `weak_count() == 0` still proves "not queued", and the plan knows which types no weak edge and no table can reach.
   Those need no extra bytes; the others keep the `HashSet`.

The first is simpler. It changes no rule about which objects are collected, so it needs tests and no new proof.
Neither was built; only the `weak_count` form was timed.

A later step is to release nothing in a body that cannot drop a stored reference. A walk that only reads clones a
handle the structure still holds, so dropping that clone cannot leave garbage. That is a new rule about when a release
is needed, so it does need a proof.

## 3. When is a slot freed?

| Way | Cost | Fits | Does not fit |
| --- | --- | --- | --- |
| **With the whole arena**, owned by one value | nothing; the drop is one `free` | a parser's tree, a graph built once | anything that lives long and changes: `lruchurn` went from 8 to 49 MB, and grows with every new key |
| **Counts in the slots** | as much as `Rc` or more: 14 %, 40 % and 3 % slower than clean `Rc` on the three tree programs | nothing measured | cycles still leak. `Drop` cannot be given the arena, so there must be one per thread |
| **Sweep**: when the arena has doubled, mark from the owner's fields and reuse the rest | -18 to +7 % against an arena that never frees | an owner with methods: a cache, a tree | a moment when a local somewhere holds an index the sweep cannot see |

A sweep is the only way that fits a server. Memory stays below about twice what was live at the last sweep. It may
run only where no index is held outside the arena's owner. For a class such as `Cache` that is the entry of a method
called from outside, if no node ever leaves the class.

**Cycles.** An arena dropped whole frees them, and so does a sweep: it asks what can be reached, not what is
counted. Such types would need no collector. Counted slots cure nothing.

## 4. Where does the arena live?

- **A field of the owner** (`Tree { nodes, root }`, `Cache { nodes, entries, head, tail }`), where every node is made
  by the owner's methods and none is returned.
- **A local**, for a function that builds a structure, uses it and drops it. Functions it calls take `&mut Arena<Node>`.
- **One per thread** is the only form that needs no new parameters. It has no end of life, a sweep would have to know
  every local in every frame, and each access goes through the thread-local. Not recommended.

A method of a node becomes a function of the arena and an index: `node.check()` is `Node::check(&nodes, node)`. So
every function that touches a node gets a parameter, through the whole call graph. A closure that reads a node needs
the arena too, and a stored closure cannot borrow it. Programs with stored closures over nodes are out.

**The real danger is two arenas of one type.** An index says nothing about which arena it is from. In
`treeA.root = treeB.root` it would quietly name another node: a wrong result, not a panic. In Rust a hand port has the
same risk and a person checks it. A compiler has to prove it, or give both trees one arena.

## 5. Which programs qualify, and the proof

The type graph of `cycle_collection.rs` already finds the types linked to themselves. Such a group qualifies when:

1. no value of it reaches `unknown` or `any`, a structural view, a class hierarchy, an unbounded type parameter,
   reflection (`Object.keys`, `JSON.stringify`, spread), a `WeakMap` key, or a library function;
2. no stored closure, generator or `await` holds one while the arena is elsewhere;
3. **every node has one owner that can be named**: each place a node can flow to belongs to one owner value or one
   frame, and nodes of two owners never meet.

The first is close to what the collector's plan and `record_identity` ask today. The third is new. It is region
inference for one type: a flow analysis over the whole program, through calls, fields and containers, with an answer
per owner and not per type. It belongs in `smelt-mir`, and its answer in `RepresentationPlan` (#706).

An AnTT proof would have to show:

- `confined`: whatever runs, each index in a place of owner `o` was made by the arena of `o`;
- `same_node`: two indices are equal exactly where the two references were;
- `sweep_keeps`: at a point the rule accepts, every index that is read later is reachable from the owner's fields.

`Cycle.antt` gives a model of heaps and links to start from. None of the three is proved.

## 6. How often does it apply?

Counted with the TypeScript checker over 1.15 million lines: es-toolkit, remeda, date-fns, hono and nine
applications. Tests are left out. A "group" is a set of object types that link to each other. "Built" means the
program makes the objects itself; the others are only the types of JSON received from elsewhere. "Qualify" is rule 1
of §5 alone, an upper bound: rule 3 was not checked.

| Code | Lines | Object types | Linked groups | Built | Built and qualify |
| --- | ---: | ---: | ---: | ---: | ---: |
| es-toolkit, remeda, date-fns | 157,585 | 736 | 0 | 0 | 0 |
| hono | 24,816 | 504 | 5 | 4 | 0 |
| changesets, ghostfolio, medusa | 160,882 | 2,536 | 0 | 0 | 0 |
| actual | 68,042 | 1,089 | 3 | 2 | 1 |
| cannon | 14,522 | 104 | 3 | 3 | 1 |
| planck | 20,981 | 120 | 2 | 2 | 0 |
| openfront | 44,006 | 312 | 4 | 4 | 0 |
| excalidraw | 163,908 | 1,577 | 5 | 5 | 2 |
| RSSHub | 497,803 | 4,615 | 32 | 6 | 4 |
| **All** | **1,152,545** | **11,593** | **54** | **26** | **8** |

Read one by one, two of the eight would gain: the grid of excalidraw's path finder (`elbowArrow.ts`) and the islands
of cannon's `SplitSolver`, which live in module variables. The other six are a formula of a few nodes (actual), a pair
of long-lived services that point at each other (excalidraw), and in RSSHub three small trees made from a web reply and
the scopes of a small interpreter. That is a judgement from reading the types, not a measurement.

What keeps the others out is mostly a value that reaches `any` or another view, a class hierarchy, or a library call.
Hono's two router tries are near misses: they fail because the program lists the keys of a node's `children`, which
the count takes for reflection on the node. The two physics engines have one large group each (10 and 12 types), with class
hierarchies inside.

Python code was not counted.

## 7. Recommendation

**Do not build index arenas now.** The gain is real for graphs, lists and parsers, but two places in 1.15 million
lines would have it. The price is a region inference, new parameters through the call graph, and a proof, and a
mistake would be a wrong result without an error.

**Build the smaller part: the cheap queue of §2.** It reaches every program that carries the collector, whatever its
types do; it changes no signature and refuses nothing.

Then, in order of what the numbers show:

1. No release in bodies that only read (§2).
2. Close what remains between "no collector" and "clean `Rc`", 8 to 42 % of the cycles: handles cloned only to read a
   field, a field read twice for its `null` test, constructors that fill a record with defaults and then write each
   field again.
3. Look at arenas again if applications with large graphs become a target. The form to build then is the owner's
   field with a sweep.

## Limits of these numbers

- One machine, shared and busy. Cycles of one version moved by up to 2 times between runs; the minimum is given.
- One program per shape. The hand-written versions are what a careful person writes, not what Smelt would generate
  from a rule.
- A tenth program, the parser with a union of records and string operators, was timed only as generated (3215 million
  cycles, 2662 with mimalloc). No hand version was written.
- The nodes hold numbers only. Larger nodes, or nodes with strings, gain less.
- `random` and the `Map` are the same code in every version and are part of every figure.
