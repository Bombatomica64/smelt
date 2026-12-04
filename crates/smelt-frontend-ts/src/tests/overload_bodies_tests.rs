//! One body per overload (`lowering/decls/overload_bodies.rs`) and the static
//! calls that settle them (`smelt_hir::static_calls`), checked on the HIR a
//! purry-style source lowers to. The node-parity fixture `overload_bodies`
//! checks the same rules end to end.

use super::*;

/// A dual (data-first / data-last) dispatcher on `fn.length - args.length`.
const PURRY: &str = r#"
type StrictFunction = (...args: never) => unknown;
function purry(fn: StrictFunction, args: readonly unknown[]): unknown {
  const missing = fn.length - args.length;
  if (missing === 0) {
    // @ts-expect-error [ts2345] -- the overloads checked the arguments
    return fn(...args);
  }
  if (missing === 1) {
    // @ts-expect-error [ts2345] -- the overloads checked the arguments
    return (data: unknown): unknown => fn(data, ...args);
  }
  throw new Error("Wrong number of arguments");
}
"#;

/// Lower `PURRY` followed by `source`.
fn lower_with_purry(source: &str) -> Result<HirCtx, String> {
    let mut ctx = HirCtx::new();
    lower_ok(&format!("{PURRY}\n{source}"), &mut ctx)?;
    Ok(ctx)
}

/// The function item named `name`.
fn function_named<'a>(ctx: &'a HirCtx, name: &str) -> Option<&'a Function> {
    ctx.krate.items.iter().find_map(|item| match item {
        Item::Function(function) if ctx.krate.symbols.get(function.name) == Some(name) => {
            Some(function)
        }
        _ => None,
    })
}

/// An id's index into its arena (`usize::MAX`, so a lookup misses, when it
/// does not fit).
fn index(id: u32) -> usize {
    usize::try_from(id).unwrap_or(usize::MAX)
}

/// The type behind `ty`.
fn ty(ctx: &HirCtx, ty: smelt_hir::TypeId) -> Option<&Type> {
    ctx.krate.types.get(ty)
}

/// A data-first overload's body is a typed function calling the
/// implementation directly; the data-last one returns a typed closure.
#[test]
fn each_overload_gets_a_typed_body_with_the_dispatcher_folded() -> Result<(), String> {
    let ctx = lower_with_purry(ts!(r"
export function add(value: number, addend: number): number;
export function add(addend: number): (value: number) => number;
export function add(...args: readonly unknown[]): unknown {
  return purry(addImplementation, args);
}
const addImplementation = (value: number, addend: number): number => value + addend;
console.log(add(1, 2), add(3)(4));
"))?;
    let first = function_named(&ctx, "add_overload_0").ok_or("no data-first body")?;
    ensure_eq!(first.params.len(), 2);
    for param in &first.params {
        ensure_eq!(ty(&ctx, param.ty), Some(&Type::Float));
    }
    ensure_eq!(ty(&ctx, first.return_ty), Some(&Type::Float));
    let last = function_named(&ctx, "add_overload_1").ok_or("no data-last body")?;
    ensure_eq!(last.params.len(), 1);
    ensure!(
        matches!(ty(&ctx, last.return_ty), Some(Type::Function(function))
            if function.params.len() == 1 && ty(&ctx, function.return_ty) == Some(&Type::Float)),
        "data-last returns {:?}",
        ty(&ctx, last.return_ty)
    );
    for body in [first.body, last.body] {
        let body = body.ok_or("a kept overload has a body")?;
        ensure!(
            !smelt_hir::static_calls::body_mentions_erased(&ctx.krate, body),
            "a kept overload body holds an erased value"
        );
    }
    Ok(())
}

/// A generic data-first overload keeps its type parameter; the data-last
/// one, whose `T` only a callback names, is not inferable from its arguments
/// and keeps calling the implementation.
#[test]
fn a_generic_overload_body_needs_its_type_parameters_in_value_positions() -> Result<(), String> {
    let ctx = lower_with_purry(ts!(r"
export function dropWhile<T>(data: readonly T[], predicate: (item: T) => boolean): T[];
export function dropWhile<T>(predicate: (item: T) => boolean): (data: readonly T[]) => T[];
export function dropWhile(...args: readonly unknown[]): unknown {
  return purry(dropWhileImplementation, args);
}
function dropWhileImplementation<T>(data: readonly T[], predicate: (item: T) => boolean): T[] {
  let index = 0;
  while (index < data.length && predicate(data[index]!)) {
    index += 1;
  }
  return data.slice(index);
}
console.log(dropWhile([1, 2, 3], (item) => item < 2).length);
"))?;
    let first = function_named(&ctx, "drop_while_overload_0").ok_or("no data-first body")?;
    ensure_eq!(first.type_params.len(), 1);
    ensure!(
        function_named(&ctx, "drop_while_overload_1").is_none(),
        "the data-last body's `T` is not inferable from its arguments"
    );
    Ok(())
}

/// Typed overloads over an implementation that takes any value: the body
/// reaches it only through the erased dispatcher, so no body is kept.
#[test]
fn an_overload_body_holding_an_erased_value_is_dropped() -> Result<(), String> {
    let ctx = lower_with_purry(ts!(r#"
export function size(data: string): number;
export function size(): (data: string) => number;
export function size(...args: readonly unknown[]): unknown {
  return purry(sizeImplementation, args);
}
const sizeImplementation = (data: unknown): number => String(data).length;
console.log(size("abc"));
"#))?;
    ensure!(function_named(&ctx, "size_overload_0").is_none());
    ensure!(function_named(&ctx, "size_overload_1").is_none());
    Ok(())
}

/// Every array owns `length`: the test folds to `true` instead of erasing
/// the list.
#[test]
fn length_in_an_array_is_true() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r#"
export function count<T>(items: readonly T[]): number {
  return "length" in items ? items.length : 0;
}
console.log(count([1, 2]));
"#),
        &mut ctx,
    )?;
    let count = function_named(&ctx, "count").ok_or("no `count`")?;
    let body = ctx
        .krate
        .bodies
        .get(index(count.body.ok_or("no body")?.0))
        .ok_or("missing body")?;
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::Literal(Literal::Bool(true)))),
        "`\"length\" in items` is not folded"
    );
    ensure!(
        !body
            .exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::DictContainsKey { .. })),
        "`\"length\" in items` still tests the erased list"
    );
    Ok(())
}
