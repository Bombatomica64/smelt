//! Members of a global taken apart by a pattern.
//!
//! `const { parse, stringify: text } = JSON` reads `JSON.parse` and `JSON.stringify`.
//! Smelt knows a member of a host global where it is written as a member, so the
//! pattern is rewritten to what it means before lowering:
//! `const parse = JSON.parse, text = JSON.stringify`. Reading the global has no effect
//! of its own, so reading it once for each name changes nothing.
//!
//! A default is what the name gets where the member is `undefined`:
//! `const { groupBy = mine } = Object` is
//! `const groupBy = Object.groupBy === undefined ? mine : Object.groupBy`.
//!
//! A name the module declares is no global. What a pattern binds by a nested pattern or a
//! computed name stays a pattern, and so does one with a rest element.

use oxc::allocator::{Allocator, Vec as ArenaVec};
use oxc::ast::ast::{
    BindingPattern, BindingProperty, Expression, Ident, IdentifierName, IdentifierReference,
    Program, PropertyKey, StaticMemberExpression, VariableDeclaration, VariableDeclarator,
};
use oxc::ast::builder::AstBuilder;
use oxc::ast_visit::{Visit, VisitMut, walk, walk_mut};
use oxc::semantic::{Scoping, SemanticBuilder};
use oxc::span::GetSpan;
use oxc::syntax::operator::BinaryOperator;

/// Rewrites each pattern of `program` that takes a global apart (see the module docs).
pub(in crate::lowering) fn name_destructured_globals<'a>(
    program: &mut Program<'a>,
    allocator: &'a Allocator,
) {
    let mut candidates = Candidates(false);
    candidates.visit_program(program);
    if !candidates.0 {
        return;
    }
    let scoping = SemanticBuilder::new()
        .build(program)
        .semantic
        .into_scoping();
    Rewrite {
        allocator,
        builder: AstBuilder::new(allocator),
        scoping: &scoping,
    }
    .visit_program(program);
}

/// The name `declarator` takes apart, when its pattern names a member.
fn taken_apart<'d, 'a>(
    declarator: &'d VariableDeclarator<'a>,
) -> Option<&'d IdentifierReference<'a>> {
    let BindingPattern::ObjectPattern(pattern) = &declarator.id else {
        return None;
    };
    let Some(Expression::Identifier(name)) = &declarator.init else {
        return None;
    };
    // `arguments` belongs to its function, `undefined` has no members, and a member of
    // the global object is a global, which the name it is bound to would shadow.
    let is_plain = pattern.rest.is_none()
        && declarator.type_annotation.is_none()
        && !matches!(name.name.as_str(), "arguments" | "undefined" | "globalThis");
    (is_plain
        && pattern
            .properties
            .iter()
            .any(|property| named_member(property).is_some()))
    .then_some(name)
}

/// The member `property` binds a name to. The object a member `prototype` holds and
/// the template tag `String.raw` are no values Smelt has where they are written as members.
fn named_member<'a>(property: &BindingProperty<'a>) -> Option<Ident<'a>> {
    let bound = match &property.value {
        BindingPattern::AssignmentPattern(with_default) => &with_default.left,
        plain => plain,
    };
    matches!(bound, BindingPattern::BindingIdentifier(_))
        .then(|| member_name(&property.key))
        .flatten()
        .filter(|member| !matches!(member.as_str(), "prototype" | "raw"))
}

/// The member `key` names, spelled as an identifier or as a string that is one.
fn member_name<'a>(key: &PropertyKey<'a>) -> Option<Ident<'a>> {
    match key {
        PropertyKey::StaticIdentifier(name) => Some(name.name),
        PropertyKey::StringLiteral(text) => {
            let text = text.value.as_str()?;
            oxc::syntax::identifier::is_identifier_name(text).then(|| text.into())
        }
        _ => None,
    }
}

