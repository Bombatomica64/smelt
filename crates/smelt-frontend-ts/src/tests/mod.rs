//! Tests for TypeScript frontend lowering.

use super::*;
use smelt_hir::{
    BinOp, DatePart, DictProjectionOp, ExprKind, FileId, Function, Item, ListCallbackOp,
    ListProjectionOp, ListSearchOp, Literal, ModuleId, NumericExtremaOp, NumericPredicateOp,
    NumericRoundOp, NumericUnaryFuncOp, PrimitiveCastOp, SetRemoveOp, Stmt, StringAffixOp,
    StringCaseOp, StringPadOp, StringReplaceOp, StringSearchOp, StringTrimSide, Type,
};

/// Fail the current test with a formatted message when `cond` is false.
macro_rules! ensure {
    ($cond:expr $(,)?) => {{
        if !$cond {
            return Err(format!("assertion failed: {}", stringify!($cond)));
        }
    }};
    ($cond:expr, $($arg:tt)+) => {{
        if !$cond {
            return Err(format!($($arg)+));
        }
    }};
}

/// Fail the current test with a formatted message when the values differ.
macro_rules! ensure_eq {
    ($left:expr, $right:expr $(,)?) => {{
        let left = &$left;
        let right = &$right;
        if left != right {
            return Err(format!(
                "assertion failed: left != right\n  left: {left:?}\n right: {right:?}"
            ));
        }
    }};
}

/// Marks a test fixture string as TypeScript source code.
macro_rules! ts {
    ($source:literal $(,)?) => {
        $source
    };
}

/// Lower TypeScript source and fail the test with a readable message on error.
fn lower_ok(source: &str, ctx: &mut HirCtx) -> Result<ModuleId, String> {
    to_hir(source, FileId(0), ctx)
        .map_err(|errors| format!("unexpected lowering failure: {errors:?}"))
}

/// Lower TypeScript source and return the diagnostics when lowering fails.
fn lowering_errors(source: &str, ctx: &mut HirCtx) -> Result<Vec<SmeltError>, String> {
    match to_hir(source, FileId(0), ctx) {
        Ok(module_id) => Err(format!(
            "expected lowering failure, got module {module_id:?}"
        )),
        Err(errors) => Ok(errors),
    }
}

/// What the TypeScript checker says of `files` (path, source).
fn checker_facts(files: &[(&str, &str)]) -> Result<smelt_ts_types::TsTypeFacts, String> {
    let inputs = files
        .iter()
        .map(|(path, source)| {
            // The transpiler locates each file absolutely, which is how lowering
            // recognizes a declaration of the module itself.
            let location = std::path::absolute(path).map_err(|error| error.to_string())?;
            Ok(smelt_ts_types::SourceInput::new(*path, *source)
                .located_at(location.display().to_string()))
        })
        .collect::<Result<_, String>>()?;
    smelt_ts_types::analyze(inputs).map_err(|error| error.to_string())
}

/// Lower `files` (path, source), dependencies first, with the TypeScript
/// checker's facts for them, as the transpiler does: which overload a call
/// resolves to is the checker's answer.
fn lower_checked(
    files: &[(&str, &str)],
    ctx: &mut HirCtx,
) -> Result<Result<Vec<ModuleId>, Vec<SmeltError>>, String> {
    let facts = checker_facts(files)?;
    Ok(files
        .iter()
        .map(|(path, source)| {
            let options = FrontendOptions {
                ts_facts: Some(&facts),
                ..FrontendOptions::default()
            };
            to_hir_with_options(source, FileId(0), path, ctx, options)
        })
        .collect())
}

/// [`lower_ok`] with the checker's facts ([`lower_checked`]).
fn lower_checked_ok(source: &str, ctx: &mut HirCtx) -> Result<ModuleId, String> {
    lower_checked_path_ok(source, "src/main.ts", ctx)
}

