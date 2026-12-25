//! The format string of a `console` call: `console.log("%s is %d", name, n)`.
//!
//! Node reads a first argument that is a string as a format when more arguments
//! follow it (`util.format`). A format written in the call is applied here: the
//! call prints the text of the format with each directive's argument converted at
//! its own type. Where only the running program knows the first argument, the
//! call names the console item whose runtime looks for directives
//! (`CONSOLE_FORMAT_SYMBOL`), unless the text cannot hold a `%`.

use crate::SmeltError;
use crate::lowering::ModuleBuilder;
use crate::lowering::body_arena::BodyArena;
use crate::lowering::erasure::NotNewErasure;
use crate::lowering::expr::array_literals::SpreadPiece;
use crate::lowering::spread_arguments::CallArg;
use crate::lowering::to_primitive::PrimitiveHint;
use smelt_hir::{
    BinOp, Body, ConsoleDirective, Expr, ExprId, ExprKind, Literal, PrimitiveCastOp, Span, Type,
    TypeId,
};

/// One part of a format string.
#[derive(Debug, Clone, PartialEq, Eq)]
enum FormatPart {
    /// Text written as it is.
    Text(String),
    /// A directive, which writes the next argument.
    Directive(ConsoleDirective),
    /// `%c`, which takes the next argument and writes nothing.
    Style,
}

/// The parts of `format` when `arguments` follow it; `None` when it has no
/// directive, and is printed like any other argument.
fn format_parts(format: &str, arguments: usize) -> Option<Vec<FormatPart>> {
    if arguments == 0 {
        return None;
    }
    let mut left = arguments;
    let mut parts = Vec::new();
    let mut text = String::new();
    let mut found = false;
    let mut chars = format.chars();
    while let Some(ch) = chars.next() {
        if ch != '%' {
            text.push(ch);
            continue;
        }
        let Some(letter) = chars.next() else {
            text.push(ch);
            break;
        };
        let part = match ConsoleDirective::of_letter(letter) {
            _ if letter == '%' => {
                found = true;
                text.push('%');
                continue;
            }
            Some(directive) if left > 0 => FormatPart::Directive(directive),
            None if letter == 'c' && left > 0 => FormatPart::Style,
            Some(_) | None => {
                text.push(ch);
                text.push(letter);
                continue;
            }
        };
        found = true;
        left = left.saturating_sub(1);
        if !text.is_empty() {
            parts.push(FormatPart::Text(std::mem::take(&mut text)));
        }
        parts.push(part);
    }
    if !text.is_empty() {
        parts.push(FormatPart::Text(text));
    }
    found.then_some(parts)
}

