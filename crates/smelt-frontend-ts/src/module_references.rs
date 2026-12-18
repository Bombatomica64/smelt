//! Which module bindings a module's evaluation reads, and which its functions
//! read when something calls them.
//!
//! In an import cycle one module is evaluated before another it imports from.
//! A function may name a binding of the later module, because it usually runs
//! when both are evaluated; code that runs *during* the earlier evaluation finds
//! the binding uninitialized. [`ModuleReferences`] is what
//! [`ModuleGraph::early_reads`](crate::module_graph::ModuleGraph::early_reads)
//! needs to tell the two apart: the value reads of one module, each under the
//! code that makes it.
//!
//! The reads of a function are its *deferred* reads, under the name of the
//! declaration it belongs to. A function passed along by code that runs
//! (`items.map(() => ..)`, `register(() => ..)`) may be called right there, so
//! its reads are reads of the evaluation too. The one exception is a test
//! case (`test("..", () => ..)`): the test framework runs it once the module
//! is evaluated, and so do the tests Smelt emits.
//!
//! The writes *through* a binding (`list.push(1)`, `config.port = 80`,
//! `ns.cache.k = v`) are collected too, wherever they run: a module constant
//! that something changes is one object every reader has to see, so it cannot
//! be folded into its readers
//! ([`ModuleGraph::changing_bindings`](crate::module_graph::ModuleGraph::changing_bindings)).
//!
//! The members of namespaces a module assigns (`area.scale = 3`, `Counter.n++`)
//! are collected too, wherever the assignment runs: a namespace member is a
//! property of the namespace object, which any module that reaches the object
//! can assign ([`ModuleGraph::assigned_elsewhere`](crate::module_graph::ModuleGraph::assigned_elsewhere)).

#![expect(
    clippy::redundant_pub_crate,
    reason = "the module graph reads them; `pub` here would be an unreachable_pub"
)]

use std::collections::{HashMap, HashSet};

use oxc::ast::ast::{
    BinaryExpression, CallExpression, Class, ClassElement, Declaration, Expression, Function,
    IdentifierReference, ImportDeclarationSpecifier, Program, SimpleAssignmentTarget, Statement,
    StaticMemberExpression, TSClassImplements, TSInterfaceDeclaration, TSType,
    TSTypeAliasDeclaration, TSTypeParameterDeclaration, TSTypeParameterInstantiation,
    UnaryExpression, VariableDeclarator,
};
use oxc::ast_visit::{Visit, walk};
use oxc::semantic::{Scoping, SemanticBuilder};
use oxc::syntax::operator::{BinaryOperator, UnaryOperator};
use oxc::syntax::scope::ScopeFlags;

use crate::lowering::js_str_text;
use crate::module_graph::runs_code;

/// One read of a module binding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BindingRead {
    /// The name read and the members read off it (`ns.Tree.count`).
    pub(crate) path: String,
    /// Where the name starts in the source.
    pub(crate) start: u32,
    /// Whether the value the path names is handed to code that can keep it or
    /// write through it (`bump(config)`, `const c = ns.config`), rather than
    /// only compared or tested (`k in config`, `x === config`).
    pub(crate) hands_out: bool,
}

/// The value reads of a module's top-level bindings; see the module docs.
#[derive(Debug, Default)]
pub(crate) struct ModuleReferences {
    /// What evaluating the module reads.
    pub(crate) evaluation: Vec<BindingRead>,
    /// What calling into each top-level declaration reads, by its name.
    pub(crate) deferred: HashMap<String, Vec<BindingRead>>,
    /// The objects the module writes through, by the path that names them
    /// (`config` for `config.port = 80`), wherever the write runs.
    pub(crate) writes: Vec<BindingRead>,
    /// The members of bindings the module assigns (`area.scale` for
    /// `area.scale = 3`), wherever the assignment runs.
    pub(crate) assigned: Vec<BindingRead>,
}

impl ModuleReferences {
    /// Every value read of the module, whenever it runs.
    pub(crate) fn all_reads(&self) -> impl Iterator<Item = &BindingRead> {
        self.evaluation
            .iter()
            .chain(self.deferred.values().flatten())
    }
}

