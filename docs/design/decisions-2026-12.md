# Design decisions, December 2026

Status: F decided by the project owner on 2026-12-05. Each section records the problem, the options that
were weighed, the decision, and what the implementation must guarantee, as `decisions-2026-11.md` does.
Implementation PRs link back here.

## F. Arrow-valued class fields that nothing writes — decision: A

**Problem.** A class field initialized with an arrow (`json = <T>(object: T) => ..`, the shape of hono's
`Context`) lowers as what JavaScript makes it: an own property holding a closure, so a Rust
`Rc<dyn Fn(..)>` field built in every constructor. Three costs follow. Each instance allocates one closure
per such field. Each call clones the `Rc` out of the instance's `RefCell` before calling it. And a closure
cannot be generic, so a generic arrow's type parameter collapses to its bound, often `SmeltUnknown`. A team
porting the class to Rust by hand would write methods.

**Options.**
- A: lower a field that the program provably never writes as a real method (generic when the arrow is),
  keeping the field's observable JavaScript behaviour: own enumerable key, `this` bound to the instance,
  identity per instance.
- B: keep the per-instance closure field for value reads, and route direct calls (`c.json(x)`) to a generated
  generic method that the closure also delegates to. This keeps exact semantics for value reads and makes direct
  calls generic, but every such member exists twice (field and method) and every instance still allocates every
  closure, so it is less idiomatic than A.

**Decision: A.** The shared part also holds for every method: a method type parameter whose bound admits
every object (`T extends JSONValue | {} | InvalidJSONValue`) stays generic instead of resolving to the
bound (`push_constraint_resolving_scope` in `crates/smelt-frontend-ts/src/lowering/ty/generics.rs`).

