//! An inline object type whose fields have different types lowers to a struct.
//!
//! Regression (radash `retry`): `options: { times?: number; delay?: number |
//! null; backoff?: (count: number) => number }` lowered to ONE
//! `Dict<String, Optional<Float | fn(Float) -> Float>>`, so `options.times`
//! read as a number-or-function and the generated crate failed to type-check
//! where that value met `range(1, times)`. See `decls::anonymous_record`.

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

/// The fields of the interface item a `Type::Class` names, by field name.
fn interface_fields(
    ctx: &HirCtx,
    ty: smelt_hir::TypeId,
) -> Result<Vec<(String, smelt_hir::TypeId, bool)>, String> {
    let Some(Type::Class { name, args }) = ctx.krate.types.get(ty) else {
        return Err(format!(
            "expected a struct type, got {:?}",
            ctx.krate.types.get(ty)
        ));
    };
    if !args.is_empty() {
        return Err(format!(
            "a synthesized record takes no type arguments: {args:?}"
        ));
    }
    let interface = ctx
        .krate
        .items
        .iter()
        .find_map(|item| match item {
            Item::Interface(interface) if interface.name == *name => Some(interface),
            _ => None,
        })
        .ok_or_else(|| "the record type names no interface item".to_owned())?;
    Ok(interface
        .fields
        .iter()
        .map(|field| {
            (
                ctx.krate.symbols.get(field.name).unwrap_or("").to_owned(),
                field.ty,
                field.optional,
            )
        })
        .collect())
}

#[test]
fn a_heterogeneous_inline_object_type_lowers_to_a_struct_with_typed_fields() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(
            "export function retry(options: { times?: number; delay?: number | null; backoff?: (count: number) => number }): number {
               const times = options?.times ?? 3
               return times
             }
             export function again(other: { backoff?: (count: number) => number; delay?: number | null; times?: number }): number {
               return other.times ?? 1
             }"
        ),
        &mut ctx,
    )?;
    // `options?.times` tests the parameter for presence, so it is `Option` of
    // the struct (see `presence_tested_locals`); the struct is what this checks.
    let options_ty = match ctx.krate.types.get(param_type(&ctx, "retry", 0)?) {
        Some(Type::Optional(inner, _)) => *inner,
        other => {
            return Err(format!(
                "a presence-tested parameter is Option, got {other:?}"
            ));
        }
    };
    let fields = interface_fields(&ctx, options_ty)?;
    let float = ctx.krate.types.intern(Type::Float);
    let optional_float = ctx
        .krate
        .types
        .intern(Type::Optional(float, smelt_hir::Absence::Undefined));
    let nullable_float = ctx
        .krate
        .types
        .intern(Type::Optional(float, smelt_hir::Absence::Null));
    let field = |name: &str| {
        fields
            .iter()
            .find(|(field_name, _, _)| field_name == name)
            .map(|(_, ty, optional)| (ctx.krate.types.get(*ty).cloned(), *optional))
    };
    ensure_eq!(
        field("times"),
        Some((
            Some(Type::Optional(float, smelt_hir::Absence::Undefined)),
            true
        ))
    );
    // Old requirement: `number | null` and the optional marker collapsed
    // onto one `Option`, so a missing `delay` and a `null` one were the same
    // value. New requirement: the property admits both, so it keeps both,
    // `undefined` outside (`Option<Option<f64>>`), and `JSON.stringify`,
    // printing and `=== null` see which one it holds.
    ensure_eq!(
        field("delay"),
        Some((
            Some(Type::Optional(
                nullable_float,
                smelt_hir::Absence::Undefined
            )),
            true
        ))
    );
    ensure!(
        matches!(
            field("backoff"),
            Some((Some(Type::Optional(inner, _)), true))
                if matches!(ctx.krate.types.get(inner), Some(Type::Function(_)))
        ),
        "backoff should be an optional function: {:?}",
        field("backoff")
    );
    // A second spelling (fields in another order) is also a struct whose
    // `times` keeps its own type.
    let other_ty = param_type(&ctx, "again", 0)?;
    let other_fields = interface_fields(&ctx, other_ty)?;
    ensure!(
        other_fields
            .iter()
            .any(|(name, ty, _)| name == "times" && *ty == optional_float),
        "second spelling keeps `times: Option<f64>`: {other_fields:?}"
    );
    Ok(())
}

#[test]
fn a_homogeneous_inline_object_type_stays_a_string_dict() -> Result<(), String> {
    // One value type describes every field, so the `Dict` layout is faithful
    // and the rule leaves it alone.
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(
            "export function pick(options: { times?: number; delay?: number | null }): number {
               return options.times ?? 3
             }"
        ),
        &mut ctx,
    )?;
    let options_ty = param_type(&ctx, "pick", 0)?;
    ensure!(
        matches!(ctx.krate.types.get(options_ty), Some(Type::Dict(_, _))),
        "expected a dict, got {:?}",
        ctx.krate.types.get(options_ty)
    );
    Ok(())
}

