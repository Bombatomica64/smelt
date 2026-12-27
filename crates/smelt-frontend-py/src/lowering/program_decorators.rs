// What the decorators of a program are: the functions, classes and instances
// that its modules write.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// `@d` lowers as `f = d(f)` when the program types `d`
// (`lowering/decorated_functions.rs`), and otherwise runs when the program is
// built (`lowering/specialization.rs`). Both sides ask this table, so that no
// decorator runs twice, or never.

/// What a decorator may be called by in one module, and what the program says
/// of it.
#[derive(Default, Clone)]
struct ModuleDecorators {
    /// The functions, by name; a method of a module's instance `app` as
    /// `app.route`, without its `self`; a module's own as `lib.f`.
    functions: ModuleFunctions,
    /// The classes and the instances with a `__call__`, whose types say what
    /// calling one answers.
    callables: HashSet<String>,
}

impl ModuleDecorators {
    /// Whether the program types what the decorator `expr` answers.
    fn is_typed(&self, expr: &Expr) -> bool {
        match expr {
            Expr::Call(call) => self.is_typed(&call.func),
            _ => dotted_name(expr).is_some_and(|name| self.callables.contains(&name) || self.functions.get(&name).is_some_and(|function| is_typed_function(function))),
        }
    }
}

/// Whether `function` writes the type of each parameter and of its answer, and
/// none is `Any`.
fn is_typed_function(function: &StmtFunctionDef) -> bool {
    let is_type = |annotation: Option<&Expr>| annotation.is_some_and(|written| expr_type_name(written) != Some("Any"));
    !function.is_async && function.decorator_list.is_empty() && is_type(function.returns.as_deref()) && function.parameters.iter().all(|param| is_type(param.annotation()))
}

/// The decorators that each module of a program may name.
#[derive(Debug, Default)]
pub struct ProgramDecorators {
    /// The modules, by the name each is imported by.
    modules: HashMap<String, DecoratorModule>,
}

/// A module, as far as its decorators go.
#[derive(Debug)]
struct DecoratorModule {
    /// What it writes, by name.
    definitions: std::collections::BTreeMap<String, DecoratorDefinition>,
    /// Its imports.
    imports: Vec<Stmt>,
    /// Whether it is a package's `__init__`.
    is_package: bool,
}

/// One name of a module that may stand in a decorator.
#[derive(Clone, Debug)]
enum DecoratorDefinition {
    /// A function.
    Function(std::rc::Rc<StmtFunctionDef>),
    /// A class.
    Class(std::rc::Rc<StmtClassDef>),
    /// A variable that the module sets once, to an instance of the class
    /// written so.
    Instance(String),
}

impl DecoratorModule {
    /// What the module of `body` writes.
    fn of(mut body: Vec<Stmt>, is_package: bool) -> Self {
        let imports = import_statements(&body).into_iter().cloned().collect();
        for stmt in &mut body {
            ruff_python_ast::visitor::transformer::Transformer::visit_stmt(&QuotedAnnotations, stmt);
        }
        let mut definitions = std::collections::BTreeMap::new();
        let mut stored = HashSet::new();
        for stmt in &body {
            let Some((name, definition)) = decorator_definition(stmt) else {
                continue;
            };
            if stored.insert(name.clone()) {
                definitions.extend(definition.map(|written| (name, written)));
            } else {
                definitions.remove(&name);
            }
        }
        Self { definitions, imports, is_package }
    }
}

/// The name that `stmt` binds, with what it is when it may be a decorator.
fn decorator_definition(stmt: &Stmt) -> Option<(String, Option<DecoratorDefinition>)> {
    let instance = |target: &Expr, value: Option<&Expr>| {
        let name = target.as_name_expr()?.id.to_string();
        let made = value.and_then(Expr::as_call_expr).and_then(|call| dotted_name(match call.func.as_ref() {
            // `Event[str]("saved")`.
            Expr::Subscript(subscript) => &subscript.value,
            other => other,
        }));
        Some((name, made.map(DecoratorDefinition::Instance)))
    };
    match stmt {
        Stmt::FunctionDef(function) => {
            let written = function.decorator_list.is_empty().then(|| DecoratorDefinition::Function(std::rc::Rc::new(function.clone())));
            Some((function.name.to_string(), written))
        }
        Stmt::ClassDef(class) => Some((class.name.to_string(), Some(DecoratorDefinition::Class(std::rc::Rc::new(class.clone()))))),
        Stmt::Assign(assign) => match assign.targets.as_slice() {
            [target] => instance(target, Some(&assign.value)),
            _ => None,
        },
        Stmt::AnnAssign(assign) => instance(&assign.target, assign.value.as_deref()),
        _ => None,
    }
}

