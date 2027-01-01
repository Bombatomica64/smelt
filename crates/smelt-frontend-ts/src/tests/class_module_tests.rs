//! Regression tests for class- and module-level language features:
//! private class fields, `this`-parameter function types, bare `asserts`
//! signatures, interface heritage over non-interface parents, and numeric
//! property keys.

use super::*;

#[test]
fn lowers_private_class_field_read_and_write() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
class Counter {
  #count: number;
  constructor(start: number) {
    this.#count = start;
  }
  next(): number {
    this.#count = this.#count + 1;
    return this.#count;
  }
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "new", "new(start: Float) -> Counter")?;
    ensure_signature(&ctx, "next", "next(this: Counter) -> Float")?;
    ensure!(crate_has_field(&ctx, "#count"), "no read of field `#count`");
    Ok(())
}

#[test]
fn lowers_private_class_method_call() -> Result<(), String> {
    // `this.#bump(by)` is a member CALL whose property is a private name. The
    // call dispatch used to match only `StaticMemberExpression` callees, so a
    // private method call fell through every arm and reported "call expression
    // is not lowered yet" — even though the private FIELD read on the line
    // above it lowered fine. Both spellings now share one member-call path.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
class Counter {
  #count: number = 0;
  #bump(by: number): number {
    this.#count = this.#count + by;
    return this.#count;
  }
  add(by: number): number {
    return this.#bump(by);
  }
}

export const run = (): number => new Counter().add(3);
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "#bump", "#bump(this: Counter, by: Float) -> Float")?;
    ensure_signature(&ctx, "add", "add(this: Counter, by: Float) -> Float")?;
    ensure_signature(&ctx, "new", "new() -> Counter")?;
    ensure_signature(&ctx, "run", "run() -> Float")?;
    ensure!(crate_has_method(&ctx, "#bump"), "no call of method `#bump`");
    ensure!(
        crate_has_new(&ctx, "Counter"),
        "no construction of `Counter`"
    );
    Ok(())
}

#[test]
fn lowers_private_class_method_call_on_another_instance() -> Result<(), String> {
    // ES private names are class-scoped, not instance-scoped: a method may call
    // a private method on ANY instance of its own class, not only on `this`.
    // Hono's trie router does exactly this (`nextNode.#children`), so the
    // receiver of a private call must be an ordinary lowered expression rather
    // than an implicit `this`.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
class Node {
  #depth: number = 0;
  #deeper(): number {
    return this.#depth + 1;
  }
  compare(other: Node): number {
    // `other.#depth` is also a private read in ARGUMENT position, which the
    // argument lowering rejected separately from the call itself.
    return other.#deeper() + this.#atLeast(other.#depth);
  }

  #atLeast(value: number): number {
    return value < 0 ? 0 : value;
  }
}

export const run = (): number => new Node().compare(new Node());
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "#deeper", "#deeper(this: Node) -> Float")?;
    ensure_signature(&ctx, "compare", "compare(this: Node, other: Node) -> Float")?;
    ensure_signature(
        &ctx,
        "#at_least",
        "#at_least(this: Node, value: Float) -> Float",
    )?;
    ensure_signature(&ctx, "new", "new() -> Node")?;
    ensure_signature(&ctx, "run", "run() -> Float")?;
    ensure!(
        crate_has_method(&ctx, "#deeper"),
        "no call of method `#deeper`"
    );
    ensure!(
        crate_has_method(&ctx, "#at_least"),
        "no call of method `#at_least`"
    );
    ensure!(crate_has_field(&ctx, "#depth"), "no read of field `#depth`");
    Ok(())
}

#[test]
fn lowers_this_parameter_function_type() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
type Handler = (this: number, value: number) => number;

function run(handler: Handler, value: number): number {
  return handler(value);
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "run",
        "run(handler: fn(Float) -> Float, value: Float) -> Float",
    )?;
    ensure_exprs!(&ctx, ClosureCall);
    Ok(())
}

#[test]
fn lowers_bare_asserts_condition_signature() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export function invariant(condition: unknown, message: string): asserts condition {
  if (condition) {
    return;
  }
  throw new Error(message);
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "invariant",
        "invariant(condition: Unknown, message: String) -> None",
    )?;
    ensure_exprs!(&ctx, ErrorNew, PrimitiveCast);
    Ok(())
}

#[test]
fn lowers_interface_extending_global_lib_type() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    // `Array`/`ArrayLike` are ambient global lib types with no user interface
    // declaration; the heritage must not block lowering.
    let module_id = lower_ok(
        ts!(r"
export interface RecursiveArray<T> extends Array<T | RecursiveArray<T>> {}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure!(
        crate_has_item(&ctx, "RecursiveArray"),
        "no item named `RecursiveArray`"
    );
    Ok(())
}

#[test]
fn lowers_generic_class_with_type_param_methods() -> Result<(), String> {
    // A generic class carries its declared type parameters into HIR,
    // and a call to a method whose declared return type is the class parameter
    // resolves to the receiver's concrete argument (`Container<number>::get()`
    // is `number`), so the whole program lowers and validates.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
class Container<T> {
  value: T;
  constructor(value: T) { this.value = value; }
  get(): T { return this.value; }
  set(value: T): void { this.value = value; }
}

export function useContainer(): number {
  const b = new Container<number>(3);
  b.set(5);
  return b.get();
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());

    // The lowered class retains exactly one declared type parameter.
    let container = ctx.krate.items.iter().find_map(|item| match item {
        Item::Class(class) if ctx.krate.symbols.get(class.name) == Some("Container") => Some(class),
        _ => None,
    });
    let container = container.ok_or_else(|| "Container class not lowered".to_owned())?;
    let type_param = container
        .type_params
        .first()
        .ok_or_else(|| "Container has no type parameter".to_owned())?;
    ensure_eq!(container.type_params.len(), 1);
    ensure_eq!(ctx.krate.symbols.get(type_param.name), Some("T"));
    Ok(())
}

#[test]
fn lowers_generic_free_function_with_type_params() -> Result<(), String> {
    // A generic free function retains its declared type parameters on
    // the HIR `Function` item (they were previously dropped at
    // `function_declaration_named`), so MIR and codegen can emit real Rust
    // generics instead of erasing `T` to `SmeltUnknown`.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export function identity<T>(x: T): T {
  return x;
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());

    let identity = ctx
        .krate
        .items
        .iter()
        .find_map(|item| match item {
            Item::Function(function)
                if ctx.krate.symbols.get(function.name) == Some("identity") =>
            {
                Some(function)
            }
            _ => None,
        })
        .ok_or_else(|| "identity function not lowered".to_owned())?;
    ensure_eq!(identity.type_params.len(), 1);
    let type_param = identity
        .type_params
        .first()
        .ok_or_else(|| "identity has no type parameter".to_owned())?;
    ensure_eq!(ctx.krate.symbols.get(type_param.name), Some("T"));
    Ok(())
}

