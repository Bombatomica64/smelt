//! Lowers `Intl.DateTimeFormat`, and the `toLocale*String` methods of a `Date` with
//! a locale or options.
//!
//! A format is made by `ExprKind::DateFormatNew`, whose options are one operand
//! each: an option the program writes as a constant stays one, and the code
//! generator settles at compile time what such options mean. Options that come as a
//! value are read property by property, as ECMA-402 reads them. A `toLocale*String`
//! call is a format of its own, used once.

use crate::SmeltError;
use crate::lowering::ModuleBuilder;
use crate::lowering::body_arena::BodyArena as _;
use crate::lowering::date_option_constants::WrittenOption;
use oxc::ast::ast::{
    Argument, CallExpression, Expression, NewExpression, ObjectExpression, ObjectProperty,
    ObjectPropertyKind, PropertyKind, StaticMemberExpression,
};
use oxc::span::GetSpan;
use smelt_hir::{
    Absence, Body, CaptureMode, ClosureCapture, ClosureExpr, ClosureThis, DATE_FORMAT_RESOLVED,
    DateFormatCall, DateFormatOp, DateFormatOption, DateFormatOptionKind, Expr, ExprId, ExprKind,
    FunctionType, Literal, LocalDecl, Param, Span, Stmt, Type, TypeId,
};
use smelt_stdlib::StdlibClass;

/// The class of a format, as the source names it.
const CLASS: &str = "Intl.DateTimeFormat";

/// The interface of its options.
const OPTIONS: &str = "Intl.DateTimeFormatOptions";

/// An option with its value.
type GivenOption = (DateFormatOption, ExprId);

