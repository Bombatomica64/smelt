# AnTT proofs of Smelt's provers

Some passes change the generated Rust because they proved something: that an index is in
range, that a `number` is an integer. [AnTT](https://github.com/anthropics/rattle), a proof
assistant, checks that the logic of those provers is right. The proofs are in `proofs/`.

```
scripts/check_proofs.py            # check everything, about 4 s
scripts/check_proofs.py --build    # the same, building AnTT first if this machine has none
```

The first build takes about 17 CPU-minutes (6 minutes on 4 cores) and 1 GB of disk while it runs.
The result stays in `~/.cache/smelt/antt/<commit>`, shared by all checkouts. On the shared
machine, run the build through the build semaphore. AnTT's commit is pinned as the tool `antt`
in `.github/compat/libraries.json`.

## When a change comes with a proof

Write or update a proof when the change alters **a rule that decides whether a fact holds**:

- how facts combine, join, widen, or are forgotten;
- what a guard, an assignment or a length says as a fact;
- a new abstract domain, or a new operation of one, such as `Interval::mul`;
- a new conclusion that codegen acts on.

No proof is needed for what can only lose an optimization (which candidates are tried, iteration
order, widening thresholds, round limits), for data structures and speed, or for lowering that
decides nothing. Those need tests.

Every such change, with or without a proof, adds the shared cases that would have caught a mistake
in it, a negative one included.

## What is proved

Everything below is about the **model** in `proofs/src`. For the bounds prover it is over exact
integers, for any number of variables. A fact is `x - y <= c`; variable 0 is the constant zero, so `x <= c` is `x - zero <= c`.

| Module | Rust it models | Theorems |
| --- | --- | --- |
| `Bound` | the bounds in a table | `path`: `x - y <= a` and `y - z <= b` give `x - z <= a + b` |
| `Closure` | closure of the table | `walk_sound`: the sum along any path is a true fact. `negative_cycle`: a negative cycle leaves no state. `close_exact`: `close` keeps exactly the same states. `contradiction_sound`: a negative diagonal after `close` leaves no state |
| `Forget` | the kill of a variable | `forget_sound`: what remains holds whatever the variable becomes. `forget_exact`: after closure, each state of what remains extends to a state of the whole table |
| `Complete` | (precision) | `nonempty`: a closed table with no negative diagonal has a state. `counterexample`: if the entry for `x`, `y` does not give `x - y <= c`, some state breaks it |
| `Fact` | guards, length facts | `guard_taken`, `guard_not_taken`: the facts on each edge of `<`, `<=`, `>`, `>=`, `==`, `!=`. `comparison_exact`: they say no less than the comparison, `!=` apart. `nonnegative_fact`: `0 <= len` |
| `Point` | what is known at a point | `step_sound`, `step_exact`: `x = c`, `x = y + c`, `x = x + c`, a new fact, a forgotten variable. `merge_sound`, `merge_best`: the join. `in_bounds_sound`: a yes means `0 <= i` and `i < len` |
| `Flow` | merges and loop heads | `loop_head`: facts true on entry that the body preserves hold at every iteration. `invariant`: the same for any control-flow graph, so for branches, nested loops and several back edges |
| `Interval` | `Interval` in `integer_range.rs` | `add_sound`, `sub_sound`, `mul_sound`, `join_sound`, `widen_sound`, `new_sound`, `at_least_sound`, `at_most_sound`: the result holds every value it should |
| `Answer` | a whole query | `answer_proved`, `answer_unproved`, `answer_unreachable`: what each answer means |
| `Cycle` | `traced_components` in `cycle_collection.rs`: which types carry the cycle collector | `early_only`: references made while nothing points to their source never close a cycle. `plain_sound`: an object of a type the program answers `plain` is on no cycle of references. `late_closes`: a run with a late reference can make a cycle, so the model does not rule them all out |

`close`, `step`, `merge`, `implies`, `covers` and `answer` are programs. The theorems are about
those programs, and the shared cases run them.

There is no axiom and no hole. Notes on the edges:

- `Flow` checks a candidate and does not find one, so candidate selection, widening and iteration
  order need no trust. Nothing is proved about termination. A known trap: closing a table again
  after widening it can undo the widening for ever.
- `loop_head` takes a body that is one straight list of steps. `invariant` is the rule for the rest;
  it asks for a proof that each edge preserves the facts, which `run_sound` and `covers_sound` give.
- `mul` is ahead of the Rust, which has no `Interval::mul`. It is the hull of the four products of
  the ends, and unbounded unless all four ends are finite.

## What stays trusted

The proofs do not show that the Rust is correct. Trusted are:

- **that the Rust does what the model does.** The shared cases test it; they do not prove it. The
  model's integers have no size: Rust must drop a fact whose sum overflows. To clamp a sum down to
  the largest `i64` would claim a bound that is not true;
- **the translation of MIR into facts**: which statement gives which fact, that a variable is an
  integer at all, that a length variable is the `Vec`'s length;
- **the kill rules**: that every statement that can change a value or a length forgets it;
- the control-flow graph, and that the facts are asked for at the right place;
- **for `Cycle`, the graph itself**: that every reference an object can hold has an edge between
  their types, and that an edge called early is only ever made while nothing points to its source
  (`cycle_collection/late_writes.rs`). A mistake there leaks memory; it never frees a live value;
- **AnTT**: its kernel, its elaborator, and its native big-number arithmetic (the extension `nat`).
  It is a young tool, and its own documents list known ways to a false statement;
- that the statements say what we mean. Review them as you would a specification.

A wrong fact still costs a panic and not a wrong value, since codegen keeps Rust's checked `[]`.

## Shared cases

`proofs/cases/*.json` hold questions with their answers. AnTT runs the model on each, and the Rust
tests are to run the prover on the same files. When either side changes its mind, its own check fails.

### `zones.json`

```json
{"name": "counter_step", "facts": [["i", "len", -1]], "then": [{"assign": ["i", "i", 1]}],
 "query": ["i", "len", 0], "answer": "proved"}
```

Start with nothing known, take in the `facts`, run the steps in `then` (optional), and ask the `query`.

- A fact or a query `[x, y, c]` is `x - y <= c`. Variables are names, and `"zero"` is the constant 0.
  Nothing else is implied: `len >= 0` is there only if a fact says so.
- A step is one of
  - `{"assume": [x, y, c]}`: the fact holds from here on;
  - `{"assign": [x, y, c]}`: `x = y + c`. `x = c` is `[x, "zero", c]`, and `x` may be `y`;
  - `{"forget": x}`: `x` now has some unknown value;
  - `{"guard": [a, op, b, taken]}`: the edge where `a op b` came out as `taken`. An operand is a
    variable, an integer, or `[variable, offset]`.
- `"join": [{"facts": …, "then": …}, …]`, in place of `facts` and `then`, gives the paths that meet
  before the query.
- `answer`:
  - `"proved"`: the end can be reached, and the fact holds each time;
  - `"unproved"`: the end can be reached in a state where the fact is false. The one exception is a
    `!=` guard, which gives no fact, so an answer after it only says that the facts do not suffice;
  - `"unreachable"`: the facts contradict each other on every path.

By the theorems in `Answer`, exactly one answer is right for a case, however it is computed. So a
prover that answers `unproved` where the file says `proved` is not wrong, but it is less precise than
the design; and `proved` where the file says `unproved` is a bug.

Bounds reach the ends of `i64`. A sum that does not fit has to give no fact.

### `intervals.json`

`{"name", "op", "left", "right", "result"}`, with `op` one of `add`, `sub`, `join`, `widen`, `mul`.
An interval is `[lo, hi]`, and `null` is no bound on that side. `widen` widens `left` by `right`, and
has sorted `thresholds`. A Rust test skips `mul` until `Interval` has one.

### `cycles.json`

```json
{"name": "field_written_later", "components": [["node", "child"]],
 "edges": [["node", "child", "late"], ["child", "node", "early"]], "type": "node", "answer": "traced"}
```

- An edge `[a, b, when]` says that a value of type `a` can own one of type `b`. `"early"` means the
  reference is only made while nothing points to its `a` yet; `"late"` is every other one.
- `components` are the strongly connected components, each after the ones it leads to. A type is
  named in exactly one.
- `answer` for `type`: `"plain"`, no value of it can be on a cycle; `"traced"`, one may be; or
  `"malformed"`, the components are not in that order, so they decide nothing. The Rust
  test takes the components from the case; that the compiler computes the right ones is not checked
  here, but a wrong order gives `malformed`, and then every type is traced.

## How to write one

1. Run `scripts/check_proofs.py --prepare`. It puts AnTT's library in `proofs/.antt`, writes
   `proofs/src/Cases.antt`, and prints the command that checks quickly, with a cache.
2. Write the model as a function that computes, close to the Rust, with the Rust name in a comment.
   Mark it `unfoldable pub`, and add it to the module's `runs`, so that the cases can run it.
3. State the theorem about that function. Say in words above it what it means for a run.
4. Leave holes (`?goal`) and fill them in, outside first. `antt check --allow-holes FILE` shows each
   goal. `omega linear` closes most goals about integers.
5. Add cases, negative ones too, then plant a defect in the model and see the check fail.
6. A new file needs a `pub mod` line in `proofs/src/Lib.antt`. The check fails without it.

AnTT has a [guide for agents](https://github.com/anthropics/rattle/blob/main/skills/antt/SKILL.md) and a
[primer](https://github.com/anthropics/rattle/blob/main/antt/docs/primer.md) on the language. Write no `axiom`; the check refuses one even if the project file allows it.

## CI

`.github/workflows/proofs.yml` runs the script when `proofs/`, the bounds prover, `integer_range.rs`,
the script or the pin changes. It builds AnTT from the pinned source, never from a downloaded binary,
and caches it by commit. A run whose cache entry is missing takes the build's 6 minutes or so on top.

Planted defects (2026-12-23, each restored after):

| Planted | Result |
| --- | --- |
| `path` with the bound `a + b - 1` | refused at `path` |
| a hole in `path`; a hole in a lemma nothing uses | refused, both |
| an axiom of `⊥`; the same, listed under `"axioms"` in the project file | refused, both |
| `relax` that reads the wrong entry of the second row | refused at `entry-relax` |
| `a < b` read as `a - b <= 0` | refused at `comparison_exact`, and 4 cases fail |
| `close` without its last pivot | refused at `close_exact` and `close_tight` |
| `forget` that clears only the row | refused at `forget_column` |
| a case with the wrong answer | refused at that case |
| a file that no `mod` line names | refused by name |
| an early reference that need not be fresh; one from an object to itself | refused at `ages`, both |
| `collection` that ignores late edges; one that does not check the order | cases fail, both |
| a wrong component lookup | refused at `plain_sound`'s lemma `split`, and a case fails |
