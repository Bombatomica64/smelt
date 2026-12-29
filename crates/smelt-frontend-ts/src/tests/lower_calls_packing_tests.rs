//! TypeScript lowering regression tests for calls, argument packing, object builtins,
//! and callable shapes.

use super::*;

#[test]
fn lowers_imported_unknown_calls_inside_unannotated_block_arrow() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
declare const importDefault: (file: string) => unknown;

const loadJsFile = (file: string) => {
  try {
    const jsModule = importDefault(file);
    return jsModule;
  } catch (error) {
    return {};
  }
};
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, ClosureCall);
    ensure!(
        crate_has_field(&ctx, "import_default"),
        "no read of field `import_default`"
    );
    Ok(())
}

#[test]
fn infers_async_arrow_const_return_from_erased_contextual_type() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
type Middleware = unknown;

async function load(): Promise<string> {
  return "ok";
}

export const middleware: Middleware = async (ctx, next) => {
  try {
    return await next();
  } catch (error) {
    return await load();
  }
};
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "load", "async load() -> Future<String>")?;
    ensure_signature(
        &ctx,
        "middleware",
        "async middleware(ctx: Unknown, next: Unknown) -> Future<Unknown>",
    )?;
    ensure_exprs!(&ctx, Await);
    Ok(())
}

#[test]
fn lowers_await_expression_call_argument() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
function assoc(key: string, value: string, target: unknown): unknown {
  return target;
}

async function getDefaultLocale(): Promise<string> {
  return "en";
}

export const addLocale = async (params: unknown) => {
  return assoc("locale", await getDefaultLocale(), params);
};
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    let errors = smelt_hir::validate(&ctx.krate);
    ensure!(errors.is_empty(), "validation errors: {errors:?}");
    ensure_signature(
        &ctx,
        "assoc",
        "assoc(key: String, value: String, target: Unknown) -> Unknown",
    )?;
    ensure_signature(
        &ctx,
        "get_default_locale",
        "async get_default_locale() -> Future<String>",
    )?;
    ensure!(
        crate_has_expr(&ctx, |kind| matches!(kind, ExprKind::Await { .. })),
        "the awaited argument must lower to an await"
    );
    Ok(())
}

#[test]
fn lowers_imported_iteratee_alias_local_as_find_index_callback() -> Result<(), String> {
    // A parameter typed with an *imported* union alias (`ListIterateeCustom`,
    // whose definition is not present in this lowering unit) surfaces as an
    // opaque `Type::Class` reference. Passing that named local straight to an
    // array method — `arr.findIndex(doesMatch)` — must still lower: the value is
    // callable at runtime (the union's function arm), so it is treated as an
    // erased callable surface, matching how the whole-crate build lowers the
    // resolved union. Before this fix the callback dispatch rejected the local
    // with "array callback local callback `doesMatch` is not defined".
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
import type { ListIterateeCustom } from "./iteratee";

export function findIndex<T>(
  arr: T[],
  doesMatch: ListIterateeCustom<T, boolean>
): number {
  return arr.findIndex(doesMatch);
}
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "find_index",
        "find_index<T>(arr: List<T>, does_match: ListIterateeCustom<T, Bool>) -> Float",
    )?;
    ensure_exprs!(&ctx, ListCallback);
    Ok(())
}

#[test]
fn resolves_namespace_qualified_type_aliases() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
declare namespace Custom {
  export type Id = string;
}

function accept(id: Custom.Id): Custom.Id {
  return id;
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let function = module
        .items
        .iter()
        .find_map(|item| match &ctx.krate.items[item.0 as usize] {
            Item::Function(function) if ctx.krate.symbols.get(function.name) == Some("accept") => {
                Some(function)
            }
            _ => None,
        })
        .ok_or_else(|| "expected accept function".to_owned())?;
    let ty = ctx
        .krate
        .types
        .get(function.params[0].ty)
        .ok_or_else(|| "expected parameter type".to_owned())?;
    ensure!(
        matches!(ty, Type::String),
        "expected Custom.Id to resolve to string, got {ty:?}"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn resolves_imported_namespace_alias_members() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_path_ok(
        ts!(r"
export namespace Types {
  export type Id = string;
}
"),
        "types.ts",
        &mut ctx,
    )?;
    let module_id = lower_path_ok(
        ts!(r#"
import type { Types as LocalTypes } from "./types";

const seen = new Map<string, number>();

export function hasSeen(id: LocalTypes.Id): boolean {
  return seen.has(id);
}
"#),
        "consumer.ts",
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "has_seen", "has_seen(id: String) -> Bool")?;
    Ok(())
}

#[test]
fn resolves_namespace_reexport_alias_members() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_path_ok(
        ts!(r"
export type Id = string;
"),
        "ids.ts",
        &mut ctx,
    )?;
    lower_path_ok(
        ts!(r#"
export type * as Ids from "./ids";
"#),
        "index.ts",
        &mut ctx,
    )?;
    let module_id = lower_path_ok(
        ts!(r#"
import type { Ids } from "./index";

const seen = new Map<string, number>();

export function hasSeen(id: Ids.Id): boolean {
  return seen.has(id);
}
"#),
        "consumer.ts",
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "has_seen", "has_seen(id: String) -> Bool")?;
    Ok(())
}

#[test]
fn lowers_extract_utility_to_extracted_surface() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
type RegistryKey<TRegistry extends object, TIndexType extends string> = Extract<
  keyof TRegistry,
  TIndexType
>;

type Id = RegistryKey<Record<string, unknown>, string>;

const seen = new Map<string, number>();

export function hasSeen(id: Id): boolean {
  return seen.has(id);
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "has_seen", "has_seen(id: String) -> Bool")?;
    ensure_exprs!(&ctx, DictContainsKey);
    Ok(())
}

#[test]
fn lowers_static_string_padding_utility_calls() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
import * as stringUtils from "string-utils";

export function pad(value: string): string {
  return stringUtils.padEnd(value.slice(1), 3, "0");
}
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(
        ctx.krate
            .bodies
            .iter()
            .flat_map(|body| body.exprs.iter())
            .any(|expr| matches!(
                expr.kind,
                ExprKind::StringPad {
                    op: StringPadOp::End,
                    ..
                }
            )),
        "expected static padEnd utility to lower to StringPad"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_forward_module_global_callable_calls() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
type Env = typeof envFn;

function envFn(key: string, defaultValue?: string): string | undefined {
  return defaultValue;
}

export function oneOf(key: string, defaultValue?: string): string | undefined {
  return env(key, defaultValue);
}

const env: Env = Object.assign(envFn, {});
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "env_fn",
        "env_fn(key: String, default_value: Optional<String>) -> Optional<String>",
    )?;
    ensure_signature(
        &ctx,
        "one_of",
        "one_of(key: String, default_value: Optional<String>) -> Optional<String>",
    )?;
    ensure_exprs!(&ctx, ClosureCall, DictAssign);
    Ok(())
}

#[test]
fn resolves_type_namespace_import_members() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_path_ok(
        ts!(r"
export type Id = string;
"),
        "ids.ts",
        &mut ctx,
    )?;
    let module_id = lower_path_ok(
        ts!(r#"
import type * as Ids from "./ids";

const seen = new Map<string, number>();

export function hasSeen(id: Ids.Id): boolean {
  return seen.has(id);
}
"#),
        "consumer.ts",
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "has_seen", "has_seen(id: String) -> Bool")?;
    Ok(())
}

#[test]
fn resolves_nested_namespace_import_and_reexport_aliases() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_path_ok(
        ts!(r"
export type Keys<TRegistry extends object, TIndexType extends string> = Extract<
  keyof TRegistry,
  TIndexType
>;
"),
        "registry.ts",
        &mut ctx,
    )?;
    lower_path_ok(
        ts!(r#"
export type * as Registry from "./registry";
"#),
        "internal.ts",
        &mut ctx,
    )?;
    lower_path_ok(
        ts!(r#"
import type * as Internal from "./internal";

export type ContentType = Internal.Registry.Keys<Record<string, unknown>, string>;
"#),
        "uid.ts",
        &mut ctx,
    )?;
    lower_path_ok(
        ts!(r#"
export type * as UID from "./uid";
"#),
        "index.ts",
        &mut ctx,
    )?;
    let module_id = lower_path_ok(
        ts!(r#"
import type { UID } from "./index";

const seen = new Map<string, number>();

export function hasSeen(id: UID.ContentType): boolean {
  return seen.has(id);
}
"#),
        "consumer.ts",
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "has_seen", "has_seen(id: String) -> Bool")?;
    Ok(())
}

#[test]
fn lowers_string_cast_for_erased_id_field() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
type Entry<T> = T;

function key<T>(entry: Entry<T>): string {
  return String(entry.id);
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "key", "key<T>(entry: T) -> String")?;
    ensure_exprs!(&ctx, PrimitiveCast);
    ensure!(crate_has_field(&ctx, "id"), "no read of field `id`");
    Ok(())
}

#[test]
fn lowers_id_field_on_erased_generic_input() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
type Input<T> = T;

function update<T>(value: Input<T>) {
  if ("id" in value && typeof value.id !== "undefined") {
    return { id: value.id };
  }
  return null;
}
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, DictContainsKey, UnknownIs);
    ensure!(crate_has_field(&ctx, "id"), "no read of field `id`");
    Ok(())
}

#[test]
fn lowers_object_assign_status_onto_error_object() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
function mark(): Error {
  const err = new Error("bad");
  Object.assign(err, { status: 400 });
  return err;
}
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "mark", "mark() -> Error")?;
    ensure_exprs!(&ctx, DictAssign);
    Ok(())
}

#[test]
fn lowers_callback_member_assignment_as_erased_side_effect() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
type Relation = { id: number; position?: { before?: number } };

function build(ids: number[], position: { before?: number }): Relation[] {
  return ids.map((id) => {
    const relation = { id } as Relation;
    if (position.before) {
      relation.position = position;
    }
    return relation;
  });
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "build",
        "build(ids: List<Float>, position: SmeltRecorde3ca72a396af5b0f) -> List<Relation>",
    )?;
    ensure_exprs!(&ctx, ListCallback);
    ensure!(
        crate_has_field(&ctx, "position"),
        "no read of field `position`"
    );
    Ok(())
}

#[test]
fn lowers_callback_object_literal_with_computed_key() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function update(relations: Record<string, unknown>[], column: string, newId: number) {
  return relations.map((relation) => {
    return { ...relation, [column]: newId };
  });
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, ListCallback, DictAssign);
    Ok(())
}

#[test]
fn lowers_callback_array_literal_with_mixed_item_types() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function pairs(entries: Record<string, unknown>[]) {
  return entries.map((entry: any) => [`${entry.document_id}_${entry.locale}`, entry.id]);
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, ListCallback, ListLit);
    ensure!(
        crate_has_field(&ctx, "document_id"),
        "no read of field `document_id`"
    );
    Ok(())
}

#[test]
fn lowers_callback_dynamic_access_with_erased_key() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function pick(rows: Record<string, unknown>[], column: unknown) {
  return rows.map((row) => row[column as string]);
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, ListCallback, Index, UnknownCast);
    Ok(())
}

#[test]
fn lowers_object_entries_reduce_tuple_member_access() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
type Attribute = { type: string; target?: string };

function populate(model: { attributes: Record<string, Attribute> }) {
  const attributes = Object.entries(model.attributes);
  return attributes.reduce((acc: any, [attributeName, attribute]) => {
    switch (attribute.type) {
      case "relation":
        acc[attributeName] = { select: attribute.target };
        break;
      default:
        break;
    }
    return acc;
  }, {});
}
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, ListReduce, TupleIndex, DictProjection, Index);
    Ok(())
}

#[test]
fn lowers_reduce_on_optional_array_fallback_tuple() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
type Attribute = { components?: string[] };

function collect(attribute: Attribute) {
  return (attribute.components || []).reduce((acc: any, componentUID: string) => {
    acc[componentUID] = true;
    return acc;
  }, {});
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, ListReduce, OptionalCoalesce);
    Ok(())
}

#[test]
fn lowers_includes_with_union_argument_against_literal_list() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
const EVENTS = {
  ENTRY_DELETE: "entry.delete",
  ENTRY_UNPUBLISH: "entry.unpublish",
};

type EventName = "entry.create" | "entry.delete" | "entry.unpublish";

function shouldPopulate(eventName: EventName): boolean {
  return ![EVENTS.ENTRY_DELETE, EVENTS.ENTRY_UNPUBLISH].includes(eventName);
}
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "should_populate",
        "should_populate(event_name: String) -> Bool",
    )?;
    ensure_exprs!(&ctx, ListContains);
    ensure_no_exprs!(&ctx, StringContains);
    Ok(())
}

#[test]
fn lowers_node_process_env_surface() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
const envPath = process.env.ENV_PATH;
const mode = process.env.NODE_ENV || "development";
const interactive = process.stdout.isTTY;
const resolved = require.resolve("pkg");
"#),
        &mut ctx,
    )?;
    module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

/// A `require` whose module Smelt does not have is never an empty object.
#[test]
fn a_require_of_what_is_not_in_the_crate_is_refused() -> Result<(), String> {
    for (source, reason) in [
        (
            ts!(r#"const pkg = require("./package.json"); console.log(pkg.version);"#),
            "`require(..)` of `./package.json`",
        ),
        (
            ts!(r"function load(name: string): unknown { return require(name); }"),
            "`require(..)` of a specifier that is not a literal",
        ),
    ] {
        let mut ctx = HirCtx::new();
        let errors = lowering_errors(source, &mut ctx)?;
        ensure!(
            errors.iter().any(|error| error.message.contains(reason)),
            "{source}: {errors:?}"
        );
    }
    Ok(())
}

#[test]
fn lowers_unknown_namespace_import_member_calls_as_opaque() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
import * as z from "zod/v4";

const schema = z.record({}, {});
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, DictLit);
    ensure!(crate_has_local(&ctx, "schema"), "no local named `schema`");
    Ok(())
}

#[test]
fn lowers_unknown_namespace_import_member_reads_as_opaque() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
import * as z from "zod/v4";

const registry = z.globalRegistry;
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure!(
        crate_has_local(&ctx, "registry"),
        "no local named `registry`"
    );
    Ok(())
}

#[test]
fn lowers_exported_const_assertion_array_values() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
export const BOOLEAN_LITERAL_VALUES = ["t", "1", "true", "f", "0", "false"] as const;
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, ListLit);
    Ok(())
}

#[test]
fn lowers_void_block_arrow_const_without_return_annotation() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export const safeGlobalRegistrySet = (value: string) => {
  console.log(value);
};
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "safe_global_registry_set",
        "safe_global_registry_set(value: String) -> None",
    )?;
    ensure_exprs!(&ctx, Call);
    Ok(())
}

#[test]
fn lowers_string_affix_on_opaque_class_like_values() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
type SchemaUid = string & { readonly __brand: unique symbol };

function builtin(id: SchemaUid): boolean {
  return id.startsWith("plugin::") || id.startsWith("admin");
}
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "builtin", "builtin(id: SchemaUid) -> Bool")?;
    ensure_exprs!(&ctx, StringAffix);
    Ok(())
}

#[test]
fn lowers_object_keys_on_erased_optional_chain_fallback() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
const schema: unknown = {};
const fieldCount = Object.keys((schema as any)?._def?.shape || {}).length || 0;
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, DictProjection, OptionalField, UnknownCast, Len);
    Ok(())
}

#[test]
fn lowers_instanceof_against_namespace_import_constructor_as_opaque_false() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
import * as z from "zod/v4";

function maybeArray(schema: unknown): boolean {
  return schema instanceof z.ZodArray;
}
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "maybe_array", "maybe_array(schema: Unknown) -> Bool")?;
    ensure!(
        crate_has_expr(&ctx, |kind| matches!(
            kind,
            ExprKind::Literal(Literal::Bool(false))
        )),
        "no literal false"
    );
    Ok(())
}

#[test]
fn lowers_url_constructor_with_unknown_string_source() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
const adminAbsoluteUrl: unknown = {};
const sameOrigin = new URL(adminAbsoluteUrl).origin === new URL(adminAbsoluteUrl).origin;
"),
        &mut ctx,
    )?;
    let lowered_module = module(&ctx, module_id)?;
    let body = module_body(&ctx, lowered_module)?;
    // The source is cast to the string the constructor parses, and the
    // `origin` read is a component read on the constructed `URL`.
    ensure!(
        body.exprs.iter().any(|expr| matches!(
            expr.kind,
            ExprKind::UrlOp {
                op: smelt_hir::UrlOp::Get(smelt_hir::UrlField::Origin),
                ..
            }
        )),
        "expected URL fields to lower with an unknown string-compatible source",
    );
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::UrlNew { .. })),
        "expected the constructor to build a URL value",
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

/// Every `URLSearchParams` constructor spelling lowers to the modeled type.
///
/// This test used to assert the opposite: that each constructor produced an
/// erased record whose only field was `size`. That record held no parameters, so
/// `params.get(..)` answered `undefined` and `toString()` was unavailable. The
/// constructor is now the concrete modeled class (see
/// `tests/fetch_types_tests.rs` for its types and
/// `smelt-codegen-rust/tests/runtime_tiers/fetch_types_runtime.rs` for its semantics), and
/// what this test keeps is the coverage of the four initializer spellings.
#[test]
fn lowers_url_search_params_constructor_size() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r#"
const empty = new URLSearchParams();
const emptyText = new URLSearchParams("");
const emptyQuery = new URLSearchParams("?");
const text = new URLSearchParams("hello");
const object = new URLSearchParams({ hello: "world" });
"#),
        &mut ctx,
    )?;
    let constructed = ctx
        .krate
        .bodies
        .iter()
        .flat_map(|body| body.exprs.iter())
        .filter(|expr| matches!(&expr.kind, ExprKind::UrlSearchParamsNew { .. }))
        .count();
    ensure!(
        constructed == 5,
        "expected every URLSearchParams constructor to lower to the modeled type, got {constructed}"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_primitive_object_spread_sources_as_empty_records() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
const enabled = false;
const value = { id: "1", ...enabled };
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let _body = module_body(&ctx, module)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, DictAssign, DictLit);
    Ok(())
}

#[test]
fn lowers_temporal_global_as_opaque_unknown_surface() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function zone(): unknown {
  return Temporal.Instant.fromEpochMilliseconds(0).toZonedDateTimeISO(
    Temporal.Now.timeZoneId(),
  );
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "zone", "zone() -> Unknown")?;
    ensure_exprs!(&ctx, BindThis);
    ensure!(
        crate_has_field(&ctx, "from_epoch_milliseconds"),
        "no read of field `from_epoch_milliseconds`"
    );
    ensure!(
        crate_has_field(&ctx, "to_zoned_date_time_iso"),
        "no read of field `to_zoned_date_time_iso`"
    );
    Ok(())
}

#[test]
fn skips_vitest_mock_dynamic_import_registration() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
import { vi } from "vitest";

vi.mock(import("./index.ts"), () => ({ add: 1 }));
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_no_exprs!(&ctx, Closure, ClosureCall, Await);
    Ok(())
}

/// A module the crate does not have cannot be evaluated: the build says so
/// instead of leaving the statement out.
#[test]
fn rejects_an_import_call_of_a_module_outside_the_crate() -> Result<(), String> {
    let errors = lowering_errors(ts!(r#"await import("./missing.ts");"#), &mut HirCtx::new())?;
    ensure!(
        errors
            .iter()
            .any(|error| error.message.contains("is not in the crate")),
        "{errors:?}"
    );
    Ok(())
}

#[test]
fn lowers_array_shift_method() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
let values: string[] = ["a", "b"];
values.shift();
const item = values.shift();
"#),
        &mut ctx,
    )?;
    let module_ref = module(&ctx, module_id)?;
    let body = module_body(&ctx, module_ref)?;
    let shifts = body
        .exprs
        .iter()
        .filter(|expr| matches!(expr.kind, ExprKind::ListShift { .. }))
        .count();
    ensure_eq!(shifts, 2);
    Ok(())
}

#[test]
fn rejects_unsupported_array_push_forms() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let wrong_type = lowering_errors(
        ts!(r#"
let values: number[] = [1, 2];
values.push("x");
"#),
        &mut ctx,
    )?;
    assert_unsupported_ts(&wrong_type, "argument must match")?;

    // Multiple homogeneous items are now supported and lower cleanly (the old
    // "exactly one item argument" restriction was lifted by multi-arg push).
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
let values: number[] = [1, 2];
values.push(3, 4);
"),
        &mut ctx,
    )?;
    Ok(())
}

#[test]
fn rejects_unsupported_array_unshift_forms() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let wrong_type = lowering_errors(
        ts!(r#"
let values: number[] = [1, 2];
values.unshift("x");
"#),
        &mut ctx,
    )?;
    assert_unsupported_ts(&wrong_type, "arguments must match")
}

#[test]
fn unshift_takes_any_array_receiver() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function values(): number[] { return [1, 2]; }
values().unshift(0, ...[3]);
"),
        &mut ctx,
    )?;
    let body = module_body(&ctx, module(&ctx, module_id)?)?;
    let unshifts = body
        .exprs
        .iter()
        .filter_map(|expr| match &expr.kind {
            ExprKind::ListUnshift { items, .. } => {
                Some(items.iter().map(|item| item.spread).collect::<Vec<_>>())
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    ensure_eq!(unshifts, [[false, true]]);
    Ok(())
}

#[test]
fn rejects_unsupported_array_pop_forms() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let errors = lowering_errors(
        ts!(r"
let values: number[] = [1, 2];
values.pop(0);
"),
        &mut ctx,
    )?;
    assert_unsupported_ts(&errors, "requires no arguments")
}

#[test]
fn rejects_unsupported_array_shift_forms() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let errors = lowering_errors(
        ts!(r"
let values: number[] = [1, 2];
values.shift(0);
"),
        &mut ctx,
    )?;
    assert_unsupported_ts(&errors, "requires no arguments")
}

#[test]
fn rejects_unsupported_slice_argument_forms() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let too_many = lowering_errors(
        ts!(r"
const values: number[] = [1, 2, 3];
const bad = values.slice(0, 1, 2);
"),
        &mut ctx,
    )?;
    assert_unsupported_ts(&too_many, "omitted, start, and end arguments")
}

#[test]
fn lowers_array_is_array_call() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
const values: number[] = [1, 2, 3];
const yes = Array.isArray(values);
const no = Array.isArray(1);
"),
        &mut ctx,
    )?;
    let module_ref = module(&ctx, module_id)?;
    let body = module_body(&ctx, module_ref)?;

    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::Literal(Literal::Bool(true))))
    );
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::Literal(Literal::Bool(false))))
    );
    Ok(())
}

/// Return whether any body in the crate holds a runtime array probe.
fn any_array_probe(ctx: &HirCtx) -> bool {
    crate_has_expr(ctx, |kind| {
        matches!(
            kind,
            ExprKind::UnknownIs {
                kind: smelt_hir::UnknownKind::Array,
                ..
            }
        )
    })
}

/// Return whether any body in the crate holds the folded boolean `value`.
fn any_bool_literal(ctx: &HirCtx, value: bool) -> bool {
    crate_has_expr(
        ctx,
        |kind| matches!(kind, ExprKind::Literal(Literal::Bool(found)) if *found == value),
    )
}

#[test]
fn array_is_array_on_optional_operand_keeps_the_runtime_probe() -> Result<(), String> {
    // `Array.isArray(value)` over an OPTIONAL erased parameter is a genuine
    // runtime question: `Option<SmeltUnknown>` can hold `SmeltUnknown::Array`.
    // The fold used to test the operand type against `Unknown | TypeParam |
    // Union` only, so `value?: any` — the signature of es-toolkit's `isArray`,
    // and therefore of the array branch of `toCamelCaseKeys`/`toSnakeCaseKeys`
    // — fell through to the concrete case and lowered the whole body to the
    // constant `false`, leaving the array branch dead.
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
export function isArrayValue(value?: any): boolean {
  return Array.isArray(value);
}
"),
        &mut ctx,
    )?;
    ensure!(any_array_probe(&ctx));
    ensure!(!any_bool_literal(&ctx, false));
    Ok(())
}

#[test]
fn array_is_array_over_a_union_folds_only_when_every_arm_agrees() -> Result<(), String> {
    // A union operand settles the question only when all arms give the same
    // answer. `number | string[]` does not — the array arm is exactly why the
    // test was written — so it keeps the runtime probe, while `number | string`
    // has no array arm at all and folds to `false`.
    let mut probe_ctx = HirCtx::new();
    lower_ok(
        ts!(r"
export function maybeArray(value: number | string[]): boolean {
  return Array.isArray(value);
}
"),
        &mut probe_ctx,
    )?;
    ensure!(any_array_probe(&probe_ctx));

    let mut fold_ctx = HirCtx::new();
    lower_ok(
        ts!(r"
export function neverArray(value: number | string): boolean {
  return Array.isArray(value);
}
"),
        &mut fold_ctx,
    )?;
    ensure!(!any_array_probe(&fold_ctx));
    ensure!(any_bool_literal(&fold_ctx, false));
    Ok(())
}

#[test]
fn array_is_array_over_a_known_array_still_folds_true() -> Result<(), String> {
    // The fold is right whenever the static type genuinely settles the answer:
    // a list-typed operand IS an array, so no runtime probe is emitted.
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
export function known(values: number[]): boolean {
  return Array.isArray(values);
}
"),
        &mut ctx,
    )?;
    ensure!(!any_array_probe(&ctx));
    ensure!(any_bool_literal(&ctx, true));
    Ok(())
}

#[test]
fn arrow_callback_typeof_over_a_union_keeps_the_runtime_probe() -> Result<(), String> {
    // `typeof value === 'string'` inside an arrow lowered through the CALLBACK
    // path, which folded every non-`unknown` operand with
    // `type_matches_typeof` — a "could ANY runtime variant match?" predicate.
    // Over `number | string` that answered `true`, so the predicate body became
    // the constant `true` (this is why `omitBy`/`pickBy` kept every property).
    // The named-function spelling of the same expression was always correct
    // because the statement path uses `static_typeof_match`, which reports
    // `None` when the arms disagree. Both spellings must now probe at runtime.
    for source in [
        ts!(r"
export function omitBy(values: Array<number | string>, shouldOmit: (value: number | string) => boolean): number {
  return values.filter(item => shouldOmit(item)).length;
}
export function run(values: Array<number | string>): number {
  const isString = (value: number | string) => typeof value === 'string';
  return omitBy(values, isString);
}
"),
        ts!(r"
export function isString(value: number | string): boolean {
  return typeof value === 'string';
}
"),
    ] {
        let mut ctx = HirCtx::new();
        lower_ok(source, &mut ctx)?;
        ensure!(crate_has_expr(&ctx, |kind| matches!(
            kind,
            ExprKind::UnknownIs {
                kind: smelt_hir::UnknownKind::String,
                ..
            }
        )));
        ensure!(!any_bool_literal(&ctx, true));
    }
    Ok(())
}

#[test]
fn arrow_callback_typeof_still_folds_when_the_operand_type_settles_it() -> Result<(), String> {
    // The fold stays where the static type answers the question outright: a
    // `string` parameter always satisfies `typeof value === 'string'`.
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
export function omitBy(values: string[], shouldOmit: (value: string) => boolean): number {
  return values.filter(item => shouldOmit(item)).length;
}
export function run(values: string[]): number {
  const isString = (value: string) => typeof value === 'string';
  return omitBy(values, isString);
}
"),
        &mut ctx,
    )?;
    ensure!(!crate_has_expr(&ctx, |kind| matches!(
        kind,
        ExprKind::UnknownIs {
            kind: smelt_hir::UnknownKind::String,
            ..
        }
    )));
    ensure!(any_bool_literal(&ctx, true));
    Ok(())
}

#[test]
fn lowers_math_sqrt_pow_sign() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
const value = 4;
const root = Math.sqrt(value);
const cubeRoot = Math.cbrt(value);
const signed = Math.sign(value);
const sine = Math.sin(value);
const cosine = Math.cos(value);
const tangent = Math.tan(value);
const arcsine = Math.asin(value);
const arccosine = Math.acos(value);
const arctangent = Math.atan(value);
const arctangentTwo = Math.atan2(value, 2);
const logged = Math.log(value);
const logTen = Math.log10(value);
const logTwo = Math.log2(value);
const exponent = Math.exp(value);
const raised = Math.pow(value, 2);
const raisedOperator = 1000 ** value;
const distance = Math.hypot(value, 3);
const sample = Math.random();
"),
        &mut ctx,
    )?;
    let lowered_module = module(&ctx, module_id)?;
    let body = module_body(&ctx, lowered_module)?;

    for expected in [
        NumericUnaryFuncOp::Sqrt,
        NumericUnaryFuncOp::Cbrt,
        NumericUnaryFuncOp::Sign,
        NumericUnaryFuncOp::Sin,
        NumericUnaryFuncOp::Cos,
        NumericUnaryFuncOp::Tan,
        NumericUnaryFuncOp::Asin,
        NumericUnaryFuncOp::Acos,
        NumericUnaryFuncOp::Atan,
        NumericUnaryFuncOp::Log,
        NumericUnaryFuncOp::Log10,
        NumericUnaryFuncOp::Log2,
        NumericUnaryFuncOp::Exp,
    ] {
        ensure!(body.exprs.iter().any(
            |expr| matches!(expr.kind, ExprKind::NumericUnaryFunc { op, .. } if op == expected)
        ));
    }
    ensure!(
        body.exprs
            .iter()
            .filter(|expr| matches!(expr.kind, ExprKind::NumericPow { .. }))
            .count()
            >= 2
    );
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::NumericAtan2 { .. }))
    );
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::NumericHypot { .. }))
    );
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::NumericRandom))
    );
    Ok(())
}

#[test]
fn lowers_number_predicate_calls() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
const value = 4;
const finite = Number.isFinite(value);
const integer = Number.isInteger(value);
const nan = Number.isNaN(value);
const globalNan = isNaN(value);
const missing = undefined;
"),
        &mut ctx,
    )?;
    let lowered_module = module(&ctx, module_id)?;
    let body = module_body(&ctx, lowered_module)?;

    for expected in [
        NumericPredicateOp::IsFinite,
        NumericPredicateOp::IsInteger,
        NumericPredicateOp::IsNaN,
    ] {
        ensure!(body.exprs.iter().any(
            |expr| matches!(expr.kind, ExprKind::NumericPredicate { op, .. } if op == expected)
        ));
    }
    ensure_eq!(
        body.exprs
            .iter()
            .filter(|expr| matches!(
                expr.kind,
                ExprKind::NumericPredicate {
                    op: NumericPredicateOp::IsNaN,
                    ..
                }
            ))
            .count(),
        2
    );
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::Literal(Literal::Undefined)))
    );
    Ok(())
}

