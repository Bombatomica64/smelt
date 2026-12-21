//! A `describe` body's shared bindings: scope slots and the scope's collection
//! step.
//!
//! Vitest calls a `describe` callback ONCE, while it collects the file (after
//! the file's top level ran, depth first, each body before the bodies it
//! nests), and the scope's tests and hooks then all close over that one call's
//! bindings. So in
//!
//! ```ts
//! describe("counter", () => {
//!   let count = 0;
//!   afterEach(() => { count += 1; });
//!   it("first", () => expect(count).toBe(0));
//!   it("second", () => expect(count).toBe(1));
//! });
//! ```
//!
//! the second test sees what the first test's `afterEach` wrote. Each test
//! lowers to a function of its own, so a body binding replayed into each test
//! (the default, `lower_setup_with_table_bindings`) is a per-test copy that
//! loses every write between tests. A binding the tests share observably is
//! instead a *scope slot*: the same thread-local [`smelt_hir::Item::MutableGlobal`]
//! a module binding a test reads becomes (`collect_item_context_reads`),
//! declared for the scope only. Reads and writes in the scope's tests, hooks
//! and nested scopes resolve to it (`TestPlanBuilder::slot`, ahead of module
//! names and behind each body's own locals); its initializer is a function of
//! its own, evaluated by the scope's *collection step* in source order
//! (`smelt_hir::TestScope::collect`), which the runner calls after the module
//! body. A hook reading only slots and module state then runs apart from the
//! tests (`suite_hooks`), so an `afterEach` runs after a failing test too.
//!
//! A body binding is a scope slot when sharing it is observable and a slot can
//! hold it:
//!
//! * it is written anywhere in the body (reassigned, updated, or written
//!   through: `calls.push(x)`, `cache[k] = v`), or a `beforeAll`, `afterAll` or
//!   `afterEach` callback of the body reads it (so the hook can run apart);
//! * it is a single identifier declarator with an initializer that is not a
//!   function or class (a callable is no state: replaying it is exact);
//! * its initializer reads no per-test binding (a table row, a body binding
//!   that is not a slot, a hoisted body function), since the initializer runs
//!   apart from the tests;
//! * its lowered type is not erased: a slot never makes a value
//!   `SmeltUnknown` to fit (the binding keeps its per-test replay instead).
//!
//! A binding no test can observe as shared (read only, never written) keeps its
//! per-test replay, which evaluates the same initializer to the same value; so
//! does `let x: T;` without an initializer, which has no value a slot of `T`
//! could start from (the module-level rule, `collect_mutable_globals`). An
//! expression statement of the body (`vi.useFakeTimers()`, `log.push("x")`)
//! runs in the collection step too, once, unless it reads a per-test binding,
//! is a framework configuration call lowering resolves per test, or calls a
//! setup helper that may register hooks (see `may_call_setup_helper`). Such a
//! replayed statement runs once per test, so a binding it references is never
//! a slot (`drop_names_replayed_statements_reach`).

use super::suite_hooks::{ReferencedNames, declared_names};
use crate::SmeltError;
use crate::lowering::body_arena::BodyArena;
use crate::lowering::state::fn_ctx::BodyKind;
use crate::lowering::state::local_scope::ScopeGroups;
use crate::lowering::{ModuleBuilder, TableBindingValue};
use oxc::ast::ast::{Argument, BindingPattern, Expression, Statement, VariableDeclaration};
use oxc::ast_visit::Visit;
use oxc::span::GetSpan;
use smelt_hir::{
    Body, Expr, ExprKind, Function, FunctionOwner, Item, MutableGlobalInit, MutableGlobalItem,
    Stmt, Type, Visibility,
};
use std::collections::HashSet;

