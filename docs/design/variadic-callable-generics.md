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

### Rule A in a record

A type parameter of an interface or type alias is an argument list under the
same condition, asked of its members: `type Handle<A extends any[]> = { call:
(...args: A) => void }`, or one that hands its own to another record's list
(`type Pair<A extends any[]> = { first: Handle<A> }`).

- **Kept.** `struct Handle<A> { call: Rc<dyn Fn(A)> }`. A read of the slot has
  the member's type with `A` replaced, so `h.call(1, "x")` on a
  `Handle<[number, string]>` packs its arguments: `(h.call)((1.0, "x".into()))`.
- **When.** Every use of the record in the program gives the list a tuple, a
  list of items of a known type, or an argument list that is kept itself. The
  values that meet in the slot have one form, so one use at anything else
  erases the record's list and every list the program gives it
  (`refused_record_lists`), in the same fixpoint as the lists of functions.
- **Erased.** The slot takes the erased rest list and the record loses the type
  parameter. The checker still types a call through it by its positions, so the
  call packs them in the list (`packed_calls.rs`).
- **From one generic function to another.** `pair` handing its `f: (...args: A)
  => R` to `relay` binds `relay`'s list to `A`, a list of the caller's own: it
  is kept when the caller's is.

## Rule B: callable-bounded type parameters

A type parameter `F` whose constraint lowers to one function type taking any
argument list (`F extends (...args: any[]) => C`, `(...args: any) => C`) is
read as a function type, its **callable view**:

- the declaration gains a fresh argument-list parameter `FArgs` (Rule A) and,
  when `C` is a hole (`any`, `unknown`, `void`), a fresh return parameter
  `FRet`; a concrete `C` (`boolean`) stays concrete, and a promise of a hole
  (`Promise<any>`) becomes a promise of the fresh parameter (`Promise<FRet>`);
- `F` itself stays a type parameter: every annotation spelling `F` lowers to
  `F`, and its declaration keeps the bound as written. The view
  `(...args: FArgs) => FRet` is recorded on the declaration
  (`TypeParamDef::callable_view`) and is what the scope reports as `F`'s
  constraint, the one accessor every site reading the callable shape of an
  `F` value goes through (a call through it, a spread into it, a function
  expression cast `as F`); `Parameters<F>` and `ReturnType<F>` read straight
  off the view (`FArgs`, `FRet`), with no type-level operator left.

This is what TypeScript's own `F` means at every use in these bodies: the only
operations the bound grants on an `F` value are calling it and reading its
callable shape. `func(...args)`, `func.apply(this, args)` and `func.call(this,
x)` are calls; `as F` on a function expression is a cast between function
types. A body that reads `F` some other way (`func.length`, a property) asks a
question the view answers from its own value (the lifting gate judges it as
for any value of a type mentioning `FArgs`: an inspection keeps the parameter
erased).

Codegen settles each view with its declaration (`argument_lists.rs`):

- **lifted**: every `F` in the program becomes the view and the parts are Rust
  type parameters, bound per call site from the arguments (Rule A): `negate`
  is `fn negate<FArgs>(func: Rc<dyn Fn(FArgs) -> bool>) -> Rc<dyn Fn(FArgs) -> bool>`;