#[test]
fn lowers_bare_builtin_functions_as_closure_values() -> Result<(), String> {
    // Recognized global coercion/parse/predicate functions referenced as bare
    // values (passed to a higher-order function) must lower to concrete
    // closures running the builtin's IR op, not to an unresolved identifier or
    // an erased `SmeltUnknown` tag.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function take<A, R>(fn: (a: A) => R): (a: A) => R {
  return (a: A) => fn(a);
}
const asNumber = take(Number);
const asString = take(String);
const asBool = take(Boolean);
const asInt = take(parseInt);
const asFloat = take(parseFloat);
const checkNaN = take(isNaN);
const checkFinite = take(isFinite);
"),
        &mut ctx,
    )?;
    let lowered_module = module(&ctx, module_id)?;
    let body = module_body(&ctx, lowered_module)?;

    // Each builtin value must be a closure expression in the module body.
    let closure_count = body
        .exprs
        .iter()
        .filter(|expr| matches!(expr.kind, ExprKind::Closure(_)))
        .count();
    ensure!(
        closure_count >= 7,
        "expected at least 7 builtin closure values, got {closure_count}"
    );

    // The closure bodies must contain the concrete coercion/predicate ops.
    let mut cast_ops: Vec<PrimitiveCastOp> = Vec::new();
    let mut predicate_ops: Vec<NumericPredicateOp> = Vec::new();
    let mut parses_int = false;
    for closure in body.exprs.iter().filter_map(|expr| match &expr.kind {
        ExprKind::Closure(closure) => Some(closure),
        _ => None,
    }) {
        let Some(closure_body) = ctx.krate.bodies.get(closure.body.0 as usize) else {
            continue;
        };
        for inner in &closure_body.exprs {
            match inner.kind {
                ExprKind::PrimitiveCast { op, .. } => {
                    if !cast_ops.contains(&op) {
                        cast_ops.push(op);
                    }
                }
                ExprKind::NumericPredicate { op, .. } if !predicate_ops.contains(&op) => {
                    predicate_ops.push(op);
                }
                ExprKind::ParseIntRadix { .. } => parses_int = true,
                _ => {}
            }
        }
    }
    for expected in [
        PrimitiveCastOp::NumberOfAny, // Number
        PrimitiveCastOp::ToString,    // String
        PrimitiveCastOp::ToBool,      // Boolean
        PrimitiveCastOp::ParseFloat,  // parseFloat
    ] {
        ensure!(cast_ops.contains(&expected), "missing cast op {expected:?}");
    }
    ensure!(parses_int, "parseInt lowers to ParseIntRadix");
    for expected in [NumericPredicateOp::IsNaN, NumericPredicateOp::IsFinite] {
        ensure!(
            predicate_ops.contains(&expected),
            "missing predicate op {expected:?}"
        );
    }
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_bare_builtin_functions_as_array_callbacks() -> Result<(), String> {
    // The same recognized builtins passed directly to array methods
    // (`xs.map(Number)`, `xs.filter(isFinite)`) lower to concrete callbacks
    // rather than the previous placeholder / unresolved-callback error.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
const nums = ["1", "2", "3"].map(Number);
const ints = ["4", "5"].map(parseInt);
const strs = [1, 2].map(String);
const truthy = [0, 1].map(Boolean);
const finite = [1, 2, 3].filter(isFinite);
"#),
        &mut ctx,
    )?;
    let lowered_module = module(&ctx, module_id)?;
    let body = module_body(&ctx, lowered_module)?;

    // Every array callback method must have lowered (no unresolved blockers),
    // and the synthesized callbacks must carry the concrete coercion ops.
    let has_number_of_any = body
        .exprs
        .iter()
        .filter_map(|expr| match &expr.kind {
            ExprKind::Closure(closure) => ctx.krate.bodies.get(closure.body.0 as usize),
            _ => None,
        })
        .any(|closure_body| {
            closure_body.exprs.iter().any(|inner| {
                matches!(
                    inner.kind,
                    ExprKind::PrimitiveCast {
                        op: PrimitiveCastOp::NumberOfAny,
                        ..
                    }
                )
            })
        });
    ensure!(
        has_number_of_any,
        "map(Number) callback did not lower to a NumberOfAny cast"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_array_is_array_as_first_class_function_value() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
const isArray = Array.isArray;
const yes = isArray([1]);
const no = isArray("value");
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::Closure(_)))
    );
    ensure!(
        ctx.krate.bodies.iter().any(
            |closure_body| closure_body.exprs.iter().any(|expr| matches!(
                expr.kind,
                ExprKind::UnknownIs {
                    kind: smelt_hir::UnknownKind::Array,
                    ..
                }
            ))
        )
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn utility_namespace_sort_defers_before_array_arity_validation() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
import * as utility from "./utility";
const result = utility.sort([3, 1, 2], value => value, true);
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    ensure!(
        !body
            .exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::ListSort { .. }))
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn utility_namespace_shift_defers_before_array_arity_validation() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
import * as utility from "./utility";
const result = utility.shift([1, 2, 3], 2);
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    ensure!(
        !body
            .exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::ListShift { .. }))
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn imported_namespace_reduce_defers_async_callback_contract() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
import * as utility from "./utility";
const sum = async (left: number, right: number): Promise<number> => left + right;
const result = utility.reduce([1, 2, 3], sum, 0);
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    ensure!(
        !body
            .exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::ListReduce { .. }))
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn direct_generic_initializer_outweighs_contextual_callback_inference() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
function iterate<T>(count: number, step: (value: T) => T, initial: T): T {
  return initial;
}
function uid(length: number): string {
  return iterate(length, value => value + "x", "");
}
const result = uid(10);
const length = result.length;
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::Len { .. }))
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn utility_namespace_replace_defers_before_string_arity_validation() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
import * as utility from "./utility";
const result = utility.replace(["a"], "b", value => value === "a");
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    ensure!(
        !body
            .exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::StringReplace { .. }))
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_string_trim_inside_filter_callback_body() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
const values = [" a ", " "].filter(value => !!value.trim());
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(
        ctx.krate
            .bodies
            .iter()
            .any(|body| body.exprs.iter().any(|expr| matches!(
                expr.kind,
                ExprKind::StringTrim {
                    side: StringTrimSide::Both,
                    ..
                }
            )))
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn coerces_erased_string_trim_receiver_inside_callback_body() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function clean(value: any): any[] {
  return [value].filter(item => !!item.trim());
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    // `trim` on an `any` value is resolved by the runtime, as for every erased
    // prototype method: the receiver may be anything, so nothing asserts it into
    // a string.
    ensure!(!ctx.krate.bodies.iter().any(|body| {
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::StringTrim { .. }))
    }));
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn first_class_array_is_array_respects_shadowing() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
const Array = { isArray: (value: unknown): boolean => false };
const predicate = Array.isArray;
const result = predicate([1]);
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    ensure!(!body.exprs.iter().any(|expr| matches!(
        expr.kind,
        ExprKind::UnknownIs {
            kind: smelt_hir::UnknownKind::Array,
            ..
        }
    )));
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_object_projection_methods() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
const mapping: Record<string, number> = { a: 1, b: 2 };
const keys = Object.keys(mapping);
const values = Object.values(mapping);
const entries = Object.entries(mapping);
const rebuilt = Object.fromEntries([["a", 1], ["b", 2]]);
const remapped = Object.fromEntries(Object.entries(mapping).map(([key, value]) => [key, value + 1]));
"#),
        &mut ctx,
    )?;
    let first_module = module(&ctx, module_id)?;
    let body = module_body(&ctx, first_module)?;

    for expected in [
        DictProjectionOp::Keys,
        DictProjectionOp::Values,
        DictProjectionOp::Entries,
    ] {
        ensure!(body.exprs.iter().any(
            |expr| matches!(expr.kind, ExprKind::DictProjection { op, .. } if op == expected)
        ));
    }
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::DictLit(_)))
    );
    Ok(())
}

#[test]
fn lowers_static_record_projection_utilities() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
declare const utils: unknown;
const mapping: Record<string, number> = { a: 1, b: 2 };
const keys = utils.keys(mapping);
const values = utils.values(mapping);
const entries = utils.entries(mapping);
"),
        &mut ctx,
    )?;
    let second_module = module(&ctx, module_id)?;
    let body = module_body(&ctx, second_module)?;

    for expected in [
        DictProjectionOp::Keys,
        DictProjectionOp::Values,
        DictProjectionOp::Entries,
    ] {
        ensure!(body.exprs.iter().any(
            |expr| matches!(expr.kind, ExprKind::DictProjection { op, .. } if op == expected)
        ));
    }
    Ok(())
}

#[test]
fn lowers_static_array_reduce_utility() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
declare const utils: unknown;
const values: number[] = [1, 2, 3];
const total = utils.reduce(values, (acc, value) => acc + value, 0);
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;

    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::ListReduce { .. }))
    );
    Ok(())
}

#[test]
fn lowers_static_record_reduce_utility_to_accumulator_surface() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
declare const utils: unknown;
const mapping: Record<string, { writable?: boolean }> = { a: { writable: false } };
const hidden = utils.reduce(
  mapping,
  (acc, attr, attrName) => (attr.writable === false ? acc.concat(attrName) : acc),
  [] as string[]
);
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;

    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(&expr.kind, ExprKind::ListLit(items) if items.is_empty()))
    );
    Ok(())
}

#[test]
fn lowers_interface_index_signature_field_access() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
interface Attribute {
  type: string;
  [key: string]: any;
}
function requiresValidation(attribute: Attribute) {
  return attribute.required || attribute.unique;
}
"),
        &mut ctx,
    )?;
    let _ = module(&ctx, module_id)?;
    ensure!(!ctx.interface_index_values.is_empty());
    Ok(())
}

#[test]
fn lowers_object_assign_call() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
const source: Record<string, number> = { a: 1 };
const merged = Object.assign({}, source, { b: 2 });
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;

    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::DictAssign { .. }))
    );
    Ok(())
}

#[test]
fn lowers_object_assign_with_optional_interface_source() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
interface Options {
  addSuffix?: boolean;
}

function merge(options?: Options): Record<string, unknown> {
  return Object.assign({}, options, {
    addSuffix: options?.addSuffix,
    comparison: 1,
  });
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "merge",
        "merge(options: Optional<Options>) -> Dict<String, Unknown>",
    )?;
    ensure_exprs!(&ctx, DictAssign, OptionalField);
    Ok(())
}

#[test]
fn lowers_module_global_array_with_null_elements() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
const daysInMonths = [31, null, 31];

function days(month: number): number {
  return daysInMonths[month] || 28;
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "days", "days(month: Float) -> Float")?;
    ensure_exprs!(&ctx, Index, ListLit, PrimitiveCast);
    Ok(())
}

#[test]
fn lowers_parse_iso_string_and_regexp_helpers() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
function parseDateUnit(value: string): number {
  return value ? parseInt(value) : 1;
}

function parseYear(dateString: string, additionalDigits: number): string[] | undefined {
  const regex = new RegExp("^(\\d{" + (4 + additionalDigits) + "})");
  const captures = dateString.substr(1, dateString.length).match(regex);
  const token = regex.exec(dateString);
  if (!captures) return undefined;
  return token || dateString.slice((captures[1] || captures[2]).length).match(regex);
}
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "parse_date_unit",
        "parse_date_unit(value: String) -> Float",
    )?;
    ensure_signature(
        &ctx,
        "parse_year",
        "parse_year(date_string: String, additional_digits: Float) -> Optional<List<String>>",
    )?;
    ensure_exprs!(
        &ctx,
        ParseIntRadix,
        RegExpCompile,
        RegexExec,
        RegexFind,
        StringSlice
    );
    Ok(())
}

#[test]
fn lowers_optional_string_length_after_truthy_guard() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
interface DateString {
  date?: string;
}

function read(dateStrings: DateString): number {
  if (dateStrings.date) {
    return dateStrings.date.length;
  }
  return 0;
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "read", "read(date_strings: DateString) -> Float")?;
    ensure_exprs!(&ctx, Len);
    ensure!(crate_has_field(&ctx, "date"), "no read of field `date`");
    Ok(())
}

#[test]
fn lowers_global_is_nan_with_coercible_unknown() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function read(): boolean {
  let offset;
  offset = 1;
  return isNaN(offset);
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "read", "read() -> Bool")?;
    ensure_exprs!(&ctx, NumericPredicate, UnknownCast);
    Ok(())
}

#[test]
fn lowers_global_is_nan_with_optional_number() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function read(value: number | undefined): boolean {
  return value != null && isNaN(value);
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure!(
        ctx.krate
            .bodies
            .iter()
            .flat_map(|body| body.exprs.iter())
            .any(|expr| matches!(
                expr.kind,
                ExprKind::NumericPredicate {
                    op: NumericPredicateOp::IsNaN,
                    ..
                }
            ))
    );
    ensure!(
        ctx.krate
            .bodies
            .iter()
            .flat_map(|body| body.exprs.iter())
            .any(|expr| matches!(expr.kind, ExprKind::Conditional { .. }))
    );
    Ok(())
}

#[test]
fn lowers_console_warn_and_error_like_console_log() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function warn(message: string): void {
  console.warn(message);
  console.error(message);
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "warn", "warn(message: String) -> None")?;
    ensure_exprs!(&ctx, Call);
    Ok(())
}

#[test]
fn lowers_error_constructor_with_unknown_message() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function fail(message: unknown): void {
  throw new RangeError(message);
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "fail", "fail(message: Unknown) -> None")?;
    ensure_exprs!(&ctx, UnknownCast, DictLit);
    Ok(())
}

#[test]
fn lowers_date_timezone_offset_as_number() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function offset(date: Date): number {
  return Math.abs(date.getTimezoneOffset());
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "offset", "offset(date: Date) -> Float")?;
    ensure_exprs!(&ctx, DateTimezoneOffset, NumericAbs);
    Ok(())
}

#[test]
fn a_closure_inside_a_statement_block_does_not_inherit_its_block_id() -> Result<(), String> {
    // A `BlockId` indexes the body that OWNS it. `promise ||= ...` lowers into
    // an `if`-block of the outer body, and the `new Promise((r) => ...)`
    // executor then lowers into a fresh closure body with one block — where the
    // assignment `resolve = r` was pushed at the outer block's index. That
    // panicked the whole lowering pass (`index out of bounds: the len is 1 but
    // the index is 2` in `Body::push_stmt_to_block`), which is how Hono's
    // `src/utils/concurrent.ts` and `src/jsx/dom/render.ts` took the rest of
    // the crate's diagnostics down with them.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export const createPool = (concurrency: number) => {
  const pool: Set<{}> = new Set()
  const run = async <T>(
    fn: () => T,
    promise?: Promise<T>,
    resolve?: (result: T) => void
  ): Promise<T> => {
    if (pool.size >= concurrency) {
      promise ||= new Promise<T>((r) => (resolve = r))
      return promise
    }
    const result = await fn()
    if (resolve) {
      resolve(result)
      return promise as Promise<T>
    }
    return result
  }
  return { run }
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, AsyncOp, Await, SetLit, Closure);
    Ok(())
}

#[test]
fn a_test_file_has_the_vitest_globals_in_scope_without_importing_them() -> Result<(), String> {
    // vitest's `globals: true` publishes the API as globals inside test files,
    // and projects that enable it stop importing them (87 of Hono's 101 test
    // files). Without the globals in scope, `describe`/`it` were ordinary
    // unresolved calls and `expect(x).toBe(y)` lowered through the erased
    // dynamic-call path — an assertion that cannot fail.
    let mut ctx = HirCtx::new();
    let module_id = lower_path_ok(
        ts!(r#"
describe("no imports", () => {
  it("still asserts", () => {
    expect(1 + 1).toBe(2);
  });
});
"#),
        "src/utils/accept.test.ts",
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    // The `it` block became a real test function rather than an erased call.
    ensure!(
        module.items.iter().any(|item| matches!(
            ctx.krate.items.get(item.0 as usize),
            Some(Item::Function(function)) if function.is_test
        )),
        "the suite must lower to a test function"
    );
    Ok(())
}

#[test]
fn a_test_file_keeps_its_own_binding_over_the_vitest_global() -> Result<(), String> {
    // The global is only the fallback: a name the file declares itself wins,
    // exactly as it does under vitest.
    let mut ctx = HirCtx::new();
    let module_id = lower_path_ok(
        ts!(r#"
import { describe, it, expect } from "vitest";

const test = (value: number): number => value + 1;

describe("shadowing", () => {
  it("uses the local", () => {
    expect(test(1)).toBe(2);
  });
});
"#),
        "src/utils/shadow.test.ts",
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "test_shadowing_uses_the_local",
        "test_shadowing_uses_the_local() -> None",
    )?;
    ensure_exprs!(&ctx, ClosureCall);
    Ok(())
}

#[test]
fn lowers_the_extended_vitest_matcher_surface() -> Result<(), String> {
    // Every matcher added to the closed model in one lowering: truthiness,
    // definedness, `toMatch` in both argument shapes, the comparison family,
    // `toBeTypeOf`, `toMatchObject`, the bare/once call assertions and the nth
    // call. A missing matcher reports "unsupported" at lowering time, so
    // lowering this successfully is the model's coverage check.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
import { expect, test, vi } from "vitest";

test("matchers", () => {
  expect(1).toBeTruthy();
  expect(0).toBeFalsy();
  const value: string | undefined = "here";
  expect(value).toBeDefined();
  expect("hello").toMatch("ell");
  expect("hello").toMatch(/^hel/);
  expect(1).toBeLessThan(2);
  expect(1).toBeLessThanOrEqual(1);
  expect(2).toBeGreaterThan(1);
  expect(2).toBeGreaterThanOrEqual(2);
  expect("hello").toBeTypeOf("string");
  expect({ id: 1, name: "a" }).toMatchObject({ id: 1 });
  const spy = vi.fn();
  spy(1);
  expect(spy).toHaveBeenCalled();
  expect(spy).toHaveBeenCalledOnce();
  expect(spy).toHaveBeenNthCalledWith(1, 1);
});
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "test_matchers", "test_matchers() -> None")?;
    ensure_exprs!(
        &ctx,
        VitestMockCalledTimes,
        VitestMockFn,
        VitestAsymmetricEqual,
        RegexTest,
        StringContains,
        TypeofValue
    );
    Ok(())
}

#[test]
fn lowers_the_jest_matcher_aliases_onto_the_canonical_matchers() -> Result<(), String> {
    // The jest spellings are aliases, not separate matchers: they resolve
    // through one name table and reach the same lowering, so this file must
    // lower exactly like its `toHaveBeenCalled*` / `toThrow` twin.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
import { expect, test, vi } from "vitest";

test("aliases", () => {
  const spy = vi.fn();
  spy(1);
  expect(spy).toBeCalled();
  expect(spy).toBeCalledTimes(1);
  expect(spy).toBeCalledWith(1);
  expect(() => {
    throw new Error("boom");
  }).toThrowError();
});
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "test_aliases", "test_aliases() -> None")?;
    ensure_exprs!(
        &ctx,
        VitestMockCalledTimes,
        VitestMockCalledWith,
        VitestMockFn
    );
    Ok(())
}

#[test]
fn lowers_the_jest_global_mock_namespace_like_vi() -> Result<(), String> {
    // A suite written against Jest globals calls `jest.fn()` where a Vitest
    // suite calls `vi.fn()`; both are the same mock API, so both must lower to
    // a real `VitestMockFn` rather than an erased read off an unmodeled global.
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r#"
import { expect, test } from "vitest";

test("jest global", () => {
  const spy = jest.fn();
  spy(1);
  expect(spy).toHaveBeenCalledTimes(1);
});
"#),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure!(
        ctx.krate.bodies.iter().any(|body| body
            .exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::VitestMockFn { .. }))),
        "expected `jest.fn()` to lower to the Vitest mock",
    );
    Ok(())
}

#[test]
fn lowers_vitest_date_timezone_offset_mock_lifecycle() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
import { vi } from "vitest";

const spy = vi.spyOn(Date.prototype, "getTimezoneOffset");
spy.mockReturnValue(480);
const offset = new Date().getTimezoneOffset();
spy.mockRestore();
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let expressions = module_body(&ctx, module)?
        .exprs
        .iter()
        .map(|expr| &expr.kind)
        .collect::<Vec<_>>();
    ensure!(
        expressions
            .iter()
            .any(|expr| matches!(expr, ExprKind::DateSetTimezoneOffset { .. }))
    );
    ensure!(
        expressions
            .iter()
            .any(|expr| matches!(expr, ExprKind::DateTimezoneOffset { .. }))
    );
    ensure!(
        expressions
            .iter()
            .any(|expr| matches!(expr, ExprKind::DateResetTimezoneOffset))
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_date_fns_timezone_context_factory() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
import { tz } from "@date-fns/tz";

const inMidway = tz("Pacific/Midway");
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    ensure!(
        module_body(&ctx, module)?
            .exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::DateTimezoneContext { .. }))
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_qualified_external_type_reference_as_opaque_class() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function fakeDate(): void {
  let clock: sinon.SinonFakeTimers | undefined;
  clock = undefined;
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "fake_date", "fake_date() -> None")?;
    ensure!(
        crate_has_type(&ctx, "SinonFakeTimers"),
        "no type mentioning `SinonFakeTimers`"
    );
    Ok(())
}

#[test]
fn lowers_nested_function_declaration_as_local_closure() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function outer(value: number): { inner: (next: number) => void } {
  let current = value;
  function inner(next: number) {
    current = next;
  }
  return { inner };
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "outer",
        "outer(value: Float) -> SmeltRecord5fe41c7885ef92e2",
    )?;
    ensure_exprs!(&ctx, Closure, DictLit);
    Ok(())
}

#[test]
fn lowers_nested_function_declaration_with_rest_parameter() -> Result<(), String> {
    // A nested `function name(...args)` declaration is a real local closure
    // (the curry/curryRight `makeCurry` family). Its trailing `...rest`
    // parameter must lower into a packed list local on the closure body the
    // same way top-level functions, arrows, and function-expression values do,
    // rather than aborting with "nested function rest parameters are not
    // lowered yet".
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function outer(): (value: number) => number {
  function collect(first: number, ...rest: number[]): number {
    let total = first;
    for (const value of rest) {
      total = total + value;
    }
    return total;
  }
  return function (value: number) {
    return collect(value, value, value);
  };
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "outer", "outer() -> fn(Float) -> Float")?;
    ensure_exprs!(&ctx, Closure, ClosureCall, ListLit);
    Ok(())
}

#[test]
fn lowers_sinon_fake_timers_helper_surface() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
import sinon from "sinon";
import { it } from "vitest";

function fakeDate(date: number | Date): { fakeNow: (date: number | Date) => void } {
  let clock: sinon.SinonFakeTimers | undefined;
  function fakeNow(date: number | Date) {
    clock?.restore();
    clock = sinon.useFakeTimers(+date);
  }
  return { fakeNow };
}
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "fake_date",
        "fake_date(date: Float | Date) -> SmeltRecord22927dde0ca1f8d1",
    )?;
    ensure_exprs!(&ctx, Closure, OptionalField, PrimitiveCast);
    ensure!(
        crate_has_type(&ctx, "SinonFakeTimers"),
        "no type mentioning `SinonFakeTimers`"
    );
    Ok(())
}

#[test]
fn lowers_do_while_statement() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function countDown(value: number): number {
  let current = value;
  do {
    current = current - 1;
  } while (current > 0);
  return current;
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "count_down", "count_down(value: Float) -> Float")?;
    ensure_exprs!(&ctx, BinOp);
    Ok(())
}

#[test]
fn lowers_unknown_static_field_access() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function read(value: unknown): unknown {
  return value.date;
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "read", "read(value: Unknown) -> Unknown")?;
    ensure!(crate_has_field(&ctx, "date"), "no read of field `date`");
    Ok(())
}

#[test]
fn lowers_unknown_index_access() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function read(values: unknown, index: number): unknown {
  return values[index];
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "read",
        "read(values: Unknown, index: Float) -> Unknown",
    )?;
    ensure_exprs!(&ctx, Index);
    Ok(())
}

#[test]
fn tolerates_describe_scope_setup_and_dynamic_test_alias() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
import { describe, expect, it } from "vitest";

describe("group", () => {
  const enabled = true;
  const alias = enabled ? it : it.skip;
  alias("dynamic", () => {});

  describe("nested", () => {
    it("static", () => {
      expect(enabled).toBe(true);
    });
  });
});
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    let tests = ctx
        .krate
        .items
        .iter()
        .filter(|item| matches!(item, Item::Function(function) if function.is_test))
        .count();
    ensure!(
        tests >= 1,
        "the nested `static` test must be lowered, got {tests} tests"
    );
    Ok(())
}

#[test]
fn lowers_object_values_through_partial_record_alias() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
type Boxed<T> = Partial<Record<string, T[]>>;

function values(result: Boxed<number>): number {
  return Object.values(result).length;
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "values",
        "values(result: Dict<String, List<Float>>) -> Float",
    )?;
    ensure_exprs!(&ctx, DictProjection, Len);
    Ok(())
}

/// A homomorphic mapped utility over a type parameter is deferred, as
/// TypeScript defers it: `Partial<T>`, `Required<T>`, `Readonly<T>` and a
/// `Pick<T, K>` with `K` free lower to `Mapped<T>`, a nested one to one layer.
/// Over a known type it is that type (`Readonly<T[]>` is `T[]`).
#[test]
fn lowers_mapped_utilities_over_a_type_parameter_to_mapped() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function partial<T>(value: Partial<T>): Partial<T> { return value; }
function required<T>(value: Required<T>): Required<T> { return value; }
function frozen<T>(value: Readonly<T>): Readonly<T> { return value; }
function picked<T, K extends keyof T>(value: Pick<T, K>): Partial<Pick<T, K>> { return value; }
function items<T>(value: Readonly<T[]>): T[] { return [...value]; }
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "partial", "partial<T>(value: Mapped<T>) -> Mapped<T>")?;
    ensure_signature(
        &ctx,
        "required",
        "required<T>(value: Mapped<T>) -> Mapped<T>",
    )?;
    ensure_signature(&ctx, "frozen", "frozen<T>(value: Mapped<T>) -> Mapped<T>")?;
    ensure_signature(
        &ctx,
        "picked",
        "picked<T, K>(value: Mapped<T>) -> Mapped<T>",
    )?;
    ensure_signature(&ctx, "items", "items<T>(value: List<T>) -> List<T>")?;
    Ok(())
}

/// `switch (typeof p)` over a union with a `Partial<T>` arm narrows as
/// TypeScript does: the mapped arm is an object, so the `"function"` case is
/// the callback arm alone and the key cases are the property-key arms alone,
/// while the `"object"` case keeps it beside the pair. Only a case no other
/// arm can take keeps it under another kind (`Partial<F>` of a function type
/// is that function). A mapped arm the narrowed type drops still holds `T`'s
/// value, which codegen reads back at the narrowed type by its run-time tag.
#[test]
fn switch_typeof_narrows_a_mapped_arm_as_an_object() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
function pick<T>(p: ((item: T) => unknown) | Partial<T> | [keyof T, unknown] | PropertyKey): string {
  switch (typeof p) {
    case "function":
      { const seen = p; return typeof seen; }
    case "object":
      { const seen = p; return typeof seen; }
    case "symbol":
    case "number":
    case "string":
      { const seen = p; return typeof seen; }
  }
  return "";
}
function only<T>(value: Partial<T> | string): string {
  switch (typeof value) {
    case "function":
      { const seen = value; return typeof seen; }
    default:
      return "";
  }
}
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    let unions = (0..ctx.krate.types.all().len())
        .filter_map(|index| u32::try_from(index).ok())
        .map(|index| smelt_hir::type_display(&ctx.krate, smelt_hir::TypeId(index)))
        // The unions themselves, not the signatures that mention them.
        .filter(|display| {
            !display.starts_with("fn(") && display.contains(" | ") && display.contains("Mapped<T>")
        })
        .collect::<Vec<_>>();
    // Only the parameter itself and the `"object"` case hold the pair arm
    // beside the mapped one: no case narrows to the callback or the key arms
    // with the mapped arm.
    let kept_outside_object = unions
        .iter()
        .filter(|display| {
            !display.contains("(String, Unknown)")
                && (display.contains("fn(") || display.contains("Symbol"))
        })
        .collect::<Vec<_>>();
    ensure!(
        kept_outside_object.is_empty(),
        "a non-object case kept the mapped arm: {kept_outside_object:?}"
    );
    ensure!(
        unions
            .iter()
            .any(|display| display.contains("(String, Unknown)") && !display.contains("fn(")),
        "the object case dropped the mapped arm: {unions:?}"
    );
    Ok(())
}

#[test]
fn lowers_object_literal_types_inside_tuples() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
type Items = [{ a: "cat" }, { a: string }?];

function first(items: Items): string {
  return items[0].a;
}
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "first",
        "first(items: (SmeltRecord42330705d724face, Optional<SmeltRecord2ba7cecae86c5a4f>)) -> String",
    )?;
    ensure_exprs!(&ctx, TupleIndex);
    ensure!(crate_has_field(&ctx, "a"), "no read of field `a`");
    Ok(())
}

#[test]
fn lowers_date_constructor_identifier_as_value() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
import { expect, it } from "vitest";

it("checks date", () => {
  const result = Date.now();
  expect(result).toBeInstanceOf(Date);
});
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "test_checks_date", "test_checks_date() -> None")?;
    ensure_exprs!(&ctx, DateNow);
    Ok(())
}

#[test]
fn lowers_guarded_dynamic_date_constructor_identifier() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function transpose(constructor: unknown): Date {
  return new constructor(0);
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let function = function_item(&ctx, module, 0)?;
    let body = function_body(&ctx, function)?;
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::Literal(Literal::Float(0.0_f64))))
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_local_arrow_defaults_referencing_prior_params() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
const override = (
  base: Date,
  year = base.getFullYear(),
  month = base.getMonth(),
) => new Date(year, month);
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, DateFromParts, DateGetPart, OptionalCoalesce, Closure);
    Ok(())
}

#[test]
fn lowers_for_each_statement_callback_as_loop() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function maxValue(values: number[]): number {
  let result = 0;
  values.forEach((value, index) => {
    if (index < 0) return;
    if (result < value) result = value;
  });
  return result;
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "max_value", "max_value(values: List<Float>) -> Float")?;
    ensure_exprs!(&ctx, BinOp);
    ensure_no_exprs!(&ctx, Closure, ListCallback);
    Ok(())
}

#[test]
fn lowers_for_each_statement_on_logical_or_empty_array_fallback() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
type Column = { name: string };
type Table = { columns?: Column[] };

declare function createColumn(column: Column): void;

function build(table: Table): void {
  (table.columns || []).forEach((column) => createColumn(column));
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "build", "build(table: Table) -> None")?;
    ensure_exprs!(&ctx, OptionalCoalesce, ClosureCall);
    ensure_no_exprs!(&ctx, ListCallback);
    ensure!(
        crate_has_field(&ctx, "columns"),
        "no read of field `columns`"
    );
    Ok(())
}

#[test]
fn keeps_for_of_bindings_scoped_before_later_helper_calls() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
type ForeignKey = { name: string };

function dropForeignKey(key: ForeignKey): void {}

function alter(removed: ForeignKey[], updated: { object: ForeignKey }[]): void {
  for (const dropForeignKey of removed) {
    dropForeignKey.name;
  }
  for (const updatedForeignKey of updated) {
    dropForeignKey(updatedForeignKey.object);
  }
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "drop_foreign_key",
        "drop_foreign_key(key: ForeignKey) -> None",
    )?;
    ensure_signature(
        &ctx,
        "alter",
        "alter(removed: List<ForeignKey>, updated: List<SmeltRecord2b05b03066bbb45f>) -> None",
    )?;
    ensure_exprs!(&ctx, Call);
    ensure!(crate_has_field(&ctx, "object"), "no read of field `object`");
    ensure!(crate_has_field(&ctx, "name"), "no read of field `name`");
    Ok(())
}

#[test]
fn keeps_returned_object_method_locals_from_shadowing_later_arrow_helpers() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
type ForeignKey = { name: string };
type Table = { name: string, foreignKeys: { removed: ForeignKey[], updated: { object: ForeignKey }[] } };
type SchemaDiff = { tables: { updated: Table[], removed: Table[] } };

declare function debug(value: string): void;