impl ProgramDecorators {
    /// Read the modules, each the name it is imported by, whether it is a
    /// package's `__init__`, and its source. One that does not parse is
    /// skipped: its own lowering reports the error.
    #[must_use]
    pub fn read<'source>(sources: impl IntoIterator<Item = (String, bool, &'source str)>) -> Self {
        let modules = sources.into_iter().filter_map(|(name, is_package, source)| {
            let parsed = ruff_python_parser::parse_module(source).ok()?;
            Some((name, DecoratorModule::of(parsed.into_syntax().body.into_iter().collect(), is_package)))
        });
        Self { modules: modules.collect() }
    }

    /// `source`, the module `name`, without the decorators that lower as
    /// ordinary code. Every other character keeps its place.
    #[must_use]
    pub fn without_typed(&self, name: Option<&str>, source: &str) -> String {
        let Ok(parsed) = ruff_python_parser::parse_module(source) else {
            return source.to_owned();
        };
        let body = &parsed.syntax().body;
        let decorators = self.of_module(name, body);
        let mut kept = source.to_owned();
        let mut nested = NestedDecorators::default();
        ruff_python_ast::visitor::Visitor::visit_body(&mut nested, body);
        let typed = body.iter().flat_map(|stmt| typed_decorated(stmt, &decorators)).flat_map(|function| &function.decorator_list).map(|decorator| decorator.range);
        for decorator in typed.chain(nested.ranges) {
            let range = std::ops::Range::<usize>::from(decorator);
            let blank = source.get(range.clone()).unwrap_or_default().chars().map(|character| if character == '\n' { "\n".to_owned() } else { " ".repeat(character.len_utf8()) }).collect::<String>();
            kept.replace_range(range, &blank);
        }
        kept
    }

    /// What the module `name`, written as `body`, may name in a decorator. A
    /// module that the program does not list has only its own.
    fn of_module(&self, name: Option<&str>, body: &[Stmt]) -> ModuleDecorators {
        if let Some(module) = name.filter(|known| self.modules.contains_key(*known)) {
            return self.visible(module);
        }
        let alone = Self { modules: std::iter::once((String::new(), DecoratorModule::of(body.to_vec(), false))).collect() };
        alone.visible("")
    }

    /// What the listed module `name` writes and imports.
    fn visible(&self, name: &str) -> ModuleDecorators {
        let mut found = ModuleDecorators::default();
        let Some(module) = self.modules.get(name) else {
            return found;
        };
        for (source, member, local) in module.imports.iter().flat_map(|stmt| imported_names(stmt, name, module.is_package)) {
            if let Some((home, definition)) = member.as_ref().and_then(|imported| self.definition(&source, imported, &mut Vec::new())) {
                self.add(&mut found, &home, &local, &definition);
            }
            let whole = member.map_or_else(|| source.clone(), |imported| format!("{source}.{imported}"));
            for (own, definition) in self.modules.get(&whole).into_iter().flat_map(|other| &other.definitions) {
                self.add(&mut found, &whole, &format!("{local}.{own}"), definition);
            }
        }
        for (own, definition) in &module.definitions {
            self.add(&mut found, name, own, definition);
        }
        found
    }

    /// Add `definition`, written in the module `home`, as `local`.
    fn add(&self, found: &mut ModuleDecorators, home: &str, local: &str, definition: &DecoratorDefinition) {
        match definition {
            DecoratorDefinition::Function(function) => {
                found.functions.insert(local.to_owned(), std::rc::Rc::clone(function));
            }
            DecoratorDefinition::Class(class) => {
                let methods = self.methods(home, class);
                let is_made = methods.as_ref().is_some_and(|known| !known.contains_key("__new__") && known.get("__init__").is_none_or(|init| init.parameters.iter().skip(1).all(|param| param.annotation().is_some())));
                if is_made {
                    found.callables.insert(local.to_owned());
                }
            }
            DecoratorDefinition::Instance(written) => {
                let Some((writer, DecoratorDefinition::Class(class))) = self.definition(home, written, &mut Vec::new()) else {
                    return;
                };
                let methods = self.methods(&writer, &class).unwrap_or_default();
                if methods.contains_key("__call__") {
                    found.callables.insert(local.to_owned());
                }
                found.functions.extend(methods.into_iter().filter_map(|(name, method)| Some((format!("{local}.{name}"), std::rc::Rc::new(bound_method(&class, &method)?)))));
            }
        }
    }

    /// The methods of `class`, written in the module `home`, and of its bases,
    /// by name. `None` when a base is not of the program, or the class has a
    /// metaclass.
    fn methods(&self, home: &str, class: &StmtClassDef) -> Option<HashMap<String, StmtFunctionDef>> {
        let mut found = HashMap::new();
        for base in class.bases().iter().rev() {
            let named = if let Expr::Subscript(subscript) = base { &subscript.value } else { base };
            if matches!(expr_type_name(named), Some("Generic" | "Protocol" | "object")) {
                continue;
            }
            let (within, DecoratorDefinition::Class(above)) = self.definition(home, &dotted_name(named)?, &mut Vec::new())? else {
                return None;
            };
            if std::ptr::eq(above.as_ref(), class) {
                return None;
            }
            found.extend(self.methods(&within, &above)?);
        }
        if !class.keywords().is_empty() {
            return None;
        }
        found.extend(class.body.iter().filter_map(Stmt::as_function_def_stmt).map(|method| (method.name.to_string(), method.clone())));
        Some(found)
    }

    /// What `member` of the module `name` is, with the module that writes it:
    /// this one, or the one it is imported from. `seen` are the places looked
    /// at.
    fn definition(&self, name: &str, member: &str, seen: &mut Vec<(String, String)>) -> Option<(String, DecoratorDefinition)> {
        let place = (name.to_owned(), member.to_owned());
        if seen.contains(&place) {
            return None;
        }
        seen.push(place);
        let module = self.modules.get(name)?;
        if let Some(own) = module.definitions.get(member) {
            return Some((name.to_owned(), own.clone()));
        }
        let imports = module.imports.iter().flat_map(|stmt| imported_names(stmt, name, module.is_package)).collect::<Vec<_>>();
        imports.into_iter().find_map(|(source, imported, local)| {
            if let Some(written) = imported.as_ref().filter(|_| local == member) {
                return self.definition(&source, written, seen);
            }
            // `lib.Registry`.
            let rest = member.strip_prefix(local.as_str())?.strip_prefix('.')?;
            let whole = imported.map_or_else(|| source.clone(), |written| format!("{source}.{written}"));
            self.definition(&whole, rest, seen)
        })
    }
}

