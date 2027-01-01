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
        self.error_object_with(message, class_name, Vec::new(), span, body)
    }

    /// The text `""`.
    fn empty_text(&mut self, span: Span, body: &mut Body) -> smelt_hir::ExprId {
        let string_ty = self.ctx.krate.types.intern(Type::String);
        body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::String(String::new())),
            ty: string_ty,
            span,
        })
    }

    /// An error of the class `class_name` with `message` and the own properties
    /// `added`.
    ///
    /// It has the type `class_name` says, unless the program declares a class of
    /// that name: the type names that one, and what the language raises by itself
    /// is an object of no type the program can write.
    pub(in crate::lowering) fn error_object_with(
        &mut self,
        message: smelt_hir::ExprId,
        class_name: &str,
        added: Vec<(&str, smelt_hir::ExprId)>,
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
            },
            ty,
            span,
        })
    }

    /// `new Error(message?, { cause }?)`, or `Error(..)` without `new`, which makes the
    /// same; so with the other error classes of the language, and with
    /// `AggregateError(errors, message?, options?)`.
    ///
    /// A `cause` the options do not have reads `undefined`, as it does on an error
    /// made without one.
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
        let message = match arguments.next() {
            None => self.empty_text(span, body),
            Some(own) => self.error_message(own, body)?,
        };
        let cause = match arguments.next() {
            None => None,
            Some(Argument::ObjectExpression(options))
                if options
                    .properties
                    .iter()
                    .all(|property| matches!(property, ObjectPropertyKind::ObjectProperty(_))) =>
            {
                let mut cause = None;
                for property in &options.properties {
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
            Some(options) => {
                let receiver = self.argument(options, body)?;
                let field = self.ctx.krate.symbols.intern("cause");
                // ES2022 declares `ErrorOptions.cause` as `unknown`.
                let ty = self.erase_with(ErasureReason::SourceUnknown, "Error.cause");
                let is_optional = matches!(
                    self.ctx.krate.types.get(Self::expr_ty(body, receiver)),
                    Some(Type::Optional(..))
                );
                Some(body.push_expr(Expr {
                    kind: if is_optional {
                        ExprKind::OptionalField { receiver, field }
                    } else {
                        ExprKind::Field { receiver, field }
                    },
                    ty,
                    span,
                }))
            }
        };
        // What JavaScript ignores is evaluated all the same.
        for ignored in arguments {
            self.argument(ignored, body)?;
        }
        let cause = cause.map(|value| ("cause", value));
        let errors = errors.map(|value| ("errors", value));
        let added = cause.into_iter().chain(errors).collect();
        Ok(self.error_object_with(message, class_name, added, span, body))
    }

    /// The message `given` to an error: a text, empty for an absent one.
    fn error_message(
        &mut self,
        given: &Argument<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(given.span().start, given.span().end);
        let message = self.argument(given, body)?;
        let ty = Self::expr_ty(body, message);
        let string_ty = self.ctx.krate.types.intern(Type::String);
        if ty == string_ty {
            return Ok(message);
        }
        let kind = match self.ctx.krate.types.get(ty) {
            Some(Type::None(smelt_hir::Absence::Undefined)) => {
                return Ok(self.empty_text(span, body));
            }
            Some(Type::Optional(inner, smelt_hir::Absence::Undefined)) if *inner == string_ty => {
                ExprKind::OptionalCoalesce {
                    optional: message,
                    fallback: self.empty_text(span, body),
                }
            }
            _ if self.is_string_compatible_type(ty) || self.type_contains_unknown(ty) => {
                ExprKind::TypeAssert { value: message }
            }
            _ => {
                return Err(SmeltError::unsupported(
                    span,
                    "Error constructor message must be a string",
                ));
            }
        };
        Ok(body.push_expr(Expr {
            kind,
            ty: string_ty,
            span,
        }))
    }

    /// Lower `new DOMException(message?, name?)` to a concrete marker record.
    ///
    /// `DOMException` is a host error class. es-toolkit re-exports it (with an
    /// `Error` fallback for runtimes without it) and uses it only as the base of
    /// `AbortError`/`TimeoutError` and via `value instanceof DOMException`. Rather
    /// than erase it to a shapeless `SmeltUnknown`, model it like `Error`: a record
    /// carrying a dedicated `__smelt_domexception` marker plus its `message` and
    /// `name`, so the identity survives later dynamic `instanceof` checks (see
    /// `instance_of_expr`). The two-argument form is `(message, name)`; the name
    /// defaults to `"Error"` to match the spec fallback path es-toolkit relies on.
    pub(in crate::lowering) fn domexception_object_constructor_expression(
        &mut self,
        new_expr: &oxc::ast::ast::NewExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let string_ty = self.ctx.krate.types.intern(Type::String);
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);
        let unknown_ty = self.erase_with(ErasureReason::UntypedBuiltin, "DOMException");
        let dict_ty = self
            .ctx
            .krate
            .types
            .intern(Type::Dict(string_ty, unknown_ty));
        let span = self.span(new_expr.span.start, new_expr.span.end);
        let message = match new_expr.arguments.first() {
            Some(message_arg) => {
                let message = self.argument(message_arg, body)?;
                if self.ctx.krate.types.get(Self::expr_ty(body, message)) == Some(&Type::String) {
                    message
                } else if self.is_string_compatible_type(Self::expr_ty(body, message))
                    || self.type_contains_unknown(Self::expr_ty(body, message))
                {
                    body.push_expr(Expr {
                        kind: ExprKind::TypeAssert { value: message },
                        ty: string_ty,
                        span: self.span(message_arg.span().start, message_arg.span().end),
                    })
                } else {
                    return Err(SmeltError::unsupported(
                        self.span(message_arg.span().start, message_arg.span().end),
                        "DOMException constructor message must be a string",
                    ));
                }
            }
            None => body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::String(String::new())),
                ty: string_ty,
                span,
            }),
        };
        let name = match new_expr.arguments.get(1) {
            Some(name_arg) => {
                let name = self.argument(name_arg, body)?;
                if self.ctx.krate.types.get(Self::expr_ty(body, name)) == Some(&Type::String) {
                    name
                } else if self.is_string_compatible_type(Self::expr_ty(body, name))
                    || self.type_contains_unknown(Self::expr_ty(body, name))
                {
                    body.push_expr(Expr {
                        kind: ExprKind::TypeAssert { value: name },
                        ty: string_ty,
                        span: self.span(name_arg.span().start, name_arg.span().end),
                    })
                } else {
                    return Err(SmeltError::unsupported(
                        self.span(name_arg.span().start, name_arg.span().end),
                        "DOMException constructor name must be a string",
                    ));
                }
            }
            None => body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::String("Error".to_owned())),
                ty: string_ty,
                span,
            }),
        };
        let marker_key = body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::String("__smelt_domexception".to_owned())),
            ty: string_ty,
            span,
        });
        let marker_value = body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::Bool(true)),
            ty: bool_ty,
            span,
        });
        let message_key = body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::String("message".to_owned())),
            ty: string_ty,
            span,
        });
        let name_key = body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::String("name".to_owned())),
            ty: string_ty,
            span,
        });
        let object = body.push_expr(Expr {
            kind: ExprKind::DictLit(vec![
                (marker_key, marker_value),
                (message_key, message),
                (name_key, name),
            ]),
            ty: dict_ty,
            span,
        });
        Ok(body.push_expr(Expr {
            kind: ExprKind::UnknownCast {
                value: object,
                target: unknown_ty,
            },
            ty: unknown_ty,
            span,
        }))
    }
}
