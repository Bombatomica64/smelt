// The views of a dictionary: `d.keys()`, `d.values()`, `d.items()`.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// A view is the class of its kind (`View::class_name`) over the type of what it
// shows, which the backend renders as the runtime's `SmeltPyView<T>`: it holds the
// dictionary and reads it when it is asked. As a tuple of any length is
// (`any_length_tuples.rs`), it is read as the list of what it shows
// ([`ModuleBuilder::items_view`]), and what keeps a view, prints it or asks for its
// class takes the view back ([`ModuleBuilder::whole_tuple`]). A view that is read
// where it is written is never made: it is the projection of the dictionary.
//
// `keys()` and `items()` compare and combine as the sets they are. `values()` is no
// set and equals only itself.

impl ModuleBuilder<'_> {
    /// The class of a view that shows items of type `item`.
    fn view_type(&mut self, view: View, item: TypeId) -> TypeId {
        let name = self.intern_synthesized_name(view.class_name());
        self.intern_type(Type::Class { name, args: vec![item] })
    }

    /// The view `ty` is the class of, and the type of what it shows.
    fn view_of(&self, ty: TypeId) -> Option<(View, TypeId)> {
        let Some(Type::Class { name: class, args }) = self.ctx.krate.types.get(ty) else {
            return None;
        };
        let name = self.ctx.krate.symbols.get(*class)?;
        let view = [View::Keys, View::Values, View::Items].into_iter().find(|view| view.class_name() == name)?;
        args.first().map(|item| (view, *item))
    }

    /// Makes the view of `dict` whose items the expression pushed next lists. It is
    /// evaluated only where the program keeps it ([`Self::written_view`]).
    fn push_view(&mut self, (view, item): (View, TypeId), dict: smelt_hir::ExprId, span: Span, body: &mut Body) {
        let ty = self.view_type(view, item);
        body.push_expr(HirExpr { kind: ExprKind::PyCollectionNew { ctor: view.ctor(), args: vec![dict] }, ty, span });
    }

    /// The view `value` lists the items of, where it is the call that makes it.
    fn written_view(value: smelt_hir::ExprId, body: &Body) -> Option<smelt_hir::ExprId> {
        use smelt_hir::PyCollectionMethod as Method;
        let (ExprKind::DictProjection { dict: shown, .. } | ExprKind::PyCollectionOp { method: Method::Keys | Method::Values | Method::Items, receiver: shown, .. }) = Self::expr_kind(body, value)? else {
            return None;
        };
        let made = smelt_hir::ExprId(value.0.checked_sub(1)?);
        let is_view = matches!(Self::expr_kind(body, made)?, ExprKind::PyCollectionNew { ctor, args } if View::made_by(*ctor) && args == &[*shown]);
        is_view.then_some(made)
    }

    /// What `value`, a view or the items of one, shows.
    fn shown_view(&self, value: smelt_hir::ExprId, body: &Body) -> Option<View> {
        self.view_of(Self::expr_ty(body, self.whole_tuple(value, body))).map(|(view, _)| view)
    }

    /// A view the program holds that `value` reads the items of, and their type.
    fn held_view(&self, value: smelt_hir::ExprId, body: &Body) -> Option<(smelt_hir::ExprId, View, TypeId)> {
        if Self::written_view(value, body).is_some() {
            return None;
        }
        let whole = self.whole_tuple(value, body);
        self.view_of(Self::expr_ty(body, whole)).map(|(view, item)| (whole, view, item))
    }

    /// `KeysView[K]`, `ValuesView[V]` and `ItemsView[K, V]`, and the classes of the
    /// views as `ty` spells them: `dict_keys[K, V]`.
    fn view_annotation(&mut self, annotation: &Expr) -> Result<Option<TypeId>, SmeltError> {
        let (named, written) = match annotation {
            Expr::Subscript(subscript) => (subscript.value.as_ref(), Some(subscript.slice.as_ref())),
            named => (named, None),
        };
        let path = self.standard_path(named);
        let name = path.as_ref().map_or_else(
            || expr_simple_name(named).filter(|name| !self.program_binds_name(name)),
            |full| full.strip_prefix("collections.abc.").or_else(|| full.strip_prefix("typing.")),
        );
        let view = match name {
            Some("KeysView" | "dict_keys" | "odict_keys") => View::Keys,
            Some("ValuesView" | "dict_values" | "odict_values") => View::Values,
            Some("ItemsView" | "dict_items" | "odict_items") => View::Items,
            _ => return Ok(None),
        };
        let span = self.span(annotation.range());
        let item = match (view, written) {
            (View::Keys | View::Values, Some(Expr::Tuple(pair))) if let [key, value] = pair.elts.as_slice() => self.annotation_to_hir(if view == View::Keys { key } else { value })?,
            (View::Items, Some(pair)) => {
                let (key, value) = two_type_args(pair, span)?;
                let parts = vec![self.annotation_to_hir(key)?, self.annotation_to_hir(value)?];
                self.intern_type(Type::Tuple(parts))
            }
            (_, Some(item)) => self.annotation_to_hir(item)?,
            (_, None) => {
                let any = self.python_value(smelt_hir::ErasureReason::UnfilledGeneric, span, "a view of a dictionary");
                if view == View::Items { self.intern_type(Type::Tuple(vec![any, any])) } else { any }
            }
        };
        Ok(Some(self.view_type(view, item)))
    }

    /// The operands of `lhs op rhs` as Python compares them: the keys or the items
    /// of a dictionary as a set, and a view itself where only that view is equal.
    fn compared_views(&mut self, op: CmpOp, (lhs, rhs): AskedPair, body: &mut Body) -> Result<AskedPair, SmeltError> {
        let shown = [lhs, rhs].map(|operand| self.shown_view(operand, body));
        if shown == [None, None] || matches!(op, CmpOp::In | CmpOp::NotIn) {
            return Ok((lhs, rhs));
        }
        let is_equality = matches!(op, CmpOp::Eq | CmpOp::NotEq);
        if matches!(op, CmpOp::Is | CmpOp::IsNot) || (is_equality && shown.contains(&Some(View::Values))) {
            return Ok((self.whole_tuple(lhs, body), self.whole_tuple(rhs, body)));
        }
        // Two dictionaries with equal items are equal, and the values need no hash.
        if is_equality && shown == [Some(View::Items); 2] {
            return Ok((self.viewed_items(lhs, body)?, self.viewed_items(rhs, body)?));
        }
        Ok((self.view_as_set(lhs, body), self.view_as_set(rhs, body)))
    }

    /// `lhs op rhs` where a view answers it alone: a view just made is no object that
    /// was there before, `d.values()` equals nothing else, and a list holds no view
    /// where its type says so. The two operands are still evaluated. `None` for any
    /// other comparison.
    fn fresh_view_compared(&mut self, op: CmpOp, (lhs, rhs): AskedPair, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let shown = [lhs, rhs].map(|operand| self.shown_view(operand, body));
        let is_new = [lhs, rhs].into_iter().any(|operand| Self::written_view(operand, body).is_some());
        let types = [lhs, rhs].map(|operand| Self::expr_ty(body, self.whole_tuple(operand, body)));
        let is_other = is_new || (shown != [None, None] && types[0] != types[1] && !types.into_iter().any(|ty| self.may_be_view(ty)));
        let is_answered = match op {
            CmpOp::Is | CmpOp::IsNot => is_other,
            // The other operand may have an `__eq__` that takes a view.
            CmpOp::Eq | CmpOp::NotEq => is_other && shown.contains(&Some(View::Values)) && !types.into_iter().any(|ty| self.may_be_instance(ty)),
            CmpOp::In | CmpOp::NotIn => {
                shown[0].is_some()
                    && match self.ctx.krate.types.get(types[1]) {
                        Some(&(Type::List(item) | Type::Dict(item, _))) => !self.may_be_view(item) && !self.may_be_instance(item) && !matches!(self.ctx.krate.types.get(item), Some(Type::Set(_))),
                        _ => false,
                    }
            }
            _ => false,
        };
        if !is_answered {
            return Ok(None);
        }
        let span = Self::expr_span(body, lhs);
        let block = body.push_block(span);
        for operand in [lhs, rhs] {
            body.push_stmt_to_block(block, HirStmt::Expr(operand));
        }
        let ty = self.intern_type(Type::Bool);
        let answer = Literal::Bool(matches!(op, CmpOp::IsNot | CmpOp::NotEq | CmpOp::NotIn));
        let told = body.push_expr(HirExpr { kind: ExprKind::Literal(answer), ty, span });
        Self::block_result(Some(block), told, body).map(Some)
    }

    /// Whether a value of type `ty` may be a view that another name holds.
    fn may_be_view(&self, ty: TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::PyValue | Type::TypeParam { .. }) => true,
            Some(Type::Optional(held, _)) => self.may_be_view(*held),
            Some(Type::Union(members)) => members.iter().any(|member| self.may_be_view(*member)),
            _ => self.view_of(ty).is_some(),
        }
    }

    /// Whether a value of type `ty` may be an instance of a class of the program.
    fn may_be_instance(&self, ty: TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::Class { .. }) => self.view_of(ty).is_none(),
            Some(Type::PyValue | Type::TypeParam { .. }) => true,
            Some(Type::Optional(held, _)) => self.may_be_instance(*held),
            Some(Type::Union(members)) => members.iter().any(|member| self.may_be_instance(*member)),
            _ => false,
        }
    }

    /// The dictionary whose items `value`, `d.items()`, shows. A mapping of
    /// `collections` is the plain one of its items, and so is a held view.
    fn viewed_items(&mut self, value: smelt_hir::ExprId, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = Self::expr_span(body, value);
        if Self::written_view(value, body).is_some() {
            let shown = match Self::expr_kind(body, value) {
                Some(&ExprKind::DictProjection { dict, .. }) => return Ok(dict),
                Some(&ExprKind::PyCollectionOp { receiver, .. }) => self.py_collection_to_dict(receiver, span, body),
                _ => None,
            };
            if let Some(dict) = shown {
                return Ok(dict);
            }
        }
        let items = self.items_view(value, None, body);
        let range = TextRange::new(span.start.into(), span.end.into());
        self.with_builtins(|this| this.template_value_of("dict(__smelt_items)", None, &[("__smelt_items", items)], range, body))
    }

    /// `value`, as a set when it is the keys or the items of a dictionary.
    fn view_as_set(&mut self, value: smelt_hir::ExprId, body: &mut Body) -> smelt_hir::ExprId {
        if !matches!(self.shown_view(value, body), Some(View::Keys | View::Items)) {
            return value;
        }
        let list = self.items_view(value, None, body);
        let Some(&Type::List(item)) = self.ctx.krate.types.get(Self::expr_ty(body, list)) else {
            return value;
        };
        let (ty, span) = (self.intern_type(Type::Set(item)), Self::expr_span(body, list));
        body.push_expr(HirExpr { kind: ExprKind::ListToSet { list }, ty, span })
    }

    /// The operands of a set operator: the keys or the items of a dictionary as a set,
    /// and what is beside one as the set of its items, which may be any iterable.
    fn views_combined(&mut self, (left, lhs): (&Expr, smelt_hir::ExprId), (right, rhs): (&Expr, smelt_hir::ExprId), span: Span, body: &mut Body) -> Result<AskedPair, SmeltError> {
        let (one, other) = (self.view_as_set(lhs, body), self.view_as_set(rhs, body));
        let mut beside = |this: &mut Self, written: &Expr, operand: smelt_hir::ExprId, is_beside: bool| {
            let is_plain = matches!(this.ctx.krate.types.get(Self::expr_ty(body, operand)), Some(Type::List(_) | Type::Dict(..) | Type::Tuple(_) | Type::PyStr));
            let set = if is_beside && is_plain { this.set_of_items(operand, written, body, span)? } else { None };
            Ok::<_, SmeltError>(set.unwrap_or(operand))
        };
        Ok((beside(self, left, one, other != rhs)?, beside(self, right, other, one != lhs)?))
    }

    /// `needle in keys`, where `keys` are those of a dictionary or the numbers of a
    /// `range`: a lookup in it. `None` where the needle is of another type than they
    /// are, or `keys` are none.
    fn view_contains(&mut self, needle: smelt_hir::ExprId, keys: smelt_hir::ExprId, span: Span, body: &mut Body) -> Option<smelt_hir::ExprId> {
        let whole = self.whole_tuple(keys, body);
        let (ty_of_keys, sought) = (Self::expr_ty(body, whole), Self::expr_ty(body, needle));
        let is_in_range = self.is_range(ty_of_keys) && self.ctx.krate.types.get(sought) == Some(&Type::PyInt);
        if !is_in_range && self.view_of(ty_of_keys) != Some((View::Keys, sought)) {
            return None;
        }
        let ty = self.intern_type(Type::Bool);
        let searched = match Self::expr_kind(body, keys) {
            Some(&ExprKind::DictProjection { dict, .. }) => {
                let kind = ExprKind::DictContainsKey { lookup: PropertyLookup::Own, dict, key: needle };
                return Some(body.push_expr(HirExpr { kind, ty, span }));
            }
            Some(&ExprKind::PyCollectionOp { receiver, .. }) => receiver,
            _ => whole,
        };
        Some(Self::py_collection_op(smelt_hir::PyCollectionMethod::Contains, searched, vec![needle], ty, span, body))
    }
}

/// What a view of a dictionary shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    /// `d.keys()`.
    Keys,
    /// `d.values()`.
    Values,
    /// `d.items()`.
    Items,
}

impl View {
    /// The name of the class of such a view.
    const fn class_name(self) -> &'static str {
        match self {
            Self::Keys => smelt_stdlib::PY_DICT_KEYS_CLASS_NAME,
            Self::Values => smelt_stdlib::PY_DICT_VALUES_CLASS_NAME,
            Self::Items => smelt_stdlib::PY_DICT_ITEMS_CLASS_NAME,
        }
    }

    /// What makes one of a dictionary.
    const fn ctor(self) -> smelt_hir::PyCollectionCtor {
        match self {
            Self::Keys => smelt_hir::PyCollectionCtor::DictKeys,
            Self::Values => smelt_hir::PyCollectionCtor::DictValues,
            Self::Items => smelt_hir::PyCollectionCtor::DictItems,
        }
    }

    /// Whether `ctor` makes a view.
    fn made_by(ctor: smelt_hir::PyCollectionCtor) -> bool {
        [Self::Keys, Self::Values, Self::Items].into_iter().any(|view| view.ctor() == ctor)
    }
}
