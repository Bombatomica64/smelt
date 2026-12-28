// Functions, methods, type aliases and type variables of other modules.
// Included into lowering.rs via include!, so this file uses plain comments.
//
//     # kinds.py
//     type Pair[T] = tuple[T, T]
//     def first(pairs: Iterable[Pair[int]]) -> int: ...
//
//     # main.py
//     from kinds import first
//     first({(1, 2)})
//
// A function that is lowered for the types it is called with is lowered in the
// module that writes it, where its names mean what they say, and the call is
// solved in the module that calls it. So each module keeps its definitions when
// it is done (`written_names.rs`), and another one that imports a function sees
// its signature with everything it names spelled out: each type parameter
// declared by the function itself, each alias under a name of its own.

/// Between the name of a function and the place of the module that writes it,
/// where another module calls it.
const IN_MODULE: &str = "__smelt_in_";

/// The module that writes the function `name` and its name there, when it is
/// not the module being lowered.
fn written_elsewhere(name: &str) -> Option<(usize, String)> {
    let (own, rest) = name.split_once(IN_MODULE)?;
    let digits = rest.find(|character: char| !character.is_ascii_digit()).unwrap_or(rest.len());
    let (slot, suffix) = rest.split_at_checked(digits)?;
    Some((slot.parse().ok()?, format!("{own}{suffix}")))
}

/// What a module says of one of its names, for a module that imports it.
#[derive(Default)]
struct ImportedDefinition {
    /// The function's signature.
    function: Option<StmtFunctionDef>,
    /// The type alias.
    alias: Option<TypeAliasDef>,
    /// How a function that the protocol describes is called.
    protocol: Option<LocalCallback>,
    /// The type variable.
    type_var: Option<TypeParamFacts>,
    /// Whether it is a `ParamSpec`.
    is_param_spec: bool,
    /// Whether it is a `TypeVarTuple`.
    is_tuple_param: bool,
    /// The `ParamSpec` of the class.
    spec_class: Option<String>,
    /// The `TypeVarTuple` of the class.
    tuple_class: Option<TupleClass>,
    /// The type alias generic over a `TypeVarTuple`.
    tuple_alias: Option<TupleAlias>,
    /// What the others name.
    named: OutsideNames,
}

/// Names that only the signatures of other modules use.
#[derive(Default)]
struct OutsideNames {
    /// The type aliases.
    aliases: HashMap<String, TypeAliasDef>,
    /// The modules that are not of the program.
    imports: HashMap<String, String>,
}

/// Spells the aliases, the renamed classes and the imported names in an
/// annotation as they are known outside the module.
struct SpelledOut(HashMap<String, String>);

impl ruff_python_ast::visitor::transformer::Transformer for SpelledOut {
    fn visit_expr(&self, expr: &mut Expr) {
        let spelled = dotted_name(expr).and_then(|name| self.0.get(&name));
        if let Some(outside) = spelled.and_then(|name| synthesized_expression(name, expr.range())) {
            *expr = outside;
        } else {
            ruff_python_ast::visitor::transformer::walk_expr(self, expr);
        }
    }
}

/// The statements that run when a module is imported by a checker: those of the
/// module and of `if TYPE_CHECKING:`.
fn import_statements(stmts: &[Stmt]) -> Vec<&Stmt> {
    let mut found = Vec::new();
    for stmt in stmts {
        match stmt {
            Stmt::Import(_) | Stmt::ImportFrom(_) => found.push(stmt),
            Stmt::If(branch) if expr_type_name(&branch.test) == Some("TYPE_CHECKING") => found.extend(import_statements(&branch.body)),
            _ => {}
        }
    }
    found
}

