//! Parameters of generator functions, bound when the generator is called.
//!
//! JavaScript binds the parameters of `function* g(a = first())` when `g` is
//! called, and runs the body at the first `next()`. A generator whose defaults
//! or patterns could tell the difference is split, as `TypeScript`'s own
//! downlevel output splits every one:
//!
//! ```ts
//! function g(a = first()) { return (function* () { .. })(); }
//! ```
//!
//! The body keeps the outer function's `this` and `arguments` through two
//! constants. A body that reads `super` or `new.target` has no such constant,
//! and stays whole.

use oxc::allocator::{Allocator, Box as ArenaBox, CloneIn, Vec as ArenaVec};
use oxc::ast::ast::{
    ArrayPattern, BindingIdentifier, BindingPattern, ClassBody, Expression, FormalParameterKind,
    FormalParameters, Function, FunctionBody, FunctionType, IdentifierReference, NewTarget,
    ObjectPattern, Program, Statement, Super, TSType, TSTypeAnnotation, VariableDeclaration,
    VariableDeclarationKind, VariableDeclarator,
};
use oxc::ast::builder::AstBuilder;
use oxc::ast_visit::{Visit, VisitMut, walk, walk_mut};
use oxc::span::Span;
use oxc::syntax::scope::ScopeFlags;

/// The constant that holds the outer function's `this`.
const OUTER_THIS: &str = "__smelt_outer_this";
/// The constant that holds the outer function's `arguments`.
const OUTER_ARGUMENTS: &str = "__smelt_outer_arguments";

/// Split every generator of `program` whose parameters evaluate something.
#[expect(
    clippy::redundant_pub_crate,
    reason = "the crate's entry points call it; `pub` here would be an unreachable_pub"
)]
pub(crate) fn bind_at_call<'a>(program: &mut Program<'a>, allocator: &'a Allocator) {
    GeneratorParams {
        builder: AstBuilder::new(allocator),
        allocator,
    }
    .visit_program(program);
}

/// The visitor of [`bind_at_call`].
struct GeneratorParams<'a> {
    /// Builds the nodes of the split form.
    builder: AstBuilder<'a>,
    /// Holds their lists.
    allocator: &'a Allocator,
}

impl<'a> GeneratorParams<'a> {
    /// Make `function` an ordinary function that binds its parameters and
    /// returns the generator of its body.
    fn split(&self, function: &mut Function<'a>) {
        let Some(mut body) = function.body.take() else {
            return;
        };
        let mut outer = OuterReads {
            builder: &self.builder,
            this: false,
            arguments: false,
        };
        outer.visit_function_body(&mut body);
        let span = body.span;
        let mut statements = ArenaVec::new_in(&self.allocator);
        if outer.this {
            let this = Expression::new_this_expression(span, &self.builder);
            statements.push(self.constant(OUTER_THIS, this, span));
        }
        if outer.arguments {
            let arguments = Expression::new_identifier(span, "arguments", &self.builder);
            statements.push(self.constant(OUTER_ARGUMENTS, arguments, span));
        }
        let generator = Expression::new_function_expression(
            function.span,
            FunctionType::FunctionExpression,
            None,
            true,
            function.r#async,
            false,
            None,
            None,
            ArenaBox::new_in(
                FormalParameters::new(
                    function.params.span,
                    FormalParameterKind::FormalParameter,
                    ArenaVec::new_in(&self.allocator),
                    None,
                    &self.builder,
                ),
                &self.allocator,
            ),
            function
                .return_type
                .as_ref()
                .map(|annotation| annotation.clone_in(self.allocator)),
            Some(body),
            &self.builder,
        );
        let call = Expression::new_call_expression(
            span,
            generator,
            None,
            ArenaVec::new_in(&self.allocator),
            false,
            &self.builder,
        );
        statements.push(Statement::new_return_statement(
            span,
            Some(call),
            &self.builder,
        ));
        function.body = Some(ArenaBox::new_in(
            FunctionBody::new(
                span,
                ArenaVec::new_in(&self.allocator),
                statements,
                &self.builder,
            ),
            &self.allocator,
        ));
        function.generator = false;
        function.r#async = false;
    }

    /// `const name = value;`
    fn constant(&self, name: &'static str, value: Expression<'a>, span: Span) -> Statement<'a> {
        let binding = BindingPattern::new_binding_identifier(span, name, &self.builder);
        let mut declarations = ArenaVec::new_in(&self.allocator);
        declarations.push(VariableDeclarator::new(
            span,
            binding,
            None,
            Some(value),
            false,
            &self.builder,
        ));
        Statement::VariableDeclaration(ArenaBox::new_in(
            VariableDeclaration::new(
                span,
                VariableDeclarationKind::Const,
                declarations,
                false,
                &self.builder,
            ),
            &self.allocator,
        ))
    }
}