#[test]
fn lowers_numeric_property_keys() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export interface ByIndex {
  0: number;
  1: number;
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure!(crate_has_item(&ctx, "ByIndex"), "no item named `ByIndex`");
    Ok(())
}

/// A class that is purely a string index signature lowers instead
/// of being rejected, and its statically known value type is recorded so keyed
/// access resolves through it. The keyed read is the honest `Optional<T>`
/// (missing key -> undefined), not an erased `SmeltUnknown`.
#[test]
fn lowers_pure_class_index_signature() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
class StringBag {
  [key: string]: string;
}

export function readBag(bag: StringBag, key: string): string | undefined {
  return bag[key];
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    // The index signature's value type is recorded for the class.
    ensure!(!ctx.class_index_values.is_empty());
    // The class carries a synthesized HIDDEN `__smelt_index_store` field typed
    // `Dict<String, String>` that backs the runtime keyed store.
    let string_bag = module
        .items
        .iter()
        .find_map(|item| match ctx.krate.items.get(item.0 as usize)? {
            Item::Class(class) if ctx.krate.names.get(class.name) == Some("StringBag") => {
                Some(class)
            }
            _ => None,
        })
        .ok_or_else(|| "missing StringBag class".to_owned())?;
    ensure!(string_bag.fields.iter().any(|field| {
        ctx.krate.symbols.get(field.name) == Some(smelt_hir::CLASS_INDEX_STORE_FIELD)
            && matches!(field.visibility, smelt_hir::Visibility::Hidden)
            && matches!(
                ctx.krate.types.get(field.ty),
                Some(Type::Dict(key, value))
                    if matches!(ctx.krate.types.get(*key), Some(Type::String))
                        && matches!(ctx.krate.types.get(*value), Some(Type::String))
            )
    }));
    // `bag[key]` reads the index value type as an honest `Optional<String>`.
    let read_bag = module
        .items
        .iter()
        .find_map(|item| match ctx.krate.items.get(item.0 as usize)? {
            Item::Function(function)
                if ctx.krate.symbols.get(function.name) == Some("read_bag") =>
            {
                Some(function)
            }
            _ => None,
        })
        .ok_or_else(|| "missing read_bag function".to_owned())?;
    ensure!(matches!(
        ctx.krate.types.get(read_bag.return_ty),
        Some(Type::Optional(inner, _))
            if matches!(ctx.krate.types.get(*inner), Some(Type::String))
    ));
    Ok(())
}

/// A mixed class keeps its declared named field concretely typed alongside the
/// index signature: named access stays concrete (`bag.size` is a number) while
/// the index value type backs access to any other key.
#[test]
fn lowers_mixed_class_index_signature_preserving_named_fields() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
class MixedBag {
  size: number = 0;
  [key: string]: string | number;
}

export function bagSize(bag: MixedBag): number {
  return bag.size;
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure!(!ctx.class_index_values.is_empty());
    // The class item still carries the concrete named `size: Float` field.
    let mixed = module
        .items
        .iter()
        .find_map(|item| match ctx.krate.items.get(item.0 as usize)? {
            Item::Class(class) if ctx.krate.names.get(class.name) == Some("MixedBag") => {
                Some(class)
            }
            _ => None,
        })
        .ok_or_else(|| "missing MixedBag class".to_owned())?;
    ensure!(
        mixed
            .fields
            .iter()
            .any(|field| ctx.krate.symbols.get(field.name) == Some("size")
                && matches!(ctx.krate.types.get(field.ty), Some(Type::Float)))
    );
    // Named-field access resolves to the concrete `Float`, not the index value.
    let bag_size = module
        .items
        .iter()
        .find_map(|item| match ctx.krate.items.get(item.0 as usize)? {
            Item::Function(function)
                if ctx.krate.symbols.get(function.name) == Some("bag_size") =>
            {
                Some(function)
            }
            _ => None,
        })
        .ok_or_else(|| "missing bag_size function".to_owned())?;
    ensure!(matches!(
        ctx.krate.types.get(bag_size.return_ty),
        Some(Type::Float)
    ));
    Ok(())
}

/// Reading an undeclared named member on an index-signature class resolves
/// through the index signature's value type instead of failing as an unknown
/// class field.
#[test]
fn resolves_unnamed_member_through_class_index_signature() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
class Flags {
  [key: string]: boolean;
}

export function isEnabled(flags: Flags): boolean {
  return flags.enabled;
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    // `flags.enabled` names no declared field; it resolves to the index value
    // type `boolean`, so the function's return type is `Bool`.
    let is_enabled = module
        .items
        .iter()
        .find_map(|item| match ctx.krate.items.get(item.0 as usize)? {
            Item::Function(function)
                if ctx.krate.symbols.get(function.name) == Some("is_enabled") =>
            {
                Some(function)
            }
            _ => None,
        })
        .ok_or_else(|| "missing is_enabled function".to_owned())?;
    ensure!(matches!(
        ctx.krate.types.get(is_enabled.return_ty),
        Some(Type::Bool)
    ));
    Ok(())
}

/// Find a class item by source name in a lowered module.
fn class_named<'a>(
    ctx: &'a HirCtx,
    module: &'a smelt_hir::Module,
    name: &str,
) -> Result<&'a smelt_hir::Class, String> {
    module
        .items
        .iter()
        .find_map(|item| match ctx.krate.items.get(item.0 as usize)? {
            Item::Class(class) if ctx.krate.names.get(class.name) == Some(name) => {
                Some(class.as_ref())
            }
            _ => None,
        })
        .ok_or_else(|| format!("missing class `{name}`"))
}

/// Find an interface item by source name in a lowered module.
fn interface_named<'a>(
    ctx: &'a HirCtx,
    module: &'a smelt_hir::Module,
    name: &str,
) -> Result<&'a smelt_hir::Interface, String> {
    module
        .items
        .iter()
        .find_map(|item| match ctx.krate.items.get(item.0 as usize)? {
            Item::Interface(interface) if ctx.krate.names.get(interface.name) == Some(name) => {
                Some(interface)
            }
            _ => None,
        })
        .ok_or_else(|| format!("missing interface `{name}`"))
}

/// A `const`-keyed computed interface field (`{ [KEY]: T }`) resolves to the
/// const's string value as a static named member, instead of being
/// rejected as a dynamic property name.
#[test]
fn lowers_const_keyed_computed_interface_field() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
const KEY = "id";

export interface Keyed {
  [KEY]: number;
}
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    let keyed = interface_named(&ctx, module, "Keyed")?;
    ensure!(
        keyed
            .fields
            .iter()
            .any(|field| ctx.krate.symbols.get(field.name) == Some("id")
                && matches!(ctx.krate.types.get(field.ty), Some(Type::Float))),
        "expected const-keyed field `id: Float`, got {:?}",
        keyed.fields
    );
    Ok(())
}