/// Whether calling the method `name` on an array, `Map` or `Set` changes it.
pub(crate) fn is_mutating_method(name: &str) -> bool {
    matches!(
        name,
        "push"
            | "pop"
            | "shift"
            | "unshift"
            | "splice"
            | "sort"
            | "reverse"
            | "fill"
            | "copyWithin"
            | "set"
            | "add"
            | "delete"
            | "clear"
    )
}

impl ModuleReferences {
    /// The reads `program` makes, whose top-level value namespaces are
    /// `namespaces`.
    pub(crate) fn collect(program: &Program<'_>, namespaces: HashSet<String>) -> Self {
        let scoping = SemanticBuilder::new()
            .build(program)
            .semantic
            .into_scoping();
        let mut collector = Collector {
            scoping: &scoping,
            test_cases: test_case_imports(program),
            namespaces,
            owner: None,
            in_function: false,
            escapes: true,
            inspected: HashSet::new(),
            references: Self::default(),
        };
        for statement in &program.body {
            collector.top_level(statement);
        }
        collector.references
    }
}

/// The visitor behind [`ModuleReferences::collect`].
struct Collector<'s> {
    /// The module's scopes and symbols.
    scoping: &'s Scoping,
    /// The names the module imports the test-case registrations as.
    test_cases: HashSet<String>,
    /// The module's top-level value namespaces, which no declaration binds
    /// once `module_shapes` spelled their members as dotted names.
    namespaces: HashSet<String>,
    /// The top-level declaration being visited, when it is one thing.
    owner: Option<String>,
    /// Whether the code being visited is the body of a function.
    in_function: bool,
    /// Whether a function met here may run during the evaluation.
    escapes: bool,
    /// Where the names start that an operator only inspects (`k in config`,
    /// `x === config`, `typeof config`), which hand nothing out.
    inspected: HashSet<u32>,
    /// The reads found.
    references: ModuleReferences,
}

impl Collector<'_> {
    /// Visit a top-level statement, under the declaration it is.
    fn top_level(&mut self, statement: &Statement<'_>) {
        let declaration = match statement {
            Statement::ExportDeclaration(export) => Some(&export.declaration),
            other => other.as_declaration(),
        };
        match declaration {
            Some(Declaration::FunctionDeclaration(function)) => {
                self.owned(
                    function.id.as_ref().map(|id| id.name.as_str()),
                    false,
                    |this| {
                        this.visit_function(function, ScopeFlags::Function);
                    },
                );
            }
            Some(Declaration::ClassDeclaration(class)) => {
                self.owned(
                    class.id.as_ref().map(|id| id.name.as_str()),
                    false,
                    |this| {
                        this.visit_class(class);
                    },
                );
            }
            Some(Declaration::VariableDeclaration(variable)) => {
                for declarator in &variable.declarations {
                    self.declarator(declarator);
                }
            }
            _ => self.owned(None, true, |this| this.visit_statement(statement)),
        }
    }

    /// Visit a top-level declarator.
    fn declarator(&mut self, declarator: &VariableDeclarator<'_>) {
        let binding = declarator.id.get_binding_identifier();
        let escapes = declarator.init.as_ref().is_some_and(runs_code);
        self.owned(binding.map(|id| id.name.as_str()), escapes, |this| {
            this.visit_variable_declarator(declarator);
        });
    }

    /// Visit a part of the module that belongs to `owner`.
    fn owned(&mut self, owner: Option<&str>, escapes: bool, visit: impl FnOnce(&mut Self)) {
        self.owner = owner.map(str::to_owned);
        self.escapes = escapes;
        visit(self);
        self.owner = None;
        self.escapes = true;
    }

    /// Visit the body of a function.
    fn function(&mut self, visit: impl FnOnce(&mut Self)) {
        let outer = std::mem::replace(&mut self.in_function, true);
        visit(self);
        self.in_function = outer;
    }

    /// Whether `callee` registers a test case: `test`/`it` of the test
    /// framework, imported or global, or one of its variants
    /// (`test.skip`, `test.each(table)`).
    fn is_test_case(&self, callee: &Expression<'_>) -> bool {
        match callee.without_parentheses() {
            Expression::Identifier(name) => {
                self.test_cases.contains(name.name.as_str())
                    || (crate::test_support::is_test_case_name(name.name.as_str())
                        && name
                            .reference_id
                            .get()
                            .is_some_and(|id| self.scoping.get_reference(id).symbol_id().is_none()))
            }
            Expression::StaticMemberExpression(member) => self.is_test_case(&member.object),
            Expression::CallExpression(call) => self.is_test_case(&call.callee),
            _ => false,
        }
    }

    /// Whether `reference` names a top-level binding of the module.
    fn is_module_binding(&self, reference: &IdentifierReference<'_>) -> bool {
        let bound = reference.reference_id.get().and_then(|id| {
            let resolved = self.scoping.get_reference(id);
            (!resolved.is_type()).then(|| resolved.symbol_id())
        });
        // A dotted name is a member of a namespace of the module, and a
        // namespace of the module is its object: neither resolves to a source
        // symbol (`module_shapes`).
        match bound {
            Some(Some(symbol)) => {
                self.scoping.symbol_scope_id(symbol) == self.scoping.root_scope_id()
            }
            Some(None) => {
                reference.name.contains('.') || self.namespaces.contains(reference.name.as_str())
            }
            None => false,
        }
    }

    /// Record the read of `path`, whose first name is `reference`.
    fn read(&mut self, reference: &IdentifierReference<'_>, path: String) {
        if !self.is_module_binding(reference) {
            return;
        }
        let hands_out = !self.inspected.contains(&reference.span.start);
        let read = BindingRead {
            path,
            start: reference.span.start,
            hands_out,
        };
        if !self.in_function || self.escapes {
            self.references.evaluation.push(read.clone());
        }
        if let Some(owner) = &self.owner {
            self.references
                .deferred
                .entry(owner.clone())
                .or_default()
                .push(read);
        }
    }
}

