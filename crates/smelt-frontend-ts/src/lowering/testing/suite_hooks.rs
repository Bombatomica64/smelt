//! `beforeAll`, `afterAll` and `afterEach`: hooks the test runner calls for a
//! `describe` scope.
//!
//! Vitest runs a scope's `beforeAll` once, before the first test of the scope
//! runs, and its `afterAll` once after the last; it runs `afterEach` after
//! every test of the scope, a failed one too. The generated test runner
//! reproduces that from the module's [`smelt_hir::TestPlan`], so such a hook
//! lowers to a function of its own that the plan names, instead of being
//! inlined into every test the scope holds (which repeated a once-per-scope
//! hook's effects on the module state the file's tests share, and skipped an
//! `afterEach` when the test failed before reaching it).
//!
//! A hook can only run apart from the tests when everything it reads lives
//! apart from them too. Module bindings do: a module binding a test or hook
//! reads is a module slot (`collect_item_context_reads`). So does a `describe`
//! body's binding such a hook reads or anything writes: it is a scope slot,
//! evaluated once by the scope's collection step (`suite_slots`), and never
//! enters the setup the tests replay. A `describe.each` row's bindings, a body
//! binding that cannot be a slot (uninitialized, destructured, erased, or
//! initialized from a per-test binding), and a module binding that cannot be
//! a slot (a destructured or uninitialized declaration) do not: they are
//! replayed into each test as a per-test copy, so a hook that names one keeps
//! running inside each test, where the copy is (an inlined `afterEach` then
//! runs only when the test body completes). Inlined `afterEach` hooks run
//! inside the test, so before any the runner calls: the two keep vitest's
//! innermost-first order unless an inlined hook belongs to a scope outside a
//! runner-called one.

use super::plan::ScopeHook;
use crate::SmeltError;
use crate::lowering::state::fn_ctx::BodyKind;
use crate::lowering::state::local_scope::ScopeGroups;
use crate::lowering::support::arrow_block_statements;
use crate::lowering::{ModuleBuilder, TableBindingValue};
use oxc::ast::ast::{
    Argument, ArrowFunctionExpression, BindingPattern, Expression, IdentifierReference, Statement,
};
use oxc::ast_visit::Visit;
use oxc::span::GetSpan;
use smelt_hir::{Body, Expr, ExprKind, Function, FunctionOwner, Item, Stmt, Type};
use std::collections::HashSet;