#[test]
fn an_inline_type_declaring_a_member_of_a_builtin_value_is_a_struct() -> Result<(), String> {
    // A string or an array is a value of these types and owns no dictionary
    // entry of that name. A member no builtin value has at that type
    // (`length: string`, `width: number`) leaves the dictionary.
    for (members, is_struct) in [
        ("length: number", true),
        ("length?: number; size?: number", true),
        ("toFixed: (digits: number) => string", true),
        ("length: string", false),
        ("width: number", false),
    ] {
        let mut ctx = HirCtx::new();
        lower_ok(
            &format!("export function read(value: {{ {members} }}): void {{}}"),
            &mut ctx,
        )?;
        let value_ty = param_type(&ctx, "read", 0)?;
        let stored = ctx.krate.types.get(value_ty);
        ensure!(
            matches!(stored, Some(Type::Class { .. })) == is_struct,
            "`{members}`: {stored:?}"
        );
    }
    Ok(())
}

#[test]
fn a_heterogeneous_inline_object_type_naming_a_type_parameter_is_a_generic_record()
-> Result<(), String> {
    // The synthesized struct declares the parameters its fields name and the
    // reference forwards them: `{ value: T; count: number }` in `first<T>` is
    // `SmeltRecord…<T>`, as a hand-written `struct Options<T>` would be.
    // Old requirement: the literal stayed `Dict<String, T | Float>` because
    // "a synthesized struct has no binder for `T`"; that merged `T | number`
    // into both fields and erased `ParseResult<V>`-style aliases downstream.
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(
            "export function first<T>(options: { value: T; count: number }): number {
               return options.count as number
             }"
        ),
        &mut ctx,
    )?;
    let options_ty = param_type(&ctx, "first", 0)?;
    let Some(Type::Class { args, .. }) = ctx.krate.types.get(options_ty) else {
        return Err(format!(
            "expected a record, got {:?}",
            ctx.krate.types.get(options_ty)
        ));
    };
    ensure!(
        matches!(args.as_slice(), [arg] if matches!(ctx.krate.types.get(*arg), Some(Type::TypeParam { .. }))),
        "expected the record to forward `T`, got {args:?}"
    );
    Ok(())
}

/// An UNHINTED literal declaring a `[Symbol.iterator]` member is a record
/// whose fields are its members at the types their values lower to
/// (`symbol_member_own_record`). The test lowers with no checker facts, so
/// no record is spelled from the checker (as for a `Generator<number>`
/// member, whose channels the checker spells `any`) and the members are
/// annotated: without facts an arrow's return has no source of truth.
///
/// Corrected expectation. Old requirement: the literal was a
/// `Dict<String, fn() -> Generator<..>>` (or an erased map beside another
/// member), so `for...of` iterated its entries and `seq[Symbol.iterator]()`
/// read a map value with no default for a generator. New requirement: the
/// member is a field of the record, typed as its value; Node parity is
/// checked by `node-parity/symbol_member_literal_own_record.ts`.
#[test]
fn unhinted_symbol_member_literal_is_its_own_record() -> Result<(), String> {
    for (literal, field_ty) in [
        (
            "{ [Symbol.iterator]: (): Generator<number> => gen() }",
            "fn() -> Generator<Float, None, Unknown>",
        ),
        (
            "{ label: \"s\", [Symbol.iterator]: function* (): Generator<string, void> { yield \"a\"; } }",
            "fn() -> Generator<String, None, Unknown>",
        ),
    ] {
        let mut ctx = HirCtx::new();
        let source = format!(
            "function* gen(): Generator<number> {{ yield 1; }}\nfunction run(): void {{\n  const seq = {literal};\n  for (const v of seq) console.log(v);\n}}\nrun();\n"
        );
        lower_ok(&source, &mut ctx)?;
        let seq_ty = ctx
            .krate
            .bodies
            .iter()
            .flat_map(|body| &body.locals)
            .find(|local| local.name.is_some_and(|name| symbol_is(&ctx, name, "seq")))
            .map(|local| local.ty)
            .ok_or("no `seq` local")?;
        let Some(Type::Class { name, .. }) = ctx.krate.types.get(seq_ty) else {
            return Err(format!(
                "`{literal}` is not a record: {}",
                smelt_hir::type_display(&ctx.krate, seq_ty)
            ));
        };
        let record = ctx
            .krate
            .items
            .iter()
            .find_map(|item| match item {
                Item::Interface(interface) if interface.name == *name => Some(interface),
                _ => None,
            })
            .ok_or("no interface for the record")?;
        let member = record
            .fields
            .iter()
            .find(|field| symbol_is(&ctx, field.name, "__smelt_symbol_iterator"))
            .ok_or("no `[Symbol.iterator]` field")?;
        let member_ty = smelt_hir::type_display(&ctx.krate, member.ty);
        ensure!(
            member_ty.starts_with(field_ty),
            "`{literal}`'s member is `{member_ty}`, not `{field_ty}..`",
        );
    }
    Ok(())
}
