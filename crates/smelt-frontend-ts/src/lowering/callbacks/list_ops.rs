//! List-iteration callback lowering: `concat`, `map`/`filter`/`forEach`,
//! `reduce`, and the reduce-utility recognizers that carry their semantics
//! through a callback argument.

use crate::lowering::body_arena::BodyArena;
use crate::lowering::erasure::NotNewErasure;
use crate::lowering::{
    Argument, Body, Expr, ExprKind, Expression, ListCallbackOp, Literal, ModuleBuilder, SmeltError,
    Type,
};
use oxc::span::GetSpan;
use smelt_hir::ErasureReason;

impl ModuleBuilder<'_> {
    /// Finish array concat lowering after the receiver and the list of
    /// `concat(...)` arguments are known.
    ///
    /// JavaScript `Array.prototype.concat` accepts any number of arguments, each
    /// of which is either another array (spread into the result) or a scalar
    /// element (appended). This folds every argument onto the receiver list left
    /// to right so `a.concat(b, c, d)` and `a.concat(x)` both lower through the
    /// same per-argument path.
    pub(in crate::lowering) fn finish_list_concat_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        mut left: smelt_hir::ExprId,
        right_arguments: &[Argument<'_>],
        right_prefers_list: bool,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let mut ty = Self::expr_ty(body, left);
        let mut item_ty = match self.ctx.krate.types.get(ty).cloned() {
            Some(Type::List(list_item_ty)) => list_item_ty,
            Some(Type::Optional(inner, _)) => {
                let Some(Type::List(list_item_ty)) = self.ctx.krate.types.get(inner).cloned()
                else {
                    return Ok(None);
                };
                ty = inner;
                left = body.push_expr(Expr {
                    kind: ExprKind::TypeAssert { value: left },
                    ty,
                    span: self.span(call.span.start, call.span.end),
                });
                list_item_ty
            }
            Some(Type::Tuple(items)) => {
                let item_ty = self.tuple_items_element_type(&items);
                ty = self.ctx.krate.types.intern(Type::List(item_ty));
                left = body.push_expr(Expr {
                    kind: ExprKind::TypeAssert { value: left },
                    ty,
                    span: self.span(call.span.start, call.span.end),
                });
                item_ty
            }
            Some(Type::Union(items))
                if items.iter().any(|item| {
                    matches!(
                        self.ctx.krate.types.get(*item),
                        Some(
                            Type::List(_)
                                | Type::Unknown
                                | Type::TypeParam { .. }
                                | Type::Mapped(_)
                                | Type::Class { .. }
                        )
                    )
                }) =>
            {
                let item_ty = self.callback_erase_unless_unknown(
                    ty,
                    ErasureReason::ByName,
                    "concat receiver",
                );
                ty = self.ctx.krate.types.intern(Type::List(item_ty));
                left = body.push_expr(Expr {
                    kind: ExprKind::TypeAssert { value: left },
                    ty,
                    span: self.span(call.span.start, call.span.end),
                });
                item_ty
            }
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Mapped(_) | Type::Class { .. })
            | None => {
                let item_ty = self.callback_erase_unless_unknown(
                    ty,
                    ErasureReason::ByName,
                    "concat receiver",
                );
                ty = self.ctx.krate.types.intern(Type::List(item_ty));
                left = body.push_expr(Expr {
                    kind: ExprKind::TypeAssert { value: left },
                    ty,
                    span: self.span(call.span.start, call.span.end),
                });
                item_ty
            }
            _ => {
                return Err(SmeltError::unsupported(
                    self.span(call.span.start, call.span.end),
                    "array concat requires an array receiver",
                ));
            }
        };
        if right_arguments.is_empty() {
            // `arr.concat()` with no arguments is a shallow copy: a new array the
            // caller can mutate without touching the receiver.
            return Ok(Some(body.push_expr(Expr {
                kind: ExprKind::ListCopy { list: left },
                ty,
                span: self.span(call.span.start, call.span.end),
            })));
        }
        for right_argument in right_arguments {
            let (right, widened_item_ty) = self.list_concat_argument(
                call,
                right_argument,
                ty,
                item_ty,
                right_prefers_list,
                body,
            )?;
            // JavaScript `concat` widens: `A[].concat(B[])` yields
            // `Array<A | B>`. When the argument's element type is not
            // assignable to the receiver's, the result list element widens
            // (using the same nullable/erased unification as array literals)
            // and the accumulated left side re-types into the widened list so
            // the emitter injects each element at use.
            if let Some(widened) = widened_item_ty
                && widened != item_ty
            {
                item_ty = widened;
                ty = self.ctx.krate.types.intern(Type::List(item_ty));
                left = body.push_expr(Expr {
                    kind: ExprKind::TypeAssert { value: left },
                    ty,
                    span: self.span(call.span.start, call.span.end),
                });
            }
            left = body.push_expr(Expr {
                kind: ExprKind::ListConcat { left, right },
                ty,
                span: self.span(call.span.start, call.span.end),
            });
        }
        Ok(Some(left))
    }

    /// Unify a concat argument element type with the receiver's element type
    /// the way array-literal inference does, or `None` when the pair has no
    /// concrete widened shape.
    ///
    /// JavaScript `concat` produces `Array<A | B>`; internally a `T`/`null`
    /// mix widens to `Optional<T>`, matching how `[0, 1, null]` lowers.
    /// Pairs that would only unify by erasing to `unknown` return `None` so
    /// the caller keeps its explicit unsupported diagnostic instead of
    /// silently introducing a tagged dynamic value.
    fn concat_widened_element_type(
        &mut self,
        item_ty: smelt_hir::TypeId,
        right_ty: smelt_hir::TypeId,
    ) -> Option<smelt_hir::TypeId> {
        if right_ty == item_ty {
            return Some(item_ty);
        }
        // A bare absent value on either side makes the other side optional
        // with that absence (`number[]` concat `[null]` is `(number | null)[]`).
        if let Some(absence) = self
            .ctx
            .krate
            .types
            .get(right_ty)
            .and_then(Type::bare_absence)
        {
            return Some(smelt_hir::type_normalize::optional_with(
                &mut self.ctx.krate.types,
                item_ty,
                absence,
            ));
        }
        if let Some(absence) = self
            .ctx
            .krate
            .types
            .get(item_ty)
            .and_then(Type::bare_absence)
        {
            return Some(smelt_hir::type_normalize::optional_with(
                &mut self.ctx.krate.types,
                right_ty,
                absence,
            ));
        }
        if let Some(Type::Optional(inner, _)) = self.ctx.krate.types.get(item_ty)
            && *inner == right_ty
        {
            return Some(item_ty);
        }
        if let Some(Type::Optional(inner, _)) = self.ctx.krate.types.get(right_ty)
            && *inner == item_ty
        {
            return Some(right_ty);
        }
        None
    }

    /// Normalize a single `concat(...)` argument into a list of the receiver's
    /// element type so it can be appended with [`ExprKind::ListConcat`].
    ///
    /// `concat` accepts both arrays (spread) and scalar elements (wrapped into a
    /// singleton list); this picks between the two based on the argument's lowered
    /// type, matching the receiver's element type (`item_ty`) and list type (`ty`).
    /// When the argument's element type only combines with the receiver's by
    /// widening (e.g. appending `null` onto `number[]`), the widened element type
    /// is returned alongside the value so the caller can re-type the result list.
    pub(in crate::lowering) fn list_concat_argument(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        right_argument: &Argument<'_>,
        ty: smelt_hir::TypeId,
        item_ty: smelt_hir::TypeId,
        right_prefers_list: bool,
        body: &mut Body,
    ) -> Result<(smelt_hir::ExprId, Option<smelt_hir::TypeId>), SmeltError> {
        let mut right = self.argument(right_argument, body)?;
        let right_ty = Self::expr_ty(body, right);
        // An argument whose own static type is erased may be an array or a
        // scalar at runtime, and JavaScript picks per argument. Neither
        // "spread" nor "append" is right at lowering time, so defer to the
        // runtime `IsConcatSpreadable` check. This is checked before the
        // concrete arms below because an erased argument can otherwise match
        // `right_ty == item_ty` (both `Unknown`) and be appended whole. It is
        // gated on the receiver's element type being erased too, so the result
        // list stays `List<Unknown>` and a concretely-typed receiver keeps its
        // existing, statically-decided lowering.
        let right = if self.erased_or_union_surface(right_ty)
            && self.erased_or_union_surface(item_ty)
            && !matches!(self.ctx.krate.types.get(right_ty), Some(Type::List(_)))
        {
            return Ok((
                body.push_expr(Expr {
                    kind: ExprKind::ConcatSpread { value: right },
                    ty,
                    span: self.span(right_argument.span().start, right_argument.span().end),
                }),
                None,
            ));
        } else if right_ty == ty {
            right
        } else if let Some(Type::List(right_item_ty)) = self.ctx.krate.types.get(right_ty).cloned()
            && (right_item_ty == item_ty
                || self.erased_or_union_surface(right_item_ty)
                || self.erased_or_union_surface(item_ty)
                || self.type_assignable_to(right_item_ty, item_ty))
        {
            // An array argument whose element type is (or is assignable to) the
            // receiver's element type — including a concrete-union element such
            // as `number | string` — is spread into the result. The re-type is a
            // no-op at runtime; the emitter injects each value into the element
            // type at use as needed.
            body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value: right },
                ty,
                span: self.span(right_argument.span().start, right_argument.span().end),
            })
        } else if right_ty == item_ty {
            body.push_expr(Expr {
                kind: ExprKind::ListLit(vec![right]),
                ty,
                span: self.span(right_argument.span().start, right_argument.span().end),
            })
        } else if self.type_assignable_to(right_ty, item_ty) {
            // A scalar argument that is a member of the receiver's element type —
            // e.g. concatenating a `number` onto a `Array<number | string>`.
            // Coerce it into the element type (the emitter injects the concrete
            // union member) and wrap it in a singleton list to append.
            right = body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value: right },
                ty: item_ty,
                span: self.span(right_argument.span().start, right_argument.span().end),
            });
            body.push_expr(Expr {
                kind: ExprKind::ListLit(vec![right]),
                ty,
                span: self.span(right_argument.span().start, right_argument.span().end),
            })
        } else if self.erased_or_union_surface(item_ty) {
            right = body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value: right },
                ty: item_ty,
                span: self.span(right_argument.span().start, right_argument.span().end),
            });
            body.push_expr(Expr {
                kind: ExprKind::ListLit(vec![right]),
                ty,
                span: self.span(right_argument.span().start, right_argument.span().end),
            })
        } else if right_prefers_list && self.erased_or_union_surface(right_ty) {
            body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value: right },
                ty,
                span: self.span(right_argument.span().start, right_argument.span().end),
            })
        } else if self.erased_or_union_surface(right_ty)
            || self
                .ctx
                .krate
                .types
                .get(right_ty)
                .is_some_and(Type::is_bare_absent)
        {
            if self.ctx.krate.types.get(right_ty) != Some(&Type::List(item_ty)) {
                right = body.push_expr(Expr {
                    kind: ExprKind::TypeAssert { value: right },
                    ty: item_ty,
                    span: self.span(right_argument.span().start, right_argument.span().end),
                });
            }
            body.push_expr(Expr {
                kind: ExprKind::ListLit(vec![right]),
                ty,
                span: self.span(right_argument.span().start, right_argument.span().end),
            })
        } else {
            // The argument neither matches the receiver's element type nor is
            // erased: JavaScript still concatenates by widening the result
            // element type (`A[].concat(B[])` is `Array<A | B>`). Compute the
            // widened element shape (a `T`/`null` mix widens to `Optional<T>`
            // like array literals) and hand it back so the caller re-types the
            // accumulated result list.
            let right_element_ty =
                if let Some(Type::List(right_item_ty)) = self.ctx.krate.types.get(right_ty) {
                    Some(*right_item_ty)
                } else {
                    None
                };
            let Some(widened) =
                self.concat_widened_element_type(item_ty, right_element_ty.unwrap_or(right_ty))
            else {
                return Err(SmeltError::unsupported(
                    self.span(call.span.start, call.span.end),
                    "array concat requires an array or element argument matching the receiver",
                ));
            };
            let widened_list_ty = self.ctx.krate.types.intern(Type::List(widened));
            let span = self.span(right_argument.span().start, right_argument.span().end);
            let widened_right = if right_element_ty.is_some() {
                // An array argument spreads into the widened result list.
                body.push_expr(Expr {
                    kind: ExprKind::TypeAssert { value: right },
                    ty: widened_list_ty,
                    span,
                })
            } else {
                // A scalar argument appends as a singleton of the widened
                // element type.
                let element = body.push_expr(Expr {
                    kind: ExprKind::TypeAssert { value: right },
                    ty: widened,
                    span,
                });
                body.push_expr(Expr {
                    kind: ExprKind::ListLit(vec![element]),
                    ty: widened_list_ty,
                    span,
                })
            };
            return Ok((widened_right, Some(widened)));
        };
        Ok((right, None))
    }

    /// The static type of a receiver expression, read off bindings and declared
    /// class members WITHOUT lowering anything.
    ///
    /// Answers for the receiver shapes whose type is knowable from declarations
    /// alone: an identifier or `this` (its narrowed type, else its local's or
    /// module global's declared type), a static member chain over such a receiver
    /// (`this.store.bag`, each step the declared field type of a class), a call
    /// of a module function item (its declared return type), and the
    /// transparent wrappers `(x)` and `x!`. An optional step answers the inner
    /// type. Everything else (calls, indexing, module globals not yet in scope)
    /// answers `None`: "not knowable here", never "not a class".
    pub(in crate::lowering) fn static_receiver_type(
        &mut self,
        object: &Expression<'_>,
        body: &Body,
    ) -> Option<smelt_hir::TypeId> {
        // `object?.m()`: the call is lowered where `object` is present.
        if let Some((_, present)) = self.pinned_temp(object) {
            return Some(present);
        }
        let ty = match object {
            Expression::Identifier(identifier) => {
                self.binding_static_type(identifier.name.as_str(), body)?
            }
            Expression::ThisExpression(_) => self.binding_static_type("this", body)?,
            Expression::ParenthesizedExpression(paren) => {
                self.static_receiver_type(&paren.expression, body)?
            }
            Expression::TSNonNullExpression(non_null) => {
                self.static_receiver_type(&non_null.expression, body)?
            }
            // `items[i].m()`: an element read off a list has the list's item type.
            Expression::ComputedMemberExpression(member) => {
                let owner = self.static_receiver_type(&member.object, body)?;
                match self.ctx.krate.types.get(owner) {
                    Some(Type::List(item)) => *item,
                    _ => return None,
                }
            }
            Expression::StaticMemberExpression(member) => {
                let owner = self.static_receiver_type(&member.object, body)?;
                // Only a USER class's declared fields are read here: a host
                // class's members are modeled operations, not fields, and
                // asking for one would intern types the crate never uses.
                if !matches!(self.ctx.krate.types.get(owner), Some(Type::Class { .. }))
                    || self.stdlib_class_of_type(owner).is_some()
                {
                    return None;
                }
                let field = self.intern_source_name(member.property.name.as_str());
                self.class_field_type(owner, field).ok()?
            }
            // `make().m()` where `make` names a module function (not shadowed by
            // a local): the call's type is the function item's declared return.
            Expression::CallExpression(inner) => {
                let Expression::Identifier(callee) = &inner.callee else {
                    return None;
                };
                let name = callee.name.as_str();
                if self.scope.lookup(name).is_some() {
                    return None;
                }
                let item = self.items.get(name).copied()?;
                let smelt_hir::Item::Function(function) = self.item_ref(item) else {
                    return None;
                };
                function.return_ty
            }
            _ => return None,
        };
        Some(self.optional_receiver_inner_type(ty))
    }

    /// The narrowed-or-declared type of a binding: an in-scope local, else a
    /// module global's declared type (a module `const` read inside a function
    /// is not in the function's scope).
    fn binding_static_type(&self, name: &str, body: &Body) -> Option<smelt_hir::TypeId> {
        if let Some(local) = self.scope.lookup(name) {
            // An assertion view reads as its asserted type wherever it is used
            // as a value (see `lowering::assertion_views`), so that is the type
            // a receiver rooted in it has.
            return Some(
                self.narrowed_type(name)
                    .or_else(|| self.assertion_view(local, body))
                    .unwrap_or_else(|| Self::local_ty(body, local)),
            );
        }
        self.module_globals.get(name).copied()
    }

    /// Whether a receiver's STATIC type ([`Self::static_receiver_type`])
    /// declares `method` as a method, decided without lowering the receiver.
    ///
    /// JavaScript resolves `receiver.method(..)` on the receiver's own type:
    /// a user class declaring `reduce`, `push` or `join` is called, and
    /// `Array.prototype`/`String.prototype` is never consulted. The builtin
    /// call registry keys its handlers on member NAMES, so this is the question
    /// every one of them must ask first; [`Self::dispatch_builtin_call`] asks
    /// it once for the whole registry. Receivers whose type is not statically
    /// knowable answer `false` and are checked after lowering by the handlers
    /// that would otherwise coerce them (see [`Self::list_method_receiver`]).
    pub(in crate::lowering) fn receiver_statically_declares_method(
        &mut self,
        object: &Expression<'_>,
        method: &str,
        body: &Body,
    ) -> bool {
        let Some(ty) = self.static_receiver_type(object, body) else {
            return false;
        };
        let method_symbol = self.intern_source_name(method);
        self.receiver_declares_method(ty, method_symbol)
    }

    /// Lower the receiver of a builtin `Array.prototype` method interception,
    /// or answer `None` when the receiver's own type declares that method.
    ///
    /// The list-method handlers run before ordinary method resolution, keyed
    /// only on the member NAME. A user class (or interface/union of classes)
    /// may declare `reduce`, `map`, `find`, ... with any signature, and its
    /// method is what JavaScript calls: `Array.prototype` is only consulted
    /// for an array receiver. So the interception asks the receiver's type
    /// first, by the same rule for every method name: when that type declares
    /// the member as a method (`receiver_declares_method`), the handler
    /// declines and the call falls through to class-method dispatch.
    ///
    /// A receiver whose type is knowable from declarations is decided without
    /// lowering anything ([`Self::receiver_statically_declares_method`]), so
    /// the declining path leaves no duplicate receiver expression behind. Any other receiver shape is lowered and its
    /// type checked; when that lowered receiver declines, the lowered
    /// expression is left unreferenced (as the other lower-and-check builtin
    /// handlers do) and method dispatch lowers the receiver again.
    pub(in crate::lowering) fn list_method_receiver(
        &mut self,
        object: &Expression<'_>,
        method: &str,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if self.receiver_statically_declares_method(object, method, body) {
            return Ok(None);
        }
        let method_symbol = self.intern_source_name(method);
        let receiver = self.expression(object, body)?;
        let receiver_ty = self.optional_receiver_inner_type(Self::expr_ty(body, receiver));
        if self.receiver_declares_method(receiver_ty, method_symbol) {
            return Ok(None);
        }
        Ok(Some(self.narrowed_list_receiver(receiver, body)))
    }

    /// Whether a value of type `ty` can be the receiver of an `Array.prototype`
    /// method: an array or tuple, a union with an array arm, or a value whose
    /// type is only known at run time (erased, a type parameter).
    fn is_array_like_receiver_type(&self, ty: smelt_hir::TypeId) -> bool {
        let inner = self.optional_receiver_inner_type(ty);
        match self.ctx.krate.types.get(inner) {
            Some(
                Type::List(_)
                | Type::Tuple(_)
                | Type::Unknown
                | Type::TypeParam { .. }
                | Type::Mapped(_),
            ) => true,
            Some(Type::Union(items)) => items.iter().any(|item| {
                matches!(
                    self.ctx.krate.types.get(*item),
                    Some(
                        Type::List(_)
                            | Type::Tuple(_)
                            | Type::Unknown
                            | Type::TypeParam { .. }
                            | Type::Mapped(_)
                    )
                )
            }),
            _ => false,
        }
    }

    /// Lower callback-heavy TypeScript array methods.
    pub(in crate::lowering) fn list_callback_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return Ok(None);
        };
        if self.is_fast_check_value(&member.object) {
            return Ok(None);
        }
        let op = match member.property.name.as_str() {
            "map" => ListCallbackOp::Map,
            "filter" => ListCallbackOp::Filter,
            "find" => ListCallbackOp::Find,
            "findIndex" => ListCallbackOp::FindIndex,
            "some" => ListCallbackOp::Some,
            "every" => ListCallbackOp::Every,
            "forEach" => ListCallbackOp::ForEach,
            _ => return Ok(None),
        };
        // A member of an imported namespace or an object namespace
        // (`_.map(collection, iteratee)`) is that module's function, not
        // `Array.prototype`: the ordinary call path calls it, typed from its
        // declaration, or through the erased call of an untyped package.
        if self.imported_utility_object(&member.object) {
            return Ok(None);
        }
        // A receiver whose own type declares this method is a user method
        // call, not `Array.prototype`; decide that before the array arity check.
        let Some(mut list) =
            self.list_method_receiver(&member.object, member.property.name.as_str(), body)?
        else {
            return Ok(None);
        };
        let [callback_argument] = call.arguments.as_slice() else {
            // Only an array-like receiver makes this `Array.prototype` (whose
            // second argument is `thisArg`). Any other value with a `map` of a
            // different arity is an ordinary call: a namespace member
            // `P.map(key, value)`, an object's function-valued field.
            if !self.is_array_like_receiver_type(Self::expr_ty(body, list)) {
                return Ok(None);
            }
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "array callback methods require exactly one callback argument",
            ));
        };
        // An untyped value has the `forEach` of whatever it holds (a `Map`'s
        // passes the value and the key): the method call asks it.
        if op == ListCallbackOp::ForEach
            && self.ctx.krate.types.get(Self::expr_ty(body, list)) == Some(&Type::Unknown)
        {
            return Ok(None);
        }
        if op == ListCallbackOp::ForEach {
            let span = self.span(call.span.start, call.span.end);
            if let Some(walked) =
                self.collection_for_each_call(callback_argument, list, span, body)?
            {
                return Ok(Some(walked));
            }
        }
        let list_ty = Self::expr_ty(body, list);
        let list_ty = match self.ctx.krate.types.get(list_ty).cloned() {
            Some(Type::List(_)) => list_ty,
            Some(Type::Tuple(items)) => {
                let item_ty = self.tuple_items_element_type(&items);
                let asserted_ty = self.ctx.krate.types.intern(Type::List(item_ty));
                list = body.push_expr(Expr {
                    kind: ExprKind::TypeAssert { value: list },
                    ty: asserted_ty,
                    span: self.span(member.object.span().start, member.object.span().end),
                });
                asserted_ty
            }
            Some(Type::Union(items))
                if items.iter().any(|item| {
                    matches!(
                        self.ctx.krate.types.get(*item),
                        Some(
                            Type::List(_)
                                | Type::Unknown
                                | Type::TypeParam { .. }
                                | Type::Mapped(_)
                        )
                    )
                }) =>
            {
                let item_ty = self.callback_erase_unless_unknown(
                    list_ty,
                    ErasureReason::ByName,
                    "array callback receiver",
                );
                let asserted_ty = self.ctx.krate.types.intern(Type::List(item_ty));
                list = body.push_expr(Expr {
                    kind: ExprKind::TypeAssert { value: list },
                    ty: asserted_ty,
                    span: self.span(member.object.span().start, member.object.span().end),
                });
                asserted_ty
            }
            _ => {
                let item_ty = self.callback_erase_unless_unknown(
                    list_ty,
                    ErasureReason::ByName,
                    "array callback receiver",
                );
                let asserted_ty = self.ctx.krate.types.intern(Type::List(item_ty));
                list = body.push_expr(Expr {
                    kind: ExprKind::TypeAssert { value: list },
                    ty: asserted_ty,
                    span: self.span(member.object.span().start, member.object.span().end),
                });
                asserted_ty
            }
        };
        let Some(Type::List(list_element_ty)) = self.ctx.krate.types.get(list_ty) else {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "array callback method receiver must be an array",
            ));
        };
        let element_ty = *list_element_ty;
        let index_ty = self.ctx.krate.types.intern(Type::Float);
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);
        // not a new erasure: an `unknown` return hint means "no hint" to
        // closure-body lowering; a return that stays erased is recorded in
        // `callback_argument_with_return_hint`.
        let unknown_ty = self.unknown_type(NotNewErasure::NoHint);
        let fallback_return_ty = match op {
            ListCallbackOp::Map | ListCallbackOp::FlatMap => unknown_ty,
            ListCallbackOp::Filter
            | ListCallbackOp::Find
            | ListCallbackOp::FindIndex
            | ListCallbackOp::FindLast
            | ListCallbackOp::FindLastIndex
            | ListCallbackOp::Some
            | ListCallbackOp::Every => bool_ty,
            ListCallbackOp::ForEach => self.ctx.krate.types.intern(Type::UNDEFINED),
        };
        let callback_param_tys = [element_ty, index_ty, list_ty];
        self.type_rest_from_fixed_arguments(callback_argument, &callback_param_tys);
        // What lowering the argument has to run first (a factory's result it
        // binds) runs after the receiver is evaluated.
        let span = self.span(call.span.start, call.span.end);
        let before_call = body.push_block(span);
        let callback = self.with_stmt_block(before_call, |this| {
            if matches!(
                op,
                ListCallbackOp::Filter
                    | ListCallbackOp::Find
                    | ListCallbackOp::FindIndex
                    | ListCallbackOp::FindLast
                    | ListCallbackOp::FindLastIndex
                    | ListCallbackOp::Some
                    | ListCallbackOp::Every
            ) {
                this.truthy_callback_argument_with_return_hint(
                    callback_argument,
                    &callback_param_tys,
                    "array callback",
                    body,
                )
            } else {
                this.callback_argument_with_return_hint(
                    callback_argument,
                    &callback_param_tys,
                    fallback_return_ty,
                    "array callback",
                    body,
                )
            }
        })?;
        let bound = body
            .block_at_mut(before_call)
            .map_or_default(|entry| std::mem::take(&mut entry.stmts));
        // A list in a `const` is the same one afterwards. A parameter counts
        // as immutable even where the function assigns it.
        let settled = body.expr_at(list).is_some_and(|expr| {
            matches!(expr.kind, ExprKind::Local(local)
                if !body.params.contains(&local)
                    && body.local_at(local).is_some_and(|decl| !decl.mutable))
        });
        if !bound.is_empty() && settled {
            let sink = self.stmt_sink_block(body);
            if let Some(entry) = body.block_at_mut(sink) {
                entry.stmts.extend(bound);
            }
        } else if !bound.is_empty() {
            let sink = self.stmt_sink_block(body);
            let receiver = self.evaluated_once("__smelt_receiver", list, span, body, sink);
            list = body.push_expr(Expr {
                kind: ExprKind::Local(receiver),
                ty: list_ty,
                span,
            });
            if let Some(entry) = body.block_at_mut(sink) {
                entry.stmts.extend(bound);
            }
        }
        let ty = match op {
            ListCallbackOp::Map => self.ctx.krate.types.intern(Type::List(callback.return_ty)),
            ListCallbackOp::Filter => {
                self.require_callback_ty(callback.return_ty, bool_ty, call, "array filter")?;
                list_ty
            }
            ListCallbackOp::Find => {
                self.require_callback_ty(callback.return_ty, bool_ty, call, "array find")?;
                self.ctx
                    .krate
                    .types
                    .intern(Type::Optional(element_ty, smelt_hir::Absence::Undefined))
            }
            ListCallbackOp::FindIndex => {
                self.require_callback_ty(callback.return_ty, bool_ty, call, "array findIndex")?;
                self.ctx.krate.types.intern(Type::Float)
            }
            ListCallbackOp::FindLast => {
                self.require_callback_ty(callback.return_ty, bool_ty, call, "array findLast")?;
                self.ctx
                    .krate
                    .types
                    .intern(Type::Optional(element_ty, smelt_hir::Absence::Undefined))
            }
            ListCallbackOp::FindLastIndex => {
                self.require_callback_ty(callback.return_ty, bool_ty, call, "array findLastIndex")?;
                self.ctx.krate.types.intern(Type::Float)
            }
            ListCallbackOp::Some => {
                self.require_callback_ty(callback.return_ty, bool_ty, call, "array some")?;
                bool_ty
            }
            ListCallbackOp::Every => {
                self.require_callback_ty(callback.return_ty, bool_ty, call, "array every")?;
                bool_ty
            }
            ListCallbackOp::ForEach => self.ctx.krate.types.intern(Type::UNDEFINED),
            ListCallbackOp::FlatMap => {
                let Some(Type::List(item_ty)) = self.ctx.krate.types.get(callback.return_ty) else {
                    return Err(SmeltError::unsupported(
                        self.span(call.span.start, call.span.end),
                        "array flatMap callback must return an array",
                    ));
                };
                self.ctx.krate.types.intern(Type::List(*item_ty))
            }
        };
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::ListCallback {
                op,
                walk: smelt_hir::ListWalk::Method,
                list,
                callback: callback.expr,
            },
            ty,
            span: self.span(call.span.start, call.span.end),
        })))
    }

    /// Lower `Array.prototype.reduce` and `reduceRight`, including element-typed
    /// calls without an initial value.
    ///
    /// Both share one lowering: `reduceRight` is the same typed fold with the
    /// iteration direction reversed (`ExprKind::ListReduce::from_right`), so the
    /// accumulator, element and index parameters keep their concrete types.
    pub(in crate::lowering) fn list_reduce_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return Ok(None);
        };
        let from_right = match member.property.name.as_str() {
            "reduce" => false,
            "reduceRight" => true,
            _ => return Ok(None),
        };
        // A star-imported namespace owns its exported `reduce` function. Its
        // callback contract may differ from `Array.prototype.reduce` (for
        // example, an async reducer returning `Promise<T>`), so leave opaque
        // imports to generic namespace-call lowering. Locally registered
        // utility objects can still use the modeled static reduce form below.
        if matches!(
            &member.object,
            Expression::Identifier(object)
                if self.names_import_namespace(object.name.as_str())
        ) {
            return Ok(None);
        }
        if self.receiver_statically_declares_method(
            &member.object,
            member.property.name.as_str(),
            body,
        ) {
            return Ok(None);
        }
        if Self::is_static_reduce_utility_call(call) {
            return self.static_reduce_utility_call(call, body, member, from_right);
        }
        // A user class declaring its own `reduce`/`reduceRight` owns the call.
        let Some(list) =
            self.list_method_receiver(&member.object, member.property.name.as_str(), body)?
        else {
            return Ok(None);
        };
        let ([callback_argument] | [callback_argument, _]) = call.arguments.as_slice() else {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "array reduce requires callback and at most one initial value",
            ));
        };
        let list_span = member.object.span();
        self.lower_list_reduce(
            call,
            body,
            list,
            list_span.start,
            list_span.end,
            callback_argument,
            call.arguments.get(1),
            from_right,
        )
    }

    /// Check whether a `reduce` call is the utility form `ns.reduce(value, callback, initial?)`.
    pub(in crate::lowering) fn is_static_reduce_utility_call(
        call: &oxc::ast::ast::CallExpression<'_>,
    ) -> bool {
        match call.arguments.as_slice() {
            [first, _, _] => !Self::argument_is_callback_like(first),
            [first, second] => {
                !Self::argument_is_callback_like(first) && Self::argument_is_callback_like(second)
            }
            _ => false,
        }
    }

    /// Return true for argument nodes that represent callback values directly.
    pub(in crate::lowering) fn argument_is_callback_like(argument: &Argument<'_>) -> bool {
        match argument {
            Argument::ArrowFunctionExpression(_) | Argument::FunctionExpression(_) => true,
            Argument::TSAsExpression(as_expr) => {
                Self::expression_is_callback_like(&as_expr.expression)
            }
            Argument::TSTypeAssertion(assertion) => {
                Self::expression_is_callback_like(&assertion.expression)
            }
            Argument::TSSatisfiesExpression(satisfies) => {
                Self::expression_is_callback_like(&satisfies.expression)
            }
            Argument::TSNonNullExpression(non_null) => {
                Self::expression_is_callback_like(&non_null.expression)
            }
            _ => false,
        }
    }

    /// Return true for expression nodes that represent callback values directly.
    pub(in crate::lowering) fn expression_is_callback_like(expression: &Expression<'_>) -> bool {
        match expression {
            Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_) => true,
            Expression::ParenthesizedExpression(parenthesized) => {
                Self::expression_is_callback_like(&parenthesized.expression)
            }
            Expression::TSAsExpression(as_expr) => {
                Self::expression_is_callback_like(&as_expr.expression)
            }
            Expression::TSTypeAssertion(assertion) => {
                Self::expression_is_callback_like(&assertion.expression)
            }
            Expression::TSSatisfiesExpression(satisfies) => {
                Self::expression_is_callback_like(&satisfies.expression)
            }
            Expression::TSNonNullExpression(non_null) => {
                Self::expression_is_callback_like(&non_null.expression)
            }
            _ => false,
        }
    }

    /// Lower utility-style `reduce(collection, callback, initial?)` calls.
    ///
    /// `from_right` is set for the `reduceRight(collection, callback, initial?)`
    /// spelling and carries the reversed fold direction into a list collection.
    pub(in crate::lowering) fn static_reduce_utility_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
        from_right: bool,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let [collection_arg, callback_arg, rest @ ..] = call.arguments.as_slice() else {
            return Ok(None);
        };
        if rest.len() > 1 {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "array reduce requires callback and at most one initial value",
            ));
        }
        let collection = self.argument(collection_arg, body)?;
        let collection_ty = Self::expr_ty(body, collection);
        if matches!(
            self.ctx.krate.types.get(collection_ty),
            Some(Type::List(_) | Type::Tuple(_))
        ) {
            return self.lower_list_reduce(
                call,
                body,
                collection,
                collection_arg.span().start,
                collection_arg.span().end,
                callback_arg,
                rest.first(),
                from_right,
            );
        }
        let initial = if let Some(initial_arg) = rest.first() {
            self.argument(initial_arg, body)?
        } else {
            let ty = self.callback_erase_unless_unknown(
                collection_ty,
                ErasureReason::ByName,
                "reduce collection",
            );
            body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::None),
                ty,
                span: self.span(call.span.start, call.span.end),
            })
        };
        let _ = self.argument(callback_arg, body)?;
        let _ = self.expression(&member.object, body)?;
        Ok(Some(initial))
    }

    /// Lower a normalized array-reduce receiver and callback pair.
    ///
    /// `from_right` selects `reduceRight`'s last-to-first iteration; the typing
    /// of the accumulator, element, index and array callback parameters is the
    /// same in both directions.
    pub(in crate::lowering) fn lower_list_reduce(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
        mut list: smelt_hir::ExprId,
        list_span_start: u32,
        list_span_end: u32,
        callback_argument: &Argument<'_>,
        initial_argument: Option<&Argument<'_>>,
        from_right: bool,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let mut list_ty = Self::expr_ty(body, list);
        let element_ty =
            if let Some(Type::List(list_element_ty)) = self.ctx.krate.types.get(list_ty) {
                *list_element_ty
            } else if let Some(Type::Tuple(items)) = self.ctx.krate.types.get(list_ty).cloned() {
                let item_ty = self.flattened_tuple_item_type(items);
                let asserted_ty = self.ctx.krate.types.intern(Type::List(item_ty));
                list = body.push_expr(Expr {
                    kind: ExprKind::TypeAssert { value: list },
                    ty: asserted_ty,
                    span: self.span(list_span_start, list_span_end),
                });
                list_ty = asserted_ty;
                item_ty
            } else {
                let item_ty = self.callback_erase_unless_unknown(
                    list_ty,
                    ErasureReason::ByName,
                    "reduce receiver",
                );
                let asserted_ty = self.ctx.krate.types.intern(Type::List(item_ty));
                list = body.push_expr(Expr {
                    kind: ExprKind::TypeAssert { value: list },
                    ty: asserted_ty,
                    span: self.span(list_span_start, list_span_end),
                });
                list_ty = asserted_ty;
                item_ty
            };
        let mut initial = if let Some(initial_argument) = initial_argument {
            Some(self.argument(initial_argument, body)?)
        } else {
            None
        };
        // The accumulator seed type: an explicit `reduce<U>(cb, initial)` type
        // argument, else the initial value's type, or (with no initial) the
        // element type, which seeds the fold from the first element.
        //
        // The explicit `U` is the accumulator TypeScript checked the callback
        // against: `xs.reduce<T | undefined>((m, x) => .., undefined)` folds a
        // `T | undefined`, not the `undefined` the seed alone spells. Typing
        // it from the seed made `m === undefined` a constant `true` and the
        // fold answered `undefined` for every list (requirement: the fold
        // carries `U`; the seed is coerced into it below).
        let explicit_accumulator_ty = match (
            initial,
            call.type_arguments
                .as_ref()
                .map(|args| args.params.as_slice()),
        ) {
            (Some(_), Some([accumulator])) => Some(self.ts_type_to_hir(accumulator)?),
            _ => None,
        };
        let seed_ty = explicit_accumulator_ty
            .unwrap_or_else(|| initial.map_or(element_ty, |initial| Self::expr_ty(body, initial)));
        let index_ty = self.ctx.krate.types.intern(Type::Float);
        // Contextual callback parameter types `(acc, cur, index, array)`. The
        // arrow path lowers its body with `seed_ty` as the return hint; the
        // named path resolves the accumulator type from the callback's own
        // declared signature via `reduce_accumulator_ty` below.
        let callback_param_tys = [seed_ty, element_ty, index_ty, list_ty];
        self.type_rest_from_fixed_arguments(callback_argument, &callback_param_tys);
        let (callback_expr, accumulator_ty) = if let Argument::ArrowFunctionExpression(arrow) =
            callback_argument
            && (arrow.params.rest.is_none()
                || self
                    .tuple_rest_arrows
                    .contains_key(&(arrow.params.span.start, arrow.params.span.end)))
        {
            let callback_expr =
                self.arrow_closure_body_expr(arrow, &callback_param_tys, seed_ty, body)?;
            (callback_expr, seed_ty)
        } else {
            let callback = self.callback_argument(
                callback_argument,
                &callback_param_tys,
                "array reduce",
                body,
            )?;
            // TypeScript threads the accumulator type `U` through
            // `reduce<U>(cb: (acc: U, cur, i, arr) => U, initial: U): U`,
            // unifying it from the callback's declared accumulator parameter,
            // its return type, and the initial value. When a named/opaque
            // callback's declared return type is not identical to the seed
            // but the two statically reconcile (concrete unions, optionals,
            // `unknown`/generic surfaces, numeric widening), pick `U` and coerce
            // the seed/callback result into it in the emitter, rather than
            // rejecting the reduce.
            let declared_acc_ty = self.callback_declared_accumulator_ty(callback.expr, body);
            let accumulator_ty = self.reduce_accumulator_ty(
                seed_ty,
                declared_acc_ty,
                callback.return_ty,
                call,
                initial.is_some(),
            )?;
            (callback.expr, accumulator_ty)
        };
        // When the accumulator type was widened past the seed's own type, coerce
        // the initial value into it so the emitted fold seeds with the exact
        // destination type (the emitter injects concrete-union members, boxes
        // into optionals, etc. through the same `TypeAssert` coercion seam other
        // array callbacks use for element-type coercions).
        if let (Some(initial_expr), Some(initial_argument)) = (initial.as_mut(), initial_argument)
            && Self::expr_ty(body, *initial_expr) != accumulator_ty
        {
            *initial_expr = body.push_expr(Expr {
                kind: ExprKind::TypeAssert {
                    value: *initial_expr,
                },
                ty: accumulator_ty,
                span: self.span(initial_argument.span().start, initial_argument.span().end),
            });
        }
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::ListReduce {
                list,
                initial,
                callback: callback_expr,
                from_right,
            },
            ty: accumulator_ty,
            span: self.span(call.span.start, call.span.end),
        })))
    }

    /// Return a callback expression's declared accumulator (first) parameter type.
    ///
    /// A named or local reduce callback lowers to a value whose HIR type is its
    /// declared `Type::Function`; its first parameter is the accumulator slot
    /// `acc`. This surfaces that type so [`Self::reduce_accumulator_ty`] can use
    /// the callback's declared accumulator as the reduce result type `U` when it
    /// is wider than the seed. Returns `None` when the callback is not a plain
    /// function value (e.g. an opaque erased value with no static signature).
    fn callback_declared_accumulator_ty(
        &self,
        callback_expr: smelt_hir::ExprId,
        body: &Body,
    ) -> Option<smelt_hir::TypeId> {
        let ty = Self::expr_ty(body, callback_expr);
        match self
            .ctx
            .krate
            .types
            .get(self.type_param_constraint_or_self(ty))
        {
            Some(Type::Function(function)) => function.params.first().copied(),
            _ => None,
        }
    }

    /// Reconcile the reduce accumulator type from the seed and callback types.
    ///
    /// `reduce` threads an accumulator of a single type `U` through the fold: the
    /// initial value, every callback result, and the final result all have type
    /// `U`. `U` is unified from the seed (the initial value's type, or the
    /// element type when there is no initial), the callback's declared
    /// accumulator (first) parameter type, and the callback's return type. This
    /// picks `U` and lets the emitter coerce the seed and each callback result
    /// into it:
    ///
    /// - When the seed already equals the callback return type (the common case),
    ///   `U` is that type unchanged.
    /// - Otherwise, when the callback declares an accumulator parameter type that
    ///   both the seed and the return type are assignable to — e.g.
    ///   `step(acc: string | number, x): number` folded from `"seed"` — that
    ///   declared type is `U`. This matches how TypeScript resolves `reduce<U>`.
    /// - Failing a usable declared parameter, the seed and return type are
    ///   reconciled through the shared conditional-branch reconciler
    ///   ([`Self::conditional_branch_type`]: numeric widening, list element
    ///   unification, concrete unions). A genuinely irreconcilable pair surfaces
    ///   the "array reduce callback returns an unsupported type" error.
    ///
    /// With no initial value the fold seeds from the first element, so the
    /// accumulator must stay the element type: a widening callback return is
    /// rejected because there is no seed to coerce into the wider type.
    fn reduce_accumulator_ty(
        &mut self,
        seed_ty: smelt_hir::TypeId,
        declared_acc_ty: Option<smelt_hir::TypeId>,
        callback_return_ty: smelt_hir::TypeId,
        call: &oxc::ast::ast::CallExpression<'_>,
        has_initial: bool,
    ) -> Result<smelt_hir::TypeId, SmeltError> {
        if seed_ty == callback_return_ty {
            return Ok(seed_ty);
        }
        if has_initial {
            // Prefer the callback's declared accumulator type when both the seed
            // and the return type flow into it: that is exactly TypeScript's `U`.
            if let Some(declared_acc_ty) = declared_acc_ty
                && declared_acc_ty != seed_ty
                && self.type_assignable_to(seed_ty, declared_acc_ty)
                && self.type_assignable_to(callback_return_ty, declared_acc_ty)
            {
                return Ok(declared_acc_ty);
            }
            // A callback with no distinct declared accumulator (or an opaque one)
            // whose return type simply subsumes the seed uses the return type.
            if self.type_assignable_to(seed_ty, callback_return_ty) {
                return Ok(callback_return_ty);
            }
            // Fall back to the shared reconciler; only accept a result the
            // callback result can be coerced into (its own return type flows in
            // by construction, so require the seed to as well).
            if let Ok(reconciled) = self.conditional_branch_type(
                seed_ty,
                callback_return_ty,
                None,
                call.span.start,
                call.span.end,
            ) && self.type_assignable_to(callback_return_ty, reconciled)
                && self.type_assignable_to(seed_ty, reconciled)
            {
                return Ok(reconciled);
            }
        }
        self.require_callback_ty(callback_return_ty, seed_ty, call, "array reduce")?;
        Ok(seed_ty)
    }
}
