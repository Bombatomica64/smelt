//! Array literals: element types, contextual hints and spreads.

use crate::lowering::body_arena::BodyArena;
use crate::lowering::erasure::NotNewErasure;
use crate::lowering::js_text::js_str_literal;
use crate::lowering::{
    ArrayExpressionElement, Body, Expr, ExprKind, Literal, ModuleBuilder, SetProjectionOp,
    SmeltError, Type,
};
use oxc::ast::ast::SpreadElement;
use oxc::span::GetSpan;
use smelt_hir::ErasureReason;

/// One lowered element of a spread-containing array literal.
///
/// `array_expression_with_spread` lowers all elements before assembling the
/// `ListLit`/`ListConcat` chain so the literal's item type can be unified from
/// the lowered piece types.
pub(in crate::lowering) enum SpreadPiece {
    /// A `...operand` spread with its lowered operand and source span.
    Spread(smelt_hir::ExprId, oxc::span::Span),
    /// A plain element expression.
    Item(smelt_hir::ExprId),
}

impl ModuleBuilder<'_> {
    /// Lower an array element.
    pub(in crate::lowering) fn array_element(
        &mut self,
        element: &ArrayExpressionElement<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        match element {
            ArrayExpressionElement::NumericLiteral(lit) => {
                let ty = self.ctx.krate.types.intern(Type::Float);
                Ok(body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::Float(lit.value)),
                    ty,
                    span: self.span(lit.span.start, lit.span.end),
                }))
            }
            ArrayExpressionElement::BigIntLiteral(lit) => {
                self.bigint_literal_expression(lit.value.as_str(), lit.span, body)
            }
            ArrayExpressionElement::StringLiteral(lit) => {
                let ty = self.ctx.krate.types.intern(Type::String);
                Ok(body.push_expr(Expr {
                    kind: ExprKind::Literal(js_str_literal(lit.value)),
                    ty,
                    span: self.span(lit.span.start, lit.span.end),
                }))
            }
            ArrayExpressionElement::BooleanLiteral(lit) => {
                let ty = self.ctx.krate.types.intern(Type::Bool);
                Ok(body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::Bool(lit.value)),
                    ty,
                    span: self.span(lit.span.start, lit.span.end),
                }))
            }
            ArrayExpressionElement::NullLiteral(lit) => {
                let ty = self.ctx.krate.types.intern(Type::NULL);
                Ok(body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::None),
                    ty,
                    span: self.span(lit.span.start, lit.span.end),
                }))
            }
            ArrayExpressionElement::Identifier(ident) => self.identifier_expression(
                ident.name.as_str(),
                ident.span.start,
                ident.span.end,
                body,
            ),
            ArrayExpressionElement::BinaryExpression(binary) => {
                self.binary_expression(binary, body, None)
            }
            ArrayExpressionElement::LogicalExpression(logical) => {
                self.logical_expression(logical, body)
            }
            ArrayExpressionElement::ConditionalExpression(conditional) => {
                self.conditional_expression(conditional, body, None)
            }
            ArrayExpressionElement::UnaryExpression(unary) => self.unary_expression(unary, body),
            ArrayExpressionElement::TSAsExpression(as_expr) => {
                let asserted = self.type_assertion_expression(
                    &as_expr.expression,
                    &as_expr.type_annotation,
                    as_expr.span,
                    None,
                    body,
                )?;
                // An `unknown` value is converted where the list takes it, and
                // `null as any` is the `null` it is.
                let erased =
                    self.ctx.krate.types.get(Self::expr_ty(body, asserted)) == Some(&Type::Unknown);
                Ok(match body.expr_at(asserted).map(|expr| &expr.kind) {
                    Some(&ExprKind::UnknownCast { value, .. }) => value,
                    Some(&ExprKind::TypeAssert { value }) if erased => value,
                    _ => asserted,
                })
            }
            ArrayExpressionElement::TSSatisfiesExpression(satisfies) => {
                self.expression(&satisfies.expression, body)
            }
            ArrayExpressionElement::ArrayExpression(array) => {
                self.array_expression(array, body, None)
            }
            ArrayExpressionElement::ObjectExpression(object) => {
                self.object_expression(object, body, None)
            }
            ArrayExpressionElement::RegExpLiteral(literal) => {
                let string_ty = self.ctx.krate.types.intern(Type::String);
                let pattern = body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::String(
                        Self::regex_literal_pattern_text_without_flags(literal),
                    )),
                    ty: string_ty,
                    span: self.span(literal.span.start, literal.span.end),
                });
                let flags = body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::String(literal.regex.flags.to_string())),
                    ty: string_ty,
                    span: self.span(literal.span.start, literal.span.end),
                });
                Ok(body.push_expr(Expr {
                    kind: ExprKind::New {
                        class: self.intern_type_name("RegExp"),
                        args: vec![pattern, flags],
                        type_args: smelt_hir::TypeArguments::SYNTHESIZED_USE,
                    },
                    ty: self.regexp_type(),
                    span: self.span(literal.span.start, literal.span.end),
                }))
            }
            ArrayExpressionElement::TemplateLiteral(template) => {
                self.template_literal_expression(template, body)
            }
            ArrayExpressionElement::CallExpression(call) => self.call_expression(call, body),
            ArrayExpressionElement::NewExpression(new_expr) => {
                self.new_expression_with_hint(new_expr, body, None)
            }
            ArrayExpressionElement::ComputedMemberExpression(member) => {
                self.computed_member_value(member, None, body)
            }
            ArrayExpressionElement::StaticMemberExpression(member) => {
                self.static_member(member, body)
            }
            ArrayExpressionElement::ArrowFunctionExpression(arrow) => {
                self.arrow_function_expression(arrow, body)
            }
            // `ArrayExpressionElement` inherits every `Expression` variant, so any
            // element we do not special-case above (function expressions, `this`,
            // class expressions, etc.) is lowered through the shared expression
            // path. `as_expression` returns `Some` for exactly the inherited
            // variants; only `SpreadElement`/`Elision` fall through to the error.
            other => {
                if let Some(expression) = other.as_expression() {
                    return self.expression(expression, body);
                }
                Err(SmeltError::unsupported(
                    self.span(element.span().start, element.span().end),
                    format!("array element kind is not lowered yet: {element:?}"),
                ))
            }
        }
    }

    /// The type an array literal is lowered at in a slot of type `type_hint`.
    ///
    /// A literal is never absent, so an optional slot types it as its present
    /// type does. One whose present type is erased, or is a list of erased
    /// items, says nothing of the items, which keep their own types: the hint
    /// stays the optional one.
    fn array_literal_hint(
        &mut self,
        type_hint: Option<smelt_hir::TypeId>,
    ) -> Option<smelt_hir::TypeId> {
        let hint = type_hint?;
        let present = smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, hint).0;
        let arm = self.array_literal_union_arm_hint(present);
        if present == hint {
            return arm;
        }
        let arm = arm?;
        let said = match self.ctx.krate.types.get(arm) {
            Some(Type::List(item)) => *item,
            _ => arm,
        };
        Some(if self.is_erased_hint(said) { hint } else { arm })
    }

    /// Whether `ty` is the erased carrier, or a type parameter it stands for.
    fn is_erased_hint(&self, ty: smelt_hir::TypeId) -> bool {
        matches!(
            self.ctx.krate.types.get(ty),
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Mapped(_))
        )
    }

    /// Project a UNION hint to the arm an array literal can be lowered at.
    ///
    /// Answers any other hint unchanged.
    /// A union contributes an arm only when exactly ONE of its members is a
    /// list or a tuple: with two candidate arms (`string[] | number[]`) the
    /// literal's own elements are the better evidence, which is what the
    /// no-hint path already uses. Arms are counted through a union that is
    /// itself an arm, which a computed type may have (`[res] = pair` over a union
    /// of tuples): a candidate it hides is a candidate.
    fn array_literal_union_arm_hint(
        &mut self,
        hint: smelt_hir::TypeId,
    ) -> Option<smelt_hir::TypeId> {
        if !matches!(self.ctx.krate.types.get(hint), Some(Type::Union(_))) {
            return Some(hint);
        }
        let items = self.flatten_union_member_types(hint);
        // A union with an ERASED arm (`unknown[] | unknown`) renders as the
        // erased carrier, so its arms are not distinguishable in Rust and
        // contextual typing at one of them buys nothing: the literal is erased
        // either way, and the erased spelling is the one that round-trips.
        if items.iter().any(|item| self.is_erased_hint(*item)) {
            return Some(hint);
        }
        let mut arms = items.into_iter().filter(|item| {
            matches!(
                self.ctx.krate.types.get(*item),
                Some(Type::List(_) | Type::Tuple(_))
            )
        });
        let arm = arms.next()?;
        if arms.next().is_some() {
            return Some(hint);
        }
        Some(arm)
    }

    /// The element types of the list arms of a union hint, when it has several
    /// (`A[] | B[]`), and otherwise nothing.
    fn list_arm_elements(&self, hint: Option<smelt_hir::TypeId>) -> Vec<smelt_hir::TypeId> {
        let Some(Type::Union(arms)) = hint.and_then(|hint| self.ctx.krate.types.get(hint)) else {
            return Vec::new();
        };
        let elements = arms
            .iter()
            .filter_map(|arm| match self.ctx.krate.types.get(*arm) {
                Some(Type::List(element)) => Some(*element),
                _ => None,
            })
            .collect::<Vec<_>>();
        if elements.len() > 1 {
            elements
        } else {
            Vec::new()
        }
    }

    /// Lower an array expression.
    pub(in crate::lowering) fn array_expression(
        &mut self,
        array: &oxc::ast::ast::ArrayExpression<'_>,
        body: &mut Body,
        type_hint: Option<smelt_hir::TypeId>,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        if array
            .elements
            .iter()
            .any(|element| matches!(element, ArrayExpressionElement::SpreadElement(_)))
        {
            return self.array_expression_with_spread(array, body, type_hint);
        }
        // A UNION hint contextually types the literal at the arm that can hold
        // it. `firstPair(slot: number | [string, number][])` called with
        // `[['a', 1]]` used to lower the literal with no hint at all — the
        // union is neither a list nor a tuple — so its elements erased and the
        // argument became `SmeltList<SmeltUnknown>`, while the SAME literal
        // bound to a typed local first was injected as the union's arm. The arm
        // is the honest hint, and the existing union injection at the call
        // boundary then wraps the concretely typed value.
        let type_hint = self.array_literal_hint(type_hint);
        // An EMPTY literal in a record slot (`map.get(c) || []` where the map
        // holds `Record<number, string>`): TypeScript accepts it because an
        // array is an object of index properties, and the empty one has none,
        // so the value the slot holds is the empty record it is typed as. Its
        // index reads (`cache[i]`, absent) and writes (`cache[i] = v`) are the
        // record's. The literal used to keep its list ABI under the record
        // type and did not compile (`vec![]` where a `SmeltRecord` was due).
        if array.elements.is_empty()
            && let Some(hint) = type_hint
            && matches!(self.ctx.krate.types.get(hint), Some(Type::Dict(..)))
        {
            return Ok(body.push_expr(Expr {
                kind: ExprKind::DictLit(Vec::new()),
                ty: hint,
                span: self.span(array.span.start, array.span.end),
            }));
        }
        let mut items = Vec::new();
        let tuple_hints = type_hint.and_then(|hint| match self.ctx.krate.types.get(hint) {
            Some(Type::Tuple(tuple_items)) => Some(tuple_items.clone()),
            _ => None,
        });
        // A `List(item)` hint contextually types every element at `item` (e.g.
        // `[[1, 'a'], [2, 'b']]` hinted `SmeltList<(f64, String)>` lowers each
        // inner literal as the `(f64, String)` tuple). Only the homogeneous list
        // element type is propagated; the per-index tuple path above still wins
        // when the hint is itself a tuple. A slot that can also be absent
        // (`items?: Item[]`) says the same of the elements.
        let list_element_hint = type_hint.and_then(|hint| {
            let (list, ..) = smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, hint);
            match self.ctx.krate.types.get(list) {
                Some(Type::List(item)) => Some(*item),
                _ => None,
            }
        });
        // Several list arms (`A[] | B[]`): TypeScript types each element
        // against the union of their elements, and the literal is a value of
        // the arm that holds what the elements turned out to be, chosen once
        // they are lowered (below). Only a literal element reads that hint: any
        // other element has its own type.
        let arm_elements = self.list_arm_elements(type_hint);
        // A union Smelt cannot name says nothing of the element, which then has
        // its own type.
        let arm_element_hint = (!arm_elements.is_empty())
            .then(|| self.union_of_member_types(&arm_elements))
            .filter(|hint| self.hint_preserves_argument_shape(*hint));
        for (index, element) in array.elements.iter().enumerate() {
            if matches!(element, ArrayExpressionElement::SpreadElement(_)) {
                return Err(SmeltError::unsupported(
                    self.span(element.span().start, element.span().end),
                    "array spread elements are not lowered",
                ));
            }
            let element_hint = tuple_hints
                .as_ref()
                .and_then(|hints| hints.get(index).copied())
                .or(list_element_hint)
                .or_else(|| {
                    arm_element_hint.filter(|_| {
                        matches!(
                            element,
                            ArrayExpressionElement::ObjectExpression(_)
                                | ArrayExpressionElement::ArrayExpression(_)
                        )
                    })
                });
            // Arity guard: a tuple hint applied to an inner array literal whose
            // element count differs (a ragged expected value such as
            // `cartesianProduct`'s rows) would force a wrong tuple shape, so drop
            // the hint and let the element infer its own type instead.
            let element_hint = self.array_element_hint_matches_arity(element, element_hint, body);
            let item = if let ArrayExpressionElement::Elision(elision) = element {
                // A HOLE in an array literal (`[1, , 2]`) reads as `undefined`,
                // never as `null`: the index is absent, and every absent
                // property read in JavaScript answers `undefined`. Lowering it
                // to `null` made `[1, , 2]` and `[1, null, 2]` indistinguishable
                // and `[...new Set([1, , 2])]` produce `null` where JavaScript
                // produces `undefined`.
                let ty = element_hint.unwrap_or_else(|| {
                    self.erase_with(ErasureReason::DynamicOperator, "array hole")
                });
                body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::Undefined),
                    ty,
                    span: self.span(elision.span.start, elision.span.end),
                })
            } else {
                let item = self.array_element_with_hint(element, body, element_hint)?;
                // Without a declared element type the list holds what TypeScript
                // infers, the type the element was asserted to have.
                let slot = element_hint.unwrap_or_else(|| Self::expr_ty(body, item));
                let item = self.present_at_slot(item, Some(slot), body);
                self.missing_at_slot(item, element_hint, body)?
            };
            items.push(item);
        }
        // A list of calls that answer claims holds what was answered: nothing in it says
        // more.
        if type_hint.is_none()
            && array
                .elements
                .iter()
                .all(|element| matches!(element, ArrayExpressionElement::CallExpression(_)))
            && let Some(answers) = items
                .iter()
                .map(|item| self.claimed_answer(*item, body))
                .collect::<Option<Vec<_>>>()
        {
            items = answers;
        }
        let type_hint = arm_elements
            .iter()
            .find(|element| {
                !items.is_empty()
                    && items
                        .iter()
                        .all(|item| Self::expr_ty(body, *item) == **element)
            })
            .map(|element| self.ctx.krate.types.intern(Type::List(*element)))
            .or(type_hint);
        // Adopt the whole-literal hint unless it can never hold an array value.
        // A `Function` hint (e.g. a data-last overload's `Fn(...) -> ...` type
        // flowing in as a contextual hint from a deep-equality matcher) must not
        // be stamped onto the array literal, which would emit a
        // `let tmp: Rc<dyn Fn(...)> = vec![...]` mismatch (E0308). Erased
        // (`Unknown`), union, and `never`-assertion hints legitimately type array
        // literals, so only function-shaped hints are rejected; then fall back to
        // the inferred list type as if no hint was given.
        let array_compatible_hint = type_hint
            .filter(|hint| !matches!(self.ctx.krate.types.get(*hint), Some(Type::Function(_))));
        let ty = if let Some(hint) = array_compatible_hint {
            // A hint that still mentions a type parameter (a generic callee's
            // `T[]`) takes its open positions from the elements; see
            // `lowering::open_array_hint`.
            self.fill_open_array_hint(hint, &items, body)
        } else if !items.is_empty() {
            // Elements with no common type take the union TypeScript proved.
            let item_ty = self
                .checker_mixed_array_item_type(array.span, &items, body)
                .unwrap_or_else(|| self.array_literal_item_type(&items, body));
            // The checker does not say that a lookup may find nothing
            // (`[counts[key], 5]`), and the list then holds `undefined`.
            let item_ty = if items
                .iter()
                .any(|item| self.record_read_may_miss(body, *item))
            {
                smelt_hir::type_normalize::admit_undefined(&mut self.ctx.krate.types, item_ty)
            } else {
                item_ty
            };
            self.ctx.krate.types.intern(Type::List(item_ty))
        } else {
            let item_ty = self.erase_with(ErasureReason::MissingAnnotation, "empty array literal");
            self.ctx.krate.types.intern(Type::List(item_ty))
        };
        if self.array_literal_needs_never_value(ty, items.len()) {
            return Err(SmeltError::unsupported(
                self.span(array.span.start, array.span.end),
                "array or tuple literal cannot construct a never value",
            ));
        }
        Ok(body.push_expr(Expr {
            kind: if matches!(self.ctx.krate.types.get(ty), Some(Type::Tuple(_))) {
                ExprKind::TupleLit(items)
            } else {
                ExprKind::ListLit(items)
            },
            ty,
            span: self.span(array.span.start, array.span.end),
        }))
    }

    /// Infer one item type for an array literal, preserving nullability when needed.
    pub(in crate::lowering) fn array_literal_item_type(
        &mut self,
        items: &[smelt_hir::ExprId],
        body: &Body,
    ) -> smelt_hir::TypeId {
        let item_tys = items
            .iter()
            .map(|item| Self::expr_ty(body, *item))
            .collect::<Vec<_>>();
        let Some(first_ty) = item_tys.first().copied() else {
            return self.erase_with(ErasureReason::MissingAnnotation, "empty array literal");
        };
        let shared = item_tys.iter().try_fold(first_ty, |shared, item_ty| {
            if shared == *item_ty {
                Some(shared)
            } else {
                self.record_holding_both(shared, *item_ty)
            }
        });
        if let Some(shared) = shared {
            return shared;
        }
        // One present type and absent values (`[2, null]`, `[2, undefined]`,
        // `[null, undefined]`): the optional of the present type with a layer
        // per absent value the elements hold, as the annotation
        // `(number | null | undefined)[]` lowers.
        let mut present = item_tys.iter().copied().filter(|item_ty| {
            !self
                .ctx
                .krate
                .types
                .get(*item_ty)
                .is_some_and(Type::is_bare_absent)
        });
        let first_present = present.next();
        if present.all(|item_ty| Some(item_ty) == first_present) {
            return self.union_of_member_types(&item_tys);
        }
        self.erase_with(ErasureReason::DynamicOperator, "mixed array literal")
    }

    /// Drop a tuple element hint whose arity does not match an inner array
    /// literal.
    ///
    /// A `List(Tuple(..))` hint propagates the tuple type to every element, but
    /// a deep-equality expected value can be ragged (e.g. `cartesianProduct`'s
    /// rows, or `zip`'s trailing `[3, undefined]`). Forcing a fixed-arity tuple
    /// onto a differently-sized literal would misshape it, so the hint is only
    /// kept when the literal's element count matches the tuple arity. Non-array
    /// elements and non-tuple hints are returned unchanged.
    fn array_element_hint_matches_arity(
        &self,
        element: &ArrayExpressionElement<'_>,
        element_hint: Option<smelt_hir::TypeId>,
        _body: &Body,
    ) -> Option<smelt_hir::TypeId> {
        let hint = element_hint?;
        let Some(Type::Tuple(tuple_items)) = self.ctx.krate.types.get(hint) else {
            return element_hint;
        };
        let ArrayExpressionElement::ArrayExpression(inner) = element else {
            return element_hint;
        };
        if inner
            .elements
            .iter()
            .any(|element| matches!(element, ArrayExpressionElement::SpreadElement(_)))
        {
            return None;
        }
        if inner.elements.len() == tuple_items.len() {
            element_hint
        } else {
            None
        }
    }

    /// Lower an array literal element with contextual type information.
    pub(in crate::lowering) fn array_element_with_hint(
        &mut self,
        element: &ArrayExpressionElement<'_>,
        body: &mut Body,
        type_hint: Option<smelt_hir::TypeId>,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let value = match element {
            ArrayExpressionElement::ArrayExpression(array) => {
                self.array_expression(array, body, type_hint)?
            }
            ArrayExpressionElement::ObjectExpression(object) => {
                self.object_expression(object, body, type_hint)?
            }
            // `[new Some(1)]` into an `Option<number | string>[]` constructs each
            // instance at the element type's, as a declaration's slot would.
            ArrayExpressionElement::NewExpression(new_expr) => {
                self.new_expression_with_hint(new_expr, body, type_hint)?
            }
            // `[Object.freeze({ .. })]`: see `object_integrity_call_with_hint`.
            ArrayExpressionElement::CallExpression(call) => {
                match self.object_integrity_call_with_hint(call, type_hint, body)? {
                    Some(object) => object,
                    None => self.array_element(element, body)?,
                }
            }
            _ => self.array_element(element, body)?,
        };
        let value = self.protocol_value_at_slot(value, type_hint, body)?;
        let value = self.value_at_slot(value, type_hint, body);
        self.class_at_object_slot(value, type_hint, body);
        Ok(value)
    }

    /// Lower an array literal that contains one or more spread elements.
    pub(in crate::lowering) fn array_expression_with_spread(
        &mut self,
        array: &oxc::ast::ast::ArrayExpression<'_>,
        body: &mut Body,
        type_hint: Option<smelt_hir::TypeId>,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        if type_hint.is_none()
            && let [ArrayExpressionElement::SpreadElement(spread)] = array.elements.as_slice()
        {
            let spread_value = self.expression(&spread.argument, body)?;
            let spread_value = self.narrowed_receiver(spread_value, body);
            // A CONCRETE typed-array view decodes its own elements. Asked here,
            // where the operand has just been lowered, because the erased
            // iterable path below would read them back out of a marker record
            // as `unknown` — an erasure with the answer already in hand.
            let element_span = self.span(spread.span.start, spread.span.end);
            if let Some(elements) = self.typed_array_spread_list(spread_value, element_span, body) {
                return Ok(elements);
            }
            // A regex match spreads its numbered groups; the view is already
            // the list `[...m]` builds, typed rather than erased.
            let spread_value = self
                .match_array_view(spread_value, element_span, body)
                .unwrap_or(spread_value);
            // An object spreads through its `[Symbol.iterator]()`.
            let spread_value = self.iterated_value(spread_value, element_span, body)?;
            let spread_value = self.map_spread_entries(spread_value, element_span, body);
            if let Some(elements) = self.tuple_spread_list(spread_value, element_span, body) {
                return Ok(elements);
            }
            let value_ty = self.type_param_constraint_or_self(Self::expr_ty(body, spread_value));
            let item_ty = match self.ctx.krate.types.get(value_ty) {
                Some(Type::List(item_ty) | Type::Set(item_ty)) => *item_ty,
                Some(Type::String) => self.ctx.krate.types.intern(Type::String),
                Some(Type::Generator {
                    is_async: false,
                    yield_ty,
                    ..
                }) => *yield_ty,
                // not a new erasure: the spread operand is already erased
                Some(Type::Unknown) | None => self.unknown_type(NotNewErasure::ErasedUpstream),
                Some(
                    Type::TypeParam { .. }
                    | Type::Mapped(_)
                    | Type::Class { .. }
                    | Type::Optional(..)
                    | Type::Union(_),
                ) => self.union_iterated_item(value_ty).unwrap_or_else(|| {
                    self.erase_with(ErasureReason::DynamicOperator, "array spread")
                }),
                _ => {
                    return Err(SmeltError::unsupported(
                        self.span(spread.span.start, spread.span.end),
                        "array spread operands must be arrays or sets",
                    ));
                }
            };
            let list_ty = self.ctx.krate.types.intern(Type::List(item_ty));
            return self.list_expr_from_spread_value(spread_value, list_ty, spread.span, body);
        }
        // Two-phase lowering: first lower every element/spread operand in
        // source order (preserving evaluation order and side effects), then
        // unify their item types, and finally assemble the `ListLit`/
        // `ListConcat` chain with the unified list type. Lowering before type
        // assembly lets homogeneous literals such as `[...typedArrays,
        // 'DataView']` keep their concrete item type instead of erasing to
        // `List<Unknown>` and mismatching against the typed spread operand.
        // An element that is a literal takes the type of its slot, as it does
        // in a list without a spread.
        let slot = type_hint
            .and_then(|hint| self.array_literal_hint(Some(hint)))
            .and_then(|hint| match self.ctx.krate.types.get(hint) {
                Some(Type::List(item)) => Some(*item),
                _ => None,
            })
            .filter(|item| !self.type_param_is_out_of_scope(*item));
        let mut pieces = Vec::new();
        for element in &array.elements {
            match element {
                ArrayExpressionElement::SpreadElement(spread) => {
                    let spread_value = self.spread_operand(spread, body)?;
                    pieces.push(SpreadPiece::Spread(spread_value, spread.span));
                }
                ArrayExpressionElement::Elision(_) => {
                    return Err(SmeltError::unsupported(
                        self.span(element.span().start, element.span().end),
                        "array elisions are not lowered",
                    ));
                }
                _ => {
                    let value = self.array_element_with_hint(element, body, slot)?;
                    pieces.push(SpreadPiece::Item(value));
                }
            }
        }
        self.list_from_spread_pieces(&pieces, type_hint, array.span, body)
    }

    /// Lower the operand of `...operand` to the value its elements are read
    /// from: an object to its `[Symbol.iterator]()`, a `Map` to its entries, a
    /// typed-array view or a regex match to its elements.
    pub(in crate::lowering) fn spread_operand(
        &mut self,
        spread: &SpreadElement<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let operand = self.expression(&spread.argument, body)?;
        let operand = self.narrowed_receiver(operand, body);
        // A view spread among other elements (`[...view, 0]`) converts to its
        // elements here, before the pieces are unified, so the list stays
        // numeric.
        let span = self.span(spread.span.start, spread.span.end);
        let iterated = self.iterated_value(operand, span, body)?;
        let value = self.map_spread_entries(iterated, span, body);
        Ok(self
            .typed_array_spread_list(value, span, body)
            .or_else(|| self.match_array_view(value, span, body))
            .or_else(|| self.tuple_spread_list(value, span, body))
            .unwrap_or(value))
    }

    /// The elements of a spread tuple (`[...METHODS, "all"]` of a
    /// `readonly ["get", "post"]`) as a list of their own.
    fn tuple_spread_list(
        &mut self,
        value: smelt_hir::ExprId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        let elements = self.tuple_value_elements(value, span, body)?;
        let types: Vec<_> = elements
            .iter()
            .map(|element| Self::expr_ty(body, *element))
            .collect();
        let item_ty = self.tuple_items_element_type(&types);
        let ty = self.ctx.krate.types.intern(Type::List(item_ty));
        Some(body.push_expr(Expr {
            kind: ExprKind::ListLit(elements),
            ty,
            span,
        }))
    }

    /// Lower `...items` as an argument of a call: a `Set`, a `Map`, a string or a
    /// synchronous iterator (`f(...xs.values())`) as the list of what it yields,
    /// which is what the callee receives, and any other operand as it is.
    pub(in crate::lowering) fn spread_argument_value(
        &mut self,
        spread: &SpreadElement<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let value = self.expression(&spread.argument, body)?;
        let value = self.narrowed_receiver(value, body);
        self.iterated_argument_value(value, spread.span, body)
    }

    /// [`Self::spread_argument_value`] for an already lowered `value`.
    pub(in crate::lowering) fn iterated_argument_value(
        &mut self,
        value: smelt_hir::ExprId,
        span: oxc::span::Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let value = Self::arguments_elements(value, body);
        let value = self.map_spread_entries(value, self.span(span.start, span.end), body);
        if !matches!(
            self.ctx.krate.types.get(Self::expr_ty(body, value)),
            Some(
                Type::Set(_)
                    | Type::String
                    | Type::Generator {
                        is_async: false,
                        ..
                    }
            )
        ) {
            return Ok(value);
        }
        let item_ty = self.array_spread_item_type(&[(value, true)], body, None);
        let list_ty = self.ctx.krate.types.intern(Type::List(item_ty));
        self.list_expr_from_spread_value(value, list_ty, span, body)
    }

    /// Whether `value` reads a local that holds a list at a narrower type.
    fn narrows_a_list(&self, value: smelt_hir::ExprId, body: &Body) -> bool {
        match body.expr_at(value).map(|expr| &expr.kind) {
            Some(ExprKind::UnknownCast { value, .. } | ExprKind::TypeAssert { value }) => {
                self.narrows_a_list(*value, body)
            }
            Some(ExprKind::Local(local)) => {
                let types = &self.ctx.krate.types;
                let held =
                    smelt_hir::type_normalize::peel_optional(types, Self::local_ty(body, *local));
                matches!(types.get(held.0), Some(Type::List(_)))
            }
            _ => false,
        }
    }

    /// `value` as the list `[...value]` builds, where a `Set`, a `Map`, a
    /// string or an `Iterable<T>` is handed to a slot declared
    /// `Iterable<T> | readonly T[]`, which holds a list. `None` for any other
    /// value or slot.
    ///
    /// Only for a slot at its declared type: `path = "a"`, where `path` has been
    /// narrowed to an array, stores the string. And only for a value that is no
    /// list already: a list `isString(list)` has narrowed is still the list.
    pub(in crate::lowering) fn iterated_list_at_slot(
        &mut self,
        value: smelt_hir::ExprId,
        slot: Option<smelt_hir::TypeId>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let types = &self.ctx.krate.types;
        let slot = slot.map(|slot| smelt_hir::type_normalize::peel_optional(types, slot).0);
        if !matches!(slot.and_then(|slot| types.get(slot)), Some(Type::List(_))) {
            return Ok(None);
        }
        let span = Self::body_expr_span(body, value);
        let iterator = self.iterable_thunk_call(value, span, body);
        if iterator.is_none()
            && (!matches!(
                self.ctx.krate.types.get(Self::expr_ty(body, value)),
                Some(Type::Set(_) | Type::JsMap(..) | Type::String)
            ) || self.narrows_a_list(value, body))
        {
            return Ok(None);
        }
        let value = self.map_spread_entries(iterator.unwrap_or(value), span, body);
        let item_ty = self.array_spread_item_type(&[(value, true)], body, None);
        let list_ty = self.ctx.krate.types.intern(Type::List(item_ty));
        self.list_expr_from_spread_value(
            value,
            list_ty,
            oxc::span::Span::new(span.start, span.end),
            body,
        )
        .map(Some)
    }

    /// Lower `...items` in a call that adds elements to a list of `list_ty`
    /// (`push`, `unshift`, `splice`): a list of any element type as it is, any
    /// other iterable as the list of its elements.
    pub(in crate::lowering) fn spread_list_argument(
        &mut self,
        spread: &SpreadElement<'_>,
        list_ty: smelt_hir::TypeId,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let value = self.spread_operand(spread, body)?;
        match self.ctx.krate.types.get(Self::expr_ty(body, value)) {
            Some(Type::List(_)) => Ok(value),
            Some(Type::Set(_) | Type::String | Type::Generator { .. }) => {
                let item_ty = self.array_spread_item_type(&[(value, true)], body, None);
                let own_list_ty = self.ctx.krate.types.intern(Type::List(item_ty));
                self.list_expr_from_spread_value(value, own_list_ty, spread.span, body)
            }
            _ => Ok(body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value },
                ty: list_ty,
                span: self.span(spread.span.start, spread.span.end),
            })),
        }
    }

    /// The list `[a, ...xs, b]` builds from its lowered pieces, in order: the
    /// pieces' item types unified (or the hint's), consecutive items packed
    /// into one `ListLit`, and the runs joined by `ListConcat`.
    pub(in crate::lowering) fn list_from_spread_pieces(
        &mut self,
        pieces: &[SpreadPiece],
        type_hint: Option<smelt_hir::TypeId>,
        span: oxc::span::Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let piece_exprs: Vec<(smelt_hir::ExprId, bool)> = pieces
            .iter()
            .map(|piece| match piece {
                SpreadPiece::Spread(value, _) => (*value, true),
                SpreadPiece::Item(value) => (*value, false),
            })
            .collect();
        let item_ty = self.array_spread_item_type(&piece_exprs, body, type_hint);
        let list_ty = self.ctx.krate.types.intern(Type::List(item_ty));
        let mut packed = None;
        let mut current_items = Vec::new();
        let joined_span = self.span(span.start, span.end);
        let mut append = |target: &mut Body, right: smelt_hir::ExprId| {
            packed = Some(packed.map_or(right, |left| {
                target.push_expr(Expr {
                    kind: ExprKind::ListConcat { left, right },
                    ty: list_ty,
                    span: joined_span,
                })
            }));
        };
        for (position, piece) in pieces.iter().enumerate() {
            let later = pieces.get(position.saturating_add(1)..).unwrap_or_default();
            match piece {
                SpreadPiece::Spread(spread_value, spread_span) => {
                    if !current_items.is_empty() {
                        let right = body.push_expr(Expr {
                            kind: ExprKind::ListLit(std::mem::take(&mut current_items)),
                            ty: list_ty,
                            span: self.span(span.start, span.end),
                        });
                        append(body, right);
                    }
                    // Joined to others, a list needs no copy of its own, unless
                    // what is evaluated after it could change it first.
                    let is_joined_as_it_is = pieces.len() > 1
                        && Self::expr_ty(body, *spread_value) == list_ty
                        && later.iter().all(|next| {
                            let (SpreadPiece::Spread(value, _) | SpreadPiece::Item(value)) = next;
                            Self::reads_a_bound_value(body, *value)
                        });
                    let right = if is_joined_as_it_is {
                        *spread_value
                    } else {
                        self.list_expr_from_spread_value(
                            *spread_value,
                            list_ty,
                            *spread_span,
                            body,
                        )?
                    };
                    append(body, right);
                }
                SpreadPiece::Item(item) => current_items.push(*item),
            }
        }
        if !current_items.is_empty() {
            let right = body.push_expr(Expr {
                kind: ExprKind::ListLit(current_items),
                ty: list_ty,
                span: self.span(span.start, span.end),
            });
            append(body, right);
        }
        packed.ok_or_else(|| {
            SmeltError::unsupported(
                self.span(span.start, span.end),
                "array spread literal requires at least one element",
            )
        })
    }

    /// The record among two types of list items when the other is a dictionary
    /// of its properties: one object type in two representations
    /// (`[...points, ...drawn]`), which the record's list holds as the objects
    /// they are.
    fn record_holding_both(
        &mut self,
        left: smelt_hir::TypeId,
        right: smelt_hir::TypeId,
    ) -> Option<smelt_hir::TypeId> {
        [(left, right), (right, left)]
            .into_iter()
            .find_map(|(record, dictionary)| {
                (matches!(self.ctx.krate.types.get(dictionary), Some(Type::Dict(..)))
                    && self.uniform_dictionary(record) == Some(dictionary))
                .then_some(record)
            })
    }

    /// Infer the list item type for an array spread literal from its lowered
    /// pieces.
    ///
    /// A `List` item type from the contextual hint wins. Otherwise every
    /// lowered piece contributes one candidate item type — a spread operand
    /// contributes its unwrapped `List`/`Set` item type (or `String` for
    /// string spreads), a plain element contributes its own expression type —
    /// and the literal keeps the single unified candidate when they all
    /// agree. Mixed or erased candidates fall back to `Unknown`, matching the
    /// previous blanket behavior for genuinely heterogeneous literals.
    ///
    /// A contextual hint that is a callee's *own* uninstantiated type parameter
    /// is not a hint at all — `T` in `total<T>(items: readonly T[], …)` names
    /// nothing at the call site, and adopting it types the literal `List<T>`
    /// where `T` is out of scope. Nothing downstream can relate that to the
    /// pieces' real types, so the pieces win instead.
    pub(in crate::lowering) fn array_spread_item_type(
        &mut self,
        pieces: &[(smelt_hir::ExprId, bool)],
        body: &Body,
        type_hint: Option<smelt_hir::TypeId>,
    ) -> smelt_hir::TypeId {
        if let Some(hint) = type_hint
            && let Some(Type::List(item_ty)) = self.ctx.krate.types.get(hint)
            && !self.type_param_is_out_of_scope(*item_ty)
        {
            return *item_ty;
        }
        // Used only to compare candidates against the erased type.
        let unknown = self.unknown_type(NotNewErasure::Comparison);
        let mut unified: Option<smelt_hir::TypeId> = None;
        for &(value, is_spread) in pieces {
            let candidate = if is_spread {
                let value_ty = self.type_param_constraint_or_self(Self::expr_ty(body, value));
                match self.ctx.krate.types.get(value_ty) {
                    Some(Type::List(item_ty) | Type::Set(item_ty)) => *item_ty,
                    Some(Type::String) => self.ctx.krate.types.intern(Type::String),
                    Some(Type::Generator {
                        is_async: false,
                        yield_ty,
                        ..
                    }) => *yield_ty,
                    // not a new erasure: the spread operand is already erased
                    Some(Type::Unknown) => unknown,
                    _ => self.union_iterated_item(value_ty).unwrap_or_else(|| {
                        self.erase_with(ErasureReason::DynamicOperator, "array spread")
                    }),
                }
            } else {
                Self::expr_ty(body, value)
            };
            match unified {
                None => unified = Some(candidate),
                Some(existing) if existing == candidate => {}
                Some(existing)
                    if let Some(record) = self.record_holding_both(existing, candidate) =>
                {
                    unified = Some(record);
                }
                // not a new erasure: one piece is already erased
                Some(existing) if existing == unknown || candidate == unknown => return unknown,
                Some(_) => {
                    return self
                        .erase_with(ErasureReason::DynamicOperator, "mixed array spread items");
                }
            }
        }
        unified.unwrap_or_else(|| self.erase_with(ErasureReason::MissingAnnotation, "empty array"))
    }

    /// Whether `ty` is a list of erased items.
    fn is_untyped_list(&self, ty: smelt_hir::TypeId) -> bool {
        matches!(self.ctx.krate.types.get(ty), Some(Type::List(item))
            if self.ctx.krate.types.get(*item) == Some(&Type::Unknown))
    }

    /// The one type of item iterating a value of the union `ty` gives, whichever
    /// member it holds (`Set<T> | T[]`, `Map<K, V> | [K, V][]`). An array that
    /// is always empty (`never[]`) gives none and does not count. `None` for
    /// any other type, or when the members' items differ.
    pub(in crate::lowering) fn union_iterated_item(
        &mut self,
        ty: smelt_hir::TypeId,
    ) -> Option<smelt_hir::TypeId> {
        let Some(Type::Union(members)) = self.ctx.krate.types.get(ty).cloned() else {
            return None;
        };
        let mut common = None;
        for member in members {
            let item = match self.member_item(member)? {
                item if self.ctx.krate.types.get(item) == Some(&Type::Never) => continue,
                item => item,
            };
            if common.replace(item).is_some_and(|known| known != item) {
                return None;
            }
        }
        common
    }

    /// The type of item iterating an array, a set, a map or a string of type
    /// `member` gives. `None` for any other type.
    fn member_item(&mut self, member: smelt_hir::TypeId) -> Option<smelt_hir::TypeId> {
        match self.ctx.krate.types.get(member).cloned()? {
            Type::List(item) | Type::Set(item) => Some(item),
            Type::JsMap(key, value) => {
                Some(self.ctx.krate.types.intern(Type::Tuple(vec![key, value])))
            }
            Type::String => Some(member),
            _ => None,
        }
    }

    /// A `Map` spread operand as the iterator its `[Symbol.iterator]()` returns,
    /// which is `entries()`: `[...map]` is the `[key, value]` pairs in
    /// insertion order, typed `[K, V][]` like `[...map.entries()]`. A `Headers`, a
    /// `FormData` and a `URLSearchParams` are their entries too. Any other operand is
    /// returned unchanged.
    fn map_spread_entries(
        &mut self,
        value: smelt_hir::ExprId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let Some(Type::JsMap(key_ty, value_ty)) = self
            .ctx
            .krate
            .types
            .get(Self::expr_ty(body, value))
            .cloned()
        else {
            return self
                .host_collection_entries(value, span, body)
                .unwrap_or(value);
        };
        let entry_ty = self
            .ctx
            .krate
            .types
            .intern(Type::Tuple(vec![key_ty, value_ty]));
        let ty = self.collection_iterator_type(entry_ty);
        body.push_expr(Expr {
            kind: ExprKind::CollectionIterator {
                op: smelt_hir::DictProjectionOp::Entries,
                set: false,
                checked: false,
                collection: value,
            },
            ty,
            span,
        })
    }

    /// Convert an iterable spread operand into the list value required by list concatenation.
    pub(in crate::lowering) fn list_expr_from_spread_value(
        &mut self,
        value: smelt_hir::ExprId,
        list_ty: smelt_hir::TypeId,
        span: oxc::span::Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        // The operand's *own* declared type, BEFORE resolving a type parameter to
        // its constraint. An erased operand (`Type::TypeParam`/`Type::Unknown`)
        // whose constraint happens to be a list (e.g. Remeda's
        // `T extends IterableContainer = readonly unknown[]`) would otherwise hit
        // the `Type::List` arm below and be returned UNCHANGED — an alias that keeps
        // the erased type. That alias defeats typed list operations: a later
        // `[...items].sort(cmp)` stays dynamic and the sort result is discarded.
        let raw_value_ty = Self::expr_ty(body, value);
        let value_ty = self.type_param_constraint_or_self(raw_value_ty);
        // A set, a generator or a string is listed at its own item type; a list
        // of a wider one (`[...ids, ...names]`) converts each item.
        let own_item = match self.ctx.krate.types.get(value_ty).cloned() {
            Some(
                Type::Set(item)
                | Type::Generator {
                    is_async: false,
                    yield_ty: item,
                    ..
                },
            ) => Some(item),
            // The characters reach an untyped list without a list of their own.
            Some(Type::String) if !self.is_untyped_list(list_ty) => Some(value_ty),
            _ => None,
        };
        if let Some(item) = own_item {
            let own_ty = self.ctx.krate.types.intern(Type::List(item));
            if own_ty != list_ty {
                let own = self.list_expr_from_spread_value(value, own_ty, span, body)?;
                return self.list_expr_from_spread_value(own, list_ty, span, body);
            }
        }
        match self.ctx.krate.types.get(value_ty).cloned() {
            // A spread of an erased operand with a list constraint: construct a
            // FRESH `List`-typed value instead of returning the erased alias, so the
            // binding (`const ret = [...items]`) is a real `Vec` and downstream
            // typed list methods (e.g. in-place `sort`) fire. Reuse the verified
            // fresh-list idiom `ListConcat(value, [])`, which the multi-spread path
            // also uses; its emitter materializes a fresh `Vec` for erased operands.
            // A `[...list]` spread is a NEW array in JS, never an alias of its
            // source. Build it via the verified fresh-list idiom
            // `ListConcat(value, [])` (also used by the multi-spread path): it
            // coerces element types, materializes a fresh `Vec` for an erased
            // operand, and (via the empty-concat `fresh_copy`) mints a fresh
            // reference id for a concrete list — so the result never `===` source.
            Some(Type::List(_)) => {
                let empty = body.push_expr(Expr {
                    kind: ExprKind::ListLit(Vec::new()),
                    ty: list_ty,
                    span: self.span(span.start, span.end),
                });
                Ok(body.push_expr(Expr {
                    kind: ExprKind::ListConcat {
                        left: value,
                        right: empty,
                    },
                    ty: list_ty,
                    span: self.span(span.start, span.end),
                }))
            }
            Some(Type::Set(_)) => Ok(body.push_expr(Expr {
                kind: ExprKind::SetProjection {
                    op: SetProjectionOp::Values,
                    set: value,
                },
                ty: list_ty,
                span: self.span(span.start, span.end),
            })),
            Some(Type::Generator {
                is_async: false, ..
            }) => Ok(self.generator_items_expr(
                value,
                list_ty,
                self.span(span.start, span.end),
                body,
            )),
            Some(Type::String) => Ok(body.push_expr(Expr {
                kind: ExprKind::StringChars { haystack: value },
                ty: list_ty,
                span: self.span(span.start, span.end),
            })),
            // An erased (or not statically list-shaped) operand is read as a
            // list, then copied by the same fresh-list idiom: `[...erased]` is
            // a NEW array, never the operand's own. The assertion alone was an
            // alias, so `[...C.items].push(x)` wrote into `C.items`.
            Some(
                Type::Unknown
                | Type::TypeParam { .. }
                | Type::Mapped(_)
                | Type::Class { .. }
                | Type::Optional(..)
                | Type::Union(_),
            )
            | None => Ok(body.push_expr(Expr {
                kind: ExprKind::ListCopy { list: value },
                ty: list_ty,
                span: self.span(span.start, span.end),
            })),
            _ => Err(SmeltError::unsupported(
                self.span(span.start, span.end),
                "array spread operands must be arrays or sets",
            )),
        }
    }
}
