impl ModuleBuilder<'_> {
    /// Adapt Python iterables whose Rust representation is not directly indexable.
    fn for_iterable(&mut self, given: smelt_hir::ExprId, body: &mut Body) -> smelt_hir::ExprId {
        let iter = self.member_text(given, body);
        let iter_ty = Self::expr_ty(body, iter);
        let iter_span = usize::try_from(iter.0)
            .ok()
            .and_then(|index| body.exprs.get(index))
            .map_or_else(|| Span::new(self.file_id, 0, 0), |expr| expr.span);
        match self.ctx.krate.types.get(iter_ty).cloned() {
            Some(Type::Set(item_ty)) => {
                let ty = self.intern_type(Type::List(item_ty));
                body.push_expr(HirExpr {
                    kind: ExprKind::SetProjection {
                        op: SetProjectionOp::Values,
                        set: iter,
                    },
                    ty,
                    span: iter_span,
                })
            }
            Some(Type::Dict(key_ty, _)) => {
                let ty = self.intern_type(Type::List(key_ty));
                body.push_expr(HirExpr {
                    kind: ExprKind::DictProjection {
                        op: DictProjectionOp::Keys,
                        dict: iter,
                    },
                    ty,
                    span: iter_span,
                })
            }
            Some(Type::Class { .. }) => self.py_collection_iteration_list(iter, iter_span, body).unwrap_or(iter),
            Some(Type::PyValue) => {
                let steps = self.dynamic_steps(iter, body);
                self.generator_as_list(steps, body).unwrap_or(iter)
            }
            _ => iter,
        }
    }

    /// `iter`, the value of `source`, as what a `for` clause steps through: a
    /// live walk over a `dict`, a `set` or a view of a `dict` (`d.items()`), and
    /// [`Self::for_iterable`] for everything else.
    ///
    /// The walk copies nothing, and raises `RuntimeError` when the loop changes
    /// the collection's size, as `CPython`'s iterators do. A view is one only
    /// where the source writes the call: `list(d.items())` lowers to the same
    /// projection, and is the copy a program makes in order to change `d`.
    fn walked_iterable(&mut self, source: &Expr, iter: smelt_hir::ExprId, body: &mut Body) -> smelt_hir::ExprId {
        let Some(lowered) = usize::try_from(iter.0).ok().and_then(|index| body.exprs.get(index)) else {
            return iter;
        };
        let span = lowered.span;
        let is_view = matches!(source, Expr::Call(call) if matches!(
            call.func.as_ref(),
            Expr::Attribute(attr) if matches!(attr.attr.as_str(), "keys" | "values" | "items")
        ));
        let (op, collection) = match lowered.kind {
            ExprKind::DictProjection { op, dict } if is_view => (op, dict),
            _ => (DictProjectionOp::Keys, iter),
        };
        let (set, yield_ty) = match self.ctx.krate.types.get(Self::expr_ty(body, collection)) {
            Some(Type::Set(item)) => (true, *item),
            Some(Type::Dict(key, value)) => {
                let entry = (*key, *value);
                (false, match op {
                    DictProjectionOp::Values => entry.1,
                    DictProjectionOp::Entries => self.intern_type(Type::Tuple(vec![entry.0, entry.1])),
                    _ => entry.0,
                })
            }
            _ => return self.for_iterable(iter, body),
        };
        let none_ty = self.intern_type(Type::UNDEFINED);
        let ty = self.intern_type(Type::Generator { is_async: false, yield_ty, return_ty: none_ty, next_ty: none_ty });
        body.push_expr(HirExpr {
            kind: ExprKind::CollectionIterator { op, set, checked: true, collection },
            ty,
            span,
        })
    }

    /// `iter` as the list a builtin that materializes its iterable reads
    /// (`zip`, `enumerate`): [`Self::for_iterable`], a tuple of one item type as
    /// the list of its items, and a `str` as the list of its code points,
    /// one-character strings in order, as iterating a `str` yields them.
    pub(super) fn iterable_as_list(&mut self, given: smelt_hir::ExprId, body: &mut Body) -> smelt_hir::ExprId {
        let iter = self.member_text(given, body);
        let iter_ty = Self::expr_ty(body, iter);
        if let Some(listed) = self.tuple_as_list(iter, body) {
            return listed;
        }
        if !matches!(self.ctx.krate.types.get(iter_ty), Some(Type::PyStr)) {
            return self.for_iterable(iter, body);
        }
        let span = usize::try_from(iter.0)
            .ok()
            .and_then(|index| body.exprs.get(index))
            .map_or_else(|| Span::new(self.file_id, 0, 0), |expr| expr.span);
        let ty = self.intern_type(Type::List(iter_ty));
        body.push_expr(HirExpr { kind: ExprKind::StringChars { haystack: iter }, ty, span })
    }

    /// Every item of the iterable `value`, a generator's included, as a list.
    fn drained_as_list(&mut self, value: smelt_hir::ExprId, body: &mut Body) -> smelt_hir::ExprId {
        self.generator_as_list(value, body).unwrap_or_else(|| self.iterable_as_list(value, body))
    }

    /// The items of `value`, a tuple, as a list: of a union where they have
    /// several types.
    fn tuple_as_list(&mut self, value: smelt_hir::ExprId, body: &mut Body) -> Option<smelt_hir::ExprId> {
        let span = Self::expr_span(body, value);
        let Some(Type::Tuple(items)) = self.ctx.krate.types.get(Self::expr_ty(body, value)) else {
            return None;
        };
        let Ok(item) = Self::homogeneous_tuple_item_ty(items, span) else {
            let every = (0..items.len()).collect::<Vec<_>>();
            let range = TextRange::new(span.start.into(), span.end.into());
            if every.is_empty() {
                // It has no item of any type.
                let nothing = self.intern_type(Type::UNDEFINED);
                let empty = self.intern_type(Type::List(nothing));
                return Some(body.push_expr(HirExpr { kind: ExprKind::ListLit(Vec::new()), ty: empty, span }));
            }
            return self.tuple_reads(value, every, |elts| Self::list_display(elts, range), body).ok();
        };
        let ty = self.intern_type(Type::List(item));
        Some(body.push_expr(HirExpr { kind: ExprKind::TupleToList { tuple: value }, ty, span }))
    }

    /// The items of `value`, where a tuple of one item type is read as a list
    /// is; any other value is itself.
    fn listed_tuple(&mut self, value: smelt_hir::ExprId, body: &mut Body) -> smelt_hir::ExprId {
        self.tuple_as_list(value, body).unwrap_or(value)
    }

    /// The value `receiver[index]` reads: a tuple is a list of its items where
    /// `index` is known only when the program runs.
    fn indexed_receiver(&mut self, receiver: smelt_hir::ExprId, index: &Expr, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        if Self::static_int_literal(index)?.is_some() { Ok(receiver) } else { Ok(self.listed_tuple(receiver, body)) }
    }

    /// Whether `pattern` is `_`, or a literal of the type `subject` itself: Rust
    /// matches it as Python compares it. `case 1` of a `float`, of an `int | None` or
    /// of a member of an `Enum`, and an `int` past `i64`, are not.
    fn is_rust_pattern(&self, pattern: &RuffPattern, subject: TypeId) -> bool {
        let subject_kind = self.ctx.krate.types.get(subject);
        match pattern {
            RuffPattern::MatchAs(PatternMatchAs { pattern: None, name: None, .. }) => true,
            RuffPattern::MatchSingleton(singleton) => singleton.value != Singleton::None && matches!(subject_kind, Some(Type::Bool)),
            RuffPattern::MatchValue(literal) => match (self.match_value_literal(&literal.value), subject_kind) {
                (Ok(Literal::Int(_)), Some(Type::PyInt)) | (Ok(Literal::Float(_)), Some(Type::Float)) | (Ok(Literal::String(_)), Some(Type::PyStr)) => true,
                (Ok(Literal::String(_)), Some(Type::Optional(held, _))) => matches!(self.ctx.krate.types.get(*held), Some(Type::PyStr)),
                _ => false,
            },
            _ => false,
        }
    }

    /// `match subject: case …`.
    fn match_statement(
        &mut self,
        match_stmt: &StmtMatch,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        let scrutinee = self.expression(&match_stmt.subject, body)?;
        // Rust's `match` where each case is a pattern that says what `==` does for the
        // type of the subject; the comparison itself for every other one.
        let subject_ty = Self::expr_ty(body, scrutinee);
        if !match_stmt.cases.iter().all(|case| case.guard.is_none() && self.is_rust_pattern(&case.pattern, subject_ty)) {
            return self.guarded_match_statement(match_stmt, scrutinee, body, block);
        }
        let mut arms: Vec<MatchArm> = Vec::new();
        let mut default_block: Option<smelt_hir::BlockId> = None;

        for case in &match_stmt.cases {

            match &case.pattern {
                // `case None:` / `case True:` / `case False:`
                RuffPattern::MatchSingleton(s) => {
                    let label = match s.value {
                        Singleton::None => Literal::None,
                        Singleton::True => Literal::Bool(true),
                        Singleton::False => Literal::Bool(false),
                    };
                    let arm_block = self.block_from_stmts(&case.body, body)?;
                    arms.push(MatchArm {
                        label,
                        body: arm_block,
                    });
                }

                // `case <literal>:`
                RuffPattern::MatchValue(mv) => {
                    let label = self.match_value_literal(&mv.value)?;
                    let arm_block = self.block_from_stmts(&case.body, body)?;
                    arms.push(MatchArm {
                        label,
                        body: arm_block,
                    });
                }

                // `case _:` — wildcard / default
                RuffPattern::MatchAs(PatternMatchAs {
                    pattern: None,
                    name: None,
                    ..
                }) => {
                    if default_block.is_some() {
                        return Err(SmeltError::unsupported(
                            self.span(case.range),
                            "match statement has more than one default (wildcard) case",
                        ));
                    }
                    default_block = Some(self.block_from_stmts(&case.body, body)?);
                }

                RuffPattern::MatchSequence(_)
                | RuffPattern::MatchMapping(_)
                | RuffPattern::MatchClass(_)
                | RuffPattern::MatchStar(_)
                | RuffPattern::MatchAs(_)
                | RuffPattern::MatchOr(_) => {
                    return Err(SmeltError::unsupported(
                        self.span(case.range),
                        "only literal and wildcard match patterns are supported",
                    ));
                }
            }
        }

        body.push_stmt_to_block(
            block,
            HirStmt::Match {
                scrutinee,
                arms,
                default: default_block,
            },
        );
        Ok(())
    }

    /// A `match` with a guard, a capture (`case x:`), an `as` binding or an
    /// `or` pattern, lowered as the cases Python tries in order:
    ///
    /// ```text
    /// subject = <subject>; matched = False
    /// if not matched and <pattern test>:   # literal `==`, singleton `is`
    ///     <bind captures>                  # bound before the guard runs
    ///     if <guard>: matched = True; <case body>
    /// ...
    /// ```
    ///
    /// The subject is evaluated once, each guard only when its pattern
    /// matched, and a capture stays bound when its guard fails, as in `CPython`.
    fn guarded_match_statement(
        &mut self,
        match_stmt: &StmtMatch,
        subject_value: smelt_hir::ExprId,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        let span = self.span(match_stmt.range);
        let subject_ty = Self::expr_ty(body, subject_value);
        let subject = body.push_local(self.synthetic_local("__smelt_match_subject", subject_ty, false, span));
        let subject_pat = body.push_pattern(HirPattern::Binding(subject));
        body.push_stmt_to_block(block, HirStmt::Let { pat: subject_pat, ty: subject_ty, value: Some(subject_value) });
        let bool_ty = self.intern_type(Type::Bool);
        let matched = body.push_local(self.synthetic_local("__smelt_matched", bool_ty, true, span));
        let matched_pat = body.push_pattern(HirPattern::Binding(matched));
        let unmatched = body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::Bool(false)), ty: bool_ty, span });
        body.push_stmt_to_block(block, HirStmt::Let { pat: matched_pat, ty: bool_ty, value: Some(unmatched) });
        let whole = PatternSubject { local: subject, local_ty: subject_ty, steps: Vec::new() };
        for case in &match_stmt.cases {
            let case_span = self.span(case.range);
            let compiled = self.compile_pattern(&case.pattern, &whole, body)?;
            let matched_read = body.push_expr(HirExpr { kind: ExprKind::Local(matched), ty: bool_ty, span: case_span });
            let not_matched = body.push_expr(HirExpr {
                kind: ExprKind::UnaryOp { op: UnaryOp::Not, operand: matched_read },
                ty: bool_ty,
                span: case_span,
            });
            let cond = compiled.test.map_or(not_matched, |pattern_test| {
                self.short_circuit(BinOp::And, not_matched, pattern_test, case_span, body)
            });
            let case_block = body.push_block(case_span);
            for (name, name_span, captured) in &compiled.captures {
                let read = self.pattern_subject_read(captured, *name_span, body);
                self.bind_match_capture(name, read, captured.ty(), *name_span, body, (block, case_block));
            }
            let run_block = body.push_block(case_span);
            let flag_target = body.push_expr(HirExpr { kind: ExprKind::Local(matched), ty: bool_ty, span: case_span });
            let flag_set = body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::Bool(true)), ty: bool_ty, span: case_span });
            body.push_stmt_to_block(run_block, HirStmt::Assign { target: flag_target, value: flag_set });
            let facts = self.case_facts(&match_stmt.subject, &case.pattern, body);
            self.with_narrowings(&facts, |this| {
                for stmt in &case.body {
                    this.statement_in_block(stmt, body, run_block)?;
                }
                Ok::<(), SmeltError>(())
            })?;
            let guard_cond = if let Some(guard) = case.guard.as_deref() {
                self.with_narrowings(&facts, |this| this.python_condition(guard, body))?
            } else {
                body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::Bool(true)), ty: bool_ty, span: case_span })
            };
            body.push_stmt_to_block(case_block, HirStmt::If { cond: guard_cond, then_block: run_block, else_block: None });
            body.push_stmt_to_block(block, HirStmt::If { cond, then_block: case_block, else_block: None });
        }
        Ok(())
    }

    /// What the subject of a `match` is known to be where `pattern` matched it: an
    /// instance of the class the pattern names.
    fn case_facts(&mut self, subject: &Expr, pattern: &RuffPattern, body: &Body) -> Vec<(NarrowKey, Fact)> {
        match pattern {
            RuffPattern::MatchAs(PatternMatchAs { pattern: Some(inner), .. }) => self.case_facts(subject, inner, body),
            RuffPattern::MatchClass(class) => self.instance_facts(subject, &class.cls, self.span(class.range), body).map_or_default(|facts| facts.then_facts),
            _ => Vec::new(),
        }
    }

    /// Compile `pattern`, matched against `subject`, into its test (`None`
    /// when it always matches) and the captures it binds, in source order.
    ///
    /// A class pattern `C(p0, k=pk)` tests `isinstance(subject, C)` first,
    /// then each sub-pattern against an attribute of the subject read as a
    /// `C` (positional sub-patterns name the attributes `C.__match_args__`
    /// lists, a dataclass's fields by default), all short-circuited in source
    /// order as `CPython` tries them. Literals, singletons, captures,
    /// wildcards, `as` and `|` (without captures) nest anywhere.
    fn compile_pattern(
        &mut self,
        pattern: &RuffPattern,
        subject: &PatternSubject,
        body: &mut Body,
    ) -> Result<CompiledPattern, SmeltError> {
        let span = self.span(pattern.range());
        match pattern {
            RuffPattern::MatchAs(PatternMatchAs { pattern: inner, name, .. }) => {
                let mut compiled = match inner.as_deref() {
                    Some(sub_pattern) => self.compile_pattern(sub_pattern, subject, body)?,
                    None => CompiledPattern { test: None, captures: Vec::new(), matched: None },
                };
                if let Some(capture) = name {
                    let captured = compiled.matched.clone().unwrap_or_else(|| subject.clone());
                    compiled.captures.push((capture.as_str().to_owned(), self.span(capture.range), captured));
                }
                Ok(compiled)
            }
            RuffPattern::MatchOr(alternatives) => {
                let mut tests = Vec::with_capacity(alternatives.patterns.len());
                for alternative in &alternatives.patterns {
                    let compiled = self.compile_pattern(alternative, subject, body)?;
                    if !compiled.captures.is_empty() {
                        return Err(SmeltError::unsupported(span, "an `|` pattern that binds names is not supported"));
                    }
                    let Some(test) = compiled.test else {
                        return Ok(CompiledPattern { test: None, captures: Vec::new(), matched: None });
                    };
                    tests.push(test);
                }
                let test = tests.into_iter().reduce(|either, next| self.short_circuit(BinOp::Or, either, next, span, body));
                Ok(CompiledPattern { test, captures: Vec::new(), matched: None })
            }
            RuffPattern::MatchClass(class_pattern) => self.compile_class_pattern(class_pattern, subject, body),
            RuffPattern::MatchValue(value) => {
                let read = self.pattern_subject_read(subject, span, body);
                let expected = self.expression(&value.value, body)?;
                let test = self.compare_pair(CmpOp::Eq, read, expected, span, body)?;
                Ok(CompiledPattern { test: Some(test), captures: Vec::new(), matched: None })
            }
            RuffPattern::MatchSingleton(singleton) => {
                let read = self.pattern_subject_read(subject, span, body);
                let (literal, ty) = match singleton.value {
                    Singleton::None => (Literal::None, self.intern_type(Type::UNDEFINED)),
                    Singleton::True => (Literal::Bool(true), self.intern_type(Type::Bool)),
                    Singleton::False => (Literal::Bool(false), self.intern_type(Type::Bool)),
                };
                let expected = body.push_expr(HirExpr { kind: ExprKind::Literal(literal), ty, span });
                let test = self.compare_pair(CmpOp::Is, read, expected, span, body)?;
                Ok(CompiledPattern { test: Some(test), captures: Vec::new(), matched: None })
            }
            RuffPattern::MatchSequence(_) | RuffPattern::MatchMapping(_) | RuffPattern::MatchStar(_) => Err(
                SmeltError::unsupported(span, "sequence, mapping and star match patterns are not supported"),
            ),
        }
    }

    /// The class pattern `C(..)` against `subject` (see [`Self::compile_pattern`]).
    fn compile_class_pattern(
        &mut self,
        class_pattern: &ruff_python_ast::PatternMatchClass,
        subject: &PatternSubject,
        body: &mut Body,
    ) -> Result<CompiledPattern, SmeltError> {
        let span = self.span(class_pattern.range);
        if let Some(protocol) = self.tested_protocol(&class_pattern.cls) {
            return self.compile_protocol_pattern(class_pattern, &protocol, subject, body);
        }
        let class_name = match class_pattern.cls.as_ref() {
            Expr::Name(name) => name.id.as_str().to_owned(),
            other => self.attribute_class(other).ok_or_else(|| {
                SmeltError::unsupported(span, "a class pattern must name a class")
            })?,
        };
        let class_sym = match self.items.get(&class_name).map(|item| self.item_ref(*item)) {
            Some(Item::Class(class)) => class.name,
            _ if self.is_builtin_exception(&class_name) => {
                let class = self.exception_class_chain(&class_name).and_then(|chain| chain.into_iter().next()).unwrap_or_default();
                self.intern_name(&class)
            }
            _ => return Err(SmeltError::unsupported(span, format!("class pattern `{class_name}` does not name a class of the program"))),
        };
        let read = self.pattern_subject_read(subject, span, body);
        let subject_ty = Self::expr_ty(body, read);
        let class_ty = if self.items.contains_key(&class_name) { self.leaf_type(subject_ty, class_sym, span) } else { self.py_exception_type() };
        let mut tests = self.pattern_class_tests(read, &[PyInstanceTarget::Class(class_sym)], span, body)?;
        let mut narrowed = subject.clone();
        if subject.ty() != class_ty {
            let dynamic = self.is_python_value(subject.ty()) || self.is_protocol_value(subject.ty());
            narrowed.steps.push(if dynamic { SubjectStep::DynamicRead(class_ty) } else { SubjectStep::Cast(class_ty) });
        }
        // A generic class of which the type arguments are not known has no type of its own.
        let matched = (!self.holds_python_value(class_ty) && self.items.contains_key(&class_name)).then(|| narrowed.clone());
        let positional = &class_pattern.arguments.patterns;
        let match_args = if positional.is_empty() { Vec::new() } else { self.class_match_args(class_sym) };
        if positional.len() > match_args.len() {
            return Err(SmeltError::unsupported(
                span,
                format!("`{class_name}()` accepts {} positional sub-patterns ({} given)", match_args.len(), positional.len()),
            ));
        }
        let mut attributes: Vec<(String, &RuffPattern)> =
            match_args.into_iter().zip(positional.iter()).collect();
        attributes.extend(
            class_pattern.arguments.keywords.iter().map(|keyword| (keyword.attr.as_str().to_owned(), &keyword.pattern)),
        );
        let mut captures = Vec::new();
        for (attribute, sub_pattern) in attributes {
            let field = self.intern_name(&attribute);
            let field_ty = self.field_type(class_ty, field).map_err(|_unknown_field| {
                SmeltError::unsupported(span, format!("class pattern: `{class_name}` has no attribute `{attribute}`"))
            })?;
            let mut attribute_subject = narrowed.clone();
            tests.extend(self.push_attribute_step(&mut attribute_subject, (class_ty, field), field_ty, span, body)?);
            let compiled = self.compile_pattern(sub_pattern, &attribute_subject, body)?;
            tests.extend(compiled.test);
            captures.extend(compiled.captures);
        }
        let test = tests.into_iter().reduce(|both, next| self.short_circuit(BinOp::And, both, next, span, body));
        Ok(CompiledPattern { test, captures, matched })
    }

    /// Whether `read`, what a class pattern looks at, is an instance of one of
    /// `targets`: no test where its type says so.
    fn pattern_class_tests(&mut self, read: smelt_hir::ExprId, targets: &[PyInstanceTarget], span: Span, body: &mut Body) -> Result<Vec<smelt_hir::ExprId>, SmeltError> {
        Ok(match self.instance_test(read, targets, span, body)? {
            InstanceTest::Always => Vec::new(),
            InstanceTest::Never => {
                let bool_ty = self.intern_type(Type::Bool);
                vec![body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::Bool(false)), ty: bool_ty, span })]
            }
            InstanceTest::Dynamic(test) => vec![test],
        })
    }

    /// `case P(name=pattern):` of a protocol `P`, whose attributes have names only.
    fn compile_protocol_pattern(
        &mut self,
        class_pattern: &ruff_python_ast::PatternMatchClass,
        protocol: &TestedProtocol,
        subject: &PatternSubject,
        body: &mut Body,
    ) -> Result<CompiledPattern, SmeltError> {
        let span = self.span(class_pattern.range);
        if !class_pattern.arguments.patterns.is_empty() {
            return Err(SmeltError::unsupported(span, format!("`{}()` accepts 0 positional sub-patterns ({} given)", protocol.name, class_pattern.arguments.patterns.len())));
        }
        let read = self.pattern_subject_read(subject, span, body);
        let mut tests = self.pattern_class_tests(read, &protocol.targets, span, body)?;
        let mut captures = Vec::new();
        let matched = self.protocol_type(protocol).map(|protocol_ty| {
            let mut narrowed = subject.clone();
            if subject.ty() != protocol_ty {
                narrowed.steps.push(SubjectStep::DynamicRead(protocol_ty));
            }
            narrowed
        });
        if !class_pattern.arguments.keywords.is_empty() {
            let narrowed = matched
                .clone()
                .ok_or_else(|| SmeltError::unsupported(span, format!("class pattern: the attributes of the generic protocol `{}` are of no known type", protocol.name)))?;
            let protocol_ty = narrowed.ty();
            for keyword in &class_pattern.arguments.keywords {
                let field = self.intern_name(keyword.attr.as_str());
                let field_ty = self.field_type(protocol_ty, field)?;
                let mut attribute_subject = narrowed.clone();
                tests.extend(self.push_attribute_step(&mut attribute_subject, (protocol_ty, field), field_ty, span, body)?);
                let compiled = self.compile_pattern(&keyword.pattern, &attribute_subject, body)?;
                tests.extend(compiled.test);
                captures.extend(compiled.captures);
            }
        }
        let test = tests.into_iter().reduce(|both, next| self.short_circuit(BinOp::And, both, next, span, body));
        Ok(CompiledPattern { test, captures, matched })
    }

    /// Lead `subject`, an instance of the class `class_ty`, on to its attribute
    /// `field` of type `field_ty`. One it may be without is tested for first,
    /// with the test returned: a pattern does not match an instance that has not
    /// got what it names.
    #[expect(clippy::too_many_arguments, reason = "the attribute, its type and the lowering position")]
    fn push_attribute_step(
        &mut self,
        subject: &mut PatternSubject,
        (class_ty, field): (TypeId, Symbol),
        field_ty: TypeId,
        span: Span,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let storage = self.field_storage_type(class_ty, field)?;
        subject.steps.push(SubjectStep::Field(field, storage));
        let present = match self.ctx.krate.types.get(storage) {
            Some(&Type::Optional(present, _)) if storage != field_ty => present,
            _ => return Ok(None),
        };
        let bool_ty = self.intern_type(Type::Bool);
        let none_ty = self.intern_type(Type::UNDEFINED);
        let read = self.pattern_subject_read(subject, span, body);
        let none = body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::None), ty: none_ty, span });
        let test = body.push_expr(HirExpr { kind: ExprKind::BinOp { op: BinOp::NotEq, lhs: read, rhs: none }, ty: bool_ty, span });
        subject.steps.push(SubjectStep::Cast(present));
        if present != field_ty {
            subject.steps.push(SubjectStep::OnlyItem(field_ty));
        }
        Ok(Some(test))
    }

    /// The attribute names positional sub-patterns of a class pattern match:
    /// the class's `__match_args__` (its own or the nearest base's), else a
    /// dataclass's fields in declaration order (what `@dataclass` generates),
    /// else none.
    fn class_match_args(&self, class_sym: Symbol) -> Vec<String> {
        let mut current = Some(class_sym);
        while let Some(class) = current {
            if let Some(names) = self.class_match_args.get(&class) {
                return names.clone();
            }
            let Some(Item::Class(item)) = self.items.values().map(|id| self.item_ref(*id)).find(|item| matches!(item, Item::Class(found) if found.name == class)) else {
                break;
            };
            if matches!(item.kind, ClassKind::DataclassLike { .. }) {
                let mut names: Vec<String> = item
                    .base
                    .map_or_default(|base| self.class_match_args(base));
                for field in &item.fields {
                    let name = self.ctx.krate.symbols.get(field.name).unwrap_or_default().to_owned();
                    if !names.contains(&name) {
                        names.push(name);
                    }
                }
                return names;
            }
            current = item.base;
        }
        Vec::new()
    }

    /// Build a read of `subject`: its local, then each cast and attribute.
    fn pattern_subject_read(&mut self, subject: &PatternSubject, span: Span, body: &mut Body) -> smelt_hir::ExprId {
        let mut read = body.push_expr(HirExpr { kind: ExprKind::Local(subject.local), ty: subject.local_ty, span });
        for step in &subject.steps {
            read = match *step {
                SubjectStep::Cast(target) => {
                    self.read_as_class(read, target, span, body)
                }
                SubjectStep::DynamicRead(target) => {
                    body.push_expr(HirExpr { kind: ExprKind::PyValueRead { value: read, target, can_fail: true }, ty: target, span })
                }
                SubjectStep::OnlyItem(ty) => body.push_expr(HirExpr { kind: ExprKind::TupleIndex { tuple: read, index: 0 }, ty, span }),
                SubjectStep::Field(field, ty) => {
                    body.push_expr(HirExpr { kind: ExprKind::Field { receiver: read, field }, ty, span })
                }
            };
        }
        read
    }

    /// Bind the match capture `name` to `value` in the case block (the second
    /// of `blocks`): the variable of that name when one of the same type is in
    /// scope (a capture assigns it), else a new one declared in the enclosing
    /// block (the first), so it stays readable after the `match`.
    #[expect(clippy::too_many_arguments, reason = "the binding, its value and where it lowers")]
    fn bind_match_capture(
        &mut self,
        name: &str,
        value: smelt_hir::ExprId,
        ty: TypeId,
        span: Span,
        body: &mut Body,
        (outer, case_block): (smelt_hir::BlockId, smelt_hir::BlockId),
    ) {
        let variable = match self.scope.locals.get(name) {
            Some(&existing) if Self::local_ty(body, existing) == ty => existing,
            _ => {
                let local = body.push_local(LocalDecl { name: Some(self.intern_name(name)), ty, mutable: true, span });
                let pat = body.push_pattern(HirPattern::Binding(local));
                body.push_stmt_to_block(outer, HirStmt::Let { pat, ty, value: None });
                self.scope.locals.insert(name.to_owned(), local);
                local
            }
        };
        let target = body.push_expr(HirExpr { kind: ExprKind::Local(variable), ty, span });
        body.push_stmt_to_block(case_block, HirStmt::Assign { target, value });
    }

    /// Extract a `Literal` from the value expression inside a `case` arm.
    fn match_value_literal(&self, expr: &Expr) -> Result<Literal, SmeltError> {
        match expr {
            Expr::NumberLiteral(n) => match &n.value {
                Number::Int(i) => i.as_i64().map(Literal::Int).ok_or_else(|| {
                    SmeltError::unsupported(self.span(n.range), "integer literal out of i64 range")
                }),
                Number::Float(f) => Ok(Literal::Float(*f)),
                Number::Complex { .. } => Err(SmeltError::unsupported(
                    self.span(n.range),
                    "complex number literals are not supported in match patterns",
                )),
            },
            Expr::StringLiteral(s) => Ok(Literal::String(s.value.to_str().to_owned())),
            Expr::BooleanLiteral(b) => Ok(Literal::Bool(b.value)),
            Expr::NoneLiteral(_) => Ok(Literal::None),
            // Negative literal: `-42`
            Expr::UnaryOp(u) if u.op == RuffUnaryOp::USub => {
                if let Expr::NumberLiteral(n) = u.operand.as_ref() {
                    match &n.value {
                        Number::Int(i) => i
                            .as_i64()
                            .and_then(|v| v.checked_neg())
                            .map(Literal::Int)
                            .ok_or_else(|| {
                                SmeltError::unsupported(
                                    self.span(n.range),
                                    "integer literal out of i64 range",
                                )
                            }),
                        Number::Float(f) => Ok(Literal::Float(-f)),
                        Number::Complex { .. } => Err(SmeltError::unsupported(
                            self.span(u.range),
                            "complex number literals are not supported",
                        )),
                    }
                } else {
                    Err(SmeltError::unsupported(
                        self.span(u.range),
                        "only literal values are supported in match patterns",
                    ))
                }
            }
            Expr::UnaryOp(_) => Err(SmeltError::unsupported(
                self.span(expr.range()),
                "only literal values are supported in match patterns",
            )),
            Expr::BoolOp(_)
            | Expr::Named(_)
            | Expr::BinOp(_)
            | Expr::Lambda(_)
            | Expr::If(_)
            | Expr::Dict(_)
            | Expr::Set(_)
            | Expr::ListComp(_)
            | Expr::SetComp(_)
            | Expr::DictComp(_)
            | Expr::Generator(_)
            | Expr::Await(_)
            | Expr::Yield(_)
            | Expr::YieldFrom(_)
            | Expr::Compare(_)
            | Expr::Call(_)
            | Expr::FString(_)
            | Expr::TString(_)
            | Expr::BytesLiteral(_)
            | Expr::EllipsisLiteral(_)
            | Expr::Attribute(_)
            | Expr::Subscript(_)
            | Expr::Starred(_)
            | Expr::Name(_)
            | Expr::List(_)
            | Expr::Tuple(_)
            | Expr::Slice(_)
            | Expr::IpyEscapeCommand(_) => Err(SmeltError::unsupported(
                self.span(expr.range()),
                "only literal values are supported in match patterns",
            )),
        }
    }

    /// Lower a slice of statements into a fresh block.
    fn block_from_stmts(
        &mut self,
        stmts: &[Stmt],
        body: &mut Body,
    ) -> Result<smelt_hir::BlockId, SmeltError> {
        let span = stmts
            .first()
            .map_or_else(|| Span::new(self.file_id, 0, 0), |s| self.span(s.range()));
        let block = body.push_block(span);
        self.with_narrowings(&[], |this| {
            for stmt in stmts {
                this.statement_in_block(stmt, body, block)?;
            }
            Ok(block)
        })
    }
}

