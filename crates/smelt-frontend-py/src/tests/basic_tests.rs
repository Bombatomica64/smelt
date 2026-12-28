use super::*;

#[test]
fn empty_module_lowers_to_empty_hir() -> TestResult {
    let mut ctx = HirCtx::new();
    let module_id = lower_module(py!(""), &mut ctx)?;
    let module = module(&ctx, module_id)?;
    ensure_eq(
        &module.source.language,
        &Language::Python,
        "module language",
    )?;
    ensure(module.items.is_empty(), "expected empty module")?;
    Ok(())
}

#[test]
fn parse_error_is_reported() -> TestResult {
    let mut ctx = HirCtx::new();
    let errors = lower_errors(py!("x = \"oops"), &mut ctx)?;
    ensure(!errors.is_empty(), "expected parse error")?;
    ensure_eq(
        &first_error(&errors)?.code,
        &"smelt::parse-error-py",
        "parse error code",
    )?;
    Ok(())
}

#[test]
fn simple_function_lowers() -> TestResult {
    let source = py!(r"
def add(x: int, y: int) -> int:
    return x + y
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    ensure_eq(&module.items.len(), &1, "item count")?;

    let item_id = module
        .items
        .first()
        .copied()
        .ok_or_else(|| "expected function item".to_owned())?;
    if let Item::Function(f) = item(&ctx, item_id)? {
        ensure_eq(&symbol(&ctx, f.name)?, &"add", "function name")?;
        ensure(f.body.is_some(), "expected function body")?;
    } else {
        return Err("expected Function item".to_owned());
    }
    ensure_signature(&ctx, "add", "add(x: PyInt, y: PyInt) -> PyInt")?;
    Ok(())
}

/// Named arguments bind to declared parameters and are emitted in declaration
/// order, just as a hand-written Rust call would be.
#[test]
fn function_keyword_arguments_bind_declared_parameters() -> TestResult {
    let source = py!(r"
def subtract(left: int, right: int) -> int:
    return left - right

answer: int = subtract(right=2, left=5)
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let code = module_code(&ctx, module)?;
    // The arguments are ids in the body that holds the call.
    let (call_body, call_args) = code
        .bodies
        .iter()
        .find_map(|body| {
            body.exprs.iter().find_map(|expr| match &expr.kind {
                ExprKind::Call { args, .. } => Some((*body, args)),
                _ => None,
            })
        })
        .ok_or("expected function call")?;
    let values = call_args
        .iter()
        .map(
            |arg| match &call_body.exprs[usize::try_from(arg.0).unwrap_or(usize::MAX)].kind {
                ExprKind::Literal(Literal::Int(value)) => Ok(*value),
                _ => Err("expected integer keyword argument".to_owned()),
            },
        )
        .collect::<Result<Vec<_>, _>>()?;
    ensure_eq(&values, &vec![5, 2], "keyword argument order")?;
    Ok(())
}

#[test]
fn module_all_assignment_is_ignored() -> TestResult {
    let source = py!(r#"
__all__ = ["add"]

def add(x: int, y: int) -> int:
    return x + y
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    ensure_eq(&module.items.len(), &1, "item count")?;
    let module_body = body(&ctx, module.body.ok_or("expected module body")?)?;
    ensure(
        module_body.stmts.is_empty(),
        "expected __all__ metadata not to emit runtime statements",
    )?;
    Ok(())
}

#[test]
fn module_dunders_lower_to_string_literals() -> TestResult {
    let source = py!(r"
module_name: str = __name__
module_file: str = __file__
");
    let mut ctx = HirCtx::new();
    let module_id = lower_path_module(source, "src/package/example.py", &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let code = module_code(&ctx, module)?;
    ensure(
        code.exprs().any(
            |expr| matches!(&expr.kind, ExprKind::Literal(Literal::String(value)) if value == "example")
        ),
        "expected __name__ literal",
    )?;
    ensure(
        code.exprs().any(
            |expr| matches!(&expr.kind, ExprKind::Literal(Literal::String(value)) if value == "src/package/example.py")
        ),
        "expected __file__ literal",
    )?;
    Ok(())
}

#[test]
fn ternary_expression_lowers() -> TestResult {
    let source = py!(r"
def choose(flag: bool, left: int, right: int) -> int:
    return left if flag else right
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let item_id = *module.items.first().ok_or("expected function")?;
    let Item::Function(function) = item(&ctx, item_id)? else {
        return Err("expected function item".to_owned());
    };
    let function_body = body(&ctx, function.body.ok_or("expected function body")?)?;
    ensure(
        function_body
            .exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::Conditional { .. })),
        "expected ternary to lower to conditional expression",
    )?;
    Ok(())
}

#[test]
fn value_returning_or_none_lowers_to_optional_conditional() -> TestResult {
    let source = py!(r#"
class Obj:
    id: str

    def __init__(self, id: str) -> None:
        self.id = id

obj: Obj = Obj("a")
value: str | None = obj.id or None
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let code = module_code(&ctx, module)?;
    ensure(
        code.exprs().any(|expr| {
            matches!(expr.kind, ExprKind::Conditional { .. })
                && matches!(ctx.krate.types.get(expr.ty), Some(Type::Optional(..)))
        }),
        "expected value-returning or to lower to an optional conditional",
    )?;
    Ok(())
}

#[test]
fn async_function_and_await_lower() -> TestResult {
    let source = py!(r"
async def lift(value: int) -> int:
    return value

async def run() -> int:
    return await lift(5)
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;

    ensure_eq(&module.items.len(), &2, "item count")?;

    let lift_id = module
        .items
        .first()
        .copied()
        .ok_or_else(|| "expected lift function".to_owned())?;
    let Item::Function(lift) = item(&ctx, lift_id)? else {
        return Err("expected function item for lift".to_owned());
    };
    ensure(lift.is_async, "lift should be async")?;
    ensure(
        matches!(ctx.krate.types.get(lift.return_ty), Some(Type::Future(_))),
        "lift return type should be Future",
    )?;

    let run_id = module
        .items
        .get(1)
        .copied()
        .ok_or_else(|| "expected run function".to_owned())?;
    let Item::Function(run) = item(&ctx, run_id)? else {
        return Err("expected function item for run".to_owned());
    };
    ensure(run.is_async, "run should be async")?;
    let body_id = run.body.ok_or_else(|| "expected run body".to_owned())?;
    let body = body(&ctx, body_id)?;
    ensure(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::Await(_))),
        "expected await expression",
    )?;
    let state_machine = body
        .async_state_machine()
        .ok_or_else(|| "async body should record suspension metadata".to_owned())?;
    ensure_eq(&state_machine.suspensions.len(), &1, "suspension count")?;
    Ok(())
}

#[test]
fn await_outside_async_function_is_rejected() -> TestResult {
    let source = py!(r"
async def lift(value: int) -> int:
    return value

def run() -> int:
    return await lift(5)
");
    let mut ctx = HirCtx::new();
    let errors = lower_errors(source, &mut ctx)?;
    let error = first_error(&errors)?;
    ensure_eq(&error.code, &"smelt::unsupported-py", "error code")?;
    ensure(
        error.message.contains("inside async functions"),
        "expected async-only message",
    )?;
    Ok(())
}

#[test]
fn asyncio_gather_and_sleep_lower_to_async_ops() -> TestResult {
    let source = py!(r"
import asyncio

async def lift(value: int) -> int:
    await asyncio.sleep(0)
    return value

async def run() -> tuple[int, int]:
    return await asyncio.gather(lift(1), lift(2))
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;

    let lift_id = module
        .items
        .first()
        .copied()
        .ok_or_else(|| "expected lift function".to_owned())?;
    let Item::Function(lift) = item(&ctx, lift_id)? else {
        return Err("expected function item for lift".to_owned());
    };
    let lift_body_id = lift.body.ok_or_else(|| "expected lift body".to_owned())?;
    let lift_body = body(&ctx, lift_body_id)?;
    ensure(
        lift_body.exprs.iter().any(|expr| {
            matches!(
                expr.kind,
                ExprKind::AsyncOp {
                    op: AsyncOp::PySleep,
                    ..
                }
            )
        }),
        "expected asyncio.sleep lowering",
    )?;

    let run_id = module
        .items
        .get(1)
        .copied()
        .ok_or_else(|| "expected run function".to_owned())?;
    let Item::Function(run) = item(&ctx, run_id)? else {
        return Err("expected function item for run".to_owned());
    };
    let run_body_id = run.body.ok_or_else(|| "expected run body".to_owned())?;
    let run_body = body(&ctx, run_body_id)?;
    ensure(
        run_body.exprs.iter().any(|expr| {
            matches!(
                expr.kind,
                ExprKind::AsyncOp {
                    op: AsyncOp::PyGather,
                    ..
                }
            )
        }),
        "expected asyncio.gather lowering",
    )?;
    Ok(())
}

/// `asyncio` means the module it is bound to: an alias of the import lowers
/// like the module, and a parameter spelled `asyncio` is not the module.
#[test]
fn asyncio_resolves_through_its_import_binding() -> TestResult {
    let source = py!(r"
import asyncio as aio

async def lift(value: int) -> int:
    await aio.sleep(0)
    return value

class Clock:
    def sleep(self, seconds: int) -> int:
        return seconds

def tick(asyncio: Clock) -> int:
    return asyncio.sleep(3)
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let mut sleeps = 0;
    for item_id in &module.items {
        let Item::Function(function) = item(&ctx, *item_id)? else {
            continue;
        };
        let Some(body_id) = function.body else {
            continue;
        };
        sleeps += body(&ctx, body_id)?
            .exprs
            .iter()
            .filter(|expr| {
                matches!(
                    expr.kind,
                    ExprKind::AsyncOp {
                        op: AsyncOp::PySleep,
                        ..
                    }
                )
            })
            .count();
    }
    ensure(
        sleeps == 1,
        format!(
            "expected exactly the aliased `aio.sleep` to lower to AsyncOp::PySleep, found {sleeps}"
        ),
    )?;
    Ok(())
}

#[test]
fn lower_level_asyncio_loop_apis_are_rejected() -> TestResult {
    let source = py!(r"
import asyncio

def run() -> None:
    asyncio.get_event_loop()
");
    let mut ctx = HirCtx::new();
    let errors = lower_errors(source, &mut ctx)?;
    let error = first_error(&errors)?;
    ensure_eq(&error.code, &"smelt::unsupported-py", "error code")?;
    ensure(
        error.message.contains("lower-level event-loop API"),
        "expected lower-level event-loop message",
    )?;
    Ok(())
}

#[test]
fn asyncio_task_wait_for_and_runtime_objects_are_classified() -> TestResult {
    let source = py!(r"
import asyncio

async def lift(value: int) -> int:
    return value

async def run() -> int:
    task: Awaitable[int] = asyncio.create_task(lift(1))
    return await asyncio.wait_for(task, 10)
");
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;

    let queue_source = py!(r"
import asyncio

def run() -> None:
    asyncio.Queue()
");
    let mut queue_ctx = HirCtx::new();
    let errors = lower_errors(queue_source, &mut queue_ctx)?;
    ensure(
        first_error(&errors)?
            .message
            .contains("runtime object support"),
        "expected runtime object support message",
    )?;
    Ok(())
}

#[test]
fn fstring_interpolation_lowers_to_string_concat() -> TestResult {
    let source = py!(r#"
def greet(name: str, count: int) -> str:
    return f"Hello {name}, you have {count} messages"
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let item_id = module
        .items
        .first()
        .copied()
        .ok_or_else(|| "expected greet function".to_owned())?;
    let Item::Function(greet) = item(&ctx, item_id)? else {
        return Err("expected function item".to_owned());
    };
    let body_id = greet.body.ok_or_else(|| "expected greet body".to_owned())?;
    let body = body(&ctx, body_id)?;
    ensure(
        body.exprs.iter().any(|expr| {
            matches!(expr.kind, ExprKind::BinOp { op: BinOp::Add, .. })
                && ctx.krate.types.get(expr.ty) == Some(&Type::PyStr)
        }),
        "expected f-string to lower to a String addition chain",
    )?;
    Ok(())
}

#[test]
fn fstring_only_literal_parts_lower_to_string() -> TestResult {
    let source = py!(r#"
def shout() -> str:
    return f"static text"
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let item_id = module
        .items
        .first()
        .copied()
        .ok_or_else(|| "expected shout function".to_owned())?;
    let Item::Function(shout) = item(&ctx, item_id)? else {
        return Err("expected function item".to_owned());
    };
    let body_id = shout.body.ok_or_else(|| "expected shout body".to_owned())?;
    let body = body(&ctx, body_id)?;
    ensure(
        body.exprs.iter().any(|expr| {
            matches!(&expr.kind, ExprKind::Literal(Literal::String(text)) if text == "static text")
        }),
        "expected a literal-only f-string to lower to a string literal",
    )?;
    Ok(())
}

#[test]
#[expect(
    clippy::literal_string_with_formatting_args,
    reason = "the literal is Python source intentionally containing an f-string"
)]
fn fstring_format_spec_lowers_to_py_format() -> TestResult {
    // A written-out spec formats through `PyFormat` (the parity fixture
    // `fstring_format_specs` checks the text); a spec with a nested
    // replacement field builds its text at run time and formats through
    // `PyFormatDynamic` (the parity fixture `str_sweep` checks the text
    // against CPython). Old requirements: every spec was rejected; later a
    // nested spec was still refused. Corrected because CPython evaluates the
    // nested fields after the value and formats with the spec they build,
    // which `PyFormatDynamic` does with the same format helpers.
    let source = py!(r#"
def render(value: float) -> str:
    return f"{value:.2f}"
"#);
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;
    ensure(
        all_exprs(&ctx)
            .any(|expr| matches!(&expr.kind, ExprKind::PyFormat { spec, .. } if spec == ".2f")),
        "expected a PyFormat with the spec text",
    )?;
    let nested = py!(r#"
def render(value: float, width: int) -> str:
    return f"{value:{width}}"
"#);
    let mut nested_ctx = HirCtx::new();
    lower_module(nested, &mut nested_ctx)?;
    ensure(
        all_exprs(&nested_ctx).any(|expr| matches!(&expr.kind, ExprKind::PyFormatDynamic { .. })),
        "expected a nested spec to format through PyFormatDynamic",
    )
}

/// `!a` lowers to `ascii(value)`: `repr` escaped by `PyStrOp::AsciiEscape`
/// (the `ascii_conversion` parity fixture checks the text). It used to be a
/// named deferral; the old requirement (an `unsupported-py` refusal) was a
/// placeholder for exactly this lowering.
#[test]
fn fstring_ascii_conversion_lowers_to_ascii_escape() -> TestResult {
    let source = py!(r#"
def render(value: int) -> str:
    return f"{value!a}"
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let body = single_function_body(&ctx, module_id)?;
    ensure(
        body.exprs.iter().any(|expr| {
            matches!(
                expr.kind,
                ExprKind::PyStrCall {
                    op: smelt_hir::PyStrOp::AsciiEscape,
                    ..
                }
            )
        }),
        "expected `!a` to lower to an ascii escape of the repr",
    )
}

/// Returns the body of the single function item in `source` after lowering.
fn single_function_body(ctx: &HirCtx, module_id: ModuleId) -> Result<&Body, String> {
    let module = module(ctx, module_id)?;
    let item_id = module
        .items
        .first()
        .copied()
        .ok_or_else(|| "expected a function item".to_owned())?;
    let Item::Function(function) = item(ctx, item_id)? else {
        return Err("expected function item".to_owned());
    };
    let body_id = function
        .body
        .ok_or_else(|| "expected function body".to_owned())?;
    body(ctx, body_id)
}

#[test]
fn list_comprehension_lowers_to_block_with_push() -> TestResult {
    let source = py!(r"
def doubles(xs: list[int]) -> list[int]:
    return [x * 2 for x in xs]
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let body = single_function_body(&ctx, module_id)?;
    ensure(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::Block(_))),
        "expected list comprehension to lower to a block expression",
    )?;
    ensure(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::ListPush { .. })),
        "expected the accumulator to be built with list pushes",
    )?;
    Ok(())
}

#[test]
fn list_comprehension_if_clause_lowers() -> TestResult {
    // The `if` guard lowers to an `If` statement inside the loop; we assert the
    // overall comprehension still lowers to a block.
    let source = py!(r"
def evens(xs: list[int]) -> list[int]:
    return [x for x in xs if x > 0]
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let body = single_function_body(&ctx, module_id)?;
    ensure(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::Block(_))),
        "expected a block expression",
    )?;
    Ok(())
}

#[test]
fn nested_list_comprehension_lowers() -> TestResult {
    let source = py!(r"
def pairs(xs: list[int], ys: list[int]) -> list[int]:
    return [x + y for x in xs for y in ys]
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let body = single_function_body(&ctx, module_id)?;
    ensure(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::Block(_))),
        "expected nested list comprehension to lower to a block expression",
    )?;
    Ok(())
}

#[test]
fn set_comprehension_lowers_to_block_with_add() -> TestResult {
    let source = py!(r"
def uniq(xs: list[int]) -> set[int]:
    return {x for x in xs}
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let body = single_function_body(&ctx, module_id)?;
    ensure(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::SetAdd { .. })),
        "expected set comprehension to build the accumulator with set adds",
    )?;
    Ok(())
}

#[test]
fn dict_comprehension_lowers_to_block() -> TestResult {
    let source = py!(r"
def table(xs: list[int]) -> dict[int, int]:
    return {k: k for k in xs}
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let body = single_function_body(&ctx, module_id)?;
    ensure(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::Block(_))),
        "expected dict comprehension to lower to a block expression",
    )?;
    ensure(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::DictLit(_))),
        "expected an empty dict accumulator literal",
    )?;
    Ok(())
}

#[test]
fn generator_expression_lowers() -> TestResult {
    let source = py!(r"
def collected(xs: list[int]) -> list[int]:
    return list(x for x in xs)
");
    let mut ctx = HirCtx::new();
    // `list` drains its argument at once, so the generator expression is the
    // equivalent list comprehension (`drained_iterable`): no generator closure.
    lower_module(source, &mut ctx)?;
    ensure_signature(
        &ctx,
        "collected",
        "collected(xs: List<PyInt>) -> List<PyInt>",
    )?;
    ensure(
        !ctx.krate.bodies.iter().any(|body| {
            body.exprs
                .iter()
                .any(|expr| matches!(expr.kind, ExprKind::Closure(_)))
        }),
        "a drained generator expression lowers without a generator closure",
    )?;
    Ok(())
}

#[test]
fn generator_expression_value_is_a_lazy_generator() -> TestResult {
    let source = py!(r"
from typing import Iterator

def scaled(xs: list[int], k: int) -> Iterator[int]:
    return (x * k for x in xs if x > 0)
");
    let mut ctx = HirCtx::new();
    // Not drained: a generator object, a generator closure over the first
    // iterable that captures `k` and yields `PyInt`.
    lower_module(source, &mut ctx)?;
    ensure_signature(
        &ctx,
        "scaled",
        "scaled(xs: List<PyInt>, k: PyInt) -> GeneratorType<PyInt, None, None>",
    )?;
    let closure = ctx
        .krate
        .bodies
        .iter()
        .flat_map(|body| body.exprs.iter())
        .find_map(|expr| match &expr.kind {
            ExprKind::Closure(closure) => Some(closure),
            _ => None,
        })
        .ok_or("expected a generator closure")?;
    ensure(
        closure.captures.len() == 1 && closure.params.len() == 1,
        "the closure takes the source and captures `k`",
    )?;
    let generator_body = ctx
        .krate
        .bodies
        .get(usize::try_from(closure.body.0).map_err(|error| error.to_string())?)
        .ok_or("closure body")?;
    ensure(
        generator_body.is_generator(),
        "the closure body is a generator",
    )?;
    Ok(())
}

#[test]
fn list_comprehension_over_string_lowers() -> TestResult {
    let source = py!(r"
def chars(text: str) -> list[str]:
    return [c for c in text]
");
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;
    ensure_signature(&ctx, "chars", "chars(text: PyStr) -> List<PyStr>")?;
    Ok(())
}

#[test]
fn comprehension_destructuring_target_lowers() -> TestResult {
    // A tuple target binds as a `for` statement's does (the parity fixture
    // `comprehension_targets_and_tuple_order` checks the values). Old
    // requirement: it was rejected as unsupported.
    let source = py!(r"
def firsts(pairs: list[tuple[int, int]]) -> list[int]:
    return [a for a, b in pairs]
");
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;
    ensure_signature(
        &ctx,
        "firsts",
        "firsts(pairs: List<(PyInt, PyInt)>) -> List<PyInt>",
    )
}

/// Every expression of every body in the crate.
fn all_exprs(ctx: &HirCtx) -> impl Iterator<Item = &smelt_hir::Expr> {
    ctx.krate
        .bodies
        .iter()
        .flat_map(|candidate| candidate.exprs.iter())
}

#[test]
fn module_constructed_binding_is_one_global_read_everywhere() -> TestResult {
    // `c = Counter()` runs once: functions read the global's cell, they never
    // construct a fresh `Counter`, and the module body touches it in place.
    let source = py!(r"
class Counter:
    def __init__(self) -> None:
        self.value = 0
    def tick(self) -> int:
        self.value = self.value + 1
        return self.value

c = Counter()

def bump() -> int:
    return c.tick()
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let module_body = body(&ctx, module.body.ok_or("expected module body")?)?;
    let touches = module_body
        .exprs
        .iter()
        .filter(|expr| matches!(expr.kind, ExprKind::GlobalGet { .. }))
        .count();
    ensure_eq(&touches, &1, "module body touches the global once")?;
    let constructions = all_exprs(&ctx)
        .filter(|expr| matches!(expr.kind, ExprKind::New { .. }))
        .count();
    ensure_eq(
        &constructions,
        &1,
        "only the initializer constructs the Counter",
    )?;
    ensure(
        all_exprs(&ctx)
            .filter(|expr| matches!(expr.kind, ExprKind::GlobalGet { .. }))
            .count()
            >= 2,
        "bump reads the global",
    )
}

#[test]
fn true_division_and_mixed_arithmetic_promote_ints_to_float() -> TestResult {
    // `int op float` promotes the int: both operands reach codegen as floats.
    // `/` of two ints is true division into a float, computed exactly from
    // the two ints (`PyNumericOp::TrueDiv`, correctly rounded like CPython's
    // `long_true_divide`) rather than by converting each to a float first.
    // Old requirement: `n / 2` promoted both operands to float and lowered to a
    // float `BinOp::Div`, which double-rounds an int past 2**53 and raises
    // `OverflowError` on an int past `f64`'s range that CPython divides fine.
    let source = py!(r"
def half(n: int) -> float:
    return n / 2

def shifted(n: int) -> float:
    return n + 0.5

def doubled(n: int) -> int:
    return n * 2
");
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;
    let float_ty = ctx.krate.types.intern(Type::Float);
    let int_ty = ctx.krate.types.intern(Type::PyInt);
    let mut float_ops = 0_usize;
    for candidate in &ctx.krate.bodies {
        for expr in &candidate.exprs {
            if let ExprKind::BinOp { op, lhs, rhs } = &expr.kind {
                let operand_ty = |id: &smelt_hir::ExprId| {
                    candidate.exprs.get(id.0 as usize).map(|operand| operand.ty)
                };
                match op {
                    BinOp::Div | BinOp::Add => {
                        ensure_eq(&expr.ty, &float_ty, "promoted result")?;
                        ensure(
                            operand_ty(lhs) == Some(float_ty) && operand_ty(rhs) == Some(float_ty),
                            "both operands are floats",
                        )?;
                        float_ops += 1_usize;
                    }
                    BinOp::Mul => ensure_eq(&expr.ty, &int_ty, "int * int stays int")?,
                    _ => {}
                }
            }
        }
    }
    ensure_eq(&float_ops, &1, "the mixed addition")?;
    let true_divisions = ctx
        .krate
        .bodies
        .iter()
        .flat_map(|candidate| candidate.exprs.iter())
        .filter(|expr| {
            matches!(
                expr.kind,
                ExprKind::PyNumericCall {
                    op: smelt_hir::PyNumericOp::TrueDiv,
                    ..
                }
            ) && expr.ty == float_ty
        })
        .count();
    ensure_eq(&true_divisions, &1, "the int / int true division")
}

#[test]
fn fstring_number_interpolation_uses_str() -> TestResult {
    // `f"{x}"` is `format(x, "")`, i.e. `str(x)` for numbers and bools.
    let source = py!(r#"
def show(x: float, n: int) -> str:
    return f"{x} and {n}"
"#);
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;
    let casts = all_exprs(&ctx)
        .filter(|expr| {
            matches!(
                expr.kind,
                ExprKind::PrimitiveCast {
                    op: PrimitiveCastOp::ToString,
                    ..
                }
            )
        })
        .count();
    ensure_eq(&casts, &2, "each number interpolation is a str() cast")
}
