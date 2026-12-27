# The arguments a call supplies

A call supplies some number of arguments; a function declares some number of
parameters. The two languages answer a difference between them in their own way,
and a typed Rust signature has room for neither answer. This is what Smelt keeps.

## TypeScript

A parameter that is omitted and one that is given `undefined` are the same
value, and most functions cannot tell them apart. An optional parameter is an
`Option<T>`, and `f()` and `f(undefined)` both pass `None`.

Three things can tell them apart: `arguments`, the length of a rest list, and a
tuple type with optional members (`...args: [a: number, b?: number]`). A
function that asks one of them **counts its arguments**, and takes a list:

- `arguments` is a rest list of the whole call. Its named parameters are read
  from it at the start of the body, defaults included, in source order.
- A tuple with optional members in a rest slot is a list of the union of its
  members, since a Rust tuple has one length.
- A type parameter in a rest slot (`...args: A`) has a body for each list the
  calls take it at.

A counting function given to a typed slot (`f: (a?: number) => number`) gets an
adapter that knows the whole function. A call through that slot that passes
every argument calls the adapter. One that omits an argument, in a program where
a counting function can be what it calls, calls the whole function with the
arguments it has (`emitter/counted_calls.rs`). A slot known to hold only
functions that do not count is called as it is.

`length` is the number of parameters before the first default or rest parameter,
and belongs to the function, not to the type it is seen at: every adapter keeps
it.

A default is evaluated at the call, also for a generator, whose body waits for
the first `next()`. A default whose own type includes `undefined` leaves its
parameter an `Option`.

## Python

Binding is a rule of the callee: positional-only, keyword-only, `*args`,
`**kwargs`, and a default evaluated once, when `def` runs.

- **Known at the call.** Where the call says how many arguments there are, the
  frontend places them, and reports what CPython would raise as a diagnostic.
- **Bound at run time.** `f(*xs)` and `f(**extra)` are bound by the runtime
  (`PyCallBinding`), which raises CPython's `TypeError` with its text, before a
  default is read and after every argument is evaluated. The result is one typed
  slot for each parameter, so the call itself is direct.

`*args: T` is a tuple of any length, `SmeltPyTuple<T>`: it prints, compares,
orders and hashes as a tuple, and its items keep the type `T`. `tuple[T, ...]` is
the same type wherever it is written. A tuple of a known length stays a Rust
tuple, and becomes a `SmeltPyTuple` where one is expected.

## Requirements

- **Behaviour.** A function that counts receives as many arguments as the call
  writes, through every slot, adapter and spread. Arguments are evaluated once
  and in source order; a default is evaluated only when its parameter has no
  argument, or `undefined` in TypeScript.
- **Type preservation.** Only a function that counts takes a list. Any other
  keeps one typed parameter for each declared one, and `undefined` stays the
  outer `None`.
