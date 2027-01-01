//! What a recursive alias whose object types are written in place lowers to:
//! one union of named records, reached again by name from its own fields.

use super::*;

/// The lowered type of parameter `index` of the module function named `name`.
pub(super) fn param_type(
    ctx: &HirCtx,
    name: &str,
    index: usize,
) -> Result<smelt_hir::TypeId, String> {
    ctx.krate
        .items
        .iter()
        .find_map(|item| match item {
            Item::Function(function) if ctx.krate.symbols.get(function.name) == Some(name) => {
                function.params.get(index).map(|param| param.ty)
            }
            _ => None,
        })
        .ok_or_else(|| format!("no function `{name}` with parameter {index}"))
}

/// The arms of the union `ty`.
pub(super) fn arms(ctx: &HirCtx, ty: smelt_hir::TypeId) -> Result<Vec<smelt_hir::TypeId>, String> {
    match ctx.krate.types.get(ty) {
        Some(Type::Union(arms)) => Ok(arms.clone()),
        other => Err(format!("expected a union, got {other:?}")),
    }
}

/// The type and optionality of the field `field` of the record `ty`.
pub(super) fn field(
    ctx: &HirCtx,
    ty: smelt_hir::TypeId,
    field: &str,
) -> Result<(smelt_hir::TypeId, bool), String> {
    let Some(Type::Class { name, .. }) = ctx.krate.types.get(ty) else {
        return Err(format!(
            "expected a record, got {:?}",
            ctx.krate.types.get(ty)
        ));
    };
    ctx.krate
        .items
        .iter()
        .find_map(|item| match item {
            Item::Interface(interface) if interface.name == *name => interface
                .fields
                .iter()
                .find(|declared| ctx.krate.symbols.get(declared.name) == Some(field))
                .map(|declared| (declared.ty, declared.optional)),
            _ => None,
        })
        .ok_or_else(|| format!("the record declares no `{field}`"))
}

/// The optionality of `name` in the one arm of the union `ty` that declares it.
fn optional_in_its_arm(ctx: &HirCtx, ty: smelt_hir::TypeId, name: &str) -> Result<bool, String> {
    let mut found = arms(ctx, ty)?
        .into_iter()
        .filter_map(|arm| field(ctx, arm, name).ok());
    match (found.next(), found.next()) {
        (Some((_, optional)), None) => Ok(optional),
        _ => Err(format!("expected one arm with `{name}`")),
    }
}

#[test]
fn the_inner_occurrence_is_the_alias_itself() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!("type E = { k: \"n\"; v: number } | { k: \"g\"; o: E }
             export function read(e: E): void {}"),
        &mut ctx,
    )?;
    let whole = param_type(&ctx, "read", 0)?;
    let held: Vec<_> = arms(&ctx, whole)?
        .into_iter()
        .filter_map(|arm| field(&ctx, arm, "o").ok())
        .map(|(ty, _)| ty)
        .collect();
    ensure_eq!(held, [whole]);
    Ok(())
}

#[test]
fn extract_and_exclude_take_the_arms_of_the_union() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(
            "type E = { k: \"n\"; v: number } | { k: \"g\"; o: E }
             export function read(e: E, g: Extract<E, { k: \"g\" }>, n: Exclude<E, { k: \"g\" }>): void {}"
        ),
        &mut ctx,
    )?;
    let whole = arms(&ctx, param_type(&ctx, "read", 0)?)?;
    ensure_eq!(
        whole,
        [param_type(&ctx, "read", 2)?, param_type(&ctx, "read", 1)?]
    );
    Ok(())
}

#[test]
fn a_filter_no_arm_passes_leaves_the_whole_union_to_exclude() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(
            "type E = { k: \"n\"; v: number } | { k: \"g\"; o: E }
             export function read(e: E, n: Exclude<E, { k: \"other\" }>, m: Exclude<E, { missing: number }>): void {}"
        ),
        &mut ctx,
    )?;
    let whole = param_type(&ctx, "read", 0)?;
    ensure_eq!(param_type(&ctx, "read", 1)?, whole);
    ensure_eq!(param_type(&ctx, "read", 2)?, whole);
    Ok(())
}

#[test]
fn partial_and_required_map_each_arm() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!("type E = { k: \"n\"; v?: number } | { k: \"g\"; o: E }
             export function read(p: Partial<E>, r: Required<E>): void {}"),
        &mut ctx,
    )?;
    let partial = param_type(&ctx, "read", 0)?;
    let required = param_type(&ctx, "read", 1)?;
    for name in ["v", "o"] {
        ensure!(optional_in_its_arm(&ctx, partial, name)?);
        ensure!(!optional_in_its_arm(&ctx, required, name)?);
    }
    Ok(())
}

