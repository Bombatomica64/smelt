impl ModuleBuilder<'_> {
    /// Adapt Python iterables whose Rust representation is not directly indexable.
    fn for_iterable(&mut self, given: smelt_hir::ExprId, body: &mut Body) -> smelt_hir::ExprId {
        let entries = self.one_of_typed_dicts(given, body);
        let iter = self.member_text(entries, body);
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

    /// `iter` as what a `for` clause steps through: a
    /// live walk over a `dict`, a `set`, a container of `collections` or a view of a
    /// mapping (`d.items()`), and
    /// [`Self::for_iterable`] for everything else.
    ///
    /// The walk copies nothing, and raises `RuntimeError` when the loop changes
    /// the collection's size, as `CPython`'s iterators do. `list(d.items())` is
    /// no view, but the copy a program makes in order to change `d`.
    fn walked_iterable(&mut self, iter: smelt_hir::ExprId, body: &mut Body) -> smelt_hir::ExprId {
        let Some(lowered) = usize::try_from(iter.0).ok().and_then(|index| body.exprs.get(index)) else {
            return iter;
        };
        let span = lowered.span;
        let held = self.held_view(iter, body);
        let written = Self::written_view(iter, body).is_some();
        let (op, collection) = match lowered.kind {
            ExprKind::DictProjection { op, dict } if written => (op, dict),
            ExprKind::PyCollectionOp { method: smelt_hir::PyCollectionMethod::Keys, receiver, .. } if written => (DictProjectionOp::Keys, receiver),
            ExprKind::PyCollectionOp { method: smelt_hir::PyCollectionMethod::Values, receiver, .. } if written => (DictProjectionOp::Values, receiver),
            ExprKind::PyCollectionOp { method: smelt_hir::PyCollectionMethod::Items, receiver, .. } if written => (DictProjectionOp::Entries, receiver),
            _ => (DictProjectionOp::Keys, held.map_or(iter, |(view, ..)| view)),
        };
        let ty = Self::expr_ty(body, collection);
        let entry = match self.ctx.krate.types.get(ty) {
            Some(Type::Dict(key, value)) => Some((*key, *value)),
            _ => self.py_collection_of(ty).map(|container| (container.first, container.value)),
        };
        let (set, yield_ty) = match self.ctx.krate.types.get(ty) {
            _ if let Some((_, _, item)) = held => (false, item),
            Some(Type::Set(item)) => (true, *item),
            _ if let Some((key, value)) = entry => (false, match op {
                DictProjectionOp::Values => value,
                DictProjectionOp::Entries => self.intern_type(Type::Tuple(vec![key, value])),
                _ => key,
            }),
            _ => return self.union_as_list(iter, body).unwrap_or_else(|| self.for_iterable(iter, body)),
        };
        let none_ty = self.intern_type(Type::UNDEFINED);
        let steps = self.intern_type(Type::Generator { is_async: false, yield_ty, return_ty: none_ty, next_ty: none_ty });
        body.push_expr(HirExpr {
            kind: ExprKind::CollectionIterator { op, set, checked: true, collection },
            ty: steps,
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
        if let Some(listed) = self.union_as_list(iter, body) {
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

    /// The items of `value`, one of several iterables, as a list of a type that
    /// holds an item of each. `None` when it is not one, or may be no iterable.
    fn union_as_list(&mut self, value: smelt_hir::ExprId, body: &mut Body) -> Option<smelt_hir::ExprId> {
        let Some(Type::Union(members)) = self.ctx.krate.types.get(Self::expr_ty(body, value)).cloned() else {
            return None;
        };
        let span = Self::expr_span(body, value);
        let mut items = Vec::with_capacity(members.len());
        for member in members {
            items.push(match self.ctx.krate.types.get(member).cloned() {
                Some(Type::Tuple(parts)) => self.union_from_types(parts, span).ok()?,
                _ => self.iter_item_type(member, span).ok().flatten()?,
            });
        }
        let item = self.union_from_types(items, span).ok()?;
        let listed = self.intern_type(Type::List(item));
        let whole = |this: &mut Self, member: smelt_hir::ExprId, inner: &mut Body| {
            let steps = this.items_view(member, None, inner);
            let list = this.drained_as_list(steps, inner);
            Ok(if Self::expr_ty(inner, list) == listed { list } else { inner.push_expr(HirExpr { kind: ExprKind::TypeAssert { value: list }, ty: listed, span }) })
        };
        self.union_member_dispatch(value, span, body, whole).ok()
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
        // The subject itself, not its items: a pattern may ask for its class or keep it.
        let given = self.expression(&match_stmt.subject, body)?;
        let scrutinee = self.whole_tuple(given, body);
        // Rust's `match` where each case is a pattern that says what `==` does for the
        // type of the subject; the comparison itself for every other one.
        let subject_ty = Self::expr_ty(body, scrutinee);
        if !match_stmt.cases.iter().all(|case| case.guard.is_none() && self.is_rust_pattern(&case.pattern, subject_ty)) {
            return self.guarded_match_statement(match_stmt, scrutinee, body, block);
        }
        let mut arms: Vec<MatchArm> = Vec::new();
        let known = self.literal_case_facts(match_stmt, body);
        let mut default_block: Option<smelt_hir::BlockId> = None;

        for (case, facts) in match_stmt.cases.iter().zip(&known) {
            match &case.pattern {
                // `case None:` / `case True:` / `case False:`
                RuffPattern::MatchSingleton(s) => {
                    let label = match s.value {
                        Singleton::None => Literal::None,
                        Singleton::True => Literal::Bool(true),
                        Singleton::False => Literal::Bool(false),
                    };
                    let arm_block = self.with_narrowings(facts, |this| this.block_from_stmts(&case.body, body))?;
                    arms.push(MatchArm {
                        label,
                        body: arm_block,
                    });
                }

                // `case <literal>:`
                RuffPattern::MatchValue(mv) => {
                    let label = self.match_value_literal(&mv.value)?;
                    let arm_block = self.with_narrowings(facts, |this| this.block_from_stmts(&case.body, body))?;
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
                    default_block = Some(self.with_narrowings(facts, |this| this.block_from_stmts(&case.body, body))?);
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
        let known = self.literal_case_facts(match_stmt, body);
        // What the cases before left of the subject (`case bool():`, then `case int():`).
        let mut left: Vec<(NarrowKey, Fact)> = Vec::new();
        for (case, keyed) in match_stmt.cases.iter().zip(known) {
            let case_span = self.span(case.range);
            let ways = self.compile_pattern(&case.pattern, &whole, body)?;
            let captured = self.capture_types(&ways, case_span)?;
            // A pattern of a shape that the subject does not have never runs its body.
            let Some((first, others)) = ways.split_first() else {
                continue;
            };
            let not = |flag: smelt_hir::LocalId, inner: &mut Body| {
                let read = inner.push_expr(HirExpr { kind: ExprKind::Local(flag), ty: bool_ty, span: case_span });
                inner.push_expr(HirExpr { kind: ExprKind::UnaryOp { op: UnaryOp::Not, operand: read }, ty: bool_ty, span: case_span })
            };
            let mut tests = vec![not(matched, body)];
            // Where several ways bind the names, the first that matches is taken.
            let mut case_block = body.push_block(case_span);
            let reached = if others.is_empty() {
                tests.extend(self.pattern_test(&first.tests, case_span, body)?);
                self.bind_way(first, &captured, body, (block, case_block))?;
                self.all_of(tests, case_span, body)
            } else {
                let found = body.push_local(self.synthetic_local("__smelt_found", bool_ty, true, case_span));
                let found_pat = body.push_pattern(HirPattern::Binding(found));
                let unfound = body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::Bool(false)), ty: bool_ty, span: case_span });
                body.push_stmt_to_block(block, HirStmt::Let { pat: found_pat, ty: bool_ty, value: Some(unfound) });
                for way in &ways {
                    let mut own = vec![not(matched, body), not(found, body)];
                    own.extend(self.pattern_test(&way.tests, case_span, body)?);
                    let way_block = body.push_block(case_span);
                    self.bind_way(way, &captured, body, (block, way_block))?;
                    let target = body.push_expr(HirExpr { kind: ExprKind::Local(found), ty: bool_ty, span: case_span });
                    let value = body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::Bool(true)), ty: bool_ty, span: case_span });
                    body.push_stmt_to_block(way_block, HirStmt::Assign { target, value });
                    if let Some(test) = self.all_of(own, case_span, body) {
                        body.push_stmt_to_block(block, HirStmt::If { cond: test, then_block: way_block, else_block: None });
                    }
                }
                case_block = body.push_block(case_span);
                Some(body.push_expr(HirExpr { kind: ExprKind::Local(found), ty: bool_ty, span: case_span }))
            };
            let Some(cond) = reached else {
                continue;
            };
            let run_block = body.push_block(case_span);
            let flag_target = body.push_expr(HirExpr { kind: ExprKind::Local(matched), ty: bool_ty, span: case_span });
            let flag_set = body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::Bool(true)), ty: bool_ty, span: case_span });
            body.push_stmt_to_block(run_block, HirStmt::Assign { target: flag_target, value: flag_set });
            let case_facts = self.with_narrowings(&left, |this| this.case_facts(&match_stmt.subject, &case.pattern, body));
            let mut facts = keyed;
            facts.extend(left.iter().copied());
            facts.extend(case_facts.then_facts);
            match &case.guard {
                // The guard may say no to a subject the pattern takes.
                Some(guard) if self.runs_program_code(guard) => left.iter_mut().for_each(|(_, fact)| fact.is_doubtful = true),
                Some(_) => {}
                None => left.extend(case_facts.else_facts),
            }
            // The guard comes first: the body reads what it names and proves.
            let mut proved = Vec::new();
            let guard_cond = if let Some(guard) = case.guard.as_deref() {
                let test = self.with_narrowings(&facts, |this| this.python_condition(guard, body))?;
                proved = self.with_narrowings(&facts, |this| this.narrowing_facts(guard, body).then_facts);
                test
            } else {
                body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::Bool(true)), ty: bool_ty, span: case_span })
            };
            facts.extend(proved);
            self.with_narrowings(&facts, |this| {
                for stmt in &case.body {
                    this.statement_in_block(stmt, body, run_block)?;
                }
                Ok::<(), SmeltError>(())
            })?;
            body.push_stmt_to_block(case_block, HirStmt::If { cond: guard_cond, then_block: run_block, else_block: None });
            body.push_stmt_to_block(block, HirStmt::If { cond, then_block: case_block, else_block: None });
        }
        Ok(())
    }

    /// The type of each name that `ways` bind: the one type it has in all of them, or
    /// their union.
    fn capture_types(&mut self, ways: &[CompiledPattern<'_>], span: Span) -> Result<HashMap<String, TypeId>, SmeltError> {
        let mut kinds: HashMap<String, Vec<TypeId>> = HashMap::new();
        for (name, _, captured) in ways.iter().flat_map(|way| &way.captures) {
            let known = kinds.entry(name.clone()).or_default();
            if !known.contains(&captured.ty()) {
                known.push(captured.ty());
            }
        }
        let joined = kinds.into_iter().map(|(name, types)| {
            let ty = if let [only] = types.as_slice() { *only } else { self.union_from_types(types, span)? };
            Ok((name, ty))
        });
        joined.collect()
    }

    /// Bind the names of `way`, of the types `types`, in the second of `blocks`.
    fn bind_way(&mut self, way: &CompiledPattern<'_>, types: &HashMap<String, TypeId>, body: &mut Body, blocks: (smelt_hir::BlockId, smelt_hir::BlockId)) -> Result<(), SmeltError> {
        for (name, span, captured) in &way.captures {
            let read = self.pattern_subject_read(captured, *span, body);
            let own = Self::expr_ty(body, read);
            let ty = types.get(name).copied().unwrap_or(own);
            let value = if ty == own { read } else { body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value: read }, ty, span: *span }) };
            self.bind_match_capture(name, value, ty, *span, body, blocks);
        }
        Ok(())
    }

    /// What the subject of a `match` is known to be where `pattern` matched it, an
    /// instance of the class the pattern names, and where it did not.
    fn case_facts(&mut self, subject: &Expr, pattern: &RuffPattern, body: &Body) -> NarrowingFacts {
        match pattern {
            RuffPattern::MatchAs(PatternMatchAs { pattern: Some(inner), .. }) => self.case_facts(subject, inner, body),
            RuffPattern::MatchClass(class) => {
                let mut facts = self.instance_facts(subject, &class.cls, self.span(class.range), body).unwrap_or_default();
                // An instance whose parts do not match is left to the next case.
                if !class.arguments.patterns.is_empty() || !class.arguments.keywords.is_empty() {
                    facts.else_facts.clear();
                }
                facts
            }
            RuffPattern::MatchSingleton(single) if single.value == Singleton::None => {
                NarrowingFacts { then_facts: Vec::new(), else_facts: self.present_facts(subject, body).unwrap_or_default() }
            }
            _ => NarrowingFacts::default(),
        }
    }

    /// Compile `pattern`, matched against `subject`, into the ways it can match, each
    /// with its test (`None` when it always does) and the captures it binds, in
    /// source order. They are tried in turn, and the first that matches binds. There
    /// is one, but for an `|` that binds names, which has one for each side, and a
    /// sequence in a union of several, one for each; a pattern of a shape that the
    /// type of the subject does not have has none.
    ///
    /// A class pattern `C(p0, k=pk)` tests `isinstance(subject, C)` first,
    /// then each sub-pattern against an attribute of the subject read as a
    /// `C` (positional sub-patterns name the attributes `C.__match_args__`
    /// lists, a dataclass's fields by default), all short-circuited in source
    /// order as `CPython` tries them. A sequence pattern tests the length, and then
    /// each sub-pattern against its item. All of them nest anywhere.
    fn compile_pattern<'p>(
        &mut self,
        pattern: &'p RuffPattern,
        subject: &PatternSubject,
        body: &mut Body,
    ) -> Result<Vec<CompiledPattern<'p>>, SmeltError> {
        let span = self.span(pattern.range());
        match pattern {
            RuffPattern::MatchAs(PatternMatchAs { pattern: inner, name, .. }) => {
                let mut ways = match inner.as_deref() {
                    Some(sub_pattern) => self.compile_pattern(sub_pattern, subject, body)?,
                    None => vec![CompiledPattern::default()],
                };
                if let Some(capture) = name {
                    for way in &mut ways {
                        let captured = way.matched.clone().unwrap_or_else(|| subject.clone());
                        way.captures.push((capture.as_str().to_owned(), self.span(capture.range), captured));
                    }
                }
                Ok(ways)
            }
            RuffPattern::MatchOr(alternatives) => {
                let mut ways = Vec::with_capacity(alternatives.patterns.len());
                for alternative in &alternatives.patterns {
                    ways.extend(self.compile_pattern(alternative, subject, body)?);
                }
                // One that binds nothing asks only whether some side matches.
                if ways.is_empty() || ways.iter().any(|way| !way.captures.is_empty()) {
                    return Ok(ways);
                }
                let always = ways.iter().any(|way| way.tests.is_empty());
                let any = PatternTest::Any(ways.into_iter().map(|way| way.tests).collect());
                Ok(vec![if always { CompiledPattern::default() } else { CompiledPattern::of(any) }])
            }
            RuffPattern::MatchSequence(sequence) => self.compile_sequence_pattern(&sequence.patterns, subject, span, body),
            RuffPattern::MatchClass(class_pattern) => self.compile_class_pattern(class_pattern, subject, body),
            RuffPattern::MatchValue(value) => Ok(vec![CompiledPattern::of(PatternTest::Equals(subject.clone(), &value.value))]),
            RuffPattern::MatchSingleton(singleton) => Ok(vec![CompiledPattern::of(PatternTest::Is(subject.clone(), singleton.value))]),
            RuffPattern::MatchStar(_) => Err(SmeltError::unsupported(span, "internal error: a star pattern outside a sequence")),
            RuffPattern::MatchMapping(_) => Err(SmeltError::unsupported(span, "mapping match patterns are not supported")),
        }
    }

    /// The test that every one of `tests` holds, `None` for none.
    fn all_of(&mut self, tests: Vec<smelt_hir::ExprId>, span: Span, body: &mut Body) -> Option<smelt_hir::ExprId> {
        tests.into_iter().reduce(|both, next| self.short_circuit(BinOp::And, both, next, span, body))
    }

    /// Whether the value a pattern looks at passes every one of `tests`, asked in
    /// order; `None` for no test. Each call makes expressions of its own, as one
    /// that two ways of a pattern shared would run only in the first.
    fn pattern_test(&mut self, tests: &[PatternTest<'_>], span: Span, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let mut all = Vec::with_capacity(tests.len());
        for test in tests {
            all.push(self.one_pattern_test(test, span, body)?);
        }
        Ok(self.all_of(all, span, body))
    }

    /// The expression of one test of a pattern.
    fn one_pattern_test(&mut self, test: &PatternTest<'_>, span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let (bool_ty, none_ty, int_ty) = (self.intern_type(Type::Bool), self.intern_type(Type::UNDEFINED), self.intern_type(Type::Int));
        let kind = match test {
            PatternTest::Any(ways) => {
                let mut sides = Vec::with_capacity(ways.len());
                for way in ways {
                    sides.extend(self.pattern_test(way, span, body)?);
                }
                let either = sides.into_iter().reduce(|either, next| self.short_circuit(BinOp::Or, either, next, span, body));
                return either.ok_or_else(|| SmeltError::unsupported(span, "internal error: an `|` pattern without sides"));
            }
            PatternTest::Equals(subject, value) => {
                let read = self.pattern_subject_read(subject, span, body);
                let expected = self.expression(value, body)?;
                return self.compare_pair(CmpOp::Eq, read, expected, span, body);
            }
            PatternTest::Is(subject, singleton) => {
                let read = self.pattern_subject_read(subject, span, body);
                let (literal, ty) = match singleton {
                    Singleton::None => (Literal::None, none_ty),
                    Singleton::True => (Literal::Bool(true), bool_ty),
                    Singleton::False => (Literal::Bool(false), bool_ty),
                };
                let expected = body.push_expr(HirExpr { kind: ExprKind::Literal(literal), ty, span });
                return self.compare_pair(CmpOp::Is, read, expected, span, body);
            }
            PatternTest::Instance(subject, targets) => {
                let read = self.pattern_subject_read(subject, span, body);
                match self.instance_test(read, targets, span, body)? {
                    InstanceTest::Dynamic(asked) => return Ok(asked),
                    InstanceTest::Always => ExprKind::Literal(Literal::Bool(true)),
                    InstanceTest::Never => ExprKind::Literal(Literal::Bool(false)),
                }
            }
            PatternTest::Present(subject) => {
                let read = self.pattern_subject_read(subject, span, body);
                let none = body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::None), ty: none_ty, span });
                ExprKind::BinOp { op: BinOp::NotEq, lhs: read, rhs: none }
            }
            PatternTest::Member(subject, member) => ExprKind::UnionArmTest { value: self.pattern_subject_read(subject, span, body), arms: vec![*member] },
            PatternTest::Length(subject, op, count) => {
                let read = self.pattern_subject_read(subject, span, body);
                let len = body.push_expr(HirExpr { kind: ExprKind::Len { operand: read }, ty: int_ty, span });
                ExprKind::BinOp { op: *op, lhs: len, rhs: self.whole_number(*count, span, body) }
            }
        };
        Ok(body.push_expr(HirExpr { kind, ty: bool_ty, span }))
    }

    /// The sequence pattern `[p0, *rest, p1]` or `(p0, p1)`, which are one, against
    /// `subject`: a list, a tuple or another sequence of as many items. A `str` is
    /// none to a pattern.
    fn compile_sequence_pattern<'p>(&mut self, patterns: &'p [RuffPattern], subject: &PatternSubject, span: Span, body: &mut Body) -> Result<Vec<CompiledPattern<'p>>, SmeltError> {
        let ty = subject.ty();
        if let Some(&Type::Optional(present, _)) = self.ctx.krate.types.get(ty) {
            let inner = self.compile_sequence_pattern(patterns, &subject.at(SubjectStep::Cast(present)), span, body)?;
            return Ok(CompiledPattern::of(PatternTest::Present(subject.clone())).around(&inner));
        }
        if let Some(Type::Union(members)) = self.ctx.krate.types.get(ty).cloned() {
            let mut ways = Vec::new();
            for member in members {
                let inner = self.compile_sequence_pattern(patterns, &subject.at(SubjectStep::Cast(member)), span, body)?;
                ways.extend(CompiledPattern::of(PatternTest::Member(subject.clone(), member)).around(&inner));
            }
            return Ok(ways);
        }
        if self.is_python_value(ty) {
            let listed = self.intern_type(Type::List(ty));
            let inner = self.compile_items(patterns, &subject.at(SubjectStep::Listed(listed)), span, body)?;
            return Ok(CompiledPattern::of(PatternTest::Instance(subject.clone(), vec![PyInstanceTarget::List, PyInstanceTarget::Tuple])).then(&inner));
        }
        let mut ways = self.compile_items(patterns, subject, span, body)?;
        for way in &mut ways {
            way.matched = Some(subject.clone());
        }
        Ok(ways)
    }

    /// The sub-patterns `patterns` of a sequence pattern against the items of `subject`,
    /// a list, a tuple or an object with the items of one; no way for any other.
    fn compile_items<'p>(&mut self, patterns: &'p [RuffPattern], subject: &PatternSubject, span: Span, body: &mut Body) -> Result<Vec<CompiledPattern<'p>>, SmeltError> {
        let star = patterns.iter().position(RuffPattern::is_match_star);
        let named = patterns.len().saturating_sub(usize::from(star.is_some()));
        let after = star.map_or(0, |position| named.saturating_sub(position));
        let mut ways = vec![CompiledPattern::default()];
        let mut parts = Vec::with_capacity(patterns.len());
        match self.ctx.krate.types.get(subject.ty()).cloned() {
            Some(Type::Tuple(items)) => {
                if items.len() < named || (star.is_none() && items.len() != named) {
                    return Ok(Vec::new());
                }
                let taken = items.len().saturating_sub(named);
                for (index, pattern) in patterns.iter().enumerate() {
                    let step = match star {
                        Some(position) if index == position => {
                            let end = position.saturating_add(taken);
                            let ty = self.tuple_part_type(&items[position..end], span)?;
                            SubjectStep::TuplePart(position, end, ty)
                        }
                        Some(position) if index > position => {
                            let place = index.saturating_add(taken).saturating_sub(1);
                            SubjectStep::TupleItem(place, items[place])
                        }
                        _ => SubjectStep::TupleItem(index, items[index]),
                    };
                    parts.push((pattern, subject.at(step)));
                }
            }
            Some(Type::List(item)) => {
                let count = |number: usize| i64::try_from(number).unwrap_or(i64::MAX);
                let op = if star.is_some() { BinOp::Gte } else { BinOp::Eq };
                ways = vec![CompiledPattern::of(PatternTest::Length(subject.clone(), op, count(named)))];
                for (index, pattern) in patterns.iter().enumerate() {
                    let step = match star {
                        Some(position) if index == position => SubjectStep::ListPart(count(position), count(after), subject.ty()),
                        Some(position) if index > position => SubjectStep::ListItem(count(patterns.len().saturating_sub(index)).saturating_neg(), item),
                        _ => SubjectStep::ListItem(count(index), item),
                    };
                    parts.push((pattern, subject.at(step)));
                }
            }
            Some(Type::Class { .. }) if self.any_length_item(subject.ty()).is_some() => {
                let listed = self.viewed_type(subject.ty());
                return self.compile_items(patterns, &subject.at(SubjectStep::Listed(listed)), span, body);
            }
            Some(_) if self.py_collection_of(subject.ty()).is_some_and(|held| held.class == PyCollectionClass::Deque) => {
                let read = self.pattern_subject_read(subject, span, body);
                let listed = self.iterable_as_list(read, body);
                let on = subject.at(SubjectStep::Listed(Self::expr_ty(body, listed)));
                return self.compile_items(patterns, &on, span, body);
            }
            Some(Type::TypeParam { .. }) => return Err(SmeltError::unsupported(span, "a sequence pattern on a value of a type parameter is not supported")),
            _ => return Ok(Vec::new()),
        }
        for (pattern, part) in parts {
            let inner = match pattern {
                RuffPattern::MatchStar(rest) => {
                    let captured = rest.name.as_ref().map(|name| (name.as_str().to_owned(), self.span(name.range), part));
                    vec![CompiledPattern { captures: captured.into_iter().collect(), ..CompiledPattern::default() }]
                }
                other => self.compile_pattern(other, &part, body)?,
            };
            ways = CompiledPattern::all_then(&ways, &inner);
        }
        Ok(ways)
    }

    /// The type of the list of the items `items` of a tuple.
    fn tuple_part_type(&mut self, items: &[TypeId], span: Span) -> Result<TypeId, SmeltError> {
        let mut kinds: Vec<TypeId> = Vec::new();
        for item in items {
            if !kinds.contains(item) {
                kinds.push(*item);
            }
        }
        let item = match kinds.as_slice() {
            [] => self.intern_type(Type::UNDEFINED),
            [only] => *only,
            _ => self.union_from_types(kinds, span)?,
        };
        Ok(self.intern_type(Type::List(item)))
    }

    /// The items `places` of `tuple`, as a list of type `ty`.
    fn tuple_part(&self, tuple: smelt_hir::ExprId, places: std::ops::Range<usize>, ty: TypeId, body: &mut Body) -> smelt_hir::ExprId {
        let span = Self::expr_span(body, tuple);
        let kinds = match self.ctx.krate.types.get(Self::expr_ty(body, tuple)) {
            Some(Type::Tuple(items)) => items.clone(),
            _ => Vec::new(),
        };
        let slot = match self.ctx.krate.types.get(ty) {
            Some(&Type::List(item)) => item,
            _ => ty,
        };
        let read = |index: usize| {
            let item = kinds.get(index).copied().unwrap_or(slot);
            let value = body.push_expr(HirExpr { kind: ExprKind::TupleIndex { tuple, index }, ty: item, span });
            if item == slot { value } else { body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value }, ty: slot, span }) }
        };
        let items = places.map(read).collect();
        body.push_expr(HirExpr { kind: ExprKind::ListLit(items), ty, span })
    }

    /// The place `number` in a list.
    fn whole_number(&mut self, number: i64, span: Span, body: &mut Body) -> smelt_hir::ExprId {
        let ty = self.intern_type(Type::Int);
        body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::Int(number)), ty, span })
    }

    /// The class pattern `C(..)` against `subject` (see [`Self::compile_pattern`]).
    fn compile_class_pattern<'p>(
        &mut self,
        class_pattern: &'p ruff_python_ast::PatternMatchClass,
        subject: &PatternSubject,
        body: &mut Body,
    ) -> Result<Vec<CompiledPattern<'p>>, SmeltError> {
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
            _ => {
                let targets = self.instance_targets(&class_pattern.cls, span)?;
                return self.compile_builtin_pattern(class_pattern, &targets, subject, body);
            }
        };
        let read = self.pattern_subject_read(subject, span, body);
        let subject_ty = Self::expr_ty(body, read);
        let class_ty = if self.items.contains_key(&class_name) { self.leaf_type(subject_ty, class_sym, span) } else { self.py_exception_type() };
        let targets = [PyInstanceTarget::Class(class_sym)];
        let tests = self.pattern_class_tests(read, &targets, subject, body)?;
        let mut narrowed = subject.clone();
        // Nothing says the type arguments of a generic class found in an `Any`, so its
        // attributes are values of no static type too.
        let is_open = self.is_python_value(subject.ty()) && !self.class_params_of(class_ty).is_empty();
        if subject.ty() != class_ty && !is_open {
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
        let mut ways = vec![CompiledPattern { tests, captures: Vec::new(), matched }];
        for (attribute, sub_pattern) in attributes {
            let field = self.intern_name(&attribute);
            let field_ty = self.field_type(class_ty, field).map_err(|_unknown_field| {
                SmeltError::unsupported(span, format!("class pattern: `{class_name}` has no attribute `{attribute}`"))
            })?;
            let mut attribute_subject = narrowed.clone();
            if is_open {
                self.require_asked_attribute(&attribute, span)?;
                attribute_subject.steps.push(SubjectStep::Asked(field, subject.ty()));
            } else {
                let present = self.push_attribute_step(&mut attribute_subject, (class_ty, field), field_ty)?;
                for way in &mut ways {
                    way.tests.extend(present.clone());
                }
            }
            let inner = self.compile_pattern(sub_pattern, &attribute_subject, body)?;
            ways = CompiledPattern::all_then(&ways, &inner);
        }
        Ok(ways)
    }

    /// `case str():` of a builtin type, the `targets`. One sub-pattern without a name
    /// is matched against the value itself (`case int(n):`).
    fn compile_builtin_pattern<'p>(
        &mut self,
        class_pattern: &'p ruff_python_ast::PatternMatchClass,
        targets: &[PyInstanceTarget],
        subject: &PatternSubject,
        body: &mut Body,
    ) -> Result<Vec<CompiledPattern<'p>>, SmeltError> {
        let span = self.span(class_pattern.range);
        let patterns = &class_pattern.arguments.patterns;
        if patterns.len() > 1 || !class_pattern.arguments.keywords.is_empty() {
            return Err(SmeltError::unsupported(span, "the pattern of a builtin type takes one sub-pattern without a name"));
        }
        let read = self.pattern_subject_read(subject, span, body);
        if matches!(self.instance_test(read, targets, span, body)?, InstanceTest::Never) {
            return Ok(Vec::new());
        }
        let tests = self.pattern_class_tests(read, targets, subject, body)?;
        let matched = self.found_builtin(subject, targets);
        let ways = vec![CompiledPattern { tests, captures: Vec::new(), matched: Some(matched.clone()) }];
        let [held] = patterns.as_slice() else {
            return Ok(ways);
        };
        let inner = self.compile_pattern(held, &matched, body)?;
        Ok(CompiledPattern::all_then(&ways, &inner))
    }

    /// `subject`, which is an instance of a builtin type in `targets`, read at the
    /// type that says so where there is one: the only member of its union that is
    /// such an instance, or the type itself for an `Any`.
    fn found_builtin(&mut self, subject: &PatternSubject, targets: &[PyInstanceTarget]) -> PatternSubject {
        let ty = subject.ty();
        if self.is_python_value(ty) {
            let found = if let [target] = targets { self.tested_type(*target) } else { None };
            return found.map_or_else(|| subject.clone(), |class| subject.at(SubjectStep::DynamicRead(class)));
        }
        let (held, present) = match self.ctx.krate.types.get(ty) {
            Some(&Type::Optional(present, _)) => (subject.at(SubjectStep::Cast(present)), present),
            _ => (subject.clone(), ty),
        };
        let mut members = self.flattened_members(present);
        members.retain(|&member| self.instance_answer(member, targets) != InstanceAnswer::Never);
        match members.as_slice() {
            [only] if *only == present => held,
            [only] => held.at(SubjectStep::Cast(*only)),
            _ => subject.clone(),
        }
    }

    /// The test that `subject`, which `read` reads, is an instance of one of
    /// `targets`: none where its type says so.
    fn pattern_class_tests<'p>(
        &mut self,
        read: smelt_hir::ExprId,
        targets: &[PyInstanceTarget],
        subject: &PatternSubject,
        body: &mut Body,
    ) -> Result<Vec<PatternTest<'p>>, SmeltError> {
        let span = Self::expr_span(body, read);
        let known = matches!(self.instance_test(read, targets, span, body)?, InstanceTest::Always);
        Ok(if known { Vec::new() } else { vec![PatternTest::Instance(subject.clone(), targets.to_vec())] })
    }

    /// `case P(name=pattern):` of a protocol `P`, whose attributes have names only.
    fn compile_protocol_pattern<'p>(
        &mut self,
        class_pattern: &'p ruff_python_ast::PatternMatchClass,
        protocol: &TestedProtocol,
        subject: &PatternSubject,
        body: &mut Body,
    ) -> Result<Vec<CompiledPattern<'p>>, SmeltError> {
        let span = self.span(class_pattern.range);
        if !class_pattern.arguments.patterns.is_empty() {
            return Err(SmeltError::unsupported(span, format!("`{}()` accepts 0 positional sub-patterns ({} given)", protocol.name, class_pattern.arguments.patterns.len())));
        }
        let read = self.pattern_subject_read(subject, span, body);
        let tests = self.pattern_class_tests(read, &protocol.targets, subject, body)?;
        let matched = self.protocol_type(protocol).map(|protocol_ty| {
            let mut narrowed = subject.clone();
            if subject.ty() != protocol_ty {
                narrowed.steps.push(SubjectStep::DynamicRead(protocol_ty));
            }
            narrowed
        });
        let mut ways = vec![CompiledPattern { tests, captures: Vec::new(), matched: matched.clone() }];
        if !class_pattern.arguments.keywords.is_empty() {
            let narrowed = matched
                .ok_or_else(|| SmeltError::unsupported(span, format!("class pattern: the attributes of the generic protocol `{}` are of no known type", protocol.name)))?;
            let protocol_ty = narrowed.ty();
            for keyword in &class_pattern.arguments.keywords {
                let field = self.intern_name(keyword.attr.as_str());
                let field_ty = self.field_type(protocol_ty, field)?;
                let mut attribute_subject = narrowed.clone();
                let present = self.push_attribute_step(&mut attribute_subject, (protocol_ty, field), field_ty)?;
                for way in &mut ways {
                    way.tests.extend(present.clone());
                }
                let inner = self.compile_pattern(&keyword.pattern, &attribute_subject, body)?;
                ways = CompiledPattern::all_then(&ways, &inner);
            }
        }
        Ok(ways)
    }

    /// Lead `subject`, an instance of the class `class_ty`, on to its attribute
    /// `field` of type `field_ty`. One it may be without is tested for first,
    /// with the test returned: a pattern does not match an instance that has not
    /// got what it names.
    fn push_attribute_step<'p>(
        &mut self,
        subject: &mut PatternSubject,
        (class_ty, field): (TypeId, Symbol),
        field_ty: TypeId,
    ) -> Result<Option<PatternTest<'p>>, SmeltError> {
        let storage = self.field_storage_type(class_ty, field)?;
        subject.steps.push(SubjectStep::Field(field, storage));
        let present = match self.ctx.krate.types.get(storage) {
            Some(&Type::Optional(present, _)) if storage != field_ty => present,
            _ => return Ok(None),
        };
        let test = PatternTest::Present(subject.clone());
        subject.steps.push(SubjectStep::Cast(present));
        if present != field_ty {
            subject.steps.push(SubjectStep::TupleItem(0, field_ty));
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
                // The optional that a test found to be there.
                SubjectStep::Cast(target) if matches!(self.ctx.krate.types.get(Self::expr_ty(body, read)), Some(&Type::Optional(present, _)) if present == target) => {
                    body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value: read }, ty: target, span })
                }
                SubjectStep::Cast(target) => {
                    self.read_as_class(read, target, span, body)
                }
                SubjectStep::DynamicRead(target) => {
                    body.push_expr(HirExpr { kind: ExprKind::PyValueRead { value: read, target, can_fail: true }, ty: target, span })
                }
                SubjectStep::TupleItem(index, ty) => body.push_expr(HirExpr { kind: ExprKind::TupleIndex { tuple: read, index }, ty, span }),
                SubjectStep::ListItem(place, ty) => {
                    let index = self.whole_number(place, span, body);
                    body.push_expr(HirExpr { kind: ExprKind::PythonListRead { list: read, index }, ty, span })
                }
                SubjectStep::TuplePart(from, to, ty) => self.tuple_part(read, from..to, ty, body),
                SubjectStep::ListPart(first, last, ty) => {
                    let start = (first > 0).then(|| self.whole_number(first, span, body));
                    let end = (last > 0).then(|| self.whole_number(last.saturating_neg(), span, body));
                    body.push_expr(HirExpr { kind: ExprKind::ListSlice { list: read, start, end }, ty, span })
                }
                SubjectStep::Listed(_) if self.any_length_item(Self::expr_ty(body, read)).is_some() => self.items_view(read, None, body),
                SubjectStep::Listed(_) => self.iterable_as_list(read, body),
                SubjectStep::Field(field, ty) => {
                    body.push_expr(HirExpr { kind: ExprKind::Field { receiver: read, field }, ty, span })
                }
                SubjectStep::Asked(field, _) => {
                    let name = self.ctx.krate.symbols.get(field).unwrap_or_default().to_owned();
                    self.untyped_read(read, &name, span, body)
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
    /// The attribute of a value of no static type, which has none either: the
    /// given `Any`.
    Asked(Symbol, TypeId),
    /// The item, of the given type, at a place of the tuple the value is.
    TupleItem(usize, TypeId),
    /// The item, of the given type, at a place of the list the value is, which
    /// counts from the end when it is negative.
    ListItem(i64, TypeId),
    /// The items of the tuple the value is from one place to another, as a list of
    /// the given type.
    TuplePart(usize, usize, TypeId),
    /// The items of the list the value is, of the given type, without as many of the
    /// first and of the last.
    ListPart(i64, i64, TypeId),
    /// The list, of the given type, of the items of the sequence the value is.
    Listed(TypeId),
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
            Some(
                SubjectStep::Cast(ty)
                | SubjectStep::DynamicRead(ty)
                | SubjectStep::Field(_, ty)
                | SubjectStep::Asked(_, ty)
                | SubjectStep::TupleItem(_, ty)
                | SubjectStep::ListItem(_, ty)
                | SubjectStep::TuplePart(_, _, ty)
                | SubjectStep::ListPart(_, _, ty)
                | SubjectStep::Listed(ty),
            ) => *ty,
            None => self.local_ty,
        }
    }

    /// The value one `step` on from this one.
    fn at(&self, step: SubjectStep) -> Self {
        let mut on = self.clone();
        on.steps.push(step);
        on
    }
}