impl<'a> VisitMut<'a> for GeneratorParams<'a> {
    fn visit_function(&mut self, function: &mut Function<'a>, flags: ScopeFlags) {
        if function.generator && parameters_evaluate(function) && !names_its_own(function) {
            self.split(function);
        }
        walk_mut::walk_function(self, function, flags);
    }
}

/// Whether binding the parameters of `function` evaluates something whose
/// result or effect depends on when it runs: anything but a literal, a
/// function, or an earlier parameter. A pattern reads the argument it takes
/// apart.
fn parameters_evaluate(function: &Function<'_>) -> bool {
    let mut finder = Evaluation::default();
    for parameter in &function.params.items {
        finder.visit_formal_parameter(parameter);
    }
    finder.found
}

/// Finds an expression in a parameter list whose value depends on when it is
/// evaluated.
#[derive(Default)]
struct Evaluation {
    /// The names bound so far.
    bound: Vec<String>,
    /// Whether one was seen.
    found: bool,
}

impl<'a> Visit<'a> for Evaluation {
    fn visit_binding_identifier(&mut self, binding: &BindingIdentifier<'a>) {
        self.bound.push(binding.name.to_string());
    }

    fn visit_identifier_reference(&mut self, reference: &IdentifierReference<'a>) {
        let name = reference.name.as_str();
        self.found |= !matches!(name, "undefined" | "NaN" | "Infinity")
            && !self.bound.iter().any(|bound| bound == name);
    }

    fn visit_expression(&mut self, expression: &Expression<'a>) {
        match expression {
            Expression::FunctionExpression(_) | Expression::ArrowFunctionExpression(_) => {}
            Expression::CallExpression(_)
            | Expression::NewExpression(_)
            | Expression::ChainExpression(_)
            | Expression::TaggedTemplateExpression(_)
            | Expression::ImportExpression(_)
            | Expression::AssignmentExpression(_)
            | Expression::UpdateExpression(_)
            | Expression::ClassExpression(_)
            | Expression::StaticMemberExpression(_)
            | Expression::ComputedMemberExpression(_)
            | Expression::PrivateFieldExpression(_)
            | Expression::ThisExpression(_) => self.found = true,
            _ => walk::walk_expression(self, expression),
        }
    }

    fn visit_object_pattern(&mut self, _: &ObjectPattern<'a>) {
        self.found = true;
    }

    fn visit_array_pattern(&mut self, _: &ArrayPattern<'a>) {
        self.found = true;
    }

    fn visit_ts_type_annotation(&mut self, _: &TSTypeAnnotation<'a>) {}

    fn visit_ts_type(&mut self, _: &TSType<'a>) {}
}

/// Whether the body of `function` reads `super` or `new.target`.
fn names_its_own(function: &Function<'_>) -> bool {
    let mut finder = OwnFrame::default();
    if let Some(body) = &function.body {
        finder.visit_function_body(body);
    }
    finder.found
}

/// Finds a `super` or a `new.target` that is no nested function's.
#[derive(Default)]
struct OwnFrame {
    /// Whether one was seen.
    found: bool,
}

impl<'a> Visit<'a> for OwnFrame {
    fn visit_super(&mut self, _: &Super) {
        self.found = true;
    }

    fn visit_new_target(&mut self, _: &NewTarget) {
        self.found = true;
    }

    fn visit_function(&mut self, _: &Function<'a>, _: ScopeFlags) {}
}

/// Rewrites the reads of a function's own `this` and `arguments` to the
/// constants that hold them, and says which there were.
struct OuterReads<'b, 'a> {
    /// Builds the constants' references.
    builder: &'b AstBuilder<'a>,
    /// Whether the body reads `this`.
    this: bool,
    /// Whether the body reads `arguments`.
    arguments: bool,
}

impl<'a> VisitMut<'a> for OuterReads<'_, 'a> {
    fn visit_expression(&mut self, expression: &mut Expression<'a>) {
        if let Expression::ThisExpression(this) = expression {
            self.this = true;
            let span = this.span;
            *expression = Expression::new_identifier(span, OUTER_THIS, self.builder);
            return;
        }
        walk_mut::walk_expression(self, expression);
    }

    fn visit_identifier_reference(&mut self, reference: &mut IdentifierReference<'a>) {
        if reference.name == "arguments" {
            self.arguments = true;
            reference.name = OUTER_ARGUMENTS.into();
        }
    }

    fn visit_function(&mut self, _: &mut Function<'a>, _: ScopeFlags) {}

    fn visit_class_body(&mut self, _: &mut ClassBody<'a>) {}
}
