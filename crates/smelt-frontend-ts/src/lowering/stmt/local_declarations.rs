//! Local declarations: `var`/`let`/`const` statements, `catch` bindings, and the
//! forward declarations a body needs before its statements run.

use crate::SmeltError;
use crate::lowering::ModuleBuilder;
use crate::lowering::body_arena::BodyArena;
use crate::lowering::erasure::NotNewErasure;
use crate::lowering::literal_record_uses::const_asserted;
use crate::lowering::presence_tested_locals::PresenceTest;
use oxc::ast::ast::{BindingPattern, Expression, Statement};
use smelt_hir::{Body, ErasureReason, FunctionType, LocalDecl, Pattern, Stmt, Type};
use std::collections::{HashMap, HashSet};

/// Whether a read of a module `var` or uninitialized `let` slot finds it
/// assigned whenever it runs (`absent_reads`).
enum SlotRead {
    /// Its assignment is proven: the read is the value of this binding.
    Proven(String),
    /// It is not: the refusal, unless the read's context is defined on
    /// `undefined`.
    Unproven(SmeltError),
}

impl ModuleBuilder<'_> {
    /// Lower a catch parameter to an optional HIR local binding.
    pub(in crate::lowering) fn catch_binding(
        &mut self,
        param: &oxc::ast::ast::CatchParameter<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::LocalId, SmeltError> {
        let BindingPattern::BindingIdentifier(binding) = &param.pattern else {
            return Err(SmeltError::unsupported(
                self.span(param.span.start, param.span.end),
                "destructured catch bindings are not lowered yet",
            ));
        };
        let ty = param
            .type_annotation
            .as_ref()
            .map(|annotation| self.ts_type_to_hir(&annotation.type_annotation))
            .transpose()?
            .unwrap_or_else(|| self.erase_with(ErasureReason::ExternalType, "catch binding"));
        let name = binding.name.as_str();
        let symbol = self.intern_source_name(name);
        let local = body.push_local(LocalDecl {
            name: Some(symbol),
            ty,
            mutable: false,
            span: self.span(binding.span.start, binding.span.end),
        });
        self.scope.bind(name.to_owned(), local);
        Ok(local)
    }

    /// Return whether an initializer needs its declaration binding before evaluation.
    ///
    /// A valid TypeScript initializer can refer to the binding receiving its
    /// result only through deferred execution, for example
    /// `const recursive = wrap(() => recursive())`. Temporarily making that
    /// binding visible lets the existing capture walk identify this case
    /// without assigning premature types to unrelated factory results.
    ///
    /// A function or class held by a `const` names that same value for good, which
    /// its own declaration path binds. One held by a `let` names the binding, which
    /// may hold another function by the time it is called.
    pub(in crate::lowering) fn initializer_needs_deferred_self_binding(
        &mut self,
        initializer: &Expression<'_>,
        name: &str,
        is_const: bool,
    ) -> bool {
        let names_its_value = is_const
            && matches!(
                initializer,
                Expression::ArrowFunctionExpression(_)
                    | Expression::FunctionExpression(_)
                    | Expression::ClassExpression(_)
            );
        !names_its_value && self.initializer_captures_own_binding(initializer, name)
    }

    /// Whether `initializer` reads the binding `name` it initializes from a
    /// closure (with `name` made visible for the walk, then restored).
    pub(in crate::lowering) fn initializer_captures_own_binding(
        &mut self,
        initializer: &Expression<'_>,
        name: &str,
    ) -> bool {
        let previous = self
            .scope
            .bind(name.to_owned(), smelt_hir::LocalId(u32::MAX));
        let mut captures = Vec::new();
        self.collect_expression_capture_names(initializer, &HashSet::new(), &mut captures);
        if let Some(previous) = previous {
            self.scope.bind(name.to_owned(), previous);
        } else {
            self.scope.unbind(name);
        }
        captures.iter().any(|capture| capture == name)
    }

    /// Predeclare function-local bindings an earlier statement already reads.
    ///
    /// Smelt lowers statements in source order, but JavaScript execution order
    /// is not source order: any function body runs when it is CALLED, so a
    /// closure written before a `const`/`let` may legitimately read it. Three
    /// shapes reach that:
    ///
    /// * a `const` arrow callback another closure in the same body calls;
    /// * an initializer that mentions the binding receiving its own result
    ///   (`const recursive = wrap(() => recursive())`);
    /// * any `const`/`let` a closure in an EARLIER statement of this same list
    ///   captures -- `const abort = () => clearTimeout(id); const id = setTimeout(..)`,
    ///   the shape es-toolkit's `timeout` uses to disarm its own timer. Without
    ///   the reservation the earlier read found no binding and fell through to
    ///   the module-global fallback, which FABRICATED an empty object for an
    ///   `unknown` type: `clearTimeout({})` cleared nothing, silently.
    ///
    /// This pass reserves the local; declaration lowering later fills in the
    /// runtime value, and the earlier closure captures it through the ordinary
    /// shared-cell capture path.
    fn predeclare_forward_referenced_locals(
        &mut self,
        statements: &[Statement<'_>],
        body: &mut Body,
    ) -> Result<(), SmeltError> {
        // A parameter a class evaluated more than once shares with this body
        // lives in a cell (`decls::shared_bindings`), as a `let` would.
        for (name, span) in self.source_facts.parameters_of(statements).to_vec() {
            self.share_binding_with_classes(&name, span, body)?;
        }
        self.predeclare_forward_referenced_locals_where(statements, body, false, None, |_, _| true)
    }

    /// Reserve, in a NESTED block (a block statement or a loop body), the
    /// `let`/`const` bindings that a closure earlier in the same block reads
    /// (`const read = () => later; let later = 1`). JavaScript binds them for
    /// the whole block, so the closure's read names the block's binding, which
    /// is in its temporal dead zone until the declaration runs (MIR's
    /// definite-assignment pass raises the `ReferenceError`). Only genuine
    /// forward reads are reserved here, and a reservation shadows a binding of
    /// the same name from an enclosing scope, as the block's own binding does;
    /// the caller closes the block's lexical scope.
    pub(in crate::lowering) fn predeclare_block_forward_reads<'s, 'src: 's>(
        &mut self,
        statements: impl IntoIterator<Item = &'s Statement<'src>> + Clone,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        self.declare_body_types_ahead(statements.clone());
        self.reserve_block_functions(statements.clone(), body, block)?;
        self.predeclare_forward_referenced_locals_where(
            statements,
            body,
            false,
            Some(block),
            |_, _| true,
        )
    }

    /// [`Self::predeclare_forward_referenced_locals`] over the declarations
    /// `lowers_as_local` accepts: a module body passes the statements it lowers
    /// into its own body, not the module-level arrows lifted to items.
    /// `self_binding_only` reserves only a binding whose initializer names it in
    /// a closure (`const h = setInterval(() => clearInterval(h))`).
    /// A module body asks for that alone: its arrow consts keep their own typed
    /// lowering, and a top-level function reading a later module binding reads
    /// the module global, not a local of the module body.
    pub(in crate::lowering) fn predeclare_forward_referenced_locals_where<'s, 'src: 's>(
        &mut self,
        statements: impl IntoIterator<Item = &'s Statement<'src>> + Clone,
        body: &mut Body,
        self_binding_only: bool,
        nested_block: Option<smelt_hir::BlockId>,
        lowers_as_local: impl Fn(&Self, &Statement<'_>) -> bool,
    ) -> Result<(), SmeltError> {
        let first_reads = self.first_capture_read_indices(statements.clone());
        for (index, statement) in statements.into_iter().enumerate() {
            if !lowers_as_local(self, statement) {
                continue;
            }
            let Statement::VariableDeclaration(decl) = statement else {
                continue;
            };
            let is_const = decl.kind == oxc::ast::ast::VariableDeclarationKind::Const;
            if !is_const && decl.kind != oxc::ast::ast::VariableDeclarationKind::Let {
                continue;
            }
            for declarator in &decl.declarations {
                let BindingPattern::BindingIdentifier(binding) = &declarator.id else {
                    continue;
                };
                let Some(initializer) = &declarator.init else {
                    continue;
                };
                // A module binding with a slot is stored and read there: a local
                // of the same name would be one nothing assigns.
                if self_binding_only && self.mutable_global_ref(&binding.name).is_some() {
                    continue;
                }
                // An initializer whose closure names the binding, as in `let t =
                // { stop() { t = null; } }`.
                let is_deferred_self_binding = self.initializer_needs_deferred_self_binding(
                    initializer,
                    binding.name.as_str(),
                    is_const,
                );
                // In a nested block (a loop body, a block statement) only a
                // SELF-RECURSIVE arrow is reserved: `const g = (x) => x <= 0 ?
                // 0 : g(x - 1)` names its own binding from its body, which does
                // not exist yet while the arrow lowers. Unreserved, the read fell
                // through to the unresolved-global fallback and the recursive
                // call returned `NaN`. The function-body path reserves every
                // const arrow, so it already covered this.
                let direct_arrow = match initializer {
                    Expression::ArrowFunctionExpression(arrow)
                        if is_const
                            && !self_binding_only
                            && (nested_block.is_none()
                                || self.initializer_captures_own_binding(
                                    initializer,
                                    binding.name.as_str(),
                                )) =>
                    {
                        Some(arrow)
                    }
                    _ => None,
                };
                let read_earlier = !self_binding_only
                    && direct_arrow.is_none()
                    && !is_deferred_self_binding
                    && first_reads
                        .get(binding.name.as_str())
                        .is_some_and(|first| *first < index);
                if direct_arrow.is_none() && !is_deferred_self_binding && !read_earlier {
                    continue;
                }
                if nested_block.is_none() && self.scope.is_bound(binding.name.as_str()) {
                    continue;
                }
                let annotated_ty = declarator
                    .type_annotation
                    .as_ref()
                    .map(|annotation| self.ts_type_to_hir(&annotation.type_annotation))
                    .transpose()?;
                let ty = if let Some(arrow) = direct_arrow {
                    self.local_arrow_function_type(arrow, annotated_ty)
                        .unwrap_or_else(|_| {
                            let unknown = self.erase_with(
                                ErasureReason::MissingAnnotation,
                                binding.name.as_str(),
                            );
                            let return_ty = self
                                .contextual_function_type(annotated_ty)
                                .map_or(unknown, |function| function.return_ty);
                            self.ctx.krate.types.intern(Type::Function(FunctionType {
                                is_async: arrow.r#async,
                                ..FunctionType::new(
                                    vec![unknown; arrow.params.items.len()],
                                    return_ty,
                                )
                            }))
                        })
                } else {
                    // An unannotated binding has the type the checker infers
                    // for its declaration (`let later = i + 1` is a `number`);
                    // only a binding the checker cannot answer for is erased.
                    annotated_ty
                        .or_else(|| self.checker_binding_type(binding.span.start, binding.span.end))
                        .unwrap_or_else(|| {
                            self.erase_with(ErasureReason::MissingAnnotation, binding.name.as_str())
                        })
                };
                let symbol = self.intern_source_name(binding.name.as_str());
                let local = body.push_local(LocalDecl {
                    name: Some(symbol),
                    ty,
                    // A block-entry binding is assigned once by its declaration.
                    mutable: !is_const || nested_block.is_some(),
                    span: self.span(binding.span.start, binding.span.end),
                });
                self.scope.bind(binding.name.as_str().to_owned(), local);
                if let Some(block) = nested_block {
                    self.push_block_entry_let(local, ty, body, block);
                }
                if read_earlier {
                    // The declaration must write into THIS slot: a second local
                    // would leave the earlier capture reading a slot nothing
                    // ever assigns. The arrow and self-binding shapes are
                    // already routed there by their own declaration paths
                    // (`local_arrow_callback_declaration` assigns a block-entry
                    // arrow binding rather than redeclaring it).
                    self.reserve_forward_local(local);
                }
            }
        }
        Ok(())
    }

    /// For every `let`/`const` name this statement list declares, the index of
    /// the first statement whose deferred code (a closure or a local function
    /// body) reads it.
    ///
    /// "Is `name` read by a statement before index `i`" is then
    /// `first < i`. Asking that per declaration (the previous shape) re-walked
    /// the whole prefix for every declaration, which is
    /// quadratic in the length of a function body (measured by
    /// `tests/compile_scaling.rs` in `smelt-codegen-rust`: a 1024-statement body
    /// spent two thirds of its frontend time here). This walks each statement
    /// once, with every candidate bound to the sentinel the per-name walk used.
    /// TypeScript rejects a plain use-before-declaration of a block-scoped
    /// binding, so an earlier reference that compiles is inside deferred code;
    /// the capture walk reports exactly the BOUND names such code reads, and
    /// whether it reports one name does not depend on whether another is
    /// bound, so each candidate's answer is the one the per-name walk gave.
    fn first_capture_read_indices<'s, 'src: 's>(
        &mut self,
        statements: impl IntoIterator<Item = &'s Statement<'src>> + Clone,
    ) -> HashMap<String, usize> {
        let mut candidates = Vec::new();
        for statement in statements.clone() {
            let Statement::VariableDeclaration(decl) = statement else {
                continue;
            };
            if decl.kind != oxc::ast::ast::VariableDeclarationKind::Const
                && decl.kind != oxc::ast::ast::VariableDeclarationKind::Let
            {
                continue;
            }
            for declarator in &decl.declarations {
                if let BindingPattern::BindingIdentifier(binding) = &declarator.id
                    && declarator.init.is_some()
                    && !candidates.contains(&binding.name.as_str())
                {
                    candidates.push(binding.name.as_str());
                }
            }
        }
        let mut first_reads = HashMap::new();
        if candidates.is_empty() {
            return first_reads;
        }
        let previous = candidates
            .iter()
            .map(|name| {
                (
                    *name,
                    self.scope
                        .bind((*name).to_owned(), smelt_hir::LocalId(u32::MAX)),
                )
            })
            .collect::<Vec<_>>();
        for (index, statement) in statements.into_iter().enumerate() {
            let mut captures = Vec::new();
            self.collect_statement_capture_names(statement, &HashSet::new(), &mut captures);
            self.collect_function_declaration_capture_names(statement, &mut captures);
            for capture in captures {
                if candidates.contains(&capture.as_str()) {
                    first_reads.entry(capture).or_insert(index);
                }
            }
        }
        for (name, previous) in previous.into_iter().rev() {
            if let Some(previous) = previous {
                self.scope.bind(name.to_owned(), previous);
            } else {
                self.scope.unbind(name);
            }
        }
        first_reads
    }

    /// Collect the enclosing names a local `function` DECLARATION's body reads.
    ///
    /// A hoisted local function is deferred code exactly as an arrow is: its
    /// body runs when it is called, so it may read a `const` declared below it.
    /// The shared capture walk does not descend into a function declaration --
    /// a function item is not a closure at every site that walk serves -- so
    /// the forward-reference pass descends itself. Its own parameters are
    /// excluded, since those are not enclosing names.
    fn collect_function_declaration_capture_names(
        &self,
        statement: &Statement<'_>,
        captures: &mut Vec<String>,
    ) {
        let Statement::FunctionDeclaration(function) = statement else {
            return;
        };
        let Some(function_body) = &function.body else {
            return;
        };
        let mut param_names = HashSet::new();
        for param in &function.params.items {
            let mut binding_names = Vec::new();
            Self::binding_pattern_names(&param.pattern, &mut binding_names);
            param_names.extend(binding_names);
        }
        if let Some(rest) = &function.params.rest {
            let mut binding_names = Vec::new();
            Self::binding_pattern_names(&rest.rest.argument, &mut binding_names);
            param_names.extend(binding_names);
        }
        for child in &function_body.statements {
            self.collect_statement_capture_names(child, &param_names, captures);
        }
    }

    /// Bind what the statements of a function or closure body name before its
    /// declaration: types, functions, then `const` and `let` bindings.
    pub(in crate::lowering) fn predeclare_body(
        &mut self,
        statements: &[Statement<'_>],
        body: &mut Body,
    ) -> Result<(), SmeltError> {
        self.predeclare_local_function_declarations(statements, body)?;
        self.predeclare_forward_referenced_locals(statements, body)
    }

    /// Predeclare nested function declarations before source-order statement lowering.
    ///
    /// JavaScript hoists `function name(...) {}` declarations within a function
    /// body. Reserving callable locals here lets earlier sibling functions call
    /// declarations that appear later in the same block.
    fn predeclare_local_function_declarations(
        &mut self,
        statements: &[Statement<'_>],
        body: &mut Body,
    ) -> Result<(), SmeltError> {
        // `const Foo = function () { … }` constructor bindings used with
        // `new`/`instanceof`/`Foo.prototype.x = …` in this block are synthesized
        // into classes here, before the binding is treated as a function value.
        self.synthesize_const_constructor_functions(statements)?;
        self.declare_body_types_ahead(statements);
        // Which sibling functions the block constructs, in one scoped walk of
        // the block for all of them.
        let sibling_names: HashSet<&str> = statements
            .iter()
            .filter_map(|statement| match statement {
                Statement::FunctionDeclaration(function) => {
                    function.id.as_ref().map(|id| id.name.as_str())
                }
                _ => None,
            })
            .collect();
        let mut constructed = HashSet::new();
        if !sibling_names.is_empty() {
            for statement in statements {
                constructed.extend(
                    crate::lowering::scoped_references::statement_name_uses(
                        statement,
                        &sibling_names,
                    )
                    .constructed,
                );
            }
        }
        for statement in statements {
            let Statement::FunctionDeclaration(function) = statement else {
                continue;
            };
            let Some(id) = &function.id else {
                continue;
            };
            if self.scope.is_bound(id.name.as_str()) {
                continue;
            }
            // A `function Foo(){}` used as `new Foo()` / `instanceof Foo` /
            // `Foo.prototype.x = …` in this block is a JavaScript constructor
            // function: synthesize a class for it instead of a plain local
            // function so the construction and prototype-chain sites resolve.
            if !self.classes.contains(id.name.as_str()) && constructed.contains(id.name.as_str()) {
                self.synthesize_constructor_function_class(function, statements)?;
                continue;
            }
            let fn_ty = self.provisional_local_function_type(function)?;
            let symbol = self.intern_source_name(id.name.as_str());
            let local = body.push_local(LocalDecl {
                name: Some(symbol),
                ty: fn_ty,
                mutable: false,
                span: self.span(id.span.start, id.span.end),
            });
            self.scope.bind(id.name.as_str().to_owned(), local);
        }
        Ok(())
    }

    /// The type a function declaration's local has until its body is lowered:
    /// the declared parameters, and the declared return or an unknown one.
    fn provisional_local_function_type(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
    ) -> Result<smelt_hir::TypeId, SmeltError> {
        let own = self.push_closure_function_type_parameter_scope(
            function.type_parameters.as_deref(),
            crate::lowering::ty::element_params::FunctionSignature::of_function(function),
        )?;
        let result = (|| {
            // The same ABI the declaration itself lowers to (see
            // `local_function_declaration`), so a call lowered before the
            // declaration statement already passes `Optional<T>` for a
            // defaulted parameter.
            let mut params = Vec::new();
            for param in &function.params.items {
                params.push(self.function_parameter_abi(param)?.0);
            }
            let required_params = Self::required_parameter_count(&function.params);
            let return_ty = function
                .return_type
                .as_ref()
                .map(|annotation| self.ts_type_to_hir(&annotation.type_annotation))
                .transpose()?
                .unwrap_or_else(|| {
                    // not a new erasure: provisional return, replaced by the
                    // inferred one once the body lowers
                    let unknown = self.unknown_type(NotNewErasure::ErasedUpstream);
                    if function.r#async {
                        self.ctx.krate.types.intern(Type::Future(unknown))
                    } else {
                        unknown
                    }
                });
            Ok(self.ctx.krate.types.intern(Type::Function(FunctionType {
                type_params: smelt_hir::own_params::listed(&own),
                required_params: Some(required_params),
                is_async: function.r#async,
                ..FunctionType::new(params, return_ty)
            })))
        })();
        self.pop_type_parameter_scope();
        result
    }

    /// Bind the functions a nested block declares.
    ///
    /// They are the block's own: none reuses the local of an enclosing function
    /// of its name, or of a sibling block's. A function that calls itself,
    /// directly or through another of the block, captures its binding before the
    /// declaration assigns it, so that binding exists from the block's entry.
    fn reserve_block_functions<'s, 'src: 's>(
        &mut self,
        statements: impl IntoIterator<Item = &'s Statement<'src>> + Clone,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        let functions: Vec<_> = statements
            .into_iter()
            .filter_map(|statement| match statement {
                Statement::FunctionDeclaration(function) if function.body.is_some() => {
                    let id = function.id.as_ref()?;
                    Some((id, function, statement))
                }
                _ => None,
            })
            .collect();
        // The capture walk reports names in scope, so each stands for a local
        // while the functions are read.
        for (id, ..) in &functions {
            self.scope.unbind(id.name.as_str());
            self.scope
                .bind(id.name.to_string(), smelt_hir::LocalId(u32::MAX));
        }
        let calls: HashMap<&str, HashSet<String>> = functions
            .iter()
            .map(|(id, _, statement)| {
                let mut captures = Vec::new();
                self.collect_function_declaration_capture_names(statement, &mut captures);
                (id.name.as_str(), captures.into_iter().collect())
            })
            .collect();
        for (id, ..) in &functions {
            self.scope.unbind(id.name.as_str());
        }
        for (id, function, _) in functions {
            let name = id.name.as_str();
            let mut reached = HashSet::new();
            let mut open = vec![name];
            while let Some(next) = open.pop() {
                let captured = calls.get(next).into_iter().flatten().map(String::as_str);
                open.extend(captured.filter(|called| reached.insert(*called)));
            }
            if !reached.contains(name) || self.classes.contains(name) {
                continue;
            }
            let ty = self.provisional_local_function_type(function)?;
            let symbol = self.intern_source_name(name);
            let local = body.push_local(LocalDecl {
                name: Some(symbol),
                ty,
                mutable: true,
                span: self.span(id.span.start, id.span.end),
            });
            self.scope.bind(name.to_owned(), local);
            self.push_block_entry_let(local, ty, body, block);
        }
        Ok(())
    }

    /// Declare `local` unassigned at the entry of `block`: its declaration
    /// further down assigns it.
    fn push_block_entry_let(
        &mut self,
        local: smelt_hir::LocalId,
        ty: smelt_hir::TypeId,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) {
        let pat = body.push_pattern(Pattern::Binding(local));
        body.push_stmt_to_block(
            block,
            Stmt::Let {
                pat,
                ty,
                value: None,
            },
        );
        body.unassigned_lets.push(local);
        self.mark_block_entry_local(local);
    }

    /// Lower a variable declaration statement.
    pub(in crate::lowering) fn variable_declaration(
        &mut self,
        decl: &oxc::ast::ast::VariableDeclaration<'_>,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        // An ambient declaration (`declare let process: …`) ASSERTS that the
        // host already provides the binding; it never creates one. Lowering it
        // as an ordinary declaration minted a runtime local seeded with the
        // declared type's default (`None` for an optional annotation), so
        // `typeof process !== 'undefined'` answered `false` before any host
        // lookup could happen. Reads of the name instead fall through to the
        // host/global resolution path in `expr::references`.
        if decl.declare {
            return Ok(());
        }
        // A block-local arrow or predicate-typed binding narrows its callers'
        // arguments exactly like a top-level one (see `type_predicates`).
        self.register_variable_type_predicates(decl);
        // The loop body leaves through `continue`s, so a declarator's bindings
        // are marked initialized when the next declarator starts.
        let mut evaluated = None;
        for declarator in &decl.declarations {
            if let Some(done) = evaluated.replace(declarator) {
                self.mark_declarator_evaluated(done, body);
            }
            if self.conditional_base_declarator(declarator, body, block)? {
                continue;
            }
            if self.assertion_view_declarator(decl.kind, declarator, body, block)? {
                continue;
            }
            // A module-level `let`/`var` binding lifted to a mutable global is
            // fully represented by its thread-local item (its literal
            // initializer is the cell's initial value), so lowering the SAME
            // source declaration — in the module body or replayed as top-level
            // test setup — must not re-declare it as a shadowing local. The
            // declaration is recognized by its binding span; a same-named
            // binding declared elsewhere (a function or block scope) has a
            // different span and still creates its ordinary shadowing local.
            if let BindingPattern::BindingIdentifier(binding) = &declarator.id
                && self.is_lifted_global_declarator(binding.name.as_str(), binding.span)
            {
                // A NON-literal initializer could not be lowered by the
                // classification pass (it runs before imports and function
                // items resolve), so this is where it happens: the expression
                // becomes a synthesized nullary initializer function the cell
                // calls lazily. A literal initializer is already stored on the
                // item and this is a no-op.
                if let Some(init) = &declarator.init
                    && !self.store_awaited_slot(binding, init, body, block)?
                {
                    self.lower_pending_mutable_global_init(binding.name.as_str(), init)?;
                    self.force_module_slot_init(binding.name.as_str(), binding.span, body, block);
                }
                continue;
            }
            if self.declares_shared_regexp(declarator) {
                continue;
            }
            // A pattern the module body stores in module slots is not evaluated
            // again where a test replays the declaration.
            let stored_pattern = self.is_stored_pattern(declarator);
            if stored_pattern && !self.in_module_body() {
                continue;
            }
            // A `const Foo = function () { … }` binding recognized as a
            // constructor function was already synthesized into a class during
            // the block prepass; its declarator contributes no runtime binding.
            if let BindingPattern::BindingIdentifier(binding) = &declarator.id
                && Self::const_constructor_function(declarator).is_some()
                && self.classes.contains(binding.name.as_str())
            {
                continue;
            }
            // `const Foo = class { … }` is a class declaration named `Foo`: it
            // lowers as one and contributes no runtime binding, exactly like the
            // constructor-function case above. Lowered as a value instead, the
            // binding held a placeholder instance and `new Foo()` erased into a
            // dynamic construction whose methods answered `null` (H68).
            if let Some((name, class)) = Self::const_class_expression(declarator) {
                // A module-level one replayed by a test is the class it was.
                let plain = self.intern_type_name(name);
                let lowered =
                    self.class_item_lowered_at(self.span(class.span.start, class.span.end));
                if self.classes.in_body() && lowered.is_none_or(|(_, symbol)| symbol != plain) {
                    self.shadow_outer_class_named(class, name);
                }
                let item = self.class_declaration_named(class, Some(name), Some(body))?;
                // A per-evaluation class (`decls::evaluation_statics`) builds
                // this evaluation's frame where it is declared, as a class
                // declaration does; the name then stands for that frame.
                self.touch_class_static_initializers(item, body, block);
                let owner = match self.item_ref(item) {
                    smelt_hir::Item::Class(owner) => Some(owner.name),
                    _ => None,
                };
                if let Some(owner) = owner
                    && let Some(evaluation) = self.ctx.evaluation_statics.get_mut(&owner)
                    && evaluation.binding.is_none()
                {
                    evaluation.binding = Some(name.to_owned());
                }
                self.evaluate_class_statics(item, class, body)?;
                continue;
            }
            // `const { placeholder } = partial;` destructures a static property off
            // a FUNCTION, which the ordinary record-destructuring path cannot type.
            // See `lowering::function_statics`.
            if self.destructure_function_statics(declarator, body, block)? {
                continue;
            }
            // `const g = globalThis;` records a local global-object alias so that
            // later `g.Object.keys(x)` / `"Map" in g` normalize and erase exactly
            // like the bare `globalThis` spelling. The alias is purely a
            // compile-time name-tracking aid; no HIR local is emitted because the
            // global object is never materialized in Phase 1. A `let` is allowed:
            // a later reassignment off the alias is handled where assignments are
            // lowered (the name is cleared), and a write *through* the alias stays
            // on the erasure denylist and produces an honest blocker.
            //
            // The same holds for the portable global-detection *chain*
            // (`(typeof globalThis === 'object' && globalThis) || (typeof window
            // === 'object' && window) || …`): the profile already folds it to the
            // one present global object, so a binding initialized by it aliases
            // the global object just as literally as `const g = globalThis;`. This
            // is the shape shipped by every "universal global" shim, so
            // recognizing only the bare spelling made the alias depend on which
            // spelling the source happened to use.
            if let BindingPattern::BindingIdentifier(binding) = &declarator.id
                && let Some(initializer) = &declarator.init
                && (self.expr_is_global_alias(initializer)
                    || self.expr_folds_to_global_alias(initializer))
            {
                self.imports
                    .mark_global_object_alias(binding.name.as_str().to_owned());
                continue;
            }
            // A `const f = (…) => …` arrow is an immutable closure local, sound
            // because a `const` can never be reassigned. A `let`/`var` arrow may
            // be reassigned later (`let cmp = defaultCmp; … cmp = other;`). Only lift
            // `const` arrows here; mutable-binding arrows fall through to the
            // general initializer path, which binds a mutable local holding the
            // arrow as a closure value so later reassignments lower to a plain
            // local write.
            if let BindingPattern::BindingIdentifier(binding) = &declarator.id
                && let Some(Expression::ArrowFunctionExpression(arrow)) = &declarator.init
                // Since oxc 0.147 the declaration kind lives on the parent
                // `VariableDeclaration`, not on each declarator.
                && decl.kind == oxc::ast::ast::VariableDeclarationKind::Const
            {
                let annotated_ty = declarator
                    .type_annotation
                    .as_ref()
                    .map(|annotation| self.ts_type_to_hir(&annotation.type_annotation))
                    .transpose()?;
                self.local_arrow_callback_declaration(
                    binding.name.as_str(),
                    binding.span.start,
                    binding.span.end,
                    arrow,
                    annotated_ty,
                    body,
                    block,
                )?;
                self.record_declared_callable_interface(binding.name.as_str(), annotated_ty);
                continue;
            }
            let annotated_ty = declarator
                .type_annotation
                .as_ref()
                .map(|annotation| self.ts_type_to_hir(&annotation.type_annotation))
                .transpose()?;
            // An unannotated `= []` takes the type TypeScript evolves it to
            // through later pushes, as if that were its annotation.
            let annotated_ty = match (&declarator.id, &declarator.init) {
                (
                    BindingPattern::BindingIdentifier(binding),
                    Some(Expression::ArrayExpression(array)),
                ) if annotated_ty.is_none() && array.elements.is_empty() => {
                    self.checker_evolved_type(binding.span.start, binding.span.end)
                }
                // So does a `let x = null`, by what is assigned to it; one that
                // holds anything is untyped.
                (BindingPattern::BindingIdentifier(binding), Some(_))
                    if annotated_ty.is_none()
                        && self.evolves(binding.span.start, binding.span.end) =>
                {
                    let evolved = self.checker_evolved_type(binding.span.start, binding.span.end);
                    Some(evolved.unwrap_or_else(|| {
                        self.erase_with(ErasureReason::ExplicitAny, "evolving variable")
                    }))
                }
                // An unannotated object or array literal takes the type
                // TypeScript inferred for the binding, as if that were its
                // annotation (`checker_literal_binding_type`).
                (BindingPattern::BindingIdentifier(binding), Some(init))
                    if annotated_ty.is_none()
                        && matches!(
                            const_asserted(init).unwrap_or(init),
                            Expression::ObjectExpression(_) | Expression::ArrayExpression(_)
                        ) =>
                {
                    self.checker_literal_binding_type(binding.span.start, binding.span.end)
                }
                _ => annotated_ty,
            };
            // Both shapes assign into a local reserved before this statement
            // list was lowered: an initializer that mentions its own binding,
            // and a binding a closure in an earlier statement already reads.
            let deferred_self_local = if let BindingPattern::BindingIdentifier(binding) =
                &declarator.id
                && let Some(local) = self.local_reserved_at(
                    binding.name.as_str(),
                    self.span(binding.span.start, binding.span.end),
                    body,
                )
                && (self.take_forward_local_reservation(local)
                    || declarator.init.as_ref().is_some_and(|initializer| {
                        self.initializer_needs_deferred_self_binding(
                            initializer,
                            binding.name.as_str(),
                            decl.kind == oxc::ast::ast::VariableDeclarationKind::Const,
                        )
                    })) {
                Some(local)
            } else {
                None
            };
            let mut provisional_self = None;
            let predeclared_self = if let BindingPattern::BindingIdentifier(binding) =
                &declarator.id
                && deferred_self_local.is_none()
                && matches!(declarator.init, Some(Expression::FunctionExpression(_)))
            {
                // not a new erasure: provisional self-binding while the initializer lowers
                let ty = annotated_ty
                    .unwrap_or_else(|| self.unknown_type(NotNewErasure::ErasedUpstream));
                let symbol = self.intern_source_name(binding.name.as_str());
                let local = body.push_local(LocalDecl {
                    name: Some(symbol),
                    ty,
                    mutable: false,
                    span: self.span(binding.span.start, binding.span.end),
                });
                provisional_self = Some(local);
                self.scope.bind(binding.name.as_str().to_owned(), local)
            } else {
                None
            };
            let annotated_ty = self.any_written_binding_type(declarator, annotated_ty);
            let exprs_before_initializer = body.exprs.len();
            // Postfix stores move after the binding only when no later part of
            // the initializer can observe them; otherwise each one stores where
            // JavaScript evaluates it (see `postfix_deferral`).
            let mut lower_init = |this: &mut Self| {
                declarator
                    .init
                    .as_ref()
                    .map(|init| {
                        let value = this.expression_with_hint(init, body, annotated_ty)?;
                        let list = this.iterated_list_at_slot(value, annotated_ty, body)?;
                        Ok(list.unwrap_or(value))
                    })
                    .transpose()
            };
            let (value_result, deferred_updates) = if declarator.init.as_ref().is_none_or(
                crate::lowering::postfix_deferral::initializer_can_defer_postfix_updates,
            ) {
                self.with_deferred_updates(lower_init)
            } else {
                (lower_init(self), Vec::new())
            };
            let value = value_result?;
            let is_const = decl.kind == oxc::ast::ast::VariableDeclarationKind::Const;
            let held = value
                .filter(|_| {
                    is_const && matches!(declarator.id, BindingPattern::BindingIdentifier(_))
                })
                .and_then(|value| self.primitive_cast(value, body));
            // Declared as what it claims to be, a claim is one as without the annotation.
            // So is a cast.
            let annotated_ty = annotated_ty.filter(|declared| {
                value.is_none_or(|value| {
                    (self.claimed_answer(value, body).is_none() && held.is_none())
                        || Self::expr_ty(body, value) != *declared
                })
            });
            let held = held.filter(|_| annotated_ty.is_none());
            let annotated_ty = if held.is_none() {
                let widened =
                    self.presence_widened_binding_type(declarator, annotated_ty, value, body);
                self.absent_read_widened_binding_type(widened, value, body)
            } else {
                None
            };
            let value =
                value.map(|value| self.keyed_read_into_optional_slot(value, annotated_ty, body));
            let value = value
                .map(|value| self.claim_held_by_binding((declarator, annotated_ty), value, body));
            let value = value.map(|value| {
                self.item_at_slot(value, annotated_ty, body)
                    .unwrap_or(value)
            });
            let value = value.map(|value| {
                if let (Some(held), BindingPattern::BindingIdentifier(binding)) =
                    (held, &declarator.id)
                {
                    let declared = self.span(binding.span.start, binding.span.end);
                    self.note_cast_view(declared, Self::expr_ty(body, value));
                    held
                } else if is_const {
                    self.collection_iterated_once(declarator, value, body)
                } else {
                    value
                }
            });
            if let BindingPattern::BindingIdentifier(binding) = &declarator.id
                && value.is_none()
                && let Some(previous) = predeclared_self
            {
                self.scope.bind(binding.name.as_str().to_owned(), previous);
            }
            match (deferred_self_local, value) {
                (Some(local), Some(value)) => {
                    let local_index = usize::try_from(local.0).map_err(|err| {
                        SmeltError::unsupported(
                            self.span(declarator.span.start, declarator.span.end),
                            format!("deferred callable local id does not fit in usize: {err}"),
                        )
                    })?;
                    let ty = body
                        .locals
                        .get(local_index)
                        .ok_or_else(|| {
                            SmeltError::unsupported(
                                self.span(declarator.span.start, declarator.span.end),
                                "deferred callable local is missing from its function body",
                            )
                        })?
                        .ty;
                    if self.is_block_entry_local(local) {
                        // Declared at its block's entry: the declaration
                        // initializes that binding.
                        let span = self.span(declarator.span.start, declarator.span.end);
                        let target = body.push_expr(smelt_hir::Expr {
                            kind: smelt_hir::ExprKind::Local(local),
                            ty,
                            span,
                        });
                        body.push_stmt_to_block(block, Stmt::Assign { target, value });
                    } else {
                        let pat = body.push_pattern(Pattern::Binding(local));
                        body.push_stmt_to_block(
                            block,
                            Stmt::Let {
                                pat,
                                ty,
                                value: Some(value),
                            },
                        );
                    }
                }
                (_, value) => {
                    self.binding_declaration(
                        &declarator.id,
                        value,
                        annotated_ty,
                        matches!(decl.kind, oxc::ast::ast::VariableDeclarationKind::Let),
                        body,
                        block,
                    )?;
                    if let (BindingPattern::BindingIdentifier(binding), Some(provisional)) =
                        (&declarator.id, provisional_self)
                    {
                        self.assign_provisional_self(
                            binding.name.as_str(),
                            provisional,
                            exprs_before_initializer,
                            body,
                            block,
                        );
                    }
                }
            }
            if let BindingPattern::BindingIdentifier(binding) = &declarator.id {
                self.record_declared_callable_interface(binding.name.as_str(), annotated_ty);
            }
            for update in deferred_updates {
                body.push_stmt_to_block(block, update);
            }
            for binding in declarator.id.get_binding_identifiers() {
                self.share_binding_with_classes(binding.name.as_str(), binding.span, body)?;
            }
            if stored_pattern {
                self.store_declared_slots(declarator, body, block);
            }
        }
        if let Some(done) = evaluated {
            self.mark_declarator_evaluated(done, body);
        }
        Ok(())
    }

    /// Assign the provisional self-binding of `const name = function () {..}`
    /// once the declaration has bound `name`, when the function captured it.
    ///
    /// The function expression's body may name its own binding (a recursive
    /// call, `this instanceof name`), but that binding does not exist while the
    /// initializer lowers, so the body captures a provisional local instead.
    /// The declaration then binds `name` to a local of its own. Before this,
    /// nothing ever assigned the provisional one, so the function read a slot
    /// its declaration never filled: a default value stood in for itself
    /// (es-toolkit's `curry` tested `this instanceof null`). JavaScript's
    /// binding holds the function by the time the body can run, so the
    /// provisional local is assigned the declared value right after the
    /// declaration. A function that never names itself is left alone.
    fn assign_provisional_self(
        &self,
        name: &str,
        provisional: smelt_hir::LocalId,
        first_initializer_expr: usize,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) {
        let captured = body
            .exprs
            .get(first_initializer_expr..)
            .is_some_and(|exprs| {
                exprs.iter().any(|expr| {
                    matches!(&expr.kind, smelt_hir::ExprKind::Closure(closure)
                    if closure.captures.iter().any(|capture| capture.source_local == provisional))
                })
            });
        let Some(declared) = self
            .scope
            .lookup(name)
            .filter(|declared| *declared != provisional)
        else {
            return;
        };
        if !captured {
            return;
        }
        let (Some(declared_decl), Some(provisional_decl)) =
            (body.local_at(declared), body.local_at(provisional))
        else {
            return;
        };
        let (declared_ty, provisional_ty, span) =
            (declared_decl.ty, provisional_decl.ty, provisional_decl.span);
        let value = body.push_expr(smelt_hir::Expr {
            kind: smelt_hir::ExprKind::Local(declared),
            ty: declared_ty,
            span,
        });
        let pat = body.push_pattern(Pattern::Binding(provisional));
        body.push_stmt_to_block(
            block,
            Stmt::Let {
                pat,
                ty: provisional_ty,
                value: Some(value),
            },
        );
    }

    /// The declared type of a local the program assigns a keyed read and
    /// tests for presence: `T | undefined` in place of an always-truthy `T`.
    ///
    /// See `lowering::presence_tested_locals` for why such a local must be able
    /// to hold the absent value. The widened type is taken from the annotation
    /// when there is one and from the initializer otherwise; a type that is
    /// already nullishable is left alone, and so is one with falsy inhabitants
    /// (whose Rust defaults already read as falsy) unless the program compares
    /// the local with `undefined`/`null` explicitly.
    fn any_written_binding_type(
        &mut self,
        declarator: &oxc::ast::ast::VariableDeclarator<'_>,
        annotated_ty: Option<smelt_hir::TypeId>,
    ) -> Option<smelt_hir::TypeId> {
        let BindingPattern::BindingIdentifier(binding) = &declarator.id else {
            return annotated_ty;
        };
        if !self.any_written_bindings.contains(&binding.span.start) {
            return annotated_ty;
        }
        let declared = annotated_ty?;
        let span = self.span(binding.span.start, binding.span.end);
        Some(self.erased_element_type(declared, span))
    }

    /// `ty` with its element erased when it is a record or list of a concrete
    /// element (`Record<string, unknown[]>` -> `Record<string, unknown>`):
    /// the slot of a value written with `any` (see
    /// `lowering::any_written_locals`). Any other type is returned unchanged.
    pub(in crate::lowering) fn erased_element_type(
        &mut self,
        ty: smelt_hir::TypeId,
        span: smelt_hir::Span,
    ) -> smelt_hir::TypeId {
        let element = match self.ctx.krate.types.get(ty).cloned() {
            Some(Type::Dict(key, value)) => Some((Some(key), value)),
            Some(Type::List(item)) => Some((None, item)),
            _ => None,
        };
        let Some((key, value)) = element else {
            return ty;
        };
        if matches!(self.ctx.krate.types.get(value), Some(Type::Unknown)) {
            return ty;
        }
        // The source's `any` is the boundary: the slot holds whatever value
        // was written (see `lowering::any_written_locals`).
        let erased = self.erase_at(
            ErasureReason::DynamicOperator,
            span,
            "element written with `any`",
        );
        self.ctx
            .krate
            .types
            .intern(key.map_or(Type::List(erased), |key| Type::Dict(key, erased)))
    }

    /// The type of a local the program gives a value that may be absent and
    /// tests for presence.
    fn presence_widened_binding_type(
        &mut self,
        declarator: &oxc::ast::ast::VariableDeclarator<'_>,
        annotated_ty: Option<smelt_hir::TypeId>,
        value: Option<smelt_hir::ExprId>,
        body: &Body,
    ) -> Option<smelt_hir::TypeId> {
        let BindingPattern::BindingIdentifier(binding) = &declarator.id else {
            return annotated_ty;
        };
        let Some(test) = self
            .presence_tests
            .widened
            .get(&binding.span.start)
            .copied()
        else {
            return annotated_ty;
        };
        // A claim is held as what was answered, which can be missing.
        if annotated_ty.is_none()
            && value.is_some_and(|value| self.claimed_answer(value, body).is_some())
        {
            return None;
        }
        // `x!` of a value whose type has no absent case asserts nothing, and a
        // value converted to its type (`args[1] as Node[]` of an erased `args`)
        // is one. Only a list element can be missing without its type saying so.
        if let Some(value) = value
            && (matches!(test, PresenceTest::Object | PresenceTest::HandedOver)
                || matches!(
                    declarator.init,
                    Some(
                        Expression::TSNonNullExpression(_) | Expression::StaticMemberExpression(_)
                    )
                ))
            && !self.is_nullishable_type(Self::expr_ty(body, value))
            && !Self::reads_element(value, body)
        {
            return annotated_ty;
        }
        let Some(declared) = annotated_ty.or_else(|| value.map(|value| Self::expr_ty(body, value)))
        else {
            return annotated_ty;
        };
        let declaration = self.span(binding.span.start, binding.span.end);
        if self.is_nullishable_type(declared) || !self.test_needs_absence(declared, test) {
            if matches!(
                test,
                PresenceTest::HandedOver | PresenceTest::TestedAndHandedOver
            ) && self.ctx.krate.types.get(declared) == Some(&Type::Float)
            {
                self.note_hole_local(declaration);
            }
            return annotated_ty;
        }
        self.note_absent_local(declaration);
        Some(
            self.ctx
                .krate
                .types
                .intern(Type::Optional(declared, smelt_hir::Absence::Undefined)),
        )
    }

    /// The type of a binding initialized from a read of a static that is
    /// `undefined` until assigned (`HirCtx::absent_static_storage`).
    ///
    /// `class Box { static x: number; }` passes `tsc`, which types `Box.x` as
    /// `number`, yet JavaScript reads `undefined` there until something
    /// assigns it: `const y: number = Box.x` holds `undefined`, prints
    /// `undefined`, is `=== undefined`, has `typeof` `"undefined"` and makes
    /// `y + 1` `NaN`. The storage is already `T | undefined`; narrowing the
    /// read to the binding's `T` could only panic or invent a value. So the
    /// binding keeps the storage's type, the declared `T` widened with
    /// `undefined`, and every later use sees the absent case through the
    /// ordinary optional rules (arithmetic takes `ToNumber(undefined)`).
    ///
    /// Only such a read widens: a declared type that already admits
    /// `undefined` (or an erased one, which represents it) is left alone, and
    /// so is a binding whose initializer is anything else.
    fn absent_read_widened_binding_type(
        &mut self,
        annotated_ty: Option<smelt_hir::TypeId>,
        value: Option<smelt_hir::ExprId>,
        body: &Body,
    ) -> Option<smelt_hir::TypeId> {
        let Some(value) = value.filter(|value| self.reads_absent_value(body, *value)) else {
            return annotated_ty;
        };
        let value_ty = Self::expr_ty(body, value);
        let Some(Type::Optional(present, _)) = self.ctx.krate.types.get(value_ty).cloned() else {
            return annotated_ty;
        };
        let declared = annotated_ty.unwrap_or(present);
        // `const p: P | null = record[key]`: the missing key is `undefined`,
        // which is neither a `P` nor `null`.
        if matches!(
            smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, declared),
            (_, false, true)
        ) {
            return Some(smelt_hir::type_normalize::admit_undefined(
                &mut self.ctx.krate.types,
                declared,
            ));
        }
        if self.is_nullishable_type(declared)
            || matches!(
                self.ctx.krate.types.get(declared),
                Some(Type::Unknown | Type::TypeParam { .. } | Type::Mapped(_))
            )
        {
            return annotated_ty;
        }
        // The absences the value has: `text.match(pattern)!` is never `undefined`.
        let (_, undefined, null) =
            smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, value_ty);
        Some(smelt_hir::type_normalize::rebuild_optional(
            &mut self.ctx.krate.types,
            declared,
            undefined,
            null,
        ))
    }

    /// `value` converted for a slot of type `slot` that cannot hold
    /// `undefined`, when `value` reads a static that is `undefined` until
    /// assigned (`HirCtx::absent_static_storage`) and the slot is a
    /// primitive TypeScript types the same: a parameter, a return value, an
    /// assigned property.
    ///
    /// A binding widens instead (`Self::absent_read_widened_binding_type`),
    /// but these slots are typed by their declaration elsewhere. There the
    /// value takes the conversion JavaScript applies to `undefined` wherever
    /// it is used as that primitive: `ToNumber` is `NaN`, `ToString` is
    /// `"undefined"`, `ToBoolean` is `false`, which is what every arithmetic,
    /// concatenation and condition over it observes. (`typeof` and
    /// `=== undefined` on the slot itself answer as for the primitive; the
    /// slot's type is fixed by its own declaration.) Panicking, or inventing
    /// `0`/`""`, matches no use at all. Any other value, or slot, is
    /// returned unchanged.
    ///
    /// A read of a module `var` or uninitialized `let` is not converted: it
    /// compiles as the value where `absent_reads` proves the binding assigned
    /// whenever it runs, and is refused otherwise (`SmeltError::absent_read`).
    pub(in crate::lowering) fn absent_static_at_slot(
        &mut self,
        value: smelt_hir::ExprId,
        slot: Option<smelt_hir::TypeId>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let Some(slot) = slot else {
            return Ok(value);
        };
        if !self.reads_absent_value(body, value) {
            return Ok(value);
        }
        let value = self.unnarrowed_at_slot(value, slot, body).unwrap_or(value);
        let Some(Type::Optional(present, _)) = self
            .ctx
            .krate
            .types
            .get(Self::expr_ty(body, value))
            .cloned()
        else {
            return Ok(value);
        };
        let admits_absent = self.admits_absent(slot);
        // An unproven read of a module `var` or uninitialized `let`: kept, as
        // `undefined`, only at a slot whose own type admits it (a type
        // parameter, or a mapped type over one, may stand for a type that does
        // not); refused otherwise.
        if let Some(error) = self.take_unproven_read(body, value) {
            let admits_undefined = self.is_nullishable_type(slot)
                || matches!(
                    self.ctx.krate.types.get(slot),
                    Some(Type::Unknown | Type::None(_))
                );
            return if admits_undefined {
                Ok(value)
            } else {
                Err(error)
            };
        }
        // A slot of another type (a generic parameter, a wider union) takes the
        // present value through its ordinary conversion, which has no place for
        // a missing record entry either.
        if present != slot && !self.record_read_may_miss(body, value) {
            return Ok(value);
        }
        if admits_absent {
            // A slot that can hold an absent value keeps it: a `T | null` as
            // its absent case, an erased value or `T` as `undefined`.
            return Ok(value);
        }
        // What is left is a class static nothing assigned yet, or a missing
        // record entry: JavaScript's conversion of `undefined` for a
        // primitive, a `TypeError` for an object.
        let fallback = match self.ctx.krate.types.get(present) {
            Some(Type::Float) => smelt_hir::Literal::Float(f64::NAN),
            Some(Type::String) => smelt_hir::Literal::String("undefined".to_owned()),
            Some(Type::Bool) => smelt_hir::Literal::Bool(false),
            // No use of an absent object does anything but throw.
            _ => {
                return Ok(self.present_value(value, &crate::context::ObjectUse::Read(None), body));
            }
        };
        let span = body
            .expr_at(value)
            .map_or_else(|| self.span(0, 0), |expr| expr.span);
        let fallback = body.push_expr(smelt_hir::Expr {
            kind: smelt_hir::ExprKind::Literal(fallback),
            ty: present,
            span,
        });
        Ok(body.push_expr(smelt_hir::Expr {
            kind: smelt_hir::ExprKind::OptionalCoalesce {
                optional: value,
                fallback,
            },
            ty: present,
            span,
        }))
    }

    /// The value of the module slot `item` where the program uses it: what the
    /// slot holds, at the type it stands for when it is an assertion view
    /// (`lowering::assertion_views`).
    pub(in crate::lowering) fn module_binding_value(
        &mut self,
        item: smelt_hir::ItemId,
        ty: smelt_hir::TypeId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let value = self.module_global_read(item, ty, span, body);
        let Some(asserted) = self.ctx.assertion_view_slots.get(&item).copied() else {
            return value;
        };
        if self.is_claim(ty, asserted) {
            let claimed = self.claim_at((span.start, span.end), asserted);
            return self.claim(value, claimed, span, body);
        }
        body.push_expr(smelt_hir::Expr {
            kind: smelt_hir::ExprKind::UnknownCast {
                value,
                target: asserted,
            },
            ty: asserted,
            span,
        })
    }

    /// `value`, a record entry flow analysis narrowed or a choice of one, as a
    /// slot of type `slot` takes it: at its declared type, when the slot takes
    /// every value of that. `None` where nothing was narrowed, or the slot needs
    /// the narrow type.
    ///
    /// `smelt_mir`'s `passes::wide_reads` does the same for any other place. An
    /// entry may be missing, which its slot converts here, by its type.
    pub(in crate::lowering) fn unnarrowed_at_slot(
        &mut self,
        value: smelt_hir::ExprId,
        slot: smelt_hir::TypeId,
        body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        if let Some(place) = body.flow_narrowed(value) {
            return self
                .takes_present(slot, Self::expr_ty(body, place))
                .then_some(place);
        }
        let expr = body.expr_at(value)?;
        let span = expr.span;
        let smelt_hir::ExprKind::Conditional {
            cond,
            then_expr,
            else_expr,
        } = expr.kind
        else {
            return None;
        };
        let branches = [then_expr, else_expr].map(|branch| {
            let unnarrowed = self.unnarrowed_at_slot(branch, slot, body);
            let fits = self.takes_present(slot, Self::expr_ty(body, branch));
            (unnarrowed, unnarrowed.or_else(|| fits.then_some(branch)))
        });
        let [(then_read, Some(then_wide)), (else_read, Some(else_wide))] = branches else {
            return None;
        };
        then_read.or(else_read)?;
        let present = smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, slot).0;
        let ty = smelt_hir::type_normalize::rebuild_optional(
            &mut self.ctx.krate.types,
            present,
            true,
            false,
        );
        Some(body.push_expr(smelt_hir::Expr {
            kind: smelt_hir::ExprKind::Conditional {
                cond,
                then_expr: then_wide,
                else_expr: else_wide,
            },
            ty,
            span,
        }))
    }

    /// Whether a slot of type `slot` holds every present value of type `held`.
    fn takes_present(&self, slot: smelt_hir::TypeId, held: smelt_hir::TypeId) -> bool {
        let taken = self.arms_of(slot);
        self.arms_of(held).iter().all(|arm| taken.contains(arm))
    }

    /// Whether a slot of type `slot` can hold an absent value.
    pub(in crate::lowering) fn admits_absent(&self, slot: smelt_hir::TypeId) -> bool {
        self.is_nullishable_type(slot)
            || matches!(
                self.ctx.krate.types.get(slot),
                Some(Type::TypeParam { .. } | Type::Mapped(_) | Type::Unknown | Type::None(_))
            )
    }

    /// `expression` lowered for a slot of type `slot` typed by its own
    /// declaration: a list element, an object literal's property, a closure's
    /// result, a parameter property.
    ///
    /// An absent value throws there ([`Self::present_at_slot`]).
    pub(in crate::lowering) fn expression_at_slot(
        &mut self,
        expression: &Expression<'_>,
        body: &mut Body,
        slot: Option<smelt_hir::TypeId>,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let value = self.expression_with_hint(expression, body, slot)?;
        let value = self
            .iterated_list_at_slot(value, slot, body)?
            .unwrap_or(value);
        Ok(self.present_at_slot(value, slot, body))
    }

    /// `expression` lowered for a property of an object literal, of type `slot`: a missing
    /// entry converts there as an argument does ([`Self::missing_at_slot`]). What a closure
    /// answers stays missing, for its caller to test.
    pub(in crate::lowering) fn property_at_slot(
        &mut self,
        expression: &Expression<'_>,
        body: &mut Body,
        slot: Option<smelt_hir::TypeId>,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let value = self.expression_at_slot(expression, body, slot)?;
        self.missing_at_slot(value, slot, body)
    }

    /// `value`, checked by [`Self::present_at_slot`], with a missing entry converted as
    /// an argument's is ([`Self::absent_static_at_slot`]). A read of a variable that may
    /// not be assigned yet stays as it is: what takes the literal accepts or refuses it.
    pub(in crate::lowering) fn missing_at_slot(
        &mut self,
        value: smelt_hir::ExprId,
        slot: Option<smelt_hir::TypeId>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        if self.is_unproven_read(body, value) {
            return Ok(value);
        }
        self.absent_static_at_slot(value, slot, body)
    }

    /// A read of the module global `item` (of type `ty`) at `span`.
    ///
    /// A module `var` or uninitialized `let` (`HirCtx::unassigned_module_slots`)
    /// is `undefined` until assigned, which its type does not say. Where
    /// `absent_reads` proves it assigned whenever the read runs, the read is the
    /// present value; the run-time check that stays behind throws rather than
    /// inventing a value, so a hole in a proof fails loudly. An unproven read
    /// keeps the absent case where its context is defined on `undefined` and
    /// lowers as Node behaves (`AssignmentProofs::defined_on_undefined`), and
    /// throws JavaScript's `TypeError` where the source uses it as an object.
    /// Anywhere else it is pending: a consumer that handles the absent value
    /// as JavaScript does clears it (`Self::take_unproven_read`), and the
    /// module is refused for every read left (`SmeltError::absent_read`).
    pub(in crate::lowering) fn module_global_read(
        &mut self,
        item: smelt_hir::ItemId,
        ty: smelt_hir::TypeId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let read = body.push_expr(smelt_hir::Expr {
            kind: smelt_hir::ExprKind::GlobalGet { item },
            ty,
            span,
        });
        if self.own_module_global(item) && self.assignment_proofs.only_written.contains(&span.start)
        {
            return read;
        }
        let Some(proof) = self.slot_read_proof(item, span) else {
            return read;
        };
        let present = smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, ty).0;
        let present_value = |message: String, target: &mut Body| {
            target.push_expr(smelt_hir::Expr {
                kind: smelt_hir::ExprKind::PresentValue {
                    value: read,
                    message: message.into(),
                },
                ty: present,
                span,
            })
        };
        match proof {
            SlotRead::Proven(name) => {
                present_value(format!("`{name}` was read before it was assigned"), body)
            }
            SlotRead::Unproven(_)
                if self
                    .assignment_proofs
                    .defined_on_undefined
                    .contains(&(span.start, span.end)) =>
            {
                read
            }
            SlotRead::Unproven(error) => {
                if let Some(object_use) = self.object_position(span) {
                    return present_value(object_use.message(smelt_hir::Absence::Undefined), body);
                }
                self.unproven_reads
                    .insert((span.start, span.end, read.0), error);
                read
            }
        }
    }

    /// The pending refusal of `value`, cleared: its consumer handles the
    /// absent value as JavaScript does, or refuses it itself.
    pub(in crate::lowering) fn take_unproven_read(
        &mut self,
        body: &Body,
        value: smelt_hir::ExprId,
    ) -> Option<SmeltError> {
        let expr = body.expr_at(value)?;
        self.unproven_reads
            .remove(&(expr.span.start, expr.span.end, value.0))
    }

    /// Whether `value` is an unproven read still pending.
    pub(in crate::lowering) fn is_unproven_read(
        &self,
        body: &Body,
        value: smelt_hir::ExprId,
    ) -> bool {
        body.expr_at(value).is_some_and(|expr| {
            self.unproven_reads
                .contains_key(&(expr.span.start, expr.span.end, value.0))
        })
    }

    /// Refuse every unproven read no consumer cleared, in source order.
    pub(in crate::lowering) fn report_unproven_reads(&mut self, errors: &mut Vec<SmeltError>) {
        let mut pending: Vec<_> = self.unproven_reads.drain().collect();
        pending.sort_by_key(|(key, _)| *key);
        let mut seen = HashSet::new();
        errors.extend(
            pending
                .into_iter()
                .filter(|((start, end, _), _)| seen.insert((*start, *end)))
                .map(|(_, error)| error),
        );
    }

    /// Whether `item` is a global of the module being lowered.
    fn own_module_global(&self, item: smelt_hir::ItemId) -> bool {
        self.global_name(item)
            .is_some_and(|name| self.mutable_global_items.get(&name) == Some(&item))
    }

    /// The source name of the module global `item`.
    fn global_name(&self, item: smelt_hir::ItemId) -> Option<String> {
        let smelt_hir::Item::MutableGlobal(global) = usize::try_from(item.0)
            .ok()
            .and_then(|index| self.ctx.krate.items.get(index))?
        else {
            return None;
        };
        let symbols = &self.ctx.krate.symbols;
        Some(
            symbols
                .source(global.name)
                .or_else(|| symbols.get(global.name))
                .unwrap_or("<binding>")
                .to_owned(),
        )
    }

    /// Whether a read at `span` of the module global `item` is a read of a
    /// module `var` or uninitialized `let` slot
    /// (`HirCtx::unassigned_module_slots`), and if so whether its assignment
    /// is proven where it runs (`absent_reads`).
    fn slot_read_proof(&self, item: smelt_hir::ItemId, span: smelt_hir::Span) -> Option<SlotRead> {
        if !self.ctx.unassigned_module_slots.contains(&item) {
            return None;
        }
        let smelt_hir::Item::MutableGlobal(global) = usize::try_from(item.0)
            .ok()
            .and_then(|index| self.ctx.krate.items.get(index))?
        else {
            return None;
        };
        let name = self.global_name(item)?;
        let own = self.own_module_global(item);
        let declared = if own {
            let (line, column) = self.line_column(global.span.start);
            format!("declared at line {line}, column {column}")
        } else {
            "declared in another module".to_owned()
        };
        let reason = match self.assignment_proofs.proof(span.start) {
            Ok(()) => return Some(SlotRead::Proven(name)),
            Err(reason) => reason,
        };
        Some(SlotRead::Unproven(SmeltError::absent_read(
            span, &name, &declared, reason,
        )))
    }

    /// Whether `value` may be `undefined` although its source type hides it: a
    /// static nothing assigned yet, or a missing record entry.
    fn reads_absent_value(&self, body: &Body, value: smelt_hir::ExprId) -> bool {
        self.reads_absent_static(body, value) || self.record_read_may_miss(body, value)
    }

    /// Whether `value` reads a static whose declared type hides that it is
    /// `undefined` until assigned: its module-global storage, or its field in
    /// a per-evaluation class's statics frame.
    pub(in crate::lowering) fn reads_absent_static(
        &self,
        body: &Body,
        value: smelt_hir::ExprId,
    ) -> bool {
        let Some(expr) = body.expr_at(value) else {
            return false;
        };
        match &expr.kind {
            smelt_hir::ExprKind::GlobalGet { item } => {
                self.ctx.absent_static_storage.contains(item)
            }
            smelt_hir::ExprKind::Field { receiver, field } => matches!(
                self.ctx.krate.types.get(Self::expr_ty(body, *receiver)),
                Some(Type::Class { name, .. }) if self.ctx.absent_frame_fields.contains(&(*name, *field))
            ),
            _ => false,
        }
    }

    /// Remember that a local was declared at a callable-interface type.
    ///
    /// The annotation on `const debounced: DebounceFunction<TArgs> = …` is the
    /// only place that says which struct the property writes collected onto that
    /// local belong to. A value that leaves through a position with a type hint
    /// (an annotated return, an annotated parameter) rediscovers it from the
    /// hint, but a `return` from a function with an *inferred* return type has
    /// no hint at all — without this the collected writes would be dropped. Only
    /// a callable interface is recorded; every other annotation is irrelevant to
    /// the callable-object construction and is ignored.
    pub(in crate::lowering) fn record_declared_callable_interface(
        &mut self,
        name: &str,
        annotated_ty: Option<smelt_hir::TypeId>,
    ) {
        let Some(annotated_ty) = annotated_ty else {
            return;
        };
        if !self.type_is_callable_interface(annotated_ty) {
            return;
        }
        let Some(local) = self.scope.lookup(name) else {
            return;
        };
        self.scope
            .record_callable_local_interface(local, annotated_ty);
    }
}
