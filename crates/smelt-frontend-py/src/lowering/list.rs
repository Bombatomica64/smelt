/// Source element specification for a comprehension, before its element
/// expressions are lowered.
#[derive(Clone, Copy)]
enum ComprehensionSource<'a> {
    /// `[elt ...]`, and `(elt ...)` drained at once (`drained_iterable`).
    List(&'a Expr),
    /// `{elt ...}` set comprehensions.
    Set(&'a Expr),
    /// `{key: value ...}` dict comprehensions.
    Dict {
        /// Key expression evaluated per produced element.
        key: &'a Expr,
        /// Value expression evaluated per produced element.
        value: &'a Expr,
    },
}

/// A comprehension as written, and the type its context asks of it.
#[derive(Clone, Copy)]
struct ComprehensionShape<'a> {
    /// The `for .. in .. if ..` clauses, outermost first.
    generators: &'a [ruff_python_ast::Comprehension],
    /// What each iteration produces.
    source: ComprehensionSource<'a>,
    /// The type of the slot the collection goes into, where it has one.
    type_hint: Option<TypeId>,
}

/// A bound comprehension generator clause: the loop pattern, the normalized
/// iterable expression, and the `if` guards (kept as source AST so they lower
/// while the loop target is in scope).
struct ComprehensionLevel {
    /// Loop binding pattern for this generator's target.
    pat: smelt_hir::PatternId,
    /// Normalized iterable expression for this generator.
    iter: smelt_hir::ExprId,
    /// The targets and the items they take, where `pat` is one item that a
    /// pattern does not take apart ([`ModuleBuilder::unpacked_as`]).
    taken: Option<(smelt_hir::PatternId, smelt_hir::ExprId)>,
    /// The tests of the `if` guards of this generator, in source order.
    tests: Vec<smelt_hir::ExprId>,
    /// Whether `iter` is a generator object: the level resumes it once per
    /// value (`pull_generator`) and binds `pat` to what it yields, as a `for`
    /// statement over a generator does, where a container is iterated by the
    /// loop itself.
    generator: bool,
}

/// Shared context threaded through the comprehension loop builder: the
/// accumulator local and type (none for a generator expression, which
/// yields), how to append, and the comprehension span.
struct ComprehensionBuild<'a> {
    /// Mutable local holding the comprehension's accumulator collection, and
    /// its type.
    acc: Option<(smelt_hir::LocalId, TypeId)>,
    /// How each produced element is appended to the accumulator.
    append: &'a ComprehensionAppend,
    /// Source span of the comprehension expression.
    span: Span,
}

/// How a comprehension appends each produced element to its accumulator.
enum ComprehensionAppend {
    /// `acc.push(item)` — list comprehensions, and generator expressions a
    /// sink drains at once (`drained_iterable`).
    List {
        /// Lowered element expression.
        item: smelt_hir::ExprId,
    },
    /// `acc.add(item)` — set comprehensions.
    Set {
        /// Lowered element expression.
        item: smelt_hir::ExprId,
    },
    /// `acc[key] = value` — dict comprehensions.
    Dict {
        /// Lowered key expression.
        key: smelt_hir::ExprId,
        /// Lowered value expression.
        value: smelt_hir::ExprId,
    },
    /// `yield item` — a lazy generator expression's body
    /// (`lowering/lazy_iteration.rs`); there is no accumulator.
    Yield {
        /// Lowered element expression.
        item: smelt_hir::ExprId,
    },
}