**The rule** (`crates/smelt-frontend-ts/src/own_method_fields/`). It is decided once over the whole program,
before lowering. It is a general rule, not one keyed to a class or a library. A field qualifies when every
one of these holds:
- it belongs to a top-level class;
- its key is a plain identifier, with no `?`, `!`, `declare` or decorators;
- the arrow reads neither `arguments` nor `new.target`;
- each unannotated parameter is a plain binding whose contextual type mentions no type parameter (a generic
  contextual signature, such as `respond: Respond = (object, status) => ..` with
  `type Respond = <T>(..) => ..`, would leave the method's type parameters undeclarable);
- no other class in the hierarchy, and no class with an unresolved base, declares the name, and the class
  does not declare it twice;
- no write can reach it. A write is `x.name = ..`, compound assignment, `delete`, a computed key whose type
  may be the name, or a reflective writer (`Object.assign`, `Object.defineProperty`, `Reflect.set`). A write reaches the
  field if its receiver's type may hold an instance of the hierarchy, or if the receiver may be any object
  once some instance of the hierarchy has escaped.

An instance escapes when it flows, through a call argument, an initializer, an assignment, a return, a
literal element or a cast, into a position whose type does not yield the hierarchy:
- `any`, `unknown`, `object` or `Record<string, unknown>`;
- a function type whose parameter is `any`;
- a call through a `Function`-typed callee, which reaches every function that was stored as one.

A value lost into a `void` position escapes only if the program casts some `void` value back. When the
checker facts are missing for any TypeScript source, nothing qualifies.

A qualifying field becomes a `MethodDefinition` at the same span before lowering, so the checker's facts
still apply, and contextually typed parameters take the checker's types. Python sources are not analysed.

**Guarantees** (checked against Node by `arrow_fields_as_own_methods` and
`arrow_fields_written_stay_fields` in `crates/smelt-transpiler/tests/node_parity_tests.rs`):
- a call is a direct method call; a generic arrow is a generic method (`fn json<T: ..>(&self, ..)`);
- a value read (`const f = c.json`, passing it, storing it, `.bind`) gives a closure bound to the instance,
  as the arrow was;
- identity: `c.json === c.json` is true and stable for an instance, and different instances give different
  functions. The per-instance token is decision C1's function identity, held in a runtime table keyed by
  the instance's cell (`smelt_own_method_identity` in `crates/smelt-runtime/src/runtime/callable_registry.rs`).
  The table holds no strong reference to the instance, so no `Rc` cycle is added;
- the erased view lists the field as an own enumerable key in declaration order: `Object.keys`/`entries`,
  spread, `in`, `hasOwnProperty`, and `JSON.stringify` (which skips it as Node does). This covers inherited
  fields and subclasses (`__smelt_own_methods`, spliced into the entries at the field's position by
  `smelt_insert_own_methods`);
- a field anything may write stays a field, with today's behaviour.

Planted defects, each of which fails a test (recorded 2026-12-05):
- ignoring writes fails `arrow_fields_written_stay_fields`, because the generated crate stops compiling at
  `p.greet = ..`;
- ignoring escapes fails the same test, because the laundered fields become methods;
- per-class identity in place of per-instance identity fails `arrow_fields_as_own_methods`.

**Documented divergences.**
- A field read before its initializer runs (from a base-class constructor, or from an earlier field's
  initializer) is `undefined` in JavaScript. As a method it is already the function.
- A value class (one emitted without a shared cell) has no instance identity to key a token on, so a value
  read of its method has the per-class identity of an ordinary method.
- Pre-existing, not introduced here:
  - constructor parameter properties come last in Smelt's own-key order, where Node puts them first;
  - for a kept field, `{ ...c }.f === c.f` is false;
  - a write to a kept field through a view the typed instance does not share, such as
    `(u as Record<string, unknown>)["f"] = ..` after laundering through `unknown`, an `any`-typed callback
    parameter, or a call through `Function`, does not reach the instance. The negative fixture prints only
    `typeof` for those three cases.

**Not covered here.**
- A typed value read of a method (`const f: (b: string) => string = c.json`)
  goes through the erased method adapter, for an own method as for any
  method. So a program that does this carries the erased runtime. Example
  `166_closure_stored_on_its_receiver` used to hold a typed closure field and
  now carries it. A typed bound-method closure, with per-instance identity
  kept without the carrier, is follow-up work.
- hono's `Context.json<T, U>` used to be demoted by codegen's generic trial,
  because its body erases a `Response` (`this.#newResponse(..) as any`).
  It now stays generic (`fn json<T: ..>(&self, object: T, ..)`), by three
  general rules in codegen: `JSON.stringify` of a `T` is the
  `IntoSmeltUnknown` boundary, not an inspection
  (`generic_lifting::body_only_moves`); a return type whose `T` sits only
  where no Rust type reads it (the arguments of an intersection alias the
  program does not define, an elided class parameter) is not a `T` the
  caller expects back (`FunctionEmitter::type_param_reaches_rust`); and a
  call binds only the class parameters the method's signature spells, so a
  `Context` whose arguments default to `any` no longer demotes the call
  (`static_call_monomorphization`). Checked by
  `generic_method_unrelated_erasure` and
  `generic_erased_flows_into_type_param`; a live record (`emitter::live_view`)
  also writes its JSON from its cell while no view has opened its shape
  (`crate::json_typed`). Planted defects, each failing
  `generic_method_unrelated_erasure` (recorded 2026-12-05): counting
  `JSON.stringify` of a `T` as an inspection (`json` is demoted); answering
  `type_param_reaches_rust` from MIR mentions alone (`json` is demoted);
  binding every class parameter at a call (the `Ctx` calls erase their
  argument); dropping the live writer's open-shape check (the stdout
  differs from Node for the tagged, dropped and retyped records). The
  permissive direction of `type_param_reaches_rust` (answering "no" for a
  union return) is checked by `union_return_reaches_rust` since the call-site
  panic that hid it (`union guard selected an excluded member`, a generic
  union return whose `T` arm holds the carrier read as narrowed away) was
  fixed: planting that answer demotes `listOrNote<T>(..): T[] | string`, and
  the list it hands back is a recovered copy, so the caller's push no longer
  shows (recorded 2026-12-05). Its return type,
  `Response & TypedResponse<..>`, still renders as the erased carrier, so
  each handler recovers its `Response` from the erased value.