/// An enum-member-keyed computed interface field (`{ [E.A]: T }`) folds to the
/// enum member's string value as a static named member.
#[test]
fn lowers_enum_keyed_computed_interface_field() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
enum Kind {
  First = "first",
}

export interface ByKind {
  [Kind.First]: number;
}
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    let by_kind = interface_named(&ctx, module, "ByKind")?;
    ensure!(
        by_kind
            .fields
            .iter()
            .any(|field| ctx.krate.symbols.get(field.name) == Some("first")
                && matches!(ctx.krate.types.get(field.ty), Some(Type::Float))),
        "expected enum-keyed field `first: Float`, got {:?}",
        by_kind.fields
    );
    Ok(())
}

/// A `const`-keyed computed class field resolves to the const's string value as
/// a static named class field.
#[test]
fn lowers_const_keyed_computed_class_field() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
const TAG = "tag";

class Node {
  [TAG]: string = "leaf";
}
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    let node = class_named(&ctx, module, "Node")?;
    ensure!(
        node.fields
            .iter()
            .any(|field| ctx.krate.symbols.get(field.name) == Some("tag")
                && matches!(ctx.krate.types.get(field.ty), Some(Type::String))),
        "expected const-keyed class field `tag: String`, got {:?}",
        node.fields
    );
    Ok(())
}

/// A well-known `[Symbol.iterator]` interface method resolves to the stable
/// synthetic member spelling so it lowers to a named method rather
/// than being silently dropped or rejected as a dynamic key.
#[test]
fn lowers_symbol_iterator_computed_interface_method() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export interface Seq {
  [Symbol.iterator](): number;
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    let seq = interface_named(&ctx, module, "Seq")?;
    ensure!(
        seq.methods
            .iter()
            .any(|method| ctx.krate.symbols.get(method.name) == Some("__smelt_symbol_iterator")),
        "expected a `__smelt_symbol_iterator` method, got {:?}",
        seq.methods
    );
    Ok(())
}

/// A genuinely dynamic computed class property name (a runtime call) is not a
/// statically-resolvable key, so it still reports the dynamic-property-name
/// diagnostic (issue #96 folds only static keys; it does not silence honest
/// dynamic ones).
#[test]
fn rejects_dynamic_computed_class_property_name() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let class_errors = lowering_errors(
        ts!(r"
class Dynamic {
  [Math.random()]: number = 0;
}
"),
        &mut ctx,
    )?;
    assert_unsupported_ts(
        &class_errors,
        "dynamic computed property names are not lowered yet",
    )?;
    Ok(())
}

/// A class string index signature also supports keyed writes (`bag[key] = v`):
/// the assignment lowers cleanly and the emitted program validates.
#[test]
fn lowers_class_index_signature_keyed_write() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
class StringBag {
  [key: string]: string;
}

export function writeBag(bag: StringBag, key: string, value: string): void {
  bag[key] = value;
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure!(!ctx.class_index_values.is_empty());
    Ok(())
}

/// A `static` method lowers to a `ClassStaticMethod`-owned function
/// (no `this` receiver) kept in the class's `static_methods`, and a `static`
/// constant becomes a materialized static field with a concrete literal value.
#[test]
fn lowers_static_method_and_static_const() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
class MathUtils {
  static readonly LIMIT: number = 7;
  static square(value: number): number {
    return value * value;
  }
}

export function area(radius: number): number {
  return MathUtils.square(radius) * MathUtils.LIMIT;
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());

    let class = ctx
        .krate
        .items
        .iter()
        .find_map(|item| match item {
            Item::Class(class) if ctx.krate.symbols.get(class.name) == Some("MathUtils") => {
                Some(class)
            }
            _ => None,
        })
        .ok_or("missing MathUtils class item")?;

    // The static method lives in `static_methods`, not `methods`.
    ensure_eq!(class.static_methods.len(), 1);
    let static_item = class
        .static_methods
        .first()
        .copied()
        .ok_or("missing static method item")?;
    let static_index = usize::try_from(static_item.0)
        .map_err(|err| format!("item id does not fit usize: {err}"))?;
    let Some(Item::Function(function)) = ctx.krate.items.get(static_index) else {
        return Err("static method item is not a function".to_owned());
    };
    ensure!(matches!(
        function.owner,
        smelt_hir::FunctionOwner::ClassStaticMethod { .. }
    ));
    // A static method must not carry an implicit `this` receiver.
    ensure!(
        function
            .params
            .first()
            .is_none_or(|param| ctx.krate.symbols.get(param.name) != Some("this"))
    );

    // The static constant is materialized with its concrete literal value.
    ensure_eq!(class.static_fields.len(), 1);
    let static_field = class.static_fields.first().ok_or("missing static field")?;
    ensure!(matches!(
        static_field.value,
        Some(Literal::Float(value)) if (value - 7.0).abs() < f64::EPSILON
    ));
    Ok(())
}

/// Dotted access to an *undeclared* member of
/// a class that carries a string index signature resolves through the index
/// signature's value type, not the erased `Unknown` boundary. `bag.anything`
/// is a keyed store read whose static type is the index value `string`, so the
/// function that returns it type-checks concretely. This is the statically
/// resolvable case the blocker used to reject; it must lower without error and
/// keep its concrete type.
#[test]
fn resolves_dot_access_on_class_index_signature() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
class StringBag {
  [key: string]: string;
}
export function readBag(bag: StringBag): string {
  return bag.anything;
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    // The undeclared dotted read stays concretely typed as the index value
    // (`string`), never widened to `Unknown`.
    let read_bag = module
        .items
        .iter()
        .find_map(|item| match ctx.krate.items.get(item.0 as usize)? {
            Item::Function(function)
                if ctx.krate.symbols.get(function.name) == Some("read_bag") =>
            {
                Some(function)
            }
            _ => None,
        })
        .ok_or_else(|| "missing read_bag function".to_owned())?;
    ensure!(matches!(
        ctx.krate.types.get(read_bag.return_ty),
        Some(Type::String)
    ));
    Ok(())
}