export const createHelpers = () => {
  return {
    async updateSchema(schemaDiff: SchemaDiff) {
      for (const table of schemaDiff.tables.updated) {
        for (const updatedColumn of table.foreignKeys.updated) {
          debug(updatedColumn.object.name);
        }
      }
      for (const table of schemaDiff.tables.removed) {
        for (const dropForeignKey of table.foreignKeys.removed) {
          debug(dropForeignKey.name);
        }
      }
    },
  };

  const dropForeignKey = (foreignKey: ForeignKey, existingForeignKeys?: ForeignKey[]) => {
    debug(foreignKey.name);
  };

  const alterTable = async (table: Table, existingForeignKeys: ForeignKey[] = []) => {
    await schemaBuilder(async () => {
      for (const removedForeignKey of table.foreignKeys.removed) {
        dropForeignKey(removedForeignKey, existingForeignKeys);
      }
    });
  };

  return { alterTable };
};

declare function schemaBuilder(callback: () => Promise<void>): Promise<void>;
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, Closure);
    ensure!(crate_has_field(&ctx, "name"), "no read of field `name`");
    Ok(())
}

#[test]
fn pushes_async_transform_into_sync_or_promise_function_array() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
type Data = Record<string, unknown>;

function add(transforms: Array<(data: Data) => Data | Promise<Data>>): void {
  const routeBodySanitizeTransform = async (data: Data): Promise<Data> => data;
  (transforms as Array<(data: Data) => Data | Promise<Data>>).push(routeBodySanitizeTransform);
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, ListPush, Closure);
    Ok(())
}

#[test]
fn pushes_optional_param_callback_into_shorter_function_array() -> Result<(), String> {
    // A callback that declares an optional trailing parameter is assignable to a
    // function slot with fewer parameters (TypeScript structural arity). The
    // canonical case is a `Promise<void>` `resolve`, typed `(value?) => void`,
    // pushed into the `Array<() => void>` FIFO deferred-task queue used by promise
    // concurrency primitives such as `Semaphore`. This must lower instead of
    // raising "array push argument must match the array element type".
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
class Sema {
  private deferredTasks: Array<() => void> = [];
  acquire(): Promise<void> {
    return new Promise<void>((resolve) => {
      this.deferredTasks.push(resolve);
    });
  }
}
export { Sema };
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "acquire", "acquire(this: Sema) -> Future<None>")?;
    ensure_signature(&ctx, "new", "new() -> Sema")?;
    ensure_exprs!(&ctx, ListPush, AsyncOp);
    Ok(())
}

#[test]
fn lowers_method_call_on_erased_function_receiver_as_unknown() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
type CallableObject = (() => void) & { getSchemaName(): string | undefined };

function read(db: CallableObject): string | undefined {
  return db.getSchemaName();
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "read", "read(db: CallableObject) -> Optional<String>")?;
    ensure_exprs!(&ctx, ClosureCall);
    ensure!(
        crate_has_field(&ctx, "get_schema_name"),
        "no read of field `get_schema_name`"
    );
    Ok(())
}

#[test]
fn lowers_unmodeled_method_call_on_builtin_receiver_through_dynamic_boundary() -> Result<(), String>
{
    // A method that is not a modeled builtin (`localeCompare`) on a
    // primitive `string` receiver must lower through the shared dynamic-dispatch
    // boundary instead of hard-erroring on "method calls are only lowered for
    // class values". The concrete receiver keeps its `string` type; only the
    // unresolved method result is erased, exactly as unmodeled list/dict methods
    // already are.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export function cmp(a: string, b: string): number {
  a.localeCompare(b);
  return a.length - b.length;
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "cmp", "cmp(a: String, b: String) -> Float")?;
    ensure_exprs!(&ctx, StringLocaleCompare, Len);
    Ok(())
}

#[test]
fn lowers_unmodeled_method_call_on_template_string_receiver() -> Result<(), String> {
    // A template-literal string receiver hits the
    // same non-class method-call path and must lower instead of aborting.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export function cmp(a: string, b: string): number {
  `${a}`.localeCompare(b);
  return 0;
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "cmp", "cmp(a: String, b: String) -> Float")?;
    ensure_exprs!(&ctx, StringLocaleCompare);
    Ok(())
}

#[test]
fn lowers_unmodeled_method_call_on_record_receiver() -> Result<(), String> {
    // An unmodeled method reached on a `Record<string, T>` receiver
    // lowers through the dynamic boundary rather than being rejected as a
    // non-class value.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export function touch(record: Record<string, number>): number {
  (record as any).clearWeird();
  return Object.keys(record).length;
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "touch", "touch(record: Dict<String, Float>) -> Float")?;
    ensure_exprs!(&ctx, BindThis, ClosureCall, DictProjection);
    ensure!(
        crate_has_field(&ctx, "clear_weird"),
        "no read of field `clear_weird`"
    );
    Ok(())
}

#[test]
fn lowers_unmodeled_method_call_on_concrete_union_receiver() -> Result<(), String> {
    // An unmodeled method reached on a narrowed concrete-union arm
    // lowers through the dynamic boundary; the function still returns a concrete
    // value.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
export function measure(value: string | number): number {
  if (typeof value === "string") {
    value.localeCompare("x");
    return value.length;
  }
  return value;
}
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "measure", "measure(value: String | Float) -> Float")?;
    ensure_exprs!(&ctx, StringLocaleCompare, UnknownIs, Len);
    Ok(())
}

#[test]
fn lowers_array_join_with_erased_instance_separator() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
class Identifiers {
  IDENTIFIER_SEPARATOR = "_";

  getNameFromTokens(nameTokens: Array<{ name: string }>): string {
    return nameTokens.map((token) => token.name).join(this.IDENTIFIER_SEPARATOR);
  }
}

export const identifiers = new Identifiers();
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "get_name_from_tokens",
        "get_name_from_tokens(this: Identifiers, name_tokens: List<SmeltRecord0da80015acc37743>) -> String",
    )?;
    ensure_signature(&ctx, "new", "new() -> Identifiers")?;
    ensure_exprs!(&ctx, StringJoin, ListCallback);
    ensure!(
        crate_has_field(&ctx, "identifier_separator"),
        "no read of field `identifier_separator`"
    );
    Ok(())
}

#[test]
fn captures_this_inside_class_field_arrow_functions() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
class Identifiers {
  #replacementMap = { links: "lnk" };

  get replacementMap() {
    return this.#replacementMap;
  }

  mapshortNames = (name: string): string | undefined => {
    if (name in this.replacementMap) {
      return (this.replacementMap as any)[name];
    }
    return undefined;
  };

  serializeKey = (shortName: string) => {
    return `${shortName}.${this.options.maxLength}`;
  };

  get options() {
    return { maxLength: 55 };
  }
}
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "new", "new() -> Identifiers")?;
    ensure_exprs!(&ctx, ThisRead, DictContainsKey, Closure);
    ensure!(
        crate_has_field(&ctx, "#replacement_map"),
        "no read of field `#replacement_map`"
    );
    Ok(())
}

#[test]
fn lowers_private_field_assignment_in_constructor() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
type Options = { maxLength: number };

class Identifiers {
  #options: Options;

  constructor(options: Options) {
    this.#options = options;
  }

  get options() {
    return this.#options;
  }
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "new", "new(options: Options) -> Identifiers")?;
    ensure!(
        crate_has_field(&ctx, "#options"),
        "no read of field `#options`"
    );
    Ok(())
}

#[test]
fn lowers_class_extending_builtin_map() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
type Meta = { uid: string };

class Metadata extends Map<string, Meta> {
  get(key: string): Meta {
    if (!super.has(key)) {
      throw new Error("missing");
    }
    return super.get(key) as Meta;
  }

  add(meta: Meta) {
    createRelation(meta.uid, this);
    return this.set(meta.uid, meta);
  }

  columns(meta: Meta, key: string, attribute: { columnName?: string }) {
    return Object.assign({}, { [attribute.columnName || key]: key });
  }
}

declare function createRelation(name: string, metadata: Metadata): void;
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    // The base class has a `get` too.
    ensure_eq!(
        method_signature(&ctx, "Metadata", "get")?,
        "get(this: Metadata, key: String) -> Meta"
    );
    ensure_exprs!(&ctx, DictAssign);
    ensure!(
        crate_calls_item(&ctx, "get"),
        "`super.get(..)` does not call the base's `get`"
    );
    ensure!(crate_has_field(&ctx, "uid"), "no read of field `uid`");
    Ok(())
}

#[test]
fn lowers_exported_object_methods_without_return_annotations() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
type Event = { params: { data: unknown } };
type Subscriber = { beforeCreate(event: Event): void };

export const subscriber: Subscriber = {
  beforeCreate(event: Event) {
    const { data } = event.params;
    touch(data);
  },
};

declare function touch(value: unknown): void;
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, Closure, ClosureCall);
    ensure!(crate_has_field(&ctx, "params"), "no read of field `params`");
    ensure!(crate_has_field(&ctx, "data"), "no read of field `data`");
    Ok(())
}

#[test]
fn lowers_for_each_statement_function_callback_as_list_callback() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function call(data: readonly number[], callbackfn: (value: number, index: number, data: readonly number[]) => void): void {
  data.forEach(callbackfn);
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = function_body(&ctx, function_item(&ctx, module, 0)?)?;

    ensure!(body.exprs.iter().any(|expr| matches!(
        expr.kind,
        ExprKind::ListCallback {
            op: ListCallbackOp::ForEach,
            ..
        }
    )));
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn packs_normal_and_spread_arguments_into_rest_parameter() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function collect(first: number, ...rest: number[]): number {
  return rest.length;
}

function call(values: number[]): number {
  return collect(1, 2, ...values);
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "collect",
        "collect(first: Float, ...rest: List<Float>) -> Float",
    )?;
    ensure_signature(&ctx, "call", "call(values: List<Float>) -> Float")?;
    ensure_exprs!(&ctx, ListConcat, Call, Len);
    Ok(())
}

#[test]
fn splits_spread_arguments_across_fixed_and_rest_parameters() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
function collect(first: unknown, second: unknown, ...rest: unknown[]): unknown {
  return second;
}

function call(values: readonly unknown[]): unknown {
  return collect("prefix", ...values);
}
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = function_body(&ctx, function_item(&ctx, module, 1)?)?;

    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::OptionalIndex { .. })),
        "missing fixed parameter read from spread list"
    );
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::ListSlice { .. })),
        "missing rest slice from spread list"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

/// Spreading an array-constrained generic parameter into a rest list passes
/// the list it already is.
///
/// Corrected expectation (element-carried type parameters,
/// `lowering/ty/element_params.rs`):
/// - old requirement: `values: Values` was a bare type parameter, so the
///   spread had to be extracted into a rest list through an `UnknownCast`;
/// - new requirement: `Values extends unknown[]` is carried as its element,
///   so `values` is `List<Values>` and reaches the rest list as a list, with
///   no cast;
/// - evidence: the source constrains `Values` to an array, so every value of
///   it is a list at run time; the program `call([1, "two", true])` prints
///   the same three rest elements as Node.
#[test]
fn spreads_array_constrained_generic_into_rest_list_as_a_list() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
function collect(first: unknown, ...rest: unknown[]): unknown[] {
  return rest;
}

function call<Values extends unknown[]>(values: Values): unknown[] {
  return collect("prefix", ...values);
}
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = function_body(&ctx, function_item(&ctx, module, 1)?)?;

    ensure!(
        body.locals.iter().any(|local| matches!(
            ctx.krate.types.get(local.ty),
            Some(Type::List(item))
                if matches!(ctx.krate.types.get(*item), Some(Type::TypeParam { .. }))
        )),
        "the array-constrained parameter is not a list of its element"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn selects_array_rest_overload_for_variable_spread_tail() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_checked_ok(
        ts!(r#"
function collect(context: unknown, ...dates: [unknown, unknown]): [unknown, unknown];
function collect(context: unknown, ...dates: unknown[]): unknown[];
function collect(context: unknown, ...dates: unknown[]): unknown[] {
  return dates;
}

function call<Values extends unknown[]>(values: Values): unknown[] {
  return collect(undefined, "head", ...values);
}
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let function = function_item(&ctx, module, 1)?;
    ensure!(
        matches!(ctx.krate.types.get(function.return_ty), Some(Type::List(_))),
        "variable spread tail selected a fixed tuple overload"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn selects_array_rest_overload_for_conditional_array_spread() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_checked_ok(
        ts!(r"
function normalize(context: unknown, ...values: [number, number]): [number, number];
function normalize(context: unknown, ...values: number[]): number[];
function normalize(context: unknown, ...values: number[]): number[] {
  return values;
}

function call(context: unknown, comparison: number, left: number, right: number): number[] {
  return normalize(context, ...(comparison > 0 ? [left, right] : [right, left]));
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let function = function_item(&ctx, module, 1)?;
    ensure!(
        matches!(ctx.krate.types.get(function.return_ty), Some(Type::List(_))),
        "conditional array spread did not select the list-rest overload"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_tuple_rest_destructuring_as_list() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function pick(index: number): number {
  const [first, ...rest] = [1, 2, 3] as [number, number, number];
  return rest[index];
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "pick", "pick(index: Float) -> Float")?;
    ensure_exprs!(&ctx, TupleIndex, TupleLit, Index);
    Ok(())
}

#[test]
fn lowers_array_sort_with_function_reference_comparator() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function compare(left: number, right: number): number {
  return left - right;
}

function sortValues(values: number[]): number[] {
  return values.sort(compare);
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "compare",
        "compare(left: Float, right: Float) -> Float",
    )?;
    ensure_signature(
        &ctx,
        "sort_values",
        "sort_values(values: List<Float>) -> List<Float>",
    )?;
    ensure_exprs!(&ctx, ListSort, Call, Closure);
    Ok(())
}

#[test]
fn preserves_set_item_type_through_spread_sort() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
const sampleIndices = new Set<number>();
const sorted = [...sampleIndices].sort((a, b) => a - b);
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, ListSort, SetProjection);
    Ok(())
}

#[test]
fn lowers_callback_dynamic_index_with_non_null_assertion() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
function sample<T>(data: readonly T[]): T[] {
  const sampleIndices = new Set<number>();
  return [...sampleIndices].sort((a, b) => a - b).map((index) => data[index]!);
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "sample", "sample<T>(data: List<T>) -> List<T>")?;
    ensure_exprs!(&ctx, ListSort, ListCallback, Index);
    Ok(())
}

#[test]
fn lowers_sort_with_comparator_function_value() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
const sortByImplementation = <T>(
  data: readonly T[],
  compareFn: (left: T, right: T) => number,
): T[] => [...data].sort(compareFn);
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, ListSort, ListConcat);
    Ok(())
}

#[test]
fn lowers_instanceof_inside_expect_argument() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
import { expect, it } from "vitest";

it("checks instance", () => {
  const value = new Date(0);
  expect(value instanceof Date).toBe(true);
});
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "test_checks_instance",
        "test_checks_instance() -> None",
    )?;
    ensure_exprs!(&ctx, DateFromValue, BinOp);
    ensure!(
        crate_has_expr(&ctx, |kind| matches!(
            kind,
            ExprKind::Literal(Literal::Bool(true))
        )),
        "no literal true"
    );
    Ok(())
}

#[test]
fn lowers_instanceof_on_catch_like_unknown_values() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r#"
import { expect, test } from "vitest";

test("range error", () => {
  try {
    throw new RangeError("bad");
  } catch (e) {
    expect(e instanceof RangeError).toBe(true);
  }
});
"#),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "test_range_error", "test_range_error() -> None")?;
    ensure_exprs!(&ctx, InstanceOf);
    Ok(())
}

#[test]
fn lowers_constructor_field_on_date_like_values() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
const value = new Date(0);
const ctor = value.constructor;
class CustomDate extends Date {}
const custom = new CustomDate(0);
const customCtor = custom.constructor;
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure!(
        crate_has_field(&ctx, "constructor"),
        "no read of field `constructor`"
    );
    ensure!(
        crate_has_new(&ctx, "CustomDate"),
        "no construction of `CustomDate`"
    );
    Ok(())
}

#[test]
fn lowers_class_getters_as_readonly_fields() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
class User {
  public get name(): string {
    return "Ada";
  }
}
const user = new User();
const name = user.name;
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(ctx.krate.types.all().iter().any(|ty| {
        matches!(
            ty,
            Type::Class { name, .. } if ctx.krate.symbols.get(*name) == Some("User")
        )
    }));
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_unannotated_class_getters_as_unknown_fields() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
class Validator {
  public get scalarFieldsEnum() {
    return {};
  }
}
const validator = new Validator();
const value = validator.scalarFieldsEnum;
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "new", "new() -> Validator")?;
    ensure!(
        crate_has_field(&ctx, "scalar_fields_enum"),
        "no read of field `scalar_fields_enum`"
    );
    ensure!(
        crate_has_new(&ctx, "Validator"),
        "no construction of `Validator`"
    );
    Ok(())
}

#[test]
fn lowers_block_scoped_class_declarations() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function make(): void {
  class CustomDate extends Date {}
  function acceptDate(value: CustomDate): void {}
  const value = new CustomDate(0);
  acceptDate(new CustomDate(0));
  const ctor = CustomDate;
  value instanceof CustomDate;
  const base = new Date(0);
  base instanceof CustomDate;
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "make", "make() -> None")?;
    // Each call evaluates another class: the value of the name is its frame.
    ensure_exprs!(&ctx, InstanceOfValue);
    for class in ["CustomDate", "CustomDate__smelt_statics"] {
        ensure!(crate_has_new(&ctx, class), "no construction of `{class}`");
    }
    Ok(())
}

#[test]
fn lowers_block_scoped_type_declarations() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function check(): void {
  interface AB {
    a: number;
    b: number;
  }
  type Boxed = { value: AB };
  const item: Boxed = { value: { a: 1, b: 2 } };
  item.value.a;
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "check", "check() -> None")?;
    ensure!(crate_has_field(&ctx, "a"), "no read of field `a`");
    ensure!(crate_has_field(&ctx, "value"), "no read of field `value`");
    Ok(())
}

#[test]
fn lowers_imported_constructor_as_opaque_class() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
import { UTCDate } from "@date-fns/utc";
import { expect, it } from "vitest";

it("checks extension date", () => {
  const result = new UTCDate();
  expect(result).toBeInstanceOf(UTCDate);
  expect(result instanceof UTCDate).toBe(true);
});
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "test_checks_extension_date",
        "test_checks_extension_date() -> None",
    )?;
    ensure_exprs!(&ctx, InstanceOf);
    ensure!(
        crate_has_new(&ctx, "UTCDate"),
        "no construction of `UTCDate`"
    );
    Ok(())
}

#[test]
fn allows_map_get_with_union_member_key_type() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function lookup<T, S>(map: Map<S | T, number>, value: T): number | undefined {
  return map.get(value);
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "lookup",
        "lookup<T, S>(map: Map<T | S, Float>, value: T) -> Optional<Float>",
    )?;
    ensure_exprs!(&ctx, DictGet);
    Ok(())
}

#[test]
fn lowers_object_keys_after_object_string_nullish_guards() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
function empty(data: object | string | undefined): boolean {
  if (data === "" || data === undefined) {
    return true;
  }
  if (Array.isArray(data)) {
    return data.length === 0;
  }
  return Object.keys(data).length === 0;
}
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, DictProjection, UnknownIs, Len);
    Ok(())
}

#[test]
fn lowers_for_in_after_typeof_object_guard() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
function hasEnumerable(data: unknown): boolean {
  if (typeof data !== "object") {
    return false;
  }
  for (const key in data) {
    return true;
  }
  return false;
}
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "has_enumerable",
        "has_enumerable(data: Unknown) -> Bool",
    )?;
    ensure_exprs!(&ctx, DictProjection, UnknownIs);
    Ok(())
}

#[test]
fn lowers_object_get_own_property_symbols_length() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function symbolCount(data: unknown): number {
  return Object.getOwnPropertySymbols(data).length;
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "symbol_count", "symbol_count(data: Unknown) -> Float")?;
    ensure_exprs!(&ctx, DictProjection, Len);
    Ok(())
}

#[test]
fn lowers_uninitialized_let_as_unknown_for_date_coercion() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function parseDate(): Date {
  return new Date(0);
}

function read(): number {
  let date;
  date = parseDate();
  return +date;
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "parse_date", "parse_date() -> Date")?;
    ensure_signature(&ctx, "read", "read() -> Float")?;
    ensure_exprs!(&ctx, PrimitiveCast, Call, UnknownCast);
    Ok(())
}

#[test]
fn lowers_object_assign_call_on_callable_target() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
const fnValue = (value: number): number => value;
const assigned = Object.assign(fnValue, { lazy: fnValue });
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;

    ensure!(body.exprs.iter().any(
        |expr| matches!(expr.kind, ExprKind::CallableObjectAssign { ref props, .. } if props.len() == 1)
    ));
    Ok(())
}

#[test]
fn lowers_object_assign_call_on_inline_callable_target() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
const assigned = Object.assign(
  (value: number): number => value,
  { flush: (): number => 1 },
);
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;

    ensure!(body.exprs.iter().any(
        |expr| matches!(expr.kind, ExprKind::CallableObjectAssign { ref props, .. } if props.len() == 1)
    ));
    Ok(())
}

#[test]
fn local_function_implementations_shadow_cross_module_overloads() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
type Debouncer<F> = { readonly call: () => void };
function debounce<F>(func: F): Debouncer<F>;
function debounce<F>(func: F): Debouncer<F> {
  return { call: () => {} };
}
"),
        &mut ctx,
    )?;
    let module_id = lower_ok(
        ts!(r"
function debounce(func: () => void) {
  return Object.assign(func, { cancel: () => {} });
}

const debounced = debounce(() => {});
debounced();
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;

    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, ClosureCall);
    Ok(())
}

#[test]
fn infers_async_arrow_const_return_type_from_await_body() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
async function sleep(ms: number): Promise<void> {
  await new Promise((resolve) => {
    setTimeout(resolve, ms);
  });
}

async function run(): Promise<void> {
  await yieldExecution();
}

const yieldExecution = async () => await sleep(0);
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;

    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "sleep", "async sleep(ms: Float) -> Future<None>")?;
    ensure_signature(&ctx, "run", "async run() -> Future<None>")?;
    ensure_exprs!(&ctx, Await, AsyncOp);
    Ok(())
}

#[test]
fn lowers_ignored_promise_then_catch_chain() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
async function load(values: number[]): Promise<number[]> {
  return values;
}

function run(values: number[]): void {
  load(values)
    .then((response) => {
      response.length;
    })
    .catch((_error) => {});
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;

    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "load",
        "async load(values: List<Float>) -> Future<List<Float>>",
    )?;
    ensure_signature(&ctx, "run", "run(values: List<Float>) -> None")?;
    ensure_exprs!(&ctx, AsyncOp, Closure, Len);
    Ok(())
}

#[test]
fn lowers_array_spread_from_generic_accumulator_fallback() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function append<T>(items: T | undefined, item: number): number[] {
  return [...(items ?? []), item];
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;

    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "append",
        "append<T>(items: Optional<T>, item: Float) -> List<Float>",
    )?;
    ensure_exprs!(&ctx, ListConcat, OptionalCoalesce);
    Ok(())
}

#[test]
fn keeps_vitest_mock_with_implementation_callable() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
import { vi } from "vitest";

async function run(): Promise<void> {
  const mockApi = vi.fn<(words: readonly string[]) => Promise<Record<string, number>>>(
    async (words) => ({ count: words.length }),
  );
  await mockApi(["a"]);
}
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;

    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "run", "async run() -> Future<None>")?;
    ensure_exprs!(&ctx, VitestMockFn, Await, ClosureCall);
    Ok(())
}

#[test]
fn untyped_vitest_mock_accepts_arguments_at_call_site() -> Result<(), String> {
    // An untyped `vi.fn()` mock has no declared parameter shape, so it must accept
    // calls that pass arguments (a fixed 0-arg function type would reject them).
    // It lowers to the erased variadic function shape (`(...args: unknown[])`).
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
import { vi } from "vitest";

function run(): void {
  const spy = vi.fn();
  spy(1);
  spy("a", "b");
  spy();
}
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;

    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "run", "run() -> None")?;
    ensure_exprs!(&ctx, VitestMockFn, ClosureCall);
    Ok(())
}

#[test]
fn keeps_captured_vitest_mock_callable_inside_async_argument() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
import { vi } from "vitest";

function batch<Params extends any[], BatchResponse>(
  callback: (requests: readonly Params[]) => Promise<BatchResponse>,
): void {
  callback([]);
}

function run(): void {
  const mockApi = vi.fn<(words: readonly string[]) => Promise<Record<string, number>>>(
    async (words) => ({ count: words.length }),
  );
  batch(async (requests: readonly [word: string][]) => await mockApi(requests.flat()));
}
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;

    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    // `Params extends any[]` is carried as its element
    // (`lowering/ty/element_params.rs`), so `readonly Params[]` (a list of
    // argument arrays) is a list of lists of it; before the rule the erased
    // `Params` stood for each whole array and the slot read `List<Params>`.
    ensure_signature(
        &ctx,
        "batch",
        "batch<Params, BatchResponse>(callback: fn(List<List<Params>>) -> Future<BatchResponse>) -> None",
    )?;
    ensure_signature(&ctx, "run", "run() -> None")?;
    ensure_exprs!(&ctx, VitestMockFn, AsyncOp, Await);
    Ok(())
}

#[test]
fn lowers_promise_resolve_and_exported_object_values_const() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
const TYPED_ARRAY = new Uint8Array(1);
export const DATA = {
  promise: Promise.resolve(5),
  string: "text",
  typedArray: TYPED_ARRAY,
} as const;
export const VALUES = Object.values(DATA);
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    // Three items: the two exported consts, plus the module-global SLOT for
    // `TYPED_ARRAY`. The view is a modeled class now (the concrete typed-array
    // family), and a class-typed module binding read from a replayed const
    // initializer is lifted to a slot so the object literal reads the ONE value
    // the initializer produced instead of a fabricated empty one.
    ensure_eq!(module.items.len(), 3);
    ensure!(ctx.krate.types.all().iter().any(|ty| {
        matches!(
            ty,
            Type::Future(inner) if matches!(ctx.krate.types.get(*inner), Some(Type::Float))
        )
    }));
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_generic_promise_constructor_executor_as_future() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function makeValue(): Promise<number> {
  return new Promise<number>((resolve) => {
    resolve(1);
  });
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;

    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "make_value", "make_value() -> Future<Float>")?;
    ensure_exprs!(&ctx, AsyncOp, Closure);
    Ok(())
}

/// An unparameterized Promise constructed as an async return expression uses
/// the async function's resolved return type as its concrete future output.
#[test]
fn contextualizes_untyped_promise_constructor_from_async_return() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
async function makeValue(): Promise<number> {
  return new Promise((resolve) => {
    resolve(1);
  });
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let function = function_item(&ctx, module, 0)?;
    let body = function_body(&ctx, function)?;
    let promise = body
        .exprs
        .iter()
        .find(|expr| {
            matches!(
                expr.kind,
                ExprKind::AsyncOp {
                    op: smelt_hir::AsyncOp::Promise,
                    ..
                }
            )
        })
        .ok_or_else(|| "missing Promise constructor expression".to_owned())?;
    ensure!(matches!(
        ctx.krate.types.get(promise.ty),
        Some(Type::Future(inner))
            if matches!(ctx.krate.types.get(*inner), Some(Type::Float))
    ));
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_named_promise_constructor_executor_as_future() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function makeQueue(): Promise<number[]> {
  const processor = async (resolve: (value: number[]) => void) => {
    resolve([1, 2]);
  };
  return new Promise(processor);
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let function = function_item(&ctx, module, 0)?;
    let body = function_body(&ctx, function)?;
    ensure!(body.exprs.iter().any(|expr| matches!(
        expr.kind,
        ExprKind::AsyncOp {
            op: smelt_hir::AsyncOp::Promise,
            ..
        }
    )));
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn preserves_optional_callback_local_in_async_generic_arrow() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
declare function range(start: number, end: number): number[];
declare function sleep(milliseconds: number): Promise<void>;

export const retry = async <TResponse>(options: {
  times?: number;
  backoff?: (count: number) => number;
}): Promise<TResponse> => {
  const times = options?.times ?? 3;
  const backoff = options?.backoff ?? null;
  for (const i of range(1, times)) {
    if (backoff) await sleep(backoff(i));
  }
  return undefined as unknown as TResponse;
};
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, Await, OptionalCoalesce, OptionalField, ClosureCall);
    Ok(())
}

#[test]
fn lowers_postfix_update_as_call_argument() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function collect(value: number): number {
  return value;
}
let index = 0;
const previous = collect(index++);
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::Call { .. }))
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_function_length_to_len_expr() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
const fnValue = (left: number, right: number): number => left + right;
const arity = fnValue.length;
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;

    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::Len { .. }))
    );
    Ok(())
}

#[test]
fn lowers_function_bind_result_as_array_callback() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function add(left: number, right: number): number {
  return left + right;
}

function shift(values: number[]): number[] {
  const addOne = add.bind(null, 1);
  return values.map(addOne);
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;

    ensure!(
        ctx.krate
            .bodies
            .iter()
            .flat_map(|body| body.exprs.iter())
            .any(|expr| matches!(expr.kind, ExprKind::Closure(smelt_hir::ClosureExpr { .. }))),
        "expected bind to lower to a first-class closure body"
    );
    ensure!(
        ctx.krate
            .bodies
            .iter()
            .flat_map(|body| body.exprs.iter())
            .any(|expr| matches!(expr.kind, ExprKind::ListCallback { .. })),
        "expected bound function local to be accepted as an array callback"
    );
    Ok(())
}

#[test]
fn lowers_bind_captures_inside_for_each_callback_blocks() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
function constructFrom(context: unknown, value: unknown): unknown {
  return value;
}

function max(dates: unknown[]): unknown {
  let context: ((value: unknown) => unknown) | undefined;
  dates.forEach((date) => {
    if (!context && typeof date === "object") {
      context = constructFrom.bind(null, date) as (value: unknown) => unknown;
    }
  });
  return context;
}
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;

    let mut saw_nested_bind_capture = false;
    let mut saw_root_bind_arg_capture = false;
    for body in &ctx.krate.bodies {
        for block in &body.blocks {
            for stmt_id in &block.stmts {
                let stmt = &body.stmts[stmt_id.0 as usize];
                let Stmt::Let { pat, .. } = stmt else {
                    continue;
                };
                let smelt_hir::Pattern::Binding(local) = body.patterns[pat.0 as usize] else {
                    continue;
                };
                let Some(name) = body.locals[local.0 as usize]
                    .name
                    .and_then(|symbol| ctx.krate.symbols.get(symbol))
                else {
                    continue;
                };
                if name == "__smelt_bind_arg_0" {
                    if block.stmts == body.blocks[body.root.0 as usize].stmts {
                        saw_root_bind_arg_capture = true;
                    } else {
                        saw_nested_bind_capture = true;
                    }
                }
            }
        }
    }

    ensure!(
        saw_nested_bind_capture,
        "expected bound callback argument capture to be emitted inside the callback block"
    );
    ensure!(
        !saw_root_bind_arg_capture,
        "expected callback-local bind argument capture not to leak to the function root"
    );
    Ok(())
}