/// The type every read of the property `name` is asserted to, in source order.
fn narrowed_reads(ctx: &HirCtx, name: &str) -> Vec<smelt_hir::TypeId> {
    let is_read = |body: &smelt_hir::Body, id: smelt_hir::ExprId| {
        usize::try_from(id.0)
            .ok()
            .and_then(|index| body.exprs.get(index))
            .is_some_and(|expr| {
                matches!(&expr.kind, ExprKind::Field { field, .. }
                    if ctx.krate.symbols.get(*field) == Some(name))
            })
    };
    ctx.krate
        .bodies
        .iter()
        .flat_map(|body| {
            body.exprs.iter().filter_map(move |expr| match &expr.kind {
                ExprKind::TypeAssert { value } if is_read(body, *value) => Some(expr.ty),
                _ => None,
            })
        })
        .collect()
}

#[test]
fn a_narrowed_path_is_the_arm_its_properties_name() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_checked_ok(
        ts!("type E<T> = { k: \"n\"; v: T } | { k: \"g\"; o: E<T> };
             export function read(e: Extract<E<number>, { k: \"g\" }>, whole: E<number>): void {
               if (e.o.k === \"g\") { const held = e.o; held.o = whole; }
             }"),
        &mut ctx,
    )?;
    let group = param_type(&ctx, "read", 0)?;
    ensure!(arms(&ctx, param_type(&ctx, "read", 1)?)?.contains(&group));
    ensure_eq!(narrowed_reads(&ctx, "o"), [group]);
    Ok(())
}

#[test]
fn arms_with_the_same_properties_are_not_told_apart_by_type() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_checked_ok(
        ts!(
            "type Slot = { a: string; b: number } | { a: number; b: string };
             export function read(box: { slot: Slot }): unknown {
               if (typeof box.slot.a === \"string\") { const held = box.slot; return held; }
               return null;
             }"
        ),
        &mut ctx,
    )?;
    ensure!(narrowed_reads(&ctx, "slot").is_empty());
    Ok(())
}

#[test]
fn an_arm_that_requires_never_is_left_out_of_the_instance() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(
            "type State<T> = { on: true; value: T } | { on: false; why: string };
             type Maybe<T> = { on: true; value?: T } | { on: false; why: string };
             type Pair<T> = { on: true; pair: [string, T] } | { on: false; items: T[] };
             type Turn<T> = { on: true; next: Turn<T[]>; value: T } | { on: false; why: string };
             export function read(
               a: State<never>, b: Maybe<never>, c: Pair<never>, d: State<string>, e: Turn<never>,
             ): void {}"
        ),
        &mut ctx,
    )?;
    ensure!(field(&ctx, param_type(&ctx, "read", 0)?, "why").is_ok());
    ensure_eq!(arms(&ctx, param_type(&ctx, "read", 1)?)?.len(), 2);
    ensure!(field(&ctx, param_type(&ctx, "read", 2)?, "items").is_ok());
    ensure_eq!(arms(&ctx, param_type(&ctx, "read", 3)?)?.len(), 2);
    ensure!(field(&ctx, param_type(&ctx, "read", 4)?, "why").is_ok());
    Ok(())
}

/// A type a suite declares may name one declared below it, as in any other body.
#[test]
fn a_type_of_a_suite_names_one_declared_below_it() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_path_ok(
        ts!(r#"
import { describe, expect, it } from "vitest";

describe("tree", () => {
  type Leaf = { type: "leaf"; text: string };
  type Branch = { type: "branch"; children: Tree[] };
  type Tree = Leaf | Branch;
  it("holds itself", () => {
    const tree: Tree = { type: "branch", children: [{ type: "leaf", text: "xy" }] };
    expect(tree.type).toBe("branch");
  });
});
"#),
        "src/tree.spec.ts",
        &mut ctx,
    )?;
    let children = ctx
        .krate
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Interface(interface) => interface
                .fields
                .iter()
                .find(|declared| ctx.krate.symbols.get(declared.name) == Some("children")),
            _ => None,
        })
        .map(|declared| declared.ty)
        .collect::<Vec<_>>();
    ensure!(!children.is_empty(), "no record declares `children`");
    for list in children {
        let Some(Type::List(item)) = ctx.krate.types.get(list) else {
            return Err(format!(
                "expected a list, got {:?}",
                ctx.krate.types.get(list)
            ));
        };
        ensure!(
            arms(&ctx, *item)?.len() == 2,
            "a child is not the union: {:?}",
            ctx.krate.types.get(*item)
        );
    }
    Ok(())
}
