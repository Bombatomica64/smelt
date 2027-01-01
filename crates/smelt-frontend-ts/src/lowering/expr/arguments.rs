//! Call arguments: lowering one source argument, with or without a parameter hint.

use crate::SmeltError;
use crate::lowering::ModuleBuilder;
use crate::lowering::js_text::js_str_literal;
use crate::lowering::spread_arguments::is_built_in_place;
use oxc::ast::ast::{Argument, Expression};
use oxc::span::GetSpan;
use smelt_hir::{Body, ErasureReason, Expr, ExprKind, Literal, Type};

impl ModuleBuilder<'_> {
    /// Lower a function call argument.
    pub(in crate::lowering) fn argument(
        &mut self,
        argument: &Argument<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let lowered = match argument.as_expression() {
            Some(expression) => self.with_early_reads_checked(expression, body, |this, body| {
                this.refuse_computed_base_read(expression)?;
                this.argument_shape(argument, body)
            })?,
            None => self.argument_shape(argument, body)?,
        };
        let lowered = self.int32_read_as_number(lowered, body);
        // A value from a Python module (a call result passed straight on) is
        // seen at its TypeScript view, as every other expression is.
        let lowered = self.in_own_language_view(lowered, body);
        let lowered = self.kept_map_literal_at_record(argument.span(), lowered, body);
        let span = self.span(argument.span().start, argument.span().end);
        Ok(self.present_at_object_position(lowered, span, body))
    }

    /// Lower one call argument; see [`Self::argument`].
    fn argument_shape(
        &mut self,
        argument: &Argument<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        match argument {
            Argument::NumericLiteral(lit) => {
                let ty = self.ctx.krate.types.intern(Type::Float);
                Ok(body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::Float(lit.value)),
                    ty,
                    span: self.span(lit.span.start, lit.span.end),
                }))
            }
            Argument::BigIntLiteral(lit) => {
                self.bigint_literal_expression(lit.value.as_str(), lit.span, body)
            }
            Argument::StringLiteral(lit) => {
                let ty = self.ctx.krate.types.intern(Type::String);
                Ok(body.push_expr(Expr {
                    kind: ExprKind::Literal(js_str_literal(lit.value)),
                    ty,
                    span: self.span(lit.span.start, lit.span.end),
                }))
            }
            Argument::BooleanLiteral(lit) => {
                let ty = self.ctx.krate.types.intern(Type::Bool);
                Ok(body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::Bool(lit.value)),
                    ty,
                    span: self.span(lit.span.start, lit.span.end),
                }))
            }
            Argument::NullLiteral(lit) => {
                let ty = self.ctx.krate.types.intern(Type::NULL);
                Ok(body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::None),
                    ty,
                    span: self.span(lit.span.start, lit.span.end),
                }))
            }
            Argument::RegExpLiteral(literal) => {
                // A regex literal in argument position is a `RegExp` value, not
                // its source string — mirror the `Expression::RegExpLiteral`
                // lowering. (Dedicated string methods like `split`/`replace`
                // match `RegExpLiteral` in their own handlers and never reach
                // this generic argument path.) Emitting the source string here
                // erased a regex passed to a generic/closure callee — e.g.
                // `isShallowEqual(data, /a/u)` saw a string instead of a regex.
                let ty = self.regexp_type();
                let pattern = Self::regex_literal_pattern_text_without_flags(literal);
                let flags = literal.regex.flags.to_string();
                let pattern = body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::String(pattern)),
                    ty: self.ctx.krate.types.intern(Type::String),
                    span: self.span(literal.span.start, literal.span.end),
                });
                let flags = body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::String(flags)),
                    ty: self.ctx.krate.types.intern(Type::String),
                    span: self.span(literal.span.start, literal.span.end),
                });
                Ok(body.push_expr(Expr {
                    kind: ExprKind::New {
                        class: self.intern_type_name("RegExp"),
                        args: vec![pattern, flags],
                        type_args: smelt_hir::TypeArguments::SYNTHESIZED_USE,
                    },
                    ty,
                    span: self.span(literal.span.start, literal.span.end),
                }))
            }
            Argument::Identifier(ident) => self.identifier_expression(
                ident.name.as_str(),
                ident.span.start,
                ident.span.end,
                body,
            ),
            Argument::ThisExpression(this_expr) => {
                self.identifier_expression("this", this_expr.span.start, this_expr.span.end, body)
            }
            Argument::Super(super_expr) => {
                self.identifier_expression("this", super_expr.span.start, super_expr.span.end, body)
            }
            // A binary argument is lowered by the one expression dispatch, so
            // it takes every rule a binary expression anywhere else takes:
            // `instanceof`, `in`, the `typeof` and nullish comparisons (a
            // `T | null` is never `=== undefined`), `**`. A copy of that
            // dispatch here once lacked the comparison rules, so
            // `console.log(m === undefined)` answered differently from
            // `const t = m === undefined`.
            Argument::BinaryExpression(binary) => match argument.as_expression() {
                Some(expression) => self.expression_with_hint(expression, body, None),
                None => self.binary_expression(binary, body, None),
            },
            Argument::ConditionalExpression(conditional) => {
                self.conditional_expression(conditional, body, None)
            }
            Argument::LogicalExpression(logical) => self.logical_expression(logical, body),
            Argument::UnaryExpression(unary) => self.unary_expression(unary, body),
            Argument::UpdateExpression(update) => self.update_expression(update, body),
            Argument::ArrayExpression(array) => {
                let record = self.inline_literal_record(array.span.start);
                self.array_expression(array, body, record)
            }
            Argument::ObjectExpression(object) => {
                let record = self.inline_literal_record(object.span.start);
                self.object_expression(object, body, record)
            }
            Argument::ParenthesizedExpression(parenthesized) => {
                self.parenthesized_argument(&parenthesized.expression, body, None)
            }
            Argument::CallExpression(call) => self.call_expression(call, body),
            Argument::ChainExpression(chain) => self.chain_expression(chain, body),
            Argument::TemplateLiteral(template) => self.template_literal_expression(template, body),
            Argument::TaggedTemplateExpression(tagged) => {
                self.tagged_template_expression(tagged, body)
            }
            Argument::TSAsExpression(as_expr) => self.type_assertion_expression(
                &as_expr.expression,
                &as_expr.type_annotation,
                as_expr.span,
                None,
                body,
            ),
            Argument::TSTypeAssertion(assertion) => self.type_assertion_expression(
                &assertion.expression,
                &assertion.type_annotation,
                assertion.span,
                None,
                body,
            ),
            Argument::TSSatisfiesExpression(satisfies) => {
                let target = self.ts_type_to_hir(&satisfies.type_annotation)?;
                self.expression_with_hint(&satisfies.expression, body, Some(target))
            }
            Argument::TSNonNullExpression(non_null) => self.non_null_assertion_expression(
                &non_null.expression,
                self.span(non_null.span.start, non_null.span.end),
                body,
            ),
            Argument::NewExpression(new_expr) => {
                self.new_expression_with_hint(new_expr, body, None)
            }
            Argument::ComputedMemberExpression(member) => {
                self.computed_member_value(member, None, body)
            }
            Argument::StaticMemberExpression(member) => self.static_member(member, body),
            // A private-name field read is a member read like any other; the
            // `#` sigil only puts the property in a separate namespace. It is
            // delegated to the same helper the expression position uses, so
            // `f(this.#field)` and `const x = this.#field` cannot diverge.
            Argument::PrivateFieldExpression(member) => self.private_member_value(member, body),
            // Delegated so an awaited call argument lowers through the same rule
            // as an awaited expression.
            Argument::AwaitExpression(await_expr) => self.await_expression(await_expr, None, body),
            Argument::ArrowFunctionExpression(arrow) => self.arrow_function_expression(arrow, body),
            Argument::FunctionExpression(function) => {
                if function.r#async {
                    let ty = self.erase_with(
                        ErasureReason::UnmodeledType,
                        "async function expression argument",
                    );
                    return Ok(body.push_expr(Expr {
                        kind: ExprKind::Literal(Literal::None),
                        ty,
                        span: self.span(function.span.start, function.span.end),
                    }));
                }
                self.function_expression_value(function, None, function.span, body)
            }
            Argument::TSInstantiationExpression(instantiation) => {
                self.expression(&instantiation.expression, body)
            }
            // A spread reaching here is a VARIADIC caller: a rest list, a
            // stdlib shim like `Math.max(...xs)`, a `new`, a super call. Those
            // read the operand as one value on purpose. A fixed-arity call must
            // not reach here -- `lower_call_arg` asserts that -- because
            // lowering the operand as a single argument is what silently bound a
            // whole tuple to parameter 0 and let the emitter default the rest.
            Argument::SpreadElement(spread) => self.spread_argument_value(spread, body),
            // Every other argument is an expression, and means what it means anywhere.
            _ => match argument.as_expression() {
                Some(expression) => self.expression(expression, body),
                None => Err(SmeltError::unsupported(
                    self.span(argument.span().start, argument.span().end),
                    format!("call argument kind is not lowered yet: {argument:?}"),
                )),
            },
        }
    }

    /// Lower a call argument with an expected type for literals that need contextual typing.
    pub(in crate::lowering) fn argument_with_hint(
        &mut self,
        argument: &Argument<'_>,
        body: &mut Body,
        type_hint: Option<smelt_hir::TypeId>,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        self.converted_argument(argument, body, type_hint, true)
    }

    /// [`Self::argument_with_hint`] for a value that is only compared with one of
    /// type `type_hint`: an absent one has its answer there.
    pub(in crate::lowering) fn compared_argument(
        &mut self,
        argument: &Argument<'_>,
        body: &mut Body,
        type_hint: Option<smelt_hir::TypeId>,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        self.converted_argument(argument, body, type_hint, false)
    }

    /// `argument` converted for a slot of type `type_hint`, checked to be present
    /// where it is `handed` over.
    fn converted_argument(
        &mut self,
        argument: &Argument<'_>,
        body: &mut Body,
        type_hint: Option<smelt_hir::TypeId>,
        handed: bool,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        if let Some(expression) = argument.as_expression()
            && let Some(literal) = self.incomplete_literal_at_dictionary(expression, type_hint)
        {
            return self.expression_with_hint(literal, body, type_hint);
        }
        let shape_hint = match argument.as_expression() {
            Some(expression) => self.literal_shape_hint(expression, type_hint),
            None => type_hint.map(|hint| self.iterable_shape_hint(hint)),
        };
        let mut value = self.argument_with_hint_unadjusted(argument, body, shape_hint)?;
        if handed {
            // Before an absent value gets the conversion of its type.
            value = self.present_at_slot(value, type_hint, body);
        }
        let value = self.absent_static_at_slot(value, type_hint, body)?;
        // A hand-written iterator for an `Iterator<T>` parameter, or an
        // iterable for an `Iterable<T>` one, as `expression_with_hint`.
        let value = self.iterable_argument_at_slot(value, type_hint, body)?;
        let value = self.value_at_slot(value, type_hint, body);
        self.class_at_object_slot(value, type_hint, body);
        Ok(self.kept_map_literal_at_record(argument.span(), value, body))
    }

    /// An argument `value` as the iteration protocol hands it to a parameter
    /// declared `slot`: an iterable for an `Iterable<T>`, and the list of what it
    /// yields for an `Iterable<T> | readonly T[]`.
    pub(in crate::lowering) fn iterable_argument_at_slot(
        &mut self,
        value: smelt_hir::ExprId,
        slot: Option<smelt_hir::TypeId>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        if let Some(list) = self.iterated_list_at_slot(value, slot, body)? {
            return Ok(list);
        }
        self.protocol_value_at_slot(value, slot, body)
    }

    /// The lowered arguments of a call, each at its parameter's slot of `slots`
    /// ([`Self::iterable_argument_at_slot`]); the ones from `rest` on, which a rest
    /// list takes, stay as they are.
    pub(in crate::lowering) fn iterable_arguments_at_slots(
        &mut self,
        args: &mut [smelt_hir::ExprId],
        slots: &[smelt_hir::TypeId],
        rest: Option<usize>,
        body: &mut Body,
    ) -> Result<(), SmeltError> {
        let fixed = rest.unwrap_or(slots.len());
        for (arg, slot) in args.iter_mut().zip(slots.iter().take(fixed)) {
            *arg = self.iterable_argument_at_slot(*arg, Some(*slot), body)?;
        }
        Ok(())
    }

    /// `f(({ k: 1 }))`: the argument in parentheses is the one without them, so
    /// a literal takes its type from the parameter all the same.
    fn parenthesized_argument(
        &mut self,
        parenthesized: &Expression<'_>,
        body: &mut Body,
        type_hint: Option<smelt_hir::TypeId>,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let inner = parenthesized.without_parentheses();
        let record = match inner {
            Expression::ObjectExpression(_) | Expression::ArrayExpression(_) => {
                self.inline_literal_record(inner.span().start)
            }
            _ => None,
        };
        self.expression_with_hint(inner, body, record.or(type_hint))
    }

    /// [`Self::argument_with_hint`] before an absent static read is converted
    /// for its parameter (`Self::absent_static_at_slot`).
    fn argument_with_hint_unadjusted(
        &mut self,
        argument: &Argument<'_>,
        body: &mut Body,
        type_hint: Option<smelt_hir::TypeId>,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        match argument {
            Argument::ArrayExpression(array) => {
                let record = self.inline_literal_record(array.span.start);
                self.array_expression(array, body, record.or(type_hint))
            }
            Argument::ObjectExpression(object) => {
                let record = self.inline_literal_record(object.span.start);
                self.object_expression(object, body, record.or(type_hint))
            }
            Argument::ParenthesizedExpression(parenthesized) => {
                self.parenthesized_argument(&parenthesized.expression, body, type_hint)
            }
            Argument::ArrowFunctionExpression(arrow) => {
                self.arrow_function_expression_with_hint(arrow, body, type_hint)
            }
            Argument::FunctionExpression(function) => {
                self.function_expression_value(function, type_hint, function.span, body)
            }
            Argument::RegExpLiteral(literal)
                if type_hint
                    .is_some_and(|hint| self.ctx.krate.types.get(hint) == Some(&Type::String)) =>
            {
                let ty = self.ctx.krate.types.intern(Type::String);
                Ok(body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::String(Self::regex_literal_pattern_text(
                        literal,
                    ))),
                    ty,
                    span: self.span(literal.span.start, literal.span.end),
                }))
            }
            Argument::RegExpLiteral(literal)
                if type_hint
                    .is_some_and(|hint| self.ctx.krate.types.get(hint) == Some(&Type::Unknown)) =>
            {
                self.regexp_literal_expression(literal, body)
            }
            Argument::RegExpLiteral(literal)
                if type_hint.is_some_and(|hint| self.type_accepts_regexp_literal(hint)) =>
            {
                self.regexp_literal_expression(literal, body)
            }
            Argument::TSAsExpression(as_expr) => self.type_assertion_expression(
                &as_expr.expression,
                &as_expr.type_annotation,
                as_expr.span,
                type_hint,
                body,
            ),
            Argument::TSTypeAssertion(assertion) => self.type_assertion_expression(
                &assertion.expression,
                &assertion.type_annotation,
                assertion.span,
                type_hint,
                body,
            ),
            Argument::TSSatisfiesExpression(satisfies) => {
                let target = self.ts_type_to_hir(&satisfies.type_annotation)?;
                self.expression_with_hint(&satisfies.expression, body, Some(target))
            }
            Argument::TSNonNullExpression(non_null) => {
                let value = self.expression_with_hint(&non_null.expression, body, type_hint)?;
                // A source-level `!` asserts nothing at runtime. When the sink
                // itself accepts nullish values (its type still has a nullish
                // arm to strip), the assertion has nothing to narrow and must
                // stay a no-op: narrowing here would unwrap the value only for
                // the argument coercion to re-wrap it, turning a legitimate
                // absent value into a runtime panic. JS passes the value
                // through unchanged.
                if type_hint.is_some_and(|hint| self.type_admits_nullish(hint)) {
                    return Ok(value);
                }
                Ok(self.non_null_assertion_value(
                    value,
                    self.span(non_null.span.start, non_null.span.end),
                    body,
                ))
            }
            // A class name passed where a constructor *type* is expected
            // (`makeError(TypeError, ...)`, `factory(MyClass)`). The class name
            // is a constructor value; the expected constructor type lowered to a
            // `Type::Function` (see `constructor_type_to_hir`), so adapt the
            // class into a callable closure `(args) => new Class(args)` that
            // matches that signature. Falls through to plain lowering when the
            // identifier is not a class-as-constructor for this hint.
            Argument::Identifier(identifier) => {
                if let Some(expr) = self.class_constructor_value_expression(
                    identifier.name.as_str(),
                    self.classes.item(identifier.name.as_str()),
                    type_hint,
                    identifier.span,
                    body,
                )? {
                    return Ok(expr);
                }
                self.argument(argument, body)
            }
            // `f(JSON.parse(s))` with `f(x: T)`: the parameter type is the
            // declared target the parsed value enters (see
            // `json_parse_call_with_hint`).
            Argument::CallExpression(call) => {
                if let Some(parsed) = self.json_parse_call_with_hint(call, type_hint, body)? {
                    return Ok(parsed);
                }
                // `take(Object.freeze({ .. }))`: see `object_integrity_call_with_hint`.
                if let Some(object) = self.object_integrity_call_with_hint(call, type_hint, body)? {
                    return Ok(object);
                }
                self.argument(argument, body)
            }
            // `count(new Set(['a']))` with `count(set: Set<string | number>)`:
            // the constructed value is fresh, so it is built at the parameter's
            // type, exactly as an array or object literal argument is. Lowering
            // it without the hint built a `Set<string>` that no conversion
            // turns into the parameter's set without copying it.
            Argument::NewExpression(new_expr) => {
                self.new_expression_with_hint(new_expr, body, type_hint)
            }
            // `count(values, Number.isNaN)` with `test: (value: unknown) =>
            // boolean`: the predicate takes the slot's parameter type.
            Argument::StaticMemberExpression(member) => {
                if let Some(predicate) =
                    self.number_predicate_member_with_hint(member, type_hint, body)
                {
                    return Ok(predicate);
                }
                self.argument(argument, body)
            }
            // `take(c ? { at: 1 } : { at: 2 })`, `take(given ?? { at: 1 })`: the
            // literal goes where the whole expression does.
            _ => match argument.as_expression() {
                Some(expression) if is_built_in_place(expression) => {
                    self.expression_with_hint(expression, body, type_hint)
                }
                _ => self.argument(argument, body),
            },
        }
    }
}
