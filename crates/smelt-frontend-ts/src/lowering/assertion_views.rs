//! Assertion views: `const view = erased as T` keeps the erased value.
//!
//! A type assertion does nothing at run time, so after
//! `const pattern = x as Matcher` the binding holds whatever `x` holds. When
//! `x` is erased (`unknown`/`any`), materializing a `Matcher` struct at the
//! declaration is a checked conversion that `x` need not pass, and code that
//! asserts and then *inspects* is exactly code that does not know yet:
//! ts-pattern's type guard
//!
//! ```ts
//! const isMatcher = (x: unknown): x is Matcher => {
//!   const pattern = x as Matcher;
//!   return pattern && !!pattern[symbols.matcher];
//! };
//! ```
//!
//! is called with every pattern a user writes: arrays, strings, numbers, `null`,
//! plain objects. Materializing panicked on each non-object ("expected Matcher,
//! got array"), and on a plain object it produced a struct whose method is
//! always present, so `!!pattern[symbols.matcher]` folded to `true` and every
//! object counted as a matcher.
//!
//! # The rule
//!
//! A `const` binding with no annotation whose initializer is `operand as T` (or
//! `<T>operand`), where `operand` is a plain read that lowers to an erased
//! value and `T` is a structural object type (an interface or object type
//! literal: a generated struct, or a record) rather than a class, is
//! an *assertion view*: the local holds the erased value itself, and the
//! asserted `T` is remembered by the declaration
//! ([`crate::context::RecordReadFacts::assertion_views`]), so a closure that
//! captures the view, and one nested in it, reads it as a view too.
//!
//! An object literal that leaves out a property `T` requires is such a value
//! too (`const o = {} as Options; o.name = "n"; ...`): it is not a `T` until
//! the program has filled it in, so the binding holds the object itself, and
//! every write lands on it.
//!
//! * A read of the view as a value stands for `T`: it is the same checked
//!   `UnknownCast` the declaration used to perform, moved to the use
//!   (`expr::references`). A value that does not fit fails where it is used as
//!   a `T`, as the Rust port would.
//! * A read that only probes the view reads the erased value: a bracket read
//!   (`view[key]`) is the property lookup on the value
//!   ([`ModuleBuilder::assertion_view_read`]), and a truthiness test (`if
//!   (view)`, `!view`, `view && guard`) tests the value.
//! * A dot read or write (`view.member`) is one of the erased value's own
//!   property, at the type `T` declares for it
//!   (`crate::lowering::asserted_member_read`).
//! * A method call (`view.method()`) uses the view as a `T`: the materialized
//!   struct's slot binds the method to its object.
//!
//! # Why the local is erased
//!
//! The binding holds a value whose shape the program has not established: it
//! is the input of a runtime check. That is the dynamic boundary
//! `SmeltUnknown` exists for (a value inspected through runtime narrowing),
//! and no concrete type can hold it: an array is not a `Matcher`. The
//! regression test `assertion_view_probes` passes arrays, strings, numbers,
//! `null` and plain objects through such a guard.
//!
//! A module-level view that a function or a module object reads lives in a
//! module slot, which holds the erased value too; its reads are the same
//! ([`ModuleBuilder::slot_assertion_view`]).
//!
//! # Casts to a primitive
//!
//! `const name = value as string` holds the erased value as well, and each read of `name`
//! is that cast ([`Body::push_written_cast`]): one that takes any value reads what `value`
//! was. The declaration converts nothing: `null` throws at the first read that needs the
//! `string`, and a program that never gets to one goes on, as in JavaScript. Reads that
//! are sure to follow one another share the conversion (`smelt_mir`'s `PresentOnce`).
//!
//! The view is a copy of the operand, so a later write to the operand does not
//! reach it, as with any `const`.

use crate::lowering::body_arena::BodyArena;
use crate::lowering::erasure::NotNewErasure;
use crate::lowering::js_text::static_name_text;
use crate::lowering::peel::{Wrappers, peel};
use crate::lowering::record_reads::source_span;
use oxc::ast::ast::{
    BindingPattern, Declaration, Expression, IdentifierReference, Program, Statement,
    TSInterfaceDeclaration, TSSignature, TSType, TSTypeAliasDeclaration, TSTypeName,
    VariableDeclarationKind, VariableDeclarator,
};
use oxc::span::GetSpan;
use smelt_hir::{Body, Expr, ExprKind, LocalDecl, Pattern, Stmt, Type};
use std::collections::{HashMap, HashSet};

