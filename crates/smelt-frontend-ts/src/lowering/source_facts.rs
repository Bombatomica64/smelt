//! Name facts read from a module's AST once, before lowering.
//!
//! Lowering often asks about a declaration or a read that sits later in the
//! file than the question, so the registries cannot answer yet. [`SourceFacts`]
//! answers those questions from the parsed program: a name in a comment or a
//! string is no declaration, and `class URLParser` does not declare `URL`.

use std::collections::{HashMap, HashSet};

use crate::program_facts::declared_private_names;
use oxc::ast::ast::{
    BindingPattern, Class, Declaration, Expression, Function, IdentifierReference,
    MethodDefinition, MethodDefinitionKind, ObjectProperty, Program, PropertyDefinition,
    PropertyKey, PropertyKind, Statement, TSEnumDeclaration, TSInterfaceDeclaration,
    TSMethodSignature, TSMethodSignatureKind, TSPropertySignature, TSTypeAliasDeclaration,
    VariableDeclaration, VariableDeclarationKind,
};
use oxc::ast_visit::{Visit, walk};
use oxc::span::{GetSpan, Span};
use oxc::syntax::scope::ScopeFlags;

/// What a module declares and where it reads each name.
#[derive(Debug, Default)]
pub(super) struct SourceFacts {
    /// Plain named functions and `const` declarations at any depth.
    forward_callables: HashSet<String>,
    /// The values the module level binds: functions, classes and variables.
    module_values: HashSet<String>,
    /// Named classes declared at any depth.
    classes: HashSet<String>,
    /// Names a variable declarator binds to a class expression at any depth
    /// (`const Foo = class { .. }`, a class named `Foo`).
    class_expression_bindings: HashSet<String>,
    /// Named types declared at any depth: classes, interfaces, aliases, enums.
    types: HashSet<String>,
    /// Member names declared by classes, interfaces and object types.
    members: HashSet<String>,
    /// Those of them a class, interface or object literal answers with a
    /// getter; a private one under its `#name`.
    getters: HashSet<String>,
    /// The start offset of each identifier reference, ascending per name.
    references: HashMap<String, Vec<u32>>,
    /// The parts of every loop that run once per iteration (the body, and a
    /// `while`/`for` test and update), at any depth.
    repeated: Vec<Span>,
    /// Each binding name with the span of the scope that declares it: a
    /// block, a function (its parameters), a class static block, or, for a
    /// `for`/`for…of`/`for…in` head, the loop body (JavaScript gives each
    /// iteration its own copy of a head `let`). `var` is approximated by the
    /// innermost scope, which only makes [`Self::splits_capture`] stricter.
    declarations: HashMap<String, Vec<Span>>,
    /// The start of every assignment or update whose target is a bare name.
    writes: HashMap<String, Vec<u32>>,
    /// The innermost scope enclosing each class, by the class's start.
    class_scopes: HashMap<u32, Span>,
    /// Every class: its span, its body's span, and whether control may reach
    /// it more than once (it is in a function or arrow body, or a loop).
    class_bodies: Vec<(Span, Span, bool)>,
    /// The names each function's or arrow's parameters bind, by the start
    /// of its body's first statement.
    parameters: HashMap<u32, Vec<(String, Span)>>,
    /// The start of each bare name a `for…of` loops over or a spread element
    /// spreads: the reads that iterate it and nothing else.
    iterated: HashSet<u32>,
    /// The start of each bare name and class expression whose value is used
    /// (see [`Self::uses_class_value`]).
    used_values: HashSet<u32>,
    /// The start of each class whose body tests a value for a private name it
    /// declares (`#x in value`): a test against the class, which it does not name.
    tested_classes: HashSet<u32>,
    /// The classes around the current node, innermost last: where each starts,
    /// and the private names it declares.
    open_classes: Vec<(u32, HashSet<String>)>,
    /// The start of each bare name and class expression that is only gone
    /// through: the callee of a `new`, the object of a member, a class's base.
    gone_through: HashSet<u32>,
    /// Each callback handed to a call the test runner makes once
    /// ([`crate::test_support::runs_callback_once`]), with the called name.
    run_once: Vec<(String, Span)>,
    /// Every function and arrow.
    functions: Vec<Span>,
    /// The variables the module's `export` declarations bind.
    exported: HashSet<String>,
    /// The scope of the module itself.
    module_scope: Span,
    /// How many function and arrow bodies are open while visiting.
    function_depth: usize,
    /// The scopes open while visiting, innermost last.
    open_scopes: Vec<Span>,
}