/// The method `method` of an instance of `class` as the function it is called
/// as: without its receiver, generic over what the class is generic over too.
/// `None` when it takes no receiver, or is decorated.
fn bound_method(class: &StmtClassDef, method: &StmtFunctionDef) -> Option<StmtFunctionDef> {
    if !method.decorator_list.is_empty() {
        return None;
    }
    let mut function = method.clone();
    let parameters = function.parameters.as_mut();
    let list = if parameters.posonlyargs.is_empty() { &mut parameters.args } else { &mut parameters.posonlyargs };
    if list.is_empty() {
        return None;
    }
    list.remove(0);
    let own = class.type_params.iter().chain(&method.type_params).flat_map(|params| params.iter()).map(|param| param.name().to_string());
    let based = class.bases().iter().filter_map(Expr::as_subscript_expr).flat_map(|base| match base.slice.as_ref() {
        Expr::Tuple(tuple) => tuple.elts.clone(),
        single => vec![single.clone()],
    });
    let written = based.filter_map(|argument| Some(argument.as_name_expr()?.id.to_string()));
    let names = own.chain(written).collect::<std::collections::BTreeSet<_>>().into_iter().collect::<Vec<_>>();
    if !names.is_empty() {
        let mut generic = synthesized_statements(&format!("def f[{}](): pass", names.join(", ")), method.range);
        if let Some(Stmt::FunctionDef(form)) = generic.first_mut() {
            function.type_params = form.type_params.take();
        }
    }
    Some(function)
}

/// What `stmt` imports in the module `within`: of each name the module it comes
/// from, the member of it when it is one, and what it is called.
fn imported_names(stmt: &Stmt, within: &str, is_package: bool) -> Vec<(String, Option<String>, String)> {
    match stmt {
        Stmt::ImportFrom(import) => {
            let written = import.module.as_ref().map_or("", |name| name.as_str());
            let source = if import.level == 0 { written.to_owned() } else { relative_module(within, is_package, written, import.level) };
            import.names.iter().map(|alias| (source.clone(), Some(alias.name.to_string()), alias.asname.as_ref().unwrap_or(&alias.name).to_string())).collect()
        }
        Stmt::Import(import) => import.names.iter().map(|alias| (alias.name.to_string(), None, alias.asname.as_ref().unwrap_or(&alias.name).to_string())).collect(),
        _ => Vec::new(),
    }
}

/// The module that `written`, after `level` dots, names in the module `within`.
/// One dot is the module's own package, each further one the package around it.
pub(crate) fn relative_module(within: &str, is_package: bool, written: &str, level: u32) -> String {
    let above = usize::try_from(level).unwrap_or(usize::MAX).saturating_sub(usize::from(is_package));
    let kept = within.split('.').count().saturating_sub(above);
    let named = within.split('.').take(kept).chain(Some(written)).filter(|part| !part.is_empty());
    named.collect::<Vec<_>>().join(".")
}

/// The decorators of functions declared inside functions. Each runs when the
/// function around it does, never while the module is defined.
#[derive(Default)]
struct NestedDecorators {
    /// Where each stands.
    ranges: Vec<TextRange>,
    /// Whether the walk is inside a function.
    is_nested: bool,
}

impl<'a> ruff_python_ast::visitor::Visitor<'a> for NestedDecorators {
    fn visit_stmt(&mut self, stmt: &'a Stmt) {
        let outer = self.is_nested;
        if let Stmt::FunctionDef(function) = stmt {
            if outer {
                self.ranges.extend(function.decorator_list.iter().map(|decorator| decorator.range));
            }
            self.is_nested = true;
        }
        ruff_python_ast::visitor::walk_stmt(self, stmt);
        self.is_nested = outer;
    }
}