impl ModuleBuilder<'_> {
    /// Lower `new Intl.DateTimeFormat(locales, options)`.
    pub(in crate::lowering) fn date_format_constructor(
        &mut self,
        new_expr: &NewExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<ExprId>, SmeltError> {
        if !self.names_date_format(&new_expr.callee) {
            return Ok(None);
        }
        let span = self.span(new_expr.span.start, new_expr.span.end);
        self.date_format(DateFormatCall::Constructor, &new_expr.arguments, span, body)
            .map(Some)
    }

    /// Lower `Intl.DateTimeFormat(..)`, which makes a format without `new`, and
    /// `Intl.DateTimeFormat.supportedLocalesOf(..)`.
    pub(in crate::lowering) fn date_format_static_call(
        &mut self,
        call: &CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<ExprId>, SmeltError> {
        let span = self.span(call.span.start, call.span.end);
        if self.names_date_format(&call.callee) {
            return self
                .date_format(DateFormatCall::Constructor, &call.arguments, span, body)
                .map(Some);
        }
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return Ok(None);
        };
        if member.property.name != "supportedLocalesOf" || !self.names_date_format(&member.object) {
            return Ok(None);
        }
        let locales = self.format_locales(call.arguments.first(), body)?;
        if let Some(options) = call.arguments.get(1) {
            let options = self.argument(options, body)?;
            self.push_stmt_to_sink(body, Stmt::Expr(options));
        }
        let string = self.ctx.krate.types.intern(Type::String);
        let ty = self.ctx.krate.types.intern(Type::List(string));
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::DateFormatLocales { locales },
            ty,
            span,
        })))
    }

    /// Lower the method `call` of the date `receiver`, a `toLocale*String` with a locale or options.
    pub(in crate::lowering) fn date_locale_text(
        &mut self,
        method: DateFormatCall,
        receiver: ExprId,
        call: &CallExpression<'_>,
        body: &mut Body,
    ) -> Result<ExprId, SmeltError> {
        let span = self.span(call.span.start, call.span.end);
        let format = self.date_format(method, &call.arguments, span, body)?;
        let ty = self.ctx.krate.types.intern(Type::String);
        Ok(body.push_expr(Expr {
            kind: ExprKind::DateFormatOp {
                op: DateFormatOp::DateText,
                format,
                dates: Vec::from([receiver]),
            },
            ty,
            span,
        }))
    }

    /// Lower a method of a format.
    pub(in crate::lowering) fn dispatch_date_format_method(
        &mut self,
        call: &CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<ExprId>, SmeltError> {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return Ok(None);
        };
        let op = match member.property.name.as_str() {
            "format" => Some(DateFormatOp::Format),
            "formatToParts" => Some(DateFormatOp::Parts),
            "formatRange" => Some(DateFormatOp::Range),
            "formatRangeToParts" => Some(DateFormatOp::RangeParts),
            "resolvedOptions" => None,
            _ => return Ok(None),
        };
        let Some(receiver) = self.dispatched_receiver(&member.object, body)? else {
            return Ok(None);
        };
        let span = self.span(call.span.start, call.span.end);
        let (format, format_ty) = self.present_receiver(receiver, span, body);
        if !self.is_modeled_class(format_ty, StdlibClass::DateTimeFormat) {
            return Ok(None);
        }
        let Some(op) = op else {
            return self.resolved_options(format, span, body).map(Some);
        };
        let takes = match op {
            DateFormatOp::Range | DateFormatOp::RangeParts => 2,
            _ => 1,
        };
        let mut dates = Vec::with_capacity(takes);
        for at in 0..takes {
            dates.push(match call.arguments.get(at) {
                Some(date) if !Self::is_undefined_argument(date) => self.argument(date, body)?,
                _ => self.no_date(takes == 1, span, body),
            });
        }
        let ty = self.date_format_op_type(op);
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::DateFormatOp { op, format, dates },
            ty,
            span,
        })))
    }

    /// Lower `format.format` read as a value: a function that writes a date by `format`.
    pub(in crate::lowering) fn date_format_member_read(
        &mut self,
        member: &StaticMemberExpression<'_>,
        receiver: ExprId,
        receiver_ty: TypeId,
        body: &mut Body,
    ) -> Option<ExprId> {
        if member.property.name != "format"
            || !self.is_modeled_class(receiver_ty, StdlibClass::DateTimeFormat)
        {
            return None;
        }
        let span = self.span(member.span.start, member.span.end);
        let (format, format_ty) = self.present_receiver(receiver, span, body);
        let source_local = self.stored_in_local("smelt_date_format", format, span, body);
        let symbol = self.intern_synthesized_name("smelt_date_format");
        let mut inner = Body::new(None, span);
        let captured = inner.push_local(LocalDecl {
            name: Some(symbol),
            ty: format_ty,
            mutable: false,
            span,
        });
        let date_ty = self.format_date_type();
        let name = self.intern_source_name("date");
        let date = inner.push_local(LocalDecl {
            name: Some(name),
            ty: date_ty,
            mutable: false,
            span,
        });
        inner.params.push(date);
        let [format_read, date_read] =
            [(captured, format_ty), (date, date_ty)].map(|(local, ty)| {
                inner.push_expr(Expr {
                    kind: ExprKind::Local(local),
                    ty,
                    span,
                })
            });
        let return_ty = self.ctx.krate.types.intern(Type::String);
        let text = inner.push_expr(Expr {
            kind: ExprKind::DateFormatOp {
                op: DateFormatOp::Format,
                format: format_read,
                dates: Vec::from([date_read]),
            },
            ty: return_ty,
            span,
        });
        inner.push_stmt(Stmt::Return(Some(text)));
        let inner = self.ctx.krate.push_body(inner);
        let ty = self.ctx.krate.types.intern(Type::Function(FunctionType {
            required_params: Some(0),
            ..FunctionType::new(Vec::from([date_ty]), return_ty)
        }));
        Some(body.push_expr(Expr {
            kind: ExprKind::Closure(ClosureExpr {
                params: Vec::from([Param {
                    name,
                    local: date,
                    ty: date_ty,
                    span,
                }]),
                rest: None,
                required_params: Some(0),
                return_ty,
                captures: Vec::from([ClosureCapture {
                    source_local,
                    body_local: Some(captured),
                    symbol,
                    ty: format_ty,
                    mode: CaptureMode::ByRef,
                }]),
                body: inner,
                name: None,
                length: None,
                function_item: None,
                this_binding: ClosureThis::Own,
                span,
            }),
            ty,
            span,
        }))
    }

    /// Lower `format.resolvedOptions().timeZone`: one property of an object nothing else sees.
    pub(in crate::lowering) fn resolved_option_read(
        &mut self,
        member: &StaticMemberExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<ExprId>, SmeltError> {
        let Expression::CallExpression(call) = member.object.without_parentheses() else {
            return Ok(None);
        };
        let Expression::StaticMemberExpression(method) = &call.callee else {
            return Ok(None);
        };
        let Some(op) = DateFormatOp::resolved(member.property.name.as_str()) else {
            return Ok(None);
        };
        let object = method.object.span();
        if method.property.name != "resolvedOptions"
            || call.optional
            || method.optional
            || !self.checker_types_as_global_class(object.start, object.end, CLASS)
        {
            return Ok(None);
        }
        let span = self.span(member.span.start, member.span.end);
        let receiver = self.expression(&method.object, body)?;
        let (format, format_ty) = self.present_receiver(receiver, span, body);
        if !self.is_modeled_class(format_ty, StdlibClass::DateTimeFormat) {
            return Ok(None);
        }
        Ok(Some(self.resolved_option(op, format, span, body)))
    }

    /// Whether `expression` is `Intl.DateTimeFormat`, the host's.
    fn names_date_format(&self, expression: &Expression<'_>) -> bool {
        self.intl_class(expression).as_deref() == Some(CLASS)
    }

    /// The class of the host's `Intl` that `expression` names: `Intl.Collator`.
    pub(in crate::lowering) fn intl_class(&self, expression: &Expression<'_>) -> Option<String> {
        let Expression::StaticMemberExpression(member) = expression.without_parentheses() else {
            return None;
        };
        let class = format!("Intl.{}", member.property.name);
        (self
            .host_global(&member.object)
            .is_some_and(|global| global.name() == "Intl")
            && !self.scope.is_bound("Intl")
            && smelt_stdlib::host_object_marker(&class).is_some())
        .then_some(class)
    }

    /// A format for the arguments of `call`.
    fn date_format(
        &mut self,
        call: DateFormatCall,
        arguments: &[Argument<'_>],
        span: Span,
        body: &mut Body,
    ) -> Result<ExprId, SmeltError> {
        let name = self.intern_type_name(CLASS);
        let ty = self.ctx.krate.types.intern(Type::Class {
            name,
            args: Vec::new(),
        });
        // The reads of an options value stand before the format, in a block of their own.
        let block = body.push_block(span);
        let format = self.with_stmt_block(block, |this| {
            let locales = this.format_locales(arguments.first(), body)?;
            let options = match arguments
                .get(1)
                .filter(|given| !Self::is_undefined_argument(given))
            {
                Some(given) => this.date_format_options(given, body)?,
                None => Vec::new(),
            };
            Ok(body.push_expr(Expr {
                kind: ExprKind::DateFormatNew {
                    call,
                    locales,
                    options,
                },
                ty,
                span,
            }))
        })?;
        let Some(entry) = body.block_at_mut(block) else {
            return Ok(format);
        };
        if entry.stmts.is_empty() {
            return Ok(format);
        }
        entry.tail = Some(format);
        Ok(body.push_expr(Expr {
            kind: ExprKind::Block(block),
            ty,
            span,
        }))
    }

    /// The locales a call asks for, if it gives any.
    fn format_locales(
        &mut self,
        argument: Option<&Argument<'_>>,
        body: &mut Body,
    ) -> Result<Option<ExprId>, SmeltError> {
        let Some(argument) = argument.filter(|given| !Self::is_undefined_argument(given)) else {
            return Ok(None);
        };
        let Some(expression) = argument.as_expression() else {
            return self.argument(argument, body).map(Some);
        };
        // An empty list says nothing of its items by itself.
        let hint = matches!(expression, Expression::ArrayExpression(_)).then(|| {
            let string = self.ctx.krate.types.intern(Type::String);
            self.ctx.krate.types.intern(Type::List(string))
        });
        self.expression_with_hint(expression, body, hint).map(Some)
    }

    /// The options of a call, one value each.
    fn date_format_options(
        &mut self,
        argument: &Argument<'_>,
        body: &mut Body,
    ) -> Result<Vec<GivenOption>, SmeltError> {
        if let Some(given) = argument
            .as_expression()
            .and_then(|expression| self.listed_options(expression))
        {
            let mut options: Vec<GivenOption> = Vec::with_capacity(given.len());
            for (option, value) in given {
                // A later property of the same name takes the place of an earlier one.
                options.retain(|(earlier, _)| *earlier != option);
                let value = match value {
                    ListedOption::Here(value) if Self::is_undefined_expression(value) => continue,
                    ListedOption::Here(value) => {
                        let ty = self.date_format_option_type(option);
                        self.expression_with_hint(value, body, Some(ty))?
                    }
                    ListedOption::Constant(value) => {
                        let (literal, ty) = match value {
                            WrittenOption::Text(text) => (Literal::String(text), Type::String),
                            WrittenOption::Number(number) => (Literal::Float(number), Type::Float),
                            WrittenOption::Bool(answer) => (Literal::Bool(answer), Type::Bool),
                            WrittenOption::Absent => continue,
                        };
                        let ty = self.ctx.krate.types.intern(ty);
                        let span = self.span(argument.span().start, argument.span().end);
                        body.push_expr(Expr {
                            kind: ExprKind::Literal(literal),
                            ty,
                            span,
                        })
                    }
                };
                options.push((option, value));
            }
            return Ok(options);
        }
        self.read_options(argument, body)
    }

    /// The options that `expression` lists: a literal that names each of its properties, each
    /// an option, a constant that holds such a literal, or a literal that spreads one.
    fn listed_options<'e, 'src>(
        &self,
        expression: &'e Expression<'src>,
    ) -> Option<Vec<(DateFormatOption, ListedOption<'e, 'src>)>> {
        let constant = |name: &Expression<'_>| {
            let options = self
                .ctx
                .date_option_constants
                .of(&self.module_key, name)?
                .iter()
                .map(|(option, value)| (*option, ListedOption::Constant(value.clone())))
                .collect::<Vec<_>>();
            Some(options)
        };
        let Expression::ObjectExpression(object) = expression.without_parentheses() else {
            return constant(expression);
        };
        let mut listed = Vec::with_capacity(object.properties.len());
        for property in &object.properties {
            match property {
                ObjectPropertyKind::SpreadProperty(spread) => {
                    listed.extend(constant(&spread.argument)?);
                }
                ObjectPropertyKind::ObjectProperty(property) => {
                    let (option, value) = written_option(property)?;
                    listed.push((option, ListedOption::Here(value)));
                }
            }
        }
        Some(listed)
    }

    /// The options read off a value.
    fn read_options(
        &mut self,
        argument: &Argument<'_>,
        body: &mut Body,
    ) -> Result<Vec<GivenOption>, SmeltError> {
        let span = self.span(argument.span().start, argument.span().end);
        let Some(interface) = self.ambient_init_interface_type(OPTIONS) else {
            return Ok(Vec::new());
        };
        let absent = Type::Optional(interface, Absence::Undefined);
        let optional = self.ctx.krate.types.intern(absent);
        let value = match argument.as_expression() {
            Some(expression) => self.expression_with_hint(expression, body, Some(optional))?,
            None => self.argument(argument, body)?,
        };
        let (present, holds_undefined, holds_null) = smelt_hir::type_normalize::peel_optional(
            &self.ctx.krate.types,
            Self::expr_ty(body, value),
        );
        let may_lack = holds_undefined
            || holds_null
            || self.ctx.krate.types.get(present) == Some(&Type::Unknown);
        let ty = if may_lack { optional } else { interface };
        let local = body.push_local(LocalDecl {
            name: Some(self.intern_synthesized_name("smelt_date_options")),
            ty,
            mutable: false,
            span,
        });
        let pat = body.push_pattern(smelt_hir::Pattern::Binding(local));
        self.push_stmt_to_sink(
            body,
            Stmt::Let {
                pat,
                ty,
                value: Some(value),
            },
        );
        Ok(DateFormatOption::ALL
            .into_iter()
            .map(|option| {
                let receiver = body.push_expr(Expr {
                    kind: ExprKind::Local(local),
                    ty,
                    span,
                });
                let field = self.intern_source_name(option.property());
                let kind = if may_lack {
                    ExprKind::OptionalField { receiver, field }
                } else {
                    ExprKind::Field { receiver, field }
                };
                let ty = self.date_format_option_type(option);
                (option, body.push_expr(Expr { kind, ty, span }))
            })
            .collect())
    }

    /// The type of an option, which may be absent.
    fn date_format_option_type(&mut self, option: DateFormatOption) -> TypeId {
        let ty = self.option_kind_type(option.kind());
        self.ctx
            .krate
            .types
            .intern(Type::Optional(ty, Absence::Undefined))
    }

    fn option_kind_type(&mut self, kind: DateFormatOptionKind) -> TypeId {
        self.ctx.krate.types.intern(match kind {
            DateFormatOptionKind::Text => Type::String,
            DateFormatOptionKind::Bool => Type::Bool,
            DateFormatOptionKind::Number => Type::Float,
        })
    }

    /// The object `resolvedOptions()` answers.
    fn resolved_options(
        &mut self,
        format: ExprId,
        span: Span,
        body: &mut Body,
    ) -> Result<ExprId, SmeltError> {
        let Some(ty) = self.ambient_init_interface_type("Intl.ResolvedDateTimeFormatOptions")
        else {
            return Err(SmeltError::unsupported(
                span,
                "`resolvedOptions()` answers the lib's `Intl.ResolvedDateTimeFormatOptions`, which this module declares itself",
            ));
        };
        let format_ty = Self::expr_ty(body, format);
        let block = body.push_block(span);
        self.with_stmt_block(block, |this| {
            let local = this.stored_in_local("smelt_date_format", format, span, body);
            let string = this.ctx.krate.types.intern(Type::String);
            let mut entries = Vec::with_capacity(DATE_FORMAT_RESOLVED.len());
            for (property, _) in DATE_FORMAT_RESOLVED {
                let Some(op) = DateFormatOp::resolved(property) else {
                    continue;
                };
                let key = body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::String(property.to_owned())),
                    ty: string,
                    span,
                });
                let format = body.push_expr(Expr {
                    kind: ExprKind::Local(local),
                    ty: format_ty,
                    span,
                });
                entries.push((key, this.resolved_option(op, format, span, body)));
            }
            let object = body.push_expr(Expr {
                kind: ExprKind::DictLit(entries),
                ty,
                span,
            });
            if let Some(entry) = body.block_at_mut(block) {
                entry.tail = Some(object);
            }
        });
        Ok(body.push_expr(Expr {
            kind: ExprKind::Block(block),
            ty,
            span,
        }))
    }

    /// One property of what `resolvedOptions()` answers.
    fn resolved_option(
        &mut self,
        op: DateFormatOp,
        format: ExprId,
        span: Span,
        body: &mut Body,
    ) -> ExprId {
        let ty = self.date_format_op_type(op);
        body.push_expr(Expr {
            kind: ExprKind::DateFormatOp {
                op,
                format,
                dates: Vec::new(),
            },
            ty,
            span,
        })
    }

    /// What a member of a format answers.
    fn date_format_op_type(&mut self, op: DateFormatOp) -> TypeId {
        let part = match op {
            DateFormatOp::Format | DateFormatOp::DateText | DateFormatOp::Range => {
                return self.ctx.krate.types.intern(Type::String);
            }
            DateFormatOp::Resolved(at) => {
                let kind = op
                    .resolved_property()
                    .map_or(DateFormatOptionKind::Text, |(_, kind)| kind);
                let ty = self.option_kind_type(kind);
                // A format always has the first four.
                return if at < 4 {
                    ty
                } else {
                    self.ctx
                        .krate
                        .types
                        .intern(Type::Optional(ty, Absence::Undefined))
                };
            }
            DateFormatOp::Parts => "Intl.DateTimeFormatPart",
            DateFormatOp::RangeParts => "Intl.DateTimeRangeFormatPart",
        };
        let part = self.ambient_init_interface_type(part).unwrap_or_else(|| {
            let string = self.ctx.krate.types.intern(Type::String);
            self.ctx.krate.types.intern(Type::Dict(string, string))
        });
        self.ctx.krate.types.intern(Type::List(part))
    }

    /// What `format.format` takes: a date, a time in milliseconds, or nothing for now.
    fn format_date_type(&mut self) -> TypeId {
        let name = self.intern_type_name("Date");
        let date = self.ctx.krate.types.intern(Type::Class {
            name,
            args: Vec::new(),
        });
        let number = self.ctx.krate.types.intern(Type::Float);
        let either = self
            .ctx
            .krate
            .types
            .intern(Type::Union(Vec::from([date, number])));
        self.ctx
            .krate
            .types
            .intern(Type::Optional(either, Absence::Undefined))
    }

    /// The time of a date that is not given: now where the method says so, and none otherwise.
    fn no_date(&mut self, now: bool, span: Span, body: &mut Body) -> ExprId {
        let ty = self.ctx.krate.types.intern(Type::Float);
        body.push_expr(Expr {
            kind: if now {
                ExprKind::DateNow
            } else {
                ExprKind::Literal(Literal::Float(f64::NAN))
            },
            ty,
            span,
        })
    }

    fn is_undefined_argument(argument: &Argument<'_>) -> bool {
        argument
            .as_expression()
            .is_some_and(Self::is_undefined_expression)
    }
}

/// The value of an option in a list of them.
enum ListedOption<'e, 'src> {
    /// An expression of the call.
    Here(&'e Expression<'src>),
    /// A value written in a constant.
    Constant(WrittenOption),
}

/// The options of a literal that names each of its properties, each an option; `None` for any other.
pub(in crate::lowering) fn written_options<'e, 'src>(
    object: &'e ObjectExpression<'src>,
) -> Option<Vec<(DateFormatOption, &'e Expression<'src>)>> {
    object
        .properties
        .iter()
        .map(|property| match property {
            ObjectPropertyKind::ObjectProperty(property) => written_option(property),
            ObjectPropertyKind::SpreadProperty(_) => None,
        })
        .collect()
}

/// The option that a property of a literal names, with its value.
fn written_option<'e, 'src>(
    property: &'e ObjectProperty<'src>,
) -> Option<(DateFormatOption, &'e Expression<'src>)> {
    if property.kind != PropertyKind::Init || property.method || property.computed {
        return None;
    }
    let option = DateFormatOption::from_property(property.key.static_name()?.as_str()?)?;
    Some((option, &property.value))
}
