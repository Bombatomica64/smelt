// `isinstance`, `is None`, and the flow narrowing they prove.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// `isinstance(x, T)` is answered from `x`'s static type wherever that decides
// it (`isinstance(3, str)` is `False`), and at run time only for a value of a
// concrete union or an optional, by testing which member it holds
// (`ExprKind::UnionArmTest`). Inside a branch the test proves, a read of `x`
// is the narrowed member: `if isinstance(x, int): x + 1` on an `x: int | str`
// reads the `int` arm. A branch that always leaves (`return`, `raise`,
// `continue`, `break`) proves the other side for the rest of the block.
//
// A fact names a local, so it is only ever recorded for a local bound exactly
// once in its function (a parameter never reassigned, or a single
// assignment): no later store can make a narrowed read stale. Facts are
// scoped to the block that proved them; a closure made there keeps those no
// later store can change (`captured_narrowings`).
//
// A value of a type parameter or of `Any` is tested when it runs. Its local
// keeps its own type, and only the reads that need the tested type take it
// (`NarrowKey::Tested`). The test also proves an optional of one present
// (`seen.append(v)` on a `v: T | None` appends a `T`). Both facts may name a
// local stored more than once: a store drops them (`forget_stored`).
//
// An `is None` test on a field read through such a local (`self.tree is None`)
// narrows that field the same way, unless the function stores to the field
// through that name anywhere (`assigned_attribute_paths`): the read is the
// field at its optional's payload, as `ty` narrows a member access. As in
// `ty`, a call between the test and the read is assumed not to reset the
// field; if one does, the payload read fails at run time where CPython's
// attribute access on `None` would raise.

/// What a narrowing fact is about: a local, or one field read through a
/// local (`self.tree`), the way `ty` narrows a member access.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum NarrowKey {
    /// The local itself.
    Local(smelt_hir::LocalId),
    /// The field `Symbol` of the value the local holds.
    Field(smelt_hir::LocalId, Symbol),
    /// The local itself, where its own type is a type parameter or `Any` and
    /// the fact is the type `isinstance` found in it. A read keeps the local's
    /// own type (`return x` is still a `T`, and `True` still prints as `True`
    /// where `isinstance(x, int)` holds) and becomes the tested type only
    /// where that type is needed: see `ModuleBuilder::tested_read`.
    Tested(smelt_hir::LocalId),
}

/// What an `isinstance` test proves about one local in each branch.
#[derive(Debug, Default)]
struct NarrowingFacts {
    /// Facts holding where the test is true.
    then_facts: Vec<(NarrowKey, TypeId)>,
    /// Facts holding where the test is false.
    else_facts: Vec<(NarrowKey, TypeId)>,
}

/// Whether a static type is an instance of a target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InstanceAnswer {
    /// Every value of the type is one.
    Always,
    /// No value of the type is one.
    Never,
    /// A value of a class whose subclass is the target: only its runtime
    /// class decides.
    Subclass(Symbol),
}

/// What an instance test answers (`ModuleBuilder::instance_test`).
enum InstanceTest {
    /// The static type decides: every value of it is an instance.
    Always,
    /// The static type decides: no value of it is an instance.
    Never,
    /// The run-time test.
    Dynamic(smelt_hir::ExprId),
}

