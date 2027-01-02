// Module-level variables as module globals.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// A Python module's top-level `NAME = value` (or `NAME: T = value`) binds a
// name in the module's namespace: every function of the module reads it, a
// function that declares `global NAME` writes it, and another module imports
// it (`from config import LIMIT`), from Python or from TypeScript. A local of
// the module body can do none of that, so such a binding is a module global:
// an `Item::MutableGlobal`, read with `GlobalGet` and written with
// `GlobalSet`, exactly as the TypeScript frontend lifts a module slot.
//
// Functions are lowered (pass 1) before the module body (pass 2), so the
// globals are declared first, in pass 0, from what a statement says without
// lowering it: the annotation's type, or the type of a literal value. The
// value itself is lowered when the module body reaches the statement, into a
// lazy initializer the body touches there, so it runs in source order; a
// literal is stored inline. A binding whose type pass 0 cannot tell stays a
// module-body local, as before.

/// What pass 0 declared for one module variable.
#[derive(Debug, Clone, Copy)]
struct ModuleVariable {
    /// The `Item::MutableGlobal`.
    item: ItemId,
    /// Whether the module body has reached the binding's first assignment.
    reached: bool,
    /// Whether a loop, a branch or another block binds the name before the
    /// top-level statement that declares it does, or the name may be read before
    /// it. No one statement computes its first value then, so every assignment
    /// stores, and the name starts unbound.
    bound_in_a_block: bool,
}

/// The names a module's top-level code binds, functions and classes aside.
///
/// `all` holds every such name; `other` the ones some statement binds
/// otherwise than as the single name target of an assignment, annotated
/// assignment or augmented assignment (a `for` or `with` target, an
/// unpacking, a walrus, a `del`). Only the plain forms have a value of their own,
/// so a name in `other` is made a module global only where a function reads it and
/// each of its stores is known ([`ModuleBuilder::widely_bound_types`]).
#[derive(Default)]
struct ModuleStores<'a> {
    /// Every name bound at module level.
    all: HashSet<&'a str>,
    /// The names bound at module level by a form other than a plain one.
    other: HashSet<&'a str>,
    /// Every plain binding statement of each name, in source order.
    plain: HashMap<&'a str, Vec<&'a Stmt>>,
    /// Every name of an unpacking (`a, b = value`), in source order.
    unpacked: std::collections::BTreeMap<&'a str, Vec<TextRange>>,
    /// Every name of a `for` target that binds names alone.
    looped: HashMap<&'a str, Vec<TextRange>>,
    /// The names bound in a way that says nothing of the value: a `with`, a walrus, a
    /// `del`, an `except`.
    unread: HashSet<&'a str>,
}

/// The names that a lambda or a generator reads, maybe after a later store.
#[derive(Default)]
struct HeldNames<'a>(HashSet<&'a str>);

impl<'a> ruff_python_ast::visitor::Visitor<'a> for HeldNames<'a> {
    fn visit_expr(&mut self, expr: &'a Expr) {
        if matches!(expr, Expr::Lambda(_) | Expr::Generator(_)) {
            let mut read = NamesRead::default();
            read.visit_expr(expr);
            self.0.extend(read.names);
        }
        ruff_python_ast::visitor::walk_expr(self, expr);
    }
}

impl<'a> ModuleStores<'a> {
    /// Record the names of `target`, of a `for`, which binds names alone.
    fn take_loop_target(&mut self, target: &'a Expr) {
        match target {
            Expr::Tuple(tuple) => tuple.elts.iter().for_each(|each| self.take_loop_target(each)),
            Expr::List(list) => list.elts.iter().for_each(|each| self.take_loop_target(each)),
            Expr::Name(name) => {
                self.all.insert(name.id.as_str());
                self.other.insert(name.id.as_str());
                self.looped.entry(name.id.as_str()).or_default().push(name.range);
            }
            _ => {}
        }
    }

    /// Record the names of the unpacking target `target`, which binds names alone.
    fn unpack(&mut self, target: &'a Expr) {
        match target {
            Expr::Tuple(tuple) => tuple.elts.iter().for_each(|each| self.unpack(each)),
            Expr::List(list) => list.elts.iter().for_each(|each| self.unpack(each)),
            Expr::Name(name) => {
                self.all.insert(name.id.as_str());
                self.unpacked.entry(name.id.as_str()).or_default().push(name.range);
            }
            _ => {}
        }
    }
}