impl ModuleBuilder<'_> {
    /// Resolve a class method by inspecting class metadata directly.
    fn class_method_item_by_name(&self, class_name: &str, method: &str) -> Option<ItemId> {
        let class_sym = self.ctx.krate.items.iter().find_map(|item| match item {
            Item::Class(class) if self.ctx.krate.symbols.source(class.name) == Some(class_name) => {
                Some(class.name)
            }
            _ => None,
        })?;
        // The first class of the MRO declaring it (its base chain under
        // single inheritance).
        self.class_mro(class_sym).into_iter().find_map(|ancestor| {
            let found = self.class_item_named(ancestor)?;
            found.methods.iter().copied().find(|method_item| {
                matches!(self.item_ref(*method_item), Item::Function(function)
                    if self.ctx.krate.symbols.source(function.name) == Some(method))
            })
        })
    }

    /// Return targeted diagnostics for deferred Python stdlib/native library APIs.
    fn unsupported_deferred_stdlib_call(
        &self,
        call: &ruff_python_ast::ExprCall,
    ) -> Option<SmeltError> {
        let span = self.span(call.range());
        match call.func.as_ref() {
            Expr::Name(name) if name.id.as_str() == "open" && !self.program_binds_name("open") => Some(SmeltError::unsupported(
                span,
                "Python open() is not supported yet; file IO needs a dedicated text-mode mapping",
            )),
            Expr::Attribute(attr) => {
                if matches!(
                    attr.value.as_ref(),
                    Expr::Call(inner)
                        if matches!(inner.func.as_ref(), Expr::Name(name) if name.id.as_str() == "open" && !self.program_binds_name("open"))
                ) {
                    return Some(SmeltError::unsupported(
                        span,
                        "Python open() is not supported yet; file IO needs a dedicated text-mode mapping",
                    ));
                }
                let Expr::Name(module) = attr.value.as_ref() else {
                    return None;
                };
                let message = match module.id.as_str() {
                    "datetime" => {
                        "Python datetime is not supported yet; datetime/date/timedelta need a chrono-backed mapping"
                    }
                    "urllib" | "urlparse" => {
                        "Python URL parsing is not supported yet; urllib/urlparse need a URL mapping policy"
                    }
                    "numpy" | "np" => {
                        "NumPy is deferred from Phase 6; array dtype, ownership, shape, and broadcasting semantics need a dedicated design"
                    }
                    "pandas" | "pd" => {
                        "pandas is out of scope for Phase 6; dataframe semantics need a dedicated native-data-library design"
                    }
                    _ => return None,
                };
                Some(SmeltError::unsupported(span, message))
            }
            _ => None,
        }
    }

    /// Lower direct Python container constructor calls.
    fn container_constructor_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
        expected: Option<TypeId>,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expr::Name(name) = call.func.as_ref() else {
            return Ok(None);
        };
        let constructor = name.id.as_str();
        if !matches!(constructor, "list" | "set" | "frozenset" | "dict" | "tuple") {
            return Ok(None);
        }
        let span = self.span(call.range());
        if constructor == "dict" && !call.arguments.keywords.is_empty() && call.arguments.args.len() <= 1 {
            return self.dict_of_keywords(call.arguments.args.first(), call, expected, body).map(Some);
        }
        if !call.arguments.keywords.is_empty() {
            return Err(SmeltError::unsupported(
                span,
                "container constructors do not support keyword arguments yet",
            ));
        }
        if constructor == "frozenset" {
            return self.frozen_set_constructor(call, expected, span, body).map(Some);
        }
        // `list()` is `[]`: in a slot of no static type its items have none.
        let type_hint = match (expected.and_then(|hint| self.dynamic_slot(hint)), constructor) {
            (Some(slot), "list") => Some(self.intern_type(Type::List(slot))),
            (Some(slot), "set") => Some(self.intern_type(Type::Set(slot))),
            (Some(slot), "dict") => Some(self.intern_type(Type::Dict(slot, slot))),
            (Some(_), _) => None,
            (None, _) => expected.map(|hint| smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, hint).0),
        };
        match (constructor, call.arguments.args.as_ref()) {
            ("list", []) => {
                let Some(ty) = type_hint else {
                    return Err(SmeltError::unsupported(
                        span,
                        "empty list() requires a list type annotation",
                    ));
                };
                if !matches!(self.ctx.krate.types.get(ty), Some(Type::List(_))) {
                    return Err(SmeltError::unsupported(
                        span,
                        "list() type annotation must be list[T]",
                    ));
                }
                Ok(Some(body.push_expr(HirExpr {
                    kind: ExprKind::ListLit(Vec::new()),
                    ty,
                    span,
                })))
            }
            ("set", []) => {
                let Some(ty) = type_hint else {
                    return Err(SmeltError::unsupported(
                        span,
                        "empty set() requires a set type annotation",
                    ));
                };
                if !matches!(self.ctx.krate.types.get(ty), Some(Type::Set(_))) {
                    return Err(SmeltError::unsupported(
                        span,
                        "set() type annotation must be set[T]",
                    ));
                }
                Ok(Some(body.push_expr(HirExpr {
                    kind: ExprKind::SetLit(Vec::new()),
                    ty,
                    span,
                })))
            }
            ("dict", []) => {
                let Some(ty) = type_hint else {
                    return Err(SmeltError::unsupported(
                        span,
                        "empty dict() requires a dict type annotation",
                    ));
                };
                if !matches!(self.ctx.krate.types.get(ty), Some(Type::Dict(_, _))) {
                    return Err(SmeltError::unsupported(
                        span,
                        "dict() type annotation must be dict[K, V]",
                    ));
                }
                Ok(Some(body.push_expr(HirExpr {
                    kind: ExprKind::DictLit(Vec::new()),
                    ty,
                    span,
                })))
            }
            ("tuple", []) => {
                if let Some(item) = type_hint.and_then(|hint| self.any_length_item(hint)) {
                    let ty = self.intern_type(Type::List(item));
                    let list = body.push_expr(HirExpr { kind: ExprKind::ListLit(Vec::new()), ty, span });
                    return Ok(Some(self.tuple_of_items(list, body)));
                }
                let ty = type_hint.unwrap_or_else(|| self.intern_type(Type::Tuple(Vec::new())));
                if !matches!(self.ctx.krate.types.get(ty), Some(Type::Tuple(_))) {
                    return Err(SmeltError::unsupported(
                        span,
                        "tuple() type annotation must be tuple[...]",
                    ));
                }
                Ok(Some(body.push_expr(HirExpr {
                    kind: ExprKind::TupleLit(Vec::new()),
                    ty,
                    span,
                })))
            }
            ("list", [arg]) => self.list_constructor_from_arg(arg, body, span),
            ("set", [arg]) => self.set_constructor_from_arg(arg, body, span),
            ("dict", [arg]) => self.dict_constructor_from_arg(arg, type_hint, body, span),
            ("tuple", [arg]) => self.tuple_constructor_from_arg(arg, body, span, type_hint),
            _ => Err(SmeltError::unsupported(
                span,
                "container constructors support zero arguments or one same-container argument",
            )),
        }
    }

    /// `value` as a list for a builtin that reads an iterable without caring
    /// about its order (`sorted`, `sum`, `min`, `max`, `all`, `any`): a set
    /// is projected to the list of its items, any other value is returned
    /// unchanged for the builtin's own type check.
    pub(super) fn order_free_iterable_as_list(&mut self, value: smelt_hir::ExprId, span: Span, body: &mut Body) -> smelt_hir::ExprId {
        if let Some(collected) = self.generator_as_list(value, body) {
            return collected;
        }
        if let Some(listed) = self.py_collection_iteration_list(value, span, body) {
            return listed;
        }
        if let Some(listed) = self.tuple_as_list(value, body).or_else(|| self.union_as_list(value, body)) {
            return listed;
        }
        let item_ty = match self.ctx.krate.types.get(Self::expr_ty(body, value)) {
            Some(&Type::Set(item)) => item,
            // Iterating a dict gives its keys.
            Some(&Type::Dict(key, _)) => {
                let ty = self.intern_type(Type::List(key));
                return body.push_expr(HirExpr { kind: ExprKind::DictProjection { op: DictProjectionOp::Keys, dict: value }, ty, span });
            }
            _ => return value,
        };
        let ty = self.intern_type(Type::List(item_ty));
        body.push_expr(HirExpr {
            kind: ExprKind::SetProjection { op: SetProjectionOp::Values, set: value },
            ty,
            span,
        })
    }

    /// Lower `list(value)` for the currently supported direct container inputs.
    fn list_constructor_from_arg(
        &mut self,
        arg: &Expr,
        body: &mut Body,
        span: Span,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if let Expr::Call(call) = arg
            && let Some(expr) = self.map_filter_list_callback(call, body, span)?
        {
            return Ok(Some(expr));
        }
        let source = self.drained_iterable(arg, body)?;
        self.new_list_of(source, arg.range(), body, span)
    }

    /// The items `source`, written at `range`, iterates over, as a list nothing
    /// else holds.
    fn new_list_of(&mut self, given: smelt_hir::ExprId, range: TextRange, body: &mut Body, span: Span) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if let Some(collected) = self.generator_as_list(given, body) {
            return Ok(Some(collected));
        }
        if let Some(listed) = self.py_collection_iteration_list(given, span, body) {
            return Ok(Some(listed));
        }
        let entries = self.one_of_typed_dicts(given, body);
        let source = self.member_text(entries, body);
        let source_ty = Self::expr_ty(body, source);
        if self.ctx.krate.types.get(source_ty) == Some(&Type::PyStr) {
            return Ok(Some(self.iterable_as_list(source, body)));
        }
        if let Some(list) = self.union_as_list(source, body) {
            // It may be the list that the value is.
            let ty = Self::expr_ty(body, list);
            return Ok(Some(body.push_expr(HirExpr { kind: ExprKind::ListCopy { list }, ty, span })));
        }
        let (kind, ty) = match self.ctx.krate.types.get(source_ty) {
            Some(Type::List(_)) => (ExprKind::ListCopy { list: source }, source_ty),
            Some(Type::Set(item_type)) => {
                let item_ty = *item_type;
                (
                    ExprKind::SetProjection {
                        op: SetProjectionOp::Values,
                        set: source,
                    },
                    self.intern_type(Type::List(item_ty)),
                )
            }
            Some(Type::Dict(key_type, _)) => {
                let key_ty = *key_type;
                (
                    ExprKind::DictProjection {
                        op: DictProjectionOp::Keys,
                        dict: source,
                    },
                    self.intern_type(Type::List(key_ty)),
                )
            }
            Some(Type::Tuple(items)) if Self::homogeneous_tuple_item_ty(items, span).is_err() => {
                let every = (0..items.len()).collect();
                return self.tuple_reads(source, every, |elts| Self::list_display(elts, range), body).map(Some);
            }
            Some(Type::Tuple(items)) => {
                let item_ty = Self::homogeneous_tuple_item_ty(items, span)?;
                (
                    ExprKind::TupleToList { tuple: source },
                    self.intern_type(Type::List(item_ty)),
                )
            }
            _ => {
                return Err(SmeltError::unsupported(
                    span,
                    "list(value) currently requires a list, set, dict, or homogeneous tuple value",
                ));
            }
        };
        Ok(Some(body.push_expr(HirExpr { kind, ty, span })))
    }

    /// `map(callback, values)` or `filter(callback, values)` where no builtin
    /// takes the whole of it: the generator of what it answers.
    fn lazy_map_filter(&mut self, call: &ruff_python_ast::ExprCall, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expr::Name(name) = call.func.as_ref() else {
            return Ok(None);
        };
        let op = match name.id.as_str() {
            "map" => ListCallbackOp::Map,
            "filter" => ListCallbackOp::Filter,
            _ => return Ok(None),
        };
        let Some((callback, items)) = call.arguments.args.split_first() else {
            return Ok(None);
        };
        if items.len() > 1 && (op == ListCallbackOp::Filter || self.program_binds_name("zip")) {
            return Ok(None);
        }
        if !call.arguments.keywords.is_empty() || self.program_binds_name(name.id.as_str()) {
            return Ok(None);
        }
        let Some(Expr::ListComp(listed)) = Self::callback_comprehension(op, callback, items) else {
            return Ok(None);
        };
        let steps = ruff_python_ast::ExprGenerator { node_index: listed.node_index, range: listed.range, elt: listed.elt, generators: listed.generators, parenthesized: true };
        self.generator_expression(&steps, body).map(Some)
    }

    /// Lower `list(map(callback, values))` and `list(filter(callback, values))`.
    fn map_filter_list_callback(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
        span: Span,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expr::Name(name) = call.func.as_ref() else {
            return Ok(None);
        };
        let op = match name.id.as_str() {
            "map" => ListCallbackOp::Map,
            "filter" => ListCallbackOp::Filter,
            _ => return Ok(None),
        };
        if !call.arguments.keywords.is_empty() {
            return Err(SmeltError::unsupported(
                span,
                "map/filter callbacks do not support keyword arguments",
            ));
        }
        if op == ListCallbackOp::Map
            && let [callback, iterables @ ..] = call.arguments.args.as_ref()
            && iterables.len() > 1
            && !self.program_binds_name("zip")
            && let Some(zipped) = Self::callback_comprehension(op, callback, iterables)
        {
            return self.expression(&zipped, body).map(Some);
        }
        let [callback_arg, list_arg] = call.arguments.args.as_ref() else {
            return Err(SmeltError::unsupported(
                span,
                "map/filter require callback and one list argument",
            ));
        };
        let source = self.expression(list_arg, body)?;
        if self.is_walked_once(Self::expr_ty(body, source))
            && let Some(resumed) = Self::callback_comprehension(op, callback_arg, std::slice::from_ref(list_arg))
        {
            return self.expression(&resumed, body).map(Some);
        }
        let list = self.iterable_as_list(source, body);
        let list_ty = Self::expr_ty(body, list);
        let Some(Type::List(element_ty)) = self.ctx.krate.types.get(list_ty) else {
            return Err(SmeltError::unsupported(
                span,
                "map/filter input must be a list",
            ));
        };
        let item_ty = *element_ty;
        // `filter(None, xs)` keeps the items that are true themselves: the
        // identity predicate.
        let identity = (op == ListCallbackOp::Filter && matches!(callback_arg, Expr::NoneLiteral(_)))
            .then(|| Self::identity_lambda(callback_arg.range()))
            .flatten();
        let callback_source = identity.as_ref().unwrap_or(callback_arg);
        let callback = self.python_callback_argument(callback_source, &[item_ty], body)?;
        let ty = if name.id.as_str() == "filter" {
            // `filter` keeps an item when the predicate's result is true. A
            // non-`bool` result is tested by the callback adapter's `ToBool`,
            // which is Python's truth test for the scalar types and their
            // optionals only.
            let truth_by_cast = |this: &Self, ty: TypeId| {
                this.truth_is_to_bool(ty)
                    || matches!(this.ctx.krate.types.get(ty), Some(Type::Optional(inner, _)) if this.truth_is_to_bool(*inner))
            };
            if !truth_by_cast(self, callback.return_ty) {
                if let Some(tested) = Self::callback_comprehension(op, callback_arg, std::slice::from_ref(list_arg)) {
                    return self.expression(&tested, body).map(Some);
                }
                return Err(SmeltError::unsupported(
                    self.span(callback_source.range()),
                    "filter callback must return bool, int, float, str, or an optional of one",
                ));
            }
            list_ty
        } else {
            self.intern_type(Type::List(callback.return_ty))
        };
        Ok(Some(body.push_expr(HirExpr {
            kind: ExprKind::ListCallback {
                op,
                walk: smelt_hir::ListWalk::Iterator,
                list,
                callback: callback.expr,
            },
            ty,
            span,
        })))
    }

    /// `enumerate(xs, start)`: the pairs of `enumerate(xs)` with `start`
    /// (evaluated once, before the iteration, as Python does) added to each
    /// index, materialized as `enumerate(xs)` is.
    #[expect(clippy::too_many_arguments, reason = "the pairs, the start, their item type and where they lower")]
    fn enumerate_from(
        &mut self,
        enumerated: smelt_hir::ExprId,
        start_arg: &Expr,
        item_ty: TypeId,
        span: Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let int_ty = self.intern_type(Type::PyInt);
        let none_ty = self.intern_type(Type::UNDEFINED);
        let tuple_ty = self.intern_type(Type::Tuple(vec![int_ty, item_ty]));
        let list_ty = self.intern_type(Type::List(tuple_ty));
        let start = self.expression(start_arg, body)?;
        if Self::expr_ty(body, start) != int_ty {
            return Err(SmeltError::unsupported(self.span(start_arg.range()), "enumerate() start must be an int"));
        }
        let outer = body.push_block(span);
        let new_local = |this: &mut Self, arena: &mut Body, spelled: &str, ty: TypeId, mutable: bool| {
            let symbol = this.intern_synthesized_name(spelled);
            arena.push_local(LocalDecl { name: Some(symbol), ty, mutable, span })
        };
        let start_local = new_local(self, body, "__smelt_enumerate_start", int_ty, false);
        let start_pat = body.push_pattern(HirPattern::Binding(start_local));
        body.push_stmt_to_block(outer, HirStmt::Let { pat: start_pat, ty: int_ty, value: Some(start) });
        let acc_local = new_local(self, body, "__smelt_enumerate_acc", list_ty, true);
        let acc_pat = body.push_pattern(HirPattern::Binding(acc_local));
        let empty = body.push_expr(HirExpr { kind: ExprKind::ListLit(Vec::new()), ty: list_ty, span });
        body.push_stmt_to_block(outer, HirStmt::Let { pat: acc_pat, ty: list_ty, value: Some(empty) });
        let index_local = new_local(self, body, "__smelt_enumerate_index", int_ty, false);
        let item_local = new_local(self, body, "__smelt_enumerate_item", item_ty, false);
        let index_pat = body.push_pattern(HirPattern::Binding(index_local));
        let item_pat = body.push_pattern(HirPattern::Binding(item_local));
        let pair_pat = body.push_pattern(HirPattern::Tuple(vec![index_pat, item_pat]));
        let loop_body = body.push_block(span);
        let index = body.push_expr(HirExpr { kind: ExprKind::Local(index_local), ty: int_ty, span });
        let start_read = body.push_expr(HirExpr { kind: ExprKind::Local(start_local), ty: int_ty, span });
        let shifted = self.python_arithmetic(PythonArithmetic::Plain(BinOp::Add), index, start_read, span, body)?;
        let item = body.push_expr(HirExpr { kind: ExprKind::Local(item_local), ty: item_ty, span });
        let pair = body.push_expr(HirExpr { kind: ExprKind::TupleLit(vec![shifted, item]), ty: tuple_ty, span });
        let acc = body.push_expr(HirExpr { kind: ExprKind::Local(acc_local), ty: list_ty, span });
        let push = body.push_expr(HirExpr { kind: ExprKind::ListPush { list: acc, item: pair }, ty: none_ty, span });
        body.push_stmt_to_block(loop_body, HirStmt::Expr(push));
        body.push_stmt_to_block(outer, HirStmt::For { pat: pair_pat, iter: enumerated, body: loop_body, walk: smelt_hir::ListWalk::Iterator });
        let tail = body.push_expr(HirExpr { kind: ExprKind::Local(acc_local), ty: list_ty, span });
        let outer_idx = usize::try_from(outer.0).map_err(|error| SmeltError::unsupported(span, error.to_string()))?;
        body.blocks[outer_idx].tail = Some(tail);
        Ok(body.push_expr(HirExpr { kind: ExprKind::Block(outer), ty: list_ty, span }))
    }

    /// `lambda v: v`, at `range`: the identity callback.
    fn identity_lambda(range: TextRange) -> Option<Expr> {
        let parsed = ruff_python_parser::parse_expression("lambda __smelt_item: __smelt_item").ok()?;
        let mut expr = *parsed.into_syntax().body;
        ruff_python_ast::relocate::relocate_expr(&mut expr, range);
        Some(expr)
    }

    /// Lower a Python list comprehension `[elt for t in it if cond ...]`.
    pub(crate) fn list_comprehension(
        &mut self,
        comp: &ruff_python_ast::ExprListComp,
        body: &mut Body,
        type_hint: Option<TypeId>,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(comp.range);
        let source = ComprehensionSource::List(&comp.elt);
        self.comprehension(ComprehensionShape { generators: &comp.generators, source, type_hint }, span, body)
    }

    /// Lower a Python set comprehension `{elt for t in it if cond ...}`.
    pub(crate) fn set_comprehension(
        &mut self,
        comp: &ruff_python_ast::ExprSetComp,
        body: &mut Body,
        type_hint: Option<TypeId>,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(comp.range);
        let source = ComprehensionSource::Set(&comp.elt);
        self.comprehension(ComprehensionShape { generators: &comp.generators, source, type_hint }, span, body)
    }

    /// Lower a Python dict comprehension `{key: value for t in it if cond ...}`.
    pub(crate) fn dict_comprehension(
        &mut self,
        comp: &ruff_python_ast::ExprDictComp,
        body: &mut Body,
        type_hint: Option<TypeId>,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(comp.range);
        let Some(key) = comp.key.as_deref() else {
            return Err(SmeltError::unsupported(
                span,
                "dict comprehension requires an explicit key expression",
            ));
        };
        let source = ComprehensionSource::Dict { key, value: &comp.value };
        self.comprehension(ComprehensionShape { generators: &comp.generators, source, type_hint }, span, body)
    }

    /// The value of `arg`, the iterable argument of a sink that drains it
    /// completely before using any of its values (`list(...)`, `sum(...)`,
    /// `sorted(...)`, `" ".join(...)`, ...).
    ///
    /// A generator expression written as that argument lowers as the
    /// equivalent list comprehension instead of a lazy generator
    /// (`generator_expression`) that the sink then collects. Requirement:
    /// both run the same code in the same order — the first iterable where
    /// the expression is written, then every clause, guard and element in
    /// loop order, all before the sink's own work begins — because a sink
    /// that drains first runs nothing of its own between two pulls, and no
    /// other code runs between the expression's creation and the drain, so
    /// a later write to a captured variable cannot be observed either. This
    /// holds whatever the source (an infinite one never ends in either
    /// form, as in `CPython`) and whatever the effects of the element and
    /// guards. Types: the list's item type is the element's type, which is
    /// the lazy generator's yield type. Any other argument lowers as usual.
    pub(crate) fn drained_iterable(&mut self, arg: &Expr, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        self.drained_iterable_at(arg, None, body)
    }

    /// [`Self::drained_iterable`], for a list of the type `list`.
    fn drained_iterable_at(&mut self, arg: &Expr, list: Option<TypeId>, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        if let Expr::Generator(comp) = arg {
            let span = self.span(comp.range);
            let source = ComprehensionSource::List(&comp.elt);
            return self.comprehension(ComprehensionShape { generators: &comp.generators, source, type_hint: list }, span, body);
        }
        // Only its items are taken from a display.
        let written = match (arg, list) {
            (Expr::Tuple(items), Some(_)) => Some(Expr::List(ruff_python_ast::ExprList { node_index: ruff_python_ast::AtomicNodeIndex::default(), range: items.range, elts: items.elts.clone(), ctx: items.ctx })),
            (Expr::List(_) | Expr::ListComp(_), Some(_)) => Some(arg.clone()),
            _ => None,
        };
        let value = match &written {
            Some(display) => self.expression_with_hint(display, body, list)?,
            None => self.expression(arg, body)?,
        };
        self.stepped_through(value, arg.range(), body)
    }

    /// Lower any comprehension form to an imperative accumulator loop wrapped in
    /// a block expression (see `docs/python-comprehensions.md`).
    ///
    /// The loop targets, element/key/value, and `if` guards all lower through
    /// the normal expression path, so the full expression language is available
    /// inside comprehension bodies. Comprehension targets are scoped to the
    /// comprehension: the locals are snapshotted on entry and restored on exit
    /// so the loop variables do not leak into the enclosing scope.
    fn comprehension(
        &mut self,
        shape: ComprehensionShape<'_>,
        span: Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let enclosing = self.scope.single_binding.clone();
        self.scope.single_binding.extend(Self::comprehension_targets(shape.generators));
        let lowered = self.with_block_scope(|this| this.comprehension_impl(shape, span, body));
        self.scope.single_binding = enclosing;
        lowered
    }

    /// Inner comprehension lowering; see [`Self::comprehension`] for the
    /// surrounding scope save/restore.
    fn comprehension_impl(
        &mut self,
        shape: ComprehensionShape<'_>,
        span: Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let ComprehensionShape { generators, source, type_hint } = shape;
        if generators.is_empty() {
            return Err(SmeltError::unsupported(
                span,
                "comprehension requires at least one `for` clause",
            ));
        }

        let (levels, facts) = self.comprehension_levels(generators, None, span, body)?;

        // Lower the element/key/value while all loop targets are in scope and
        // derive the accumulator's collection type from them.
        let (acc_ty, append) = self.with_narrowings(&facts, |this| -> Result<_, SmeltError> {
            Ok(match source {
                ComprehensionSource::List(elt) => {
                    let item = this.collected_item(elt, this.display_slot(type_hint, 0), body)?;
                    let acc_ty = this.intern_type(Type::List(Self::expr_ty(body, item)));
                    (acc_ty, ComprehensionAppend::List { item })
                }
                ComprehensionSource::Set(elt) => {
                    let item = this.collected_item(elt, this.display_slot(type_hint, 0), body)?;
                    let acc_ty = this.intern_type(Type::Set(Self::expr_ty(body, item)));
                    (acc_ty, ComprehensionAppend::Set { item })
                }
                ComprehensionSource::Dict { key, value } => {
                    let key_expr = this.collected_item(key, this.display_slot(type_hint, 0), body)?;
                    let value_expr = this.collected_item(value, this.display_slot(type_hint, 1), body)?;
                    let acc_ty = this.intern_type(Type::Dict(
                        Self::expr_ty(body, key_expr),
                        Self::expr_ty(body, value_expr),
                    ));
                    (
                        acc_ty,
                        ComprehensionAppend::Dict {
                            key: key_expr,
                            value: value_expr,
                        },
                    )
                }
            })
        })?;

        // Declare the mutable accumulator and seed it with an empty collection.
        let acc_name = self.intern_synthesized_name(&format!("__smelt_comp_acc_{}", span.start));
        let acc_local = body.push_local(LocalDecl {
            name: Some(acc_name),
            ty: acc_ty,
            mutable: true,
            span,
        });
        let init_kind = match &append {
            ComprehensionAppend::List { .. } => ExprKind::ListLit(Vec::new()),
            ComprehensionAppend::Set { .. } => ExprKind::SetLit(Vec::new()),
            ComprehensionAppend::Dict { .. } => ExprKind::DictLit(Vec::new()),
            ComprehensionAppend::Yield { .. } => {
                return Err(SmeltError::unsupported(span, "internal error: a collecting comprehension yields"));
            }
        };
        let init = body.push_expr(HirExpr {
            kind: init_kind,
            ty: acc_ty,
            span,
        });
        let acc_pat = body.push_pattern(HirPattern::Binding(acc_local));
        let outer = body.push_block(span);
        body.push_stmt_to_block(
            outer,
            HirStmt::Let {
                pat: acc_pat,
                ty: acc_ty,
                value: Some(init),
            },
        );

        // Build the nested for/if structure with the append at the innermost.
        let build = ComprehensionBuild {
            acc: Some((acc_local, acc_ty)),
            append: &append,
            span,
        };
        self.emit_comprehension_levels(outer, &levels, &build, body)?;

        // The block evaluates to the populated accumulator.
        let tail = body.push_expr(HirExpr {
            kind: ExprKind::Local(acc_local),
            ty: acc_ty,
            span,
        });
        let outer_idx = usize::try_from(outer.0)
            .map_err(|error| SmeltError::unsupported(span, error.to_string()))?;
        body.blocks[outer_idx].tail = Some(tail);

        Ok(body.push_expr(HirExpr {
            kind: ExprKind::Block(outer),
            ty: acc_ty,
            span,
        }))
    }

    /// An item a comprehension collects for a container of `slot`s: a value of
    /// one of the kinds of a union enters it here, as the container has one item
    /// type.
    fn collected_item(&mut self, item: &Expr, slot: Option<TypeId>, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let value = self.display_item(item, slot, body)?;
        let ty = Self::expr_ty(body, value);
        let wider = slot.filter(|declared| match self.ctx.krate.types.get(*declared) {
            Some(Type::Union(members)) => members.contains(&ty),
            Some(Type::Optional(inner, _)) => *inner == ty || self.ctx.krate.types.get(ty) == Some(&Type::UNDEFINED),
            _ => false,
        });
        Ok(wider.map_or(value, |declared| {
            let span = Self::expr_span(body, value);
            body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value }, ty: declared, span })
        }))
    }

    /// Lower the clauses of a comprehension or generator expression in source
    /// order, so each iterable and test reads the targets of the clauses before
    /// it, the names their tests give a value (`if (y := f(x))`) and what those
    /// tests prove. Gives the levels, and what holds where the item is built.
    ///
    /// `first_iter` is the first iterable, when the caller has lowered it.
    fn comprehension_levels(
        &mut self,
        clauses: &[ruff_python_ast::Comprehension],
        first_iter: Option<smelt_hir::ExprId>,
        span: Span,
        body: &mut Body,
    ) -> Result<(Vec<ComprehensionLevel>, Vec<(NarrowKey, Fact)>), SmeltError> {
        let mut levels = Vec::with_capacity(clauses.len());
        let mut facts = Vec::new();
        let mut given = first_iter;
        for clause in clauses {
            let mut level = self.with_narrowings(&facts, |this| this.comprehension_level(clause, given.take(), span, body))?;
            for guard in &clause.ifs {
                let test = self.with_narrowings(&facts, |this| this.python_condition(guard, body))?;
                level.tests.push(test);
                let proved = self.with_narrowings(&facts, |this| this.narrowing_facts(guard, body).then_facts);
                facts.extend(proved);
            }
            levels.push(level);
        }
        Ok((levels, facts))
    }

    /// Bind one `for` clause of a comprehension or generator expression: its
    /// target becomes a pattern typed by the iterable's items, and its
    /// iterable is `iter` when the caller already lowered it (a generator
    /// expression's first iterable, evaluated where the expression is
    /// written), else lowered here, in the current scope.
    fn comprehension_level(
        &mut self,
        generator: &ruff_python_ast::Comprehension,
        lowered_iter: Option<smelt_hir::ExprId>,
        span: Span,
        body: &mut Body,
    ) -> Result<ComprehensionLevel, SmeltError> {
        if generator.is_async {
            return Err(SmeltError::unsupported(span, "async comprehensions are not supported"));
        }
        // A name or a (nested) tuple/list target binds as a `for`
        // statement's target does (`for k, v in d.items()`).
        if !matches!(&generator.target, Expr::Name(_) | Expr::Tuple(_) | Expr::List(_)) {
            return Err(SmeltError::unsupported(
                self.span(generator.target.range()),
                "comprehension targets must be a name or a tuple of names",
            ));
        }
        let iter = if let Some(iter) = lowered_iter {
            iter
        } else {
            let written = self.expression(&generator.iter, body)?;
            let raw_iter = self.stepped_through(written, generator.iter.range(), body)?;
            self.walked_iterable(raw_iter, body)
        };
        let iter_ty = Self::expr_ty(body, iter);
        let Some(item_ty) = self.iter_item_type(iter_ty, self.span(generator.iter.range()))? else {
            return Err(SmeltError::unsupported(
                self.span(generator.iter.range()),
                "comprehensions can only iterate over a list, set, dict, or string",
            ));
        };
        let (pat, taken) = self.taken_target(&generator.target, item_ty, body)?;
        // A walk over a `dict` or `set` is a `for` loop, not an object to resume.
        let is_walk = usize::try_from(iter.0).ok().and_then(|index| body.exprs.get(index)).is_some_and(|expr| matches!(expr.kind, ExprKind::CollectionIterator { .. }));
        let is_generator = !is_walk && matches!(self.ctx.krate.types.get(iter_ty), Some(Type::Generator { is_async: false, .. }));
        Ok(ComprehensionLevel { pat, taken, iter, tests: Vec::new(), generator: is_generator })
    }

    /// Emit the nested `for` loop for the first remaining generator level into
    /// `target_block`: this level's `if` guards are applied as a chain of `if`
    /// statements and inner levels are emitted by recursion. When no levels
    /// remain it emits the accumulator append.
    fn emit_comprehension_levels(
        &mut self,
        target_block: smelt_hir::BlockId,
        levels: &[ComprehensionLevel],
        build: &ComprehensionBuild<'_>,
        body: &mut Body,
    ) -> Result<(), SmeltError> {
        let Some((level, rest)) = levels.split_first() else {
            let stmt = self.comprehension_append_stmt(build, body)?;
            body.push_stmt_to_block(target_block, stmt);
            return Ok(());
        };
        // The loop body wraps the inner levels in this level's `if` guards,
        // applied in source order as nested `if` statements.
        let loop_body = body.push_block(build.span);
        // A generator level: `handle = iter; while True: item = next(handle)
        // or break; pat = item; ...`, each value produced when the loop asks.
        let generator_handle = if level.generator {
            let generator_ty = Self::expr_ty(body, level.iter);
            let handle = body.push_local(self.synthetic_local("__smelt_generator", generator_ty, false, build.span));
            let handle_pat = body.push_pattern(HirPattern::Binding(handle));
            body.push_stmt_to_block(target_block, HirStmt::Let { pat: handle_pat, ty: generator_ty, value: Some(level.iter) });
            let item = self.pull_generator(handle, generator_ty, HirStmt::Break, build.span, body, loop_body)?;
            let item_ty = Self::expr_ty(body, item);
            body.push_stmt_to_block(loop_body, HirStmt::Let { pat: level.pat, ty: item_ty, value: Some(item) });
            true
        } else {
            false
        };
        if let Some((pat, items)) = level.taken {
            let ty = Self::expr_ty(body, items);
            body.push_stmt_to_block(loop_body, HirStmt::Let { pat, ty, value: Some(items) });
        }
        let mut innermost = loop_body;
        for &cond in &level.tests {
            let then_block = body.push_block(build.span);
            body.push_stmt_to_block(
                innermost,
                HirStmt::If {
                    cond,
                    then_block,
                    else_block: None,
                },
            );
            innermost = then_block;
        }
        self.emit_comprehension_levels(innermost, rest, build, body)?;
        if generator_handle {
            let bool_ty = self.intern_type(Type::Bool);
            let forever = body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::Bool(true)), ty: bool_ty, span: build.span });
            body.push_stmt_to_block(target_block, HirStmt::While { cond: forever, body: loop_body });
            return Ok(());
        }
        body.push_stmt_to_block(
            target_block,
            HirStmt::For {
                pat: level.pat,
                iter: level.iter,
                body: loop_body,
                walk: smelt_hir::ListWalk::Iterator,
            },
        );
        Ok(())
    }

    /// Build the statement that appends one produced element to the accumulator.
    fn comprehension_append_stmt(
        &mut self,
        build: &ComprehensionBuild<'_>,
        body: &mut Body,
    ) -> Result<HirStmt, SmeltError> {
        let ComprehensionBuild { acc, append, span } = *build;
        let none_ty = self.intern_type(Type::UNDEFINED);
        if let ComprehensionAppend::Yield { item } = append {
            let suspend = body.push_expr(HirExpr { kind: ExprKind::GeneratorYield { value: *item }, ty: none_ty, span });
            return Ok(HirStmt::Expr(suspend));
        }
        let Some((acc_local, acc_ty)) = acc else {
            return Err(SmeltError::unsupported(span, "internal error: a comprehension without an accumulator"));
        };
        let acc_read = body.push_expr(HirExpr {
            kind: ExprKind::Local(acc_local),
            ty: acc_ty,
            span,
        });
        match append {
            ComprehensionAppend::List { item } => {
                let push = body.push_expr(HirExpr {
                    kind: ExprKind::ListPush { list: acc_read, item: *item },
                    ty: none_ty,
                    span,
                });
                Ok(HirStmt::Expr(push))
            }
            ComprehensionAppend::Set { item } => {
                let add = body.push_expr(HirExpr {
                    kind: ExprKind::SetAdd { set: acc_read, item: *item },
                    ty: none_ty,
                    span,
                });
                Ok(HirStmt::Expr(add))
            }
            ComprehensionAppend::Dict { key, value } => {
                let value_ty = Self::expr_ty(body, *value);
                let target = body.push_expr(HirExpr {
                    kind: ExprKind::Index { receiver: acc_read, index: *key },
                    ty: value_ty,
                    span,
                });
                Ok(HirStmt::Assign {
                    target,
                    value: *value,
                })
            }
            ComprehensionAppend::Yield { .. } => Err(SmeltError::unsupported(span, "internal error: yield handled above")),
        }
    }

    /// Lower a callback argument: an inline lambda typed by the API's parameters,
    /// or any expression that is already a callable of exactly those parameters.
    pub(super) fn python_callback_argument(
        &mut self,
        arg: &Expr,
        expected_param_tys: &[TypeId],
        body: &mut Body,
    ) -> Result<ClosureCallback, SmeltError> {
        if let Expr::Lambda(lambda) = arg {
            let closure = self.lambda_closure(lambda, expected_param_tys, None, body)?;
            return Ok(ClosureCallback {
                expr: closure.expr,
                return_ty: closure.return_ty,
            });
        }
        if let Some(reference) = self.callable_reference(arg, expected_param_tys.len(), body) {
            let closure = self.lambda_closure(&reference.lambda, expected_param_tys, None, body)?;
            return Ok(ClosureCallback {
                expr: closure.expr,
                return_ty: closure.return_ty,
            });
        }
        if let Some(forwarding) = self.forwarded_function(arg, expected_param_tys) {
            let closure = self.lambda_closure(&forwarding, expected_param_tys, None, body)?;
            return Ok(ClosureCallback { expr: closure.expr, return_ty: closure.return_ty });
        }
        let mut expr = self.callable_operand(arg, body, None)?;
        let index = usize::try_from(expr.0).unwrap_or(usize::MAX);
        if let ExprKind::Item(item, _) = body.exprs[index].kind {
            expr = self.function_item_closure(item, expr, Some(expected_param_tys), body)?;
        }
        let Some(Type::Function(function)) =
            self.ctx.krate.types.get(Self::expr_ty(body, expr)).cloned()
        else {
            return Err(SmeltError::unsupported(
                self.span(arg.range()),
                "callback arguments must be callable",
            ));
        };
        if function.params != expected_param_tys {
            // `key = itemgetter(column)` takes an item of any type.
            let takes_all = function.params.len() == expected_param_tys.len()
                && function.params.iter().zip(expected_param_tys).all(|(takes, given)| takes == given || self.is_python_value(*takes));
            if !takes_all {
                return Err(SmeltError::unsupported(
                    self.span(arg.range()),
                    "callback parameter types do not match the values it receives",
                ));
            }
            let ty = self.intern_type(Type::Function(smelt_hir::FunctionType { params: expected_param_tys.to_vec(), ..function.clone() }));
            expr = body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value: expr }, ty, span: self.span(arg.range()) });
        }
        Ok(ClosureCallback {
            expr,
            return_ty: function.return_ty,
        })
    }

    /// `value`, or the closure that forwards to it when it names a module
    /// function (`return positive`, `handlers = [on_open, on_close]`), at the
    /// parameter types `expected` gives it where it is a callable or an
    /// optional of one.
    fn function_value(&mut self, value: smelt_hir::ExprId, expected: Option<TypeId>, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let Some(item) = self.module_function_argument(value, body) else {
            return Ok(value);
        };
        let received = expected.and_then(|slot| self.received_at(item, slot));
        self.function_item_closure(item, value, received.as_deref(), body)
    }

    /// The types of what the function `item` is called with through a slot of type `slot`.
    fn received_at(&mut self, item: ItemId, slot: TypeId) -> Option<Vec<TypeId>> {
        if let Some(any) = self.dynamic_slot(slot) {
            return self.params_at_any(item, any);
        }
        self.callable_type(slot).map(|function| function.params.clone())
    }

    /// The types of the parameters of the function `item` for calls that say nothing
    /// of its type parameters: each is `any`.
    fn params_at_any(&mut self, item: ItemId, any: TypeId) -> Option<Vec<TypeId>> {
        let Item::Function(function) = self.item_ref(item) else {
            return None;
        };
        let mut types = function.params.iter().map(|param| param.ty).collect::<Vec<_>>();
        let mut instantiation = Instantiation::new(function.type_params.iter().map(|param| param.name).collect());
        instantiation.bound = instantiation.params.iter().map(|param| (*param, any)).collect();
        for ty in &mut types {
            *ty = self.instantiate(*ty, &instantiation);
        }
        Some(types)
    }

    /// Wrap a module-level function used as a value (`sorted(xs, key=neg)`) in
    /// a closure that forwards its parameters to the function: `neg` becomes
    /// `lambda x: neg(x)` with `neg`'s own parameter and return types. The
    /// function item itself is only ever a callee, so a value position needs
    /// this forwarding closure, as a lambda argument already is one. A
    /// function with a `*args`/`**kwargs` tail is refused: the callback caller
    /// passes positional values only, and their packing is not modelled here.
    ///
    /// Every reference to one function is one value (`handler is on_open`): the
    /// closure names its item, and the code generator keeps one per item.
    ///
    /// `received` is the types of the values the closure will be called with,
    /// where the context says. They bind the type parameters of a generic
    /// function (`identity` passed for a `Callable[[int], int]` is
    /// `lambda x: identity(x)` over `int`), and a parameter past them that has
    /// a default is left to it, as in any call that stops before it.
    fn function_item_closure(
        &mut self,
        item: ItemId,
        item_expr: smelt_hir::ExprId,
        received: Option<&[TypeId]>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = Self::expr_span(body, item_expr);
        let item_ty = Self::expr_ty(body, item_expr);
        let Some(Type::Function(function)) = self.ctx.krate.types.get(item_ty).cloned() else {
            return Err(SmeltError::unsupported(span, "only a function can be passed as a callback"));
        };
        if function.rest.is_some() {
            return Err(SmeltError::unsupported(span, "a callback function with a `*args` tail is not supported"));
        }
        let (type_params, has_variadics) = match self.item_ref(item) {
            Item::Function(declared) => (
                declared.type_params.iter().map(|param| param.name).collect(),
                self.variadics_of(item).is_some(),
            ),
            _ => (Vec::new(), false),
        };
        let mut instantiation = Instantiation::new(type_params);
        if let Some(received_tys) = received {
            for (declared, supplied) in function.params.iter().zip(received_tys) {
                self.collect_type_evidence(*declared, *supplied, EvidencePosition::Lower, &mut instantiation);
            }
            self.solve_type_evidence(&mut instantiation);
        }
        let required = function.required_params.unwrap_or(function.params.len());
        let arity = match received {
            Some(received_tys) if !has_variadics && (required..function.params.len()).contains(&received_tys.len()) => received_tys.len(),
            _ => function.params.len(),
        };
        let declared_name = match self.item_ref(item) {
            Item::Function(declared) => self.ctx.krate.symbols.get(declared.name).map(str::to_owned),
            _ => None,
        };
        // A decorated function is the value its decorators answered.
        if arity == function.params.len()
            && let Some(decorated) = declared_name.as_deref().map(|written| format!("{DECORATED_PREFIX}{written}")).filter(|decorated| self.items.contains_key(decorated))
        {
            return self.identifier_expression(&decorated, TextRange::default(), body);
        }
        let param_tys: Vec<TypeId> = function.params.iter().map(|param| self.instantiate(*param, &instantiation)).collect();
        let return_ty = self.instantiate(function.return_ty, &instantiation);
        let (own_tys, defaulted_tys) = param_tys.split_at(arity);
        let mut closure_body = Body::new(None, span);
        let mut params = Vec::new();
        let mut args = Vec::new();
        for (position, &param_ty) in own_tys.iter().enumerate() {
            let name = self.intern_name(&format!("__callback_param_{position}"));
            let local = closure_body.push_local(LocalDecl { name: Some(name), ty: param_ty, mutable: false, span });
            closure_body.params.push(local);
            params.push(Param { name, local, ty: param_ty, span });
            args.push(closure_body.push_expr(HirExpr { kind: ExprKind::Local(local), ty: param_ty, span }));
        }
        for &param_ty in defaulted_tys {
            args.push(self.left_out(param_ty, span, &mut closure_body));
        }
        let callee = closure_body.push_expr(HirExpr { kind: ExprKind::Item(item, smelt_hir::TypeArguments::NOT_ASKED), ty: item_ty, span });
        let call = closure_body.push_expr(HirExpr {
            kind: ExprKind::Call { callee, args },
            ty: return_ty,
            span,
        });
        closure_body.blocks[0].tail = Some(call);
        let body_id = self.ctx.krate.push_body(closure_body);
        let closure_ty = self.intern_type(Type::Function(FunctionType {
may_throw: function.may_throw,
..FunctionType::new(own_tys.to_vec(), return_ty)
}));
        let name = declared_name.map(|written| self.intern_name(written_function_name(&written)));
        let closure = body.push_expr(HirExpr {
            kind: ExprKind::Closure(smelt_hir::ClosureExpr {
                params,
                rest: None,
                required_params: None,
                return_ty,
                captures: Vec::new(),
                body: body_id,
                name,
                length: None,
                function_item: Some(item),
                this_binding: smelt_hir::ClosureThis::Own,
                span,
            }),
            ty: closure_ty,
            span,
        });
        Ok(self.described_item(closure, (item, None), body))
    }

    /// Lower `set(value)` for the currently supported direct container inputs.
    fn set_constructor_from_arg(
        &mut self,
        arg: &Expr,
        body: &mut Body,
        span: Span,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        // Drained at once: a generator expression is its list comprehension,
        // a generator object is collected (`drained_iterable`).
        let drained = self.drained_iterable(arg, body)?;
        self.set_of_items(drained, arg, body, span)
    }

    /// The set of the items of `drained`, the iterable `arg` lowers to.
    fn set_of_items(&mut self, drained: smelt_hir::ExprId, arg: &Expr, body: &mut Body, span: Span) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let items = self.generator_as_list(drained, body).unwrap_or(drained);
        let collected = self.member_text(items, body);
        let source = match self.ctx.krate.types.get(Self::expr_ty(body, collected)) {
            // The characters of a `str`, the keys of a `dict`, the items of either
            // of two iterables.
            Some(Type::PyStr | Type::Dict(..) | Type::Union(_)) => self.iterable_as_list(collected, body),
            _ => collected,
        };
        let source_ty = Self::expr_ty(body, source);
        let (kind, ty) = match self.ctx.krate.types.get(source_ty) {
            Some(Type::Set(_)) => (ExprKind::SetCopy { set: source }, source_ty),
            Some(Type::List(item_type)) => {
                let item_ty = *item_type;
                (
                    ExprKind::ListToSet { list: source },
                    self.intern_type(Type::Set(item_ty)),
                )
            }
            Some(Type::Tuple(members)) if !members.is_empty() && Self::homogeneous_tuple_item_ty(members, span).is_err() => {
                let every = (0..members.len()).collect();
                let display = |elts| Expr::Set(ruff_python_ast::ExprSet { node_index: ruff_python_ast::AtomicNodeIndex::NONE, range: arg.range(), elts });
                return self.tuple_reads(source, every, display, body).map(Some);
            }
            Some(Type::Tuple(items)) => {
                let item_ty = Self::homogeneous_tuple_item_ty(items, span)?;
                (
                    ExprKind::TupleToSet { tuple: source },
                    self.intern_type(Type::Set(item_ty)),
                )
            }
            _ => {
                return Err(SmeltError::unsupported(
                    span,
                    "set(value) currently requires a set, list, or homogeneous tuple value",
                ));
            }
        };
        Ok(Some(body.push_expr(HirExpr { kind, ty, span })))
    }

    /// The entries of `mapping`, a display of a dictionary or of pairs.
    fn written_entries(mapping: &Expr) -> Option<Vec<ruff_python_ast::DictItem>> {
        let pairs = match mapping {
            Expr::Dict(display) if !display.items.is_empty() => return Some(display.items.clone()),
            Expr::List(pairs) if !pairs.elts.is_empty() => pairs,
            _ => return None,
        };
        let entry = |pair: &Expr| match pair.as_tuple_expr()?.elts.as_slice() {
            [key, value] if !key.is_starred_expr() && !value.is_starred_expr() => Some(ruff_python_ast::DictItem { key: Some(key.clone()), value: value.clone() }),
            _ => None,
        };
        pairs.elts.iter().map(entry).collect()
    }

    /// Lower `dict(value)` for the currently supported direct container inputs.
    fn dict_constructor_from_arg(
        &mut self,
        arg: &Expr,
        type_hint: Option<TypeId>,
        body: &mut Body,
        span: Span,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        // A dictionary of what is written here is the display itself.
        if let Some(items) = Self::written_entries(arg) {
            let display = Expr::Dict(ruff_python_ast::ExprDict { node_index: ruff_python_ast::AtomicNodeIndex::default(), range: arg.range(), items });
            return self.expression_with_hint(&display, body, type_hint).map(Some);
        }
        // Drained at once: a generator expression is its list comprehension,
        // a generator object is collected (`drained_iterable`); a
        // `collections` mapping converts to its entries.
        let drained = if arg.is_generator_expr() { self.drained_iterable(arg, body)? } else { self.expression(arg, body)? };
        self.dict_of(drained, span, body).map(Some)
    }

    /// `dict(drained)`, of the member it holds where that is a union.
    fn dict_of(&mut self, drained: smelt_hir::ExprId, span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        if matches!(self.ctx.krate.types.get(Self::expr_ty(body, drained)), Some(Type::Union(_))) {
            return self.union_member_dispatch(drained, span, body, |this, member, inner| this.dict_of(member, span, inner));
        }
        if self.is_python_value(Self::expr_ty(body, drained)) {
            return self.dict_of_dynamic(drained, span, body);
        }
        if let Some(entries) = self.py_collection_to_dict(drained, span, body) {
            return Ok(entries);
        }
        let source = self.generator_as_list(drained, body).unwrap_or(drained);
        let source_ty = Self::expr_ty(body, source);
        let (kind, ty) = match self.ctx.krate.types.get(source_ty) {
            Some(Type::Dict(_, _)) => (ExprKind::DictCopy { dict: source }, source_ty),
            Some(&Type::List(item_ty)) if self.is_python_value(item_ty) => return self.dict_of_dynamic(source, span, body),
            Some(Type::List(item_ty)) => {
                let Some(Type::Tuple(items)) = self.ctx.krate.types.get(*item_ty) else {
                    return Err(SmeltError::unsupported(
                        span,
                        "dict(value) list input must contain 2-item tuples",
                    ));
                };
                let [key_ty, value_ty] = items.as_slice() else {
                    return Err(SmeltError::unsupported(
                        span,
                        "dict(value) list input must contain 2-item tuples",
                    ));
                };
                (
                    ExprKind::ListPairsToDict { list: source },
                    self.intern_type(Type::Dict(*key_ty, *value_ty)),
                )
            }
            _ => {
                return Err(SmeltError::unsupported(
                    span,
                    "dict(value) currently requires a dict value or list of 2-item tuples",
                ));
            }
        };
        Ok(body.push_expr(HirExpr { kind, ty, span }))
    }

    /// Lower `tuple(value)`: a tuple of a written length where the slot
    /// declares one, and otherwise one of as many items as `value` has.
    fn tuple_constructor_from_arg(
        &mut self,
        arg: &Expr,
        body: &mut Body,
        span: Span,
        type_hint: Option<TypeId>,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        // Drained at once: a generator expression is its list comprehension,
        // a generator object is collected (`drained_iterable`).
        let drained = self.drained_iterable(arg, body)?;
        // A tuple is immutable: the tuple of one is that one.
        let whole = self.whole_tuple(drained, body);
        if self.any_length_item(Self::expr_ty(body, whole)).is_some() || matches!(self.ctx.krate.types.get(Self::expr_ty(body, drained)), Some(Type::Tuple(_))) {
            return Ok(Some(drained));
        }
        let written = type_hint.filter(|hint| matches!(self.ctx.krate.types.get(*hint), Some(Type::Tuple(_))));
        let Some(tuple_ty) = written else {
            let list = self.new_list_of(drained, arg.range(), body, span)?;
            return Ok(list.map(|items| self.tuple_of_items(items, body)));
        };
        let source = self.generator_as_list(drained, body).unwrap_or(drained);
        let source_ty = Self::expr_ty(body, source);
        match (self.ctx.krate.types.get(source_ty), self.ctx.krate.types.get(tuple_ty)) {
            (Some(Type::List(item_ty)), Some(Type::Tuple(items))) => {
                if !items.iter().all(|tuple_item| tuple_item == item_ty) {
                    return Err(SmeltError::unsupported(
                        span,
                        "tuple(list_value) annotation item types must match the list item type",
                    ));
                }
                Ok(Some(body.push_expr(HirExpr {
                    kind: ExprKind::ListToTuple { list: source },
                    ty: tuple_ty,
                    span,
                })))
            }
            _ => Err(SmeltError::unsupported(
                span,
                "tuple(value) currently requires a tuple value or annotated list value",
            )),
        }
    }

    // Homogeneous tuple helpers continue in `math.rs`.
}
