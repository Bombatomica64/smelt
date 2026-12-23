//! What a recursive alias whose object types are written in place lowers to:
//! one union of named records, reached again by name from its own fields.

use super::*;

/// The lowered type of parameter `index` of the module function named `name`.
fn param_type(ctx: &HirCtx, name: &str, index: usize) -> Result<smelt_hir::TypeId, String> {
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
fn arms(ctx: &HirCtx, ty: smelt_hir::TypeId) -> Result<Vec<smelt_hir::TypeId>, String> {
    match ctx.krate.types.get(ty) {
        Some(Type::Union(arms)) => Ok(arms.clone()),
        other => Err(format!("expected a union, got {other:?}")),
    }
}

/// The type and optionality of the field `field` of the record `ty`.
fn field(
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
    let group = arms(&ctx, whole)?[1];
    assert_eq!(field(&ctx, group, "o")?.0, whole);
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
    assert_eq!(param_type(&ctx, "read", 1)?, whole[1]);
    assert_eq!(param_type(&ctx, "read", 2)?, whole[0]);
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
    assert_eq!(param_type(&ctx, "read", 1)?, whole);
    assert_eq!(param_type(&ctx, "read", 2)?, whole);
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
        assert!(optional_in_its_arm(&ctx, partial, name)?);
        assert!(!optional_in_its_arm(&ctx, required, name)?);
    }
    Ok(())
}
