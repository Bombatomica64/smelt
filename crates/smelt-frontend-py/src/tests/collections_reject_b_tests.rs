//! Rejected dict, builtin and slice forms and string replace/predicate/join lowering tests.
use super::*;

#[test]
fn unsupported_dict_get_forms_reject() -> TestResult {
    let mut ctx = HirCtx::new();
    let wrong_default = lower_errors(
        py!(r#"
mapping: dict[str, int] = {"a": 1}
value: int = mapping.get("a", "fallback")
"#),
        &mut ctx,
    )?;
    ensure(
        first_error(&wrong_default)?.message.contains("value type"),
        "expected dict get default diagnostic",
    )?;

    let mut ctx = HirCtx::new();
    let wrong_arity = lower_errors(
        py!(r#"
mapping: dict[str, int] = {"a": 1}
value: int | None = mapping.get()
"#),
        &mut ctx,
    )?;
    ensure(
        first_error(&wrong_arity)?
            .message
            .contains("key and optional default"),
        "expected dict get arity diagnostic",
    )
}

#[test]
fn unsupported_dict_setdefault_forms_reject() -> TestResult {
    let mut ctx = HirCtx::new();
    let wrong_key = lower_errors(
        py!(r#"
mapping: dict[str, int] = {"a": 1}
value: int = mapping.setdefault(1, 2)
"#),
        &mut ctx,
    )?;
    ensure(
        first_error(&wrong_key)?.message.contains("key type"),
        "expected dict setdefault key diagnostic",
    )?;

    let mut ctx = HirCtx::new();
    let wrong_default = lower_errors(
        py!(r#"
mapping: dict[str, int] = {"a": 1}
value: int = mapping.setdefault("b", "fallback")
"#),
        &mut ctx,
    )?;
    ensure(
        first_error(&wrong_default)?.message.contains("value type"),
        "expected dict setdefault default diagnostic",
    )?;

    let mut ctx = HirCtx::new();
    let wrong_arity = lower_errors(
        py!(r#"
mapping: dict[str, int] = {"a": 1}
value: int = mapping.setdefault("b")
"#),
        &mut ctx,
    )?;
    ensure(
        first_error(&wrong_arity)?
            .message
            .contains("key and default"),
        "expected dict setdefault arity diagnostic",
    )
}

/// Corrected expectation: the arity diagnostic used to say `sum()` takes
/// "exactly one list"; `sum(values, start)` is supported now, so it names
/// the optional start. A call with no argument is still refused.
#[test]
fn unsupported_builtin_sum_forms_reject() -> TestResult {
    let mut ctx = HirCtx::new();
    let wrong_arity = lower_errors(
        py!(r"
total: int = sum()
"),
        &mut ctx,
    )?;
    ensure(
        first_error(&wrong_arity)?
            .message
            .contains("one list argument and an optional start"),
        "expected sum arity diagnostic",
    )?;

    let mut ctx = HirCtx::new();
    let non_numeric = lower_errors(
        py!(r#"
values: list[str] = ["a", "b"]
total: str = sum(values)
"#),
        &mut ctx,
    )?;
    ensure(
        first_error(&non_numeric)?
            .message
            .contains("int or float list"),
        "expected sum type diagnostic",
    )
}

#[test]
fn unsupported_builtin_all_any_forms_reject() -> TestResult {
    let mut ctx = HirCtx::new();
    let wrong_arity = lower_errors(
        py!(r"
result: bool = all()
"),
        &mut ctx,
    )?;
    ensure(
        first_error(&wrong_arity)?
            .message
            .contains("exactly one bool list"),
        "expected all arity diagnostic",
    )?;

    let mut ctx = HirCtx::new();
    let non_bool = lower_errors(
        py!(r"
result: bool = any(3)
"),
        &mut ctx,
    )?;
    ensure(
        first_error(&non_bool)?.message.contains("bool list"),
        "expected any type diagnostic",
    )
}

#[test]
fn unsupported_builtin_sorted_forms_reject() -> TestResult {
    let mut ctx = HirCtx::new();
    let wrong_arity = lower_errors(
        py!(r"
values: list[int] = [1, 2]
ordered: list[int] = sorted(values, values)
"),
        &mut ctx,
    )?;
    ensure(
        first_error(&wrong_arity)?
            .message
            .contains("exactly one list"),
        "expected sorted arity diagnostic",
    )?;

    // Corrected expectation: a list of lists sorts now, as `CPython` sorts it.
    let mut ctx = HirCtx::new();
    let non_sortable = lower_errors(
        py!(r"
class Thing:
    pass

values: list[Thing] = [Thing(), Thing()]
ordered: list[Thing] = sorted(values)
"),
        &mut ctx,
    )?;
    ensure(
        first_error(&non_sortable)?
            .message
            .contains("sortable list"),
        "expected sorted type diagnostic",
    )?;

    let mut ctx = HirCtx::new();
    let non_literal_reverse = lower_errors(
        py!(r"
flag: bool = True
values: list[int] = [1, 2]
ordered: list[int] = sorted(values, reverse=flag)
"),
        &mut ctx,
    )?;
    ensure(
        first_error(&non_literal_reverse)?
            .message
            .contains("reverse must be a boolean literal"),
        "expected sorted non-literal reverse diagnostic",
    )
}

#[test]
fn unsupported_dict_pop_forms_reject() -> TestResult {
    let mut ctx = HirCtx::new();
    let missing_key = lower_errors(
        py!(r#"
mapping: dict[str, int] = {"a": 1}
value: int = mapping.pop()
"#),
        &mut ctx,
    )?;
    ensure(
        first_error(&missing_key)?
            .message
            .contains("key and optional default"),
        "expected missing key diagnostic",
    )?;

    let mut ctx = HirCtx::new();
    let wrong_default = lower_errors(
        py!(r#"
mapping: dict[str, int] = {"a": 1}
value: int = mapping.pop("a", "x")
"#),
        &mut ctx,
    )?;
    ensure(
        first_error(&wrong_default)?.message.contains("value type"),
        "expected wrong default diagnostic",
    )
}

/// `update` refuses a second positional argument, which raises `TypeError` in
/// `CPython`.
///
/// Corrected requirement: this test also required the refusal of `d.update()`
/// and of a dictionary of another value type. `CPython` accepts both: the first
/// changes nothing, the second stores the values as they are
/// (`dict_updates_that_cpython_accepts`).
#[test]
fn unsupported_dict_update_forms_reject() -> TestResult {
    let mut ctx = HirCtx::new();
    let errors = lower_errors(
        py!(r#"
left: dict[str, int] = {"a": 1}
left.update({"b": 2}, {"c": 3})
"#),
        &mut ctx,
    )?;
    ensure(
        first_error(&errors)?
            .message
            .contains("at most one positional argument"),
        "expected dict update arity diagnostic",
    )
}

/// Corrected requirement: a key of another type than the dictionary's is no key of
/// it, which `CPython` answers when it runs (`None`, a `KeyError`), so the lookup
/// is lowered; it was refused.
#[test]
fn a_key_of_another_type_is_looked_up() -> TestResult {
    for call in [
        "mapping.get(1)",
        "mapping.get(1, 5)",
        "mapping.pop(1)",
        "mapping.pop(1, 5)",
    ] {
        let mut ctx = HirCtx::new();
        let source = format!("mapping: dict[str, int] = {{\"a\": 1}}\nprint({call})\n");
        ensure(
            lower_module(&source, &mut ctx).is_ok(),
            format!("{call}: a key of another type is only missing"),
        )?;
    }
    Ok(())
}

/// A dictionary whose entries the receiver's type does not take goes in as it
/// is, through the call that the value answers when it runs, never converted.
#[test]
fn dict_updates_that_cpython_accepts() -> TestResult {
    for (update, is_dynamic) in [("left.update()", false), ("left.update(right)", true)] {
        let mut ctx = HirCtx::new();
        let source = format!(
            "left: dict[str, int] = {{\"a\": 1}}\nright: dict[str, str] = {{\"b\": \"x\"}}\n{update}\n"
        );
        let module_id = lower_module(&source, &mut ctx)?;
        let code = module_code(&ctx, module(&ctx, module_id)?)?;
        ensure(
            code.exprs()
                .any(|expr| matches!(expr.kind, ExprKind::PyValueMethod { .. }))
                == is_dynamic,
            format!("{update}: only an entry of another type needs the run-time call"),
        )?;
    }
    Ok(())
}

#[test]
fn unsupported_dict_copy_forms_reject() -> TestResult {
    let mut ctx = HirCtx::new();
    let errors = lower_errors(
        py!(r#"
mapping: dict[str, int] = {"a": 1}
copied: dict[str, int] = mapping.copy(1)
"#),
        &mut ctx,
    )?;
    ensure(
        first_error(&errors)?
            .message
            .contains("requires no arguments"),
        "expected dict copy arity diagnostic",
    )
}

#[test]
fn unsupported_slice_forms_reject() -> TestResult {
    let mut ctx = HirCtx::new();
    let step = lower_errors(
        py!(r"
values: tuple[int, int, int] = (1, 2, 3)
end: int = 2
bad: tuple[int, int] = values[0:end:1]
"),
        &mut ctx,
    )?;
    // Corrected expectation: a tuple takes a step too (`type_var_tuple_functions`
    // parity fixture). Its type is computed from static bounds, so one that is
    // only known when it runs is still a named deferral.
    let error = first_error(&step)?;
    ensure(
        error.message.contains("tuple slice bounds must be static"),
        "expected tuple slice bound diagnostic",
    )
}

#[test]
fn string_replace_method_lowers() -> TestResult {
    let source = py!(r#"
word: str = "hello hello"
replaced: str = word.replace("hello", "hi")
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let code = module_code(&ctx, module)?;

    ensure(
        code.exprs().any(|expr| {
            matches!(
                expr.kind,
                ExprKind::StringReplace {
                    op: StringReplaceOp::All,
                    ..
                }
            )
        }),
        "expected string replace lowering",
    )?;
    Ok(())
}

#[test]
fn string_remove_affix_methods_lower() -> TestResult {
    let source = py!(r#"
word: str = "pre-value-suf"
without_prefix: str = word.removeprefix("pre-")
without_suffix: str = word.removesuffix("-suf")
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let code = module_code(&ctx, module)?;

    for expected in [StringAffixOp::StartsWith, StringAffixOp::EndsWith] {
        ensure(
            code.exprs().any(
                |expr| matches!(expr.kind, ExprKind::StringRemoveAffix { op, .. } if op == expected),
            ),
            "expected string remove-affix lowering",
        )?;
    }
    Ok(())
}

#[test]
fn string_predicate_methods_lower() -> TestResult {
    let source = py!(r#"
word: str = "abc123"
digits: bool = word.isdigit()
letters: bool = word.isalpha()
alnum: bool = word.isalnum()
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let code = module_code(&ctx, module)?;

    for expected in [
        StringPredicateOp::IsDigit,
        StringPredicateOp::IsAlpha,
        StringPredicateOp::IsAlnum,
    ] {
        ensure(
            code.exprs().any(
                |expr| matches!(expr.kind, ExprKind::StringPredicate { op, .. } if op == expected),
            ),
            "expected string predicate lowering",
        )?;
    }
    Ok(())
}

#[test]
fn string_join_method_lowers() -> TestResult {
    let source = py!(r#"
parts: list[str] = ["a", "b", "c"]
joined: str = "-".join(parts)
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let code = module_code(&ctx, module)?;

    ensure(
        code.exprs()
            .any(|expr| matches!(expr.kind, ExprKind::StringJoin { .. })),
        "expected string join lowering",
    )?;
    Ok(())
}