#[test]
fn selects_tuple_rest_overload_from_source_arguments() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_checked_ok(
        ts!(r"
function pair(...values: [number, number]): [number, number];
function pair(...values: number[]): number[] {
  return values;
}

const selected = pair(1, 2);

function pairWithSeed(seed: number, ...values: [number, number]): [number, number];
function pairWithSeed(seed: number, ...values: number[]): number[] {
  return values;
}

const selectedWithSeed = pairWithSeed(0, 1, 2);
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;

    ensure!(
        body.locals
            .iter()
            .any(|local| matches!(ctx.krate.types.get(local.ty), Some(Type::Tuple(items)) if items.len() == 2)),
        "expected tuple rest overload return type to be selected"
    );
    Ok(())
}

#[test]
fn selects_list_rest_overload_with_empty_tail() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_checked_ok(
        ts!(r#"
function pick(seed: number, value: string, ...tail: string[]): number;
function pick(value: string, ...tail: string[]): (seed: number) => string;
function pick(...args: unknown[]): unknown {
  return args[0];
}

const selected = pick(1, "a");
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;

    ensure!(
        body.locals
            .iter()
            .any(|local| matches!(ctx.krate.types.get(local.ty), Some(Type::Float))),
        "expected data-first overload with empty list-rest tail to be selected"
    );
    Ok(())
}

#[test]
fn infers_generic_param_from_array_arm_of_union_callback_return() -> Result<(), String> {
    // remeda `flatMap<T, U>(data, cb: (…) => readonly U[] | U): U[]` maps then
    // flattens one level. When the callback returns `number[]`, tsc infers
    // `U = number` (structural inference from the `U[]` arm wins over binding
    // the naked `U` arm to the whole array), so the result is a flat `number[]`.
    // Union members are interned in canonical (sorted) order, so overload
    // inference must prefer the structural arm regardless of spelling order and
    // never greedily bind the bare type-parameter arm to `number[]` (which would
    // make the result a nested `number[][]`). Regression for the remeda flatMap
    // gate.
    let mut ctx = HirCtx::new();
    let module_id = lower_checked_ok(
        ts!(r"
function flatMap<T, U>(
  data: readonly T[],
  callbackfn: (value: T, index: number, data: readonly T[]) => readonly U[] | U,
): U[];
function flatMap(...args: readonly unknown[]): unknown {
  return args[0];
}

const result = flatMap([1, 2], (x) => [x * 2, x * 3]);
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;

    let result_ty = body
        .locals
        .iter()
        .find(|local| local.name.and_then(|name| ctx.krate.names.get(name)) == Some("result"))
        .map(|local| local.ty)
        .ok_or_else(|| "expected `result` binding to lower".to_owned())?;
    let Some(Type::List(item)) = ctx.krate.types.get(result_ty) else {
        return Err(format!(
            "expected flatMap result to be a list, got {:?}",
            ctx.krate.types.get(result_ty)
        ));
    };
    ensure!(
        matches!(ctx.krate.types.get(*item), Some(Type::Float)),
        "expected flatMap result to be a FLAT list of numbers (U = number), not a nested list: {:?}",
        ctx.krate.types.get(*item)
    );
    Ok(())
}

#[test]
fn extracts_structural_fields_from_referenced_generic_interfaces_and_pick() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
interface LocaleOptions {
  weekStartsOn?: number;
}

interface Locale {
  options?: LocaleOptions;
  code: string;
}

interface LocalizedOptions<LocaleFields extends keyof Locale> {
  locale?: Pick<Locale, LocaleFields>;
}

interface WeekOptions {
  weekStartsOn?: number;
}

type DefaultOptions = LocalizedOptions<"options"> & WeekOptions;

function read(options?: DefaultOptions): number {
  const direct = options?.weekStartsOn;
  const locale = options?.locale?.options?.weekStartsOn;
  return 0;
}
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure_signature(
        &ctx,
        "read",
        "read(options: Optional<SmeltRecordd4ad1679b375b529>) -> Float",
    )?;
    ensure_exprs!(&ctx, OptionalField);
    Ok(())
}

#[test]
fn lowers_never_rest_strict_function_spread_call() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
type StrictFunction = (...args: never) => unknown;

function callStrict(fn: StrictFunction, args: readonly unknown[]): unknown {
  return fn(...args);
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;

    ensure!(
        ctx.krate
            .bodies
            .iter()
            .flat_map(|body| body.exprs.iter())
            .any(|expr| matches!(expr.kind, ExprKind::ClosureCall { .. }))
    );
    Ok(())
}

#[test]
fn allows_strict_function_as_function_argument() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
type StrictFunction = (...args: never) => unknown;

function dataLast(fn: StrictFunction, args: readonly unknown[]): unknown {
  return fn(...args);
}

function purry(fn: StrictFunction, args: readonly unknown[]): unknown {
  return dataLast(fn, args);
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;

    ensure!(
        ctx.krate
            .bodies
            .iter()
            .flat_map(|body| body.exprs.iter())
            .any(|expr| matches!(expr.kind, ExprKind::Call { .. }))
    );
    Ok(())
}

#[test]
fn lowers_parenthesized_callable_intersection_type_surface() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
type LazyFn = (value: unknown) => unknown;
type LazyMeta = { readonly single?: boolean };
export type LazyDefinition = {
  readonly lazy: LazyMeta & ((...args: any) => LazyFn);
  readonly lazyArgs: readonly unknown[];
};
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;

    ensure!(
        ctx.krate
            .types
            .all()
            .iter()
            .any(|ty| matches!(ty, Type::Function(function) if function.params.len() == 1))
    );
    Ok(())
}

#[test]
fn keeps_callable_alias_intersections_callable_after_reference() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
type LazyEvaluator<T = unknown, R = T> = (
  item: T,
  index: number,
  data: readonly T[],
) => R;

type PreparedLazyFunction<T> = LazyEvaluator<T> & {
  index: number;
  items: T[];
};

function processItem(lazyFn: PreparedLazyFunction<number>): number {
  const { index, items } = lazyFn;
  return lazyFn(1, index, items);
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;

    ensure!(
        ctx.krate
            .bodies
            .iter()
            .flat_map(|body| body.exprs.iter())
            .any(|expr| matches!(expr.kind, ExprKind::ClosureCall { .. })),
        "expected callable intersection alias references to lower as closure calls",
    );
    Ok(())
}

#[test]
fn narrows_typeof_function_out_of_callable_tuple_union() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
const labels = { asc: true, desc: false } as const;

type Projection<T> = (value: T) => string;
type OrderRule<T> =
  | Projection<T>
  | readonly [projection: Projection<T>, direction: keyof typeof labels];

function projector<T>(primaryRule: OrderRule<T>): Projection<T> {
  return typeof primaryRule === "function" ? primaryRule : primaryRule[0];
}

function direction<T>(primaryRule: OrderRule<T>): string {
  return "function" !== typeof primaryRule ? primaryRule[1] : "asc";
}
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;

    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "projector",
        "projector<T>(primary_rule: fn(T) -> String | (fn(T) -> String, String)) -> fn(T) -> String",
    )?;
    ensure_signature(
        &ctx,
        "direction",
        "direction<T>(primary_rule: fn(T) -> String | (fn(T) -> String, String)) -> String",
    )?;
    ensure_exprs!(&ctx, TupleIndex, TypeofValue, UnknownIs);
    Ok(())
}

#[test]
fn calls_callable_branch_of_union_local_and_nested_result() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
type Curried = ((value: number) => Curried | string) | string;

function run(fn: Curried): string {
  const first = fn(3);
  return first(2) as string;
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;

    let closure_calls = ctx
        .krate
        .bodies
        .iter()
        .flat_map(|body| body.exprs.iter())
        .filter(|expr| matches!(expr.kind, ExprKind::ClosureCall { .. }))
        .count();
    ensure_eq!(closure_calls, 2);
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn calls_overloaded_interface_call_signature_by_argument_count() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
interface Step1 {
  (): Step1;
  (value: number): string;
}

interface Step2 {
  (): Step2;
  (value: number): Step1;
  (value: number, next: number): string;
}

function run(fn: Step2): string {
  const first = fn(2);
  return first(1);
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;

    let closure_calls = ctx
        .krate
        .bodies
        .iter()
        .flat_map(|body| body.exprs.iter())
        .filter(|expr| matches!(expr.kind, ExprKind::ClosureCall { .. }))
        .count();
    ensure_eq!(closure_calls, 2);
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

/// Find the `Type::Function` stored in an interface field by field name.
fn interface_field_function(
    ctx: &HirCtx,
    interface_name: &str,
    field_name: &str,
) -> Option<smelt_hir::FunctionType> {
    ctx.krate.items.iter().find_map(|item| {
        let Item::Interface(interface) = item else {
            return None;
        };
        if ctx.krate.symbols.get(interface.name) != Some(interface_name) {
            return None;
        }
        interface.fields.iter().find_map(|field| {
            if ctx.krate.symbols.get(field.name) != Some(field_name) {
                return None;
            }
            match ctx.krate.types.get(field.ty) {
                Some(Type::Function(function)) => Some(function.clone()),
                _ => None,
            }
        })
    })
}

#[test]
fn preserves_optional_and_rest_arity_on_interface_method_field() -> Result<(), String> {
    // A callable interface method with a trailing optional parameter and a rest
    // parameter must surface its source arity on the generated callable field:
    // `required_params` stops at the first optional parameter and `rest` marks
    // the packed tail. Regression for issue #53 where interface method fields
    // hardcoded `rest: None, required_params: None`, masking the real arity.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
interface Logger {
  log(message: string, level?: string, ...extra: string[]): void;
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    let function = interface_field_function(&ctx, "Logger", "log")
        .ok_or_else(|| "missing Logger.log callable field".to_owned())?;
    // params: [message, Optional<level>, List<extra>]
    ensure_eq!(function.params.len(), 3);
    ensure_eq!(function.rest, Some(2));
    ensure_eq!(function.required_params, Some(1));
    ensure!(matches!(
        ctx.krate.types.get(function.params[1]),
        Some(Type::Optional(..))
    ));
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn narrows_optional_local_after_nullish_default_assignment() -> Result<(), String> {
    // `x = x ?? default` (defaulting an optional parameter) narrows `x` to its
    // non-optional inner type for later reads in the same flow. A subsequent
    // `let i = x` must bind a concrete `number`, not `Option<number>`, or the
    // generated `i = i + 1` assignment mismatches (es-toolkit indexOf/findLast
    // E0308: expected `Option<f64>`, found `f64`).
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export function idx<T>(array: T[], fromIndex?: number): number {
  fromIndex = fromIndex ?? 0;
  let i = fromIndex;
  i = i + 1;
  return i;
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let function = named_function_item(&ctx, module, "idx")?;
    let body = function_body(&ctx, function)?;
    let has_float_i = body.locals.iter().any(|local| {
        local
            .name
            .and_then(|name| ctx.krate.names.get(name))
            .is_some_and(|name| name == "i")
            && matches!(ctx.krate.types.get(local.ty), Some(Type::Float | Type::Int))
    });
    ensure!(
        has_float_i,
        "expected `i` to bind a concrete numeric type after the nullish default",
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn flattens_nested_union_from_composed_type_alias() -> Result<(), String> {
    // Composing a union-typed alias (`Criterion` = A | B | null) with another
    // arm (`Criterion | { ... }`) must produce a *flat* union. A nested union
    // arm would be treated atomically by typeof/nullish narrowing and coercion,
    // e.g. `typeof x === 'function'` narrowing would drop the whole inner union
    // (losing `PropertyKey` and `PropertyKey[]`) and collapse to just the object
    // arm. This is the root cause of the es-toolkit `orderBy` E0308 family
    // (`expected String, found SmeltRecord`).
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
type Criterion<T> = ((item: T) => unknown) | PropertyKey | PropertyKey[] | null | undefined;
export function pick<T>(
  criterion: Criterion<T> | { key: PropertyKey; path: string[] },
  object: T,
): T {
  return object;
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let function = named_function_item(&ctx, module, "pick")?;
    let Some(Type::Union(items)) = ctx.krate.types.get(function.params[0].ty) else {
        return Err("expected the composed criterion parameter to be a union".to_owned());
    };
    for &item in items {
        ensure!(
            !matches!(ctx.krate.types.get(item), Some(Type::Union(_))),
            "composed union alias must be flat: found a nested union arm",
        );
    }
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn preserves_required_arity_on_callable_type_alias() -> Result<(), String> {
    // A callable type alias `(a, b?) => T` must record its required arity so
    // under-application through the alias stays typed. Previously
    // `callable_type_to_hir` set `required_params: None`, defaulting consumers
    // to `params.len()` and rejecting or erasing legal partial calls.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
interface Holder {
  handler: (first: number, second?: number) => number;
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    let function = interface_field_function(&ctx, "Holder", "handler")
        .ok_or_else(|| "missing Holder.handler callable field".to_owned())?;
    ensure_eq!(function.params.len(), 2);
    ensure_eq!(function.required_params, Some(1));
    ensure!(matches!(
        ctx.krate.types.get(function.params[1]),
        Some(Type::Optional(..))
    ));
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn types_curried_under_application_through_callable_field_signature() -> Result<(), String> {
    // A curried factory whose returned callable declares an optional trailing
    // parameter can be under-applied with zero arguments. Because the arity is
    // now statically known, the call lowers to a typed `ClosureCall` (with the
    // omitted optional synthesized as a typed `None`) instead of routing through
    // the erased arity-short fallback. The HIR must validate cleanly.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
interface Curried {
  (seed: number): Inner;
}

interface Inner {
  (value?: number): number;
}

function run(make: Curried): number {
  const inner = make(1);
  return inner();
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    let closure_calls = ctx
        .krate
        .bodies
        .iter()
        .flat_map(|body| body.exprs.iter())
        .filter(|expr| matches!(expr.kind, ExprKind::ClosureCall { .. }))
        .count();
    // `make(1)` and `inner()` both lower to typed closure calls.
    ensure_eq!(closure_calls, 2);
    // No expression should have been erased to `Unknown` for the under-applied
    // `inner()` call: its result type is the declared `number` return.
    let erased_calls = ctx
        .krate
        .bodies
        .iter()
        .flat_map(|body| body.exprs.iter())
        .filter(|expr| {
            matches!(expr.kind, ExprKind::ClosureCall { .. })
                && matches!(ctx.krate.types.get(expr.ty), Some(Type::Unknown))
        })
        .count();
    ensure_eq!(erased_calls, 0);
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn missing_required_param_before_rest_slot_erases_under_application() -> Result<(), String> {
    // Regression for the review of issue #53: a rest slot only absorbs the
    // surplus tail *after* the required prefix, so it can never satisfy a
    // missing required argument. `make(1)()` under-applies a returned
    // `(first: number, ...rest: string[]) => number` with zero arguments —
    // `first` is required, so this is not statically typed under-application and
    // must route through the erased arity-independent ABI (result `Unknown`),
    // never synthesize a typed `None` for the non-optional `first`.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
interface Factory {
  (seed: number): Handler;
}

interface Handler {
  (first: number, ...rest: string[]): number;
}

function run(make: Factory): number {
  return make(1)();
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    // The under-applied `make(1)()` call is erased: its result type is `Unknown`
    // rather than the declared `number` return, and no typed `None` is packed.
    let erased_under_applied = ctx
        .krate
        .bodies
        .iter()
        .flat_map(|body| body.exprs.iter())
        .filter(|expr| {
            matches!(expr.kind, ExprKind::ClosureCall { .. })
                && matches!(ctx.krate.types.get(expr.ty), Some(Type::Unknown))
        })
        .count();
    ensure_eq!(erased_under_applied, 1);
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_unhinted_function_expression_object_property_as_unknown_callable() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function build(args: { callback?: unknown }): unknown {
  return args.callback;
}

const result = build({
  callback: function (value) {
    return Number(value) - 1;
  },
});
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;

    ensure!(
        ctx.krate
            .bodies
            .iter()
            .flat_map(|body| body.exprs.iter())
            .any(|expr| matches!(expr.kind, ExprKind::Closure { .. })),
        "expected unhinted function expression property to lower as a closure",
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_annotated_arrow_const_with_callable_alias_hint() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
type LocalizeFn<Value> = (value: Value, options?: { unit?: string }) => string;

const ordinalNumber: LocalizeFn<number> = (dirtyNumber, options) => {
  const number = Number(dirtyNumber);
  const unit = options?.unit;
  return unit ? String(number) : "0";
};
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;

    ensure!(
        ctx.krate
            .types
            .all()
            .iter()
            .any(|ty| matches!(ty, Type::Function(function) if function.params.len() == 2))
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn ignores_browser_guarded_describe_branch_and_skipped_test() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
import { describe, it, expect } from "vitest";

describe("browser guard", () => {
  if (typeof window !== "undefined") {
    it("browser only", () => {
      document.body.append("x");
    });
  } else {
    it.skip("browser only", () => {});
  }

  it("native", () => {
    expect(1).toBe(1);
  });
});
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;

    let tests = ctx
        .krate
        .items
        .iter()
        .filter(|item| matches!(item, Item::Function(function) if function.is_test))
        .count();
    ensure_eq!(tests, 1);
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_for_each_statement_with_tuple_destructuring_param() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r#"
import { describe, it, expect } from "vitest";

describe("forEach", () => {
  it("destructures tuple cases", () => {
    [
      ["do", "1er"],
      ["do M", "1er 1"],
    ].forEach(([formatString, expectedResult]) => {
      expect(formatString).toBe(formatString);
      expect(expectedResult).toBe(expectedResult);
    });
  });
});
"#),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "test_foreach_destructures_tuple_cases",
        "test_foreach_destructures_tuple_cases() -> None",
    )?;
    ensure_exprs!(&ctx, Index, ListLit);
    ensure_no_exprs!(&ctx, ListCallback);
    Ok(())
}

#[test]
fn lowers_module_symbol_const_used_by_generic_const_arrow() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
const Marker = Symbol("marker");
const read = <T>(): T => Marker as T;
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;

    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, SymbolUnique);
    ensure_signature(&ctx, "read", "read<T>() -> T")?;
    Ok(())
}

#[test]
fn captures_type_assertion_wrapped_closure_values() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
export function read(value: unknown): () => string {
  const local = "value";
  return () => local as string;
}
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;

    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "read", "read(value: Unknown) -> fn() -> String")?;
    ensure_exprs!(&ctx, Closure);
    Ok(())
}

#[test]
fn lowers_async_arrow_expression_object_property() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
type AsyncCaller = {
  readonly call: (...params: number[]) => Promise<void>;
};

export function makeCaller(): AsyncCaller {
  return {
    call: async (...params: number[]): Promise<void> =>
      new Promise<void>((resolve) => setTimeout(resolve, 1)),
  };
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;

    let async_closure_body = ctx.krate.bodies.iter().any(|body| {
        body.exprs.iter().any(|expr| {
            let ExprKind::Closure(closure) = &expr.kind else {
                return false;
            };
            let Some(Type::Function(function)) = ctx.krate.types.get(expr.ty) else {
                return false;
            };
            function.is_async
                && matches!(
                    ctx.krate.types.get(closure.return_ty),
                    Some(Type::Future(_))
                )
                && ctx
                    .krate
                    .bodies
                    .get(closure.body.0 as usize)
                    .is_some_and(|body| body.async_state_machine().is_some())
        })
    });
    ensure!(
        async_closure_body,
        "expected object-property async arrow to lower as an async closure"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_function_local_arrow_forward_references() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export function run(): void {
  const first = (): void => {
    second();
  };
  const second = (): void => {};
  first();
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;

    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "run", "run() -> None")?;
    ensure_exprs!(&ctx, Closure, ClosureCall);
    Ok(())
}

#[test]
fn lowers_nullish_assignment_on_optional_locals() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export function read(value: number | undefined): number | undefined {
  const now = 1;
  value ??= now;
  return value;
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;

    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "read",
        "read(value: Optional<Float>) -> Optional<Float>",
    )?;
    ensure_exprs!(&ctx, BinOp);
    Ok(())
}

#[test]
fn lowers_logical_or_assignment_as_a_conditional_store() -> Result<(), String> {
    // `value ||= 3` is `value || (value = 3)`: the STORE is what the test
    // guards, not the value. Lowering it as the unconditional
    // `value = (value ? value : 3)` was observationally equivalent for a local
    // but wrong for a record element, where storing the value the test rejected
    // CREATES a key that JavaScript leaves absent (`rec[k] &&= 9`), so the
    // shape asserted here is the branch.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export function initialize(value: number): number {
  value ||= 3;
  return value;
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = function_body(&ctx, function_item(&ctx, module, 0)?)?;

    let stmt_at = |stmt: smelt_hir::StmtId| {
        body.stmts
            .get(usize::try_from(stmt.0).unwrap_or(usize::MAX))
    };
    let stores_conditionally = body.stmts.iter().any(|stmt| match stmt {
        Stmt::If {
            then_block,
            else_block,
            ..
        } => {
            else_block.is_none()
                && body
                    .blocks
                    .get(usize::try_from(then_block.0).unwrap_or(usize::MAX))
                    .is_some_and(|then| {
                        then.stmts
                            .iter()
                            .filter_map(|stmt| stmt_at(*stmt))
                            .any(|stmt| matches!(stmt, Stmt::Assign { .. }))
                    })
        }
        _ => false,
    });
    ensure!(
        stores_conditionally,
        "expected ||= to store only in the branch its test selects"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn destructures_fields_from_union_intersection_aliases() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
type Timing =
  | ({ readonly triggerAt?: "end" } & (
      | { readonly minGapMs: number }
      | {
          readonly minQuietPeriodMs?: number;
          readonly maxBurstDurationMs?: number;
          readonly minGapMs?: never;
        }
    ))
  | {
      readonly triggerAt: "start" | "both";
      readonly minQuietPeriodMs?: number;
      readonly maxBurstDurationMs?: number;
      readonly minGapMs?: number;
    };

type Options<R> = {
  readonly reducer?: (accumulator: R | undefined) => R;
} & Timing;

export function read<R>({ minQuietPeriodMs }: Options<R>): number {
  return minQuietPeriodMs ?? 0;
}
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;

    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "read",
        "read<R>(__param0: SmeltRecord78d43e315daf7afc<R> | SmeltRecord1b76ba318a08b3fd<R> | \
         SmeltRecordd9bc82b44454e505<R>) -> Float",
    )?;
    ensure_exprs!(&ctx, OptionalCoalesce);
    ensure!(
        crate_has_field(&ctx, "min_quiet_period_ms"),
        "no read of field `min_quiet_period_ms`"
    );
    Ok(())
}

#[test]
fn infers_function_parameter_types_from_defaults() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export function delay(wait = 0): number {
  return wait + 1;
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;

    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    // Corrected expectation. Old: `delay(wait: Float)`, the zero-default
    // ABI, which relied on an omitted argument converting to `0`. New: the
    // type is still inferred from the default (`number`), and `= 0` takes the
    // ordinary defaulted ABI, because the `number` carrier spells `undefined`
    // as the hole and JavaScript applies the default to `undefined`
    // (`initializer_is_type_zero_default`; example
    // `188_nested_function_parameter_defaults`, which printed `NaN` for an
    // omitted `c = 0` through a function value under the old ABI).
    ensure_signature(&ctx, "delay", "delay(wait: Optional<Float>) -> Float")?;
    ensure_exprs!(&ctx, BinOp);
    Ok(())
}

#[test]
fn lowers_console_members_inside_test_callbacks() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
import { it } from "vitest";

it("logs diagnostic output", () => {
  console.log("starting");
  console.warn("fallback");
  console.error("failed");
});
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "test_logs_diagnostic_output",
        "test_logs_diagnostic_output() -> None",
    )?;
    ensure_exprs!(&ctx, Call);
    Ok(())
}

#[test]
fn lowers_vitest_spy_on_console_mock_lifecycle() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
import { beforeEach, afterEach, describe, it, vi } from "vitest";
import type { MockInstance } from "vitest";

describe("console.warn", () => {
  let warn: MockInstance;

  beforeEach(() => {
    warn = vi.spyOn(console, "warn").mockImplementation(() => undefined);
  });

  afterEach(() => {
    warn.mockRestore();
  });

  it("runs", () => {
    console.warn("hidden");
  });
});
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "test_console_warn_runs",
        "test_console_warn_runs() -> None",
    )?;
    ensure_exprs!(&ctx, VitestSpyOn, Closure);
    Ok(())
}

#[test]
fn lowers_vitest_fake_timers_to_date_now_mock_state() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
import { vi } from "vitest";

vi.useFakeTimers({ now: new Date(2020, 0, 1) });
vi.setSystemTime(new Date(2020, 0, 2));
const now = Date.now();
vi.useRealTimers();
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::DateSetNow { .. }))
    );
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::DateResetNow))
    );
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::DateNow))
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_object_has_own_methods() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
const mapping: Record<string, number> = { a: 1, b: 2 };
const first = Object.hasOwn(mapping, "a");
const second = mapping.hasOwnProperty("b");
function generic<T>(value: T, key: string): boolean {
  return Object.hasOwn(value, key);
}
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;

    ensure!(
        body.exprs
            .iter()
            .filter(|expr| matches!(expr.kind, ExprKind::DictContainsKey { .. }))
            .count()
            == 2
    );
    let generic_body = function_body(&ctx, function_item(&ctx, module, 0)?)?;
    ensure!(
        generic_body
            .exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::DictContainsKey { .. }))
    );
    Ok(())
}

#[test]
fn lowers_computed_destructuring_key_with_type_assertion() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function pick<T>(value: T, key: string): unknown {
  const { [key as keyof T]: picked } = value;
  return picked;
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = function_body(&ctx, function_item(&ctx, module, 0)?)?;

    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::Index { .. }))
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_generic_record_key_aliases_for_later_instantiation() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
type UpsertProp<T, K extends PropertyKey, V> = T & Record<K, V>;
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    ensure_eq!(module.items.len(), 1);
    // Old requirement: `Record<K, V>` kept `K` as the dict key so a later
    // substitution could thread it. New requirement: a type-parameter key is
    // the property-key record key (`Type::PropKey`): whatever `K` a caller
    // binds, the record stores `ToPropertyKey` of each key, so the key type
    // no longer depends on `K` (keeping `K` stored raw keys, `1` beside
    // `'1'`). The value type still substitutes.
    ensure!(
        ctx.krate.types.all().iter().any(|ty| matches!(
            ty,
            Type::Dict(key, value)
                if matches!(ctx.krate.types.get(*key), Some(Type::PropKey))
                    && matches!(ctx.krate.types.get(*value), Some(Type::TypeParam { .. }))
        )),
        "expected generic Record<K, V> to be a property-key record over V",
    );
    Ok(())
}

#[test]
fn normalizes_record_property_key_surfaces() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r#"
type NumberRecord = Record<number, string>;
type LiteralRecord = Record<123 | "name", boolean>;
type PropertyKeyRecord = Record<PropertyKey, unknown>;
type ConditionalRecord<T extends boolean> = Record<T extends true ? number : string, string>;
type UnionRecord = Record<number, string> | Record<string, number>;
"#),
        &mut ctx,
    )?;

    let has_string_keyed_record = ctx.krate.types.all().iter().any(|ty| {
        matches!(
            ty,
            Type::Dict(key, _) if matches!(ctx.krate.types.get(*key), Some(Type::String))
        )
    });
    ensure!(
        has_string_keyed_record,
        "expected concrete Record key surfaces to normalize to string-key dictionaries",
    );
    Ok(())
}

#[test]
fn lowers_template_literal_tuple_element_types() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
type Entry = readonly [`testing_${string}`, boolean];
type Entries = readonly Entry[];
type BigIntLiterals = 1n | 2n | 3n;
"),
        &mut ctx,
    )?;
    ensure!(
        ctx.krate
            .types
            .all()
            .iter()
            .any(|ty| matches!(ty, Type::Tuple(items) if items.iter().any(|item| matches!(ctx.krate.types.get(*item), Some(Type::String))))),
        "expected template literal tuple keys to lower as strings",
    );
    Ok(())
}

#[test]
fn lowers_all_four_uri_transcoding_globals_called_and_as_values() -> Result<(), String> {
    // Only `encodeURI` was modeled. `encodeURIComponent`, `decodeURI` and
    // `decodeURIComponent` were rejected as `unresolved identifier` whether
    // called or passed as a value, even though all four are ECMA-262 §19.2.6
    // and differ only in which character set they treat as structure. Hono's
    // `utils/url.ts` needs all of the shapes below.
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
type Coder = (value: string) => string;

const apply = (value: string, coder: Coder): string => coder(value);

export const encoded = (value: string): string => encodeURI(value);
export const encodedComponent = (value: string): string => encodeURIComponent(value);
export const decoded = (value: string): string => decodeURI(value);
export const decodedComponent = (value: string): string => decodeURIComponent(value);

export const viaValue = (value: string): string => apply(value, decodeURI);

// A module const aliasing a global under a shorter name — the shape that
// reported `exported const expression references unresolved const`, because
// the exported-const path demanded a foldable LITERAL and a function is not
// one.
export const decodeURIComponent_ = decodeURIComponent;
export const viaAlias = (value: string): string => apply(value, decodeURIComponent_);
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    // Each variant must be distinguishable in the IR: one node with a wrong
    // `op` would compile and produce a plausible but wrong string.
    let ops = ctx
        .krate
        .bodies
        .iter()
        .flat_map(|body| body.exprs.iter())
        .filter_map(|expr| match expr.kind {
            ExprKind::UriTranscode { op, .. } => Some(op),
            _ => None,
        })
        .collect::<Vec<_>>();
    for expected in [
        smelt_hir::UriTranscodeOp::Encode,
        smelt_hir::UriTranscodeOp::EncodeComponent,
        smelt_hir::UriTranscodeOp::Decode,
        smelt_hir::UriTranscodeOp::DecodeComponent,
    ] {
        ensure!(
            ops.contains(&expected),
            "expected a UriTranscode node for {expected:?}, saw {ops:?}",
        );
    }
    Ok(())
}

#[test]
fn lowers_truthiness_guard_over_a_union_of_object_arms() -> Result<(), String> {
    // Only seven values are falsy in JavaScript and none of them is an object,
    // so a union whose every arm is an object has no falsy inhabitant. The
    // truthiness lowering knew that for a single object type but not for a
    // union of them, and rejected the guard: "condition expression must be
    // boolean or optional (got Some(Union(..)))". Hono's router
    // `Result<T> = [[T, ParamIndexMap][], ParamStash] | [[T, Params][]]` is the
    // shape; a non-nullishable one now folds to the constant `true`, and the
    // optional form keeps the presence test.
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
type Slots = [string, string] | [string];

export function reached(value: Slots): string {
  if (value) {
    return 'truthy';
  }
  return 'falsy';
}

export function reachedOptional(value: Slots | undefined): string {
  if (value) {
    return 'present';
  }
  return 'absent';
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "reached",
        "reached(value: (String, String) | (String)) -> String",
    )?;
    ensure_signature(
        &ctx,
        "reached_optional",
        // Old requirement: `(String, String) | (String) | None`. Two present
        // arms and a nullish one are the optional of the present union.
        "reached_optional(value: Optional<(String, String) | (String)>) -> String",
    )?;
    ensure_exprs!(&ctx, PrimitiveCast);
    Ok(())
}

#[test]
fn lowers_tuple_elements_that_are_ordinary_types() -> Result<(), String> {
    // `TSTupleElement` inherits every `TSType` variant, so a tuple element that
    // is not one of the tuple-only forms (optional, rest, named member) is an
    // ordinary type. The tuple-element lowering used to enumerate its own
    // subset of those variants and reject the rest — an INTERSECTION element
    // was refused ("tuple element type is not lowered yet: TSIntersectionType")
    // even though `ts_type_to_hir` had lowered intersections for a long time.
    // The rest-parameter tuple below is the shape Hono's `types.ts` writes for
    // its middleware-plus-handler overloads.
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
interface Named { name: string }
interface Tagged { tag: number }

type Pair = [Named & Tagged, Named];

export function first(pair: Pair): string {
  return pair[0].name;
}

export function apply(...handlers: [Named & Tagged, Named]): number {
  return handlers[0].tag;
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, TupleIndex, TupleLit);
    ensure!(crate_has_field(&ctx, "name"), "no read of field `name`");
    ensure!(crate_has_field(&ctx, "tag"), "no read of field `tag`");
    Ok(())
}