/// The diagnostics of `source`, which must not lower, with the checker's facts
/// ([`lower_checked`]).
fn checked_lowering_errors(source: &str, ctx: &mut HirCtx) -> Result<Vec<SmeltError>, String> {
    match lower_checked(&[("src/main.ts", source)], ctx)? {
        Ok(modules) => Err(format!("expected lowering failure, got {modules:?}")),
        Err(errors) => Ok(errors),
    }
}

/// [`lower_path_ok`] with the checker's facts ([`lower_checked`]).
fn lower_checked_path_ok(source: &str, path: &str, ctx: &mut HirCtx) -> Result<ModuleId, String> {
    lower_checked_import_ok(&[(path, source)], ctx)
}

/// The last of `files`, lowered after the ones it imports ([`lower_checked`]).
fn lower_checked_import_ok(files: &[(&str, &str)], ctx: &mut HirCtx) -> Result<ModuleId, String> {
    lower_checked(files, ctx)?
        .map_err(|errors| format!("unexpected lowering failure: {errors:?}"))?
        .pop()
        .ok_or_else(|| "no module was lowered".to_owned())
}

/// Lower TypeScript source with a source path and fail readably on error.
fn lower_path_ok(source: &str, path: &str, ctx: &mut HirCtx) -> Result<ModuleId, String> {
    to_hir_with_path(source, FileId(0), path, ctx)
        .map_err(|errors| format!("unexpected lowering failure: {errors:?}"))
}

/// Get the lowered module for a module ID.
fn module(ctx: &HirCtx, module_id: ModuleId) -> Result<&smelt_hir::Module, String> {
    let module_index = usize::try_from(module_id.0)
        .map_err(|err| format!("module id {module_id:?} does not fit in usize: {err}"))?;
    ctx.krate
        .modules
        .get(module_index)
        .ok_or_else(|| format!("missing module {module_id:?} in lowered crate"))
}

/// Get the module body for a lowered module.
fn module_body<'a>(
    ctx: &'a HirCtx,
    module: &'a smelt_hir::Module,
) -> Result<&'a smelt_hir::Body, String> {
    let body_id = module
        .body
        .ok_or_else(|| format!("module {} has no body", module.name))?;
    let body_index = usize::try_from(body_id.0)
        .map_err(|err| format!("body id {body_id:?} does not fit in usize: {err}"))?;
    ctx.krate
        .bodies
        .get(body_index)
        .ok_or_else(|| format!("missing body {body_id:?} in lowered crate"))
}

/// Return whether a closure expression's normal body CFG references a parameter index.
fn closure_callback_has_param(
    ctx: &HirCtx,
    body: &smelt_hir::Body,
    callback: smelt_hir::ExprId,
    target: usize,
) -> bool {
    let Some(ExprKind::Closure(closure)) =
        body.exprs.get(callback.0 as usize).map(|expr| &expr.kind)
    else {
        return false;
    };
    let Some(param) = closure.params.get(target) else {
        return false;
    };
    ctx.krate
        .bodies
        .get(closure.body.0 as usize)
        .is_some_and(|closure_body| {
            closure_body
                .exprs
                .iter()
                .any(|expr| matches!(expr.kind, ExprKind::Local(local) if local == param.local))
        })
}

/// Return whether a closure expression points at a populated normal body CFG.
fn closure_has_cfg_body(ctx: &HirCtx, closure: &smelt_hir::ClosureExpr) -> bool {
    ctx.krate
        .bodies
        .get(closure.body.0 as usize)
        .is_some_and(|body| !body.blocks.is_empty())
}

