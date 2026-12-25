# Record identity: one object behind every view

Status: in progress. Section E of the round-2 audit ("identity and by-value copies"). Base: `origin/main` at
`7035aeb56`. Builds on `docs/design/class-prototypes.md`, #503 (structural views), #512 (object literals are one
object at every record slot) and #524 (views at a wider property type, and at two record types).

## 0. The problem

A JavaScript object is a reference. Every name, parameter, array slot and `unknown` that holds it holds THE
object: a write through one is read through all of them, and `===` compares the reference. A Rust port that
converts a value to another static type by building a new value of that type (a field-wise copy) breaks both:

```ts
class Pt { constructor(public x: number, public label: string) {} }
interface Labeled { label: string }
function rename(l: Labeled) { l.label = "renamed"; }
const p = new Pt(1, "a");
rename(p); p.label;                          // Node "renamed"; Smelt at the base: "a"
const kept: Labeled = p; p.label = "z";
kept.label; kept === p;                      // Node "z" true; Smelt at the base: "a" false
```

What is left of this after #503/#512/#524, measured with one probe per item (Node vs generated Rust, base binary):

| item | probe | base |
|---|---|---|
| class instance at an interface slot | `rename(p)` above | copy: write lost, `===` false |
| typed list at an `unknown[]` slot | `fill(nums as unknown[])` writes `xs[0]`, `push` | copy: writes lost |
| namespace object at a record slot | `const v: Shape = NS` (`import * as NS`) | not modelled: `NaN`, `[object Object]` (now step 4, D2) |
| host object at a record slot | `const v: HasLast = /a/g` | E0308 |
| class with accessors at a record slot | `const v: HasV = objWithGetSetV` | E0308 |
| function at an object-type slot | `const n: Named = hello` (`name`, `length`) | the type's default (`""`, `0`) (now step 5, C1) |

## 1. What a hand-written port does

A team porting by hand keeps a plain struct wherever nothing observes identity, and reaches for a shared handle
only where something does. For an object seen through several static types it writes what Smelt already writes
for records (`crate::structural_views`) and class hierarchies (`crate::class_polymorphism`):

```rust
struct Pt(Rc<RefCell<PtInner>>);                 // the object, as built
struct Labeled(LabeledSmeltView);                // any object used as a Labeled
enum LabeledSmeltView { Labeled(Rc<RefCell<LabeledInner>>), Pt(Rc<RefCell<PtInner>>) }
impl LabeledSmeltView {                          // one accessor pair per declared property
    fn label(&self) -> Ref<'_, JsString>;        // a `match` that lends &inner.label
    fn label_mut(&self) -> RefMut<'_, JsString>;
    fn smelt_any(self) -> Rc<dyn Any>;           // checked cast back
    fn into_smelt_unknown_as_concrete(self) -> SmeltUnknown;
}
```

