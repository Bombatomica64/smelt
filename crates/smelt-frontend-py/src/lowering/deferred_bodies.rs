// Two-phase module lowering: declarations first, bodies second.
//
// Python resolves the names a function body reads when the body *runs*, not
// when the `def` statement executes, so a body may construct, annotate, call
// and read the members of any class or function the module defines, wherever
// it is written:
//
//     def make() -> "Point":
//         return Point(1, 2)        # `Point` is defined below
//
//     class Point: ...
//
// Lowering every body in source order cannot see `Point`'s constructor, its
// fields or its methods from `make`. A team porting the module to Rust by hand
// declares all items first (Rust items are order-independent), and so does this
// lowering: while pass 1 declares the module's top-level functions and classes
// (`ModuleBuilder::defer_bodies`), each function's and method's *signature* is
// lowered at once -- its item, parameters, defaults prologue and return type,
// so calls and `super()` aliases resolve against it -- and its statements are
// queued here. `lower_deferred_bodies` then lowers the queued statements, in
// declaration order, once every module-level declaration exists.
//
// Behavioral requirement: each body evaluates exactly the statements it did
// before, in the same order; only *when* the frontend lowers them moves.
// Type requirement: a body reads the same concrete item, field and method types
// it would read had the referenced definition been written first.
//
// Deferral is limited to the plain declaration pass. A definition lowered
// inside temporary capture aliases (`with_capture_aliases`, materialized
// specialization) stays eager, because its body reads aliases that only exist
// while it is declared.

// A body can also name a class of a module that is lowered later: two modules
// that import each other, one of them for its annotations only or inside a
// function.
//
//     if TYPE_CHECKING:
//         from owner import Owner       # `owner` imports this module
//
//     def attach(owner: Owner, report: Report) -> None:
//         owner.report = report
//
// The bodies of such a module wait (`queue_waiting_bodies`) until every module
// it imports has declared its classes, and are then lowered with what names mean
// in the module that writes them (`ModuleBuilder::in_module`).

/// When a function or method declared now lowers its statements.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BodyLowering {
    /// At once, where it is declared.
    Eager,
    /// Queued, after every module-level declaration (pass 1).
    Deferred,
}

/// A declared function or method whose statements are lowered after every
/// module-level declaration (see the module comment).
#[derive(Debug)]
struct DeferredBody {
    /// The source definition (for a stubbed `@abstractmethod`, the stub).
    func: StmtFunctionDef,
    /// The body already pushed for the item, holding its parameter locals and
    /// default-argument prologue; its statements are appended to it.
    body: smelt_hir::BodyId,
    /// The function scope its signature built: parameters, kind, generator.
    scope: FnScope,
    /// The function type parameters in scope for its annotations.
    type_params: ScopedParams,
    /// Their bounds.
    bounds: ParamBounds,
    /// What `Self` stands for in it.
    own_type: Option<TypeAliasDef>,
    /// For a copy of a method another module writes, a class of that module and
    /// the class that has the copy (`lowering/written_names.rs`).
    written_beside: Option<(String, String)>,
    /// The top-level definition it belongs to (the class for a method), which
    /// is recorded as failed when the body does not lower.
    definition: String,
}

/// The bodies of one module that wait for the modules it imports.
#[derive(Debug)]
struct WaitingBodies {
    /// The place of the module among the program's.
    slot: usize,
    /// The modules it imports that were not lowered yet, by name.
    awaited: Vec<String>,
    /// Its imports, wherever they are written.
    imports: Vec<Stmt>,
    /// The bodies.
    bodies: Vec<DeferredBody>,
}

/// Every import statement of `module`, those inside functions included.
fn all_imports(module: &ModModule) -> Vec<Stmt> {
    /// Collects the import statements.
    struct Imports(Vec<Stmt>);
    impl<'a> ruff_python_ast::visitor::Visitor<'a> for Imports {
        fn visit_stmt(&mut self, stmt: &'a Stmt) {
            if matches!(stmt, Stmt::Import(_) | Stmt::ImportFrom(_)) {
                self.0.push(stmt.clone());
            }
            ruff_python_ast::visitor::walk_stmt(self, stmt);
        }
    }
    let mut imports = Imports(Vec::new());
    ruff_python_ast::visitor::Visitor::visit_body(&mut imports, &module.body);
    imports.0
}