/// What a `describe` body's own walk needs to decide its scope slots.
pub(in crate::lowering) struct ScopeBody<'a> {
    /// The body's statements.
    statements: &'a [Statement<'a>],
    /// The names whose sharing a test can observe (see the module docs).
    shared: HashSet<String>,
    /// The names written through a nested projection, which a non-`Copy`
    /// slot cannot take (`collect_mutable_globals`).
    nested_writes: HashSet<String>,
    /// The statements the scope's collection step runs, in source order.
    collected: Vec<&'a Statement<'a>>,
}

impl<'a> ScopeBody<'a> {
    /// The scope analysis of the `describe` body `statements`.
    pub(in crate::lowering) fn new(statements: &'a [Statement<'a>]) -> Self {
        let (mut shared, nested_writes) = ModuleBuilder::statements_written_names(statements);
        let mut hook_reads = RunnerHookReads::default();
        for statement in statements {
            hook_reads.visit_statement(statement);
        }
        shared.extend(hook_reads.names.names);
        Self {
            statements,
            shared,
            nested_writes,
            collected: Vec::new(),
        }
    }

    /// The names the body's declarations from `statement` on declare: not
    /// declared yet where `statement` runs (a later `let`) or hoisted to a
    /// per-test local function (a later `function`), so never reachable from
    /// a step that runs apart from the tests.
    fn declared_from(&self, statement: &Statement<'_>) -> HashSet<String> {
        let start = statement.span().start;
        self.statements
            .iter()
            .filter(|other| other.span().start >= start)
            .flat_map(|other| declared_names(other))
            .collect()
    }
}