impl<'a> ruff_python_ast::visitor::Visitor<'a> for ModuleStores<'a> {
    fn visit_stmt(&mut self, stmt: &'a Stmt) {
        match stmt {
            // Their names are items, and their bodies are other scopes.
            Stmt::FunctionDef(_) | Stmt::ClassDef(_) | Stmt::Import(_) | Stmt::ImportFrom(_) => {}
            Stmt::Assign(assign) if matches!(assign.targets.as_slice(), [Expr::Name(_)]) => {
                if let [Expr::Name(target)] = assign.targets.as_slice() {
                    self.all.insert(target.id.as_str());
                    self.plain.entry(target.id.as_str()).or_default().push(stmt);
                }
                self.visit_expr(&assign.value);
            }
            Stmt::Assign(assign) if matches!(assign.targets.as_slice(), [target] if ModuleBuilder::binds_names(target)) => {
                assign.targets.iter().for_each(|target| self.unpack(target));
                self.visit_expr(&assign.value);
            }
            Stmt::AnnAssign(ann) if matches!(ann.target.as_ref(), Expr::Name(_)) => {
                if let Expr::Name(target) = ann.target.as_ref() {
                    self.all.insert(target.id.as_str());
                    self.plain.entry(target.id.as_str()).or_default().push(stmt);
                }
                if let Some(value) = &ann.value {
                    self.visit_expr(value);
                }
            }
            Stmt::AugAssign(aug) if matches!(aug.target.as_ref(), Expr::Name(_)) => {
                if let Expr::Name(target) = aug.target.as_ref() {
                    self.all.insert(target.id.as_str());
                    self.plain.entry(target.id.as_str()).or_default().push(stmt);
                }
                self.visit_expr(&aug.value);
            }
            Stmt::For(looped) if !looped.is_async && ModuleBuilder::binds_names(&looped.target) => {
                self.take_loop_target(&looped.target);
                self.visit_expr(&looped.iter);
                self.visit_body(&looped.body);
                self.visit_body(&looped.orelse);
            }
            _ => ruff_python_ast::visitor::walk_stmt(self, stmt),
        }
    }

    fn visit_except_handler(&mut self, handler: &'a ExceptHandler) {
        let ExceptHandler::ExceptHandler(except) = handler;
        if let Some(name) = &except.name {
            self.unread.insert(name.as_str());
        }
        ruff_python_ast::visitor::walk_except_handler(self, handler);
    }

    fn visit_expr(&mut self, expr: &'a Expr) {
        if let Expr::Name(name) = expr
            && !matches!(name.ctx, ruff_python_ast::ExprContext::Load)
        {
            self.all.insert(name.id.as_str());
            self.other.insert(name.id.as_str());
            self.unread.insert(name.id.as_str());
        }
        ruff_python_ast::visitor::walk_expr(self, expr);
    }
}