/// Dotted access to an undeclared member of a class whose base type
/// carries an index signature resolves through the *inherited* index value
/// type. `derived.dynamic` finds no named field on `Derived` and no index
/// signature on `Derived` itself, but the base `Bag`'s string index signature
/// supplies the value type. The subclass access must not hard-error.
#[test]
fn resolves_dot_access_through_inherited_index_signature() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
class Bag {
  [key: string]: string;
}
class Derived extends Bag {
  size: number = 0;
}
export function readDynamic(derived: Derived): string {
  return derived.dynamic;
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "read_dynamic",
        "read_dynamic(derived: Derived) -> String",
    )?;
    ensure_signature(&ctx, "new", "new() -> Bag")?;
    ensure_exprs!(&ctx, BaseConstructorInit);
    // The signature describes the property, so it is read of the object seen as the
    // dictionary of that signature.
    let expr_at = |body: &smelt_hir::Body, id: smelt_hir::ExprId| {
        usize::try_from(id.0)
            .ok()
            .and_then(|at| body.exprs.get(at))
            .cloned()
    };
    ensure!(
        ctx.krate.bodies.iter().any(|body| {
            body.exprs.iter().any(|expr| {
                matches!(&expr.kind, ExprKind::Index { receiver, index }
                if expr_at(body, *index).is_some_and(|key| matches!(&key.kind,
                    ExprKind::Literal(Literal::String(name)) if name == "dynamic"))
                    && expr_at(body, *receiver).is_some_and(|seen| {
                        matches!(seen.kind, ExprKind::TypeAssert { .. })
                            && matches!(ctx.krate.types.get(seen.ty), Some(Type::Dict(key, value))
                                if ctx.krate.types.get(*key) == Some(&Type::String)
                                    && ctx.krate.types.get(*value) == Some(&Type::String))
                    }))
            })
        }),
        "no read of `dynamic` in the dictionary"
    );
    Ok(())
}

/// An undeclared dotted read on a concrete class with neither an
/// index signature nor a resolvable base no longer aborts lowering with the
/// `unknown class or interface field` blocker. Static resolution (declared
/// fields, methods, index signatures, base/interface heritage, builtins) is
/// exhausted, so the access routes to the explicit `Unknown` dynamic boundary
/// (mirroring how interface receivers and `id`-named reads were already handled
/// through ad-hoc escape hatches that this general rule replaces). In valid
/// TypeScript this only type-checks for widened/dynamic receivers or — as under
/// isolated per-file lowering — a receiver whose full member set is not visible
/// here; either way the honest lowering is the boundary, not a hard error. This
/// is not `SmeltUnknown` *widening* of statically-typed access: every static
/// resolver is tried first, so the declared field `x` keeps its concrete type.
#[test]
fn routes_unresolved_class_field_to_dynamic_boundary_without_error() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
class Point {
  x: number = 0;
}
export function readDynamic(p: Point): unknown {
  return p.y;
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    // Lowering succeeds (no `unknown class or interface field` abort); the
    // declared field `x` is untouched and stays concrete `Float`.
    let point = module
        .items
        .iter()
        .find_map(|item| match ctx.krate.items.get(item.0 as usize)? {
            Item::Class(class) if ctx.krate.names.get(class.name) == Some("Point") => Some(class),
            _ => None,
        })
        .ok_or_else(|| "missing Point class".to_owned())?;
    ensure!(point.fields.iter().any(|field| {
        ctx.krate.symbols.get(field.name) == Some("x")
            && matches!(ctx.krate.types.get(field.ty), Some(Type::Float))
    }));
    Ok(())
}

/// A well-known `[Symbol.asyncIterator]` interface method resolves to a stable
/// synthetic member spelling and lowers to a named method rather than hitting
/// the "property names must be static" gate.
#[test]
fn lowers_symbol_async_iterator_computed_interface_method() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export interface Seq {
  [Symbol.asyncIterator](): number;
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    let seq = interface_named(&ctx, module, "Seq")?;
    ensure!(
        seq.methods
            .iter()
            .any(|method| ctx.krate.symbols.get(method.name)
                == Some("__smelt_symbol_async_iterator")),
        "expected a `__smelt_symbol_async_iterator` method, got {:?}",
        seq.methods
    );
    Ok(())
}

/// A `Symbol.for(<literal>)`-aliased const used as a computed interface method
/// key (`const matcher = Symbol.for("k"); { [matcher](): T }`) folds to the
/// registry synthetic member spelling. This is
/// the const-alias shape ts-pattern uses for its `[matcher]()` protocol methods.
#[test]
fn lowers_symbol_for_const_keyed_interface_method() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
const matcher = Symbol.for('@ts-pattern/matcher');

export interface Matcher {
  [matcher](): number;
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    let matcher = interface_named(&ctx, module, "Matcher")?;
    ensure!(
        matcher
            .methods
            .iter()
            .any(|method| ctx.krate.symbols.get(method.name)
                == Some(
                    smelt_stdlib::symbol_keys::registry_symbol_key("@ts-pattern/matcher").as_str()
                )),
        "expected the folded `Symbol.for(\"@ts-pattern/matcher\")` method, got {:?}",
        matcher.methods
    );
    Ok(())
}

/// An inline `[Symbol.for("k")]` computed interface field folds to the same
/// registry synthetic member spelling as a `Symbol.for`-aliased const, since
/// registry symbols are interned by description.
#[test]
fn lowers_inline_symbol_for_computed_interface_field() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export interface Branded {
  [Symbol.for('@ts-pattern/override')]: number;
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    let branded = interface_named(&ctx, module, "Branded")?;
    ensure!(
        branded
            .fields
            .iter()
            .any(|field| ctx.krate.symbols.get(field.name)
                == Some(
                    smelt_stdlib::symbol_keys::registry_symbol_key("@ts-pattern/override").as_str()
                )),
        "expected the folded `Symbol.for(\"@ts-pattern/override\")` field, got {:?}",
        branded.fields
    );
    Ok(())
}

