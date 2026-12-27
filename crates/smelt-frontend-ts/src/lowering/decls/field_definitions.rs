//! Fields a class defines on an instance that may refuse them.
//!
//! JavaScript DEFINES a class field, it does not assign it: once the base
//! constructor has run, each field the class declares becomes a property of the
//! instance, with or without an initializer. A base constructor that froze the
//! instance (`Object.freeze(this)`), or only prevented extensions, makes that throw a
//! `TypeError` of its own. In a program that sets integrity levels each definition is
//! therefore checked, after its initializer has run and before the field is stored.
//!
//! A private field is no property, and a `declare` field defines nothing.

use smelt_hir::{
    Body, Expr, ExprId, ExprKind, Literal, LocalDecl, LocalId, Pattern, PropertyChange, Span, Stmt,
    Symbol, Type, TypeId,
};

use super::super::support::source_spelling;
use super::super_call::{ERROR_MARKER_FIELDS, ErrorSpecDefault};
use crate::lowering::ModuleBuilder;
use crate::lowering::body_arena::BodyArena;

impl ModuleBuilder<'_> {
    /// Whether code has seen an instance of `class_ty` before the class defines its
    /// first field: the constructor of a class it extends.
    pub(super) fn has_base_constructor(&self, class_ty: TypeId) -> bool {
        self.class_symbol(class_ty)
            .is_some_and(|class| self.classes.base_of_symbol(class).is_some())
    }

    /// Push the check that the instance `this_local` of `class_ty` lets its class define
    /// `field`.
    pub(super) fn guard_field_definition(
        &mut self,
        (this_local, class_ty): (LocalId, TypeId),
        field: Symbol,
        span: Span,
        body: &mut Body,
    ) {
        let Some(name) = source_spelling(&self.ctx.krate, field)
            .filter(|name| self.ctx.sets_integrity_levels && !name.starts_with('#'))
            .map(str::to_owned)
        else {
            return;
        };
        let change = if self.inherits_property(class_ty, field) {
            PropertyChange::Redefine
        } else {
            PropertyChange::Define
        };
        let object = body.push_expr(Expr {
            kind: ExprKind::Local(this_local),
            ty: class_ty,
            span,
        });
        let key = body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::String(name)),
            ty: self.ctx.krate.types.intern(Type::String),
            span,
        });
        let block = body.root;
        self.guard_property_change((object, change, key), span, (body, block));
    }

    /// The `value` an initializer gave, evaluated before the definition of its field is
    /// checked.
    pub(super) fn evaluated_field_value(
        &mut self,
        value: ExprId,
        span: Span,
        body: &mut Body,
    ) -> ExprId {
        if !self.ctx.sets_integrity_levels
            || matches!(
                body.expr_at(value).map(|found| &found.kind),
                Some(ExprKind::Literal(_))
            )
        {
            return value;
        }
        let ty = Self::expr_ty(body, value);
        let name = self.intern_synthesized_name("smelt_field_value");
        let local = body.push_local(LocalDecl {
            name: Some(name),
            ty,
            mutable: false,
            span,
        });
        let pat = body.push_pattern(Pattern::Binding(local));
        body.push_stmt(Stmt::Let {
            pat,
            ty,
            value: Some(value),
        });
        body.push_expr(Expr {
            kind: ExprKind::Local(local),
            ty,
            span,
        })
    }

    /// The class `ty` is.
    fn class_symbol(&self, ty: TypeId) -> Option<Symbol> {
        match self.ctx.krate.types.get(ty) {
            Some(Type::Class { name, .. }) => Some(*name),
            _ => None,
        }
    }

    /// Whether a class that `class_ty` extends gave its instances the property `field`.
    /// The `name` of an `Error` is its prototype's until a class declares one.
    fn inherits_property(&self, class_ty: TypeId, field: Symbol) -> bool {
        let is_prototype_name = ERROR_MARKER_FIELDS.iter().any(|marker| {
            marker.spec_default == ErrorSpecDefault::BaseName
                && self.ctx.krate.symbols.get(field) == Some(marker.name)
        });
        let mut at = self.class_symbol(class_ty);
        while let Some((base, _)) = at.and_then(|class| self.classes.base_of_symbol(class)) {
            if let Some(class) = self.class_by_symbol(*base)
                // A slot of `Error` that no class declares has the class's own span.
                && class.fields.iter().any(|own| {
                    own.name == field && !(is_prototype_name && own.span == class.span)
                })
            {
                return true;
            }
            at = Some(*base);
        }
        false
    }
}
