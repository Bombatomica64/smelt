# `null` and `undefined` in generated Rust

Status: official rule, agreed with the project owner on 2026-12-17. It replaces the earlier preference (2026-10-27)
for one `Option<T>` wherever a type admits either value.

**`undefined` is `None`. It is kept apart from `null` only where the source type admits both.**

| TypeScript | Rust | `None` means |
| --- | --- | --- |
| `T \| undefined`, `x?: T` | `Option<T>` | `undefined` |
| `T \| null` | `Option<T>` | `null`; the compiler's type records which one (`smelt_hir::Absence`) |
| `T \| null \| undefined`, `x?: T \| null` | `Option<Option<T>>` | outer: `undefined`, inner: `null` |
| `record[key]`, key not proven present | `Option<T>` | the key is missing |
| `record[key]`, values may be `null` | `Option<Option<T>>` | outer: the key is missing, inner: a stored `null` |
| `undefined`, `void` (the whole type) | `()` | — |
| `null` (the whole type) | `JsNull` | — |
| `null \| undefined` | `Option<JsNull>` | `undefined` (`Some(JsNull)` is `null`) |

This is what a hand port writes: a lookup in a `HashMap<String, Option<T>>` already answers an `Option` around an
`Option`.

## Rules

- `undefined` is always the outer layer, so each type has one spelling (`smelt_hir::type_normalize`).
- A type that admits one of the two never gets the second layer.
- A type that is exactly `undefined` or exactly `null` is a unit type of its own: `()` and the runtime's `JsNull`.
  The two need different Rust types because the value carries no data, yet a program observes which one it holds
  (`console.log`, `String(x)`, `===`, `typeof`, `JSON.stringify`). A concrete site reads the answer from the static
  type. A generic body instantiated at either (`id(undefined)`, `constant(null)`, `[x]` for `x: T`) can only read it
  from the Rust type, through `SmeltInspect`, `IntoSmeltUnknown` and `SmeltFromUnknown` for `()` and `JsNull`.
  In HIR the bare type is `Type::None(Absence)`. The `null` literal is `Type::NULL`. `undefined`, `void`, a
  function that returns without a value, and Python's `None` are `Type::UNDEFINED`.
- A union with an erased arm (`object | string | null`) is the erased value, which holds `null` and `undefined`
  itself (`SmeltUnknown::Null`/`Undefined`). Its absent arms stay arms and never become optional layers.
- A union of two or more present arms with a bare `null` arm (`string | string[] | fn | null`) keeps that arm as an
  arm. Only an optional layer's `null` (`Option<T>` for `T | null` joined into a wider union) wraps the union in a
  layer. Absent arms come last, `null` before `undefined`, so the annotation and the normalizer give the same union
  one id.
- A record member typed `null` stays `null` (`{ foo: null }` is `SmeltRecord<JsString, JsNull>`).
- Narrowing removes exactly the absent values a test rules out. `x == null`, `x != null` and a truthiness test treat
  both; `x === null` and `x === undefined` treat only the value they name. The branch where `x == null` holds sees
  the absent values `x` admits: `null`, `undefined`, or `null | undefined` (`Option<JsNull>`), so a `null` there
  still prints and compares as `null`. An erased value read at `Option<JsNull>` is `None` only for
  `SmeltUnknown::Undefined`; `SmeltUnknown::Null` is `Some(JsNull)`.
