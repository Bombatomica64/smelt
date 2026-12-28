//! Building arrays through the global: `Array.from`, `new Array(..)` and `Array(..)`.

use crate::lowering::body_arena::BodyArena;
use crate::lowering::erasure::NotNewErasure;
use crate::lowering::js_text::js_str_text;
use crate::lowering::{
    Argument, Body, DictProjectionOp, Expr, ExprKind, Expression, ListCallbackOp, ModuleBuilder,
    ObjectPropertyKind, PrimitiveCastOp, PropertyKey, SetProjectionOp, SmeltError, Span, Type,
};
use oxc::span::GetSpan;
use smelt_hir::{ErasureReason, ListProjectionOp};
use std::borrow::Cow;

impl ModuleBuilder<'_> {
    /// Lower static `Array.from({ length }, mapper)` calls into indexed list construction.
    pub(in crate::lowering) fn array_from_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return Ok(None);
        };
        if !matches!(&member.object, Expression::Identifier(object) if self.names_host(object.name.as_str(), "Array"))
            || member.property.name != "from"
        {
            return Ok(None);
        }
        let (source_arg, mapper_arg) = match call.arguments.as_slice() {
            [source_arg] => (source_arg, None),
            [source_arg, mapper_arg] => (source_arg, Some(mapper_arg)),
            _ => {
                return Err(SmeltError::unsupported(
                    self.span(call.span.start, call.span.end),
                    "Array.from currently requires an array-like source and optional mapper callback",
                ));
            }
        };
        // `{ length: n }` alone is the indexed construction below.
        let written = match source_arg {
            Argument::ObjectExpression(object) => {
                (object.properties.len() != 1 || !Self::writes_a_length(object)).then_some(object)
            }
            _ => None,
        };
        if written.is_some() || !matches!(source_arg, Argument::ObjectExpression(_)) {
            let source = match written {
                Some(object)
                    if Self::writes_a_length(object)
                        && !self.declares_well_known_symbol_member(object) =>
                {
                    self.array_like_literal(object, None, body)?
                }
                _ => self.argument(source_arg, body)?,
            };
            let span = self.span(call.span.start, call.span.end);
            // An object is read through its `[Symbol.iterator]()`: a
            // generator, or a hand-written iterator driven as one.
            let source = self.iterated_value(source, span, body)?;
            let source_ty = self.type_param_constraint_or_self(Self::expr_ty(body, source));
            // `Array.from(view)` is the view's elements, decoded by the family
            // rather than read back out of an erased record. Asked before
            // `array_from_elements`, whose class fallback erases.
            let elements = self
                .typed_array_spread_list(source, span, body)
                .unwrap_or_else(|| {
                    if self.iterates_by_type(source_ty) {
                        let mapped = mapper_arg.is_some();
                        self.array_from_elements(source, source_ty, mapped, span, body)
                    } else {
                        self.array_like_items(source, span, body)
                    }
                });
            let Some(mapper_arg) = mapper_arg else {
                return Ok(Some(elements));
            };
            return self
                .array_from_mapped(elements, mapper_arg, span, body)
                .map(Some);
        }
        let mut length = self.array_from_length_argument(source_arg, body)?;
        let length_ty = Self::expr_ty(body, length);
        if !matches!(
            self.ctx.krate.types.get(length_ty),
            Some(Type::Int | Type::Float)
        ) {
            // Accept numeric-like, optional-numeric, and erased length surfaces
            // (e.g. `{ length: n }` where `n` is `number | undefined`), coercing
            // them to a JS number so the allocation count is concrete.
            if self.is_numeric_like_type(length_ty)
                || self.optional_numeric_surface(length_ty)
                || self.erased_or_union_surface(length_ty)
            {
                let float_ty = self.ctx.krate.types.intern(Type::Float);
                length = body.push_expr(Expr {
                    kind: ExprKind::PrimitiveCast {
                        op: PrimitiveCastOp::ToJsNumber,
                        operand: length,
                    },
                    ty: float_ty,
                    span: self.span(source_arg.span().start, source_arg.span().end),
                });
            } else {
                return Err(SmeltError::unsupported(
                    self.span(source_arg.span().start, source_arg.span().end),
                    "Array.from({ length }, mapper) length must be numeric",
                ));
            }
        }
        let Some(mapper_arg) = mapper_arg else {
            let item_ty = self.erase_with(
                ErasureReason::UntypedBuiltin,
                "Array.from of a length object",
            );
            let ty = self.ctx.krate.types.intern(Type::List(item_ty));
            return Ok(Some(body.push_expr(Expr {
                kind: ExprKind::ListFromLength {
                    length,
                    length_checked: false,
                },
                ty,
                span: self.span(call.span.start, call.span.end),
            })));
        };
        let unknown_ty =
            self.erase_with(ErasureReason::UntypedBuiltin, "Array.from mapper element");
        let index_ty = self.ctx.krate.types.intern(Type::Float);
        // not a new erasure: an `unknown` return hint means "no hint", as in
        // `array_from_mapped`: the elements are whatever the mapper answers.
        let no_hint = self.unknown_type(NotNewErasure::NoHint);
        let callback = self.callback_argument_with_return_hint(
            mapper_arg,
            &[unknown_ty, index_ty],
            no_hint,
            "Array.from mapper",
            body,
        )?;
        let ty = self.ctx.krate.types.intern(Type::List(callback.return_ty));
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::ListFromLengthMap {
                length,
                callback: callback.expr,
            },
            ty,
            span: self.span(call.span.start, call.span.end),
        })))
    }

    /// The elements `Array.from(source)` reads, as a list typed by the source.
    ///
    /// `Array.from(iterable)` is a NEW array holding the iterable's elements,
    /// never the source itself, and each typed source keeps its element type:
    /// a `T[]` gives a `List<T>` copy (`ListCopy`), a `Set<T>` its values, a
    /// `Map<K, V>` its `[K, V]` entries, a `string` its code points and a
    /// synchronous generator its yields. An erased source is read as a list
    /// and copied (`ListCopy`), so `Array.from(erasedArray)` is independent of
    /// the array, as `[...erasedArray]` is.
    ///
    /// `mapped` says a mapper follows. A mapped typed list is read in place,
    /// since the map itself builds the new array; every other source already
    /// yields a fresh list.
    pub(in crate::lowering) fn array_from_elements(
        &mut self,
        source: smelt_hir::ExprId,
        source_ty: smelt_hir::TypeId,
        mapped: bool,
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        match self.ctx.krate.types.get(source_ty).cloned() {
            Some(Type::List(_)) if mapped => source,
            Some(Type::List(item_ty)) => {
                let ty = self.ctx.krate.types.intern(Type::List(item_ty));
                Self::fresh_list_copy(source, ty, span, body)
            }
            // An optional list the checker proved present (`Array.from(null)`
            // does not type-check): copied out of the optional, keeping `T`.
            // Every optional layer: a `T[] | null | undefined` holds a `T[]`.
            Some(Type::Optional(..))
                if matches!(
                    self.ctx.krate.types.get(
                        smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, source_ty)
                            .0
                    ),
                    Some(Type::List(_))
                ) =>
            {
                let inner =
                    smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, source_ty).0;
                Self::fresh_list_copy(source, inner, span, body)
            }
            Some(Type::Generator {
                is_async: false,
                yield_ty,
                ..
            }) => {
                let ty = self.ctx.krate.types.intern(Type::List(yield_ty));
                self.generator_items_expr(source, ty, span, body)
            }
            Some(Type::Set(item_ty)) => {
                let ty = self.ctx.krate.types.intern(Type::List(item_ty));
                body.push_expr(Expr {
                    kind: ExprKind::SetProjection {
                        op: SetProjectionOp::Values,
                        set: source,
                    },
                    ty,
                    span,
                })
            }
            // A `Map` iterates its `[key, value]` entries. A `Record` (`Dict`)
            // is not iterable in JavaScript, so it only reaches here through a
            // checker-accepted structural type; it reads the way `new
            // Map(record)` reads one, as entries.
            Some(Type::Dict(key_ty, value_ty) | Type::JsMap(key_ty, value_ty)) => {
                let entry_ty = self
                    .ctx
                    .krate
                    .types
                    .intern(Type::Tuple(vec![key_ty, value_ty]));
                let ty = self.ctx.krate.types.intern(Type::List(entry_ty));
                body.push_expr(Expr {
                    kind: ExprKind::DictProjection {
                        op: DictProjectionOp::Entries,
                        dict: source,
                    },
                    ty,
                    span,
                })
            }
            Some(Type::String) => {
                let string_ty = self.ctx.krate.types.intern(Type::String);
                let ty = self.ctx.krate.types.intern(Type::List(string_ty));
                body.push_expr(Expr {
                    kind: ExprKind::StringChars { haystack: source },
                    ty,
                    span,
                })
            }
            _ => {
                let unknown_ty =
                    self.erase_with(ErasureReason::UntypedBuiltin, "Array.from(iterable)");
                let list_ty = self.ctx.krate.types.intern(Type::List(unknown_ty));
                Self::fresh_list_copy(source, list_ty, span, body)
            }
        }
    }

    /// `Array.from(source, mapper)`: the source's elements mapped through
    /// `mapper(element, index)` into a new `List<U>`, `U` the mapper's return.
    ///
    /// JavaScript calls the mapper with the element and its index, so the
    /// callback is typed `(T, number) => U` from the elements' own type and
    /// lowered as an ordinary list `map` (`ListCallback::Map`) over them.
    fn array_from_mapped(
        &mut self,
        elements: smelt_hir::ExprId,
        mapper_arg: &Argument<'_>,
        span: Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let list_ty = Self::expr_ty(body, elements);
        let Some(Type::List(element_ty)) = self.ctx.krate.types.get(list_ty).cloned() else {
            return Err(SmeltError::unsupported(
                span,
                "Array.from elements must lower to a list",
            ));
        };
        let index_ty = self.ctx.krate.types.intern(Type::Float);
        // not a new erasure: an `unknown` return hint means "no hint" to
        // closure-body lowering; a return that stays erased is recorded in
        // `callback_argument_with_return_hint`.
        let no_hint = self.unknown_type(NotNewErasure::NoHint);
        let callback = self.callback_argument_with_return_hint(
            mapper_arg,
            &[element_ty, index_ty],
            no_hint,
            "Array.from mapper",
            body,
        )?;
        let ty = self.ctx.krate.types.intern(Type::List(callback.return_ty));
        Ok(body.push_expr(Expr {
            kind: ExprKind::ListCallback {
                op: ListCallbackOp::Map,
                walk: smelt_hir::ListWalk::Iterator,
                list: elements,
                callback: callback.expr,
            },
            ty,
            span,
        }))
    }

    /// The `List<yield>` type an iteration of a SYNCHRONOUS generator produces.
    ///
    /// Draining a generator (`new Map(gen)`) iterates its iterator protocol,
    /// so the drained list's element type is the generator's own `yield` type;
    /// `None` for every other source (an async generator is not sync-iterable).
    pub(in crate::lowering) fn sync_generator_list_ty(
        &mut self,
        source_ty: smelt_hir::TypeId,
    ) -> Option<smelt_hir::TypeId> {
        let Some(Type::Generator {
            is_async: false,
            yield_ty,
            ..
        }) = self.ctx.krate.types.get(source_ty).cloned()
        else {
            return None;
        };
        Some(self.ctx.krate.types.intern(Type::List(yield_ty)))
    }

    /// Drain a synchronous generator into a fresh list of its yielded values.
    ///
    /// Lowered as a checked `UnknownCast` from `Generator<Y, ..>` to `List<Y>`:
    /// the emitter recognises the typed generator source and collects it through
    /// the prelude's `SmeltGenerator::collect_yields`, so the items keep their
    /// static `Y` and never cross the erased iterator protocol.
    pub(in crate::lowering) fn generator_items_expr(
        &mut self,
        generator: smelt_hir::ExprId,
        list_ty: smelt_hir::TypeId,
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        // A collection iterator drained where it is made
        // (`Array.from(map.values())`, `[...set]`, `new Map(other.entries())`)
        // is never observed between steps, so draining it is projecting the
        // collection: emit the projection itself, as `map.values().collect()`
        // would be written by hand, rather than a generator to step through.
        if let Some(ExprKind::CollectionIterator {
            op,
            set,
            checked: _,
            collection,
        }) = body.expr_at(generator).map(|expr| expr.kind.clone())
        {
            let kind = if set {
                ExprKind::SetProjection {
                    op: if matches!(op, DictProjectionOp::Entries) {
                        SetProjectionOp::Entries
                    } else {
                        SetProjectionOp::Values
                    },
                    set: collection,
                }
            } else {
                ExprKind::DictProjection {
                    op,
                    dict: collection,
                }
            };
            return self.projected_items_expr(kind, generator, list_ty, span, body);
        }
        // So is an array's (`Array.from(xs.keys())`). The elements themselves
        // are copied: the result is an array of its own. A list no one else
        // holds (`[...params.keys()]`) already is.
        if let Some(ExprKind::ListIterator { op, list }) =
            body.expr_at(generator).map(|expr| expr.kind.clone())
        {
            if op == ListProjectionOp::Values
                && Self::is_fresh_snapshot(list, body)
                && Self::expr_ty(body, list) == list_ty
            {
                return list;
            }
            let kind = match op {
                ListProjectionOp::Values => ExprKind::ListCopy { list },
                ListProjectionOp::Keys | ListProjectionOp::Entries => {
                    ExprKind::ListProjection { op, list }
                }
            };
            return self.projected_items_expr(kind, generator, list_ty, span, body);
        }
        let builtin = Self::builtin_iterator(generator, body);
        body.push_expr(Expr {
            kind: ExprKind::GeneratorCollect { generator, builtin },
            ty: list_ty,
            span,
        })
    }

    /// `kind`, the projection of a collection that draining the iterator
    /// `generator` is, as a list of type `list_ty`: made at the iterator's own
    /// item type and converted where the list is a wider one
    /// (`[...xs.keys(), ...fractions]`), as a spread list is.
    fn projected_items_expr(
        &mut self,
        kind: ExprKind,
        generator: smelt_hir::ExprId,
        list_ty: smelt_hir::TypeId,
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let own_ty = self
            .sync_generator_list_ty(Self::expr_ty(body, generator))
            .unwrap_or(list_ty);
        let items = body.push_expr(Expr {
            kind,
            ty: own_ty,
            span,
        });
        if own_ty == list_ty {
            return items;
        }
        let right = body.push_expr(Expr {
            kind: ExprKind::ListLit(Vec::new()),
            ty: list_ty,
            span,
        });
        body.push_expr(Expr {
            kind: ExprKind::ListConcat { left: items, right },
            ty: list_ty,
            span,
        })
    }

    /// Extract the numeric `length` expression from `Array.from`'s source argument.
    pub(in crate::lowering) fn array_from_length_argument(
        &mut self,
        source_arg: &Argument<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let Argument::ObjectExpression(object) = source_arg else {
            return Err(SmeltError::unsupported(
                self.span(source_arg.span().start, source_arg.span().end),
                "Array.from currently supports object sources shaped as { length }",
            ));
        };
        for property in &object.properties {
            let ObjectPropertyKind::ObjectProperty(property) = property else {
                return Err(SmeltError::unsupported(
                    self.span(source_arg.span().start, source_arg.span().end),
                    "Array.from({ length }, mapper) does not support spread properties",
                ));
            };
            let key_text = match &property.key {
                PropertyKey::StaticIdentifier(identifier) => {
                    Cow::Borrowed(identifier.name.as_str())
                }
                PropertyKey::StringLiteral(literal) => js_str_text(literal.value),
                _ => continue,
            };
            if key_text == "length" {
                return self.object_property_value_expr(property, body, None);
            }
        }
        Err(SmeltError::unsupported(
            self.span(source_arg.span().start, source_arg.span().end),
            "Array.from object source must provide a length property",
        ))
    }

    /// Lower `new Array<T>(length)` through the shared `Array(...)` construction,
    /// which emits `ListFromLength` with item metadata.
    ///
    /// JavaScript creates a sparse array here; Smelt models the later indexed
    /// writes and only needs the list container type at construction time.
    pub(in crate::lowering) fn array_constructor_expression(
        &mut self,
        new_expr: &oxc::ast::ast::NewExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        self.lower_array_construction(
            &new_expr.arguments,
            new_expr.type_arguments.as_deref(),
            new_expr.span.start,
            new_expr.span.end,
            body,
        )
    }

    /// Lower a bare `Array(length)` / `Array(element)` call as a value-returning
    /// constructor expression.
    ///
    /// In ECMAScript the `Array` global produces an identical array whether
    /// invoked as `Array(...)` or `new Array(...)` (the spec routes both through
    /// the same constructor behavior). Reusing the `new Array` lowering keeps the
    /// two spellings in lockstep instead of special-casing the call form. The
    /// es-toolkit corpus relies heavily on `Array(n)` to preallocate a list that
    /// is then filled by indexed writes.
    pub(in crate::lowering) fn array_constructor_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expression::Identifier(callee) = &call.callee else {
            return Ok(None);
        };
        if !self.names_host(callee.name.as_str(), "Array") {
            return Ok(None);
        }
        self.lower_array_construction(
            &call.arguments,
            call.type_arguments.as_deref(),
            call.span.start,
            call.span.end,
            body,
        )
        .map(Some)
    }

    /// Shared core for `Array(...)` and `new Array(...)` construction.
    ///
    /// ECMAScript gives the two spellings identical behaviour and splits on the
    /// ARGUMENT LIST, not on the callee: exactly one numeric argument is a
    /// LENGTH, and every other argument list is an ELEMENT list. So `Array(3)`
    /// is a length-3 array of holes, while `Array('a')` is `['a']`,
    /// `Array(1, 2, 3)` is `[1, 2, 3]`, and `Array()` is `[]`.
    ///
    /// The length form lowers to `ListFromLength`, which allocates `n` slots
    /// holding the element type's missing value — the very value an
    /// out-of-range read of the same list answers. Lowering it to an empty list
    /// instead (the previous behaviour) lost the length: every consumer that
    /// drives a loop off `.length` (`fill`, `zip`, `zipWith`, `unzip`) then ran
    /// zero iterations and returned an empty array.
    ///
    /// A single array-literal argument (`Array([1, 2])`) keeps its established
    /// literal lowering. An optional type argument supplies the element type for
    /// either form.
    pub(in crate::lowering) fn lower_array_construction(
        &mut self,
        arguments: &[Argument<'_>],
        type_arguments: Option<&oxc::ast::ast::TSTypeParameterInstantiation<'_>>,
        start: u32,
        end: u32,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        if let [Argument::ArrayExpression(array)] = arguments {
            return self.array_expression(array, body, None);
        }
        let annotated_item_ty = if let Some(type_args) = type_arguments {
            let [item] = type_args.params.as_slice() else {
                return Err(SmeltError::unsupported(
                    self.span(start, end),
                    "Array(...) supports exactly one type argument",
                ));
            };
            Some(self.ts_type_to_hir(item)?)
        } else {
            None
        };
        if let [length_arg] = arguments {
            let length = self.argument(length_arg, body)?;
            // Accept any numeric-like type plus the erased / optional-numeric
            // surfaces that flow from JS `number | undefined` parameters. A
            // clearly non-numeric single argument is an element, not a length.
            let length_ty = Self::expr_ty(body, length);
            let is_length = self.is_numeric_like_type(length_ty)
                || matches!(
                    self.ctx.krate.types.get(length_ty),
                    Some(Type::Int | Type::Float)
                )
                || self.optional_numeric_surface(length_ty)
                || self.erased_or_union_surface(length_ty);
            if is_length {
                // The allocation count must reach the emitter as a JS number;
                // optional and erased numeric surfaces are cast the same way
                // `Array.from({ length })` casts them.
                let length = if matches!(
                    self.ctx.krate.types.get(length_ty),
                    Some(Type::Int | Type::Float)
                ) {
                    length
                } else {
                    let float_ty = self.ctx.krate.types.intern(Type::Float);
                    body.push_expr(Expr {
                        kind: ExprKind::PrimitiveCast {
                            op: PrimitiveCastOp::ToJsNumber,
                            operand: length,
                        },
                        ty: float_ty,
                        span: self.span(start, end),
                    })
                };
                // The length of a list and a whole constant are array lengths;
                // any other may be the `RangeError`.
                let length_checked = !match body.expr_at(length).map(|expr| &expr.kind) {
                    Some(ExprKind::Len { .. }) => true,
                    Some(ExprKind::Literal(smelt_hir::Literal::Float(value))) => {
                        (0.0_f64..=f64::from(u32::MAX)).contains(value) && value.fract() == 0.0_f64
                    }
                    Some(ExprKind::Literal(smelt_hir::Literal::Int(value))) => {
                        u32::try_from(*value).is_ok()
                    }
                    _ => false,
                };
                let item_ty = annotated_item_ty.unwrap_or_else(|| {
                    self.erase_with(ErasureReason::MissingAnnotation, "Array(n)")
                });
                let ty = self.ctx.krate.types.intern(Type::List(item_ty));
                return Ok(body.push_expr(Expr {
                    kind: ExprKind::ListFromLength {
                        length,
                        length_checked,
                    },
                    ty,
                    span: self.span(start, end),
                }));
            }
            let item_ty = annotated_item_ty.unwrap_or(length_ty);
            let ty = self.ctx.krate.types.intern(Type::List(item_ty));
            return Ok(body.push_expr(Expr {
                kind: ExprKind::ListLit(vec![length]),
                ty,
                span: self.span(start, end),
            }));
        }
        let mut items = Vec::with_capacity(arguments.len());
        for argument in arguments {
            if matches!(argument, Argument::SpreadElement(_)) {
                return Err(SmeltError::unsupported(
                    self.span(start, end),
                    "Array(...) does not support spread arguments",
                ));
            }
            items.push(self.argument(argument, body)?);
        }
        let item_ty = annotated_item_ty.unwrap_or_else(|| {
            if items.is_empty() {
                self.erase_with(ErasureReason::MissingAnnotation, "Array()")
            } else {
                self.array_literal_item_type(&items, body)
            }
        });
        let ty = self.ctx.krate.types.intern(Type::List(item_ty));
        Ok(body.push_expr(Expr {
            kind: ExprKind::ListLit(items),
            ty,
            span: self.span(start, end),
        }))
    }

    /// Let a length-only list allocation adopt the contextual list type.
    ///
    /// `Array(n)` names no element type of its own, so it lowers as
    /// `list[unknown]`. When the value flows into a position that already knows
    /// the list type (`const rows: number[] = Array(n)`), adopting that type
    /// keeps the allocation concrete: its holes are then built as the element
    /// type's own missing value (`0.0`) instead of erased `SmeltUnknown`
    /// holes a later coercion has to map back element by element — which is
    /// both an erasure round-trip and a disagreement with what an out-of-range
    /// read of the same list answers. Array literals already take contextual
    /// types this way; a length-only allocation is the same shape with the
    /// elements left implicit.
    ///
    /// Only an untyped (`list[unknown]`) allocation adopts, and only from a list
    /// hint; every other expression and hint is returned untouched.
    pub(in crate::lowering) fn adopt_contextual_list_allocation_type(
        &mut self,
        value: smelt_hir::ExprId,
        type_hint: Option<smelt_hir::TypeId>,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let Some(hint) = type_hint else {
            return value;
        };
        if !matches!(self.ctx.krate.types.get(hint), Some(Type::List(_))) {
            return value;
        }
        let unknown_list_ty = {
            // not a new erasure: only compared against below
            let unknown_ty = self.unknown_type(NotNewErasure::Comparison);
            self.ctx.krate.types.intern(Type::List(unknown_ty))
        };
        if let Some(expr) = body.expr_at_mut(value)
            && matches!(expr.kind, ExprKind::ListFromLength { .. })
            && expr.ty == unknown_list_ty
        {
            expr.ty = hint;
        }
        value
    }
}

impl ModuleBuilder<'_> {
    /// A new list holding `list`'s elements, as a list copy (`ListCopy`,
    /// whose emission copies the elements and mints a fresh array identity).
    fn fresh_list_copy(
        list: smelt_hir::ExprId,
        list_ty: smelt_hir::TypeId,
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        body.push_expr(Expr {
            kind: ExprKind::ListCopy { list },
            ty: list_ty,
            span,
        })
    }
}