/// Get a function item at the provided module item index.
fn function_item<'a>(
    ctx: &'a HirCtx,
    module: &'a smelt_hir::Module,
    index: usize,
) -> Result<&'a Function, String> {
    let item_id = *module
        .items
        .get(index)
        .ok_or_else(|| format!("missing module item at index {index}"))?;
    let item_index = usize::try_from(item_id.0)
        .map_err(|err| format!("item id {item_id:?} does not fit in usize: {err}"))?;
    let item = ctx
        .krate
        .items
        .get(item_index)
        .ok_or_else(|| format!("missing item {item_id:?} in lowered crate"))?;
    let Item::Function(function) = item else {
        return Err(format!(
            "expected function item at index {index}, got {item:?}"
        ));
    };
    Ok(function)
}

/// Fail unless the function named `name` lowered to exactly `expected`, the
/// text of [`smelt_hir::function_signature`].
fn ensure_signature(ctx: &HirCtx, name: &str, expected: &str) -> Result<(), String> {
    let actual = smelt_hir::function_signature(&ctx.krate, name)
        .ok_or_else(|| format!("missing function item named `{name}`"))?;
    if actual == expected {
        Ok(())
    } else {
        Err(format!(
            "signature of `{name}`:\n  actual: {actual}\nexpected: {expected}"
        ))
    }
}

/// The signature of the method `method` that the class `class` declares itself.
fn method_signature(ctx: &HirCtx, class: &str, method: &str) -> Result<String, String> {
    let declared = ctx.krate.items.iter().find_map(|item| match item {
        Item::Class(found) if ctx.krate.symbols.get(found.name) == Some(class) => Some(found),
        _ => None,
    });
    declared
        .ok_or_else(|| format!("missing class `{class}`"))?
        .methods
        .iter()
        .filter_map(|id| ctx.krate.items.get(usize::try_from(id.0).ok()?))
        .find_map(|item| match item {
            Item::Function(function) if ctx.krate.symbols.get(function.name) == Some(method) => {
                Some(smelt_hir::signature_of(&ctx.krate, function))
            }
            _ => None,
        })
        .ok_or_else(|| format!("class `{class}` declares no method `{method}`"))
}

/// Find a module's function item by its source name.
///
/// Modules that declare types (interfaces, aliases) before functions cannot be
/// indexed positionally for the function, so this resolves by interned name.
fn named_function_item<'a>(
    ctx: &'a HirCtx,
    module: &'a smelt_hir::Module,
    name: &str,
) -> Result<&'a Function, String> {
    for item_id in &module.items {
        let item_index = usize::try_from(item_id.0)
            .map_err(|err| format!("item id {item_id:?} does not fit in usize: {err}"))?;
        if let Some(Item::Function(function)) = ctx.krate.items.get(item_index)
            && ctx.krate.symbols.get(function.name) == Some(name)
        {
            return Ok(function);
        }
    }
    Err(format!("missing function item named `{name}`"))
}

/// Every expression `body` evaluates: its own, plus the initializer of each
/// module slot it reads (`GlobalGet`), transitively, where a module object
/// read as a value is built once (`lowering::module_init::identity_slots`).
fn reachable_exprs<'a>(ctx: &'a HirCtx, body: &'a smelt_hir::Body) -> Vec<&'a smelt_hir::Expr> {
    let mut exprs: Vec<&smelt_hir::Expr> = Vec::new();
    let mut pending = vec![body];
    let mut seen = std::collections::HashSet::new();
    while let Some(current) = pending.pop() {
        for expr in &current.exprs {
            exprs.push(expr);
            let ExprKind::GlobalGet { item } = expr.kind else {
                continue;
            };
            let Some(Item::MutableGlobal(global)) = usize::try_from(item.0)
                .ok()
                .and_then(|index| ctx.krate.items.get(index))
            else {
                continue;
            };
            let smelt_hir::MutableGlobalInit::Initializer(init) = global.init else {
                continue;
            };
            if seen.insert(init)
                && let Some(Item::Function(function)) = usize::try_from(init.0)
                    .ok()
                    .and_then(|index| ctx.krate.items.get(index))
                && let Some(init_body) = function
                    .body
                    .and_then(|id| usize::try_from(id.0).ok())
                    .and_then(|index| ctx.krate.bodies.get(index))
            {
                pending.push(init_body);
            }
        }
    }
    exprs
}