#[test]
fn lowers_top_level_arrow_const_used_by_later_function() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
const compare = (left: number, right: number): number => left - right;

function sortValues(values: number[]): number[] {
  return values.toSorted(compare);
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = function_body(&ctx, function_item(&ctx, module, 1)?)?;

    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::ListSort { .. }))
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_object_static_function_references() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function useUnary(fn: (value: unknown) => unknown): unknown {
  return fn([]);
}

function useBinary(fn: (left: unknown, right: unknown) => boolean): boolean {
  return fn(1, 1);
}

const entries = useUnary(Object.entries);
const values = useUnary(Object.values);
const keys = useUnary(Object.keys);
const rebuilt = useUnary(Object.fromEntries);
const same = useBinary(Object.is);
const owned = useBinary(Object.hasOwn);
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    let closure_count = body
        .exprs
        .iter()
        .filter(|expr| matches!(expr.kind, ExprKind::Closure(_)))
        .count();
    ensure!(
        closure_count >= 6,
        "expected Object static member references to lower as callables",
    );
    Ok(())
}

#[test]
fn lowers_callback_typeof_expression_values() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
const values = ["a", "b"].map((item) => typeof item);
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    ensure!(
        body.exprs.iter().any(|expr| matches!(
            &expr.kind,
            ExprKind::ListCallback {
                op: ListCallbackOp::Map,
                ..
            }
        )),
        "expected callback typeof expression to lower inside array map",
    );
    Ok(())
}

#[test]
fn lowers_object_spread_literals_as_ordered_assignments() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
const base: Record<string, number> = { a: 1, b: 2 };
const merged: Record<string, number> = { ...base, b: 3, c: 4 };
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::DictAssign { .. })),
        "expected object spread to lower to an ordered dictionary assignment",
    );
    Ok(())
}

#[test]
fn lowers_generic_object_spread_with_computed_key() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
type UpsertProp<T, K extends PropertyKey, V> = T & Record<K, V>;
export const addPropImplementation = <T, K extends PropertyKey, V>(
  obj: T,
  prop: K,
  value: V,
): UpsertProp<T, K, V> => ({ ...obj, [prop]: value });
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    let function = ctx
        .krate
        .items
        .iter()
        .find_map(|item| match item {
            Item::Function(function) => Some(function),
            _ => None,
        })
        .ok_or_else(|| "missing lowered function".to_owned())?;
    let body = function_body(&ctx, function)?;
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::DictAssign { .. })),
        "expected generic spread and computed key to lower through DictAssign",
    );
    Ok(())
}

#[test]
fn lowers_optional_object_spread_for_option_bags() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
interface Options {
  value?: number;
}

function merge(options?: Options): Record<string, number> {
  return { ...options, value: 1 };
}
"),
        &mut ctx,
    )?;
    let _ = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "merge",
        "merge(options: Optional<Options>) -> Dict<String, Float>",
    )?;
    ensure_exprs!(&ctx, DictAssign);
    Ok(())
}

#[test]
fn lowers_conditional_object_spread_sources() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function merge(maxWait: number | undefined): Record<string, number> {
  return {
    minQuietPeriodMs: 0,
    ...(maxWait !== undefined && { maxBurstDurationMs: maxWait }),
  };
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let function = module
        .items
        .iter()
        .find_map(|item| match ctx.krate.items.get(item.0 as usize)? {
            Item::Function(function) => Some(function),
            _ => None,
        })
        .ok_or_else(|| "missing lowered function".to_owned())?;
    let body = function_body(&ctx, function)?;

    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::Conditional { .. })),
        "expected conditional object spread source to lower as a conditional record",
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_ternary_object_spread_sources_with_record_context() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
function merge(trailing: boolean, leading: boolean): Record<string, string> {
  return {
    mode: "wait",
    ...(trailing
      ? leading
        ? { triggerAt: "both" }
        : { triggerAt: "end" }
      : { triggerAt: "start" }),
  };
}
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;

    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "merge",
        "merge(trailing: Bool, leading: Bool) -> Dict<String, String>",
    )?;
    ensure_exprs!(&ctx, Conditional, DictAssign);
    Ok(())
}

#[test]
fn lowers_type_assertion_call_arguments_with_asserted_object_type() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function readA(value: Record<string, string>): string {
  return value.a;
}
const result = readA({} as { a: string });
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    ensure!(
        body.exprs.iter().any(|expr| matches!(
            expr.kind,
            ExprKind::DictLit(_)
                if matches!(ctx.krate.types.get(expr.ty), Some(Type::Dict(_, value)) if ctx.krate.types.get(*value) == Some(&Type::String))
        )),
        "expected asserted object call argument to use the asserted object type",
    );
    Ok(())
}

#[test]
fn lowers_vitest_expect_type_of_as_type_only_noop() -> Result<(), String> {
    let source = ts!(r#"
import { expectTypeOf, test } from "vitest";

test("type assertion", () => {
  const result = {} as { a: string };
  expectTypeOf(result).toEqualTypeOf<{ a: string }>();
  expectTypeOf(result).toEqualTypeOf<{ [Symbol.iterator]: string }>();
});
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_path_ok(source, "src/type.test-d.ts", &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let function = function_item(&ctx, module, 0)?;
    let body = function_body(&ctx, function)?;
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::Literal(Literal::None))),
        "expected type-test assertion to lower to a no-op expression",
    );
    Ok(())
}

#[test]
fn lowers_json_stringify_call() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
const values: number[] = [1, 2];
const text = JSON.stringify(values);
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;

    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::JsonStringify { .. })),
        "expected JSON.stringify lowering",
    );
    Ok(())
}

#[test]
fn lowers_json_stringify_with_optional_union_fields() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
const result: {
  license?: string | null;
  error?: string;
  lastCheckAt?: number;
} = { lastCheckAt: Date.now() };

const text = JSON.stringify(result);
"),
        &mut ctx,
    )?;
    ensure_exprs!(&ctx, JsonStringify, DateNow);
    Ok(())
}

#[test]
fn captures_unannotated_module_let_literals_in_arrow_functions() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
let initialized = false;

const init = () => {
  if (initialized) {
    return;
  }

  initialized = true;
};
"),
        &mut ctx,
    )?;
    ensure_exprs!(&ctx, GlobalGet, GlobalSet, Closure);
    Ok(())
}

/// `path.join`/`path.resolve` through a default import lower to the modeled
/// host calls (they once lowered to an empty string literal, then blocked).
/// `host_module_tests.rs` carries the rest of the coverage for this surface.
#[test]
fn node_path_join_and_resolve_static_calls_lower() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
import path from 'path';

const configPath = path.join('/tmp', '.strapi-updater.json');
const resourcePath = path.resolve('/srv', '../resources/key.pub');
"),
        &mut ctx,
    )?;
    ensure!(
        crate_has_expr(&ctx, |kind| matches!(
            kind,
            ExprKind::HostModuleCall {
                op: smelt_hir::HostModuleOp::Path(smelt_hir::PathOp::Resolve),
                ..
            }
        )),
        "path.resolve must lower to the node:path host call"
    );
    Ok(())
}

#[test]
fn lowers_json_parse_call() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
const text = "[1,2]";
const values = JSON.parse<number[]>(text);
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;

    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::JsonParse { .. })),
        "expected JSON.parse lowering",
    );
    Ok(())
}

#[test]
fn lowers_untyped_json_parse_to_unknown_record() -> Result<(), String> {
    // Requirement corrected. OLD: an untyped `JSON.parse(text)` lowers to a
    // string-keyed record (`Dict<String, Unknown>`). NEW: it lowers to
    // `Unknown`, the erased carrier. Evidence: TypeScript types the call `any`,
    // and the value is whatever the text holds — `JSON.parse('null')` is
    // `null`, `JSON.parse('3')` a number, `JSON.parse('[1]')` an array. The
    // record type coerced every non-object document into `{}`, so
    // `body === null` validation never fired (Hono's `c.req.json()`; runtime
    // fixture `json_parse_any_value` compares against Node). The guarantee
    // this test exists for — an untyped parse lowers to a `JsonParse` with an
    // erased result rather than failing — is kept; a source that knows the
    // shape still gets its typed target through `JSON.parse<T>`, checked below.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
const text = "{\"enabled\":true}";
const values = JSON.parse(text);
const typed = JSON.parse<Record<string, boolean>>(text);
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;

    ensure!(
        body.exprs.iter().any(|expr| {
            matches!(expr.kind, ExprKind::JsonParse { .. })
                && matches!(ctx.krate.types.get(expr.ty), Some(Type::Unknown))
        }),
        "expected untyped JSON.parse to lower to the erased `unknown` carrier",
    );
    ensure!(
        body.exprs.iter().any(|expr| {
            matches!(expr.kind, ExprKind::JsonParse { .. })
                && matches!(ctx.krate.types.get(expr.ty), Some(Type::Dict(_, _)))
        }),
        "expected JSON.parse<Record<..>> to keep its typed record target",
    );
    Ok(())
}

#[test]
fn lowers_json_parse_with_erased_text_argument() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
const parseStored = (result: any) => (result ? JSON.parse(result.value) : result);
const parseTyped = (result: any) => JSON.parse<Record<string, unknown>>(result.value);
"),
        &mut ctx,
    )?;
    ensure_exprs!(&ctx, JsonParse, Conditional);
    ensure!(crate_has_field(&ctx, "value"), "no read of field `value`");
    Ok(())
}

#[test]
fn lowers_json_parse_with_assertion_target() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
interface ServerConfig {
  host: string;
  port: number;
}

const text = "{\"host\":\"localhost\",\"port\":1337}";
const config = JSON.parse(text) as ServerConfig;
const bag = JSON.parse(text) as Record<string, unknown>;
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;

    ensure_eq!(
        body.exprs
            .iter()
            .filter(|expr| matches!(
                expr.kind,
                ExprKind::JsonParse {
                    target: Some(_),
                    ..
                }
            ))
            .count(),
        2
    );
    Ok(())
}

/// The declared type each `JSON.parse` in the crate decodes into, rendered,
/// sorted; untyped (dynamic) parses render as `dynamic`.
fn json_parse_targets(ctx: &HirCtx) -> Vec<String> {
    let mut targets = ctx
        .krate
        .bodies
        .iter()
        .flat_map(|body| body.exprs.iter())
        .filter_map(|expr| match expr.kind {
            ExprKind::JsonParse {
                target: Some(_), ..
            } => Some(smelt_hir::type_display(&ctx.krate, expr.ty)),
            ExprKind::JsonParse { target: None, .. } => Some("dynamic".to_owned()),
            _ => None,
        })
        .collect::<Vec<_>>();
    targets.sort();
    targets
}

/// Every source position that declares the type an untyped `JSON.parse` value
/// enters -- a variable annotation, a parameter, a return type, `as T` and
/// `JSON.parse<T>` -- makes the parse a typed entry boundary decoded into that
/// type (Bun `--aot`'s "throws a `TypeError` where it enters typed code").
/// Parses with no declared target, or whose context is `unknown`, stay dynamic.
#[test]
fn json_parse_takes_its_declared_target_from_every_entry_position() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r#"
interface Point { x: number; y: number }
function sum(p: Point): number { return p.x + p.y; }
function load(text: string): Point { return JSON.parse(text); }
const annotated: Point = JSON.parse('{"x":1,"y":2}');
const argument = sum(JSON.parse('{"x":1,"y":2}'));
const asserted = JSON.parse('[1]') as number[];
const explicit = JSON.parse<[number, string]>('[1,"a"]');
const loose = JSON.parse('{"a":1}');
const opaque: unknown = JSON.parse('1');
"#),
        &mut ctx,
    )?;
    ensure_eq!(
        json_parse_targets(&ctx),
        vec![
            "(Float, String)".to_owned(),
            "List<Float>".to_owned(),
            "Point".to_owned(),
            "Point".to_owned(),
            "Point".to_owned(),
            "dynamic".to_owned(),
            "dynamic".to_owned(),
        ]
    );
    Ok(())
}

/// `await response.json()` / `await request.json()` flowing into a declared
/// type is the same boundary: the body read is retyped `Promise<T>`.
#[test]
fn json_body_read_takes_its_declared_target() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
interface Point { x: number; y: number }
async function read(response: Response, request: Request): Promise<number> {
  const fromResponse: Point = await response.json();
  const fromRequest: Point = await request.json();
  const loose = await response.clone().json();
  return fromResponse.x + fromRequest.y;
}
"),
        &mut ctx,
    )?;
    let mut targets = ctx
        .krate
        .bodies
        .iter()
        .flat_map(|body| body.exprs.iter())
        .filter(|expr| {
            matches!(
                expr.kind,
                ExprKind::ResponseOp {
                    op: smelt_hir::ResponseOp::Json,
                    ..
                } | ExprKind::RequestOp {
                    op: smelt_hir::RequestOp::Json,
                    ..
                }
            )
        })
        .map(|expr| smelt_hir::type_display(&ctx.krate, expr.ty))
        .collect::<Vec<_>>();
    targets.sort();
    ensure_eq!(
        targets,
        vec![
            "Future<Point>".to_owned(),
            "Future<Point>".to_owned(),
            "Future<Unknown>".to_owned(),
        ]
    );
    Ok(())
}

/// The literal and nullish facts TypeScript states but HIR storage erases are
/// recorded per property for the strict decoder: literal unions (directly and
/// through an alias), `p?: T`, `T | null` and `T | undefined`.
#[test]
fn interface_records_json_decode_facts_per_property() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r#"
type Mode = "fast" | "slow";
interface Settings {
  kind: "settings";
  mode: Mode;
  level: 1 | 2 | -3;
  note?: string;
  discount: number | null;
  label: string | undefined;
  plain: number;
}
"#),
        &mut ctx,
    )?;
    let Some(Item::Interface(settings)) = ctx.krate.items.iter().find(|item| {
        matches!(item, Item::Interface(interface) if ctx.krate.symbols.get(interface.name) == Some("Settings"))
    }) else {
        return Err("Settings interface missing".to_owned());
    };
    let facts = |name: &str| {
        settings
            .decode_facts
            .iter()
            .find(|facts| ctx.krate.symbols.get(facts.name) == Some(name))
            .cloned()
            .ok_or_else(|| format!("no decode facts for {name}"))
    };
    ensure_eq!(
        facts("kind")?.literals,
        vec![Literal::String("settings".to_owned())]
    );
    ensure_eq!(
        facts("mode")?.literals,
        vec![
            Literal::String("fast".to_owned()),
            Literal::String("slow".to_owned())
        ]
    );
    ensure_eq!(
        facts("level")?.literals,
        vec![
            Literal::Float(1.0),
            Literal::Float(2.0),
            Literal::Float(-3.0)
        ]
    );
    let note = facts("note")?;
    ensure!(
        note.may_be_absent && !note.admits_null,
        "note?: string admits absence only"
    );
    let discount = facts("discount")?;
    ensure!(
        !discount.may_be_absent && discount.admits_null,
        "number | null admits null only"
    );
    let label = facts("label")?;
    ensure!(
        label.may_be_absent && !label.admits_null,
        "string | undefined admits absence only"
    );
    let plain = facts("plain")?;
    ensure!(
        !plain.may_be_absent && !plain.admits_null && plain.literals.is_empty(),
        "a plain number has no extra facts"
    );
    Ok(())
}

#[test]
fn lowers_regexp_test_call() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
const text = "abc123";
const pattern = "\\d+";
const hasDigits = new RegExp(pattern).test(text);
const alsoHasDigits = RegExp(pattern).test(text);
const literalHasDigits = /\d+/.test(text);
const savedPattern = /\w+/;
const savedHasWord = savedPattern.test(text);
const patterns = { delimiter: /[T ]/, timezone: /([Z+-].*)$/ };
const objectPatternMatches = patterns.delimiter.test(text);
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;

    // `test` lowers to one of TWO nodes, and which one depends on whether the
    // receiver's flags are readable at the call site. The three spellings that
    // carry their own flags -- a literal, and a `RegExp(..)` built with no flags
    // argument -- are pure predicates and lower to `is_match`. The two that
    // reach the regex through a name (a `const`, an object field) cannot know
    // whether the VALUE is global, so they keep the stateful spelling and run
    // the runtime's own `test`.
    //
    // Neither answer is `RegexExec`: building a match object to compare it
    // against `null` is what this replaced.
    let stateless = body
        .exprs
        .iter()
        .filter(|expr| {
            matches!(
                expr.kind,
                ExprKind::RegexIsMatch {
                    op: smelt_hir::RegexMatchOp::Search,
                    ..
                }
            )
        })
        .count();
    let stateful = body
        .exprs
        .iter()
        .filter(|expr| matches!(expr.kind, ExprKind::RegexTest { .. }))
        .count();
    let exec = body
        .exprs
        .iter()
        .filter(|expr| matches!(expr.kind, ExprKind::RegexExec { .. }))
        .count();
    ensure!(
        stateless == 3 && stateful == 2 && exec == 0,
        "expected RegExp.test lowering: {stateless} is_match, {stateful} test, {exec} exec",
    );
    Ok(())
}

#[test]
fn lowers_regexp_test_with_erased_haystack() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
function hasDigits(value: unknown) {
  return /\d+/.test(value);
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "has_digits", "has_digits(value: Unknown) -> Bool")?;
    ensure_exprs!(&ctx, RegexIsMatch);
    ensure!(crate_has_new(&ctx, "RegExp"), "no construction of `RegExp`");
    Ok(())
}

#[test]
fn does_not_route_validation_test_methods_as_regexp() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
declare const yup: any;

const schema = yup
  .string()
  .test('is-valid-text', 'Text must be defined', (text: unknown) => {
    return typeof text === 'string' || text === '';
  });
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, BindThis);
    ensure_no_exprs!(&ctx, RegexIsMatch, RegexTest);
    ensure!(crate_has_field(&ctx, "test"), "no read of field `test`");
    Ok(())
}

#[test]
fn rejects_unsupported_regexp_test_forms() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r#"
const text = "abc123";
const hasDigits = new RegExp("\\d+", "g").test(text);
"#),
        &mut ctx,
    )?;

    let mut ctx = HirCtx::new();
    let non_string = lowering_errors(
        ts!(r#"
const text = "abc123";
    const hasDigits = new RegExp(1).test(text);
"#),
        &mut ctx,
    )?;
    assert_unsupported_ts(&non_string, "string pattern")?;
    Ok(())
}

#[test]
fn lowers_json_stringify_replacer_and_class_values() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
const values: number[] = [1, 2];
const text = JSON.stringify(values, null);
"),
        &mut ctx,
    )?;
    let first_module = module(&ctx, module_id)?;
    let body = module_body(&ctx, first_module)?;
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::JsonStringify { .. })),
        "expected JSON.stringify with replacer argument to lower",
    );

    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
class User {
  name: string;
  constructor(name: string) {
    this.name = name;
  }
}
const user = new User("Ada");
const text = JSON.stringify(user);
"#),
        &mut ctx,
    )?;
    let second_module = module(&ctx, module_id)?;
    let body = module_body(&ctx, second_module)?;
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::JsonStringify { .. })),
        "expected JSON.stringify class value to lower",
    );
    Ok(())
}

#[test]
fn rejects_unsupported_json_parse_forms() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let too_many_args = lowering_errors(
        ts!(r#"
const text = "[1,2]";
const values = JSON.parse<number[]>(text, 1);
"#),
        &mut ctx,
    )?;
    assert_unsupported_ts(&too_many_args, "exactly one text argument")
}

#[test]
fn lowers_string_includes_method() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
const word = "Smelt";
const has = word.includes("mel");
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;

    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::StringContains { .. }))
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_string_includes_with_position() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export function containsFrom(haystack: string, needle: string, from: number): boolean {
  return haystack.includes(needle, from);
}
"),
        &mut ctx,
    )?;
    let _ = module_id;

    // The optional JavaScript `position` argument lowers to `StringContains`'
    // `from_index` operand. Function bodies live on the crate body list.
    let found_with_index = ctx.krate.bodies.iter().any(|body| {
        body.exprs.iter().any(|expr| {
            matches!(
                expr.kind,
                ExprKind::StringContains {
                    from_index: Some(_),
                    ..
                }
            )
        })
    });
    ensure!(found_with_index);
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_array_includes_method() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
const values: number[] = [1, 2, 3];
const has = values.includes(2);
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;

    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::ListContains { .. })),
        "array includes did not lower to ListContains"
    );
    Ok(())
}

#[test]
fn lowers_optional_array_includes_before_string_includes() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
interface Includes {
  populate?: string[];
}
function run(includes?: Includes) {
  return includes?.populate?.includes('nonAttributesOperators');
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "run",
        "run(includes: Optional<Includes>) -> Optional<Bool>",
    )?;
    ensure_exprs!(&ctx, ListContains, OptionalField);
    ensure_no_exprs!(&ctx, StringContains);
    Ok(())
}

#[test]
fn lowers_set_constructor_and_has_method() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
const values: Set<number> = new Set([1, 2, 3]);
const has = values.has(2);
const empty: Set<string> = new Set();
const genericEmpty = new Set<number>();
const genericEmptyLiteral = new Set<string>([]);
const source: readonly number[] = [1, 2, 3];
const fromSource = new Set(source);
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;

    ensure!(
        body.exprs
            .iter()
            .filter(|expr| matches!(expr.kind, ExprKind::SetLit(_)))
            .count()
            >= 4,
        "Set constructor did not lower to SetLit"
    );
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::SetContains { .. })),
        "Set.has did not lower to SetContains"
    );
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::ListToSet { .. })),
        "Set constructor from array did not lower to ListToSet"
    );
    Ok(())
}

#[test]
fn lowers_rest_parameters_with_type_level_tuple_alias_constraints() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
type StrictFunction = (...args: never) => unknown;
type IterableContainer = readonly unknown[];
type TuplePrefix<T extends IterableContainer> = readonly unknown[];
type TupleSuffix<T extends IterableContainer> = readonly unknown[];
type RemovePrefix<
  T extends IterableContainer,
  Prefix extends TuplePrefix<T>,
> = readonly unknown[];
type RemoveSuffix<
  T extends IterableContainer,
  Suffix extends TupleSuffix<T>,
> = readonly unknown[];

export function partialBind<
  F extends StrictFunction,
  PrefixArgs extends TuplePrefix<Parameters<F>>,
  RemovedPrefix extends RemovePrefix<Parameters<F>, PrefixArgs>,
>(
  func: F,
  ...partial: PrefixArgs
): (
  ...rest: RemovedPrefix extends IterableContainer ? RemovedPrefix : never
) => ReturnType<F> {
  return (...rest) => func(...partial, ...rest);
}

export function partialLastBind<
  F extends StrictFunction,
  SuffixArgs extends TupleSuffix<Parameters<F>>,
  RemovedSuffix extends RemoveSuffix<Parameters<F>, SuffixArgs>,
>(
  func: F,
  ...partial: SuffixArgs
): (
  ...rest: RemovedSuffix extends IterableContainer ? RemovedSuffix : never
) => ReturnType<F> {
  return (...rest) => func(...rest, ...partial);
}
"),
        &mut ctx,
    )?;
    ensure_exprs!(&ctx, ClosureCallSpread, ListConcat);
    Ok(())
}

#[test]
fn lowers_all_rest_tuple_spread_return_type_as_list() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
type IterableContainer = readonly unknown[];

export const concatImplementation = <
  T1 extends IterableContainer,
  T2 extends IterableContainer,
>(
  arr1: T1,
  arr2: T2,
): [...T1, ...T2] => [...arr1, ...arr2];
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let function = module
        .items
        .iter()
        .find_map(|item| match ctx.krate.items.get(item.0 as usize)? {
            Item::Function(function)
                if matches!(
                    ctx.krate.symbols.get(function.name),
                    Some("concatImplementation" | "concat_implementation")
                ) =>
            {
                Some(function)
            }
            _ => None,
        })
        .ok_or_else(|| "missing concatImplementation".to_owned())?;
    ensure!(
        matches!(ctx.krate.types.get(function.return_ty), Some(Type::List(_))),
        "expected all-rest tuple spread return type to lower as a list",
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_random_bigint_stdlib_surface() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
function asBigInt(bytes: Iterable<number>): bigint {
  let result = 0n;
  for (const byte of bytes) {
    result = (result << 8n) + BigInt(byte);
  }
  return result >> 1n;
}

function random(numBytes: number): Uint8Array {
  const output = new Uint8Array(numBytes);
  if (typeof crypto === "undefined") {
    for (let index = 0; index < numBytes; index += 1) {
      output[index] = Math.floor(Math.random() * 256);
    }
  } else {
    crypto.getRandomValues(output);
  }
  return output;
}

const text = (10n).toString(2);
const bits = text.length;
const pivot = (4 + 10) >>> 1;
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    ensure!(
        ctx.krate.bodies.iter().any(|body| {
            body.exprs.iter().any(|expr| {
                matches!(
                    expr.kind,
                    ExprKind::BinOp {
                        op: BinOp::Shl | BinOp::Shr | BinOp::UShr,
                        ..
                    }
                )
            })
        }),
        "bitwise shift operators did not lower"
    );
    // `(10n).toString(2)` has a bigint receiver, whose radix is range-checked
    // with a catchable `RangeError`, so it is the fallible
    // `BigIntOp::ToStringRadix` call rather than the `NumericToStringRadix`
    // rvalue a `number` receiver keeps.
    ensure!(
        body.exprs.iter().any(|expr| matches!(
            expr.kind,
            ExprKind::BigIntCall {
                op: smelt_hir::BigIntOp::ToStringRadix,
                ..
            }
        )),
        "bigint.toString(radix) did not lower"
    );
    Ok(())
}

#[test]
fn lowers_bitwise_and_or_xor_operators() -> Result<(), String> {
    // JavaScript `&`, `|`, `^` must lower to dedicated bitwise `BinOp`s rather
    // than being rejected as unsupported binary operators. Mirrors the shape used
    // by es-toolkit's `parseHex` (`(colorValue >> 16) & 0xff`).
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export function parseHex(value: number): [number, number, number] {
  const red = (value >> 16) & 0xff;
  const green = (value >> 8) & 0xff;
  const blue = value & 0xff;
  const mixed = (red | green) ^ blue;
  return [red, green, mixed];
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(
        ctx.krate.bodies.iter().any(|body| {
            body.exprs.iter().any(|expr| {
                matches!(
                    expr.kind,
                    ExprKind::BinOp {
                        op: BinOp::BitAnd,
                        ..
                    }
                )
            })
        }),
        "bitwise AND did not lower"
    );
    ensure!(
        ctx.krate.bodies.iter().any(|body| {
            body.exprs.iter().any(|expr| {
                matches!(
                    expr.kind,
                    ExprKind::BinOp {
                        op: BinOp::BitOr,
                        ..
                    }
                )
            })
        }),
        "bitwise OR did not lower"
    );
    ensure!(
        ctx.krate.bodies.iter().any(|body| {
            body.exprs.iter().any(|expr| {
                matches!(
                    expr.kind,
                    ExprKind::BinOp {
                        op: BinOp::BitXor,
                        ..
                    }
                )
            })
        }),
        "bitwise XOR did not lower"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_number_format_method_calls() -> Result<(), String> {
    use smelt_hir::NumericFormatMethod::{Fixed, Precision};
    // `n.toFixed(digits)`, `n.toPrecision(digits)` and `n.toExponential(digits)`
    // on a numeric receiver lower to one `NumericFormat` each, returning a
    // string. The op is fallible (its `RangeError` reaches a `try`) exactly
    // when the argument is not absent or a constant inside the method's range:
    // `toFixed(1)`, `toFixed()` and `toPrecision(3)` stay plain, a computed
    // `toFixed(d)` and an out-of-range `toPrecision(0)` are checked.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export function fmt(n: number): string {
  return n.toFixed(1);
}
export function fmtDefault(n: number): string {
  return n.toFixed();
}
export function fmtPrecision(n: number): string {
  return n.toPrecision(3);
}
export function fmtComputed(n: number, d: number): string {
  return n.toFixed(d);
}
export function fmtOutOfRange(n: number): string {
  return n.toPrecision(0);
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    let formats: Vec<(smelt_hir::NumericFormatMethod, bool)> = ctx
        .krate
        .bodies
        .iter()
        .flat_map(|body| body.exprs.iter())
        .filter_map(|expr| match expr.kind {
            ExprKind::NumericFormat {
                method,
                digits_checked,
                ..
            } => Some((method, digits_checked)),
            _ => None,
        })
        .collect();
    ensure!(
        formats
            == [
                (Fixed, false),
                (Fixed, false),
                (Precision, false),
                (Fixed, true),
                (Precision, true)
            ],
        "expected each formatting call to lower to NumericFormat with its range check, found {formats:?}"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_immediately_invoked_function_expressions() -> Result<(), String> {
    // `(function (...) { ... })(...)` and `((...) => ...)(...)` invoke a function
    // or arrow literal directly. The callee lowers to a closure value and the
    // call becomes a `ClosureCall`, including the rest/spread case. Mirrors the
    // IIFE shape used throughout es-toolkit's compat predicate specs.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export const sum = (function (a: number, b: number): number { return a + b; })(1, 2);
export const doubled = ((a: number): number => a * 2)(5);
export const packed = (function (...rest: number[]): number { return rest.length; })(1, 2, 3);
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    let closure_call_count = ctx
        .krate
        .bodies
        .iter()
        .flat_map(|body| body.exprs.iter())
        .filter(|expr| matches!(expr.kind, ExprKind::ClosureCall { .. }))
        .count();
    ensure!(
        closure_call_count >= 3,
        "expected each IIFE to lower to a ClosureCall, found {closure_call_count}"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_dynamic_index_access_on_boolean_primitive() -> Result<(), String> {
    // Dynamically indexing a boolean primitive (the value produced by an `&&`
    // short-circuit chain) is a JavaScript property lookup that yields
    // `undefined`. It must lower to the dynamic `Unknown` boundary instead of
    // aborting as an unsupported index receiver. Mirrors es-toolkit's
    // transform.spec.ts `root[type]` where `root` came from `a && b`.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export function pick(a: boolean, b: boolean, key: string): unknown {
  const root = a && b;
  return root[key];
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "pick",
        "pick(a: Bool, b: Bool, key: String) -> Unknown",
    )?;
    ensure_exprs!(&ctx, Index, Conditional);
    Ok(())
}

#[test]
fn lowers_conditional_with_list_branches_of_differing_element_types() -> Result<(), String> {
    // A ternary whose two branches are arrays with different element types
    // (here `number[]` vs `(number | null)[]`) must unify to a single array
    // type rather than aborting. Mirrors es-toolkit's reverse.spec.ts
    // `(index ? largeArray : smallArray).slice()`.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export function pick(index: number): number[] {
  const a = [1, 2, 3];
  const b = [4, 5, 6, null];
  return (index ? a : b).slice() as number[];
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(
        ctx.krate.bodies.iter().any(|body| {
            body.exprs.iter().any(|expr| {
                matches!(expr.kind, ExprKind::Conditional { .. })
                    && matches!(ctx.krate.types.get(expr.ty), Some(Type::List(_)))
            })
        }),
        "conditional with list branches did not unify to a list type"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_in_operator_in_array_element_position() -> Result<(), String> {
    // The no-hint binary lowering path (used for array elements and other
    // non-hinted positions) must dispatch `in` to the dedicated key-membership
    // lowering instead of rejecting it as an unsupported binary operator.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
export function membership(record: Record<string, number>): boolean[] {
  return ["a" in record, "b" in record];
}
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(
        ctx.krate.bodies.iter().any(|body| {
            body.exprs
                .iter()
                .any(|expr| matches!(expr.kind, ExprKind::DictContainsKey { .. }))
        }),
        "`in` operator did not lower to a key-membership test"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_array_from_length_mapper() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function range(start: number, length: number, step: number): number[] {
  return Array.from({ length }, (_, i) => (i === 0 ? start : start + i * step));
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(
        ctx.krate.bodies.iter().any(|body| {
            body.exprs.iter().any(|expr| {
                let ExprKind::ListFromLengthMap { callback, .. } = expr.kind else {
                    return false;
                };
                matches!(
                    body.exprs.get(callback.0 as usize).map(|expr| &expr.kind),
                    Some(ExprKind::Closure(closure)) if closure_has_cfg_body(&ctx, closure)
                )
            })
        }),
        "Array.from({{ length }}, mapper) did not lower through a normal closure body"
    );
    Ok(())
}

#[test]
fn lowers_array_from_length_without_mapper() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!("const sparse = Array.from({ length: 1000 });"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::ListFromLength { .. })),
        "Array.from({{ length }}) did not lower"
    );
    Ok(())
}

#[test]
fn lowers_array_length_allocation_to_a_sized_list() -> Result<(), String> {
    // `Array(n)` and `new Array(n)` allocate a list of LENGTH `n` in
    // JavaScript. Both used to lower to an empty `ListLit`, discarding the
    // length, so any consumer looping over `.length` saw nothing. They now
    // lower to the same `ListFromLength` allocation `Array.from({ length })`
    // uses, keeping the two spellings in lockstep.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!("const bare = Array(3);\nconst constructed = new Array(3);"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    ensure!(
        body.exprs
            .iter()
            .filter(|expr| matches!(expr.kind, ExprKind::ListFromLength { .. }))
            .count()
            == 2,
        "Array(n) and new Array(n) must both allocate a sized list"
    );
    Ok(())
}

#[test]
fn lowers_array_element_arguments_to_a_list_literal() -> Result<(), String> {
    // ECMAScript splits on the argument list: exactly one numeric argument is a
    // length, anything else is an element list. `Array('a')` was rejected as a
    // non-numeric length and `Array(1, 2)` as "at most one length argument".
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!("const single = Array('a');\nconst several = Array(1, 2, 3);"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(&expr.kind, ExprKind::ListLit(items) if items.len() == 1)),
        "Array('a') must build a one-element list"
    );
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(&expr.kind, ExprKind::ListLit(items) if items.len() == 3)),
        "Array(1, 2, 3) must build a three-element list"
    );
    ensure!(
        !body
            .exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::ListFromLength { .. })),
        "an element argument list must not be read as a length"
    );
    Ok(())
}

#[test]
fn lowers_zero_arg_computed_member_function_calls() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
type QueryParam = 'fields' | 'populate';

const map: Record<QueryParam, () => string> = {
  fields: () => 'fields',
  populate: () => 'populate',
};

const param: QueryParam = 'fields';
const value = map[param]();
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::ClosureCall { .. })),
        "zero-argument computed member function call did not lower"
    );
    Ok(())
}

