//! A module's generic function constants are the functions they name.
//!
//! `const pick = <T>(xs: readonly T[]): T => xs[0]` at the top of a module and
//! `function pick<T>(xs: readonly T[]): T { return xs[0]; }` behave alike when
//! called: the binding never changes, and in a module (strict mode) neither
//! has a `this` of its own to observe (an arrow sees the module's `undefined`,
//! a plain call gives the function `undefined`). Lowering keeps one path for
//! both, the declaration's, so a generic constant gets what a generic
//! declaration gets: its Rust generic definition, and a definition per
//! call where that one cannot carry a type parameter
//! (`decls/overload_bodies.rs`). The declaration takes the initializer's
//! spans, so the checker's facts about it still apply, and the binding's name
//! as its own, where the checker names the constant's calls
//! (`smelt_ts_types::walk::instantiable_name`).
//!
//! Left as they are: a constant with a type annotation (the annotation, not
//! the function, is the binding's type), a function expression named apart
//! from its binding, an arrow that reads `arguments` (a function would read
//! its own), a non-generic function (which already lowers as an item), and a
//! declarator that shares its statement with another.

use oxc::allocator::{Allocator, Box as ArenaBox, Vec as ArenaVec};
use oxc::ast::ast::{
    ArrowFunctionBody, ArrowFunctionExpression, BindingIdentifier, BindingPattern, Declaration,
    Expression, Function, FunctionBody, FunctionType, IdentifierReference, Program, Statement,
    VariableDeclaration, VariableDeclarationKind,
};
use oxc::ast::builder::AstBuilder;
use oxc::ast_visit::{Visit, walk};
use oxc::span::GetSpan;

/// Rewrite each top-level generic function constant of `program` into the
/// function declaration it names.
pub(in crate::lowering) fn rewrite_generic_function_consts<'a>(
    program: &mut Program<'a>,
    allocator: &'a Allocator,
) {
    let builder = AstBuilder::new(allocator);
    for statement in &mut program.body {
        match statement {
            Statement::VariableDeclaration(declaration) => {
                if let Some(function) = declared_function(declaration, &builder, allocator) {
                    *statement =
                        Statement::FunctionDeclaration(ArenaBox::new_in(function, &allocator));
                }
            }
            Statement::ExportDeclaration(export) => {
                if let Declaration::VariableDeclaration(declaration) = &mut export.declaration
                    && let Some(function) = declared_function(declaration, &builder, allocator)
                {
                    export.declaration =
                        Declaration::FunctionDeclaration(ArenaBox::new_in(function, &allocator));
                }
            }
            _ => {}
        }
    }
}

/// The function declaration `declaration` names, when it is a lone generic
/// function constant; the initializer is taken out of it.
fn declared_function<'a>(
    declaration: &mut VariableDeclaration<'a>,
    builder: &AstBuilder<'a>,
    allocator: &'a Allocator,
) -> Option<Function<'a>> {
    let [declarator] = declaration.declarations.as_slice() else {
        return None;
    };
    let BindingPattern::BindingIdentifier(binding) = &declarator.id else {
        return None;
    };
    let qualifies = match &declarator.init {
        Some(Expression::ArrowFunctionExpression(arrow)) => {
            arrow.type_parameters.is_some() && !reads_arguments(arrow)
        }
        Some(Expression::FunctionExpression(function)) => {
            function.type_parameters.is_some()
                && function
                    .id
                    .as_ref()
                    .is_none_or(|own| own.name == binding.name)
        }
        _ => false,
    };
    (qualifies && declarator.type_annotation.is_none())
        .then(|| function_of_const(declaration, builder, allocator))?
}

/// The function that `declaration`, a `const` of one name, holds, as a declaration
/// of that name; the initializer is taken out of it.
#[expect(
    clippy::redundant_pub_crate,
    reason = "the copies of functions are written with it; `pub` here would be an unreachable_pub"
)]
pub(crate) fn function_of_const<'a>(
    declaration: &mut VariableDeclaration<'a>,
    builder: &AstBuilder<'a>,
    allocator: &'a Allocator,
) -> Option<Function<'a>> {
    if declaration.declare
        || declaration.kind != VariableDeclarationKind::Const
        || declaration.declarations.len() != 1
    {
        return None;
    }
    let declarator = declaration.declarations.first_mut()?;
    let BindingPattern::BindingIdentifier(binding) = &declarator.id else {
        return None;
    };
    let id = BindingIdentifier::new(binding.span, binding.name, builder);
    match declarator.init.take()? {
        Expression::ArrowFunctionExpression(arrow) => {
            Some(function_of_arrow(arrow.unbox(), id, builder, allocator))
        }
        Expression::FunctionExpression(function) => {
            let mut function = function.unbox();
            function.r#type = FunctionType::FunctionDeclaration;
            function.id = Some(id);
            Some(function)
        }
        _ => None,
    }
}

/// The declaration named `id` with the signature and body of `arrow`, at its
/// span; a concise body is the `return` of its expression.
fn function_of_arrow<'a>(
    arrow: ArrowFunctionExpression<'a>,
    id: BindingIdentifier<'a>,
    builder: &AstBuilder<'a>,
    allocator: &'a Allocator,
) -> Function<'a> {
    let body = match arrow.body {
        ArrowFunctionBody::FunctionBody(body) => body,
        expression => {
            let expression = expression.into_expression();
            let span = expression.span();
            let mut statements = ArenaVec::new_in(&allocator);
            statements.push(Statement::new_return_statement(
                span,
                Some(expression),
                builder,
            ));
            ArenaBox::new_in(
                FunctionBody::new(span, ArenaVec::new_in(&allocator), statements, builder),
                &allocator,
            )
        }
    };
    Function::new(
        arrow.span,
        FunctionType::FunctionDeclaration,
        Some(id),
        false,
        arrow.r#async,
        false,
        arrow.type_parameters,
        None,
        arrow.params,
        arrow.return_type,
        Some(body),
        builder,
    )
}

/// Whether `arrow` reads `arguments` outside any nested non-arrow function.
fn reads_arguments(arrow: &ArrowFunctionExpression<'_>) -> bool {
    let mut finder = ArgumentsFinder::default();
    walk::walk_arrow_function_expression(&mut finder, arrow);
    finder.found
}

/// Finds an `arguments` reference that is not a nested function's own.
#[derive(Default)]
struct ArgumentsFinder {
    /// Whether one was seen.
    found: bool,
}

impl<'a> Visit<'a> for ArgumentsFinder {
    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        self.found |= it.name == "arguments";
    }

    fn visit_function(&mut self, _it: &Function<'a>, _flags: oxc::syntax::scope::ScopeFlags) {
        // A nested `function` has its own `arguments`.
    }
}
