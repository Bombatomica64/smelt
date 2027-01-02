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
// field. One that does leaves a `None`, so a read after a call that may run the
// program's own code tests again and raises as CPython does (`present_read`).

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

/// What a fact proved, and whether it is still sure when it is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Fact {
    /// The type the test or the store proved.
    ty: TypeId,
    /// Whether a call that may run the program's own code came after it: that
    /// code may have stored `None` in an attribute or a module variable.
    is_doubtful: bool,
    /// Whether the fact ends there instead: a module variable of several types may hold
    /// any of them once other code ran.
    ends_in_doubt: bool,
}

impl Fact {
    /// What a test or a store just proved.
    const fn sure(ty: TypeId) -> Self {
        Self { ty, is_doubtful: false, ends_in_doubt: false }
    }
}

/// The facts that hold at one place of a function.
#[derive(Debug, Clone, Default)]
struct Facts(HashMap<NarrowKey, Fact>);

impl Facts {
    /// The type proved for `key`.
    fn get(&self, key: NarrowKey) -> Option<TypeId> {
        self.0.get(&key).map(|fact| fact.ty)
    }

    /// The type proved for `key`, where no code ran since that may have stored to it.
    fn sure(&self, key: NarrowKey) -> Option<TypeId> {
        self.0.get(&key).filter(|fact| !fact.is_doubtful).map(|fact| fact.ty)
    }

    /// Adds what a test or a store just proved.
    fn prove(&mut self, facts: &[(NarrowKey, Fact)]) {
        self.0.extend(facts.iter().copied());
    }

    /// Notes that code ran which may have stored to what the facts are about.
    fn doubt(&mut self) {
        self.0.retain(|_, fact| !fact.ends_in_doubt);
        self.0.values_mut().for_each(|fact| fact.is_doubtful = true);
    }

    /// The facts both ways to a place prove. One doubtful on a way is so there.
    fn join(mut self, other: &Self) -> Self {
        self.0.retain(|key, fact| {
            other.0.get(key).is_some_and(|found| {
                fact.is_doubtful |= found.is_doubtful;
                fact.ends_in_doubt |= found.ends_in_doubt;
                found.ty == fact.ty
            })
        });
        self
    }
}

/// How the program uses a value, which the error of a `None` there names.
#[derive(Debug, Clone, PartialEq, Eq)]
enum NoneUse {
    /// `value.name`.
    Attribute(String),
    /// `value[index]`.
    Subscript,
    /// `len(value)`.
    Length,
}

/// What an `isinstance` test proves about the value it tests in each branch.
#[derive(Debug, Default)]
struct NarrowingFacts {
    /// Facts holding where the test is true.
    then_facts: Vec<(NarrowKey, Fact)>,
    /// Facts holding where the test is false.
    else_facts: Vec<(NarrowKey, Fact)>,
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

/// The methods by which Python asks a value for its truth.
const TRUTH_METHODS: &[&str] = &["__bool__", "__len__"];
/// The one that `format` asks.
const FORMAT_METHOD: &str = "__format__";
/// Those by which it asks for its text.
const TEXT_METHODS: &[&str] = &["__str__", "__repr__", FORMAT_METHOD];
/// Those that a value is found by among others.
const LOOKUP_METHODS: &[&str] = &["__eq__", "__hash__", "__contains__"];
/// Those of an item of a value.
const ITEM_METHODS: &[&str] = &["__getitem__", "__setitem__", "__delitem__", "__eq__", "__hash__"];
/// Those of the arithmetic operators.
const ARITHMETIC_METHODS: &[&str] = &[
    "__add__", "__radd__", "__iadd__", "__sub__", "__rsub__", "__isub__", "__mul__", "__rmul__", "__imul__", "__truediv__", "__rtruediv__", "__itruediv__",
    "__floordiv__", "__rfloordiv__", "__ifloordiv__", "__mod__", "__rmod__", "__imod__", "__pow__", "__rpow__", "__ipow__", "__lshift__", "__rlshift__", "__ilshift__",
    "__rshift__", "__rrshift__", "__irshift__", "__and__", "__rand__", "__iand__", "__or__", "__ror__", "__ior__", "__xor__", "__rxor__", "__ixor__",
    "__matmul__", "__rmatmul__", "__imatmul__",
];

/// Those of the unary operators.
const UNARY_METHODS: &[&str] = &["__neg__", "__pos__", "__invert__"];

/// The methods that the comparison `op` asks its operands by.
fn comparison_methods(op: CmpOp) -> &'static [&'static str] {
    match op {
        CmpOp::Is | CmpOp::IsNot => &[],
        CmpOp::Eq | CmpOp::NotEq => &["__eq__", "__ne__"],
        CmpOp::Lt | CmpOp::LtE | CmpOp::Gt | CmpOp::GtE => &["__lt__", "__le__", "__gt__", "__ge__"],
        CmpOp::In | CmpOp::NotIn => LOOKUP_METHODS,
    }
}

/// The methods that the builtin `callee` asks its argument by.
fn builtin_methods(callee: &Expr) -> &'static [&'static str] {
    match expr_simple_name(callee) {
        Some("str" | "repr" | "format" | "print" | "ascii") => TEXT_METHODS,
        Some("hash" | "set" | "dict" | "frozenset") => LOOKUP_METHODS,
        Some("len" | "bool") => TRUTH_METHODS,
        Some("sorted" | "min" | "max") => comparison_methods(CmpOp::Lt),
        Some("sum") => ARITHMETIC_METHODS,
        _ => &[],
    }
}