/// One question a pattern asks of a value (`ModuleBuilder::pattern_test`).
#[derive(Debug, Clone)]
enum PatternTest<'p> {
    /// It equals the value of the expression.
    Equals(PatternSubject, &'p Expr),
    /// It is `None`, `True` or `False`.
    Is(PatternSubject, Singleton),
    /// It is an instance of one of the classes.
    Instance(PatternSubject, Vec<PyInstanceTarget>),
    /// It is not `None`.
    Present(PatternSubject),
    /// It is of the given member of its union.
    Member(PatternSubject, TypeId),
    /// How many items it has compares so with the number.
    Length(PatternSubject, BinOp, i64),
    /// It passes every test of one of the lists.
    Any(Vec<Vec<Self>>),
}

/// One way a pattern can match (`ModuleBuilder::compile_pattern`).
#[derive(Debug, Clone, Default)]
struct CompiledPattern<'p> {
    /// What it asks, in order. With no test the pattern always matches.
    tests: Vec<PatternTest<'p>>,
    /// The names it binds, each with its span and the value it captures.
    captures: Vec<(String, Span, PatternSubject)>,
    /// What it matches, read at the type that the pattern proves it to be of.
    matched: Option<PatternSubject>,
}

impl<'p> CompiledPattern<'p> {
    /// The way that asks `test` and binds nothing.
    fn of(test: PatternTest<'p>) -> Self {
        Self { tests: vec![test], ..Self::default() }
    }

    /// The ways to match what this one does and then what `next` do.
    fn then(&self, next: &[Self]) -> Vec<Self> {
        let both = |inner: &Self| Self {
            tests: self.tests.iter().chain(&inner.tests).cloned().collect(),
            captures: self.captures.iter().chain(&inner.captures).cloned().collect(),
            matched: self.matched.clone(),
        };
        next.iter().map(both).collect()
    }

    /// The ways `inner` to match the value this one tests, once it passed: what they
    /// match is what the whole does.
    fn around(&self, inner: &[Self]) -> Vec<Self> {
        let mut all = self.then(inner);
        for (way, within) in all.iter_mut().zip(inner) {
            way.matched.clone_from(&within.matched);
        }
        all
    }

    /// The ways to match what `ways` do and then what `next` do.
    fn all_then(ways: &[Self], next: &[Self]) -> Vec<Self> {
        ways.iter().flat_map(|way| way.then(next)).collect()
    }
}