impl ModuleBuilder<'_> {
    /// Drop from `scope`'s shared names every name an expression statement
    /// that stays in each test's replay references. Such a statement runs once
    /// per test, so a slot it reaches would take its effect once per test
    /// instead of once per scope: `app.use(cors())` would stack a middleware
    /// onto one shared `app` for every test. Any method call can mutate the
    /// receiver, so a reference is enough. The name keeps its per-test replay,
    /// where the statement's effect lands on a fresh binding each time. A
    /// statement stays replayed when it is not a registration with the test
    /// framework (`it`, `beforeEach`, `describe`, ...) and calls a setup
    /// helper, is a framework configuration call, or reads a per-test name: a
    /// table row, or a body binding that is not a slot candidate. That last
    /// case is why this repeats until no name leaves the candidates.
    pub(in crate::lowering) fn drop_names_replayed_statements_reach(
        &self,
        scope: &mut ScopeBody<'_>,
        table_bindings: &[(&str, TableBindingValue<'_>)],
    ) {
        let declared: HashSet<String> = scope
            .statements
            .iter()
            .flat_map(|statement| declared_names(statement))
            .chain(table_bindings.iter().map(|(name, _)| (*name).to_owned()))
            .collect();
        let replay_candidates: Vec<(&Statement<'_>, HashSet<String>)> = scope
            .statements
            .iter()
            .filter_map(|statement| {
                let Statement::ExpressionStatement(expr_stmt) = statement else {
                    return None;
                };
                if callee_root(&expr_stmt.expression)
                    .is_some_and(|root| self.imports.is_test_builtin(root))
                {
                    return None;
                }
                let mut reached = Self::expression_free_names(&expr_stmt.expression);
                reached.extend(Self::statements_written_names(std::slice::from_ref(statement)).0);
                Some((statement, reached))
            })
            .collect();
        loop {
            let mut dropped = false;
            for (statement, reached) in &replay_candidates {
                let Statement::ExpressionStatement(expr_stmt) = statement else {
                    continue;
                };
                let expression = &expr_stmt.expression;
                let replayed = self.is_test_framework_configuration(expression)
                    || self.may_call_setup_helper(expression)
                    || reached
                        .iter()
                        .any(|name| declared.contains(name) && !scope.shared.contains(name));
                if replayed {
                    let before = scope.shared.len();
                    scope.shared.retain(|name| !reached.contains(name));
                    dropped |= scope.shared.len() != before;
                }
            }
            if !dropped {
                return;
            }
        }
    }

    /// Make the `describe` body declaration `statement` a scope slot when the
    /// module docs' rule allows, binding its name in the current scope and
    /// queueing it for the collection step, and return the slot's item. `None`
    /// leaves it a per-test setup statement.
    pub(in crate::lowering) fn scope_slot_declaration<'a>(
        &mut self,
        scope: &mut ScopeBody<'a>,
        statement: &'a Statement<'a>,
        setup: &[&Statement<'_>],
        table_bindings: &[(&str, TableBindingValue<'_>)],
    ) -> Option<smelt_hir::ItemId> {
        let Statement::VariableDeclaration(variable) = statement else {
            return None;
        };
        let (name, init) = slot_candidate(variable)?;
        if !scope.shared.contains(name) || scope.nested_writes.contains(name) {
            return None;
        }
        let mut per_test = self.per_test_names(setup, table_bindings);
        per_test.extend(
            scope
                .declared_from(statement)
                .into_iter()
                .filter(|n| n != name),
        );
        if !Self::expression_free_names(init).is_disjoint(&per_test) {
            return None;
        }
        let (init_body, ty) = self.scope_slot_initializer(statement, name)?;
        let BindingPattern::BindingIdentifier(binding) = &variable.declarations.first()?.id else {
            return None;
        };
        let span = self.span(binding.span.start, binding.span.end);
        let symbol = self.intern_source_name(name);
        let item = self
            .ctx
            .krate
            .push_item(Item::MutableGlobal(MutableGlobalItem {
                name: symbol,
                ty,
                init: MutableGlobalInit::Pending,
                visibility: Visibility::Private,
                span,
            }));
        if variable.kind != oxc::ast::ast::VariableDeclarationKind::Const {
            self.ctx.reassignable_globals.insert(item);
        }
        self.install_global_initializer(item, name, init_body, ty, span);
        self.test_plan.bind_slot(name, item);
        scope.collected.push(statement);
        Some(item)
    }

    /// Run the `describe` body expression statement `statement` in the
    /// scope's collection step, once, when it reads no per-test binding and is
    /// not a configuration call lowering resolves per test. `false` leaves it
    /// a per-test setup statement.
    pub(in crate::lowering) fn collect_scope_statement<'a>(
        &self,
        scope: &mut ScopeBody<'a>,
        statement: &'a Statement<'a>,
        setup: &[&Statement<'_>],
        table_bindings: &[(&str, TableBindingValue<'_>)],
    ) -> bool {
        let Statement::ExpressionStatement(expr_stmt) = statement else {
            return false;
        };
        if self.is_test_framework_configuration(&expr_stmt.expression) {
            return false;
        }
        if self.may_call_setup_helper(&expr_stmt.expression) {
            return false;
        }
        let mut per_test = self.per_test_names(setup, table_bindings);
        per_test.extend(scope.declared_from(statement));
        if !Self::expression_free_names(&expr_stmt.expression).is_disjoint(&per_test) {
            return false;
        }
        scope.collected.push(statement);
        true
    }

    /// Whether `expression` calls a function that may register hooks or tests
    /// of its own (a setup helper, `fakeClock(date)` calling `beforeEach`): a
    /// function called by name, or through an imported namespace, other than
    /// the test framework's own. Such a call stays in each test's replay,
    /// where the hooks it registers are inlined
    /// (`inline_runtime_lifecycle_setup`); run once at collection, a
    /// `beforeEach` it registers would run once instead of before each test.
    fn may_call_setup_helper(&self, expression: &Expression<'_>) -> bool {
        let mut callees = CalleeRoots::default();
        callees.visit_expression(expression);
        callees
            .named
            .iter()
            .any(|name| !self.imports.is_test_builtin(name))
            || callees.receivers.iter().any(|root| {
                self.imports.import_source(root).is_some()
                    && !self.imports.is_test_builtin(root)
                    && !super::is_test_mock_namespace(root)
            })
    }

    /// Lower the scope's collection step, when it has one, to a function the
    /// test plan names, returning its item.
    pub(in crate::lowering) fn scope_collect_function(
        &mut self,
        scope: &ScopeBody<'_>,
    ) -> Result<Option<smelt_hir::ItemId>, SmeltError> {
        let (Some(first), Some(last)) = (scope.collected.first(), scope.collected.last()) else {
            return Ok(None);
        };
        let span = self.span(first.span().start, last.span().end);
        let ctx = self.nested_fn_ctx(BodyKind::Arrow, false, None);
        let (mut body, errors) = self.with_nested_body(ctx, ScopeGroups::ALL, |this, _| {
            let mut body = Body::new(None, span);
            let mut errors = Vec::new();
            for statement in &scope.collected {
                if let Err(error) = this.test_case_statement(statement, &mut body) {
                    errors.push(error);
                }
            }
            (body, errors)
        });
        if let Some(error) = errors.into_iter().next() {
            return Err(error);
        }
        let is_async = Self::body_contains_await(&body);
        if is_async {
            body.finish_async();
        }
        let body_id = self.ctx.krate.push_body(body);
        self.test_plan.set_scope_collect(body_id);
        let name = self.intern_source_name(&format!("describe_collect_{}", body_id.0));
        let none = self.ctx.krate.types.intern(Type::UNDEFINED);
        Ok(Some(self.ctx.krate.push_item(Item::Function(Function {
            name,
            span,
            type_params: Vec::new(),
            params: Vec::new(),
            rest: None,
            required_params: None,
            length: None,
            return_ty: none,
            is_async,
            is_test: false,
            body: Some(body_id),
            owner: FunctionOwner::Module,
        }))))
    }

    /// The names `setup` and `table_bindings` hold only as per-test copies:
    /// a table row, a `describe` body binding that is not a slot, or a module
    /// binding an item context cannot read (the reachability rule of
    /// `collect_class_value_globals`).
    pub(in crate::lowering) fn per_test_names(
        &self,
        setup: &[&Statement<'_>],
        table_bindings: &[(&str, TableBindingValue<'_>)],
    ) -> HashSet<String> {
        let top_level = self.test_plan.top_level_setup_len();
        let mut names: HashSet<String> = table_bindings
            .iter()
            .map(|(name, _)| (*name).to_owned())
            .collect();
        for (index, statement) in setup.iter().enumerate() {
            for name in declared_names(statement) {
                let reachable = index < top_level
                    && (self.mutable_global_ref(&name).is_some()
                        || self.items.contains_key(&name)
                        || self.imports.import_source(&name).is_some()
                        || self.consts.literal(&name).is_some()
                        || self.consts.object(&name).is_some()
                        || self.consts.collection(&name).is_some()
                        || self.consts.regexp(&name).is_some());
                if !reachable {
                    names.insert(name);
                }
            }
        }
        names
    }

    /// Lower a slot candidate's declaration as the body of its initializer
    /// function: the declaration binds an ordinary local, with the type the
    /// same declaration replayed into a test would give it, and the body
    /// returns it. `None` when that type is erased or the initializer awaits
    /// or fails to lower (the binding then keeps its per-test replay).
    fn scope_slot_initializer(
        &mut self,
        statement: &Statement<'_>,
        name: &str,
    ) -> Option<(Body, smelt_hir::TypeId)> {
        let span = self.span(statement.span().start, statement.span().end);
        let ctx = self.nested_fn_ctx(BodyKind::Arrow, false, None);
        let (mut body, local) = self.with_nested_body(ctx, ScopeGroups::ALL, |this, _| {
            let mut body = Body::new(None, span);
            let local = this
                .test_case_statement(statement, &mut body)
                .ok()
                .and_then(|()| this.scope.lookup(name));
            (body, local)
        });
        let local = local?;
        let ty = body.local_at(local)?.ty;
        if Self::body_contains_await(&body) || self.type_contains_unknown(ty) {
            return None;
        }
        let value = body.push_expr(Expr {
            kind: ExprKind::Local(local),
            ty,
            span,
        });
        body.push_stmt(Stmt::Return(Some(value)));
        Some((body, ty))
    }
}

/// The one binding a declaration of a slot candidate binds and its
/// initializer: a single identifier declarator whose initializer is a value,
/// not a function or class.
fn slot_candidate<'d, 'a>(
    variable: &'d VariableDeclaration<'a>,
) -> Option<(&'d str, &'d Expression<'a>)> {
    if variable.declare {
        return None;
    }
    let [declarator] = variable.declarations.as_slice() else {
        return None;
    };
    let BindingPattern::BindingIdentifier(binding) = &declarator.id else {
        return None;
    };
    let init = declarator.init.as_ref()?;
    if matches!(
        init.get_inner_expression(),
        Expression::ArrowFunctionExpression(_)
            | Expression::FunctionExpression(_)
            | Expression::ClassExpression(_)
    ) {
        return None;
    }
    Some((binding.name.as_str(), init))
}

/// The names the callbacks of the `beforeAll`, `afterAll` and `afterEach`
/// calls in a `describe` body read, nested scopes included: the hooks the
/// runner calls apart from the tests when what they read is shared.
#[derive(Default)]
struct RunnerHookReads {
    /// The names read.
    names: ReferencedNames,
}

impl<'a> Visit<'a> for RunnerHookReads {
    fn visit_call_expression(&mut self, call: &oxc::ast::ast::CallExpression<'a>) {
        if let Expression::Identifier(callee) = &call.callee
            && matches!(callee.name.as_str(), "beforeAll" | "afterAll" | "afterEach")
        {
            for argument in &call.arguments {
                match argument {
                    Argument::Identifier(named) => {
                        self.names.names.insert(named.name.to_string());
                    }
                    other => self.names.visit_argument(other),
                }
            }
        }
        oxc::ast_visit::walk::walk_call_expression(self, call);
    }
}

/// The callees of the calls in an expression: functions called by name, and
/// the root identifiers of called member chains (`helpers.setup()`).
#[derive(Default)]
struct CalleeRoots {
    /// `f(..)`: the names called.
    named: HashSet<String>,
    /// `a.b.f(..)`: the roots (`a`) of called member chains.
    receivers: HashSet<String>,
}

impl<'a> Visit<'a> for CalleeRoots {
    fn visit_call_expression(&mut self, call: &oxc::ast::ast::CallExpression<'a>) {
        let mut callee = call.callee.get_inner_expression();
        let mut through_member = false;
        loop {
            match callee {
                Expression::StaticMemberExpression(member) => {
                    callee = member.object.get_inner_expression();
                    through_member = true;
                }
                Expression::ComputedMemberExpression(member) => {
                    callee = member.object.get_inner_expression();
                    through_member = true;
                }
                Expression::Identifier(identifier) => {
                    let name = identifier.name.to_string();
                    if through_member {
                        self.receivers.insert(name);
                    } else {
                        self.named.insert(name);
                    }
                    break;
                }
                _ => break,
            }
        }
        oxc::ast_visit::walk::walk_call_expression(self, call);
    }
}

/// The identifier a call statement's callee chain starts from: `it` in
/// `it.each(rows)("name", fn)`, `app` in `app.use(fn)`. `None` when the
/// expression is not a call or the chain starts elsewhere.
fn callee_root<'e>(expression: &'e Expression<'_>) -> Option<&'e str> {
    let mut current = expression;
    loop {
        current = match current {
            Expression::CallExpression(call) => &call.callee,
            Expression::StaticMemberExpression(member) => &member.object,
            Expression::ComputedMemberExpression(member) => &member.object,
            Expression::TaggedTemplateExpression(tagged) => &tagged.tag,
            Expression::ParenthesizedExpression(inner) => &inner.expression,
            Expression::AwaitExpression(inner) => &inner.argument,
            Expression::Identifier(identifier) => return Some(identifier.name.as_str()),
            _ => return None,
        };
    }
}
