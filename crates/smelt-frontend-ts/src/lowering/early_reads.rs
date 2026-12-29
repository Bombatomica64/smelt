//! Reads that can run before the binding they read is initialized.
//!
//! The first module of an import cycle is evaluated before a module it imports
//! from. JavaScript initializes the bindings of the later module when *that* is
//! evaluated, so a read made by the earlier evaluation throws: a
//! `ReferenceError` for a `let`, a `const` or a class, a `TypeError` for a member
//! of an enum or a namespace, which is `undefined` until then. A function exists
//! from the start, and a `var` reads as `undefined`
//! (`module_graph::separate_early_vars`).
//!
//! A Rust item has no such state: a constant is folded, a slot initializes when
//! it is first read, a class is a type. So the state is made explicit where a
//! read can observe it, which `ModuleGraph::early_reads` finds: the module that
//! declares the binding sets a marker once the declaration was evaluated, and
//! the read asks the marker first. No other read pays for it.
//!
//! The check stands where the name is lowered as an expression. A name is often
//! resolved without that (`Tree.count`, `x instanceof Tree`, `N + 1` folding to a
//! number, `items.map(format)`): then it stands before the smallest expression
//! that evaluates the name whatever happens.

use std::collections::{BTreeMap, BTreeSet};

use oxc::ast::ast::{
    ArrowFunctionExpression, AssignmentExpression, CallExpression, ChainElement, ChainExpression,
    Class, ConditionalExpression, Declaration, ExportDefaultDeclarationKind, Expression,
    IdentifierReference, LogicalExpression, Statement, VariableDeclarator,
};
use oxc::ast_visit::{Visit, walk};
use oxc::span::GetSpan;
use oxc::syntax::scope::ScopeFlags;
use smelt_hir::{
    BlockId, Body, Expr, ExprId, ExprKind, Function, FunctionOwner, Item, ItemId, Literal,
    MutableGlobalInit, MutableGlobalItem, Span, Stmt, Type, TypeId, UnaryOp, Visibility,
};

use super::ModuleBuilder;
use crate::SmeltError;
use crate::context::QualifiedExport;
use crate::module_graph::{DEFAULT_EXPORT, EarlyRead, Uninitialized};
use crate::prototype_members::{self, ObjectChange};

