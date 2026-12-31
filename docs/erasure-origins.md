# Where the erased values of a program lost their type

`smelt typedness-report --erasure-origins` traces every erased use of a program to the one place its type was lost
first. Use it to answer "what do I fix to make this library typed", and to see what a change did to the causes.

```sh
smelt typedness-report Smelt.toml --erasure-origins                      # Markdown
smelt typedness-report a.ts b.py --erasure-origins --format json --output new.json
smelt typedness-report new.json --erasure-origins --against old.json     # two runs, compared
```

It judges nothing, has no baseline, and no codegen decision reads it. The gates stay `smelt-unknown-report` and
`typedness-report --baseline` ([verification-and-audit.md](verification-and-audit.md)).

## Ranking the corpus libraries

```sh
python3 scripts/ci_corpus.py prepare <library>         # once per clone, as CI does
python3 scripts/erasure_ranking.py --out rank/new --against rank/old
```

It traces the six libraries into `rank/new/<library>.json` and writes `rank/new/ranking.md`: the causes by their uses in
library code and in all code, the sub-issue of #702 that owns each, the declarations with the most uses, and what
changed since `rank/old`. `--smelt` and `--repos` name another binary and other clones. The mapping from a rule to a
cause and its owner is `CAUSES` in the script; a rule without an entry is listed under its own name.

A body that copies or compares whatever it is given, member by member, needs the erased value (es-toolkit `clone` and
`bindAll`, radash `isEqual`, remeda `isDeepEqual`: 111 uses of library code on 29 December). They count as boundary,
though the trace cannot tell them from the other uses in a body and has them under `avoidable`.

## What is counted

A **use** is a place whose emitted Rust type mentions the erased value (`SmeltUnknown`, `SmeltErasedFunction`,
`SmeltPyValue`). `value`, `read` and `call` are the uses the typedness metric counts, and their totals are its totals
file by file: a difference is an error, never a report. The other kinds are listed beside them and are in no total:

| Kind | Place |
| --- | --- |
| `write` | a store into a field, an element or a module variable |
| `return` | what a function or closure returns |
| `capture` | a value a closure takes from around it |
| `element` | the elements of a collection the program builds |
| `union-arm` | an arm of a union |
| `slot` | a declared field or module variable |
| `erases`, `restores` | a typed value handed to an erased place, and an erased value handed to a typed one |

An **origin** is the first loss. A value that is erased because the value it was read from is erased has the origin of
that value, and a type parameter that is erased because a caller passes an erased argument has the origin of the
argument. So a chain of values or callers is counted once, at its start, and the uses of all origins add up to the uses.

| Stage | The type was lost |
| --- | --- |
| `source` | in the source: `unknown`, `any`, `object`, `JSON.parse`. A genuine boundary unless it is an explicit `any` |
| `frontend` | before HIR |
| `call-site` | at a call that does not say what a type parameter is |
| `lift-gate` | where the type parameters that become Rust generics are chosen |
| `body-use` | at a use in an optimized body that needs more than an opaque value |
| `mir` | in MIR: HIR has the type and optimized MIR does not |
| `representation` | where no Rust type is known for it |
| `unexplained` | nowhere that is recorded. A gap of the records, never folded into another cause |

`also` names a second, independent loss that reaches the same use. The use stays erased when only its first loss is
removed. It is a lower bound of what is behind a cause: a loss that shows only once the first type is known is not in
the program yet.

`approximate` marks an origin that is the nearest decision recorded around the place, not one recorded at it.

## The JSON format

`version` is 1. It changes when a field changes meaning or goes away; a new field does not change it. Reading another
version is an error. Fields that have nothing to say are absent.

- `inputs`, by input:
  - `intake`: what became of the sources before MIR.
    - `stopped`: the `stage` (`resolve`, `check`, `lower`, `mir`, `emit`) and `message`, when it was not measured whole.
      The other inputs are measured all the same, and the command succeeds.
    - `sources`: a digest of the source names and texts. Two runs over one pin have the same.
    - `files`: `found` under the manifest's roots, lowered `library` and `test` files, and those `unreached` by any
      entry or test.
    - `test_cases` and `tests_without_cases`.
    - `rejected`: what the frontends reject, all of it, not only what stopped the run.
    - `missing_packages`: packages that resolve to no file, with the files that import them. A test framework Smelt
      models itself is among them when it is not installed.
    - `checker`: what the type checkers report, by code, with how often.
  - `sections`: the concrete, generic and erased uses by section (`application`, `library`, `test`, and a `--group`'s
    name) and kind.
  - `emitted`: what the generated Rust says. See below.
- `origins`, the most counted uses first: `input`, `file`, `line`, `column`, `owner`, `subject`, `stage`, `reason`
  ([erasure-reasons.md](erasure-reasons.md)), `class`, `rule`, `approximate`, `source` (the text there), `checker` (the
  shape of the TypeScript checker's type there) and `uses` by section and kind. Origins of one stage, reason and rule
  are one cause. An origin with no uses is there because an `also` names it.
- `uses`: `file`, `line`, `column`, `section`, `owner`, `kind`, `name` (`_` for a temporary), `origin` and `also`
  (positions in `origins`), `through` (the places between the use and the origin, nearest first), and its type at every
  step: `declared` (as written), `checker`, `hir`, `mir`, `rust`. `hir` is absent for a temporary only MIR has.
- `unreached`: the recorded decisions no use comes from, by reason: discarded trials, code that is not in the program,
  and values that got their type back.

## The emitted Rust as evidence

The uses come from the representation plan. `emitted` is read from the text of the generated program and asks the plan
nothing:

- `agree`, `differ`, `absent`: the functions whose emitted signature is erased where the plan says so, those that
  are not (with both sides), and those with no function of their name.
- `helpers`: the conversions Smelt writes as functions of their own, which no source line stands for. `made_for` is
  the operation that makes one, `operation` is what its two types say (`restores` a type with no erased part, `erases`
  one, `adapts` between two), `nested` tells an erased part inside a larger type, and `used_in` the functions calling it.
- `words`: the words naming the erased value outside the runtime.

## Comparing two runs

`--against` takes the JSON of an earlier run. Uses are matched by input, file, owner, kind and name, so moving code
does not make them other uses. `causes` and `origins` list what changed. `moved` lists the uses that are erased in both
runs for another cause now: they are what a removed cause did not give. `same_sources` is false when the runs did not
read the same texts.

An earlier run of which only a `smelt-typedness.json` is left has totals and no causes: `totals_only` is true and only
the totals are compared.
