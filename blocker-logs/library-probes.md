# Bug-library transpile probes (TypeScript + Python)

_Generated 2026-12-31 by the `library-probes` workflow (`scripts/probe_libraries.py`)._

Each library is checked out at a pinned ref (see `.github/compat/libraries.json`), prepared as the CI regression jobs prepare it (`scripts/ci_corpus.py`), given its `.github/compat/<name>/Smelt.toml`, and run through `smelt probe`. If a crate is emitted, its generated `cargo test` suite is run and counted. Otherwise the probe lowers the modules its entries and tests reach, past the first failure, to enumerate the distinct blocker classes. An abort at `(specialization: ...)` means the library's definition-time Python could not be run, usually because a dependency is not installed; what needed it is then counted as `definition-time metaprogramming ... requires host-runtime specialization`.

**Blocker categories** (decided by the compiler, `crates/smelt-stdlib/src/category.rs`):
- **missing-stdlib** — a JS/Python builtin or stdlib API Smelt does not model yet (an import of a package that is not installed counts here too).
- **unsupported-lowering** — a language construct Smelt does not lower into Rust yet.
- **type-constraint** — source outside Smelt's typed subset, such as a missing annotation.
- **unresolved-reference** — a name that resolves to no declaration or known builtin.

## Summary

| Library | Lang | Transpile | Tests (pass/fail) | First abort | Blocker classes | Occurrences by category |
| --- | --- | --- | --- | --- | ---: | --- |
| [remeda](https://github.com/remeda/remeda) | TS | **yes** | 1789 / 0 | — | — | — |
| [es-toolkit](https://github.com/toss/es-toolkit) | TS | **yes** | 1054 / 5 | — | — | — |
| [hono](https://github.com/honojs/hono) | TS | **yes** | 451 / 3 | — | — | — |
| [radash](https://github.com/sodiray/radash) | TS | **yes** | 381 / 6 | — | — | — |
| [ts-pattern](https://github.com/gvergnaud/ts-pattern) | TS | **yes** | 437 / 1 | — | — | — |
| [valibot](https://github.com/fabian-hiller/valibot) | TS | **no** | n/a | `library/src/storages/globalMessage/globalMessage.ts` | 8 | unsupported-lowering 21, type-constraint 6 |
| [neverthrow](https://github.com/supermacro/neverthrow) | TS | **no** | n/a | `src/result.ts` | 3 | unsupported-lowering 3 |
| [immer](https://github.com/immerjs/immer) | TS | **no** | n/a | `__tests__/spec_ts.ts` | 5 | unresolved-reference 56, internal 15, unsupported-lowering 5 |
| [rxjs](https://github.com/ReactiveX/rxjs) | TS | **no** | n/a | `packages/observable/src/observable.ts` | 9 | unresolved-reference 171, missing-stdlib 122, unsupported-lowering 13 |
| [date-fns](https://github.com/date-fns/date-fns) | TS | **yes** | 330 / 0 | — | — | — |
| [returns](https://github.com/dry-python/returns) | PY | **no** | n/a | `(specialization: ModuleNotFoundError: No module named 'pytest')` | 14 | unsupported-lowering 359 |
| [result](https://github.com/rustedpy/result) | PY | **no** | n/a | `(specialization: ModuleNotFoundError: No module named 'typing_extensions')` | 9 | unsupported-lowering 15 |
| [more-itertools](https://github.com/more-itertools/more-itertools) | PY | **no** | n/a | `more_itertools/recipes.py` | 31 | unsupported-lowering 1859, type-constraint 71 |
| [funcy](https://github.com/Suor/funcy) | PY | **no** | n/a | `(specialization: ModuleNotFoundError: No module named 'pytest')` | 23 | unsupported-lowering 503, type-constraint 152 |
| [toolz](https://github.com/pytoolz/toolz) | PY | **no** | n/a | `toolz/itertoolz.py` | 27 | unsupported-lowering 532, type-constraint 88 |
| [cachetools](https://github.com/tkem/cachetools) | PY | **no** | n/a | `src/cachetools/_cached.py` | 9 | unsupported-lowering 30, type-constraint 19 |

## remeda

- Source: `remeda/remeda` @ `3c80f28bb394`
- Transpile: **yes** — Rust crate emitted
- Generated `cargo test`: **1789 passed / 0 failed**

## es-toolkit

- Source: `toss/es-toolkit` @ `e008a2818cd8`
- Transpile: **yes** — Rust crate emitted
- Generated `cargo test`: **1054 passed / 5 failed**

## hono

- Source: `honojs/hono` @ `0f5ad7b6bf0c`
- Transpile: **yes** — Rust crate emitted
- Generated `cargo test`: **451 passed / 3 failed**

## radash

- Source: `sodiray/radash` @ `4cab1900d08e`
- Transpile: **yes** — Rust crate emitted
- Generated `cargo test`: **381 passed / 6 failed**

## ts-pattern

- Source: `gvergnaud/ts-pattern` @ `c92ca435c7e1`
- Transpile: **yes** — Rust crate emitted
- Generated `cargo test`: **437 passed / 1 failed**

## valibot

- Source: `fabian-hiller/valibot` @ `1f9b18338ad5`
- Transpile: **no** — `smelt build` aborts at `library/src/storages/globalMessage/globalMessage.ts`
- Tests passing: **n/a** (no Rust crate emitted)
- Source files: 1083 · with blockers: 24

| Occurrences | Files | Category | Blocker class |
| ---: | ---: | --- | --- |
| 14 | 14 | unsupported-lowering | computed member callee is not callable (…) |
| 3 | 3 | type-constraint | cannot prove `X` (…) is assigned whenever this read runs: when the program runs from `X`, nothing in |
| 3 | 3 | type-constraint | cannot prove `X` (…) is assigned whenever this read runs: when the program runs from `X`, the statem |
| 2 | 2 | unsupported-lowering | expect(…).resolves/rejects actual value must be a Promise<T> |
| 2 | 2 | unsupported-lowering | string includes requires string receiver and argument |
| 1 | 1 | unsupported-lowering | JSON.parse<T>() currently supports exactly one text argument |
| 1 | 1 | unsupported-lowering | `X` is not modelled |
| 1 | 1 | unsupported-lowering | describe blocks only support direct it/test/describe calls for now |

## neverthrow

- Source: `supermacro/neverthrow` @ `5ef3a018bda7`
- Transpile: **no** — `smelt build` aborts at `src/result.ts`
- Tests passing: **n/a** (no Rust crate emitted)
- Source files: 8 · with blockers: 3

| Occurrences | Files | Category | Blocker class |
| ---: | ---: | --- | --- |
| 1 | 1 | unsupported-lowering | implemented interface method `X` has a mismatched signature |
| 1 | 1 | unsupported-lowering | only expect(…).not matcher modifiers are supported |
| 1 | 1 | unsupported-lowering | yield* union member is not a typed iterable carrier |

## immer

- Source: `immerjs/immer` @ `a3be9df762c1`
- Transpile: **no** — `smelt build` aborts at `__tests__/spec_ts.ts`
- Tests passing: **n/a** (no Rust crate emitted)
- Source files: 24 · with blockers: 15

| Occurrences | Files | Category | Blocker class |
| ---: | ---: | --- | --- |
| 56 | 9 | unresolved-reference | unresolved identifier `X` |
| 15 | 3 | internal | the item reserved for `X`, which a module evaluated before this one reads through an import cycle, w |
| 3 | 1 | unsupported-lowering | rest parameter type must resolve to an array type |
| 1 | 1 | unsupported-lowering | an iterator object literal with a spread member is not lowered yet |
| 1 | 1 | unsupported-lowering | slice indexes must be numbers |

## rxjs

- Source: `ReactiveX/rxjs` @ `c15b37f81ba5`
- Transpile: **no** — `smelt build` aborts at `packages/observable/src/observable.ts`
- Tests passing: **n/a** (no Rust crate emitted)
- Source files: 376 · with blockers: 282

| Occurrences | Files | Category | Blocker class |
| ---: | ---: | --- | --- |
| 171 | 166 | unresolved-reference | unresolved identifier `X` |
| 121 | 113 | missing-stdlib | unresolved package `X`: not a source file and not a modeled host module |
| 5 | 5 | unsupported-lowering | the module binding `X` is read where Smelt has neither a slot nor an item for its value |
| 4 | 2 | unsupported-lowering | this-parameter abstract methods are not lowered yet |
| 1 | 1 | unsupported-lowering | Set.add item must match the set element type |
| 1 | 1 | missing-stdlib | `X` is not modeled |
| 1 | 1 | unsupported-lowering | a value of this type where an `X` is expected is not lowered yet (…) |
| 1 | 1 | unsupported-lowering | dynamic computed interface methods are not lowered yet |
| 1 | 1 | unsupported-lowering | property names must be static identifiers or string literals |

## date-fns

- Source: `date-fns/date-fns` @ `cd53d2538cfa`
- Transpile: **yes** — Rust crate emitted
- Generated `cargo test`: **330 passed / 0 failed**

## returns

- Source: `dry-python/returns` @ `04e820c71461`
- Transpile: **no** — `smelt build` aborts at `(specialization: ModuleNotFoundError: No module named 'pytest')`
- Tests passing: **n/a** (no Rust crate emitted)
- Source files: 200 · with blockers: 83

| Occurrences | Files | Category | Blocker class |
| ---: | ---: | --- | --- |
| 271 | 49 | unsupported-lowering | `X` is not supported: Smelt has no mapping for this imported API |
| 29 | 29 | unsupported-lowering | definition-time metaprogramming for 'X' requires host-runtime specialization |
| 11 | 1 | unsupported-lowering | the decorator `X` on a function inside a function |
| 9 | 4 | unsupported-lowering | unresolved name 'X' |
| 7 | 3 | unsupported-lowering | only calls to top-level functions, class constructors, and print() are supported |
| 6 | 4 | unsupported-lowering | pytest.mark.parametrize supports only bool, number, string, None, tuple, and list literals |
| 4 | 4 | unsupported-lowering | class 'X': multiple inheritance needs every base to be a plain class name |
| 4 | 4 | unsupported-lowering | pytest.mark.parametrize names must be a string literal |
| 4 | 3 | unsupported-lowering | unknown class field `X` |
| 4 | 2 | unsupported-lowering | only `X` deletion is supported |
| 4 | 1 | unsupported-lowering | pytest.mark.parametrize rows must be a list or tuple literal |
| 3 | 3 | unsupported-lowering | attribute access is only supported on class instances |
| 2 | 1 | unsupported-lowering | `X` is not an exception class |
| 1 | 1 | unsupported-lowering | isinstance() of `X` is not supported |

## result

- Source: `rustedpy/result` @ `0b855e1e38a0`
- Transpile: **no** — `smelt build` aborts at `(specialization: ModuleNotFoundError: No module named 'typing_extensions')`
- Tests passing: **n/a** (no Rust crate emitted)
- Source files: 5 · with blockers: 4

| Occurrences | Files | Category | Blocker class |
| ---: | ---: | --- | --- |
| 3 | 1 | unsupported-lowering | `X` is not supported: Smelt has no mapping for this imported API |
| 2 | 2 | unsupported-lowering | definition-time metaprogramming for 'X' requires host-runtime specialization |
| 2 | 1 | unsupported-lowering | `X` accepts 0 positional sub-patterns (…) |
| 2 | 1 | unsupported-lowering | `X` needs an exception class, an exception instance or None |
| 2 | 1 | unsupported-lowering | function 'X' call argument count does not match parameters |
| 1 | 1 | unsupported-lowering | attribute access is only supported on class instances |
| 1 | 1 | unsupported-lowering | isinstance() of `X` is not supported |
| 1 | 1 | unsupported-lowering | next() takes an iterator: a generator, or an object with a `X` |
| 1 | 1 | unsupported-lowering | the yielded value must have the generator'X' |

## more-itertools

- Source: `more-itertools/more-itertools` @ `5d946b3590bf`
- Transpile: **no** — `smelt build` aborts at `more_itertools/recipes.py`
- Tests passing: **n/a** (no Rust crate emitted)
- Source files: 7 · with blockers: 4

| Occurrences | Files | Category | Blocker class |
| ---: | ---: | --- | --- |
| 1123 | 2 | unsupported-lowering | unknown class field `X` |
| 564 | 2 | unsupported-lowering | `X` is not supported: Smelt has no mapping for this imported API |
| 60 | 3 | unsupported-lowering | generator function 'X' needs an `X` or `X` return annotation |
| 59 | 3 | type-constraint | function 'X' must have an explicit return type annotation |
| 18 | 2 | unsupported-lowering | unresolved name 'X' |
| 12 | 2 | type-constraint | method 'X' must have an explicit return type annotation |
| 11 | 2 | unsupported-lowering | only calls to top-level functions, class constructors, and print() are supported |
| 11 | 1 | unsupported-lowering | lambda expressions need an expected `X` type from their context (…) |
| 9 | 2 | unsupported-lowering | nested class definitions are not yet supported |
| 8 | 1 | unsupported-lowering | str.replace() requires exactly pattern and replacement string arguments; count is not supported yet |
| 6 | 2 | unsupported-lowering | parameter 'X' admits None and defaults to something else; Smelt cannot tell an omitted argument from |
| 6 | 2 | unsupported-lowering | permutations() r must be a non-negative int literal: it fixes the arity of the yielded tuples |
| 6 | 2 | unsupported-lowering | permutations() without r yields tuples as long as its source; pass r, or a source of static length |
| 5 | 1 | unsupported-lowering | the decorator `X` on a function inside a function |

17 less frequent classes are not listed.

## funcy

- Source: `Suor/funcy` @ `9eb04473e31b`
- Transpile: **no** — `smelt build` aborts at `(specialization: ModuleNotFoundError: No module named 'pytest')`
- Tests passing: **n/a** (no Rust crate emitted)
- Source files: 35 · with blockers: 31

| Occurrences | Files | Category | Blocker class |
| ---: | ---: | --- | --- |
| 338 | 11 | unsupported-lowering | only calls to top-level functions, class constructors, and print() are supported |
| 148 | 18 | type-constraint | function 'X' must have an explicit return type annotation |
| 47 | 7 | unsupported-lowering | the decorator `X` on a function inside a function |
| 32 | 9 | unsupported-lowering | `X` is not supported: Smelt has no mapping for this imported API |
| 17 | 5 | unsupported-lowering | nested class definitions are not yet supported |
| 12 | 3 | unsupported-lowering | generator function 'X' needs an `X` or `X` return annotation |
| 11 | 6 | unsupported-lowering | unresolved name 'X' |
| 8 | 1 | unsupported-lowering | all() and any() currently support exactly one bool list argument |
| 7 | 2 | unsupported-lowering | isinstance() of `X` is not supported |
| 4 | 3 | type-constraint | method 'X' must have an explicit return type annotation |
| 4 | 3 | unsupported-lowering | pytest.mark.parametrize supports only bool, number, string, None, tuple, and list literals |
| 4 | 1 | unsupported-lowering | parameter 'X' admits None and defaults to something else; Smelt cannot tell an omitted argument from |
| 3 | 2 | unsupported-lowering | a value of type `X` has no known method `X`: annotate it |
| 3 | 2 | unsupported-lowering | defaultdict() takes a default factory and an optional mapping |

9 less frequent classes are not listed.

## toolz

- Source: `pytoolz/toolz` @ `568c2b839397`
- Transpile: **no** — `smelt build` aborts at `toolz/itertoolz.py`
- Tests passing: **n/a** (no Rust crate emitted)
- Source files: 51 · with blockers: 18

| Occurrences | Files | Category | Blocker class |
| ---: | ---: | --- | --- |
| 382 | 13 | unsupported-lowering | `X` is not supported: Smelt has no mapping for this imported API |
| 85 | 11 | type-constraint | function 'X' must have an explicit return type annotation |
| 40 | 10 | unsupported-lowering | only calls to top-level functions, class constructors, and print() are supported |
| 18 | 6 | unsupported-lowering | unresolved name 'X' |
| 16 | 5 | unsupported-lowering | nested class definitions are not yet supported |
| 16 | 2 | unsupported-lowering | unknown class field `X` |
| 11 | 1 | unsupported-lowering | class 'X' takes no keyword arguments |
| 9 | 1 | unsupported-lowering | generator function 'X' needs an `X` or `X` return annotation |
| 5 | 2 | unsupported-lowering | lambda expressions need an expected `X` type from their context (…) |
| 4 | 2 | unsupported-lowering | class 'X': decorator 'X' is not supported |
| 4 | 2 | unsupported-lowering | parameter 'X' admits None and defaults to something else; Smelt cannot tell an omitted argument from |
| 3 | 2 | type-constraint | method 'X' must have an explicit return type annotation |
| 3 | 1 | unsupported-lowering | a set item must have one type; this literal mixes types of tuple (…) |
| 3 | 1 | unsupported-lowering | attribute access is only supported on class instances |

13 less frequent classes are not listed.

## cachetools

- Source: `tkem/cachetools` @ `340c474a11bd`
- Transpile: **no** — `smelt build` aborts at `src/cachetools/_cached.py`
- Tests passing: **n/a** (no Rust crate emitted)
- Source files: 20 · with blockers: 4

| Occurrences | Files | Category | Blocker class |
| ---: | ---: | --- | --- |
| 20 | 2 | unsupported-lowering | unknown class field `X` |
| 12 | 3 | type-constraint | function 'X' must have an explicit return type annotation |
| 7 | 3 | type-constraint | method 'X' must have an explicit return type annotation |
| 3 | 2 | unsupported-lowering | parameter 'X' admits None and defaults to something else; Smelt cannot tell an omitted argument from |
| 3 | 1 | unsupported-lowering | `X` is not supported: Smelt has no mapping for this imported API |
| 1 | 1 | unsupported-lowering | `X` declares fields without types; declare a `X` class with annotated fields instead |
| 1 | 1 | unsupported-lowering | class 'X': decorator 'X' is not supported |
| 1 | 1 | unsupported-lowering | only calls to top-level functions, class constructors, and print() are supported |
| 1 | 1 | unsupported-lowering | super().__init__() takes no keyword arguments |

## Highest-leverage gaps

Blocker classes hit by more than one probed library; fixing these unlocks the most surface.

| Libraries hit | Total occ. | Category | Blocker class |
| ---: | ---: | --- | --- |
| 6 (cachetools, funcy, more-itertools, result, returns, toolz) | 1255 | unsupported-lowering | `X` is not supported: Smelt has no mapping for this imported API |
| 5 (cachetools, funcy, more-itertools, returns, toolz) | 397 | unsupported-lowering | only calls to top-level functions, class constructors, and print() are supported |
| 5 (funcy, more-itertools, result, returns, toolz) | 10 | unsupported-lowering | attribute access is only supported on class instances |
| 4 (cachetools, more-itertools, returns, toolz) | 1163 | unsupported-lowering | unknown class field `X` |
| 4 (cachetools, funcy, more-itertools, toolz) | 304 | type-constraint | function 'X' must have an explicit return type annotation |
| 4 (funcy, more-itertools, returns, toolz) | 65 | unsupported-lowering | the decorator `X` on a function inside a function |
| 4 (funcy, more-itertools, returns, toolz) | 56 | unsupported-lowering | unresolved name 'X' |
| 4 (cachetools, funcy, more-itertools, toolz) | 26 | type-constraint | method 'X' must have an explicit return type annotation |
| 4 (cachetools, funcy, more-itertools, toolz) | 17 | unsupported-lowering | parameter 'X' admits None and defaults to something else; Smelt cannot tell an omitted argument from |
| 3 (funcy, more-itertools, toolz) | 81 | unsupported-lowering | generator function 'X' needs an `X` or `X` return annotation |
| 3 (funcy, more-itertools, toolz) | 42 | unsupported-lowering | nested class definitions are not yet supported |
| 3 (funcy, result, returns) | 33 | unsupported-lowering | definition-time metaprogramming for 'X' requires host-runtime specialization |
| 3 (funcy, more-itertools, toolz) | 18 | unsupported-lowering | lambda expressions need an expected `X` type from their context (…) |
| 3 (funcy, result, returns) | 9 | unsupported-lowering | isinstance() of `X` is not supported |
| 3 (cachetools, more-itertools, toolz) | 7 | unsupported-lowering | class 'X': decorator 'X' is not supported |
| 3 (funcy, returns, toolz) | 6 | unsupported-lowering | only `X` deletion is supported |
| 2 (immer, rxjs) | 227 | unresolved-reference | unresolved identifier `X` |
| 2 (funcy, returns) | 10 | unsupported-lowering | pytest.mark.parametrize supports only bool, number, string, None, tuple, and list literals |
| 2 (cachetools, funcy) | 3 | unsupported-lowering | `X` declares fields without types; declare a `X` class with annotated fields instead |
| 2 (returns, toolz) | 3 | unsupported-lowering | `X` is not an exception class |
| 2 (funcy, toolz) | 3 | unsupported-lowering | isinstance() needs a type name or a tuple of them |
| 2 (more-itertools, toolz) | 2 | unsupported-lowering | `X` gives a function typed only where it is called; annotate what holds it with `X` |
| 2 (more-itertools, toolz) | 2 | unsupported-lowering | empty set() requires a set type annotation |