impl ModuleBuilder<'_> {
    /// The early reads that evaluating what `visit` visits, which spans
    /// `span`, makes whatever happens, in source order.
    fn certain_early_reads(
        &self,
        span: oxc::span::Span,
        visit: impl FnOnce(&mut CertainReads<'_>),
    ) -> Vec<u32> {
        let Some(early) = self.ctx.early_reads.reads.get(&self.module_key) else {
            // Most modules have none.
            return Vec::new();
        };
        // Only what contains an early read is walked, so lowering every
        // expression of a body walks each node once per enclosing expression
        // that contains a read, not once per enclosing expression.
        if early.range(span.start..span.end).next().is_none() {
            return Vec::new();
        }
        let mut certain = CertainReads {
            early,
            found: Vec::new(),
        };
        visit(&mut certain);
        certain.found
    }

    /// Lower `expression` with `lower`, its early reads checked.
    pub(in crate::lowering) fn with_early_reads_checked(
        &mut self,
        expression: &Expression<'_>,
        body: &mut Body,
        lower: impl FnOnce(&mut Self, &mut Body) -> Result<ExprId, SmeltError>,
    ) -> Result<ExprId, SmeltError> {
        let reads = self.certain_early_reads(expression.span(), |certain| {
            certain.visit_expression(expression);
        });
        if reads.is_empty() {
            return lower(self, body);
        }
        let span = self.expression_span(expression);
        self.lower_in_place(body, span, |this, body| {
            let block = this.stmt_sink_block(body);
            this.check_unlowered_reads(&reads, span, body, block, lower)
        })
    }

    /// Lower `statement` to `block` with `lower`, its early reads checked.
    pub(in crate::lowering) fn with_statement_reads_checked(
        &mut self,
        statement: &Statement<'_>,
        body: &mut Body,
        block: BlockId,
        lower: impl FnOnce(&mut Self, &mut Body) -> Result<(), SmeltError>,
    ) -> Result<(), SmeltError> {
        // The expressions of any other statement are lowered as expressions.
        let reads = match statement {
            Statement::ExpressionStatement(_)
            | Statement::VariableDeclaration(_)
            | Statement::ClassDeclaration(_) => {
                self.certain_early_reads(statement.span(), |certain| {
                    certain.visit_statement(statement);
                })
            }
            _ => Vec::new(),
        };
        if reads.is_empty() {
            return lower(self, body);
        }
        let span = self.statement_span(statement);
        self.check_unlowered_reads(&reads, span, body, block, lower)
    }

    /// Lower to `block` with `lower`, and put the check of each of `reads` that
    /// `lower` made none for before what it lowered.
    fn check_unlowered_reads<R>(
        &mut self,
        reads: &[u32],
        span: Span,
        body: &mut Body,
        block: BlockId,
        lower: impl FnOnce(&mut Self, &mut Body) -> Result<R, SmeltError>,
    ) -> Result<R, SmeltError> {
        let statements = |lowered: &Body| {
            lowered
                .blocks
                .get(usize::try_from(block.0).unwrap_or(usize::MAX))
                .map_or(0, |block| block.stmts.len())
        };
        let start = statements(body);
        let outer = std::mem::take(&mut self.checked_early_reads);
        let lowered = lower(self, body);
        let end = statements(body);
        for read in reads {
            if !self.checked_early_reads.contains(read) {
                self.check_early_read(*read, span, body, block);
            }
        }
        let checks = statements(body) - end;
        if let Some(block) = body
            .blocks
            .get_mut(usize::try_from(block.0).unwrap_or(usize::MAX))
            && let Some(own) = block.stmts.get_mut(start..)
        {
            own.rotate_right(checks);
        }
        self.checked_early_reads.extend(outer);
        lowered
    }

    /// Check, in the module body, what the class `statement` declares extends: it
    /// was lowered to an item, which the module body has no statement for.
    pub(in crate::lowering) fn check_base_class_early_read(
        &mut self,
        statement: &Statement<'_>,
        body: &mut Body,
    ) {
        let declaration = match statement {
            Statement::ExportDeclaration(export) => Some(&export.declaration),
            other => other.as_declaration(),
        };
        let Some(Declaration::ClassDeclaration(class)) = declaration else {
            return;
        };
        let span = self.statement_span(statement);
        for read in self.certain_early_reads(class.span, |certain| certain.visit_class(class)) {
            self.check_early_read(read, span, body, body.root);
        }
    }

    /// Push to `block` the check of the early read at `read`: it throws what
    /// JavaScript throws, unless the binding is initialized by now.
    pub(in crate::lowering) fn check_early_read(
        &mut self,
        read: u32,
        span: Span,
        body: &mut Body,
        block: BlockId,
    ) {
        let early = self
            .ctx
            .early_reads
            .reads
            .get(&self.module_key)
            .and_then(|reads| reads.get(&read))
            .cloned();
        let Some(early) = early else {
            return;
        };
        self.checked_early_reads.insert(read);
        let (error, message) = match (early.finds, &early.member) {
            (Uninitialized::Dead, _) => (
                "ReferenceError",
                format!("Cannot access '{}' before initialization", early.spelled),
            ),
            (Uninitialized::Undefined, Some(member)) => (
                "TypeError",
                format!("Cannot read properties of undefined (reading '{member}')"),
            ),
            // The whole object, which is `undefined`.
            (Uninitialized::Undefined, None) => return,
            (Uninitialized::Uninstalled, _) => {
                let uses = self.ctx.prototype_members.uses(&self.module_key);
                // The built-in's own member answers.
                let Some(missing) = uses.and_then(|uses| uses.missing(read)) else {
                    return;
                };
                ("TypeError", missing.to_owned())
            }
        };
        let check = self.early_read_check(&early.binding, error, message, span);
        let call = self.check_call(check, span, body);
        body.push_stmt_to_block(block, Stmt::Expr(call));
    }

    /// The call of the function `check`, which takes and answers nothing.
    fn check_call(&mut self, check: ItemId, span: Span, body: &mut Body) -> ExprId {
        let none = self.ctx.krate.types.intern(Type::UNDEFINED);
        let function = self
            .ctx
            .krate
            .types
            .intern(Type::Function(smelt_hir::FunctionType {
                params: Vec::new(),
                rest: None,
                required_params: Some(0),
                mutable_params: Vec::new(),
                return_ty: none,
                is_async: false,
                may_throw: false,
            }));
        let callee = body.push_expr(Expr {
            kind: ExprKind::Item(check, smelt_hir::TypeArguments::SYNTHESIZED_USE),
            ty: function,
            span,
        });
        body.push_expr(Expr {
            kind: ExprKind::Call {
                callee,
                args: Vec::new(),
            },
            ty: none,
            span,
        })
    }

    /// `value`, read of the variable `name` of the global object, after a check
    /// that it is there: a bare name that nothing set throws.
    pub(in crate::lowering) fn read_of_set_global(
        &mut self,
        name: &str,
        value: ExprId,
        span: Span,
        body: &mut Body,
    ) -> ExprId {
        let check = if let Some(check) = self.ctx.set_global_checks.get(name) {
            *check
        } else {
            let bool_ty = self.ctx.krate.types.intern(Type::Bool);
            let mut test = Body::new(None, span);
            let globals = self.global_object_value_expression(span.start, span.end, &mut test);
            let key = self.text_literal(name, span, &mut test);
            let is_set = test.push_expr(Expr {
                kind: ExprKind::DictContainsKey {
                    dict: globals,
                    key,
                    lookup: smelt_hir::PropertyLookup::PrototypeChain,
                },
                ty: bool_ty,
                span,
            });
            let message = format!("{name} is not defined");
            let named = format!("smelt_check_set__{name}");
            let check =
                self.throwing_check(&named, test, is_set, ("ReferenceError", &message), span);
            self.ctx.set_global_checks.insert(name.to_owned(), check);
            check
        };
        let call = self.check_call(check, span, body);
        let block = body.push_block(span);
        body.push_stmt_to_block(block, Stmt::Expr(call));
        if let Some(checked) =
            (usize::try_from(block.0).ok()).and_then(|at| body.blocks.get_mut(at))
        {
            checked.tail = Some(value);
        }
        let ty = Self::expr_ty(body, value);
        body.push_expr(Expr {
            kind: ExprKind::Block(block),
            ty,
            span,
        })
    }

    /// The function that throws an `error` with `message` unless `binding` is
    /// initialized.
    fn early_read_check(
        &mut self,
        binding: &QualifiedExport,
        error: &str,
        message: String,
        span: Span,
    ) -> ItemId {
        let marker = self.evaluation_marker(binding, span);
        let key = (marker, message);
        if let Some(check) = self.ctx.early_read_checks.get(&key) {
            return *check;
        }
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);
        let mut body = Body::new(None, span);
        let evaluated = body.push_expr(Expr {
            kind: ExprKind::GlobalGet { item: marker },
            ty: bool_ty,
            span,
        });
        let named = format!(
            "smelt_check_initialized__{}__{}",
            binding.name.replace('.', "_"),
            self.ctx.krate.items.len()
        );
        let check = self.throwing_check(&named, body, evaluated, (error, &key.1), span);
        self.ctx.early_read_checks.insert(key, check);
        check
    }

    /// The function `name` that throws an `error` with `message` unless
    /// `holds`, of its `body`, does.
    fn throwing_check(
        &mut self,
        name: &str,
        mut body: Body,
        holds: ExprId,
        (error, message): (&str, &str),
        span: Span,
    ) -> ItemId {
        let cond = self.unary_bool_expr(
            UnaryOp::Not,
            holds,
            oxc::span::Span::new(span.start, span.end),
            &mut body,
        );
        // Through the panic channel: a valid program never takes it, so it
        // gives no function on the way an error channel or a value
        // (`PanicThrow`).
        let throw = self.panic_throw_call(error, message, span, &mut body);
        let then_block = body.push_block(span);
        body.push_stmt_to_block(then_block, Stmt::Expr(throw));
        body.push_stmt(Stmt::If {
            cond,
            then_block,
            else_block: None,
        });
        let body = self.ctx.krate.push_body(body);
        let name = self.intern_synthesized_name(name);
        let return_ty = self.ctx.krate.types.intern(Type::UNDEFINED);
        self.ctx.krate.push_item(Item::Function(Function {
            name,
            span,
            type_params: Vec::new(),
            params: Vec::new(),
            rest: None,
            required_params: Some(0),
            length: None,
            return_ty,
            is_async: false,
            is_test: false,
            body: Some(body),
            owner: FunctionOwner::Module,
        }))
    }

    /// The call throwing a new `class` error with `message` through the panic
    /// channel, which every `try` around a call catches, rather than the
    /// error channel.
    fn panic_throw_call(
        &mut self,
        class: &str,
        message: &str,
        span: Span,
        body: &mut Body,
    ) -> ExprId {
        let none = self.ctx.krate.types.intern(Type::UNDEFINED);
        let args = [class, message]
            .map(|text| self.text_literal(text, span, body))
            .to_vec();
        self.internal_call(smelt_hir::PANIC_THROW_SYMBOL, args, none, span, body)
    }

    /// The text `text`.
    fn text_literal(&mut self, text: &str, span: Span, body: &mut Body) -> ExprId {
        body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::String(text.to_owned())),
            ty: self.ctx.krate.types.intern(Type::String),
            span,
        })
    }

    /// The call of the internal builtin `symbol`, which gives a `return_ty`.
    pub(in crate::lowering) fn internal_call(
        &mut self,
        symbol: &str,
        args: Vec<ExprId>,
        return_ty: TypeId,
        span: Span,
        body: &mut Body,
    ) -> ExprId {
        let name = self.ctx.krate.symbols.intern(symbol);
        let builtin = self.ctx.krate.push_item(Item::Function(Function {
            name,
            span,
            type_params: Vec::new(),
            params: Vec::new(),
            rest: None,
            required_params: None,
            length: None,
            return_ty,
            is_async: false,
            is_test: false,
            body: None,
            owner: FunctionOwner::Module,
        }));
        let params: Vec<_> = args.iter().map(|arg| Self::expr_ty(body, *arg)).collect();
        let function = self
            .ctx
            .krate
            .types
            .intern(Type::Function(smelt_hir::FunctionType {
                required_params: Some(params.len()),
                params,
                rest: None,
                mutable_params: Vec::new(),
                return_ty,
                is_async: false,
                may_throw: false,
            }));
        let callee = body.push_expr(Expr {
            kind: ExprKind::Item(builtin, smelt_hir::TypeArguments::SYNTHESIZED_USE),
            ty: function,
            span,
        });
        body.push_expr(Expr {
            kind: ExprKind::Call { callee, args },
            ty: return_ty,
            span,
        })
    }

    /// The call that changes a prototype object (`crate::prototype_members`).
    pub(in crate::lowering) fn prototype_object_change(
        &mut self,
        call: &CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<ExprId>, SmeltError> {
        let Some(change) = prototype_members::object_change(call) else {
            return Ok(None);
        };
        let span = self.span(call.span.start, call.span.end);
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);
        Ok(Some(match change {
            ObjectChange::Add {
                host,
                member,
                value,
                listed,
            } => {
                let names = [host, member].map(|text| self.text_literal(&text, span, body));
                let value = self.expression(value, body)?;
                let erased = self.erase_with(
                    smelt_hir::ErasureReason::DynamicOperator,
                    "prototype member",
                );
                let value = body.push_expr(Expr {
                    kind: ExprKind::TypeAssert { value },
                    ty: erased,
                    span,
                });
                let listed = body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::Bool(listed)),
                    ty: bool_ty,
                    span,
                });
                let args = names.into_iter().chain([value, listed]).collect();
                self.internal_call(
                    smelt_hir::ADD_PROTOTYPE_MEMBER_SYMBOL,
                    args,
                    erased,
                    span,
                    body,
                )
            }
            ObjectChange::Remove { host, member } => {
                let args = [host, member]
                    .map(|text| self.text_literal(&text, span, body))
                    .to_vec();
                self.internal_call(
                    smelt_hir::REMOVE_PROTOTYPE_MEMBER_SYMBOL,
                    args,
                    bool_ty,
                    span,
                    body,
                )
            }
        }))
    }

    /// `keys`, what a `for..in` over `object` visits, with the members its
    /// prototypes list.
    pub(in crate::lowering) fn with_listed_members(
        &mut self,
        keys: ExprId,
        object: ExprId,
        body: &mut Body,
    ) -> ExprId {
        let span = Self::body_expr_span(body, keys);
        let ty = Self::expr_ty(body, keys);
        let types = &self.ctx.krate.types;
        let key = match types.get(ty) {
            Some(Type::List(key)) => types.get(*key),
            _ => None,
        };
        if !matches!(key, Some(Type::String | Type::Unknown)) {
            // Keys of a type that no name has.
            return keys;
        }
        let object_ty = self.type_param_constraint_or_self(Self::expr_ty(body, object));
        let host = match self.ctx.krate.types.get(object_ty) {
            Some(Type::List(_) | Type::Tuple(_)) => Some("Array"),
            Some(Type::Function(_)) => Some("Function"),
            Some(Type::Dict(..) | Type::Class { .. } | Type::Union(_)) => Some("Object"),
            _ => None,
        };
        let object = host.map_or(object, |host| self.text_literal(host, span, body));
        let symbol = smelt_hir::LISTED_PROTOTYPE_MEMBERS_SYMBOL;
        self.internal_call(symbol, vec![keys, object], ty, span, body)
    }

    /// The call by which a module says that it installs the member of a
    /// prototype, or asks whether one is installed (`crate::prototype_members`).
    pub(in crate::lowering) fn installed_member_call(
        &mut self,
        call: &CallExpression<'_>,
        body: &mut Body,
    ) -> Option<ExprId> {
        let span = self.span(call.span.start, call.span.end);
        if let Some(function) = prototype_members::installs(call) {
            let ty = self.ctx.krate.types.intern(Type::Bool);
            let value = body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::Bool(true)),
                ty,
                span,
            });
            let is_asked = self.ctx.prototype_members.asked.contains(&function)
                || self
                    .ctx
                    .early_reads
                    .bindings
                    .get(&self.module_key)
                    .is_some_and(|bindings| bindings.contains(&function));
            if !is_asked {
                return Some(value);
            }
            let binding = QualifiedExport {
                module: self.module_key.clone(),
                name: function,
            };
            let item = self.evaluation_marker(&binding, span);
            return Some(body.push_expr(Expr {
                kind: ExprKind::GlobalSet { item, value },
                ty,
                span,
            }));
        }
        let function = prototype_members::asks_installed(call)?;
        let module = self.ctx.prototype_members.module_of(&function)?.clone();
        let binding = QualifiedExport {
            module,
            name: function,
        };
        let item = self.evaluation_marker(&binding, span);
        let ty = self.ctx.krate.types.intern(Type::Bool);
        Some(body.push_expr(Expr {
            kind: ExprKind::GlobalGet { item },
            ty,
            span,
        }))
    }

    /// Whether `test` asks for a member of a prototype that is always installed
    /// where `choice`, its call, stands.
    pub(in crate::lowering) fn always_installed(
        &self,
        test: &Expression<'_>,
        choice: &Expression<'_>,
    ) -> bool {
        let (Expression::CallExpression(test), Expression::CallExpression(call)) = (test, choice)
        else {
            return false;
        };
        prototype_members::asks_installed(test).is_some()
            && matches!(&call.callee, Expression::Identifier(callee)
                if prototype_members::is_member_function(&callee.name)
                    && !self
                        .ctx
                        .early_reads
                        .reads
                        .get(&self.module_key)
                        .is_some_and(|reads| reads.contains_key(&callee.span.start)))
    }

    /// The slot that says whether the declaration of `binding` was evaluated.
    fn evaluation_marker(&mut self, binding: &QualifiedExport, span: Span) -> ItemId {
        if let Some(marker) = self.ctx.evaluation_markers.get(binding) {
            return *marker;
        }
        let name = self.intern_synthesized_name(&format!(
            "smelt_initialized__{}__{}",
            binding.name.replace('.', "_"),
            self.ctx.krate.items.len()
        ));
        let ty = self.ctx.krate.types.intern(Type::Bool);
        let marker = self
            .ctx
            .krate
            .push_item(Item::MutableGlobal(MutableGlobalItem {
                name,
                ty,
                init: MutableGlobalInit::Literal(Literal::Bool(false)),
                visibility: Visibility::Public,
                span,
            }));
        self.ctx.evaluation_markers.insert(binding.clone(), marker);
        marker
    }

    /// The bindings of this module that an early read reads.
    pub(in crate::lowering) fn early_bindings(&self) -> BTreeSet<String> {
        self.ctx
            .early_reads
            .bindings
            .get(&self.module_key)
            .into_iter()
            .flatten()
            // The call of the marker sets that of a prototype member.
            .filter(|name| !prototype_members::is_member_function(name))
            .cloned()
            .collect()
    }

    /// Mark what `statement` declared as evaluated.
    pub(in crate::lowering) fn mark_evaluated(
        &mut self,
        statement: &Statement<'_>,
        body: &mut Body,
    ) {
        let span = self.statement_span(statement);
        for name in declared_names(statement) {
            self.mark_binding(&name, span, body);
        }
    }

    /// Mark the bindings `declarator` declares as evaluated, when it is the
    /// top-level declarator that initializes them: a binding is initialized
    /// where its own declarator ends, before the next one of its statement
    /// runs (`const a = 1, b = read()`).
    pub(in crate::lowering) fn mark_declarator_evaluated(
        &mut self,
        declarator: &VariableDeclarator<'_>,
        body: &mut Body,
    ) {
        if self.unmarked_bindings.is_empty() {
            return;
        }
        let Some(record) = self.ctx.module_graph.module(&self.module_key) else {
            return;
        };
        let names = declarator
            .id
            .get_binding_identifiers()
            .into_iter()
            .map(|binding| binding.name.to_string())
            .filter(|name| record.initialized_at(name, declarator.span.end))
            .collect::<Vec<_>>();
        let span = self.span(declarator.span.start, declarator.span.end);
        for name in names {
            self.mark_binding(&name, span, body);
        }
    }

    /// Mark the namespaces `statement` adds to: each is an object from its first
    /// statement on.
    pub(in crate::lowering) fn mark_namespaces_started(
        &mut self,
        statement: &Statement<'_>,
        body: &mut Body,
    ) {
        if self.unmarked_bindings.is_empty() {
            return;
        }
        let span = self.statement_span(statement);
        for name in declared_names(statement) {
            for (end, _) in name.match_indices('.') {
                if let Some(namespace) = name.get(..end)
                    && self.is_pure_namespace(namespace)
                {
                    self.mark_binding(namespace, span, body);
                }
            }
        }
    }

    /// Whether `name` is a namespace of this module that no class or function
    /// shares its name with.
    fn is_pure_namespace(&self, name: &str) -> bool {
        self.ctx
            .module_graph
            .module(&self.module_key)
            .is_some_and(|record| record.is_namespace(name))
    }

    /// Set the marker of this module's binding `name`, if an early read asks it
    /// and it is not set yet.
    fn mark_binding(&mut self, name: &str, span: Span, body: &mut Body) {
        if !self.unmarked_bindings.remove(name) {
            return;
        }
        let binding = QualifiedExport {
            module: self.module_key.clone(),
            name: name.to_owned(),
        };
        let item = self.evaluation_marker(&binding, span);
        let ty = self.ctx.krate.types.intern(Type::Bool);
        let value = body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::Bool(true)),
            ty,
            span,
        });
        let set = body.push_expr(Expr {
            kind: ExprKind::GlobalSet { item, value },
            ty,
            span,
        });
        body.push_stmt(Stmt::Expr(set));
    }
}

