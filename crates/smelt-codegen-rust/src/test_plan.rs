//! The test runner of each generated module that holds tests.
//!
//! A test file's tests run in ONE module instance, in source order, with each
//! `describe` scope's `beforeAll`/`afterAll` run once (vitest's file model,
//! [`smelt_hir::TestPlan`]). libtest instead runs every `#[test]` on a thread
//! of its own, and module state is thread-local, so a test function is not a
//! libtest test here. Each module that holds tests gets:
//!
//! * a `SmeltTestPlan` static naming its module body, its scopes with their
//!   hooks, and its tests in source order, each as a step the runtime calls
//!   (`smelt-runtime`'s `test_runner.rs`, which runs the plan once, on one
//!   worker thread, when libtest asks for the first of its tests);
//! * one `#[test]` stub per test, named as the test function is, which
//!   reports the outcome the run recorded for that test.
//!
//! The test function itself keeps its body under [`test_body_name`].
//!
//! A test function no frontend plan lists (Python's `def test_...`) joins its
//! module's plan in the file scope, in function order: pytest also imports a
//! test module once and runs its tests in definition order.
#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-visible items are shared with the crate builder and the demand scan"
)]

use std::collections::HashMap;
use std::fmt::Write as _;

use smelt_hir::BodyId;
use smelt_mir::{FuncId, HirOrigin, Mir, MirFunction};

use crate::emitter::EmitContext;
use crate::error::EmitError;

/// The Rust name a test function's body is emitted under, so the `#[test]`
/// stub can carry the test's own name.
pub(crate) fn test_body_name(test_name: &str) -> String {
    format!("smelt_test_body_{test_name}")
}

/// Whether `function` is a step a test plan calls besides the tests: a scope
/// hook, a scope's collection step, a test module's body or the body of a
/// module it imports.
pub(crate) fn is_plan_step(mir: &Mir, function: &MirFunction) -> bool {
    let HirOrigin::Body(body) = function.origin else {
        return false;
    };
    mir.test_plans.iter().any(|plan| {
        plan.module_body == Some(body)
            || plan.import_bodies.contains(&body)
            || plan.scopes.iter().any(|scope| {
                scope.collect == Some(body)
                    || scope.before_all.contains(&body)
                    || scope.after_all.contains(&body)
                    || scope.after_each.contains(&body)
            })
    })
}

/// The module a free function is emitted into: `None` for the crate root.
pub(crate) type Home = Option<String>;

/// One module's runner while it is assembled.
#[derive(Default)]
struct Runner {
    /// The module body steps, then the scopes' collection steps, run once
    /// before the first test.
    setup: Vec<String>,
    /// The scopes; 0 is the file.
    scopes: Vec<ScopeText>,
    /// `(stub name, scope, step)` per test, in source order.
    tests: Vec<(String, usize, String)>,
}

/// One scope of a [`Runner`], as step texts.
#[derive(Default)]
struct ScopeText {
    /// The enclosing scope (0 is the file, its own parent).
    parent: usize,
    /// `beforeAll` steps.
    before_all: Vec<String>,
    /// `afterAll` steps.
    after_all: Vec<String>,
    /// `afterEach` steps the runner calls after each test of the scope.
    after_each: Vec<String>,
}

