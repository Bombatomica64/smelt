//! The `Date` global: `Date.now`, `Date.UTC`, construction and instance methods.

use crate::SmeltError;
use crate::lowering::ModuleBuilder;
use crate::lowering::body_arena::BodyArena;
use oxc::ast::ast::{CallExpression, Expression};
use oxc::span::GetSpan;
use smelt_hir::{
    Body, DatePart, DateStringStyle, DateZone, ErasureReason, Expr, ExprKind, PrimitiveCastOp,
    Stmt, Type,
};
use smelt_stdlib::RuleId;

impl ModuleBuilder<'_> {
    /// Return true when a timestamp-backed expression is statically known to be a JavaScript Date.
    ///
    /// Date values use numeric timestamps in generated Rust, so runtime Rust
    /// type inspection cannot distinguish them from arbitrary source numbers.
    /// TypeScript still guarantees `Date` and `T extends Date` values satisfy
    /// `instanceof Date`, and direct Date constructors retain that provenance
    /// until this predicate is lowered.
    pub(in crate::lowering) fn type_is_known_date_value(&self, ty: smelt_hir::TypeId) -> bool {
        match self
            .ctx
            .krate
            .types
            .get(self.type_param_constraint_or_self(ty))
        {
            Some(Type::Class { name, .. }) => self.ctx.krate.symbols.get(*name) == Some("Date"),
            Some(Type::Optional(inner, _)) => self.type_is_known_date_value(*inner),
            Some(Type::Union(items)) => {
                let values = items
                    .iter()
                    .copied()
                    .filter(|item| {
                        self.ctx
                            .krate
                            .types
                            .get(*item)
                            .is_none_or(|item_ty| !item_ty.is_bare_absent())
                    })
                    .collect::<Vec<_>>();
                !values.is_empty()
                    && values
                        .into_iter()
                        .all(|item| self.type_is_known_date_value(item))
            }
            _ => false,
        }
    }

    /// Return true when an expression carries JavaScript `Date` identity despite timestamp storage.
    pub(in crate::lowering) fn expression_is_known_date_value(
        &self,
        value: smelt_hir::ExprId,
        body: &Body,
    ) -> bool {
        let Some(expr) = body.expr_at(value) else {
            return false;
        };
        if self.type_is_known_date_value(expr.ty) {
            return true;
        }
        match &expr.kind {
            ExprKind::Local(local) => self.scope.is_date_value(*local),
            ExprKind::TypeAssert {
                value: asserted_value,
            } => self.expression_is_known_date_value(*asserted_value, body),
            ExprKind::Call { callee, .. } => body
                .expr_at(*callee)
                .and_then(|callee| match callee.kind {
                    ExprKind::Item(item, _) => Some(item),
                    _ => None,
                })
                .is_some_and(|item| self.ctx.date_returning_functions.contains(&item)),
            _ => false,
        }
    }

    /// Lower supported TypeScript `Date` calls.
    pub(in crate::lowering) fn date_call(
        &mut self,
        call: &CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if matches!(&call.callee, Expression::StaticMemberExpression(_))
            && self.recognized_call(call) == Some(RuleId::TsDateNow)
        {
            if !call.arguments.is_empty() {
                return Err(SmeltError::unsupported(
                    self.span(call.span.start, call.span.end),
                    "Date.now() does not accept arguments",
                ));
            }
            let ty = self.ctx.krate.types.intern(Type::Float);
            return Ok(Some(body.push_expr(Expr {
                kind: ExprKind::DateNow,
                ty,
                span: self.span(call.span.start, call.span.end),
            })));
        }

        let Expression::StaticMemberExpression(member) = &call.callee else {
            return Ok(None);
        };
        if let Some(expr) = self.date_utc_call(member, call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.date_parse_call(member, call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.date_member_call(member, call, body)? {
            return Ok(Some(expr));
        }
        if self.recognized_call(call) != Some(RuleId::TsDateToIsoString) {
            return Ok(None);
        }
        let Expression::NewExpression(new_expr) = &member.object else {
            return Ok(None);
        };
        let Expression::Identifier(callee) = &new_expr.callee else {
            return Ok(None);
        };
        if !self.names_host(callee.name.as_str(), "Date") {
            return Ok(None);
        }
        if !call.arguments.is_empty() {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "Date.toISOString() does not accept arguments",
            ));
        }
        let timestamp_ms = self.date_constructor_timestamp(new_expr, body)?;
        let ty = self.ctx.krate.types.intern(Type::String);
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::DateToIsoString { timestamp_ms },
            ty,
            span: self.span(call.span.start, call.span.end),
        })))
    }

    /// Lower `Date.UTC(year, month, ...)` into Smelt's timestamp-from-parts form.
    pub(in crate::lowering) fn date_utc_call(
        &mut self,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
        call: &CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expression::Identifier(object) = &member.object else {
            return Ok(None);
        };
        if !self.names_host(object.name.as_str(), "Date") || member.property.name != "UTC" {
            return Ok(None);
        }
        if !(1..=7).contains(&call.arguments.len()) {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "Date.UTC requires between one and seven numeric arguments",
            ));
        }
        let parts = self.date_parts(&call.arguments, body)?;
        let ty = self.ctx.krate.types.intern(Type::Float);
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::DateFromParts {
                zone: DateZone::Utc,
                parts,
            },
            ty,
            span: self.span(call.span.start, call.span.end),
        })))
    }

    /// The parts of `Date.UTC(..)` and `new Date(y, m, ..)` as numbers, each
    /// converted by `ToNumber`: a part of a split text that is not there
    /// (`const [y, m, d] = text.split("-").map(Number)`) is `NaN`.
    fn date_parts(
        &mut self,
        arguments: &[oxc::ast::ast::Argument<'_>],
        body: &mut Body,
    ) -> Result<Vec<smelt_hir::ExprId>, SmeltError> {
        arguments
            .iter()
            .map(|argument| {
                let part = self.argument(argument, body)?;
                let part = self.number_operand_of_read(part, body);
                if matches!(
                    self.ctx.krate.types.get(Self::expr_ty(body, part)),
                    Some(Type::Int | Type::Float)
                ) {
                    return Ok(part);
                }
                Err(SmeltError::unsupported(
                    self.span(argument.span().start, argument.span().end),
                    "the parts of a Date must be numeric",
                ))
            })
            .collect()
    }

    /// Lower `Date.parse(text)`: the time value `new Date(text)` holds.
    fn date_parse_call(
        &mut self,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
        call: &CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expression::Identifier(object) = &member.object else {
            return Ok(None);
        };
        if !self.names_host(object.name.as_str(), "Date") || member.property.name != "parse" {
            return Ok(None);
        }
        let span = self.span(call.span.start, call.span.end);
        let [argument] = call.arguments.as_slice() else {
            return Err(SmeltError::unsupported(
                span,
                "Date.parse requires exactly one argument",
            ));
        };
        let text = self.argument(argument, body)?;
        let text =
            self.string_conversion_operand(text, argument.span().start, argument.span().end, body);
        let string = self.ctx.krate.types.intern(Type::String);
        let value = if Self::expr_ty(body, text) == string {
            text
        } else {
            body.push_expr(Expr {
                kind: ExprKind::PrimitiveCast {
                    op: PrimitiveCastOp::ToString,
                    operand: text,
                },
                ty: string,
                span,
            })
        };
        let ty = self.ctx.krate.types.intern(Type::Float);
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::DateFromValue { value },
            ty,
            span,
        })))
    }

    /// Lower supported `new Date(...)` expressions to a timestamp value.
    pub(in crate::lowering) fn new_date_expression(
        &mut self,
        new_expr: &oxc::ast::ast::NewExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let timestamp_ms = self.date_constructor_timestamp(new_expr, body)?;
        let date_name = self.intern_type_name("Date");
        let ty = self.ctx.krate.types.intern(Type::Class {
            name: date_name,
            args: Vec::new(),
        });
        Ok(body.push_expr(Expr {
            kind: ExprKind::DateFromValue {
                value: timestamp_ms,
            },
            ty,
            span: self.span(new_expr.span.start, new_expr.span.end),
        }))
    }

    /// Lower `new (date.constructor as DateCtor)(value)` while retaining Date identity.
    pub(in crate::lowering) fn dynamic_date_constructor_expression(
        &mut self,
        new_expr: &oxc::ast::ast::NewExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if !self.is_date_constructor_member_reference(&new_expr.callee, body) {
            return Ok(None);
        }
        let [value] = new_expr.arguments.as_slice() else {
            return Err(SmeltError::unsupported(
                self.span(new_expr.span.start, new_expr.span.end),
                "dynamic Date constructor calls require exactly one value argument",
            ));
        };
        let value = self.argument(value, body)?;
        let date_name = self.intern_type_name("Date");
        let ty = self.ctx.krate.types.intern(Type::Class {
            name: date_name,
            args: Vec::new(),
        });
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::DateFromValue { value },
            ty,
            span: self.span(new_expr.span.start, new_expr.span.end),
        })))
    }

    /// Return whether a `.constructor` callee is read from a statically typed Date local.
    fn is_date_constructor_member_reference(
        &self,
        expression: &Expression<'_>,
        body: &Body,
    ) -> bool {
        let member = match expression {
            Expression::StaticMemberExpression(member) => member,
            Expression::ParenthesizedExpression(parenthesized) => {
                return self.is_date_constructor_member_reference(&parenthesized.expression, body);
            }
            Expression::TSAsExpression(assertion) => {
                return self.is_date_constructor_member_reference(&assertion.expression, body);
            }
            Expression::TSSatisfiesExpression(assertion) => {
                return self.is_date_constructor_member_reference(&assertion.expression, body);
            }
            Expression::TSNonNullExpression(assertion) => {
                return self.is_date_constructor_member_reference(&assertion.expression, body);
            }
            _ => return false,
        };
        if member.property.name != "constructor" {
            return false;
        }
        let Expression::Identifier(receiver) = &member.object else {
            return false;
        };
        let Some(local) = self.scope.lookup(receiver.name.as_str()) else {
            return false;
        };
        let Some(decl) = body.local_at(local) else {
            return false;
        };
        matches!(
            self.ctx.krate.types.get(decl.ty),
            Some(Type::Class { name, .. })
                if self.ctx.krate.symbols.get(*name) == Some("Date")
        )
    }

    /// Lower guarded dynamic Date constructor identifiers such as `new constructor(0)`.
    pub(in crate::lowering) fn dynamic_identifier_constructor_expression(
        &mut self,
        new_expr: &oxc::ast::ast::NewExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expression::Identifier(callee) = &new_expr.callee else {
            return Ok(None);
        };
        if callee.name != "constructor" || !self.scope.is_bound(callee.name.as_str()) {
            return Ok(None);
        }
        let [value] = new_expr.arguments.as_slice() else {
            return Err(SmeltError::unsupported(
                self.span(new_expr.span.start, new_expr.span.end),
                "dynamic Date constructor identifiers require exactly one value argument",
            ));
        };
        Ok(Some(self.argument(value, body)?))
    }

    /// Return the timestamp expression represented by a supported `new Date(...)`.
    pub(in crate::lowering) fn date_constructor_timestamp(
        &mut self,
        new_expr: &oxc::ast::ast::NewExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        if new_expr.arguments.len() >= 2 {
            if new_expr.arguments.len() > 7 {
                return Err(SmeltError::unsupported(
                    self.span(new_expr.span.start, new_expr.span.end),
                    "new Date(year, month, ...) supports at most seven numeric arguments",
                ));
            }
            let parts = self.date_parts(&new_expr.arguments, body)?;
            let ty = self.ctx.krate.types.intern(Type::Float);
            return Ok(body.push_expr(Expr {
                kind: ExprKind::DateFromParts {
                    zone: DateZone::Local,
                    parts,
                },
                ty,
                span: self.span(new_expr.span.start, new_expr.span.end),
            }));
        }
        let [timestamp_arg] = new_expr.arguments.as_slice() else {
            let ty = self.ctx.krate.types.intern(Type::Float);
            return Ok(body.push_expr(Expr {
                kind: ExprKind::DateNow,
                ty,
                span: self.span(new_expr.span.start, new_expr.span.end),
            }));
        };
        let timestamp_ms = self.argument(timestamp_arg, body)?;
        let timestamp_ty = Self::expr_ty(body, timestamp_ms);
        if matches!(
            self.ctx.krate.types.get(timestamp_ty),
            Some(Type::Int | Type::Float)
        ) {
            return Ok(timestamp_ms);
        }
        if self.is_date_constructor_arg_type(timestamp_ty) {
            let ty = self.ctx.krate.types.intern(Type::Float);
            return Ok(body.push_expr(Expr {
                kind: ExprKind::DateFromValue {
                    value: timestamp_ms,
                },
                ty,
                span: self.span(new_expr.span.start, new_expr.span.end),
            }));
        }
        Err(SmeltError::unsupported(
            self.span(new_expr.span.start, new_expr.span.end),
            "new Date(timestamp) requires a numeric or DateArg-compatible timestamp",
        ))
    }

    /// Return true for types accepted by JavaScript's one-argument Date constructor.
    pub(in crate::lowering) fn is_date_constructor_arg_type(&self, ty: smelt_hir::TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(
                Type::Int
                | Type::Float
                | Type::String
                | Type::Unknown
                | Type::TypeParam { .. }
                | Type::Mapped(_)
                | Type::Class { .. },
            ) => true,
            Some(Type::Optional(item, _)) => self.is_date_constructor_arg_type(*item),
            Some(Type::Union(items)) => items.iter().copied().all(|item| {
                matches!(self.ctx.krate.types.get(item), Some(Type::None(_)))
                    || self.is_date_constructor_arg_type(item)
            }),
            _ => false,
        }
    }

    /// Lower supported Date receiver methods using Smelt's timestamp Date model.
    pub(in crate::lowering) fn date_member_call(
        &mut self,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
        call: &CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let method = member.property.name.as_str();
        if method == "toISOString" {
            if !call.arguments.is_empty() {
                return Err(SmeltError::unsupported(
                    self.span(call.span.start, call.span.end),
                    "Date.toISOString() does not accept arguments",
                ));
            }
            let receiver = self.expression(&member.object, body)?;
            let ty = self.ctx.krate.types.intern(Type::String);
            return Ok(Some(body.push_expr(Expr {
                kind: ExprKind::DateToIsoString {
                    timestamp_ms: receiver,
                },
                ty,
                span: self.span(call.span.start, call.span.end),
            })));
        }
        // `toUTCString` (and its legacy alias `toGMTString`) is the HTTP date
        // form; `Expires=` in a cookie and a `Date` header carry it.
        if matches!(method, "toUTCString" | "toGMTString") && call.arguments.is_empty() {
            let receiver = self.expression(&member.object, body)?;
            let timestamp_ms = self.date_method_receiver(receiver, member, body)?;
            let ty = self.ctx.krate.types.intern(Type::String);
            return Ok(Some(body.push_expr(Expr {
                kind: ExprKind::DateToUtcString { timestamp_ms },
                ty,
                span: self.span(call.span.start, call.span.end),
            })));
        }
        if method == "getTime"
            || (method == "valueOf"
                && call.arguments.is_empty()
                && self.checker_types_as_global_class(
                    member.object.span().start,
                    member.object.span().end,
                    "Date",
                ))
        {
            if !call.arguments.is_empty() {
                return Err(SmeltError::unsupported(
                    self.span(call.span.start, call.span.end),
                    "Date.getTime() does not accept arguments",
                ));
            }
            let receiver = self.expression(&member.object, body)?;
            let ty = self.ctx.krate.types.intern(Type::Float);
            return Ok(Some(body.push_expr(Expr {
                kind: ExprKind::PrimitiveCast {
                    op: PrimitiveCastOp::ToFloat,
                    operand: receiver,
                },
                ty,
                span: self.span(call.span.start, call.span.end),
            })));
        }
        if method == "setTime" {
            if call.arguments.len() != 1 {
                return Err(SmeltError::unsupported(
                    self.span(call.span.start, call.span.end),
                    "Date.setTime() requires exactly one numeric argument",
                ));
            }
            let receiver = self.expression(&member.object, body)?;
            let receiver_ty = Self::expr_ty(body, receiver);
            if !self.is_date_constructor_arg_type(receiver_ty) {
                return Err(SmeltError::unsupported(
                    self.span(member.object.span().start, member.object.span().end),
                    "Date.setTime() receiver must be a timestamp or Date-like value",
                ));
            }
            let Some(argument) = call.arguments.first() else {
                return Err(SmeltError::unsupported(
                    self.span(call.span.start, call.span.end),
                    "Date.setTime() requires exactly one numeric argument",
                ));
            };
            let value = self.argument(argument, body)?;
            let value = self.number_operand_of_read(value, body);
            let value_ty = Self::expr_ty(body, value);
            let value = if self.is_date_constructor_arg_type(value_ty) {
                value
            } else if self
                .non_nullish_type(value_ty)
                .is_some_and(|ty| self.is_numeric_like_type(ty))
            {
                self.non_null_assertion_value(
                    value,
                    self.span(argument.span().start, argument.span().end),
                    body,
                )
            } else {
                return Err(SmeltError::unsupported(
                    self.span(argument.span().start, argument.span().end),
                    "Date.setTime() argument must be numeric",
                ));
            };
            let float = self.ctx.krate.types.intern(Type::Float);
            let stored = body.push_expr(Expr {
                kind: ExprKind::DateSetTime {
                    date: receiver,
                    time_ms: value,
                },
                ty: float,
                span: self.span(call.span.start, call.span.end),
            });
            self.rebind_timestamp_receiver(member, receiver_ty, stored, body);
            return Ok(Some(stored));
        }
        if method == "getTimezoneOffset" {
            if !call.arguments.is_empty() {
                return Err(SmeltError::unsupported(
                    self.span(call.span.start, call.span.end),
                    "Date.getTimezoneOffset() does not accept arguments",
                ));
            }
            let receiver = self.expression(&member.object, body)?;
            let timestamp_ms = self.date_method_receiver(receiver, member, body)?;
            let ty = self.ctx.krate.types.intern(Type::Float);
            return Ok(Some(body.push_expr(Expr {
                kind: ExprKind::DateTimezoneOffset { timestamp_ms },
                ty,
                span: self.span(call.span.start, call.span.end),
            })));
        }
        // The local-time string methods; those with a locale or options are
        // formats (`stdlib::date_format`).
        let string_style = match method {
            "toString" => Some(DateStringStyle::Full),
            "toDateString" => Some(DateStringStyle::Date),
            "toTimeString" => Some(DateStringStyle::Time),
            "toLocaleString" => Some(DateStringStyle::LocaleFull),
            "toLocaleDateString" => Some(DateStringStyle::LocaleDate),
            "toLocaleTimeString" => Some(DateStringStyle::LocaleTime),
            _ => None,
        };
        // `toString`/`toLocaleString` are every object's methods, so the
        // receiver must be a `Date` by the checker's type (the lib's global
        // `Date`, not a source class of that name) before it is lowered.
        if let Some(style) = string_style
            && self.checker_types_as_global_class(
                member.object.span().start,
                member.object.span().end,
                "Date",
            )
        {
            let receiver = self.expression(&member.object, body)?;
            let timestamp_ms = self.date_method_receiver(receiver, member, body)?;
            if !call.arguments.is_empty() {
                let Some(locale_method) = smelt_hir::DateFormatCall::from_method(method) else {
                    return Err(SmeltError::unsupported(
                        self.span(call.span.start, call.span.end),
                        format!("Date.{method}() does not accept arguments"),
                    ));
                };
                return self
                    .date_locale_text(locale_method, timestamp_ms, call, body)
                    .map(Some);
            }
            let ty = self.ctx.krate.types.intern(Type::String);
            return Ok(Some(body.push_expr(Expr {
                kind: ExprKind::DateToString {
                    style,
                    timestamp_ms,
                },
                ty,
                span: self.span(call.span.start, call.span.end),
            })));
        }
        let zone = if method.starts_with("getUTC") || method.starts_with("setUTC") {
            DateZone::Utc
        } else {
            DateZone::Local
        };
        let getter_part = match method {
            "getFullYear" | "getUTCFullYear" => Some(DatePart::FullYear),
            "getMonth" | "getUTCMonth" => Some(DatePart::Month),
            "getDate" | "getUTCDate" => Some(DatePart::Date),
            "getDay" | "getUTCDay" => Some(DatePart::Day),
            "getHours" | "getUTCHours" => Some(DatePart::Hour),
            "getMinutes" | "getUTCMinutes" => Some(DatePart::Minute),
            "getSeconds" | "getUTCSeconds" => Some(DatePart::Second),
            "getMilliseconds" | "getUTCMilliseconds" => Some(DatePart::Millisecond),
            _ => None,
        };
        if let Some(part) = getter_part {
            if !call.arguments.is_empty() {
                return Err(SmeltError::unsupported(
                    self.span(call.span.start, call.span.end),
                    format!("Date.{method}() does not accept arguments"),
                ));
            }
            let receiver = self.expression(&member.object, body)?;
            let timestamp_ms = self.date_method_receiver(receiver, member, body)?;
            let ty = self.ctx.krate.types.intern(Type::Float);
            return Ok(Some(body.push_expr(Expr {
                kind: ExprKind::DateGetPart {
                    part,
                    zone,
                    timestamp_ms,
                },
                ty,
                span: self.span(call.span.start, call.span.end),
            })));
        }
        let setter_part = match method {
            "setFullYear" | "setUTCFullYear" => Some(DatePart::FullYear),
            "setMonth" | "setUTCMonth" => Some(DatePart::Month),
            "setDate" | "setUTCDate" => Some(DatePart::Date),
            "setHours" | "setUTCHours" => Some(DatePart::Hour),
            "setMinutes" | "setUTCMinutes" => Some(DatePart::Minute),
            "setSeconds" | "setUTCSeconds" => Some(DatePart::Second),
            "setMilliseconds" | "setUTCMilliseconds" => Some(DatePart::Millisecond),
            _ => None,
        };
        let Some(part) = setter_part else {
            return Ok(None);
        };
        if call.arguments.is_empty() {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                format!("Date.{method}() requires at least one numeric argument"),
            ));
        }
        let receiver = self.expression(&member.object, body)?;
        let mut values = Vec::with_capacity(call.arguments.len());
        for argument in &call.arguments {
            let value = self.argument(argument, body)?;
            let mut value = self.number_operand_of_read(value, body);
            let value_ty = Self::expr_ty(body, value);
            let value_is_numeric = matches!(
                self.ctx.krate.types.get(value_ty),
                Some(
                    Type::Int
                        | Type::Float
                        | Type::Unknown
                        | Type::TypeParam { .. }
                        | Type::Mapped(_)
                )
            );
            let narrowed_numeric = self
                .non_nullish_type(value_ty)
                .is_some_and(|ty| self.is_numeric_like_type(ty));
            if !value_is_numeric && !narrowed_numeric {
                return Err(SmeltError::unsupported(
                    self.span(argument.span().start, argument.span().end),
                    format!("Date.{method}() arguments must be numeric"),
                ));
            }
            if !value_is_numeric {
                value = self.non_null_assertion_value(
                    value,
                    self.span(argument.span().start, argument.span().end),
                    body,
                );
            }
            values.push(value);
        }
        let receiver_ty = Self::expr_ty(body, receiver);
        let float = self.ctx.krate.types.intern(Type::Float);
        let stored = body.push_expr(Expr {
            kind: ExprKind::DateSetPart {
                part,
                zone,
                timestamp_ms: receiver,
                values,
            },
            ty: float,
            span: self.span(call.span.start, call.span.end),
        });
        self.rebind_timestamp_receiver(member, receiver_ty, stored, body);
        Ok(Some(stored))
    }

    /// Re-bind a timestamp-number receiver local to a setter's answer.
    ///
    /// A `Date` setter (`setTime`, `setUTCHours`, ..) writes the date object
    /// in place and answers the new time value; the emitter stores it into
    /// the date whatever place the receiver came from (a local, a field, an
    /// element, an alias). Only a receiver Smelt holds as its bare time value
    /// (a number) has no object to write, so a local one takes the answered
    /// time value instead.
    fn rebind_timestamp_receiver(
        &self,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
        receiver_ty: smelt_hir::TypeId,
        stored: smelt_hir::ExprId,
        body: &mut Body,
    ) {
        if self.ctx.krate.types.get(receiver_ty) != Some(&Type::Float) {
            return;
        }
        if let Expression::Identifier(identifier) = &member.object
            && let Some(local) = self.scope.lookup(identifier.name.as_str())
        {
            let target = body.push_expr(Expr {
                kind: ExprKind::Local(local),
                ty: receiver_ty,
                span: self.span(identifier.span.start, identifier.span.end),
            });
            self.push_stmt_to_sink(
                body,
                Stmt::Assign {
                    target,
                    value: stored,
                },
            );
        }
    }

    /// Validate and retain the receiver so local operations can read its time zone.
    fn date_method_receiver(
        &self,
        receiver: smelt_hir::ExprId,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
        body: &Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        if self.is_date_constructor_arg_type(Self::expr_ty(body, receiver)) {
            return Ok(receiver);
        }
        Err(SmeltError::unsupported(
            self.span(member.object.span().start, member.object.span().end),
            "Date method receiver must be a timestamp or Date-like value",
        ))
    }

    /// Lower `tz(zone)` of a time-zone-context package
    /// ([`smelt_stdlib::HostModuleId::TimeZoneContext`], `@date-fns/tz` in the
    /// registry) to its date-context function value.
    pub(in crate::lowering) fn timezone_context_call(
        &mut self,
        call: &CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if self.host_module_export_path(&call.callee)
            != Some((smelt_stdlib::HostModuleId::TimeZoneContext, "tz".to_owned()))
        {
            return Ok(None);
        }
        let module = smelt_stdlib::HostModuleId::TimeZoneContext.specifier();
        let [timezone] = call.arguments.as_slice() else {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                format!("{module} tz(...) requires exactly one time zone string"),
            ));
        };
        let timezone = self.argument(timezone, body)?;
        if self.ctx.krate.types.get(Self::expr_ty(body, timezone)) != Some(&Type::String) {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                format!("{module} tz(...) requires a time zone string"),
            ));
        }
        let unknown = self.erase_with(ErasureReason::UntypedPackage, module);
        let ty = self
            .ctx
            .krate
            .types
            .intern(Type::Function(smelt_hir::FunctionType {
                required_params: Some(1),
                ..smelt_hir::FunctionType::new(vec![unknown], unknown)
            }));
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::DateTimezoneContext { timezone },
            ty,
            span: self.span(call.span.start, call.span.end),
        })))
    }
}

impl ModuleBuilder<'_> {
    /// `Date.now` or `Date.parse` read as a value (`const now = Date.now`,
    /// `days.map(Date.parse)`): a closure running the op the direct call
    /// lowers to, so a call through the copy answers the same number. Returns
    /// `None` for any other member, or when `Date` is shadowed.
    pub(in crate::lowering) fn date_static_function_member(
        &mut self,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
        outer_body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        let Expression::Identifier(object) = &member.object else {
            return None;
        };
        if !self.names_host(object.name.as_str(), "Date") {
            return None;
        }
        let span = self.span(member.span.start, member.span.end);
        let float = self.ctx.krate.types.intern(Type::Float);
        match member.property.name.as_str() {
            "now" => Some(self.builtin_nullary_closure_expression(
                float,
                span,
                outer_body,
                ExprKind::DateNow,
            )),
            "parse" => {
                let string = self.ctx.krate.types.intern(Type::String);
                Some(self.builtin_unary_closure_expression(
                    string,
                    float,
                    span,
                    outer_body,
                    |value| ExprKind::DateFromValue { value },
                ))
            }
            _ => None,
        }
    }
}
