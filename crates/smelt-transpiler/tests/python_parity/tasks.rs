//! `asyncio`: when a coroutine and a task run, what a timeout cancels, what
//! `gather` answers, and the exceptions each of them handles.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: a coroutine starts where it is awaited, a task
/// in the next turn of the loop, and awaiting one that ended takes no turn.
#[test]
fn a_task_runs_in_its_turn() -> TestResult {
    verified_program("tasks_take_turns").map(drop)
}

/// Behaviour, against `CPython`: tasks that wait for each other, gathers in a
/// gather, timers in the order they are due, and a second `asyncio.run`.
#[test]
fn tasks_that_work_together() -> TestResult {
    let program = verified_program("tasks_that_work_together")?;
    ensure(
        program.contains(
            "async fn fib(n: SmeltPyInt) -> Result<SmeltPyInt, Box<dyn std::error::Error>>",
        ),
        "a gathered coroutine should keep the types of its function",
    )
}

/// Behaviour, against `CPython`: `wait_for` raises a `CancelledError` where the
/// code waits, whose `except` and `finally` run before the `TimeoutError`; what
/// is left when `asyncio.run` ends is cancelled too.
#[test]
fn a_timeout_cancels() -> TestResult {
    verified_program("timeouts_cancel_what_they_wait_for").map(drop)
}

/// Behaviour, against `CPython`: `gather` answers in the order of its arguments,
/// a list or separate ones, and with `return_exceptions=True` has the exceptions
/// among the answers.
#[test]
fn a_gather_answers_in_order() -> TestResult {
    verified_program("gathered_answers").map(drop)
}

/// Behaviour, against `CPython`: a task handles exceptions of its own, a stored
/// coroutine those of the code that awaits it, and what either raises is raised
/// again there.
#[test]
fn contexts_of_tasks() -> TestResult {
    verified_program("exception_contexts_of_tasks").map(drop)
}

/// Behaviour, against `CPython`: with `asyncio.run` in a handler, what a task
/// raises itself has the exception handled there as context; awaiting the task
/// only adds what the code that waits is handling.
#[test]
fn contexts_around_the_loop() -> TestResult {
    verified_program("exception_contexts_around_the_loop").map(drop)
}

/// Behaviour, against `CPython`: a `CancelledError` goes through the coroutines
/// from the inside out, so one sees nothing of what those awaiting it handle
/// until it waits again; raising it again as it is leaves its context.
#[test]
fn contexts_of_cancelled_code() -> TestResult {
    verified_program("exception_contexts_of_cancelled_code").map(drop)
}