/// `module` as it runs: `if TYPE_CHECKING:` is for checkers only. `None` when
/// it has no such statement.
fn without_checker_blocks(module: &ModModule) -> Option<ModModule> {
    let is_checked = |stmt: &Stmt| matches!(stmt, Stmt::If(branch) if expr_type_name(&branch.test) == Some("TYPE_CHECKING"));
    if !module.body.iter().any(is_checked) {
        return None;
    }
    let mut running = module.clone();
    running.body = module.body.iter().flat_map(|stmt| match stmt {
        Stmt::If(branch) if is_checked(stmt) => branch.elif_else_clauses.first().filter(|clause| clause.test.is_none()).map_or_else(Vec::new, |clause| clause.body.to_vec()),
        other => vec![other.clone()],
    }).collect();
    Some(running)
}

impl ModuleBuilder<'_> {
    /// Take over what the modules that `module` imports say of the names it
    /// imports from them.
    fn collect_imported_definitions(&mut self, module: &ModModule) {
        self.take_special_classes(module);
        for stmt in import_statements(&module.body) {
            match stmt {
                Stmt::ImportFrom(import) => {
                    let written = import.module.as_ref().map_or("", |name| name.as_str());
                    let source = self.resolve_import_from_module(written, import.level);
                    for alias in &import.names {
                        let imported = alias.name.as_str();
                        let local = alias.asname.as_ref().map_or(imported, |name| name.as_str());
                        if let Some(slot) = self.program_classes.slot_of_module(&source) {
                            self.import_definition(slot, imported, local);
                        }
                        self.import_module_definitions(&format!("{source}.{imported}"), local);
                    }
                }
                Stmt::Import(import) => {
                    for alias in &import.names {
                        let local = alias.asname.as_ref().map_or(alias.name.as_str(), |name| name.as_str());
                        self.import_module_definitions(alias.name.as_str(), local);
                    }
                }
                _ => {}
            }
        }
    }

    /// Take over which classes of the modules lowered so far are exceptions,
    /// named tuples and generic over a `TypeVarTuple` or a `ParamSpec`: a value of one needs no import.
    fn take_special_classes(&mut self, module: &ModModule) {
        let own = module.body.iter().filter_map(|stmt| if let Stmt::ClassDef(class) = stmt { Some(class.name.as_str()) } else { None }).collect::<HashSet<_>>();
        let program = std::rc::Rc::clone(&self.program_classes);
        for written in program.modules.borrow().iter().filter(|written| written.is_left) {
            let is_free = |name: &String| !own.contains(name.as_str());
            let known = &written.names.exceptions;
            self.exception_classes.extend(known.classes.iter().filter(|(name, _)| is_free(name)).map(|(name, chain)| (name.clone(), chain.clone())));
            self.exception_constructors.extend(known.constructors.iter().filter(|(name, _)| is_free(name)).map(|(name, made)| (name.clone(), *made)));
            self.exception_args_getters.extend(known.args_getters.iter().filter(|(name, _)| is_free(name)).map(|(name, getter)| (name.clone(), *getter)));
            self.exception_context_getters.extend(known.context_getters.iter().filter(|(name, _)| is_free(name)).map(|(name, getter)| (name.clone(), *getter)));
            self.tuple_classes.extend(written.names.tuple_classes.iter().filter(|(name, _)| is_free(name)).map(|(name, class)| (name.clone(), class.clone())));
            self.spec_classes.extend(written.names.spec_classes.iter().filter(|(name, _)| is_free(name)).map(|(name, spec)| (name.clone(), spec.clone())));
            self.named_tuple_fields.extend(written.names.named_tuple_fields.iter().filter(|(name, _)| is_free(name)).map(|(name, fields)| (name.clone(), fields.clone())));
        }
    }

    /// Take over the definitions of the module `module`, called `local` here:
    /// `local.first` is one.
    fn import_module_definitions(&mut self, module: &str, local: &str) {
        let program = std::rc::Rc::clone(&self.program_classes);
        let Some(slot) = program.slot_of_module(module) else {
            return;
        };
        let names = program.modules.borrow().get(slot).map_or_else(Vec::new, |written| written.names.definitions());
        for name in names {
            self.import_definition(slot, &name, &format!("{local}.{name}"));
        }
    }

    /// Take over what the module at `slot` says of `imported`, as `local`.
    fn import_definition(&mut self, slot: usize, imported: &str, local: &str) {
        let definition = self.in_module(slot, |this| this.exported_definition(imported));
        self.take_names(definition.named);
        if let Some(function) = definition.function {
            self.generic_functions.insert(local.to_owned(), std::rc::Rc::new(function));
        }
        if let Some(alias) = definition.alias {
            self.type_aliases.insert(local.to_owned(), alias);
        }
        if let Some(protocol) = definition.protocol {
            self.callable_protocols.insert(local.to_owned(), protocol);
        }
        if let Some(chain) = self.exception_classes.get(imported).filter(|_| imported != local).cloned() {
            self.exception_classes.insert(local.to_owned(), chain);
        }
        if definition.is_param_spec {
            self.param_specs.insert(local.to_owned());
        }
        if definition.is_tuple_param {
            self.tuple_params.insert(local.to_owned());
        }
        self.spec_classes.extend(definition.spec_class.map(|spec| (local.to_owned(), spec)));
        self.tuple_aliases.extend(definition.tuple_alias.map(|alias| (local.to_owned(), alias)));
        self.tuple_classes.extend(definition.tuple_class.map(|class| (local.to_owned(), class)));
        if let Some(facts) = definition.type_var {
            self.record_type_var(local, facts);
        }
    }

    /// Take over the names that a signature of another module uses.
    fn take_names(&mut self, named: OutsideNames) {
        self.type_aliases.extend(named.aliases);
        self.import_aliases.extend(named.imports);
    }

    /// What this module says of `name`.
    fn exported_definition(&mut self, name: &str) -> ImportedDefinition {
        self.declare_callable_protocol(name);
        let mut definition = ImportedDefinition {
            alias: self.type_aliases.get(name).cloned(),
            protocol: self.callable_protocols.get(name).cloned(),
            is_param_spec: self.param_specs.contains(name),
            is_tuple_param: self.tuple_params.contains(name),
            spec_class: self.spec_classes.get(name).cloned(),
            tuple_class: self.tuple_classes.get(name).cloned(),
            ..ImportedDefinition::default()
        };
        if let Some(function) = self.generic_functions.get(name).cloned() {
            let (spelled, named) = self.spelled_out(&function);
            definition.function = Some(spelled);
            definition.named = named;
        }
        if let Some(mut alias) = self.tuple_aliases.get(name).cloned() {
            let (spelling, named) = self.outside_names([&alias.value], &alias.params);
            ruff_python_ast::visitor::transformer::Transformer::visit_expr(&spelling, &mut alias.value);
            definition.named.aliases.extend(named.aliases);
            definition.named.imports.extend(named.imports);
            definition.tuple_alias = Some(alias);
        }
        if let Some(mut facts) = self.type_var_facts.get(name).cloned() {
            let spelled = self.outside_names(facts.expressions(), &[]);
            facts.transform(&spelled.0);
            definition.named.aliases.extend(spelled.1.aliases);
            definition.named.imports.extend(spelled.1.imports);
            definition.type_var = Some(facts);
        }
        definition
    }

    /// `function` of this module as another one sees it: under a name that says
    /// where it is written, with its type parameters declared and the aliases
    /// it names spelled out, and those aliases.
    fn spelled_out(&mut self, function: &StmtFunctionDef) -> (StmtFunctionDef, OutsideNames) {
        if function.name.as_str().contains(IN_MODULE) {
            let aliases = self.type_aliases.iter().filter(|(name, _)| name.contains(IN_MODULE)).map(|(name, alias)| (name.clone(), alias.clone())).collect();
            let imports = self.import_aliases.iter().filter(|(name, _)| name.contains(IN_MODULE)).map(|(name, module)| (name.clone(), module.clone())).collect();
            return (function.clone(), OutsideNames { aliases, imports });
        }
        let mut spelled = function.clone();
        spelled.name.id = format!("{}{IN_MODULE}{}", function.name, self.module_slot).into();
        spelled.body = synthesized_statements("pass", function.range).into_iter().collect();
        let mut stmt = Stmt::FunctionDef(spelled);
        ruff_python_ast::visitor::transformer::Transformer::visit_stmt(&QuotedAnnotations, &mut stmt);
        let Stmt::FunctionDef(mut outside) = stmt else {
            return (function.clone(), OutsideNames::default());
        };
        let mut params = self.function_type_param_names(function);
        let spec = self.param_spec_of(function);
        if let Some(name) = &spec
            && !params.contains(name)
        {
            params.push(name.clone());
        }
        let tuples = self.tuple_params_of(function);
        let mut facts = self.type_param_facts(&params, function.type_params.as_deref());
        let annotations = outside.parameters.iter().filter_map(|param| param.annotation()).chain(outside.returns.as_deref()).chain(facts.iter().flat_map(TypeParamFacts::expressions)).cloned().collect::<Vec<_>>();
        let (spelling, named) = self.outside_names(annotations.iter(), &params);
        for known in &mut facts {
            known.transform(&spelling);
        }
        let declared = params.iter().map(|name| match name {
            packs if spec.as_ref() == Some(packs) => format!("**{packs}"),
            unpacks if tuples.contains(unpacks) => format!("*{unpacks}"),
            plain => plain.clone(),
        });
        outside.type_params = declared_params(&declared.collect::<Vec<_>>(), facts, function.range);
        let parameters = outside.parameters.as_mut();
        let positional = parameters.posonlyargs.iter_mut().chain(&mut parameters.args).chain(&mut parameters.kwonlyargs).map(|param| &mut param.parameter);
        for param in positional.chain(parameters.vararg.as_deref_mut()).chain(parameters.kwarg.as_deref_mut()) {
            if let Some(annotation) = param.annotation.as_deref_mut() {
                ruff_python_ast::visitor::transformer::Transformer::visit_expr(&spelling, annotation);
            }
        }
        if let Some(returns) = outside.returns.as_deref_mut() {
            ruff_python_ast::visitor::transformer::Transformer::visit_expr(&spelling, returns);
        }
        (outside, named)
    }

    /// How another module spells each alias, renamed class and imported name
    /// that `annotations` name, but for the type parameters `params`, and what
    /// those names are.
    fn outside_names<'a>(&mut self, annotations: impl IntoIterator<Item = &'a Expr>, params: &[String]) -> (SpelledOut, OutsideNames) {
        let mut written = std::collections::BTreeSet::new();
        for annotation in annotations {
            ruff_python_ast::helpers::any_over_expr(annotation, |part| {
                written.extend(dotted_name(part));
                false
            });
        }
        let mut spelled = HashMap::new();
        let mut named = OutsideNames::default();
        for name in written.into_iter().filter(|name| !params.contains(name)) {
            self.declare_callable_protocol(&name);
            if let Some(alias) = self.type_aliases.get(&name) {
                let outside = if name.contains(IN_MODULE) { name.clone() } else { format!("{}{IN_MODULE}{}", name.replace('.', "_"), self.module_slot) };
                named.aliases.insert(outside.clone(), alias.clone());
                spelled.insert(name, outside);
            } else if let Some(class) = self.class_spelled(&name) {
                spelled.insert(name, class);
            } else if !name.contains(IN_MODULE)
                && let Some((module, member)) = self.imported_path(&name)
            {
                let outside = format!("{}{IN_MODULE}", module.replace('.', "_"));
                spelled.insert(name, format!("{outside}.{member}"));
                named.imports.insert(outside, module);
            }
        }
        (SpelledOut(spelled), named)
    }

    /// The module that is not of the program and the member of it that `name`
    /// names here.
    fn imported_path(&self, name: &str) -> Option<(String, String)> {
        let mut parts = name.split('.');
        let root = parts.next()?;
        let path = self.qualified_import_path(root, &parts.collect::<Vec<_>>())?;
        let (module, member) = path.rsplit_once('.')?;
        self.program_classes.slot_of_module(module).is_none().then(|| (module.to_owned(), member.to_owned()))
    }

    /// The name that its own module gives the class that this one calls `name`.
    fn class_spelled(&self, name: &str) -> Option<String> {
        // A nested class has a dot in its own name (`Outer.Inner`).
        let item = match (self.items.get(name), name.rsplit_once('.')) {
            (Some(item), _) => item,
            (None, Some((module, member))) => self.module_namespaces.get(module)?.get(member)?,
            (None, None) => return None,
        };
        match self.item_ref(*item) {
            Item::Class(class) => self.ctx.krate.symbols.get(class.name).map(str::to_owned),
            _ => None,
        }
    }

    /// The function or method that `name` names in this module: `f`, `m` of a
    /// class, or one of its overloads.
    fn definition(&mut self, name: &str) -> Option<StmtFunctionDef> {
        if let Some(function) = self.generic_functions.get(name) {
            return Some(StmtFunctionDef::clone(function));
        }
        if let Some((described, counts)) = name.rsplit_once(ITEMS) {
            return self.form_of_name(described, counts);
        }
        if let Some((described, number)) = name.rsplit_once(FORM) {
            let index = number.parse::<usize>().ok()?.checked_sub(1)?;
            let function = self.definition(described)?;
            let forms = self.overload_forms(described)?;
            return Some(with_overload_form(&function, forms.get(index)?, index));
        }
        let (described, part) = name.rsplit_once(METHOD_OF)?;
        self.function_of_method(part, described)
    }

    /// The method `name` of the program's class `class` as a function of its
    /// instance; see [`Self::function_of_method`].
    fn method_of_program(&mut self, class: &str, name: &str) -> Option<StmtFunctionDef> {
        if self.module_classes.contains_key(class) {
            return self.function_of_method(class, name);
        }
        let slot = self.program_classes.slot_of_class(class)?;
        let (function, named) = self.in_module(slot, |this| {
            let function = this.function_of_method(class, name)?;
            Some(this.spelled_out(&function))
        })?;
        self.take_names(named);
        Some(function)
    }

    /// The copy at `solution` of the function that the module at `slot` calls
    /// `name`, which this module then calls.
    fn instance_elsewhere(&mut self, (slot, name): (usize, &str), solution: &CallSolution) -> Result<String, SmeltError> {
        let classes = solution.classes.values().filter_map(|class| Some((class.clone(), *self.items.get(class)?))).collect::<Vec<_>>();
        let here = self.module_slot;
        let mut known = solution.clone();
        for class in known.classes.values_mut().filter(|class| classes.iter().any(|(given, _)| given == *class)) {
            *class = format!("{class}{IN_MODULE}{here}");
        }
        let missing = SmeltError::unsupported(self.span(TextRange::default()), format!("internal: no function '{name}' to call"));
        let (instance, item) = self.in_module(slot, |this| {
            for (class, given) in classes {
                this.items.insert(format!("{class}{IN_MODULE}{here}"), given);
            }
            let function = this.definition(name).ok_or(missing)?;
            let instance = this.function_instance(&function, &known)?;
            let item = this.items.get(&instance).copied();
            Ok::<_, SmeltError>((instance, item))
        })?;
        self.items.extend(item.map(|made| (instance.clone(), made)));
        Ok(instance)
    }

    /// Whether the function or method `name` runs only as its copies.
    fn runs_per_call(&self, name: &str) -> Option<SmeltError> {
        match written_elsewhere(name) {
            Some((slot, own)) => self.program_classes.modules.borrow().get(slot).and_then(|written| written.names.lowered_per_call.get(&own).cloned()),
            None => self.lowered_per_call.get(name).cloned(),
        }
    }
}