impl Collector<'_> {
    /// Note that an operator only inspects `operand`.
    fn inspect(&mut self, operand: &Expression<'_>) {
        let root = match operand.get_inner_expression() {
            Expression::Identifier(identifier) => identifier.as_ref(),
            Expression::StaticMemberExpression(member) => match read_path(member) {
                Some((root, _)) => root,
                None => return,
            },
            _ => return,
        };
        self.inspected.insert(root.span.start);
    }

    /// Record a write through the object `object` names, when it names a
    /// module binding or a member of one.
    fn write_through(&mut self, object: &Expression<'_>) {
        let (reference, path) = match object.get_inner_expression() {
            Expression::Identifier(identifier) => {
                (identifier.as_ref(), identifier.name.to_string())
            }
            Expression::StaticMemberExpression(member) => match read_path(member) {
                Some(found) => found,
                None => return,
            },
            Expression::ComputedMemberExpression(member) => {
                return self.write_through(&member.object);
            }
            _ => return,
        };
        if self.is_module_binding(reference) {
            self.references.writes.push(BindingRead {
                path,
                start: reference.span.start,
                hands_out: false,
            });
        }
    }
}

/// The name the member an assignment target names starts at, and the path it
/// spells: `area.scale` for `area.scale = 3` and for `area["scale"] = 3`.
fn assigned_path<'s, 'a>(
    target: &'s SimpleAssignmentTarget<'a>,
) -> Option<(&'s IdentifierReference<'a>, String)> {
    match target {
        SimpleAssignmentTarget::StaticMemberExpression(member) => read_path(member),
        SimpleAssignmentTarget::ComputedMemberExpression(member) => {
            let Expression::StringLiteral(key) = &member.expression else {
                return None;
            };
            let (reference, path) = match &member.object {
                Expression::Identifier(object) => (object.as_ref(), object.name.to_string()),
                Expression::StaticMemberExpression(object) => read_path(object)?,
                _ => return None,
            };
            Some((reference, format!("{path}.{}", js_str_text(key.value))))
        }
        _ => None,
    }
}

/// The name a chain of static reads starts at, and the path the chain spells.
pub(crate) fn read_path<'s, 'a>(
    member: &'s StaticMemberExpression<'a>,
) -> Option<(&'s IdentifierReference<'a>, String)> {
    let (reference, path) = match &member.object {
        Expression::Identifier(object) => (object.as_ref(), object.name.to_string()),
        Expression::StaticMemberExpression(object) => read_path(object)?,
        _ => return None,
    };
    Some((reference, format!("{path}.{}", member.property.name)))
}