/// The runner text of every module that holds tests, by home, in a stable
/// order (the order the homes' first tests appear in `mir.functions`).
///
/// `homes` maps each emitted free function to the module it was emitted into.
pub(crate) fn emit_test_runners(
    mir: &Mir,
    context: &EmitContext,
    homes: &HashMap<FuncId, Home>,
) -> Result<Vec<(Home, String)>, EmitError> {
    let by_body = functions_by_body(mir);
    let mut order: Vec<Home> = Vec::new();
    let mut runners: HashMap<Home, Runner> = HashMap::new();
    let mut planned: Vec<FuncId> = Vec::new();
    for plan in &mir.test_plans {
        let tests = plan
            .tests
            .iter()
            .filter_map(|test| Some((by_body.get(&test.body).copied()?, test.scope)))
            .collect::<Vec<_>>();
        let Some(home) = tests
            .first()
            .and_then(|(function, _)| homes.get(&function.id))
            .cloned()
        else {
            continue;
        };
        if !runners.contains_key(&home) {
            order.push(home.clone());
        }
        let runner = runners.entry(home.clone()).or_default();
        if runner.scopes.is_empty() {
            runner.scopes.push(ScopeText::default());
        }
        // A second plan in one module (not produced today) nests under the
        // file scope rather than sharing the first plan's scope numbers.
        let offset = runner.scopes.len().saturating_sub(1);
        let scope_index = |scope_id: u32| -> usize {
            let scope = usize::try_from(scope_id).unwrap_or(0);
            if scope == 0 {
                0
            } else {
                scope.saturating_add(offset)
            }
        };
        for function in import_steps(plan, &by_body) {
            runner
                .setup
                .push(step_text(mir, context, function, homes, &home)?);
        }
        if let Some(body) = plan.module_body
            && let Some(function) = by_body.get(&body)
            && !function.is_idle_module_body()
        {
            runner
                .setup
                .push(step_text(mir, context, function, homes, &home)?);
        }
        // Then the `describe` bodies, as vitest collects them after importing
        // the file: in scope order, each body before the scopes it nests.
        for scope in &plan.scopes {
            if let Some(function) = scope.collect.and_then(|body| by_body.get(&body)) {
                runner
                    .setup
                    .push(step_text(mir, context, function, homes, &home)?);
            }
        }
        for (index, scope) in plan.scopes.iter().enumerate() {
            let hooks = |bodies: &[BodyId]| -> Result<Vec<String>, EmitError> {
                bodies
                    .iter()
                    .filter_map(|body| by_body.get(body))
                    .map(|function| step_text(mir, context, function, homes, &home))
                    .collect()
            };
            let entry = ScopeText {
                parent: scope_index(scope.parent),
                before_all: hooks(&scope.before_all)?,
                after_all: hooks(&scope.after_all)?,
                after_each: hooks(&scope.after_each)?,
            };
            if index == 0 {
                if let Some(root) = runner.scopes.first_mut() {
                    root.before_all.extend(entry.before_all);
                    root.after_all.extend(entry.after_all);
                    root.after_each.extend(entry.after_each);
                }
            } else {
                runner.scopes.push(entry);
            }
        }
        for (function, scope) in tests {
            planned.push(function.id);
            runner.tests.push((
                rust_name(context, function)?,
                scope_index(scope),
                step_text(mir, context, function, homes, &home)?,
            ));
        }
    }
    for function in mir.functions.iter().filter(|function| function.is_test) {
        if planned.contains(&function.id) {
            continue;
        }
        let Some(home) = homes.get(&function.id).cloned() else {
            continue;
        };
        if !runners.contains_key(&home) {
            order.push(home.clone());
        }
        let runner = runners.entry(home.clone()).or_default();
        if runner.scopes.is_empty() {
            runner.scopes.push(ScopeText::default());
        }
        runner.tests.push((
            rust_name(context, function)?,
            0,
            step_text(mir, context, function, homes, &home)?,
        ));
    }
    order
        .into_iter()
        .filter_map(|home| {
            let runner = runners.remove(&home)?;
            Some(Ok((home, runner_text(&runner))))
        })
        .collect()
}

/// The functions running the bodies of the modules `plan`'s file imports, in
/// the order they evaluate. The entry module's body is a step like any other:
/// its step runs [`ENTRY_BODY_NAME`], the body without `main`'s start-up calls,
/// so each body runs once, in the file's own order. A body that does nothing is
/// no step.
fn import_steps<'mir>(
    plan: &smelt_hir::TestPlan,
    by_body: &HashMap<BodyId, &'mir MirFunction>,
) -> Vec<&'mir MirFunction> {
    plan.import_bodies
        .iter()
        .filter_map(|body| by_body.get(body).copied())
        .filter(|function| !function.is_idle_module_body())
        .collect()
}

/// The name of the entry module's own body, without the start-up calls `main`
/// makes first: what a test plan runs when it evaluates the entry module.
pub(crate) const ENTRY_BODY_NAME: &str = "smelt_entry_body";

/// Whether a test plan runs `function`'s body as a step of its own, as its
/// file's body or the body of a module the file imports. A body that does
/// nothing is no step.
pub(crate) fn plan_runs_body(mir: &Mir, function: &MirFunction) -> bool {
    let HirOrigin::Body(body) = function.origin else {
        return false;
    };
    if function.is_idle_module_body() {
        return false;
    }
    mir.test_plans
        .iter()
        .any(|plan| plan.module_body == Some(body) || plan.import_bodies.contains(&body))
}

/// Every free function by the HIR body it was lowered from.
fn functions_by_body(mir: &Mir) -> HashMap<BodyId, &MirFunction> {
    let mut by_body = HashMap::new();
    for function in &mir.functions {
        if let HirOrigin::Body(body) = function.origin {
            by_body.entry(body).or_insert(function);
        }
    }
    by_body
}

