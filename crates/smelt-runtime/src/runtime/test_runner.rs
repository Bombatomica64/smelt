// The generated test runner: vitest's file model over libtest.
//
// Vitest evaluates a test file once and runs its tests one after another in
// that single module instance, so a module binding one test writes is what the
// next test reads; a `beforeAll` runs once before the first test of its
// `describe`, an `afterAll` once after the last. libtest runs every `#[test]`
// on a thread of its own, in an order of its choosing, and module state lives
// in thread-locals (`crate::globals`), so a test per thread would see a fresh
// module every time.
//
// So each test module emits a `SmeltTestPlan` (`smelt-codegen-rust`'s
// `test_plan`), and its `#[test]`s are report stubs: the first one libtest
// starts runs the whole plan on ONE worker thread — the module body, then the
// tests in source order with their scopes' hooks — and every stub reports the
// outcome recorded for its test. A test failure is the test's own: the panic
// or thrown error is caught per step and re-raised by the test's stub, with
// the message the step produced.
//
// A filtered run (`cargo test name`, `--skip`, `--exact`) runs only the tests
// libtest selects, as `vitest -t name` runs only the matching tests of a
// file: the worker reads the same arguments libtest does. A stub whose test
// the worker did not select (an argument form the parse below does not know)
// runs its test alone in a fresh worker rather than failing.
//
// The worker inherits the output capture of the stub that started it, so the
// file's console output (and the panic lines of failing tests) appear under
// that test when libtest shows its output; each failing test's own stub
// panics with its message, which libtest shows under the failing test.
// @smelt:item SmeltTestPlan when test_runner
/// What one test step answers: a JavaScript throw travels the error channel.
type SmeltTestResult = Result<(), Box<dyn ::std::error::Error>>;
/// A started async test step.
type SmeltTestFuture = ::std::pin::Pin<Box<dyn ::std::future::Future<Output = SmeltTestResult>>>;
/// One step of a test file: its module body, a test, or a scope hook.
#[derive(Clone, Copy)]
enum SmeltTestStep { Blocking(fn() -> SmeltTestResult), Async(fn() -> SmeltTestFuture) }
/// One test, in source order.
struct SmeltTestCase { name: &'static str, scope: usize, step: SmeltTestStep }
/// One `describe` scope (0 is the file itself), its once-per-scope hooks and
/// the `afterEach` hooks the runner calls after each of its tests.
struct SmeltTestScope { parent: usize, before_all: &'static [SmeltTestStep], after_all: &'static [SmeltTestStep], after_each: &'static [SmeltTestStep] }
/// A test file's plan, and the outcomes of its one run.
struct SmeltTestPlan { module_path: &'static str, setup: &'static [SmeltTestStep], scopes: &'static [SmeltTestScope], tests: &'static [SmeltTestCase], outcomes: ::std::sync::OnceLock<Vec<SmeltTestOutcome>> }
/// What happened to one test of a run.
#[derive(Clone)]
enum SmeltTestOutcome { NotRun, Passed, Failed(String) }
/// A test or hook body's return value, as a step result.
trait SmeltTestReturn { fn into_test_result(self) -> SmeltTestResult; }
impl SmeltTestReturn for () { fn into_test_result(self) -> SmeltTestResult { Ok(()) } }
impl SmeltTestReturn for SmeltTestResult { fn into_test_result(self) -> SmeltTestResult { self } }

/// Report test `index` of `plan` to libtest: run the file on first use, then
/// fail exactly when the recorded outcome is a failure.
fn smelt_test_report(plan: &'static SmeltTestPlan, index: usize) {
    let outcomes = plan.outcomes.get_or_init(|| smelt_test_worker(plan, None));
    let outcome = match outcomes.get(index) {
        Some(SmeltTestOutcome::NotRun) | None => smelt_test_worker(plan, Some(index)).into_iter().nth(index).unwrap_or(SmeltTestOutcome::NotRun),
        Some(outcome) => outcome.clone(),
    };
    match outcome {
        SmeltTestOutcome::Failed(message) => panic!("{message}"),
        SmeltTestOutcome::NotRun => panic!("the test file's runner did not run this test"),
        SmeltTestOutcome::Passed => {}
    }
}

/// Run `plan` (or only test `only`) on a worker thread of its own, so the run
/// starts from fresh module state, and return every test's outcome.
fn smelt_test_worker(plan: &'static SmeltTestPlan, only: Option<usize>) -> Vec<SmeltTestOutcome> {
    let worker = ::std::thread::Builder::new().name(plan.module_path.to_owned()).spawn(move || {
        let selected: Vec<bool> = plan.tests.iter().enumerate().map(|(index, test)| only.map_or_else(|| smelt_test_selected(&smelt_test_full_name(plan.module_path, test.name)), |only| only == index)).collect();
        smelt_test_run_plan(plan, &selected)
    });
    match worker.map(::std::thread::JoinHandle::join) {
        Ok(Ok(outcomes)) => outcomes,
        Ok(Err(payload)) => vec![SmeltTestOutcome::Failed(format!("the test file's runner panicked: {}", smelt_test_panic_text(&*payload))); plan.tests.len()],
        Err(error) => vec![SmeltTestOutcome::Failed(format!("the test file's runner could not start: {error}")); plan.tests.len()],
    }
}

/// Run the plan on the current (fresh) thread: the module body, then each
/// `selected` test in source order, opening and closing `describe` scopes
/// around them so each scope's hooks run once.
fn smelt_test_run_plan(plan: &SmeltTestPlan, selected: &[bool]) -> Vec<SmeltTestOutcome> {
    let mut outcomes = vec![SmeltTestOutcome::NotRun; plan.tests.len()];
    if !selected.contains(&true) { return outcomes; }
    for step in plan.setup {
        if let Err(message) = smelt_test_run_step(*step) {
            for (outcome, chosen) in outcomes.iter_mut().zip(selected) { if *chosen { *outcome = SmeltTestOutcome::Failed(format!("evaluating the test file failed: {message}")); } }
            return outcomes;
        }
    }
    // The open scopes, outermost first: the scope, its `beforeAll` failure
    // (inherited by its tests and inner scopes), and its last test run.
    let mut open: Vec<(usize, Option<String>, Option<usize>)> = Vec::new();
    for (index, test) in plan.tests.iter().enumerate() {
        if !selected.get(index).copied().unwrap_or(false) { continue; }
        let chain = smelt_test_scope_chain(plan, test.scope);
        let kept = open.iter().zip(&chain).take_while(|(entry, scope)| entry.0 == **scope).count();
        smelt_test_close_scopes(plan, &mut open, kept, &mut outcomes);
        for &scope in chain.get(kept..).unwrap_or(&[]) {
            let inherited = open.last().and_then(|entry| entry.1.clone());
            let failure = inherited.or_else(|| plan.scopes.get(scope).and_then(|scope| scope.before_all.iter().find_map(|hook| smelt_test_run_step(*hook).err()).map(|message| format!("beforeAll hook failed: {message}"))));
            open.push((scope, failure, None));
        }
        let outcome = open.last().and_then(|entry| entry.1.clone()).map_or_else(|| smelt_test_run_with_cleanup(plan, &chain, test.step), SmeltTestOutcome::Failed);
        for entry in &mut open { entry.2 = Some(index); }
        if let Some(slot) = outcomes.get_mut(index) { *slot = outcome; }
    }
    smelt_test_close_scopes(plan, &mut open, 0, &mut outcomes);
    outcomes
}

/// Run one test, then the `afterEach` hooks of its scope `chain` — after a
/// failed test too: innermost scope first, each scope's last registered
/// first. The test's own failure wins over a hook's.
fn smelt_test_run_with_cleanup(plan: &SmeltTestPlan, chain: &[usize], step: SmeltTestStep) -> SmeltTestOutcome {
    let ran = smelt_test_run_step(step);
    let mut cleanup = None;
    for hook in chain.iter().rev().filter_map(|scope| plan.scopes.get(*scope)).flat_map(|scope| scope.after_each.iter().rev()) {
        if let Err(message) = smelt_test_run_step(*hook) { cleanup.get_or_insert(message); }
    }
    match (ran, cleanup) {
        (Err(message), _) => SmeltTestOutcome::Failed(message),
        (Ok(()), Some(message)) => SmeltTestOutcome::Failed(format!("afterEach hook failed: {message}")),
        (Ok(()), None) => SmeltTestOutcome::Passed,
    }
}

/// Close the open scopes past the first `kept`, innermost first, running each
/// one's `afterAll` hooks last-registered first. A failing `afterAll` fails
/// the last test its scope ran, which had passed: libtest has no suite-level
/// result to carry it.
fn smelt_test_close_scopes(plan: &SmeltTestPlan, open: &mut Vec<(usize, Option<String>, Option<usize>)>, kept: usize, outcomes: &mut [SmeltTestOutcome]) {
    while open.len() > kept {
        let Some((scope, _, last)) = open.pop() else { break };
        let hooks = plan.scopes.get(scope).map_or(&[][..], |scope| scope.after_all);
        for hook in hooks.iter().rev() {
            if let Err(message) = smelt_test_run_step(*hook) && let Some(slot) = last.and_then(|last| outcomes.get_mut(last)) && matches!(slot, SmeltTestOutcome::Passed) {
                *slot = SmeltTestOutcome::Failed(format!("afterAll hook failed: {message}"));
            }
        }
    }
}

/// The scopes from the file down to `scope`, outermost first.
fn smelt_test_scope_chain(plan: &SmeltTestPlan, scope: usize) -> Vec<usize> {
    let mut chain = vec![scope];
    let mut current = scope;
    while current != 0 && chain.len() <= plan.scopes.len() {
        current = plan.scopes.get(current).map_or(0, |scope| scope.parent);
        chain.push(current);
    }
    chain.reverse();
    chain
}

/// Run one step, catching its panic: `Err` carries what a failing test shows.
fn smelt_test_run_step(step: SmeltTestStep) -> Result<(), String> {
    let result = ::std::panic::catch_unwind(::std::panic::AssertUnwindSafe(|| match step {
        SmeltTestStep::Blocking(run) => run(),
        SmeltTestStep::Async(run) => {
// @smelt:if dep_tokio
            // The current-thread runtime and `LocalSet` a `#[tokio::test]`
            // gives an async test (see `main`'s async runtime for why).
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
            tokio::task::LocalSet::new().block_on(&runtime, run())
// @smelt:else
//=             let _ = run;
//=             Err(Box::<dyn ::std::error::Error>::from("an async test needs the tokio runtime"))
// @smelt:end
        }
    }));
    match result {
        Ok(Ok(())) => Ok(()),
        Ok(Err(error)) => Err(format!("Error: {error:?}")),
        Err(payload) => Err(smelt_test_panic_text(&*payload)),
    }
}

/// The text of a caught panic.
fn smelt_test_panic_text(payload: &(dyn ::std::any::Any + Send)) -> String {
// @smelt:if panic_route
    if let Some(thrown) = payload.downcast_ref::<SmeltPanic>() { return format!("Uncaught {thrown}"); }
// @smelt:end
    if let Some(text) = payload.downcast_ref::<String>() { return text.clone(); }
    payload.downcast_ref::<&'static str>().map_or_else(|| "the test panicked".to_owned(), |text| (*text).to_owned())
}

/// The name libtest gives a test `name` defined in the module at `module_path`:
/// the path without the crate's own name.
fn smelt_test_full_name(module_path: &str, name: &str) -> String {
    match module_path.split_once("::") { Some((_, module)) => format!("{module}::{name}"), None => name.to_owned() }
}

/// The tests libtest's command line selects: its filters (substrings, or
/// whole names under `--exact`), less its `--skip` patterns. No test of a
/// runner is `#[ignore]`d, so `--ignored` selects none.
struct SmeltTestFilter { filters: Vec<String>, skips: Vec<String>, exact: bool, ignored: bool }

impl SmeltTestFilter {
    /// Read libtest's arguments (without the program name).
    fn parse(mut args: impl Iterator<Item = String>) -> Self {
        let mut filter = Self { filters: Vec::new(), skips: Vec::new(), exact: false, ignored: false };
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--exact" => filter.exact = true,
                "--ignored" => filter.ignored = true,
                "--skip" => filter.skips.extend(args.next()),
                // The options that take a value as the next argument.
                "--test-threads" | "--logfile" | "--format" | "--color" | "--shuffle-seed" | "-Z" => { let _ = args.next(); }
                _ => match arg.strip_prefix("--skip=") {
                    Some(pattern) => filter.skips.push(pattern.to_owned()),
                    None if arg.starts_with('-') => {}
                    None => filter.filters.push(arg),
                },
            }
        }
        filter
    }

    /// Whether the test named `name` runs.
    fn selects(&self, name: &str) -> bool {
        let matches = |pattern: &String| if self.exact { name == pattern } else { name.contains(pattern.as_str()) };
        !self.ignored && (self.filters.is_empty() || self.filters.iter().any(matches)) && !self.skips.iter().any(matches)
    }
}

/// Whether this test process's command line selects the test named `name`.
fn smelt_test_selected(name: &str) -> bool {
    static FILTER: ::std::sync::OnceLock<SmeltTestFilter> = ::std::sync::OnceLock::new();
    FILTER.get_or_init(|| SmeltTestFilter::parse(::std::env::args().skip(1))).selects(name)
}

// @smelt:item-end
