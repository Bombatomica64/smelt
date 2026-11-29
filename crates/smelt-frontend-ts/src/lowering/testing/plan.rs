//! The test plan a test module records while its suites lower: which
//! `describe` scope each test belongs to and the `beforeAll`/`afterAll` hooks
//! each scope runs once (see [`smelt_hir::TestPlan`]).
//!
//! Suite lowering walks `describe` bodies depth first, in source order, so the
//! builder only tracks the scope currently open: a test is planned in it, and
//! a nested `describe` opens a child scope for the duration of its body.

use smelt_hir::{BodyId, PlannedTest, TestPlan, TestScope};

/// A hook the test runner calls for a scope, rather than one inlined into
/// each test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::lowering) enum ScopeHook {
    /// `beforeAll`: once, before the scope's first test.
    BeforeAll,
    /// `afterAll`: once, after the scope's last test.
    AfterAll,
    /// `afterEach`: after each test of the scope, failed or not.
    AfterEach,
}

/// The plan of the test module being lowered.
#[derive(Debug)]
pub(in crate::lowering) struct TestPlanBuilder {
    /// The plan so far.
    plan: TestPlan,
    /// The scope tests and hooks are recorded in now.
    current: u32,
    /// How many setup statements (module-level bindings replayed into each
    /// test) the module's top level contributed when the statement being
    /// lowered was reached. A `describe` body's own setup statements follow
    /// them in the setup list its tests inherit.
    top_level_setup_len: usize,
}

impl Default for TestPlanBuilder {
    fn default() -> Self {
        Self {
            plan: TestPlan {
                module_body: None,
                scopes: vec![TestScope::default()],
                tests: Vec::new(),
            },
            current: 0,
            top_level_setup_len: 0,
        }
    }
}

impl TestPlanBuilder {
    /// Open a child scope of the current one for a `describe` body, returning
    /// the scope to restore with [`Self::leave_scope`].
    pub(in crate::lowering) fn enter_scope(&mut self) -> u32 {
        let parent = self.current;
        let index = u32::try_from(self.plan.scopes.len()).unwrap_or(u32::MAX);
        self.plan.scopes.push(TestScope {
            parent,
            ..TestScope::default()
        });
        self.current = index;
        parent
    }

    /// Close the scope [`Self::enter_scope`] opened.
    pub(in crate::lowering) fn leave_scope(&mut self, parent: u32) {
        self.current = parent;
    }

    /// Record a test lowered to the function whose body is `body`.
    pub(in crate::lowering) fn add_test(&mut self, body: BodyId) {
        self.plan.tests.push(PlannedTest {
            body,
            scope: self.current,
        });
    }

    /// Record a hook of the current scope the runner calls.
    pub(in crate::lowering) fn add_scope_hook(&mut self, body: BodyId, kind: ScopeHook) {
        let index = usize::try_from(self.current).unwrap_or(usize::MAX);
        if let Some(scope) = self.plan.scopes.get_mut(index) {
            match kind {
                ScopeHook::BeforeAll => scope.before_all.push(body),
                ScopeHook::AfterAll => scope.after_all.push(body),
                ScopeHook::AfterEach => scope.after_each.push(body),
            }
        }
    }

    /// Note how many setup statements the module's top level has contributed.
    pub(in crate::lowering) fn set_top_level_setup_len(&mut self, len: usize) {
        self.top_level_setup_len = len;
    }

    /// How many leading setup statements are the module's top level's.
    pub(in crate::lowering) const fn top_level_setup_len(&self) -> usize {
        self.top_level_setup_len
    }

    /// The finished plan of a module whose body is `module_body`, or `None`
    /// when the module declared no test.
    pub(in crate::lowering) fn finish(self, module_body: Option<BodyId>) -> Option<TestPlan> {
        if self.plan.tests.is_empty() {
            return None;
        }
        Some(TestPlan {
            module_body,
            ..self.plan
        })
    }
}
