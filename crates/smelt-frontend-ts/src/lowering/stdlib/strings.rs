//! `String.prototype` methods and `String.fromCharCode`/`fromCodePoint`.

use crate::SmeltError;
use crate::lowering::body_arena::BodyArena;
use crate::lowering::erasure::NotNewErasure;
use crate::lowering::js_text::js_str_text;
use crate::lowering::{Literal, ModuleBuilder, Span, StringPadOp};
use oxc::ast::ast::{Argument, Expression};
use oxc::span::GetSpan;
use smelt_hir::{
    BinOp, Body, ErasureReason, Expr, ExprKind, GlobalPatternMethod, PrimitiveCastOp,
    StringAffixOp, StringCaseOp, StringNormalizeForm, StringReplaceOp, StringSearchOp,
    StringTrimSide, TextCodeKind, Type,
};

/// The largest constant `repeat` count taken without a check: a result past
/// JavaScript's longest string then needs a text of half a million units.
const MAX_UNCHECKED_REPEATS: f64 = 1_024.0;

impl ModuleBuilder<'_> {
    /// Lower `isWellFormed()` / `toWellFormed()` on a string receiver.
    ///
    /// Both read the receiver's UTF-16 code units: `isWellFormed` answers
    /// whether no lone surrogate is present, `toWellFormed` replaces each with
    /// U+FFFD. An erased receiver is recovered as a string first, as the other
    /// string methods do.
    pub(in crate::lowering) fn string_well_formed_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return Ok(None);
        };
        let repair = match member.property.name.as_str() {
            "isWellFormed" => false,
            "toWellFormed" => true,
            _ => return Ok(None),
        };
        if !call.arguments.is_empty() || call.optional || member.optional {
            return Ok(None);
        }
        let operand = self.expression(&member.object, body)?;
        let operand_ty = self.type_param_constraint_or_self(Self::expr_ty(body, operand));
        let string_ty = self.ctx.krate.types.intern(Type::String);
        let operand = if self.ctx.krate.types.get(operand_ty) == Some(&Type::String) {
            operand
        } else if self.string_method_erased_receiver(operand_ty) {
            body.push_expr(Expr {
                kind: ExprKind::UnknownCast {
                    value: operand,
                    target: string_ty,
                },
                ty: string_ty,
                span: self.span(member.object.span().start, member.object.span().end),
            })
        } else {
            return Ok(None);
        };
        let (kind, ty) = if repair {
            (ExprKind::StringToWellFormed { operand }, string_ty)
        } else {
            (
                ExprKind::StringIsWellFormed { operand },
                self.ctx.krate.types.intern(Type::Bool),
            )
        };
        Ok(Some(body.push_expr(Expr {
            kind,
            ty,
            span: self.span(call.span.start, call.span.end),
        })))
    }

    /// Lower direct TypeScript string case methods.
    pub(in crate::lowering) fn string_case_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return Ok(None);
        };
        let op = match member.property.name.as_str() {
            "toLowerCase" | "toLocaleLowerCase" => StringCaseOp::Lower,
            "toUpperCase" | "toLocaleUpperCase" => StringCaseOp::Upper,
            _ => return Ok(None),
        };
        if call.arguments.is_empty() {
            let operand = self.expression(&member.object, body)?;
            if call.optional || member.optional {
                let operand = self.optionalize_index_receiver(operand, body);
                let string_ty = self.ctx.krate.types.intern(Type::String);
                let ty = self.optional_chain_result_type(string_ty);
                let method = self.intern_source_name(member.property.name.as_str());
                return Ok(Some(body.push_expr(Expr {
                    kind: ExprKind::OptionalMethod {
                        receiver: operand,
                        method,
                        args: Vec::new(),
                        type_args: smelt_hir::TypeArguments::SYNTHESIZED_USE,
                    },
                    ty,
                    span: self.span(call.span.start, call.span.end),
                })));
            }
            let operand_ty = Self::expr_ty(body, operand);
            let effective_operand_ty = self.type_param_constraint_or_self(operand_ty);
            if self.ctx.krate.types.get(effective_operand_ty) == Some(&Type::String) {
                let ty = self.ctx.krate.types.intern(Type::String);
                return Ok(Some(body.push_expr(Expr {
                    kind: ExprKind::StringCase { op, operand },
                    ty,
                    span: self.span(call.span.start, call.span.end),
                })));
            }
            if self.string_method_erased_receiver(effective_operand_ty) {
                let ty = self.ctx.krate.types.intern(Type::String);
                let operand = body.push_expr(Expr {
                    kind: ExprKind::UnknownCast {
                        value: operand,
                        target: ty,
                    },
                    ty,
                    span: self.span(member.object.span().start, member.object.span().end),
                });
                return Ok(Some(body.push_expr(Expr {
                    kind: ExprKind::StringCase { op, operand },
                    ty,
                    span: self.span(call.span.start, call.span.end),
                })));
            }
            if self.allows_unknown_index_access() {
                let ty = self.ctx.krate.types.intern(Type::String);
                return Ok(Some(body.push_expr(Expr {
                    kind: ExprKind::StringCase { op, operand },
                    ty,
                    span: self.span(call.span.start, call.span.end),
                })));
            }
        }
        Err(SmeltError::unsupported(
            self.span(call.span.start, call.span.end),
            "string case methods require a string receiver and no arguments",
        ))
    }

    /// Return whether an erased receiver can be treated as a string method target.
    pub(in crate::lowering) fn string_method_erased_receiver(&self, ty: smelt_hir::TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Mapped(_) | Type::Class { .. }) => {
                true
            }
            // `string | undefined` surfaces (e.g. `const [first] = words`)
            // come from tsc-checked positions where the payload is a string;
            // treat the optional wrapper as an erased string surface too.
            Some(Type::Optional(inner, _)) => {
                self.string_method_erased_receiver(*inner)
                    || self.ctx.krate.types.get(*inner) == Some(&Type::String)
            }
            Some(Type::Union(items)) => items.iter().any(|item| {
                let item = self.type_param_constraint_or_self(*item);
                matches!(
                    self.ctx.krate.types.get(item),
                    Some(
                        Type::String
                            | Type::Unknown
                            | Type::TypeParam { .. }
                            | Type::Mapped(_)
                            | Type::Class { .. }
                    )
                )
            }),
            _ => false,
        }
    }

    /// Lower direct TypeScript Unicode string normalization.
    pub(in crate::lowering) fn string_normalize_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return Ok(None);
        };
        if member.property.name != "normalize" {
            return Ok(None);
        }
        let form = match call.arguments.as_slice() {
            [] => StringNormalizeForm::Nfc,
            [name @ Argument::StringLiteral(literal)] => {
                match js_str_text(literal.value).as_ref() {
                    "NFC" => StringNormalizeForm::Nfc,
                    "NFD" => StringNormalizeForm::Nfd,
                    "NFKC" => StringNormalizeForm::Nfkc,
                    "NFKD" => StringNormalizeForm::Nfkd,
                    // Any other name throws when the call runs.
                    _ => return self.string_normalize_to_call(call, member, name, body),
                }
            }
            [form] => return self.string_normalize_to_call(call, member, form, body),
            _ => {
                return Err(SmeltError::unsupported(
                    self.span(call.span.start, call.span.end),
                    "string normalize accepts at most one argument",
                ));
            }
        };
        let operand = self.expression(&member.object, body)?;
        let operand_ty = Self::expr_ty(body, operand);
        if !(self.is_string_compatible_type(operand_ty) || self.type_contains_unknown(operand_ty)) {
            return Err(SmeltError::unsupported(
                self.span(member.object.span().start, member.object.span().end),
                "string normalize requires a string receiver",
            ));
        }
        let ty = self.ctx.krate.types.intern(Type::String);
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::StringNormalize { form, operand },
            ty,
            span: self.span(call.span.start, call.span.end),
        })))
    }

    /// Lower `receiver.normalize(form)` for a form only known when it runs.
    fn string_normalize_to_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
        form: &Argument<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let operand = self.expression(&member.object, body)?;
        let operand_ty = Self::expr_ty(body, operand);
        if !(self.is_string_compatible_type(operand_ty) || self.type_contains_unknown(operand_ty)) {
            return Ok(None);
        }
        let form = self.argument(form, body)?;
        let ty = self.ctx.krate.types.intern(Type::String);
        self.ctx
            .krate
            .types
            .intern(Type::Optional(ty, smelt_hir::Absence::Undefined));
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::StringNormalizeTo { operand, form },
            ty,
            span: self.span(call.span.start, call.span.end),
        })))
    }

    /// Lower JavaScript `receiver.localeCompare(other)`.
    ///
    /// Only the zero-argument-locale form is lowered: `locales` and `options`
    /// select CLDR collation data Smelt does not carry, so a call that passes
    /// them defers to the ordinary dynamic member path rather than silently
    /// answering with the default collation. Both operands must be string-like;
    /// the result is a `number`, so `xs.sort((a, b) => a.localeCompare(b))`
    /// type-checks as an ordinary comparator.
    pub(in crate::lowering) fn string_locale_compare_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return Ok(None);
        };
        if member.property.name != "localeCompare" {
            return Ok(None);
        }
        let [right_argument] = call.arguments.as_slice() else {
            return Ok(None);
        };
        let string_ty = self.ctx.krate.types.intern(Type::String);
        let mut left = self.expression(&member.object, body)?;
        let left_ty = Self::expr_ty(body, left);
        if !(self.is_string_compatible_type(left_ty) || self.type_contains_unknown(left_ty)) {
            return Ok(None);
        }
        left = body.push_expr(Expr {
            kind: ExprKind::TypeAssert { value: left },
            ty: string_ty,
            span: self.span(member.object.span().start, member.object.span().end),
        });
        let mut right = self.argument(right_argument, body)?;
        let right_ty = Self::expr_ty(body, right);
        if !(self.is_string_compatible_type(right_ty) || self.type_contains_unknown(right_ty)) {
            return Err(SmeltError::unsupported(
                self.span(right_argument.span().start, right_argument.span().end),
                "localeCompare requires a string argument",
            ));
        }
        right = body.push_expr(Expr {
            kind: ExprKind::TypeAssert { value: right },
            ty: string_ty,
            span: self.span(right_argument.span().start, right_argument.span().end),
        });
        let ty = self.ctx.krate.types.intern(Type::Float);
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::StringLocaleCompare { left, right },
            ty,
            span: self.span(call.span.start, call.span.end),
        })))
    }

    /// Lower direct TypeScript string trimming.
    pub(in crate::lowering) fn string_trim_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return Ok(None);
        };
        let side = match member.property.name.as_str() {
            "trim" => StringTrimSide::Both,
            "trimStart" => StringTrimSide::Start,
            "trimEnd" => StringTrimSide::End,
            _ => return Ok(None),
        };
        if !call.arguments.is_empty() {
            return Ok(None);
        }
        let mut operand = self.expression(&member.object, body)?;
        let operand_ty = Self::expr_ty(body, operand);
        if self.ctx.krate.types.get(operand_ty) != Some(&Type::String) {
            // Coerce a string-compatible receiver (e.g. the return of a user
            // `toString`-like helper typed `unknown`/generic) to `String`.
            if self.is_string_compatible_type(operand_ty) {
                let string_ty = self.ctx.krate.types.intern(Type::String);
                operand = body.push_expr(Expr {
                    kind: ExprKind::TypeAssert { value: operand },
                    ty: string_ty,
                    span: self.span(member.object.span().start, member.object.span().end),
                });
            } else {
                return Err(SmeltError::unsupported(
                    self.span(call.span.start, call.span.end),
                    "string trim requires a string receiver",
                ));
            }
        }
        let ty = self.ctx.krate.types.intern(Type::String);
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::StringTrim { side, operand },
            ty,
            span: self.span(call.span.start, call.span.end),
        })))
    }

    /// Lower direct TypeScript string prefix and suffix tests.
    pub(in crate::lowering) fn string_affix_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return Ok(None);
        };
        let op = match member.property.name.as_str() {
            "startsWith" => StringAffixOp::StartsWith,
            "endsWith" => StringAffixOp::EndsWith,
            _ => return Ok(None),
        };
        if !(1..=2).contains(&call.arguments.len()) {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "string prefix/suffix methods require one needle and an optional position argument",
            ));
        }
        self.speculate(body, |this, body| {
            let mut haystack = this.expression(&member.object, body)?;
            let method = this.intern_source_name(member.property.name.as_str());
            // An erased receiver the checker types as something other than a
            // string (ts-pattern's `P.string`, a namespace member) is not a string.
            let haystack_ty = Self::expr_ty(body, haystack);
            if this.receiver_owns_member(haystack_ty, method)
                || (this.type_contains_unknown(haystack_ty)
                    && this.checker_types_as_non_string(member.object.span().start, member.object.span().end))
            {
                return Ok(None);
            }
            let Some(needle_argument) = call.arguments.first() else {
                return Err(SmeltError::unsupported(
                    this.span(call.span.start, call.span.end),
                    "string prefix/suffix methods require one needle and an optional position argument",
                ));
            };
            let mut needle = this.argument(needle_argument, body)?;
            let string_ty = this.ctx.krate.types.intern(Type::String);
            if this.is_string_compatible_type(haystack_ty) || this.type_contains_unknown(haystack_ty)
            {
                haystack = body.push_expr(Expr {
                    kind: ExprKind::TypeAssert { value: haystack },
                    ty: string_ty,
                    span: this.span(member.object.span().start, member.object.span().end),
                });
            }
            // JavaScript `startsWith(target, position)` tests the prefix starting at
            // `position`; `endsWith(target, endPosition)` tests the suffix of the
            // string truncated to `endPosition`. Both reduce to a substring of the
            // haystack followed by the unbounded affix test.
            if let Some(position_argument) = call.arguments.get(1) {
                let position = this.argument(position_argument, body)?;
                let position_ty = Self::expr_ty(body, position);
                let position = if this.ctx.krate.types.get(position_ty) == Some(&Type::Float) {
                    Some(position)
                } else if this.is_numeric_like_type(position_ty)
                    || this.optional_numeric_surface(position_ty)
                    || this.erased_or_union_surface(position_ty)
                {
                    let float_ty = this.ctx.krate.types.intern(Type::Float);
                    Some(body.push_expr(Expr {
                        kind: ExprKind::PrimitiveCast {
                            op: PrimitiveCastOp::ToJsNumber,
                            operand: position,
                        },
                        ty: float_ty,
                        span: this.span(position_argument.span().start, position_argument.span().end),
                    }))
                } else {
                    return Err(SmeltError::unsupported(
                        this.span(call.span.start, call.span.end),
                        "string prefix/suffix position argument must be numeric",
                    ));
                };
                let (start, end) = match op {
                    StringAffixOp::StartsWith => (position, None),
                    StringAffixOp::EndsWith => (None, position),
                };
                haystack = body.push_expr(Expr {
                    // A position clamps to `[0, length]`, as `substring` bounds do.
                    kind: ExprKind::StringSlice {
                        operand: haystack,
                        start,
                        end,
                        kind: smelt_hir::StringSliceKind::Substring,
                    },
                    ty: string_ty,
                    span: this.span(member.object.span().start, member.object.span().end),
                });
            }
            let needle_ty = Self::expr_ty(body, needle);
            if this.is_string_compatible_type(needle_ty) || this.type_contains_unknown(needle_ty)
            {
                needle = body.push_expr(Expr {
                    kind: ExprKind::TypeAssert { value: needle },
                    ty: string_ty,
                    span: this.span(needle_argument.span().start, needle_argument.span().end),
                });
            }
            if this.ctx.krate.types.get(Self::expr_ty(body, haystack)) != Some(&Type::String)
                || this.ctx.krate.types.get(Self::expr_ty(body, needle)) != Some(&Type::String)
            {
                return Err(SmeltError::unsupported(
                    this.span(call.span.start, call.span.end),
                    "string prefix/suffix methods require string receiver and argument",
                ));
            }
            let ty = this.ctx.krate.types.intern(Type::Bool);
            Ok(Some(body.push_expr(Expr {
                kind: ExprKind::StringAffix {
                    op,
                    haystack,
                    needle,
                },
                ty,
                span: this.span(call.span.start, call.span.end),
            })))
        })
    }

    /// Lower `string.search(pattern)` on a concrete string receiver.
    ///
    /// Not modeled before: the call fell through to a member read of `search`
    /// on the string and answered `undefined`, so `str.search(escapeRe) === -1`
    /// was never true and Hono's HTML escaper returned its input unescaped. The
    /// pattern is a `RegExp` or a string (compiled as a pattern at run time).
    fn string_regex_search_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let [pattern_argument] = call.arguments.as_slice() else {
            return Ok(None);
        };
        let haystack = self.expression(&member.object, body)?;
        if let Some(expr) = self.erased_pattern_call(
            smelt_hir::ErasedPatternMethod::Search,
            haystack,
            &member.object,
            pattern_argument,
            call.span,
            body,
        )? {
            return Ok(Some(expr));
        }
        if self.ctx.krate.types.get(Self::expr_ty(body, haystack)) != Some(&Type::String) {
            return Ok(None);
        }
        let needle = self.argument(pattern_argument, body)?;
        let needle_ty = Self::expr_ty(body, needle);
        let needle_is_pattern = self.ctx.krate.types.get(needle_ty) == Some(&Type::String)
            || self.stdlib_class_of_type(needle_ty) == Some(smelt_stdlib::StdlibClass::RegExp);
        if !needle_is_pattern {
            return Ok(None);
        }
        let ty = self.ctx.krate.types.intern(Type::Float);
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::StringSearch {
                op: StringSearchOp::Regex,
                haystack,
                needle,
                from_index: None,
            },
            ty,
            span: self.span(call.span.start, call.span.end),
        })))
    }

    /// Lower direct TypeScript string search methods.
    pub(in crate::lowering) fn string_search_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return Ok(None);
        };
        let op = match member.property.name.as_str() {
            "indexOf" => StringSearchOp::Find,
            "lastIndexOf" => StringSearchOp::RFind,
            "search" => return self.string_regex_search_call(call, member, body),
            _ => return Ok(None),
        };
        if !(1..=2).contains(&call.arguments.len()) {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "string search requires one needle and an optional fromIndex argument",
            ));
        }
        let haystack = self.present_builtin_receiver(&member.object, body)?;
        let Some(needle_argument) = call.arguments.first() else {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "string search requires one needle and an optional fromIndex argument",
            ));
        };
        let needle = self.argument(needle_argument, body)?;
        let from_index = if let Some(from_index_argument) = call.arguments.get(1) {
            let from_index = self.argument(from_index_argument, body)?;
            if !self.slice_index_type_is_number(Self::expr_ty(body, from_index)) {
                return Err(SmeltError::unsupported(
                    self.span(
                        from_index_argument.span().start,
                        from_index_argument.span().end,
                    ),
                    "string search fromIndex must be numeric",
                ));
            }
            Some(from_index)
        } else {
            None
        };
        if self.ctx.krate.types.get(Self::expr_ty(body, haystack)) != Some(&Type::String)
            || self.ctx.krate.types.get(Self::expr_ty(body, needle)) != Some(&Type::String)
        {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "string search methods require string receiver and argument",
            ));
        }
        let ty = self.ctx.krate.types.intern(Type::Float);
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::StringSearch {
                op,
                haystack,
                needle,
                from_index,
            },
            ty,
            span: self.span(call.span.start, call.span.end),
        })))
    }

    /// Lower `String.prototype.matchAll` to a match-record list surface.
    pub(in crate::lowering) fn string_match_all_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return Ok(None);
        };
        if member.property.name != "matchAll" {
            return Ok(None);
        }
        let [pattern_argument] = call.arguments.as_slice() else {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "string matchAll requires one RegExp argument",
            ));
        };
        let mut haystack = self.expression(&member.object, body)?;
        let haystack_ty = Self::expr_ty(body, haystack);
        if self.ctx.krate.types.get(haystack_ty) != Some(&Type::String) {
            // Coerce string-compatible surfaces (optional/defaulted params,
            // erased generics, unions with a string arm) to `String` like the
            // other string-method receivers do.
            if self.is_string_compatible_type(haystack_ty)
                || self.string_method_erased_receiver(haystack_ty)
            {
                let string_ty = self.ctx.krate.types.intern(Type::String);
                haystack = body.push_expr(Expr {
                    kind: ExprKind::TypeAssert { value: haystack },
                    ty: string_ty,
                    span: self.span(member.object.span().start, member.object.span().end),
                });
            } else {
                return Err(SmeltError::unsupported(
                    self.span(member.object.span().start, member.object.span().end),
                    "string matchAll requires a string receiver",
                ));
            }
        }
        let held = self.argument(pattern_argument, body)?;
        let regex = self.global_pattern(held, GlobalPatternMethod::MatchAll, body);
        // Each match is a concrete JavaScript match value (numbered groups,
        // `groups`, `index`, `input`). Typing the list element as the synthetic
        // match class lets consumer reads resolve to typed `SmeltMatch`
        // accessors instead of the erased `SmeltUnknown` boundary.
        let match_ty = self.match_result_type();
        let ty = self.ctx.krate.types.intern(Type::List(match_ty));
        let matches = body.push_expr(Expr {
            kind: ExprKind::RegexMatchAll { regex, haystack },
            ty,
            span: self.span(call.span.start, call.span.end),
        });
        Ok(Some(self.snapshot_iterator(matches, body)))
    }

    /// Lower direct TypeScript literal string replacement.
    pub(in crate::lowering) fn string_replace_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return Ok(None);
        };
        // `replace` substitutes the first match; `replaceAll` substitutes every
        // match. With a plain string search value both are literal substring
        // replacements (Rust `str::replacen`/`str::replace`); regex-pattern
        // forms are handled earlier by `regex_replace_call`.
        let op = match member.property.name.as_str() {
            "replace" => StringReplaceOp::First,
            "replaceAll" => StringReplaceOp::All,
            _ => return Ok(None),
        };
        if self.imported_utility_object(&member.object) {
            return Ok(None);
        }
        let [pattern_argument, replacement_argument] = call.arguments.as_slice() else {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "string replace requires exactly two string arguments",
            ));
        };
        let haystack = self.expression(&member.object, body)?;
        let held = self.argument(pattern_argument, body)?;
        let pattern = match op {
            StringReplaceOp::First => held,
            StringReplaceOp::All => {
                self.global_pattern(held, GlobalPatternMethod::ReplaceAll, body)
            }
        };
        let replacement = self.argument(replacement_argument, body)?;
        let haystack_ty = Self::expr_ty(body, haystack);
        let pattern_ty = Self::expr_ty(body, pattern);
        let replacement_ty = Self::expr_ty(body, replacement);
        if !(self.is_string_compatible_type(haystack_ty) || self.type_contains_unknown(haystack_ty))
            || !self.is_string_compatible_type(pattern_ty)
            || !self.is_string_compatible_type(replacement_ty)
        {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "string replace requires string-compatible receiver, pattern, and replacement",
            ));
        }
        let ty = self.ctx.krate.types.intern(Type::String);
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::StringReplace {
                op,
                haystack,
                pattern,
                replacement,
            },
            ty,
            span: self.span(call.span.start, call.span.end),
        })))
    }

    /// Lower direct TypeScript string repetition.
    pub(in crate::lowering) fn string_repeat_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return Ok(None);
        };
        if member.property.name != "repeat" {
            return Ok(None);
        }
        let [count_argument] = call.arguments.as_slice() else {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "string repeat requires exactly one number argument",
            ));
        };
        let span = self.span(call.span.start, call.span.end);
        let mut operand = self.expression(&member.object, body)?;
        let mut count = self.argument(count_argument, body)?;
        // Coerce a string-compatible receiver to `String` and a numeric-like
        // count to a JS number rather than requiring exact `String`/`Float`.
        let operand_ty = Self::expr_ty(body, operand);
        if self.ctx.krate.types.get(operand_ty) != Some(&Type::String)
            && self.is_string_compatible_type(operand_ty)
        {
            let string_ty = self.ctx.krate.types.intern(Type::String);
            operand = body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value: operand },
                ty: string_ty,
                span,
            });
        }
        let count_ty = Self::expr_ty(body, count);
        if self.ctx.krate.types.get(count_ty) != Some(&Type::Float)
            && (self.is_numeric_like_type(count_ty)
                || self.optional_numeric_surface(count_ty)
                || self.erased_or_union_surface(count_ty))
        {
            let float_ty = self.ctx.krate.types.intern(Type::Float);
            count = body.push_expr(Expr {
                kind: ExprKind::PrimitiveCast {
                    op: PrimitiveCastOp::ToJsNumber,
                    operand: count,
                },
                ty: float_ty,
                span,
            });
        }
        if self.ctx.krate.types.get(Self::expr_ty(body, operand)) != Some(&Type::String)
            || self.ctx.krate.types.get(Self::expr_ty(body, count)) != Some(&Type::Float)
        {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "string repeat requires a string receiver and number argument",
            ));
        }
        // A count JavaScript takes whatever the string is stays a plain
        // expression; any other may be the `RangeError`.
        let count_checked = !matches!(
            body.expr_at(count).map(|expr| &expr.kind),
            Some(ExprKind::Literal(Literal::Float(value))) if (0.0_f64..=MAX_UNCHECKED_REPEATS).contains(value)
        );
        let ty = self.ctx.krate.types.intern(Type::String);
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::StringRepeat {
                operand,
                count,
                count_checked,
            },
            ty,
            span: self.span(call.span.start, call.span.end),
        })))
    }

    /// Coerce a padding operand (receiver or pad string) to `Type::String`.
    ///
    /// `String.prototype.padStart`/`padEnd` receivers and pad arguments commonly
    /// arrive as `toString(...)` returns or erased/optional surfaces. A value
    /// already typed `String` is returned unchanged; a string-compatible surface
    /// is converted with a JS `ToString` cast so the runtime padding sees a
    /// concrete string.
    pub(in crate::lowering) fn coerce_pad_string_operand(
        &mut self,
        operand: smelt_hir::ExprId,
        span: Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let operand_ty = Self::expr_ty(body, operand);
        if self.ctx.krate.types.get(operand_ty) == Some(&Type::String) {
            return Ok(operand);
        }
        if self.is_string_compatible_type(operand_ty) {
            let string_ty = self.ctx.krate.types.intern(Type::String);
            return Ok(body.push_expr(Expr {
                kind: ExprKind::PrimitiveCast {
                    op: PrimitiveCastOp::ToString,
                    operand,
                },
                ty: string_ty,
                span,
            }));
        }
        Ok(operand)
    }

    /// Lower supported string padding calls into HIR string runtime calls.
    pub(in crate::lowering) fn string_pad_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return Ok(None);
        };
        let op = match member.property.name.as_str() {
            "padStart" => StringPadOp::Start,
            "padEnd" => StringPadOp::End,
            _ => return Ok(None),
        };
        if !(1..=3).contains(&call.arguments.len()) {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "string padding requires target length and optional string padding",
            ));
        }
        let (operand, target_argument, pad_argument) = if call.arguments.len() == 3 {
            let Some(operand_argument) = call.arguments.first() else {
                return Err(SmeltError::unsupported(
                    self.span(call.span.start, call.span.end),
                    "string padding requires a receiver argument",
                ));
            };
            let operand = self.argument(operand_argument, body)?;
            (operand, call.arguments.get(1), call.arguments.get(2))
        } else {
            (
                self.expression(&member.object, body)?,
                call.arguments.first(),
                call.arguments.get(1),
            )
        };
        let Some(target_argument) = target_argument else {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "string padding requires target length",
            ));
        };
        let target_len = self.argument(target_argument, body)?;
        let pad = if let Some(pad_argument) = pad_argument {
            self.argument(pad_argument, body)?
        } else {
            let ty = self.ctx.krate.types.intern(Type::String);
            body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::String(" ".to_owned())),
                ty,
                span: self.span(call.span.start, call.span.end),
            })
        };
        let span = self.span(call.span.start, call.span.end);
        // Coerce the receiver/pad to `String` and the target length to a number
        // when they arrive as string/numeric-compatible or erased surfaces
        // (e.g. `length = 0` numeric defaults, `toString(...)` returns), instead
        // of requiring exact `String`/`Float` types.
        let operand = self.coerce_pad_string_operand(operand, span, body)?;
        let pad = self.coerce_pad_string_operand(pad, span, body)?;
        let target_len = {
            let target_ty = Self::expr_ty(body, target_len);
            if self.ctx.krate.types.get(target_ty) == Some(&Type::Float) {
                target_len
            } else if self.is_numeric_like_type(target_ty)
                || self.optional_numeric_surface(target_ty)
                || self.erased_or_union_surface(target_ty)
            {
                let float_ty = self.ctx.krate.types.intern(Type::Float);
                body.push_expr(Expr {
                    kind: ExprKind::PrimitiveCast {
                        op: PrimitiveCastOp::ToJsNumber,
                        operand: target_len,
                    },
                    ty: float_ty,
                    span,
                })
            } else {
                return Err(SmeltError::unsupported(
                    span,
                    "string padding requires a string receiver, number target length, and string padding",
                ));
            }
        };
        if self.ctx.krate.types.get(Self::expr_ty(body, operand)) != Some(&Type::String)
            || self.ctx.krate.types.get(Self::expr_ty(body, pad)) != Some(&Type::String)
        {
            return Err(SmeltError::unsupported(
                span,
                "string padding requires a string receiver, number target length, and string padding",
            ));
        }
        let ty = self.ctx.krate.types.intern(Type::String);
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::StringPad {
                op,
                operand,
                target_len,
                pad,
            },
            ty,
            span: self.span(call.span.start, call.span.end),
        })))
    }

    /// Lower direct TypeScript `String.prototype.charAt`, `charCodeAt` and
    /// `codePointAt` (a number, or `undefined` past the end).
    pub(in crate::lowering) fn string_char_at_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return Ok(None);
        };
        let method = member.property.name.as_str();
        if !matches!(method, "charAt" | "charCodeAt" | "codePointAt") {
            return Ok(None);
        }
        let [index_argument] = call.arguments.as_slice() else {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "string charAt/charCodeAt requires exactly one number argument",
            ));
        };
        let span = self.span(call.span.start, call.span.end);
        let mut operand = self.expression(&member.object, body)?;
        let mut index = self.argument(index_argument, body)?;
        // Coerce a string-compatible receiver (e.g. `T extends string` generic)
        // to `String` and a numeric-like index to a JS number, instead of
        // requiring exact `String`/`Float` types.
        let operand_ty = Self::expr_ty(body, operand);
        if self.ctx.krate.types.get(operand_ty) != Some(&Type::String)
            && self.is_string_compatible_type(operand_ty)
        {
            let string_ty = self.ctx.krate.types.intern(Type::String);
            operand = body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value: operand },
                ty: string_ty,
                span,
            });
        }
        let index_ty = Self::expr_ty(body, index);
        if self.ctx.krate.types.get(index_ty) != Some(&Type::Float)
            && (self.is_numeric_like_type(index_ty)
                || self.optional_numeric_surface(index_ty)
                || self.erased_or_union_surface(index_ty))
        {
            let float_ty = self.ctx.krate.types.intern(Type::Float);
            index = body.push_expr(Expr {
                kind: ExprKind::PrimitiveCast {
                    op: PrimitiveCastOp::ToJsNumber,
                    operand: index,
                },
                ty: float_ty,
                span,
            });
        }
        if self.ctx.krate.types.get(Self::expr_ty(body, operand)) != Some(&Type::String)
            || self.ctx.krate.types.get(Self::expr_ty(body, index)) != Some(&Type::Float)
        {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "string charAt/charCodeAt requires a string receiver and number argument",
            ));
        }
        let (kind, ty) = match method {
            "charCodeAt" => (ExprKind::StringCharCodeAt { operand, index }, Type::Float),
            "codePointAt" => {
                let float_ty = self.ctx.krate.types.intern(Type::Float);
                (
                    ExprKind::StringCodePointAt { operand, index },
                    Type::Optional(float_ty, smelt_hir::Absence::Undefined),
                )
            }
            _ => (ExprKind::StringCharAt { operand, index }, Type::String),
        };
        let ty = self.ctx.krate.types.intern(ty);
        Ok(Some(body.push_expr(Expr {
            kind,
            ty,
            span: self.span(call.span.start, call.span.end),
        })))
    }

    /// Whether `name` is an import whose methods are library helpers taking the
    /// string or array as an argument (`path.join(a, b)`). A binding another
    /// module of the project declares is the receiver itself.
    fn imports_helper_object(&self, name: &str) -> bool {
        self.names_import_namespace(name)
            || (self.names_import_value(name) && self.imported_declaration(name).is_none())
    }

    /// Lower direct TypeScript `Array.prototype.join` for string arrays.
    pub(in crate::lowering) fn string_join_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return Ok(None);
        };
        if member.property.name != "join" {
            return Ok(None);
        }
        // `Class.join(..)` on a class that declares a static `join` is that
        // method, not `Array.prototype.join`.
        if self.static_member_is_class_static_method(member) {
            return Ok(None);
        }
        if let Expression::Identifier(object) = &member.object
            && self.imports_helper_object(object.name.as_str())
        {
            if call.arguments.is_empty() || call.arguments.len() > 2 {
                return Err(SmeltError::unsupported(
                    self.span(call.span.start, call.span.end),
                    "static array join requires array and optional string separator arguments",
                ));
            }
            let Some(items_argument) = call.arguments.first() else {
                return Err(SmeltError::unsupported(
                    self.span(call.span.start, call.span.end),
                    "static array join requires array and optional string separator arguments",
                ));
            };
            let items = self.argument(items_argument, body)?;
            let separator = call.arguments.get(1);
            return self.finish_string_join_call(call, items, separator, body);
        }
        let items = self.present_builtin_receiver(&member.object, body)?;
        let separator = match call.arguments.as_slice() {
            [] => None,
            [separator_argument] => Some(separator_argument),
            _ => {
                return Err(SmeltError::unsupported(
                    self.span(call.span.start, call.span.end),
                    "array join supports zero or one string separator argument",
                ));
            }
        };
        self.finish_string_join_call(call, items, separator, body)
    }

    /// Finish array join lowering after receiver-style or helper-style arguments are known.
    pub(in crate::lowering) fn finish_string_join_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        mut items: smelt_hir::ExprId,
        separator_argument: Option<&Argument<'_>>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let string_ty = self.ctx.krate.types.intern(Type::String);
        let receiver_ty = self.type_param_constraint_or_self(Self::expr_ty(body, items));
        // A tuple is an array: `[a, b, c].join(sep)` joins its elements in
        // order. They are read at their indices into a list; elements of one
        // type join as that type does, and mixed primitive elements are each
        // taken through `String(..)`, which is what `join` does with a
        // non-nullish value.
        if let Some(Type::Tuple(elements)) = self.ctx.krate.types.get(receiver_ty).cloned()
            && let Some(list) = self.tuple_as_join_list(items, &elements, call.span, body)
        {
            items = list;
        }
        let items_ty = self.type_param_constraint_or_self(Self::expr_ty(body, items));
        let items_ty = match self.ctx.krate.types.get(items_ty) {
            Some(Type::List(_)) => items_ty,
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Mapped(_)) => {
                // An already-erased receiver was recorded where it was decided.
                let item_ty = if self.ctx.krate.types.get(items_ty) == Some(&Type::Unknown) {
                    self.unknown_type(NotNewErasure::ErasedUpstream)
                } else {
                    self.erase(ErasureReason::UnfilledGeneric)
                };
                let list_ty = self.ctx.krate.types.intern(Type::List(item_ty));
                items = body.push_expr(Expr {
                    kind: ExprKind::TypeAssert { value: items },
                    ty: list_ty,
                    span: self.span(call.span.start, call.span.end),
                });
                list_ty
            }
            Some(Type::Union(members))
                if members.iter().any(|union_member| {
                    matches!(
                        self.ctx.krate.types.get(*union_member),
                        Some(
                            Type::List(_)
                                | Type::Unknown
                                | Type::TypeParam { .. }
                                | Type::Mapped(_)
                        )
                    )
                }) =>
            {
                let item_ty = self.erase(ErasureReason::ByName);
                let list_ty = self.ctx.krate.types.intern(Type::List(item_ty));
                items = body.push_expr(Expr {
                    kind: ExprKind::TypeAssert { value: items },
                    ty: list_ty,
                    span: self.span(call.span.start, call.span.end),
                });
                list_ty
            }
            _ => {
                return Err(SmeltError::unsupported(
                    self.span(call.span.start, call.span.end),
                    "array join requires an array receiver",
                ));
            }
        };
        let Some(Type::List(element_ty)) = self.ctx.krate.types.get(items_ty).cloned() else {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "array join requires an array receiver",
            ));
        };
        // Items of a class with a `toString` of its own join as the strings
        // it answers: `join` takes each non-nullish element through
        // `ToString`, which calls that method (as `${p}` and `String(p)` do).
        if matches!(
            self.ctx.krate.types.get(element_ty),
            Some(Type::Class { .. })
        ) && self.declares_to_string(element_ty)
        {
            items = self.list_items_to_string(items, element_ty, call.span, body);
        }
        let joined_ty = Self::expr_ty(body, items);
        let Some(Type::List(item_ty)) = self.ctx.krate.types.get(joined_ty) else {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "array join requires an array receiver",
            ));
        };
        if !self.array_join_item_type_supported(*item_ty) {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "array join currently requires primitive or unknown array items",
            ));
        }
        let separator = match separator_argument {
            None => body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::String(",".to_owned())),
                ty: string_ty,
                span: self.span(call.span.start, call.span.end),
            }),
            Some(separator_argument) => {
                let separator = self.argument(separator_argument, body)?;
                let separator_ty = Self::expr_ty(body, separator);
                if !self.is_string_compatible_type(separator_ty)
                    && !self.type_contains_unknown(separator_ty)
                    && !self.erased_or_union_surface(separator_ty)
                {
                    return Err(SmeltError::unsupported(
                        self.span(call.span.start, call.span.end),
                        "array join separator must be a string",
                    ));
                }
                separator
            }
        };
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::StringJoin { items, separator },
            ty: string_ty,
            span: self.span(call.span.start, call.span.end),
        })))
    }

    /// `items.map(item => item.toString())` over a list of class instances
    /// whose class declares a zero-argument `toString`: the list of the
    /// strings `ToString` gives its elements, typed as that method returns.
    pub(in crate::lowering) fn list_items_to_string(
        &mut self,
        items: smelt_hir::ExprId,
        item_ty: smelt_hir::TypeId,
        source_span: oxc::span::Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let span = self.span(source_span.start, source_span.end);
        let method = self.intern_source_name("toString");
        let string_ty = self.ctx.krate.types.intern(Type::String);
        let return_ty = self
            .resolve_method(item_ty, method, source_span)
            .map_or(string_ty, |(return_ty, _)| return_ty);
        let item_name = self.intern_synthesized_name("__smelt_item");
        let mut closure_body = Body::new(None, span);
        let item_local = closure_body.push_local(smelt_hir::LocalDecl {
            name: Some(item_name),
            ty: item_ty,
            mutable: false,
            span,
        });
        closure_body.params.push(item_local);
        let item = closure_body.push_expr(Expr {
            kind: ExprKind::Local(item_local),
            ty: item_ty,
            span,
        });
        let text = closure_body.push_expr(Expr {
            kind: ExprKind::Method {
                receiver: item,
                method,
                args: Vec::new(),
                type_args: smelt_hir::TypeArguments::SYNTHESIZED_USE,
            },
            ty: return_ty,
            span,
        });
        closure_body.push_stmt(smelt_hir::Stmt::Return(Some(text)));
        let body_id = self.ctx.krate.push_body(closure_body);
        let closure_ty = self
            .ctx
            .krate
            .types
            .intern(Type::Function(smelt_hir::FunctionType {
                params: vec![item_ty],
                rest: None,
                required_params: None,
                mutable_params: Vec::new(),
                return_ty,
                is_async: false,
                // MIR marks a closure whose body can throw (a throwing
                // `toString`), as it does for every lowered arrow.
                may_throw: false,
            }));
        let callback = body.push_expr(Expr {
            kind: ExprKind::Closure(smelt_hir::ClosureExpr {
                params: vec![smelt_hir::Param {
                    name: item_name,
                    local: item_local,
                    ty: item_ty,
                    span,
                }],
                rest: None,
                required_params: None,
                return_ty,
                captures: Vec::new(),
                body: body_id,
                name: None,
                length: None,
                function_item: None,
                this_binding: smelt_hir::ClosureThis::Own,
                span,
            }),
            ty: closure_ty,
            span,
        });
        let ty = self.ctx.krate.types.intern(Type::List(return_ty));
        body.push_expr(Expr {
            kind: ExprKind::ListCallback {
                op: smelt_hir::ListCallbackOp::Map,
                walk: smelt_hir::ListWalk::Method,
                list: items,
                callback,
            },
            ty,
            span,
        })
    }

    /// The elements of a tuple receiver as a list `join` can take, or `None`
    /// when an element type is not one `join` supports. See
    /// [`Self::finish_string_join_call`].
    fn tuple_as_join_list(
        &mut self,
        tuple: smelt_hir::ExprId,
        elements: &[smelt_hir::TypeId],
        source_span: oxc::span::Span,
        body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        let span = self.span(source_span.start, source_span.end);
        let first = *elements.first()?;
        let homogeneous = elements.iter().all(|element| *element == first);
        if homogeneous && !self.array_join_item_type_supported(first) {
            return None;
        }
        if !homogeneous
            && !elements.iter().all(|element| {
                matches!(
                    self.ctx.krate.types.get(*element),
                    Some(Type::Bool | Type::String | Type::Int | Type::Float)
                )
            })
        {
            return None;
        }
        let string_ty = self.ctx.krate.types.intern(Type::String);
        let int_ty = self.ctx.krate.types.intern(Type::Int);
        let item_ty = if homogeneous { first } else { string_ty };
        let items = elements
            .iter()
            .enumerate()
            .map(|(index, element)| {
                let index = body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::Int(i64::try_from(index).unwrap_or(i64::MAX))),
                    ty: int_ty,
                    span,
                });
                let read = body.push_expr(Expr {
                    kind: ExprKind::Index {
                        receiver: tuple,
                        index,
                    },
                    ty: *element,
                    span,
                });
                if homogeneous {
                    read
                } else {
                    body.push_expr(Expr {
                        kind: ExprKind::PrimitiveCast {
                            op: PrimitiveCastOp::ToString,
                            operand: read,
                        },
                        ty: string_ty,
                        span,
                    })
                }
            })
            .collect();
        let list_ty = self.ctx.krate.types.intern(Type::List(item_ty));
        Some(body.push_expr(Expr {
            kind: ExprKind::ListLit(items),
            ty: list_ty,
            span,
        }))
    }

    /// Return whether `Array.prototype.join` can stringify this lowered item type.
    pub(in crate::lowering) fn array_join_item_type_supported(
        &self,
        item_ty: smelt_hir::TypeId,
    ) -> bool {
        match self
            .ctx
            .krate
            .types
            .get(self.type_param_constraint_or_self(item_ty))
        {
            Some(
                Type::Bool
                | Type::String
                | Type::Int
                | Type::Float
                | Type::Unknown
                | Type::TypeParam { .. }
                | Type::Mapped(_),
            ) => true,
            Some(Type::Optional(item, _)) => self.array_join_item_type_supported(*item),
            // A `symbol` arm of a union (`PropertyKey[]`) joins like the
            // erased value it is; a list of nothing but symbols always throws
            // in JavaScript and stays rejected.
            Some(Type::Union(items)) => items.iter().copied().all(|item| {
                self.ctx.krate.types.get(item) == Some(&Type::Symbol)
                    || self.array_join_item_type_supported(item)
            }),
            // A nested array joins its own elements (`[[1, 2], [3]].join()` is
            // `1,2,3`); a tuple likewise.
            Some(Type::List(item)) => self.array_join_item_type_supported(*item),
            Some(Type::Tuple(items)) => items
                .iter()
                .all(|item| self.array_join_item_type_supported(*item)),
            // A set, a map and a plain record stringify as their tags. A class
            // instance does too unless its class has a `toString` of its own,
            // which the element rule does not call.
            Some(Type::Set(_) | Type::JsMap(_, _) | Type::Dict(_, _)) => true,
            Some(Type::Class { .. }) => !self.declares_to_string(item_ty),
            _ => false,
        }
    }

    /// Whether values of `ty` (a class, or a type parameter bounded by one)
    /// have a zero-argument `toString` method of their own or inherited, which
    /// JavaScript's `ToString` calls instead of answering `[object Object]`.
    pub(in crate::lowering) fn declares_to_string(&self, ty: smelt_hir::TypeId) -> bool {
        let ty = self.type_param_constraint_or_self(ty);
        let Some(Type::Class { name, .. }) = self.ctx.krate.types.get(ty) else {
            return false;
        };
        let mut class = Some(*name);
        for _ in 0_u32..64 {
            let Some(symbol) = class else {
                return false;
            };
            if self.class_symbol_declares_to_string(symbol) {
                return true;
            }
            class = self.class_symbol_base(symbol);
        }
        false
    }

    /// Whether `ty` is a source class that inherits `Error.prototype.toString`:
    /// its chain of source classes ends in a builtin error class (`Error`,
    /// `TypeError`, ...) and none of them declares its own `toString`.
    pub(in crate::lowering) fn inherits_error_to_string(&self, ty: smelt_hir::TypeId) -> bool {
        let Some(Type::Class { name, .. }) = self.ctx.krate.types.get(ty) else {
            return false;
        };
        let mut class = *name;
        for _ in 0_u32..64 {
            if self.class_symbol_declares_to_string(class) {
                return false;
            }
            let Some(base) = self.class_symbol_base(class) else {
                return false;
            };
            let is_source_class =
                self.classes.base_of_symbol(base).is_some() || self.class_by_symbol(base).is_some();
            if !is_source_class {
                return self
                    .ctx
                    .krate
                    .symbols
                    .get(base)
                    .is_some_and(super::super::decls::super_call::is_error_like_base);
            }
            class = base;
        }
        false
    }

    /// Whether the class `symbol` itself declares a zero-argument `toString`
    /// method: in this module's class registry while the module is being
    /// lowered, or among the methods of the class item another module lowered.
    fn class_symbol_declares_to_string(&self, symbol: smelt_hir::Symbol) -> bool {
        let is_to_string =
            |name: smelt_hir::Symbol| self.ctx.krate.symbols.source(name) == Some("toString");
        if let Some(spelling) = self.ctx.krate.symbols.source(symbol)
            && let Some(methods) = self.classes.methods(spelling)
            && methods
                .iter()
                .any(|method| is_to_string(method.name) && method.params.is_empty())
        {
            return true;
        }
        self.ctx.krate.items.iter().any(|item| match item {
            smelt_hir::Item::Class(class) if class.name == symbol => {
                class.methods.iter().any(|method| {
                    matches!(
                        usize::try_from(method.0).ok().and_then(|index| self.ctx.krate.items.get(index)),
                        Some(smelt_hir::Item::Function(function))
                            if is_to_string(function.name) && function.params.is_empty()
                    )
                })
            }
            _ => false,
        })
    }

    /// The base class of the class `symbol`, from this module's registry or
    /// the class item.
    fn class_symbol_base(&self, symbol: smelt_hir::Symbol) -> Option<smelt_hir::Symbol> {
        if let Some((base, _)) = self.classes.base_of_symbol(symbol) {
            return Some(*base);
        }
        self.ctx.krate.items.iter().find_map(|item| match item {
            smelt_hir::Item::Class(class) if class.name == symbol => class.base,
            _ => None,
        })
    }

    /// Lower direct TypeScript string containment.
    pub(in crate::lowering) fn string_contains_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return Ok(None);
        };
        if member.property.name != "includes" {
            return Ok(None);
        }
        // `ns.includes(collection, value, fromIndex?)` on a utility *namespace*
        // object (a `import * as _` star import or a registered object namespace)
        // is the lodash/es-toolkit free-function `includes`, whose second
        // argument is the searched value, not a numeric start position. It is not
        // `String.prototype.includes(needle, position?)`, so defer to the generic
        // namespace member-call path instead of coercing the value argument into a
        // position and rejecting a non-numeric one.
        if self.imported_utility_object(&member.object) {
            return Ok(None);
        }
        // JavaScript `String.prototype.includes(needle, position?)` takes the
        // needle plus an optional numeric start position handled by the emitter.
        if !(1..=2).contains(&call.arguments.len()) {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "string includes requires a needle and an optional position argument",
            ));
        }
        let mut haystack = self.present_builtin_receiver(&member.object, body)?;
        let Some(needle_argument) = call.arguments.first() else {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "string includes requires a needle and an optional position argument",
            ));
        };
        let mut needle = self.argument(needle_argument, body)?;
        let string_ty = self.ctx.krate.types.intern(Type::String);
        let haystack_ty = Self::expr_ty(body, haystack);
        if self.list_surface_type(haystack_ty).is_some() {
            return Ok(None);
        }
        // An ERASED receiver the checker narrowed to an array is not a string:
        // `typeof o === 'string' ? .. : typeof o === 'function' ? .. :
        // o.includes(x)` over an untyped parameter (Hono's CORS `origin`). The
        // call is left to the runtime `includes`, which dispatches on the
        // value; asserting it to `String` searched `"[object Object]"`.
        // The same holds for any erased receiver the checker types as something
        // that cannot be a string (ts-pattern's `P.string` pattern object), and
        // for a receiver whose own type declares `includes`.
        let (start, end) = (member.object.span().start, member.object.span().end);
        let method = self.intern_source_name("includes");
        if (self.type_contains_unknown(haystack_ty)
            && (self.checker_types_as_array(start, end)
                || self.checker_types_as_non_string(start, end)))
            || self.receiver_owns_member(haystack_ty, method)
        {
            return Ok(None);
        }
        // A union of concrete members with a string arm (`string | fn` after a
        // `typeof path === 'string'` guard Smelt's erased locals do not
        // re-type) is also asserted down to `String`.
        if self.ctx.krate.types.get(haystack_ty) != Some(&Type::String)
            && (self.type_contains_unknown(haystack_ty)
                || self.erased_or_union_surface(haystack_ty)
                || self.is_string_compatible_type(haystack_ty))
        {
            haystack = body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value: haystack },
                ty: string_ty,
                span: self.span(member.object.span().start, member.object.span().end),
            });
        }
        let needle_ty = Self::expr_ty(body, needle);
        // A needle typed by a parameter bounded by `string` (`substr extends
        // string`) is a string, as the haystack's rule above already says.
        if self.ctx.krate.types.get(needle_ty) != Some(&Type::String)
            && (self.type_contains_unknown(needle_ty)
                || self.erased_or_union_surface(needle_ty)
                || self.is_string_compatible_type(needle_ty))
        {
            needle = body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value: needle },
                ty: string_ty,
                span: self.span(needle_argument.span().start, needle_argument.span().end),
            });
        }
        let coerced_haystack_ty = Self::expr_ty(body, haystack);
        let coerced_needle_ty = Self::expr_ty(body, needle);
        if self.ctx.krate.types.get(coerced_haystack_ty) != Some(&Type::String)
            || self.ctx.krate.types.get(coerced_needle_ty) != Some(&Type::String)
        {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "string includes requires string receiver and argument",
            ));
        }
        let from_index = if let Some(position_argument) = call.arguments.get(1) {
            let position = self.argument(position_argument, body)?;
            if !self.slice_index_type_is_number(Self::expr_ty(body, position)) {
                return Err(SmeltError::unsupported(
                    self.span(position_argument.span().start, position_argument.span().end),
                    "string includes position must be numeric",
                ));
            }
            Some(position)
        } else {
            None
        };
        let ty = self.ctx.krate.types.intern(Type::Bool);
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::StringContains {
                haystack,
                needle,
                from_index,
            },
            ty,
            span: self.span(call.span.start, call.span.end),
        })))
    }

    /// Lower `String.fromCharCode(...codes)` / `String.fromCodePoint(...points)`.
    ///
    /// Each argument is taken through `ToNumber` first, as the spec does, so an
    /// erased argument such as a typed-array element read still yields its
    /// number. The codes written as arguments become one
    /// [`ExprKind::StringFromCodes`], which needs no list; a spread list is
    /// converted as a whole. A call that mixes the two is the texts of its runs,
    /// joined in order.
    pub(in crate::lowering) fn string_from_codes_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return Ok(None);
        };
        let (kind, op) = match member.property.name.as_str() {
            "fromCharCode" => (TextCodeKind::CodeUnit, PrimitiveCastOp::FromCharCodes),
            "fromCodePoint" => (TextCodeKind::CodePoint, PrimitiveCastOp::FromCodePoints),
            _ => return Ok(None),
        };
        let span = self.span(call.span.start, call.span.end);
        let string_ty = self.ctx.krate.types.intern(Type::String);
        let mut text = None;
        let mut join = |target: &mut Body, run: ExprKind| {
            let part = target.push_expr(Expr {
                kind: run,
                ty: string_ty,
                span,
            });
            let joined = text.map_or(part, |before| {
                target.push_expr(Expr {
                    kind: ExprKind::BinOp {
                        op: BinOp::Add,
                        lhs: before,
                        rhs: part,
                    },
                    ty: string_ty,
                    span,
                })
            });
            text = Some(joined);
        };
        let mut codes = Vec::new();
        for argument in &call.arguments {
            if let Argument::SpreadElement(spread) = argument {
                if !codes.is_empty() {
                    let codes = std::mem::take(&mut codes);
                    join(body, ExprKind::StringFromCodes { kind, codes });
                }
                let operand = self.spread_code_list(spread, body)?;
                join(body, ExprKind::PrimitiveCast { op, operand });
            } else {
                codes.push(self.code_argument(argument, span, body)?);
            }
        }
        if !codes.is_empty() || call.arguments.is_empty() {
            join(body, ExprKind::StringFromCodes { kind, codes });
        }
        Ok(text)
    }

    /// One written argument of a `String.fromCharCode` call, as a number.
    fn code_argument(
        &mut self,
        argument: &Argument<'_>,
        span: Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let value = self.argument(argument, body)?;
        if matches!(
            self.ctx.krate.types.get(Self::expr_ty(body, value)),
            Some(Type::Float)
        ) {
            return Ok(value);
        }
        let float_ty = self.ctx.krate.types.intern(Type::Float);
        Ok(body.push_expr(Expr {
            kind: ExprKind::PrimitiveCast {
                op: PrimitiveCastOp::ToJsNumber,
                operand: value,
            },
            ty: float_ty,
            span,
        }))
    }

    /// The code list a spread argument of `String.fromCharCode` hands over: a
    /// list or a typed array (`...new Uint8Array(signature)`, how base64
    /// encoders turn bytes into a binary string). An erased operand is read as a
    /// number list, as `[...x]` reads it. The operand is lowered once and always
    /// used, so its effects run exactly once.
    fn spread_code_list(
        &mut self,
        spread: &oxc::ast::ast::SpreadElement<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(spread.span.start, spread.span.end);
        let operand = self.spread_argument_value(spread, body)?;
        let operand_ty = Self::expr_ty(body, operand);
        let float_ty = self.ctx.krate.types.intern(Type::Float);
        let codes_ty = self.ctx.krate.types.intern(Type::List(float_ty));
        if operand_ty == codes_ty
            || self.is_modeled_class(operand_ty, smelt_stdlib::StdlibClass::TypedArray)
        {
            return Ok(operand);
        }
        if matches!(
            self.ctx.krate.types.get(operand_ty),
            Some(
                Type::Unknown
                    | Type::Union(_)
                    | Type::TypeParam { .. }
                    | Type::Mapped(_)
                    | Type::List(_)
            )
        ) {
            return Ok(body.push_expr(Expr {
                kind: ExprKind::UnknownCast {
                    value: operand,
                    target: codes_ty,
                },
                ty: codes_ty,
                span,
            }));
        }
        Err(SmeltError::unsupported(
            span,
            "`String.fromCharCode(...x)` spreads a list of codes or a typed array",
        ))
    }

    /// Lower supported string split calls into HIR string runtime calls.
    pub(in crate::lowering) fn string_split_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return Ok(None);
        };
        if member.property.name != "split" {
            return Ok(None);
        }
        if let Expression::Identifier(object) = &member.object
            && self.imports_helper_object(object.name.as_str())
        {
            if call.arguments.len() < 2 || call.arguments.len() > 3 {
                return Err(SmeltError::unsupported(
                    self.span(call.span.start, call.span.end),
                    "static string split requires value, separator, and optional limit arguments",
                ));
            }
            let Some(haystack_argument) = call.arguments.first() else {
                return Err(SmeltError::unsupported(
                    self.span(call.span.start, call.span.end),
                    "static string split requires value, separator, and optional limit arguments",
                ));
            };
            let Some(separator_argument) = call.arguments.get(1) else {
                return Err(SmeltError::unsupported(
                    self.span(call.span.start, call.span.end),
                    "static string split requires value, separator, and optional limit arguments",
                ));
            };
            let haystack = self.argument(haystack_argument, body)?;
            let separator = self.argument(separator_argument, body)?;
            let limit = call
                .arguments
                .get(2)
                .map(|argument| self.argument(argument, body))
                .transpose()?;
            return self.finish_string_split_call(call, haystack, separator, limit, body);
        }
        if call.arguments.is_empty() || call.arguments.len() > 2 {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "string split requires a separator and optional limit argument",
            ));
        }
        let haystack = self.expression(&member.object, body)?;
        let Some(separator_argument) = call.arguments.first() else {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "string split requires a separator argument",
            ));
        };
        let separator = self.argument(separator_argument, body)?;
        let limit = call
            .arguments
            .get(1)
            .map(|argument| self.argument(argument, body))
            .transpose()?;
        self.finish_string_split_call(call, haystack, separator, limit, body)
    }

    /// Finish string split lowering after the receiver-style or helper-style arguments are known.
    pub(in crate::lowering) fn finish_string_split_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        haystack: smelt_hir::ExprId,
        separator: smelt_hir::ExprId,
        limit: Option<smelt_hir::ExprId>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let separator = self.present_union_operand(separator, body);
        let haystack_ty = Self::expr_ty(body, haystack);
        let separator_ty = Self::expr_ty(body, separator);
        if !(self.is_string_compatible_type(haystack_ty)
            || self.type_contains_unknown(haystack_ty)
            || self.erased_or_union_surface(haystack_ty))
            || !self.string_split_separator_type_is_supported(separator_ty)
        {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "string split requires string receiver and separator",
            ));
        }
        if let Some(limit) = limit {
            let limit_ty = Self::expr_ty(body, limit);
            if !self.string_split_limit_type_is_supported(limit_ty) {
                return Err(SmeltError::unsupported(
                    self.span(call.span.start, call.span.end),
                    "string split limit must be numeric or undefined",
                ));
            }
        }
        let string_ty = self.ctx.krate.types.intern(Type::String);
        let ty = self.ctx.krate.types.intern(Type::List(string_ty));
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::StringSplit {
                haystack,
                separator,
                limit,
            },
            ty,
            span: self.span(call.span.start, call.span.end),
        })))
    }

    /// Return whether a type can act as a JavaScript string split separator.
    pub(in crate::lowering) fn string_split_separator_type_is_supported(
        &self,
        ty: smelt_hir::TypeId,
    ) -> bool {
        match self
            .ctx
            .krate
            .types
            .get(self.type_param_constraint_or_self(ty))
        {
            Some(Type::String | Type::Unknown | Type::TypeParam { .. } | Type::Mapped(_)) => true,
            Some(Type::Class { name, .. }) => {
                self.stdlib_class_of_symbol(*name) == Some(smelt_stdlib::StdlibClass::RegExp)
            }
            Some(Type::Optional(item, _)) => self.string_split_separator_type_is_supported(*item),
            Some(Type::Union(items)) => items
                .iter()
                .copied()
                .any(|item| self.string_split_separator_type_is_supported(item)),
            _ => false,
        }
    }

    /// Return whether a type can act as a JavaScript string split limit.
    pub(in crate::lowering) fn string_split_limit_type_is_supported(
        &self,
        ty: smelt_hir::TypeId,
    ) -> bool {
        match self
            .ctx
            .krate
            .types
            .get(self.type_param_constraint_or_self(ty))
        {
            Some(
                Type::Int
                | Type::Float
                | Type::None(_)
                | Type::Unknown
                | Type::TypeParam { .. }
                | Type::Mapped(_),
            ) => true,
            Some(Type::Optional(item, _)) => self.string_split_limit_type_is_supported(*item),
            Some(Type::Union(items)) => items
                .iter()
                .copied()
                .any(|item| self.string_split_limit_type_is_supported(item)),
            _ => false,
        }
    }
}