/// The type parameters `params` (`T`, `**P`, `*Ts`), as a `def` declares them.
fn declared_params(params: &[String], facts: Vec<TypeParamFacts>, range: TextRange) -> Option<Box<ruff_python_ast::TypeParams>> {
    if params.is_empty() {
        return None;
    }
    let Some(Stmt::FunctionDef(function)) = synthesized_statements(&format!("def f[{}](): pass", params.join(", ")), range).pop() else {
        return None;
    };
    let mut declared = function.type_params?;
    for (param, known) in declared.type_params.iter_mut().zip(facts) {
        if let ruff_python_ast::TypeParam::TypeVar(variable) = param {
            variable.bound = known.declared_bound(range).map(Box::new);
            variable.default = known.default.map(Box::new);
        }
    }
    Some(declared)
}

impl TypeParamFacts {
    /// The types it names.
    fn expressions(&self) -> impl Iterator<Item = &Expr> {
        self.bound.iter().chain(&self.constraints).chain(&self.default)
    }

    /// Write what `names` spells out in each of them.
    fn transform(&mut self, names: &SpelledOut) {
        for expr in self.bound.iter_mut().chain(&mut self.constraints).chain(&mut self.default) {
            ruff_python_ast::visitor::transformer::Transformer::visit_expr(names, expr);
        }
    }