/// One step from the match subject to the sub-value a nested pattern tests.
#[derive(Debug, Clone, Copy)]
enum SubjectStep {
    /// The value read as the given class (after its class test passed).
    Cast(TypeId),
    /// A value of no static type read at the given class, likewise.
    DynamicRead(TypeId),
    /// The value's attribute, at the type its field has.
    Field(Symbol, TypeId),
    /// The item, of the given type, of the one-item tuple the value is.
    OnlyItem(TypeId),
}

/// The value a (sub-)pattern is matched against: the match subject's local
/// and the steps that reach it.
#[derive(Debug, Clone)]
struct PatternSubject {
    /// The local holding the whole match subject.
    local: smelt_hir::LocalId,
    /// That local's type.
    local_ty: TypeId,
    /// The casts and attribute reads from the subject to this value.
    steps: Vec<SubjectStep>,
}

impl PatternSubject {
    /// The value's type.
    fn ty(&self) -> TypeId {
        match self.steps.last() {
            Some(SubjectStep::Cast(ty) | SubjectStep::DynamicRead(ty) | SubjectStep::Field(_, ty) | SubjectStep::OnlyItem(ty)) => *ty,
            None => self.local_ty,
        }
    }
}

/// A compiled pattern (`ModuleBuilder::compile_pattern`).
struct CompiledPattern {
    /// The test, `None` when the pattern always matches.
    test: Option<smelt_hir::ExprId>,
    /// The names it binds, each with its span and the value it captures.
    captures: Vec<(String, Span, PatternSubject)>,
    /// What it matches, read as the class the pattern names, where it names one.
    matched: Option<PatternSubject>,
}