/// Get the body owned by a function.
fn function_body<'a>(
    ctx: &'a HirCtx,
    function: &'a Function,
) -> Result<&'a smelt_hir::Body, String> {
    let body_id = function
        .body
        .ok_or_else(|| format!("function {:?} has no body", function.name))?;
    let body_index = usize::try_from(body_id.0)
        .map_err(|err| format!("body id {body_id:?} does not fit in usize: {err}"))?;
    ctx.krate
        .bodies
        .get(body_index)
        .ok_or_else(|| format!("missing body {body_id:?} in lowered crate"))
}

/// Whether any body in the crate holds an expression matching `pred`.
///
/// Lowering emits expressions into whichever body owns them, so a test that
/// only cares that a shape was produced scans every body.
fn crate_has_expr(ctx: &HirCtx, pred: impl Fn(&ExprKind) -> bool) -> bool {
    ctx.krate
        .bodies
        .iter()
        .any(|body| body.exprs.iter().any(|expr| pred(&expr.kind)))
}

/// Fail unless the crate holds an expression of every named [`ExprKind`] variant.
macro_rules! ensure_exprs {
    ($ctx:expr, $($variant:ident),+ $(,)?) => {
        $(ensure!(
            crate_has_expr($ctx, |kind| matches!(kind, ExprKind::$variant { .. })),
            "no {} expression was lowered",
            stringify!($variant)
        );)+
    };
}

/// Fail when the crate holds an expression of any named [`ExprKind`] variant.
macro_rules! ensure_no_exprs {
    ($ctx:expr, $($variant:ident),+ $(,)?) => {
        $(ensure!(
            !crate_has_expr($ctx, |kind| matches!(kind, ExprKind::$variant { .. })),
            "unexpected {} expression was lowered",
            stringify!($variant)
        );)+
    };
}

/// Whether `symbol` is the interned spelling of `name`.
fn symbol_is(ctx: &HirCtx, symbol: smelt_hir::Symbol, name: &str) -> bool {
    ctx.krate.symbols.get(symbol) == Some(name)
}

/// Whether any body reads a field named `name`.
fn crate_has_field(ctx: &HirCtx, name: &str) -> bool {
    crate_has_expr(
        ctx,
        |kind| matches!(kind, ExprKind::Field { field, .. } if symbol_is(ctx, *field, name)),
    )
}

/// Whether any body calls a method named `name` on a class receiver.
fn crate_has_method(ctx: &HirCtx, name: &str) -> bool {
    crate_has_expr(
        ctx,
        |kind| matches!(kind, ExprKind::Method { method, .. } if symbol_is(ctx, *method, name)),
    )
}

/// Whether any body calls the function item named `name` directly, as
/// `super.name(..)` calls the base's method.
fn crate_calls_item(ctx: &HirCtx, name: &str) -> bool {
    ctx.krate.bodies.iter().any(|body| {
        body.exprs.iter().any(|expr| {
            let ExprKind::Call { callee, .. } = &expr.kind else {
                return false;
            };
            let called = usize::try_from(callee.0)
                .ok()
                .and_then(|at| body.exprs.get(at));
            let Some(ExprKind::Item(item, _)) = called.map(|found| &found.kind) else {
                return false;
            };
            let item = usize::try_from(item.0)
                .ok()
                .and_then(|at| ctx.krate.items.get(at));
            matches!(item, Some(Item::Function(function)) if symbol_is(ctx, function.name, name))
        })
    })
}

/// Whether any body constructs the class named `name`.
fn crate_has_new(ctx: &HirCtx, name: &str) -> bool {
    crate_has_expr(
        ctx,
        |kind| matches!(kind, ExprKind::New { class, .. } if symbol_is(ctx, *class, name)),
    )
}