    /// The bound as a type parameter list writes it: constraints are a tuple.
    fn declared_bound(&self, range: TextRange) -> Option<Expr> {
        if self.constraints.is_empty() {
            return self.bound.clone();
        }
        Some(Expr::Tuple(ruff_python_ast::ExprTuple {
            node_index: ruff_python_ast::AtomicNodeIndex::NONE,
            range,
            elts: self.constraints.clone(),
            ctx: ruff_python_ast::ExprContext::Load,
            parenthesized: true,
        }))
    }
}

impl WrittenNames {
    /// The names that another module may take over.
    fn definitions(&self) -> Vec<String> {
        let mut names = self.generic_functions.keys().chain(self.type_aliases.keys()).chain(self.module_classes.keys()).filter(|name| !name.contains(IN_MODULE) && !name.contains('.')).cloned().collect::<Vec<_>>();
        names.sort_unstable();
        names.dedup();
        names
    }
}

impl ProgramClasses {
    /// The place of the module imported as `module`, once it is lowered.
    fn slot_of_module(&self, module: &str) -> Option<usize> {
        self.modules.borrow().iter().position(|written| written.is_left && written.module == module)
    }

    /// The place of the module that defines the class `class`, once it is
    /// lowered.
    fn slot_of_class(&self, class: &str) -> Option<usize> {
        self.modules.borrow().iter().position(|written| written.is_left && written.classes.iter().any(|own| own == class))
    }