/// The planned Rust name of a free function.
fn rust_name(context: &EmitContext, function: &MirFunction) -> Result<String, EmitError> {
    context
        .names()
        .function(function.id)
        .map(|name| name.as_str().to_owned())
        .ok_or_else(|| EmitError::new("test plan step has no planned Rust name"))
}

/// The `SmeltTestStep` that calls `function` from a runner emitted in
/// `runner_home`.
///
/// A step is a non-capturing closure coerced to a function pointer, so the
/// plan is a `static`. The function's own return value (`()` or a `Result`
/// carrying a throw) becomes the step's result through `SmeltTestReturn`.
fn step_text(
    mir: &Mir,
    context: &EmitContext,
    function: &MirFunction,
    homes: &HashMap<FuncId, Home>,
    runner_home: &Home,
) -> Result<String, EmitError> {
    let planned = rust_name(context, function)?;
    let entry = is_emitted_main(context, function);
    let name = if function.is_test {
        test_body_name(&planned)
    } else if entry {
        ENTRY_BODY_NAME.to_owned()
    } else {
        planned
    };
    // A function of another module (the crate's `main`, the module body of a
    // program whose entry is the test file) is reached through the crate
    // root, which defines or re-exports every free function.
    // Named through its own module when it has one: through the root's glob
    // re-export, a body named like a root item (the tuple struct of a class)
    // would resolve to that item instead (`crate::startup`).
    let path = match homes.get(&function.id) {
        Some(home) if home == runner_home => name,
        Some(Some(module)) => format!(
            "crate::{}::{name}",
            crate::module_map::generated_source_module_ident(module)
        ),
        _ => format!("crate::{name}"),
    };
    // The entry's body is its own function beside `main` (`FunctionEmitter`'s
    // `main` emission), async when the module body is.
    let emitted_async = function.is_async;
    // A module code can ask for is evaluated once, by whoever asks first.
    let startup = context.startup();
    if let Some(state) = startup.state_path_of(function.id) {
        if !crate::startup::waits(mir, startup, &state) {
            return Ok(format!(
                "SmeltTestStep::Blocking(|| SmeltTestReturn::into_test_result(SmeltModule::evaluate(&{state}).map(|_| ())))"
            ));
        }
        return Ok(format!(
            "SmeltTestStep::Async(|| -> SmeltTestFuture {{ Box::pin(async {{ SmeltTestReturn::into_test_result(SmeltModule::settle(&{state}).await) }}) }})"
        ));
    }
    Ok(if emitted_async {
        format!(
            "SmeltTestStep::Async(|| -> SmeltTestFuture {{ Box::pin(async {{ SmeltTestReturn::into_test_result({path}().await) }}) }})"
        )
    } else {
        format!("SmeltTestStep::Blocking(|| SmeltTestReturn::into_test_result({path}()))")
    })
}

/// Whether `function` is emitted as the crate's synchronous `fn main`.
fn is_emitted_main(context: &EmitContext, function: &MirFunction) -> bool {
    !function.is_test
        && function.return_ty == context.none_ty
        && rust_name(context, function).is_ok_and(|name| name == "main")
}

/// The plan static and the `#[test]` stubs of one module.
fn runner_text(runner: &Runner) -> String {
    let steps = |steps: &[String]| format!("&[{}]", steps.join(", "));
    let mut out = String::new();
    out.push_str("\n/// This module's tests, as one vitest file runs them (`SmeltTestPlan`).\n");
    out.push_str("static SMELT_TEST_PLAN: SmeltTestPlan = SmeltTestPlan {\n");
    out.push_str("    module_path: module_path!(),\n");
    let _ = writeln!(out, "    setup: {},", steps(&runner.setup));
    out.push_str("    scopes: &[\n");
    for scope in &runner.scopes {
        let _ = writeln!(
            out,
            "        SmeltTestScope {{ parent: {}, before_all: {}, after_all: {}, after_each: {} }},",
            scope.parent,
            steps(&scope.before_all),
            steps(&scope.after_all),
            steps(&scope.after_each)
        );
    }
    out.push_str("    ],\n    tests: &[\n");
    for (name, scope, step) in &runner.tests {
        let _ = writeln!(
            out,
            "        SmeltTestCase {{ name: \"{name}\", scope: {scope}, step: {step} }},"
        );
    }
    out.push_str("    ],\n    outcomes: ::std::sync::OnceLock::new(),\n};\n");
    for (index, (name, _, _)) in runner.tests.iter().enumerate() {
        let _ = write!(
            out,
            "\n#[test]\nfn {name}() {{\n    smelt_test_report(&SMELT_TEST_PLAN, {index});\n}}\n"
        );
    }
    out
}
