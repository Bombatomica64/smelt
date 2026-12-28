//! `Iterable<T>` values: the re-iterable, lazy carrier of the lib interface.
//!
//! TypeScript's `Iterable<T>` is the interface `{ [Symbol.iterator](): Iterator<T> }`.
//! Smelt lowers a one-method interface as that method, so an `Iterable<T>` is
//! the function `() => Iterator<T>` (`SmeltGenerator<T, (), ()>` answered by an
//! `Rc<dyn Fn()>`), here called the iterable's *thunk*:
//!
//! * a value of another type in an `Iterable<T>` slot (an argument, a return,
//!   an annotated binding) becomes a thunk over it ([`ModuleBuilder::iterable_at_slot`]):
//!   each call answers a fresh iterator over the value, an array's live element
//!   iterator, a `Set`'s members, a `Map`'s entries, a string's code points, a
//!   class's `[Symbol.iterator]()`, or the generator itself (a generator is its
//!   own iterator, so iterating it twice finds it exhausted, as in JavaScript);
//! * every consumer of an iterable (`for...of`, spread, `Array.from`, `new Set`,
//!   `new Map`, destructuring, `yield*`) reaches it through `iteration_generator`,
//!   which calls the thunk for the iterator it drives.
//!
//! Requirements (`docs/design/iterator-protocol.md`, "`Iterable<T>`"): the
//! element type is the one the source declares; nothing is drained at the
//! call, so an infinite iterable works and its side effects interleave with
//! the consumer's as in Node; iterating the value again starts a new iterator
//! (an array restarts). Like every interface-typed value, the thunk is not the
//! object it was made from (`Array.isArray` of it is `false`).

use crate::SmeltError;
use crate::lowering::ModuleBuilder;
use crate::lowering::erasure::NotNewErasure;
use smelt_hir::type_normalize::{peel_optional, rebuild_optional};
use smelt_hir::{
    Body, CaptureMode, ClosureCapture, ClosureExpr, ClosureThis, DictProjectionOp, Expr, ExprId,
    ExprKind, FunctionType, ListProjectionOp, Literal, LocalDecl, Param, Span, Type, TypeId,
};