- **dropped** (a part does not lift): the parts become what the bound says
  (`FArgs` the erased rest list, `FRet` the bound's return), `F` stays the
  parameter it was, and the declaration emits exactly what main emits. A drop
  can demote a caller that hands its own list to the dropped view, so the
  pass restarts the list settling from the unsettled program after each round
  of drops; with `v` views and `l` lists it stops within `(v + 1) * (l + 1)`
  rounds, since each round drops a view or erases a list and neither is ever
  undone.

The frontend never binds a part at a call: the checker's instantiation
`F := typeof f` binds `F`, and a part left unbound reads as its bound (the
erased value), as an unbound Rule A list does. Codegen binds a lifted
declaration's parts per call from its argument evidence.

A void-returning bound accepts a callback returning anything
(`(x: number) => number` is assignable to `(...args: any[]) => void`), which is
why `void` is a hole and not the concrete unit type: the instantiated `FRet`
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

## Overload bodies

`function add(...args: readonly unknown[]): unknown { return purry(addImplementation, args) }`
behind typed overloads (`add(value: number, addend: number): number`,
`add(addend: number): (value: number) => number`) is the same "argument list"
problem one level up: the implementation's own rest parameter is an untyped
list, and `purry` dispatches on its length at run time. A hand port writes one
function per overload. The rules below produce that; none of them names a
library or a dispatcher.

Which overload a call reaches, and at which types, is never worked out by
Smelt: the TypeScript checker has resolved every call already
(`TsTypeFacts::overload_calls`: the overload's declaration and its instantiated
signature). That is why the checker is not optional.

1. **One body per signature** (`smelt-frontend-ts`, `decls/overload_bodies.rs`),
   as C++ instantiates a template. An implementation that is wider than its
   overloads (an erased parameter or return) and has plain identifier
   parameters, no type parameters of its own and no `arguments` read is lowered
   again
   - at each overload that fixes its argument count, with the overload's own
     type parameters (`add_overload_0`); this is also what a caller outside the
     program reaches;
   - for an overload that has no such body, at each distinct signature the
     checker instantiated it to at the program's calls (`sort_at_3`). The calls
     of other modules count: the declaring module is lowered with the facts of
     the whole program.

   A parameter the checker resolved to an open bound (`unknown`, `{}`, an object
   of methods only such as `{ toString(): string }`) takes the call's argument
   type instead, as a template parameter does: the body uses only what the bound
   promises, and each argument type is a body of its own (`shout_at_0(value:
   f64, ..)`, `shout_at_1(value: JsString, ..)`). A `null` or `undefined`
   argument keeps the bound, since Rust's one absence cannot answer `typeof`
   for both.

   Each fixed parameter takes the signature's type, the rest parameter the TUPLE
   of the remaining ones (Rule A's tuple binding). The call calls its body like
   any function (`stdlib/item_call.rs`), unless TypeScript rejected it (a
   `@ts-expect-error` on it or on an argument): the implementation still takes
   those, and is what the function read as a value is. A body that calls its own
   function is lowered a second time, once every signature has an item, so the
   recursion stays typed.
2. **Static calls** (`smelt-hir`, `static_calls.rs`). A partial evaluator over
   HIR, run on each overload body before it is kept (and over every TypeScript
   module body after lowering): a call whose arguments are constants, immutable
   locals, function items or list literals evaluates a small helper's body
   (at most 16 statements, synchronous, module level) symbolically, folding
   `.length` of a function item (its declared arity), of a list literal and of a
   fixed-arity tuple, `+ - === !==` over constants, and `if`/`?:` on a constant.
   The result is written back when it is a direct call (`fn(...args)` spread
   from the tuple: `addImplementation(value, addend)`), a closure literal of the
   helper (re-lowered with its captures substituted), or a constant, and when at
   least one length or branch was decided. A direct call binds the callee's
   type parameters from the argument types; it is refused where the emitter
   could not pin them (a union or erased value at a bare `T` position, or the
   caller's own type parameter at a bounded one), since that would erase the
   callee's generics. The caller's own type parameter pins an unbounded `T`: it
   renders as the Rust type `U` where the caller lifts and as the carrier where
   it does not.
   A branch or a `?:` on a condition that folds is pruned with it, so an
   implementation testing its own `args.length` keeps one arm.
3. **What is kept.** An overload is a claim its implementation is not checked
   against. A body is kept only when
   - nothing in it is erased, its signature included (a type-level name with no
     declaration, `Merge<T, Source>`, renders erased, and so does the parameter
     of a returned generic closure);
   - every value it can return is one of the claimed return
     (`type_accepts_all_of`): `sum` of an empty `bigint[]` returns the number
     `0`, so no body says `bigint`;
   - Rust can infer its type parameters from its arguments: as a value of a
     parameter (`data: T[]`), or through a callback parameter's own parameters
     or return (`predicate: Rc<dyn Fn(&T) -> bool>`), not through a callback
     nested in a container nor as an arm of a union (`flatMap`'s `U | U[]`).

   Otherwise it is dropped and its calls call the implementation: a genuinely
   dynamic implementation (`(data: Record<string, unknown>, key) => data[key]`)
   keeps its one body.
4. **The type of a call.** A call of a body has the body's return. A call of the
   implementation has the checker's instantiated return, then what its arguments
   bind; where the implementation is known to return something else (it can be
   absent and the claim cannot) its own return stands
   (`claim_the_body_keeps`). A returned callable is declared over `T`
   (`Rc<dyn Fn(&T) -> bool>`) and held instantiated (`Rc<dyn Fn(f64) -> bool>`),
   so the call site adapts it (`call::returned_callable_bridge`).

A caller forwarding its own `T` keeps its callee generic (rule 2), so generic
bodies the old gate always erased now lift. Two rules keep that sound
(`generic_record_recovery` parity fixture):

- A body that operates ON a bare `T` value (calls it, binds it, reads its
  `length` or `name`, iterates it), or builds a list straight into a `T` slot,
  does not lift (`item_use::ItemUse::on`), and neither does a
  function called with a function value: an `Rc<dyn Fn>` has none of the traits
  a lifted parameter is bounded by.
- A record recovered as `T` from erased code keeps every field: host values
  (`Date`, `RegExp`, ..), `Error`, nested instances, and callbacks by identity
  (`record_coercion::field_recovers_from_unknown`). Before, the generated
  `SmeltFromUnknown` left those at their `Default`, silently.

Requirements: the body is the implementation's own source run on the same
arguments in the same positions (the signature fixes the count, so
`args.length` is its arity); folding reads only what is constant
for that signature; each kept function's parameters and return are the
signature's. `"length" in xs` on an array is folded to `true` in the frontend
(every array owns `length`), so a generic list stays generic.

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

### Rule B (shipped)

Rule B ships with the representation above. The first attempt (WIP branch
`t3/variadic-generic-typedness`) replaced `F` by `fn(...FArgs) -> FRet` while
lowering, so an unlifted `F` reached Rust as an erased-REST function
`Fn(SmeltList<SmeltUnknown>) -> FRet`, a shape no seam could convert, and the
es-toolkit test crate never compiled. With `F` kept a type parameter, a
dropped view is the bound again, so the fallback is main's output.

Against main's binary (same commit, transpile only): radash, remeda, hono,
date-fns and ts-pattern byte-identical. es-toolkit: `negate`, `after`,
`memoize`, `reject`, `takeWhile`, `takeRightWhile`, their tests and the
crate root change (other files only in union/record names); erased values -19
and erased calls -3 in the typedness report, no program less typed;
avoidable `SmeltUnknown` -13, legitimate -52. Generated suite: 1054 passed / 5
pinned failures, as on main. The erasure report lists 25 fewer sites
(`Parameters<F>`/`ReturnType<F>` of a view read the parts, not a
type-level erasure).

Kept out of the view: bodyless overload signatures (they share the
implementation's `F`), a bound with a leading fixed parameter, naming a
sibling, or a union, a parameter with a default, an opaque argument list
(`Parameters<F>` outside a rest, a rest the body inspects), and `F` in an
intersection or as the argument of another generic (`DebouncedFunction<F>`,
`F & { cache }`): those need a callable record representation.

### Overload bodies (shipped)

Rules 1-3 above, against main's binary (same base commit, transpile only).
remeda: 37 overload bodies of 27 functions kept (`add`, `clamp`, `dropWhile`,
`take`, `sort`, `splitAt`, `startsWith`, `range`, ...), erased values -234,
erased reads -1, no program less typed; `SmeltUnknown` 60775 -> 56549,
avoidable 14508 -> 14033; generated suite 1789/1789. hono, radash and date-fns
are byte-identical; es-toolkit and ts-pattern differ only in generated type
names (their suites stay at their pins: 1054 / 5 and 437 / 1). A folded call
keeps its type unless it is a `return` value: its parent was lowered against
that type (an `await` over `T | Promise<T>` unwraps the union it was given).
Node-parity fixture `overload_bodies`; a planted defect per rule fails it (a
reversed rest tuple, a wrong `-` fold, the implementation's return instead of
the overload's, a kept body that still holds an erased value).

Type parameters named only by a callback, and the rest of rules 2-5, against
main's binary at 8b23377f4 (transpile only), remeda: 37 -> 76 overload bodies
kept; erased calls 2643 -> 2577, erased values 8774 -> 8367, reads unchanged,
no program less typed; avoidable `SmeltUnknown` 15962 -> 15072; generated suite
1789/1789. Node-parity fixture `overload_generics`. Planted defects, each
failing a test: callback evidence ignored, a union arm taken as evidence, the
lowered arguments' evidence ignored, a type-level return kept, an unmentioned
parameter required to bind, a literal with a missing or an undeclared property
accepted, the returned callable not adapted, a callee's own `T` taken for the
caller's.

Not kept yet, with what each needs:

- **`T` only in the returned callable** (`takeLast<T>(n): (data: T[]) => T[]`,
  `splitAt(n)`, `shuffle()`), and a returned signature that is itself generic
  (`take(n): <T>(data: T[]) => T[]`): nothing in the arguments names `T`, so the
  emitter would have to pin the instantiation from where the result goes
  (a turbofish at the call).
- **A type predicate's `S extends T`** (`partition`, `find`, `takeWhile`): `S`
  is only in the return, and Rust has no value to infer it from. A port drops
  `S` and returns `T`s, which needs a narrowing conversion at each call whose
  `S` is narrower than its `T`.
- **Lazy data-last calls** (`map`, `filter`, `take`, `flat`, ...): the result is
  a callable object whose `lazy` and `lazyArgs` a pipe reads at run time
  (`'lazy' in op`), a genuinely dynamic value while the pipe takes `unknown`
  operations.
- An implementation that takes `unknown` (`isDeepEqual`, `clone`) or that the
  emitter erases (a callback list, a `bigint` overload over a `number`
  implementation).
- Overloads with an optional or rest parameter, implementations with type
  parameters of their own or a default parameter, overloads whose declared
  return is a type-level computation (`Chunk<T, N>`), and an implementation
  branching on its own `args.length`, whose dead branch stays lowered (it is
  constant only at run time) and reads past the tuple.
