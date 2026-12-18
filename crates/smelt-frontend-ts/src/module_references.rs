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
//! its reads are reads of the evaluation too.

#![expect(
    clippy::redundant_pub_crate,
    reason = "the module graph reads them; `pub` here would be an unreachable_pub"
)]

use std::collections::{HashMap, HashSet};

use oxc::ast::ast::{
    CallExpression, Class, ClassElement, Declaration, Expression, Function, IdentifierReference,
    NewExpression, Program, Statement, StaticMemberExpression, TSClassImplements,
    TSInterfaceDeclaration, TSType, TSTypeAliasDeclaration, TSTypeParameterDeclaration,
    TSTypeParameterInstantiation, TaggedTemplateExpression, VariableDeclarator,
};
use oxc::ast_visit::{Visit, walk};
use oxc::semantic::{Scoping, SemanticBuilder};
use oxc::syntax::scope::ScopeFlags;

use crate::module_graph::runs_code;

/// One read of a module binding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BindingRead {
    /// The name read and the members read off it (`ns.Tree.count`).
    pub(crate) path: String,
    /// Where the name starts in the source.
    pub(crate) start: u32,
    /// Whether the read runs what it names, or hands it to code that may: the
    /// callee of a call, `new` or tagged template, one of their arguments, or
    /// the whole initializer of a constant, which copies it. Naming a function
    /// any other way does not run its body.
    pub(crate) runs: bool,
    /// Whether the read is in a function handed to code the evaluation runs
    /// (`test("..", () => ..)`), which may call it now or later.
    pub(crate) handed_over: bool,
}

/// The value reads of a module's top-level bindings; see the module docs.
#[derive(Debug, Default)]
pub(crate) struct ModuleReferences {
    /// What evaluating the module reads.
    pub(crate) evaluation: Vec<BindingRead>,
    /// What calling into each top-level declaration reads, by its name.
    pub(crate) deferred: HashMap<String, Vec<BindingRead>>,
}

impl ModuleReferences {
    /// The reads `program` makes.
    pub(crate) fn collect(program: &Program<'_>) -> Self {
        let scoping = SemanticBuilder::new()
            .build(program)
            .semantic
            .into_scoping();
        let mut collector = Collector {
            scoping: &scoping,
            owner: None,
            in_function: false,
            escapes: true,
            running: HashSet::new(),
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
    /// The top-level declaration being visited, when it is one thing.
    owner: Option<String>,
    /// Whether the code being visited is the body of a function.
    in_function: bool,
    /// Whether a function met here may run during the evaluation.
    escapes: bool,
    /// Where each name that [`BindingRead::runs`] starts.
    running: HashSet<u32>,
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
        if let Some(init) = &declarator.init {
            self.mark_running(init);
        }
        let binding = declarator.id.get_binding_identifier();
        let escapes = declarator.init.as_ref().is_some_and(runs_code);
        self.owned(binding.map(|id| id.name.as_str()), escapes, |this| {
            this.visit_variable_declarator(declarator);
        });
    }

    /// Note that `expression`, when it is a name or a dotted name, runs what
    /// it names ([`BindingRead::runs`]).
    fn mark_running(&mut self, expression: &Expression<'_>) {
        let start = match expression.without_parentheses() {
            Expression::Identifier(name) => name.span.start,
            Expression::StaticMemberExpression(member) => match read_path(member) {
                Some((reference, _)) => reference.span.start,
                None => return,
            },
            _ => return,
        };
        self.running.insert(start);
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

    /// Record the read of `path`, whose first name is `reference`.
    fn read(&mut self, reference: &IdentifierReference<'_>, path: String) {
        let bound = reference.reference_id.get().and_then(|id| {
            let resolved = self.scoping.get_reference(id);
            (!resolved.is_type()).then(|| resolved.symbol_id())
        });
        // A dotted name is a member of a namespace of the module, which resolves
        // to no source symbol (`module_shapes`).
        let is_module_binding = match bound {
            Some(Some(symbol)) => {
                self.scoping.symbol_scope_id(symbol) == self.scoping.root_scope_id()
            }
            Some(None) => reference.name.contains('.'),
            None => false,
        };
        if !is_module_binding {
            return;
        }
        let read = BindingRead {
            path,
            start: reference.span.start,
            runs: self.running.contains(&reference.span.start),
            handed_over: self.in_function && self.escapes,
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

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        self.mark_running(&call.callee);
        for argument in &call.arguments {
            if let Some(argument) = argument.as_expression() {
                self.mark_running(argument);
            }
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_new_expression(&mut self, new: &NewExpression<'a>) {
        self.mark_running(&new.callee);
        for argument in &new.arguments {
            if let Some(argument) = argument.as_expression() {
                self.mark_running(argument);
            }
        }
        walk::walk_new_expression(self, new);
    }

    fn visit_tagged_template_expression(&mut self, tagged: &TaggedTemplateExpression<'a>) {
        self.mark_running(&tagged.tag);
        walk::walk_tagged_template_expression(self, tagged);
    }

    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        if let Some((reference, path)) = read_path(member) {
            self.read(reference, path);
        } else {
            walk::walk_static_member_expression(self, member);
        }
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
