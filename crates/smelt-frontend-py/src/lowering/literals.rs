impl ModuleBuilder<'_> {
    // -----------------------------------------------------------------------
    // Expression lowering
    // -----------------------------------------------------------------------

    /// Lower an expression without a type hint.
    fn expression(
        &mut self,
        expr: &Expr,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        self.expression_with_hint(expr, body, None)
    }

    /// Lower an expression with an optional expected type hint, in Python's
    /// view: a value carrying TypeScript text (it comes from a TypeScript
    /// module) is converted to Python's ([`Self::in_own_language_view`]).
    ///
    /// A module function is a value here, the closure that forwards to it
    /// ([`Self::function_value`]).
    fn expression_with_hint(
        &mut self,
        expr: &Expr,
        body: &mut Body,
        type_hint: Option<TypeId>,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let passed = type_hint.and_then(|slot| {
            let (callable, ..) = smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, slot);
            match self.ctx.krate.types.get(callable) {
                Some(Type::Function(function)) => Some(function.params.clone()),
                _ => None,
            }
        });
        let forwarding = passed.and_then(|params| self.forwarded_function(expr, &params)).map(Expr::Lambda);
        let lowered = self.callable_operand(forwarding.as_ref().unwrap_or(expr), body, type_hint)?;
        let value = self.function_value(lowered, type_hint, body)?;
        let Some(slot) = type_hint else {
            return Ok(value);
        };
        let made = self.made_container_at(expr, value, slot, body)?;
        self.at_dynamic_slot(made, slot, body)
    }

    /// `value` at the type `slot`, where `expr` is the operator, or the method of a set,
    /// that made this list or set: nothing else holds it, so its items may become those of the slot.
    fn made_container_at(&mut self, expr: &Expr, value: smelt_hir::ExprId, slot: TypeId, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let kinds = &self.ctx.krate.types;
        let items = match (kinds.get(Self::expr_ty(body, value)), kinds.get(slot)) {
            (Some(&Type::List(item)), Some(&Type::List(place))) | (Some(&Type::Set(item)), Some(&Type::Set(place))) => Some((item, place)),
            _ => None,
        };
        let has_members = items.is_some_and(|(item, place)| self.has_narrower_number(item, place) && !self.has_int_at_float(item, place));
        let is_made = match expr {
            Expr::BinOp(_) => true,
            Expr::Call(call) => match call.func.as_ref() {
                Expr::Attribute(method) => matches!(method.attr.as_str(), "union" | "intersection" | "symmetric_difference"),
                Expr::Name(maker) => matches!(maker.id.as_str(), "list" | "set" | "sorted") && has_members && !self.program_binds_name(maker.id.as_str()),
                _ => false,
            },
            _ => false,
        };
        if items.is_none() || !is_made || self.holds_free_type_param(slot) {
            return Ok(value);
        }
        Ok(self.read_at_type(value, slot, body)?.unwrap_or(value))
    }

    /// `value` in a slot of type `slot`, where one of the two has a part of no
    /// static type (`Any`). A typed value goes in as it is. A dynamic one is
    /// read at the slot's type, which raises `TypeError` for a value the slot
    /// cannot hold: `CPython` checks nothing here and fails later, where the
    /// value is used.
    pub(crate) fn at_dynamic_slot(&mut self, given: smelt_hir::ExprId, slot: TypeId, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let entries = self.plain_dict_at(given, slot, body)?;
        let whole = self.tuple_at_slot(entries, slot, body)?;
        let held = self.held_for(whole, slot, body);
        let value = self.at_class_bound(held, slot, body);
        let ty = Self::expr_ty(body, value);
        self.require_container(ty, slot, Self::expr_span(body, value))?;
        if ty == slot || self.holds_free_type_param(slot) {
            return Ok(value);
        }
        let read = self.tested_read_for(value, slot, body);
        let tested = self.number_parts_at_slot(read, slot, body)?;
        if tested != value {
            return Ok(tested);
        }
        let span = Self::expr_span(body, value);
        // `pair: tuple[int, int] = flags()`: the conversion of the parts is the
        // code generator's, and says here that a `bool` goes into an `int`.
        // A container read off a dynamic value may be one of another type.
        let is_container_read = matches!(self.ctx.krate.types.get(ty), Some(Type::PyValue)) && matches!(self.ctx.krate.types.get(slot), Some(Type::List(_) | Type::Dict(..) | Type::Set(_)));
        let kind = if is_container_read {
            ExprKind::PyValueRead { value, target: slot, can_fail: true }
        } else if self.holds_python_value(slot) || smelt_hir::bools_at_ints(&self.ctx.krate.types, ty, slot) {
            ExprKind::TypeAssert { value }
        } else if self.holds_python_value(ty) {
            ExprKind::PyValueRead { value, target: slot, can_fail: true }
        } else {
            return Ok(value);
        };
        Ok(body.push_expr(HirExpr { kind, ty: slot, span }))
    }

    /// Whether `value` is written as a literal: an `int` that is one holds no
    /// `bool`.
    pub(crate) fn is_literal(value: smelt_hir::ExprId, body: &Body) -> bool {
        body.exprs
            .get(usize::try_from(value.0).unwrap_or(usize::MAX))
            .is_some_and(|expr| matches!(expr.kind, ExprKind::Literal(_)))
    }

    /// `int(n)` and `+n` of an `int`: the number, also where `n` holds a `bool`.
    pub(crate) fn plain_int(operand: smelt_hir::ExprId, int: TypeId, span: Span, body: &mut Body) -> smelt_hir::ExprId {
        if Self::is_literal(operand, body) {
            return operand;
        }
        let kind = ExprKind::PrimitiveCast { op: PrimitiveCastOp::ToInt, operand };
        body.push_expr(HirExpr { kind, ty: int, span })
    }

    /// `value` as a slot of type `slot` holds it when the slot declares a wider
    /// number ([`Self::number_part`]). A `bool` in an `int` is still that
    /// `bool`; an `int` or a `bool` in a `float` is the `float` it equals, and
    /// an `int` past the range of a `float` raises `OverflowError`. Any other
    /// value is returned as it is.
    pub(crate) fn number_at_slot(&mut self, given: smelt_hir::ExprId, slot: TypeId, body: &mut Body) -> smelt_hir::ExprId {
        let span = Self::expr_span(body, given);
        let Some(number) = self.number_part(slot, Self::expr_ty(body, given)) else {
            return given;
        };
        // A member of an `IntEnum` in a slot for an `int` is still that member.
        if self.ctx.krate.types.get(number) == Some(&Type::PyInt) && self.enum_value_type(Self::expr_ty(body, given)) == Some(number) {
            if self.data_enum_of(Self::expr_ty(body, given)).is_none() {
                // Every arm is one or an `int`, so there is nothing to refuse.
                return self.union_member_dispatch(given, span, body, |this, member, inner| Ok(this.number_at_slot(member, number, inner))).unwrap_or(given);
            }
            return body.push_expr(HirExpr { kind: ExprKind::PrimitiveCast { op: PrimitiveCastOp::MemberAtInt, operand: given }, ty: number, span });
        }
        // It is its number in one for a `float`.
        let value = self.member_value(given, body);
        let ty = Self::expr_ty(body, value);
        if ty == number {
            return value;
        }
        let op = match (self.ctx.krate.types.get(ty), self.ctx.krate.types.get(number)) {
            (Some(Type::Bool), Some(Type::PyInt)) => PrimitiveCastOp::BoolAtInt,
            (Some(Type::Bool), _) => {
                if let Some(ExprKind::Literal(Literal::Bool(flag))) = usize::try_from(value.0).ok().and_then(|index| body.exprs.get(index)).map(|expr| &expr.kind) {
                    let float = Literal::Float(if *flag { 1.0 } else { 0.0 });
                    return body.push_expr(HirExpr { kind: ExprKind::Literal(float), ty: number, span });
                }
                PrimitiveCastOp::ToFloat
            }
            _ => return self.promote_int_to_float(value, body),
        };
        body.push_expr(HirExpr { kind: ExprKind::PrimitiveCast { op, operand: value }, ty: number, span })
    }

    /// The number type a value of type `source` becomes in a slot of type
    /// `slot`: Python takes a `bool` where an `int` is declared, and either one
    /// where a `float` is. `None` where the slot takes the value itself.
    pub(crate) fn number_part(&self, slot: TypeId, source: TypeId) -> Option<TypeId> {
        let types = &self.ctx.krate.types;
        if let Some(value) = self.enum_value_type(source) {
            let is_number = types.get(value) == Some(&Type::PyInt);
            let is_kept = |arms: &[TypeId]| match types.get(source) {
                Some(Type::Union(given)) => given.iter().all(|arm| arms.contains(arm)),
                _ => arms.contains(&source),
            };
            return match types.get(slot)? {
                Type::PyInt | Type::Float if is_number => Some(slot),
                Type::PyStr if !is_number => Some(slot),
                Type::Optional(inner, _) => self.number_part(*inner, source),
                Type::Union(arms) if !is_kept(arms) => {
                    let is = |kind: Type| arms.iter().copied().find(|arm| types.get(*arm) == Some(&kind));
                    if is_number { is(Type::PyInt).or_else(|| is(Type::Float)) } else { is(Type::PyStr) }
                }
                _ => None,
            };
        }
        match (types.get(slot)?, types.get(source)?) {
            (Type::PyInt, Type::Bool) | (Type::Float, Type::Bool | Type::PyInt) => Some(slot),
            (Type::Optional(inner, _), Type::Bool | Type::PyInt) => self.number_part(*inner, source),
            (Type::Union(arms), Type::Bool | Type::PyInt) if !arms.contains(&source) => {
                let wider = arms.iter().filter_map(|arm| self.number_part(*arm, source)).collect::<Vec<_>>();
                // The nearest one: a `bool` in an `int | float` is an `int`.
                wider.iter().find(|part| types.get(**part) == Some(&Type::PyInt)).or_else(|| wider.first()).copied()
            }
            _ => None,
        }
    }

    /// `value` converted to `slot` part by part, where the slot declares a
    /// wider number than a part of the value has: a tuple or a new list of
    /// `int`s in a slot for one of `float`s, an `int | float` in a slot for a
    /// `float`, an `int | str` in one for a `float | str`.
    fn number_parts_at_slot(&mut self, value: smelt_hir::ExprId, slot: TypeId, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let types = &self.ctx.krate.types;
        let source = Self::expr_ty(body, value);
        let span = Self::expr_span(body, value);
        match (types.get(source).cloned(), types.get(slot).cloned()) {
            (Some(Type::Union(_) | Type::Tuple(_) | Type::List(_)), Some(Type::Optional(place, _))) => {
                self.number_parts_at_slot(value, place, body)
            }
            (Some(Type::Union(_)), Some(Type::Float | Type::Union(_)))
                if self.has_narrower_number(source, slot) =>
            {
                self.union_member_dispatch(value, span, body, |this, member, inner| Ok(this.number_at_slot(member, slot, inner)))
            }
            (Some(Type::Tuple(parts)), Some(Type::Tuple(slots))) if self.has_narrower_number(source, slot) => {
                let block = body.push_block(span);
                let whole = self.bind_temporary(value, span, body, block);
                let mut items = Vec::with_capacity(parts.len());
                for (index, (part, place)) in parts.iter().zip(&slots).enumerate() {
                    let tuple = body.push_expr(HirExpr { kind: ExprKind::Local(whole), ty: source, span });
                    let item = body.push_expr(HirExpr { kind: ExprKind::TupleIndex { tuple, index }, ty: *part, span });
                    items.push(self.at_dynamic_slot(item, *place, body)?);
                }
                let rebuilt = body.push_expr(HirExpr { kind: ExprKind::TupleLit(items), ty: slot, span });
                Self::block_result(Some(block), rebuilt, body)
            }
            (Some(Type::Optional(inner, _)), Some(Type::Optional(place, _))) if self.has_narrower_number(inner, place) => {
                let block = body.push_block(span);
                let given = self.bind_temporary(value, span, body, block);
                let bool_ty = self.intern_type(Type::Bool);
                let none_ty = self.intern_type(Type::UNDEFINED);
                let tested = body.push_expr(HirExpr { kind: ExprKind::Local(given), ty: source, span });
                let none = body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::None), ty: none_ty, span });
                let cond = body.push_expr(HirExpr { kind: ExprKind::BinOp { op: BinOp::Eq, lhs: tested, rhs: none }, ty: bool_ty, span });
                let absent = body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::None), ty: slot, span });
                let present = body.push_expr(HirExpr { kind: ExprKind::Local(given), ty: inner, span });
                let converted = self.at_dynamic_slot(present, place, body)?;
                let kind = ExprKind::Conditional { cond, then_expr: absent, else_expr: converted };
                let result = body.push_expr(HirExpr { kind, ty: slot, span });
                Self::block_result(Some(block), result, body)
            }
            (Some(Type::List(item)), Some(Type::List(place))) if self.has_int_at_float(item, place) => {
                let block = body.push_block(span);
                let none_ty = self.intern_type(Type::UNDEFINED);
                let empty = body.push_expr(HirExpr { kind: ExprKind::ListLit(Vec::new()), ty: slot, span });
                let widened = body.push_local(self.synthetic_local("__smelt_floats", slot, true, span));
                let pat = body.push_pattern(HirPattern::Binding(widened));
                body.push_stmt_to_block(block, HirStmt::Let { pat, ty: slot, value: Some(empty) });
                let each = body.push_local(self.synthetic_local("__smelt_item", item, false, span));
                let each_pat = body.push_pattern(HirPattern::Binding(each));
                let loop_body = body.push_block(span);
                let read = body.push_expr(HirExpr { kind: ExprKind::Local(each), ty: item, span });
                let converted = self.at_dynamic_slot(read, place, body)?;
                let list = body.push_expr(HirExpr { kind: ExprKind::Local(widened), ty: slot, span });
                let push = body.push_expr(HirExpr { kind: ExprKind::ListPush { list, item: converted }, ty: none_ty, span });
                body.push_stmt_to_block(loop_body, HirStmt::Expr(push));
                body.push_stmt_to_block(block, HirStmt::For { pat: each_pat, iter: value, body: loop_body, walk: smelt_hir::ListWalk::Iterator });
                let result = body.push_expr(HirExpr { kind: ExprKind::Local(widened), ty: slot, span });
                Self::block_result(Some(block), result, body)
            }
            _ => Ok(self.number_at_slot(value, slot, body)),
        }
    }

    /// Whether a value of type `source` has an `int` or a `bool` where `slot`
    /// declares a `float`.
    fn has_int_at_float(&mut self, source: TypeId, slot: TypeId) -> bool {
        self.has_number_part(source, slot, false)
    }

    /// Whether a value of type `source` has a number or a member of an `Enum`
    /// that `slot` declares as the `float`, `int` or `str` it also is.
    fn has_narrower_number(&mut self, source: TypeId, slot: TypeId) -> bool {
        self.has_number_part(source, slot, true)
    }

    /// [`Self::has_int_at_float`], or [`Self::has_narrower_number`] with
    /// `members`: by itself, as the payload of an optional, as an arm of a union
    /// of numbers, or as a part of a tuple.
    fn has_number_part(&mut self, source: TypeId, slot: TypeId, members: bool) -> bool {
        let types = &self.ctx.krate.types;
        let (Some(source_kind), Some(slot_kind)) = (types.get(source).cloned(), types.get(slot).cloned()) else {
            return false;
        };
        match (&source_kind, &slot_kind) {
            (Type::Tuple(parts), Type::Tuple(slots)) => {
                parts.len() == slots.len() && parts.iter().zip(slots).any(|(part, place)| self.has_number_part(*part, *place, members))
            }
            (Type::Optional(inner, _), Type::Optional(place, _)) => self.has_number_part(*inner, *place, members),
            (Type::Union(_) | Type::Tuple(_), Type::Optional(place, _)) => self.has_number_part(source, *place, members),
            // `int | str` where `float | str` is declared, `bool | str` where
            // `int | str` is.
            (Type::Union(arms), Type::Union(_)) => {
                arms.iter().any(|arm| self.number_part(slot, *arm).is_some()) && arms.iter().all(|arm| self.is_value_of(*arm, slot))
            }
            (Type::Union(arms), Type::Float) => arms.iter().all(|arm| *arm == slot || self.number_part(slot, *arm).is_some()),
            _ => {
                let is_member = members && self.data_enum_of(source).is_some();
                self.number_part(slot, source).is_some_and(|number| is_member || self.ctx.krate.types.get(number) == Some(&Type::Float))
            }
        }
    }

    /// Whether a value of type `ty` holds a value of no static type.
    pub(crate) fn holds_python_value(&self, ty: TypeId) -> bool {
        self.ctx.krate.types.holds(ty, |kind| matches!(kind, Type::PyValue))
    }

    /// Whether `ty` mentions a type parameter the function being lowered does
    /// not declare: the parameter of a callee, which its call has yet to bind.
    fn holds_free_type_param(&self, ty: TypeId) -> bool {
        self.ctx.krate.types.holds(ty, |kind| {
            kind.param().is_some_and(|name| {
                let text = self.ctx.krate.symbols.get(name);
                !text.is_some_and(|own| self.function_type_params.names.iter().any(|param| param == own))
            })
        })
    }

    /// [`Self::expression_with_hint`], with a module function left as the item
    /// it names: for a callee, and for a callback argument, which becomes a
    /// value only once the call knows what the callback receives.
    fn callable_operand(
        &mut self,
        expr: &Expr,
        body: &mut Body,
        type_hint: Option<TypeId>,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let lowered = self
            .expression_shape_with_hint(expr, body, type_hint)
            .map_err(|error| error.at_if_unplaced(self.span(expr.range())))?;
        let value = self.in_own_language_view(lowered, body);
        Ok(self.items_view(value, type_hint, body))
    }

    /// A value whose type carries TypeScript text (a call result, a field or
    /// a constant of a TypeScript module) as Python sees it: a `TypeAssert` to
    /// the Python view, which the backend converts. A function value is left
    /// alone; its calls convert their own arguments and results. See
    /// `smelt_hir::language_view`.
    pub(crate) fn in_own_language_view(&mut self, value: smelt_hir::ExprId, body: &mut Body) -> smelt_hir::ExprId {
        let ty = Self::expr_ty(body, value);
        let language = smelt_hir::language_view::SourceLanguage::Python;
        if matches!(self.ctx.krate.types.get(ty), Some(Type::Function(_)))
            || !smelt_hir::language_view::crosses_into(&self.ctx.krate.types, ty, language)
        {
            return value;
        }
        let span = body
            .exprs
            .get(usize::try_from(value.0).unwrap_or(usize::MAX))
            .map_or_else(|| Span::new(self.file_id, 0, 0), |expr| expr.span);
        let viewed = smelt_hir::language_view::view_in(&mut self.ctx.krate.types, ty, language);
        body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value }, ty: viewed, span })
    }

    /// Lower one expression; see [`Self::expression_with_hint`].
    fn expression_shape_with_hint(
        &mut self,
        expr: &Expr,
        body: &mut Body,
        type_hint: Option<TypeId>,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        self.note_operand_names(expr, body);
        self.note_none_use(expr);
        self.note_place_uses(expr, type_hint);
        if let Some(slot) = type_hint
            && let Some(wrapper) = self.polymorphic_wrapper(expr, slot, body)
        {
            return self.call_expression_with_hint(&wrapper, body, type_hint);
        }
        if matches!(expr, Expr::Name(_) | Expr::Attribute(_) | Expr::Call(_))
            && let Some(slot) = type_hint
            && let Some(arity) = self.callable_type(slot).map(|callable| callable.params.len())
            && !self.packs_as_its_slot(expr, slot)
            && let Some(reference) = self.callable_reference(expr, arity, body)
        {
            return self.lambda_expression(&reference.lambda, body, type_hint);
        }
        match expr {
            // --- Literals ---
            Expr::NumberLiteral(n) => {
                let (kind, ty) = match &n.value {
                    // A Python integer literal is unbounded: one that fits a
                    // machine word is an `Int` literal, a wider one keeps its
                    // exact decimal digits; both are a Python `int`.
                    Number::Int(i) => {
                        let literal = match i.as_i64() {
                            Some(value) => Literal::Int(value),
                            None => Literal::BigInt(
                                crate::helpers::python_int_literal_digits(&i.to_string()).ok_or_else(|| {
                                    SmeltError::unsupported(self.span(n.range), "malformed integer literal")
                                })?,
                            ),
                        };
                        (ExprKind::Literal(literal), self.intern_type(Type::PyInt))
                    }
                    Number::Float(f) => (
                        ExprKind::Literal(Literal::Float(*f)),
                        self.intern_type(Type::Float),
                    ),
                    Number::Complex { .. } => {
                        return Err(SmeltError::unsupported(
                            self.span(n.range),
                            "complex number literals are not supported",
                        ));
                    }
                };
                Ok(body.push_expr(HirExpr {
                    kind,
                    ty,
                    span: self.span(n.range),
                }))
            }

            Expr::StringLiteral(s) => {
                let ty = self.intern_type(Type::PyStr);
                Ok(body.push_expr(HirExpr {
                    kind: ExprKind::Literal(Literal::String(s.value.to_str().to_owned())),
                    ty,
                    span: self.span(s.range),
                }))
            }

            Expr::BooleanLiteral(b) => {
                let ty = self.intern_type(Type::Bool);
                Ok(body.push_expr(HirExpr {
                    kind: ExprKind::Literal(Literal::Bool(b.value)),
                    ty,
                    span: self.span(b.range),
                }))
            }

            Expr::NoneLiteral(n) => {
                let ty = self.intern_type(Type::UNDEFINED);
                Ok(body.push_expr(HirExpr {
                    kind: ExprKind::Literal(Literal::None),
                    ty,
                    span: self.span(n.range),
                }))
            }

            // --- Name lookup ---
            Expr::Name(name) => {
                // An `Enum` class used as a value is the list of its members.
                if let Some(members) = self.enum_members_expression(expr, body) {
                    return Ok(members);
                }
                if let Some(variable) = self.library_variable(expr, body)? {
                    return Ok(variable);
                }
                self.identifier_expression(name.id.as_str(), name.range, body)
            }

            // --- Binary / boolean / comparison operators ---
            Expr::BinOp(b) => self.typed_dict_union(b, body)?.map_or_else(|| self.binop_expression(b, type_hint, body), Ok),
            Expr::BoolOp(b) => self.boolop_expression(b, body, type_hint),
            Expr::Compare(c) => self.compare_expression(c, body),

            // --- Unary operators ---
            Expr::UnaryOp(u) => self.unary_expression(u, body),

            // --- Conditional expression: `a if cond else b` ---
            Expr::If(if_expr) => self.if_expression(if_expr, body, type_hint),

            Expr::Call(call) => {
                let outer = self.scope.check_before_call.take();
                let lowered = self.call_expression_with_hint(call, body, type_hint);
                let check = std::mem::replace(&mut self.scope.check_before_call, outer);
                if let Some(block) = check
                    && let Ok(called) = &lowered
                {
                    self.check_before(*called, block, body);
                }
                if self.may_run_program_code(call) {
                    self.program_code_ran();
                }
                let answer = lowered?;
                self.called_answer(call, answer, body)
            }

            Expr::Await(await_expr) => {
                if self.scope.kind != FnKind::Async {
                    return Err(SmeltError::unsupported(
                        self.span(await_expr.range),
                        "await expressions are only supported inside async functions",
                    ));
                }
                let awaited = self.expression(&await_expr.value, body)?;
                self.program_code_ran();
                let awaited_ty = Self::expr_ty(body, awaited);
                let ty = self.future_inner_type(awaited_ty).ok_or_else(|| {
                    SmeltError::unsupported(
                        self.span(await_expr.range),
                        "await expressions require an Awaitable[T] operand",
                    )
                })?;
                let span = self.span(await_expr.range);
                Ok(body.push_expr(HirExpr { kind: ExprKind::Await(awaited), ty, span }))
            }

            // --- Attribute access: `obj.field` ---
            Expr::Attribute(attr) => {
                if Self::super_attribute(attr).is_some() {
                    return self.super_property_read(attr, body);
                }
                if let Some(constant) = self.math_constant_expression(attr, body) {
                    return Ok(constant);
                }
                if let Some(variable) = self.library_variable(expr, body)? {
                    return Ok(variable);
                }
                if let Some(maxlen) = self.deque_maxlen_expression(attr, body)? {
                    return Ok(maxlen);
                }
                if let Some(name) = self.type_name_expression(attr, body)? {
                    return Ok(name);
                }
                if let Some(member_expr) = self.class_static_member_expression(attr, body)? {
                    return Ok(member_expr);
                }
                if let Some(members) = self.enum_members_expression(expr, body) {
                    return Ok(members);
                }
                if let Some(member_expr) = self.module_member_expression(attr, body)? {
                    return Ok(member_expr);
                }
                if let Some(url_expr) = self.urlparse_attribute_expression(attr, body)? {
                    return Ok(url_expr);
                }
                // A read through an imported module no rule above maps
                // (`sys.version_info`) names the API rather than the module name.
                if let Some(error) = self.unmapped_import_use(expr, self.span(attr.range)) {
                    return Err(error);
                }
                if let Some(method) = self.bound_method_value(attr, body)? {
                    return Ok(method);
                }
                if let Some(read) = self.narrowed_field_read(attr, body) {
                    return Ok(read);
                }
                let receiver = self.expression(&attr.value, body)?;
                // A property is a method the program writes.
                self.special_methods_ran(&[receiver], &[attr.attr.as_str()], body);
                self.attribute_expression(receiver, attr, body)
            }

            // --- Subscript: `obj[index]` ---
            Expr::Subscript(sub) => {
                if let Some(member) = self.enum_subscript_expression(sub, body)? {
                    return Ok(member);
                }
                if let Some(item) = self.item_method_read(sub, body)? {
                    return Ok(item);
                }
                if let Some(item) = self.member_value_item(sub, body)? {
                    return Ok(item);
                }
                if let Some(slice) = self.slice_subscript(sub, body)? {
                    return Ok(slice);
                }
                let written = self.expression(&sub.value, body)?;
                if let Some(read) = self.union_container_item(written, sub, body)? {
                    return Ok(read);
                }
                if let Some(read) = self.library_item(written, sub, body)? {
                    return Ok(read);
                }
                if let Some(read) = self.any_length_subscript(written, &sub.slice, self.span(sub.range), body)? {
                    return Ok(read);
                }
                let receiver = self.indexed_receiver(written, &sub.slice, body)?;
                if let Some(read) = self.py_collection_subscript_read(receiver, &sub.slice, self.span(sub.range), body)? {
                    return Ok(read);
                }
                if let Some(read) = self.named_tuple_subscript(receiver, &sub.slice, self.span(sub.range), body)? {
                    return Ok(read);
                }
                let receiver_ty = Self::expr_ty(body, receiver);
                if let Some((index, ty)) =
                    self.tuple_index_subscript(receiver_ty, &sub.slice, self.span(sub.range))?
                {
                    return Ok(body.push_expr(HirExpr {
                        kind: ExprKind::TupleIndex {
                            tuple: receiver,
                            index,
                        },
                        ty,
                        span: self.span(sub.range),
                    }));
                }
                let index_ty = self.index_type(receiver_ty)?;
                let mut index = self.expression(&sub.slice, body)?;
                index = match self.ctx.krate.types.get(receiver_ty) {
                    // The key a store adds is the object given, made the dict's
                    // own type in [`Self::subscript_store_target`].
                    Some(Type::Dict(..)) if matches!(sub.ctx, ruff_python_ast::ExprContext::Store) => index,
                    Some(&Type::Dict(key_ty, _)) => {
                        let key = self.tuple_at_slot(index, key_ty, body)?;
                        self.number_beside(key, key_ty, body)
                    }
                    _ => {
                        let int = self.intern_type(Type::PyInt);
                        self.number_beside(index, int, body)
                    }
                };
                let index_is_int =
                    matches!(self.ctx.krate.types.get(Self::expr_ty(body, index)), Some(Type::PyInt));
                // A sequence position is a machine index: an `int` past one is
                // the `IndexError` `CPython` raises before it reads.
                let position = if index_is_int
                    && matches!(self.ctx.krate.types.get(receiver_ty), Some(Type::List(_) | Type::PyStr))
                {
                    self.py_int_as_index(index, body)
                } else {
                    index
                };
                let kind = match self.ctx.krate.types.get(receiver_ty) {
                    Some(Type::Dict(..)) => ExprKind::PythonDictRead { dict: receiver, key: position },
                    Some(Type::List(_)) if index_is_int => ExprKind::PythonListRead { list: receiver, index: position },
                    Some(Type::PyStr) if index_is_int => {
                        ExprKind::PythonSequenceRead { sequence: receiver, index: position }
                    }
                    _ => ExprKind::Index { receiver, index: position },
                };
                Ok(body.push_expr(HirExpr {
                    kind,
                    ty: index_ty,
                    span: self.span(sub.range),
                }))
            }

            // --- Collection literals ---
            Expr::List(l) if l.elts.iter().any(Expr::is_starred_expr) => self.starred_list(l, type_hint, body),
            Expr::List(l) => {
                let slot_hint = self.container_hint(type_hint, |kind| matches!(kind, Type::List(_)));
                let slot = self.display_slot(slot_hint, 0);
                let elts: Vec<_> = l
                    .elts
                    .iter()
                    .map(|e| self.display_item(e, slot, body))
                    .collect::<Result<_, _>>()?;
                let ty = if let Some(hint) = self.display_hint(slot_hint) {
                    hint
                } else {
                    let elem_ty = self.display_elements_type(body, &elts, l.range, slot_hint)?;
                    self.intern_type(Type::List(elem_ty))
                };
                Ok(body.push_expr(HirExpr {
                    kind: ExprKind::ListLit(elts),
                    ty,
                    span: self.span(l.range),
                }))
            }

            Expr::Tuple(t) if t.elts.iter().any(Expr::is_starred_expr) => self.unpacked_tuple(t, type_hint, body),
            Expr::Tuple(t) => {
                // Where the slot is a union, the one tuple of this length in it.
                let arm = self.tuple_arm(type_hint, t.elts.len());
                let elts: Vec<_> = t
                    .elts
                    .iter()
                    .enumerate()
                    .map(|(position, e)| self.display_item(e, self.display_slot(arm.or(type_hint), position), body))
                    .collect::<Result<_, _>>()?;
                let elem_types: Vec<TypeId> =
                    elts.iter().map(|&id| Self::expr_ty(body, id)).collect();
                let ty = self.intern_type(Type::Tuple(elem_types));
                let span = self.span(t.range);
                let made = body.push_expr(HirExpr { kind: ExprKind::TupleLit(elts), ty, span });
                Ok(match arm {
                    Some(held) if held != ty => body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value: made }, ty: held, span }),
                    _ => made,
                })
            }

            Expr::Set(s) if s.elts.iter().any(Expr::is_starred_expr) => self.starred_set(s, type_hint, body),
            Expr::Set(s) => {
                let slot_hint = self.container_hint(type_hint, |kind| matches!(kind, Type::Set(_)));
                let slot = self.display_slot(slot_hint, 0);
                let elts: Vec<_> = s
                    .elts
                    .iter()
                    .map(|e| self.display_item(e, slot, body))
                    .collect::<Result<_, _>>()?;
                let ty = if let Some(hint) = self.display_hint(slot_hint) {
                    hint
                } else {
                    let elem_ty = self.display_elements_type(body, &elts, s.range, slot_hint)?;
                    self.intern_type(Type::Set(elem_ty))
                };
                if let Some(&Type::Set(elem_ty)) = self.ctx.krate.types.get(ty) {
                    self.reject_tuples_of_several_types(elem_ty, s.range, "set item")?;
                }
                Ok(body.push_expr(HirExpr {
                    kind: ExprKind::SetLit(elts),
                    ty,
                    span: self.span(s.range),
                }))
            }

            Expr::Dict(d) if let Some(slot) = self.typed_dict_slot(d, type_hint) => self.typed_dict_made(d, slot, body),
            Expr::Dict(d) if d.items.iter().any(|item| item.key.is_none()) => self.unpacked_dict(d, type_hint, body),
            Expr::Dict(d) => {
                let slot_hint = self.container_hint(type_hint, |kind| matches!(kind, Type::Dict(..)));
                let mut entries: Vec<(smelt_hir::ExprId, smelt_hir::ExprId)> = Vec::new();
                for item in &d.items {
                    let key_expr = item.key.as_ref().ok_or_else(|| {
                        SmeltError::unsupported(
                            self.span(d.range),
                            "dictionary unpacking (**dict) is not supported",
                        )
                    })?;
                    let key = self.display_item(key_expr, self.display_slot(slot_hint, 0), body)?;
                    let val = self.display_item(&item.value, self.display_slot(slot_hint, 1), body)?;
                    entries.push((key, val));
                }
                let ty = if let Some(hint) = self.display_hint(slot_hint) {
                    hint
                } else {
                    let keys: Vec<_> = entries.iter().map(|&(key, _)| key).collect();
                    let values: Vec<_> = entries.iter().map(|&(_, value)| value).collect();
                    let k_ty = self.display_elements_type(body, &keys, d.range, slot_hint)?;
                    let v_ty = self.display_elements_type(body, &values, d.range, slot_hint)?;
                    self.intern_type(Type::Dict(k_ty, v_ty))
                };
                if let Some(&Type::Dict(k_ty, _)) = self.ctx.krate.types.get(ty) {
                    self.reject_tuples_of_several_types(k_ty, d.range, "dict key")?;
                }
                Ok(body.push_expr(HirExpr {
                    kind: ExprKind::DictLit(entries),
                    ty,
                    span: self.span(d.range),
                }))
            }

            Expr::FString(f) => self.fstring_expression(f, body),

            Expr::ListComp(c) => self.list_comprehension(c, body, type_hint),
            Expr::SetComp(c) => self.set_comprehension(c, body, type_hint),
            Expr::DictComp(c) => self.dict_comprehension(c, body, type_hint),
            Expr::Generator(c) => self.generator_expression(c, body),

            // `lambda a, b: expr` — a first-class closure value. Parameter types
            // come from an expected `Callable`/function `type_hint`; a lambda
            // without a hint is rejected.
            Expr::Lambda(lambda) => self.lambda_expression(lambda, body, type_hint),

            Expr::Yield(yield_expr) => {
                self.program_code_ran();
                self.yield_expression(yield_expr, body)
            }
            Expr::YieldFrom(yield_from) => {
                self.program_code_ran();
                self.yield_from_expression(yield_from, body)
            }

            Expr::Named(named) => self.named_expression(named, body),

            Expr::BytesLiteral(written) => {
                let ty = self.library_class_type(smelt_stdlib::PyLibraryClass::Bytes.row());
                Ok(body.push_expr(HirExpr { kind: ExprKind::PyBytesLiteral { bytes: written.value.bytes().collect() }, ty, span: self.span(expr.range()) }))
            }

            Expr::TString(_)
            | Expr::EllipsisLiteral(_)
            | Expr::Starred(_)
            | Expr::Slice(_)
            | Expr::IpyEscapeCommand(_) => Err(SmeltError::unsupported(
                self.span(expr.range()),
                format!("unsupported expression: {}", expr_kind_name(expr)),
            )),
        }
    }

    /// The element type of an unannotated list, set or dict literal: the union
    /// of its items' types, the type `ty` infers (`[1, [2, 3]]` is
    /// `list[int | list[int]]`, `[1, 2.5]` is `list[int | float]`). Items of one
    /// type keep that type; an empty literal holds `None` until a hint says
    /// otherwise. Taking only the first item's type would make every later item
    /// of another type either fail to compile or be silently converted (`2.5`
    /// truncated to `2`).
    ///
    /// An unannotated empty item (`[]`, `{}`, `set()` spelled as a literal) has
    /// a placeholder `None` element, not a known one: beside a sibling of the
    /// same collection kind it takes that sibling's type, as `ty` joins
    /// `[[1], []]` to `list[list[int]]`, and its expression is retyped to match.
    fn literal_elements_type(
        &mut self,
        body: &mut Body,
        elts: &[smelt_hir::ExprId],
        range: TextRange,
    ) -> Result<TypeId, SmeltError> {
        let mut types: Vec<TypeId> = Vec::new();
        let mut placeholders: Vec<smelt_hir::ExprId> = Vec::new();
        for &elt in elts {
            if self.holds_empty_placeholder(body, elt) {
                placeholders.push(elt);
                continue;
            }
            let ty = Self::expr_ty(body, elt);
            if !types.contains(&ty) {
                types.push(ty);
            }
        }
        for placeholder in placeholders {
            let own_ty = Self::expr_ty(body, placeholder);
            let settled = types.iter().any(|&ty| self.settle_empty_placeholder(body, placeholder, ty));
            if !settled && !types.contains(&own_ty) {
                types.push(own_ty);
            }
        }
        match types.as_slice() {
            [] => Ok(self.intern_type(Type::UNDEFINED)),
            [only] => Ok(*only),
            _ => {
                let span = self.span(range);
                self.union_from_types(types, span)
            }
        }
    }

    /// The type a list, set or dict display takes from its context. A slot of
    /// no static type says nothing about the items: the display keeps the type
    /// its items give it, and goes into the slot as itself.
    fn display_hint(&self, type_hint: Option<TypeId>) -> Option<TypeId> {
        type_hint.filter(|&hint| self.dynamic_slot(hint).is_none())
    }

    /// `type_hint` for a display that `is_own` knows the type of: a slot of
    /// another container (a dict given for an `Iterable`) does not type it. In a
    /// union it is the one member of its own kind; its items tell several apart.
    fn container_hint(&self, type_hint: Option<TypeId>, is_own: impl Fn(&Type) -> bool) -> Option<TypeId> {
        let present = match self.ctx.krate.types.get(type_hint?)? {
            Type::Optional(inner, _) => self.ctx.krate.types.get(*inner)?,
            other => other,
        };
        if let Type::Union(arms) = present {
            let own = arms.iter().copied().filter(|arm| self.ctx.krate.types.get(*arm).is_some_and(&is_own)).collect::<Vec<_>>();
            match own.as_slice() {
                [] => {}
                [only] => return Some(*only),
                _ => return None,
            }
        }
        type_hint.filter(|_| is_own(present) || !matches!(present, Type::List(_) | Type::Set(_) | Type::Dict(..) | Type::Tuple(_)))
    }

    /// The tuple of `len` items that the union `slot` has among its members, when it
    /// has one alone.
    fn tuple_arm(&self, slot: Option<TypeId>, len: usize) -> Option<TypeId> {
        let types = &self.ctx.krate.types;
        let (present, ..) = smelt_hir::type_normalize::peel_optional(types, slot?);
        let Type::Union(members) = types.get(present)? else {
            return None;
        };
        let mut arms = members.iter().filter(|member| matches!(types.get(**member), Some(Type::Tuple(items)) if items.len() == len));
        arms.next().filter(|_| arms.next().is_none()).copied()
    }

    /// The type a display's context gives its item at `position`: a tuple's own
    /// item, a dict's key (0) or value (1), or the one item type of the others.
    fn display_slot(&self, type_hint: Option<TypeId>, position: usize) -> Option<TypeId> {
        let children = match self.ctx.krate.types.get(type_hint?)? {
            Type::Optional(inner, _) => return self.display_slot(Some(*inner), position),
            Type::List(item) | Type::Set(item) => return Some(*item),
            Type::Dict(key, value) => [*key, *value].to_vec(),
            Type::Tuple(items) => items.clone(),
            // The items of a display that goes where anything may.
            Type::PyValue => return type_hint,
            _ => return None,
        };
        children.get(position).copied()
    }

    /// An item of a display whose context wants it at `slot`: a tested value is
    /// read as what the test found, unless the slot is of its own type. A
    /// display inside the display hands the slot on to its own items, and a
    /// callable takes its parameters from the slot.
    fn display_item(&mut self, item: &Expr, slot: Option<TypeId>, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let displays = matches!(
            item,
            Expr::List(_) | Expr::Set(_) | Expr::Tuple(_) | Expr::Dict(_) | Expr::ListComp(_) | Expr::SetComp(_) | Expr::DictComp(_)
        ) || self.empty_container(item).is_some();
        let empty_tuple = matches!(item, Expr::Call(call)
            if call.arguments.args.is_empty() && call.arguments.keywords.is_empty()
                && expr_simple_name(&call.func) == Some("tuple") && !self.program_binds_name("tuple"));
        let is_function = matches!(item, Expr::Name(name) if !self.scope.locals.contains_key(name.id.as_str()) && self.items.get(name.id.as_str()).is_some_and(|named| matches!(self.item_ref(*named), Item::Function(_))));
        let calls = slot.is_some_and(|wanted| self.takes_functions(wanted) || is_function && self.dynamic_slot(wanted).is_some());
        self.note_item_use(item, slot);
        let value = if displays {
            self.callable_operand(item, body, slot)?
        } else if let Expr::Lambda(lambda) = item
            && slot.is_none_or(|wanted| self.dynamic_slot(wanted).is_some())
        {
            // Nothing says what it takes: any value.
            let taken = self.any_lambda_type(lambda);
            self.expression_with_hint(item, body, Some(taken))?
        } else {
            self.expression_with_hint(item, body, slot.filter(|_| calls || empty_tuple))?
        };
        match slot {
            Some(slot) if !self.holds_free_type_param(slot) => {
                let whole = self.tuple_at_slot(value, slot, body)?;
                let held = self.at_class_bound(whole, slot, body);
                let read = self.tested_read_for(held, slot, body);
                let fitted = self.number_parts_at_slot(read, slot, body)?;
                self.require_none(Self::expr_ty(body, fitted), slot, self.span(item.range()))?;
                Ok(fitted)
            }
            _ => Ok(self.whole_tuple(value, body)),
        }
    }

    /// The type of no static type a slot of type `slot` holds: its own, or the
    /// payload of the optional a defaulted parameter is to its callers.
    pub(super) fn dynamic_slot(&self, slot: TypeId) -> Option<TypeId> {
        match self.ctx.krate.types.get(slot)? {
            Type::PyValue => Some(slot),
            Type::Optional(inner, _) => self.dynamic_slot(*inner),
            _ => None,
        }
    }

    /// The item type of a display with no typed context
    /// ([`Self::literal_elements_type`]). In a slot of no static type the items
    /// of an empty display, and items of several types, have no static type
    /// either: nothing there names a union of them.
    fn display_elements_type(
        &mut self,
        body: &mut Body,
        elts: &[smelt_hir::ExprId],
        range: TextRange,
        type_hint: Option<TypeId>,
    ) -> Result<TypeId, SmeltError> {
        let dynamic = type_hint.and_then(|hint| self.dynamic_slot(hint));
        let joined = self.literal_elements_type(body, elts, range);
        let Some(slot) = dynamic else {
            return joined;
        };
        let untyped = elts.is_empty() || joined.as_ref().map_or(true, |&ty| {
            let (item, ..) = smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, ty);
            matches!(self.ctx.krate.types.get(item), Some(Type::Union(_)))
        });
        Ok(match joined {
            Ok(ty) if !untyped => ty,
            _ => slot,
        })
    }

    /// Whether `expr` is an empty list, set or dict literal whose element type
    /// is still the `None` placeholder (no hint reached it).
    fn is_empty_collection_placeholder(&self, body: &Body, expr: smelt_hir::ExprId) -> bool {
        let index = usize::try_from(expr.0).unwrap_or(usize::MAX);
        let empty = match &body.exprs[index].kind {
            ExprKind::ListLit(items) | ExprKind::SetLit(items) => items.is_empty(),
            ExprKind::DictLit(entries) => entries.is_empty(),
            _ => false,
        };
        let types = &self.ctx.krate.types;
        let is_none = |ty: TypeId| types.get(ty).is_some_and(Type::is_bare_absent);
        empty
            && match types.get(body.exprs[index].ty) {
                Some(&Type::List(item) | &Type::Set(item)) => is_none(item),
                Some(&Type::Dict(key, value)) => is_none(key) && is_none(value),
                _ => false,
            }
    }

    /// Whether an empty literal of no known element type is in `expr`: `expr`
    /// itself, or an item of a display (`([], 1)`, `[[]]`).
    fn holds_empty_placeholder(&self, body: &Body, expr: smelt_hir::ExprId) -> bool {
        self.is_empty_collection_placeholder(body, expr)
            || Self::display_items(body, expr).iter().any(|&(item, _)| self.holds_empty_placeholder(body, item))
    }

    /// The items of the display `expr`, each with its position among the item
    /// types of the display's type.
    fn display_items(body: &Body, expr: smelt_hir::ExprId) -> Vec<(smelt_hir::ExprId, usize)> {
        let index = usize::try_from(expr.0).unwrap_or(usize::MAX);
        match &body.exprs[index].kind {
            ExprKind::ListLit(items) | ExprKind::SetLit(items) => items.iter().map(|&item| (item, 0)).collect(),
            ExprKind::TupleLit(items) => items.iter().enumerate().map(|(position, &item)| (item, position)).collect(),
            ExprKind::DictLit(entries) => entries.iter().flat_map(|&(key, value)| [(key, 0), (value, 1)]).collect(),
            _ => Vec::new(),
        }
    }

    /// Whether the display `expr` has the type `ty` once each empty literal in
    /// it takes its element type from there.
    fn empty_placeholders_fit(&self, body: &Body, expr: smelt_hir::ExprId, ty: TypeId) -> bool {
        let own = Self::expr_ty(body, expr);
        let types = &self.ctx.krate.types;
        let same_kind = match (types.get(own), types.get(ty)) {
            (Some(Type::List(_)), Some(Type::List(_)))
            | (Some(Type::Set(_)), Some(Type::Set(_)))
            | (Some(Type::Dict(..)), Some(Type::Dict(..))) => true,
            (Some(Type::Tuple(left)), Some(Type::Tuple(right))) => left.len() == right.len(),
            _ => false,
        };
        own == ty
            || self.holds_empty_placeholder(body, expr)
                && same_kind
                && Self::display_items(body, expr).iter().all(|&(item, position)| {
                    self.display_slot(Some(ty), position).is_some_and(|slot| self.empty_placeholders_fit(body, item, slot))
                })
    }

    /// Give the empty literals in the display `expr` the element types a value
    /// of type `ty` beside it has, as `ty` joins the two (`[] if done else
    /// [1]` is a `list[int]`). Whether `expr` now has the type `ty`.
    fn settle_empty_placeholder(&self, body: &mut Body, expr: smelt_hir::ExprId, ty: TypeId) -> bool {
        if !self.empty_placeholders_fit(body, expr, ty) {
            return false;
        }
        let items = Self::display_items(body, expr);
        let index = usize::try_from(expr.0).unwrap_or(usize::MAX);
        body.exprs[index].ty = ty;
        for (item, position) in items {
            if let Some(slot) = self.display_slot(Some(ty), position) {
                self.settle_empty_placeholder(body, item, slot);
            }
        }
        true
    }

    /// Settle the empty literals of two values of which an expression gives one
    /// (`a if test else b`, `a or b`), each by the other's type.
    fn settle_alternatives(&self, body: &mut Body, left: smelt_hir::ExprId, right: smelt_hir::ExprId) {
        for (empty, beside) in [(left, right), (right, left)] {
            let beside_ty = Self::expr_ty(body, beside);
            let (present, ..) = smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, beside_ty);
            if self.holds_empty_placeholder(body, empty) && !self.holds_empty_placeholder(body, beside) {
                let types = match self.ctx.krate.types.get(present) {
                    Some(Type::Union(members)) => members.as_slice(),
                    _ => std::slice::from_ref(&present),
                };
                let _is_settled = types.iter().any(|&ty| self.settle_empty_placeholder(body, empty, ty));
            }
        }
    }

    /// Refuse a set item or dict key that is one of several types of tuple
    /// (`{(1, "a"), (2.5, "b")}`): `(1, "a")` and `(1.0, "a")` are one key, which
    /// the members of the union do not say of each other.
    fn reject_tuples_of_several_types(&self, ty: TypeId, range: TextRange, role: &str) -> Result<(), SmeltError> {
        let types = &self.ctx.krate.types;
        if let Some(Type::Union(members)) = types.get(ty)
            && members.iter().filter(|member| matches!(types.get(**member), Some(Type::Tuple(_)))).count() > 1
        {
            return Err(SmeltError::unsupported(
                self.span(range),
                format!("a {role} must have one type; this literal mixes types of tuple (annotate or convert the items)"),
            ));
        }
        Ok(())
    }

    /// Lower a Python `lambda` expression as a first-class closure value.
    ///
    /// The body lowers through ordinary expression lowering in its own closure
    /// body ([`Self::python_closure`]), and the resulting closure value can be
    /// stored in a local, passed to a call argument, or returned.
    ///
    /// Python lambda parameters never carry type annotations, so their types can
    /// only come from an expected `Callable[...]`/function `type_hint` supplied
    /// by the surrounding context (an annotated assignment, an annotated call
    /// parameter, a typed return). When no function-typed hint is available the
    /// lambda's parameter types are unknowable and the construct is rejected with
    /// a specific message rather than routed through an erased ABI — keeping the
    /// static-shape-first policy. A lambda called where it is written takes its
    /// call's argument types (`immediate_lambda_call`), and an unannotated
    /// `x = lambda ...` is typed at each call of `x` (`record_lambda_template`).
    fn lambda_expression(
        &mut self,
        lambda: &ruff_python_ast::ExprLambda,
        body: &mut Body,
        type_hint: Option<TypeId>,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let Some(expected) = type_hint else {
            return Err(SmeltError::unsupported(
                self.span(lambda.range),
                "lambda expressions need an expected `Callable[...]` type from their context \
                 (annotate the assignment target or call parameter)",
            ));
        };
        let hint = if self.is_python_value(expected) { self.any_lambda_type(lambda) } else { expected };
        let Some(function) = self.callable_type(hint).cloned() else {
            return Err(SmeltError::unsupported(
                self.span(lambda.range),
                "lambda expressions require a `Callable[...]`/function-typed context",
            ));
        };

        let closure =
            self.lambda_closure(lambda, &function.params, Some(function.return_ty), body)?;
        if closure.return_ty != function.return_ty {
            return Err(SmeltError::unsupported(
                self.span(lambda.range),
                "lambda return type does not match its expected callable annotation",
            ));
        }
        Ok(closure.expr)
    }

    /// Lower a Python f-string (`f"a{expr}b"`) as runtime string concatenation.
    ///
    /// Mirrors the TypeScript template-literal lowering: each literal chunk and
    /// interpolated expression is folded together with `BinOp::Add` on a `String`
    /// result type. The Rust emitter coerces non-string operands of a string
    /// addition via `to_string()`, which matches the common `f"{value}"` case
    /// where `value` formats through `str(...)`.
    ///
    /// Format specifications (`{x:.2f}`), the `repr`/`ascii` conversions
    /// (`{x!r}`, `{x!a}`) and self-documenting expressions (`{x=}`) are not yet
    /// modeled, so they are rejected as unsupported rather than silently
    /// dropped. Implicitly concatenated literal parts (`"a" f"b{x}"`) are
    /// preserved by walking the f-string parts directly instead of the
    /// `elements()` helper, which skips plain string literal parts.
    fn fstring_expression(
        &mut self,
        fstring: &ruff_python_ast::ExprFString,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(fstring.range);
        let mut segments: Vec<TextSegment> = Vec::new();

        for part in fstring.value.iter() {
            match part {
                ruff_python_ast::FStringPartRef::Literal(literal) => {
                    segments.push(TextSegment::Literal(literal.as_str().to_owned()));
                }
                ruff_python_ast::FStringPartRef::FString(inner) => {
                    for element in &inner.elements {
                        match element {
                            ruff_python_ast::InterpolatedStringElement::Literal(literal) => {
                                segments.push(TextSegment::Literal(literal.value.to_string()));
                            }
                            ruff_python_ast::InterpolatedStringElement::Interpolation(interp) => {
                                // A spec written out in full is formatted by
                                // `PyFormat`; one with nested replacement fields
                                // (`{x:{width}.{precision}f}`) is built at run
                                // time, after the value (`PyFormatDynamic`).
                                let mut spec_text = String::new();
                                let mut nested = false;
                                if let Some(format_spec) = &interp.format_spec {
                                    for spec_element in &format_spec.elements {
                                        match spec_element {
                                            ruff_python_ast::InterpolatedStringElement::Literal(literal) => spec_text.push_str(&literal.value),
                                            ruff_python_ast::InterpolatedStringElement::Interpolation(_) => nested = true,
                                        }
                                    }
                                }
                                let spec = Some(spec_text).filter(|written| !written.is_empty() && !nested);
                                // `{x=}` writes its own source text, then the
                                // value: its `repr` unless a conversion or a
                                // format spec says otherwise.
                                let conversion = interp.debug_text.as_ref().map_or(interp.conversion, |debug| {
                                    segments.push(TextSegment::Literal(debug.as_str().to_owned()));
                                    if interp.conversion == ruff_python_ast::ConversionFlag::None && spec.is_none() && !nested {
                                        ruff_python_ast::ConversionFlag::Repr
                                    } else {
                                        interp.conversion
                                    }
                                });
                                let interpolated = self.expression(&interp.expression, body)?;
                                let expr = match interp.format_spec.as_deref().filter(|_| nested) {
                                    Some(format_spec) => {
                                        // The value itself is formatted; only a
                                        // conversion (`!r`, `!s`, `!a`) makes it a `str` first.
                                        let shown = if conversion == ruff_python_ast::ConversionFlag::None {
                                            interpolated
                                        } else {
                                            self.interpolation_text(interpolated, conversion, None, self.span(interp.range), body)?
                                        };
                                        let spec_expr = self.nested_format_spec(format_spec, body)?;
                                        self.dynamic_formatted_value(shown, spec_expr, self.span(interp.range), body)?
                                    }
                                    None => self.interpolation_text(interpolated, conversion, spec, self.span(interp.range), body)?,
                                };
                                segments.push(TextSegment::Expr(expr));
                            }
                        }
                    }
                }
            }
        }

        Ok(self.fold_text_segments(segments, span, body))
    }

    /// Fold text segments into a chain of `str` additions, the first segment
    /// the accumulator base, so literal-only text lowers to one literal.
    fn fold_text_segments(&mut self, segments: Vec<TextSegment>, span: Span, body: &mut Body) -> smelt_hir::ExprId {
        let str_ty = self.intern_type(Type::PyStr);
        // Fold segments into a chain of `String` additions, using the first
        // segment as the accumulator base so a literal-only f-string lowers to a
        // single string literal.
        let mut iter = segments.into_iter();
        let mut acc = match iter.next() {
            Some(TextSegment::Literal(text)) => body.push_expr(HirExpr {
                kind: ExprKind::Literal(Literal::String(text)),
                ty: str_ty,
                span,
            }),
            Some(TextSegment::Expr(expr)) => {
                // Anchor on an empty string literal so the first interpolation is
                // emitted through the string-addition path (which coerces the
                // operand to `String`).
                let empty = body.push_expr(HirExpr {
                    kind: ExprKind::Literal(Literal::String(String::new())),
                    ty: str_ty,
                    span,
                });
                body.push_expr(HirExpr {
                    kind: ExprKind::BinOp {
                        op: BinOp::Add,
                        lhs: empty,
                        rhs: expr,
                    },
                    ty: str_ty,
                    span,
                })
            }
            None => body.push_expr(HirExpr {
                kind: ExprKind::Literal(Literal::String(String::new())),
                ty: str_ty,
                span,
            }),
        };

        for segment in iter {
            let rhs = match segment {
                TextSegment::Literal(text) => {
                    if text.is_empty() {
                        continue;
                    }
                    body.push_expr(HirExpr {
                        kind: ExprKind::Literal(Literal::String(text)),
                        ty: str_ty,
                        span,
                    })
                }
                TextSegment::Expr(expr) => expr,
            };
            acc = body.push_expr(HirExpr {
                kind: ExprKind::BinOp {
                    op: BinOp::Add,
                    lhs: acc,
                    rhs,
                },
                ty: str_ty,
                span,
            });
        }

        acc
    }

    /// The text one replacement field contributes: `value` under its
    /// conversion (`!r` is `repr`, `!a` `ascii`, `!s` `str`) and its format
    /// spec, as `format(value, spec)` writes it. A container, exception or
    /// class instance with Python text formats as its `str`, which the string
    /// `+` fold would otherwise spell the JavaScript way.
    #[expect(clippy::too_many_arguments, reason = "the value, its conversion and spec, and where it lowers")]
    fn interpolation_text(
        &mut self,
        value: smelt_hir::ExprId,
        conversion: ruff_python_ast::ConversionFlag,
        spec: Option<String>,
        interp_span: Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let str_ty = self.intern_type(Type::PyStr);
        if conversion == ruff_python_ast::ConversionFlag::None && self.may_format_itself(Self::expr_ty(body, value)) {
            let text = Literal::String(spec.unwrap_or_default());
            let written = body.push_expr(HirExpr { kind: ExprKind::Literal(text), ty: str_ty, span: interp_span });
            return self.class_formatted_value((value, written), interp_span, body);
        }
        let held = if spec.is_none() { self.held(value, body) } else { value };
        // `!r` is `repr(x)`; a container or an exception
        // formats as its `str`, which is Python text the
        // string `+` fold below would spell the
        // JavaScript way.
        // A format spec asks an `IntEnum` member's number.
        let interpolated = if spec.is_some() && conversion == ruff_python_ast::ConversionFlag::None { self.formatted_member(held, interp_span, body)? } else { held };
        let expr_ty = Self::expr_ty(body, interpolated);
        let formats_itself = spec.is_some() && (self.dynamic_slot(expr_ty).is_some() || self.is_formatted_union(expr_ty));
        let expr = if conversion == ruff_python_ast::ConversionFlag::Ascii {
            self.python_ascii_expr(interpolated, interp_span, body)?
        } else if conversion == ruff_python_ast::ConversionFlag::Repr {
            self.python_text_expr(interpolated, true, interp_span, body)?
        } else if conversion == ruff_python_ast::ConversionFlag::Str
            || !matches!(
                self.ctx.krate.types.get(expr_ty),
                Some(Type::Bool | Type::PyInt | Type::Float | Type::PyStr)
            ) && !formats_itself
                && (self.has_python_text(expr_ty)
                || self.class_text_method(expr_ty, false).is_some())
        {
            self.python_text_expr(interpolated, false, interp_span, body)?
        } else {
            interpolated
        };
        // `f"{x}"` formats `x` with `format(x, "")`, which
        // for `int`, `float` and `bool` is `str(x)`: the
        // same `ToString` cast `str(x)` lowers to, so a
        // float interpolates as `12.0` and an int keeps
        // all its digits (the string `+` fold below
        // would coerce it the JavaScript way).
        let expr = if let Some(spec_text) = spec {
            self.formatted_value(expr, spec_text, interp_span, body)?
        } else if matches!(
            self.ctx.krate.types.get(Self::expr_ty(body, expr)),
            Some(Type::Bool | Type::PyInt | Type::Float)
        ) {
            body.push_expr(HirExpr {
                kind: ExprKind::PrimitiveCast {
                    op: PrimitiveCastOp::ToString,
                    operand: expr,
                },
                ty: str_ty,
                span: interp_span,
            })
        } else {
            expr
        };
        Ok(expr)
    }

    /// `str * int` or `int * str`: Python's sequence repetition, not arithmetic.
    ///
    /// The string operand keeps its own type (a `str` stays `PyStr`), and a
    /// count of zero or less yields the empty string, as `CPython` does; the
    /// emitter clamps an integer count at zero for that. `None` for any other
    /// operand pair, which stays a numeric multiplication.
    #[expect(clippy::too_many_arguments, reason = "one operation, its operands and its lowering position")]
    fn sequence_repeat(
        &mut self,
        operand_kinds: &(Option<Type>, Option<Type>),
        lhs: smelt_hir::ExprId,
        rhs: smelt_hir::ExprId,
        span: Span,
        body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        let (operand, count) = match operand_kinds {
            (Some(Type::String | Type::PyStr), Some(Type::PyInt)) => (lhs, rhs),
            (Some(Type::PyInt), Some(Type::String | Type::PyStr)) => (rhs, lhs),
            _ => return None,
        };
        // A count past a machine word is `CPython`'s `OverflowError`.
        let size = self.py_int_as_size(count, body);
        let ty = Self::expr_ty(body, operand);
        Some(body.push_expr(HirExpr {
            kind: ExprKind::StringRepeat {
                operand,
                count: size,
                count_checked: false,
            },
            ty,
            span,
        }))
    }

    /// Whether `ty` is a union of types a format spec formats, each its own way:
    /// `f"{value:5}"` puts an `int` to the right and a `str` to the left.
    fn is_formatted_union(&self, ty: TypeId) -> bool {
        let is_formatted = |arm: &TypeId| self.enum_data(*arm).is_some() || matches!(self.ctx.krate.types.get(*arm), Some(Type::Bool | Type::PyInt | Type::Float | Type::PyStr));
        matches!(self.ctx.krate.types.get(ty), Some(Type::Union(arms)) if arms.iter().all(is_formatted))
    }

    /// Whether `format` of a value of type `ty` may ask a `__format__` of the program.
    fn may_format_itself(&self, ty: TypeId) -> bool {
        let is_one_value = matches!(self.ctx.krate.types.get(ty), Some(Type::PyValue | Type::TypeParam { .. } | Type::Class { .. } | Type::Optional(..) | Type::Union(_)));
        is_one_value && self.may_answer_by(ty, &[FORMAT_METHOD])
    }

    /// `format(value, spec)` by the `__format__` the program writes for the class of
    /// `value`, which is found when it runs where no static type says it.
    fn class_formatted_value(&mut self, (value, spec): (smelt_hir::ExprId, smelt_hir::ExprId), span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        if self.class_method_dispatch(Self::expr_ty(body, value), FORMAT_METHOD).is_some() {
            return self.protocol_method_expr(ProtocolMethodCall { receiver: value, method: FORMAT_METHOD.to_owned(), args: vec![spec] }, body);
        }
        self.program_code_ran();
        self.item_call_at_run_time((value, FORMAT_METHOD, spec), Some(Type::PyStr), span, body)
    }

    /// `format(value, spec)` for a non-empty `spec`: an `int`, `float` or
    /// `str` through `CPython`'s format-spec mini-language. A `bool` formats as
    /// the `int` it is (`f"{True:>5}"` is `'    1'`); any other type has no
    /// format of its own.
    fn formatted_value(
        &mut self,
        given: smelt_hir::ExprId,
        spec: String,
        span: Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let value = self.formatted_member(given, span, body)?;
        let value_ty = Self::expr_ty(body, value);
        if self.is_formatted_union(value_ty) {
            return self.union_member_dispatch(value, span, body, |this, member, inner| this.formatted_value(member, spec.clone(), span, inner));
        }
        let shown = match self.ctx.krate.types.get(value_ty) {
            Some(Type::PyInt | Type::Float | Type::PyStr) => value,
            // A value of no static type is formatted by the type it holds.
            _ if self.dynamic_slot(value_ty).is_some() => {
                let ty = self.intern_type(Type::PyValue);
                self.at_dynamic_slot(value, ty, body)?
            }
            Some(Type::Bool) => {
                let ty = self.intern_type(Type::PyInt);
                self.number_beside(value, ty, body)
            }
            _ => {
                return Err(SmeltError::unsupported(
                    span,
                    "a format spec is supported for int, float, bool and str values",
                ));
            }
        };
        let ty = self.intern_type(Type::PyStr);
        Ok(body.push_expr(HirExpr { kind: ExprKind::PyFormat { value: shown, spec }, ty, span }))
    }

    /// The `str` a format spec with nested replacement fields builds: its
    /// literal parts and each field's text, in order (`{width}` is
    /// `format(width, "")`, a field's own conversion and spec applying).
    fn nested_format_spec(
        &mut self,
        format_spec: &ruff_python_ast::InterpolatedStringFormatSpec,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let str_ty = self.intern_type(Type::PyStr);
        let span = self.span(format_spec.range);
        let mut text = body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::String(String::new())), ty: str_ty, span });
        for element in &format_spec.elements {
            let part = match element {
                ruff_python_ast::InterpolatedStringElement::Literal(literal) => body.push_expr(HirExpr {
                    kind: ExprKind::Literal(Literal::String(literal.value.to_string())),
                    ty: str_ty,
                    span,
                }),
                ruff_python_ast::InterpolatedStringElement::Interpolation(field) => {
                    let mut inner_spec = String::new();
                    for inner in field.format_spec.iter().flat_map(|spec| spec.elements.iter()) {
                        match inner {
                            ruff_python_ast::InterpolatedStringElement::Literal(literal) => inner_spec.push_str(&literal.value),
                            ruff_python_ast::InterpolatedStringElement::Interpolation(_) => {
                                return Err(SmeltError::unsupported(
                                    self.span(field.range),
                                    "a format spec nests replacement fields one level deep at most",
                                ));
                            }
                        }
                    }
                    let value = self.expression(&field.expression, body)?;
                    let field_span = self.span(field.range);
                    let shown = self.interpolation_text(value, field.conversion, Some(inner_spec).filter(|spec| !spec.is_empty()), field_span, body)?;
                    self.python_text_expr(shown, false, field_span, body)?
                }
            };
            text = body.push_expr(HirExpr { kind: ExprKind::BinOp { op: BinOp::Add, lhs: text, rhs: part }, ty: str_ty, span });
        }
        Ok(text)
    }

    /// `format(value, spec)` for a spec built at run time: an `int`, `float`,
    /// `bool` (as the `int` it is) or `str`, as [`Self::formatted_value`].
    fn dynamic_formatted_value(
        &mut self,
        given: smelt_hir::ExprId,
        spec: smelt_hir::ExprId,
        span: Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        if self.may_format_itself(Self::expr_ty(body, given)) {
            return self.class_formatted_value((given, spec), span, body);
        }
        let value = self.formatted_member(given, span, body)?;
        let value_ty = Self::expr_ty(body, value);
        if self.is_formatted_union(value_ty) {
            return self.union_member_dispatch(value, span, body, |this, member, inner| this.dynamic_formatted_value(member, spec, span, inner));
        }
        let shown = match self.ctx.krate.types.get(value_ty) {
            Some(Type::PyInt | Type::Float | Type::PyStr) => value,
            // A value of no static type is formatted by the type it holds.
            _ if self.dynamic_slot(value_ty).is_some() => {
                let ty = self.intern_type(Type::PyValue);
                self.at_dynamic_slot(value, ty, body)?
            }
            // An empty spec prints `True`, any other the number.
            Some(Type::Bool) => {
                let ty = self.intern_type(Type::PyInt);
                body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value }, ty, span })
            }
            _ => {
                return Err(SmeltError::unsupported(
                    span,
                    "a format spec is supported for int, float, bool and str values",
                ));
            }
        };
        let ty = self.intern_type(Type::PyStr);
        Ok(body.push_expr(HirExpr { kind: ExprKind::PyFormatDynamic { value: shown, spec }, ty, span }))
    }

    /// Lower a Python conditional expression (`then if cond else else_`). What
    /// its context expects is what each branch is expected to be.
    fn if_expression(
        &mut self,
        if_expr: &ruff_python_ast::ExprIf,
        body: &mut Body,
        type_hint: Option<TypeId>,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let cond = self.python_condition(&if_expr.test, body)?;
        // Each branch reads what the test proves, as an `if` statement's do.
        let facts = self.narrowing_facts(&if_expr.test, body);
        let then_branch = self.with_narrowings(&facts.then_facts, |this| this.expression_with_hint(&if_expr.body, body, type_hint))?;
        let else_branch = self.with_narrowings(&facts.else_facts, |this| this.expression_with_hint(&if_expr.orelse, body, type_hint))?;
        let (then_expr, else_expr) = self.whole_alternatives((then_branch, else_branch), body);
        self.settle_alternatives(body, then_expr, else_expr);
        // Branches of different types make the expression their union, as
        // `ty` types it (`node if found else None` is `Node | None`): each
        // branch's value is stored at that type where the branch ends.
        let then_ty = Self::expr_ty(body, then_expr);
        let else_ty = Self::expr_ty(body, else_expr);
        let ty = self.either_type((then_ty, else_ty), self.span(if_expr.range))?;
        Ok(body.push_expr(HirExpr {
            kind: ExprKind::Conditional {
                cond,
                then_expr,
                else_expr,
            },
            ty,
            span: self.span(if_expr.range),
        }))
    }

    /// The type of a conditional whose branches have the types `then_ty` and
    /// `else_ty`.
    fn either_type(&mut self, (then_ty, else_ty): (TypeId, TypeId), span: Span) -> Result<TypeId, SmeltError> {
        if then_ty == else_ty || self.is_python_value(then_ty) {
            return Ok(then_ty);
        }
        if self.is_python_value(else_ty) {
            return Ok(else_ty);
        }
        let joined = self.union_from_types(vec![then_ty, else_ty], span)?;
        if !self.type_assignable_to(then_ty, joined) || !self.type_assignable_to(else_ty, joined) {
            return Err(SmeltError::unsupported(span, "conditional expression branches must have one type, or types a union holds"));
        }
        Ok(joined)
    }

    /// Lower a binary arithmetic operator expression.
    fn binop_expression(
        &mut self,
        b: &ruff_python_ast::ExprBinOp,
        type_hint: Option<TypeId>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(b.range);
        if b.op == Operator::Mod
            && let Expr::StringLiteral(template) = b.left.as_ref()
            && let Some(text) = self.percent_format_expression(template.value.to_str(), &b.right, span, body)?
        {
            return Ok(text);
        }
        // The lists a sum is made of have the type of the sum: `[*steps, lambda x: x]`.
        let slot = self.container_hint(type_hint, |kind| matches!(kind, Type::List(_))).filter(|_| b.op == Operator::Add).map(|hint| smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, hint).0);
        // Items of no static type say nothing: each part keeps the type of its own.
        let typed = slot.filter(|sum| !matches!(self.ctx.krate.types.get(*sum), Some(&Type::List(item)) if self.is_python_value(item)));
        let hint_of = |operand: &Expr| typed.filter(|_| matches!(operand, Expr::List(_) | Expr::ListComp(_) | Expr::BinOp(_)));
        let left = self.expression_with_hint(&b.left, body, hint_of(&b.left))?;
        let right = self.expression_with_hint(&b.right, body, hint_of(&b.right))?;
        if let Some(answer) = self.library_operator(b.op, left, right, span, body)? {
            return Ok(answer);
        }
        let is_set_operator = matches!(b.op, Operator::BitOr | Operator::BitAnd | Operator::BitXor | Operator::Sub);
        let (lhs, rhs) = if is_set_operator { self.views_combined((&b.left, left), (&b.right, right), span, body)? } else { (left, right) };
        if let Some(expr) = self.set_operator_expression(b.op, lhs, rhs, span, body)? {
            return Ok(expr);
        }
        let op = Self::python_arithmetic_op(b.op).ok_or_else(|| {
            SmeltError::unsupported(span, format!("binary operator '{}' is not supported", b.op))
        })?;
        self.python_arithmetic(op, lhs, rhs, span, body)
    }

    /// Python's in-place set operators: `s |= t`, `s &= t`, `s -= t` and
    /// `s ^= t` on a set `s` MUTATE it (`set.__ior__` and friends), so every
    /// alias sees the new members; rebinding `s` to `s | t` would leave the
    /// aliases behind. `None` when `target` is not a set.
    #[expect(clippy::too_many_arguments, reason = "one operation, its operands and its lowering position")]
    pub(super) fn set_in_place_update(
        &mut self,
        op: Operator,
        target: smelt_hir::ExprId,
        other: smelt_hir::ExprId,
        span: Span,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let target_ty = Self::expr_ty(body, target);
        // What a value of no static type holds decides the operator when it runs.
        if !matches!(self.ctx.krate.types.get(target_ty), Some(Type::Set(_))) || self.is_python_value(Self::expr_ty(body, other)) {
            return Ok(None);
        }
        let set_op = match op {
            Operator::BitOr => smelt_hir::SetBinaryOp::Union,
            Operator::BitAnd => smelt_hir::SetBinaryOp::Intersection,
            Operator::Sub => smelt_hir::SetBinaryOp::Difference,
            Operator::BitXor => smelt_hir::SetBinaryOp::SymmetricDifference,
            _ => return Err(SmeltError::unsupported(span, format!("augmented operator '{op}=' is not defined for sets"))),
        };
        let items = self
            .read_at_type(other, target_ty, body)?
            .ok_or_else(|| SmeltError::unsupported(span, "in-place set operators require two sets of the same element type"))?;
        let ty = self.intern_type(Type::UNDEFINED);
        Ok(Some(body.push_expr(HirExpr {
            kind: ExprKind::SetUpdate { op: set_op, set: target, other: items },
            ty,
            span,
        })))
    }

    /// Python's in-place list operators: `xs += ys` and `xs *= n` MUTATE `xs`
    /// (`list.__iadd__` extends it, `list.__imul__` repeats it in place), so
    /// every alias of the list sees the change; rebinding `xs` to `xs + ys`
    /// would leave the aliases behind. Pushes the update and answers `true`
    /// when `target` is a list.
    #[expect(clippy::too_many_arguments, reason = "one operation, its operands and its lowering position")]
    pub(super) fn list_in_place_update(
        &mut self,
        op: Operator,
        target: smelt_hir::ExprId,
        other: smelt_hir::ExprId,
        span: Span,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<bool, SmeltError> {
        let target_ty = Self::expr_ty(body, target);
        // What a value of no static type holds decides the operator when it runs.
        if !matches!(self.ctx.krate.types.get(target_ty), Some(Type::List(_))) || self.is_python_value(Self::expr_ty(body, other)) {
            return Ok(false);
        }
        let none_ty = self.intern_type(Type::UNDEFINED);
        match op {
            Operator::Add => {
                let item = match self.ctx.krate.types.get(target_ty) {
                    Some(&Type::List(item)) => self.items_of_tuple(other, item, body)?,
                    _ => None,
                };
                let given = self.numbers_at_slot(item.unwrap_or(other), target_ty, body)?;
                let added = self
                    .read_at_type(given, target_ty, body)?
                    .ok_or_else(|| SmeltError::unsupported(span, "list += needs a list of the same element type"))?;
                let extend = body.push_expr(HirExpr { kind: ExprKind::ListExtend { list: target, other: added }, ty: none_ty, span });
                body.push_stmt_to_block(block, HirStmt::Expr(extend));
                Ok(true)
            }
            Operator::Mult => {
                let count = self.member_value(other, body);
                if !matches!(self.ctx.krate.types.get(Self::expr_ty(body, count)), Some(Type::PyInt)) {
                    return Err(SmeltError::unsupported(span, "list *= needs an int count"));
                }
                // The repeated elements are read before the list is emptied.
                let size = self.py_int_as_size(count, body);
                let repeated = body.push_expr(HirExpr { kind: ExprKind::ListRepeat { list: target, count: size }, ty: target_ty, span });
                let repeated_local = body.push_local(LocalDecl {
                    name: None,
                    ty: target_ty,
                    mutable: false,
                    span,
                });
                let pattern = body.push_pattern(smelt_hir::Pattern::Binding(repeated_local));
                body.push_stmt_to_block(block, HirStmt::Let { pat: pattern, ty: target_ty, value: Some(repeated) });
                let read = body.push_expr(HirExpr { kind: ExprKind::Local(repeated_local), ty: target_ty, span });
                let clear = body.push_expr(HirExpr { kind: ExprKind::ListClear { list: target }, ty: none_ty, span });
                body.push_stmt_to_block(block, HirStmt::Expr(clear));
                let extend = body.push_expr(HirExpr { kind: ExprKind::ListExtend { list: target, other: read }, ty: none_ty, span });
                body.push_stmt_to_block(block, HirStmt::Expr(extend));
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    /// Python's set operators on two sets: `|` union, `&` intersection, `-`
    /// difference and `^` symmetric difference, each a NEW set (the operands
    /// are not mutated). `None` when either operand is not a set.
    #[expect(clippy::too_many_arguments, reason = "one operation, its operands and its lowering position")]
    fn set_operator_expression(
        &mut self,
        op: Operator,
        lhs: smelt_hir::ExprId,
        rhs: smelt_hir::ExprId,
        span: Span,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if let Some(combined) = self.union_combined(op, (lhs, rhs), span, body)? {
            return Ok(Some(combined));
        }
        let left_ty = Self::expr_ty(body, lhs);
        let right_ty = Self::expr_ty(body, rhs);
        if !matches!(self.ctx.krate.types.get(left_ty), Some(Type::Set(_)))
            || !matches!(self.ctx.krate.types.get(right_ty), Some(Type::Set(_)))
        {
            return Ok(None);
        }
        let set_op = match op {
            Operator::BitOr => smelt_hir::SetBinaryOp::Union,
            Operator::BitAnd => smelt_hir::SetBinaryOp::Intersection,
            Operator::Sub => smelt_hir::SetBinaryOp::Difference,
            Operator::BitXor => smelt_hir::SetBinaryOp::SymmetricDifference,
            _ => return Err(SmeltError::unsupported(span, format!("binary operator '{op}' is not defined for sets"))),
        };
        let made = self.set_algebra(set_op, (lhs, rhs), ("set operators require two sets of the same element type", span), body)?;
        // The first operand says which of the two kinds the answer is.
        Ok(Some(if self.is_frozen_view(lhs, body) { self.frozen(made, body) } else { made }))
    }

    /// The set `op` makes of two others, refused with `mismatch` where no type holds
    /// the items of both.
    fn set_algebra(
        &mut self,
        op: smelt_hir::SetBinaryOp,
        (one, other): (smelt_hir::ExprId, smelt_hir::ExprId),
        (mismatch, span): (&'static str, Span),
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let own = Self::expr_ty(body, one);
        let (left, right) = self.read_together(one, other, body)?.ok_or_else(|| SmeltError::unsupported(span, mismatch))?;
        let ty = Self::expr_ty(body, left);
        let made = body.push_expr(HirExpr { kind: ExprKind::SetBinary { op, left, right }, ty, span });
        // What is left of a set has items of its own type.
        if op == smelt_hir::SetBinaryOp::Difference {
            return Ok(self.read_at_type(made, own, body)?.unwrap_or(made));
        }
        Ok(made)
    }

    /// The arithmetic a Python operator stands for, when Smelt models it.
    const fn python_arithmetic_op(op: Operator) -> Option<PythonArithmetic> {
        match op {
            Operator::Add => Some(PythonArithmetic::Plain(BinOp::Add)),
            Operator::Sub => Some(PythonArithmetic::Plain(BinOp::Sub)),
            Operator::Mult => Some(PythonArithmetic::Plain(BinOp::Mul)),
            Operator::Div => Some(PythonArithmetic::Division(PythonDivisionOp::TrueDiv)),
            Operator::FloorDiv => Some(PythonArithmetic::Division(PythonDivisionOp::FloorDiv)),
            Operator::Mod => Some(PythonArithmetic::Division(PythonDivisionOp::Mod)),
            Operator::Pow => Some(PythonArithmetic::Power),
            Operator::LShift => Some(PythonArithmetic::Shift(PyNumericOp::Shl)),
            Operator::RShift => Some(PythonArithmetic::Shift(PyNumericOp::Shr)),
            Operator::BitOr => Some(PythonArithmetic::Bitwise(BinOp::BitOr)),
            Operator::BitXor => Some(PythonArithmetic::Bitwise(BinOp::BitXor)),
            Operator::BitAnd => Some(PythonArithmetic::Bitwise(BinOp::BitAnd)),
            Operator::MatMult => Some(PythonArithmetic::MatMul),
        }
    }

    /// The operands of an arithmetic operator, a `bool` among them as the `int`
    /// it is. `&`, `|` and `^` of two `bool`s answer a `bool`, so those stay,
    /// and beside an `int`, which may hold one, the `bool` goes in as itself.
    fn bool_operands(
        &mut self,
        op: PythonArithmetic,
        lhs: smelt_hir::ExprId,
        rhs: smelt_hir::ExprId,
        body: &mut Body,
    ) -> (smelt_hir::ExprId, smelt_hir::ExprId) {
        let types = &self.ctx.krate.types;
        let is_bool = |value: smelt_hir::ExprId| types.get(Self::expr_ty(body, value)) == Some(&Type::Bool);
        let (left, right) = (is_bool(lhs), is_bool(rhs));
        let bitwise = matches!(op, PythonArithmetic::Bitwise(_));
        if left == right && (bitwise || !left) {
            return (lhs, rhs);
        }
        let int = self.intern_type(Type::PyInt);
        [(lhs, left), (rhs, right)]
            .map(|(value, converts)| {
                if !converts {
                    return value;
                }
                if !bitwise {
                    return self.number_beside(value, int, body);
                }
                let span = Self::expr_span(body, value);
                let kind = ExprKind::PrimitiveCast { op: PrimitiveCastOp::BoolBesideInt, operand: value };
                body.push_expr(HirExpr { kind, ty: int, span })
            })
            .into()
    }

    /// Apply Python's numeric tower to two lowered operands.
    ///
    /// Arithmetic mixing `int` and `float` promotes the `int` (`1 + 2.5 == 3.5`)
    /// through the same raising conversion `float(x)` lowers to, so codegen
    /// never sees a `SmeltPyInt` meet an `f64`. Two `int`s stay exact: `+ - *`
    /// and the bitwise operators are `int` operators at every magnitude, `/`
    /// is correctly rounded true division into a `float` (`7 / 2 == 3.5`), `//`
    /// and `%` floor toward negative infinity, `**` is an exact `int` unless
    /// its exponent is a negative constant (then a `float`, `2 ** -1 == 0.5`),
    /// and every operator that can raise (`ZeroDivisionError`, a negative
    /// shift count) lowers to a [`PyNumericOp`] call a `try` can catch.
    #[expect(clippy::too_many_arguments, reason = "one operation, its operands and its lowering position")]
    fn python_arithmetic(
        &mut self,
        op: PythonArithmetic,
        one: smelt_hir::ExprId,
        other: smelt_hir::ExprId,
        span: Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        if let Some(answer) = self.operator_by_method(AskedOperator { op, in_place: false }, (one, other), span, body)? {
            return Ok(answer);
        }
        let whole = self.named_tuples_joined(op, (one, other), body)?;
        if let Some(tuple) = self.tuple_arithmetic(op, whole.0, whole.1, span, body)? {
            return Ok(tuple);
        }
        let [given, added] = <[_; 2]>::from(whole).map(|operand| self.at_value_bound(operand, body));
        if let Some(answer) = self.arithmetic_by_argument(op, false, given, added, span, body) {
            return Ok(answer);
        }
        self.require_known_operands([given, added], span, body)?;
        let (lhs, rhs) = (self.member_value(given, body), self.member_value(added, body));
        if let Some(counted) = self.py_counter_arithmetic(op, lhs, rhs, span, body) {
            return Ok(counted);
        }
        if let Some(made) = self.collection_operation(op, (lhs, rhs), span, body)? {
            return Ok(made);
        }
        if let Some(dynamic) = self.dynamic_arithmetic(op, false, lhs, rhs, span, body) {
            return Ok(dynamic);
        }
        if op == PythonArithmetic::Division(PythonDivisionOp::Mod) && matches!(self.ctx.krate.types.get(Self::expr_ty(body, lhs)), Some(Type::PyStr)) {
            return Ok(self.percent_format_at_run_time(lhs, rhs, span, body));
        }
        let (lhs, rhs) = self.bool_operands(op, lhs, rhs, body);
        let operand_kinds = (
            self.ctx.krate.types.get(Self::expr_ty(body, lhs)).cloned(),
            self.ctx.krate.types.get(Self::expr_ty(body, rhs)).cloned(),
        );
        let both_numeric = matches!(
            operand_kinds,
            (Some(Type::PyInt | Type::Float), Some(Type::PyInt | Type::Float))
        );
        let both_int = matches!(operand_kinds, (Some(Type::PyInt), Some(Type::PyInt)));
        // A union operand (`int | float`: a `min`/`max` of mixed arguments,
        // a function annotated `-> int | float`) runs the operation on the
        // member it holds (`union_member_arithmetic`).
        if matches!(operand_kinds, (Some(Type::Union(_)), _) | (_, Some(Type::Union(_)))) {
            return self.union_member_arithmetic(op, lhs, rhs, span, body);
        }
        let any_float = matches!(operand_kinds, (Some(Type::Float), _) | (_, Some(Type::Float)));
        if op == PythonArithmetic::Plain(BinOp::Mul)
            && let Some(repeat) = self.sequence_repeat(&operand_kinds, lhs, rhs, span, body)
        {
            return Ok(repeat);
        }
        if let Some(joined) = self.dict_union(op, (lhs, rhs), span, body)? {
            return Ok(joined);
        }
        if let PythonArithmetic::Plain(sequence_op @ (BinOp::Add | BinOp::Mul)) = op
            && let Some(sequence) = self.sequence_arithmetic(sequence_op, &operand_kinds, lhs, rhs, span, body)?
        {
            return Ok(sequence);
        }
        let (left, right) = if both_numeric && any_float {
            (self.promote_int_to_float(lhs, body), self.promote_int_to_float(rhs, body))
        } else {
            (lhs, rhs)
        };
        self.special_methods_ran(&[left, right], ARITHMETIC_METHODS, body);
        let lhs_ty = Self::expr_ty(body, left);
        match op {
            PythonArithmetic::Plain(plain_op) => {
                Ok(body.push_expr(HirExpr {
                    kind: ExprKind::BinOp { op: plain_op, lhs: left, rhs: right },
                    ty: lhs_ty,
                    span,
                }))
            }
            PythonArithmetic::Division(division_op) if both_int => {
                let int_op = match division_op {
                    PythonDivisionOp::TrueDiv => PyNumericOp::TrueDiv,
                    PythonDivisionOp::FloorDiv => PyNumericOp::FloorDiv,
                    PythonDivisionOp::Mod => PyNumericOp::Mod,
                };
                Ok(self.py_numeric_call(int_op, vec![left, right], span, body))
            }
            PythonArithmetic::Division(division_op) if both_numeric => {
                let divisor_checked = !Self::is_nonzero_constant(right, body);
                let kind = if division_op == PythonDivisionOp::TrueDiv && !divisor_checked {
                    ExprKind::BinOp {
                        op: BinOp::Div,
                        lhs: left,
                        rhs: right,
                    }
                } else {
                    ExprKind::PythonDivision {
                        op: division_op,
                        lhs: left,
                        rhs: right,
                        divisor_checked,
                    }
                };
                Ok(body.push_expr(HirExpr {
                    kind,
                    ty: lhs_ty,
                    span,
                }))
            }
            PythonArithmetic::Division(PythonDivisionOp::TrueDiv) => {
                Ok(body.push_expr(HirExpr {
                    kind: ExprKind::BinOp {
                        op: BinOp::Div,
                        lhs: left,
                        rhs: right,
                    },
                    ty: lhs_ty,
                    span,
                }))
            }
            PythonArithmetic::Division(division_op) => Err(SmeltError::unsupported(
                span,
                format!("operator '{}' needs int or float operands", division_op.source_text()),
            )),
            PythonArithmetic::Power if both_int => {
                let pow = if Self::is_negative_int_constant(right, body) {
                    PyNumericOp::PowFloat
                } else {
                    PyNumericOp::Pow
                };
                Ok(self.py_numeric_call(pow, vec![left, right], span, body))
            }
            PythonArithmetic::Power if both_numeric => {
                Ok(self.py_numeric_call(PyNumericOp::FloatPow, vec![left, right], span, body))
            }
            PythonArithmetic::Shift(shift) if both_int => {
                Ok(self.py_numeric_call(shift, vec![left, right], span, body))
            }
            PythonArithmetic::Bitwise(bitwise_op) if both_int || matches!(operand_kinds, (Some(Type::Bool), Some(Type::Bool))) => Ok(body.push_expr(HirExpr {
                kind: ExprKind::BinOp { op: bitwise_op, lhs: left, rhs: right },
                ty: lhs_ty,
                span,
            })),
            PythonArithmetic::Power => Err(SmeltError::unsupported(
                span,
                "operator '**' needs int or float operands",
            )),
            PythonArithmetic::Shift(_) | PythonArithmetic::Bitwise(_) => Err(
                SmeltError::unsupported(span, "shift and bitwise operators need two int operands"),
            ),
            PythonArithmetic::MatMul => Err(SmeltError::unsupported(span, "operator '@' needs an instance whose class answers it")),
        }
    }

    /// `lhs <op> rhs` where an operand has no static type (`Any`): the types
    /// the operands hold when it runs decide it (`ExprKind::PyValueCall`), so
    /// its result has no static type either. `in_place` is the augmented
    /// assignment's form, which changes a mutable container in place. `None`
    /// for typed operands.
    #[expect(clippy::too_many_arguments, reason = "one operation, its operands and its lowering position")]
    fn dynamic_arithmetic(
        &mut self,
        op: PythonArithmetic,
        in_place: bool,
        lhs: smelt_hir::ExprId,
        rhs: smelt_hir::ExprId,
        span: Span,
        body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        use smelt_hir::PyValueOp;
        if let Some(answer) = self.arithmetic_by_argument(op, in_place, lhs, rhs, span, body) {
            return Some(answer);
        }
        if !self.is_python_value(Self::expr_ty(body, lhs)) && !self.is_python_value(Self::expr_ty(body, rhs)) {
            return None;
        }
        let arithmetic = op.as_method()?;
        self.special_methods_ran(&[lhs, rhs], ARITHMETIC_METHODS, body);
        let ty = self.intern_type(Type::PyValue);
        // A new container holds values of any type, which a typed name of it
        // then reads.
        for made in [Type::List(ty), Type::Set(ty), Type::Dict(ty, ty)] {
            self.intern_type(made);
        }
        let kind = ExprKind::PyValueCall { op: if in_place { PyValueOp::InPlace(arithmetic) } else { PyValueOp::Arithmetic(arithmetic) }, left: lhs, right: rhs };
        Some(body.push_expr(HirExpr { kind, ty, span }))
    }

    /// `template % values` where the template or what it formats is known only
    /// when it runs. A `str` always answers a `str`.
    fn percent_format_at_run_time(&mut self, template: smelt_hir::ExprId, given: smelt_hir::ExprId, span: Span, body: &mut Body) -> smelt_hir::ExprId {
        let values = self.whole_tuple(given, body);
        let (any, text) = (self.intern_type(Type::PyValue), self.intern_type(Type::PyStr));
        self.special_methods_ran(&[values], &["__str__", "__repr__"], body);
        let kind = ExprKind::PyValueCall { op: smelt_hir::PyValueOp::Arithmetic(smelt_hir::PyArithmeticOp::Mod), left: template, right: values };
        let value = body.push_expr(HirExpr { kind, ty: any, span });
        body.push_expr(HirExpr { kind: ExprKind::PyValueRead { value, target: text, can_fail: true }, ty: text, span })
    }

    /// Whether `ty` is a value of no static type (`Any`, `object`).
    pub(super) fn is_python_value(&self, ty: TypeId) -> bool {
        matches!(self.ctx.krate.types.get(ty), Some(Type::PyValue))
    }

    /// `lhs <op> rhs` where an operand is a concrete union: Python
    /// dispatches on the member the value holds (`union_binary_dispatch`).
    #[expect(clippy::too_many_arguments, reason = "one operation, its operands and its lowering position")]
    fn union_member_arithmetic(
        &mut self,
        op: PythonArithmetic,
        lhs: smelt_hir::ExprId,
        rhs: smelt_hir::ExprId,
        span: Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        self.union_binary_dispatch(lhs, rhs, span, body, |this, left, right, inner| {
            this.python_arithmetic(op, left, right, span, inner)
        })
    }

    /// A binary operation where an operand is a concrete union, lowered by
    /// `lower` once per member of that operand (`union_member_dispatch`).
    /// Both operands are evaluated once, in order, before the dispatch; when
    /// both are unions the right one is split the same way inside each
    /// branch, since `lower` sees it still a union.
    #[expect(clippy::too_many_arguments, reason = "one operation, its operands, its lowering position and the per-member lowering")]
    fn union_binary_dispatch(
        &mut self,
        lhs: smelt_hir::ExprId,
        rhs: smelt_hir::ExprId,
        span: Span,
        body: &mut Body,
        mut lower: impl FnMut(&mut Self, smelt_hir::ExprId, smelt_hir::ExprId, &mut Body) -> Result<smelt_hir::ExprId, SmeltError>,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let lhs_ty = Self::expr_ty(body, lhs);
        let rhs_ty = Self::expr_ty(body, rhs);
        let block = body.push_block(span);
        let left = self.bind_temporary(lhs, span, body, block);
        let right = self.bind_temporary(rhs, span, body, block);
        let left_is_union = matches!(self.ctx.krate.types.get(lhs_ty), Some(Type::Union(_)));
        let (split, split_ty, other, other_ty) =
            if left_is_union { (left, lhs_ty, right, rhs_ty) } else { (right, rhs_ty, left, lhs_ty) };
        let split_read = body.push_expr(HirExpr { kind: ExprKind::Local(split), ty: split_ty, span });
        let result = self.union_member_dispatch(split_read, span, body, |this, member_value, inner| {
            let other_read = inner.push_expr(HirExpr { kind: ExprKind::Local(other), ty: other_ty, span });
            if left_is_union {
                lower(this, member_value, other_read, inner)
            } else {
                lower(this, other_read, member_value, inner)
            }
        })?;
        let result_ty = Self::expr_ty(body, result);
        let block_index = usize::try_from(block.0).map_err(|error| SmeltError::unsupported(span, error.to_string()))?;
        body.blocks[block_index].tail = Some(result);
        Ok(body.push_expr(HirExpr { kind: ExprKind::Block(block), ty: result_ty, span }))
    }

    /// Bind `value` to a fresh immutable temporary in `block`, evaluating it
    /// there once.
    fn bind_temporary(
        &mut self,
        value: smelt_hir::ExprId,
        span: Span,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> smelt_hir::LocalId {
        self.hold_operand(value, ("__smelt_operand", span), body, block)
    }

    /// Bind `value` to a fresh immutable local of `block` that is named after
    /// `name`: to the one that holds it, for a value made for a call.
    fn hold_operand(&mut self, value: smelt_hir::ExprId, (name, span): (&str, Span), body: &mut Body, block: smelt_hir::BlockId) -> smelt_hir::LocalId {
        if let Some(held) = self.already_held(value, body, block) {
            return held;
        }
        let ty = Self::expr_ty(body, value);
        let local = body.push_local(self.synthetic_local(name, ty, false, span));
        let pat = body.push_pattern(HirPattern::Binding(local));
        body.push_stmt_to_block(block, HirStmt::Let { pat, ty, value: Some(value) });
        // It holds the same value, so the same members of a union.
        if let Some(proved) = self.proved_type(value, body) {
            self.scope.narrowed.prove(&[(NarrowKey::Local(local), Fact::sure(proved))]);
        }
        local
    }

    /// Read the attribute `attr` of the evaluated `receiver`. One held in a
    /// union reads it from the member it is, so a property of one member runs
    /// where another member stores the attribute.
    fn attribute_expression(
        &mut self,
        receiver: smelt_hir::ExprId,
        attr: &ruff_python_ast::ExprAttribute,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(attr.range);
        let receiver_ty = Self::expr_ty(body, receiver);
        if matches!(attr.ctx, ruff_python_ast::ExprContext::Load)
            && matches!(self.ctx.krate.types.get(receiver_ty), Some(Type::Union(_)))
        {
            return self.union_member_dispatch(receiver, span, body, |this, member, inner| this.attribute_expression(member, attr, inner));
        }
        if self.is_python_value(receiver_ty) {
            return self.untyped_attribute(receiver, attr, body);
        }
        if let Some(read) = self.range_attribute(receiver, attr.attr.as_str(), span, body) {
            return Ok(read);
        }
        if let Some(read) = self.library_attribute(receiver, attr, body)? {
            return Ok(read);
        }
        if receiver_ty == self.py_exception_type() {
            return self.exception_attribute_expr(receiver, attr, body);
        }
        if let Some(answer) = self.exception_own_attribute(receiver, attr, body) {
            return Ok(answer);
        }
        if let Some(read) = self.instance_class_variable_read(attr, receiver, body)? {
            return Ok(read);
        }
        if matches!(attr.ctx, ruff_python_ast::ExprContext::Load)
            && let Some(told) = self.os_error_attribute(receiver, attr, body)?
        {
            return Ok(told);
        }
        let field = self.intern_name(attr.attr.as_str());
        if matches!(attr.ctx, ruff_python_ast::ExprContext::Store) {
            return self.attribute_place(receiver, field, span, body);
        }
        let read = self.attribute_read(receiver, field, span, body)?;
        // A property may return `Self`.
        Ok(self.at_own_class(read, receiver_ty, attr.attr.as_str(), body))
    }

    /// An operation on `value`, a concrete union, run on the member it holds:
    /// `lower` builds the operation once per member, from the value read as
    /// that member, and the member test (`ExprKind::UnionArmTest`) picks the
    /// branch at run time:
    ///
    /// ```text
    /// v = value                         # evaluated once
    /// if v holds int:   result = lower(v as int)
    /// elif ...
    /// else:             result = lower(v as float)   # the last member
    /// result
    /// ```
    ///
    /// The result has each branch's type: one type when every branch agrees
    /// (`int | float` times a `float` is a `float`), else their union (`int |
    /// float` plus `1` is an `int | float`). A member `lower` refuses refuses
    /// the whole operation, as it would for that member alone; a union with a
    /// `None` member (an optional) is refused.
    fn union_member_dispatch(
        &mut self,
        value: smelt_hir::ExprId,
        span: Span,
        body: &mut Body,
        mut lower: impl FnMut(&mut Self, smelt_hir::ExprId, &mut Body) -> Result<smelt_hir::ExprId, SmeltError>,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let union_ty = Self::expr_ty(body, value);
        let Some(Type::Union(every)) = self.ctx.krate.types.get(union_ty).cloned() else {
            return Err(SmeltError::unsupported(span, "internal error: expected a union operand"));
        };
        let members = self.held_members(value, every, body);
        if members.iter().any(|member| matches!(self.ctx.krate.types.get(*member), Some(Type::None(_) | Type::Union(_)))) {
            return Err(SmeltError::unsupported(span, "an operation on a union with a `None` member is not supported; test for `None` first"));
        }
        let block = body.push_block(span);
        let split = self.bind_temporary(value, span, body, block);
        let mut branches = Vec::with_capacity(members.len());
        for &member in &members {
            let read = body.push_expr(HirExpr { kind: ExprKind::Local(split), ty: union_ty, span });
            let member_value = body.push_expr(HirExpr { kind: ExprKind::UnknownCast { value: read, target: member }, ty: member, span });
            branches.push((member, lower(self, member_value, body)?));
        }
        let mut result_types: Vec<TypeId> = Vec::new();
        for (_, result) in &branches {
            let ty = Self::expr_ty(body, *result);
            if !result_types.contains(&ty) {
                result_types.push(ty);
            }
        }
        let result_ty = match result_types.as_slice() {
            [single] => *single,
            _ => self.union_from_types(result_types, span)?,
        };
        let result = body.push_local(self.synthetic_local("__smelt_result", result_ty, true, span));
        let result_pat = body.push_pattern(HirPattern::Binding(result));
        body.push_stmt_to_block(block, HirStmt::Let { pat: result_pat, ty: result_ty, value: None });
        let bool_ty = self.intern_type(Type::Bool);
        let none_ty = self.intern_type(Type::UNDEFINED);
        let mut current = block;
        let last = branches.len().saturating_sub(1);
        for (index, (member, branch_value)) in branches.into_iter().enumerate() {
            let assign_block = body.push_block(span);
            let target = body.push_expr(HirExpr { kind: ExprKind::Local(result), ty: result_ty, span });
            body.push_stmt_to_block(assign_block, HirStmt::Assign { target, value: branch_value });
            if index == last {
                let nested = body.push_expr(HirExpr { kind: ExprKind::Block(assign_block), ty: none_ty, span });
                body.push_stmt_to_block(current, HirStmt::Expr(nested));
                break;
            }
            let tested = body.push_expr(HirExpr { kind: ExprKind::Local(split), ty: union_ty, span });
            let cond = body.push_expr(HirExpr { kind: ExprKind::UnionArmTest { value: tested, arms: vec![member] }, ty: bool_ty, span });
            let otherwise = body.push_block(span);
            body.push_stmt_to_block(current, HirStmt::If { cond, then_block: assign_block, else_block: Some(otherwise) });
            current = otherwise;
        }
        let tail = body.push_expr(HirExpr { kind: ExprKind::Local(result), ty: result_ty, span });
        let block_index = usize::try_from(block.0).map_err(|error| SmeltError::unsupported(span, error.to_string()))?;
        body.blocks[block_index].tail = Some(tail);
        Ok(body.push_expr(HirExpr { kind: ExprKind::Block(block), ty: result_ty, span }))
    }

    /// Python's sequence `+` and `*` on lists and tuples: `xs + ys` is a new
    /// list (or tuple) of both operands' elements, `xs * n` and `n * xs` the
    /// elements `n` times over, sharing the elements themselves as `CPython`
    /// does. `None` for any other operand pair.
    ///
    /// A tuple's length is part of its type, so tuple repetition needs a
    /// constant count; two lists (or tuples) of different element types would
    /// need a union element type the source did not spell, and are refused.
    #[expect(clippy::too_many_arguments, reason = "one operation, its operands and its lowering position")]
    fn sequence_arithmetic(
        &mut self,
        op: BinOp,
        operand_kinds: &(Option<Type>, Option<Type>),
        lhs: smelt_hir::ExprId,
        rhs: smelt_hir::ExprId,
        span: Span,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        match (op, operand_kinds) {
            (BinOp::Add, (Some(Type::List(left)), Some(Type::List(right)))) if left != right && (self.is_python_value(*left) || self.is_python_value(*right)) => {
                let any = self.intern_type(Type::PyValue);
                let ty = self.intern_type(Type::List(any));
                let at_any = |value: smelt_hir::ExprId, inner: &mut Body| inner.push_expr(HirExpr { kind: ExprKind::TypeAssert { value }, ty, span });
                let (one, other) = (at_any(lhs, body), at_any(rhs, body));
                Ok(Some(body.push_expr(HirExpr { kind: ExprKind::ListConcat { left: one, right: other }, ty, span })))
            }
            (BinOp::Add, (Some(Type::List(_)), Some(Type::List(_)))) => {
                let (one, other) = self
                    .read_together(lhs, rhs, body)?
                    .ok_or_else(|| SmeltError::unsupported(span, "list + list needs two lists of the same element type"))?;
                let ty = Self::expr_ty(body, one);
                Ok(Some(body.push_expr(HirExpr { kind: ExprKind::ListConcat { left: one, right: other }, ty, span })))
            }
            (BinOp::Mul, (Some(Type::List(_)), Some(Type::PyInt)) | (Some(Type::PyInt), Some(Type::List(_)))) => {
                let (list, count) = if matches!(operand_kinds.0, Some(Type::List(_))) { (lhs, rhs) } else { (rhs, lhs) };
                // A count past a machine word is `CPython`'s `OverflowError`.
                let size = self.py_int_as_size(count, body);
                let ty = Self::expr_ty(body, list);
                Ok(Some(body.push_expr(HirExpr { kind: ExprKind::ListRepeat { list, count: size }, ty, span })))
            }
            (BinOp::Add, (Some(Type::Tuple(left)), Some(Type::Tuple(right)))) => {
                let parts = [(lhs, left.clone()), (rhs, right.clone())];
                Ok(Some(self.tuple_from_parts(&parts, span, body)))
            }
            (BinOp::Mul, (Some(Type::Tuple(items)), Some(Type::PyInt)) | (Some(Type::PyInt), Some(Type::Tuple(items)))) => {
                let (tuple, count) = if matches!(operand_kinds.0, Some(Type::Tuple(_))) { (lhs, rhs) } else { (rhs, lhs) };
                let Some(constant) = Self::small_int_constant(count, body) else {
                    return Err(SmeltError::unsupported(
                        span,
                        "tuple * n needs a constant n: a tuple's length is part of its type",
                    ));
                };
                let times = usize::try_from(constant.max(0)).unwrap_or(0);
                let parts = vec![(tuple, items.clone()); times];
                Ok(Some(self.tuple_from_parts(&parts, span, body)))
            }
            _ => Ok(None),
        }
    }

    /// The tuple of every element of each `(tuple, element types)` part, in
    /// order: each part is evaluated once and read element by element.
    fn tuple_from_parts(
        &mut self,
        parts: &[(smelt_hir::ExprId, Vec<TypeId>)],
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let mut elements = Vec::new();
        let mut element_tys = Vec::new();
        for (tuple, items) in parts {
            for (index, item_ty) in items.iter().enumerate() {
                elements.push(body.push_expr(HirExpr {
                    kind: ExprKind::TupleIndex { tuple: *tuple, index },
                    ty: *item_ty,
                    span,
                }));
                element_tys.push(*item_ty);
            }
        }
        let ty = self.intern_type(Type::Tuple(element_tys));
        body.push_expr(HirExpr { kind: ExprKind::TupleLit(elements), ty, span })
    }

    /// A raising Python numeric operation over `args`, typed as the operation
    /// answers.
    pub(super) fn py_numeric_call(
        &mut self,
        op: PyNumericOp,
        args: Vec<smelt_hir::ExprId>,
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let py_int = self.intern_type(Type::PyInt);
        let ty = self.intern_type(match op {
            PyNumericOp::Parse
            | PyNumericOp::ParseBase
            | PyNumericOp::FromFloat
            | PyNumericOp::FloorDiv
            | PyNumericOp::Mod
            | PyNumericOp::Pow
            | PyNumericOp::PowMod
            | PyNumericOp::Shl
            | PyNumericOp::Shr
            | PyNumericOp::RoundToInt
            | PyNumericOp::RoundInt
            | PyNumericOp::HashInt
            | PyNumericOp::HashFloat
            | PyNumericOp::HashText
            | PyNumericOp::HashTuple
            | PyNumericOp::HashValue => Type::PyInt,
            PyNumericOp::ToFloat
            | PyNumericOp::TrueDiv
            | PyNumericOp::PowFloat
            | PyNumericOp::FloatPow
            | PyNumericOp::ParseFloat
            | PyNumericOp::RoundFloat => Type::Float,
            PyNumericOp::ToIndex | PyNumericOp::ToSize | PyNumericOp::Ord => Type::Int,
            PyNumericOp::Chr => Type::PyStr,
            PyNumericOp::Range => Type::List(py_int),
        });
        body.push_expr(HirExpr {
            kind: ExprKind::PyNumericCall { op, args },
            ty,
            span,
        })
    }

    /// A machine integer (`len(xs)`, a `str.find` position, a `list.count`)
    /// as the Python `int` it is: `kind` is pushed at `i64` and converted, so
    /// the operations shared with TypeScript keep their machine type.
    pub(super) fn machine_int_as_py_int(
        &mut self,
        kind: ExprKind,
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let machine_ty = self.intern_type(Type::Int);
        let value = body.push_expr(HirExpr { kind, ty: machine_ty, span });
        let ty = self.intern_type(Type::PyInt);
        body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value }, ty, span })
    }

    /// A Python `int` operand at a position that takes a machine index (a
    /// subscript): converted with `IndexError` past `i64`. Any other operand
    /// is returned unchanged.
    pub(super) fn py_int_as_index(
        &mut self,
        operand: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        self.py_int_as_machine(operand, PyNumericOp::ToIndex, body)
    }

    /// A Python `int` operand at a position that takes a machine size (a
    /// repeat count, a bound): converted with `OverflowError` past `i64`.
    pub(super) fn py_int_as_size(
        &mut self,
        operand: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        self.py_int_as_machine(operand, PyNumericOp::ToSize, body)
    }

    /// A Python `int` slice bound as a machine one: `CPython` clamps a bound
    /// past a machine word to the word's range (`xs[:2**70]` is all of `xs`),
    /// which the saturating conversion is.
    pub(super) fn py_int_as_clamped_bound(
        &mut self,
        operand: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        if !matches!(self.ctx.krate.types.get(Self::expr_ty(body, operand)), Some(Type::PyInt)) {
            return operand;
        }
        let span = Self::expr_span(body, operand);
        let ty = self.intern_type(Type::Int);
        if let Some(value) = Self::small_int_constant(operand, body) {
            return body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::Int(value)), ty, span });
        }
        body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value: operand }, ty, span })
    }

    /// See [`Self::py_int_as_index`]. A small constant converts statically.
    fn py_int_as_machine(
        &mut self,
        operand: smelt_hir::ExprId,
        op: PyNumericOp,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        if !matches!(self.ctx.krate.types.get(Self::expr_ty(body, operand)), Some(Type::PyInt)) {
            return operand;
        }
        let span = Self::expr_span(body, operand);
        if let Some(value) = Self::small_int_constant(operand, body) {
            let ty = self.intern_type(Type::Int);
            return body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::Int(value)), ty, span });
        }
        self.py_numeric_call(op, vec![operand], span, body)
    }

    /// The literal `-value` of an `int` literal operand, in the narrowest
    /// spelling that holds it.
    fn negated_int_literal(operand: smelt_hir::ExprId, body: &Body) -> Option<Literal> {
        let index = usize::try_from(operand.0).ok()?;
        match &body.exprs.get(index)?.kind {
            ExprKind::Literal(Literal::Int(value)) => Some(
                value.checked_neg().map_or_else(
                    || Literal::BigInt(i128::from(*value).checked_neg().unwrap_or_default().to_string()),
                    Literal::Int,
                ),
            ),
            ExprKind::Literal(Literal::BigInt(digits)) => {
                let negated = digits.strip_prefix('-').map_or_else(|| format!("-{digits}"), str::to_owned);
                Some(negated.parse::<i64>().map_or(Literal::BigInt(negated), Literal::Int))
            }
            _ => None,
        }
    }

    /// The value of an `int` constant that fits `i64` (`3`, `-1`).
    fn small_int_constant(expr: smelt_hir::ExprId, body: &Body) -> Option<i64> {
        let index = usize::try_from(expr.0).ok()?;
        match &body.exprs.get(index)?.kind {
            ExprKind::Literal(Literal::Int(value)) => Some(*value),
            ExprKind::UnaryOp { op: UnaryOp::Neg, operand } => {
                Self::small_int_constant(*operand, body)?.checked_neg()
            }
            _ => None,
        }
    }

    /// Whether an operand is an `int` constant below zero (`-1`), which makes
    /// `**` answer a `float`.
    fn is_negative_int_constant(expr: smelt_hir::ExprId, body: &Body) -> bool {
        let index = usize::try_from(expr.0).unwrap_or(usize::MAX);
        match body.exprs.get(index).map(|found| &found.kind) {
            Some(ExprKind::UnaryOp { op: UnaryOp::Neg, operand }) => {
                Self::is_positive_int_constant(*operand, body)
            }
            Some(ExprKind::Literal(Literal::Int(value))) => *value < 0,
            _ => false,
        }
    }

    /// Whether an operand is an `int` constant above zero.
    fn is_positive_int_constant(expr: smelt_hir::ExprId, body: &Body) -> bool {
        let index = usize::try_from(expr.0).unwrap_or(usize::MAX);
        match body.exprs.get(index).map(|found| &found.kind) {
            Some(ExprKind::Literal(Literal::Int(value))) => *value > 0,
            Some(ExprKind::Literal(Literal::BigInt(digits))) => !digits.starts_with('-'),
            _ => false,
        }
    }

    /// The place a lowered subscript writes to: reading `d[k]` raises on a missing
    /// key, storing to it inserts one; reading `xs[i]` raises past the end,
    /// storing to it is the plain indexed store. A key is stored at the type the
    /// dict declares.
    fn subscript_store_target(
        &mut self,
        target: smelt_hir::ExprId,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let read_index = usize::try_from(target.0).unwrap_or(usize::MAX);
        let read = &body.exprs[read_index];
        let (ty, span) = (read.ty, read.span);
        let (receiver, index) = match read.kind {
            ExprKind::PythonDictRead { dict, key } => match self.ctx.krate.types.get(Self::expr_ty(body, dict)) {
                Some(&Type::Dict(key_ty, _)) => {
                    let given = self.tuple_at_slot(key, key_ty, body)?;
                    let number = self.numbers_at_slot(given, key_ty, body)?;
                    // A key of no static type goes in as any value does: it is one of
                    // the dict's type, or raises.
                    let is_untyped = self.holds_python_value(Self::expr_ty(body, number));
                    (dict, if is_untyped { self.at_dynamic_slot(number, key_ty, body)? } else { number })
                }
                _ => (dict, key),
            },
            ExprKind::PythonListRead { list, index } => (list, index),
            ExprKind::PythonSequenceRead { sequence, index } => (sequence, index),
            _ => return Ok(target),
        };
        Ok(body.push_expr(HirExpr { kind: ExprKind::Index { receiver, index }, ty, span }))
    }

    /// `read`, the `d[k]` of `d[k] += 1`, over names for `d` and `k` when the
    /// store makes a `float` of `k`. That conversion can raise, and `CPython`
    /// reads the item and adds first, so the store is a statement of its own
    /// ([`Self::aug_assign`]) that still writes the dict and key first read. The
    /// name shares the dict: one with `float`s in its key is a shared handle.
    fn named_update_read(&mut self, read: smelt_hir::ExprId, body: &mut Body, block: smelt_hir::BlockId) -> smelt_hir::ExprId {
        let item = &body.exprs[usize::try_from(read.0).unwrap_or(usize::MAX)];
        let (ty, span) = (item.ty, item.span);
        let ExprKind::PythonDictRead { dict, key } = item.kind else {
            return read;
        };
        let dict_ty = Self::expr_ty(body, dict);
        let Some(&Type::Dict(slot, _)) = self.ctx.krate.types.get(dict_ty) else {
            return read;
        };
        let given_ty = Self::expr_ty(body, key);
        let is_converted = (self.holds_float(slot) && self.has_int_at_float(given_ty, slot)) || (given_ty != slot && self.holds_python_value(given_ty));
        if !is_converted {
            return read;
        }
        let dict_name = self.bind_temporary(dict, span, body, block);
        let key_name = self.bind_temporary(key, span, body, block);
        let named_dict = body.push_expr(HirExpr { kind: ExprKind::Local(dict_name), ty: dict_ty, span });
        let named_key = body.push_expr(HirExpr { kind: ExprKind::Local(key_name), ty: given_ty, span });
        body.push_expr(HirExpr { kind: ExprKind::PythonDictRead { dict: named_dict, key: named_key }, ty, span })
    }

    /// Whether a value of type `ty` has a `float` in it.
    fn holds_float(&self, ty: TypeId) -> bool {
        self.ctx.krate.types.holds(ty, |kind| matches!(kind, Type::Float))
    }

    /// The value `d[k] += 1` reads: the item under the key equal to `k`, which
    /// is not yet the key the store makes of it.
    fn subscript_update_read(&mut self, target: smelt_hir::ExprId, body: &mut Body) -> smelt_hir::ExprId {
        let read = &body.exprs[usize::try_from(target.0).unwrap_or(usize::MAX)];
        let (ty, span) = (read.ty, read.span);
        let ExprKind::PythonDictRead { dict, key } = read.kind else {
            return target;
        };
        let Some(&Type::Dict(key_ty, _)) = self.ctx.krate.types.get(Self::expr_ty(body, dict)) else {
            return target;
        };
        let looked_up = self.number_beside(key, key_ty, body);
        if looked_up == key {
            return target;
        }
        body.push_expr(HirExpr { kind: ExprKind::PythonDictRead { dict, key: looked_up }, ty, span })
    }

    /// Whether an operand is a numeric constant other than zero, which `/`, `//`
    /// and `%` cannot raise on.
    fn is_nonzero_constant(expr: smelt_hir::ExprId, body: &Body) -> bool {
        let index = usize::try_from(expr.0).unwrap_or(usize::MAX);
        match &body.exprs[index].kind {
            ExprKind::Literal(Literal::Int(value)) => *value != 0,
            ExprKind::Literal(Literal::Float(value)) => *value != 0.0,
            ExprKind::PrimitiveCast { operand, .. }
            | ExprKind::UnaryOp {
                op: UnaryOp::Neg,
                operand,
            } => Self::is_nonzero_constant(*operand, body),
            _ => false,
        }
    }

    /// Cast an `int`-typed operand to `float` (`float(x)`); any other operand
    /// is returned unchanged. See the numeric-tower rule in
    /// [`Self::binop_expression`].
    fn promote_int_to_float(
        &mut self,
        operand: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        if !matches!(
            self.ctx.krate.types.get(Self::expr_ty(body, operand)),
            Some(Type::PyInt)
        ) {
            return operand;
        }
        let span = Self::expr_span(body, operand);
        // A constant converts exactly at compile time; anything else may be
        // past `f64`'s range, which `float(n)` raises on.
        if let Some(value) = Self::small_int_constant(operand, body)
            && value.unsigned_abs() <= 1_u64 << 53_u32
        {
            let float_ty = self.intern_type(Type::Float);
            #[expect(clippy::cast_precision_loss, clippy::as_conversions, reason = "the value is within 2^53, exact in f64")]
            let exact = value as f64;
            return body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::Float(exact)), ty: float_ty, span });
        }
        self.py_numeric_call(PyNumericOp::ToFloat, vec![operand], span, body)
    }

    /// Lower a boolean operator or Python's value-returning `or` fallback.
    fn boolop_expression(
        &mut self,
        b: &ruff_python_ast::ExprBoolOp,
        body: &mut Body,
        type_hint: Option<TypeId>,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let op = match b.op {
            BoolOp::And => BinOp::And,
            BoolOp::Or => BinOp::Or,
        };
        // Left-fold: ((a op b) op c)
        let values: &[Expr] = b.values.as_ref();
        let Some((first, rest)) = values.split_first() else {
            return Err(SmeltError::unsupported(
                self.span(b.range),
                "boolean operations require at least one value",
            ));
        };
        let mut acc = self.expression(first, body)?;
        // Each operand runs only when the ones before it did not decide the
        // result, so it reads what they proved: their true side for `and`
        // (`x is not None and len(x) > 0`), their false side for `or`.
        let mut proven: Vec<(NarrowKey, Fact)> = Vec::new();
        let mut previous = first;
        for value in rest {
            let facts = self.with_narrowings(&proven, |this| this.narrowing_facts(previous, body));
            if self.runs_program_code(previous) {
                for (_, fact) in &mut proven {
                    fact.is_doubtful = true;
                }
            }
            proven.extend(if b.op == BoolOp::And { facts.then_facts } else { facts.else_facts });
            previous = value;
            let rhs = self.with_narrowings(&proven, |this| this.expression(value, body))?;
            let span = Span::new(
                self.file_id,
                Self::expr_span(body, acc).start,
                Self::expr_span(body, rhs).end,
            );
            if let Some(chosen) = self.value_bool_op(b.op, (acc, rhs), span, body, type_hint)? {
                acc = chosen;
                continue;
            }
            acc = self.short_circuit(op, acc, rhs, span, body);
        }
        Ok(acc)
    }

    /// `lhs and rhs` / `lhs or rhs` over two `bool`s, evaluating `rhs` only
    /// when `lhs` does not decide the result, as Python does: a conditional
    /// (`rhs if lhs else False`, `True if lhs else rhs`), never an eager
    /// operator, so a call in `rhs` runs only when it is reached.
    #[expect(clippy::too_many_arguments, reason = "one operation, its operands and its lowering position")]
    fn short_circuit(
        &mut self,
        op: BinOp,
        lhs: smelt_hir::ExprId,
        rhs: smelt_hir::ExprId,
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let bool_ty = self.intern_type(Type::Bool);
        let decided = body.push_expr(HirExpr {
            kind: ExprKind::Literal(Literal::Bool(op == BinOp::Or)),
            ty: bool_ty,
            span,
        });
        let (then_expr, else_expr) = if op == BinOp::Or { (decided, rhs) } else { (rhs, decided) };
        body.push_expr(HirExpr {
            kind: ExprKind::Conditional { cond: lhs, then_expr, else_expr },
            ty: bool_ty,
            span,
        })
    }

    /// Lower `lhs or rhs` / `lhs and rhs` over operands that are not both
    /// `bool`, where Python returns one of the operands: `lhs or rhs` is
    /// `lhs if lhs else rhs` and `lhs and rhs` is `rhs if lhs else lhs`, the
    /// test being `lhs`'s truth test. `lhs` is evaluated once (bound to a
    /// temporary unless it is a local or a literal) and `rhs` only when it is
    /// the result. Operands of two types make it either of them, as the branches
    /// of a conditional do. `None` for two `bool`s, which `short_circuit`
    /// lowers.
    #[expect(clippy::too_many_arguments, reason = "one operation, its operands and its lowering position")]
    fn value_bool_op(
        &mut self,
        op: BoolOp,
        operands: (smelt_hir::ExprId, smelt_hir::ExprId),
        span: Span,
        body: &mut Body,
        type_hint: Option<TypeId>,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let (lhs, rhs) = self.whole_alternatives(operands, body);
        self.settle_alternatives(body, lhs, rhs);
        let lhs_ty = Self::expr_ty(body, lhs);
        let rhs_ty = Self::expr_ty(body, rhs);
        if self.ctx.krate.types.get(lhs_ty) == Some(&Type::Bool)
            && self.ctx.krate.types.get(rhs_ty) == Some(&Type::Bool)
        {
            return Ok(None);
        }
        // `opt or default` with `opt: T | None` is a `T` or what `default` is:
        // `opt` is the result only when it is present (and true).
        let keeps_absence = lhs_ty == rhs_ty || self.is_python_value(rhs_ty) || self.ctx.krate.types.get(rhs_ty).is_some_and(Type::is_bare_absent);
        let payload_or = match self.ctx.krate.types.get(lhs_ty) {
            Some(&Type::Optional(inner, _)) if op == BoolOp::Or && !keeps_absence => Some(inner),
            _ => None,
        };
        let types = (payload_or.unwrap_or(lhs_ty), rhs_ty);
        let ty = match self.value_or_result_type(types.0, types.1, type_hint) {
            Some(ty) => ty,
            None => self.either_type(types, span)?,
        };
        let (block, tested, mut lhs_value) = self.read_twice(lhs, span, body);
        let cond = self.python_truth(tested, span, body)?;
        if let Some(inner) = payload_or {
            // The result read of a present `opt` is its payload.
            let value_index = usize::try_from(lhs_value.0).unwrap_or(usize::MAX);
            let ExprKind::Local(local) = body.exprs[value_index].kind else {
                return Err(SmeltError::unsupported(span, "`or` over an optional needs a named left operand"));
            };
            lhs_value = self.narrowed_local_read(local, inner, span, body);
        }
        let (then_expr, else_expr) = if op == BoolOp::Or { (lhs_value, rhs) } else { (rhs, lhs_value) };
        let conditional = body.push_expr(HirExpr { kind: ExprKind::Conditional { cond, then_expr, else_expr }, ty, span });
        Self::block_result(block, conditional, body).map(Some)
    }

    /// `operand` as two reads of one evaluation. A local or a literal is read
    /// twice as it is; anything else is bound once to a temporary, in the block
    /// whose value reads it ([`Self::block_result`]).
    fn read_twice(
        &mut self,
        operand: smelt_hir::ExprId,
        span: Span,
        body: &mut Body,
    ) -> (Option<smelt_hir::BlockId>, smelt_hir::ExprId, smelt_hir::ExprId) {
        let index = usize::try_from(operand.0).unwrap_or(usize::MAX);
        if matches!(body.exprs[index].kind, ExprKind::Local(_) | ExprKind::Literal(_)) {
            return (None, operand, operand);
        }
        let ty = Self::expr_ty(body, operand);
        let block = body.push_block(span);
        let name = self.intern_synthesized_name("__smelt_bool_operand");
        let local = body.push_local(LocalDecl { name: Some(name), ty, mutable: false, span });
        let pat = body.push_pattern(HirPattern::Binding(local));
        body.push_stmt_to_block(block, HirStmt::Let { pat, ty, value: Some(operand) });
        let first = body.push_expr(HirExpr { kind: ExprKind::Local(local), ty, span });
        let second = body.push_expr(HirExpr { kind: ExprKind::Local(local), ty, span });
        (Some(block), first, second)
    }

    /// `(name := value)`: the assignment, and then what the name holds.
    fn named_expression(&mut self, named: &ruff_python_ast::ExprNamed, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let block = body.push_block(self.span(named.range));
        let assigned = Stmt::Assign(StmtAssign {
            node_index: ruff_python_ast::AtomicNodeIndex::default(),
            range: named.range,
            targets: vec![(*named.target).clone()],
            value: named.value.clone(),
        });
        self.statement_in_block(&assigned, body, block)?;
        // In a comprehension it is a name of the function around it.
        if let Some(name) = expr_simple_name(&named.target)
            && let Some(&local) = self.scope.locals.get(name)
        {
            self.scope.named.insert(name.to_owned(), local);
        }
        let held = self.expression(&named.target, body)?;
        Self::block_result(Some(block), held, body)
    }

    /// `value`, as the value of `block` when [`Self::read_twice`] made one.
    pub(crate) fn block_result(block: Option<smelt_hir::BlockId>, value: smelt_hir::ExprId, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let Some(bound) = block else {
            return Ok(value);
        };
        let (ty, span) = (Self::expr_ty(body, value), Self::expr_span(body, value));
        let index = usize::try_from(bound.0).map_err(|error| SmeltError::unsupported(span, error.to_string()))?;
        body.blocks[index].tail = Some(value);
        Ok(body.push_expr(HirExpr { kind: ExprKind::Block(bound), ty, span }))
    }

    /// `n is flag` of an `int` and a `bool`: `n` is that object when it holds a
    /// `bool`, and the same one. `None` for any other pair of types.
    fn int_is_bool(&mut self, lhs: smelt_hir::ExprId, rhs: smelt_hir::ExprId, span: Span, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let types = &self.ctx.krate.types;
        let (int, flag) = match (types.get(Self::expr_ty(body, lhs)), types.get(Self::expr_ty(body, rhs))) {
            (Some(Type::PyInt), Some(Type::Bool)) => (lhs, rhs),
            (Some(Type::Bool), Some(Type::PyInt)) => (rhs, lhs),
            _ => return Ok(None),
        };
        let int_ty = Self::expr_ty(body, int);
        let bool_ty = self.intern_type(Type::Bool);
        let (block, tested, compared) = self.read_twice(int, span, body);
        let holds_bool = body.push_expr(HirExpr {
            kind: ExprKind::PyValueInstance { value: tested, targets: vec![PyInstanceTarget::Bool] },
            ty: bool_ty,
            span,
        });
        let number = body.push_expr(HirExpr { kind: ExprKind::PrimitiveCast { op: PrimitiveCastOp::ToInt, operand: flag }, ty: int_ty, span });
        let equal = body.push_expr(HirExpr { kind: ExprKind::BinOp { op: BinOp::Eq, lhs: compared, rhs: number }, ty: bool_ty, span });
        let same = self.short_circuit(BinOp::And, holds_bool, equal, span, body);
        Self::block_result(block, same, body).map(Some)
    }

    /// Resolve the HIR result type for value-returning Python `or` / `and`.
    fn value_or_result_type(
        &mut self,
        lhs_ty: TypeId,
        rhs_ty: TypeId,
        type_hint: Option<TypeId>,
    ) -> Option<TypeId> {
        if lhs_ty == rhs_ty || self.is_python_value(lhs_ty) {
            return Some(lhs_ty);
        }
        if self.is_python_value(rhs_ty) {
            return Some(rhs_ty);
        }
        if let Some(hint) = type_hint
            && let Some(Type::Optional(inner, _)) = self.ctx.krate.types.get(hint)
            && ((*inner == lhs_ty && self.ctx.krate.types.get(rhs_ty).is_some_and(Type::is_bare_absent))
                || (*inner == rhs_ty && self.ctx.krate.types.get(lhs_ty).is_some_and(Type::is_bare_absent)))
        {
            return Some(hint);
        }
        if self.ctx.krate.types.get(rhs_ty).is_some_and(Type::is_bare_absent) {
            return Some(self.intern_type(Type::Optional(lhs_ty, smelt_hir::Absence::Undefined)));
        }
        if self.ctx.krate.types.get(lhs_ty).is_some_and(Type::is_bare_absent) {
            return Some(self.intern_type(Type::Optional(rhs_ty, smelt_hir::Absence::Undefined)));
        }
        None
    }

    /// Whether a value of type `ty` may be a list, dict, set, container of
    /// `collections` or instance: an object whose `is` comparison reads its identity
    /// rather than its contents. A member of an `Enum` equals no other object.
    fn may_be_an_object(&self, ty: TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::List(_) | Type::Dict(_, _) | Type::Set(_)) => true,
            Some(Type::Optional(present, _)) => self.may_be_an_object(*present),
            Some(Type::Union(members)) => members.iter().any(|member| self.may_be_an_object(*member)),
            Some(Type::Class { name, .. }) if self.class_item_named(*name).is_some() => {
                self.ctx.krate.symbols.get(*name).is_none_or(|spelled| self.enum_class_named(spelled).is_none())
            }
            _ => self.py_collection_item_type(ty).is_some(),
        }
    }

    /// Lower a comparison expression.  Only single-op, non-chained comparisons.
    fn compare_expression(
        &mut self,
        c: &ruff_python_ast::ExprCompare,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(c.range);
        if let Some(compared) = self.exact_class_comparison(c, body)? {
            return Ok(compared);
        }
        if let Some(found) = self.item_method_contains(c, body)? {
            return Ok(found);
        }
        // `a < b < c` is `a < b and b < c` with `b` evaluated once and `c`
        // only when `a < b` holds: each comparison reads the operand the one
        // before it lowered, and the conjunction short-circuits.
        let mut lhs = self.expression(c.first_operand(), body)?;
        let mut chained: Option<smelt_hir::ExprId> = None;
        for (op, comparator) in c.ops.iter().zip(c.comparators()) {
            let rhs = self.expression(comparator, body)?;
            let comparison = self.compare_values(*op, (lhs, rhs), span, body)?;
            chained = Some(chained.map_or(comparison, |previous| {
                self.short_circuit(BinOp::And, previous, comparison, span, body)
            }));
            lhs = rhs;
        }
        chained.ok_or_else(|| SmeltError::unsupported(span, "a comparison needs an operator"))
    }

    /// One comparison `lhs op rhs` of two lowered operands, either of which may be
    /// a view, a range or one of several containers.
    fn compare_values(&mut self, op: CmpOp, (lhs, rhs): AskedPair, span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        if let Some(told) = self.union_compared(op, (lhs, rhs), span, body)? {
            return Ok(told);
        }
        if let Some(told) = self.fresh_view_compared(op, (lhs, rhs), body)? {
            return Ok(told);
        }
        let views = self.compared_views(op, (lhs, rhs), body)?;
        let ranges = self.ranges_compared(op, views, body)?;
        let (one, other) = self.mappings_compared(op, ranges, body);
        self.compare_pair(op, one, other, span, body)
    }

    /// One comparison `lhs op rhs` of two lowered operands.
    #[expect(clippy::too_many_arguments, reason = "one operation, its operands and its lowering position")]
    fn compare_pair(
        &mut self,
        op: CmpOp,
        left: smelt_hir::ExprId,
        right: smelt_hir::ExprId,
        span: Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let entries = self.dicts_compared(op, (left, right), body)?;
        let (one, other) = self.tuple_operands(op, entries, body)?;
        let pair = if matches!(op, CmpOp::Eq | CmpOp::NotEq | CmpOp::Is | CmpOp::IsNot) {
            (self.compared(one, Self::expr_ty(body, other), body), self.compared(other, Self::expr_ty(body, one), body))
        } else {
            (one, other)
        };
        self.require_one_function([left, right], span, body)?;
        let against_none = <[_; 2]>::from(pair).into_iter().any(|operand| matches!(self.ctx.krate.types.get(Self::expr_ty(body, operand)), Some(Type::None(_))));
        let objects = match op {
            CmpOp::Eq | CmpOp::NotEq if !against_none => (self.compared_object(pair.0, body), self.compared_object(pair.1, body)),
            CmpOp::Is | CmpOp::IsNot if !against_none => {
                let as_member = self.is_int_beside_member(Self::expr_ty(body, pair.0), Self::expr_ty(body, pair.1));
                let whole = |this: &mut Self, operand, inner: &mut Body| if as_member { this.as_object(operand, inner) } else { this.whole_object(operand, inner) };
                (whole(self, pair.0, body), whole(self, pair.1, body))
            }
            _ => pair,
        };
        let held_pair = self.tuples_compared(op, objects, body)?;
        self.require_equality_of_exceptions(op, held_pair, span, body)?;
        self.special_methods_ran(&<[_; 2]>::from(held_pair), comparison_methods(op), body);
        let orders = matches!(op, CmpOp::Lt | CmpOp::LtE | CmpOp::Gt | CmpOp::GtE);
        if orders && let Some(ordered) = self.items_ordered(op, held_pair, span, body)? {
            return Ok(ordered);
        }
        let (held_left, held_right) = if orders { (self.at_value_bound(held_pair.0, body), self.at_value_bound(held_pair.1, body)) } else { held_pair };
        let (held_left_ty, held_right_ty) = (Self::expr_ty(body, held_left), Self::expr_ty(body, held_right));
        let by_argument = orders && ([held_left_ty, held_right_ty].into_iter().any(|ty| self.is_ordered_by_argument(ty)) || (held_left_ty == held_right_ty && self.is_ordered_by_its_items(held_left_ty)));
        if orders && !by_argument {
            if let Some(answer) = self.order_by_method(op, (held_left, held_right), span, body)? {
                return Ok(answer);
            }
            self.require_known_operands([held_left, held_right], span, body)?;
        }
        let bin_op = match op {
            CmpOp::Eq => BinOp::Eq,
            CmpOp::NotEq => BinOp::NotEq,
            CmpOp::Lt => BinOp::Lt,
            CmpOp::LtE => BinOp::Lte,
            CmpOp::Gt => BinOp::Gt,
            CmpOp::GtE => BinOp::Gte,
            CmpOp::In | CmpOp::NotIn => return self.contains_compare(held_left, held_right, span, body, op),
            // An `int` may be a member of an `Enum`, which equals its number.
            CmpOp::Is if self.is_python_int(Self::expr_ty(body, held_left)) && self.is_python_int(Self::expr_ty(body, held_right)) => BinOp::JsStrictEq,
            CmpOp::IsNot if self.is_python_int(Self::expr_ty(body, held_left)) && self.is_python_int(Self::expr_ty(body, held_right)) => BinOp::JsStrictNotEq,
            CmpOp::Is => BinOp::Eq,
            CmpOp::IsNot => BinOp::NotEq,
        };
        if matches!(op, CmpOp::Is | CmpOp::IsNot)
            && let Some(same) = self.int_is_bool(held_left, held_right, span, body)?
        {
            if op == CmpOp::Is {
                return Ok(same);
            }
            let ty = self.intern_type(Type::Bool);
            return Ok(body.push_expr(HirExpr { kind: ExprKind::UnaryOp { op: UnaryOp::Not, operand: same }, ty, span }));
        }
        let (lhs, rhs) = self.numbers_compared(op, (held_left, held_right), body);
        // Two operands of one type compare as that type does, whatever is in
        // them; only an order can raise. Any other pair compares as the Python
        // values the two are.
        let (lhs_ty, rhs_ty) = (Self::expr_ty(body, lhs), Self::expr_ty(body, rhs));
        let ordering = matches!(bin_op, BinOp::Lt | BinOp::Lte | BinOp::Gt | BinOp::Gte);
        if by_argument
            || self.is_python_value(lhs_ty)
            || self.is_python_value(rhs_ty)
            || ((ordering || lhs_ty != rhs_ty) && (self.holds_python_value(lhs_ty) || self.holds_python_value(rhs_ty)))
        {
            let ty = self.intern_type(Type::Bool);
            let kind = match bin_op {
                BinOp::Lt => ExprKind::PyValueCall { op: smelt_hir::PyValueOp::Lt, left: lhs, right: rhs },
                BinOp::Lte => ExprKind::PyValueCall { op: smelt_hir::PyValueOp::Lte, left: lhs, right: rhs },
                BinOp::Gt => ExprKind::PyValueCall { op: smelt_hir::PyValueOp::Gt, left: lhs, right: rhs },
                BinOp::Gte => ExprKind::PyValueCall { op: smelt_hir::PyValueOp::Gte, left: lhs, right: rhs },
                // `is` of a dynamic value compares the objects it holds.
                equality => {
                    let compared_op = match op {
                        CmpOp::Is => BinOp::JsStrictEq,
                        CmpOp::IsNot => BinOp::JsStrictNotEq,
                        _ => equality,
                    };
                    ExprKind::BinOp { op: compared_op, lhs, rhs }
                }
            };
            return Ok(body.push_expr(HirExpr { kind, ty, span }));
        }
        if matches!(op, CmpOp::Eq | CmpOp::NotEq)
            && let Some(equal) = self.py_collection_equality(op == CmpOp::NotEq, lhs, rhs, span, body)
        {
            return Ok(equal);
        }
        if let Some(compared) = self.compare_instances(op, lhs, rhs, span, body)? {
            return Ok(compared);
        }
        // A numeric union operand (`int | float`) compares as the member it
        // holds: `int` with `float` is Python's exact mixed comparison.
        let numeric_union = |this: &Self, ty: TypeId| {
            matches!(this.ctx.krate.types.get(ty), Some(Type::Union(members)) if members.iter().all(|member| {
                matches!(this.ctx.krate.types.get(*member), Some(Type::PyInt | Type::Float | Type::Bool))
            }))
        };
        if !matches!(op, CmpOp::Is | CmpOp::IsNot)
            && (numeric_union(self, Self::expr_ty(body, lhs)) || numeric_union(self, Self::expr_ty(body, rhs)))
        {
            return self.union_binary_dispatch(lhs, rhs, span, body, |this, first, second, inner| {
                this.compare_pair(op, first, second, span, inner)
            });
        }
        // Ordering two sets is Python's subset order: `a <= b` is
        // `a.issubset(b)`, `a < b` a proper subset, and `>=`/`>` the
        // superset forms.
        if let (Some(Type::Set(_)), Some(Type::Set(_))) = (
            self.ctx.krate.types.get(Self::expr_ty(body, lhs)),
            self.ctx.krate.types.get(Self::expr_ty(body, rhs)),
        ) && let Some(relation) = match op {
            CmpOp::LtE => Some(smelt_hir::SetRelationOp::IsSubset),
            CmpOp::GtE => Some(smelt_hir::SetRelationOp::IsSuperset),
            CmpOp::Lt => Some(smelt_hir::SetRelationOp::IsProperSubset),
            CmpOp::Gt => Some(smelt_hir::SetRelationOp::IsProperSuperset),
            _ => None,
        } {
            let (subset, superset) = self
                .read_together(lhs, rhs, body)?
                .ok_or_else(|| SmeltError::unsupported(span, "set comparisons require two sets of the same element type"))?;
            let ty = self.intern_type(Type::Bool);
            return Ok(body.push_expr(HirExpr {
                kind: ExprKind::SetRelation { op: relation, left: subset, right: superset },
                ty,
                span,
            }));
        }
        // `is` asks for identity. For a list, dict, set or instance that is the
        // object-identity comparison (`JsStrictEq`), not value equality:
        // `set(a) is a` is False although the two are equal.
        // For `None` and the immutable scalars `==` gives the same answer.
        let compared_op = match op {
            CmpOp::Is | CmpOp::IsNot
                if self.may_be_an_object(Self::expr_ty(body, lhs))
                    && self.may_be_an_object(Self::expr_ty(body, rhs)) =>
            {
                if matches!(op, CmpOp::Is) { BinOp::JsStrictEq } else { BinOp::JsStrictNotEq }
            }
            _ => bin_op,
        };
        let ty = self.intern_type(Type::Bool);
        Ok(body.push_expr(HirExpr {
            kind: ExprKind::BinOp {
                op: compared_op,
                lhs,
                rhs,
            },
            ty,
            span,
        }))
    }

    /// Lower Python containment comparisons (`in` and `not in`) for strings,
    /// lists, sets, tuples and dicts, over two lowered operands.
    #[expect(clippy::too_many_arguments, reason = "one operation, its operands and its lowering position")]
    fn contains_compare(
        &mut self,
        given: smelt_hir::ExprId,
        container: smelt_hir::ExprId,
        span: Span,
        body: &mut Body,
        op: CmpOp,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        if let Some(found) = self.view_contains(given, container, span, body) {
            if op == CmpOp::NotIn {
                let ty = Self::expr_ty(body, found);
                return Ok(body.push_expr(HirExpr { kind: ExprKind::UnaryOp { op: UnaryOp::Not, operand: found }, ty, span }));
            }
            return Ok(found);
        }
        // Which of the values held at a protocol equals another, the objects say.
        let (asked, searched) = if self.compares_protocol_value(Self::expr_ty(body, container)) {
            let any = self.intern_type(Type::PyValue);
            (self.at_dynamic_slot(given, any, body)?, self.as_object(container, body))
        } else {
            (given, container)
        };
        let answered = match self.dynamic_contains(asked, searched, span, body) {
            Some(contains) => Some(contains),
            None if self.is_walked_once(Self::expr_ty(body, searched)) => Some(self.generator_contains(asked, searched, span, body)?),
            None => match self.library_method_of(searched, "__contains__", asked, span, body)? {
                Some(contains) => Some(contains),
                None => self.py_collection_contains(asked, searched, span, body)?,
            },
        };
        if let Some(contains) = answered {
            if op == CmpOp::NotIn {
                let ty = self.intern_type(Type::Bool);
                return Ok(body.push_expr(HirExpr { kind: ExprKind::UnaryOp { op: UnaryOp::Not, operand: contains }, ty, span }));
            }
            return Ok(contains);
        }
        if matches!(self.ctx.krate.types.get(Self::expr_ty(body, searched)), Some(Type::Union(_))) {
            // Each container the value may be answers for itself.
            let block = body.push_block(span);
            let held = self.bind_temporary(asked, span, body, block);
            let held_ty = Self::local_ty(body, held);
            let found = self.union_member_dispatch(searched, span, body, |this, member, inner| {
                let item = inner.push_expr(HirExpr { kind: ExprKind::Local(held), ty: held_ty, span });
                let items = this.items_view(member, None, inner);
                this.contains_compare(item, items, span, inner, op)
            })?;
            return Self::block_result(Some(block), found, body);
        }
        let text = self.member_text(searched, body);
        let is_text = self.ctx.krate.types.get(Self::expr_ty(body, text)) == Some(&Type::PyStr);
        let wanted = if is_text { self.member_text(asked, body) } else { asked };
        // The items of a tuple are compared where they are, unless only the running
        // program knows how: one of a type parameter, or an item of type `Any`.
        let (tuple_ty, wanted_ty) = (Self::expr_ty(body, text), Self::expr_ty(body, wanted));
        let has_param = [tuple_ty, wanted_ty].into_iter().any(|ty| self.ctx.krate.types.holds(ty, |kind| kind.param().is_some()));
        let is_among = matches!(self.ctx.krate.types.get(tuple_ty), Some(Type::Tuple(items))
            if items.contains(&wanted_ty) || !self.is_python_value(wanted_ty) && !has_param);
        let listed = if is_among { text } else { self.listed_tuple(text, body) };
        let searched_ty = Self::expr_ty(body, listed);
        let sought = match self.ctx.krate.types.get(searched_ty) {
            Some(&(Type::List(item) | Type::Set(item) | Type::Dict(item, _))) => self.instance_beside(wanted, item, body),
            _ => wanted,
        };
        let (asked_for, haystack) = self.member_lookup(sought, listed, span, body)?;
        let haystack_ty = Self::expr_ty(body, haystack);
        let needle = match self.ctx.krate.types.get(haystack_ty).cloned() {
            Some(Type::Set(item)) if self.is_lookup_of(Self::expr_ty(body, asked_for), item) => asked_for,
            Some(Type::List(item) | Type::Set(item) | Type::Dict(item, _)) => self.at_key_type(asked_for, item, body),
            _ => asked_for,
        };
        let needle_ty = Self::expr_ty(body, needle);
        let bool_ty = self.intern_type(Type::Bool);
        let contains_kind = match self.ctx.krate.types.get(haystack_ty).cloned() {
            Some(Type::PyStr) if self.ctx.krate.types.get(needle_ty) == Some(&Type::PyStr) => {
                // Python's `in` has no start position; `from_index` is a
                // JavaScript `includes(needle, position)` affordance.
                ExprKind::StringContains {
                    haystack,
                    needle,
                    from_index: None,
                }
            }
            Some(Type::List(item_ty)) if needle_ty == item_ty => ExprKind::ListContains {
                list: haystack,
                item: needle,
            },
            Some(Type::Set(item_ty)) if self.is_lookup_of(needle_ty, item_ty) => ExprKind::SetContains {
                set: haystack,
                item: needle,
            },
            Some(Type::Tuple(items)) if items.contains(&needle_ty) || !self.is_python_value(needle_ty) => {
                ExprKind::TupleContains {
                    tuple: haystack,
                    item: needle,
                }
            }
            Some(Type::Dict(key_ty, _)) if needle_ty == key_ty || self.is_python_value(needle_ty) => ExprKind::DictContainsKey {
                lookup: PropertyLookup::Own,
                dict: haystack,
                key: needle,
            },
            // What the item is decides it when the program runs.
            Some(_) if self.is_python_value(needle_ty) => {
                let ty = needle_ty;
                let value = body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value: haystack }, ty, span });
                ExprKind::PyValueContains { value, item: needle }
            }
            _ => {
                return Err(SmeltError::unsupported(
                    span,
                    "containment requires str operands or an item matching the collection element/key type",
                ));
            }
        };
        let contains = body.push_expr(HirExpr {
            kind: contains_kind,
            ty: bool_ty,
            span,
        });
        if op == CmpOp::NotIn {
            Ok(body.push_expr(HirExpr {
                kind: ExprKind::UnaryOp {
                    op: UnaryOp::Not,
                    operand: contains,
                },
                ty: bool_ty,
                span,
            }))
        } else {
            Ok(contains)
        }
    }

    /// The operand of a unary `+`, `-` or `~`: a `bool` is the number it stands
    /// for.
    fn arithmetic_operand(&mut self, expr: &Expr, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let operand = self.expression(expr, body)?;
        let ty = self.intern_type(Type::PyInt);
        Ok(self.number_beside(operand, ty, body))
    }

    /// `value`, as its number when it is a `bool` compared with (or looked up
    /// among) values of type `other`, an `int`: `True == 1`, `True in [1]`,
    /// `names[True]`. So is an `IntEnum` member beside any number. Nothing keeps
    /// the object, so the number is enough.
    pub(crate) fn number_beside(&mut self, value: smelt_hir::ExprId, other: TypeId, body: &mut Body) -> smelt_hir::ExprId {
        let takes = match self.ctx.krate.types.get(other) {
            Some(Type::PyInt | Type::Float | Type::Bool) => Some(Type::PyInt),
            Some(Type::PyStr) => Some(Type::PyStr),
            _ => None,
        };
        let is_member = self.enum_value_type(Self::expr_ty(body, value)).and_then(|ty| self.ctx.krate.types.get(ty));
        if takes.is_some() && is_member == takes.as_ref() {
            return self.member_value(value, body);
        }
        let types = &self.ctx.krate.types;
        if types.get(other) != Some(&Type::PyInt) || types.get(Self::expr_ty(body, value)) != Some(&Type::Bool) {
            return value;
        }
        let span = Self::expr_span(body, value);
        let kind = ExprKind::PrimitiveCast { op: PrimitiveCastOp::ToInt, operand: value };
        body.push_expr(HirExpr { kind, ty: other, span })
    }

    /// `expr` as an item looked up among items of type `item`
    /// ([`Self::number_beside`]).
    pub(crate) fn compared_item(&mut self, expr: &Expr, item: TypeId, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let value = self.expression(expr, body)?;
        let given = self.tuple_at_slot(value, item, body)?;
        Ok(self.instance_beside(given, item, body))
    }

    /// `expr` as a key looked up in a dictionary or a set with keys of type
    /// `key`. One of another type is no key of theirs, unless some key equals it
    /// (`1.0` in a `dict[int, str]`), which its value tells.
    fn sought_key(&mut self, expr: &Expr, key: TypeId, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let found = self.compared_item(expr, key, body)?;
        Ok(self.at_key_type(found, key, body))
    }

    /// `value`, which is looked up among keys of type `key`, with no static type
    /// when it has another.
    fn at_key_type(&mut self, value: smelt_hir::ExprId, key: TypeId, body: &mut Body) -> smelt_hir::ExprId {
        let ty = Self::expr_ty(body, value);
        if ty == key || self.is_python_value(ty) {
            return value;
        }
        let at = if self.is_same_item(ty, key) { key } else { self.intern_type(Type::PyValue) };
        let span = Self::expr_span(body, value);
        body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value }, ty: at, span })
    }

    /// `value` as one looked up among items of type `item`: a number at the
    /// type of the items, an instance at that of a class above its own, and one
    /// of the kinds of value the items may be at the type of them all.
    fn instance_beside(&mut self, value: smelt_hir::ExprId, item: TypeId, body: &mut Body) -> smelt_hir::ExprId {
        let ty = Self::expr_ty(body, value);
        let is_a_member = match self.ctx.krate.types.get(item) {
            Some(Type::Optional(inner, _)) => ty == *inner || matches!(self.ctx.krate.types.get(ty), Some(Type::None(_))),
            Some(Type::Union(members)) => members.contains(&ty),
            Some(Type::PyValue) => true,
            _ => false,
        };
        let is_tuple = matches!(self.ctx.krate.types.get(ty), Some(Type::Tuple(_)));
        let fits = is_a_member || self.instances_fit(ty, item) || (is_tuple && self.is_same_item(ty, item));
        if ty == item || !fits {
            return self.number_beside(value, item, body);
        }
        let span = Self::expr_span(body, value);
        body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value }, ty: item, span })
    }

    /// `value` converted to `slot` when that only stores numbers of it where a
    /// wider number is declared (`numbers += flags`, `floats += numbers`).
    pub(crate) fn numbers_at_slot(&mut self, value: smelt_hir::ExprId, slot: TypeId, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        // The `float`s first: that conversion raises for an `int` past their
        // range, where the code generator's own would round it.
        let numbers = self.number_parts_at_slot(value, slot, body)?;
        if !smelt_hir::bools_at_ints(&self.ctx.krate.types, Self::expr_ty(body, numbers), slot) {
            return Ok(numbers);
        }
        let span = Self::expr_span(body, numbers);
        Ok(body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value: numbers }, ty: slot, span }))
    }

    /// Lower a unary expression.
    fn unary_expression(
        &mut self,
        u: &ruff_python_ast::ExprUnaryOp,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(u.range);
        let (op, result_is_bool) = match u.op {
            RuffUnaryOp::Not => (UnaryOp::Not, true),
            RuffUnaryOp::USub => (UnaryOp::Neg, false),
            RuffUnaryOp::Invert | RuffUnaryOp::UAdd => {
                let operand = self.arithmetic_operand(&u.operand, body)?;
                if let Some(answer) = self.dynamic_unary(u.op, operand, span, body) {
                    return Ok(answer);
                }
                if let Some(answer) = self.unary_by_method(u.op, operand, body)? {
                    return Ok(answer);
                }
                let operand_ty = Self::expr_ty(body, operand);
                return match (u.op, self.ctx.krate.types.get(operand_ty)) {
                    // `+x` of a number is the number itself.
                    (RuffUnaryOp::UAdd, Some(Type::Float)) => Ok(operand),
                    (RuffUnaryOp::UAdd, Some(Type::PyInt)) => Ok(Self::plain_int(operand, operand_ty, span, body)),
                    // `~x` is `-x - 1`, which is `x ^ -1` in infinite two's
                    // complement, the `int` operator `^` already is.
                    (RuffUnaryOp::Invert, Some(Type::PyInt)) => {
                        let minus_one = body.push_expr(HirExpr {
                            kind: ExprKind::Literal(Literal::Int(-1)),
                            ty: operand_ty,
                            span,
                        });
                        Ok(body.push_expr(HirExpr {
                            kind: ExprKind::BinOp { op: BinOp::BitXor, lhs: operand, rhs: minus_one },
                            ty: operand_ty,
                            span,
                        }))
                    }
                    _ => Err(SmeltError::unsupported(
                        span,
                        format!("unary operator '{}' needs an int operand", u.op),
                    )),
                };
            }
        };
        let operand = if result_is_bool { self.expression(&u.operand, body)? } else { self.arithmetic_operand(&u.operand, body)? };
        if let Some(answer) = self.dynamic_unary(u.op, operand, span, body) {
            return Ok(answer);
        }
        if let Some(answer) = self.unary_by_method(u.op, operand, body)? {
            return Ok(answer);
        }
        // `-5` is the constant `-5`, not a negation evaluated at run time; a
        // `-9223372036854775808` reads its magnitude as wide digits first.
        if op == UnaryOp::Neg
            && matches!(self.ctx.krate.types.get(Self::expr_ty(body, operand)), Some(Type::PyInt))
            && let Some(negated) = Self::negated_int_literal(operand, body)
        {
            let ty = Self::expr_ty(body, operand);
            return Ok(body.push_expr(HirExpr { kind: ExprKind::Literal(negated), ty, span }));
        }
        // `-x` of a union (`int | float`) negates the member it holds.
        if op == UnaryOp::Neg && matches!(self.ctx.krate.types.get(Self::expr_ty(body, operand)), Some(Type::Union(_))) {
            return self.union_member_dispatch(operand, span, body, |this, member, inner| {
                if let Some(answer) = this.unary_by_method(u.op, member, inner)? {
                    return Ok(answer);
                }
                if !matches!(this.ctx.krate.types.get(Self::expr_ty(inner, member)), Some(Type::PyInt | Type::Float)) {
                    return Err(SmeltError::unsupported(span, "unary '-' needs an int or float operand"));
                }
                let ty = Self::expr_ty(inner, member);
                Ok(inner.push_expr(HirExpr { kind: ExprKind::UnaryOp { op: UnaryOp::Neg, operand: member }, ty, span }))
            });
        }
        // `not x` negates `x`'s Python truth test.
        let tested = if op == UnaryOp::Not { self.python_truth(operand, span, body)? } else { operand };
        let ty = if result_is_bool {
            self.intern_type(Type::Bool)
        } else {
            Self::expr_ty(body, tested)
        };
        Ok(body.push_expr(HirExpr {
            kind: ExprKind::UnaryOp { op, operand: tested },
            ty,
            span,
        }))
    }

    /// `-x`, `+x` or `~x` of a value of no static type, which what it holds
    /// decides when it runs. `None` for `not` and for a typed operand.
    fn dynamic_unary(&mut self, op: RuffUnaryOp, value: smelt_hir::ExprId, span: Span, body: &mut Body) -> Option<smelt_hir::ExprId> {
        let measure = match op {
            RuffUnaryOp::USub => smelt_hir::PyValueMeasure::Neg,
            RuffUnaryOp::UAdd => smelt_hir::PyValueMeasure::Pos,
            RuffUnaryOp::Invert => smelt_hir::PyValueMeasure::Invert,
            RuffUnaryOp::Not => return None,
        };
        let ty = Self::expr_ty(body, value);
        if !self.is_python_value(ty) {
            return None;
        }
        self.special_methods_ran(&[value], UNARY_METHODS, body);
        Some(body.push_expr(HirExpr { kind: ExprKind::PyValueMeasured { measure, value }, ty, span }))
    }

    // Call lowering continues in `call.rs`.
}
