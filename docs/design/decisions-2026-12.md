# Design decisions, December 2026

Status: F and G decided by the project owner on 2026-12-05. Each section records the problem, the options that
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

**The rule** (`crates/smelt-frontend-ts/src/program_facts/own_method_fields/`). It is decided once over the whole program,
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

## G. A class intersected with a type-only brand — decision: lower to the class

**Problem.** hono's `c.json(..)` returns `JSONRespondReturn<T, U> = Response & TypedResponse<JSONParsed<T>, U,
'json'>`. `TypedResponse` is a type-only brand: an object type whose members (`_data`, `_status`, `_format`)
nothing ever assigns; they exist so that hono's RPC client can infer the reply type, and the value reaches the
type through `as any`. The intersection had no Rust type: the alias recorded the brand's fields and became a
nominal record that no struct backs, so the result was `SmeltUnknown`, and every hono_crud handler converted its
`Response` to the carrier and back. A program class has the same problem (`Reply & { readonly __payload: T }`
erased or became a record). A team porting the code by hand writes `Response` (or `Reply`).

**Decision.** Option 1, approved by the project owner: the intersection lowers to the class when a whole-program
check proves the brand unobservable.

**Requirement.** An intersection `M1 & .. & Mn` (empty `{}` members ignored) lowers to the class `C` when:
- exactly one member is a class: one the program declares (the checker's `Named` type, declared as a class), or
  a modeled host class (`Response`, `Request`, `Headers`, .. with their own Rust representation);
- every other member is a property bag: a checker object type with properties and no index, call or construct
  signature and no symbol-keyed member (those are observed by protocols such as `for..of`), or a program
  interface with only property and method signatures (its extended interfaces included);
- each property of those bags is a name the program never touches at the value level, or one `C` declares
  itself (through its base classes).

A name is touched when it appears outside a type as a member access (`x.k`, `x?.k`, read, write, call or
`delete`), a computed access or key whose key is a literal or whose checker type is a set of literals (a
`keyof`, a type parameter bounded by literals), a key of an object literal, destructuring pattern, class member
or constructor parameter property, or a string literal or substitution-free template anywhere else (`"k" in x`,
`Reflect.get(x, "k")`, `Object.defineProperty(x, "k", ..)`, a helper taking the key). The scan covers every
TypeScript source of the crate, packages included, once before lowering (`crates/smelt-frontend-ts/src/program_facts/type_only_brands.rs`, beside decision F's
scan, which shares its table of class declarations); without checker facts for every source, or when one fails to parse, nothing qualifies.
The lowering is `crates/smelt-frontend-ts/src/lowering/ty/annotations/brand_intersections.rs`. An alias of such
an intersection names the class: it records no fields of its own, so a reference to it is `C` with `C`'s type
arguments.

When the check fails, the intersection keeps the lowering it had. For a program class that is a record or the
erased carrier. A host class written inline was already the class (`intersection_object_type`) and stays so; what changes for it is an alias of the intersection (hono's
`JSONRespondReturn<T, U>`), which recorded the brand's fields and became a nominal record no struct backs, so
`SmeltUnknown`. An alias that passes the check names the class; one that fails keeps that fallback.

**Why it holds.** The rule answers the same question as decision B's presence rule, "can the program observe
the difference between the two representations?", with the same method: a flow-insensitive, whole-program scan
of the constructs that observe, over-approximated (here by spelling alone, so a name used on an unrelated object
keeps the intersection on its fallback). The two representations differ only in the brand's extra members:
- a read of one is `undefined` in JavaScript, because no value carries it: nothing produces it (an object
  literal key, a class member, an assignment, `Object.defineProperty` or `Object.assign` with a literal key
  would each touch the name). The scan finds every read whose key the program spells or types as a literal;
- a read whose key is a plain `string` cannot happen on the typed value (strict TypeScript rejects it, TS7053),
  only on a view (`any`, a record) that sees the run-time object, and that object is the `C` instance in both
  languages;
- enumeration (`Object.keys`, spread, `for..in`, `JSON.stringify`, `console.log`) lists the instance's own keys,
  which hold no brand member in either language;
- `C`'s own members, `instanceof C`, identity and method calls are those of the instance either way.

**Evidence** (checked against Node by `type_only_brand_never_read`, `type_only_brand_member_read` and
`type_only_brand_generic_alias` in `crates/smelt-transpiler/tests/node_parity_tests.rs`, which also check the
emitted return types):
- never read: `Reply & Branded<T>` returns `Reply`, `JsonResponse<T> = Response & Typed<T>` returns
  `SmeltResponse` (the carrier on main); method calls,
  field writes, `instanceof`, `Object.keys`, `JSON.stringify` and a flow into `Reply[]` match Node;
- read: with `branded.__payload` and `"__code" in r` in the program, `Reply & Branded<T>` keeps its fallback,
  and the reads print `undefined`/`false` as Node does;
- generics and aliases: `ApiReply<T> = JsonReply<T> = Reply & Brand<T>` is `Reply`, `Box<T> & Checked<T>` (an
  interface brand extending another) is `Box_<T>`, and the value passes to generic and annotated parameters.
- hono_crud: `Context.json<T>` returns `SmeltResponse` and each handler returns its `SmeltResponse` without
  converting it to the carrier.

Planted defect (recorded 2026-12-05): ignoring the touched names (treating every brand key as unobserved) fails
`type_only_brand_member_read`: `reply` lowers to `Reply`, and the generated crate stops compiling at
`branded.__payload` (E0609, no such field on `Reply`).

**Not covered.**
- An intersection whose class side is a type parameter (`type Tagged<C, T> = C & Brand<T>` used as
  `Tagged<Reply, T>`) keeps its fallback: the rule reads the intersection where it is written, and there `C`
  is no class.
- A brand given as a library interface (from a `.d.ts`), or a host class's own members, are not looked up: such
  a bag member keeps the fallback, and a touched brand key of a host class is never treated as provided by it.
- An inline host-class intersection (`Response & {..}`) is the class whether or not the check passes, as it was
  before this decision (above). A read of a brand member on it (`res._data`) is a lowering blocker, as it was
  before (the generated crate does not compile: `SmeltResponse` has no such field); erasing instead loses the
  host methods (`res.text()` fails on the erased value). Pre-existing, not changed here.

## H. Minting a list identity only where it is observed: decision: keep minting, measured

**Question.** `SmeltList<T>` carries `id: usize` from `smelt_next_object_id()`. Should an analysis prove
which lists never reach an identity observation (`===`, `Object.is`, Map/Set/WeakMap keys, the integrity and
array-property tables, erasure round-trips) and skip the id for them, or should the id be derived lazily from
the `Rc` address?

**Measured (2026-12-11, es-toolkit bench crate at #651, fixed-iteration CPU time from rusage, min of 8
interleaved runs, checksums unchanged).** Upper bound first: a variant that drops the field from the struct
(16 → 8 bytes, no mint, `id()` answered from the `Rc` address):

| case | base (µs/op) | no id field (µs/op) |
|---|---|---|
| chunk_typed | 119.0 | 119.5 (one outlier at 102.5) |
| partition_typed | 32.2 | 31.8 |

The distributions overlap completely; the harness's best-batch figures agree (chunk 72.1 vs 68.9 µs, partition
21.7 vs 21.4 µs, within the run-to-run spread at load 15). Minting the id alone (`id: 0`, field kept) was also
indistinguishable. The mint is a `const` thread-local increment; each list's cost is its two allocations (the
`Rc<RefCell<..>>` box and the `Vec` buffer) and, with `list_links`, the sync check on every borrow. Those are
owned by the plain-Vec lowering and small-inline-list work.

**Decision.** No analysis and no lazy derivation. Neither has a measurable effect to buy. The lazy form would also be
wrong as it stands: identity outlives storage (`with_id` rebuilds the buffer when an erased array is read at a
typed list type, and two typed reads of one erased array must stay `===`), and the integrity and array-property
tables key by id after the handle is gone, where a reused address would alias a new list.

**What landed instead.** A typed list could not be a `Map`/`WeakMap` key (`SmeltJsKeyEq` had no `SmeltList`
impl; the crate failed to compile). It now keys by its id, like `SmeltRecord`. `typed_list_identity` pins
`===`, `Object.is`, Map/Set/WeakMap keying, container read-back and the round-trips through `unknown`, `any`
and generics against Node, so a representation change that drops identity is caught.

Planted defects (recorded 2026-12-11): structural `same_js_key` for `SmeltList` fails `typed_list_identity`
(the Map holds one entry, `byList.get(xs)` answers `sliced`); `SmeltList::with_id` minting a fresh id fails it
on the erased-born array (`false false undefined` for `true true parsed`).
