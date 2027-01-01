// `Base.__init__(self, x)` in the `__init__` of a class below `Base`.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// Where that is the one base, and no related class has several, it runs what
// `super().__init__(x)` runs. So it is read as that, and every rule for the one
// (`class_init.rs`, `exceptions.rs`) holds for the other. What is left of the calls
// of an `__init__` by its name is a call of a method (`multiple_inheritance.rs`).

/// What a class may list among its bases that has no `__init__` of its own.
const MARKER_BASES: &[&str] = &["ABC", "Generic", "Protocol", "object"];

/// Reads `Base.__init__(self, x)` as `super().__init__(x)`.
struct BaseInitializerIsSuper<'a> {
    /// The name of the base.
    base: &'a str,
    /// The function's name for the instance.
    receiver: &'a str,
}

impl ruff_python_ast::visitor::transformer::Transformer for BaseInitializerIsSuper<'_> {
    fn visit_stmt(&self, stmt: &mut Stmt) {
        // `super()` of a function inside is another.
        if !matches!(stmt, Stmt::FunctionDef(_) | Stmt::ClassDef(_)) {
            ruff_python_ast::visitor::transformer::walk_stmt(self, stmt);
        }
    }

    fn visit_expr(&self, expr: &mut Expr) {
        if let Expr::Call(call) = expr
            && let Expr::Attribute(callee) = call.func.as_mut()
            && callee.attr.as_str() == "__init__"
            && last_name(&callee.value) == Some(self.base)
            && let Some((instance, given)) = call.arguments.args.split_first()
            && expr_simple_name(instance) == Some(self.receiver)
            && let Some(above) = synthesized_expression("super()", callee.value.range())
        {
            *callee.value = above;
            call.arguments.args = given.into();
        }
        if !expr.is_lambda_expr() {
            ruff_python_ast::visitor::transformer::walk_expr(self, expr);
        }
    }
}

/// Reads the calls of the `__init__` of `base` in `function`, when that is an
/// `__init__`, as calls of `super()`.
fn call_base_as_super(function: &mut StmtFunctionDef, base: &str) {
    if function.name.as_str() != "__init__" {
        return;
    }
    let Some(receiver) = function.parameters.iter_non_variadic_params().next().map(|param| param.parameter.name.to_string()) else {
        return;
    };
    let reading = BaseInitializerIsSuper { base, receiver: &receiver };
    ruff_python_ast::visitor::transformer::Transformer::visit_body(&reading, &mut function.body);
}

/// The one of `bases` that is no marker; `None` where there are several.
fn lone_base<'a>(bases: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let mut named = bases.into_iter().filter(|base| !MARKER_BASES.contains(base));
    named.next().filter(|_| named.next().is_none())
}

/// Reads the calls of a base's `__init__` in the classes of a module.
struct LoneBases<'a> {
    /// The classes of the program.
    program: &'a ProgramClasses,
    /// The classes around the place, the innermost last.
    around: std::cell::RefCell<Vec<String>>,
}

impl ruff_python_ast::visitor::transformer::Transformer for LoneBases<'_> {
    fn visit_stmt(&self, stmt: &mut Stmt) {
        let Stmt::ClassDef(class) = stmt else {
            ruff_python_ast::visitor::transformer::walk_stmt(self, stmt);
            return;
        };
        self.around.borrow_mut().push(class.name.to_string());
        let name = self.around.borrow().join(".");
        let base = lone_base(class.bases().iter().filter_map(|base| last_name(without_type_arguments(base)))).map(str::to_owned);
        if let Some(base) = base.filter(|_| self.program.runs_one_base(&name)) {
            for function in class.body.iter_mut().filter_map(Stmt::as_function_def_stmt_mut) {
                call_base_as_super(function, &base);
            }
        }
        ruff_python_ast::visitor::transformer::walk_stmt(self, stmt);
        self.around.borrow_mut().pop();
    }
}

/// `Base` of the base expression `Base[int]`.
fn without_type_arguments(base: &Expr) -> &Expr {
    base.as_subscript_expr().map_or(base, |subscript| &subscript.value)
}

impl ProgramClasses {
    /// Whether what follows `class` in the order of every instance is its one base.
    fn runs_one_base(&self, class: &str) -> bool {
        let is_simple = |name: &str| self.sketches.get(name).is_none_or(|sketch| lone_base(sketch.bases.iter().map(String::as_str)).is_some() || sketch.bases.iter().all(|base| MARKER_BASES.contains(&base.as_str())));
        self.sketches.contains_key(class) && self.related_classes(class).iter().all(|related| is_simple(related))
    }

    /// Read the calls of a base's `__init__` in the methods this keeps as the module
    /// that has them does ([`ModuleBuilder::with_base_initializers`]).
    fn read_base_initializers(&mut self) {
        let lone: Vec<(String, String)> = self
            .sketches
            .iter()
            .filter(|(class, sketch)| sketch.has_function("__init__") && self.runs_one_base(class))
            .filter_map(|(class, sketch)| Some((class.clone(), lone_base(sketch.bases.iter().map(String::as_str))?.to_owned())))
            .collect();
        for (class, base) in lone {
            for function in self.sketches.get_mut(&class).into_iter().flat_map(|sketch| &mut sketch.functions) {
                call_base_as_super(function, &base);
            }
        }
    }
}

/// Finds a call of an `__init__` by a name.
#[derive(Default)]
struct InitializerCallSearch(bool);

impl<'a> ruff_python_ast::visitor::Visitor<'a> for InitializerCallSearch {
    fn visit_expr(&mut self, expr: &'a Expr) {
        self.0 |= matches!(expr, Expr::Attribute(attribute) if attribute.attr.as_str() == "__init__" && last_name(&attribute.value).is_some());
        ruff_python_ast::visitor::walk_expr(self, expr);
    }
}

impl ModuleBuilder<'_> {
    /// `module` with the calls of a base's `__init__` that are those of `super()`
    /// written so; `None` when it names no `__init__`.
    fn with_base_initializers(&self, module: &ModModule) -> Option<ModModule> {
        let mut search = InitializerCallSearch::default();
        ruff_python_ast::visitor::Visitor::visit_body(&mut search, &module.body);
        if !search.0 {
            return None;
        }
        let alone = self.program_classes.sketches.is_empty().then(|| {
            let mut program = ProgramClasses::default();
            program.add(ClassAttributeStores::of(module));
            program
        });
        let program = alone.as_ref().unwrap_or(&self.program_classes);
        let mut read = module.clone();
        let bases = LoneBases { program, around: std::cell::RefCell::default() };
        ruff_python_ast::visitor::transformer::Transformer::visit_body(&bases, &mut read.body);
        Some(read)
    }
}