/// A `Symbol.for(<literal>)`-aliased const referenced through a namespace import
/// (`import * as symbols; { [symbols.override]: T }`) folds to the registry
/// synthetic member spelling — the exact shape ts-pattern's `Pattern.ts` uses
///. The registry const is declared and re-exported by an earlier
/// module so it resolves through the cross-module const machinery.
#[test]
fn lowers_namespace_symbol_for_computed_interface_field() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_path_ok(
        ts!(r"
export const override = Symbol.for('@ts-pattern/override');
"),
        "symbols.ts",
        &mut ctx,
    )?;
    let module_id = lower_path_ok(
        ts!(r"
import * as symbols from './symbols';

export interface Override {
  [symbols.override]: number;
}
"),
        "Pattern.ts",
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    let override_iface = interface_named(&ctx, module, "Override")?;
    ensure!(
        override_iface
            .fields
            .iter()
            .any(|field| ctx.krate.symbols.get(field.name)
                == Some(
                    smelt_stdlib::symbol_keys::registry_symbol_key("@ts-pattern/override").as_str()
                )),
        "expected the folded `Symbol.for(\"@ts-pattern/override\")` field, got {:?}",
        override_iface.fields
    );
    Ok(())
}

/// A *unique* `Symbol("desc")` bound to a MODULE-LEVEL const is a stable static
/// key, so it names an ordinary member.
///
/// This test asserted the opposite until round 8. The old reasoning -- "a unique
/// symbol has fresh identity each evaluation" -- is true of a `Symbol()`
/// evaluated per call, and it is exactly why the *general* fold still refuses
/// one. It is not true of a module-level `const`: that initializer runs once, so
/// the symbol it binds is one symbol for the program's lifetime and its
/// span-tagged spelling is a stable, collision-free name for it. Refusing it
/// made Hono's `get [GET_MATCH_RESULT]()` a blocker for a member whose identity
/// is fully static.
#[test]
fn lowers_unique_symbol_const_computed_property_name() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
const brand = Symbol('brand');

class Branded {
  [brand]: number = 0;
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    let branded = class_named(&ctx, module, "Branded")?;
    ensure!(
        branded.fields.iter().any(|field| ctx
            .krate
            .symbols
            .get(field.name)
            .is_some_and(|name| name.starts_with("__smelt_symbol_unique_"))),
        "expected a unique-symbol-keyed field, got {:?}",
        branded.fields
    );
    Ok(())
}

/// A class extending a modeled JavaScript host constructor (`Blob`, `File`, the
/// boxed primitive wrappers, …) resolves its base through the shared
/// `smelt_stdlib::host_object` registry, exactly as extending a builtin error or
/// collection type does. es-toolkit's `isBlob`/`isFile` specs declare
/// `class File extends Blob {}` to fake the host `File` global, which previously
/// failed with "base class `Blob` is not declared".
#[test]
fn lowers_class_extending_host_object_base() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export class MyFile extends Blob {
  name: string;
  constructor(chunks: unknown[], filename: string) {
    super(chunks);
    this.name = filename;
  }
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    // The lowered class records `Blob` as its resolved base symbol.
    let my_file = module
        .items
        .iter()
        .find_map(|item| match ctx.krate.items.get(item.0 as usize)? {
            Item::Class(class) if ctx.krate.symbols.get(class.name) == Some("MyFile") => {
                Some(class)
            }
            _ => None,
        })
        .ok_or_else(|| "missing MyFile class".to_owned())?;
    let base = my_file
        .base
        .ok_or_else(|| "MyFile class has no resolved base".to_owned())?;
    ensure_eq!(ctx.krate.symbols.get(base), Some("Blob"));
    Ok(())
}

/// A class extending a genuinely unknown identifier still reports the honest
/// blocker, so the host-object allowance does not silently accept every base.
#[test]
fn rejects_class_extending_undeclared_base() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let errors = lowering_errors(
        ts!(r"
export class Widget extends NotARealBaseClass {}
"),
        &mut ctx,
    )?;
    assert_unsupported_ts(&errors, "base class `NotARealBaseClass` is not declared")?;
    Ok(())
}

/// `class X extends Object {}` names the universal root constructor as its base.
/// Since every class already descends from `Object`, an explicit `extends Object`
/// contributes nothing and must lower as a base-less class rather than demanding
/// an `Object` class item Smelt does not synthesize. es-toolkit's
/// `isPlainObject` spec reaches `new (class extends Object {})()`.
#[test]
fn lowers_class_extending_object_as_empty_base() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
export class Tagged extends Object {
  label = "x";
  count = 3;
}
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    let tagged = module
        .items
        .iter()
        .find_map(|item| match ctx.krate.items.get(item.0 as usize)? {
            Item::Class(class) if ctx.krate.symbols.get(class.name) == Some("Tagged") => {
                Some(class)
            }
            _ => None,
        })
        .ok_or_else(|| "missing Tagged class".to_owned())?;
    ensure!(
        tagged.base.is_none(),
        "`extends Object` should lower to no declared base, got {:?}",
        tagged.base
    );
    Ok(())
}

/// A class declared inside a function body (e.g. a test's `describe` callback)
/// is lowered inline without a forward-declaration pass, so it is not yet
/// registered in the class table while its own method bodies are lowered. A
/// `this`-typed return/annotation on one of those methods must still resolve to
/// the enclosing class type instead of failing with "this class type is not
/// resolvable yet". es-toolkit's `memoize` spec declares such a class with an
/// `override clear(): this` returning `new ImmutableCache() as this`.
#[test]
fn lowers_this_type_in_class_declared_in_function_body() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
export function build(): number {
  class Node {
    value: number;
    constructor(v: number) {
      this.value = v;
    }
    self(): this {
      return this;
    }
    rebuild(): this {
      return new Node(this.value) as this;
    }
  }
  const node = new Node(4);
  node.self();
  node.rebuild();
  return node.value;
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "build", "build() -> Float")?;
    ensure_signature(&ctx, "new", "new(v: Float) -> Node")?;
    ensure!(crate_has_method(&ctx, "self"), "no call of method `self`");
    ensure!(
        crate_has_method(&ctx, "rebuild"),
        "no call of method `rebuild`"
    );
    ensure!(crate_has_new(&ctx, "Node"), "no construction of `Node`");
    Ok(())
}

/// A static field initialized to a function or arrow expression
/// (`static c = function () {};`) is a static field whose value is a function.
///
/// Old requirement: the field was skipped (not materialized), so a class that
/// merely carries such a member still lowered (es-toolkit's `cloneDeep` spec
/// declares `class Foo { static c = function () {}; }`). That left every use
/// wrong: `Foo.c()` threw "value is not a function" at run time and
/// `Foo.c.name` read `undefined`, where Node calls the function and prints
/// `"c"`.
///
/// New requirement: the field is an ordinary static field, typed by its
/// function value and given storage the class definition initializes, exactly
/// as any other static initializer (`static count = compute()`); the class
/// still lowers. Evidence: `node-parity/function_valued_class_fields.ts`.
#[test]
fn lowers_class_carrying_static_function_field() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export class Widget {
  a = 1;
  b = 2;
  static make = function () {};
  static build = () => 42;
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    let widget = module
        .items
        .iter()
        .find_map(|item| match ctx.krate.items.get(item.0 as usize)? {
            Item::Class(class) if ctx.krate.symbols.get(class.name) == Some("Widget") => {
                Some(class)
            }
            _ => None,
        })
        .ok_or_else(|| "missing Widget class".to_owned())?;
    // The instance data fields survive, and each function-valued static is a
    // static field of function type with storage.
    ensure!(
        widget.fields.len() == 2,
        "expected two instance fields, got {}",
        widget.fields.len()
    );
    let statics: Vec<_> = widget
        .static_fields
        .iter()
        .map(|field| {
            (
                ctx.krate.symbols.get(field.name).unwrap_or_default(),
                matches!(ctx.krate.types.get(field.ty), Some(Type::Function(_))),
                field.storage.is_some(),
            )
        })
        .collect();
    ensure!(
        statics == [("make", true, true), ("build", true, true)],
        "expected function-typed static fields `make` and `build` with storage, got {statics:?}"
    );
    Ok(())
}

/// TypeScript class overload declarations contribute no runtime body; after
/// TypeScript validates calls, only the concrete implementation becomes HIR.
#[test]
fn lowers_class_method_overloads_through_their_implementation() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
export class Formatter {
  static format(value: string): string;
  static format(value: number): string;
  static format(value: string | number): string {
    return String(value);
  }

