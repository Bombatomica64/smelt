//! Regression tests for the type hint a closure call gives its arguments.
//!
//! A call to a const-bound arrow (or any local callable) collects its arguments
//! in `local_callable_call`. That loop lowered every argument with NO hint,
//! while the named-function, `new`-expression and IIFE paths all pass the
//! callee's parameter type down, so an object literal written inline against an
//! arrow's parameter was built as a bare `Dict` of erased values and only then
//! converted to the struct. These tests pin both halves of the rule that
//! replaced it: hint when the parameter type is a shape to lower into, and do
//! NOT hint when the parameter type is itself erased, where hinting would move
//! the erasure out of the boundary adapter and into ordinary data flow.

use super::*;

/// The HIR type of the first expression whose kind matches `pred`.
fn first_expr_ty(ctx: &HirCtx, pred: impl Fn(&ExprKind) -> bool + Copy) -> Result<Type, String> {
    ctx.krate
        .bodies
        .iter()
        .flat_map(|body| body.exprs.iter())
        .find(|expr| pred(&expr.kind))
        .and_then(|expr| ctx.krate.types.get(expr.ty).cloned())
        .ok_or_else(|| "no expression matched the predicate".to_owned())
}

#[test]
fn an_object_literal_against_a_const_bound_arrow_takes_the_parameter_struct() -> Result<(), String>
{
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
interface Opts {
  status?: number;
  label?: string;
}
const showRequired = (opts: Opts): string => `${opts.status}`;
export const shown = showRequired({ status: 8, label: 'x' });
"),
        &mut ctx,
    )?;

    // The literal is the struct itself, not a record that is converted after
    // the fact. `Dict` here would mean every value was erased on the way in.
    let literal_ty = first_expr_ty(&ctx, |kind| matches!(kind, ExprKind::DictLit(_)))?;
    ensure!(
        matches!(&literal_ty, Type::Class { name, .. } if ctx.krate.symbols.get(*name) == Some("Opts")),
        "inline literal should lower at the parameter's struct type, got {literal_ty:?}"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn an_optional_parameter_still_hints_through_the_option() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
interface Opts {
  status?: number;
}
const showOptional = (opts?: Opts): string => `${opts?.status}`;
export const shown = showOptional({ status: 7 });
"),
        &mut ctx,
    )?;

    // The hint arrives as `Optional<Opts>`; the literal has to see through the
    // option to the struct rather than falling back to a record.
    let literal_ty = first_expr_ty(&ctx, |kind| matches!(kind, ExprKind::DictLit(_)))?;
    ensure!(
        matches!(&literal_ty, Type::Class { name, .. } if ctx.krate.symbols.get(*name) == Some("Opts")),
        "literal at an optional parameter should still lower as the struct, got {literal_ty:?}"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn an_array_literal_against_an_erased_parameter_keeps_its_element_type() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
const spreadFn = (values: unknown[]): number => values.length;
export const size = spreadFn([1, 2]);
"),
        &mut ctx,
    )?;

    // `unknown[]` is not a shape to lower into: hinting it would build the
    // list AS `List<Unknown>`, erasing each element at construction, where the
    // unhinted lowering builds `List<Float>` and erases at the call through the
    // boundary adapter codegen already emits. es-toolkit's `spread.spec.ts`
    // measured that difference as +14 avoidable erasure.
    let literal_ty = first_expr_ty(&ctx, |kind| matches!(kind, ExprKind::ListLit(_)))?;
    let Type::List(item) = literal_ty else {
        return Err(format!("expected a list literal type, got {literal_ty:?}"));
    };
    ensure_eq!(ctx.krate.types.get(item), Some(&Type::Float));
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn a_typed_array_parameter_does_hint_its_elements() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
interface Opts {
  status?: number;
}
const total = (items: Opts[]): number => items.length;
export const size = total([{ status: 1 }]);
"),
        &mut ctx,
    )?;

    // The complement of the test above: a list of a real struct IS a shape to
    // lower into, so the elements are structs rather than records.
    let literal_ty = first_expr_ty(&ctx, |kind| matches!(kind, ExprKind::ListLit(_)))?;
    let Type::List(item) = literal_ty else {
        return Err(format!("expected a list literal type, got {literal_ty:?}"));
    };
    let item_ty = ctx
        .krate
        .types
        .get(item)
        .cloned()
        .ok_or_else(|| "missing element type".to_owned())?;
    ensure!(
        matches!(&item_ty, Type::Class { name, .. } if ctx.krate.symbols.get(*name) == Some("Opts")),
        "elements should lower at the parameter's element struct, got {item_ty:?}"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

/// A bare type parameter of a generic callee (`value: A`) names nothing at the
/// call site: the array literal passed there is its own `string[]`, which
/// binds `A`, never a literal typed `A`, which would leak the callee's
/// parameter into the caller.
#[test]
fn an_array_literal_at_a_bare_callee_type_parameter_keeps_its_own_type() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r#"
function apply<A, B>(value: A, fn: (a: A) => B): B {
  return fn(value);
}
export const n = apply(["x", "y"], (a) => a.length);
"#),
        &mut ctx,
    )?;
    let literal = first_expr_ty(&ctx, |kind| matches!(kind, ExprKind::ListLit(_)))?;
    let Type::List(item) = literal else {
        return Err(format!("the literal is not a list: {literal:?}"));
    };
    ensure_eq!(ctx.krate.types.get(item).cloned(), Some(Type::String));
    Ok(())
}

