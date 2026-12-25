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
// A fact names a local that only its own function stores to, and holds until
// the next store to it (`forget_stored`): a loop drops the facts of what it
// stores before its test, and a handler those of what the guarded body does. A
// store of a present value is itself a fact (`stored_fact`), and what both
// branches of an `if` leave true holds after it (`join_branches`), so
// `if x is None: x = []` proves `x` present. A closure keeps the facts no later
// store can change (`captured_narrowings`).
//
// A module variable narrows as an attribute does. Another function may store
// `None` in either during a call, so a reader that takes `None` as well
// (`print`, `==`, an optional slot) reads it unnarrowed (`held`).
//
// A value of a type parameter or of `Any` is tested when it runs. Its local
// keeps its own type, and only the reads that need the tested type take it
// (`NarrowKey::Tested`). The test also proves an optional of one present
// (`seen.append(v)` on a `v: T | None` appends a `T`).
//
// An `is None` test on a field read through such a local (`self.tree is None`)
// narrows that field the same way, until the next store to a field of that
// name: the read is the field at its optional's payload, as `ty` narrows a member access. As in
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
    /// The module variable `ItemId`, read as `GlobalGet`.
    Global(ItemId),
    /// The field `Symbol` of the value the module variable holds.
    GlobalField(ItemId, Symbol),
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

    /// The names the body `stmts` of a function or a module binds itself, without
    /// those a function in it declares `nonlocal` or `global` and could store at
    /// any call.
    fn own_names(params: &[&str], stmts: &[Stmt]) -> HashSet<String> {
        let (counts, declared) = Self::name_stores(stmts);
        let bound = counts.into_keys().chain(params.iter().copied());
        bound.filter(|name| !declared.contains(name)).map(str::to_owned).collect()
    }

    /// Whether a fact may name the local `name`: no store to it is out of sight
    /// of the statements that read it.
    fn may_be_narrowed(&self, name: &str) -> bool {
        self.scope.own_names.contains(name) || self.scope.single_binding.contains(name)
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

    /// Drops what a test proved about each local and each attribute `stmts`
    /// store to: the new value was not tested. An attribute of one object is
    /// stored through any name the object has.
    fn forget_stored(&mut self, stmts: &[Stmt]) {
        if self.scope.narrowed.is_empty() {
            return;
        }
        let (stored, _) = Self::name_stores(stmts);
        let attributes = Self::stored_attributes(stmts);
        let (locals, symbols, items) = (&self.scope.locals, &self.ctx.krate.symbols, &self.items);
        let is_stored = |local: &smelt_hir::LocalId| stored.keys().any(|name| locals.get(*name) == Some(local));
        let is_stored_variable = |item: &ItemId| stored.keys().any(|name| items.get(*name) == Some(item));
        self.scope.narrowed.retain(|key, _| match key {
            NarrowKey::Tested(local) | NarrowKey::Local(local) => !is_stored(local),
            NarrowKey::Field(local, field) => !is_stored(local) && !symbols.get(*field).is_some_and(|name| attributes.contains(name)),
            NarrowKey::Global(item) => !is_stored_variable(item),
            NarrowKey::GlobalField(item, field) => !is_stored_variable(item) && !symbols.get(*field).is_some_and(|name| attributes.contains(name)),
        });
    }

    /// The attributes `stmts` store to, of any object, nested functions aside.
    fn stored_attributes(stmts: &[Stmt]) -> HashSet<&str> {
        /// Collects the attributes that are store targets.
        struct Stores<'a>(HashSet<&'a str>);
        impl<'a> ruff_python_ast::visitor::Visitor<'a> for Stores<'a> {
            fn visit_stmt(&mut self, stmt: &'a Stmt) {
                if !matches!(stmt, Stmt::FunctionDef(_) | Stmt::ClassDef(_)) {
                    ruff_python_ast::visitor::walk_stmt(self, stmt);
                }
            }
            fn visit_expr(&mut self, expr: &'a Expr) {
                if let Expr::Attribute(attr) = expr
                    && !matches!(attr.ctx, ruff_python_ast::ExprContext::Load)
                {
                    self.0.insert(attr.attr.as_str());
                }
                ruff_python_ast::visitor::walk_expr(self, expr);
            }
        }
        let mut stores = Stores(HashSet::new());
        ruff_python_ast::visitor::Visitor::visit_body(&mut stores, stmts);
        stores.0
    }

    /// The module variable that `name` reads here, with its type.
    fn read_module_variable(&self, name: &str) -> Option<(ItemId, TypeId)> {
        if self.scope.locals.contains_key(name) {
            return None;
        }
        let item = self.module_variables.get(name)?.item;
        match self.item_ref(item) {
            Item::MutableGlobal(global) if self.items.get(name) == Some(&item) => Some((item, global.ty)),
            _ => None,
        }
    }

    /// The variable of a module, this one's or an imported one, or its constant
    /// instance (`t = Tally()`), whose attributes `name` reaches here, with the
    /// type of its value where a fact proved one.
    fn module_variable_value(&self, name: &str) -> Option<(ItemId, TypeId)> {
        let item = *self.items.get(name).filter(|_| !self.scope.locals.contains_key(name))?;
        let Item::MutableGlobal(global) = self.item_ref(item) else {
            return None;
        };
        Some((item, self.scope.narrowed.get(&NarrowKey::Global(item)).copied().unwrap_or(global.ty)))
    }

    /// What a fact about the local, the module variable or the attribute `expr`
    /// names.
    fn narrowing_key(&mut self, expr: &Expr) -> Option<NarrowKey> {
        let (name, attribute) = match expr {
            Expr::Name(name) => (name, None),
            Expr::Attribute(attr) => match attr.value.as_ref() {
                Expr::Name(name) => (name, Some(attr.attr.as_str())),
                _ => return None,
            },
            _ => return None,
        };
        if let (None, Some((item, _))) = (attribute, self.read_module_variable(name.id.as_str())) {
            return Some(NarrowKey::Global(item));
        }
        if let (Some(attr), Some((item, _))) = (attribute, self.module_variable_value(name.id.as_str())) {
            return Some(NarrowKey::GlobalField(item, self.intern_name(attr)));
        }
        let local = *self.scope.locals.get(name.id.as_str())?;
        Some(attribute.map_or(NarrowKey::Local(local), |attr| NarrowKey::Field(local, self.intern_name(attr))))
    }

    /// The place a store to `target` writes: a local or an attribute at its own
    /// type, whatever a test proved about the value it held.
    fn store_place(&mut self, target: &Expr, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let held = self.narrowing_key(target).and_then(|key| self.scope.narrowed.remove_entry(&key));
        let place = self.expression(target, body);
        self.scope.narrowed.extend(held);
        place
    }

    /// Whether a fact is about `target` itself.
    fn is_narrowed(&mut self, target: &Expr) -> bool {
        self.narrowing_key(target).is_some_and(|key| self.scope.narrowed.contains_key(&key))
    }

    /// What the store `stmt`, lowered last into `block`, proves: a local of an
    /// optional type that takes a present value is present, and one of a union
    /// type is the member it takes.
    fn stored_fact(&mut self, stmt: &Stmt, body: &Body, block: smelt_hir::BlockId) {
        let target = match stmt {
            Stmt::Assign(assign) => match assign.targets.as_slice() {
                [Expr::Tuple(_) | Expr::List(_)] => return self.unpacked_facts(body, block),
                [target] => target,
                _ => return,
            },
            Stmt::AnnAssign(assign) => assign.target.as_ref(),
            Stmt::AugAssign(assign) => assign.target.as_ref(),
            _ => return,
        };
        let Some(key) = self.narrowing_key(target) else {
            return;
        };
        let declared = match key {
            NarrowKey::Field(local, field) => {
                let receiver = self.readable_narrowing(local, body).unwrap_or_else(|| Self::local_ty(body, local));
                self.field_type(receiver, field).ok()
            }
            NarrowKey::Local(local) | NarrowKey::Tested(local) => Some(Self::local_ty(body, local)),
            NarrowKey::Global(item) => match self.item_ref(item) {
                Item::MutableGlobal(global) => Some(global.ty),
                _ => None,
            },
            NarrowKey::GlobalField(_, field) => Self::stored_name(target).and_then(|name| self.module_variable_value(name)).and_then(|(_, receiver)| self.field_type(receiver, field).ok()),
        };
        let (Some(slot), Some(name)) = (declared, Self::stored_name(target)) else {
            return;
        };
        if !matches!(key, NarrowKey::Global(_) | NarrowKey::GlobalField(..)) && !self.may_be_narrowed(name) {
            return;
        }
        if !matches!(self.ctx.krate.types.get(slot), Some(Type::Optional(..) | Type::Union(_))) {
            return;
        }
        let written = body.blocks.get(usize::try_from(block.0).unwrap_or(usize::MAX)).and_then(|found| found.stmts.last());
        let value = match written.and_then(|last| body.stmts.get(usize::try_from(last.0).ok()?)) {
            Some(HirStmt::Assign { target: place, value })
                if match (Self::expr_kind(body, *place), key) {
                    (Some(ExprKind::Local(stored)), NarrowKey::Local(local)) => *stored == local,
                    (Some(ExprKind::Field { field: stored, .. }), NarrowKey::Field(_, field) | NarrowKey::GlobalField(_, field)) => *stored == field,
                    _ => false,
                } =>
            {
                self.given_value(*value, *place, body)
            }
            Some(HirStmt::Let { pat, value: Some(value), .. })
                if matches!(body.patterns.get(usize::try_from(pat.0).unwrap_or(usize::MAX)), Some(HirPattern::Binding(stored)) if NarrowKey::Local(*stored) == key) =>
            {
                *value
            }
            Some(HirStmt::Expr(set))
                if let (Some(ExprKind::GlobalSet { item, value }), NarrowKey::Global(stored)) = (Self::expr_kind(body, *set), key)
                    && *item == stored =>
            {
                *value
            }
            _ if let NarrowKey::Global(item) = key
                && let Some(&Type::Optional(present, _)) = self.ctx.krate.types.get(slot) =>
            {
                if self.starts_present(item, self.span(stmt.range())) {
                    self.scope.narrowed.insert(key, present);
                }
                return;
            }
            _ => return,
        };
        let fact = match self.ctx.krate.types.get(slot) {
            Some(&Type::Optional(present, _)) => self.is_present(value, body).then_some(present),
            Some(Type::Union(members)) if matches!(key, NarrowKey::Local(_)) => self.stored_member(value, members, body),
            _ => None,
        };
        if let Some(ty) = fact {
            self.scope.narrowed.insert(key, ty);
        }
    }

    /// What the unpacking lowered last into `block` proves: its last statements
    /// store the items of one tuple, each in its own place.
    fn unpacked_facts(&mut self, body: &Body, block: smelt_hir::BlockId) {
        let Some(lowered) = body.blocks.get(usize::try_from(block.0).unwrap_or(usize::MAX)) else {
            return;
        };
        for id in lowered.stmts.iter().rev() {
            let Some(HirStmt::Assign { target, value }) = usize::try_from(id.0).ok().and_then(|index| body.stmts.get(index)) else {
                return;
            };
            if !matches!(Self::expr_kind(body, *value), Some(ExprKind::TupleIndex { .. })) {
                return;
            }
            let Some(&ExprKind::Local(local)) = Self::expr_kind(body, *target) else {
                continue;
            };
            let is_own = self.scope.locals.iter().any(|(name, bound)| *bound == local && self.may_be_narrowed(name));
            let slot = self.ctx.krate.types.get(Self::local_ty(body, local));
            if let Some(&Type::Optional(present, _)) = slot
                && is_own
                && self.is_present(*value, body)
            {
                self.scope.narrowed.insert(NarrowKey::Local(local), present);
            }
        }
    }

    /// Whether the statement at `span` is the one that gives the module variable
    /// `item` its first value, and that is not `None`.
    fn starts_present(&self, item: ItemId, span: Span) -> bool {
        let Item::MutableGlobal(global) = self.item_ref(item) else {
            return false;
        };
        let is_value_present = match &global.init {
            smelt_hir::MutableGlobalInit::Literal(literal) => !matches!(literal, Literal::None),
            smelt_hir::MutableGlobalInit::Initializer(function) => self.initial_value(*function).is_some_and(|(value, body)| self.is_present(value, body)),
            smelt_hir::MutableGlobalInit::Pending => false,
        };
        global.span == span && is_value_present
    }

    /// The value the initializer `function` of a module variable returns, and the
    /// body it is of.
    fn initial_value(&self, function: ItemId) -> Option<(smelt_hir::ExprId, &Body)> {
        let Item::Function(initializer) = self.item_ref(function) else {
            return None;
        };
        let body = self.ctx.krate.bodies.get(usize::try_from(initializer.body?.0).ok()?)?;
        let returned = body.stmts.iter().rev().find_map(|stmt| match stmt {
            HirStmt::Return(value) => *value,
            _ => None,
        })?;
        Some((returned, body))
    }

    /// The local that the store target `target` names, or reaches its object by.
    fn stored_name(target: &Expr) -> Option<&str> {
        match target {
            Expr::Name(name) => Some(name.id.as_str()),
            Expr::Attribute(attr) => match attr.value.as_ref() {
                Expr::Name(name) => Some(name.id.as_str()),
                _ => None,
            },
            _ => None,
        }
    }

    /// The kind of the expression `expr`.
    fn expr_kind(body: &Body, expr: smelt_hir::ExprId) -> Option<&ExprKind> {
        body.exprs.get(usize::try_from(expr.0).ok()?).map(|found| &found.kind)
    }

    /// The member of a union slot that `value` is stored as.
    fn stored_member(&self, value: smelt_hir::ExprId, members: &[TypeId], body: &Body) -> Option<TypeId> {
        let given = Self::converted_type(value, body);
        if members.contains(&given) {
            return Some(given);
        }
        // A display has the type of its slot. It is the one member of its kind.
        let kind = Self::expr_kind(body, value)?;
        let mut same_kind = members.iter().copied().filter(|member| {
            matches!(
                (kind, self.ctx.krate.types.get(*member)),
                (ExprKind::ListLit(_), Some(Type::List(_)))
                    | (ExprKind::SetLit(_), Some(Type::Set(_)))
                    | (ExprKind::DictLit(_), Some(Type::Dict(..)))
                    | (ExprKind::TupleLit(_), Some(Type::Tuple(_)))
            )
        });
        same_kind.next().filter(|_| same_kind.next().is_none())
    }

    /// The type `value` has before it converts to that of a slot.
    fn converted_type(value: smelt_hir::ExprId, body: &Body) -> TypeId {
        match Self::expr_kind(body, value) {
            Some(ExprKind::TypeAssert { value: converted }) => Self::converted_type(*converted, body),
            _ => Self::expr_ty(body, value),
        }
    }

    /// Whether `value` is never `None`, by its own type or by that of what it
    /// converts to the optional type of a slot.
    fn is_present(&self, value: smelt_hir::ExprId, body: &Body) -> bool {
        match Self::expr_kind(body, value) {
            Some(ExprKind::TypeAssert { value: converted }) => self.is_present(*converted, body),
            Some(ExprKind::ListLit(_) | ExprKind::DictLit(_) | ExprKind::SetLit(_) | ExprKind::TupleLit(_)) => true,
            _ => !matches!(
                self.ctx.krate.types.get(Self::expr_ty(body, value)),
                None | Some(Type::Optional(..) | Type::None(_) | Type::PyValue | Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
            ),
        }
    }

    /// The facts that hold after an `if`: those both branches end with, or
    /// those of the one that goes on when the other always leaves. `None` when
    /// neither goes on.
    fn join_branches(then_end: Option<HashMap<NarrowKey, TypeId>>, else_end: Option<HashMap<NarrowKey, TypeId>>) -> Option<HashMap<NarrowKey, TypeId>> {
        match (then_end, else_end) {
            (Some(mut both), Some(other)) => {
                both.retain(|key, fact| other.get(key) == Some(fact));
                Some(both)
            }
            (one, other) => one.or(other),
        }
    }

    /// Set the facts that hold after `repeated`: those `ended`, its test found
    /// false, proves, where every `break` proves them as well (`broke`). A loop
    /// on `True` ends by `break` only.
    fn after_while(&mut self, repeated: &ruff_python_ast::StmtWhile, ended: &[(NarrowKey, TypeId)], broke: Option<HashMap<NarrowKey, TypeId>>) {
        // What an `else` and a `finally` store is not followed here.
        if !repeated.orelse.is_empty() || Self::runs_a_finally(&repeated.body) {
            self.forget_stored(&repeated.body);
            self.forget_stored(&repeated.orelse);
            return;
        }
        let is_endless = matches!(repeated.test.as_ref(), Expr::BooleanLiteral(literal) if literal.value);
        let tested = (!is_endless).then(|| {
            let mut facts = self.scope.narrowed.clone();
            facts.extend(ended.iter().copied());
            facts
        });
        if let Some(after) = Self::join_branches(tested, broke) {
            self.scope.narrowed = after;
        }
    }

    /// Whether `stmts` have a `try` with a `finally`, which a `break` in it runs.
    fn runs_a_finally(stmts: &[Stmt]) -> bool {
        /// Looks for one.
        struct Finally(bool);
        impl<'a> ruff_python_ast::visitor::Visitor<'a> for Finally {
            fn visit_stmt(&mut self, stmt: &'a Stmt) {
                self.0 |= matches!(stmt, Stmt::Try(guarded) if !guarded.finalbody.is_empty());
                ruff_python_ast::visitor::walk_stmt(self, stmt);
            }
        }
        let mut finder = Finally(false);
        ruff_python_ast::visitor::Visitor::visit_body(&mut finder, stmts);
        finder.0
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
                (Some(Type::Class { .. }), PyInstanceTarget::Int) if self.int_enum_of(member).is_some() => InstanceAnswer::Always,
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

    /// What `test`, an `if` condition, proves about the locals.
    fn narrowing_facts(&mut self, test: &Expr, body: &Body) -> NarrowingFacts {
        match test {
            Expr::UnaryOp(unary) if unary.op == ruff_python_ast::UnaryOp::Not => {
                let inner = self.narrowing_facts(&unary.operand, body);
                NarrowingFacts { then_facts: inner.else_facts, else_facts: inner.then_facts }
            }
            Expr::BoolOp(bool_op) => self.bool_op_facts(bool_op, body),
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

    /// The facts of `a and b`, which is true where every operand is, and of
    /// `a or b`, which is false where every one is. On its other side only what
    /// each operand alone proves holds. An operand is tested where those before
    /// it did not decide.
    fn bool_op_facts(&mut self, bool_op: &ruff_python_ast::ExprBoolOp, body: &Body) -> NarrowingFacts {
        let is_and = bool_op.op == BoolOp::And;
        let mut undecided: Vec<(NarrowKey, TypeId)> = Vec::new();
        let mut decided: Option<Vec<(NarrowKey, TypeId)>> = None;
        for value in &bool_op.values {
            let proved = self.with_narrowings(&undecided.clone(), |this| this.narrowing_facts(value, body));
            let (all, any) = if is_and { (proved.then_facts, proved.else_facts) } else { (proved.else_facts, proved.then_facts) };
            undecided.extend(all);
            decided = Some(match decided {
                Some(facts) => facts.into_iter().filter(|fact| any.contains(fact)).collect(),
                None => any,
            });
        }
        let common = decided.unwrap_or_default();
        if is_and {
            NarrowingFacts { then_facts: undecided, else_facts: common }
        } else {
            NarrowingFacts { then_facts: common, else_facts: undecided }
        }
    }

    /// The facts of `name is None` / `name is not None` (either operand
    /// order) on a local of an optional type: where the local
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

    /// The fact that `tested`, a local, a module variable or a field of a local, of an
    /// optional type, is present: it holds the optional's payload.
    fn present_facts(&mut self, tested: &Expr, body: &Body) -> Option<Vec<(NarrowKey, TypeId)>> {
        let (key, tested_ty) = match tested {
            Expr::Name(name) => {
                if let Some((item, ty)) = self.read_module_variable(name.id.as_str()) {
                    (NarrowKey::Global(item), ty)
                } else if self.may_be_narrowed(name.id.as_str()) {
                    let local = *self.scope.locals.get(name.id.as_str())?;
                    (NarrowKey::Local(local), Self::local_ty(body, local))
                } else {
                    return None;
                }
            }
            Expr::Attribute(attr) => {
                let Expr::Name(name) = attr.value.as_ref() else {
                    return None;
                };
                let field = self.intern_name(attr.attr.as_str());
                if let Some((item, receiver_ty)) = self.module_variable_value(name.id.as_str()) {
                    (NarrowKey::GlobalField(item, field), self.field_type(receiver_ty, field).ok()?)
                } else if self.may_be_narrowed(name.id.as_str()) {
                    let local = *self.scope.locals.get(name.id.as_str())?;
                    let receiver_ty = self.readable_narrowing(local, body).unwrap_or_else(|| Self::local_ty(body, local));
                    (NarrowKey::Field(local, field), self.field_type(receiver_ty, field).ok()?)
                } else {
                    return None;
                }
            }
            _ => return None,
        };
        let &Type::Optional(inner, _) = self.ctx.krate.types.get(tested_ty)? else {
            return None;
        };
        Some(vec![(key, inner)])
    }

    /// The facts of `isinstance(name, T)` on a local of a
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
        if !self.may_be_narrowed(name.id.as_str()) {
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
        let key = self.narrowing_key(&Expr::Attribute(attr.clone()))?;
        let narrowed = *self.scope.narrowed.get(&key)?;
        let span = self.span(attr.range);
        let (receiver, field) = match key {
            NarrowKey::Field(local, field) => {
                let read = match self.readable_narrowing(local, body) {
                    Some(ty) => self.narrowed_local_read(local, ty, span, body),
                    None => body.push_expr(HirExpr { kind: ExprKind::Local(local), ty: Self::local_ty(body, local), span }),
                };
                (read, field)
            }
            NarrowKey::GlobalField(_, field) => (self.expression(&attr.value, body).ok()?, field),
            NarrowKey::Local(_) | NarrowKey::Tested(_) | NarrowKey::Global(_) => return None,
        };
        let read = self.attribute_read(receiver, field, span, body).ok()?;
        // The payload of the field itself, not a copy of it: a write through the
        // read reaches the object.
        if matches!(self.ctx.krate.types.get(Self::expr_ty(body, read)), Some(&Type::Optional(present, _)) if present == narrowed) {
            return Some(body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value: read }, ty: narrowed, span }));
        }
        Some(body.push_expr(HirExpr { kind: ExprKind::UnknownCast { value: read, target: narrowed }, ty: narrowed, span }))
    }

    /// A read of the module variable `name` that an enclosing test or store
    /// proved present: the global, then its payload.
    fn narrowed_global_read(&self, name: &str, span: Span, body: &mut Body) -> Option<smelt_hir::ExprId> {
        let (item, ty) = self.read_module_variable(name)?;
        let narrowed = *self.scope.narrowed.get(&NarrowKey::Global(item))?;
        let value = body.push_expr(HirExpr { kind: ExprKind::GlobalGet { item }, ty, span });
        Some(body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value }, ty: narrowed, span }))
    }

    /// `value` as its attribute or module variable holds it, where `value` is
    /// the payload a fact proved in one. A call since the test may have stored
    /// `None` there, so whoever takes `None` as well reads it unnarrowed.
    fn held(&self, value: smelt_hir::ExprId, body: &Body) -> smelt_hir::ExprId {
        let Some(&ExprKind::TypeAssert { value: read }) = Self::expr_kind(body, value) else {
            return value;
        };
        let payload = Self::expr_ty(body, value);
        let is_held = matches!(Self::expr_kind(body, read), Some(ExprKind::Field { .. } | ExprKind::GlobalGet { .. }))
            && matches!(self.ctx.krate.types.get(Self::expr_ty(body, read)), Some(&Type::Optional(present, _)) if present == payload);
        if is_held { read } else { value }
    }

    /// `value` for a slot of type `slot`, unnarrowed where the slot takes `None`.
    fn held_for(&self, value: smelt_hir::ExprId, slot: TypeId, body: &Body) -> smelt_hir::ExprId {
        let takes_none = matches!(self.ctx.krate.types.get(slot), Some(Type::Optional(..) | Type::PyValue | Type::None(_)));
        if takes_none { self.held(value, body) } else { value }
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
        match stmts.last() {
            Some(Stmt::Return(_) | Stmt::Raise(_) | Stmt::Continue(_) | Stmt::Break(_)) => true,
            Some(Stmt::If(last)) => {
                let has_else = last.elif_else_clauses.last().is_some_and(|clause| clause.test.is_none());
                has_else && Self::always_leaves(&last.body) && last.elif_else_clauses.iter().all(|clause| Self::always_leaves(&clause.body))
            }
            _ => false,
        }
    }

    /// Run `lower` with `facts` added to the narrowings, restoring the
    /// enclosing narrowings afterwards.
    fn with_narrowings<T>(&mut self, facts: &[(NarrowKey, TypeId)], lower: impl FnOnce(&mut Self) -> T) -> T {
        let enclosing = self.scope.narrowed.clone();
        self.scope.narrowed.extend(facts.iter().copied());
        let result = lower(self);
        self.scope.block_end = std::mem::replace(&mut self.scope.narrowed, enclosing);
        result
    }
}