impl ModuleBuilder<'_> {
    /// The call that prints `args`, the first of them read as a format.
    pub(super) fn formatted_console_call(
        &mut self,
        stderr: bool,
        args: Vec<(ExprId, oxc::span::Span)>,
        span: Span,
        body: &mut Body,
    ) -> Result<ExprId, SmeltError> {
        let written = match args.first().and_then(|(first, _)| body.expr_at(*first)) {
            Some(Expr {
                kind: ExprKind::Literal(Literal::String(format)),
                ..
            }) => format_parts(format, args.len().saturating_sub(1)),
            _ => None,
        };
        let Some(parts) = written else {
            let format = self.may_be_format(&args, body);
            let symbol = match (stderr, format) {
                (false, false) => smelt_hir::CONSOLE_LOG_SYMBOL,
                (true, false) => smelt_hir::CONSOLE_ERROR_SYMBOL,
                (false, true) => smelt_hir::CONSOLE_FORMAT_SYMBOL,
                (true, true) => smelt_hir::CONSOLE_ERROR_FORMAT_SYMBOL,
            };
            let printed = args
                .into_iter()
                .map(|arg| {
                    if format {
                        arg.0
                    } else {
                        self.printed_argument(arg, body)
                    }
                })
                .collect();
            return Ok(self.console_item_call(symbol, printed, span, body));
        };
        let ty = self.ctx.krate.types.intern(Type::UNDEFINED);
        let mut rest = args;
        rest.remove(0);
        // Every argument is evaluated before the first is converted, and a
        // conversion may run the program's own code.
        let block = body.push_block(span);
        let bound = rest.iter().any(|(arg, _)| !Self::is_literal(*arg, body)) && rest.len() > 1;
        if bound {
            for (arg, _) in &mut rest {
                if Self::is_literal(*arg, body) {
                    continue;
                }
                let arg_ty = Self::expr_ty(body, *arg);
                let local = Self::bind_in_block(block, *arg, arg_ty, span, body);
                *arg = body.push_expr(Expr {
                    kind: ExprKind::Local(local),
                    ty: arg_ty,
                    span,
                });
            }
        }
        let mut rest = rest.into_iter();
        let mut line: Option<ExprId> = None;
        for part in parts {
            let piece = match part {
                FormatPart::Text(text) => self.format_text(text, span, body),
                FormatPart::Directive(directive) => match rest.next() {
                    Some((arg, _)) => self.directive_text(directive, arg, span, body),
                    None => continue,
                },
                FormatPart::Style => {
                    // The argument still runs.
                    if let Some((style, _)) = rest.next()
                        && !bound
                    {
                        body.push_stmt_to_block(block, smelt_hir::Stmt::Expr(style));
                    }
                    continue;
                }
            };
            line = Some(match line {
                None => piece,
                Some(before) => {
                    let string_ty = self.ctx.krate.types.intern(Type::String);
                    body.push_expr(Expr {
                        kind: ExprKind::BinOp {
                            op: BinOp::Add,
                            lhs: before,
                            rhs: piece,
                        },
                        ty: string_ty,
                        span,
                    })
                }
            });
        }
        let first = line.unwrap_or_else(|| self.format_text(String::new(), span, body));
        let rest = rest.map(|arg| self.printed_argument(arg, body));
        let printed = std::iter::once(first).chain(rest).collect();
        let symbol = if stderr {
            smelt_hir::CONSOLE_ERROR_SYMBOL
        } else {
            smelt_hir::CONSOLE_LOG_SYMBOL
        };
        let printing = self.console_item_call(symbol, printed, span, body);
        Ok(Self::finish_block(block, printing, ty, span, body))
    }

    /// `console.log(a, ...rest)`: one call with the list of its arguments, whose
    /// first may be the format. A tuple is as many arguments as it has elements.
    pub(super) fn spread_console_call(
        &mut self,
        stderr: bool,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<ExprId, SmeltError> {
        let mut pieces = Vec::new();
        for argument in self.expanded_call_arguments(&call.arguments, body)? {
            pieces.push(match argument {
                CallArg::UnexpandedSpread(spread) => {
                    SpreadPiece::Spread(self.spread_operand(spread, body)?, spread.span)
                }
                CallArg::Source(_) | CallArg::Lowered(_) => {
                    let value = self.lower_call_arg(argument, None, body)?;
                    SpreadPiece::Item(self.inspected_value(body, value))
                }
            });
        }
        let span = self.span(call.span.start, call.span.end);
        if pieces
            .iter()
            .all(|piece| matches!(piece, SpreadPiece::Item(_)))
        {
            let args = pieces
                .into_iter()
                .map(|piece| match piece {
                    SpreadPiece::Item(value) | SpreadPiece::Spread(value, _) => (value, call.span),
                })
                .collect();
            return self.formatted_console_call(stderr, args, span, body);
        }
        let mut items = Vec::new();
        for piece in &pieces {
            let ty = match piece {
                SpreadPiece::Spread(value, _) => {
                    self.array_spread_item_type(&[(*value, true)], body, None)
                }
                SpreadPiece::Item(value) => Self::expr_ty(body, *value),
            };
            items.push(ty);
        }
        // not a new erasure: an erased item was recorded where it was decided
        let unknown = self.unknown_type(NotNewErasure::ErasedUpstream);
        let item = if items.contains(&unknown) {
            unknown
        } else {
            self.union_of_member_types(&items)
        };
        let hint = self.ctx.krate.types.intern(Type::List(item));
        let list = self.list_from_spread_pieces(&pieces, Some(hint), call.span, body)?;
        let symbol = if stderr {
            smelt_hir::CONSOLE_ERROR_SPREAD_SYMBOL
        } else {
            smelt_hir::CONSOLE_SPREAD_SYMBOL
        };
        Ok(self.console_item_call(symbol, vec![list], span, body))
    }

    /// An argument printed without a directive.
    ///
    /// An absent `null` prints as `null`. Only where printing the value's string
    /// conversion is printing the value itself: a top-level string prints raw,
    /// and a boolean prints its word (a number does not: `-0` prints as `-0`,
    /// `String(-0)` is `0`).
    fn printed_argument(
        &mut self,
        (value, at): (ExprId, oxc::span::Span),
        body: &mut Body,
    ) -> ExprId {
        let types = &self.ctx.krate.types;
        let prints_as_its_string = matches!(
            types.get(Self::expr_ty(body, value)),
            Some(Type::Optional(inner, _))
                if matches!(types.get(*inner), Some(Type::String | Type::Bool))
        );
        if prints_as_its_string {
            self.string_conversion_operand(value, at.start, at.end, body)
        } else {
            value
        }
    }

    /// A call of the console item `symbol`.
    fn console_item_call(
        &mut self,
        symbol: &str,
        args: Vec<ExprId>,
        span: Span,
        body: &mut Body,
    ) -> ExprId {
        let ty = self.ctx.krate.types.intern(Type::UNDEFINED);
        let item = self.ensure_console_item(symbol, span);
        let callee = body.push_expr(Expr {
            kind: ExprKind::Item(item, smelt_hir::TypeArguments::SYNTHESIZED_USE),
            ty,
            span,
        });
        body.push_expr(Expr {
            kind: ExprKind::Call { callee, args },
            ty,
            span,
        })
    }

    /// `text` as a string expression.
    fn format_text(&mut self, text: String, span: Span, body: &mut Body) -> ExprId {
        let ty = self.ctx.krate.types.intern(Type::String);
        body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::String(text)),
            ty,
            span,
        })
    }

    /// Whether `expr` is a literal, which has nothing to run or to observe.
    fn is_literal(expr: ExprId, body: &Body) -> bool {
        matches!(
            body.expr_at(expr).map(|found| &found.kind),
            Some(ExprKind::Literal(_))
        )
    }

    /// The text `directive` writes for `value`: the conversion JavaScript names
    /// for it, at the type of the value.
    fn directive_text(
        &mut self,
        directive: ConsoleDirective,
        value: ExprId,
        span: Span,
        body: &mut Body,
    ) -> ExprId {
        let (string_ty, float_ty) = (
            self.ctx.krate.types.intern(Type::String),
            self.ctx.krate.types.intern(Type::Float),
        );
        let ty = Self::expr_ty(body, value);
        let is_text = ty == string_ty;
        let is_number = self.is_numeric_like_type(ty);
        match directive {
            ConsoleDirective::Text if is_text => value,
            ConsoleDirective::Text if self.own_conversion(ty, PrimitiveHint::String).is_some() => {
                let primitive = self.string_conversion_operand(value, span.start, span.end, body);
                if Self::expr_ty(body, primitive) == string_ty {
                    primitive
                } else {
                    Self::converted(PrimitiveCastOp::ToString, primitive, string_ty, body)
                }
            }
            ConsoleDirective::Number if is_number => {
                Self::console_text(value, string_ty, span, body)
            }
            ConsoleDirective::Number if is_text => {
                let number = Self::converted(PrimitiveCastOp::ToJsNumber, value, float_ty, body);
                Self::console_text(number, string_ty, span, body)
            }
            ConsoleDirective::Integer if is_text => {
                let int_ty = self.ctx.krate.types.intern(Type::Int);
                let radix = body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::Int(0)),
                    ty: int_ty,
                    span,
                });
                let number = body.push_expr(Expr {
                    kind: ExprKind::ParseIntRadix {
                        operand: value,
                        radix,
                    },
                    ty: float_ty,
                    span,
                });
                Self::console_text(number, string_ty, span, body)
            }
            ConsoleDirective::Float if is_text => {
                let number = Self::converted(PrimitiveCastOp::ParseFloat, value, float_ty, body);
                Self::console_text(number, string_ty, span, body)
            }
            ConsoleDirective::Text
            | ConsoleDirective::Number
            | ConsoleDirective::Integer
            | ConsoleDirective::Float
            | ConsoleDirective::Json
            | ConsoleDirective::Object
            | ConsoleDirective::Hidden => body.push_expr(Expr {
                kind: ExprKind::ConsoleText { directive, value },
                ty: string_ty,
                span,
            }),
        }
    }

    /// `value` as the console prints it, which `string_ty` types.
    fn console_text(value: ExprId, string_ty: TypeId, span: Span, body: &mut Body) -> ExprId {
        body.push_expr(Expr {
            kind: ExprKind::ConsoleText {
                directive: ConsoleDirective::Text,
                value,
            },
            ty: string_ty,
            span,
        })
    }

    /// `operand` converted by `op` to a `ty`.
    fn converted(op: PrimitiveCastOp, operand: ExprId, ty: TypeId, body: &mut Body) -> ExprId {
        let span = body
            .expr_at(operand)
            .map_or_else(|| Span::new(smelt_hir::FileId(0), 0, 0), |found| found.span);
        body.push_expr(Expr {
            kind: ExprKind::PrimitiveCast { op, operand },
            ty,
            span,
        })
    }

    /// Whether the first of `args` may be a format only the running program
    /// knows: more arguments follow it, and it may be a string that holds a `%`.
    fn may_be_format(&self, args: &[(ExprId, oxc::span::Span)], body: &Body) -> bool {
        matches!(args, [(first, _), _, ..]
            if self.may_be_string(Self::expr_ty(body, *first))
                && self.may_hold_percent(*first, body))
    }

    /// Whether a value of `ty` may be a string: an object is none.
    fn may_be_string(&self, ty: TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(
                Type::String
                | Type::Unknown
                | Type::TypeParam { .. }
                | Type::Mapped(_)
                | Type::IndexedAccess { .. },
            ) => true,
            Some(Type::Optional(inner, _)) => self.may_be_string(*inner),
            Some(Type::Union(arms)) => arms.iter().any(|arm| self.may_be_string(*arm)),
            _ => false,
        }
    }

    /// Whether the text of `value` may hold a `%`.
    fn may_hold_percent(&self, value: ExprId, body: &Body) -> bool {
        let Some(expr) = body.expr_at(value) else {
            return true;
        };
        if !self.may_be_text(expr.ty) {
            return false;
        }
        match &expr.kind {
            ExprKind::Literal(Literal::String(text)) => text.contains('%'),
            ExprKind::BinOp {
                op: BinOp::Add,
                lhs,
                rhs,
            } => self.may_hold_percent(*lhs, body) || self.may_hold_percent(*rhs, body),
            ExprKind::Conditional {
                then_expr,
                else_expr,
                ..
            } => self.may_hold_percent(*then_expr, body) || self.may_hold_percent(*else_expr, body),
            ExprKind::PrimitiveCast {
                op: PrimitiveCastOp::ToString,
                operand,
            } => self.may_hold_percent(*operand, body),
            _ => true,
        }
    }

    /// Whether a value of `ty` may be a string, or converts to a text its type
    /// does not spell.
    fn may_be_text(&self, ty: TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(
                Type::Bool
                | Type::Int
                | Type::Float
                | Type::FixedInt(_)
                | Type::BigInt
                | Type::None(_),
            ) => false,
            Some(Type::Optional(inner, _)) => self.may_be_text(*inner),
            Some(Type::Union(arms)) => arms.iter().any(|arm| self.may_be_text(*arm)),
            _ => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ConsoleDirective, FormatPart, format_parts};

    fn text(part: &str) -> FormatPart {
        FormatPart::Text(part.to_owned())
    }

    #[test]
    fn a_format_takes_one_argument_per_directive() {
        assert_eq!(
            format_parts("%s is %d%%", 2),
            Some(vec![
                FormatPart::Directive(ConsoleDirective::Text),
                text(" is "),
                FormatPart::Directive(ConsoleDirective::Number),
                text("%"),
            ])
        );
        assert_eq!(
            format_parts("%s %s", 1),
            Some(vec![
                FormatPart::Directive(ConsoleDirective::Text),
                text(" %s")
            ])
        );
    }

    #[test]
    fn a_text_without_a_directive_is_no_format() {
        assert_eq!(format_parts("%s", 0), None);
        assert_eq!(format_parts("100%", 1), None);
        assert_eq!(format_parts("50% of %x", 1), None);
        assert_eq!(format_parts("%%", 1), Some(vec![text("%")]));
    }
}