/// Whether any body declares a local named `name`.
fn crate_has_local(ctx: &HirCtx, name: &str) -> bool {
    ctx.krate.bodies.iter().any(|body| {
        body.locals.iter().any(|local| {
            local
                .name
                .is_some_and(|symbol| symbol_is(ctx, symbol, name))
        })
    })
}

/// Whether the crate declares any named item (function, class, interface,
/// alias, const or mutable global) spelled `name`.
fn crate_has_item(ctx: &HirCtx, name: &str) -> bool {
    ctx.krate.items.iter().any(|item| {
        let symbol = match item {
            Item::Function(item) => item.name,
            Item::Class(item) => item.name,
            Item::Interface(item) => item.name,
            Item::TypeAlias(item) => item.name,
            Item::Const(item) => item.name,
            Item::MutableGlobal(item) => item.name,
        };
        symbol_is(ctx, symbol, name)
    })
}

/// Whether an interned type's rendered text mentions `needle`.
fn crate_has_type(ctx: &HirCtx, needle: &str) -> bool {
    (0..ctx.krate.types.all().len()).any(|index| {
        u32::try_from(index).is_ok_and(|index| {
            smelt_hir::type_display(&ctx.krate, smelt_hir::TypeId(index)).contains(needle)
        })
    })
}

/// Assert that the first lowering error is an unsupported TS diagnostic containing `needle`.
fn assert_unsupported_ts(errors: &[SmeltError], needle: &str) -> Result<(), String> {
    let error = errors
        .first()
        .ok_or_else(|| "expected at least one lowering error".to_owned())?;
    ensure_eq!(error.code, "smelt::unsupported-ts");
    ensure!(error.span.end >= error.span.start);
    ensure!(error.message.contains(needle));
    Ok(())
}

/// Assert that the first error contains `needle` and carries the given category.
fn assert_category(
    errors: &[SmeltError],
    needle: &str,
    category: smelt_stdlib::DiagnosticCategory,
) -> Result<(), String> {
    let error = errors
        .first()
        .ok_or_else(|| "expected at least one lowering error".to_owned())?;
    ensure!(error.message.contains(needle));
    ensure_eq!(error.category, category);
    Ok(())
}

mod absent_read_tests;
mod abstract_class_value_tests;
mod anonymous_record_tests;
mod array_literal_expr_tests;
mod asserted_callback_name_tests;
mod bigint_tests;
mod callee_type_param_tests;
mod category_tests;
mod class_copies_tests;
mod class_module_tests;
mod closed_prototype_tests;
mod closure_argument_hint_tests;
mod constructor_function_tests;
mod determinism_tests;
mod drifted_helper_tests;
mod element_param_tests;
mod enum_switch_tests;
mod erasure_tests;
mod estk6_coverage_tests;
mod estk_mir_gate_tests;
mod estk_transpile_gate_tests;
mod fetch_types_tests;
mod fn_ctx_tests;
mod global_namespace_tests;
mod host_module_tests;
mod host_override_tests;
mod host_resolution_guard_tests;
mod identity_slot_tests;
mod int32_tests;
mod literal_text_tests;
mod lower_builtin_calls_tests;
mod lower_calls_packing_tests;
mod lower_classes_async_tests;
mod lower_framework_imports_tests;
mod lower_global_object_tests;
mod lower_maps_generators_tests;
mod lower_vitest_dates_tests;
mod module_arrow_item_tests;
mod module_globals_tests;
mod module_key_tests;
mod namespace_value_tests;
mod overload_bodies_tests;
mod promise_resolution_tests;
mod published_types_tests;
mod reached_code_tests;
mod receiver_reuse_tests;
mod record_intersection_tests;
mod recursive_alias_tests;
mod replaced_classes_tests;
mod source_facts_tests;
mod specialization_tests;
mod this_receiver_tests;
mod type_predicate_narrowing_tests;
mod type_tests_tests;
mod unresolved_type_import_tests;