impl ModuleBuilder<'_> {
    /// The names `func`'s body binds exactly once, counting its parameters as
    /// bindings: the locals an `isinstance` narrowing may name. Every store
    /// form counts (assignment, augmented assignment, `for`/`with`/walrus
    /// targets, `del`, `except ... as`, imports, nested `def`/`class`, match
    /// captures), including those inside nested functions, so a `nonlocal`
    /// rebinding is never missed; a `global` or `nonlocal` name never
    /// qualifies.
    fn single_binding_names(params: &[&str], stmts: &[Stmt]) -> HashSet<String> {
        let (mut counts, declared) = Self::name_stores(stmts);
        for param in params {
            let count = counts.entry(param).or_default();
            *count = count.saturating_add(1);
        }
        counts
            .into_iter()
            .filter(|(name, count)| *count == 1 && !declared.contains(name))
            .map(|(name, _)| name.to_owned())
            .collect()
    }

    /// How many times `stmts` store each name, and the names they declare
    /// `global` or `nonlocal`.
    fn name_stores(stmts: &[Stmt]) -> (HashMap<&str, usize>, HashSet<&str>) {
        /// Counts every store of a name.
        #[derive(Default)]
        struct Stores<'a> {
            /// Stores per name.
            counts: HashMap<&'a str, usize>,
            /// Names declared `global` or `nonlocal`.
            declared: HashSet<&'a str>,
        }
        impl<'a> Stores<'a> {
            /// Count one store of `name`.
            fn store(&mut self, name: &'a str) {
                let count = self.counts.entry(name).or_default();
                *count = count.saturating_add(1);
            }
        }
        impl<'a> ruff_python_ast::visitor::Visitor<'a> for Stores<'a> {
            fn visit_stmt(&mut self, stmt: &'a Stmt) {
                match stmt {
                    Stmt::Global(global) => self.declared.extend(global.names.iter().map(|name| name.as_str())),
                    Stmt::Nonlocal(nonlocal) => self.declared.extend(nonlocal.names.iter().map(|name| name.as_str())),
                    Stmt::FunctionDef(function) => self.store(function.name.as_str()),
                    Stmt::ClassDef(class) => self.store(class.name.as_str()),
                    Stmt::Import(import) => {
                        for alias in &import.names {
                            let bound = alias.asname.as_ref().unwrap_or(&alias.name);
                            self.store(bound.as_str().split('.').next().unwrap_or_default());
                        }
                    }
                    Stmt::ImportFrom(import) => {
                        for alias in &import.names {
                            self.store(alias.asname.as_ref().unwrap_or(&alias.name).as_str());
                        }
                    }
                    Stmt::Try(try_stmt) => {
                        for handler in &try_stmt.handlers {
                            let ExceptHandler::ExceptHandler(except) = handler;
                            if let Some(name) = &except.name {
                                self.store(name.as_str());
                            }
                        }
                    }
                    _ => {}
                }
                ruff_python_ast::visitor::walk_stmt(self, stmt);
            }

            fn visit_expr(&mut self, expr: &'a Expr) {
                if let Expr::Name(name) = expr
                    && !matches!(name.ctx, ruff_python_ast::ExprContext::Load)
                {
                    self.store(name.id.as_str());
                }
                ruff_python_ast::visitor::walk_expr(self, expr);
            }

            fn visit_pattern(&mut self, pattern: &'a ruff_python_ast::Pattern) {
                match pattern {
                    ruff_python_ast::Pattern::MatchAs(capture) => {
                        if let Some(name) = &capture.name {
                            self.store(name.as_str());
                        }
                    }
                    ruff_python_ast::Pattern::MatchStar(star) => {
                        if let Some(name) = &star.name {
                            self.store(name.as_str());
                        }
                    }
                    ruff_python_ast::Pattern::MatchMapping(mapping) => {
                        if let Some(rest) = &mapping.rest {
                            self.store(rest.as_str());
                        }
                    }
                    _ => {}
                }
                ruff_python_ast::visitor::walk_pattern(self, pattern);
            }
        }
        let mut stores = Stores::default();
        for stmt in stmts {
            ruff_python_ast::visitor::Visitor::visit_stmt(&mut stores, stmt);
        }
        (stores.counts, stores.declared)
    }

    /// Drops what a test proved about each local `stmts` store to: the new
    /// value was not tested.
    fn forget_stored(&mut self, stmts: &[Stmt]) {
        if self.scope.narrowed.is_empty() {
            return;
        }
        let (stored, _) = Self::name_stores(stmts);
        let locals = &self.scope.locals;
        self.scope.narrowed.retain(|key, _| match key {
            NarrowKey::Tested(local) | NarrowKey::Local(local) => !stored.keys().any(|name| locals.get(*name) == Some(local)),
            NarrowKey::Field(..) => true,
        });
    }

    /// What the `if` clauses of a comprehension prove where its item is built.
    fn comprehension_facts<'g>(&mut self, clauses: impl IntoIterator<Item = &'g ruff_python_ast::Comprehension>, body: &Body) -> Vec<(NarrowKey, TypeId)> {
        let conditions = clauses.into_iter().flat_map(|clause| &clause.ifs);
        conditions.flat_map(|condition| self.narrowing_facts(condition, body).then_facts).collect()
    }

    /// The names a comprehension's own targets bind, each once per item.
    fn comprehension_targets(clauses: &[ruff_python_ast::Comprehension]) -> Vec<String> {
        use ruff_python_ast::visitor::Visitor as _;
        let mut bound = NamesRead::default();
        for clause in clauses {
            bound.visit_expr(&clause.target);
        }
        bound.names.iter().map(|name| (*name).to_owned()).collect()
    }

    /// Lower `isinstance(value, T)` (`T` a builtin type, a class, or a tuple
    /// of them) to a `bool`; see the file header.
    fn isinstance_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
        span: Span,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let ([value_ast, target_ast], []) = (call.arguments.args.as_ref(), call.arguments.keywords.as_ref()) else {
            return Err(SmeltError::unsupported(span, "isinstance() takes a value and a type"));
        };
        let targets = self.instance_targets(target_ast, span)?;
        let value = self.expression(value_ast, body)?;
        let bool_ty = self.intern_type(Type::Bool);
        match self.instance_test(value, &targets, span, body)? {
            InstanceTest::Dynamic(test) => Ok(test),
            decided @ (InstanceTest::Always | InstanceTest::Never) => {
                let constant = matches!(decided, InstanceTest::Always);
                // The static type decides; the operand is still evaluated first.
                let block = body.push_block(span);
                body.push_stmt_to_block(block, HirStmt::Expr(value));
                let literal = body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::Bool(constant)), ty: bool_ty, span });
                let block_idx = usize::try_from(block.0).map_err(|error| SmeltError::unsupported(span, error.to_string()))?;
                body.blocks[block_idx].tail = Some(literal);
                Ok(body.push_expr(HirExpr { kind: ExprKind::Block(block), ty: bool_ty, span }))
            }
        }
    }

    /// Whether `value` is an instance of one of `targets`: a constant when its
    /// static type decides, else the run-time test (`InstanceOf` for a class
    /// value that may be a subclass instance, `UnionArmTest` for a union).
    /// `value` is consumed by a dynamic test and not used by a constant one.
    fn instance_test(
        &mut self,
        value: smelt_hir::ExprId,
        targets: &[PyInstanceTarget],
        span: Span,
        body: &mut Body,
    ) -> Result<InstanceTest, SmeltError> {
        let value_ty = Self::expr_ty(body, value);
        let bool_ty = self.intern_type(Type::Bool);
        let members = self.flattened_members(value_ty);
        // A type parameter's class is the one its type argument has where the
        // function is instantiated, so the test is a method of that type.
        let member_decides = members.iter().any(|&member| self.instance_answer(member, targets) == InstanceAnswer::Always);
        if !member_decides && members.iter().any(|&member| matches!(self.ctx.krate.types.get(member), Some(Type::TypeParam { .. }))) {
            let kind = ExprKind::PyValueInstance { value, targets: targets.to_vec() };
            return Ok(InstanceTest::Dynamic(body.push_expr(HirExpr { kind, ty: bool_ty, span })));
        }
        // An `int` slot may hold a `bool`, which only running tells.
        if !member_decides && targets.contains(&PyInstanceTarget::Bool) && matches!(self.ctx.krate.types.get(value_ty), Some(Type::PyInt)) {
            let kind = ExprKind::PyValueInstance { value, targets: targets.to_vec() };
            return Ok(InstanceTest::Dynamic(body.push_expr(HirExpr { kind, ty: bool_ty, span })));
        }
        // A value of no static type knows its class only when it runs.
        if members.iter().any(|&member| self.is_python_value(member)) {
            let dynamic_ty = self.intern_type(Type::PyValue);
            let dynamic = self.at_dynamic_slot(value, dynamic_ty, body)?;
            let kind = ExprKind::PyValueInstance { value: dynamic, targets: targets.to_vec() };
            return Ok(InstanceTest::Dynamic(body.push_expr(HirExpr { kind, ty: bool_ty, span })));
        }
        self.record_unlowered_ancestry(&members, targets);
        let mut passing = Vec::new();
        let mut may_be_below = false;
        for &member in &members {
            match self.instance_answer(member, targets) {
                InstanceAnswer::Always => passing.push(member),
                InstanceAnswer::Never => {}
                InstanceAnswer::Subclass(_) => may_be_below = true,
            }
        }
        if may_be_below {
            // A class value whose runtime class may be below its static one.
            return self.runtime_class_test(value, targets, span, body).map(InstanceTest::Dynamic);
        }
        if passing.len() == members.len() {
            return Ok(InstanceTest::Always);
        }
        if passing.is_empty() {
            return Ok(InstanceTest::Never);
        }
        // A union with a `None` member is erased today (no concrete enum
        // holds it), so no member test can be typed on it.
        let none_member = matches!(self.ctx.krate.types.get(value_ty), Some(Type::Union(items))
            if items.iter().any(|item| matches!(self.ctx.krate.types.get(*item), Some(Type::None(_)))));
        if none_member {
            return Err(SmeltError::unsupported(
                span,
                "isinstance() on a union with a `None` member is not supported (such a union is erased)",
            ));
        }
        Ok(InstanceTest::Dynamic(body.push_expr(HirExpr {
            kind: ExprKind::UnionArmTest { value, arms: passing },
            ty: bool_ty,
            span,
        })))
    }

    /// Whether `value`, an instance of a class or of one below it, or a union
    /// with one, is an instance of a class in `targets`.
    fn runtime_class_test(&mut self, value: smelt_hir::ExprId, targets: &[PyInstanceTarget], span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let bool_ty = self.intern_type(Type::Bool);
        let value_ty = Self::expr_ty(body, value);
        if matches!(self.ctx.krate.types.get(value_ty), Some(Type::Union(_))) {
            return self.union_member_dispatch(value, span, body, |this, member, inner| match this.instance_test(member, targets, span, inner)? {
                InstanceTest::Dynamic(test) => Ok(test),
                decided => Ok(inner.push_expr(HirExpr { kind: ExprKind::Literal(Literal::Bool(matches!(decided, InstanceTest::Always))), ty: bool_ty, span })),
            });
        }
        let classes: Vec<Symbol> = targets
            .iter()
            .filter_map(|target| match self.instance_answer(value_ty, &[*target]) {
                InstanceAnswer::Subclass(class) => Some(class),
                InstanceAnswer::Always | InstanceAnswer::Never => None,
            })
            .collect();
        if let [class] = classes.as_slice() {
            return Ok(body.push_expr(HirExpr { kind: ExprKind::InstanceOf { value, class: *class, rebound: false }, ty: bool_ty, span }));
        }
        let block = body.push_block(span);
        let local = self.bind_temporary(value, span, body, block);
        let mut answer: Option<smelt_hir::ExprId> = None;
        for class in classes {
            let read = body.push_expr(HirExpr { kind: ExprKind::Local(local), ty: value_ty, span });
            let test = body.push_expr(HirExpr { kind: ExprKind::InstanceOf { value: read, class, rebound: false }, ty: bool_ty, span });
            answer = Some(answer.map_or(test, |previous| self.short_circuit(BinOp::Or, previous, test, span, body)));
        }
        let told = answer.ok_or_else(|| SmeltError::unsupported(span, "internal: a class test with no class"))?;
        Self::block_result(Some(block), told, body)
    }

    /// The types `isinstance`'s second argument names.
    fn instance_targets(&mut self, target: &Expr, span: Span) -> Result<Vec<PyInstanceTarget>, SmeltError> {
        if let Expr::Tuple(tuple) = target {
            let mut targets = Vec::new();
            for item in &tuple.elts {
                targets.extend(self.instance_targets(item, span)?);
            }
            return Ok(targets);
        }
        let Expr::Name(name) = target else {
            return Err(SmeltError::unsupported(span, "isinstance() needs a type name or a tuple of them"));
        };
        let spelled = name.id.as_str();
        let builtin_target = match spelled {
            "int" => Some(PyInstanceTarget::Int),
            "float" => Some(PyInstanceTarget::Float),
            "str" => Some(PyInstanceTarget::Str),
            "bool" => Some(PyInstanceTarget::Bool),
            "list" => Some(PyInstanceTarget::List),
            "dict" => Some(PyInstanceTarget::Dict),
            "set" => Some(PyInstanceTarget::Set),
            "tuple" => Some(PyInstanceTarget::Tuple),
            _ => None,
        };
        if let Some(builtin) = builtin_target
            && !self.program_binds_name(spelled)
        {
            return Ok(vec![builtin]);
        }
        if let Some(&item) = self.items.get(spelled)
            && let Item::Class(class) = self.item_ref(item)
        {
            return Ok(vec![PyInstanceTarget::Class(class.name)]);
        }
        // A class of this module not lowered yet: a function body reaches a
        // class the module defines further down (pass 1 lowers declarations
        // in source order). Python resolves the name when the call runs, by
        // which time the class exists; its symbol is the one the class's own
        // lowering interns.
        if !self.program_binds_name(spelled)
            && self.module_class_bases.iter().any(|(class, _)| class == spelled)
        {
            return Ok(vec![PyInstanceTarget::Class(self.intern_name(spelled))]);
        }
        Err(SmeltError::unsupported(span, format!("isinstance() of `{spelled}` is not supported")))
    }

    /// The member types a value of `ty` may hold: a union's members, an
    /// optional's `None` and its payload's members, else `ty` itself.
    fn flattened_members(&mut self, ty: TypeId) -> Vec<TypeId> {
        match self.ctx.krate.types.get(ty).cloned() {
            Some(Type::Union(members)) => members,
            Some(Type::Optional(inner, _)) => {
                let mut members = self.flattened_members(inner);
                members.push(self.intern_type(Type::UNDEFINED));
                members
            }
            _ => vec![ty],
        }
    }

    /// Whether every value of `member` is an instance of one of `targets`.
    fn instance_answer(&self, member: TypeId, targets: &[PyInstanceTarget]) -> InstanceAnswer {
        let mut answer = InstanceAnswer::Never;
        for target in targets {
            let one = match (self.ctx.krate.types.get(member), *target) {
                (Some(Type::PyInt | Type::Bool), PyInstanceTarget::Int)
                | (Some(Type::Float), PyInstanceTarget::Float)
                | (Some(Type::PyStr), PyInstanceTarget::Str)
                | (Some(Type::Bool), PyInstanceTarget::Bool)
                | (Some(Type::List(_)), PyInstanceTarget::List)
                | (Some(Type::Dict(..)), PyInstanceTarget::Dict)
                | (Some(Type::Set(_)), PyInstanceTarget::Set)
                | (Some(Type::Tuple(_)), PyInstanceTarget::Tuple) => InstanceAnswer::Always,
                (Some(&Type::Class { name, .. }), PyInstanceTarget::Class(class)) => {
                    if self.class_extends(name, class) {
                        InstanceAnswer::Always
                    } else if self.class_extends(class, name) || self.classes_share_descendant(name, class) {
                        // A subclass of the tested class, or (with several
                        // bases) a class deriving from both: the object may be
                        // one, so the test checks its runtime class.
                        InstanceAnswer::Subclass(class)
                    } else {
                        InstanceAnswer::Never
                    }
                }
                _ => InstanceAnswer::Never,
            };
            match one {
                InstanceAnswer::Always => return InstanceAnswer::Always,
                InstanceAnswer::Subclass(_) => answer = one,
                InstanceAnswer::Never => {}
            }
        }
        answer
    }

    /// Whether class `sub` is `sup` or inherits from it, through any of its
    /// bases.
    fn class_extends(&self, sub: Symbol, sup: Symbol) -> bool {
        let mut pending = vec![sub];
        let mut seen = HashSet::new();
        while let Some(class) = pending.pop() {
            if class == sup {
                return true;
            }
            if seen.insert(class) {
                pending.extend(self.class_bases(class));
            }
        }
        false
    }

    /// Whether some class of the program derives from both `left` and
    /// `right` (only possible with multiple inheritance).
    fn classes_share_descendant(&self, left: Symbol, right: Symbol) -> bool {
        let lowered = self.ctx.krate.items.iter().filter_map(|item| match item {
            Item::Class(class) => Some(class.name),
            _ => None,
        });
        let unlowered = self.unlowered_class_bases.keys().copied();
        lowered
            .chain(unlowered)
            .any(|candidate| self.class_extends(candidate, left) && self.class_extends(candidate, right))
    }

    /// The program bases of class `class`: the lowered class's, else the
    /// ones `record_unlowered_ancestry` read from the definition of a class
    /// of this module not lowered yet.
    fn class_bases(&self, class: Symbol) -> Vec<Symbol> {
        self.ctx
            .krate
            .items
            .iter()
            .find_map(|item| match item {
                Item::Class(candidate) if candidate.name == class => Some(candidate.program_bases()),
                _ => None,
            })
            .unwrap_or_else(|| self.unlowered_class_bases.get(&class).cloned().unwrap_or_default())
    }

    /// Record the ancestry of every class `isinstance` compares (each member
    /// of the tested value's type and each target) that this module defines
    /// further down: pass 1 lowers declarations in source order, so a function
    /// body may test against a class whose HIR item does not exist yet. Its
    /// bases that are classes of this module are read from the definition.
    fn record_unlowered_ancestry(&mut self, members: &[TypeId], targets: &[PyInstanceTarget]) {
        let mut pending: Vec<Symbol> = targets
            .iter()
            .filter_map(|target| match target {
                PyInstanceTarget::Class(class) => Some(*class),
                _ => None,
            })
            .collect();
        pending.extend(members.iter().filter_map(|member| match self.ctx.krate.types.get(*member) {
            Some(&Type::Class { name, .. }) => Some(name),
            _ => None,
        }));
        let mut steps = 0_usize;
        while let Some(class) = pending.pop() {
            steps = steps.saturating_add(1);
            if steps > self.module_class_bases.len().saturating_add(targets.len()).saturating_add(members.len()) {
                return;
            }
            let lowered = self.ctx.krate.items.iter().any(|item| matches!(item, Item::Class(candidate) if candidate.name == class));
            if lowered || self.unlowered_class_bases.contains_key(&class) {
                continue;
            }
            let Some(name) = self.ctx.krate.symbols.get(class).map(str::to_owned) else {
                continue;
            };
            let Some((_, bases)) = self.module_class_bases.iter().find(|(candidate, _)| *candidate == name).cloned() else {
                continue;
            };
            let program_base_names: Vec<String> = bases
                .into_iter()
                .filter(|candidate_base| self.module_class_bases.iter().any(|(candidate, _)| candidate == candidate_base))
                .collect();
            let program_bases: Vec<Symbol> =
                program_base_names.iter().map(|base| self.intern_name(base)).collect();
            if program_bases.is_empty() {
                continue;
            }
            pending.extend(program_bases.iter().copied());
            self.unlowered_class_bases.insert(class, program_bases);
        }
    }

    /// What `test`, an `if` condition, proves about single-binding locals.
    fn narrowing_facts(&mut self, test: &Expr, body: &Body) -> NarrowingFacts {
        match test {
            Expr::UnaryOp(unary) if unary.op == ruff_python_ast::UnaryOp::Not => {
                let inner = self.narrowing_facts(&unary.operand, body);
                NarrowingFacts { then_facts: inner.else_facts, else_facts: inner.then_facts }
            }
            Expr::BoolOp(bool_op) if bool_op.op == BoolOp::And => {
                let mut facts = NarrowingFacts::default();
                for value in &bool_op.values {
                    facts.then_facts.extend(self.narrowing_facts(value, body).then_facts);
                }
                facts
            }
            Expr::Call(call) => self.isinstance_facts(call, body).unwrap_or_default(),
            Expr::Compare(compare) => self.none_test_facts(compare, body).or_else(|| self.class_comparison_facts(compare, body)).unwrap_or_default(),
            // `None` is falsy, so a truthy value is present. A falsy one may be
            // either `None` or an empty payload, which proves nothing.
            Expr::Name(_) | Expr::Attribute(_) => {
                NarrowingFacts { then_facts: self.present_facts(test, body).unwrap_or_default(), else_facts: Vec::new() }
            }
            _ => NarrowingFacts::default(),
        }
    }

    /// The facts of `name is None` / `name is not None` (either operand
    /// order) on a single-binding local of an optional type: where the local
    /// is not `None` it holds the optional's payload. The `None` side records
    /// nothing, since a read there has no payload to project.
    fn none_test_facts(&mut self, compare: &ruff_python_ast::ExprCompare, body: &Body) -> Option<NarrowingFacts> {
        let ([op], [right]) = (compare.ops.as_ref(), compare.comparators()) else {
            return None;
        };
        let ((tested, Expr::NoneLiteral(_)) | (Expr::NoneLiteral(_), tested)) = (compare.first_operand(), right) else {
            return None;
        };
        let present = self.present_facts(tested, body)?;
        match op {
            CmpOp::Is => Some(NarrowingFacts { then_facts: Vec::new(), else_facts: present }),
            CmpOp::IsNot => Some(NarrowingFacts { then_facts: present, else_facts: Vec::new() }),
            _ => None,
        }
    }

    /// The fact that `tested`, a single-binding local or a field of one, of an
    /// optional type, is present: it holds the optional's payload.
    fn present_facts(&mut self, tested: &Expr, body: &Body) -> Option<Vec<(NarrowKey, TypeId)>> {
        let (key, tested_ty) = match tested {
            Expr::Name(name) => {
                if !self.scope.single_binding.contains(name.id.as_str()) {
                    return None;
                }
                let local = *self.scope.locals.get(name.id.as_str())?;
                (NarrowKey::Local(local), Self::local_ty(body, local))
            }
            Expr::Attribute(attr) => {
                let Expr::Name(name) = attr.value.as_ref() else {
                    return None;
                };
                if !self.scope.single_binding.contains(name.id.as_str())
                    || self.scope.assigned_attributes.contains(&(name.id.to_string(), attr.attr.to_string()))
                {
                    return None;
                }
                let local = *self.scope.locals.get(name.id.as_str())?;
                let field = self.intern_name(attr.attr.as_str());
                let receiver_ty = self.readable_narrowing(local, body).unwrap_or_else(|| Self::local_ty(body, local));
                (NarrowKey::Field(local, field), self.field_type(receiver_ty, field).ok()?)
            }
            _ => return None,
        };
        let &Type::Optional(inner, _) = self.ctx.krate.types.get(tested_ty)? else {
            return None;
        };
        Some(vec![(key, inner)])
    }

    /// The facts of `isinstance(name, T)` on a single-binding local of a
    /// union or optional type.
    fn isinstance_facts(&mut self, call: &ruff_python_ast::ExprCall, body: &Body) -> Option<NarrowingFacts> {
        let Expr::Name(callee) = call.func.as_ref() else {
            return None;
        };
        if callee.id.as_str() != "isinstance" || self.program_binds_name("isinstance") {
            return None;
        }
        let ([Expr::Name(name), target_ast], []) = (call.arguments.args.as_ref(), call.arguments.keywords.as_ref()) else {
            return None;
        };
        let local = *self.scope.locals.get(name.id.as_str())?;
        let base_ty = Self::local_ty(body, local);
        // This fact may name a local stored more than once: a store drops it
        // (`forget_stored`).
        if self.tests_at_run_time(base_ty) {
            let targets = self.instance_targets(target_ast, self.span(call.range())).ok()?;
            let mut then_facts = Vec::new();
            // No target has `None` as an instance, so an optional is present.
            if let Some(&Type::Optional(present, _)) = self.ctx.krate.types.get(base_ty) {
                then_facts.push((NarrowKey::Local(local), present));
            }
            if let [target] = targets.as_slice()
                && let Some(tested) = self.tested_type(*target)
            {
                then_facts.push((NarrowKey::Tested(local), tested));
            }
            return Some(NarrowingFacts { then_facts, else_facts: Vec::new() });
        }
        if !self.scope.single_binding.contains(name.id.as_str()) {
            return None;
        }
        // A value of a class whose subclass the test names is that subclass
        // where the test holds (`isinstance(shape, Box)` on a `shape: Shape`):
        // a read there is the checked downcast, so the value can flow where a
        // `Box` is expected, as `ty` narrows it.
        if let Some(Type::Class { .. }) = self.ctx.krate.types.get(base_ty) {
            let targets = self.instance_targets(target_ast, self.span(call.range())).ok()?;
            self.record_unlowered_ancestry(&[base_ty], &targets);
            let InstanceAnswer::Subclass(class) = self.instance_answer(base_ty, &targets) else {
                return None;
            };
            if targets.len() != 1 {
                return None;
            }
            let narrowed = self.leaf_type(base_ty, class, self.span(call.range()));
            return Some(NarrowingFacts { then_facts: vec![(NarrowKey::Local(local), narrowed)], else_facts: Vec::new() });
        }
        match self.ctx.krate.types.get(base_ty) {
            Some(Type::Optional(..)) => {}
            Some(Type::Union(items))
                if !items.iter().any(|item| matches!(self.ctx.krate.types.get(*item), Some(Type::None(_)))) => {}
            _ => return None,
        }
        let targets = self.instance_targets(target_ast, self.span(call.range())).ok()?;
        // An earlier test may already have ruled members out (`elif`).
        let known_ty = self.scope.narrowed.get(&NarrowKey::Local(local)).copied().unwrap_or(base_ty);
        let members = self.flattened_members(known_ty);
        self.record_unlowered_ancestry(&members, &targets);
        let (passing, failing): (Vec<TypeId>, Vec<TypeId>) =
            members.into_iter().partition(|&member| self.instance_answer(member, &targets) == InstanceAnswer::Always);
        let mut facts = NarrowingFacts::default();
        if let Some(ty) = self.narrowed_member_type(base_ty, &passing) {
            facts.then_facts.push((NarrowKey::Local(local), ty));
        }
        if let Some(ty) = self.narrowed_member_type(base_ty, &failing) {
            facts.else_facts.push((NarrowKey::Local(local), ty));
        }
        Some(facts)
    }

    /// Whether only running tells what class a value of type `ty` is of: a type
    /// parameter, `Any`, or an optional of one.
    fn tests_at_run_time(&self, ty: TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::TypeParam { .. } | Type::PyValue) => true,
            Some(Type::Optional(inner, _)) => self.tests_at_run_time(*inner),
            _ => false,
        }
    }

    /// The type of a value `isinstance` found to be a `target`; `None` for a
    /// container or a generic class, whose items the test says nothing about.
    fn tested_type(&mut self, target: PyInstanceTarget) -> Option<TypeId> {
        let ty = match target {
            PyInstanceTarget::Int => Type::PyInt,
            PyInstanceTarget::Float => Type::Float,
            PyInstanceTarget::Str => Type::PyStr,
            PyInstanceTarget::Bool => Type::Bool,
            PyInstanceTarget::Class(class) => {
                let generic = self.ctx.krate.items.iter().any(
                    |item| matches!(item, Item::Class(found) if found.name == class && !found.type_params.is_empty()),
                );
                if generic {
                    return None;
                }
                Type::Class { name: class, args: Vec::new() }
            }
            PyInstanceTarget::List | PyInstanceTarget::Dict | PyInstanceTarget::Set | PyInstanceTarget::Tuple => return None,
        };
        Some(self.intern_type(ty))
    }

    /// `value`, a read of a local, at the type an enclosing `isinstance` found
    /// in it (`NarrowKey::Tested`); any other value as it is.
    fn tested_read(&self, value: smelt_hir::ExprId, body: &mut Body) -> smelt_hir::ExprId {
        let index = usize::try_from(value.0).unwrap_or(usize::MAX);
        let Some(&HirExpr { kind: ExprKind::Local(local), span, .. }) = body.exprs.get(index) else {
            return value;
        };
        let Some(&target) = self.scope.narrowed.get(&NarrowKey::Tested(local)) else {
            return value;
        };
        body.push_expr(HirExpr { kind: ExprKind::PyValueRead { value, target }, ty: target, span })
    }

    /// `value` for a slot of type `slot`: a slot that takes any value takes it
    /// as it is, and one of a type takes it at the tested type.
    fn tested_read_for(&self, value: smelt_hir::ExprId, slot: TypeId, body: &mut Body) -> smelt_hir::ExprId {
        if self.tests_at_run_time(slot) { value } else { self.tested_read(value, body) }
    }

    /// Notes `operand` as read at the type an operator needs, when it is a
    /// name or a conditional that answers one.
    fn note_operand(&mut self, operand: &Expr) {
        match operand {
            Expr::Name(name) => {
                self.operand_names.insert(name.range);
            }
            Expr::If(conditional) => {
                self.note_operand(&conditional.body);
                self.note_operand(&conditional.orelse);
            }
            _ => {}
        }
    }

    /// Notes the names `expr` reads at the type an operator, a member access
    /// or a one-type builtin needs (`ModuleBuilder::operand_names`).
    fn note_operand_names(&mut self, expr: &Expr) {
        let operands: Vec<&Expr> = match expr {
            Expr::BinOp(binary) => vec![&binary.left, &binary.right],
            Expr::UnaryOp(unary) if unary.op != ruff_python_ast::UnaryOp::Not => vec![&unary.operand],
            Expr::Compare(compare) => compare
                .operands
                .windows(2)
                .zip(&compare.ops)
                .filter(|(_, op)| !matches!(op, CmpOp::Is | CmpOp::IsNot | CmpOp::In | CmpOp::NotIn))
                .flat_map(|(pair, _)| pair)
                .collect(),
            Expr::Attribute(attribute) => vec![&attribute.value],
            Expr::Call(call) => match call.func.as_ref() {
                Expr::Attribute(attribute) => vec![&attribute.value],
                Expr::Name(name)
                    if matches!(
                        name.id.as_str(),
                        "len" | "abs" | "round" | "int" | "float" | "chr" | "ord" | "hex" | "oct" | "bin" | "pow" | "divmod"
                    ) && !self.program_binds_name(name.id.as_str()) =>
                {
                    call.arguments.args.iter().collect()
                }
                // The items it adds, where they are written in the call.
                Expr::Name(name) if name.id.as_str() == "sum" && !self.program_binds_name("sum") => match call.arguments.args.first() {
                    Some(Expr::Generator(items)) => vec![&items.elt],
                    Some(Expr::ListComp(items)) => vec![&items.elt],
                    _ => return,
                },
                _ => return,
            },
            _ => return,
        };
        for operand in operands {
            self.note_operand(operand);
        }
    }

    /// The type a local of `base_ty` is known to have when it holds one of
    /// `members`: a single member, an optional's payload when `members` are
    /// all its present members, else the union of `members`. That last fact
    /// only feeds later tests (`elif`); a read narrows to a single member or a
    /// payload only (see `identifier_expression`). `None` when nothing is
    /// ruled out.
    fn narrowed_member_type(&mut self, base_ty: TypeId, members: &[TypeId]) -> Option<TypeId> {
        if let [only] = members {
            return (*only != base_ty).then_some(*only);
        }
        if let Some(&Type::Optional(inner, _)) = self.ctx.krate.types.get(base_ty) {
            let present = self.flattened_members(inner);
            if members.len() == present.len() && present.iter().all(|member| members.contains(member)) {
                return Some(inner);
            }
        }
        if members.is_empty() || members.len() == self.flattened_members(base_ty).len() {
            return None;
        }
        Some(self.intern_type(Type::Union(members.to_vec())))
    }

    /// The narrowed type a read of `local` takes, if any: a fact that is
    /// still a union of several members leaves the read at its own type,
    /// unless that union is the whole payload of the local's optional.
    fn readable_narrowing(&self, local: smelt_hir::LocalId, body: &Body) -> Option<TypeId> {
        let narrowed = *self.scope.narrowed.get(&NarrowKey::Local(local))?;
        let payload = matches!(self.ctx.krate.types.get(Self::local_ty(body, local)), Some(&Type::Optional(inner, _)) if inner == narrowed);
        (payload || !matches!(self.ctx.krate.types.get(narrowed), Some(Type::Union(_)))).then_some(narrowed)
    }

    /// A read of a narrowed local: the local at its optional's payload type
    /// (the narrowing unwrap), then the union member projected out of it.
    fn narrowed_local_read(&self, local: smelt_hir::LocalId, narrowed: TypeId, span: Span, body: &mut Body) -> smelt_hir::ExprId {
        let mut base_ty = Self::local_ty(body, local);
        if let Some(&Type::Optional(inner, _)) = self.ctx.krate.types.get(base_ty) {
            base_ty = inner;
        }
        let read = body.push_expr(HirExpr { kind: ExprKind::Local(local), ty: base_ty, span });
        if base_ty == narrowed {
            return read;
        }
        body.push_expr(HirExpr { kind: ExprKind::UnknownCast { value: read, target: narrowed }, ty: narrowed, span })
    }

    /// A read of `receiver.field` whose field an enclosing `is None` test
    /// narrowed: the field read at its optional type, then its payload.
    fn narrowed_field_read(&mut self, attr: &ruff_python_ast::ExprAttribute, body: &mut Body) -> Option<smelt_hir::ExprId> {
        let Expr::Name(name) = attr.value.as_ref() else {
            return None;
        };
        let local = *self.scope.locals.get(name.id.as_str())?;
        let field = self.intern_name(attr.attr.as_str());
        let narrowed = *self.scope.narrowed.get(&NarrowKey::Field(local, field))?;
        let span = self.span(attr.range);
        let receiver_ty = self.readable_narrowing(local, body).unwrap_or_else(|| Self::local_ty(body, local));
        let receiver = match self.readable_narrowing(local, body) {
            Some(ty) => self.narrowed_local_read(local, ty, span, body),
            None => body.push_expr(HirExpr { kind: ExprKind::Local(local), ty: receiver_ty, span }),
        };
        let read = self.attribute_read(receiver, field, span, body).ok()?;
        Some(body.push_expr(HirExpr { kind: ExprKind::UnknownCast { value: read, target: narrowed }, ty: narrowed, span }))
    }

    /// `(receiver, attribute)` of every attribute store `stmts` make through
    /// a name, nested blocks included (nested functions and classes aside):
    /// `x.a = v`, `x.a += v`, `x.a: T = v`, `del x.a`, and a `for`/`with`
    /// target.
    fn assigned_attribute_paths(stmts: &[Stmt]) -> HashSet<(String, String)> {
        /// Collects attribute store targets.
        struct Stores(HashSet<(String, String)>);
        impl<'a> ruff_python_ast::visitor::Visitor<'a> for Stores {
            fn visit_stmt(&mut self, stmt: &'a Stmt) {
                if matches!(stmt, Stmt::FunctionDef(_) | Stmt::ClassDef(_)) {
                    return;
                }
                ruff_python_ast::visitor::walk_stmt(self, stmt);
            }
            fn visit_expr(&mut self, expr: &'a Expr) {
                if let Expr::Attribute(attr) = expr
                    && !matches!(attr.ctx, ruff_python_ast::ExprContext::Load)
                    && let Expr::Name(name) = attr.value.as_ref()
                {
                    self.0.insert((name.id.to_string(), attr.attr.to_string()));
                }
                ruff_python_ast::visitor::walk_expr(self, expr);
            }
        }
        let mut stores = Stores(HashSet::new());
        ruff_python_ast::visitor::Visitor::visit_body(&mut stores, stmts);
        stores.0
    }

    /// What the enclosing scope proved about the locals a closure captures,
    /// about its own copies of them.
    ///
    /// A closure runs later, so only what no later store can change holds in
    /// it. A tested read checks the value again when it runs; a union's member
    /// is read unchecked, so its fact is kept for a parameter alone, which a
    /// loop cannot rebind the way it rebinds its target.
    fn captured_narrowings(&self, captures: &[ClosureCapture], body: &Body) -> HashMap<NarrowKey, TypeId> {
        let mut facts = HashMap::new();
        for capture in captures {
            let (source, Some(local)) = (capture.source_local, capture.body_local) else {
                continue;
            };
            let name = self.ctx.krate.symbols.get(capture.symbol).unwrap_or_default();
            // An `Any` stored again after the closure is made may hold another
            // class by then, and its operators need no fact.
            if let Some(&tested) = self.scope.narrowed.get(&NarrowKey::Tested(source))
                && (self.scope.single_binding.contains(name) || !self.holds_python_value(capture.ty))
            {
                facts.insert(NarrowKey::Tested(local), tested);
            }
            if let Some(&member) = self.scope.narrowed.get(&NarrowKey::Local(source))
                && body.params.contains(&source)
                && self.scope.single_binding.contains(name)
            {
                facts.insert(NarrowKey::Local(local), member);
            }
        }
        facts
    }

    /// Whether a block that ends with `stmts` never falls through to the
    /// statement after it.
    fn always_leaves(stmts: &[Stmt]) -> bool {
        matches!(stmts.last(), Some(Stmt::Return(_) | Stmt::Raise(_) | Stmt::Continue(_) | Stmt::Break(_)))
    }

    /// Run `lower` with `facts` added to the narrowings, restoring the
    /// enclosing narrowings afterwards.
    fn with_narrowings<T>(&mut self, facts: &[(NarrowKey, TypeId)], lower: impl FnOnce(&mut Self) -> T) -> T {
        let enclosing = self.scope.narrowed.clone();
        self.scope.narrowed.extend(facts.iter().copied());
        let result = lower(self);
        self.scope.narrowed = enclosing;
        result
    }
}