impl SourceFacts {
    /// Collect the facts of `program`.
    pub(super) fn collect(program: &Program<'_>) -> Self {
        let mut facts = Self {
            module_scope: program.span,
            ..Self::default()
        };
        facts.open_scopes.push(program.span);
        for statement in &program.body {
            facts.record_module_value(statement);
        }
        facts.visit_program(program);
        #[expect(clippy::iter_over_hash_type, reason = "each list sorts independently")]
        for positions in facts.references.values_mut() {
            positions.sort_unstable();
        }
        facts
    }

    /// Record the value names a module-level statement binds.
    fn record_module_value(&mut self, statement: &Statement<'_>) {
        let declaration = match statement {
            Statement::ExportDeclaration(export) => &export.declaration,
            Statement::FunctionDeclaration(function) => {
                self.module_values
                    .extend(function.id.as_ref().map(|id| id.name.to_string()));
                return;
            }
            Statement::ClassDeclaration(class) => {
                self.module_values
                    .extend(class.id.as_ref().map(|id| id.name.to_string()));
                return;
            }
            Statement::VariableDeclaration(variable) => {
                self.record_module_variables(variable);
                return;
            }
            _ => return,
        };
        match declaration {
            Declaration::FunctionDeclaration(function) => {
                self.module_values
                    .extend(function.id.as_ref().map(|id| id.name.to_string()));
            }
            Declaration::ClassDeclaration(class) => {
                self.module_values
                    .extend(class.id.as_ref().map(|id| id.name.to_string()));
            }
            Declaration::VariableDeclaration(variable) => {
                self.record_module_variables(variable);
                self.exported.extend(
                    variable
                        .declarations
                        .iter()
                        .flat_map(|declarator| declarator.id.get_binding_identifiers())
                        .map(|binding| binding.name.to_string()),
                );
            }
            _ => {}
        }
    }

    /// Record the plainly bound names of a module-level variable statement.
    fn record_module_variables(&mut self, variable: &VariableDeclaration<'_>) {
        for declarator in &variable.declarations {
            if let BindingPattern::BindingIdentifier(binding) = &declarator.id {
                self.module_values.insert(binding.name.to_string());
            }
        }
    }

    /// Record the `const` a statement declares, if any.
    fn record_const_statement(&mut self, statement: &Statement<'_>) {
        match statement {
            Statement::VariableDeclaration(variable) => self.record_const(variable),
            Statement::ExportDeclaration(export) => {
                if let Declaration::VariableDeclaration(variable) = &export.declaration {
                    self.record_const(variable);
                }
            }
            _ => {}
        }
    }