impl ModuleBuilder<'_> {
    /// The modules of the program that `imports` name and that are not lowered
    /// yet.
    fn unlowered_modules(&self, imports: &[Stmt]) -> Vec<String> {
        let named = imports.iter().flat_map(|stmt| match stmt {
            Stmt::Import(import) => import.names.iter().map(|alias| alias.name.to_string()).collect::<Vec<_>>(),
            Stmt::ImportFrom(import) => {
                let source = self.resolve_import_from_module(import.module.as_ref().map_or("", |name| name.as_str()), import.level);
                let members = import.names.iter().map(|alias| format!("{source}.{}", alias.name)).collect::<Vec<_>>();
                members.into_iter().chain([source]).collect()
            }
            _ => Vec::new(),
        });
        let own = self.program_module_name();
        let mut modules = named.filter(|name| own.as_ref() != Some(name) && self.program_classes.is_unlowered(name)).collect::<Vec<_>>();
        modules.sort_unstable();
        modules.dedup();
        modules
    }

    /// Let the queued bodies of this module, `module` as it is written, wait for
    /// the modules it imports that are not lowered yet. A function that is
    /// lowered for its calls does not: a call asks what it is.
    fn queue_waiting_bodies(&mut self, module: &ModModule) {
        let imports = all_imports(module);
        let awaited = self.unlowered_modules(&imports);
        if awaited.is_empty() {
            return;
        }
        let queued = std::mem::take(&mut self.deferred_bodies);
        let (open, bodies) = queued.into_iter().partition(|job| self.may_be_copied(&self.instance_key(&job.definition, job.func.name.as_str())));
        self.deferred_bodies = open;
        self.program_classes.waiting.borrow_mut().push(WaitingBodies { slot: self.module_slot, awaited, imports, bodies });
    }

    /// Lower the bodies of earlier modules that waited for this one last.
    fn lower_waiting_bodies(&mut self) {
        let program = std::rc::Rc::clone(&self.program_classes);
        let own = self.program_module_name();
        let ready = {
            let mut waiting = program.waiting.borrow_mut();
            let is_awaited = |name: &String| own.as_ref() != Some(name) && program.is_unlowered(name);
            waiting.extract_if(.., |module| !module.awaited.iter().any(is_awaited)).collect::<Vec<_>>()
        };
        for module in ready {
            let failed = std::mem::take(&mut self.failed_definitions);
            self.in_module(module.slot, |this| {
                this.alias_imported_classes(&module.imports.iter().collect::<Vec<_>>());
                for job in module.bodies {
                    this.lower_deferred_body(job);
                }
            });
            self.failed_definitions = failed;
            program.waiting_errors.borrow_mut().append(&mut self.body_errors);
        }
    }

    /// Give the names that `imports` bind the classes they stand for, of the
    /// modules lowered so far, with the classes nested in them: `O.Inner` after
    /// `from shop import Outer as O`, `shop.Outer.Inner` after `import shop`.
    fn alias_imported_classes(&mut self, imports: &[&Stmt]) {
        for stmt in imports {
            match stmt {
                Stmt::ImportFrom(import) => {
                    let source = self.resolve_import_from_module(import.module.as_ref().map_or("", |name| name.as_str()), import.level);
                    for alias in &import.names {
                        let imported = alias.name.as_str();
                        let local = alias.asname.as_ref().map_or(imported, |name| name.as_str());
                        self.alias_classes_of(&source, |class| {
                            let nested = class.strip_prefix(imported)?;
                            (nested.is_empty() || nested.starts_with('.')).then(|| format!("{local}{nested}"))
                        });
                    }
                }
                Stmt::Import(import) => {
                    for alias in &import.names {
                        let local = alias.asname.as_ref().map_or(alias.name.as_str(), |name| name.as_str());
                        self.alias_classes_of(alias.name.as_str(), |class| class.contains('.').then(|| format!("{local}.{class}")));
                    }
                }
                _ => {}
            }
        }
    }

    /// Give each class of the module `source` the name `named` makes of its own.
    fn alias_classes_of(&mut self, source: &str, named: impl Fn(&str) -> Option<String>) {
        let members = self.ctx.module_namespaces.get(source).into_iter().flatten();
        let classes = members.filter(|(_, item)| matches!(self.item_ref(**item), Item::Class(_)));
        let aliases = classes.filter_map(|(class, item)| Some((named(class)?, *item))).collect::<Vec<_>>();
        self.items.extend(aliases);
    }

    /// Lower the statements of `func` into `fn_body`, the shared tail of an
    /// eager and a deferred function body.
    fn lower_function_statements(
        &mut self,
        func: &StmtFunctionDef,
        fn_body: &mut Body,
    ) -> Result<(), SmeltError> {
        self.declare_forward_functions(&func.body, fn_body)?;
        let body_error = func
            .body
            .iter()
            .find_map(|stmt| self.statement(stmt, fn_body).err());
        if func.is_async {
            fn_body.finish_async();
        }
        body_error.map_or(Ok(()), Err)
    }

    /// Finish a function or method body whose signature was just lowered into
    /// `fn_body` in the current function scope: lower its statements now, or,
    /// while bodies are deferred, return the scope to queue with it.
    fn lower_or_defer_statements(
        &mut self,
        func: &StmtFunctionDef,
        fn_body: &mut Body,
    ) -> Result<Option<FnScope>, SmeltError> {
        if self.defer_bodies == BodyLowering::Deferred {
            return Ok(Some(std::mem::take(&mut self.scope)));
        }
        self.lower_function_statements(func, fn_body)?;
        Ok(None)
    }

    /// Queue the statements of `func`, whose signature was lowered into the
    /// pushed body `body` with the function scope `scope`.
    fn defer_body(
        &mut self,
        func: &StmtFunctionDef,
        body: smelt_hir::BodyId,
        scope: FnScope,
        definition: &str,
    ) {
        let top_level = definition
            .split_once('.')
            .map_or(definition, |(top, _)| top)
            .to_owned();
        self.deferred_bodies.push(DeferredBody {
            func: func.clone(),
            body,
            scope,
            type_params: self.function_type_params.clone(),
            bounds: self.param_bounds.clone(),
            own_type: self.type_aliases.get("Self").cloned(),
            written_beside: None,
            definition: top_level,
        });
    }

    /// Run `lower` with body deferral off: what it declares lowers its body at
    /// once (see the module comment for when that is required).
    fn eagerly<T>(&mut self, lower: impl FnOnce(&mut Self) -> T) -> T {
        let deferring = std::mem::replace(&mut self.defer_bodies, BodyLowering::Eager);
        let result = lower(self);
        self.defer_bodies = deferring;
        result
    }

    /// Lower every queued body, in declaration order, recording a body that
    /// fails as a failed definition and its diagnostic in `errors`.
    fn lower_deferred_bodies(&mut self, errors: &mut Vec<SmeltError>) {
        // A body that only lowers for a call goes first, so a use of the
        // function as a value finds that out.
        let (open, others): (Vec<_>, Vec<_>) = std::mem::take(&mut self.deferred_bodies).into_iter().partition(|job| self.may_be_copied(&self.instance_key(&job.definition, job.func.name.as_str())));
        self.deferred_bodies = open.into_iter().chain(others).collect();
        while !self.deferred_bodies.is_empty() {
            let job = self.deferred_bodies.remove(0);
            self.lower_deferred_body(job);
        }
        errors.append(&mut self.body_errors);
    }

    /// Lower the queued body of the function or method `key` now, when it still
    /// is one: whether it lowers on its own says what a call of it names.
    fn lower_queued_body(&mut self, key: &str) {
        let queued = self.deferred_bodies.iter().position(|job| self.instance_key(&job.definition, job.func.name.as_str()) == key);
        if self.defer_bodies == BodyLowering::Deferred || queued.is_none() {
            return;
        }
        let loops = std::mem::take(&mut self.enclosing_loops);
        let handled = std::mem::take(&mut self.handled_exceptions);
        let purpose = std::mem::replace(&mut self.purpose, LoweringPurpose::Program);
        if let Some(position) = queued {
            let job = self.deferred_bodies.remove(position);
            self.lower_deferred_body(job);
        }
        self.purpose = purpose;
        self.enclosing_loops = loops;
        self.handled_exceptions = handled;
    }

    /// Lower the statements of `job`, whether or not another body is being
    /// lowered.
    fn lower_deferred_body(&mut self, job: DeferredBody) {
        let Ok(index) = usize::try_from(job.body.0) else {
            return;
        };
        let span = self.span(job.func.range);
        let Some(slot) = self.ctx.krate.bodies.get_mut(index) else {
            return;
        };
        let mut fn_body = std::mem::replace(slot, Body::new(None, span));
        let enclosing_params = std::mem::replace(&mut self.function_type_params, job.type_params);
        let enclosing_bounds = std::mem::replace(&mut self.param_bounds, job.bounds);
        let enclosing_scope = std::mem::replace(&mut self.scope, job.scope.clone());
        let enclosing_diagnosis = self.diagnosis.take();
        let enclosing_type = self.type_aliases.get("Self").cloned();
        self.set_own_type(job.own_type);
        let key = self.instance_key(&job.definition, job.func.name.as_str());
        self.own_bodies.insert(key.clone(), job.body);
        let enclosing_body = self.lowering_body.replace(key.clone());
        let mut lower = |this: &mut Self| match &job.written_beside {
            Some((giver, class)) => this.with_names_of(giver, class, |named| named.lower_function_statements(&job.func, &mut fn_body)),
            None => this.lower_function_statements(&job.func, &mut fn_body),
        };
        let failed = lower(self).err().filter(|err| !self.lowers_per_call(&key, err));
        let errors = failed.map(|first| {
            self.scope = job.scope;
            self.every_error(first, lower)
        });
        self.diagnosis = enclosing_diagnosis;
        self.lowering_body = enclosing_body;
        self.set_own_type(enclosing_type);
        self.scope = enclosing_scope;
        self.param_bounds = enclosing_bounds;
        self.function_type_params = enclosing_params;
        if let Some(lowered) = self.ctx.krate.bodies.get_mut(index) {
            *lowered = fn_body;
        }
        if let Some(found) = errors {
            self.failed_definitions.insert(job.definition);
            self.body_errors.extend(found);
        }
    }

    /// Whether `body` is a queued body whose source statements run nothing:
    /// only `pass`, `...` or a docstring, which lower to no statement.
    fn deferred_body_is_empty(&self, body: smelt_hir::BodyId) -> Option<bool> {
        let job = self.deferred_bodies.iter().find(|job| job.body == body)?;
        Some(job.func.body.iter().all(|stmt| match stmt {
            Stmt::Pass(_) => true,
            Stmt::Expr(expr) => matches!(
                expr.value.as_ref(),
                Expr::StringLiteral(_) | Expr::EllipsisLiteral(_)
            ),
            _ => false,
        }))
    }
}