use crate::SmeltError;
use crate::context::MutableGlobalRef;
use crate::lowering::ModuleBuilder;

/// The members that the interfaces and object type aliases at the top level of
/// a module require, by the type's name. Read from the source, so they are
/// known before the declarations are lowered.
#[derive(Default)]
pub(in crate::lowering) struct RequiredMembers {
    /// What each declared name requires.
    declared: HashMap<String, DeclaredMembers>,
}

/// What one declaration requires.
#[derive(Default)]
struct DeclaredMembers {
    /// The members it writes without a `?`.
    required: Vec<String>,
    /// The names of the interfaces it extends.
    parents: Vec<String>,
}

impl RequiredMembers {
    /// The declarations at the top level of `program`, exported or not.
    pub(in crate::lowering) fn collect(
        program: &Program<'_>,
        can_be_missing: &dyn Fn(u32) -> bool,
    ) -> Self {
        let mut members = Self::default();
        for statement in &program.body {
            match statement {
                Statement::TSInterfaceDeclaration(interface) => {
                    members.add_interface(interface, can_be_missing);
                }
                Statement::TSTypeAliasDeclaration(alias) => {
                    members.add_alias(alias, can_be_missing);
                }
                Statement::ExportDeclaration(export) => match &export.declaration {
                    Declaration::TSInterfaceDeclaration(interface) => {
                        members.add_interface(interface, can_be_missing);
                    }
                    Declaration::TSTypeAliasDeclaration(alias) => {
                        members.add_alias(alias, can_be_missing);
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        members
    }

    /// Declarations of one interface merge.
    fn add_interface(
        &mut self,
        interface: &TSInterfaceDeclaration<'_>,
        can_be_missing: &dyn Fn(u32) -> bool,
    ) {
        let declared = self
            .declared
            .entry(interface.id.name.to_string())
            .or_default();
        declared
            .required
            .extend(required_names(&interface.body.body, can_be_missing));
        declared.parents.extend(interface.extends.iter().filter_map(
            |parent| match &parent.type_name {
                TSTypeName::IdentifierReference(name) => Some(name.name.to_string()),
                TSTypeName::QualifiedName(_) | TSTypeName::ThisExpression(_) => None,
            },
        ));
    }

    /// An alias of an object type requires what that type writes.
    fn add_alias(
        &mut self,
        alias: &TSTypeAliasDeclaration<'_>,
        can_be_missing: &dyn Fn(u32) -> bool,
    ) {
        if let TSType::TSTypeLiteral(literal) = &alias.type_annotation {
            self.declared
                .entry(alias.id.name.to_string())
                .or_default()
                .required
                .extend(required_names(&literal.members, can_be_missing));
        }
    }

    /// What the type `name` requires, inherited members included.
    fn of(&self, name: &str) -> Vec<&str> {
        let mut found = Vec::new();
        let mut visited = HashSet::new();
        let mut pending = vec![name];
        while let Some(next) = pending.pop() {
            if visited.insert(next)
                && let Some(declared) = self.declared.get(next)
            {
                found.extend(declared.required.iter().map(String::as_str));
                pending.extend(declared.parents.iter().map(String::as_str));
            }
        }
        found
    }
}

/// The names of the members among `members` that are not optional, nor among
/// those a value can lack, which `can_be_missing` says by where the name starts.
fn required_names(
    members: &[TSSignature<'_>],
    can_be_missing: &dyn Fn(u32) -> bool,
) -> Vec<String> {
    members
        .iter()
        .filter_map(|member| match member {
            TSSignature::TSPropertySignature(property)
                if !property.optional && !can_be_missing(property.key.span().start) =>
            {
                property.key.static_name()
            }
            TSSignature::TSMethodSignature(method) if !method.optional => method.key.static_name(),
            _ => None,
        })
        .map(|name| static_name_text(name).into_owned())
        .collect()
}

/// The parts of `const view = operand as asserted`.
struct AssertionView<'e, 'a> {
    /// The value under the assertion.
    operand: &'e Expression<'a>,
    /// The type it is asserted to.
    asserted: smelt_hir::TypeId,
}

impl ModuleBuilder<'_> {
    /// The assertion view `declarator` may declare, by its shape; see the module
    /// docs. Whether it is one is settled by its operand's type
    /// ([`Self::erased_operand_value`]).
    fn assertion_view_shape<'e, 'a>(
        &mut self,
        kind: VariableDeclarationKind,
        declarator: &'e VariableDeclarator<'a>,
    ) -> Option<AssertionView<'e, 'a>> {
        if kind != VariableDeclarationKind::Const || declarator.type_annotation.is_some() {
            return None;
        }
        let (operand, annotation) = declarator.init.as_ref().and_then(asserted_operand)?;
        let literal = matches!(
            peel(operand, Wrappers::Casts),
            Expression::ObjectExpression(_)
        );
        if !literal && !is_plain_read(operand) {
            return None;
        }
        // A class keeps the ordinary assertion: an erased instance converts
        // back to its class with its identity, and its object type is not a
        // shape the value may lack but the instance itself.
        if let TSType::TSTypeReference(reference) = annotation
            && let TSTypeName::IdentifierReference(name) = &reference.type_name
            && self.classes.contains(name.name.as_str())
        {
            return None;
        }
        let asserted = self.ts_type_to_hir(annotation).ok()?;
        if !matches!(
            self.ctx.krate.types.get(asserted),
            Some(Type::Class { .. } | Type::Dict(..))
        ) || (literal && !self.is_incomplete_literal(operand, asserted))
        {
            return None;
        }
        Some(AssertionView { operand, asserted })
    }

    /// The erased value a view of `operand` holds. `None`, having lowered
    /// nothing, when `operand` has a type of its own: then the assertion
    /// converts it as usual.
    fn erased_operand_value(
        &mut self,
        operand: &Expression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        // not a new erasure: compared against, and the operand is already erased
        let unknown_ty = self.unknown_type(NotNewErasure::ErasedUpstream);
        let literal = peel(operand, Wrappers::Casts);
        if matches!(literal, Expression::ObjectExpression(_)) {
            let span = self.expression_span(operand);
            let value = self.expression(literal, body)?;
            return Ok(Some(body.push_expr(Expr {
                kind: ExprKind::UnknownCast {
                    value,
                    target: unknown_ty,
                },
                ty: unknown_ty,
                span,
            })));
        }
        let mark = self.speculation_mark(body);
        let value = self.expression(operand, body)?;
        if Self::expr_ty(body, value) == unknown_ty {
            return Ok(Some(value));
        }
        self.roll_back_to(mark, body);
        Ok(None)
    }

    /// Lower `const view = erased as T` as an assertion view; see the module
    /// docs. Returns `false`, having lowered nothing, for any other declarator.
    pub(in crate::lowering) fn assertion_view_declarator(
        &mut self,
        kind: VariableDeclarationKind,
        declarator: &VariableDeclarator<'_>,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<bool, SmeltError> {
        let BindingPattern::BindingIdentifier(binding) = &declarator.id else {
            return Ok(false);
        };
        // The slot holds the view (`Self::slot_assertion_view`).
        if self.is_lifted_global_declarator(binding.name.as_str(), binding.span) {
            return Ok(false);
        }
        let Some(view) = self.assertion_view_shape(kind, declarator) else {
            return Ok(false);
        };
        let Some(value) = self.erased_operand_value(view.operand, body)? else {
            return Ok(false);
        };
        let unknown_ty = Self::expr_ty(body, value);
        let symbol = self.intern_source_name(binding.name.as_str());
        let local = body.push_local(LocalDecl {
            name: Some(symbol),
            ty: unknown_ty,
            mutable: false,
            span: self.span(binding.span.start, binding.span.end),
        });
        self.scope.bind(binding.name.as_str().to_owned(), local);
        self.ctx.record_reads.assertion_views.insert(
            source_span(self.span(binding.span.start, binding.span.end)),
            view.asserted,
        );
        let pat = body.push_pattern(Pattern::Binding(local));
        body.push_stmt_to_block(
            block,
            Stmt::Let {
                pat,
                ty: unknown_ty,
                value: Some(value),
            },
        );
        Ok(true)
    }

    /// The type the assertion view `local` stands for; `None` for any other
    /// local of `body`.
    pub(in crate::lowering) fn assertion_view(
        &self,
        local: smelt_hir::LocalId,
        body: &Body,
    ) -> Option<smelt_hir::TypeId> {
        let decl = body.local_at(local)?;
        let asserted = self
            .ctx
            .record_reads
            .assertion_views
            .get(&source_span(decl.span))?;
        // The declaration may have been lowered again as an ordinary local.
        matches!(self.ctx.krate.types.get(decl.ty), Some(Type::Unknown)).then_some(*asserted)
    }

    /// The erased value a slot that holds an assertion view starts with, from
    /// the view's initializer `operand as T`.
    pub(in crate::lowering) fn asserted_slot_value(
        &mut self,
        init: &Expression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Some((operand, _)) = asserted_operand(init) else {
            return Ok(None);
        };
        self.erased_operand_value(operand, body)
    }

    /// The type a module-level assertion view stands for, when `declarator`,
    /// which gets a module slot, declares one: the slot holds the erased value
    /// ([`crate::context::HirCtx::assertion_view_slots`]).
    pub(in crate::lowering) fn slot_assertion_view(
        &mut self,
        kind: VariableDeclarationKind,
        declarator: &VariableDeclarator<'_>,
    ) -> Option<smelt_hir::TypeId> {
        let view = self.assertion_view_shape(kind, declarator)?;
        let mut probe = Body::new(None, self.expression_span(view.operand));
        let mark = self.speculation_mark(&probe);
        let value = self.erased_operand_value(view.operand, &mut probe);
        self.roll_back_to(mark, &mut probe);
        matches!(value, Ok(Some(_))).then_some(view.asserted)
    }

    /// Whether `expression` is, under its assertions, an object literal that
    /// leaves out a property the structural type `asserted` requires. A
    /// literal with a spread or a computed key does not say.
    pub(in crate::lowering) fn is_incomplete_literal(
        &self,
        expression: &Expression<'_>,
        asserted: smelt_hir::TypeId,
    ) -> bool {
        let Expression::ObjectExpression(object) = peel(expression, Wrappers::Casts) else {
            return false;
        };
        let Some(&Type::Class { name, .. }) = self.ctx.krate.types.get(asserted) else {
            return false;
        };
        if self.class_by_symbol(name).is_some() {
            return false;
        }
        let written: Option<Vec<_>> = object
            .properties
            .iter()
            .map(|property| match property {
                oxc::ast::ast::ObjectPropertyKind::ObjectProperty(property)
                    if !property.computed =>
                {
                    property.key.static_name()
                }
                _ => None,
            })
            .collect();
        let Some(written) = written else {
            return false;
        };
        let source = |symbol| self.ctx.krate.symbols.source(symbol);
        if let Some(fields) = self.contextual_record_literal_fields(asserted) {
            return fields.iter().any(|field| {
                !field.optional
                    && !source(field.name)
                        .is_some_and(|required| written.iter().any(|key| key == required))
            });
        }
        // A type this module declares further down has no fields yet.
        source(name).is_some_and(|declared| {
            self.required_members
                .of(declared)
                .iter()
                .any(|member| !written.iter().any(|key| key == member))
        })
    }

    /// The object literal under the assertions of `expression`, when it is
    /// incomplete ([`Self::is_incomplete_literal`]) and fills a slot that holds
    /// a dictionary: `{} as { a: string }` for a `Record<string, string>`. A
    /// dictionary requires no property, so the literal is written as one.
    pub(in crate::lowering) fn incomplete_literal_at_dictionary<'e>(
        &mut self,
        expression: &'e Expression<'e>,
        slot: Option<smelt_hir::TypeId>,
    ) -> Option<&'e Expression<'e>> {
        if !matches!(self.ctx.krate.types.get(slot?), Some(Type::Dict(..))) {
            return None;
        }
        let (operand, annotation) = asserted_operand(expression)?;
        let literal = peel(operand, Wrappers::Casts);
        if !matches!(literal, Expression::ObjectExpression(_)) {
            return None;
        }
        let asserted = self.ts_type_to_hir(annotation).ok()?;
        self.is_incomplete_literal(literal, asserted)
            .then_some(literal)
    }

    /// The erased value behind `expression` when it names an assertion view
    /// (through parentheses), for a read that only probes it: a member read or
    /// a truthiness test. `None` for any other expression.
    pub(in crate::lowering) fn assertion_view_read(
        &mut self,
        expression: &Expression<'_>,
        body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        let Expression::Identifier(identifier) = peel(expression, Wrappers::Parens) else {
            return None;
        };
        self.named_assertion_view(identifier, body)
            .map(|(value, _)| value)
    }

    /// The erased value the assertion view `identifier` holds, with the type it
    /// stands for. `None` for a binding that is no view.
    pub(in crate::lowering) fn named_assertion_view(
        &mut self,
        identifier: &IdentifierReference<'_>,
        body: &mut Body,
    ) -> Option<(smelt_hir::ExprId, smelt_hir::TypeId)> {
        let name = identifier.name.as_str();
        let span = self.span(identifier.span.start, identifier.span.end);
        if let Some(local) = self.scope.lookup(name)
            && body.local_at(local).is_some()
        {
            let asserted = self.assertion_view(local, body)?;
            let ty = Self::local_ty(body, local);
            let value = body.push_expr(Expr {
                kind: ExprKind::Local(local),
                ty,
                span,
            });
            return Some((value, asserted));
        }
        let MutableGlobalRef { item, ty } = self.mutable_global_ref(name)?;
        let asserted = self.ctx.assertion_view_slots.get(&item).copied()?;
        Some((self.module_global_read(item, ty, span, body), asserted))
    }

    /// `view && guard` in a value position, where `view` is an assertion view
    /// and `guard` is a boolean: the guard behind the view's truthiness.
    ///
    /// TypeScript types the expression as the guard's `boolean` (an object type
    /// is never falsy to the checker), and a falsy view at run time is a value
    /// outside that type; within it, the expression is `false`. This is the
    /// guard shape of a type predicate (`return view && !!view[key]`). `None`,
    /// having lowered nothing, for any other expression.
    pub(in crate::lowering) fn assertion_view_guard(
        &mut self,
        logical: &oxc::ast::ast::LogicalExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if logical.operator != oxc::ast::ast::LogicalOperator::And {
            return Ok(None);
        }
        let mark = self.speculation_mark(body);
        let Some(view) = self.assertion_view_read(&logical.left, body) else {
            return Ok(None);
        };
        let span = self.span(logical.span.start, logical.span.end);
        let lhs = self.lowered_condition_expression(view, span, body)?;
        let rhs = self.expression(&logical.right, body)?;
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);
        if Self::expr_ty(body, rhs) != bool_ty {
            self.roll_back_to(mark, body);
            return Ok(None);
        }
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::BinOp {
                op: smelt_hir::BinOp::And,
                lhs,
                rhs,
            },
            ty: bool_ty,
            span,
        })))
    }
}