    /// Record a plain named function, declared or used as an expression.
    ///
    /// `async`, generator and generic functions resolve through their own item
    /// signatures; the forward-callable answer is only for plain ones.
    fn record_function(&mut self, function: &Function<'_>) {
        if function.r#async || function.generator || function.type_parameters.is_some() {
            return;
        }
        self.forward_callables
            .extend(function.id.as_ref().map(|id| id.name.to_string()));
    }

    /// Record the name of a `const` whose first binding is plain.
    fn record_const(&mut self, variable: &VariableDeclaration<'_>) {
        if variable.kind != VariableDeclarationKind::Const {
            return;
        }
        if let Some(BindingPattern::BindingIdentifier(binding)) = variable
            .declarations
            .first()
            .map(|declarator| &declarator.id)
        {
            self.forward_callables.insert(binding.name.to_string());
        }
    }

    /// Whether a plain function or `const` called `name` is declared.
    pub(super) fn declares_forward_callable(&self, name: &str) -> bool {
        self.forward_callables.contains(name)
    }

    /// Whether the module level binds the value `name`.
    pub(super) fn declares_module_value(&self, name: &str) -> bool {
        self.module_values.contains(name)
    }

    /// Whether a variable is bound to a class expression under `name`, at
    /// any depth.
    pub(super) fn binds_class_expression(&self, name: &str) -> bool {
        self.class_expression_bindings.contains(name)
    }

    /// Whether the module declares a class called `name`, at any depth.
    pub(super) fn declares_class(&self, name: &str) -> bool {
        self.classes.contains(name)
    }

    /// Whether the module declares a type called `name`, at any depth.
    pub(super) fn declares_type(&self, name: &str) -> bool {
        self.types.contains(name)
    }

    /// The member names this module's classes, interfaces and object types declare.
    pub(super) fn declared_members(&self) -> impl Iterator<Item = &String> {
        self.members.iter()
    }

    /// The member names this module answers with a getter somewhere.
    pub(super) fn declared_getters(&self) -> impl Iterator<Item = &String> {
        self.getters.iter()
    }

    /// Record the name of a getter.
    fn record_getter(&mut self, key: &PropertyKey<'_>) {
        if let PropertyKey::PrivateIdentifier(private) = key {
            self.getters.insert(format!("#{}", private.name));
        } else if let Some(name) = key.static_name() {
            self.getters
                .insert(crate::lowering::js_text::static_name_text(name).into_owned());
        }
    }

    /// Record a statically named member.
    fn record_member(&mut self, key: &PropertyKey<'_>) {
        if let Some(name) = key.static_name() {
            self.members
                .insert(crate::lowering::js_text::static_name_text(name).into_owned());
        }
    }

    /// Whether the code at `span` sits in a part of a loop that runs once per
    /// iteration, so control may reach it more than once without entering a
    /// function.
    pub(super) fn repeats(&self, span: Span) -> bool {
        self.repeated
            .iter()
            .any(|part| part.start <= span.start && span.end <= part.end)
    }

    /// Whether the code at `span` runs at most once: it is in no loop, and
    /// every function around it is a callback the test runner calls once.
    /// `is_test_builtin` says whether a name is the test framework's.
    pub(super) fn runs_once(&self, span: Span, is_test_builtin: impl Fn(&str) -> bool) -> bool {
        !self.repeats(span)
            && self
                .functions
                .iter()
                .filter(|function| function.start <= span.start && span.end <= function.end)
                .all(|function| {
                    self.run_once
                        .iter()
                        .any(|(name, callback)| callback == function && is_test_builtin(name))
                })
    }

    /// Whether a member of the class at `class_span` capturing `name` would
    /// split that binding if the capture moved it into the class's statics
    /// frame (`evaluation_statics`, "Captures"): the binding is declared
    /// outside the block the class is evaluated in and is written somewhere
    /// in its scope. The frame's field stands for the name only in the
    /// class's own block, so such a binding would have two copies (main's
    /// `let w = 0; while (w < 2) { class T { r() { return w } } w++ }`
    /// looped forever on the stale one).
    pub(super) fn splits_capture(&self, name: &str, class_span: Span) -> bool {
        let Some(class_scope) = self.class_scopes.get(&class_span.start) else {
            return false;
        };
        let Some(declared) = self.declaring_scope(name, class_span) else {
            return false;
        };
        if declared == *class_scope {
            return false;
        }
        self.writes.get(name).is_some_and(|positions| {
            positions
                .iter()
                .any(|position| declared.start <= *position && *position < declared.end)
        })
    }

    /// The innermost scope declaring a binding `name` that encloses `span`.
    fn declaring_scope(&self, name: &str, span: Span) -> Option<Span> {
        self.declarations
            .get(name)
            .into_iter()
            .flatten()
            .filter(|scope| scope.start <= span.start && span.end <= scope.end)
            .max_by_key(|scope| (scope.start, std::cmp::Reverse(scope.end)))
            .copied()
    }

    /// Whether `name`, read at `span`, is a binding of the module itself: no
    /// function or block around `span` declares one of that name.
    pub(super) fn names_module_binding(&self, name: &str, span: Span) -> bool {
        self.declaring_scope(name, span)
            .is_none_or(|scope| scope == self.module_scope)
    }

    /// Whether the binding `name` declared at `binding` is one a class
    /// evaluated more than once inside its scope reads and
    /// [`Self::splits_capture`] would split: every evaluation's frame must
    /// then share one cell for it (`decls::evaluation_statics`, "Shared
    /// captures") rather than copy it.
    pub(super) fn shared_with_reevaluated_class(&self, name: &str, binding: Span) -> bool {
        let Some(declared) = self.declaring_scope(name, binding) else {
            return false;
        };
        self.class_bodies
            .iter()
            .any(|(class, class_body, reevaluated)| {
                *reevaluated
                    && declared.start <= class.start
                    && class.end <= declared.end
                    && self.mentions(*class_body, name)
                    && self.declaring_scope(name, *class) == Some(declared)
                    && self.splits_capture(name, *class)
            })
    }

    /// Whether a class inside `span` reads `name` and `name` is written
    /// inside `span`: a loop body (`span`) whose class captures the loop's
    /// head binding and whose code writes it. The class's frame would hold
    /// that iteration's binding while the loop still steps its own, so they
    /// share one cell instead (`stmt::control_flow`, per-iteration copies).
    pub(super) fn class_shares_written_binding(&self, name: &str, span: Span) -> bool {
        let inside = |inner: Span| span.start <= inner.start && inner.end <= span.end;
        self.class_bodies
            .iter()
            .any(|(class, class_body, _)| inside(*class) && self.mentions(*class_body, name))
            && self.writes.get(name).is_some_and(|positions| {
                positions
                    .iter()
                    .any(|position| span.start <= *position && *position < span.end)
            })
    }

    /// The names the parameters of the function whose body's statements are
    /// `statements` bind.
    pub(super) fn parameters_of(&self, statements: &[Statement<'_>]) -> &[(String, Span)] {
        statements
            .first()
            .and_then(|first| self.parameters.get(&first.span().start))
            .map_or(&[], Vec::as_slice)
    }

    /// Record the names a function's or arrow's parameters bind.
    fn record_parameters(
        &mut self,
        params: &oxc::ast::ast::FormalParameters<'_>,
        body: Option<&oxc::ast::ast::FunctionBody<'_>>,
    ) {
        let Some(first) = body.and_then(|body| body.statements.first()) else {
            return;
        };
        let plain = params
            .items
            .iter()
            .flat_map(|param| param.pattern.get_binding_identifiers())
            .map(|id| (id.name.to_string(), id.span))
            .collect();
        self.parameters.insert(first.span().start, plain);
    }

    /// Where the variable `name` declared at `binding` is iterated, by a
    /// `for…of` or a spread, when that is its one use and runs at most once
    /// for each time the declaration does.
    ///
    /// The use is then the first thing that happens to the value, and the
    /// last: no loop part, function or class that holds the use leaves the
    /// declaration out, and no other module can import the variable.
    pub(super) fn iterated_once(&self, name: &str, binding: Span) -> Option<u32> {
        let scope = self.declaring_scope(name, binding)?;
        let positions = self.references.get(name)?;
        let first = positions.partition_point(|position| *position < scope.start);
        let mut uses = positions
            .get(first..)?
            .iter()
            .copied()
            .take_while(|position| *position < scope.end);
        let (Some(only), None) = (uses.next(), uses.next()) else {
            return None;
        };
        let reaches = |part: &Span| {
            part.start <= only
                && only < part.end
                && !(part.start <= binding.start && binding.end <= part.end)
        };
        (self.iterated.contains(&only)
            && self.declaring_scope(name, Span::new(only, only)) == Some(scope)
            && (self.module_scope != scope || !self.exported.contains(name))
            && !self.repeated.iter().any(reaches)
            && !self.functions.iter().any(reaches)
            && !self.class_bodies.iter().any(|(class, ..)| reaches(class)))
        .then_some(only)
    }

    /// Record that `iterable` is iterated, when it is a bare name.
    fn record_iterated(&mut self, iterable: &Expression<'_>) {
        if let Expression::Identifier(name) = iterable {
            self.iterated.insert(name.span.start);
        }
    }

    /// Record that `expression` is gone through and not itself a value the
    /// program holds.
    fn record_gone_through(&mut self, expression: &Expression<'_>) {
        if let value @ (Expression::Identifier(_) | Expression::ClassExpression(_)) =
            expression.get_inner_expression()
        {
            self.gone_through.insert(value.span().start);
        }
    }

    /// Whether the program uses `class`, declared where it can be evaluated
    /// again, as a value: returns, stores or passes it, compares it, or tests
    /// an instance against it with `instanceof`.
    ///
    /// Each evaluation is another class (ECMA-262, `ClassDefinitionEvaluation`),
    /// and such a use is where two of them are told apart. `new C(..)`, a
    /// static member and `extends C` go through the class of the evaluation at
    /// hand, and answer the same for any of them. `binding` is the `const` a
    /// class expression initializes.
    pub(super) fn uses_class_value(&self, class: &Class<'_>, binding: Option<&str>) -> bool {
        let own = class.id.as_ref().map(|id| id.name.as_str());
        self.tested_classes.contains(&class.span.start)
            || (binding.is_none() && self.used_values.contains(&class.span.start))
            || own.into_iter().chain(binding).any(|name| {
                let declared = self.declaring_scope(name, class.span);
                self.references.get(name).is_some_and(|positions| {
                    positions.iter().any(|position| {
                        self.used_values.contains(position)
                            && self.declaring_scope(name, Span::new(*position, *position))
                                == declared
                    })
                })
            })
    }

    /// Run `walk` with `scope` open.
    fn in_scope(&mut self, scope: Span, walk: impl FnOnce(&mut Self)) {
        self.open_scopes.push(scope);
        walk(self);
        self.open_scopes.pop();
    }

    /// Whether `name` is read inside `span`.
    pub(super) fn mentions(&self, span: Span, name: &str) -> bool {
        self.references.get(name).is_some_and(|positions| {
            let first = positions.partition_point(|position| *position < span.start);
            positions
                .get(first)
                .is_some_and(|position| *position < span.end)
        })
    }
}