impl ModuleBuilder<'_> {
    /// Pass 0 of [`Self::module`]: declare a module global for every
    /// top-level binding whose type is known before lowering; see the file
    /// header.
    fn declare_module_variables(&mut self, module: &ModModule, hir_module: &mut Module) {
        let defined = module
            .body
            .iter()
            .filter_map(|stmt| match stmt {
                Stmt::FunctionDef(function) => Some(function.name.as_str()),
                Stmt::ClassDef(class) => Some(class.name.as_str()),
                _ => None,
            })
            .collect::<HashSet<_>>();
        let classes = module
            .body
            .iter()
            .filter_map(|stmt| match stmt {
                Stmt::ClassDef(class) => Some(class.name.as_str()),
                _ => None,
            })
            .collect::<HashSet<_>>();
        let mut stores = ModuleStores::default();
        for stmt in &module.body {
            ruff_python_ast::visitor::Visitor::visit_stmt(&mut stores, stmt);
        }
        let early = names_read_early(&module.body);
        self.module_rebound = Self::rebound_names(&stores, &module.body);
        self.module_rebound.extend(early.iter().map(|name| (*name).to_owned()));
        let unpacked = self.unpacked_variable_types(&stores, &module.body);
        stores.other.extend(stores.unpacked.keys().filter(|name| !unpacked.contains_key(*name)));
        let puts = puts_of(&module.body);
        self.scope.puts.clone_from(&puts);
        self.scope.kept_loop_names = kept_loop_names(&module.body);
        // Such a store may make another variable: nothing that runs later reads the first.
        let mut held = HeldNames::default();
        ruff_python_ast::visitor::Visitor::visit_body(&mut held, &module.body);
        let stores_again = module.body.iter().filter_map(|stmt| match stmt {
            Stmt::Assign(assign) => matches!(assign.targets.as_slice(), [Expr::Name(name)] if !held.0.contains(name.id.as_str())).then(|| assign.value.range()),
            _ => None,
        });
        self.scope.straight_stores = stores_again.collect();
        // Candidates in source order: the first plain binding of each name.
        let mut candidates: Vec<(&str, TypeId, &Expr, Option<Literal>, TextRange)> = Vec::new();
        for stmt in &module.body {
            let Some((name, annotation, value)) = Self::module_binding(stmt) else {
                continue;
            };
            if defined.contains(name)
                || stores.other.contains(name)
                || candidates.iter().any(|(seen, ..)| *seen == name)
                || self.module_variables.contains_key(name)
                || (name.starts_with("__") && name.ends_with("__"))
                || is_module_all_assignment(stmt)
                || Self::type_alias_parts(stmt).is_some()
                || type_param_declaration_name(stmt).is_some()
                || matches!(stmt, Stmt::Assign(assign) if self.is_class_constant(assign, &classes))
                || Self::lambda_with_call_metadata(value)
                // It is typed where it is called.
                || annotation.is_none() && value.is_lambda_expr() && self.module_single_binding.contains(name)
            {
                continue;
            }
            let ty = match annotation {
                Some(annotation_expr) => match self.annotation_to_hir(annotation_expr) {
                    Ok(ty) if self.module_single_binding.contains(name) => self.literal_value_type(value).or_else(|| self.resolved_binding_type(stmt)).map_or(ty, |given| self.open_variable_type(annotation_expr, ty, given)),
                    Ok(ty) => ty,
                    Err(_) => continue,
                },
                None => match self.refilled_display_type(value, puts.get(name).map(Vec::as_slice)).or_else(|| self.literal_value_type(value)).or_else(|| self.resolved_binding_type(stmt)).or_else(|| self.rebound_instance_type(stmt, &classes)).or_else(|| self.empty_container_type(value, puts.get(name))) {
                    Some(ty) => {
                        let kept = match stmt {
                            Stmt::Assign(assign) => assign.targets.first().and_then(|target| self.kept_binding(target.range(), ty).ok()),
                            _ => None,
                        };
                        self.with_none_bound_later(kept.unwrap_or(ty), stores.plain.get(name))
                    }
                    None => continue,
                },
            };
            // An unannotated name's type is its first value's; Python lets a
            // later binding change it (`z = 9`, then `z /= 3` is a `float`),
            // which a module-body local follows and a typed global cannot.
            if annotation.is_none()
                && stores.plain.get(name).is_some_and(|bindings| {
                    bindings
                        .iter()
                        .filter(|binding| binding.range() != stmt.range())
                        .any(|binding| !self.rebind_keeps_type(binding, ty))
                })
            {
                continue;
            }
            if unpacked.get(name).is_some_and(|given| *given != ty) {
                stores.other.insert(name);
                continue;
            }
            let literal = Self::scalar_literal(value).filter(|literal| self.literal_has_type(literal, ty));
            candidates.push((name, ty, value, literal, stmt.range()));
        }
        // A global's value lowers in its own initializer, which sees globals,
        // items and builtins but not the module body's locals. So a
        // candidate whose value reads a module-level name that stays a local
        // stays a local itself, until no candidate changes. An instance made
        // once (`app = App()`) is an item.
        let assigned = module.body.iter().filter_map(|stmt| match stmt {
            Stmt::Assign(assign) if self.is_class_constant(assign, &classes) => Some(Self::constructed_constant_shape(assign)?.0),
            _ => None,
        });
        let constants = assigned.collect::<HashSet<_>>();
        loop {
            let of_unpackings = unpacked.keys().copied().filter(|name| !stores.other.contains(name) && !stores.plain.contains_key(name) && !defined.contains(name));
            let globals = candidates.iter().map(|(name, ..)| *name).chain(of_unpackings).chain(constants.iter().copied()).collect::<HashSet<_>>();
            let before = candidates.len();
            candidates.retain(|(_, _, value, literal, _)| {
                literal.is_some() || {
                    let mut read = NamesRead::default();
                    ruff_python_ast::visitor::Visitor::visit_expr(&mut read, value);
                    !read
                        .names
                        .iter()
                        .any(|name| stores.all.contains(name) && !globals.contains(name))
                }
            });
            if candidates.len() == before {
                break;
            }
        }
        let mut declared: Vec<_> = candidates.into_iter().map(|(name, ty, _, literal, range)| (name, ty, literal, range)).collect();
        for (name, ty) in unpacked {
            let is_new = !declared.iter().any(|(known, ..)| *known == name) && !self.module_variables.contains_key(name);
            if is_new && !defined.contains(name) && !stores.other.contains(name) && !stores.plain.contains_key(name) {
                declared.extend(stores.unpacked.get(name).and_then(|ranges| ranges.first()).map(|range| (name, ty, None, *range)));
            }
        }
        let known = declared.iter().map(|(name, ..)| *name).chain(constants).chain(defined).collect::<HashSet<_>>();
        for (name, ty, range) in self.widely_bound_types(&stores, &known, &module.body) {
            stores.looped.entry(name).or_default().insert(0, range);
            declared.push((name, ty, None, range));
        }
        declared.sort_by_key(|(.., range)| range.start());
        for (name, ty, literal, range) in declared {
            let first_plain = stores.plain.get(name).and_then(|bindings| bindings.first()).map(|first| first.range());
            let is_unpacked_before = stores.unpacked.get(name).and_then(|ranges| ranges.first()).is_some_and(|first| first.start() <= range.start());
            let bound_in_a_block = is_unpacked_before || stores.looped.contains_key(name) || early.contains(name) || first_plain.is_some_and(|first| first != range);
            let init = if bound_in_a_block {
                smelt_hir::MutableGlobalInit::Unbound
            } else {
                literal.map_or(smelt_hir::MutableGlobalInit::Pending, smelt_hir::MutableGlobalInit::Literal)
            };
            let span = self.span(range);
            let name_sym = self.intern_name(name);
            let item = self.ctx.krate.push_item(Item::MutableGlobal(smelt_hir::MutableGlobalItem {
                name: name_sym,
                ty,
                init,
                visibility: Visibility::Public,
                span,
            }));
            self.items.insert(name.to_owned(), item);
            self.exports.insert(name.to_owned(), item);
            hir_module.items.push(item);
            self.module_variables.insert(name.to_owned(), ModuleVariable { item, reached: false, bound_in_a_block });
        }
    }

    /// The type of each name that a function or a class reads, or declares `global`, and
    /// that is none of `known`: the values of its stores have several types, or no one
    /// statement makes the first. It holds any of them, with the place of the first store.
    /// A name with a store that says nothing of the value is left out.
    fn widely_bound_types<'a>(&mut self, stores: &ModuleStores<'a>, known: &HashSet<&str>, body: &'a [Stmt]) -> Vec<(&'a str, TypeId, TextRange)> {
        use ruff_python_ast::visitor::Visitor as _;
        let mut inner = FreeNames::default();
        body.iter().filter(|stmt| matches!(stmt, Stmt::FunctionDef(_) | Stmt::ClassDef(_))).for_each(|stmt| inner.visit_stmt(stmt));
        inner.read.extend(Self::name_stores(body).1);
        let mut found = Vec::new();
        for &name in &inner.read {
            if !stores.all.contains(name) || known.contains(name) || stores.unread.contains(name) || self.module_variables.contains_key(name) || self.items.contains_key(name) || name.starts_with("__") {
                continue;
            }
            let (updates, plain): (Vec<&Stmt>, Vec<&Stmt>) = stores.plain.get(name).into_iter().flatten().partition(|stmt| stmt.is_aug_assign_stmt());
            let parts = [stores.unpacked.get(name), stores.looped.get(name)].into_iter().flatten().flatten().collect::<Vec<_>>();
            // What the one statement of a name gives it has a type already, or none that a
            // value has: `T = TypeVar("T")`.
            let is_made_once = parts.is_empty() && plain.len() == 1 && body.iter().any(|stmt| stmt.range() == plain[0].range());
            if is_made_once || plain.iter().any(|stmt| type_param_declaration_name(stmt).is_some()) {
                continue;
            }
            let mut given = plain.into_iter().map(|stmt| (stmt.range(), self.module_store_type(stmt, name))).collect::<Vec<_>>();
            given.extend(parts.into_iter().map(|range| (*range, self.recorded_item_type(range.start()))));
            let Some(first) = given.iter().map(|(range, _)| *range).min_by_key(Ranged::start) else { continue };
            let Some(types) = given.into_iter().map(|(_, ty)| ty).collect::<Option<Vec<_>>>() else { continue };
            // `size += 1` makes an `int` of the one it was.
            if !updates.into_iter().all(|update| types.iter().any(|ty| self.rebind_keeps_type(update, *ty))) {
                continue;
            }
            found.extend(self.put_union(types, self.span(first)).map(|ty| (name, ty, first)));
        }
        found
    }

    /// The type of the value that `stmt`, a plain store of the module's `name`, gives it.
    fn module_store_type(&mut self, stmt: &Stmt, name: &str) -> Option<TypeId> {
        match stmt {
            Stmt::Assign(assign) if !assign.value.is_lambda_expr() => {
                let puts = self.scope.puts.get(name).cloned();
                self.display_item_type(&assign.value)
                    .or_else(|| self.resolved_binding_type(stmt))
                    .or_else(|| self.empty_container_type(&assign.value, puts.as_ref()))
            }
            Stmt::AnnAssign(ann) => self.annotation_to_hir(&ann.annotation).ok(),
            _ => None,
        }
    }

    /// The type of each name that the module's own code binds in an unpacking
    /// (`low, high = limits()`), where every one gives it the same type. A name that
    /// it binds once is a variable of the module, as in `low = limit()`; one that it
    /// binds again stays a local unless a function or a class reads it.
    fn unpacked_variable_types<'a>(&mut self, stores: &ModuleStores<'a>, body: &[Stmt]) -> std::collections::BTreeMap<&'a str, TypeId> {
        use ruff_python_ast::visitor::Visitor as _;
        let mut inner = FreeNames::default();
        body.iter().filter(|stmt| matches!(stmt, Stmt::FunctionDef(_) | Stmt::ClassDef(_))).for_each(|stmt| inner.visit_stmt(stmt));
        let mut types = std::collections::BTreeMap::new();
        for (&name, ranges) in &stores.unpacked {
            if stores.other.contains(name) || !inner.read.contains(name) && (ranges.len() > 1 || stores.plain.contains_key(name)) {
                continue;
            }
            let mut given = ranges.iter().map(|range| self.recorded_item_type(range.start()));
            if let Some(Some(ty)) = given.next()
                && given.all(|other| other == Some(ty))
            {
                types.insert(name, ty);
            }
        }
        types
    }

    /// Whether `assign` is `NAME = Class(...)` for a class of this module or
    /// an imported one: pass 1 makes that a constructed constant
    /// (`constructed_constant_assign`), so pass 0 leaves it alone. Any other
    /// call (`x = float(text)`, `n = helper()`) is an ordinary module variable.
    fn is_class_constant(&self, assign: &StmtAssign, classes: &HashSet<&str>) -> bool {
        let Some((name, call)) = Self::constructed_constant_shape(assign) else {
            return false;
        };
        !self.module_rebound.contains(name) && self.constructs_a_class(call, classes)
    }

    /// Whether `call` constructs a class of this module, one of `classes`, or
    /// an imported one.
    fn constructs_a_class(&self, call: &ruff_python_ast::ExprCall, classes: &HashSet<&str>) -> bool {
        let Some(constructor) = stdlib_dispatch::constructed_constant_constructor(call) else {
            return false;
        };
        classes.contains(constructor)
            || self.items.get(constructor).is_some_and(|&item| matches!(self.item_ref(item), Item::Class(_)))
    }

    /// The names the module's body binds more than once, and those a function
    /// declares `global` and may bind at any call.
    fn rebound_names(stores: &ModuleStores<'_>, body: &[Stmt]) -> HashSet<String> {
        let (_, declared) = Self::name_stores(body);
        let bound_again = stores.plain.iter().filter(|(name, bindings)| bindings.len() > 1 || stores.other.contains(*name) || stores.unpacked.contains_key(*name)).map(|(name, _)| *name);
        bound_again.chain(declared).map(str::to_owned).collect()
    }

    /// The type of a variable whose first value is a `ty`, given its `bindings`:
    /// an instance that a later one replaces with None may be absent.
    fn with_none_bound_later(&mut self, ty: TypeId, bindings: Option<&Vec<&Stmt>>) -> TypeId {
        let is_none = |stmt: &&Stmt| matches!(stmt, Stmt::Assign(assign) if assign.value.is_none_literal_expr());
        let is_instance = matches!(self.ctx.krate.types.get(ty), Some(Type::Class { .. }));
        if is_instance && bindings.is_some_and(|found| found.iter().any(is_none)) {
            self.intern_type(Type::Optional(ty, smelt_hir::Absence::Undefined))
        } else {
            ty
        }
    }

    /// The type of `NAME = Class(...)` whose arguments do not say what the
    /// class is of (`stack = Stack()`), for a name bound again later.
    fn rebound_instance_type(&mut self, stmt: &Stmt, classes: &HashSet<&str>) -> Option<TypeId> {
        let Stmt::Assign(assign) = stmt else {
            return None;
        };
        let (_, call) = Self::constructed_constant_shape(assign)?;
        let is_instance = self.constructs_a_class(call, classes);
        is_instance.then(|| self.annotation_to_hir(&call.func).ok()).flatten()
    }

    /// The type `ty` infers for the value of an unannotated top-level
    /// `NAME = value` that is not a literal (`x = float(text)` is a `float`),
    /// so the binding can be a typed module global every function reads.
    ///
    /// A list, set or dict display is not typed this way: `ty` spells
    /// `[1, 2.5, x]` as `list[float]`, its promotable `float` that admits an
    /// `int`, which as an annotation would turn the `1` into `1.0`. Its items
    /// are, each on its own (`display_item_type`), and a display with one that
    /// has no type stays a module-body local.
    fn resolved_binding_type(&mut self, stmt: &Stmt) -> Option<TypeId> {
        if let Stmt::Assign(assign) = stmt
            && matches!(assign.value.as_ref(), Expr::List(_) | Expr::Set(_) | Expr::Dict(_))
        {
            return None;
        }
        let Some(spelling) = self.resolved_types.module_binding_type_at(stmt.start()).map(str::to_owned) else {
            // One of the names of `a, b = value, other`.
            return self.recorded_item_type(stmt.start());
        };
        self.resolved_spelling_to_hir(&with_callables_written(&spelling).unwrap_or(spelling))
    }

    /// The `(name, annotation, value)` of a top-level `NAME = value` or
    /// `NAME: T = value`.
    fn module_binding(stmt: &Stmt) -> Option<(&str, Option<&Expr>, &Expr)> {
        match stmt {
            Stmt::Assign(assign) => match assign.targets.as_slice() {
                [Expr::Name(target)] => Some((target.id.as_str(), None, &assign.value)),
                _ => None,
            },
            Stmt::AnnAssign(ann) => match (ann.target.as_ref(), ann.value.as_deref()) {
                (Expr::Name(target), Some(value)) => Some((target.id.as_str(), Some(&ann.annotation), value)),
                _ => None,
            },
            _ => None,
        }
    }

    /// The type of a literal value (`3`, `"x"`, `[1, 2]`, `{"a": Task(1)}`), or
    /// `None` when the value is not one or its items disagree.
    fn literal_value_type(&mut self, value: &Expr) -> Option<TypeId> {
        let ty = match value {
            Expr::NumberLiteral(number) => match number.value {
                Number::Int(_) => Type::PyInt,
                Number::Float(_) => Type::Float,
                Number::Complex { .. } => return None,
            },
            Expr::StringLiteral(_) => Type::PyStr,
            Expr::BooleanLiteral(_) => Type::Bool,
            // A signed number (`-3`, `+2.5`) has its literal's type.
            Expr::UnaryOp(unary)
                if matches!(unary.op, ruff_python_ast::UnaryOp::USub | ruff_python_ast::UnaryOp::UAdd)
                    && matches!(unary.operand.as_ref(), Expr::NumberLiteral(_)) =>
            {
                return self.literal_value_type(&unary.operand);
            }
            Expr::List(list) => Type::List(self.literal_items_union(&list.elts)?),
            Expr::Set(set) => Type::Set(self.literal_items_type(&set.elts)?),
            Expr::Tuple(tuple) => Type::Tuple(
                tuple.elts.iter().map(|item| self.display_item_type(item)).collect::<Option<Vec<_>>>()?,
            ),
            Expr::Dict(dict) => {
                let keys = dict.items.iter().map(|item| item.key.as_ref()).collect::<Option<Vec<_>>>()?;
                let values = dict.items.iter().map(|item| &item.value).collect::<Vec<_>>();
                Type::Dict(self.literal_items_type(keys)?, self.literal_items_union(values)?)
            }
            _ => return None,
        };
        Some(self.intern_type(ty))
    }

    /// The type of an item of a display: its literal's, or what `ty` found it to
    /// be (`Task(1)`, `limit * 2`).
    fn display_item_type(&mut self, item: &Expr) -> Option<TypeId> {
        if let Some(literal) = self.literal_value_type(item) {
            return Some(literal);
        }
        if item.is_none_literal_expr() {
            return Some(self.intern_type(Type::UNDEFINED));
        }
        self.recorded_item_type(item.start())
    }

    /// The type that `ty` found for the item of a display, or the name given a part of
    /// a value, that starts at `offset`.
    fn recorded_item_type(&mut self, offset: TextSize) -> Option<TypeId> {
        let spelling = self.resolved_types.display_item_type_at(offset)?.to_owned();
        self.resolved_spelling_to_hir(&with_callables_written(&spelling).unwrap_or(spelling))
    }

    /// The one type every item of a non-empty collection has.
    fn literal_items_type<'expr>(&mut self, items: impl IntoIterator<Item = &'expr Expr>) -> Option<TypeId> {
        let mut found = None;
        for item in items {
            let ty = self.display_item_type(item)?;
            if found.is_some_and(|known| known != ty) {
                return None;
            }
            found = Some(ty);
        }
        found
    }

    /// The union of the types of a non-empty collection's items, the
    /// element type the expression lowering gives the same literal
    /// (`literal_elements_type`): `[1, 2.5]` is `list[int | float]`. Typing it
    /// here keeps `ty`'s spelling out of it, which writes that list as
    /// `list[float]`, its promotable `float` that admits an `int`.
    fn literal_items_union<'expr>(&mut self, items: impl IntoIterator<Item = &'expr Expr>) -> Option<TypeId> {
        let mut types: Vec<TypeId> = Vec::new();
        for item in items {
            let ty = self.display_item_type(item)?;
            if !types.contains(&ty) {
                types.push(ty);
            }
        }
        match types.as_slice() {
            [] => None,
            [only] => Some(*only),
            _ => {
                // Only an internal invariant can fail here; the span is unused then.
                let span = self.span(TextRange::default());
                self.union_from_types(types, span).ok()
            }
        }
    }

    /// A scalar literal value stored inline as a global's initializer.
    fn scalar_literal(value: &Expr) -> Option<Literal> {
        match value {
            Expr::NumberLiteral(number) => match &number.value {
                Number::Int(int) => int.as_i64().map(Literal::Int),
                Number::Float(float) => Some(Literal::Float(*float)),
                Number::Complex { .. } => None,
            },
            Expr::StringLiteral(text) => Some(Literal::String(text.value.to_str().to_owned())),
            Expr::BooleanLiteral(boolean) => Some(Literal::Bool(boolean.value)),
            _ => None,
        }
    }

    /// Whether `literal` is a value of `ty` (`x: float = 3` stores a float).
    fn literal_has_type(&self, literal: &Literal, ty: TypeId) -> bool {
        matches!(
            (literal, self.ctx.krate.types.get(ty)),
            (Literal::Int(_), Some(Type::PyInt))
                | (Literal::Float(_), Some(Type::Float))
                | (Literal::String(_), Some(Type::PyStr))
                | (Literal::Bool(_), Some(Type::Bool))
        )
    }

    /// The module global `name` names where it is written from here: at the
    /// module's top level, or in a function that declared it `global`.
    fn written_module_variable(&self, name: &str) -> Option<ItemId> {
        let variable = self.module_variables.get(name)?;
        (self.scope.kind == FnKind::Module || self.scope.globals.contains(name)).then_some(variable.item)
    }

    /// Whether a later module-level binding of an unannotated name provably
    /// leaves it the type `ty` its first value gave it: a value of that type,
    /// an instance of a class below it, or an augmented assignment that stays in it (`+=`, `-=`,
    /// `*=`, `//=`, `%=` by an `int` literal on an `int`; by a number literal
    /// on a `float`; `+=` of a string or `*=` by an `int` on a `str`). Any
    /// other rebinding may change the type.
    fn rebind_keeps_type(&mut self, binding: &Stmt, ty: TypeId) -> bool {
        let ty_kind = self.ctx.krate.types.get(ty).cloned();
        match binding {
            Stmt::Assign(assign) => {
                let given = self.literal_value_type(&assign.value).or_else(|| self.resolved_binding_type(binding));
                let (held, may_be_none) = match ty_kind {
                    Some(Type::Optional(present, _)) => (present, true),
                    _ => (ty, false),
                };
                let is_instance = matches!(self.ctx.krate.types.get(held), Some(Type::Class { .. }));
                given == Some(ty)
                    || may_be_none && assign.value.is_none_literal_expr()
                    || given.is_some_and(|class| is_instance && self.takes_store(held, class))
            }
            Stmt::AugAssign(aug) => {
                if let Some(class) = self.class_source_name(ty) {
                    return self.program_classes.updates_to_itself(&class, aug.op);
                }
                let operand = match aug.value.as_ref() {
                    Expr::NumberLiteral(number) => match number.value {
                        Number::Int(_) => Some(Type::PyInt),
                        Number::Float(_) => Some(Type::Float),
                        Number::Complex { .. } => None,
                    },
                    Expr::StringLiteral(_) => Some(Type::PyStr),
                    _ => None,
                };
                matches!(
                    (ty_kind, aug.op, operand),
                    (
                        Some(Type::PyInt),
                        Operator::Add | Operator::Sub | Operator::Mult | Operator::FloorDiv | Operator::Mod,
                        Some(Type::PyInt),
                    ) | (
                        Some(Type::Float),
                        Operator::Add
                            | Operator::Sub
                            | Operator::Mult
                            | Operator::Div
                            | Operator::FloorDiv
                            | Operator::Mod,
                        Some(Type::PyInt | Type::Float),
                    ) | (Some(Type::PyStr), Operator::Add, Some(Type::PyStr))
                        | (Some(Type::PyStr), Operator::Mult, Some(Type::PyInt))
                )
            }
            // An annotated rebinding declares the type; a different one is a
            // checker error, not a rebinding.
            _ => true,
        }
    }

    /// Whether `value` is a lambda whose calls need what only its defining
    /// body has: default values (lowered there, once) or `*args`/`**kwargs`
    /// packing. Such a binding stays a module-body local, where its calls
    /// find that metadata; a plain lambda is an ordinary callable global.
    fn lambda_with_call_metadata(value: &Expr) -> bool {
        let Expr::Lambda(lambda) = value else {
            return false;
        };
        lambda.parameters.as_ref().is_some_and(|params| {
            params.vararg.is_some()
                || params.kwarg.is_some()
                || params
                    .posonlyargs
                    .iter()
                    .chain(&params.args)
                    .chain(&params.kwonlyargs)
                    .any(|param| param.default.is_some())
        })
    }

    /// Lower `NAME = value` (or `NAME: T = value`) to a module global, or
    /// `None` when `name` is not one written from here.
    ///
    /// The module body's first assignment of a global with a pending
    /// initializer becomes that initializer, touched here so it runs in source
    /// order; every other write stores with `GlobalSet`. The first one in a
    /// block (`for n in ns: made = Made(n)`) may run again or not at all, so
    /// it stores too.
    #[expect(clippy::too_many_arguments, reason = "the binding, its value and where the write goes")]
    fn module_variable_assign(
        &mut self,
        name: &str,
        value: &Expr,
        stmt_range: TextRange,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Option<Result<(), SmeltError>> {
        let item = self.written_module_variable(name)?;
        let span = self.span(stmt_range);
        let Item::MutableGlobal(global) = self.item_ref(item) else {
            return None;
        };
        let (ty, pending) = (global.ty, matches!(global.init, smelt_hir::MutableGlobalInit::Pending));
        let first = self.scope.kind == FnKind::Module && self.module_variables.get(name).is_some_and(|variable| !variable.reached);
        if first {
            if let Some(variable) = self.module_variables.get_mut(name) {
                variable.reached = true;
            }
            if !self.module_variables.get(name).is_some_and(|variable| variable.bound_in_a_block) {
                // A literal initializer already is the value.
                return Some(if pending { self.module_variable_initializer(name, item, ty, value, span, body, block) } else { Ok(()) });
            }
        }
        let stored = match self.expression_with_hint(value, body, Some(ty)) {
            Ok(stored) => stored,
            Err(error) => return Some(Err(error)),
        };
        let set = body.push_expr(HirExpr { kind: ExprKind::GlobalSet { item, value: stored }, ty, span });
        body.push_stmt_to_block(block, HirStmt::Expr(set));
        Some(Ok(()))
    }

    /// Lower a global's first value into its lazy initializer and touch the
    /// global at the statement, so the value is computed in source order.
    #[expect(clippy::too_many_arguments, reason = "the binding, its global and where the touch goes")]
    fn module_variable_initializer(
        &mut self,
        name: &str,
        item: ItemId,
        ty: TypeId,
        value: &Expr,
        span: Span,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        let mut init_body = Body::new(None, span);
        let lowered = self.with_fn_scope(FnKind::Sync, |this| this.expression_with_hint(value, &mut init_body, Some(ty)))?;
        init_body.push_stmt(HirStmt::Return(Some(lowered)));
        self.set_initializer(name, item, ty, init_body);
        let unit = self.intern_type(Type::UNDEFINED);
        let touch = body.push_expr(HirExpr { kind: ExprKind::GlobalGet { item }, ty: unit, span });
        body.push_stmt_to_block(block, HirStmt::Expr(touch));
        Ok(())
    }

    /// Make `init_body`, which returns a `ty`, the lazy initializer of the
    /// global `item`.
    fn set_initializer(&mut self, name: &str, item: ItemId, ty: TypeId, init_body: Body) {
        let span = match self.item_ref(item) {
            Item::MutableGlobal(global) => global.span,
            _ => return,
        };
        let body_id = self.ctx.krate.push_body(init_body);
        let init_name = self.intern_synthesized_name(&format!("smelt_global_init${name}${}", item.0));
        let init_item = self.ctx.krate.push_item(Item::Function(Function {
            name: init_name,
            span,
            type_params: Vec::new(),
            params: Vec::new(),
            rest: None,
            required_params: Some(0),
            length: None,
            return_ty: ty,
            is_async: false,
            is_test: false,
            body: Some(body_id),
            owner: FunctionOwner::Module,
        }));
        if let Some(Item::MutableGlobal(global)) =
            self.ctx.krate.items.get_mut(usize::try_from(item.0).unwrap_or(usize::MAX))
        {
            global.init = smelt_hir::MutableGlobalInit::Initializer(init_item);
        }
        self.pending_module_items.push(init_item);
    }

    /// Lower `NAME op= value` on a module global written from here, or `None`.
    fn module_variable_aug_assign(
        &mut self,
        aug: &StmtAugAssign,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Option<Result<(), SmeltError>> {
        let Expr::Name(target) = aug.target.as_ref() else {
            return None;
        };
        let item = self.written_module_variable(target.id.as_str())?;
        let Item::MutableGlobal(global) = self.item_ref(item) else {
            return None;
        };
        let ty = global.ty;
        Some(self.global_aug_assign(item, ty, aug, "module variable", body, block))
    }

    /// Lower `target op= value` on the global `item` of type `ty` (a module
    /// variable or a class variable, named `what` in diagnostics): read it,
    /// apply the operator Python's way, store the result back.
    #[expect(clippy::too_many_arguments, reason = "the global, its type, the statement and where the store goes")]
    fn global_aug_assign(
        &mut self,
        item: ItemId,
        ty: TypeId,
        aug: &StmtAugAssign,
        what: &str,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        let span = self.span(aug.range);
        let held = body.push_expr(HirExpr { kind: ExprKind::GlobalGet { item }, ty, span });
        // One proved present is changed as what it holds.
        let key = NarrowKey::Global(item);
        let current = self.scope.narrowed.get(key).map_or(held, |proved| self.stored_read(held, (key, proved), span, body));
        if let Some(value) = self.augmented_value((current, what), aug, body, block)? {
            let set = body.push_expr(HirExpr { kind: ExprKind::GlobalSet { item, value }, ty, span });
            body.push_stmt_to_block(block, HirStmt::Expr(set));
        }
        Ok(())
    }

    /// The value `aug` gives a module global or a class variable (`what`) that
    /// holds `current`, or `None` when it updates that in place, in `block`.
    fn augmented_value(
        &mut self,
        (current, what): (smelt_hir::ExprId, &str),
        aug: &StmtAugAssign,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let span = self.span(aug.range);
        let ty = Self::expr_ty(body, current);
        self.note_operand(&aug.value);
        let rhs = self.updating_value(&aug.value, ty, body)?;
        let in_place = !self.is_reflected_by(aug.op, rhs, body);
        if in_place && self.in_place_update(aug.op, (current, rhs), body, (span, block))? {
            return Ok(None);
        }
        if let Some(frozen) = self.frozen_set_update(aug.op, current, rhs, span, body)? {
            return Ok(Some(frozen));
        }
        let op = Self::python_arithmetic_op(aug.op).ok_or_else(|| {
            SmeltError::unsupported(span, format!("augmented assignment operator '{:?}' is not supported", aug.op))
        })?;
        let compound = match self.library_operator(aug.op, current, rhs, span, body)? {
            Some(answer) => answer,
            None => match self.dynamic_arithmetic(op, true, current, rhs, span, body) {
                Some(dynamic) => self.at_dynamic_slot(dynamic, ty, body)?,
                None => self.updated_value(op, (current, rhs), span, body)?,
            },
        };
        let held = self.read_at_type(compound, ty, body)?;
        let refused = || SmeltError::unsupported(span, format!("this augmented assignment changes the type of a {what}; declare its wider type"));
        held.ok_or_else(refused).map(Some)
    }

    /// `global NAME, …` in a function: later writes of those names store the
    /// module globals. A name that is not a module global Smelt declared is a
    /// named blocker, never a silently local write.
    fn global_statement(&mut self, global: &ruff_python_ast::StmtGlobal) -> Result<(), SmeltError> {
        for name in &global.names {
            if !self.module_variables.contains_key(name.as_str()) {
                return Err(SmeltError::unsupported(
                    self.span(global.range),
                    format!(
                        "`global {name}` names no module variable Smelt can type; annotate its module-level assignment"
                    ),
                ));
            }
            self.scope.globals.insert(name.as_str().to_owned());
        }
        Ok(())
    }
}
