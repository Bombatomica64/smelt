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
    lower_checked_ok(&format!("{PURRY}\n{source}"), &mut ctx)?;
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
            !smelt_hir::static_calls::body_mentions_erased(&ctx.krate, body, None),
            "a kept overload body holds an erased value"
        );
    }
    Ok(())
}

/// A generic overload keeps its type parameter when an argument names it, as
/// a value (data-first) or as a parameter of its callback (data-last).
///
/// Corrected expectation (2026-12-17). Old requirement: the data-last body is
/// dropped, because a `T` only a callback names was assumed not inferable in
/// Rust. It is: the emitter writes `fn drop_while_overload_1<T>(predicate:
/// Rc<dyn Fn(&T) -> bool>)`, and the closure's own parameter type pins `T`.
/// The guarantee the old test protected, that a body whose `T` nothing pins is
/// dropped, is asserted on `takeLast`, whose count says nothing about `T`, on
/// `allPass`, whose callbacks sit in a list, and on `flatMap`, whose callback
/// names `U` only as an arm of a union. Node parity: `overload_generics`.
#[test]
fn a_generic_overload_body_needs_an_argument_naming_its_type_parameters() -> Result<(), String> {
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
export function takeLast<T>(data: readonly T[], count: number): T[];
export function takeLast<T>(count: number): (data: readonly T[]) => T[];
export function takeLast(...args: readonly unknown[]): unknown {
  return purry(takeLastImplementation, args);
}
const takeLastImplementation = <T>(data: readonly T[], count: number): T[] =>
  data.slice(data.length - count);
export function allPass<T>(data: T, checks: readonly ((data: T) => boolean)[]): boolean;
export function allPass<T>(checks: readonly ((data: T) => boolean)[]): (data: T) => boolean;
export function allPass(...args: readonly unknown[]): unknown {
  return purry(allPassImplementation, args);
}
const allPassImplementation = <T>(data: T, checks: readonly ((data: T) => boolean)[]): boolean =>
  checks.every((check) => check(data));
export function flatMap<T, U>(data: readonly T[], mapper: (item: T) => U | readonly U[]): U[];
export function flatMap<T, U>(mapper: (item: T) => U | readonly U[]): (data: readonly T[]) => U[];
export function flatMap(...args: readonly unknown[]): unknown {
  return purry(flatMapImplementation, args);
}
function flatMapImplementation<T, U>(data: readonly T[], mapper: (item: T) => U | readonly U[]): U[] {
  const results: U[] = [];
  for (const item of data) {
    const result = mapper(item);
    if (Array.isArray(result)) {
      results.push(...result);
    } else {
      results.push(result as U);
    }
  }
  return results;
}
console.log(dropWhile([1, 2, 3], (item) => item < 2).length);
"))?;
    // Corrected expectation. Old requirement: `allPass` has no typed body, since a callback in a
    // list erased its `T`. New requirement: a list holds each callback typed, so either form does.
    for name in [
        "drop_while_overload_0",
        "drop_while_overload_1",
        "all_pass_overload_0",
        "all_pass_overload_1",
    ] {
        let kept = function_named(&ctx, name).ok_or_else(|| format!("no body `{name}`"))?;
        ensure_eq!(kept.type_params.len(), 1);
    }
    ensure!(function_named(&ctx, "take_last_overload_0").is_some());
    for name in [
        "take_last_overload_1",
        "flat_map_overload_0",
        "flat_map_overload_1",
    ] {
        ensure!(
            function_named(&ctx, name).is_none(),
            "no argument of `{name}` pins its type parameters"
        );
    }
    Ok(())
}