/// The function type of the parameter `f` of `take`.
fn taken_function(ctx: &HirCtx) -> Result<smelt_hir::FunctionType, String> {
    let taken = ctx.krate.items.iter().find_map(|item| match item {
        Item::Function(function) if ctx.krate.symbols.get(function.name) == Some("take") => {
            function.params.first().map(|param| param.ty)
        }
        _ => None,
    });
    match taken.and_then(|ty| ctx.krate.types.get(ty)) {
        Some(Type::Function(function)) => Ok(function.clone()),
        other => Err(format!("`take` takes no function: {other:?}")),
    }
}

#[test]
fn typeof_a_function_is_the_type_of_its_value() -> Result<(), String> {
    // `b` can be left out through `typeof join` as through `join`.
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
function join(a: string, b?: string, ...more: string[]): string { return a; }
export function take(f: typeof join): string { return f('a'); }
"),
        &mut ctx,
    )?;
    let taken = taken_function(&ctx)?;
    ensure!(taken.required_params == Some(1), "{taken:?}");
    ensure!(taken.rest == Some(2), "{taken:?}");
    Ok(())
}

#[test]
fn an_interface_method_keeps_its_parameter_list() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
interface Log<T> { all(first: T, second?: T, ...more: T[]): number; }
export function take(log: Log<number>): number { const all = log.all; return all(1); }
"),
        &mut ctx,
    )?;
    let number = ctx.krate.types.intern(Type::Float);
    let read = ctx
        .krate
        .types
        .all()
        .iter()
        .filter_map(|ty| match ty {
            Type::Function(function) if function.params.first() == Some(&number) => Some(function),
            _ => None,
        })
        .collect::<Vec<_>>();
    let [all] = read.as_slice() else {
        return Err(format!("one function takes a number first: {read:?}"));
    };
    ensure!(all.required_params == Some(1), "{all:?}");
    ensure!(all.rest == Some(2), "{all:?}");
    Ok(())
}

/// Every object literal of `source` is built as the struct `Due`.
fn every_literal_is_a_due(source: &str) -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let source = format!("interface Due {{ at: number; name: string }}\n{source}");
    lower_ok(&source, &mut ctx)?;
    let literals = ctx
        .krate
        .bodies
        .iter()
        .flat_map(|body| body.exprs.iter())
        .filter(|expr| matches!(expr.kind, ExprKind::DictLit(_)))
        .map(|expr| ctx.krate.types.get(expr.ty))
        .collect::<Vec<_>>();
    ensure!(!literals.is_empty(), "no literal was lowered");
    for literal in literals {
        ensure!(
            matches!(literal, Some(Type::Class { name, .. }) if ctx.krate.symbols.get(*name) == Some("Due")),
            "a literal is {literal:?} and not a `Due`"
        );
    }
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn an_object_literal_passed_to_a_method_takes_the_parameter_struct() -> Result<(), String> {
    for call in [
        "heap.push({ at: 1, name: 'x' });",
        "heap.push(({ name: 'x', at: 1 }));",
        "heap.many([{ at: 1, name: 'x' }]);",
        "heap.rest(1, { at: 1, name: 'x' }, { at: 2, name: 'y' });",
        "heap.field({ at: 1, name: 'x' });",
        "Heap.of({ at: 1, name: 'x' });",
        "heap.hidden();",
        "free({ at: 1, name: 'x' }, { at: 1, name: 'x' });",
    ] {
        every_literal_is_a_due(&format!(
            r"
class Heap {{
  items: Due[] = [];
  field: (due: Due) => number = (due) => due.at;
  push(due: Due): void {{ this.items.push(due); }}
  many(dues: Due[]): number {{ return dues.length; }}
  rest(first: number, ...dues: Due[]): number {{ return first + dues.length; }}
  static of(due: Due): number {{ return due.at; }}
  #own(due: Due): number {{ return due.at; }}
  hidden(): number {{ return this.#own({{ at: 1, name: 'x' }}); }}
}}
function free(...dues: Due[]): number {{ return dues.length; }}
const heap = new Heap();
{call}
"
        ))
        .map_err(|error| format!("{call}: {error}"))?;
    }
    Ok(())
}
