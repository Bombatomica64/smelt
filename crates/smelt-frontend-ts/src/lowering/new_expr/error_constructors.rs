//! Error construction: `new Error(..)`, `Error(..)`, `DOMException` and the
//! error subclasses, lowered to a value of the class with its message, `cause` and
//! `errors`.

use super::super::ModuleBuilder;
use crate::SmeltError;
use oxc::ast::ast::{Argument, ObjectPropertyKind, PropertyKey};
use oxc::span::GetSpan;
use smelt_hir::{Body, ErasureReason, Expr, ExprKind, Literal, Span, Type};

impl ModuleBuilder<'_> {
    /// Whether `ty` is a class of the language or its host whose values are handles on
    /// the one object they are: an error, an abort signal.
    pub(in crate::lowering) fn is_object_handle(&self, ty: smelt_hir::TypeId) -> bool {
        matches!(self.ctx.krate.types.get(ty), Some(Type::Class { name, .. })
            if self.class_by_symbol(*name).is_none()
                && self
                    .ctx
                    .krate
                    .symbols
                    .get(*name)
                    .and_then(smelt_stdlib::typescript_stdlib_class)
                    .is_some_and(smelt_stdlib::StdlibClass::is_object_handle))
    }

    /// An error of the class `class_name` with `message`, empty when there is none.
    pub(in crate::lowering) fn error_object_from_message(
        &mut self,
        message: Option<smelt_hir::ExprId>,
        class_name: &str,
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let message = message.unwrap_or_else(|| self.empty_text(span, body));
        self.error_object_with(message, class_name, Vec::new(), None, span, body)
    }

    /// The text `""`.
    pub(in crate::lowering) fn empty_text(
        &mut self,
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        self.literal_text("", span, body)
    }

    /// The text `text`.
    fn literal_text(&mut self, text: &str, span: Span, body: &mut Body) -> smelt_hir::ExprId {
        let ty = self.ctx.krate.types.intern(Type::String);
        body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::String(text.to_owned())),
            ty,
            span,
        })
    }

    /// An error of the class `class_name` with `message` and the own properties
    /// `added`, and the `cause` of `options` where they hold one.
    ///
    /// It has the type `class_name` says, unless the program declares a class of
    /// that name: the type names that one, and what the language raises by itself
    /// is an object of no type the program can write.
    pub(in crate::lowering) fn error_object_with(
        &mut self,
        message: smelt_hir::ExprId,
        class_name: &str,
        added: Vec<(&str, smelt_hir::ExprId)>,
        options: Option<smelt_hir::ExprId>,
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let is_shadowed =
            self.classes.is_known(class_name) || self.source_contains_class(class_name);
        let ty = if is_shadowed {
            self.erase_with(ErasureReason::UntypedBuiltin, "Error record")
        } else {
            let name = self.intern_type_name(class_name);
            self.ctx.krate.types.intern(Type::Class {
                name,
                args: Vec::new(),
            })
        };
        let (names, values) = added
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value))
            .unzip();
        body.push_expr(Expr {
            kind: ExprKind::ErrorNew {
                class_name: class_name.to_owned(),
                message,
                names,
                values,
                options,
            },
            ty,
            span,
        })
    }

    /// `new Error(message?, { cause }?)`, or `Error(..)` without `new`, which makes the
    /// same; so with the other error classes of the language, and with
    /// `AggregateError(errors, message?, options?)`.
    ///
    /// An error made with options that lack a `cause` has none, as one made without
    /// options.
    pub(in crate::lowering) fn error_construction(
        &mut self,
        class_name: &str,
        given: &[Argument<'_>],
        at: oxc::span::Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(at.start, at.end);
        let mut arguments = given.iter();
        let errors = if class_name == "AggregateError" {
            arguments.next()
        } else {
            None
        };
        let errors = errors.map(|own| self.argument(own, body)).transpose()?;
        let message = self.error_text(arguments.next(), "", span, body)?;
        let mut options = None;
        let cause = match arguments.next() {
            None => None,
            Some(Argument::ObjectExpression(written))
                if written
                    .properties
                    .iter()
                    .all(|property| matches!(property, ObjectPropertyKind::ObjectProperty(_))) =>
            {
                let mut cause = None;
                for property in &written.properties {
                    let ObjectPropertyKind::ObjectProperty(property) = property else {
                        continue;
                    };
                    let value = self.expression(&property.value, body)?;
                    if matches!(&property.key, PropertyKey::StaticIdentifier(key) if key.name == "cause")
                    {
                        cause = Some(value);
                    }
                }
                cause
            }
            Some(given) => {
                options = Some(self.argument(given, body)?);
                None
            }
        };
        // What JavaScript ignores is evaluated all the same.
        for ignored in arguments {
            self.argument(ignored, body)?;
        }
        let cause = cause.map(|value| ("cause", value));
        let errors = errors.map(|value| ("errors", value));
        let added = cause.into_iter().chain(errors).collect();
        Ok(self.error_object_with(message, class_name, added, options, span, body))
    }

    /// The text `given` to an error as its message or name, `absent` without one.
    fn error_text(
        &mut self,
        given: Option<&Argument<'_>>,
        absent: &str,
        whole: Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let Some(given) = given else {
            return Ok(self.literal_text(absent, whole, body));
        };
        let span = self.span(given.span().start, given.span().end);
        let message = self.argument(given, body)?;
        let ty = Self::expr_ty(body, message);
        let string_ty = self.ctx.krate.types.intern(Type::String);
        if ty == string_ty {
            return Ok(message);
        }
        let kind = match self.ctx.krate.types.get(ty) {
            Some(Type::None(smelt_hir::Absence::Undefined)) => {
                return Ok(self.literal_text(absent, span, body));
            }
            Some(Type::Optional(inner, smelt_hir::Absence::Undefined)) if *inner == string_ty => {
                ExprKind::OptionalCoalesce {
                    optional: message,
                    fallback: self.literal_text(absent, span, body),
                }
            }
            _ if self.is_string_compatible_type(ty) || self.type_contains_unknown(ty) => {
                ExprKind::TypeAssert { value: message }
            }
            _ => {
                return Err(SmeltError::unsupported(
                    span,
                    "the message or name of an error must be a string",
                ));
            }
        };
        Ok(body.push_expr(Expr {
            kind,
            ty: string_ty,
            span,
        }))
    }

    /// `new DOMException(message?, name?)`, an error of the host whose name is given.
    ///
    /// Its type is one the program can write, which no runtime type has yet.
    pub(in crate::lowering) fn domexception_object_constructor_expression(
        &mut self,
        new_expr: &oxc::ast::ast::NewExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(new_expr.span.start, new_expr.span.end);
        let message = self.error_text(new_expr.arguments.first(), "", span, body)?;
        let name = self.error_text(new_expr.arguments.get(1), "Error", span, body)?;
        let ty = self.erase_with(ErasureReason::UntypedBuiltin, "DOMException");
        Ok(body.push_expr(Expr {
            kind: ExprKind::ErrorNew {
                class_name: "DOMException".to_owned(),
                message,
                names: vec!["name".to_owned()],
                values: vec![name],
                options: None,
            },
            ty,
            span,
        }))
    }
}