  parse(value: string): string;
  parse(value: number): string;
  parse(value: string | number): string {
    return String(value);
  }
}
"),
        &mut ctx,
    )?;

    let format_count = ctx
        .krate
        .items
        .iter()
        .filter(|item| {
            matches!(
                item,
                Item::Function(function)
                    if ctx.krate.symbols.get(function.name) == Some("format")
            )
        })
        .count();
    let parse_count = ctx
        .krate
        .items
        .iter()
        .filter(|item| {
            matches!(
                item,
                Item::Function(function)
                    if ctx.krate.symbols.get(function.name) == Some("parse")
            )
        })
        .count();

    ensure!(
        format_count == 1,
        "expected one static implementation, got {format_count}"
    );
    ensure!(
        parse_count == 1,
        "expected one instance implementation, got {parse_count}"
    );
    Ok(())
}

/// Async generator methods retain typed suspension points and must not require
/// a `Promise<T>` annotation.
#[test]
fn lowers_async_generator_class_method() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export class Values {
  async *items(): AsyncGenerator<number, void> {
    yield 1;
  }
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    ensure_eq!(module.items.len(), 1);
    let function = ctx
        .krate
        .items
        .iter()
        .find_map(|item| match item {
            Item::Function(function) if ctx.krate.symbols.get(function.name) == Some("items") => {
                Some(function)
            }
            _ => None,
        })
        .ok_or_else(|| "missing async generator class method".to_owned())?;
    let body = function_body(&ctx, function)?;
    ensure!(body.async_state_machine().is_some());
    ensure!(body.is_generator());
    ensure!(matches!(
        ctx.krate.types.get(function.return_ty),
        Some(Type::Generator { is_async: true, .. })
    ));
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::GeneratorYield { .. })),
        "yield should remain a resumable suspension point"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

/// Nested generator declarations retain suspension metadata independently of
/// the surrounding generator method.
#[test]
fn isolates_nested_generator_declaration_from_generator_method() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
export class Values {
  *items(): Generator<number> {
    function* inner(): Generator<number> {
      yield 2;
    }
    yield 1;
  }
}
"),
        &mut ctx,
    )?;
    let generator_bodies = ctx
        .krate
        .bodies
        .iter()
        .filter(|body| {
            body.is_generator()
                && body
                    .exprs
                    .iter()
                    .any(|expr| matches!(expr.kind, ExprKind::GeneratorYield { .. }))
        })
        .count();
    ensure_eq!(generator_bodies, 2);
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

/// A class is in its own lexical scope while its method bodies are evaluated,
/// including as the right-hand constructor of `instanceof`.
#[test]
fn lowers_instanceof_against_class_under_construction() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
export class ResultBox {
  isResultBox(value: unknown): boolean {
    return value instanceof ResultBox;
  }
}
"),
        &mut ctx,
    )?;

    ensure!(
        ctx.krate.bodies.iter().any(|body| body
            .exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::InstanceOf { .. }))),
        "self-referential instanceof should retain a nominal class check"
    );
    Ok(())
}

/// Builtin method recognizers must inspect the receiver before enforcing the
/// builtin arity; a user class may legitimately define the same method name.
#[test]
fn lowers_class_match_method_without_string_builtin_dispatch() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
export class ResultBox {
  match(ok: (value: number) => number, err: (value: string) => number): number {
    return ok(1);
  }
}

export function run(box: ResultBox): number {
  return box.match((value: number) => value, (_error: string) => 0);
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "run", "run(box: ResultBox) -> Float")?;
    ensure_signature(
        &ctx,
        "match",
        "match(this: ResultBox, ok: fn(Float) -> Float, err: fn(String) -> Float) -> Float",
    )?;
    ensure_signature(&ctx, "new", "new() -> ResultBox")?;
    ensure_no_exprs!(&ctx, RegexFind);
    ensure!(crate_has_method(&ctx, "match"), "no call of method `match`");
    Ok(())
}

/// A union of user classes remains outside String builtin dispatch even when
/// every arm exposes a compatible `.match(...)` method.
#[test]
fn lowers_union_class_match_method_without_string_builtin_dispatch() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
export class OkBox {
  match(ok: (value: number) => number, _err: (value: string) => number): number {
    return ok(1);
  }
}

export class ErrBox {
  match(_ok: (value: number) => number, err: (value: string) => number): number {
    return err('bad');
  }
}

export function run(box: OkBox | ErrBox): number {
  return box.match((value: number) => value, (_error: string) => 0);
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "run", "run(box: OkBox | ErrBox) -> Float")?;
    ensure_signature(
        &ctx,
        "match",
        "match(this: OkBox, ok: fn(Float) -> Float, _err: fn(String) -> Float) -> Float",
    )?;
    ensure_signature(&ctx, "new", "new() -> OkBox")?;
    ensure_no_exprs!(&ctx, RegexFind);
    ensure!(crate_has_method(&ctx, "match"), "no call of method `match`");
    Ok(())
}

/// Constructor, factory, field, and instance-method class receivers must all
/// bypass String builtin dispatch regardless of their expression shape.
#[test]
fn lowers_expression_class_match_methods_without_string_builtin_dispatch() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
export class ResultBox {
  match(ok: (value: number) => number, _err: (value: string) => number): number {
    return ok(1);
  }
}

export class Holder {
  result: ResultBox;
  constructor(result: ResultBox) {
    this.result = result;
  }
  getResult(): ResultBox {
    return this.result;
  }
}

export function makeResult(): ResultBox {
  return new ResultBox();
}

export function run(holder: Holder): number {
  const fromConstructor = new ResultBox().match(
    (value: number) => value,
    (_error: string) => 0,
  );
  const fromFactory = makeResult().match(
    (value: number) => value + fromConstructor,
    (_error: string) => 0,
  );
  const fromField = holder.result.match(
    (value: number) => value + fromFactory,
    (_error: string) => 0,
  );
  return holder.getResult().match(
    (value: number) => value + fromField,
    (_error: string) => 0,
  );
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "make_result", "make_result() -> ResultBox")?;
    ensure_signature(&ctx, "run", "run(holder: Holder) -> Float")?;
    ensure_signature(
        &ctx,
        "match",
        "match(this: ResultBox, ok: fn(Float) -> Float, _err: fn(String) -> Float) -> Float",
    )?;
    ensure_signature(&ctx, "new", "new() -> ResultBox")?;
    ensure_signature(&ctx, "get_result", "get_result(this: Holder) -> ResultBox")?;
    ensure_no_exprs!(&ctx, RegexFind);
    ensure!(crate_has_method(&ctx, "match"), "no call of method `match`");
    ensure!(
        crate_has_method(&ctx, "get_result"),
        "no call of method `get_result`"
    );
    Ok(())
}

