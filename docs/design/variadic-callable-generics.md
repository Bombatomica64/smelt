# Generics bounded by variadic function types

## Problem

Higher-order utilities are written over "any function": es-toolkit's
`once<F extends (...args: any[]) => any>(func: F): F`, `negate`, `after`,
`before`, `limitAsync`, `debounce`, `throttle`; remeda's `funnel<Args extends
readonly unknown[]>`; `flow<A extends any[], R1>(f1: (...args: A) => R1)`.
Every one of them erases today:

- a type parameter that types a rest parameter (`A extends unknown[]` in
  `(...args: A) => R`) is replaced by its bound, `unknown[]`, so the argument
  list and everything flowing through it is `SmeltList<SmeltUnknown>`
  (`source-unknown` / `unfilled-generic` records);
- a type parameter bounded by a function type (`F extends (...args: any[]) =>
  any`) keeps its name, but the backend has no trait to lift the bound to, so
  `F` demotes to `SmeltUnknown` (`erased-generic`: "bounded parameter without a
  liftable bound trait"), and `Parameters<F>` / `ReturnType<F>` are
  type-level operators over a free parameter (`type-level`).

A team porting `once` by hand writes

```rust
pub fn once<A: Clone + 'static, R: Clone + 'static>(func: Rc<dyn Fn(A) -> R>) -> Rc<dyn Fn(A) -> R>
```

with `A` the argument TUPLE: Rust has no variadic generics, and a tuple type
parameter is how stable Rust spells "some argument list" (`Fn<Args>` itself,
`bevy`'s systems, `tower` layers). Callers then instantiate `A = (f64,)` or
`A = (f64, JsString)`.

## Rule A: argument-list type parameters

A type parameter `A` of a function-like declaration is an **argument list**
when its constraint is an array of erased elements (`any[]`, `unknown[]`,
`readonly unknown[]`, `any`) and it types a rest parameter somewhere in the
signature: `(...args: A) => R` in a callback type, the return type, or the
declaration's own closures (`return (...args: A) => ..`).

- **HIR.** The rest parameter keeps the type `TypeParam A`
  (`FunctionType { params: [.., A], rest: Some(last) }`) instead of the
  bound's `List(Unknown)`. `Parameters<(...args: A) => R>` is `A` itself.
- **Rust.** `A` is an ordinary lifted type parameter. A function type whose
  rest slot is `A` renders `Fn(.., A) -> R` (the rest slot is ONE by-value
  parameter, as a list rest is today); a closure declaring `...args: A` takes
  `args: A`. A spread `f(...args)` of an `A` value into an `A` rest slot passes
  the value along (`f(args)`), which is a move for the lifting gate.
- **Instantiation.** A call site binds `A` from the argument's function type:
  declared `fn(...A) -> R` against an actual `fn(X, Y) -> Z` binds `A :=
  (X, Y)` (a `Type::Tuple`), `R := Z`. An actual with a rest list of its own,
  or a non-function, binds nothing (the existing unsupported-shape evidence).
- **Bridges.** Under that substitution the callee slot is `fn(...(X, Y)) ->
  Z`, a function whose rest slot is a TUPLE: the packed form `Fn((X, Y)) ->
  Z`. The caller's value is the positional `Fn(X, Y) -> Z`. The coercion
  between the two is a typed adapter, written once per seam:
  - into a packed slot: `move |(a0, a1): (X, Y)| f(a0, a1)`;
  - out of a packed result into a positional slot (a callee returning `fn(...A)
    -> R`, read by a caller whose checker type is `(x: X, y: Y) => Z`):
    `move |a0: X, a1: Y| g((a0, a1))`.

  Both are the function-adapter seam the emitter already owns for rest-vector
  and erased forms; the packed tuple is one more source/target shape there.

### Rule A when a list is not fixed or not lifted

- **Unlifted.** Whether `A` lifts is the crate's ordinary lifting decision
  (`generic_lifting.rs`), plus one gate: every call site binds `A` to a tuple
  (an erased binding would render the list as ONE `SmeltUnknown`, a single
  argument). A list its declaration does not keep is rewritten, in every type
  of the program, to the erased rest list `List<Unknown>` before any emitter
  reads the program (`argument_lists.rs`), which is what the source erased to
  before the rule existed. A caller that hands its own list to a demoted
  function is demoted with it by that same decision. The pass repeats until no
  list is newly erased, so it is a fixpoint should a rewrite ever change a
  decision; each round erases a parameter no earlier round did, so it ends
  (`argument_lists::tests`). No corpus program needs a second round.
- **Declared by a closure.** A generic arrow or `function` that lowers to a
  local closure value (`Rc<dyn Fn ..>`) cannot be generic, and a call through
  the closure value does not instantiate it, so its lists never read as
  argument lists: they keep the erased rest list
  (`push_closure_function_type_parameter_scope`).
- **Unbound at a call.** A list no argument fixes (an erased callback) is its
  bound at that call, the erased rest list, wherever the call's type is spelled
  with the callee's parameters (`bind_unbound_argument_lists`: overload
  instantiation, a return kept as declared). A leaked `A` in a rest slot takes
  no positional argument at all.
- **A callback with its own rest.** `(...xs: number[]) => R` against
  `(...args: A) => R` binds `A = number[]`, as TypeScript does: the list is
  that rest list and the call packs its arguments as for any rest.
- **An erased list spread into one.** `keyFunc(...args)` with `args: any`
  against `(...args: TArgs) => string` passes the whole spread list as the
  argument list, not its first element.
- **A fixed parameter on the list.** A callback parameter that lands on an
  unbound list slot (`key: arg => ..` against `(...args: TArgs) => string`)
  has no element type to read off the list; it takes the checker's type.
- **Seams the rule exercises.** A callee that renders the erased function
  (`SmeltErasedFunction`) while the caller holds the instantiated typed
  callable is adapted at the call, including a call inside `try`; the
  adapter declares its parameters in the caller's scope (`&T`, not
  `&SmeltUnknown`). An argument tuple of any arity converts to and from the
  erased value (`impl_SmeltUnknown_for_wide_tuples`).

## Rule B: callable-bounded type parameters

A type parameter `F` whose constraint lowers to one function type
(`F extends (...args: any[]) => C`, `(...args: any) => C`) is **decomposed**:

- the declaration gains a fresh argument-list parameter `F$args` (Rule A) and,
  when `C` is a hole (`any`, `unknown`, `void`), a fresh return parameter
  `F$ret`; a concrete `C` (`boolean`) stays concrete, and a hole nested in it
  (`Promise<any>`) becomes the fresh parameter at that position
  (`Promise<F$ret>`);
- inside the declaration the name `F` resolves to `(...args: F$args) =>
  F$ret`; `Parameters<F>` and `ReturnType<F>` then read straight off that
  function type (`F$args`, `F$ret`), with no type-level operator left.

This is what TypeScript's own `F` means at every use in these bodies: the only
operations the bound grants on an `F` value are calling it and reading its
callable shape. `func(...args)`, `func.apply(this, args)` and `func.call(this,
x)` are calls; `as F` on a function expression is a cast between function
types. A body that reads `F` some other way (`func.length`, a property) asks a
question the decomposed form answers from its own value (the lifting gate
judges it as for any value of a type mentioning `F$args`: an inspection keeps
the parameter erased, exactly as today).

Call sites need nothing new: the checker's instantiation `F := typeof f` is a
function type, and Rule A's binding reads `F$args`/`F$ret` off it.

A void-returning bound accepts a callback returning anything
(`(x: number) => number` is assignable to `(...args: any[]) => void`), which is
why `void` is a hole and not the concrete unit type: the instantiated `F$ret`
is the callback's own return, so a body that hands `F` back (`as F`, `F`
in the return type) returns the caller's function unchanged in type.

## Requirements

- **Behaviour.** No runtime operation changes meaning. A call through an
  `Fn(A)` value runs the same callee on the same arguments; the adapters only
  move arguments between a tuple and positional parameters. A void-bounded
  callback's result is still produced and discarded where the body discards it.
- **Type preservation.** The argument list keeps each position's own type
  (`(f64, JsString)` for `once(add)`), the return keeps the callback's return,
  and a decomposed parameter that does not lift emits exactly what it emits
  today (the rest slot erases to `SmeltList<SmeltUnknown>` with its parameter).
- **No new `Rc` cycles.** The adapters capture the adapted callable by move
  (an `Rc` clone of a value the caller already holds); nothing captures the
  adapter itself.

## What stays a boundary

- A parameter that is also the declaration's OWN rest parameter
  (`apply<A extends unknown[]>(f: (...a: A) => R, ...args: A)`): its call sites
  pack trailing arguments into a list today; packing them into a tuple is a
  call-lowering change of its own (follow-up).
- Indexed reads of an argument list (`Parameters<F>[0]`, `args[0]`,
  `args.length`): an opaque tuple has no positions. es-toolkit's `memoize`
  reads `Parameters<F>[0]`; it stays erased.
- Callback values whose own signature has a rest list (`(...xs: number[]) =>
  number` passed as `F`): there is no fixed tuple to bind; the call site keeps
  the erased instantiation it has today.
- Intersections with `F` (`F & { cache: .. }`) and callable interfaces carrying
  `F` (`DebouncedFunction<F>` with `cancel`/`flush` members) need a callable
  record representation; they keep today's shape.

## remeda's overload-plus-`purry` implementations

`function filter(...args: readonly unknown[]): unknown { return purry(filterImplementation, args, lazyImplementation) }`
behind four typed overloads is the same "argument list" problem one level up:
the implementation's own rest parameter is an untyped list, and `purry`
dispatches on its length at run time. Specializing it per overload means
giving each overload signature a body whose `args` is that overload's tuple,
and partially evaluating `purry` (whose branch is decided by `fn.length -
args.length`, both static once the overload is known). That is a separate
rule (overload bodies, constant folding across a call) and is recorded as
follow-up work in this document rather than folded into Rules A and B.

## Status

### Rule A (shipped)

Rule A ships alone, with the call-site gate and the fallbacks above. Against
main's binary (same commit, transpile only): es-toolkit erased values -7 and
erased calls -6 in the typedness report, avoidable `SmeltUnknown` unchanged
(12314), no program less typed; remeda and hono unchanged on every metric
(remeda's generated crate differs only in union/record names);
date-fns and ts-pattern byte-identical. Generated suites: es-toolkit 1053
passed / 6 pinned failures, remeda 1789/1789, radash 381 / 6 pinned failures.
Node-parity fixtures `argument_list_generics`, `argument_list_seams` and
`argument_list_unlifted` (the radash shapes: an options-record key callback
called from another module, `...args: any` spread back into the list, a generic
caller's `T` callback, a generic arrow that stays a local closure).

### Rule B (2026-12-03): needs a representation change before it ships

A first implementation of Rules A and B lives on branch
`t3/variadic-generic-typedness` (WIP commit, not merged). Rule A alone and the
probes (`negate`, `once`, `after`) produce the idiomatic output this document
describes and match Node. Against es-toolkit it does not hold together yet, and
the reason is structural.

### What the implementation does

- The frontend decomposes `F` into `FArgs`/`FRet` while lowering, so every type
  that mentioned `F` mentions `fn(...FArgs) -> FRet` instead.
- Codegen decides per function whether `FArgs` lifts; a pass
  (`settle_argument_lists`) rewrites an unlifted `FArgs` to the erased rest list
  `List<Unknown>` everywhere.

### Why that is not enough

An unlifted `F` then reaches Rust as `Fn(SmeltList<SmeltUnknown>) -> FRet`, an
erased-REST function. Before the rule it was the scalar `SmeltUnknown`, which
every seam can convert to any function shape. The erased-rest form is a
different erased shape, and the seams lack conversions between it and the
positional or tuple shapes callers already hold. The frontend instantiates call
results with `FArgs := (X, Y)` before codegen decides anything:

- async callbacks (`limitAsync` used by `mapAsync`/`filterAsync`/...): the
  function-shape adapter declines `Future` returns;
- callers typed with the tuple (`Fn((f64, f64)) -> f64`) against a callee that
  settled to the erased list;
- optional callback arguments (`after(2, customizer?)`), where the binding is
  not a tuple and the list has no sound erased reading as ONE `SmeltUnknown`.

Each soundness fix (an argument list lifts only when every call site binds a
tuple; inspected lists and `Parameters<F>` outside a rest stay erased; `void`
bounds stay `()` unless the return is exposed) narrowed the measured gain
(es-toolkit erased values: -104, then -84, then -41 against main) while the
generated es-toolkit test crate still failed to compile (40, then 10, then 7
rustc errors, all at those seams), with six programs less typed than main.

### Proposed representation

Keep `F` a type parameter through HIR and MIR, and record its decomposition:

- the frontend records, per declaration, `F ≅ fn(...FArgs) -> FRet` (a
  `callable_decompositions` table next to the type parameters), and reads a
  value of type `F` through it (calls, `Parameters<F>`, `ReturnType<F>`);
- codegen lifts `F` as the pair: a lifted `F` renders `Rc<dyn Fn(FArgs) -> FRet>`
  with `FArgs` a tuple type parameter, bound per call site as Rule A says;
- an unlifted `F` renders exactly as on main (`SmeltUnknown`), so every existing
  seam keeps working and the fallback is byte-identical to today.

The decision is all-or-nothing per declaration, so no type in the program
ever holds a half-erased `fn(...List<Unknown>) -> FRet`. This touches every
frontend site that reads the type of an `F` value; it is a frontend redesign,
not a patch on the current one.