    /// Whether a module lowered so far has overloads.
    fn has_overloads(&self) -> bool {
        self.modules.borrow().iter().any(|written| !written.names.overloads.is_empty())
    }

    /// The error of each function and method of the program that does not lower
    /// on its own and that nothing calls, or that something calls without
    /// saying the types, and of each that waited for another module.
    #[must_use]
    pub fn uncalled_definitions(&self) -> Vec<SmeltError> {
        let modules = self.modules.borrow();
        let made = self.made_copies.borrow();
        let copies = &*made;
        let unused = modules.iter().map(|written| &written.names).enumerate().flat_map(|(slot, names)| {
            let has_copy = move |name: &str| copies.values().any(|copy| copy.slot == slot && copy.name.is_ok() && is_instance_of(&copy.function, name));
            let is_called = move |name: &str| has_copy(name) && !names.uncopied_calls.iter().any(|(_, callee)| callee == name);
            names.lowered_per_call.iter().filter(move |(name, _)| !is_called(name)).map(|(_, error)| error.clone())
        });
        unused.chain(self.waiting_errors.borrow().iter().cloned()).collect()
    }

    /// Whether `module` is one of the program that is not lowered yet.
    fn is_unlowered(&self, module: &str) -> bool {
        self.module_names.values().any(|name| name == module) && self.slot_of_module(module).is_none()
    }
}
