# Bug-library transpile probes (TypeScript + Python)

_Generated 2026-12-17 by the `library-probes` workflow (`scripts/probe_libraries.py`)._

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
| [valibot](https://github.com/fabian-hiller/valibot) | TS | **no** | n/a | `library/src/storages/globalConfig/globalConfig.ts` | 11 | unsupported-lowering 28, missing-stdlib 4 |
| [neverthrow](https://github.com/supermacro/neverthrow) | TS | **no** | n/a | `src/result.ts` | 5 | unsupported-lowering 4, unresolved-reference 1 |
| [immer](https://github.com/immerjs/immer) | TS | **no** | n/a | `__tests__/spec_ts.ts` | 7 | unresolved-reference 63, unsupported-lowering 8 |
| [rxjs](https://github.com/ReactiveX/rxjs) | TS | **no** | n/a | `packages/observable/src/observable.ts` | 15 | unresolved-reference 172, missing-stdlib 90, unsupported-lowering 25 |
| [date-fns](https://github.com/date-fns/date-fns) | TS | **yes** | 330 / 0 | — | — | — |
| [returns](https://github.com/dry-python/returns) | PY | **no** | n/a | `(specialization: ModuleNotFoundError: No module named 'pytest')` | 18 | unsupported-lowering 204, type-constraint 6 |
| [result](https://github.com/rustedpy/result) | PY | **no** | n/a | `(specialization: ModuleNotFoundError: No module named 'typing_extensions')` | 10 | unsupported-lowering 16, type-constraint 4 |
| [more-itertools](https://github.com/more-itertools/more-itertools) | PY | **no** | n/a | `(specialization: SpecializationRejected: native specialization adapter required: forbidden definitio` | 37 | unsupported-lowering 697, type-constraint 95 |
| [funcy](https://github.com/Suor/funcy) | PY | **no** | n/a | `(specialization: ModuleNotFoundError: No module named 'pytest')` | 21 | type-constraint 202, unsupported-lowering 186 |
| [toolz](https://github.com/pytoolz/toolz) | PY | **no** | n/a | `toolz/itertoolz.py` | 15 | unsupported-lowering 128, type-constraint 120 |
| [cachetools](https://github.com/tkem/cachetools) | PY | **no** | n/a | `src/cachetools/_cached.py` | 6 | type-constraint 31, unsupported-lowering 3 |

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
- Transpile: **no** — `smelt build` aborts at `library/src/storages/globalConfig/globalConfig.ts`
- Tests passing: **n/a** (no Rust crate emitted)
- Source files: 1083 · with blockers: 31

| Occurrences | Files | Category | Blocker class |
| ---: | ---: | --- | --- |
| 8 | 8 | unsupported-lowering | computed member callee is not callable (…) |
| 7 | 7 | unsupported-lowering | module-level mutable binding initializer must be a literal for now |
| 6 | 6 | unsupported-lowering | index access is only lowered for arrays, strings, and records for now (…) |
| 4 | 4 | missing-stdlib | TypeScript instanceof target `X` is not a lowered class |
| 1 | 1 | unsupported-lowering | JSON.parse<T>() currently supports exactly one text argument |
| 1 | 1 | unsupported-lowering | `X` is not modelled |
| 1 | 1 | unsupported-lowering | describe blocks only support direct it/test/describe calls for now |
| 1 | 1 | unsupported-lowering | empty nested arrays require an explicit type annotation |
| 1 | 1 | unsupported-lowering | expect(…).resolves/rejects actual value must be a Promise<T> |
| 1 | 1 | unsupported-lowering | module-level binding `X` holds a `X` instance that cannot be read from here; a class-typed module bi |
| 1 | 1 | unsupported-lowering | string normalize requires a literal normalization form |

## neverthrow

- Source: `supermacro/neverthrow` @ `5ef3a018bda7`
- Transpile: **no** — `smelt build` aborts at `src/result.ts`
- Tests passing: **n/a** (no Rust crate emitted)
- Source files: 8 · with blockers: 3

| Occurrences | Files | Category | Blocker class |
| ---: | ---: | --- | --- |
| 1 | 1 | unsupported-lowering | TypeScript instanceof requires a concrete class-typed left operand |
| 1 | 1 | unsupported-lowering | implemented interface method `X` has a mismatched signature |
| 1 | 1 | unsupported-lowering | only expect(…).not matcher modifiers are supported |
| 1 | 1 | unresolved-reference | unresolved identifier `X` |
| 1 | 1 | unsupported-lowering | yield* union member is not a typed iterable carrier |

## immer

- Source: `immerjs/immer` @ `a3be9df762c1`
- Transpile: **no** — `smelt build` aborts at `__tests__/spec_ts.ts`
- Tests passing: **n/a** (no Rust crate emitted)
- Source files: 24 · with blockers: 15

| Occurrences | Files | Category | Blocker class |
| ---: | ---: | --- | --- |
| 63 | 11 | unresolved-reference | unresolved identifier `X` |
| 3 | 1 | unsupported-lowering | rest parameter type must resolve to an array type |
| 1 | 1 | unsupported-lowering | an iterator object literal with a spread member is not lowered yet |
| 1 | 1 | unsupported-lowering | module-level mutable binding initializer must be a literal for now |
| 1 | 1 | unsupported-lowering | new Map(…) needs an iterable of […] tuples |
| 1 | 1 | unsupported-lowering | slice indexes must be numbers |
| 1 | 1 | unsupported-lowering | statement kind is not lowered yet: TSGlobalDeclaration(…) |

## rxjs

- Source: `ReactiveX/rxjs` @ `c15b37f81ba5`
- Transpile: **no** — `smelt build` aborts at `packages/observable/src/observable.ts`
- Tests passing: **n/a** (no Rust crate emitted)
- Source files: 376 · with blockers: 272

| Occurrences | Files | Category | Blocker class |
| ---: | ---: | --- | --- |
| 172 | 166 | unresolved-reference | unresolved identifier `X` |
| 90 | 90 | missing-stdlib | unresolved package `X`: not a source file and not a modeled host module |
| 6 | 6 | unsupported-lowering | call expression callee must return a function |
| 3 | 3 | unsupported-lowering | assignment target must be a local, field, or index expression |
| 3 | 3 | unsupported-lowering | statement kind is not lowered yet: TSGlobalDeclaration(…) |
| 2 | 2 | unsupported-lowering | a value of this type where an `X` is expected is not lowered yet (…) |
| 2 | 2 | unsupported-lowering | this-parameter abstract methods are not lowered yet |
| 2 | 1 | unsupported-lowering | local `X` is not callable (…) |
| 1 | 1 | unsupported-lowering | `X` is not a modeled property of a function value; only a declared callable-interface member or a st |
| 1 | 1 | unsupported-lowering | a spread argument to a computed callee is not lowered yet |
| 1 | 1 | unsupported-lowering | condition expression must be boolean or optional (…) |
| 1 | 1 | unsupported-lowering | dynamic computed and this-parameter interface methods are not lowered yet |
| 1 | 1 | unsupported-lowering | module-level variable type is not lowered for function reads yet |
| 1 | 1 | unsupported-lowering | property names must be static identifiers or string literals |

1 less frequent classes are not listed.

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
| 128 | 45 | unsupported-lowering | `X` is not supported: Smelt has no mapping for this imported API |
| 29 | 29 | unsupported-lowering | definition-time metaprogramming for 'X' requires host-runtime specialization |
| 10 | 5 | unsupported-lowering | nested closure bodies need a single return expression |
| 6 | 4 | type-constraint | nested closure parameters must have explicit type annotations |
| 6 | 4 | unsupported-lowering | pytest.mark.parametrize supports only bool, number, string, None, tuple, and list literals |
| 4 | 4 | unsupported-lowering | class 'X': multiple inheritance needs every base to be a plain class name |
| 4 | 4 | unsupported-lowering | only calls to top-level functions, class constructors, and print() are supported |
| 4 | 4 | unsupported-lowering | pytest.mark.parametrize names must be a string literal |
| 4 | 3 | unsupported-lowering | unresolved name 'X' |
| 4 | 1 | unsupported-lowering | pytest.mark.parametrize rows must be a list or tuple literal |
| 3 | 1 | unsupported-lowering | closure keyword arguments require a **kwargs parameter |
| 2 | 1 | unsupported-lowering | closure call argument count does not match parameters |
| 1 | 1 | unsupported-lowering | attribute access is only supported on class instances |
| 1 | 1 | unsupported-lowering | lambda expressions need an expected `X` type from their context (…) |

4 less frequent classes are not listed.

## result

- Source: `rustedpy/result` @ `0b855e1e38a0`
- Transpile: **no** — `smelt build` aborts at `(specialization: ModuleNotFoundError: No module named 'typing_extensions')`
- Tests passing: **n/a** (no Rust crate emitted)
- Source files: 5 · with blockers: 4

| Occurrences | Files | Category | Blocker class |
| ---: | ---: | --- | --- |
| 6 | 1 | unsupported-lowering | unknown class field `X` |
| 2 | 2 | unsupported-lowering | definition-time metaprogramming for 'X' requires host-runtime specialization |
| 2 | 1 | unsupported-lowering | `X` accepts 0 positional sub-patterns (…) |
| 2 | 1 | type-constraint | function 'X' must have an explicit return type annotation |
| 2 | 1 | type-constraint | method 'X' must have an explicit return type annotation |
| 2 | 1 | unsupported-lowering | only calls to top-level functions, class constructors, and print() are supported |
| 1 | 1 | unsupported-lowering | `X` is not supported: Smelt has no mapping for this imported API |
| 1 | 1 | unsupported-lowering | `X` outside a generator function is not supported |
| 1 | 1 | unsupported-lowering | isinstance() of `X` is not supported |
| 1 | 1 | unsupported-lowering | nested closure bodies need a single return expression |

## more-itertools

- Source: `more-itertools/more-itertools` @ `5d946b3590bf`
- Transpile: **no** — `smelt build` aborts at `(specialization: SpecializationRejected: native specialization adapter required: forbidden definition-time operation 'native-extension:_queue.cpython-314-x86_64-linux-gnu.so')`
- Tests passing: **n/a** (no Rust crate emitted)
- Source files: 7 · with blockers: 4

| Occurrences | Files | Category | Blocker class |
| ---: | ---: | --- | --- |
| 273 | 2 | unsupported-lowering | `X` is not supported: Smelt has no mapping for this imported API |
| 257 | 2 | unsupported-lowering | unknown class field `X` |
| 55 | 3 | type-constraint | function 'X' must have an explicit return type annotation |
| 49 | 3 | unsupported-lowering | generator function 'X' needs an `X` or `X` return annotation |
| 35 | 3 | unsupported-lowering | only calls to top-level functions, class constructors, and print() are supported |
| 19 | 3 | type-constraint | parameter 'X' in 'X' must have a type annotation |
| 14 | 1 | type-constraint | parameter 'X' must have an explicit type annotation |
| 12 | 2 | unsupported-lowering | unresolved name 'X' |
| 11 | 1 | unsupported-lowering | lambda expressions need an expected `X` type from their context (…) |
| 8 | 2 | unsupported-lowering | nested closure bodies need a single return expression |
| 6 | 2 | unsupported-lowering | nested class definitions are not yet supported |
| 4 | 2 | unsupported-lowering | combinations() r must be a non-negative int literal: it fixes the arity of the yielded tuples |
| 4 | 2 | unsupported-lowering | empty set() requires a set type annotation |
| 4 | 1 | unsupported-lowering | combinations_with_replacement() r must be a non-negative int literal: it fixes the arity of the yiel |

23 less frequent classes are not listed.

## funcy

- Source: `Suor/funcy` @ `9eb04473e31b`
- Transpile: **no** — `smelt build` aborts at `(specialization: ModuleNotFoundError: No module named 'pytest')`
- Tests passing: **n/a** (no Rust crate emitted)
- Source files: 35 · with blockers: 31

| Occurrences | Files | Category | Blocker class |
| ---: | ---: | --- | --- |
| 147 | 17 | type-constraint | function 'X' must have an explicit return type annotation |
| 121 | 12 | unsupported-lowering | only calls to top-level functions, class constructors, and print() are supported |
| 35 | 6 | type-constraint | nested closure parameters must have explicit type annotations |
| 16 | 8 | type-constraint | parameter 'X' must have an explicit type annotation |
| 13 | 8 | unsupported-lowering | `X` is not supported: Smelt has no mapping for this imported API |
| 13 | 4 | unsupported-lowering | nested class definitions are not yet supported |
| 12 | 3 | unsupported-lowering | generator function 'X' needs an `X` or `X` return annotation |
| 4 | 3 | type-constraint | parameter 'X' in 'X' must have a type annotation |
| 4 | 3 | unsupported-lowering | pytest.mark.parametrize supports only bool, number, string, None, tuple, and list literals |
| 4 | 1 | unsupported-lowering | attribute access is only supported on class instances |
| 3 | 2 | unsupported-lowering | unresolved name 'X' |
| 3 | 1 | unsupported-lowering | nested closure bodies need a single return expression |
| 2 | 2 | unsupported-lowering | `X` declares fields without types; declare a `X` class with annotated fields instead |
| 2 | 2 | unsupported-lowering | definition-time metaprogramming for 'X' requires host-runtime specialization |

7 less frequent classes are not listed.

## toolz

- Source: `pytoolz/toolz` @ `568c2b839397`
- Transpile: **no** — `smelt build` aborts at `toolz/itertoolz.py`
- Tests passing: **n/a** (no Rust crate emitted)
- Source files: 51 · with blockers: 19

| Occurrences | Files | Category | Blocker class |
| ---: | ---: | --- | --- |
| 85 | 13 | unsupported-lowering | `X` is not supported: Smelt has no mapping for this imported API |
| 79 | 11 | type-constraint | function 'X' must have an explicit return type annotation |
| 25 | 4 | type-constraint | nested closure parameters must have explicit type annotations |
| 11 | 6 | unsupported-lowering | unresolved name 'X' |
| 10 | 6 | type-constraint | parameter 'X' must have an explicit type annotation |
| 9 | 1 | unsupported-lowering | generator function 'X' needs an `X` or `X` return annotation |
| 8 | 5 | unsupported-lowering | nested class definitions are not yet supported |
| 4 | 3 | unsupported-lowering | only calls to top-level functions, class constructors, and print() are supported |
| 4 | 3 | type-constraint | parameter 'X' in 'X' must have a type annotation |
| 4 | 2 | unsupported-lowering | class 'X': decorator 'X' is not supported |
| 3 | 1 | unsupported-lowering | class 'X': class-level assignment must be a single name bound to a literal |
| 2 | 2 | type-constraint | method 'X' must have an explicit return type annotation |
| 2 | 1 | unsupported-lowering | native specialization adapter 'X' is required: value of type 'X' has no serializable concrete state |
| 1 | 1 | unsupported-lowering | nested closure bodies need a single return expression |

1 less frequent classes are not listed.

## cachetools

- Source: `tkem/cachetools` @ `340c474a11bd`
- Transpile: **no** — `smelt build` aborts at `src/cachetools/_cached.py`
- Tests passing: **n/a** (no Rust crate emitted)
- Source files: 20 · with blockers: 4

| Occurrences | Files | Category | Blocker class |
| ---: | ---: | --- | --- |
| 12 | 3 | type-constraint | function 'X' must have an explicit return type annotation |
| 10 | 3 | type-constraint | parameter 'X' in 'X' must have a type annotation |
| 9 | 2 | type-constraint | parameter 'X' must have an explicit type annotation |
| 1 | 1 | unsupported-lowering | `X` declares fields without types; declare a `X` class with annotated fields instead |
| 1 | 1 | unsupported-lowering | class 'X': class-level assignment must be a single name bound to a literal |
| 1 | 1 | unsupported-lowering | class 'X': decorator 'X' is not supported |

## Highest-leverage gaps

Blocker classes hit by more than one probed library; fixing these unlocks the most surface.

| Libraries hit | Total occ. | Category | Blocker class |
| ---: | ---: | --- | --- |
| 5 (funcy, more-itertools, result, returns, toolz) | 500 | unsupported-lowering | `X` is not supported: Smelt has no mapping for this imported API |
| 5 (cachetools, funcy, more-itertools, result, toolz) | 295 | type-constraint | function 'X' must have an explicit return type annotation |
| 5 (funcy, more-itertools, result, returns, toolz) | 166 | unsupported-lowering | only calls to top-level functions, class constructors, and print() are supported |
| 5 (funcy, more-itertools, result, returns, toolz) | 23 | unsupported-lowering | nested closure bodies need a single return expression |
| 4 (funcy, more-itertools, returns, toolz) | 70 | type-constraint | nested closure parameters must have explicit type annotations |
| 4 (cachetools, funcy, more-itertools, toolz) | 49 | type-constraint | parameter 'X' must have an explicit type annotation |
| 4 (cachetools, funcy, more-itertools, toolz) | 37 | type-constraint | parameter 'X' in 'X' must have a type annotation |
| 4 (funcy, more-itertools, returns, toolz) | 30 | unsupported-lowering | unresolved name 'X' |
| 4 (cachetools, funcy, more-itertools, toolz) | 7 | unsupported-lowering | class 'X': class-level assignment must be a single name bound to a literal |
| 3 (more-itertools, result, toolz) | 264 | unsupported-lowering | unknown class field `X` |
| 3 (immer, neverthrow, rxjs) | 236 | unresolved-reference | unresolved identifier `X` |
| 3 (funcy, more-itertools, toolz) | 70 | unsupported-lowering | generator function 'X' needs an `X` or `X` return annotation |
| 3 (funcy, result, returns) | 33 | unsupported-lowering | definition-time metaprogramming for 'X' requires host-runtime specialization |
| 3 (funcy, more-itertools, toolz) | 27 | unsupported-lowering | nested class definitions are not yet supported |
| 3 (cachetools, more-itertools, toolz) | 7 | unsupported-lowering | class 'X': decorator 'X' is not supported |
| 3 (funcy, more-itertools, returns) | 6 | unsupported-lowering | attribute access is only supported on class instances |
| 3 (more-itertools, result, toolz) | 6 | type-constraint | method 'X' must have an explicit return type annotation |
| 2 (more-itertools, returns) | 12 | unsupported-lowering | lambda expressions need an expected `X` type from their context (…) |
| 2 (funcy, returns) | 10 | unsupported-lowering | pytest.mark.parametrize supports only bool, number, string, None, tuple, and list literals |
| 2 (immer, valibot) | 8 | unsupported-lowering | module-level mutable binding initializer must be a literal for now |
| 2 (funcy, returns) | 4 | unsupported-lowering | closure call argument count does not match parameters |
| 2 (immer, rxjs) | 4 | unsupported-lowering | statement kind is not lowered yet: TSGlobalDeclaration(…) |
| 2 (cachetools, funcy) | 3 | unsupported-lowering | `X` declares fields without types; declare a `X` class with annotated fields instead |
| 2 (more-itertools, returns) | 3 | unsupported-lowering | unsupported expression: bytes |
| 2 (more-itertools, returns) | 3 | unsupported-lowering | unsupported expression: starred |
| 2 (funcy, result) | 2 | unsupported-lowering | isinstance() of `X` is not supported |