/// The visitor behind [`ModuleBuilder::certain_early_reads`]: it enters nothing
/// that is evaluated later, or only sometimes.
struct CertainReads<'r> {
    /// The early reads of the module.
    early: &'r BTreeMap<u32, EarlyRead>,
    /// Where each one found starts.
    found: Vec<u32>,
}

impl<'a> Visit<'a> for CertainReads<'_> {
    fn visit_identifier_reference(&mut self, reference: &IdentifierReference<'a>) {
        if self.early.contains_key(&reference.span.start) {
            self.found.push(reference.span.start);
        }
    }

    fn visit_function(&mut self, _: &oxc::ast::ast::Function<'a>, _: ScopeFlags) {}

    fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {}

    fn visit_class(&mut self, class: &Class<'a>) {
        if let Some(heritage) = &class.heritage {
            self.visit_expression(&heritage.expression);
        }
    }

    fn visit_conditional_expression(&mut self, conditional: &ConditionalExpression<'a>) {
        self.visit_expression(&conditional.test);
    }

    fn visit_logical_expression(&mut self, logical: &LogicalExpression<'a>) {
        self.visit_expression(&logical.left);
    }

    fn visit_assignment_expression(&mut self, assignment: &AssignmentExpression<'a>) {
        if assignment.operator.is_logical() {
            self.visit_assignment_target(&assignment.left);
        } else {
            walk::walk_assignment_expression(self, assignment);
        }
    }

    fn visit_chain_expression(&mut self, chain: &ChainExpression<'a>) {
        // What stands after the first `?.` may be skipped.
        let mut object = match &chain.expression {
            ChainElement::CallExpression(call) => &call.callee,
            ChainElement::TSNonNullExpression(asserted) => &asserted.expression,
            other => match other.as_member_expression() {
                Some(member) => member.object(),
                None => return,
            },
        };
        loop {
            object = match object {
                Expression::CallExpression(call) => &call.callee,
                Expression::TSNonNullExpression(asserted) => &asserted.expression,
                other => match other.as_member_expression() {
                    Some(member) => member.object(),
                    None => return self.visit_expression(other),
                },
            };
        }
    }
}

/// The values the top-level `statement` declares.
fn declared_names(statement: &Statement<'_>) -> Vec<String> {
    // `export default name` declares the default export, a copy of `name`.
    if let Statement::ExportDefaultDeclaration(export) = statement
        && let ExportDefaultDeclarationKind::Identifier(_) = &export.declaration
    {
        return vec![DEFAULT_EXPORT.to_owned()];
    }
    let declaration = match statement {
        Statement::ExportDeclaration(export) => Some(&export.declaration),
        other => other.as_declaration(),
    };
    match declaration {
        Some(Declaration::VariableDeclaration(variable)) => variable
            .declarations
            .iter()
            .flat_map(|declarator| declarator.id.get_binding_identifiers())
            .map(|binding| binding.name.to_string())
            .collect(),
        Some(declared) => declared
            .id()
            .map(|id| id.name.to_string())
            .into_iter()
            .collect(),
        None => Vec::new(),
    }
}