/// A data-last call is instantiated at what its callback says about `T`: the
/// returned function takes the list of numbers the annotation names.
#[test]
fn a_data_last_call_is_typed_from_its_callback() -> Result<(), String> {
    let ctx = lower_with_purry(ts!(r"
export function fold<T, U>(data: readonly T[], reducer: (sum: U, item: T) => U, initial: U): U;
export function fold<T, U>(reducer: (sum: U, item: T) => U, initial: U): (data: readonly T[]) => U;
export function fold(...args: readonly unknown[]): unknown {
  return purry(foldImplementation, args);
}
function foldImplementation<T, U>(data: readonly T[], reducer: (sum: U, item: T) => U, initial: U): U {
  let sum = initial;
  for (const item of data) {
    sum = reducer(sum, item);
  }
  return sum;
}
export function total() {
  const run = fold((sum, item: number) => sum + item, 0);
  return run;
}
"))?;
    let total = function_named(&ctx, "total").ok_or("no `total`")?;
    let Some(Type::Function(returned)) = ty(&ctx, total.return_ty) else {
        return Err("`total` returns a function".to_owned());
    };
    let Some(Type::List(item)) = returned.params.first().and_then(|data| ty(&ctx, *data)) else {
        return Err("the returned function takes a list".to_owned());
    };
    ensure_eq!(ty(&ctx, *item), Some(&Type::Float));
    ensure_eq!(ty(&ctx, returned.return_ty), Some(&Type::Float));
    Ok(())
}

/// An object literal selects the overload whose parameter declares an
/// interface with its properties.
#[test]
fn an_object_literal_is_read_as_the_interface_a_parameter_declares() -> Result<(), String> {
    let ctx = lower_with_purry(ts!(r"
type StepOptions = { readonly end: number; readonly step?: number };
export function steps(start: number, options: number | StepOptions): number[];
export function steps(options: number | StepOptions): (start: number) => number[];
export function steps(...args: readonly unknown[]): unknown {
  return purry(stepsImplementation, args);
}
function stepsImplementation(start: number, options: number | StepOptions): number[] {
  return typeof options === 'number' ? [start, options] : [start, options.end];
}
export function literal() { return steps(1, { end: 2 }); }
export function curried() { return steps({ end: 2, step: 1 }); }
"))?;
    let literal = function_named(&ctx, "literal").ok_or("no `literal`")?;
    ensure!(
        matches!(ty(&ctx, literal.return_ty), Some(Type::List(item)) if ty(&ctx, *item) == Some(&Type::Float)),
        "the literal call is typed by its overload"
    );
    let curried = function_named(&ctx, "curried").ok_or("no `curried`")?;
    ensure!(matches!(
        ty(&ctx, curried.return_ty),
        Some(Type::Function(_))
    ));
    Ok(())
}

/// A literal missing a required property, or spelling one the interface does
/// not declare, is not that interface: each call takes the overload whose
/// options it spells.
#[test]
fn an_object_literal_selects_the_interface_it_spells() -> Result<(), String> {
    let ctx = lower_with_purry(ts!(r"
type Square = { readonly side: number; readonly scale?: number };
type Circle = { readonly radius: number; readonly scale?: number };
type Ring = { readonly radius: number; readonly hole: number };
export function draw(shape: Square, times: number): Square;
export function draw(shape: Ring, times: number): Ring;
export function draw(shape: Circle, times: number): Circle;
export function draw(shape: unknown, times: unknown): unknown {
  return shape;
}
export function square() { return draw({ side: 1, scale: 2 }, 1); }
export function circle() { return draw({ radius: 1 }, 1); }
export function ring() { return draw({ radius: 1, hole: 2 }, 1); }
"))?;
    for (name, overload) in [("square", 0_usize), ("ring", 1), ("circle", 2)] {
        let caller = function_named(&ctx, name).ok_or_else(|| format!("no `{name}`"))?;
        let body = format!("draw_overload_{overload}");
        let body = function_named(&ctx, &body).ok_or_else(|| format!("no `{body}`"))?;
        let shape = body.params.first().ok_or("no shape parameter")?;
        ensure_eq!(caller.return_ty, shape.ty);
    }
    Ok(())
}

/// An overload returning a type-level name nothing declares would return an
/// erased value, so it is dropped.
#[test]
fn an_overload_returning_a_type_level_name_is_dropped() -> Result<(), String> {
    let ctx = lower_with_purry(ts!(r"
import type { Merge } from 'type-fest';
export function labelOf<T, S>(value: T, source: S): Merge<T, S>;
export function labelOf<S>(source: S): <T>(value: T) => Merge<T, S>;
export function labelOf(...args: readonly unknown[]): unknown {
  return purry(labelOfImplementation, args);
}
function labelOfImplementation<T, S>(value: T, source: S): Merge<T, S> {
  return { ...value, ...source } as Merge<T, S>;
}
console.log(labelOf({ id: 1 }, { name: 'a' }));
"))?;
    ensure!(function_named(&ctx, "label_of_overload_0").is_none());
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

/// A function read as a value is typed where it is used, unless its body, or
/// that of a function it calls, may answer an element that is not there: no
/// `string` says so.
#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "a failed assertion is how the test fails"
)]
fn a_function_value_that_may_miss_an_element_keeps_its_own_types() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let source = ts!(r"
function first<T>(items: T[]): T { return items[0]; }
function chained<T>(items: T[]): T { return first(items); }
function copied<T>(items: T[]): T[] { return items.slice(); }
function lengthy<T>(items: T[]): number { return String(items[0]).length; }
export const one: (items: string[]) => string = first;
export const two: (items: string[]) => string = chained;
export const all: (items: string[]) => string[] = copied;
export const size: (items: string[]) => number = lengthy;
");
    lower_checked_ok(source, &mut ctx)?;
    let holds_text = |name: &str| {
        let value = ctx.krate.bodies.iter().flat_map(|body| &body.exprs);
        let closure = value.into_iter().find_map(|expr| match &expr.kind {
            ExprKind::Closure(closure)
                if closure.function_item.is_some_and(|item| {
                    match ctx.krate.items.get(index(item.0)) {
                        Some(Item::Function(function)) => {
                            ctx.krate.symbols.get(function.name) == Some(name)
                        }
                        _ => false,
                    }
                }) =>
            {
                closure.params.first()
            }
            _ => None,
        });
        match closure.and_then(|param| ty(&ctx, param.ty)) {
            Some(Type::List(item)) => ty(&ctx, *item) == Some(&Type::String),
            _ => false,
        }
    };
    let typed: Vec<&str> = ["first", "chained", "copied", "lengthy"]
        .into_iter()
        .filter(|name| holds_text(name))
        .collect();
    assert_eq!(typed, ["copied", "lengthy"]);
    Ok(())
}