#[test]
fn lowers_for_each_statement_on_opaque_array_field() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
function addRoutes(routes: any) {
  routes.routes.forEach((route) => {
    route.handler;
  });
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure!(
        crate_has_field(&ctx, "handler"),
        "no read of field `handler`"
    );
    ensure!(crate_has_field(&ctx, "routes"), "no read of field `routes`");
    Ok(())
}

#[test]
fn lowers_template_literals_inside_array_literals() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
const prefix = 'api::';
const route = { handler: 'article.find' };
const scope = [`${route.handler.startsWith(prefix) ? '' : prefix}${route.handler}`];
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, StringAffix, ListLit, Conditional);
    Ok(())
}

#[test]
fn lowers_yup_test_and_await_opaque_async_surfaces() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
declare const yup: any;

const schema = yup.mixed().test(() => false);
const arraySchema = yup.array().of(
  yup.lazy((value) => {
    return yup.mixed().test(() => false);
  }) as any
);

const validate = async (config: unknown) => {
  await schema.validate(config, { strict: true });
  await arraySchema.validate(config, { strict: true });
};
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, Await);
    ensure!(
        crate_has_field(&ctx, "validate"),
        "no read of field `validate`"
    );
    ensure!(crate_has_field(&ctx, "test"), "no read of field `test`");
    Ok(())
}

#[test]
fn lowers_callback_instanceof_dynamic_constructor() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
const mappings = [{ classError: Error, status: 400 }];

function format(error: unknown) {
  return mappings.find((pair) => error instanceof pair.classError);
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, InstanceOfValue, ListCallback);
    Ok(())
}

#[test]
fn lowers_ambient_module_and_this_in_function_expression() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
declare module 'koa' {
  interface BaseResponse {
    send: (data: any, status?: number) => void;
  }
}

const response: any = {};
response.send = function send(data, status = 200) {
  this.status = status;
  this.body = data;
};
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, ThisRead);
    ensure!(crate_has_field(&ctx, "body"), "no read of field `body`");
    ensure!(crate_has_field(&ctx, "status"), "no read of field `status`");
    Ok(())
}

#[test]
fn lowers_top_level_destructured_module_globals_in_functions() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
declare const contentTypesUtils: any;

const {
  CREATED_AT_ATTRIBUTE,
  UPDATED_AT_ATTRIBUTE,
} = contentTypesUtils.constants;

function addTimestamps(schema: any) {
  Object.assign(schema.attributes, {
    [CREATED_AT_ATTRIBUTE]: { type: 'datetime' },
    [UPDATED_AT_ATTRIBUTE]: { type: 'datetime' },
  });
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, DictAssign, GlobalObject);
    ensure!(
        crate_has_field(&ctx, "constants"),
        "no read of field `constants`"
    );
    Ok(())
}

#[test]
fn lowers_typeof_undefined_checks() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
function shouldCount(withCount?: boolean): boolean {
  if (typeof withCount === 'undefined') {
    return false;
  }

  return typeof withCount !== 'undefined';
}
"),
        &mut ctx,
    )?;
    ensure_signature(
        &ctx,
        "should_count",
        "should_count(with_count: Optional<Bool>) -> Bool",
    )?;
    ensure_exprs!(&ctx, UnknownIs);
    Ok(())
}

#[test]
fn lowers_external_static_member_new_expressions() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
declare const errors: any;

function fail(): never {
  throw new errors.ValidationError('invalid');
}
"),
        &mut ctx,
    )?;
    ensure_signature(&ctx, "fail", "fail() -> Never")?;
    ensure!(
        crate_has_new(&ctx, "ValidationError"),
        "no construction of `ValidationError`"
    );
    ensure!(crate_has_field(&ctx, "errors"), "no read of field `errors`");
    Ok(())
}

#[test]
fn lowers_object_metadata_mutation_calls() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
const target = {};
const proto = {};
Object.setPrototypeOf(target, proto);
Object.defineProperty(target, Symbol('custom'), {
  writable: false,
});
Object.freeze(target);
"),
        &mut ctx,
    )?;
    ensure_exprs!(&ctx, SymbolUnique, DictLit);
    Ok(())
}

#[test]
fn lowers_node_dirname_buffer_and_error_call_surface() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
const [signature, content] = Buffer.from('encoded', 'base64').toString().split('\n');
const empty = Buffer.alloc(0);
const payload = Buffer.alloc(3);

function fail(): never {
  throw Error('bad license');
}
"),
        &mut ctx,
    )?;
    ensure!(
        ctx.krate
            .bodies
            .iter()
            .flat_map(|body| body.exprs.iter())
            .any(|expr| matches!(expr.kind, ExprKind::ListFromLength { .. })),
        "Buffer.alloc did not lower to a length-backed list"
    );
    Ok(())
}

#[test]
fn lowers_error_subclass_construction() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
class LicenseCheckError extends Error {
  shouldFallback = false;

  constructor(message: string, shouldFallback = false) {
    super(message);
    this.shouldFallback = shouldFallback;
  }
}

function fail(): never {
  throw new LicenseCheckError('bad license', true);
}

const failLater = () => {
  throw new LicenseCheckError('bad license', true);
};
"),
        &mut ctx,
    )?;
    ensure_signature(&ctx, "fail", "fail() -> Never")?;
    ensure_signature(
        &ctx,
        "new",
        "new(message: String, should_fallback: Bool) -> LicenseCheckError",
    )?;
    ensure!(
        crate_has_new(&ctx, "LicenseCheckError"),
        "no construction of `LicenseCheckError`"
    );
    ensure!(
        crate_has_field(&ctx, "should_fallback"),
        "no read of field `should_fallback`"
    );
    ensure!(
        crate_has_field(&ctx, "message"),
        "no read of field `message`"
    );
    Ok(())
}

#[test]
fn lowers_cron_style_math_floor_and_negated_filter_callback() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
declare function isEmpty(value: string): boolean;
declare function negate(predicate: (value: string) => boolean): (value: string) => boolean;

const COMPONENTS: { limit: number }[] = [{ limit: 60 }];

const shift = (component: string, index: number) => {
  const { limit } = COMPONENTS[index];
  const [, step] = component.split('/');
  const frequency = Math.floor(limit / Number(step));
  return Array.from({ length: frequency }, (_, index) => index * Number(step));
};

export const clean = (rule: string) => rule.trim().split(' ').filter(negate(isEmpty));
"),
        &mut ctx,
    )?;
    ensure_signature(&ctx, "clean", "clean(rule: String) -> List<String>")?;
    ensure_exprs!(
        &ctx,
        NumericRound,
        StringSplit,
        ListFromLengthMap,
        ListCallback,
        StringTrim
    );
    Ok(())
}

/// A getter of an object literal with no record type is stored as the
/// accessor marker `{ __smelt_get: getter }` in a map of ERASED values, the
/// only map whose property read calls an accessor (`smelt_record_property`).
/// A getter-only literal used to join its marker values into a map of marker
/// maps (`Dict<String, Dict<String, ..>>`), whose `router.routes` read
/// answered the marker itself.
#[test]
fn object_literal_getter_is_an_accessor_entry_of_an_erased_map() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
let cached: string[];

const router = {
  get routes(): string[] {
    if (!cached) {
      cached = Object.values({ a: 'route' });
    }

    return cached;
  },
};
"),
        &mut ctx,
    )?;
    ensure_exprs!(&ctx, Closure, DictProjection, UnaryOp);
    let body = module_body(&ctx, module(&ctx, module_id)?)?;
    let router = body
        .locals
        .iter()
        .find(|local| {
            local
                .name
                .is_some_and(|symbol| symbol_is(&ctx, symbol, "router"))
        })
        .ok_or("no `router` local")?;
    let router_ty = smelt_hir::type_display(&ctx.krate, router.ty);
    ensure_eq!(router_ty.as_str(), "Dict<String, Unknown>");
    let marker_wraps_closure = body.exprs.iter().any(|expr| match &expr.kind {
        ExprKind::DictLit(pairs) => pairs.iter().any(|(key, value)| {
            matches!(
                usize::try_from(key.0).ok().and_then(|index| body.exprs.get(index)).map(|key| &key.kind),
                Some(ExprKind::Literal(Literal::String(text))) if text == "__smelt_get"
            ) && matches!(
                usize::try_from(value.0).ok().and_then(|index| body.exprs.get(index)).map(|value| &value.kind),
                Some(ExprKind::Closure(_))
            )
        }),
        _ => false,
    });
    ensure!(
        marker_wraps_closure,
        "the getter is not an accessor marker over its closure"
    );
    Ok(())
}

#[test]
fn lowers_asserted_arrow_array_callbacks() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
const values = [{ type: 'dynamiczone' }, { type: 'text' }];
const has = values.some(
  (({ type }: { type: string }) => type === 'dynamiczone' || type === 'component') as any
);
"),
        &mut ctx,
    )?;
    ensure_exprs!(&ctx, ListCallback);
    ensure!(crate_has_field(&ctx, "type"), "no read of field `type`");
    Ok(())
}

#[test]
fn lowers_imported_value_alias_const_references() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
declare const createId: any;

export const createDocumentId = createId;

const attribute = {
  documentId: { type: 'string', default: createDocumentId },
};
"),
        &mut ctx,
    )?;
    ensure_exprs!(&ctx, GlobalGet);
    ensure!(
        crate_has_field(&ctx, "create_id"),
        "no read of field `create_id`"
    );
    Ok(())
}

#[test]
fn lowers_truthy_dynamic_index_filter_callbacks() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
const model: { attributes: Record<string, { type: string }> } = {
  attributes: { documentId: { type: 'string' } },
};

const columns = ['documentId', 'locale', 'publishedAt'].filter((name) => model.attributes[name]);
"),
        &mut ctx,
    )?;
    ensure_exprs!(&ctx, ListCallback, Index);
    ensure!(
        crate_has_field(&ctx, "attributes"),
        "no read of field `attributes`"
    );
    Ok(())
}

#[test]
fn lowers_nested_function_self_property_references() -> Result<(), String> {
    // A static property assigned onto a function declared INSIDE another body is
    // not collected: the function-statics prepass records module-scope function
    // declarations as const items, and a nested declaration is not in that
    // prepass. The read used to lower to a positional field access on a value
    // that has no fields (rendered as a null downstream); it is now reported
    // instead of answering with garbage.
    let mut ctx = HirCtx::new();
    let errors = lowering_errors(
        ts!(r"
function createFetch() {
  function strapiFetch(url: string) {
    const options = {
      ...(strapiFetch.dispatcher ? { dispatcher: strapiFetch.dispatcher } : {}),
    };

    return options;
  }

  strapiFetch.dispatcher = {};
  return strapiFetch;
}
"),
        &mut ctx,
    )?;
    assert_unsupported_ts(&errors, "is not a modeled property of a function value")
}

/// A `node:http` server built through the erased import surface is a blocker.
///
/// This module (a Koa-style server factory) used to lower silently: `http` was
/// an unresolved value import, so `http.createServer({}, listener)` became a
/// dynamic lookup on a value nothing builds and the crate listened on no port.
/// `node:http` is now a declared-but-unimplemented host module, so the *use* of
/// `createServer` is reported instead. The qualified type surface
/// (`interface Server extends http.Server`, `http.RequestListener` annotations)
/// still resolves; only the runtime value blocks.
#[test]
fn qualified_node_http_server_factory_reports_the_unimplemented_surface() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let errors = lowering_errors(
        ts!(r"
import http from 'http';

export interface Server extends http.Server {
  destroy: () => Promise<void>;
}

function create(koaApp: any) {
  let handler: http.RequestListener;
  const listener: http.RequestListener = function handleRequest(req, res) {
    if (!handler) {
      handler = koaApp.callback();
    }

    return handler(req, res);
  };

  const server: Server = http.createServer({}, listener);
  if (!server.listening) {
    return listener;
  }

  return listener;
}
"),
        &mut ctx,
    )?;
    assert_category(
        &errors,
        "declared but not implemented",
        smelt_stdlib::DiagnosticCategory::MissingStdlib,
    )
}

#[test]
fn lowers_unannotated_catch_error_property_guards() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
function resolve(resolve: string) {
  try {
    return require.resolve(resolve);
  } catch (error) {
    if (error instanceof Error && 'code' in error && error.code === 'MODULE_NOT_FOUND') {
      return resolve;
    }

    throw error;
  }
}
"),
        &mut ctx,
    )?;
    ensure_exprs!(&ctx, InstanceOf, DictContainsKey);
    ensure!(crate_has_field(&ctx, "code"), "no read of field `code`");
    Ok(())
}

#[test]
fn local_unknown_callable_shadows_same_named_item() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
const run = () => {
  const { get } = ({} as any);
  return get();
};

const get = (featureName: string) => featureName;
"),
        &mut ctx,
    )?;
    ensure_exprs!(&ctx, ClosureCall);
    ensure!(crate_has_field(&ctx, "get"), "no read of field `get`");
    Ok(())
}

#[test]
fn preserves_callable_return_for_erased_function_surface() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
import type { Modules } from '@strapi/types';

export const createStrapiFetch = (): Modules.Fetch.Fetch => {
  function strapiFetch(url: RequestInfo | URL, options?: RequestInit) {
    return fetch(url, options);
  }

  return strapiFetch;
};

async function readTrial(): Promise<unknown> {
  const silentFetch = createStrapiFetch();
  const res = await silentFetch('https://example.com', { method: 'GET' });
  return res.json();
}
"),
        &mut ctx,
    )?;
    ensure_exprs!(&ctx, RequestNew, Await, AsyncOp);
    Ok(())
}

#[test]
fn accepts_assignable_arrow_return_annotations() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r#"
function use<T, R>(items: readonly T[], fn: (item: T) => R): R {
  return fn(items[0]);
}

const stringValue = use(
  [
    { a: "cat", b: 123 },
    { a: "dog", b: 456 },
  ] as const,
  (x): string => x.a,
);

const numberValue = use(
  [
    { a: "cat", b: 123 },
    { a: "dog", b: 456 },
  ] as const,
  (x): number => x.b,
);

const unionValue = use(
  [
    { a: "cat", b: 123 },
    { a: "dog", b: 456 },
  ] as const,
  (x): number | string => x.b,
);
"#),
        &mut ctx,
    )?;
    ensure_signature(
        &ctx,
        "use",
        "use<T, R>(items: List<T>, fn: fn(T) -> R) -> R",
    )?;
    ensure_exprs!(&ctx, Call, Closure);
    ensure!(crate_has_field(&ctx, "a"), "no read of field `a`");
    ensure!(crate_has_field(&ctx, "b"), "no read of field `b`");
    Ok(())
}

#[test]
fn lowers_untyped_map_and_erased_map_mutations() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
const pairs = new Map();

function remember(rawKey: unknown, rawValue: unknown) {
  pairs.set(rawKey, rawValue);
  pairs.delete(rawKey);
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, DictSet, DictRemoveKey);
    Ok(())
}

#[test]
fn lowers_array_from_collection_and_unknown_sources() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
function keysFromMap(input: Map<string, number>, opaque: unknown) {
  const keys = Array.from(input.keys());
  const anyItems = Array.from(opaque);
  return keys.length + anyItems.length;
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    // `input.keys()` is a live iterator (`CollectionIterator`), but one that
    // `Array.from` drains where it is made is the projection itself
    // (`generator_items_expr`), so the drained list is a `DictProjection`.
    // `Array.from(opaque)` used to be an `UnknownCast` of the erased value,
    // which aliased an erased array; it is now a NEW array as in JavaScript,
    // of what the value iterates or holds under its indices.
    ensure_exprs!(&ctx, DictProjection, Len, ErasedArrayLike);
    Ok(())
}

#[test]
fn lowers_erased_union_callable_and_nullish_fallback() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
type MaybeBuilder = unknown | ((table: string) => unknown);

function run(trx: MaybeBuilder, maybeName: unknown) {
  const tableName = maybeName ?? 'articles';
  return trx(tableName as string);
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, ClosureCall, OptionalCoalesce);
    Ok(())
}

#[test]
fn lowers_any_tuple_elements_and_erased_number_casts() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
type Row = [string, any];

function read(row: Row, raw: { value: unknown }) {
  return Number(raw.value) + row.length;
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, PrimitiveCast, Len);
    ensure!(crate_has_field(&ctx, "value"), "no read of field `value`");
    Ok(())
}

#[test]
fn lowers_map_from_existing_entries_and_boolean_callback() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
function clone(input: Map<string, number>, values: unknown[]) {
  const copied = new Map(input.entries());
  return values.filter(Boolean).length + copied.size;
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    // `input.entries()` drained by the Map constructor where it is made is
    // the entries projection (`generator_items_expr`).
    ensure_exprs!(&ctx, ListPairsToDict, ListCallback, DictProjection);
    Ok(())
}

#[test]
fn lowers_zero_arg_callbacks_and_opaque_reduce_receiver() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
function run(items: unknown) {
  const count = (items as unknown).reduce(() => 0, 0);
  return [1, 2].some(() => true) ? count : 0;
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, ListReduce, ListCallback);
    Ok(())
}

#[test]
fn lowers_dynamic_in_checks_and_erased_math_min() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
function pick(keys: unknown[], row: unknown, raw: unknown) {
  return keys.filter((key) => key in row).length + Math.min(raw, 10);
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, DictContainsKey, NumericExtrema, ListCallback);
    Ok(())
}

#[test]
fn lowers_push_spread_and_callback_nullish_coalesce() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
function collect(batches: Array<Array<string | null>>) {
  const out: Array<string | null> = [];
  batches.forEach((batch) => {
    out.push(...batch.map((value) => value ?? 'draft'));
  });
  return out;
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    // `string | null` is `Nullable<..>` (it used to print `Optional<..>`,
    // when `null` and `undefined` shared one optional type): the absent value
    // the source spells is kept in the type; both render `Option<T>`.
    ensure_signature(
        &ctx,
        "collect",
        "collect(batches: List<List<Nullable<String>>>) -> List<Nullable<String>>",
    )?;
    ensure_exprs!(&ctx, ListExtend, OptionalCoalesce, ListCallback);
    Ok(())
}

#[test]
fn lowers_for_await_of_as_async_iterable_loop() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
async function run(source: unknown) {
  for await (const batch of source) {
    await Promise.resolve(batch);
  }
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, Await, AsyncOp);
    Ok(())
}

#[test]
fn lowers_callback_flat_method_into_closure_body() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
function run(batches: string[][][]) {
  return batches.map((batch, index) => index > 0 ? batch.flat() : batch.flat(1));
}

function lazy(value: unknown, depth: number) {
  return Array.isArray(value) ? value.flat(depth - 1) : value;
}
"),
        &mut ctx,
    )?;
    ensure!(
        ctx.krate
            .bodies
            .iter()
            .flat_map(|body| body.exprs.iter())
            .any(|expr| matches!(expr.kind, ExprKind::ListFlat { .. })),
        "expected callback Array.flat calls to lower into normal closure-body HIR"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_callback_apply_method_into_closure_body() -> Result<(), String> {
    // `fn.apply(thisArg, argsArray)` inside a closure body: the erased `this`
    // operand is dropped and the array is the rest list of a rest-only callee,
    // mirroring the `.call(...args)` form (es-toolkit debounce forwards
    // `_debounced.apply(this, args)`).
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
function run(callback: (...args: number[]) => void, args: number[]) {
  return [1, 2].map((value) => {
    callback.apply(undefined, args);
    return value;
  });
}
"),
        &mut ctx,
    )?;
    ensure!(
        ctx.krate
            .bodies
            .iter()
            .any(|body| body.exprs.iter().any(|expr| matches!(
                &expr.kind,
                ExprKind::ClosureCall { args, .. }
                    if matches!(args.as_slice(), [list] if matches!(
                        ctx.krate.types.get(body.exprs[list.0 as usize].ty),
                        Some(smelt_hir::Type::List(_))
                    ))
            ))),
        "expected callback .apply(thisArg, args) to pass args as the rest list"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_callback_call_method_spread_into_closure_body() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
type Funnel = { call: (...args: string[]) => void; flush: () => void; cancel: () => void };

function run(funnel: Funnel, args: string[]) {
  return [1, 2].map((value) => {
    funnel.call(...args);
    funnel.flush();
    funnel.cancel();
    return value;
  });
}
"),
        &mut ctx,
    )?;
    ensure!(
        ctx.krate
            .bodies
            .iter()
            .flat_map(|body| body.exprs.iter())
            .any(|expr| {
                matches!(
                    expr.kind,
                    ExprKind::ClosureCall { .. } | ExprKind::ClosureCallSpread { .. }
                )
            }),
        "expected callback .call(...args) to lower as a closure call"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_callback_spread_call_through_captured_function_parameter() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
type StrictFunction = (...args: unknown[]) => unknown;

function partialBind<F extends StrictFunction>(func: F, ...partial: unknown[]) {
  return (...rest: unknown[]) => func(...partial, ...rest);
}
"),
        &mut ctx,
    )?;
    ensure!(
        ctx.krate
            .bodies
            .iter()
            .flat_map(|body| body.exprs.iter())
            .any(|expr| matches!(expr.kind, ExprKind::ClosureCallSpread { .. })),
        "expected spread call through captured function parameter to lower as ClosureCallSpread"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_dynamic_spread_call_with_leading_positional_argument() -> Result<(), String> {
    // A `typeof === "function"` guard narrows the union callee to a concrete
    // function with a leading positional parameter ahead of its rest. The backing
    // local stays a union, so codegen dispatches the call dynamically and must
    // receive a single flattened argument vector. The spread therefore has to
    // lower as `ClosureCallSpread`, not a typed-shape `ClosureCall` that would
    // wrap the rest list in one extra `Array` argument.
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r#"
type Handler = (data: unknown, ...extraArgs: readonly unknown[]) => unknown;

function run(
  handlerOrBranches: Handler | { readonly other: number },
  data: unknown,
  ...extraArgs: readonly unknown[]
): unknown {
  return typeof handlerOrBranches === "function"
    ? handlerOrBranches(data, ...extraArgs)
    : data;
}
"#),
        &mut ctx,
    )?;
    ensure!(
        ctx.krate
            .bodies
            .iter()
            .flat_map(|body| body.exprs.iter())
            .any(|expr| matches!(expr.kind, ExprKind::ClosureCallSpread { .. })),
        "expected dynamic spread call with a leading positional argument to lower as ClosureCallSpread"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_returned_callback_capturing_function_list() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
declare function pipe(value: unknown, ...functions: ((input: unknown) => unknown)[]): unknown;

export function piped(...functions: readonly ((input: unknown) => unknown)[]) {
  return (value: unknown): unknown => pipe(value, ...functions);
}
"),
        &mut ctx,
    )?;
    ensure!(
        ctx.krate
            .bodies
            .iter()
            .flat_map(|body| body.exprs.iter())
            .any(|expr| {
                matches!(
                    &expr.kind,
                    ExprKind::Closure(closure)
                        if closure.captures.iter().any(|capture| capture.body_local.is_some())
                )
            }),
        "expected returned callback with captured function list to migrate captures"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_callback_assignment_to_migrated_capture() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
function run(values: number[]) {
  let count = 0;
  return values.map((value) => {
    count = count + 1;
    return value + count;
  });
}
"),
        &mut ctx,
    )?;
    ensure!(
        ctx.krate
            .bodies
            .iter()
            .flat_map(|body| body.stmts.iter())
            .any(|stmt| matches!(stmt, Stmt::Assign { .. })),
        "expected callback capture assignment to migrate into a closure-local assignment"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_for_await_of_future_batches_with_record_indexing() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
function batches(): Promise<Array<Array<string>>> {
  return Promise.resolve([['a']]);
}

async function run(records: Record<string, string>) {
  for await (const batch of batches()) {
    const first = batch[0];
    records[first];
  }
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "batches", "batches() -> Future<List<List<String>>>")?;
    ensure_signature(
        &ctx,
        "run",
        "async run(records: Dict<String, String>) -> Future<None>",
    )?;
    ensure_exprs!(&ctx, Await, Index, ListLit);
    Ok(())
}

#[test]
fn lowers_erased_none_index_access_as_unknown() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
function run(key: string) {
  const erased = undefined as unknown as Record<string, string>;
  return erased[key];
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "run", "run(key: String) -> Optional<String>")?;
    // The read throws: there is no record to look the key up in.
    ensure_exprs!(&ctx, PresentValue);
    Ok(())
}

#[test]
fn lowers_buffer_to_string_with_encoding_argument() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
function run(bytes: unknown) {
  return bytes.toString('hex');
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "run", "run(bytes: Unknown) -> String")?;
    ensure_exprs!(&ctx, PrimitiveCast);
    Ok(())
}

#[test]
fn lowers_class_method_reference_for_bind_assignment() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
class Manager {
  generateSessionId(): string {
    return 'id';
  }
}

function wire(api: { generateSessionId?: () => string }, manager: Manager) {
  api.generateSessionId = manager.generateSessionId.bind(manager);
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "wire",
        "wire(api: SmeltRecord3f49b7c07c12d15c, manager: Manager) -> None",
    )?;
    ensure_signature(
        &ctx,
        "generate_session_id",
        "generate_session_id(this: Manager) -> String",
    )?;
    ensure_signature(&ctx, "new", "new() -> Manager")?;
    ensure_exprs!(&ctx, BindThis);
    ensure!(
        crate_has_field(&ctx, "generate_session_id"),
        "no read of field `generate_session_id`"
    );
    Ok(())
}

#[test]
fn lowers_new_from_destructured_import_object_member() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
declare const errors: any;

const { ValidationError } = errors;

function run(message: string) {
  throw new ValidationError(message);
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "run", "run(message: String) -> None")?;
    // Corrected requirement. This used to assert a nominal `New` of a class
    // named `ValidationError`, which no module declares: codegen built a
    // placeholder object `{ __class: "ValidationError" }` and never ran the
    // constructor, so the thrown error had no `message`. In JavaScript the
    // binding holds whatever constructor `errors.ValidationError` is, and
    // `new` runs ITS [[Construct]]; a module binding that holds a value
    // therefore constructs through that value at run time.
    ensure!(
        !crate_has_new(&ctx, "ValidationError"),
        "constructed a class nothing declares"
    );
    ensure!(
        crate_has_expr(&ctx, |kind| matches!(kind, ExprKind::Construct { .. })),
        "no construction through the binding's value"
    );
    ensure!(
        crate_has_field(&ctx, "validation_error"),
        "no read of field `validation_error`"
    );
    Ok(())
}

#[test]
fn lowers_class_method_signature_with_destructured_parameter() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
interface Event {
  event: string;
  info: unknown;
}

class Runner {
  async executeListener({ event, info }: Event): Promise<void> {
    event;
    info;
  }
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "execute_listener",
        "async execute_listener(this: Runner, __param0: Event) -> Future<None>",
    )?;
    ensure_signature(&ctx, "new", "new() -> Runner")?;
    ensure!(crate_has_field(&ctx, "event"), "no read of field `event`");
    ensure!(crate_has_field(&ctx, "info"), "no read of field `info`");
    Ok(())
}

#[test]
fn lowers_abort_signal_timeout_global() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
function run() {
  return AbortSignal.timeout(10000);
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, AbortSignalOp);
    Ok(())
}

#[test]
fn lowers_map_for_each_statement_receiver() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
function run(items: Map<string, string[]>) {
  items.forEach((values, key) => {
    const filtered = values.filter((value) => value !== key);
    if (filtered.length === 0) {
      items.delete(key);
    } else {
      items.set(key, filtered);
    }
  });
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "run", "run(items: Map<String, List<String>>) -> None")?;
    ensure_exprs!(&ctx, DictRemoveKey, DictSet, TupleIndex, ListCallback);
    Ok(())
}

#[test]
fn lowers_concat_on_array_is_array_conditional_receiver() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
function run(attr: { enum: unknown }) {
  return (Array.isArray(attr.enum) ? attr.enum : [attr.enum]).concat(null as any);
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, ConcatSpread, ListConcat, Conditional);
    Ok(())
}

#[test]
fn lowers_array_spread_from_optional_erased_path() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
function run(metas: { componentContext?: { pathToComponent?: string[] } }, name: string) {
  return [
    ...(metas?.componentContext?.pathToComponent ?? []),
    name,
  ];
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "run",
        // `metas?.` tests `metas`, so the function accepts an absent one.
        "run(metas: Optional<SmeltRecordf8c865a528edb5b8>, name: String) -> List<String>",
    )?;
    ensure_exprs!(&ctx, ListConcat, OptionalField, OptionalCoalesce);
    Ok(())
}