- A function that returns without a value returns `undefined` in TypeScript and `None` in Python, also when its
  return type is erased (`SmeltUnknown::Undefined`, never the erased type's default `Null`).
- The specialization manifest (schema 2) records `null` and `undefined` as separate kinds (`StaticType::Null` /
  `Undefined`, `GraphValueKind::Null` / `Undefined`). A decorated static holding `undefined` stays `undefined`.
- A generic function cannot read from `Option<f64>` whether its `T` was `number | null` or `number | undefined`. When a
  call gives `T` a `null` and a body reads it, the caller says which one it is with a type parameter that costs
  nothing at run time: `kind::<_, SmeltNullAbsence<SmeltOwnAbsence>>(n)`. The representation plan decides which
  functions get it (`emitter::absence_policy`); every other generic function keeps its plain signature. A `T` held by a
  class is not covered yet: its `null` reads as `undefined` there.
- A write past the end of a typed list (`xs[5] = v` on a list of two), and a `length` that grows one (`xs.length = 5`),
  fill the new slots with the element type's default, where JavaScript leaves them empty, because real code writes such
  lists and never reads those slots (Hono's router builds one from index 1); decided by the project owner on 2026-12-23.
  A slot is `undefined` where the element type allows it. Otherwise it is made up: a class instance with every field at
  its default, a function that answers its return type's default, an empty `Map`, an invalid `Date`. Reading such a slot
  answers that value where JavaScript answers `undefined`.
- A read past the end of a list that nothing asserts (`takes(xs[9])`, no `!`, no `as`, no `T | undefined`) is the
  element type's default where an element is required, where JavaScript reads `undefined`: `""`, `false`, a class
  instance with every field at its default. A missing `number` prints as `undefined` and computes as `NaN`, as in
  JavaScript. Decided by the project owner on 2026-12-24. Used as an object, tested or compared, such a read is
  still the absent value. The same holds where the element's type is a type parameter: `const found = items[at]` that
  the code goes on to test is an `Option<T>`, in a function and in a class.
  An item a pattern takes out of a list (`const [x] = xs`, `const { [i]: x } = xs`) is the same read: `x` is absent
  where it is tested or printed, and the default where it is handed on.
- An absent value the source asserts present (`xs[9]!`, `map.get(k)!`, `xs.find(f)!`, `xs.pop()!`, `record[k]!`, the
  same with `as T`, or a local given one) throws a `TypeError` where it is handed on to a place whose type has no
  `undefined`: an argument, a returned value, a field, an object's property, a list's element. JavaScript hands
  `undefined` on and fails later or never. The error can be caught and names the source:
  `xs[9] is undefined where a value is required`. Decided by the project owner on 2026-12-24. The declared type stays
  as written: only a parameter its own function asks the presence of (`!x`, `x === undefined`, `x?.y`, `x ?? y`,
  `typeof x === "undefined"`) takes the absent value.
- A generic function can answer something else than the checker says: `get(user, "name")` of a
  `get<T, K extends keyof T>(o: T, k: K): T[K]` is typed `string`, and the key may be missing. Where the checker types
  the call as a primitive (or a union of them), the generated code keeps what the function answered, and the use decides:
  - One that takes any value reads what is there, as in JavaScript: printing, a test, `===`, `??`, `typeof`, a template,
    or a place whose type has room for it (`string | undefined`, `unknown`, a `T`).
  - One that looks for it (`includes`, `indexOf`, `Set.has`, `Map.get`, `delete`) finds a missing value in no list, set
    or map whose items or keys have no room for it, as in JavaScript. So does a value of type `any`.
  - One that converts to a number converts: `undefined + 1` is `NaN`, `null + 1` is 1, `"21" * 2` is 42. A text or an
    object in a `+` between two numbers throws, because JavaScript answers a text there.
  - An operation that keeps the value is a place that requires it: `Promise.resolve(get(o, k))`, `list.fill(..)`,
    `set.add(..)` (`Held` in `crates/smelt-mir/src/sharing/uses.rs` names what each one keeps).
  - A place that requires the value throws the `TypeError` of the rule above, by the same decision:
    `get(user, "name") is undefined where a value is required`. So `[get(user, "name")].length` throws, where JavaScript
    answers 1: it never looks at the element.
  - A place that requires a `boolean` reads a missing one as `false`, as it reads a `null` (below).

  The same holds for a package's function that its JavaScript does not show to answer the declared primitive
  ([`packages.md`](packages.md)).

  The passes are `crates/smelt-frontend-ts/src/lowering/claimed_results.rs` and
  `crates/smelt-mir/src/lower/passes/wide_reads.rs`.
- Apart from these, an absent value the source type does not mention is never replaced by a default. Where JavaScript needs an object
  (`x.name`, `x()`, `[...x]`), the generated code throws a `TypeError`.
- A type assertion can hide that a value lacks something its type requires; decided by the project owner on 2026-12-24
  ("merge, then as Node"):
  - An object literal that leaves members out (`{ name: "p" } as Late`, with `tags: string[]` required) makes exactly
    those members `Option` fields, in `Late` and in every type its values are used at. So `late.tags` is `undefined`,
    `Object.keys` and `JSON.stringify` list only what is there, and `late.tags.length` throws Node's `TypeError`. A
    literal the program completes before using it (`const o = {} as Late; o.name = …; o.tags = …; return o`) lacks
    nothing, and a program with no such literal has no such field. The analysis is
    `crates/smelt-ts-types/src/missing_members.rs`.
  - A value whose own type says nothing (`JSON.parse(text) as Late`, or a generic `make<T>(): T` that returns one
    unchecked) is checked where it becomes the typed value: one that lacks a required member throws a `TypeError` there
    instead of being read later as `undefined`.
  - A required member that admits `undefined` (`tag: string | undefined`) is a key every value has, so `Object.keys`,
    `in` and `console.log` list it when it holds `undefined`. Only a value the checker did not check against the type
    can lack the key: the literals above, an `any` or `unknown` one, one asserted from another record, one a type
    predicate names, one the program deletes it from. The analysis is
    `crates/smelt-ts-types/src/undefined_members.rs`.
- An erased `null` (one in an `any` or `unknown`, as `JSON.parse` gives) converted to a type that has no `null` throws
  a `TypeError` at that conversion: `expected string, got null`. Decided by the maintainer on 2026-12-26. So `const
  n: number = JSON.parse(text)` stays an `f64`. The rule is the same for every such type, a union without a `null` arm
  included, and for every place that converts: a declaration, an assignment, an argument, a result, a field, an
  element, a `Map`'s key or value, `as T`. A `try` around the conversion catches it. A type that has a `null` takes it,
  and a type that has only `undefined` reads it as its absent value. Python's `None` is not part of the rule.
  JavaScript throws later, at the first use that needs an object, or never:
  - A value that is only stored, passed on or computed with throws here and not in JavaScript: `n + 1` is 1 there, and
    after `const h: any = null` the call `q(h)` of a `q(x: string)` that ignores `x` returns.
  - A `try` that only converts (`try { return parsed(); } catch { … }` in a function that returns `string`) catches the
    error here; in JavaScript it comes at the later use, outside that `try`.
  - A list converts as a whole: `for (const s of JSON.parse('["a", null]') as string[])` throws before the first turn,
    also where a `break` keeps JavaScript from ever reaching the `null`.
  - A generic function holds the elements as they are, so `f<string>(xs)` with an `any[]` throws where its result becomes
    a `string`, not where the list goes in. `f<string | null>(xs)` does not throw.
  - **`boolean` is the exception**: it reads the `null` as `false` and never throws. Most places that ask for a boolean
    only test it (`rows.filter((row): boolean => row.on)`), which JavaScript does with any value. What stays different
    is that such a value prints `false` and `=== null` is false for it.
  - A `null` the source writes itself at a type without one (`f(null as any)`, `null as unknown as T`, `null!`) is not
    such a conversion. It is the type's empty value (`""`, `0`, `[]`), because a function that ignores the argument must
    still run; a record throws.

## Reading an absent value at a type without `undefined`

Status: decided by the project owner on 2026-12-21 ("compile time but maybe we can do some heuristics to make it more certain").

A top-level `var` is `undefined` until something writes it, and a top-level `let x: T;` without an initializer is
`undefined` from its declaration until something writes it. TypeScript types a read of either as `T` all the same.
Where such a read goes to a parameter, a return value or an assignment whose type has no `undefined`, Rust has no
value to put there, and Smelt never invents one (`NaN`, `0`, `""`, `false`, `{}`, `[]`).

**The rule.** A read of such a binding compiles in one of three ways, decided where it is read
(`ModuleBuilder::module_global_read`):

- **Proven** assigned whenever it runs (the proofs below): the read is the value. A run-time check stays behind
  it and throws `` `x` was read before it was assigned `` rather than inventing a value, so a hole in a proof fails
  loudly instead of computing with a made-up number.
- **Not proven, in a context JavaScript defines on `undefined`** where Smelt's lowering matches Node: kept as
  `undefined`. These contexts are the operand of `typeof`, `!` or an equality (`===`, `!==`, `==`, `!=`); a template
  literal's value; the argument of `String(…)` or of `console.…(…)`; a tested condition (`if`, `while`, `for`, `?:`);
  the left side of `??`, `||`, `??=`, `||=`; a `number` under an operator that applies `ToNumber` (`+ - * / %`,
  relational, bitwise, `++`, `+=`: `NaN`, as in Node); either side of a `+` whose other side is a present string
  (`"undefined…"`); a slot whose own type admits `undefined` (`T | undefined`, `unknown`, `any`); and a use as an
  object (`x.a`, `x[k]`, `x.m()`, a spread, a `for…of` source), which throws Node's `TypeError`.
- **Not proven, anywhere else: refused** with `smelt::absent-read`. The message says what Smelt could not prove, and
  the note gives the two ways out: assign the binding where it is declared, or type it `T | undefined` and handle that
  case. Refusal is the default: a read is pending until a context above handles it, and the module is refused for
  every read left, so an object or array element, a local, a builtin's or a method's argument, `x && y`, `-x`,
  `x ** 2`, `s + 1` with `s: string` are refused without a rule of their own.

**Soundness requirement:** a program that compiles has no read of a module binding that finds `undefined` at a slot
without `undefined`. Completeness is best effort: a valid program can be refused. The proof
(`crates/smelt-frontend-ts/src/lowering/absent_reads.rs`) walks the whole program, not one module: from each entry
and each test file (one run each), the module bodies in the order Node evaluates them (a module's imports first, in
source order, each module once; in an import cycle the module already being evaluated is skipped and finishes
later). It tracks one set of bindings assigned on every path for the whole program (definite assignment, as in
TypeScript), resolving every name to its binding through the module's scopes and the module graph (named imports,
namespace imports, re-export chains), never by spelling. What it does not model credits no assignment, so it can lose
a proof, never gain one; a read the walk never reaches is not proven. A read is proven only when every run that
reaches it finds it assigned; a refusal from one of several runs names the entry it starts from. Sources no entry or
test file reaches run together, as entries of their own. A module lowered without that walk (a source handed directly
to the frontend) is walked alone.

1. **Definite assignment at top level.** Both arms of an `if`/`else`, a `try` and its `catch` (or a `finally`),
   every arm of a `switch` with a `default`. A loop body counts only when the loop surely runs it once: `for … of` a
   non-empty array literal with no spread, a `for` whose first test holds (none, a truthy literal, or a comparison of
   numbers its head declares with literals or module `const`s hold), `while (true)`, and `do … while`. Then what the
   first iteration assigns on every way it ends (completing, or an unlabeled `break` of the loop) counts after the
   loop; a later iteration starts with at least as much assigned. A body with a `continue` or a label is not modeled,
   and a `throw` leaves the loop altogether. Any other loop may run zero times and counts for nothing.

   ```ts
   let mode: string;
   if (flag) { mode = "a"; } else { mode = "b"; }
   function readMode(): string { return mode; } // proven
   let last: number;
   for (const n of [4, 5]) { last = n; }   // proven after the loop
   for (const n of items) { last = n; }    // proves nothing: `items` may be empty
   for (const n of [4, 5]) { if (n > 3) break; last = n; } // proves nothing: the `break` comes first
   ```
2. **Initializer functions.** A direct call of a top-level function declaration, or of the arrow or function
   expression a `const` holds (a `const` cannot be reassigned; a `let set = …` can, so a call of it proves nothing), is
   followed into its body, transitively, also into another module (`setLevel(3)` through a named import,
   `state.setLevel(3)` through a namespace import, through re-exports); what it assigns on every path that returns counts
   after the call.

   An `async` callee returns to its caller at its first `await`, and a throw in it rejects the promise instead of
   reaching the caller. So `await init()` counts what its whole body assigns (a rejection throws at the `await`, which
   `try`/`catch` already accounts for), and so does `await Promise.all([initA(), initB()])` for each call it waits for
   (not `Promise.allSettled`, which goes on after a rejection). A call that is not awaited counts only the assignments
   of literals that lead the body, before anything that could throw or wait, and only to a `var` or to a `let` whose
   declaration has already run (writing a `let` before that throws), and only when every parameter is a plain name
   with no default or a literal one (a default or a destructured parameter runs first and can throw).

   ```ts
   let ready: number;
   async function load(): Promise<void> { await fetchConfig(); ready = 1; }
   await load();
   console.log(getReady()); // proven
   const pending = load();
   console.log(getReady()); // refused: `ready` is assigned after the `await`
   ```

   ```ts
   let x: number;
   function init(): void { x = 5; }
   function get(): number { return x; }
   init();
   console.log(get()); // proven
   ```
3. **Flow inside the reading function.** Guards (`if (x === undefined) { throw … }`, `typeof x === "undefined"`, a
   truthiness test), `x ??= v`, and an early `return`/`throw`. A literal argument of a followed call selects the arm,
   but only for a parameter nothing writes: a parameter written anywhere in the callee (`flag = !flag`, `n -= 1`,
   nested closures included) no longer holds the literal, and both arms are walked.

   ```ts
   function f(early: boolean): number { if (early) { return 0; } return x; }
   console.log(f(true)); // proven: f(true) returns before the read
   var x = 5;
   ```
4. **When a function can run.** A function used as a value (stored, passed, registered, or created as an arrow or
   function expression), in its own module or through an import, runs only when some code calls it. Code the walk
   follows calls it only by a followed direct call (2); any other code may call every function used as a value so far,
   so each is walked as running, with what is assigned there, at every point where such code can run: a call the
   walk does not follow (a method, a callback, a call through a variable or a parameter, a global), an `await`, a
   member read or write (getters and setters), an operator that converts its operands, a destructuring, a read of a
   global, `new`, a class declaration, and every construct the walk does not model. What that code is handed there
   can run there too. Storing runs nothing: a variable assignment, an array or object literal, and `push`/`unshift`
   on an array literal, `add` on a `new Set()`, `set` on a `new Map()`, held by a module `const` that no other module
   can reach and that is only read through (`x.m(…)`, `x.length`, `x[i]`, `for (… of x)`; never a write of a member
   of it, so it cannot be given a method of its own). A function used as a value in a loop body is walked where it
   is used, because a later iteration can call it before that point. This assumes the built-in methods
   (`Array.prototype.push`, `Promise.all`, …) are not replaced, as proof 2 does for `Promise.all`.

   ```ts
   let level: number;
   const listeners: Array<() => void> = [];
   function on(listener: () => void): void { listeners.push(listener); }
   function show(): void { console.log(getLevel()); }
   on(show);       // stored, not run
   level = 3;
   listeners.forEach((listener) => listener()); // proven: the first call that can run `show` is here
   ```

   A callee that calls what it is handed (`function on(f) { f(); }`), a callee the walk does not follow
   (`setTimeout(show)`), and an `await` before the assignment all count as running it there, and the read stays
   refused.
5. **Functions the program does not call.** An exported function runs where the program calls or names it (2 and 4),
   whichever module does. A function an entry exports can also be called by code outside the program once every module
   has run, and one nothing in the program calls or names runs, if ever, then too: both are walked with what is
   assigned at the end of the run.

   ```ts
   // state.ts
   let level: number;
   export function setLevel(n: number): void { level = n; }
   export function getLevel(): number { return level; }
   // main.ts
   import { setLevel, getLevel } from "./state.ts";
   setLevel(3);
   console.log(getLevel()); // proven: the walk follows setLevel(3) into state.ts
   ```

A read of an imported binding (`import { level }`, `ns.level`) is checked against the same set, so it is refused
only where the program can run it before the assignment: `console.log(getLevel()); setLevel(3);` is refused (Node
prints `undefined`), and so is an import cycle whose module runs a reader before its own assignment.

**The run-time backstop.** A proven read still carries the run-time check above: if a proof had a hole, the program
throws `` `x` was read before it was assigned `` instead of computing with an invented value. A written parameter
holds no literal (proof 3), so `setZ(true)` with `flag = !flag` in `setZ` proves nothing.

`ModuleGraph::early_reads` is a second, coarser walk across modules with a different job: it finds the reads that can
find a binding not yet *initialized* (a `const`, a class, the temporal dead zone of a `let`) and makes them throw
Node's `ReferenceError`/`TypeError` at run time. It treats naming as reaching, which is right for a run-time check
but too coarse to prove anything assigned, so the two stay separate.

The error points at the read:

```ts
function f(): number { return x; }
console.log(f());      // Node: undefined
var x = 5;
```

```text
src/main.ts:1:31: error[smelt::absent-read]: cannot prove `x` (declared at line 3, column 5) is assigned whenever
this read runs: the statement at line 2 runs it on a path that has not assigned it yet
```

The diagnostic's note gives the way out: "Assign `x` where it is declared, or give it a type that admits `undefined`
(`T | undefined`) and handle that case."

**Valid programs that are now refused**, and how to rewrite them:

- *A callback that code the walk does not follow may call before the assignment.* `[1].map(onTick); var w = 9;` or
  `emitter.on("tick", onTick); await ready; w = 9;` refuses the read of `w` in `onTick`: the method or the `await`
  can run it first. Move the assignment above that point, or type the binding `number | undefined`.
- *A setter called only from a function the program does not call.* Code outside the program (an entry's export)
  can call the reader first. Initialize the binding at its declaration, or type it `number | undefined`.
- *An assignment only in a loop body that may run zero times.* `for (const s of items) { label = s; }` proves
  nothing. Initialize before the loop.
- *A call the walk does not follow* (a method, a callback, a call through a variable) assigns nothing as far as the
  proof is concerned. Call a top-level function declaration directly, or initialize at the
  declaration.

Tests: `absent_reads.rs` (one test per proof, each with its refused counterpart, and the written parameter),
`crates/smelt-frontend-ts/src/tests/absent_read_tests.rs` (refusal text and location, every refused context, and the
accepted ones),
`reads_another_module_can_run_unassigned_are_refused` in `crates/smelt-transpiler/tests/import_binding_tests.rs`
(the getter called before the setter, and the import cycle whose module runs the reader first), the
`namespace-cycles` and `early-evaluation` import-binding fixtures (reads after a cross-module call, in a cycle), and the
`absent_read_*` Node-parity fixtures (the proven programs, `absent_read_setter_in_another_module` for the call
followed across modules, `absent_read_async_initializer` and `absent_read_const_function` for the `async` and `const`
callees, `absent_read_stored_callbacks` for functions stored and called later, `absent_read_loops` for loops that
surely run, and `absent_read_defined_on_undefined` for every accepted context, compared with Node).

Still open, outside this rule:

- A class `static n: number;` with no initializer, read at `number` before anything assigns it, prints `NaN` (Node:
  `undefined`). It is the one module-level read that still reaches the `NaN`/`"undefined"`/`false` conversion in
  `absent_static_at_slot`; the other is a record entry that may be missing ([#677](https://github.com/Bombatomica64/smelt/pull/677)).
- Reads past the end of a string (see **Open**).

## Why not something else

- **One `Option<T>` for both** gives wrong results without an error. A cache that stores `null` for "looked up, not
  found" repeats the lookup every time, because `cache[key] === undefined` becomes true. `{ a: null }` and `{}`
  serialize alike.
- **A three-state enum** (`Undefined`, `Null`, `Value`) carries the same information, loses the standard `Option`
  methods, and puts a Smelt-only type in the generated code.

## Status

- Declared types follow the rule. `crates/smelt-transpiler/tests/cli/null_undefined_cli_tests.rs` checks them
  against Node.
- Bare `undefined` and `null` values follow the rule at concrete and generic sites (2026-12-18).
  `crates/smelt-transpiler/tests/fixtures/node-parity/bare_undefined_values.ts` checks them against Node.
  Before this, both were `()` and a generic body printed and erased every bare absent value as `null`.
- Record reads and the `TypeError` follow it with [#677](https://github.com/Bombatomica64/smelt/pull/677), whose
  description lists the remaining differences from Node. On main before it, a missing key can throw at the read or
  become a default value.

## Open

- Reads past the end of a string. They are undecided.
- A type that admits both, where nothing in the program can tell them apart, could be one `Option<T>`. That needs a
  whole-program proof that includes printing, JSON and `typeof`.