impl ModuleBuilder<'_> {
    /// Lower `expression` as a scope hook when it is a `beforeAll`, `afterAll`
    /// or `afterEach` call whose callback can run apart from the tests (see
    /// the module docs), recording it in the current scope of the test plan.
    ///
    /// `None` when it is not such a hook: the caller lowers it as before.
    pub(in crate::lowering) fn once_per_scope_hook(
        &mut self,
        expression: &Expression<'_>,
        setup: &[&Statement<'_>],
        table_bindings: &[(&str, TableBindingValue<'_>)],
    ) -> Result<Option<smelt_hir::ItemId>, SmeltError> {
        let Expression::CallExpression(call) = expression else {
            return Ok(None);
        };
        let Expression::Identifier(callee) = &call.callee else {
            return Ok(None);
        };
        let kind = match callee.name.as_str() {
            "beforeAll" => ScopeHook::BeforeAll,
            "afterAll" => ScopeHook::AfterAll,
            "afterEach" => ScopeHook::AfterEach,
            _ => return Ok(None),
        };
        if !self.imports.is_test_builtin(callee.name.as_str()) {
            return Ok(None);
        }
        let Some(callback) = call.arguments.first() else {
            return Ok(None);
        };
        // `afterEach(resetDefaultOptions)`: the hook calls a named function.
        if let Argument::Identifier(named) = callback {
            let read = HashSet::from([named.name.to_string()]);
            if !self.hook_runs_apart_from_tests(&read, setup, table_bindings) {
                return Ok(None);
            }
            return self.named_scope_hook_function(callback, kind);
        }
        let Ok(arrow) = self.test_arrow_callback(callback, "lifecycle callbacks") else {
            return Ok(None);
        };
        let mut references = ReferencedNames::default();
        references.visit_arrow_function_expression(arrow);
        if !self.hook_runs_apart_from_tests(&references.names, setup, table_bindings) {
            return Ok(None);
        }
        self.scope_hook_function(arrow, kind).map(Some)
    }

    /// Lower a hook whose callback names a synchronous function to a function
    /// calling it; `None` when the name is no such function (an async one is
    /// left to the caller, which keeps the earlier lowering).
    fn named_scope_hook_function(
        &mut self,
        callback: &Argument<'_>,
        kind: ScopeHook,
    ) -> Result<Option<smelt_hir::ItemId>, SmeltError> {
        let span = self.span(callback.span().start, callback.span().end);
        let ctx = self.nested_fn_ctx(BodyKind::Arrow, false, None);
        let (body, resolved) = self.with_nested_body(ctx, ScopeGroups::ALL, |this, _| {
            let mut body = Body::new(None, span);
            let resolved = this
                .callback_argument(callback, &[], "lifecycle callbacks", &mut body)
                .ok()
                .filter(|callee| {
                    !matches!(
                        this.ctx.krate.types.get(callee.return_ty),
                        Some(Type::Future(_))
                    )
                })
                .map(|callee| {
                    let call = body.push_expr(Expr {
                        kind: ExprKind::ClosureCall {
                            callee: callee.expr,
                            args: Vec::new(),
                        },
                        ty: callee.return_ty,
                        span,
                    });
                    body.push_stmt(Stmt::Expr(call));
                });
            (body, resolved)
        });
        if resolved.is_none() {
            return Ok(None);
        }
        Ok(Some(self.push_scope_hook_item(body, false, span, kind)))
    }

    /// Whether a hook reading `read` reads no binding that only a test's own
    /// body holds: a `describe` body's setup binding (a scope slot is not
    /// one: it never enters the setup), a table row binding, or a module
    /// binding that cannot be a module slot.
    fn hook_runs_apart_from_tests(
        &self,
        read: &HashSet<String>,
        setup: &[&Statement<'_>],
        table_bindings: &[(&str, TableBindingValue<'_>)],
    ) -> bool {
        if table_bindings.iter().any(|(name, _)| read.contains(*name)) {
            return false;
        }
        let top_level = self.test_plan.top_level_setup_len();
        setup.iter().enumerate().all(|(index, statement)| {
            let declared = declared_names(statement);
            if declared.iter().all(|name| !read.contains(name)) {
                return true;
            }
            index < top_level && is_slot_declaration(statement)
        })
    }

    /// Lower a scope hook callback to a function of its own and record it in
    /// the current scope of the test plan.
    fn scope_hook_function(
        &mut self,
        arrow: &ArrowFunctionExpression<'_>,
        kind: ScopeHook,
    ) -> Result<smelt_hir::ItemId, SmeltError> {
        let class_scope = self.classes.snapshot_names();
        let ctx = self.nested_fn_ctx(BodyKind::Arrow, arrow.r#async, None);
        let (body, errors) = self.with_nested_body(ctx, ScopeGroups::ALL, |this, _| {
            let mut body = Body::new(None, this.arrow_body_span(arrow));
            let mut errors = Vec::new();
            if let Err(error) = this
                .predeclare_local_function_declarations(arrow_block_statements(arrow), &mut body)
            {
                errors.push(error);
            }
            if let Err(error) =
                this.predeclare_forward_referenced_locals(arrow_block_statements(arrow), &mut body)
            {
                errors.push(error);
            }
            this.test_arrow_body(arrow, &mut body, &mut errors);
            (body, errors)
        });
        self.classes.retain_names(&class_scope);
        if let Some(error) = errors.into_iter().next() {
            return Err(error);
        }
        let is_async = arrow.r#async || Self::body_contains_await(&body);
        let span = self.span(arrow.span.start, arrow.span.end);
        Ok(self.push_scope_hook_item(body, is_async, span, kind))
    }

    /// Push a scope hook's lowered `body` as a function item and record it in
    /// the current scope of the test plan.
    fn push_scope_hook_item(
        &mut self,
        mut body: Body,
        is_async: bool,
        span: smelt_hir::Span,
        kind: ScopeHook,
    ) -> smelt_hir::ItemId {
        if is_async {
            body.finish_async();
        }
        let body_id = self.ctx.krate.push_body(body);
        self.test_plan.add_scope_hook(body_id, kind);
        let prefix = match kind {
            ScopeHook::BeforeAll => "before_all",
            ScopeHook::AfterAll => "after_all",
            ScopeHook::AfterEach => "after_each",
        };
        let name = self.intern_source_name(&format!("{prefix}_hook_{}", body_id.0));
        let none = self.ctx.krate.types.intern(Type::UNDEFINED);
        self.ctx.krate.push_item(Item::Function(Function {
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
        }))
    }
}

/// Every identifier a callback reads or writes, shadowing ignored (an
/// over-approximation that only keeps a hook inline).
#[derive(Default)]
pub(super) struct ReferencedNames {
    /// The names seen.
    pub(super) names: HashSet<String>,
}

impl<'a> Visit<'a> for ReferencedNames {
    fn visit_identifier_reference(&mut self, ident: &IdentifierReference<'a>) {
        self.names.insert(ident.name.to_string());
    }
}

/// The names a setup statement declares.
pub(super) fn declared_names(statement: &Statement<'_>) -> Vec<String> {
    match statement {
        Statement::VariableDeclaration(variable) => variable
            .declarations
            .iter()
            .flat_map(|declarator| {
                declarator
                    .id
                    .get_binding_identifiers()
                    .into_iter()
                    .map(|binding| binding.name.to_string())
            })
            .collect(),
        Statement::FunctionDeclaration(function) => {
            function.id.iter().map(|id| id.name.to_string()).collect()
        }
        _ => Vec::new(),
    }
}

/// Whether a module-level setup statement declares only bindings that can be
/// module slots: plain identifiers with an initializer (see
/// `collect_item_context_reads`).
pub(super) fn is_slot_declaration(statement: &Statement<'_>) -> bool {
    let Statement::VariableDeclaration(variable) = statement else {
        return false;
    };
    variable.declarations.iter().all(|declarator| {
        matches!(declarator.id, BindingPattern::BindingIdentifier(_)) && declarator.init.is_some()
    })
}
