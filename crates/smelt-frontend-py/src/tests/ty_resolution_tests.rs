//! Tests for `ty`-backed type resolution.
//!
//! These are gated on the crate's `ty` feature because they depend on Astral's
//! `ty` resolving Python types from source that omits (or mis-declares) type
//! annotations. Without the feature the frontend still requires explicit
//! annotations, which is covered by `category_tests`.
//!
//! Run with: `cargo test -p smelt-frontend-py --features ty ty_resolution`

use super::{ensure, ensure_eq, item, lower_errors, lower_module};
use crate::HirCtx;
use smelt_hir::{Item, Type};

/// A function with no return annotation lowers, with the return type `ty`
/// inferred from the body (`x + 1` → `int`).
#[test]
fn function_without_return_annotation_lowers() -> Result<(), String> {
    let source = "def inc(x: int):\n    return x + 1\n";
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = crate::tests::module(&ctx, module_id)?;
    let item_id = module
        .items
        .first()
        .copied()
        .ok_or_else(|| "expected function item".to_owned())?;
    let Item::Function(func) = item(&ctx, item_id)? else {
        return Err("expected Function item".to_owned());
    };
    ensure_eq(
        &ctx.krate.types.get(func.return_ty),
        &Some(&Type::PyInt),
        "resolved return type",
    )?;
    Ok(())
}

/// Several unannotated functions in one module all resolve their return types
/// from their bodies and lower together.
///
/// This exercises the dominant blocker family from the library probes: plain
/// `def`s with no `-> T`. Call-site parameter specialization is exercised
/// separately by the Python argument parity tests.
#[test]
fn multiple_unannotated_functions_lower() -> Result<(), String> {
    let source = concat!(
        "def inc(x: int):\n    return x + 1\n\n",
        "def label(name: str):\n    return \"hi \" + name\n\n",
        "def flag(b: bool):\n    return not b\n",
    );
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = crate::tests::module(&ctx, module_id)?;
    ensure_eq(&module.items.len(), &3, "item count")?;

    let expected = [Type::PyInt, Type::PyStr, Type::Bool];
    for (index, want) in expected.iter().enumerate() {
        let Item::Function(func) = item(&ctx, module.items[index])? else {
            return Err(format!("item {index} is not a function"));
        };
        ensure_eq(
            &ctx.krate.types.get(func.return_ty),
            &Some(want),
            "resolved return type",
        )?;
    }
    Ok(())
}

/// A method with no return annotation lowers, with the return type resolved by
/// `ty` from the body.
#[test]
fn method_without_return_annotation_lowers() -> Result<(), String> {
    let source = "class Counter:\n    def __init__(self, n: int):\n        self.n = n\n\n    def snapshot(self, extra: int):\n        return extra + 1\n";
    let mut ctx = HirCtx::new();
    // `snapshot` has no `-> T`; without the `ty` feature this raises
    // "method '...' must have an explicit return type annotation".
    lower_module(source, &mut ctx)?;
    ensure_eq(
        &smelt_hir::function_signature(&ctx.krate, "snapshot"),
        &Some("snapshot(self: Counter, extra: PyInt) -> PyInt".to_owned()),
        "signature resolved through `ty`",
    )?;
    Ok(())
}

/// A valueless function (no `return <expr>`) resolves to `None`.
#[test]
fn function_returning_none_lowers() -> Result<(), String> {
    let source = "def noop(x: int):\n    pass\n";
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = crate::tests::module(&ctx, module_id)?;
    let item_id = module
        .items
        .first()
        .copied()
        .ok_or_else(|| "expected function item".to_owned())?;
    let Item::Function(func) = item(&ctx, item_id)? else {
        return Err("expected Function item".to_owned());
    };
    ensure_eq(
        &ctx.krate.types.get(func.return_ty),
        &Some(&Type::UNDEFINED),
        "resolved None return type",
    )?;
    Ok(())
}

/// When a declared return annotation diverges from the actual returned type,
/// lowering follows `ty`'s inferred type, not the stale annotation.
///
/// Here the body returns an `int` (`x + 1`) but the source annotates `-> float`.
/// `ty` reports the actual `int`, and the frontend uses it.
#[test]
fn divergent_return_annotation_prefers_inferred() -> Result<(), String> {
    let source = "def inc(x: int) -> float:\n    return x + 1\n";
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = crate::tests::module(&ctx, module_id)?;
    let item_id = module
        .items
        .first()
        .copied()
        .ok_or_else(|| "expected function item".to_owned())?;
    let Item::Function(func) = item(&ctx, item_id)? else {
        return Err("expected Function item".to_owned());
    };
    // The actual returned type is `int`; the annotation said `float`.
    ensure(
        matches!(ctx.krate.types.get(func.return_ty), Some(Type::PyInt)),
        "expected inferred int return type to override float annotation",
    )?;
    Ok(())
}

