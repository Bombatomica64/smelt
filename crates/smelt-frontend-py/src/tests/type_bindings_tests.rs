//! What a call of a generic function binds its type parameters to
//! (`lowering/type_bindings.rs`), without `ty`'s own check in front.
use super::*;

/// The declarations every call below uses.
const DECLARATIONS: &str = py!(r#"
from typing import Callable, TypeVar, Union

T = TypeVar("T")
U = TypeVar("U")
Pred = Callable[[T], bool]
Maybe = Union[T, None]

class Animal:
    def name(self) -> str:
        return "animal"

class Dog(Animal):
    def name(self) -> str:
        return "dog"

def positive(n: int) -> bool:
    return n > 0

def short(text: str) -> bool:
    return len(text) < 3

def same(value: T) -> T:
    return value

def check(value: T, pred: Callable[[T], bool]) -> bool:
    return pred(value)

def apply(function: Callable[[T], U], value: T) -> U:
    return function(value)

def pair(left: T, right: T) -> list[T]:
    return [left, right]

def counted() -> tuple[int, str]:
    return (1, "x")

def maybe_counted() -> tuple[int, str] | None:
    return (1, "x")

def weigh(entry: tuple[float, int]) -> float:
    return entry[0]

def weigh_maybe(entry: tuple[float, int] | None) -> bool:
    return entry is None

"#);

/// Lowers `call` after the declarations, and answers the types of its
/// arguments and of its result.
fn call_types(call: &str) -> Result<(Vec<Type>, Type), String> {
    let source =
        format!("{DECLARATIONS}\ndef run(maybe: int | None) -> None:\n    result = {call}\n");
    let mut ctx = HirCtx::new();
    lower_module(&source, &mut ctx)?;
    let body_id = ctx
        .krate
        .items
        .iter()
        .find_map(|item| match item {
            Item::Function(function) if symbol(&ctx, function.name).ok() == Some("run") => {
                function.body
            }
            _ => None,
        })
        .ok_or("expected the body of `run`")?;
    let body = body(&ctx, body_id)?;
    let type_of = |expr: smelt_hir::ExprId| -> Result<Type, String> {
        let index = usize::try_from(expr.0).map_err(|error| error.to_string())?;
        let ty = body.exprs.get(index).ok_or("expected an expression")?.ty;
        ctx.krate
            .types
            .get(ty)
            .cloned()
            .ok_or_else(|| "expected a type".to_owned())
    };
    let (args, result) = body
        .exprs
        .iter()
        .rev()
        .find_map(|expr| match &expr.kind {
            ExprKind::Call { args, .. } => Some((args.clone(), expr.ty)),
            _ => None,
        })
        .ok_or("expected a call")?;
    let arg_types = args
        .into_iter()
        .map(type_of)
        .collect::<Result<Vec<_>, _>>()?;
    let result_ty = ctx
        .krate
        .types
        .get(result)
        .cloned()
        .ok_or("expected a result type")?;
    Ok((arg_types, result_ty))
}

/// A generic callback is instantiated at what it receives, whichever argument
/// comes first, and its result binds the callee's other parameter.
#[test]
fn generic_callback_takes_the_types_it_receives() -> TestResult {
    let (args, result) = call_types("apply(same, 2)")?;
    ensure_eq(&result, &Type::PyInt, "the result of `apply(same, 2)`")?;
    ensure(
        matches!(args.first(), Some(Type::Function(function)) if function.params == [function.return_ty]),
        format!("`same` is passed as one type to itself: {args:?}"),
    )
}

/// Arguments of a base class and of a class extending it, or of `int` and
/// `int | None`, bind `T` to the wider one in either order, and each argument
/// enters the call at that type.
#[test]
fn arguments_meet_at_the_type_accepting_both() -> TestResult {
    for call in [
        "pair(Dog(), Animal())",
        "pair(Animal(), Dog())",
        "pair(1, maybe)",
        "pair(maybe, 1)",
    ] {
        let (args, _) = call_types(call)?;
        ensure(
            matches!(args.as_slice(), [left, right] if left == right),
            format!("`{call}` passes both arguments at one type: {args:?}"),
        )?;
    }
    Ok(())
}

/// Arguments no one type of theirs accepts bind `T` to the union of their
/// types, and each enters the call at it; `None` makes that type optional.
#[test]
fn arguments_with_no_common_type_join() -> TestResult {
    for (call, optional) in [
        ("pair(1, \"x\")", false),
        ("pair(1, 2.5)", false),
        ("pair([1], [\"x\"])", false),
        ("pair(maybe, \"x\")", true),
    ] {
        let (args, _) = call_types(call)?;
        ensure(
            matches!(args.as_slice(), [left, right] if left == right
                && matches!(left, Type::Optional(..)) == optional
                && matches!(left, Type::Optional(..) | Type::Union(_))),
            format!("`{call}` passes both arguments at their union: {args:?}"),
        )?;
    }
    Ok(())
}

/// A lambda is typed by the call it is passed to, whichever argument comes
/// first, and its result binds the callee's other parameter.
#[test]
fn lambda_takes_the_types_it_receives() -> TestResult {
    let (args, result) = call_types("apply(lambda n: str(n), 2)")?;
    ensure_eq(&result, &Type::PyStr, "the result of the lambda's call")?;
    ensure(
        matches!(args.first(), Some(Type::Function(function)) if function.params.len() == 1),
        format!("the lambda is passed as a function: {args:?}"),
    )
}

/// A disagreement is reported, not settled by the first argument.
#[test]
fn disagreeing_arguments_are_refused() -> TestResult {
    for call in [
        "check(2, short)",
        "check(\"a\", positive)",
        // The `int` goes where a `float` is declared; the `str` goes nowhere.
        "weigh(counted())",
        "weigh_maybe(counted())",
        "weigh_maybe(maybe_counted())",
        "check(2, lambda n: \"x\")",
    ] {
        let source = format!("{DECLARATIONS}\ndef run() -> None:\n    result = {call}\n");
        let mut ctx = HirCtx::new();
        let errors = lower_errors(&source, &mut ctx)?;
        ensure(
            first_error(&errors)?
                .message
                .contains("argument type does not match parameter"),
            format!("`{call}` must be refused for its argument type: {errors:?}"),
        )?;
    }
    Ok(())
}

/// An alias used without arguments leaves its parameter unknown: it does not
/// become the parameter of the same name of the function it annotates.
#[test]
fn bare_alias_does_not_capture_the_functions_parameter() -> TestResult {
    let source =
        format!("{DECLARATIONS}\ndef bare(value: T, other: Maybe) -> T:\n    return value\n");
    let mut ctx = HirCtx::new();
    lower_module(&source, &mut ctx)?;
    let params = ctx
        .krate
        .items
        .iter()
        .find_map(|item| match item {
            Item::Function(function) if symbol(&ctx, function.name).ok() == Some("bare") => {
                Some(function.params.clone())
            }
            _ => None,
        })
        .ok_or("expected `bare`")?;
    let [value, other] = params.as_slice() else {
        return Err("expected two parameters".to_owned());
    };
    ensure(
        matches!(ctx.krate.types.get(value.ty), Some(Type::TypeParam { .. }))
            && matches!(ctx.krate.types.get(other.ty), Some(Type::Optional(inner, _)) if *inner != value.ty),
        "the alias's `T` is not the function's",
    )
}

/// The first diagnostic of a function giving its parameter, of type `given`, to
/// one declared to take `taken`, or `None` where that is accepted.
fn refusal_of_argument(given: &str, taken: &str) -> Result<Option<String>, String> {
    let source = format!(
        "def show(x: {taken}) -> None:\n    print(x)\n\ndef run(v: {given}) -> None:\n    show(v)\n"
    );
    let mut ctx = HirCtx::new();
    if lower_module(&source, &mut ctx).is_ok() {
        return Ok(None);
    }
    let errors = lower_errors(&source, &mut HirCtx::new())?;
    Ok(Some(first_error(&errors)?.message.clone()))
}

/// A union goes into a union arm by arm: an `int` or a `bool` where `float` is
/// declared, any other arm where it is declared itself.
#[test]
fn a_union_argument_is_taken_arm_by_arm() -> TestResult {
    for (given, taken) in [
        ("int | str", "float | str"),
        ("bool | str", "float | str"),
        ("bool | str", "int | str"),
        ("int | str | None", "float | str | None"),
        ("int | str", "float | str | None"),
    ] {
        ensure_eq(
            &refusal_of_argument(given, taken)?,
            &None,
            &format!("`{given}` given as `{taken}`"),
        )?;
    }
    for (given, taken) in [
        ("int | bytes", "float | str"),
        ("int | list[int]", "float | str"),
        ("float | str", "int | str"),
    ] {
        ensure(
            refusal_of_argument(given, taken)?.is_some(),
            format!("`{given}` given as `{taken}` is refused"),
        )?;
    }
    Ok(())
}
