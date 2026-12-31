use super::*;

#[test]
fn dict_projection_methods_lower() -> TestResult {
    let source = py!(r#"
mapping: dict[str, int] = {"a": 1, "b": 2}
keys: list[str] = mapping.keys()
values: list[int] = mapping.values()
items: list[tuple[str, int]] = mapping.items()
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let code = module_code(&ctx, module)?;

    for expected in [
        DictProjectionOp::Keys,
        DictProjectionOp::Values,
        DictProjectionOp::Entries,
    ] {
        ensure(
            code.exprs().any(
                |expr| matches!(expr.kind, ExprKind::DictProjection { op, .. } if op == expected),
            ),
            "expected dict projection lowering",
        )?;
    }
    Ok(())
}

#[test]
#[expect(
    clippy::float_cmp,
    reason = "lowered math constants must preserve their exact literal values"
)]
fn math_numeric_functions_lower() -> TestResult {
    let source = py!(r"
import math
value: float = 4.0
root: float = math.sqrt(value)
sin_value: float = math.sin(value)
cos_value: float = math.cos(value)
tan_value: float = math.tan(value)
asin_value: float = math.asin(value)
acos_value: float = math.acos(value)
atan_value: float = math.atan(value)
atan2_value: float = math.atan2(value, 2.0)
log_value: float = math.log(value)
log10_value: float = math.log10(value)
log2_value: float = math.log2(value)
exp_value: float = math.exp(value)
pi_value: float = math.pi
e_value: float = math.e
tau_value: float = math.tau
raised: float = math.pow(value, 2.0)
floored: int = math.floor(value)
ceiled: int = math.ceil(value)
whole: int = math.trunc(value)
finite: bool = math.isfinite(value)
nan_value: bool = math.isnan(value)
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let code = module_code(&ctx, module)?;

    for expected in [
        NumericUnaryFuncOp::Sqrt,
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
        ensure(
            code.exprs().any(
                |expr| matches!(expr.kind, ExprKind::NumericUnaryFunc { op, .. } if op == expected),
            ),
            "expected math unary lowering",
        )?;
    }
    ensure(
        code.exprs()
            .any(|expr| matches!(expr.kind, ExprKind::NumericPow { .. })),
        "expected math.pow lowering",
    )?;
    ensure(
        code.exprs()
            .any(|expr| matches!(expr.kind, ExprKind::NumericAtan2 { .. })),
        "expected math.atan2 lowering",
    )?;
    for expected in [
        NumericRoundOp::Floor,
        NumericRoundOp::Ceil,
        NumericRoundOp::Trunc,
    ] {
        ensure(
            code.exprs().any(
                |expr| matches!(expr.kind, ExprKind::NumericRound { op, .. } if op == expected),
            ),
            "expected math rounding lowering",
        )?;
    }
    for expected in [NumericPredicateOp::IsFinite, NumericPredicateOp::IsNaN] {
        ensure(
            code.exprs().any(
                |expr| matches!(expr.kind, ExprKind::NumericPredicate { op, .. } if op == expected),
            ),
            "expected math predicate lowering",
        )?;
    }
    for expected in [
        std::f64::consts::PI,
        std::f64::consts::E,
        std::f64::consts::TAU,
    ] {
        ensure(
            code.exprs().any(|expr| {
                matches!(expr.kind, ExprKind::Literal(Literal::Float(value)) if value == expected)
            }),
            "expected math constant lowering",
        )?;
    }
    Ok(())
}

#[test]
fn random_module_functions_lower() -> TestResult {
    let source = py!(r#"
import random
sample: float = random.random()
roll: int = random.randint(1, 6)
values: list[str] = ["a", "b"]
picked: str = random.choice(values)
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let code = module_code(&ctx, module)?;

    ensure(
        code.exprs()
            .any(|expr| matches!(expr.kind, ExprKind::NumericRandom)),
        "expected random.random lowering",
    )?;
    ensure(
        code.exprs()
            .any(|expr| matches!(expr.kind, ExprKind::NumericRandomInt { .. })),
        "expected random.randint lowering",
    )?;
    ensure(
        code.exprs()
            .any(|expr| matches!(expr.kind, ExprKind::ListRandomChoice { .. })),
        "expected random.choice lowering",
    )?;
    Ok(())
}

#[test]
fn builtin_min_max_lower() -> TestResult {
    let source = py!(r"
first: int = 1
second: int = 2
highest: int = max(first, second)
lowest: int = min(first, second)
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let code = module_code(&ctx, module)?;

    for expected in [NumericExtremaOp::Max, NumericExtremaOp::Min] {
        ensure(
            code.exprs().any(
                |expr| matches!(expr.kind, ExprKind::NumericExtrema { op, .. } if op == expected),
            ),
            "expected Python min/max lowering",
        )?;
    }
    Ok(())
}

#[test]
fn builtin_sum_lower() -> TestResult {
    let source = py!(r"
ints: list[int] = [1, 2]
int_total: int = sum(ints)
floats: list[float] = [1.0, 2.0]
float_total: float = sum(floats)
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let code = module_code(&ctx, module)?;
    let sums = code
        .exprs()
        .filter(|expr| matches!(expr.kind, ExprKind::ListSum { .. }))
        .count();
    ensure_eq(&sums, &2, "list sum count")
}

#[test]
fn builtin_primitive_conversions_lower() -> TestResult {
    let source = py!(r#"
as_text: str = str(True)
as_int: int = int(3.8)
as_float: float = float(7)
as_bool: bool = bool("")
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let code = module_code(&ctx, module)?;

    // `str(True)` and `bool("")` cannot raise and stay plain casts. The
    // conversions into and out of `int` keep `CPython`'s semantics instead:
    // `int(3.8)` is the raising `FromFloat` (an `int` of a `NaN` or an
    // infinity raises), and `float(7)` of a constant is the exact constant.
    // Old requirement: all four were `PrimitiveCast`s, which wrapped an `int`
    // in `i64` and panicked on `int("x")` rather than raising `ValueError`.
    for expected in [PrimitiveCastOp::ToString, PrimitiveCastOp::ToBool] {
        ensure(
            code.exprs().any(
                |expr| matches!(expr.kind, ExprKind::PrimitiveCast { op, .. } if op == expected),
            ),
            "expected primitive conversion lowering",
        )?;
    }
    ensure(
        code.exprs().any(|expr| {
            matches!(
                expr.kind,
                ExprKind::PyNumericCall {
                    op: smelt_hir::PyNumericOp::FromFloat,
                    ..
                }
            )
        }),
        "int(3.8) is the raising int-of-float conversion",
    )?;
    ensure(
        code.exprs().any(|expr| matches!(expr.kind, ExprKind::Literal(Literal::Float(value)) if value.to_bits() == 7.0_f64.to_bits())),
        "float(7) folds to the exact constant",
    )?;
    Ok(())
}

#[test]
fn string_contains_comparison_lowers() -> TestResult {
    let source = py!(r#"
word: str = "Smelt"
has: bool = "mel" in word
missing: bool = "xyz" not in word
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let code = module_code(&ctx, module)?;

    let contains_count = code
        .exprs()
        .filter(|expr| matches!(expr.kind, ExprKind::StringContains { .. }))
        .count();
    ensure_eq(&contains_count, &2, "string contains count")?;
    Ok(())
}

#[test]
fn builtin_all_any_lower() -> TestResult {
    let source = py!(r"
values: list[bool] = [True, False]
all_values: bool = all(values)
any_values: bool = any(values)
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let code = module_code(&ctx, module)?;

    for expected in [BoolFoldOp::All, BoolFoldOp::Any] {
        ensure(
            code.exprs().any(
                |expr| matches!(expr.kind, ExprKind::ListBoolFold { op, .. } if op == expected),
            ),
            "expected bool fold lowering",
        )?;
    }
    Ok(())
}

#[test]
fn builtin_sorted_lower() -> TestResult {
    let source = py!(r"
values: list[int] = [2, 1]
ordered: list[int] = sorted(values)
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let code = module_code(&ctx, module)?;

    ensure(
        code.exprs()
            .any(|expr| matches!(expr.kind, ExprKind::ListSorted { .. })),
        "expected sorted lowering",
    )?;
    Ok(())
}

#[test]
fn builtin_sorted_key_and_reverse_lower() -> TestResult {
    let source = py!(r"
def run() -> None:
    bias: int = 10
    values: list[int] = [2, 1]
    ordered: list[int] = sorted(values, key=lambda value: value + bias, reverse=True)
");
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;
    // In a function, `factor`/`bias` are locals the lambda captures (at
    // module level they are module globals it reads).

    ensure(
        ctx.krate.bodies.iter().any(|body| {
            body.exprs.iter().any(|expr| {
                matches!(
                    &expr.kind,
                    ExprKind::ListSorted {
                        key: Some(key),
                        reverse: true,
                        ..
                    } if closure_cfg_has_capture(&ctx, body, *key)
                )
            })
        }),
        "expected sorted key+reverse lowering",
    )?;
    Ok(())
}

#[test]
fn list_sort_key_and_reverse_lower() -> TestResult {
    let source = py!(r"
def run() -> None:
    bias: int = 10
    values: list[int] = [2, 1]
    ordered: None = values.sort(key=lambda value: value + bias, reverse=True)
");
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;
    // In a function, `factor`/`bias` are locals the lambda captures (at
    // module level they are module globals it reads).

    ensure(
        ctx.krate.bodies.iter().any(|body| {
            body.exprs.iter().any(|expr| {
                matches!(
                    &expr.kind,
                    ExprKind::ListSort {
                        comparator: None,
                        key: Some(key),
                        reverse: true,
                        ..
                    } if closure_cfg_has_capture(&ctx, body, *key)
                )
            })
        }),
        "expected list.sort key+reverse lowering",
    )?;
    Ok(())
}

#[test]
fn sorted_non_literal_reverse_is_rejected() -> TestResult {
    let source = py!(r"
flag: bool = True
values: list[int] = [2, 1]
ordered: list[int] = sorted(values, reverse=flag)
");
    let mut ctx = HirCtx::new();
    ensure(
        lower_module(source, &mut ctx).is_err(),
        "expected non-literal reverse to be rejected",
    )?;
    Ok(())
}

#[test]
fn builtin_map_filter_lambda_callbacks_lower() -> TestResult {
    let source = py!(r"
def run() -> None:
    factor: int = 2
    values: list[int] = [1, 2, 3]
    scaled: list[int] = list(map(lambda value: value * factor, values))
    filtered: list[int] = list(filter(lambda value: value > factor, values))
");
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;
    // In a function, `factor`/`bias` are locals the lambda captures (at
    // module level they are module globals it reads).

    ensure(
        ctx.krate.bodies.iter().any(|body| {
            body.exprs.iter().any(|expr| {
                matches!(
                    &expr.kind,
                    ExprKind::ListCallback {
                        op: smelt_hir::ListCallbackOp::Map,
                        callback,
                        ..
                    } if closure_cfg_has_capture(&ctx, body, *callback)
                )
            })
        }),
        "expected map lambda callback lowering",
    )?;
    ensure(
        ctx.krate.bodies.iter().any(|body| {
            body.exprs.iter().any(|expr| {
                matches!(
                    &expr.kind,
                    ExprKind::ListCallback {
                        op: smelt_hir::ListCallbackOp::Filter,
                        callback,
                        ..
                    } if closure_cfg_has_capture(&ctx, body, *callback)
                )
            })
        }),
        "expected filter lambda callback lowering",
    )?;
    Ok(())
}

#[test]
fn builtin_map_local_lambda_callback_lowers() -> TestResult {
    let source = py!(r"
from typing import Callable
def run() -> None:
    factor: int = 2
    values: list[int] = [1, 2, 3]
    scale: Callable[[int], int] = lambda value: value * factor
    scaled: list[int] = list(map(scale, values))
");
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;
    // In a function, `factor`/`bias` are locals the lambda captures (at
    // module level they are module globals it reads).

    ensure(
        ctx.krate.bodies.iter().any(|body| {
            body.exprs.iter().any(|expr| {
                matches!(
                    &expr.kind,
                    ExprKind::ListCallback {
                        op: smelt_hir::ListCallbackOp::Map,
                        callback,
                        ..
                    } if local_bound_to_capturing_closure(&ctx, body, *callback)
                )
            })
        }),
        "expected local map lambda callback lowering",
    )?;
    Ok(())
}

/// Whether `callback` reads a local whose `let` binds a capturing closure.
fn local_bound_to_capturing_closure(
    ctx: &HirCtx,
    body: &Body,
    callback: smelt_hir::ExprId,
) -> bool {
    let Some(ExprKind::Local(local)) = usize::try_from(callback.0)
        .ok()
        .and_then(|index| body.exprs.get(index))
        .map(|expr| &expr.kind)
    else {
        return false;
    };
    body.stmts.iter().any(|stmt| {
        let Stmt::Let {
            pat,
            value: Some(value),
            ..
        } = stmt
        else {
            return false;
        };
        usize::try_from(pat.0)
            .ok()
            .and_then(|index| body.patterns.get(index))
            .is_some_and(|pattern| matches!(pattern, Pattern::Binding(bound) if bound == local))
            && closure_cfg_has_capture(ctx, body, *value)
    })
}

#[test]
fn builtin_reversed_lower() -> TestResult {
    let source = py!(r"
values: list[int] = [1, 2]
flipped: list[int] = reversed(values)
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let code = module_code(&ctx, module)?;

    ensure(
        code.exprs()
            .any(|expr| matches!(expr.kind, ExprKind::ListReversed { .. })),
        "expected reversed lowering",
    )?;
    Ok(())
}

#[test]
fn builtin_enumerate_lower() -> TestResult {
    let source = py!(r#"
values: list[str] = ["a", "b"]
pairs: list[tuple[int, str]] = enumerate(values)
names: dict[str, int] = {"Ada": 1}
name_pairs: list[tuple[int, str]] = enumerate(names)
items: set[int] = {1, 2}
item_pairs: list[tuple[int, int]] = enumerate(items)
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let code = module_code(&ctx, module)?;
    ensure(
        code.exprs()
            .filter(|expr| matches!(expr.kind, ExprKind::ListEnumerate { .. }))
            .count()
            == 3,
        "expected enumerate() lowering for list, dict keys, and set values",
    )
}

#[test]
fn builtin_zip_lower() -> TestResult {
    let source = py!(r#"
names: list[str] = ["Ada", "Linus"]
scores: list[int] = [1, 2]
pairs: list[tuple[str, int]] = zip(names, scores)
lookup: dict[str, int] = {"Ada": 1}
items: set[int] = {1, 2}
mixed: list[tuple[str, int]] = zip(lookup, items)
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let code = module_code(&ctx, module)?;
    ensure(
        code.exprs()
            .filter(|expr| matches!(expr.kind, ExprKind::ListZip { .. }))
            .count()
            == 2,
        "expected zip() lowering for list/list and dict/set inputs",
    )
}

#[test]
fn range_builtin_lowers() -> TestResult {
    let source = py!(r"
first: list[int] = range(3)
middle: list[int] = range(1, 4)
stepped: list[int] = range(5, 1, -2)
total: int = 0
for value in range(3):
    total = total + value
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let code = module_code(&ctx, module)?;
    ensure(
        code.exprs()
            .filter(|expr| {
                matches!(
                    expr.kind,
                    ExprKind::PyCollectionNew {
                        ctor: smelt_hir::PyCollectionCtor::Range,
                        ..
                    }
                )
            })
            .count()
            == 4,
        "expected range lowering",
    )?;
    ensure(
        code.stmts().any(|stmt| matches!(stmt, Stmt::For { .. })),
        "expected for range lowering",
    )
}

#[test]
fn set_and_dict_for_loops_lower_to_checked_walks() -> TestResult {
    let source = py!(r#"
items: set[int] = {1, 2}
total: int = 0
for item in items:
    total = total + item
names: dict[str, int] = {"Ada": 1}
last: str = ""
for name in names:
    last = name
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let body = body(
        &ctx,
        module
            .body
            .ok_or_else(|| "expected module body".to_owned())?,
    )?;

    // Requirement changed: these loops ran over a copy of the members or keys
    // (`SetProjection`, `DictProjection`), so a loop that changed the size of
    // its own collection never raised, as CPython's does. Each is a checked walk
    // over the live collection; the `collections_changed_in_loops` Python-parity
    // fixture pins the behaviour.
    for expected in [true, false] {
        ensure(
            body.exprs.iter().any(|expr| {
                matches!(
                    expr.kind,
                    ExprKind::CollectionIterator {
                        op: DictProjectionOp::Keys,
                        set,
                        checked: true,
                        ..
                    } if set == expected
                )
            }),
            "expected each for-loop to walk its collection live",
        )?;
    }
    ensure(
        body.stmts
            .iter()
            .filter(|stmt| matches!(stmt, Stmt::For { .. }))
            .count()
            >= 2,
        "expected both for loops to lower",
    )
}

#[test]
fn list_contains_comparison_lowers() -> TestResult {
    let source = py!(r"
values: list[int] = [1, 2, 3]
has: bool = 2 in values
missing: bool = 4 not in values
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let code = module_code(&ctx, module)?;

    let contains_count = code
        .exprs()
        .filter(|expr| matches!(expr.kind, ExprKind::ListContains { .. }))
        .count();
    ensure_eq(&contains_count, &2, "list contains count")?;
    Ok(())
}

#[test]
fn set_literal_and_contains_comparison_lowers() -> TestResult {
    let source = py!(r"
values: set[int] = {1, 2, 3}
has: bool = 2 in values
missing: bool = 4 not in values
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let code = module_code(&ctx, module)?;

    ensure(
        code.exprs()
            .any(|expr| matches!(expr.kind, ExprKind::SetLit(_))),
        "expected set literal lowering",
    )?;
    ensure_eq(
        &code
            .exprs()
            .filter(|expr| matches!(expr.kind, ExprKind::SetContains { .. }))
            .count(),
        &2,
        "set contains count",
    )?;
    Ok(())
}

/// `min(xs, key=f)` keeps the extrema op and carries the key closure, a
/// builtin key (`len`) is a closure too, and the result is the item type.
#[test]
fn extrema_with_key_lowers_to_keyed_list_extrema() -> TestResult {
    let source = py!(r"
def neg(x: int) -> int:
    return -x

def run() -> None:
    values: list[int] = [2, 1]
    low: int = min(values, key=neg)
    words: list[str] = ['a', 'bb']
    long: str = max(words, key=len)
");
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;
    let keyed = ctx
        .krate
        .bodies
        .iter()
        .flat_map(|body| body.exprs.iter().map(move |expr| (body, expr)))
        .filter(|(body, expr)| {
            matches!(&expr.kind, ExprKind::PythonListExtrema { key: Some(key), .. }
                if matches!(body.exprs.get(usize::try_from(key.0).unwrap_or(usize::MAX)).map(|key_expr| &key_expr.kind), Some(ExprKind::Closure(_))))
        })
        .map(|(_, expr)| ctx.krate.types.get(expr.ty).cloned())
        .collect::<Vec<_>>();
    ensure_eq(
        &keyed,
        &vec![Some(Type::PyInt), Some(Type::PyStr)],
        "keyed extrema item types",
    )
}

/// The keywords `min`/`max` do not support yet are refused clearly, and a
/// program function named like a builtin is called as the program's.
#[test]
fn extrema_key_misuse_rejects() -> TestResult {
    for (call, expected) in [
        ("min(values, reverse=True)", "support only the key keyword"),
        ("min(1, 2, reverse=True)", "support only the key keyword"),
    ] {
        let source =
            format!("def run() -> None:\n    values: list[int] = [2, 1]\n    low: int = {call}\n");
        let mut ctx = HirCtx::new();
        let errors = lower_errors(&source, &mut ctx)?;
        ensure(
            errors.iter().any(|error| error.message.contains(expected)),
            format!("{call}: expected `{expected}`, got {errors:?}"),
        )?;
    }
    let shadowed = py!(r"
def len(x: int) -> int:
    return x

def run() -> None:
    values: list[int] = [2, 1]
    low: int = min(values, key=len)
    lowest: int = min(2, 1, key=len)
");
    let mut ctx = HirCtx::new();
    lower_module(shadowed, &mut ctx)?;
    ensure(
        ctx.krate.bodies.iter().any(|body| {
            body.exprs
                .iter()
                .any(|expr| matches!(expr.kind, ExprKind::PythonListExtrema { key: Some(_), .. }))
        }),
        "a program `len` is a callback through its function item",
    )
}
