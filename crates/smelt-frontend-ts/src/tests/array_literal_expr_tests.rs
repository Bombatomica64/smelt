//! Regression tests for array literals whose elements are function, `this`, or
//! class expressions.
//!
//! Array literal element lowering historically rejected any element that was not
//! one of an explicit set of expression kinds, so `[function () {}]`,
//! `[this]`, and `[class {}]` all bailed with "array element kind is not lowered
//! yet" / "expression kind is not lowered yet: `ClassExpression`". These elements
//! now route through the shared expression lowering path, matching how the same
//! constructs lower everywhere else.

use super::*;

#[test]
fn lowers_array_element_function_expression_to_closure() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export function handlers(): unknown[] {
  return [function () { return 1; }];
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    // The function expression element lowers to a closure value, not an error.
    ensure!(crate_has_expr(&ctx, |kind| matches!(
        kind,
        ExprKind::Closure(_)
    )));
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_array_element_this_expression() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    // `this` is only meaningful with a receiver, so exercise it inside a method
    // where the current receiver is in scope.
    let module_id = lower_ok(
        ts!(r"
class Box {
  value: number;
  constructor(value: number) {
    this.value = value;
  }
  selves(): unknown[] {
    return [this];
  }
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "new", "new(value: Float) -> Box")?;
    ensure_signature(&ctx, "selves", "selves(this: Box) -> List<Unknown>")?;
    ensure_exprs!(&ctx, ListLit);
    Ok(())
}

#[test]
fn lowers_array_element_named_class_expression() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export function classes(): unknown[] {
  return [class Named { value: number = 0; }];
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    // Each call evaluates another class, so its instances hold which.
    ensure_signature(
        &ctx,
        "new",
        "new(__smelt_statics: Named__smelt_statics) -> Named",
    )?;
    ensure_exprs!(&ctx, ListLit);
    ensure!(crate_has_item(&ctx, "Named"), "no item named `Named`");
    Ok(())
}

#[test]
fn lowers_array_element_anonymous_class_expression() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
export function classes(): unknown[] {
  return [class { value: number = 0; }];
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_exprs!(&ctx, ListLit);
    Ok(())
}

#[test]
fn lowers_class_expression_in_value_position() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    // A class expression bound to a `const` exercises the general expression
    // path (not the array-element path) reaching `class_expression_value`. At
    // module level it is evaluated once, so it is a class value.
    let module_id = lower_ok(
        ts!(r"
const ctor = class { field: number = 1; };
export function make(): unknown {
  return ctor;
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    ensure_signature(&ctx, "new", "new() -> ctor")?;
    ensure_exprs!(&ctx, ClassValue);
    ensure!(crate_has_new(&ctx, "ctor"), "no construction of `ctor`");
    Ok(())
}

#[test]
fn lowers_array_with_mixed_function_this_and_class_elements() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
class Registry {
  build(): unknown[] {
    return [function () { return 0; }, this, class Entry { id: number = 0; }];
  }
}
"),
        &mut ctx,
    )?;
    let _module = module(&ctx, module_id)?;
    ensure!(crate_has_expr(&ctx, |kind| matches!(
        kind,
        ExprKind::Closure(_)
    )));
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

/// An optional slot whose present type is erased says nothing of the literal
/// written in it: `flat([[1, 2]])` for `flat(data?: unknown)` keeps its inner
/// list of numbers, and only the whole value is erased.
#[test]
fn a_literal_in_an_erased_optional_slot_keeps_its_items_types() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r#"
function flat(data?: unknown): void {}
function items(data?: unknown[]): void {}
export function run(): void {
  flat([[1, 2]]);
  items([["a"]]);
}
"#),
        &mut ctx,
    )?;
    let float = ctx.krate.types.intern(Type::Float);
    let text = ctx.krate.types.intern(Type::String);
    for item in [float, text] {
        let list = ctx.krate.types.intern(Type::List(item));
        ensure!(
            ctx.krate
                .bodies
                .iter()
                .flat_map(|body| body.exprs.iter())
                .any(|expr| matches!(expr.kind, ExprKind::ListLit(_)) && expr.ty == list)
        );
    }
    Ok(())
}