/// An explicit `-> float` annotation is preserved even when `ty` infers a wider
/// type for the body.
///
/// `value * value` for `value: float` is inferred by `ty` as a broader numeric
/// type (`int | float`) than the declared `float`. The declared `float` is a
/// valid, equal-or-narrower description of that inference, so lowering must keep
/// the annotation and emit `f64` rather than degrading into an erased union.
#[test]
fn annotated_return_kept_when_ty_infers_wider() -> Result<(), String> {
    let source = "def square(value: float) -> float:\n    return value * value\n";
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = crate::tests::module(&ctx, module_id)?;
    let item_id = module
        .items
        .first()
        .copied()
        .ok_or_else(|| "expected function item".to_owned())?;
    let Item::Function(func) = item(&ctx, item_id)? else {
        return Err("expected Function item".to_owned());
    };
    // The explicit `-> float` contract must survive `ty`'s wider inference.
    ensure_eq(
        &ctx.krate.types.get(func.return_ty),
        &Some(&Type::Float),
        "annotated float return type must be preserved",
    )?;
    Ok(())
}

/// A `@staticmethod` annotated `-> float` keeps `float`, mirroring the codegen
/// regression where `square` degraded into an erased union under ty-default.
#[test]
fn annotated_staticmethod_return_kept_when_ty_infers_wider() -> Result<(), String> {
    let source = concat!(
        "class MathUtils:\n",
        "    @staticmethod\n",
        "    def square(value: float) -> float:\n",
        "        return value * value\n",
    );
    let mut ctx = HirCtx::new();
    // Lowering succeeds and does not panic; the static method's `-> float`
    // contract is honoured (verified end to end by the codegen `f64` test).
    lower_module(source, &mut ctx)?;
    ensure_eq(
        &smelt_hir::function_signature(&ctx.krate, "square"),
        &Some("square(value: Float) -> Float".to_owned()),
        "the annotation is the contract",
    )?;
    Ok(())
}

/// An UNANNOTATED function still resolves its return type via `ty` after the
/// annotation-respecting reconciliation change: the fix must only affect the
/// annotated path, and an unannotated function keeps its inference.
#[test]
fn unannotated_return_still_resolves_via_ty() -> Result<(), String> {
    let source = "def to_text(x: int):\n    return str(x)\n";
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = crate::tests::module(&ctx, module_id)?;
    let item_id = module
        .items
        .first()
        .copied()
        .ok_or_else(|| "expected function item".to_owned())?;
    let Item::Function(func) = item(&ctx, item_id)? else {
        return Err("expected Function item".to_owned());
    };
    // No annotation was present; `ty` resolved the body's `str(x)` to `str`.
    ensure_eq(
        &ctx.krate.types.get(func.return_ty),
        &Some(&Type::PyStr),
        "ty-inferred return type for unannotated function",
    )?;
    Ok(())
}

/// Without a caller, the parameter can stay dynamic when the function
/// already declares its result.
#[test]
fn unused_parameter_keeps_its_dynamic_type() -> Result<(), String> {
    let source = "def unused(value) -> int:\n    return 1\n";
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = crate::tests::module(&ctx, module_id)?;
    let [id] = module.items.as_slice() else {
        return Err("expected one function".to_owned());
    };
    let Item::Function(function) = item(&ctx, *id)? else {
        return Err("expected a function".to_owned());
    };
    let [param] = function.params.as_slice() else {
        return Err("expected one parameter".to_owned());
    };
    ensure_eq(
        &ctx.krate.types.get(param.ty),
        &Some(&Type::PyValue),
        "uncalled parameter type",
    )
}

/// When the return type depends on the argument, no caller supplies it.
/// The module must report that missing result even after another error.
#[test]
fn unresolved_return_survives_another_error() -> Result<(), String> {
    let source = "def unused(value):\n    return value\n\nprint(undefined_name)\n";
    let errors = lower_errors(source, &mut HirCtx::new())?;
    ensure(
        errors.iter().any(|error| {
            error
                .message
                .contains("function 'unused' must have an explicit return type annotation")
        }) && errors
            .iter()
            .any(|error| error.message.contains("undefined_name")),
        "expected the uncalled function and the invalid read",
    )
}