impl ModuleBuilder<'_> {
    /// `value` converted for a slot typed `hint` as the iteration protocol
    /// converts it: an `Iterable<T>` slot takes a thunk over the value
    /// ([`Self::iterable_at_slot`]); an `Iterator<T>` or array slot takes
    /// what `iterator_value_at_slot` makes of it (the adapter over a
    /// hand-written iterator, an iterable drained into the array).
    ///
    /// # Errors
    /// As the two conversions.
    pub(in crate::lowering) fn protocol_value_at_slot(
        &mut self,
        value: ExprId,
        hint: Option<TypeId>,
        body: &mut Body,
    ) -> Result<ExprId, SmeltError> {
        let present_hint = hint.map(|slot| self.optional_receiver_inner_type(slot));
        let value = self.statics_frame_at_constructor_slot(value, present_hint, body)?;
        if let Some(thunk) = present_hint
            && self.iterable_thunk_iterator(thunk).is_some()
        {
            return self.iterable_at_optional_slot(value, thunk, body);
        }
        if let Some(hint) = hint
            && let Some(adapted) = self.callback_iterable_at_slot(value, hint, body)?
        {
            return Ok(adapted);
        }
        self.iterator_value_at_slot(value, hint, body)
    }

    /// `value` in a slot of the iterable type `thunk`, or in an optional one
    /// (`entries?: Iterable<T> | null`): a present value converts
    /// ([`Self::iterable_at_slot`]), an absent one stays the absence it is.
    ///
    /// # Errors
    /// As [`Self::iterable_at_slot`].
    fn iterable_at_optional_slot(
        &mut self,
        value: ExprId,
        thunk: TypeId,
        body: &mut Body,
    ) -> Result<ExprId, SmeltError> {
        let span = Self::body_expr_span(body, value);
        let value_ty = Self::expr_ty(body, value);
        let (present_ty, undefined, null) = peel_optional(&self.ctx.krate.types, value_ty);
        if self
            .ctx
            .krate
            .types
            .get(present_ty)
            .is_some_and(Type::is_bare_absent)
            || present_ty == thunk
        {
            return Ok(value);
        }
        if present_ty == value_ty {
            let object = self
                .erased_protocol_object(value, span, body)
                .unwrap_or(value);
            return Ok(self.iterable_at_slot(object, thunk, body)?.unwrap_or(value));
        }
        let present = body.push_expr(Expr {
            kind: ExprKind::TypeAssert { value },
            ty: present_ty,
            span,
        });
        let Some(converted) = self.iterable_at_slot(present, thunk, body)? else {
            return Ok(value);
        };
        let converted_ty = Self::expr_ty(body, converted);
        let result_ty = rebuild_optional(&mut self.ctx.krate.types, converted_ty, undefined, null);
        let source_span = oxc::span::Span::new(span.start, span.end);
        let absent = |this: &mut Self, literal, ty: Type, arena: &mut Body| {
            let absent_ty = this.ctx.krate.types.intern(ty);
            arena.push_expr(Expr {
                kind: ExprKind::Literal(literal),
                ty: absent_ty,
                span,
            })
        };
        let nothing = if null {
            absent(self, Literal::None, Type::NULL, body)
        } else {
            absent(self, Literal::Undefined, Type::UNDEFINED, body)
        };
        let missing = if null && undefined {
            // Which absence it is stays observable (`entries === null`).
            let is_null = self.comparison_expr(
                smelt_hir::BinOp::JsStrictEq,
                value,
                nothing,
                source_span,
                body,
            );
            let not_given = absent(self, Literal::Undefined, Type::UNDEFINED, body);
            body.push_expr(Expr {
                kind: ExprKind::Conditional {
                    cond: is_null,
                    then_expr: nothing,
                    else_expr: not_given,
                },
                ty: result_ty,
                span,
            })
        } else {
            nothing
        };
        Ok(self.where_present(value, converted, (missing, result_ty), source_span, body))
    }

    /// A function `value` for a slot typed `(..) => Iterable<T>` (`hint`)
    /// whose result is something else Smelt iterates (`() => [true, false]`
    /// for `mk: () => Iterable<T>`): the function adapted to answer the
    /// slot's iterable, each call's result converted as a value for an
    /// `Iterable<T>` slot is ([`Self::iterable_at_slot`]), so a generic slot
    /// takes the result's own element type. The adapter keeps the value's
    /// parameters. `None` when the slot answers no iterable, or the value
    /// already answers one (or a thunk, or an erased value), or is a
    /// function whose call may throw, is async or has a rest parameter.
    ///
    /// Requirements: behavior — the callback runs once per call of the
    /// adapter, when the callee calls it, and its result is iterated lazily
    /// as any `Iterable<T>` value is; type preservation — the element type
    /// is the result's own, never erased.
    ///
    /// # Errors
    /// As [`Self::iterable_at_slot`].
    fn callback_iterable_at_slot(
        &mut self,
        value: ExprId,
        hint: TypeId,
        body: &mut Body,
    ) -> Result<Option<ExprId>, SmeltError> {
        let Some(Type::Function(slot)) = self.ctx.krate.types.get(hint).cloned() else {
            return Ok(None);
        };
        if self.iterable_thunk_iterator(slot.return_ty).is_none() {
            return Ok(None);
        }
        let value_ty = Self::expr_ty(body, value);
        let Some(Type::Function(given)) = self.ctx.krate.types.get(value_ty).cloned() else {
            return Ok(None);
        };
        if given.return_ty == slot.return_ty
            || given.rest.is_some()
            || given.is_async
            || given.may_throw
            || matches!(
                self.ctx.krate.types.get(given.return_ty),
                Some(Type::Function(_) | Type::Unknown)
            )
        {
            return Ok(None);
        }
        let span = Self::body_expr_span(body, value);
        let source_symbol = self.intern_synthesized_name("__smelt_iterable_callback");
        // The forwarding function: captures the callback, calls it with its own
        // arguments, and converts the result for the slot's `Iterable<T>`.
        let mut call_body = Body::new(None, span);
        let captured = call_body.push_local(LocalDecl {
            name: Some(source_symbol),
            ty: value_ty,
            mutable: false,
            span,
        });
        let mut params = Vec::new();
        let mut args = Vec::new();
        for (index, param_ty) in given.params.iter().enumerate() {
            let name = self.intern_synthesized_name(&format!("__smelt_iterable_arg{index}"));
            let local = call_body.push_local(LocalDecl {
                name: Some(name),
                ty: *param_ty,
                mutable: false,
                span,
            });
            call_body.params.push(local);
            params.push(Param {
                name,
                local,
                ty: *param_ty,
                span,
            });
            args.push(call_body.push_expr(Expr {
                kind: ExprKind::Local(local),
                ty: *param_ty,
                span,
            }));
        }
        let callee = call_body.push_expr(Expr {
            kind: ExprKind::Local(captured),
            ty: value_ty,
            span,
        });
        let result = call_body.push_expr(Expr {
            kind: ExprKind::ClosureCall { callee, args },
            ty: given.return_ty,
            span,
        });
        let Some(iterable) = self.iterable_at_slot(result, slot.return_ty, &mut call_body)? else {
            return Ok(None);
        };
        let iterable_ty = Self::expr_ty(&call_body, iterable);
        if let Some(root) = call_body.blocks.first_mut() {
            root.tail = Some(iterable);
        }
        let call_body = self.ctx.krate.push_body(call_body);
        let forwarding_ty = self.ctx.krate.types.intern(Type::Function(FunctionType {
            params: given.params.clone(),
            rest: None,
            required_params: given.required_params,
            mutable_params: Vec::new(),
            return_ty: iterable_ty,
            is_async: false,
            may_throw: false,
        }));
        // The adapter: `(callback) => forwarding`, called at once on the value,
        // so the callback is evaluated once, where the slot is.
        let mut adapter = Body::new(None, span);
        let source_param = adapter.push_local(LocalDecl {
            name: Some(source_symbol),
            ty: value_ty,
            mutable: false,
            span,
        });
        adapter.params.push(source_param);
        let forwarding = adapter.push_expr(Expr {
            kind: ExprKind::Closure(ClosureExpr {
                params,
                rest: None,
                required_params: given.required_params,
                return_ty: iterable_ty,
                captures: vec![ClosureCapture {
                    source_local: source_param,
                    body_local: Some(captured),
                    symbol: source_symbol,
                    ty: value_ty,
                    mode: CaptureMode::ByValue,
                }],
                body: call_body,
                name: None,
                length: None,
                function_item: None,
                this_binding: ClosureThis::Own,
                span,
            }),
            ty: forwarding_ty,
            span,
        });
        if let Some(root) = adapter.blocks.first_mut() {
            root.tail = Some(forwarding);
        }
        let adapter_body = self.ctx.krate.push_body(adapter);
        let adapter_ty = self.ctx.krate.types.intern(Type::Function(FunctionType {
            params: vec![value_ty],
            rest: None,
            required_params: Some(1),
            mutable_params: Vec::new(),
            return_ty: forwarding_ty,
            is_async: false,
            may_throw: false,
        }));
        let adapter_closure = body.push_expr(Expr {
            kind: ExprKind::Closure(ClosureExpr {
                params: vec![Param {
                    name: source_symbol,
                    local: source_param,
                    ty: value_ty,
                    span,
                }],
                rest: None,
                required_params: Some(1),
                return_ty: forwarding_ty,
                captures: Vec::new(),
                body: adapter_body,
                name: None,
                length: None,
                function_item: None,
                this_binding: ClosureThis::Own,
                span,
            }),
            ty: adapter_ty,
            span,
        });
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::ClosureCall {
                callee: adapter_closure,
                args: vec![value],
            },
            ty: forwarding_ty,
            span,
        })))
    }

    /// `member` as a member of a union with an array arm
    /// (`ArrayLike<T> | Iterable<T>`) or of an intersection
    /// (`P & Iterable<P>`): an iterable thunk reads as the array `T[]`, the
    /// representation `Iterable<T>` had before it became lazy, so the union
    /// collapses to its array arm and the intersection keeps its shape. A
    /// value converted for such a slot is drained into the array there (no
    /// laziness); a union of an array with a function value, or an
    /// intersection with one, would otherwise have no concrete
    /// representation and erase. Any other member is returned unchanged.
    pub(in crate::lowering) fn iterable_member_as_array(&mut self, member: TypeId) -> TypeId {
        match self
            .iterable_thunk_iterator(member)
            .map(|iterator| self.ctx.krate.types.get(iterator).cloned())
        {
            Some(Some(Type::Generator { yield_ty, .. })) => {
                self.ctx.krate.types.intern(Type::List(yield_ty))
            }
            _ => member,
        }
    }

    /// The type hint a value for a slot typed `hint` is lowered with: `T[]`
    /// for an `Iterable<T>` slot, so a literal takes its element types from
    /// `T` (`[["a", 1]]` as `[string, number][]`) before
    /// [`Self::iterable_at_slot`] converts it; `hint` itself otherwise.
    pub(in crate::lowering) fn iterable_shape_hint(&mut self, hint: TypeId) -> TypeId {
        let (present, undefined, null) = peel_optional(&self.ctx.krate.types, hint);
        let list = self.iterable_member_as_array(present);
        if list == present {
            return hint;
        }
        rebuild_optional(&mut self.ctx.krate.types, list, undefined, null)
    }

    /// [`Self::iterable_shape_hint`] of the slot `hint` for `expression`. A
    /// ternary is asked for the slot itself: each arm takes its own hint from it,
    /// and converts by itself (`c ? list : new Set()`).
    pub(in crate::lowering) fn literal_shape_hint(
        &mut self,
        expression: &oxc::ast::ast::Expression<'_>,
        hint: Option<TypeId>,
    ) -> Option<TypeId> {
        let ternary = matches!(
            crate::lowering::peel::peel(expression, crate::lowering::peel::Wrappers::Parens),
            oxc::ast::ast::Expression::ConditionalExpression(_)
        );
        hint.map(|slot| {
            if ternary {
                slot
            } else {
                self.iterable_shape_hint(slot)
            }
        })
    }

    /// A fresh iterator over `value`, as its `[Symbol.iterator]()` answers it:
    /// the thunk's call for an iterable, the generator itself, a live
    /// iterator over an array, a `Set`'s members or a `Map`'s entries, a
    /// string's code points, a class's `[Symbol.iterator]()`, or whichever of
    /// these the arm a union value holds has. `None` for a value Smelt does not
    /// iterate this way (an erased one).
    ///
    /// # Errors
    /// As `iteration_generator`, for a class whose iterator is not typed.
    pub(in crate::lowering) fn fresh_iterator(
        &mut self,
        value: ExprId,
        span: Span,
        body: &mut Body,
    ) -> Result<Option<ExprId>, SmeltError> {
        let value_ty = Self::expr_ty(body, value);
        let iterator = |this: &mut Self, arena: &mut Body, kind, item| {
            let ty = this.collection_iterator_type(item);
            arena.push_expr(Expr { kind, ty, span })
        };
        Ok(match self.ctx.krate.types.get(value_ty).cloned() {
            Some(Type::Generator {
                is_async: false, ..
            }) => Some(value),
            Some(Type::List(item)) => {
                Some(self.list_iterator(ListProjectionOp::Values, value, item, span, body))
            }
            Some(Type::Set(item)) => Some(iterator(
                self,
                body,
                ExprKind::CollectionIterator {
                    op: DictProjectionOp::Values,
                    set: true,
                    checked: false,
                    collection: value,
                },
                item,
            )),
            Some(Type::Dict(key, entry) | Type::JsMap(key, entry)) => {
                let pair = self.ctx.krate.types.intern(Type::Tuple(vec![key, entry]));
                Some(iterator(
                    self,
                    body,
                    ExprKind::CollectionIterator {
                        op: DictProjectionOp::Entries,
                        set: false,
                        checked: false,
                        collection: value,
                    },
                    pair,
                ))
            }
            Some(Type::String) => {
                let string_ty = self.ctx.krate.types.intern(Type::String);
                let chars_ty = self.ctx.krate.types.intern(Type::List(string_ty));
                let chars = body.push_expr(Expr {
                    kind: ExprKind::StringChars { haystack: value },
                    ty: chars_ty,
                    span,
                });
                Some(self.list_iterator(ListProjectionOp::Values, chars, string_ty, span, body))
            }
            // A typed array iterates its decoded elements.
            Some(Type::Class { .. })
                if let Some(elements) = self.typed_array_spread_list(value, span, body) =>
            {
                let float_ty = self.ctx.krate.types.intern(Type::Float);
                Some(self.list_iterator(ListProjectionOp::Values, elements, float_ty, span, body))
            }
            _ => self.iteration_generator(value, span, body)?,
        })
    }

    /// The iterator `yield*` delegates to for the union `value`, none of whose
    /// arms completes with a value of its own (only a generator's `return` does,
    /// which `yield*` answers). `None` for any other value.
    ///
    /// # Errors
    /// As [`Self::fresh_iterator`].
    pub(in crate::lowering) fn delegated_union(
        &mut self,
        value: ExprId,
        span: Span,
        body: &mut Body,
    ) -> Result<Option<ExprId>, SmeltError> {
        let types = &self.ctx.krate.types;
        let completes_with_nothing = |arm: &TypeId| match types.get(*arm) {
            Some(Type::Generator {
                is_async,
                return_ty,
                ..
            }) => !is_async && matches!(types.get(*return_ty), Some(Type::None(_))),
            _ => true,
        };
        match types.get(Self::expr_ty(body, value)) {
            Some(Type::Union(arms)) if arms.iter().all(completes_with_nothing) => {
                self.iteration_generator(value, span, body)
            }
            _ => Ok(None),
        }
    }

    /// `value`, the other operand of a join (`entries ?? []`, `c ? entries :
    /// list`) with an iterable of the type `thunk`, as that iterable: TypeScript
    /// joins the two to `Iterable<T>` where `value` iterates the same `T`.
    /// `None` when it does not, or `thunk` is no iterable's type.
    ///
    /// # Errors
    /// As [`Self::iterable_at_slot`].
    pub(in crate::lowering) fn iterable_beside(
        &mut self,
        value: ExprId,
        thunk: TypeId,
        body: &mut Body,
    ) -> Result<Option<ExprId>, SmeltError> {
        let Some(&Type::Generator { yield_ty, .. }) = self
            .iterable_thunk_iterator(thunk)
            .and_then(|iterator| self.ctx.krate.types.get(iterator))
        else {
            return Ok(None);
        };
        let value_ty = Self::expr_ty(body, value);
        let item = match self.ctx.krate.types.get(value_ty).cloned() {
            Some(Type::List(item) | Type::Set(item)) => item,
            Some(Type::JsMap(key, entry)) => {
                self.ctx.krate.types.intern(Type::Tuple(vec![key, entry]))
            }
            Some(Type::String) => value_ty,
            Some(Type::Generator {
                is_async: false,
                yield_ty: item,
                ..
            }) => item,
            _ => return Ok(None),
        };
        if item != yield_ty {
            return Ok(None);
        }
        let seen = self.iterable_at_slot(value, thunk, body)?;
        Ok(seen.filter(|converted| Self::expr_ty(body, *converted) == thunk))
    }

    /// A fresh iterator over the union `value`: the one the arm it holds makes
    /// of itself ([`Self::fresh_iterator`]), each re-typed to the element type
    /// of the whole, which is the union of the arms'. `None` when some arm has
    /// no iterator Smelt can drive.
    ///
    /// # Errors
    /// As [`Self::fresh_iterator`].
    pub(in crate::lowering) fn union_iterator(
        &mut self,
        value: ExprId,
        arms: &[TypeId],
        span: Span,
        body: &mut Body,
    ) -> Result<Option<ExprId>, SmeltError> {
        // A record is no iterable. `Array.from` still takes one, as an object
        // with a `length`, and reads the whole value for it.
        let is_record =
            |arm: &TypeId| matches!(self.ctx.krate.types.get(*arm), Some(Type::Dict(..)));
        if arms.iter().any(is_record) {
            return Ok(None);
        }
        let mut iterators = Vec::new();
        let mut elements = Vec::new();
        // `[]` in `set ?? []` is a list of nothing: it gives no element type,
        // and iterates as the empty list of what the others give.
        let is_empty_literal = |builder: &Self, arm: TypeId| {
            let types = &builder.ctx.krate.types;
            matches!(types.get(arm), Some(Type::List(item)) if types.get(*item) == Some(&Type::Never))
        };
        let (empty, giving) = arms
            .iter()
            .copied()
            .partition::<Vec<_>, _>(|arm| is_empty_literal(self, *arm));
        for arm in &giving {
            let held = body.push_expr(Expr {
                kind: ExprKind::UnknownCast {
                    value,
                    target: *arm,
                },
                ty: *arm,
                span,
            });
            let Some(iterator) = self.fresh_iterator(held, span, body)? else {
                return Ok(None);
            };
            let Some(&Type::Generator { yield_ty, .. }) =
                self.ctx.krate.types.get(Self::expr_ty(body, iterator))
            else {
                return Ok(None);
            };
            for element in self.flatten_union_member_types(yield_ty) {
                if !elements.contains(&element) {
                    elements.push(element);
                }
            }
            iterators.push((*arm, iterator));
        }
        let element = self.union_of_types_or_unknown(elements);
        let iterator_ty = self.collection_iterator_type(element);
        for arm in empty {
            let list_ty = self.ctx.krate.types.intern(Type::List(element));
            let none = body.push_expr(Expr {
                kind: ExprKind::ListLit(Vec::new()),
                ty: list_ty,
                span,
            });
            let iterator = self.list_iterator(ListProjectionOp::Values, none, element, span, body);
            iterators.push((arm, iterator));
        }
        Ok(self.iterator_of_held_arm(value, iterators, iterator_ty, span, body))
    }

    /// The iterator, among those of `iterators`, of the arm the union `value`
    /// holds, as one of type `iterator_ty`: the join of the arms converts each
    /// to that type, sharing its state. `None` without any arm.
    fn iterator_of_held_arm(
        &mut self,
        value: ExprId,
        iterators: Vec<(TypeId, ExprId)>,
        iterator_ty: TypeId,
        span: Span,
        body: &mut Body,
    ) -> Option<ExprId> {
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);
        let mut chosen = None;
        // The last arm is what is left when no test before it passed.
        for (arm, iterator) in iterators.into_iter().rev() {
            let Some(otherwise) = chosen else {
                chosen = Some(iterator);
                continue;
            };
            let holds_arm = body.push_expr(Expr {
                kind: ExprKind::UnionArmTest {
                    value,
                    arms: vec![arm],
                },
                ty: bool_ty,
                span,
            });
            chosen = Some(body.push_expr(Expr {
                kind: ExprKind::Conditional {
                    cond: holds_arm,
                    then_expr: iterator,
                    else_expr: otherwise,
                },
                ty: iterator_ty,
                span,
            }));
        }
        chosen
    }

    /// `value` in a slot typed `Iterable<T>` (`hint`, an iterable thunk): an
    /// immediately called synthesized closure over the value answering the
    /// thunk `() => <a fresh iterator over it>` ([`Self::fresh_iterator`],
    /// re-typed to the slot's iterator). The value is evaluated once, where
    /// the slot is; each call of the thunk starts a new iteration of it.
    /// An erased value (or erased record) is asserted to the thunk type,
    /// which the emitter reads through the erased iteration protocol.
    ///
    /// # Errors
    /// Unsupported, for a value with no iterator Smelt can drive, or whose
    /// elements do not convert to the slot's `T`; as [`Self::fresh_iterator`].
    pub(in crate::lowering) fn iterable_at_slot(
        &mut self,
        value: ExprId,
        hint: TypeId,
        body: &mut Body,
    ) -> Result<Option<ExprId>, SmeltError> {
        let Some(iterator_ty) = self.iterable_thunk_iterator(hint) else {
            return Ok(None);
        };
        let value_ty = Self::expr_ty(body, value);
        if value_ty == hint {
            return Ok(Some(value));
        }
        // A function value is never an iterable (TypeScript refuses one where
        // an `Iterable<T>` is expected), so a slot of the thunk's type that
        // receives one is a function-typed slot sharing the representation: a
        // record member `[Symbol.iterator]: () => Iterator<T>`, or a lifted
        // callback `F: Fn() -> SmeltGenerator<T, (), ()>`. The value converts
        // as any function does.
        if matches!(self.ctx.krate.types.get(value_ty), Some(Type::Function(_))) {
            return Ok(None);
        }
        let span = Self::body_expr_span(body, value);

        // The thunk: captures the source, answers a fresh iterator over it.
        let source_symbol = self.intern_synthesized_name("__smelt_iterable_source");
        let mut adapter = Body::new(None, span);
        let source_param = adapter.push_local(LocalDecl {
            name: Some(source_symbol),
            ty: value_ty,
            mutable: false,
            span,
        });
        adapter.params.push(source_param);
        let mut thunk = Body::new(None, span);
        let captured = thunk.push_local(LocalDecl {
            name: Some(source_symbol),
            ty: value_ty,
            mutable: false,
            span,
        });
        let source = thunk.push_expr(Expr {
            kind: ExprKind::Local(captured),
            ty: value_ty,
            span,
        });
        // An erased value, or the erased record an object literal with methods
        // lowers to (`{ *[Symbol.iterator]() { .. } }`), is read as the
        // iterable through the erased iteration protocol: the emitter's
        // extraction of an erased value to the thunk type.
        // So is any value for a slot whose element the source declares
        // `unknown` (`Iterable<unknown>`): its elements cross into the erased
        // carrier there, which the erased protocol does (eagerly, at each
        // iteration; the erasure is the source's).
        let erased = matches!(self.ctx.krate.types.get(value_ty), Some(Type::Unknown));
        if erased || self.is_erased_record(value_ty) || self.type_mentions_unknown(iterator_ty) {
            let erased_value = if erased {
                value
            } else {
                let unknown = self.unknown_type(NotNewErasure::ErasedUpstream);
                body.push_expr(Expr {
                    kind: ExprKind::TypeAssert { value },
                    ty: unknown,
                    span,
                })
            };
            return Ok(Some(body.push_expr(Expr {
                kind: ExprKind::TypeAssert {
                    value: erased_value,
                },
                ty: hint,
                span,
            })));
        }
        let Some(fresh) = self.fresh_iterator(source, span, &mut thunk)? else {
            return Err(SmeltError::unsupported(
                span,
                "a value of this type where an `Iterable<T>` is expected is not lowered yet (it has no iterator Smelt can drive)",
            ));
        };
        // A generic slot (`Iterable<T>` of a generic function) is the call's
        // specialization to resolve: the thunk is built at the value's own
        // element type, as an array argument keeps its own element type. A
        // concrete slot takes its own iterator type.
        let fresh_ty = Self::expr_ty(&thunk, fresh);
        let (target_iterator, thunk_ty) = if self.type_mentions_type_param(iterator_ty) {
            let Some(Type::Generator { yield_ty, .. }) =
                self.ctx.krate.types.get(fresh_ty).cloned()
            else {
                return Err(SmeltError::unsupported(
                    span,
                    "an iterable's iterator is no generator",
                ));
            };
            (
                self.collection_iterator_type(yield_ty),
                self.iterable_thunk_type(yield_ty),
            )
        } else {
            (iterator_ty, hint)
        };
        let fresh = if fresh_ty == target_iterator {
            fresh
        } else {
            let retyped = self.iterator_value_at_slot(fresh, Some(target_iterator), &mut thunk)?;
            if Self::expr_ty(&thunk, retyped) != target_iterator {
                return Err(SmeltError::unsupported(
                    span,
                    "an iterable whose elements are not the `Iterable<T>` slot's `T` is not lowered yet",
                ));
            }
            retyped
        };
        if let Some(root) = thunk.blocks.first_mut() {
            root.tail = Some(fresh);
        }
        let thunk_body = self.ctx.krate.push_body(thunk);
        let thunk_closure = adapter.push_expr(Expr {
            kind: ExprKind::Closure(ClosureExpr {
                params: Vec::new(),
                rest: None,
                required_params: Some(0),
                return_ty: target_iterator,
                captures: vec![ClosureCapture {
                    source_local: source_param,
                    body_local: Some(captured),
                    symbol: source_symbol,
                    ty: value_ty,
                    mode: CaptureMode::ByValue,
                }],
                body: thunk_body,
                name: None,
                length: None,
                function_item: None,
                this_binding: ClosureThis::Own,
                span,
            }),
            ty: thunk_ty,
            span,
        });
        if let Some(root) = adapter.blocks.first_mut() {
            root.tail = Some(thunk_closure);
        }
        let adapter_body = self.ctx.krate.push_body(adapter);
        let adapter_ty = self.ctx.krate.types.intern(Type::Function(FunctionType {
            params: vec![value_ty],
            rest: None,
            required_params: Some(1),
            mutable_params: Vec::new(),
            return_ty: thunk_ty,
            is_async: false,
            may_throw: false,
        }));
        let adapter_closure = body.push_expr(Expr {
            kind: ExprKind::Closure(ClosureExpr {
                params: vec![Param {
                    name: source_symbol,
                    local: source_param,
                    ty: value_ty,
                    span,
                }],
                rest: None,
                required_params: Some(1),
                return_ty: thunk_ty,
                captures: Vec::new(),
                body: adapter_body,
                name: None,
                length: None,
                function_item: None,
                this_binding: ClosureThis::Own,
                span,
            }),
            ty: adapter_ty,
            span,
        });
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::ClosureCall {
                callee: adapter_closure,
                args: vec![value],
            },
            ty: thunk_ty,
            span,
        })))
    }
}