A conversion keeps the same `Rc` (`Labeled(LabeledSmeltView::Pt(p.0.clone()))`): one allocation, so identity
(the cell address), writes in both directions, and the erased form (the concrete record's own erasure) all hold.

The enum needs a closed list of cell types. A generic record has one for each list of type arguments, so a view
that a generic record takes part in is a trait with these methods, and its handle holds `Rc<dyn ..SmeltView>`.

## 2. Which values need a shared handle

The rule is the one `classify::reference_classes` already applies, extended to every new participant:

* **Plain value** (by-value struct, `Copy`/`Clone` of the fields): a record that is never mutated after
  construction, never compared by identity, never converted to another record type, never erased into a dynamic
  slot. Copying such a value is observationally identical to sharing it, so it stays a plain struct. This is the
  common case and keeps its exact previous output.
* **Reference record** (`Rc<RefCell<Inner>>`): one of the classification triggers holds (mutation, identity
  comparison, `this` escaping, erasure into a dynamic slot, structural view participation, ...).
* **View target** (an enum of the records behind it, or `Rc<dyn TargetSmeltView>` when one of them is generic): a
  record type some OTHER record type converts to. Only these pay for asking which record they have on a property
  access; their sources keep direct field access.
* **Polymorphic class** (`Rc<dyn BaseSmeltCell>`): a reference class with subclasses.

Erased values (`SmeltUnknown::Object`, `SmeltUnknown::Array`) are already handles; an erasure of a reference
record is a live view keyed by the cell address (`smelt_reference_object_identity`), so `erase(a) === erase(a)`.

### Objects a program compares

`===`, `!==`, `Object.is`, a `switch` on objects, `indexOf`, `lastIndexOf`, `includes` and a `Map` or `Set` key ask
WHICH object a value is. The record types that reach one of them are reference records
(`crate::record_identity`), decided by the type of the operand: it may be read from a local, a field or an element,
sit behind an optional or in a union arm, or have the type of a type parameter, which is followed to what the uses
of the generic item bind it to. Comparing with `null`, `undefined` or a primitive asks for presence or kind, and
lifts nothing.

### Objects inside a module constant

`const de: Locale = { options: { week: 1 } }` declares two objects. The frontend folds such a constant into its
readers while they only take literals out of it, and gives it one typed slot, initialized at its declaration, as
soon as a read reaches an object inside it (`module_init::inner_objects`): `de.options`, `const { options } = de`,
`[...de.days]`, `table[key]`. A literal beside that object (`de.code`) is still folded if the module graph shows
that nothing can change it: no write, `delete` or `Object.assign`, no alias, no call that receives the object.

The slot of a constant without an annotation has the type TypeScript infers for it. Where that type cannot be
spelled without erasure, an object inside it is read as before: a typed reader takes a copy out of an erased value.
The same holds where that type cannot store what the literal holds (`module_init::slot_types`): a getter is a
`number` to TypeScript, but what is stored is its function.

A nested write (`tree.rows[0].n = 1`) reads each container out of the slot and writes through it. A tuple is not a
shared handle, so a write to an element of a tuple inside the literal of a module binding (`conf.pair[0] = 1`,
`conf.pair.reverse()`) is refused (`module_init::tuple_writes`): another name for the tuple would not see it.

## 3. Conversions share storage

| from \ to | record type `T` | `unknown` / erased |
|---|---|---|
| record `S` sharing `T`'s properties | view: `T(s.0.clone())` (#503) | live erased view (#503) |
| record `S` at a wider property type | converting view guards (#524) | as above |
| **class instance** (this design, step 1) | view: `T(c.0.clone())`, the class cell implements `T`'s trait | the class's own erasure, with its class tag |
| typed list `E[]` at `unknown[]` or an erased `T[]` (step 2) | — | a linked list (see §5) |
| erased value at `T` | checked cast: the origin cell when it is one, else the field-wise rebuild | — |

A cast back (`kept as Pt`) is checked through `smelt_any`: the `Rc` of the cell the object was built as, when it
is one of the target's cells. A whole-object operation (keys, JSON, inspection, deep equality, `instanceof`) asks
the object, never the view: the trait's erasure method hands out the concrete record's own erasure.

## 4. Cost model

* A program with no conversion between distinct record types emits exactly what it emitted before: no view
  trait, no `dyn`, no extra field.
* A source type keeps its concrete handle and direct field access (`p.0.borrow().x`). Only the view TARGET's
  property accesses go through a vtable, and only when some other type is converted to it.
* A conversion is one refcount increment. There is no per-conversion allocation, and no per-access conversion
  unless the target declares the property wider than the source stores it (#524's guards).
* Nothing is erased by a conversion. `SmeltUnknown` appears only at the typed-to-erased crossing the record
  already had (its `IntoSmeltUnknown` impl), which the SmeltUnknown report classifies as a boundary.

## 5. Steps

1. **Class instances as view sources.** A non-generic class whose handle is `Rc<RefCell<NameInner>>`
   (`structural_views::is_viewable_class`: no subclass, not a statics frame, no index store, no call signature)
   lends its own stored data fields to a view (`view_source_fields`): not methods (prototype), not virtual
   method slots, not `get`/`set` accessors, not hidden fields. A target declaring one of those keeps the
   field-wise conversion. A subclass qualifies (its cell dereferences to its base's fields), so a view over a
   `Dog` is a view over the one `Dog` object.
   * The generated `IntoSmeltUnknown` of a reference class now stamps the `__smelt_class` tag, as the inline
     erasure always did: a class erased through a view (or any generic path) answers `instanceof` and
     `constructor` as the class it was built as.
2. **Typed lists at an erased-element slot** (`crate::list_links`, runtime item `smelt_list_sync`): `unknown[]`,
   and the `T[]` of a generic function whose `T` stays erased. Both are `SmeltList<SmeltUnknown>`, whose
   `Vec<SmeltUnknown>` cannot be the typed list's `Vec<E>`. The conversion LINKS two buffers: the erased list
   takes the typed list's id and a buffer of its elements erased, and a link table (keyed by buffer address,
   holding `Weak`s of both) keeps them in step:
   * an index store or a push through either side (`set_index`, `push_item`, which a linking program's
     emitter uses) mirrors that one element to the other side, O(1);
   * any other mutation (`borrow_mut`: `splice`, `sort`, `length = n`, ...) marks its side written, and the
     other side's next access pulls the whole buffer across, O(n) once per such mutation. Until then the link
     holds the written buffer, so the write survives its last handle (a callee that reverses its parameter and
     returns); once no list holds it, the next list operation pulls the write across and frees the buffer;
   * a value the typed element cannot hold (a string written into a `number[]` through `unknown[]`, which
     TypeScript accepts) stays on the erased side, and the typed side's next use throws a `TypeError`
     (`Smelt list cast: expected number, got string`), the rule of a union arm the static type excludes. Node
     keeps the string in the array: this is a documented divergence. A slot left empty reads as the typed
     list's hole;
   * a second conversion of the same typed list hands out the same erased buffer, and an erased list narrowed
     back to the typed element (`smelt_narrow_linked_list`: a generic returning its `T[]`, `loose as number[]`)
     is the typed list itself.
   A `&mut` list argument is linked instead of copied in and written back, except a plain `Vec` local, which
   nothing shares. Whether a callee keeps `T` erased is known after `populate_generic_functions`, so
   the representation plan (`emitter/plan.rs`) decides the demand there, before any body renders.
   An element converts back when each part does. A function does: its erasure records the typed callable it
   wraps, and the program implements `SmeltFromUnknown` for each callable type inside a linked element
   (`emit_linked_function_impls`), which answers that same `Rc`; a function erased code wrote gets an adapter.
   A host value (`Date`, `Map`, `Uint8Array`, ..) and a `bigint` or `symbol` come back through the runtime's
   own impls. A class stored as the erased carrier (`Function`, `Error`) needs no conversion. A list inside an element is
   linked in turn, so `rows[0]` is one array on both sides.
   No new erasure: the slot is already erased. A program without such a conversion is byte-identical
   (`list_links` gates every runtime line and the emitter's `set_index`/`push_item` spelling).
   Measured on the boundary input, a 20000-element loop alternating `xs[i] = ..` through the view with a read
   of the typed list: 21.8 s with whole-buffer pulls only, 0.04 s with the element mirror (debug build).
3. **Accessor-backed and host properties.** A view accessor answered by a getter/setter pair (a class `get v()`,
   `RegExp.lastIndex`) instead of a lent field, with the converting guards #524 introduced.
4. **Namespace objects** (decision D2, `docs/design/decisions-2026-11.md` §D; `lowering::namespace_value` in the
   TypeScript frontend). `import * as NS` used as a value (passed on, `typeof NS`, `Object.keys(NS)`, `NS[k]`) is
   a plain struct of the module's VALUE exports, built where it is used: one field per export, in the
   namespace's key order (export names sorted), each typed by the export itself (a `const`'s type, a function
   item's signature as a function pointer). It is named after the module (`ShapesNamespace` for
   `import * as Shapes from "./shapes"`; a second module of that name with other exports adds a hash of its
   fields). `NS.x` and `NS.f(..)` still resolve statically to the export and never build the struct.
   * `Object.keys` of a namespace value is the constant list of its export names; `NS[k]` with a literal-union
     `k` reads the struct's field by a typed match, as for any record.
   * Exact because a `const`, a function and a `let` nothing reassigns never change. A module-level `let`/`var`
     that is reassigned (`HirCtx::reassignable_globals`) would not reach a copy, so a namespace VALUE of a module
     exporting one is refused with a diagnostic naming the binding; its member read `NS.counter` stays a live read.
   * No thread-local state, no `Rc`, no `SmeltUnknown`. A namespace whose value exports include a class, a generic
     function or a nested namespace keeps the previous erased placeholder (a known gap, §7).

5. **Function identity and inspection** (the remaining small items).
   * A typed callable adapted to another function type (`void` seen as `unknown`, a generic
     `(...args: A) => R`, the erased-rest `SmeltErasedFunction`) is the same function. The adapter links its
     identity to its source (`smelt_link_function_identity`), so `partial(add) === add`, and a constructor's
     `prototype` is shared. `===` between two DIFFERENT function types compares identity keys instead of folding
     to `false`. This holds in a program that carries the identity registry (the erased runtime, `Need::Unknown`).
     A program without it keeps the fold, and an adapter there has its own identity.
   * `"prototype" in f` answers from the function value: every function owns `name` and `length`, a
     constructor (a `function` declaration or expression, a class value) owns its `prototype`, and an arrow does
     not. It erases the operand for the `in` test (`ErasureReason::DynamicOperator`, as for every other dynamic
     `in` receiver).
   * An erased class instance prints as Node prints it (`P { x: 1 }`). Its `__smelt_class` tag names the
     constructor, and its prototype entries are not own properties.
   * **A record built from a function value keeps the function's identity** (decision C1,
     `crate::function_identity`). `const n: Named = hello` builds `Named` from `hello`'s `name` and `length`; a
     record type some statement converts a function value into (an assignment, an argument, a return) carries a
     hidden `_smelt_function: SmeltFunctionToken` field. The token holds the function's identity key (the
     allocation address two function values already compare by) and a `Weak` to that allocation, which keeps
     the address from being reused while the record lives without keeping the closure or its captures alive (no
     strong handle, so no `Rc` cycle). `===`, `==` and `Object.is` between such a record and a function, or two
     such records, compare identities (the token's key, else the record's own cell), through
     `smelt_function_identity_of` when the identity registry exists. The function side keeps its exact
     representation, and a program that never converts a function into a record emits exactly what it did
     before. The token is not an own property (keys, JSON, inspection and deep equality never see it).
6. **Generic unions** (a function returning a union over its own type parameter).
   * A conditional with a type-parameter arm joins to the union of its arms (`c ? a : b` over `T` and
     `string` is `T | string`; over `A` and `B` it is `A | B`). Before, it joined to the other arm and converted
     the `T` arm into it (`pick(true, 5, "s")` gave `"5"`). Two refinements keep the join as precise as a hand
     port: a parameter constrained to exactly the other arm joins to that arm (`K extends PropertyKey`), and a
     conditional asserted straight to one of its parameter arms (`(cb ? cb(s) : s) as Result`) joins to it.
   * A union arm that is a type parameter some function lifts to a Rust generic
     (`generic_lifting::liftable_type_params`) makes the union a generic enum, `SmeltUnionN<T>`. A union whose
     parameter stays erased keeps rendering erased, so erased-ABI code is unchanged.
   * A call site that monomorphizes such a callee keeps the callee's generic enum as the call's type
     (`SmeltUnion4<f64>`), and converts the result arm by arm with the call's bindings (`call_result_at`):
     the `T` arm meets the destination arm for the bound type.
   * Measured against main: no erased count rises in any of the six corpora. es-toolkit falls by 8 values and
     1 read, and its avoidable SmeltUnknown falls.
   * A callback that is one arm of a union parameter (`test: ((item: T) => boolean) | [number]`) no longer keeps
     `T` from lifting (`generic_lifting::union_arm_callback_is_liftable`): the arm is stored in the generic enum as
     `Rc<dyn Fn(&T, ..)>`, never as an `&F{n}` bound, so the lift still needs another argument that pins `T`
     (`items: T[]`), and a `T` nested in the callback's own parameters still demotes. This is step 1 of lifting
     es-toolkit's compat `dropRightWhile`, `findLastIndex` and `some`; their records move only once their bodies
     pass the trial (steps 2-4).
   * A `T` arm may hold a value of any kind at run time, so it answers from its value: `typeof` and a kind test
     (`Array.isArray`) ask `smelt_arm.into_smelt_unknown()`, and a guard that narrows the union past the arm reads
     its value at the narrowed type instead of `unreachable!` (`arm_read_by_value`). A value already of the target
     union is never wrapped again into its own erased `T` arm. Where every arm that converts is such a free `T`, or
     the target is the carrier, the whole union is erased once instead, as before. Fixture
     `union_callback_arm_lift` (Node parity; each of the three run-time rules planted back fails a line) and
     `union_callback_arm_lift_tests` (the lift and the no-double-wrap rule).

Each step ships as its own PR with a Node-parity fixture, its stated requirements and a planted defect the
fixture detects.

7. **Object literals with methods** (decision A1, `docs/design/decisions-2026-11.md` section A). See §8.

8. **Class instances at method-bearing interfaces** (es-toolkit `memoize` with a user cache class). An interface
   with methods is an A1 record of data fields and bound closures; a class instance converts to it through the
   structural adapter, whose method slots already call the instance's own methods. Three rules complete it:
   * a property the class answers with an instance getter (`get size()` for `size: number`) is stored as an
     accessor field over the instance (`crate::class_getter_slots`, settled on MIR before emission; the field is
     a `SmeltAccessor`, read with `.get()` on every path: place reads, optional chains, adapters, erasure, the
     shared-cell record), so it answers the getter at the time of the read;
   * a method answering a value at a `void` slot is called and its answer dropped (`emitter::virtual_slots`), so a method returning its receiver
     (`set(k, v): this`) fills a `set(k, v): void` slot;
   * the record carries the instance's identity as the C1 token (`crate::function_identity`, "records built from
     a class instance": key = the instance cell's address, pinned weakly), so `iface === instance` and two
     records of one instance compare equal. Unlike a function's record, such a record may be generic.
   Pinned by `node-parity/class_instance_method_interface.ts`.

9. **Typed dictionaries at erased slots** (es-toolkit's compat `zipObject`, which fills `{} as Record<K, V>`
   through `assignValue(object: any, ..)`). A `Record<string, V>` (`SmeltRecord<JsString, V>`) or property-key
   record (`SmeltPropKeyRecord<V>`) handed to `any`/`unknown`, or to an `unknown`-valued dictionary
   (`Record<PropertyKey, unknown>`), was copied at the slot (`SmeltObject::with_id(id, entries)`,
   `to_unknown_with`, an element-wise `collect`): every write through the slot was lost, and a held handle did
   not see the caller's later writes. Now the slot holds a live view of the dictionary:
   * the runtime adapter `SmeltLiveDict` (`smelt-runtime/src/runtime/live_view.rs`) implements the live-record
     trait `SmeltLiveObject` over the dictionary's own store, with the trait's two dynamic-key hooks
     (`smelt_dynamic_entries`, `smelt_field_remove`), so the erased object reads, writes, deletes and
     enumerates the dictionary itself through the same `SmeltLiveLink` a record's views use, and keeps its id;
   * the dictionary keeps its value type; a value converts at each access (the emitter's erasure of `V`, and
     `SmeltFromUnknown` back). A written value of another kind (a string through `any` into a
     `Record<string, number>`) is kept on the object beside the dictionary, as a record keeps one
     (`SmeltOpenShape::extras`): the object's own reads and JSON see it; a typed read of the dictionary does not
     (its value type cannot hold it, the subset's boundary);
   * an erased view narrowed back to the dictionary's type hands out the dictionary (`smelt_typed_view`);
   * the emitter chooses the view (`dict_erases_live`) where `V` converts back (`type_supports_from_unknown`);
     the runtime is pulled in only by a program that hands such a dictionary to an erased slot
     (`live_view::program_erases_dicts`, `Need::LiveDicts`), which also selects the linked store
     (`reference_origins`);
   * a symbol key is data: the dictionary stores it under its internal `__smelt_symbol*` spelling, and the view
     claims that spelling as its own (`smelt_owns_internal_key`), so the store does not keep a second cached copy
     of it beside the live link;
   * a dictionary built fresh for its one erasure (`const a: any = { id: i }`: a literal in a compiler
     temporary assigned once and read once) is copied (`dict_erases_live_at`): nothing else reaches it, so the
     copy is the one object, and it stays an ordinary erased object whose properties the cycle collector traces.
     A live view is opaque to the collector, so `a.b = b; b.a = a` through two such views would leak through
     their open shapes (pinned by `cycle_collection_runtime`).
   Pinned by `node-parity/erased_dict_identity.ts`.

10. **Typed values at `any` slots, completed** (a parameter, a variable, a field or an `any[]` element typed
    `any`). Records, classes, dictionaries and primitive lists were already the caller's object there (steps 1, 2
    and 9, `emitter::live_view`, `emitter::view_write_through`). Three holes remained:
    * **Containers of reference records** (`Point[]`, `Pt[]`, `Record<string, Point>`, `Record<string, Point[]>`,
      a `Map`/`Set` of them) were copied at the slot: the live container views (`SmeltLiveList`, `SmeltLiveDict`,
      `smelt_live_container`) are chosen per element type by `record::type_supports_from_unknown`, the
      record-field whitelist, which leaves reference records out. A reference record does come back from its
      erasure as the same cell (its `SmeltFromUnknown`, `reference_origin`, restores the cell an erasure keyed;
      a plain object written through the view is rebuilt into a fresh cell, the different object JavaScript has
      there), so the container question is now its own predicate, `record::type_round_trips_unknown`, which
      admits them. `xs[0] = {..}` and `xs.push(p)` through the slot reach the typed list, and `xs[0] === p`.
      A class element's erased view carries method hooks each erasure mints afresh, so the live list's
      "can the typed side hold this value" test (`smelt_live_same_content`) compares content without them
      (`__smelt_method:`, `__smelt_proto:` keys); before, pushing a class instance detached the view.
    * **`key in record`** on a live record folded to the declaration. It now asks the record's cell
      (`smelt_live_has`, `FunctionEmitter::live_record_presence`): a declared property a view deleted is absent,
      an undeclared one a view added is present; an undeclared key an object answers from its prototype
      (`toString`) keeps the static answer.
    * **Key order of an optional property filled in through a view** (`{ b }` typed `{ a?, b }`, then
      `(o as any).a = 5`): `b, a` in Node, declaration order before. `smelt_live_set` opens the shape with the
      keys present before the write and appends the new one.
   Requirements: behavior is Node's at every observation point `node-parity/any_slot_identity.ts` has (writes,
   new keys, deletes, `in`, key order, JSON, push, holes, `length`, element replacement, nested writes, `===`);
   type preservation: every typed list and dictionary keeps its element type and its typed access, the slot holds
   a view of it, and no `SmeltUnknown` is added (avoidable erasure and typedness unchanged in all six corpora).
   Planted defects caught: reference records left out of `type_round_trips_unknown` (the list and dictionary
   lines fail), `smelt_live_has` answering the declaration (the `in` lines fail).