/// Whether a module takes a plain name apart, before the names are resolved.
struct Candidates(bool);

impl<'a> Visit<'a> for Candidates {
    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        self.0 |= taken_apart(declarator).is_some();
        walk::walk_variable_declarator(self, declarator);
    }
}

/// The visitor of [`name_destructured_globals`].
struct Rewrite<'a, 's> {
    /// The arena the program lives in.
    allocator: &'a Allocator,
    /// Builds the new declarators.
    builder: AstBuilder<'a>,
    /// What each name of the module resolves to.
    scoping: &'s Scoping,
}

impl<'a> Rewrite<'a, '_> {
    /// Whether `declarator` takes a global apart.
    fn is_global_taken_apart(&self, declarator: &VariableDeclarator<'a>) -> bool {
        taken_apart(declarator).is_some_and(|name| {
            name.reference_id
                .get()
                .is_some_and(|id| self.scoping.get_reference(id).symbol_id().is_none())
        })
    }

    /// The declarator of the name `property` binds to `member` of `global`.
    fn named_member_declarator(
        &self,
        property: BindingProperty<'a>,
        member: Ident<'a>,
        global: &IdentifierReference<'a>,
    ) -> VariableDeclarator<'a> {
        let (value_span, key_span) = (property.value.span(), property.key.span());
        let (name, default) = match property.value {
            BindingPattern::AssignmentPattern(with_default) => {
                let with_default = with_default.unbox();
                (with_default.left, Some(with_default.right))
            }
            plain => (plain, None),
        };
        // The checker types the name as it does the member.
        let name_span = name.span();
        let read = || {
            Expression::StaticMemberExpression(StaticMemberExpression::boxed(
                name_span,
                Expression::new_identifier(global.span, global.name, &self.builder),
                IdentifierName::new(key_span, member, &self.builder),
                false,
                &self.builder,
            ))
        };
        let value = default.map_or_else(&read, |default| {
            let is_missing = Expression::new_binary_expression(
                value_span,
                read(),
                BinaryOperator::StrictEquality,
                Expression::new_identifier(value_span, "undefined", &self.builder),
                &self.builder,
            );
            Expression::new_conditional_expression(
                value_span,
                is_missing,
                default,
                read(),
                &self.builder,
            )
        });
        VariableDeclarator::new(property.span, name, None, Some(value), false, &self.builder)
    }

    /// `declarator` as one declarator for each member its pattern names, after one with
    /// what else the pattern binds.
    fn named_members(&self, mut declarator: VariableDeclarator<'a>) -> Vec<VariableDeclarator<'a>> {
        let (BindingPattern::ObjectPattern(pattern), Some(Expression::Identifier(global))) =
            (&mut declarator.id, &declarator.init)
        else {
            return vec![declarator];
        };
        let written = std::mem::replace(&mut pattern.properties, ArenaVec::new_in(&self.allocator));
        let mut members = Vec::new();
        for property in written {
            let Some(member) = named_member(&property) else {
                pattern.properties.push(property);
                continue;
            };
            members.push(self.named_member_declarator(property, member, global));
        }
        if !pattern.properties.is_empty() {
            members.insert(0, declarator);
        }
        members
    }
}

impl<'a> VisitMut<'a> for Rewrite<'a, '_> {
    fn visit_variable_declaration(&mut self, declaration: &mut VariableDeclaration<'a>) {
        walk_mut::walk_variable_declaration(self, declaration);
        if !declaration
            .declarations
            .iter()
            .any(|declarator| self.is_global_taken_apart(declarator))
        {
            return;
        }
        let written = std::mem::replace(
            &mut declaration.declarations,
            ArenaVec::new_in(&self.allocator),
        );
        for declarator in written {
            if self.is_global_taken_apart(&declarator) {
                declaration
                    .declarations
                    .extend(self.named_members(declarator));
            } else {
                declaration.declarations.push(declarator);
            }
        }
    }
}