impl<'a> Visit<'a> for SourceFacts {
    fn visit_while_statement(&mut self, statement: &oxc::ast::ast::WhileStatement<'a>) {
        self.repeated.push(statement.test.span());
        self.repeated.push(statement.body.span());
        walk::walk_while_statement(self, statement);
    }

    fn visit_do_while_statement(&mut self, statement: &oxc::ast::ast::DoWhileStatement<'a>) {
        self.repeated.push(statement.test.span());
        self.repeated.push(statement.body.span());
        walk::walk_do_while_statement(self, statement);
    }

    fn visit_for_statement(&mut self, statement: &oxc::ast::ast::ForStatement<'a>) {
        self.repeated
            .extend(statement.test.as_ref().map(GetSpan::span));
        self.repeated
            .extend(statement.update.as_ref().map(GetSpan::span));
        self.repeated.push(statement.body.span());
        self.in_scope(statement.body.span(), |facts| {
            walk::walk_for_statement(facts, statement);
        });
    }

    fn visit_spread_element(&mut self, spread: &oxc::ast::ast::SpreadElement<'a>) {
        self.record_iterated(&spread.argument);
        walk::walk_spread_element(self, spread);
    }

    fn visit_for_of_statement(&mut self, statement: &oxc::ast::ast::ForOfStatement<'a>) {
        if !statement.r#await {
            self.record_iterated(&statement.right);
        }
        self.repeated.push(statement.body.span());
        self.in_scope(statement.body.span(), |facts| {
            walk::walk_for_of_statement(facts, statement);
        });
    }

    fn visit_for_in_statement(&mut self, statement: &oxc::ast::ast::ForInStatement<'a>) {
        self.repeated.push(statement.body.span());
        self.in_scope(statement.body.span(), |facts| {
            walk::walk_for_in_statement(facts, statement);
        });
    }

    fn visit_statement(&mut self, statement: &Statement<'a>) {
        self.record_const_statement(statement);
        walk::walk_statement(self, statement);
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        self.functions.push(function.span);
        self.record_function(function);
        self.record_parameters(&function.params, function.body.as_deref());
        self.function_depth += 1;
        self.in_scope(function.span, |facts| {
            walk::walk_function(facts, function, flags);
        });
        self.function_depth -= 1;
    }

    fn visit_arrow_function_expression(
        &mut self,
        arrow: &oxc::ast::ast::ArrowFunctionExpression<'a>,
    ) {
        self.functions.push(arrow.span);
        self.record_parameters(&arrow.params, arrow.get_function_body());
        self.function_depth += 1;
        self.in_scope(arrow.span, |facts| {
            walk::walk_arrow_function_expression(facts, arrow);
        });
        self.function_depth -= 1;
    }

    fn visit_expression(&mut self, expression: &Expression<'a>) {
        match expression {
            Expression::Identifier(_) | Expression::ClassExpression(_)
                if !self.gone_through.contains(&expression.span().start) =>
            {
                self.used_values.insert(expression.span().start);
            }
            Expression::NewExpression(construction) => {
                self.record_gone_through(&construction.callee);
            }
            Expression::StaticMemberExpression(member) => self.record_gone_through(&member.object),
            Expression::CallExpression(call) => {
                if let Expression::Identifier(callee) = &call.callee
                    && crate::test_support::runs_callback_once(callee.name.as_str())
                {
                    self.run_once.extend(
                        call.arguments
                            .iter()
                            .map(|argument| (callee.name.to_string(), argument.span())),
                    );
                }
            }
            _ => {}
        }
        walk::walk_expression(self, expression);
    }

    fn visit_block_statement(&mut self, block: &oxc::ast::ast::BlockStatement<'a>) {
        self.in_scope(block.span, |facts| walk::walk_block_statement(facts, block));
    }

    fn visit_static_block(&mut self, block: &oxc::ast::ast::StaticBlock<'a>) {
        self.in_scope(block.span, |facts| walk::walk_static_block(facts, block));
    }

    fn visit_catch_clause(&mut self, clause: &oxc::ast::ast::CatchClause<'a>) {
        self.in_scope(clause.span, |facts| walk::walk_catch_clause(facts, clause));
    }

    fn visit_binding_identifier(&mut self, binding: &oxc::ast::ast::BindingIdentifier<'a>) {
        if let Some(scope) = self.open_scopes.last().copied() {
            self.declarations
                .entry(binding.name.to_string())
                .or_default()
                .push(scope);
        }
    }

    /// Every place written: by an assignment, an update, an element of a
    /// destructuring assignment or a loop head.
    fn visit_simple_assignment_target(
        &mut self,
        target: &oxc::ast::ast::SimpleAssignmentTarget<'a>,
    ) {
        if let oxc::ast::ast::SimpleAssignmentTarget::AssignmentTargetIdentifier(written) = target {
            self.writes
                .entry(written.name.to_string())
                .or_default()
                .push(written.span.start);
        }
        walk::walk_simple_assignment_target(self, target);
    }

    fn visit_variable_declarator(&mut self, declarator: &oxc::ast::ast::VariableDeclarator<'a>) {
        if let (BindingPattern::BindingIdentifier(binding), Some(Expression::ClassExpression(_))) = (
            &declarator.id,
            declarator
                .init
                .as_ref()
                .map(Expression::without_parentheses),
        ) {
            self.class_expression_bindings
                .insert(binding.name.to_string());
        }
        walk::walk_variable_declarator(self, declarator);
    }

    fn visit_class(&mut self, class: &Class<'a>) {
        if let Some(scope) = self.open_scopes.last().copied() {
            self.class_scopes.insert(class.span.start, scope);
        }
        let reevaluated = self.function_depth > 0 || self.repeats(class.span);
        self.class_bodies
            .push((class.span, class.body.span, reevaluated));
        if let Some(id) = &class.id {
            self.classes.insert(id.name.to_string());
            self.types.insert(id.name.to_string());
        }
        if let Some(heritage) = &class.heritage {
            self.record_gone_through(&heritage.expression);
        }
        self.open_classes
            .push((class.span.start, declared_private_names(class)));
        walk::walk_class(self, class);
        self.open_classes.pop();
    }

    fn visit_private_in_expression(&mut self, test: &oxc::ast::ast::PrivateInExpression<'a>) {
        let declarer = self
            .open_classes
            .iter()
            .rev()
            .find(|(_, names)| names.contains(test.left.name.as_str()));
        if let Some((class, _)) = declarer {
            self.tested_classes.insert(*class);
        }
        walk::walk_private_in_expression(self, test);
    }

    fn visit_method_definition(&mut self, method: &MethodDefinition<'a>) {
        self.record_member(&method.key);
        if method.kind == MethodDefinitionKind::Get {
            self.record_getter(&method.key);
        }
        walk::walk_method_definition(self, method);
    }

    fn visit_property_definition(&mut self, property: &PropertyDefinition<'a>) {
        self.record_member(&property.key);
        walk::walk_property_definition(self, property);
    }

    fn visit_ts_method_signature(&mut self, signature: &TSMethodSignature<'a>) {
        self.record_member(&signature.key);
        if signature.kind == TSMethodSignatureKind::Get {
            self.record_getter(&signature.key);
        }
        walk::walk_ts_method_signature(self, signature);
    }

    fn visit_object_property(&mut self, property: &ObjectProperty<'a>) {
        self.record_member(&property.key);
        if property.kind == PropertyKind::Get {
            self.record_getter(&property.key);
        }
        walk::walk_object_property(self, property);
    }

    fn visit_ts_property_signature(&mut self, signature: &TSPropertySignature<'a>) {
        self.record_member(&signature.key);
        walk::walk_ts_property_signature(self, signature);
    }

    fn visit_ts_interface_declaration(&mut self, interface: &TSInterfaceDeclaration<'a>) {
        self.types.insert(interface.id.name.to_string());
        walk::walk_ts_interface_declaration(self, interface);
    }

    fn visit_ts_type_alias_declaration(&mut self, alias: &TSTypeAliasDeclaration<'a>) {
        self.types.insert(alias.id.name.to_string());
        walk::walk_ts_type_alias_declaration(self, alias);
    }

    fn visit_ts_enum_declaration(&mut self, declaration: &TSEnumDeclaration<'a>) {
        self.types.insert(declaration.id.name.to_string());
        walk::walk_ts_enum_declaration(self, declaration);
    }

    fn visit_identifier_reference(&mut self, reference: &IdentifierReference<'a>) {
        self.references
            .entry(reference.name.to_string())
            .or_default()
            .push(reference.span.start);
    }
}