impl<'a> Visit<'a> for Collector<'_> {
    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if let Expression::StaticMemberExpression(member) = call.callee.get_inner_expression()
            && is_mutating_method(member.property.name.as_str())
        {
            self.write_through(&member.object);
        }
        if !self.is_test_case(&call.callee) {
            walk::walk_call_expression(self, call);
            return;
        }
        self.visit_expression(&call.callee);
        for argument in &call.arguments {
            // A test case's body runs once the module is evaluated.
            let escapes = std::mem::replace(&mut self.escapes, false);
            self.visit_argument(argument);
            self.escapes = escapes;
        }
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        self.function(|this| walk::walk_function(this, function, flags));
    }

    fn visit_arrow_function_expression(
        &mut self,
        arrow: &oxc::ast::ast::ArrowFunctionExpression<'a>,
    ) {
        self.function(|this| walk::walk_arrow_function_expression(this, arrow));
    }

    fn visit_class(&mut self, class: &Class<'a>) {
        for decorator in &class.decorators {
            self.visit_decorator(decorator);
        }
        if let Some(heritage) = &class.heritage {
            self.visit_expression(&heritage.expression);
        }
        for element in &class.body.body {
            match element {
                // An instance field is initialized by the constructor.
                ClassElement::PropertyDefinition(property) if !property.r#static => {
                    if property.computed {
                        self.visit_property_key(&property.key);
                    }
                    self.function(|this| {
                        if let Some(value) = &property.value {
                            this.visit_expression(value);
                        }
                    });
                }
                other => self.visit_class_element(other),
            }
        }
    }

    fn visit_simple_assignment_target(&mut self, target: &SimpleAssignmentTarget<'a>) {
        if let Some((reference, path)) = assigned_path(target)
            && self.is_module_binding(reference)
        {
            self.references.assigned.push(BindingRead {
                path,
                start: reference.span.start,
                hands_out: false,
            });
        }
        if let Some(member) = target.as_member_expression() {
            self.write_through(member.object());
        }
        walk::walk_simple_assignment_target(self, target);
    }

    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        if let Some((reference, path)) = read_path(member) {
            self.read(reference, path);
        } else {
            walk::walk_static_member_expression(self, member);
        }
    }

    fn visit_binary_expression(&mut self, binary: &BinaryExpression<'a>) {
        if binary.operator.is_equality()
            || matches!(
                binary.operator,
                BinaryOperator::In | BinaryOperator::Instanceof
            )
        {
            self.inspect(&binary.left);
            self.inspect(&binary.right);
        }
        walk::walk_binary_expression(self, binary);
    }

    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
        if matches!(
            unary.operator,
            UnaryOperator::Typeof | UnaryOperator::LogicalNot
        ) {
            self.inspect(&unary.argument);
        }
        if unary.operator == UnaryOperator::Delete
            && let Some(member) = unary.argument.get_inner_expression().as_member_expression()
        {
            self.write_through(member.object());
        }
        walk::walk_unary_expression(self, unary);
    }

    fn visit_identifier_reference(&mut self, reference: &IdentifierReference<'a>) {
        self.read(reference, reference.name.to_string());
    }

    fn visit_ts_type(&mut self, _: &TSType<'a>) {}

    fn visit_ts_interface_declaration(&mut self, _: &TSInterfaceDeclaration<'a>) {}

    fn visit_ts_type_alias_declaration(&mut self, _: &TSTypeAliasDeclaration<'a>) {}

    fn visit_ts_class_implements(&mut self, _: &TSClassImplements<'a>) {}

    fn visit_ts_type_parameter_declaration(&mut self, _: &TSTypeParameterDeclaration<'a>) {}

    fn visit_ts_type_parameter_instantiation(&mut self, _: &TSTypeParameterInstantiation<'a>) {}
}

/// The names `program` imports the test-case registrations (`test`, `it`) of a
/// Vitest-compatible module as.
fn test_case_imports(program: &Program<'_>) -> HashSet<String> {
    program
        .body
        .iter()
        .filter_map(|statement| match statement {
            Statement::ImportDeclaration(import)
                if import
                    .source
                    .value
                    .as_str()
                    .is_some_and(crate::test_support::is_vitest_compatible_module) =>
            {
                import.specifiers.as_ref()
            }
            _ => None,
        })
        .flatten()
        .filter_map(|specifier| match specifier {
            ImportDeclarationSpecifier::ImportSpecifier(specifier)
                if crate::test_support::is_test_case_name(specifier.imported.name().as_str()) =>
            {
                Some(specifier.local.name.to_string())
            }
            _ => None,
        })
        .collect()
}