/// The `Type::Class` arguments of the single field of the class named `name`.
///
/// The defaults tests below all assert the same thing — how many type arguments
/// a lowered reference ended up carrying — so the walk from crate to field type
/// is shared rather than repeated per test.
fn class_field_type_args(ctx: &HirCtx, name: &str) -> Result<Vec<smelt_hir::TypeId>, String> {
    let class = ctx
        .krate
        .items
        .iter()
        .find_map(|item| match item {
            Item::Class(class) if ctx.krate.symbols.get(class.name) == Some(name) => Some(class),
            _ => None,
        })
        .ok_or_else(|| format!("no class named `{name}` was lowered"))?;
    let field = class
        .fields
        .first()
        .ok_or_else(|| format!("class `{name}` has no field"))?;
    match ctx.krate.types.get(field.ty) {
        Some(Type::Class { args, .. }) => Ok(args.clone()),
        other => Err(format!("field type of `{name}` is not a class: {other:?}")),
    }
}

#[test]
fn class_reference_takes_trailing_type_parameter_defaults() -> Result<(), String> {
    // TypeScript lets a type reference omit TRAILING type arguments that the
    // declaration defaults, so `Slot<boolean>` against
    // `class Slot<T, U = string, V = number>` MEANS `Slot<boolean, string,
    // number>`. Interface and alias references already took their defaults;
    // a class reference kept whatever short list the source wrote, and the
    // resulting wrong-arity reference is unrepairable downstream.
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
class Slot<T, U = string, V = number> {
  first: T;
  second: U;
  third: V;
  constructor(first: T, second: U, third: V) {
    this.first = first;
    this.second = second;
    this.third = third;
  }
}

class Holder {
  slot: Slot<boolean>;
  constructor(slot: Slot<boolean>) {
    this.slot = slot;
  }
}
"),
        &mut ctx,
    )?;
    let args = class_field_type_args(&ctx, "Holder")?;
    ensure_eq!(args.len(), 3);
    ensure!(matches!(ctx.krate.types.get(args[0]), Some(Type::Bool)));
    ensure!(matches!(ctx.krate.types.get(args[1]), Some(Type::String)));
    ensure!(matches!(ctx.krate.types.get(args[2]), Some(Type::Float)));
    Ok(())
}

#[test]
fn class_reference_with_no_arguments_takes_every_default() -> Result<(), String> {
    // A declaration whose parameters are ALL defaulted may be referenced with no
    // argument list at all.
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
class Config<A = string, B = number> {
  key: A;
  value: B;
  constructor(key: A, value: B) {
    this.key = key;
    this.value = value;
  }
}

class Holder {
  config: Config;
  constructor(config: Config) {
    this.config = config;
  }
}
"),
        &mut ctx,
    )?;
    let args = class_field_type_args(&ctx, "Holder")?;
    ensure_eq!(args.len(), 2);
    ensure!(matches!(ctx.krate.types.get(args[0]), Some(Type::String)));
    ensure!(matches!(ctx.krate.types.get(args[1]), Some(Type::Float)));
    Ok(())
}

#[test]
fn later_type_parameter_default_sees_earlier_arguments() -> Result<(), String> {
    // A default is lowered in the declaration's OWN parameter scope, so it may
    // mention an earlier parameter of the same list: `Pair<boolean>` against
    // `class Pair<A, B = A[]>` means `Pair<boolean, boolean[]>`, which only
    // holds if the substitution map is built left to right and applied to each
    // default as it is taken.
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
class Pair<A, B = A[]> {
  head: A;
  rest: B;
  constructor(head: A, rest: B) {
    this.head = head;
    this.rest = rest;
  }
}

class Holder {
  pair: Pair<boolean>;
  constructor(pair: Pair<boolean>) {
    this.pair = pair;
  }
}
"),
        &mut ctx,
    )?;
    let args = class_field_type_args(&ctx, "Holder")?;
    ensure_eq!(args.len(), 2);
    ensure!(matches!(ctx.krate.types.get(args[0]), Some(Type::Bool)));
    let Some(Type::List(item)) = ctx.krate.types.get(args[1]).cloned() else {
        return Err(format!(
            "second argument is not a list: {:?}",
            ctx.krate.types.get(args[1])
        ));
    };
    ensure!(matches!(ctx.krate.types.get(item), Some(Type::Bool)));
    Ok(())
}

#[test]
fn class_reference_forward_to_a_later_declaration_takes_defaults() -> Result<(), String> {
    // TypeScript hoists class TYPES: a reference may name a class declared
    // LATER in the same file, and it still takes that declaration's defaults.
    // The declaration is not an HIR item when the reference is lowered, which is
    // why the defaults come from a prepass registry rather than from the crate.
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
class Holder {
  slot: Slot<boolean>;
  constructor(slot: Slot<boolean>) {
    this.slot = slot;
  }
}

class Slot<T, U = string, V = number> {
  first: T;
  second: U;
  third: V;
  constructor(first: T, second: U, third: V) {
    this.first = first;
    this.second = second;
    this.third = third;
  }
}
"),
        &mut ctx,
    )?;
    let args = class_field_type_args(&ctx, "Holder")?;
    ensure_eq!(args.len(), 3);
    ensure!(matches!(ctx.krate.types.get(args[1]), Some(Type::String)));
    ensure!(matches!(ctx.krate.types.get(args[2]), Some(Type::Float)));
    Ok(())
}

#[test]
fn class_reference_without_defaults_invents_no_arguments() -> Result<(), String> {
    // The rule is DEFAULTS, not padding. A parameter with no default cannot be
    // omitted in TypeScript, and where inference is what supplies it there is no
    // declaration-side answer to take — so a short list stays short rather than
    // being filled with a parameter name the referring item never declared.
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
class Slot<T, U> {
  first: T;
  second: U;
  constructor(first: T, second: U) {
    this.first = first;
    this.second = second;
  }
}

class Holder {
  slot: Slot<boolean>;
  constructor(slot: Slot<boolean>) {
    this.slot = slot;
  }
}
"),
        &mut ctx,
    )?;
    let args = class_field_type_args(&ctx, "Holder")?;
    ensure_eq!(args.len(), 1);
    Ok(())
}