/// Why `isinstance` cannot ask a union with a `None` member.
const UNION_WITH_NONE: &str = "isinstance() on a union with a `None` member is not supported (such a union is erased)";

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

    /// Whether a fact about the local `name` is sure until its next store: none
    /// is out of sight of the statements that read it.
    fn may_be_narrowed(&self, name: &str) -> bool {
        self.scope.own_names.contains(name) || self.scope.single_binding.contains(name)
    }

    /// Whether another function may store to `local` too. A fact about it is
    /// tested again after a call, as one about a module variable is.
    fn is_shared_local(&self, local: smelt_hir::LocalId) -> bool {
        self.scope.locals.iter().any(|(name, bound)| *bound == local && !self.may_be_narrowed(name))
    }

    /// How many times `stmts` store each name, and the names they declare
    /// `global` or `nonlocal`.
    fn name_stores(stmts: &[Stmt]) -> (HashMap<&str, usize>, HashSet<&str>) {
        Self::name_stores_in(stmts, true)
    }

    /// [`Self::name_stores`] of one function alone: what the functions, lambdas
    /// and comprehensions in it store is their own.
    fn own_name_stores(stmts: &[Stmt]) -> (HashMap<&str, usize>, HashSet<&str>) {
        Self::name_stores_in(stmts, false)
    }

    /// The names `stmts` store and declare, with those of the scopes nested in
    /// them when `is_deep`.
    fn name_stores_in(stmts: &[Stmt], is_deep: bool) -> (HashMap<&str, usize>, HashSet<&str>) {
        /// Counts every store of a name.
        #[derive(Default)]
        struct Stores<'a> {
            /// Whether the scopes nested in the statements count.
            is_deep: bool,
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
                if self.is_deep || !matches!(stmt, Stmt::FunctionDef(_) | Stmt::ClassDef(_)) {
                    ruff_python_ast::visitor::walk_stmt(self, stmt);
                }
            }

            fn visit_expr(&mut self, expr: &'a Expr) {
                if let Expr::Name(name) = expr
                    && !matches!(name.ctx, ruff_python_ast::ExprContext::Load)
                {
                    self.store(name.id.as_str());
                }
                let is_scope = matches!(expr, Expr::Lambda(_) | Expr::ListComp(_) | Expr::SetComp(_) | Expr::DictComp(_) | Expr::Generator(_));
                if is_scope && !self.is_deep {
                    return;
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
        let mut stores = Stores { is_deep, ..Stores::default() };
        for stmt in stmts {
            ruff_python_ast::visitor::Visitor::visit_stmt(&mut stores, stmt);
        }
        (stores.counts, stores.declared)
    }

    /// Drops what a test proved about each local and each attribute `stmts`
    /// store to: the new value was not tested. An attribute of one object is
    /// stored through any name the object has.
    fn forget_stored(&mut self, stmts: &[Stmt]) {
        if self.scope.narrowed.0.is_empty() {
            return;
        }
        let (stored, _) = Self::name_stores(stmts);
        let attributes = Self::stored_attributes(stmts);
        let (locals, symbols, items) = (&self.scope.locals, &self.ctx.krate.symbols, &self.items);
        let is_stored = |local: &smelt_hir::LocalId| stored.keys().any(|name| locals.get(*name) == Some(local));
        let is_stored_variable = |item: &ItemId| stored.keys().any(|name| items.get(*name) == Some(item));
        self.scope.narrowed.0.retain(|key, _| match key {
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
        Some((item, self.scope.narrowed.get(NarrowKey::Global(item)).unwrap_or(global.ty)))
    }

    /// What a fact about the local, the module variable or the attribute `expr`
    /// names.
    fn narrowing_key(&mut self, expr: &Expr) -> Option<NarrowKey> {
        let (name, attribute) = match expr {
            Expr::Name(name) => (name, None),
            // A test of `(name := value)` is one of the name it gives a value.
            Expr::Named(named) => return self.narrowing_key(&named.target),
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
        let held = self.narrowing_key(target).and_then(|key| self.scope.narrowed.0.remove_entry(&key));
        let lowered = self.expression(target, body);
        self.scope.narrowed.0.extend(held);
        lowered.map(|place| self.whole_tuple(place, body))
    }

    /// Whether a fact is about `target` itself.
    fn is_narrowed(&mut self, target: &Expr) -> bool {
        self.narrowing_key(target).is_some_and(|key| self.scope.narrowed.get(key).is_some())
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
        let Some(slot) = declared else {
            return;
        };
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
                    self.scope.narrowed.prove(&[(key, Fact::sure(present))]);
                }
                return;
            }
            _ => return,
        };
        let fact = match self.ctx.krate.types.get(slot) {
            Some(&Type::Optional(present, _)) => self.is_present(value, body).then_some(present),
            Some(Type::Union(members)) if matches!(key, NarrowKey::Global(_)) || matches!(key, NarrowKey::Local(local) if !self.is_shared_local(local)) => self.stored_member(value, members, body),
            _ => None,
        };
        if let Some(ty) = fact {
            let ends_in_doubt = matches!((key, self.ctx.krate.types.get(slot)), (NarrowKey::Global(_), Some(Type::Union(_))));
            self.scope.narrowed.prove(&[(key, Fact { ends_in_doubt, ..Fact::sure(ty) })]);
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
            let slot = self.ctx.krate.types.get(Self::local_ty(body, local));
            if let Some(&Type::Optional(present, _)) = slot
                && self.is_present(*value, body)
            {
                self.scope.narrowed.prove(&[(NarrowKey::Local(local), Fact::sure(present))]);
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
            smelt_hir::MutableGlobalInit::Unbound | smelt_hir::MutableGlobalInit::Pending => false,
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
            Some(ExprKind::Block(_)) if self.held(value, body) != value => false,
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
    fn join_branches(then_end: Option<Facts>, else_end: Option<Facts>) -> Option<Facts> {
        match (then_end, else_end) {
            (Some(one), Some(other)) => Some(one.join(&other)),
            (one, other) => one.or(other),
        }
    }

    /// Set the facts that hold after `repeated`: those `ended`, its test found
    /// false, proves, where every `break` proves them as well (`broke`). A loop
    /// on `True` ends by `break` only.
    fn after_while(&mut self, repeated: &ruff_python_ast::StmtWhile, ended: &[(NarrowKey, Fact)], broke: Option<Facts>) {
        // What an `else` and a `finally` store is not followed here.
        if !repeated.orelse.is_empty() || Self::runs_a_finally(&repeated.body) {
            self.forget_stored(&repeated.body);
            self.forget_stored(&repeated.orelse);
            return;
        }
        let is_endless = matches!(repeated.test.as_ref(), Expr::BooleanLiteral(literal) if literal.value);
        let tested = (!is_endless).then(|| {
            let mut facts = self.scope.narrowed.clone();
            facts.prove(ended);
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

    /// The names that `expr` gives a value with `:=`.
    fn named_in(expr: &Expr) -> Vec<&str> {
        /// Collects the targets.
        struct Named<'a>(Vec<&'a str>);
        impl<'a> ruff_python_ast::visitor::Visitor<'a> for Named<'a> {
            fn visit_expr(&mut self, expr: &'a Expr) {
                if let Expr::Named(named) = expr {
                    self.0.extend(expr_simple_name(&named.target));
                }
                ruff_python_ast::visitor::walk_expr(self, expr);
            }
        }
        let mut found = Named(Vec::new());
        ruff_python_ast::visitor::Visitor::visit_expr(&mut found, expr);
        found.0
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
        let items = self.expression(value_ast, body)?;
        let value = self.whole_tuple(items, body);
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
        // function is instantiated, so the test is a method of that type. A
        // value held at a protocol answers with the class of the object it is.
        let member_decides = members.iter().any(|&member| self.instance_answer(member, targets) == InstanceAnswer::Always);
        if !member_decides && members.iter().any(|&member| matches!(self.ctx.krate.types.get(member), Some(Type::TypeParam { .. })) || self.is_protocol_value(member)) {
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
                // A union with a member for the class holds none of it as an `int`.
                InstanceAnswer::Subclass(_) if member_decides && self.is_python_int(member) => {}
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
                UNION_WITH_NONE,
            ));
        }
        let asked = self.whole_local(value, body);
        Ok(InstanceTest::Dynamic(body.push_expr(HirExpr {
            kind: ExprKind::UnionArmTest { value: asked, arms: passing },
            ty: bool_ty,
            span,
        })))
    }

    /// The local that `value` reads the payload of, optional as it is, where an earlier test
    /// left several members of it (`elif isinstance(...)`): the next test asks the place as
    /// that one did, and takes nothing out of it.
    fn whole_local(&self, value: smelt_hir::ExprId, body: &mut Body) -> smelt_hir::ExprId {
        let Some(&HirExpr { kind: ExprKind::Local(local), ty, span }) = usize::try_from(value.0).ok().and_then(|index| body.exprs.get(index)) else {
            return value;
        };
        let is_partly_known = self
            .scope
            .narrowed
            .get(NarrowKey::Local(local))
            .is_some_and(|proved| proved != ty && matches!(self.ctx.krate.types.get(proved), Some(Type::Union(_))));
        let stored = Self::local_ty(body, local);
        if is_partly_known && stored != ty { body.push_expr(HirExpr { kind: ExprKind::Local(local), ty: stored, span }) } else { value }
    }

    /// Whether `ty` is `int`, whose values may be members of an `Enum`.
    fn is_python_int(&self, ty: TypeId) -> bool {
        matches!(self.ctx.krate.types.get(ty), Some(Type::PyInt))
    }

    /// Whether one of `left` and `right` is `int` and the other an `Enum` whose
    /// members are `int`s: the first may hold one.
    fn is_int_beside_member(&self, left: TypeId, right: TypeId) -> bool {
        let is_member = |ty| self.enum_data(ty) == Some(smelt_hir::PyEnumData::Int);
        self.is_python_int(left) && is_member(right) || is_member(left) && self.is_python_int(right)
    }

    /// Whether `asked` is an `Enum` whose members are `int`s, or a class above one.
    fn is_int_member_class(&self, asked: Symbol) -> bool {
        self.ctx.enum_classes.iter().any(|(name, class)| {
            class.also == Some(smelt_hir::PyEnumData::Int)
                && self.ctx.krate.symbols.lookup_rendered(name, name).is_some_and(|member| self.class_extends(member, asked))
        })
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
        if let Some(&Type::Optional(present, _)) = self.ctx.krate.types.get(value_ty) {
            // `None` is an instance of none of them.
            let block = body.push_block(span);
            let local = self.bind_temporary(value, span, body, block);
            let none_ty = self.intern_type(Type::UNDEFINED);
            let none = body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::None), ty: none_ty, span });
            let held = body.push_expr(HirExpr { kind: ExprKind::Local(local), ty: value_ty, span });
            let is_present = body.push_expr(HirExpr { kind: ExprKind::BinOp { op: BinOp::NotEq, lhs: held, rhs: none }, ty: bool_ty, span });
            let read = body.push_expr(HirExpr { kind: ExprKind::Local(local), ty: value_ty, span });
            let payload = body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value: read }, ty: present, span });
            let answer = match self.instance_test(payload, targets, span, body)? {
                InstanceTest::Dynamic(test) => self.short_circuit(BinOp::And, is_present, test, span, body),
                InstanceTest::Always => is_present,
                InstanceTest::Never => body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::Bool(false)), ty: bool_ty, span }),
            };
            return Self::block_result(Some(block), answer, body);
        }
        if self.is_python_int(value_ty) {
            let kind = ExprKind::PyValueInstance { value, targets: targets.to_vec() };
            return Ok(body.push_expr(HirExpr { kind, ty: bool_ty, span }));
        }
        let classes: Vec<Symbol> = targets
            .iter()
            .filter_map(|target| match self.instance_answer(value_ty, &[*target]) {
                InstanceAnswer::Subclass(class) => Some(class),
                InstanceAnswer::Always | InstanceAnswer::Never => None,
            })
            .collect();
        if self.is_any_exception(value_ty) {
            // An error the runtime raised without a class is an `Exception`.
            let catches_unclassified = classes.iter().any(|class| self.ctx.krate.symbols.get(*class) == Some("Exception"));
            let kind = ExprKind::PyExceptionCaughtBy { exception: value, classes, catches_unclassified };
            return Ok(body.push_expr(HirExpr { kind, ty: bool_ty, span }));
        }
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
        let told = answer.ok_or_else(|| SmeltError::unsupported(span, UNION_WITH_NONE))?;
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
        if let Some(protocol) = self.tested_protocol(target) {
            return Ok(protocol.targets);
        }
        if let Some(class) = self.library_class_named(target) {
            return Ok(vec![PyInstanceTarget::Class(self.intern_synthesized_name(class.symbol))]);
        }
        // `Outer.Inner`, or a class of an imported module, `shop.Order`.
        if let Some(path) = self.attribute_class(target) {
            return Ok(vec![PyInstanceTarget::Class(self.intern_name(&path))]);
        }
        let Expr::Name(name) = target else {
            return Err(SmeltError::unsupported(span, "isinstance() needs a type name or a tuple of them"));
        };
        let spelled = name.id.as_str();
        if self.is_builtin_exception(spelled)
            && let Some(class) = self.exception_class_chain(spelled).and_then(|chain| chain.into_iter().next())
        {
            return Ok(vec![PyInstanceTarget::Class(self.intern_name(&class))]);
        }
        let builtin_target = match spelled {
            "int" => Some(PyInstanceTarget::Int),
            "float" => Some(PyInstanceTarget::Float),
            "str" => Some(PyInstanceTarget::Str),
            "bool" => Some(PyInstanceTarget::Bool),
            "list" => Some(PyInstanceTarget::List),
            "dict" => Some(PyInstanceTarget::Dict),
            "set" => Some(PyInstanceTarget::Set),
            "frozenset" => Some(PyInstanceTarget::FrozenSet),
            "tuple" => Some(PyInstanceTarget::Tuple),
            "range" => Some(PyInstanceTarget::Range),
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
                (Some(&Type::Class { name, .. }), PyInstanceTarget::Class(class)) if let Some(raised) = self.exception_answer(name, class) => raised,
                (Some(Type::PyInt | Type::Bool), PyInstanceTarget::Int)
                | (Some(Type::Float), PyInstanceTarget::Float)
                | (Some(Type::PyStr), PyInstanceTarget::Str)
                | (Some(Type::Bool), PyInstanceTarget::Bool)
                | (Some(Type::List(_)), PyInstanceTarget::List)
                | (Some(Type::Dict(..)), PyInstanceTarget::Dict)
                | (Some(Type::Set(_)), PyInstanceTarget::Set)
                | (Some(Type::Tuple(_)), PyInstanceTarget::Tuple) => InstanceAnswer::Always,
                (Some(Type::Class { .. }), PyInstanceTarget::Dict) if self.typed_dict_at(member).is_some() => InstanceAnswer::Always,
                (Some(Type::Class { .. }), PyInstanceTarget::Tuple) if self.any_length_item(member).is_some() => InstanceAnswer::Always,
                (Some(Type::Class { .. }), PyInstanceTarget::Range) if self.is_range(member) => InstanceAnswer::Always,
                (Some(Type::Class { .. }), PyInstanceTarget::FrozenSet) if self.frozen_members(member).is_some() => InstanceAnswer::Always,
                // `OrderedDict`, `defaultdict` and `Counter` are subclasses of `dict`.
                (Some(&Type::Class { name, .. }), PyInstanceTarget::Dict)
                    if self.ctx.krate.symbols.get(name).and_then(PyCollectionClass::from_class_name).is_some_and(|class| class != PyCollectionClass::Deque) =>
                {
                    InstanceAnswer::Always
                }
                (Some(Type::Class { .. }), PyInstanceTarget::Int) if self.enum_data(member) == Some(smelt_hir::PyEnumData::Int) => InstanceAnswer::Always,
                (Some(Type::Class { .. }), PyInstanceTarget::Str) if self.enum_data(member) == Some(smelt_hir::PyEnumData::Str) => InstanceAnswer::Always,
                (Some(&Type::Class { name, .. }), PyInstanceTarget::Class(class)) => {
                    if self.class_extends(name, class) {
                        InstanceAnswer::Always
                    } else if self.class_extends(class, name) || self.classes_share_descendant(name, class) || self.is_protocol_value(member) {
                        // A subclass of the tested class, or (with several
                        // bases) a class deriving from both: the object may be
                        // one, so the test checks its runtime class. So does
                        // that of a value held at a protocol.
                        InstanceAnswer::Subclass(class)
                    } else {
                        InstanceAnswer::Never
                    }
                }
                // An `int` slot may hold a member of an `IntEnum`.
                (Some(Type::PyInt), PyInstanceTarget::Class(class)) if self.is_int_member_class(class) => InstanceAnswer::Subclass(class),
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

    /// Whether a value of the exception type `held` is an instance of the
    /// exception class `class`. `None` where the program's class hierarchy
    /// decides: for two classes of the program, and for any other class.
    fn exception_answer(&self, held_class: Symbol, class: Symbol) -> Option<InstanceAnswer> {
        let tested = self.ctx.krate.symbols.get(class)?;
        let held = self.ctx.krate.symbols.get(held_class)?;
        let is_builtin = self.is_builtin_exception(tested);
        if held == smelt_stdlib::PY_EXCEPTION_CLASS_NAME {
            // Every exception has this one type, whatever class it is of.
            let is_exception = is_builtin || self.exception_classes.contains_key(tested);
            return Some(match tested {
                "BaseException" if is_builtin => InstanceAnswer::Always,
                _ if is_exception => InstanceAnswer::Subclass(class),
                _ => InstanceAnswer::Never,
            });
        }
        let chain = self.exception_classes.get(held).filter(|_| is_builtin)?;
        Some(if chain.iter().any(|above| above == tested) { InstanceAnswer::Always } else { InstanceAnswer::Never })
    }

    /// Whether `name` denotes a builtin exception class here.
    fn is_builtin_exception(&self, name: &str) -> bool {
        !self.exception_classes.contains_key(name)
            && !self.module_class_bases.iter().any(|(class, _)| class == name)
            && self.exception_class_chain(name).is_some()
    }

    /// Whether `ty` is the type of an exception of any class.
    fn is_any_exception(&self, ty: TypeId) -> bool {
        matches!(self.ctx.krate.types.get(ty), Some(&Type::Class { name, .. }) if self.ctx.krate.symbols.get(name) == Some(smelt_stdlib::PY_EXCEPTION_CLASS_NAME))
    }

    /// `value` read as the class `target` that a test found it to be of.
    fn read_as_class(&mut self, value: smelt_hir::ExprId, target: TypeId, span: Span, body: &mut Body) -> smelt_hir::ExprId {
        if matches!(self.ctx.krate.types.get(Self::expr_ty(body, value)), Some(Type::PyInt)) && self.enum_data(target).is_some() {
            let member = self.as_object(value, body);
            return body.push_expr(HirExpr { kind: ExprKind::PyValueRead { value: member, target, can_fail: true }, ty: target, span });
        }
        let kind = match self.ctx.krate.types.get(target) {
            // The exception holds the instance.
            Some(&Type::Class { name: class, .. }) if self.is_any_exception(Self::expr_ty(body, value)) => ExprKind::PyExceptionInstance { exception: value, class },
            _ if self.is_protocol_value(Self::expr_ty(body, value)) => ExprKind::PyValueRead { value, target, can_fail: true },
            _ => ExprKind::UnknownCast { value, target },
        };
        body.push_expr(HirExpr { kind, ty: target, span })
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
        if let Expr::Compare(compare) = test
            && let Some(present) = self.typed_dict_contains(compare, body)
        {
            return self.narrowing_facts(&present, body);
        }
        match test {
            Expr::UnaryOp(unary) if unary.op == ruff_python_ast::UnaryOp::Not => {
                let inner = self.narrowing_facts(&unary.operand, body);
                NarrowingFacts { then_facts: inner.else_facts, else_facts: inner.then_facts }
            }
            Expr::BoolOp(bool_op) => self.bool_op_facts(bool_op, body),
            Expr::Call(call) => self.isinstance_facts(call, body).unwrap_or_default(),
            Expr::Compare(compare) => self
                .none_test_facts(compare, body)
                .or_else(|| self.literal_key_comparison(compare, body))
                .or_else(|| self.class_comparison_facts(compare, body))
                .unwrap_or_default(),
            // `None` is falsy, so a truthy value is present. A falsy one may be
            // either `None` or an empty payload, which proves nothing.
            Expr::Name(_) | Expr::Attribute(_) | Expr::Named(_) => {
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
        let mut undecided: Vec<(NarrowKey, Fact)> = Vec::new();
        let mut decided: Option<Vec<(NarrowKey, Fact)>> = None;
        for value in &bool_op.values {
            let proved = self.with_narrowings(&undecided.clone(), |this| this.narrowing_facts(value, body));
            let (all, any) = if is_and { (proved.then_facts, proved.else_facts) } else { (proved.else_facts, proved.then_facts) };
            for name in Self::named_in(value) {
                let stored = self.scope.locals.get(name).copied();
                undecided.retain(|(key, _)| !matches!((key, stored), (NarrowKey::Local(local) | NarrowKey::Field(local, _), Some(target)) if *local == target));
            }
            // What ran after a test may have stored to what it tested.
            if self.runs_program_code(value) {
                for (_, fact) in undecided.iter_mut().chain(decided.iter_mut().flatten()) {
                    fact.is_doubtful = true;
                }
            }
            undecided.extend(all);
            decided = Some(match decided {
                Some(facts) => facts.into_iter().filter(|(key, fact)| any.iter().any(|(other, found)| other == key && found.ty == fact.ty)).collect(),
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
        let is_absent = |side: &Expr| side.is_none_literal_expr() || is_not_implemented(side);
        let (tested, absent) = match (compare.first_operand(), right) {
            (tested, absent) if is_absent(absent) => (tested, absent),
            (absent, tested) if is_absent(absent) => (tested, absent),
            _ => return None,
        };
        // The `None` of an answer that may be `NotImplemented` is inside it.
        let (_, tested_ty) = self.tested_place(tested, body)?;
        if self.declined_payload(tested_ty).1 != is_not_implemented(absent) {
            return None;
        }
        let present = self.present_facts(tested, body)?;
        match op {
            CmpOp::Is => Some(NarrowingFacts { then_facts: Vec::new(), else_facts: present }),
            CmpOp::IsNot => Some(NarrowingFacts { then_facts: present, else_facts: Vec::new() }),
            _ => None,
        }
    }

    /// What a fact about `tested`, a local, a module variable or an attribute of
    /// one, names, and the type it has there.
    fn tested_place(&mut self, written: &Expr, body: &Body) -> Option<(NarrowKey, TypeId)> {
        let key = self.typed_dict_place(written, body);
        let tested = key.as_ref().unwrap_or(written);
        Some(match tested {
            Expr::Name(name) => {
                if let Some((item, ty)) = self.read_module_variable(name.id.as_str()) {
                    (NarrowKey::Global(item), ty)
                } else {
                    let local = *self.scope.locals.get(name.id.as_str())?;
                    (NarrowKey::Local(local), Self::local_ty(body, local))
                }
            }
            Expr::Attribute(attr) => {
                let Expr::Name(name) = attr.value.as_ref() else {
                    return None;
                };
                let field = self.intern_name(attr.attr.as_str());
                if let Some((item, receiver_ty)) = self.module_variable_value(name.id.as_str()) {
                    (NarrowKey::GlobalField(item, field), self.field_type(receiver_ty, field).ok()?)
                } else {
                    let local = *self.scope.locals.get(name.id.as_str())?;
                    let receiver_ty = self.readable_narrowing(local, body).unwrap_or_else(|| Self::local_ty(body, local));
                    (NarrowKey::Field(local, field), self.field_type(receiver_ty, field).ok()?)
                }
            }
            // A test of `(name := value)` is one of the name.
            Expr::Named(named) => return self.tested_place(&named.target, body),
            _ => return None,
        })
    }

    /// The fact that `tested`, a local, a module variable or a field of a local, of an
    /// optional type, is present: it holds the optional's payload.
    fn present_facts(&mut self, tested: &Expr, body: &Body) -> Option<Vec<(NarrowKey, Fact)>> {
        let (key, tested_ty) = self.tested_place(tested, body)?;
        // An earlier test may have proved more than that (`isinstance(value, list) and value`).
        let known_ty = self.scope.narrowed.sure(key).unwrap_or(tested_ty);
        let present = match self.ctx.krate.types.get(known_ty)? {
            Type::Optional(inner, _) => *inner,
            // `None` beside what a test of some members left.
            Type::Union(_) => {
                let mut left = self.flattened_members(known_ty);
                let all = left.len();
                left.retain(|member| !matches!(self.ctx.krate.types.get(*member), Some(Type::None(_))));
                if left.len() == all {
                    return None;
                }
                self.narrowed_member_type(known_ty, &left)?
            }
            _ => return None,
        };
        Some(vec![(key, Fact::sure(present))])
    }

    /// The facts of `isinstance(tested, T)` on a local, a module variable or an
    /// attribute of one, of a class, union or optional type.
    fn isinstance_facts(&mut self, call: &ruff_python_ast::ExprCall, body: &Body) -> Option<NarrowingFacts> {
        let Expr::Name(callee) = call.func.as_ref() else {
            return None;
        };
        if callee.id.as_str() != "isinstance" || self.program_binds_name("isinstance") {
            return None;
        }
        let ([tested, target_ast], []) = (call.arguments.args.as_ref(), call.arguments.keywords.as_ref()) else {
            return None;
        };
        self.instance_facts(tested, target_ast, self.span(call.range()), body)
    }

    /// What `tested` being an instance of what `target_ast` names proves, by a call
    /// of `isinstance` or a class pattern.
    fn instance_facts(&mut self, tested: &Expr, target_ast: &Expr, span: Span, body: &Body) -> Option<NarrowingFacts> {
        let (key, base_ty) = self.tested_place(tested, body)?;
        if self.tests_at_run_time(base_ty) && !self.holds_protocol_value(base_ty) {
            let NarrowKey::Local(local) = key else {
                return None;
            };
            let targets = self.instance_targets(target_ast, span).ok()?;
            let mut then_facts = Vec::new();
            // No target has `None` as an instance, so an optional is present.
            if let Some(&Type::Optional(present, _)) = self.ctx.krate.types.get(base_ty) {
                then_facts.push((key, Fact::sure(present)));
            }
            let found = match targets.as_slice() {
                [target] => self.tested_type(*target),
                // A builtin that has the members is held at no protocol.
                several if several.iter().all(|target| matches!(target, PyInstanceTarget::Class(_))) => self.tested_protocol(target_ast).and_then(|protocol| self.protocol_type(&protocol)).or_else(|| {
                    let types = several.iter().map(|target| self.tested_type(*target)).collect::<Option<Vec<_>>>()?;
                    self.union_from_types(types, span).ok()
                }),
                _ => None,
            };
            then_facts.extend(found.map(|ty| (NarrowKey::Tested(local), Fact::sure(ty))));
            return Some(NarrowingFacts { then_facts, else_facts: Vec::new() });
        }
        if matches!((key, tested), (NarrowKey::Local(_), Expr::Name(name)) if !self.may_be_narrowed(name.id.as_str())) {
            return None;
        }
        let targets = self.instance_targets(target_ast, span).ok()?;
        // A value of a class whose subclass the test names is that subclass
        // where the test holds (`isinstance(shape, Box)` on a `shape: Shape`):
        // a read there is the checked downcast, so the value can flow where a
        // `Box` is expected, as `ty` narrows it.
        if let Some(Type::Class { .. } | Type::PyInt) = self.ctx.krate.types.get(base_ty) {
            self.record_unlowered_ancestry(&[base_ty], &targets);
            let InstanceAnswer::Subclass(class) = self.instance_answer(base_ty, &targets) else {
                return None;
            };
            // One of a protocol keeps its own type too: only what that lacks is
            // read at the protocol's.
            if targets.len() != 1
                && let Some(protocol) = self.tested_protocol(target_ast)
            {
                let found = self.protocol_type(&protocol)?;
                let kept = if let NarrowKey::Local(local) = key { NarrowKey::Tested(local) } else { key };
                return Some(NarrowingFacts { then_facts: vec![(kept, Fact::sure(found))], else_facts: Vec::new() });
            }
            // A builtin exception has the one type every exception has.
            if targets.len() != 1 || self.ctx.krate.symbols.get(class).is_some_and(|name| self.is_builtin_exception(name)) {
                return None;
            }
            let narrowed = self.leaf_type(base_ty, class, span);
            return Some(NarrowingFacts { then_facts: vec![(key, Fact::sure(narrowed))], else_facts: Vec::new() });
        }
        match self.ctx.krate.types.get(base_ty) {
            Some(Type::Optional(..)) => {}
            Some(Type::Union(items))
                if !items.iter().any(|item| matches!(self.ctx.krate.types.get(*item), Some(Type::None(_)))) => {}
            _ => return None,
        }
        // An earlier test may already have ruled members out (`elif`).
        let known_ty = self.scope.narrowed.get(key).unwrap_or(base_ty);
        let members = self.flattened_members(known_ty);
        self.record_unlowered_ancestry(&members, &targets);
        let (passing, failing): (Vec<TypeId>, Vec<TypeId>) =
            members.into_iter().partition(|&member| self.instance_answer(member, &targets) == InstanceAnswer::Always);
        let mut facts = NarrowingFacts::default();
        if let Some(ty) = self.class_below_member(base_ty, &passing, &failing, &targets).or_else(|| self.members_or_below(&passing, &failing, &targets)) {
            facts.then_facts.push((key, Fact::sure(ty)));
        } else if let Some(ty) = self.narrowed_member_type(base_ty, &passing) {
            facts.then_facts.push((key, Fact::sure(ty)));
        }
        if let Some(ty) = self.narrowed_member_type(base_ty, &failing) {
            facts.else_facts.push((key, Fact::sure(ty)));
        }
        Some(facts)
    }

    /// The class that a test for one class proves of the value of a union, or of
    /// one that may be `None`: one below the only member that can hold it
    /// (`Square` of a `Shape | int`).
    fn class_below_member(&mut self, union: TypeId, passing: &[TypeId], failing: &[TypeId], targets: &[PyInstanceTarget]) -> Option<TypeId> {
        if !passing.is_empty() || !matches!(self.ctx.krate.types.get(union), Some(Type::Union(_) | Type::Optional(..))) {
            return None;
        }
        let above = self.members_above(failing, targets);
        let ([PyInstanceTarget::Class(class)], [member]) = (targets, above.as_slice()) else {
            return None;
        };
        if self.ctx.krate.symbols.get(*class).is_some_and(|name| self.is_builtin_exception(name)) {
            return Some(*member);
        }
        Some(self.leaf_type(*member, *class, Span::new(self.file_id, 0, 0)))
    }

    /// The union that a test for several classes proves of a value: the members
    /// `passing` it, and the classes below one of `failing` that it names (`Dog | str`
    /// of an `Animal | str | int`). `None` where none is below one.
    fn members_or_below(&mut self, passing: &[TypeId], failing: &[TypeId], targets: &[PyInstanceTarget]) -> Option<TypeId> {
        let mut found = passing.to_vec();
        for member in self.members_above(failing, targets) {
            for target in targets {
                let InstanceAnswer::Subclass(class) = self.instance_answer(member, &[*target]) else {
                    continue;
                };
                let below = if self.ctx.krate.symbols.get(class).is_some_and(|name| self.is_builtin_exception(name)) { member } else { self.leaf_type(member, class, Span::new(self.file_id, 0, 0)) };
                if !found.contains(&below) {
                    found.push(below);
                }
            }
        }
        match found.as_slice() {
            _ if found.len() == passing.len() => None,
            [only] => Some(*only),
            _ => Some(self.intern_type(Type::Union(found))),
        }
    }

    /// Those of `members` whose value may be an instance of a class in
    /// `targets` below theirs.
    fn members_above(&self, members: &[TypeId], targets: &[PyInstanceTarget]) -> Vec<TypeId> {
        members.iter().copied().filter(|&member| matches!(self.instance_answer(member, targets), InstanceAnswer::Subclass(_))).collect()
    }

    /// Whether only running tells what class a value of type `ty` is of: a type
    /// parameter, a protocol, `Any`, or an optional of one.
    fn tests_at_run_time(&self, ty: TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::TypeParam { .. } | Type::PyValue) => true,
            Some(Type::Optional(inner, _)) => self.tests_at_run_time(*inner),
            _ => self.is_protocol_value(ty),
        }
    }

    /// Whether a value of type `ty` is held at a protocol, which any class with
    /// its members may be of.
    fn is_protocol_value(&self, ty: TypeId) -> bool {
        matches!(self.ctx.krate.types.get(ty), Some(&Type::Class { name, .. }) if self.protocol_members(name).is_some())
    }

    /// Whether a value of type `ty` is, or holds, one held at a protocol.
    fn holds_protocol_value(&self, ty: TypeId) -> bool {
        self.ctx.krate.types.search(ty, |part, kind| {
            if self.is_protocol_value(part) {
                return Step::Found;
            }
            let is_container = matches!(
                kind,
                Type::Optional(..) | Type::Union(_) | Type::List(_) | Type::Set(_) | Type::Tuple(_) | Type::Dict(..)
            );
            if is_container || self.py_collection_item_type(part).is_some() || self.is_read_as_items(part) {
                Step::Into
            } else {
                Step::Past
            }
        })
    }

    /// Whether what a value of type `ty` equals depends on one held at a protocol:
    /// it is or holds one, or is or holds a dataclass that compares one.
    fn compares_protocol_value(&self, ty: TypeId) -> bool {
        let mut seen = HashSet::new();
        let mut pending = vec![ty];
        while let Some(next) = pending.pop() {
            if !seen.insert(next) {
                continue;
            }
            if self.is_protocol_value(next) {
                return true;
            }
            match self.ctx.krate.types.get(next) {
                Some(&Type::Class { name, .. }) => {
                    let compared = |class: &Class| matches!(class.kind, ClassKind::DataclassLike { compared: Some(_), .. });
                    let classes = self.class_mro(name).into_iter().filter_map(|owner| self.class_item_named(owner));
                    pending.extend(classes.filter(|class| compared(class)).flat_map(|class| class.fields.iter().map(|field| field.ty)));
                }
                Some(kind @ (Type::Optional(..) | Type::Union(_) | Type::List(_) | Type::Set(_) | Type::Tuple(_) | Type::Dict(..))) => pending.extend(kind.children()),
                _ => {}
            }
        }
        false
    }

    /// `value` as the object that says what it equals, where one held at a protocol
    /// has a part in that.
    fn compared_object(&mut self, value: smelt_hir::ExprId, body: &mut Body) -> smelt_hir::ExprId {
        if self.compares_protocol_value(Self::expr_ty(body, value)) { self.as_object(value, body) } else { value }
    }

    /// `value`, asked for what no member of a protocol answers (its text, what
    /// it equals), as the object it is where it is held at one.
    fn whole_object(&mut self, value: smelt_hir::ExprId, body: &mut Body) -> smelt_hir::ExprId {
        if !self.holds_protocol_value(Self::expr_ty(body, value)) {
            return value;
        }
        self.as_object(value, body)
    }

    /// `value` as one of no static type.
    fn as_object(&mut self, value: smelt_hir::ExprId, body: &mut Body) -> smelt_hir::ExprId {
        let ty = self.intern_type(Type::PyValue);
        let span = Self::expr_span(body, value);
        body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value }, ty, span })
    }

    /// The type of a value `isinstance` found to be a `target`; `None` for a
    /// container or a generic class, whose items the test says nothing about.
    fn tested_type(&mut self, target: PyInstanceTarget) -> Option<TypeId> {
        let ty = match target {
            PyInstanceTarget::Int => Type::PyInt,
            PyInstanceTarget::Float => Type::Float,
            PyInstanceTarget::Str => Type::PyStr,
            PyInstanceTarget::Bool => Type::Bool,
            PyInstanceTarget::Range => return Some(self.range_type()),
            PyInstanceTarget::Class(class) if self.ctx.krate.symbols.get(class).is_some_and(|name| self.is_builtin_exception(name)) => return Some(self.py_exception_type()),
            PyInstanceTarget::Class(class) => {
                let generic = self.ctx.krate.items.iter().any(
                    |item| matches!(item, Item::Class(found) if found.name == class && !found.type_params.is_empty()),
                );
                if generic {
                    return None;
                }
                Type::Class { name: class, args: Vec::new() }
            }
            PyInstanceTarget::List | PyInstanceTarget::Dict | PyInstanceTarget::Set | PyInstanceTarget::FrozenSet | PyInstanceTarget::Tuple => return None,
        };
        Some(self.intern_type(ty))
    }

    /// The type a value of `local`, a type parameter's or an `Any`, is known to
    /// be of: what an enclosing `isinstance` found, or the builtin type that
    /// bounds the parameter.
    fn found_type(&self, local: smelt_hir::LocalId, body: &Body) -> Option<TypeId> {
        self.scope.narrowed.get(NarrowKey::Tested(local)).or_else(|| self.value_bound(Self::local_ty(body, local)))
    }

    /// `value`, a read of a local, at the type an enclosing `isinstance` found
    /// in it (`NarrowKey::Tested`); any other value as it is.
    fn tested_read(&self, value: smelt_hir::ExprId, body: &mut Body) -> smelt_hir::ExprId {
        let index = usize::try_from(value.0).unwrap_or(usize::MAX);
        let Some(&HirExpr { kind: ExprKind::Local(local), span, .. }) = body.exprs.get(index) else {
            return value;
        };
        let Some(target) = self.found_type(local, body) else {
            return value;
        };
        let can_fail = self.may_differ_from(Self::expr_ty(body, value), target);
        body.push_expr(HirExpr { kind: ExprKind::PyValueRead { value, target, can_fail }, ty: target, span })
    }

    /// `value` for a slot of type `slot`: a slot that takes any value takes it
    /// as it is, and one of a type takes it at the tested type.
    fn tested_read_for(&self, value: smelt_hir::ExprId, slot: TypeId, body: &mut Body) -> smelt_hir::ExprId {
        let ty = Self::expr_ty(body, value);
        let is_static = !self.tests_at_run_time(ty) || self.holds_protocol_value(ty);
        let takes_it = if self.holds_protocol_value(slot) || is_static {
            ty == slot || is_static && (self.is_python_value(slot) || self.type_assignable_to(ty, slot))
        } else {
            self.tests_at_run_time(slot)
        };
        if takes_it { value } else { self.tested_read(value, body) }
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
    fn note_operand_names(&mut self, expr: &Expr, body: &Body) {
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
            Expr::Attribute(attribute) if self.reads_own_member(attribute, body) => return,
            Expr::Attribute(attribute) => vec![&attribute.value],
            Expr::Call(call) => match call.func.as_ref() {
                Expr::Attribute(attribute) if self.reads_own_member(attribute, body) => return,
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
    /// feeds later tests (`elif`); a read takes no more from it than that the
    /// value is present (see [`Self::readable_narrowing`]). `None` when nothing is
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

    /// The narrowed type a read of `local` takes, if any. A fact that is still a union of
    /// several members only rules out the `None` of the local's optional, unless it is one
    /// of them: the read is the whole payload. A local without one is read at its own type.
    fn readable_narrowing(&self, local: smelt_hir::LocalId, body: &Body) -> Option<TypeId> {
        let types = &self.ctx.krate.types;
        let narrowed = self.scope.narrowed.get(NarrowKey::Local(local))?;
        let Some(Type::Union(left)) = types.get(narrowed) else {
            return Some(narrowed);
        };
        match types.get(Self::local_ty(body, local)) {
            Some(&Type::Optional(present, _)) if !left.iter().any(|member| matches!(types.get(*member), Some(Type::None(_)))) => Some(present),
            _ => None,
        }
    }

    /// A read of a narrowed local: the local at its optional's payload type
    /// (the narrowing unwrap), then the union member projected out of it.
    /// One another function may store to is read as a module variable is.
    fn narrowed_local_read(&mut self, local: smelt_hir::LocalId, narrowed: TypeId, span: Span, body: &mut Body) -> smelt_hir::ExprId {
        let mut base_ty = Self::local_ty(body, local);
        if self.is_shared_local(local) && matches!(self.ctx.krate.types.get(base_ty), Some(&Type::Optional(inner, _)) if inner == narrowed) {
            let stored = body.push_expr(HirExpr { kind: ExprKind::Local(local), ty: base_ty, span });
            return self.present_read(stored, (NarrowKey::Local(local), narrowed), span, body);
        }
        if let Some(&Type::Optional(inner, _)) = self.ctx.krate.types.get(base_ty) {
            base_ty = inner;
        }
        let read = body.push_expr(HirExpr { kind: ExprKind::Local(local), ty: base_ty, span });
        self.found_member(read, narrowed, span, body)
    }

    /// `read` at the type `narrowed` that a test found it to be of: a member of
    /// its union, or a class below its own.
    fn found_member(&mut self, read: smelt_hir::ExprId, narrowed: TypeId, span: Span, body: &mut Body) -> smelt_hir::ExprId {
        let base_ty = Self::expr_ty(body, read);
        if base_ty == narrowed {
            return read;
        }
        // A class below a member of the union is read through that member.
        let through = match (self.ctx.krate.types.get(base_ty), self.ctx.krate.types.get(narrowed)) {
            (Some(Type::Union(members)), Some(&Type::Class { name, .. })) if !members.contains(&narrowed) => self.members_above(members, &[PyInstanceTarget::Class(name)]).first().copied(),
            _ => None,
        };
        let member = through.map_or(read, |member| body.push_expr(HirExpr { kind: ExprKind::UnknownCast { value: read, target: member }, ty: member, span }));
        self.read_as_class(member, narrowed, span, body)
    }

    /// A read of `receiver.field` whose field an enclosing `is None` test
    /// narrowed: the field read at its optional type, then its payload.
    fn narrowed_field_read(&mut self, attr: &ruff_python_ast::ExprAttribute, body: &mut Body) -> Option<smelt_hir::ExprId> {
        let key = self.narrowing_key(&Expr::Attribute(attr.clone()))?;
        let narrowed = self.scope.narrowed.get(key)?;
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
        self.special_methods_ran(&[receiver], &[attr.attr.as_str()], body);
        // The payload of the field itself, not a copy of it: a write through the
        // read reaches the object.
        Some(self.stored_read(read, (key, narrowed), span, body))
    }

    /// The value of type `narrowed` that a fact about `key` proved an attribute or
    /// a module variable, read as `stored`, to hold. A call may have stored a value
    /// of another class there since, so the class is asked again after one.
    fn stored_read(&mut self, stored: smelt_hir::ExprId, (key, narrowed): (NarrowKey, TypeId), span: Span, body: &mut Body) -> smelt_hir::ExprId {
        let present = match self.ctx.krate.types.get(Self::expr_ty(body, stored)) {
            Some(&Type::Optional(present, _)) => present,
            _ => Self::expr_ty(body, stored),
        };
        let is_doubtful = self.scope.narrowed.0.get(&key).is_some_and(|fact| fact.is_doubtful);
        if is_doubtful && let Some(read) = self.changed_place_read(stored, (key, present), span, body) {
            return read;
        }
        if present == narrowed {
            return self.present_read(stored, (key, narrowed), span, body);
        }
        if is_doubtful {
            return body.push_expr(HirExpr { kind: ExprKind::PyValueRead { value: stored, target: narrowed, can_fail: true }, ty: narrowed, span });
        }
        let held = if present == Self::expr_ty(body, stored) {
            stored
        } else {
            body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value: stored }, ty: present, span })
        };
        self.found_member(held, narrowed, span, body)
    }

    /// A read of the module variable `name` that an enclosing test or store
    /// proved present: the global, then its payload.
    fn narrowed_global_read(&mut self, name: &str, span: Span, body: &mut Body) -> Option<smelt_hir::ExprId> {
        let (item, ty) = self.read_module_variable(name)?;
        let narrowed = self.scope.narrowed.get(NarrowKey::Global(item))?;
        let value = body.push_expr(HirExpr { kind: ExprKind::GlobalGet { item }, ty, span });
        Some(self.stored_read(value, (NarrowKey::Global(item), narrowed), span, body))
    }

    /// The payload, of type `present`, of the attribute or module variable
    /// `stored` that a fact about `key` proved present. After a call that may
    /// have stored `None` there it is tested again, and raises what `CPython`
    /// raises for the use of a `None`.
    fn present_read(&mut self, stored: smelt_hir::ExprId, (key, present): (NarrowKey, TypeId), span: Span, body: &mut Body) -> smelt_hir::ExprId {
        let payload = body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value: stored }, ty: present, span });
        let is_doubtful = self.scope.narrowed.0.get(&key).is_some_and(|fact| fact.is_doubtful);
        if !is_doubtful || !Self::is_stored_place(stored, body) {
            return payload;
        }
        let (bool_ty, none_ty) = (self.intern_type(Type::Bool), self.intern_type(Type::NULL));
        let none = body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::None), ty: none_ty, span });
        let is_absent = body.push_expr(HirExpr { kind: ExprKind::BinOp { op: BinOp::Eq, lhs: stored, rhs: none }, ty: bool_ty, span });
        let (class, message) = match self.none_uses.get(&span) {
            Some(NoneUse::Attribute(name)) => ("AttributeError", format!("'NoneType' object has no attribute '{name}'")),
            Some(NoneUse::Subscript) => ("TypeError", "'NoneType' object is not subscriptable".to_owned()),
            Some(NoneUse::Length) => ("TypeError", "object of type 'NoneType' has no len()".to_owned()),
            None => ("TypeError", "unsupported operand type(s): 'NoneType'".to_owned()),
        };
        let (block, raise) = (body.push_block(span), body.push_block(span));
        let error = self.builtin_exception_with_message(class, &message, span, body);
        body.push_stmt_to_block(raise, HirStmt::Throw(error));
        body.push_stmt_to_block(block, HirStmt::If { cond: is_absent, then_block: raise, else_block: None });
        Self::block_result(Some(block), payload, body).unwrap_or(payload)
    }

    /// Whether `value` reads an attribute or a variable.
    fn is_stored_place(value: smelt_hir::ExprId, body: &Body) -> bool {
        matches!(Self::expr_kind(body, value), Some(ExprKind::Field { .. } | ExprKind::GlobalGet { .. } | ExprKind::Local(_)))
    }

    /// Notes how `expr` uses a value it takes from an attribute or a module
    /// variable, for the error a `None` there raises.
    fn note_none_use(&mut self, expr: &Expr) {
        let (used, found) = match expr {
            Expr::Attribute(attribute) => (attribute.value.as_ref(), NoneUse::Attribute(attribute.attr.to_string())),
            Expr::Subscript(subscript) => (subscript.value.as_ref(), NoneUse::Subscript),
            Expr::Call(call) => match (call.func.as_ref(), call.arguments.args.as_ref()) {
                (Expr::Name(name), [measured]) if name.id.as_str() == "len" && !self.program_binds_name("len") => (measured, NoneUse::Length),
                (callee, _) => return self.note_none_use(callee),
            },
            _ => return,
        };
        let place = self.span(used.range());
        self.none_uses.insert(place, found);
    }

    /// Whether `call` may run the program's own code: every call but that of a
    /// builtin given no function, and of a method no class of the program has.
    fn may_run_program_code(&self, call: &ruff_python_ast::ExprCall) -> bool {
        // `sorted(xs, key=f)` calls the function it is given.
        if call.arguments.find_keyword("key").is_some() {
            return true;
        }
        match call.func.as_ref() {
            Expr::Name(name) if self.program_binds_name(name.id.as_str()) || matches!(name.id.as_str(), "map" | "filter") => true,
            // `list(map(f, xs))` runs `f`.
            Expr::Name(_) => call.arguments.args.iter().any(|arg| matches!(arg, Expr::Call(inner) if self.may_run_program_code(inner))),
            Expr::Attribute(attribute) => {
                let is_of_module = matches!(attribute.value.as_ref(), Expr::Name(name) if self.import_aliases.contains_key(name.id.as_str()));
                is_of_module || self.program_classes.has_member(attribute.attr.as_str())
            }
            _ => true,
        }
    }

    /// Whether other code of the program may run at `expr` itself.
    fn is_program_step(&self, expr: &Expr) -> bool {
        match expr {
            Expr::Call(call) => self.may_run_program_code(call) || self.is_written(builtin_methods(&call.func)),
            Expr::Await(_) | Expr::Yield(_) | Expr::YieldFrom(_) => true,
            Expr::Compare(compare) => compare.ops.iter().any(|op| self.is_written(comparison_methods(*op))),
            Expr::BinOp(_) => self.is_written(ARITHMETIC_METHODS),
            Expr::UnaryOp(_) if self.is_written(UNARY_METHODS) => true,
            Expr::UnaryOp(_) | Expr::BoolOp(_) | Expr::If(_) => self.is_written(TRUTH_METHODS),
            Expr::FString(_) => self.is_written(TEXT_METHODS),
            Expr::Subscript(_) => self.is_written(ITEM_METHODS),
            Expr::Attribute(attribute) => self.program_classes.writes_property(attribute.attr.as_str()),
            _ => false,
        }
    }

    /// Whether a class of the program writes one of `methods`.
    fn is_written(&self, methods: &[&str]) -> bool {
        methods.iter().any(|method| self.program_classes.has_member(method))
    }

    /// Whether Python may ask a value of type `ty`, or one it holds, by one of
    /// `methods` that the program writes.
    fn may_answer_by(&self, ty: TypeId, methods: &[&str]) -> bool {
        self.ctx.krate.types.search(ty, |_, kind| match kind {
            Type::PyValue | Type::TypeParam { .. } => Step::found(self.is_written(methods)),
            Type::Function(_) => Step::Past,
            Type::Class { name, .. } => {
                let class = self.ctx.krate.symbols.get(*name).unwrap_or_default();
                let below = self.program_classes.hierarchy().below(class);
                let gives = |held: &str| methods.iter().any(|method| self.program_classes.function_giver(held, method).is_some());
                Step::found_or_into(gives(class) || below.iter().any(|held| gives(held)))
            }
            _ => Step::Into,
        })
    }

    /// Notes that Python asked `values` by `methods`, which the program may
    /// write for one of them.
    fn special_methods_ran(&mut self, values: &[smelt_hir::ExprId], methods: &[&str], body: &Body) {
        if values.iter().any(|value| self.may_answer_by(Self::expr_ty(body, *value), methods)) {
            self.program_code_ran();
        }
    }

    /// Whether other code of the program may run while `expr` is evaluated.
    fn runs_program_code(&self, expr: &Expr) -> bool {
        ruff_python_ast::helpers::any_over_expr(expr, |part| self.is_program_step(part))
    }

    /// Notes that code of the program ran since the facts were proved.
    fn program_code_ran(&mut self) {
        self.scope.program_calls = self.scope.program_calls.saturating_add(1);
        self.scope.narrowed.doubt();
    }

    /// Notes what the calls in `stmts` may store, where a loop runs them before
    /// its start is reached again and a handler after some of them.
    fn doubt_after_calls(&mut self, stmts: &[Stmt]) {
        let tests_or_walks = || self.is_written(TRUTH_METHODS) || self.is_written(&["__iter__", "__next__", "__enter__", "__exit__", "__aenter__", "__aexit__"]);
        if ruff_python_ast::helpers::any_over_body(stmts, |expr| self.is_program_step(expr)) || tests_or_walks() {
            self.scope.narrowed.doubt();
        }
    }

    /// `value` as its attribute or module variable holds it, where `value` is
    /// the payload a fact proved in one. A call since the test may have stored
    /// `None` there, so whoever takes `None` as well reads it unnarrowed.
    ///
    /// So is a tuple of any length read as its items ([`Self::items_view`]).
    fn held(&self, given: smelt_hir::ExprId, body: &Body) -> smelt_hir::ExprId {
        let value = self.whole_tuple(given, body);
        let tested = match Self::expr_kind(body, value) {
            Some(ExprKind::Block(block)) => usize::try_from(block.0).ok().and_then(|index| body.blocks.get(index)).and_then(|found| found.tail),
            _ => Some(value),
        };
        let Some(&ExprKind::TypeAssert { value: read }) = tested.and_then(|found| Self::expr_kind(body, found)) else {
            return value;
        };
        let payload = Self::expr_ty(body, value);
        let is_held = Self::is_stored_place(read, body)
            && matches!(self.ctx.krate.types.get(Self::expr_ty(body, read)), Some(&Type::Optional(present, _)) if present == payload);
        if is_held { read } else { value }
    }

    /// An operand of an equality with a value of type `other`: unnarrowed where
    /// that may be `None`, or where the operand may be `None` again.
    fn compared(&self, value: smelt_hir::ExprId, other: TypeId, body: &Body) -> smelt_hir::ExprId {
        let is_tested_again = matches!(Self::expr_kind(body, value), Some(ExprKind::Block(_)));
        if is_tested_again { self.held(value, body) } else { self.held_for(value, other, body) }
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
    fn captured_narrowings(&self, captures: &[ClosureCapture], body: &Body) -> Facts {
        let mut facts = Facts::default();
        for capture in captures {
            let (source, Some(local)) = (capture.source_local, capture.body_local) else {
                continue;
            };
            let name = self.ctx.krate.symbols.get(capture.symbol).unwrap_or_default();
            // An `Any` stored again after the closure is made may hold another
            // class by then, and its operators need no fact.
            if let Some(tested) = self.scope.narrowed.get(NarrowKey::Tested(source))
                && (self.scope.single_binding.contains(name) || !self.holds_python_value(capture.ty))
            {
                facts.prove(&[(NarrowKey::Tested(local), Fact::sure(tested))]);
            }
            if let Some(member) = self.scope.narrowed.get(NarrowKey::Local(source))
                && body.params.contains(&source)
                && self.scope.single_binding.contains(name)
            {
                facts.prove(&[(NarrowKey::Local(local), Fact::sure(member))]);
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
    fn with_narrowings<T>(&mut self, facts: &[(NarrowKey, Fact)], lower: impl FnOnce(&mut Self) -> T) -> T {
        let enclosing = self.scope.narrowed.clone();
        self.scope.narrowed.prove(facts);
        let calls = self.scope.program_calls;
        let result = lower(self);
        self.scope.block_end = std::mem::replace(&mut self.scope.narrowed, enclosing);
        if self.scope.program_calls != calls {
            self.scope.narrowed.doubt();
        }
        result
    }
}
