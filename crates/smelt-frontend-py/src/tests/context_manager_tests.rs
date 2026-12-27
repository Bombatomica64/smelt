//! `with` (`lowering/context_managers.rs`) and `__context__`
//! (`lowering/exception_context.rs`): the shape of the block, and what is
//! refused.

use super::*;
use smelt_hir::Stmt as HirStmt;

/// A manager whose `__exit__` is declared to answer `exit_answers`, then `body`.
fn managed_program(exit_answers: &str, body: &str) -> String {
    let answer = if exit_answers == "None" {
        "None"
    } else {
        "True"
    };
    format!(
        "class CM:\n    def __enter__(self) -> int:\n        return 1\n    def __exit__(self, kind: object, value: object, tb: object) -> {exit_answers}:\n        return {answer}\n\n{body}"
    )
}

/// The statements of every block of the lowered program.
fn statements(source: &str) -> Result<Vec<HirStmt>, String> {
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;
    let bodies = ctx.krate.bodies.iter();
    Ok(bodies.flat_map(|body| body.stmts.iter().cloned()).collect())
}

/// How many statements of `found` satisfy `is_one`.
fn count(found: &[HirStmt], is_one: impl Fn(&HirStmt) -> bool) -> usize {
    found.iter().filter(|stmt| is_one(stmt)).count()
}

/// The error lowering `source` gives.
fn refusal(source: &str) -> Result<String, String> {
    let mut ctx = HirCtx::new();
    match lower_module(source, &mut ctx) {
        Ok(_) => Err("the program should be refused".to_owned()),
        Err(error) => Ok(error),
    }
}

#[test]
fn each_manager_is_one_managed_block() -> TestResult {
    let source = managed_program(
        "None",
        "def run() -> None:\n    with CM() as a, CM() as b:\n        print(a, b)\n",
    );
    let found = statements(&source)?;
    ensure(
        count(&found, |stmt| matches!(stmt, HirStmt::Managed { .. })) == 2,
        "two managers should be two managed blocks",
    )
}

#[test]
fn an_exit_that_answers_none_is_not_tested() -> TestResult {
    let block = "def run() -> None:\n    with CM():\n        print(1)\n";
    let tests = |answers| -> Result<usize, String> {
        Ok(count(
            &statements(&managed_program(answers, block))?,
            |stmt| matches!(stmt, HirStmt::If { .. }),
        ))
    };
    ensure(
        tests("None")? == 0,
        "the answer `None` never ends an exception",
    )?;
    ensure(tests("bool")? == 1, "a `bool` answer should be tested")
}

#[test]
fn a_task_is_refused_where_contexts_are_read() -> TestResult {
    let program = |call: &str| {
        format!(
            "import asyncio\n\nasync def child() -> None:\n    await asyncio.sleep(0)\n\nasync def main() -> None:\n    {call}\n    try:\n        await child()\n    except ValueError as e:\n        print(e.__context__)\n\nasyncio.run(main())\n"
        )
    };
    statements(&program("await child()"))?;
    for call in ["await asyncio.create_task(child())", "kept = child()"] {
        let refused = refusal(&program(call))?;
        ensure(
            refused.contains("must await a coroutine where it calls it"),
            format!("unexpected refusal: {refused}"),
        )?;
    }
    Ok(())
}

#[test]
fn equality_of_builtin_exceptions_with_a_written_eq_is_refused() -> TestResult {
    for (one, compared) in [
        ("Exception", "a == b"),
        ("Odd", "a == b"),
        ("Odd", "b != a"),
        ("Odd | None", "a == b"),
        ("Odd", "a in [b]"),
    ] {
        let source = format!(
            "class Odd(Exception):\n    def __eq__(self, other: object) -> bool:\n        return True\n\ndef same(a: {one}, b: Exception) -> bool:\n    return {compared}\n"
        );
        let refused = refusal(&source)?;
        ensure(
            refused.contains("cannot run the `__eq__` that 'Odd' answers with"),
            format!("unexpected refusal of {compared} at {one}: {refused}"),
        )?;
    }
    Ok(())
}