#[test]
fn heritage_clause_takes_base_type_parameter_defaults() -> Result<(), String> {
    // A heritage clause is a type reference and obeys the same rule: `extends
    // Slot<boolean>` against `class Slot<T, U = string, V = number>` records
    // three base arguments, not one. This matters beyond arity — a subclass is
    // flattened against `base_args`, so a missing argument leaves the base's own
    // parameter name standing in an inherited member's signature.
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
class Slot<T, U = string, V = number> {
  first: T;
  second: U;
  third: V;
  constructor(first: T, second: U, third: V) {
    this.first = first;
    this.second = second;
    this.third = third;
  }
}

class TaggedSlot extends Slot<boolean> {
  tag: string;
  constructor(first: boolean, second: string, third: number, tag: string) {
    super(first, second, third);
    this.tag = tag;
  }
}
"),
        &mut ctx,
    )?;
    let class = ctx
        .krate
        .items
        .iter()
        .find_map(|item| match item {
            Item::Class(class) if ctx.krate.symbols.get(class.name) == Some("TaggedSlot") => {
                Some(class)
            }
            _ => None,
        })
        .ok_or("no class named `TaggedSlot` was lowered")?;
    ensure_eq!(class.base_args.len(), 3);
    ensure!(matches!(
        ctx.krate.types.get(class.base_args[1]),
        Some(Type::String)
    ));
    ensure!(matches!(
        ctx.krate.types.get(class.base_args[2]),
        Some(Type::Float)
    ));
    Ok(())
}

#[test]
fn class_reference_takes_defaults_from_a_module_lowered_later() -> Result<(), String> {
    // The crate-wide half of the rule. A dependency cycle through a barrel file
    // routinely lowers a CONSUMER before the module that declares the class it
    // references, so "the class is already an `Item::Class`" is not a condition
    // the defaults rule can depend on. The crate-wide predeclaration pass
    // records every class's type parameters before any body is lowered; here the
    // consumer is lowered FIRST and still takes the defaults.
    let mut ctx = HirCtx::new();
    let declaring = ts!(r"
export class Slot<T, U = string, V = number> {
  first: T;
  second: U;
  third: V;
  constructor(first: T, second: U, third: V) {
    this.first = first;
    this.second = second;
    this.third = third;
  }
}
");
    let consuming = ts!(r"
export class Holder {
  slot: Slot<boolean>;
  constructor(slot: Slot<boolean>) {
    this.slot = slot;
  }
}
");
    predeclare_type_declarations_with_path(declaring, FileId(0), "/src/slot.ts", &mut ctx)
        .map_err(|errors| format!("predeclaration failed: {errors:?}"))?;
    predeclare_type_declarations_with_path(consuming, FileId(1), "/src/holder.ts", &mut ctx)
        .map_err(|errors| format!("predeclaration failed: {errors:?}"))?;
    lower_path_ok(consuming, "/src/holder.ts", &mut ctx)?;
    let args = class_field_type_args(&ctx, "Holder")?;
    ensure_eq!(args.len(), 3);
    ensure!(matches!(ctx.krate.types.get(args[0]), Some(Type::Bool)));
    ensure!(matches!(ctx.krate.types.get(args[1]), Some(Type::String)));
    ensure!(matches!(ctx.krate.types.get(args[2]), Some(Type::Float)));
    Ok(())
}

#[test]
fn user_class_methods_named_like_array_methods_are_not_array_builtins() -> Result<(), String> {
    // The builtin call registry claims callees by member NAME (`reduce`,
    // `map`, `push`, `join`, ...). A receiver whose own type declares that
    // method owns the call: `bag.reduce(cb, 0)` on a user class is the class's
    // method, and used to lower as `Array.prototype.reduce` over a
    // `List<Unknown>` assertion of the instance. The arrow argument is also
    // contextually typed by the method's declared callback parameter.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
class Bag {
  items: number[] = [1, 2];
  reduce(cb: (acc: number, x: number) => number, init: number): number {
    return cb(init, this.items.length);
  }
  map(label: string): string { return label; }
  push(a: string, b: string): number { return 1; }
  join(n: number): string { return 'j' + n; }
  total(): number { return this.reduce((a, b) => a + b, 0); }
}
class Holder { bag: Bag = new Bag(); }
function make(): Bag { return new Bag(); }
const bag = new Bag();
const holder = new Holder();
function viaGlobal(): string { return bag.join(3); }
console.log(bag.reduce((a, x) => a + x, 0), bag.map('m'), bag.push('a', 'b'));
console.log(holder.bag.join(1), make().join(2), viaGlobal());
"),
        &mut ctx,
    )?;
    let output = smelt_hir::format_compact(&ctx.krate, &[("sample.ts".to_owned(), module_id)]);
    ensure!(
        !output.contains("List<Unknown>"),
        "a user-class receiver was asserted to a list:\n{output}"
    );
    for call in [".reduce(", ".map(", ".push(", ".join("] {
        ensure!(
            output.contains(call),
            "expected a `{call}` method call in:\n{output}"
        );
    }
    ensure!(
        !output.contains("fn(Unknown, Unknown) -> Float"),
        "the reduce callback lost its contextual type:\n{output}"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn typed_record_spread_into_an_erased_record_keeps_its_source() -> Result<(), String> {
    // `flag ? {} : { ...rec }` gives the spread an erased record type. The
    // `Record<string, string>` source used to be rejected there and REPLACED
    // by an empty record, silently dropping every copied property (Hono's
    // trie-router lost a parent node's path params). An erased record holds
    // any value, so the source itself is merged.
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
export function copy(flag: boolean, rec: Record<string, string>): number {
  const params = flag ? {} : { ...rec };
  params['k'] = 'v';
  return Object.keys(params).length;
}
"),
        &mut ctx,
    )?;
    let merges_the_parameter = ctx.krate.bodies.iter().any(|body| {
        body.exprs.iter().any(|expr| {
            let ExprKind::DictAssign { sources, .. } = &expr.kind else {
                return false;
            };
            sources.iter().any(|source| {
                usize::try_from(source.0)
                    .ok()
                    .and_then(|index| body.exprs.get(index))
                    .is_some_and(|source| matches!(source.kind, ExprKind::Local(_)))
            })
        })
    });
    ensure!(
        merges_the_parameter,
        "the spread must merge `rec` itself, not an empty record"
    );
    Ok(())
}

/// A class expression's name is bound inside its own body only, so a later
/// module's `File` is the host class, not another file's override class.
#[test]
fn class_expression_name_does_not_reach_another_module() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
const original = globalThis.File;
globalThis.File = class File extends Blob {
  label(): string { return 'override'; }
};
"),
        &mut ctx,
    )?;
    lower_ok(
        ts!("export function pick(x: File): File { return x; }"),
        &mut ctx,
    )?;
    let pick = ctx
        .krate
        .items
        .iter()
        .find_map(|item| match item {
            Item::Function(function)
                if ctx
                    .krate
                    .symbols
                    .get(function.name)
                    .is_some_and(|name| name.ends_with("pick")) =>
            {
                Some(function)
            }
            _ => None,
        })
        .ok_or("pick was not lowered")?;
    let Some(Type::Class { name, .. }) = ctx.krate.types.get(pick.return_ty) else {
        return Err("pick does not return a class".to_owned());
    };
    ensure!(ctx.krate.symbols.get(*name) == Some("File"));
    Ok(())
}