#[test]
fn lowers_callback_capturing_destructured_function_parameter() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
function run({ model }: { model: { attributes: Record<string, string> } }, data: string[]) {
  return data.reduce((out, name) => {
    out[name] = model.attributes[name];
    return out;
  }, {} as Record<string, string>);
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "run",
        "run(__param0: SmeltRecorde32093201e3c5c00, data: List<String>) -> Dict<String, String>",
    )?;
    ensure_exprs!(&ctx, ListReduce, Index);
    ensure!(crate_has_field(&ctx, "model"), "no read of field `model`");
    Ok(())
}

#[test]
fn lowers_opaque_method_function_callback_without_body_capture() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
function run(model: { uid: string }, schema: unknown) {
  return schema.test('relations-test', 'check relations', async function validate(data: unknown) {
    return model.uid === String(data);
  });
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, BindThis, PrimitiveCast, Closure);
    ensure!(crate_has_field(&ctx, "test"), "no read of field `test`");
    ensure!(crate_has_field(&ctx, "uid"), "no read of field `uid`");
    Ok(())
}

#[test]
fn lowers_callback_conditional_object_or_value_branch() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
function run(source: Array<object | number>) {
  return source.map((value) => ({
    id: typeof value === 'object' ? value.id : value,
  }));
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, Conditional, ListCallback, UnknownCast);
    ensure!(crate_has_field(&ctx, "id"), "no read of field `id`");
    Ok(())
}

#[test]
fn lowers_stacked_switch_case_with_block_break() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
function run(kind: string) {
  let value = 0;
  switch (kind) {
    case 'relation':
    case 'media': {
      value = 1;
      break;
    }
    default:
      break;
  }
  return value;
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "run", "run(kind: String) -> Float")?;
    Ok(())
}

#[test]
fn lowers_call_through_asserted_function_callee() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
function run<T>(schemaOrFactory: T | ((value: string) => T)): T {
  if (typeof schemaOrFactory === 'function') {
    return (schemaOrFactory as (value: string) => T)('z');
  }
  return schemaOrFactory;
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "run",
        "run<T>(schema_or_factory: T | fn(String) -> T) -> T",
    )?;
    ensure_exprs!(&ctx, ClosureCall, UnknownIs);
    Ok(())
}

#[test]
fn lowers_array_push_erased_structural_item() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
type Entry = { param: string; schema: { name: string }; matchRoute?: unknown };

function run(entries: Entry[], schema: unknown, matchRoute: unknown) {
  entries.push({ param: 'sort', schema, matchRoute });
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, ListPush, DictLit);
    Ok(())
}

#[test]
fn lowers_callback_object_literal_with_opaque_spread() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
function run(routes: Array<{ path: string }>, prefix: string) {
  return routes.map((route) => ({
    ...route,
    path: `${prefix}${route.path}`,
  }));
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    // The spread must SURVIVE: the compact callback IR used to evaluate and
    // drop `...route`, building `{ path }` alone. The closure-body fallback
    // lowers it as an ordered `DictAssign` merge.
    ensure!(
        ctx.krate.bodies.iter().any(|body| body
            .exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::DictAssign { .. }))),
        "expected the callback's object spread to lower through DictAssign",
    );
    Ok(())
}

#[test]
fn lowers_unknown_object_spread_before_callback_field_keeping_the_values_of_the_spread()
-> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
declare const base: unknown;
const merged = {
  ...base,
  call: (...params: unknown[]) => params[0],
};
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    let dict_assign = body
        .exprs
        .iter()
        .find(|expr| matches!(expr.kind, ExprKind::DictAssign { .. }))
        .ok_or_else(|| "expected object spread to lower through DictAssign".to_owned())?;
    let Some(Type::Dict(_, value_ty)) = ctx.krate.types.get(dict_assign.ty) else {
        return Err("expected spread result to be a dictionary".to_owned());
    };
    ensure!(
        matches!(ctx.krate.types.get(*value_ty), Some(Type::Unknown)),
        "expected the record to hold whatever `base` holds beside the callback",
    );
    let errors = smelt_hir::validate(&ctx.krate);
    ensure!(errors.is_empty(), "validation errors: {errors:?}");
    Ok(())
}

#[test]
fn lowers_unknown_object_spread_without_coercing_existing_values_to_later_field_shape()
-> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
declare const base: unknown;
const merged = {
  ...base,
  a: { b: 2 },
};
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;
    let dict_assign = body
        .exprs
        .iter()
        .find(|expr| matches!(expr.kind, ExprKind::DictAssign { .. }))
        .ok_or_else(|| "expected object spread to lower through DictAssign".to_owned())?;
    let Some(Type::Dict(_, value_ty)) = ctx.krate.types.get(dict_assign.ty) else {
        return Err("expected spread result to be a dictionary".to_owned());
    };
    ensure!(
        matches!(ctx.krate.types.get(*value_ty), Some(Type::Unknown)),
        "expected erased spread source to prevent later object field from narrowing all values",
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn captures_outer_value_used_only_inside_new_promise_executor() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
declare const outer: { call(value: unknown): void };

const api = {
  call: (value: unknown) =>
    new Promise<unknown>((resolve) => {
      outer.call(value);
      resolve(value);
    }),
};
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, AsyncOp, Closure);
    ensure!(crate_has_field(&ctx, "call"), "no read of field `call`");
    Ok(())
}

#[test]
fn lowers_unannotated_rest_arrow_closure_as_unknown_array() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
type Visitor = (...args: unknown[]) => void;
declare const first: Visitor;
declare const second: Visitor;
declare function use(visitor: Visitor): void;

use((...args) => {
  first(...args);
  second(...args);
});
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, Closure, ClosureCall);
    ensure!(crate_has_field(&ctx, "first"), "no read of field `first`");
    ensure!(crate_has_field(&ctx, "second"), "no read of field `second`");
    Ok(())
}

#[test]
fn lowers_forward_typed_arrow_const_inside_callback() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
type Fn = (value: unknown) => unknown;
const outer = () => {
  const visit: Fn = (value: unknown) => {
    if (Array.isArray(value)) {
      return value.map((entry) => visit(entry));
    }
    return value;
  };
  return visit;
};
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, Closure, ClosureCall, ListCallback, UnknownIs);
    Ok(())
}

#[test]
fn lowers_calls_to_const_items_with_callable_surface() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
function wrap<T extends (...args: any[]) => any>(value: T): T {
  return value;
}

export const validate = wrap((value: unknown, extra: string[]) => value);

export const run = (value: unknown) => {
  return validate(value, ['a']);
};
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    // `T`'s callable bound gives it a view (Rule B of
    // `docs/design/variadic-callable-generics.md`): its parts `TArgs`/`TRet`
    // are declared beside it until codegen settles them, and `T` itself
    // stays the parameter the signature spells.
    ensure_signature(&ctx, "wrap", "wrap<T, TArgs, TRet>(value: T) -> T")?;
    ensure_exprs!(&ctx, Call, Closure, ClosureCall);
    Ok(())
}

#[test]
fn lowers_const_callable_items_inside_callbacks() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
function wrap<T extends (...args: any[]) => any>(value: T): T {
  return value;
}

export const validate = wrap((value: unknown) => value);

export const run = (values: unknown[]) => {
  return values.map((value) => validate(value));
};
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    // `T`'s callable bound gives it a view (Rule B of
    // `docs/design/variadic-callable-generics.md`): its parts `TArgs`/`TRet`
    // are declared beside it until codegen settles them, and `T` itself
    // stays the parameter the signature spells.
    ensure_signature(&ctx, "wrap", "wrap<T, TArgs, TRet>(value: T) -> T")?;
    ensure_exprs!(&ctx, ClosureCall, ListCallback);
    Ok(())
}

#[test]
fn lowers_namespace_const_callable_member_calls() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
function wrap<T extends (...args: any[]) => any>(value: T): T {
  return value;
}

const validate = wrap((value: unknown) => value);
const validators = { validate };

export const run = (value: unknown) => {
  return validators.validate(value);
};
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    // `T`'s callable bound gives it a view (Rule B of
    // `docs/design/variadic-callable-generics.md`): its parts `TArgs`/`TRet`
    // are declared beside it until codegen settles them, and `T` itself
    // stays the parameter the signature spells.
    ensure_signature(&ctx, "wrap", "wrap<T, TArgs, TRet>(value: T) -> T")?;
    // The object holds the function at its own type, so the call is a typed one:
    // no erased callee, hence no `BindThis` (the call itself installs `this`,
    // see `module_functions/receivers.ts` of the Node parity fixtures).
    ensure_exprs!(&ctx, ClosureCall, GlobalGet);
    ensure!(
        crate_has_field(&ctx, "validate"),
        "no read of field `validate`"
    );
    Ok(())
}

#[test]
fn lowers_optional_interface_methods_as_optional_function_fields() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
interface Options {
  validator?(config: unknown): void;
  handler(...args: any[]): any;
}

export const run = (options: Options, config: unknown) => {
  const { validator, handler } = options;
  if (validator) {
    validator(config);
  }
  return handler(config);
};
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, ClosureCall);
    ensure!(
        crate_has_field(&ctx, "handler"),
        "no read of field `handler`"
    );
    ensure!(
        crate_has_field(&ctx, "validator"),
        "no read of field `validator`"
    );
    Ok(())
}

#[test]
fn lowers_imported_static_string_split_helper() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r#"
import _ from "./lodash-compat";

export const run = (value: string) => _.split(value, '/');
"#),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "run", "run(value: String) -> List<String>")?;
    ensure_exprs!(&ctx, StringSplit);
    Ok(())
}

#[test]
fn lowers_imported_static_array_join_helper() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r#"
import _ from "./lodash-compat";

export const run = (values: string[]) => _.join(values, '/');
"#),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "run", "run(values: List<String>) -> String")?;
    ensure_exprs!(&ctx, StringJoin);
    Ok(())
}

#[test]
fn lowers_global_string_constructor_as_callback_value() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
const castIncludes = (arr: unknown[], val: unknown, cast: (val: unknown) => unknown): boolean =>
  arr.map((val) => cast(val)).includes(cast(val));

export const includesString = (arr: unknown[], val: unknown) => castIncludes(arr, val, String);
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, PrimitiveCast, ListContains, Closure);
    Ok(())
}

#[test]
fn lowers_empty_callback_arrays_with_asserted_type() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
const keysDeep = (obj: object): string[] =>
  Object.keys(obj).reduce((acc, key) => acc, [] as string[]);
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, ListReduce, DictProjection);
    Ok(())
}

#[test]
fn lowers_imported_static_array_concat_helper() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
declare const _: any;

export const run = (left: string[], right: string[]) => _.concat(left, right);
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, BindThis);
    ensure!(crate_has_field(&ctx, "concat"), "no read of field `concat`");
    Ok(())
}

#[test]
fn lowers_imported_static_array_concat_helper_with_erased_right() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
declare const _: any;

declare const right: unknown;
export const run = (left: string[]) => _.concat(left, right);
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, BindThis);
    ensure!(crate_has_field(&ctx, "concat"), "no read of field `concat`");
    ensure!(crate_has_field(&ctx, "right"), "no read of field `right`");
    Ok(())
}

#[test]
fn lowers_array_concat_with_erased_left_and_concrete_list_right() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
declare const _: any;

declare const left: unknown[];
declare const right: string[];
export const run = () => _.concat(left, right);
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, BindThis);
    ensure!(crate_has_field(&ctx, "concat"), "no read of field `concat`");
    ensure!(crate_has_field(&ctx, "left"), "no read of field `left`");
    ensure!(crate_has_field(&ctx, "right"), "no read of field `right`");
    Ok(())
}

#[test]
fn lowers_print_value_stdlib_surfaces() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
const symbolToString = typeof Symbol !== 'undefined' ? Symbol.prototype.toString : () => '';
const errorToString = Error.prototype.toString;

function printSimpleValue(val: unknown, quoteStrings = false) {
  if (typeof val === 'function') return `[Function ${val.name || 'anonymous'}]`;
  if (typeof val === 'symbol') return symbolToString.call(val);
  if (val instanceof Error) return errorToString.call(val);
  const v = val as Date;
  return Number.isNaN(v.getTime()) ? `${v}` : v.toISOString();
}

function printValue(value: unknown, quoteStrings: boolean) {
  return JSON.stringify(
    value,
    function replacer(key, value) {
      const result = printSimpleValue(this[key], quoteStrings);
      if (result !== null) return result;
      return value;
    },
    2
  );
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(
        &ctx,
        InstanceOf,
        JsonStringify,
        DateToIsoString,
        ErasedFunctionMethodCall
    );
    Ok(())
}

#[test]
fn lowers_in_check_on_generic_object_receiver() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
const isObjKey = <T extends object>(key: string | symbol | number, obj: T): key is keyof T => {
  return key in obj;
};
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, DictContainsKey);
    ensure_signature(
        &ctx,
        "is_obj_key",
        "is_obj_key<T>(key: String | Symbol | Float, obj: T) -> Bool",
    )?;
    Ok(())
}

#[test]
fn lowers_forward_class_construction_and_imported_namespace_base() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r#"
import * as yup from "yup";

export const make = (): InstanceType<typeof StrapiIDSchema> => new StrapiIDSchema();

export class StrapiIDSchema extends yup.MixedSchema {
  constructor() {
    super({ type: 'strapiID' });
  }
}
"#),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "new", "new() -> StrapiIDSchema")?;
    ensure!(
        crate_has_new(&ctx, "StrapiIDSchema"),
        "no construction of `StrapiIDSchema`"
    );
    Ok(())
}

#[test]
fn lowers_imported_static_member_as_array_callback() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
declare const _: any;

export const run = (value: object) => Object.values(value).every(_.isFunction);
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, ListCallback, PrimitiveCast, DictProjection);
    Ok(())
}

#[test]
fn lowers_nested_static_member_as_array_callback() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
declare const providers: { condition: { get: (value: string) => unknown } };

export const run = (values: string[]) => values.map(providers.condition.get);
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, ListCallback);
    ensure!(crate_has_field(&ctx, "get"), "no read of field `get`");
    ensure!(
        crate_has_field(&ctx, "condition"),
        "no read of field `condition`"
    );
    Ok(())
}

#[test]
fn lowers_imported_prop_factory_as_array_callback() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
declare const _: any;

export const run = (values: Array<{ result: unknown }>) => values.map(_.prop('result'));
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, ListCallback, BindThis);
    ensure!(crate_has_field(&ctx, "prop"), "no read of field `prop`");
    Ok(())
}

#[test]
fn lowers_imported_functional_map_factory() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
declare const _: any;

const pickResults = _.map(_.prop('result'));
export const run = (values: Array<{ result: unknown }>) => pickResults(values).filter(_.isObject);
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, ListCallback);
    ensure!(crate_has_field(&ctx, "map"), "no read of field `map`");
    ensure!(crate_has_field(&ctx, "prop"), "no read of field `prop`");
    Ok(())
}

#[test]
fn lowers_call_expression_factory_as_array_callback() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
declare const resultPropEq: (value: boolean) => (entry: { result: unknown }) => boolean;

export const run = (values: Array<{ result: unknown }>) => values.every(resultPropEq(false));
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, ListCallback);
    ensure!(
        crate_has_field(&ctx, "result_prop_eq"),
        "no read of field `result_prop_eq`"
    );
    Ok(())
}

#[test]
fn lowers_global_string_constructor_as_array_callback() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
export const run = (values: unknown[]) => values.map(String);
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, ListCallback, PrimitiveCast);
    Ok(())
}

#[test]
fn falls_back_for_arrow_callback_side_effect_if_blocks() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
declare function mergeWith(
  callback: (objValue: unknown, srcValue: unknown) => unknown,
  left: unknown,
  right: unknown
): unknown;

export const run = (left: unknown, right: unknown) =>
  mergeWith((objValue, srcValue) => {
    if (Array.isArray(objValue)) {
      return Array.from(new Set(objValue.concat(srcValue)));
    }
    return undefined;
  }, left, right);
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, ListConcat, ListToSet, SetProjection);
    Ok(())
}

#[test]
fn lowers_parenthesized_union_tuple_element_types() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
type Fragment = { id: string };
type Nested = { path: string };
type Params = [string, (Fragment | Nested)];
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure!(crate_has_item(&ctx, "Params"), "no item named `Params`");
    ensure!(
        crate_has_type(&ctx, "Fragment | Nested"),
        "no type mentioning `Fragment | Nested`"
    );
    Ok(())
}

#[test]
fn lowers_array_concat_on_optional_list_after_array_guard() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
interface Permission {
  conditions?: string[];
}

export const run = (condition: string, permission: Permission) => {
  const { conditions } = permission;
  return Array.isArray(conditions) ? conditions.concat(condition) : [condition];
};
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, Conditional, ListConcat, UnknownIs);
    Ok(())
}

#[test]
fn lowers_this_return_types_in_interfaces_as_erased_self() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
export interface Registry {
  add(path: string): this;
  has(path: string): boolean;
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure!(crate_has_item(&ctx, "Registry"), "no item named `Registry`");
    Ok(())
}

#[test]
fn lowers_destructured_interface_method_parameters() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
interface Event {
  event: string;
  info: Record<string, unknown>;
}

export interface Runner {
  executeListener({ event, info }: Event): Promise<void>;
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure!(crate_has_item(&ctx, "Runner"), "no item named `Runner`");
    Ok(())
}

#[test]
fn allows_interface_extends_object_type_alias() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
type Generic = {
  [method: string | number | symbol]: unknown;
};

export interface RouterConfig extends Generic {
  find?: unknown;
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure!(
        crate_has_item(&ctx, "RouterConfig"),
        "no item named `RouterConfig`"
    );
    Ok(())
}

#[test]
fn lowers_function_arguments_as_array_like_unknown() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
declare function isEmptyish(value: unknown): boolean;

function empty(): boolean {
  return isEmptyish(arguments);
}

function nonEmpty(value: string, count: number): boolean {
  return isEmptyish(arguments);
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, ArgumentsObject);
    Ok(())
}

#[test]
fn lowers_function_expression_arguments_object_inside_value_body() -> Result<(), String> {
    // A non-arrow `function` expression used as a value introduces its own
    // `arguments` binding, just like a top-level function declaration. The
    // expression-position lowering path must make the array-like `arguments`
    // object available inside the body instead of rejecting it as only being
    // available inside function bodies (es-toolkit's partial/rest tests rely
    // on `arguments.length` and `Array.from(arguments)` here).
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r#"
declare function isEmptyish(value: unknown): boolean;

const countArgs = function (): number {
  return arguments.length;
};

const captureArgs = function (a: string, b: string): boolean {
  return isEmptyish(arguments);
};

export const result = [countArgs(), captureArgs("a", "b")];
"#),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, ArgumentsObject);
    // `arguments.length` counts the list the function was called with.
    ensure_exprs!(&ctx, Len);
    Ok(())
}

#[test]
fn lowers_object_create_to_erased_prototype_shape() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
declare function isEmptyish(value: unknown): boolean;

const empty = Object.create(Object.create({}));
const filled = Object.create(Object.create({ a: 123 }));

export const result = [isEmptyish(empty), isEmptyish(filled)];
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, ObjectFromPrototype);
    Ok(())
}