/// The operand and asserted type of `(operand as T)` / `<T>operand`, through parentheses.
pub(in crate::lowering) fn asserted_operand<'e, 'a>(
    object: &'e Expression<'a>,
) -> Option<(&'e Expression<'a>, &'e TSType<'a>)> {
    match object {
        Expression::ParenthesizedExpression(inner) => asserted_operand(&inner.expression),
        Expression::TSAsExpression(assertion) => {
            Some((&assertion.expression, &assertion.type_annotation))
        }
        Expression::TSTypeAssertion(assertion) => {
            Some((&assertion.expression, &assertion.type_annotation))
        }
        _ => None,
    }
}

/// Whether lowering `expression` only reads: a binding, `this`, or a
/// non-optional static member / literal-index element chain over one.
pub(in crate::lowering) fn is_plain_read(expression: &Expression<'_>) -> bool {
    match expression {
        Expression::Identifier(_) | Expression::ThisExpression(_) => true,
        Expression::ParenthesizedExpression(inner) => is_plain_read(&inner.expression),
        Expression::StaticMemberExpression(member) => {
            !member.optional && is_plain_read(&member.object)
        }
        Expression::ComputedMemberExpression(member) => {
            !member.optional
                && matches!(
                    member.expression,
                    Expression::NumericLiteral(_) | Expression::StringLiteral(_)
                )
                && is_plain_read(&member.object)
        }
        _ => false,
    }
}