## 6. Requirements

Behavior, for a value `s` of source type `S` and its view `t` at type `T`:

* a write through `t` is read back from `s`, and a write to `s` is read back through `t`, however long `t` is
  held;
* `t === s`, `(t as S) === s`, and two views of `s` compare equal;
* a whole-object read of `t` (keys, JSON, `console.log`, `instanceof`) answers what it answers for `s`.

Type preservation: `S` keeps its struct and field types; `T`'s accessors are typed by `T`'s declared property
types; no value is erased by a conversion; the SmeltUnknown and typedness ratchets do not rise.

## 7. Known gaps

* **Construct-or-call unions.** `(new () => T) | (() => T)` lowers to `fn() -> T`, so a class stored in such a
  slot is an adapter closure (`ms[0] === P` is false) and `new` through it is a call. It needs a two-armed
  callable (`enum { Construct(..), Call(..) }`) chosen per slot.
* **Function at an object-type slot** (`const n: Named = hello`): identity holds (step 5, C1). Left: a
  property written through the record is not read back through the bare function, and the other way round
  (C1's documented limit); a CLASS type or a generic record a function converts into keeps the record's own
  identity; a record erased to `unknown` does not carry the token; a record built from a borrowed function
  parameter (`&dyn Fn`) is keyed by address with no `Weak` pin.
* **Accessor-backed and host properties** (`get`/`set` class properties, `RegExp.lastIndex`) are step 3. A class
  getter answering a property of a method-bearing interface record is read live (step 8); a setter is not
  modelled there.
* **Class instance at a method interface** (step 8): the instance's DATA fields are copied when the record is
  built (a later write through either side is not seen by the other); erasing the record to `unknown` erases the
  record (its accessors evaluated then, `crate::accessor_prelude`), not the instance, so an erased round trip
  (`fn.cache = cache` on a function's property bag) reads a getter-backed property as of the erasure. Methods,
  getters and identity hold.
* **Namespace values** (step 4, D2): a namespace exporting a class, a generic function or a nested namespace
  keeps the erased placeholder; an exported `enum` is not a struct field; `NS === NS` compares two copies.
* **`unknown[]` export identity**: not attempted. The list link (step 2) keeps identity at no erased cost
  for conversions inside the program, but an export typed `unknown[]` is a different representation question.
* **Finer per-item generic bounds**: not attempted.
* **Generic shapes at `any` slots** (`Pair<number>`, `Gen<number>` handed to `any`): still a snapshot, a
  write through the slot is lost and `===` is `false`. `classify::collect_view_flow_triggers` does not lift a
  generic shape, because a value of it at other type arguments is converted field by field
  (`Matcher<unknown, string>` into `Matcher<unknown, unknown>[]`, ts-pattern), which only the by-value struct
  spells; the live impl would also need the type parameters' bounds. Needs a generic `SmeltLiveObject` impl and
  the instantiation conversion as a view (as `crate::class_widening` does for classes).
* **Tuples at `any` slots** are Rust tuples (values): a write through the slot is lost.
* **A list narrowed out of a union arm** (`PropertyKey | T[]`, in a lifted generic) is a copy: a push through it
  is lost.
* **`Map` and `Set` at an erased generic** (`Map<K, V>` with `K` or `V` erased) are copied.
* **A foreign value read directly inside `try`**: the typed list's read there is not lowered as a throwing
  operation, so its `TypeError` is caught only when the read is behind a call.
* Generic classes keep the field-wise conversion (one cell type per instantiation). Generic shapes are view
  targets (`structural_views.rs`, "Generic records").

## 8. Object literals with methods: bound receivers (decision A1)

A literal holding functions spelled in place (`{ n: 0, inc() { .. }, f: () => .. }`) is a record whose function-
typed fields hold those closures, like any record built at an interface type. Two rules make it typed end to end.

**The record type.** An unannotated binding takes the record the checker infers for it on the same terms as a
plain-data literal (`lowering::literal_record_uses`): a method, a `function` value or an arrow is a part with no
parts of its own (`Shape::Function`), read, called, compared and handed on; writing over it keeps the map. A
method reading its home object through `super` keeps the map (a record has no prototype chain).

**`this` in a method.** JavaScript supplies a method's `this` from its call; a typed record's field call cannot
carry it. A hand port gives the method its object instead, and so does Smelt
(`lowering::expr::bound_methods`): a method (or `key: function () {..}`) whose body reads its own `this`, in a
literal built as record `R`, is lowered after the record exists:

```text
{ let %o: R = R { n: 0, inc: <method placeholder> };   // Rvalue::MethodPlaceholder: the field type's default
  %o.inc = function () { .. this.n .. };                // `this` is %o (scope binding), captured
  %o }
```

So `this` is `%o: R` and every read, write and call through it is typed (`this.n += 1` is a field write of
`R`). For an unannotated binding, each such `this` is a flow of the record it is bound to and is classified like
the binding's own references (`Analysis::receiver_flows`): `return this`, `other.r = this` or `this[k]` keep the
map, as the same use of the binding would.

**Representation.** A record with a bound method is a reference record (`Rc<RefCell<RInner>>`: the field write
after construction is a classification trigger). The method captures the record through
`SmeltWeakReceiver`, the weak back-reference `emitter::weak_receiver` already gives a class-field arrow stored
on its instance: the closure is stored only into its own record's field (`self_bound_record_methods` recognises
`%o = {..}; %c = closure [.., %o, ..]; %o.f = move %c` in any body, for a field no other store writes), so the
record and its methods form no `Rc` cycle. The record local needs no shared capture cell: it is assigned once,
before the capture, and the method writes through the record's own cell. Rust:

```rust
let o = R(Rc::new(RefCell::new(RInner { n: 0.0, inc: /* default */ })));
let inc = Rc::new({ let o = SmeltWeakReceiver::new(&o); move || { /* o.smelt_receiver_cell() */ } });
o.0.borrow_mut().inc = inc;
```

**Divergence (documented, pinned by `literal-records/bound-methods-keep-their-object`).** A method read off the
object (`const f = c.inc; f()`) or copied by spread (`{ ...c }`) keeps the ORIGINAL object as `this`. JavaScript
gives a detached call `undefined` (strict mode: a `TypeError` on the first property read; sloppy mode: the global
object) and a spread copy's call the copy. A copied-out method pins its record (`smelt_pin_receiver`, when the
record's last other handle goes), so the method can always reach it.

Requirements:

* behavior: a call of a bound method through its record, an alias, an interface slot, a view or an array
  element reads and writes that record, as Node does (`node-parity/object_literal_bound_methods.ts`);
* type preservation: `this` is the record type; the binding is a record struct, with no erased value for being
  reached through `this`; no `SmeltUnknown` is introduced;
* evaluation order: only method creation is deferred, which runs no source code.