#[test]
fn lowers_constructor_type_annotation_to_callable() -> Result<(), String> {
    // A constructor-type parameter (`new (message: string) => Error`) must lower
    // to an ordinary callable (`Type::Function`), and `new ctor(message)` inside
    // the function must route through the closure/indirect-call machinery.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export function makeError(
  ctor: new (message: string) => Error,
  message: string,
): Error {
  return new ctor(message);
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(
        ctx.krate
            .bodies
            .iter()
            .flat_map(|body| body.exprs.iter())
            .any(|expr| matches!(expr.kind, ExprKind::ClosureCall { .. }))
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_new_through_value_with_user_class_at_call_site() -> Result<(), String> {
    // A user class passed where a constructor type is expected must be adapted
    // into a constructor closure that performs `new Class(args)`.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
class Widget {
  constructor(public name: string) {}
}

function build<T>(ctor: new (name: string) => T, name: string): T {
  return new ctor(name);
}

export const widget = build(Widget, "gadget");
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(
        ctx.krate
            .bodies
            .iter()
            .flat_map(|body| body.exprs.iter())
            .any(|expr| matches!(expr.kind, ExprKind::Construct { .. }))
    );
    ensure!(
        ctx.krate
            .bodies
            .iter()
            .flat_map(|body| body.exprs.iter())
            .any(|expr| matches!(expr.kind, ExprKind::New { .. }))
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_error_builtin_as_constructor_value_argument() -> Result<(), String> {
    // A builtin `Error` constructor passed where a constructor type is expected
    // is adapted into a closure producing the erased-Error record.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
export function makeError(
  ctor: new (message: string) => Error,
  message: string,
): Error {
  return new ctor(message);
}

export const boom = makeError(TypeError, "boom");
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "make_error",
        "make_error(ctor: fn(String) -> Error, message: String) -> Error",
    )?;
    ensure_exprs!(&ctx, Closure, ClosureCall);
    Ok(())
}

/// Return whether any expression in the crate is typed as `Type::Class` with
/// the given class name, used to assert a construction kept a concrete result.
fn any_expr_is_class(ctx: &HirCtx, class_name: &str) -> bool {
    ctx.krate
        .bodies
        .iter()
        .flat_map(|body| body.exprs.iter())
        .any(|expr| {
            matches!(
                ctx.krate.types.get(expr.ty),
                Some(Type::Class { name, .. }) if ctx.krate.symbols.get(*name) == Some(class_name)
            )
        })
}

#[test]
fn lowers_construct_signature_interface_to_constructor_slot() -> Result<(), String> {
    // A constructor-only interface (`interface C { new (): T }`) is a typed
    // constructor slot: a value of that type lowers to a callable `Type::Function`
    // whose return type is the constructed type, not an erased dictionary.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
interface MapCache {
  size: number;
}

interface MapCacheConstructor {
  new (): MapCache;
}

function make(ctor: MapCacheConstructor): MapCache {
  return new ctor();
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(
        any_expr_is_class(&ctx, "MapCache"),
        "expected a MapCache-typed construction from a constructor-slot parameter"
    );
    ensure!(
        ctx.krate
            .bodies
            .iter()
            .flat_map(|body| body.exprs.iter())
            .any(|expr| matches!(expr.kind, ExprKind::ClosureCall { .. }))
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_callable_object_construct_signature_field() -> Result<(), String> {
    // The `memoize.Cache`-style shape: `memoize` is a callable interface value
    // that also carries a `Cache` field whose type is a construct-signature
    // interface. `new memoize.Cache()` must construct the concrete `MapCache`.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
interface MapCache {
  size: number;
}

interface MapCacheConstructor {
  new (): MapCache;
}

interface Memoize {
  <T>(func: T): T;
  Cache: MapCacheConstructor;
}

declare const memoize: Memoize;

export const cache = new memoize.Cache();
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(
        any_expr_is_class(&ctx, "MapCache"),
        "expected `new memoize.Cache()` to produce a concrete MapCache"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn preserves_construct_slot_through_type_alias() -> Result<(), String> {
    // A type alias for a constructor-only interface must preserve the
    // constructor slot so assignments and `new` keep the constructed type.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
interface MapCache {
  size: number;
}

interface MapCacheConstructor {
  new (): MapCache;
}

type CacheCtor = MapCacheConstructor;

function build(ctor: CacheCtor): MapCache {
  const local: CacheCtor = ctor;
  return new local();
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(
        any_expr_is_class(&ctx, "MapCache"),
        "expected the alias to preserve the constructor slot"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_parameterized_construct_signature_return() -> Result<(), String> {
    // A generic construct signature keeps its constructed return type through
    // the reference: `new (): Box<number>` constructs a concrete `Box`.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
interface Box<T> {
  value: T;
}

interface BoxConstructor {
  new (): Box<number>;
}

function make(ctor: BoxConstructor): Box<number> {
  return new ctor();
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(
        any_expr_is_class(&ctx, "Box"),
        "expected a Box-typed construction from a generic construct signature"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_stdlib_method_call_inside_timer_callback_body() -> Result<(), String> {
    // A statically-resolvable stdlib method call inside a callback body
    // (`controller.abort()` in the `setTimeout` callback) is not modeled by the
    // compact side-effect-free callback IR, which only lowers a bounded method
    // table. Before issue #64 this surfaced the blocker
    // "callback method `abort` is not lowered into closure bodies yet". The
    // arrow-expression lowering now falls back to the full closure-body path,
    // which routes the receiver through the general method-call lowering (the
    // same path a non-callback `controller.abort()` uses). Mirrors es-toolkit's
    // promise/delay.spec.ts `setTimeout(() => controller.abort(), 50)`.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export function abortLater(): void {
  const controller = new AbortController();
  setTimeout(() => controller.abort(), 50);
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(
        ctx.krate.bodies.iter().any(|body| {
            body.exprs.iter().any(|expr| {
                matches!(
                    &expr.kind,
                    ExprKind::Closure(closure) if closure_has_cfg_body(&ctx, closure)
                )
            })
        }),
        "stdlib method call inside a callback body did not lower through a closure body"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_date_method_call_inside_map_callback_body() -> Result<(), String> {
    // `date.getTime()` called inside a `.map()` callback is a statically-typed
    // `Date` method that the compact callback IR does not model. The closure-body
    // fallback lowers it through the general method-call path instead of
    // surfacing "callback method `getTime` is not lowered into closure bodies
    // yet". Mirrors es-toolkit's math/maxBy.spec.ts `date => date.getTime()`.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export function toTimes(dates: Date[]): number[] {
  return dates.map((d) => d.getTime());
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(
        ctx.krate.bodies.iter().any(|body| {
            body.exprs.iter().any(|expr| {
                matches!(
                    &expr.kind,
                    ExprKind::Closure(closure) if closure_has_cfg_body(&ctx, closure)
                )
            })
        }),
        "Date method call inside a map callback did not lower through a closure body"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_captured_class_method_call_inside_map_callback_body() -> Result<(), String> {
    // A captured class instance whose method is called inside a `.map()` callback
    // body (`c.scaled(x)`, where `scaled` reads `this.base` through a local) must
    // lower without the "callback method is not lowered into closure bodies yet"
    // blocker. The receiver `c` is captured into the synthesized closure and the
    // method is dispatched with the callback's element argument.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
class Counter {
  base: number;
  constructor(b: number) {
    this.base = b;
  }
  scaled(x: number): number {
    const factor = this.base;
    return x * factor;
  }
}

export function scaleAll(xs: number[]): number[] {
  const c = new Counter(2);
  return xs.map((x) => c.scaled(x));
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(
        ctx.krate.bodies.iter().any(|body| {
            body.exprs.iter().any(|expr| {
                matches!(
                    &expr.kind,
                    ExprKind::Closure(closure) if !closure.captures.is_empty()
                )
            })
        }),
        "captured class method callback did not produce a capturing closure"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_string_includes_inside_filter_callback_body() -> Result<(), String> {
    // `s.includes(sub)` called inside a `.filter()` callback body is a
    // statically-typed `String.prototype.includes` that the compact callback IR
    // did not model: only the array-receiver `includes` arm existed, so a string
    // (or erased) receiver surfaced "callback method `includes` is not lowered
    // into closure bodies yet". The closure-body path now mirrors the direct
    // `string_contains_call` lowering, emitting a `StringContains`. This is the
    // dominant callback blocker across the quicktype/knip probes.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export function withNeedle(words: string[], needle: string): string[] {
  return words.filter((w) => w.includes(needle));
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(
        ctx.krate.bodies.iter().any(|body| {
            body.exprs
                .iter()
                .any(|expr| matches!(&expr.kind, ExprKind::StringContains { .. }))
        }),
        "string .includes() inside a filter callback body did not lower to StringContains"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_string_includes_with_position_inside_map_callback_body() -> Result<(), String> {
    // The optional numeric `position` argument of `String.prototype.includes`
    // must thread through the callback-body lowering as `from_index`, matching
    // the direct lowering's second-argument handling.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
export function hasFromOne(words: string[]): boolean[] {
  return words.map((w) => w.includes("a", 1));
}
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(
        ctx.krate.bodies.iter().any(|body| {
            body.exprs.iter().any(|expr| {
                matches!(
                    &expr.kind,
                    ExprKind::StringContains {
                        from_index: Some(_),
                        ..
                    }
                )
            })
        }),
        "string .includes(needle, position) inside a callback body did not carry from_index"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_callback_ternary_with_differing_list_branches() -> Result<(), String> {
    // A `.map` callback ternary whose branches are arrays of different element
    // types (`string[]` vs `number[]`) must reconcile to a single list type
    // (a concrete `List<string | number>`) instead of rejecting the branches
    // as incompatible. Mirrors es-toolkit's `fill.spec.ts`
    // `value => (value === undefined ? ['a', 'a', 'a'] : [1, 2, 3])`.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export function widen(values: (string | undefined)[]): (string | number)[][] {
  return values.map(value => (value === undefined ? ['a', 'a', 'a'] : [1, 2, 3]));
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(
        ctx.krate.bodies.iter().any(|body| {
            body.exprs.iter().any(|expr| {
                matches!(&expr.kind, ExprKind::Conditional { .. })
                    && matches!(ctx.krate.types.get(expr.ty), Some(Type::List(_)))
            })
        }),
        "callback ternary with differing list branches did not unify to a list type"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_callback_ternary_with_empty_list_branch() -> Result<(), String> {
    // A `.map` callback ternary whose alternate is an empty array literal
    // (`['0'] : []`) must reconcile the two list branches instead of aborting,
    // since the empty-array branch has no concrete element type. Mirrors
    // es-toolkit's `keys.spec.ts`
    // `value => (typeof value === 'string' ? ['0'] : [])`.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export function keyEcho(values: unknown[]): string[][] {
  return values.map(value => (typeof value === 'string' ? ['0'] : []));
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(
        ctx.krate.bodies.iter().any(|body| {
            body.exprs.iter().any(|expr| {
                matches!(&expr.kind, ExprKind::Conditional { .. })
                    && matches!(ctx.krate.types.get(expr.ty), Some(Type::List(_)))
            })
        }),
        "callback ternary with empty-list branch did not unify to a list type"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_callback_if_else_returning_values_as_conditional() -> Result<(), String> {
    // A `.map` callback whose body is an `if/else` where both arms terminate
    // with a value infers its return from those arms: the closure answers
    // `string`, so the mapped list is `string[]`.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
export function classify(values: number[]): string[] {
  return values.map(value => {
    if (value > 0) {
      return "pos";
    } else {
      return "nonpos";
    }
  });
}
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    let string_ty = ctx.krate.types.intern(Type::String);
    ensure!(
        ctx.krate.bodies.iter().any(|body| {
            body.exprs.iter().any(|expr| {
                matches!(&expr.kind, ExprKind::Closure(closure) if closure.return_ty == string_ty)
            })
        }),
        "value-yielding if/else callback lost its string return type"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_callback_if_else_chain_with_param_mutation_via_closure_body() -> Result<(), String> {
    // A `.map` callback with an `if/else if` chain that mutates the callback
    // parameter before falling through to shared trailing statements cannot be
    // modeled by the compact side-effect-free callback IR; it must fall back to
    // full closure-body lowering (which makes parameters mutable locals) instead
    // of surfacing the "direct conditional expression lowering" blocker. Mirrors
    // es-toolkit's `toFinite.spec.ts` mapper.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export function normalize(values: number[]): number[][] {
  return values.map(value => {
    if (value === Infinity) {
      value = 1;
    } else if (value !== value) {
      value = 0;
    }
    const neg = value === 0 ? 0 : -value;
    return [value, neg];
  });
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(
        ctx.krate.bodies.iter().any(|body| {
            body.exprs
                .iter()
                .any(|expr| matches!(&expr.kind, ExprKind::Closure(_)))
        }),
        "param-mutating if/else callback did not fall back to a closure body"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_callback_final_if_else_with_mutation() -> Result<(), String> {
    // An `if/else` that is the *final* statement of a callback (no trailing
    // statements) but whose arms mutate a captured local instead of returning a
    // value must still lower cleanly (through the callback side-effect path or
    // full closure-body fallback) rather than surfacing a hard "branch must
    // terminate" error once the alternate arm is accepted.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export function tally(values: number[]): number {
  let count = 0;
  values.forEach(value => {
    if (value > 0) {
      count = count + 1;
    } else {
      count = count - 1;
    }
  });
  return count;
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "tally", "tally(values: List<Float>) -> Float")?;
    ensure_exprs!(&ctx, BinOp);
    ensure_no_exprs!(&ctx, Closure, ListCallback);
    Ok(())
}

#[test]
fn lowers_erased_iterator_next_done_value_loop() -> Result<(), String> {
    // Driving an `Iterable<unknown>` through the manual iterator protocol —
    // `data[Symbol.iterator]().next()` then `while (!step.done)` reading
    // `step.value` — is the es-toolkit `fp/pipe.ts` shape.
    //
    // Corrected expectation (iterator-protocol completion, item 4). Old
    // requirement: `Iterable<unknown>` lowered as `unknown[]`, whose
    // `[Symbol.iterator]()` had no typed iterator, so `step` had to be the
    // erased `Unknown` boundary and `.done`/`.value` erased field reads. New
    // requirement: `Iterable<T>` is its `[Symbol.iterator]` thunk
    // (`() => Iterator<T>`, `docs/design/iterator-protocol.md`), so the call
    // answers the typed `Iterator<unknown>` and `step` is the typed step
    // `IteratorResult<unknown>`: only the element stays `unknown`, as the
    // source declares it. The guarantee the old test kept (the loop lowers,
    // no field-access refusal) holds with a stronger type.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export function drive(data: Iterable<unknown>): unknown[] {
  const result: unknown[] = [];
  const iterator = data[Symbol.iterator]();
  let step = iterator.next();
  while (!step.done) {
    result.push(step.value);
    step = iterator.next();
  }
  return result;
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let drive = named_function_item(&ctx, module, "drive")?;
    let body = function_body(&ctx, drive)?;
    let has_typed_step = body.locals.iter().any(|local| {
        local
            .name
            .is_some_and(|name| ctx.krate.symbols.get(name) == Some("step"))
            && matches!(
                ctx.krate.types.get(local.ty),
                Some(Type::GeneratorResult { .. })
            )
    });
    ensure!(
        has_typed_step,
        "the iterator `step` should be the typed `IteratorResult<unknown>`"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_erased_iterator_field_reads() -> Result<(), String> {
    // The `.done`/`.value` reads on the step of an `Iterable<unknown>`'s
    // iterator.
    //
    // Corrected expectation (iterator-protocol completion, item 4). Old
    // requirement: the step was erased, so the reads were dynamic `Field`
    // reads. New requirement: the step is the typed `IteratorResult<unknown>`
    // (see `lowers_erased_iterator_next_done_value_loop`), so they are the
    // protocol's `GeneratorDone` / `GeneratorValue` reads.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export function firstValue(data: Iterable<unknown>): unknown {
  const step = data[Symbol.iterator]().next();
  if (step.done) {
    return undefined;
  }
  return step.value;
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure_exprs!(&ctx, GeneratorDone, GeneratorValue);
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn erased_receiver_next_is_not_swallowed_by_sinon_helper() -> Result<(), String> {
    // The Sinon fake-timers helper claims method names like `next`/`reset` on a
    // clock value. It must only fire for an actual `SinonFakeTimers` receiver:
    // matching any erased `unknown` receiver used to force ordinary same-named
    // methods to a unit `None`, breaking downstream field access. Here
    // `iterator.next()` on an erased iterator must survive as a dynamic value so
    // `.value` still reads.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export function head(data: Iterable<unknown>): unknown {
  const iterator = data[Symbol.iterator]();
  return iterator.next().value;
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let head = named_function_item(&ctx, module, "head")?;
    ensure!(
        matches!(ctx.krate.types.get(head.return_ty), Some(Type::Unknown)),
        "erased iterator `.next().value` should return the Unknown dynamic boundary"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn sinon_fake_timers_clock_methods_still_lower() -> Result<(), String> {
    // Regression guard for the Sinon receiver restriction: methods invoked on an
    // actual `sinon.SinonFakeTimers` clock (read directly or through an optional
    // `clock?`) must still lower through the fake-timers helper.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
import sinon from "sinon";
import { it } from "vitest";

function useClock(): void {
  let clock: sinon.SinonFakeTimers | undefined;
  clock = sinon.useFakeTimers(0);
  clock.tick(10);
  clock?.next();
  clock?.restore();
}
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "use_clock", "use_clock() -> None")?;
    ensure_exprs!(&ctx, ClosureCall, OptionalField);
    ensure!(
        crate_has_type(&ctx, "SinonFakeTimers"),
        "no type mentioning `SinonFakeTimers`"
    );
    Ok(())
}

#[test]
fn lowers_suppressed_zero_argument_overload_call_against_implementation() -> Result<(), String> {
    // A `@ts-expect-error` pragma on the preceding line marks the call as
    // deliberately invalid source (a lodash-compat runtime probe such as
    // `expect(split())`), so overload resolution falls back to the
    // implementation signature instead of aborting on the overload table.
    let mut ctx = HirCtx::new();
    lower_checked_ok(
        ts!(r"
function joinText(left: string | null | undefined, right?: string): string;
function joinText(left: string | null | undefined, index: number, guard: object): string;
function joinText(left?: any, right?: any, sep?: any): string {
  return `${left ?? ''}${sep ?? '-'}${right ?? ''}`;
}

function probe(): string {
  // @ts-expect-error
  return joinText();
}
"),
        &mut ctx,
    )?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "probe", "probe() -> String")?;
    ensure_exprs!(&ctx, Call, OptionalCoalesce);
    Ok(())
}

#[test]
fn lowers_ts_ignore_suppressed_under_applied_overload_call() -> Result<(), String> {
    // `@ts-ignore` also suppresses the checker on the next line (the compat
    // specs mix both pragmas), so an under-applied call — one argument where
    // every overload demands at least two — lowers against the implementation
    // types and keeps the implementation return type.
    let mut ctx = HirCtx::new();
    let module_id = lower_checked_ok(
        ts!(r"
function scale(value: number, factor: number): number;
function scale(value: number, factor: number, offset: number): number;
function scale(value: number, factor?: number, offset?: number): number {
  if (factor === undefined) {
    return value;
  }
  return value * factor + (offset ?? 0);
}

function probe(): number {
  // @ts-ignore - testing runtime behavior when only one argument is provided
  return scale(5);
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let function = function_item(&ctx, module, 1)?;
    ensure!(
        matches!(ctx.krate.types.get(function.return_ty), Some(Type::Float)),
        "suppressed under-applied call should keep the implementation return type"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn rejects_unsuppressed_overload_call_with_missing_arguments() -> Result<(), String> {
    // Without a suppression pragma the overload table stays authoritative: a
    // zero-argument call over required-parameter overloads must keep failing
    // so genuine signature mismatches are still surfaced.
    let mut ctx = HirCtx::new();
    let errors = checked_lowering_errors(
        ts!(r"
function scale(value: number, factor: number): number;
function scale(value: number, factor: number, offset: number): number;
function scale(value: number, factor?: number, offset?: number): number {
  return value * (factor ?? 1) + (offset ?? 0);
}

function probe(): number {
  return scale();
}
"),
        &mut ctx,
    )?;
    ensure!(
        errors
            .iter()
            .any(|error| error.message.contains("no overload of `scale`")),
        "unsuppressed overload mismatch should still be rejected"
    );
    Ok(())
}

#[test]
fn suppression_pragma_does_not_leak_past_intervening_code() -> Result<(), String> {
    // The pragma applies to the line that follows it; a later statement in
    // the same block must not inherit the suppression through the 256-byte
    // window heuristic used for coded `@ts-expect-error` scans.
    let mut ctx = HirCtx::new();
    let errors = checked_lowering_errors(
        ts!(r"
function scale(value: number, factor: number): number;
function scale(value: number, factor: number, offset: number): number;
function scale(value: number, factor?: number, offset?: number): number {
  return value * (factor ?? 1) + (offset ?? 0);
}

function probe(): number {
  // @ts-expect-error
  const first = scale();
  const second = scale();
  return second;
}
"),
        &mut ctx,
    )?;
    ensure!(
        errors
            .iter()
            .any(|error| error.message.contains("no overload of `scale`")),
        "suppression must stop at the line the pragma annotates"
    );
    Ok(())
}

#[test]
fn prefers_undefined_absorbing_overload_for_void_callback() -> Result<(), String> {
    // `void`, `undefined`, and `null` intern as one `None` type, so the first
    // overload can bind `R := None` and slip past a constraint that tsc would
    // fail for `void`. The candidate that absorbs the callback's undefined
    // return through an explicit `R | undefined` slot mirrors the checker's
    // real selection and must win, keeping the value type (`R | T`) instead of
    // collapsing the call's result to `None`.
    let mut ctx = HirCtx::new();
    let module_id = lower_checked_ok(
        ts!(r"
type Customizer<T, R> = (value: T, key: number | string | undefined) => R;

function cloneWith<T, R extends object | string | number | boolean | null>(
  value: T,
  customizer: Customizer<T, R>
): R;
function cloneWith<T, R>(value: T, customizer: Customizer<T, R | undefined>): R | T;
function cloneWith<T, R>(value: T, customizer?: Customizer<T, R | undefined>): T | R {
  return value;
}

function noop(): void {}

function probe(): unknown {
  return cloneWith({ a: 1 }, noop);
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let function = function_item(&ctx, module, 3)?;
    let body = function_body(&ctx, function)?;
    let call_types = body
        .exprs
        .iter()
        .filter(|expr| matches!(expr.kind, ExprKind::Call { .. }))
        .map(|expr| expr.ty)
        .collect::<Vec<_>>();
    ensure!(
        !call_types.is_empty(),
        "probe should lower the cloneWith call"
    );
    ensure!(
        call_types
            .iter()
            .all(|ty| !matches!(ctx.krate.types.get(*ty), Some(Type::None(_)))),
        "void callback must not collapse the overload result to None"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_default_sort_on_union_element_arrays() -> Result<(), String> {
    // JavaScript's comparator-less `sort()` compares the `ToString` coercion of
    // each element, so mixed string/number lists (es-toolkit
    // `values(object).sort()`) must lower to a `ListSort` instead of failing
    // with "array sort supports boolean, number, and string arrays for now".
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function sortMixed(values: Array<string | number>): Array<string | number> {
  return values.sort();
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(
        ctx.krate
            .bodies
            .iter()
            .any(|body| body.exprs.iter().any(|expr| matches!(
                expr.kind,
                ExprKind::ListSort {
                    comparator: None,
                    ..
                }
            )))
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_default_sort_on_erased_element_arrays() -> Result<(), String> {
    // Erased (`unknown`) element lists also default-sort by string coercion
    // (es-toolkit `shuffle(object).sort()` where the element type is an
    // indexed-access surface).
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function sortErased(values: unknown[]): unknown[] {
  return values.sort();
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(
        ctx.krate
            .bodies
            .iter()
            .any(|body| body.exprs.iter().any(|expr| matches!(
                expr.kind,
                ExprKind::ListSort {
                    comparator: None,
                    ..
                }
            )))
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn concat_widens_element_type_for_null_list_argument() -> Result<(), String> {
    // JavaScript `A[].concat(B[])` yields `Array<A | B>`. Appending a
    // null-element list onto `number[]` (es-toolkit reverse.spec's
    // `range(n).concat([null as any])`) must widen the result element to the
    // nullable form (`Optional<Float>`, the same shape `[0, 1, null]` infers)
    // instead of failing with "array concat requires an array or element
    // argument matching the receiver".
    //
    // Expectation corrected 2026-12 (bare `null` typed apart from `undefined`):
    // old `List<Optional(Float, Undefined)>`, new `List<Optional(Float, Null)>`,
    // `(number | null)[]`, the type the appended `null` element gives the
    // result, as `[0, 1, null]` now infers. The requirement is unchanged: the
    // concat lowers, widening the element to the nullable form.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function pad(values: number[]): unknown {
  return values.concat([null as any]);
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(ctx.krate.bodies.iter().any(|body| {
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::ListConcat { .. }))
    }));
    let float_ty = ctx.krate.types.intern(Type::Float);
    let optional_float = ctx
        .krate
        .types
        .intern(Type::Optional(float_ty, smelt_hir::Absence::Null));
    let widened_list = ctx.krate.types.intern(Type::List(optional_float));
    ensure!(
        ctx.krate
            .bodies
            .iter()
            .any(|body| body
                .exprs
                .iter()
                .any(|expr| matches!(expr.kind, ExprKind::ListConcat { .. })
                    && expr.ty == widened_list)),
        "concat with a null-element list should produce a List<Optional<Float>> result"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_matches_property_array_iteratee_callback() -> Result<(), String> {
    // The lodash array iteratee shorthand `[path, srcValue]` passed to a
    // namespace member (es-toolkit memoize.spec's
    // `lodashStable.find(this.__data__, ['key', key])`) must lower instead of
    // failing with "array callback methods currently require arrow function
    // callbacks".
    //
    // Old requirement: the call was lowered as `Array.prototype.find` with the
    // shorthand turned into a synthesized closure, and its result was a
    // fabricated `None` (the namespace's own `find` never ran). New
    // requirement: a namespace member is that module's function, called as
    // written, with the iteratee array passed as the list it is; the module
    // implements the shorthand. Asserting the synthesized closure pinned the
    // placeholder, not JavaScript's behaviour.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
import * as utils from "./utils";

function lookup(entries: Array<{ key: string; value: string }>, key: string): unknown {
  return utils.find(entries, ['key', key]);
}
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, ListLit);
    ensure!(
        !crate_has_expr(&ctx, |kind| matches!(kind, ExprKind::ListCallback { .. })),
        "a namespace member call is not `Array.prototype.find`"
    );
    Ok(())
}

#[test]
fn lowers_object_builtin_as_identity_callback() -> Result<(), String> {
    // `xs.map(Object)` boxes each element; Smelt does not model wrapper
    // objects separately from their primitives, so the callback is the typed
    // identity and the mapped list keeps its concrete `string` element type
    // (es-toolkit parseInt.spec's `['6', '08', '10'].map(Object)`).
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function boxAll(values: string[]): unknown {
  const boxed = values.map(Object);
  return boxed;
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    let string_ty = ctx.krate.types.intern(Type::String);
    let string_list = ctx.krate.types.intern(Type::List(string_ty));
    ensure!(
        ctx.krate
            .bodies
            .iter()
            .any(|body| body
                .exprs
                .iter()
                .any(|expr| matches!(expr.kind, ExprKind::ListCallback { .. })
                    && expr.ty == string_list)),
        "map(Object) should keep the concrete string element type"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_in_operator_inside_callback_array_literal() -> Result<(), String> {
    // Binary elements of a callback array literal route through the full
    // callback expression dispatcher, so `in` works there just like in any
    // other callback position (es-toolkit unset.spec's
    // `props.map(key => [unset(object, key), toString(key) in object])`).
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function flags(keys: string[], object: { [key: string]: number }): boolean[][] {
  return keys.map(key => [key !== '', key in object]);
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "flags",
        "flags(keys: List<String>, object: Dict<String, Float>) -> List<List<Bool>>",
    )?;
    ensure_exprs!(&ctx, DictContainsKey, ListCallback);
    Ok(())
}

#[test]
fn compound_member_assignment_in_callback_retries_closure_body() -> Result<(), String> {
    // A compound member-target store inside a callback (`args[1] += ''`,
    // es-toolkit pickBy.spec) cannot be modeled by the side-effect-free
    // callback expression IR; it must retry through full closure-body lowering
    // instead of failing with "callback assignment targets must be captured
    // locals".
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function tag(rows: string[][], suffix: string): string[][] {
  return rows.map(row => {
    row[0] += suffix;
    return row;
  });
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(
        &ctx,
        "tag",
        "tag(rows: List<List<String>>, suffix: String) -> List<List<String>>",
    )?;
    ensure_exprs!(&ctx, Index, BinOp, ListCallback);
    Ok(())
}

/// A comparator-less `sort()` over a list whose element type is a type
/// parameter follows JavaScript's default (`ToString`) ordering, exactly like an
/// `unknown`/union element list. A leaked type parameter (e.g. the `T[keyof T]`
/// element of a cross-module generic `values<T>(...)` result reached through an
/// erased value) renders as `SmeltUnknown` and sorts through the same string
/// coercion. This must lower to `ListSort` instead of being rejected with
/// "array sort supports boolean, number, and string arrays for now".
#[test]
fn lowers_default_sort_over_type_parameter_list() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export function sortItems<T>(items: T[]): T[] {
  return items.sort();
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let function = function_item(&ctx, module, 0)?;
    let body = function_body(&ctx, function)?;
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::ListSort { .. })),
        "type-parameter list sort did not lower to ListSort",
    );
    Ok(())
}

/// A `new Set()` whose contextual type hint is a `Set<T>` wrapped in an
/// `Optional`/`Union` (`let s: Set<number> | undefined = ...`) recovers the set
/// element type from that hint instead of rejecting the construction, mirroring
/// the graceful empty `new Map()` fallback. es-toolkit's `isMatchWith` spec
/// conditionally assigns `set1 = new Set()` to a `Set<unknown> | undefined`
/// binding.
#[test]
fn lowers_new_set_assigned_to_optional_set_binding() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export function build(): boolean {
  let s: Set<number> | undefined;
  s = new Set();
  return s !== undefined;
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let function = function_item(&ctx, module, 0)?;
    let body = function_body(&ctx, function)?;
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::SetLit(_))),
        "empty new Set() with an optional Set hint did not lower to SetLit",
    );
    Ok(())
}

#[test]
fn postfix_increment_in_ternary_consequent_stays_in_arm_block() -> Result<(), String> {
    // Regression: a postfix `k++` inside a ternary consequent (`cond ? xs[k++] :
    // y`) must increment `k` only when the consequent arm is taken. The update's
    // store was previously pushed into the enclosing statement block, hoisting
    // the increment out of the branch so it ran unconditionally — the es-toolkit
    // `partial`/`partialRight` `providedArgs[idx++]` placeholder bug. The arm's
    // side effects must now live in an `ExprKind::Block` wrapping the consequent.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export function pick(cond: boolean, xs: number[], y: number): number {
  let k = 0;
  return cond ? xs[k++] : y;
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let function = function_item(&ctx, module, 0)?;
    let body = function_body(&ctx, function)?;

    // Locate the ternary and confirm the increment store (a `Let`/`Assign`) sits in
    // a block inside its consequent, so it runs only when that arm is taken.
    let then_expr = body
        .exprs
        .iter()
        .find_map(|expr| match expr.kind {
            ExprKind::Conditional { then_expr, .. } => Some(then_expr),
            _ => None,
        })
        .ok_or_else(|| "no Conditional expression lowered".to_owned())?;
    let mut pending = vec![then_expr];
    let mut arm_store = None;
    while let Some(expr) = pending.pop() {
        let kind = &body.exprs[expr.0 as usize].kind;
        if let ExprKind::Block(block) = kind {
            arm_store = Some(*block);
            break;
        }
        drop(kind.clone().try_map_child_exprs(&mut |child| {
            pending.push(child);
            Ok::<_, std::convert::Infallible>(child)
        }));
    }
    let arm_block =
        arm_store.ok_or_else(|| "the ternary consequent holds no statement block".to_owned())?;
    ensure!(
        body.blocks[arm_block.0 as usize]
            .stmts
            .iter()
            .any(|stmt_id| matches!(body.stmts[stmt_id.0 as usize], Stmt::Assign { .. })),
        "consequent arm block does not carry the `k++` increment store",
    );

    // The increment store must NOT be hoisted into the function root block.
    let root_has_assign = body.blocks[body.root.0 as usize]
        .stmts
        .iter()
        .any(|stmt_id| matches!(body.stmts[stmt_id.0 as usize], Stmt::Assign { .. }));
    ensure!(
        !root_has_assign,
        "postfix increment store was hoisted to the enclosing statement block",
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

/// Calling a global the non-DOM profile declares absent lowers to a THROW,
/// not to a blocker and not to an erased no-op.
///
/// Hono's `hono-base.ts` calls `addEventListener` (under its own `@ts-ignore`),
/// which Node does not define. JavaScript answers a name that is not defined
/// with `ReferenceError`, so the program is correct and it is the *call* that
/// throws — reporting a blocker would refuse a valid program, and erasing the
/// call to a no-op would silently skip the registration.
#[test]
fn absent_global_call_lowers_to_a_throw() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
export const listen = (): void => {
  addEventListener("fetch", () => undefined);
};
"#),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;

    // Some body in the crate must throw the ReferenceError message.
    let throws_reference_error = ctx.krate.bodies.iter().any(|body| {
        body.stmts.iter().any(|stmt| match stmt {
            Stmt::Throw(expr) => matches!(
                body.exprs.get(expr.0 as usize).map(|expr| &expr.kind),
                Some(ExprKind::Literal(Literal::String(text)))
                    if text == "ReferenceError: addEventListener is not defined"
            ),
            _ => false,
        })
    });
    ensure!(
        throws_reference_error,
        "an absent global must lower to a thrown ReferenceError naming it",
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

/// A global the profile *does* have is untouched by the absent-global path.
///
/// The negative half matters: the absent set drives both this lowering and the
/// `"X" in globalThis` fold, so a name wrongly added to it would start throwing
/// at runtime instead of merely answering a probe differently.
#[test]
fn present_global_call_does_not_throw() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export const now = (): number => Date.now();
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    let throws = ctx
        .krate
        .bodies
        .iter()
        .any(|body| body.stmts.iter().any(|stmt| matches!(stmt, Stmt::Throw(_))));
    ensure!(!throws, "a present global must not lower to a throw");
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

/// A self-referential class keeps its whole field set and its constructor arity.
///
/// `children: Node2[]` and `parent?: Node2` both mention `Node2` inside
/// `Node2`, so lowering the field types requires the class to already be
/// resolvable while it is still being built. Nothing pinned this shape before,
/// which is why a report of radash's `class Person { friends: Person[] = [];
/// self?: Person }` emitting a field-less struct could not be checked against a
/// test. (That report did not reproduce — see
/// `radash-self-referential-class.md` (in git history) — and this fixture exists so
/// the next such claim is answered by a run rather than by an argument.)
#[test]
fn self_referential_class_keeps_fields_and_constructor_arity() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export class Node2 {
  children: Node2[] = [];
  parent?: Node2;
  label: string;
  constructor(label: string) {
    this.label = label;
  }
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;

    let class = ctx
        .krate
        .items
        .iter()
        .find_map(|item| match item {
            Item::Class(class) if ctx.krate.symbols.get(class.name) == Some("Node2") => Some(class),
            _ => None,
        })
        .ok_or_else(|| "class Node2 was not lowered".to_owned())?;

    let field_names = class
        .fields
        .iter()
        .filter_map(|field| ctx.krate.symbols.get(field.name))
        .collect::<Vec<_>>();
    for expected in ["children", "parent", "label"] {
        ensure!(
            field_names.contains(&expected),
            "self-referential class lost field `{expected}`; got {field_names:?}",
        );
    }
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

/// `let x;` inside an inlined callback block holds `undefined`, as in JavaScript.
///
/// A declaration with no initializer is not a *missing* initializer — it is one
/// spelled by omission, and MIR's `HirStmt::Let` lowering already encodes that
/// rule for module and function bodies. The callback-inlining path never
/// applied it, so an ordinary `let res: T | undefined` inside a callback
/// blocked with "callback block declarations require initializers". This
/// fixture pins the two paths agreeing.
#[test]
fn a_callback_block_declaration_without_an_initializer_defaults_to_undefined() -> Result<(), String>
{
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export const pick = (values: number[]): number => {
  return values.reduce((accumulator: number, item: number): number => {
    let chosen: number | undefined;
    chosen = item > accumulator ? item : accumulator;
    return chosen;
  }, 0);
};
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "pick", "pick(values: List<Float>) -> Float")?;
    ensure_exprs!(&ctx, ListReduce, Conditional);
    Ok(())
}

/// A forward-referenced module callable returning `never` stubs to a THROW.
///
/// The stub builder answers a default value of the declared return type, and
/// `never` has no value to answer: a function declared `never` cannot return.
/// Emitting a throw is the only honest body. Before this, `never` fell through
/// to "return type needs a supported default value" — a blocker on a shape the
/// absent-global lowering itself produces.
#[test]
fn a_forward_referenced_never_returning_callable_stubs_to_a_throw() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export const boom = (): never => {
  throw new Error('unreachable');
};

export const callBoom = (): void => {
  boom();
};
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "boom", "boom() -> Never")?;
    ensure_signature(&ctx, "call_boom", "call_boom() -> None")?;
    ensure_exprs!(&ctx, Call);
    Ok(())
}

/// A union return type stubs to `undefined` when the union admits it.
///
/// `T | undefined` is the common shape, and JavaScript would answer
/// `undefined`, so the stub does too rather than picking an arbitrary arm.
#[test]
fn a_forward_referenced_union_returning_callable_stubs_to_undefined() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export const maybe = (flag: boolean): string | undefined => {
  return flag ? 'yes' : undefined;
};

export const callMaybe = (): void => {
  maybe(true);
};
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "maybe", "maybe(flag: Bool) -> Optional<String>")?;
    ensure_signature(&ctx, "call_maybe", "call_maybe() -> None")?;
    ensure_exprs!(&ctx, Call, Conditional);
    Ok(())
}

/// `Exclude<A, B>` keeps the arms of `A` that `B` does not name.
///
/// A union of NUMERIC LITERAL types is already its arms' common base type
/// (`number`), so subtracting some of those literals still leaves `number`;
/// answering `unknown` there routes an arithmetic field through the runtime
/// carrier. A union whose arms Smelt models distinctly really does lose the
/// named arm.
#[test]
fn lowers_exclude_utility_over_literal_and_modeled_unions() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export type StatusCode = 200 | 204 | 301 | 404 | 500;
export type ContentlessStatusCode = 204 | 304;
export type ContentfulStatusCode = Exclude<StatusCode, ContentlessStatusCode>;

export type Named = string | number | boolean;
export type WithoutNumber = Exclude<Named, number>;
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let alias_ty = |name: &str| {
        module
            .items
            .iter()
            .find_map(|item| match ctx.krate.items.get(item.0 as usize)? {
                Item::TypeAlias(alias) if ctx.krate.symbols.get(alias.name) == Some(name) => {
                    Some(alias.ty)
                }
                _ => None,
            })
    };
    let contentful = alias_ty("ContentfulStatusCode")
        .ok_or_else(|| "missing ContentfulStatusCode alias".to_owned())?;
    ensure!(
        matches!(ctx.krate.types.get(contentful), Some(Type::Float)),
        "Exclude over a numeric-literal union must stay `number`, got {:?}",
        ctx.krate.types.get(contentful)
    );
    let without_number =
        alias_ty("WithoutNumber").ok_or_else(|| "missing WithoutNumber alias".to_owned())?;
    let Some(Type::Union(arms)) = ctx.krate.types.get(without_number).cloned() else {
        return Err(format!(
            "Exclude over a modeled union must stay a union, got {:?}",
            ctx.krate.types.get(without_number)
        ));
    };
    let arm_types: Vec<_> = arms
        .iter()
        .map(|arm| ctx.krate.types.get(*arm).cloned())
        .collect();
    ensure!(
        arm_types.contains(&Some(Type::String)) && arm_types.contains(&Some(Type::Bool)),
        "expected the string and boolean arms to survive, got {arm_types:?}"
    );
    ensure!(
        !arm_types.contains(&Some(Type::Float)),
        "the excluded `number` arm must be dropped, got {arm_types:?}"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

/// An object literal with spreads and no contextual type joins ALL its pieces.
///
/// `{ path: '/', ...opt, secure: true }` has string and boolean values and an
/// optional record source. The record type used to be frozen by the first
/// chunk (`Record<string, string>`), which rejected `...opt` and replaced it by
/// an EMPTY record (Node keeps `opt`'s `path`). The pieces now join into the
/// erased record and every source is kept.
#[test]
fn unhinted_spread_with_heterogeneous_values_keeps_its_sources() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function describe(opt: unknown): string {
  return JSON.stringify(opt);
}
function withDefaults(opt?: { path?: string; secure?: boolean }): string {
  return describe({ path: '/', ...opt, secure: true });
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let function = function_item(&ctx, module, 1)?;
    let body = function_body(&ctx, function)?;
    let sources = body
        .exprs
        .iter()
        .find_map(|expr| match &expr.kind {
            ExprKind::DictAssign { sources, .. } => Some(sources.clone()),
            _ => None,
        })
        .ok_or("expected a DictAssign for the spread literal")?;
    ensure!(
        sources.len() == 3,
        "two property chunks and the spread source, got {}",
        sources.len()
    );
    let dropped = sources.iter().any(|source| {
        matches!(
            body.exprs.get(usize::try_from(source.0).unwrap_or(usize::MAX)).map(|expr| &expr.kind),
            Some(ExprKind::DictLit(entries)) if entries.is_empty()
        )
    });
    ensure!(
        !dropped,
        "the `...opt` source must not be replaced by an empty record"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

/// `build(path).test(text)`, where `build` is a module function declared to
/// return `RegExp`, is the regex's own `test` (`RegexTest`), exactly as when
/// the regex is first stored in a `const`.
///
/// The receiver gate was syntactic: a call receiver qualified only when it
/// was `RegExp(..)` itself, so this call fell through to a generic member
/// call whose callee was the regex VALUE and answered `null`. Node prints
/// `true`; Hono's `RegExpRouter.findMiddleware` asks exactly this
/// (`buildWildcardRegExp(k).test(path)`), and every wildcard middleware went
/// unmatched.
#[test]
fn regexp_test_on_a_call_result_typed_regexp_is_a_regex_test() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function build(pattern: string): RegExp {
  return new RegExp(pattern);
}
function matches(pattern: string, text: string): boolean {
  return build(pattern).test(text);
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let function = function_item(&ctx, module, 1)?;
    let body = function_body(&ctx, function)?;
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::RegexTest { .. })),
        "expected `build(pattern).test(text)` to lower to RegexTest"
    );
    ensure!(
        !body
            .exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::BindThis { .. })),
        "the regex value must not be bound as a callee"
    );
    Ok(())
}

/// A member name that becomes a Rust field cannot hold a lone surrogate, and
/// replacing it would make two different keys one: each declaration form is
/// refused rather than lowered to a wrong key.
#[test]
fn rejects_lone_surrogate_member_names() -> Result<(), String> {
    for source in [
        ts!(r#"interface T { "\ud83d": number }"#),
        ts!(r#"type T = { "\ud83d"(): number };"#),
        ts!(r#"class C { "\ud83d" = 1 }"#),
        ts!(r#"class C { "\ud83d"(): number { return 1; } }"#),
    ] {
        let mut ctx = HirCtx::new();
        let errors = lowering_errors(source, &mut ctx)?;
        assert_unsupported_ts(&errors, "lone surrogate")?;
    }
    let mut ctx = HirCtx::new();
    let errors = lowering_errors(ts!(r#"const s = Symbol("\ud83d");"#), &mut ctx)?;
    assert_unsupported_ts(&errors, "lone surrogate")
}
