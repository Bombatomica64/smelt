// Decorated functions as the ordinary code they are.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// `@d` over `def f` is `f = d(f)`, run where the `def` stands. With a
// decorator that the program declares with its types, that is how it lowers:
//
//     def __smelt_undecorated_f(a: int, b: int = 2) -> int: <f's body>
//     __smelt_decorated_f: Callable[[int, int], int] = d(__smelt_undecorated_f)
//     def f(a: int, b: int = 2) -> int:
//         return __smelt_decorated_f(a, b)
//
// The decorator runs once, in source order, with all it does (it may register
// the function, or count its calls). The last `def` has the decorated
// function's signature, so calls keep their keywords and defaults, and a call
// in the body goes through the decorator, as in Python.
//
// A method is the same with a function of its instance, applied after the
// class, that the method of the class calls.
//
// A decorator that answers something else (an instance of its class, or of
// the class it is), or a function that only its instance types, leaves the
// name to the assignment itself:
//
//     f = d(__smelt_undecorated_f)
//
// A decorator without types, or one the program does not write, is run when
// the program is built (`lowering/specialization.rs`).

/// The signature a decorated function has at one step.
#[derive(Clone)]
struct DecoratedSignature {
    /// Its parameters.
    parameters: ruff_python_ast::Parameters,
    /// What a call answers; for an `async` function, what its await does.
    returns: Expr,
    /// Whether it is an `async` function.
    is_async: bool,
    /// Whether it is a method, whose instance is the first parameter.
    is_method: bool,
    /// Whether no type says its parameters (`Callable[..., T]`): the function itself
    /// binds what a call passes.
    is_open: bool,
}

/// What the type parameters of a decorator are for the function it takes.
#[derive(Default)]
struct DecoratorTypes {
    /// The annotation each stands for.
    types: HashMap<String, Expr>,
    /// The parameters its `ParamSpec` stands for.
    rest: Option<ruff_python_ast::Parameters>,
}

impl ruff_python_ast::visitor::transformer::Transformer for DecoratorTypes {
    fn visit_expr(&self, expr: &mut Expr) {
        if let Expr::Name(name) = expr
            && let Some(ty) = self.types.get(name.id.as_str())
        {
            *expr = ty.clone();
            return;
        }
        ruff_python_ast::visitor::transformer::walk_expr(self, expr);
    }
}

/// The functions of a module that its decorators may name.
type ModuleFunctions = HashMap<String, std::rc::Rc<StmtFunctionDef>>;

/// The annotation of what the decorator `expr` takes and of what it answers,
/// with the function that declares them.
fn decorator_types<'a>(expr: &Expr, functions: &'a ModuleFunctions) -> Option<(&'a StmtFunctionDef, &'a Expr, &'a Expr)> {
    let named = |callee: &Expr| functions.get(&dotted_name(callee)?).map(std::rc::Rc::as_ref).filter(|function| !function.is_async && function.decorator_list.is_empty());
    if let Expr::Call(call) = expr {
        let factory = named(&call.func)?;
        let (Expr::List(list), answers) = callable_parts(factory.returns.as_deref()?)? else {
            return None;
        };
        return match list.elts.as_slice() {
            [only] => Some((factory, only, answers)),
            _ => None,
        };
    }
    let decorator = named(expr)?;
    let mut params = decorator.parameters.iter_non_variadic_params();
    let first = params.next()?;
    if params.any(|param| param.default.is_none()) {
        return None;
    }
    Some((decorator, first.parameter.annotation.as_deref()?, decorator.returns.as_deref()?))
}

/// Whether every decorator of `function` is one the program types, so that the
/// function lowers as `f = d(f)`.
fn has_typed_decorators(function: &StmtFunctionDef, functions: &ModuleFunctions) -> bool {
    let is_forwarded = |last: &DecoratedSignature| last.is_method || !last.is_open;
    !function.decorator_list.is_empty() && function.returns.is_some() && decorated_signatures(function, functions).is_some_and(|steps| steps.last().is_some_and(is_forwarded))
}

/// Whether every decorator of `function` is one whose answer the program types,
/// be it a function or not, so that the function lowers as `f = d(f)`.
fn has_written_decorators(function: &StmtFunctionDef, decorators: &ModuleDecorators) -> bool {
    !function.decorator_list.is_empty() && function.returns.is_some() && function.decorator_list.iter().all(|decorator| decorators.is_typed(&decorator.expression))
}

/// The signature of `function` under each of its decorators, the one applied
/// first first.
fn decorated_signatures(function: &StmtFunctionDef, functions: &ModuleFunctions) -> Option<Vec<DecoratedSignature>> {
    let mut signature = DecoratedSignature { parameters: (*function.parameters).clone(), returns: function.returns.as_deref()?.clone(), is_async: function.is_async, is_method: function.name.contains(METHOD_OF), is_open: false };
    let mut steps = vec![signature.clone()];
    for decorator in function.decorator_list.iter().rev() {
        let (declared, takes, answers) = decorator_types(&decorator.expression, functions)?;
        signature = signature.decorated(takes, answers, declared)?;
        steps.push(signature.clone());
    }
    Some(steps)
}

impl DecoratedSignature {
    /// The signature after a decorator that takes `takes` and answers
    /// `answers`, or `None` when it does not answer a function.
    fn decorated(self, takes: &Expr, answers: &Expr, decorator: &StmtFunctionDef) -> Option<Self> {
        use ruff_python_ast::visitor::transformer::Transformer as _;
        if takes_anything(answers) {
            return self.open(answers);
        }
        if ruff_python_ast::comparable::ComparableExpr::from(takes) == ruff_python_ast::comparable::ComparableExpr::from(answers) {
            return Some(self);
        }
        let (given, _) = callable_parts(takes)?;
        let (listed, result) = callable_parts(answers)?;
        let types = self.types_for(takes, given)?;
        let mut answered = result.clone();
        types.visit_expr(&mut answered);
        // What only the decorator's instance says (`T` of `event.on`).
        let own = decorator.type_params.iter().flat_map(|params| params.iter()).filter(|param| !param.is_param_spec()).map(|param| param.name().as_str());
        let unknown = own.filter(|name| !types.types.contains_key(*name)).collect::<Vec<_>>();
        if mentions_one_of(answers, unknown.iter().copied()) {
            return None;
        }
        let awaited = awaited_annotation(&answered).cloned();
        let is_async = awaited.is_some();
        let returns = awaited.unwrap_or(answered);
        let parameters = match listed {
            Expr::List(list) => {
                let named = list.elts.iter().enumerate().map(|(index, ty)| {
                    let mut annotation = ty.clone();
                    types.visit_expr(&mut annotation);
                    positional_parameter(&format!("__smelt_argument_{index}"), annotation)
                });
                ruff_python_ast::Parameters { posonlyargs: named.collect(), range: decorator.range, ..Default::default() }
            }
            _ => types.rest?,
        };
        let is_open = self.is_open && parameters.vararg.is_some();
        Some(Self { parameters, returns, is_async, is_method: self.is_method, is_open })
    }

    /// The signature of what a decorator answers that says `answers` of it, a callable
    /// without its parameters: the instance of a method, and anything.
    fn open(self, answers: &Expr) -> Option<Self> {
        let range = answers.range();
        let taken = synthesized_expression("lambda *__smelt_items, **__smelt_names: 0", range)?;
        let mut parameters = *taken.as_lambda_expr()?.parameters.clone()?;
        for packed in parameters.vararg.iter_mut().chain(parameters.kwarg.iter_mut()) {
            packed.annotation = Some(Box::new(name_expr("object", range)));
        }
        if self.is_method {
            parameters.posonlyargs = self.parameters.posonlyargs.iter().chain(&self.parameters.args).take(1).cloned().collect();
        }
        let returns = callable_parts(answers).map_or_else(|| name_expr("object", range), |(_, answered)| answered.clone());
        Some(Self { parameters, returns, is_async: false, is_method: self.is_method, is_open: true })
    }

    /// What the decorator's type parameters are, where it takes `takes`, a
    /// callable of the parameters `given`.
    fn types_for(&self, takes: &Expr, given: &Expr) -> Option<DecoratorTypes> {
        let mut types = DecoratorTypes::default();
        let own = self.parameters.iter_non_variadic_params().collect::<Vec<_>>();
        let (leading, has_rest) = match given {
            Expr::List(list) => (list.elts.as_slice(), false),
            Expr::Subscript(subscript) => match subscript.slice.as_ref() {
                Expr::Tuple(tuple) => (tuple.elts.split_last()?.1, true),
                _ => return None,
            },
            _ => (&[][..], true),
        };
        for (written, param) in leading.iter().zip(&own) {
            types.bind(written, param.parameter.annotation.as_deref()?);
        }
        if has_rest {
            let mut rest = self.parameters.clone();
            for _ in leading {
                let list = if rest.posonlyargs.is_empty() { &mut rest.args } else { &mut rest.posonlyargs };
                if list.is_empty() {
                    return None;
                }
                list.remove(0);
            }
            types.rest = Some(rest);
        }
        let (_, answered) = callable_parts(takes)?;
        match awaited_annotation(answered) {
            Some(inner) if self.is_async => types.bind(inner, &self.returns),
            _ if self.is_async => return None,
            _ => types.bind(answered, &self.returns),
        }
        Some(types)
    }
}

impl DecoratorTypes {
    /// Match the decorator's annotation `written` with the function's `given`.
    fn bind(&mut self, written: &Expr, given: &Expr) {
        match (written, given) {
            (Expr::Name(name), _) => {
                self.types.entry(name.id.to_string()).or_insert_with(|| given.clone());
            }
            (Expr::Subscript(one), Expr::Subscript(other)) => self.bind(&one.slice, &other.slice),
            (Expr::Tuple(one), Expr::Tuple(other)) => one.elts.iter().zip(&other.elts).for_each(|(part, found)| self.bind(part, found)),
            (Expr::List(one), Expr::List(other)) => one.elts.iter().zip(&other.elts).for_each(|(part, found)| self.bind(part, found)),
            _ => {}
        }
    }
}

/// Whether `annotation` is a function that no type says the parameters of: `Callable`
/// alone, or `Callable[..., T]`. The function itself binds what a call passes.
fn takes_anything(annotation: &Expr) -> bool {
    expr_type_name(annotation) == Some("Callable") || callable_parts(annotation).is_some_and(|(listed, _)| listed.is_ellipsis_literal_expr())
}

/// `T` of `Awaitable[T]` or `Coroutine[Y, S, T]`.
fn awaited_annotation(annotation: &Expr) -> Option<&Expr> {
    let Expr::Subscript(subscript) = annotation else {
        return None;
    };
    matches!(expr_type_name(&subscript.value), Some("Awaitable" | "Coroutine")).then(|| match subscript.slice.as_ref() {
        Expr::Tuple(tuple) => tuple.elts.last(),
        single => Some(single),
    })?
}

/// A parameter `name: annotation`.
fn positional_parameter(name: &str, annotation: Expr) -> ruff_python_ast::ParameterWithDefault {
    let range = annotation.range();
    let node_index = ruff_python_ast::AtomicNodeIndex::NONE;
    ruff_python_ast::ParameterWithDefault {
        range,
        node_index: node_index.clone(),
        parameter: ruff_python_ast::Parameter { range, node_index, name: ruff_python_ast::Identifier::new(name, range), annotation: Some(Box::new(annotation)) },
        default: None,
    }
}

/// The functions of the module-level `stmt` whose decorators the program
/// types: itself, or the methods of the class it is.
fn typed_decorated<'a>(stmt: &'a Stmt, decorators: &ModuleDecorators) -> Vec<&'a StmtFunctionDef> {
    let functions = &decorators.functions;
    match stmt {
        Stmt::FunctionDef(function) if has_typed_decorators(function, functions) || has_written_decorators(function, decorators) => vec![function],
        Stmt::ClassDef(class) => class
            .body
            .iter()
            .filter_map(|member| match member {
                Stmt::FunctionDef(method) if method_function(class, method).is_some_and(|function| has_typed_decorators(&function, functions)) => Some(method),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// The method `method` of `class` as a function of its instance, which is what
/// its decorators take. `None` for a class with type parameters, and for a
/// method whose body depends on where it stands (`super()`, `self.__x`).
fn method_function(class: &StmtClassDef, method: &StmtFunctionDef) -> Option<StmtFunctionDef> {
    let is_generic = class.type_params.is_some() || class.bases().iter().any(Expr::is_subscript_expr);
    if method.decorator_list.is_empty() || is_generic || depends_on_its_class(method) {
        return None;
    }
    let mut function = method.clone();
    function.name.id = format!("{}{METHOD_OF}{}", method.name, class.name).into();
    let parameters = function.parameters.as_mut();
    let receiver = parameters.posonlyargs.first_mut().or_else(|| parameters.args.first_mut())?;
    receiver.parameter.annotation = Some(Box::new(name_expr(class.name.as_str(), receiver.range)));
    Some(function)
}

/// Whether the body of `method` means something else outside its class.
fn depends_on_its_class(method: &StmtFunctionDef) -> bool {
    let is_private = |name: &str| name.starts_with("__") && !name.ends_with("__");
    ruff_python_ast::helpers::any_over_body(&method.body, |expr| match expr {
        Expr::Name(name) => matches!(name.id.as_str(), "super" | "__class__") || is_private(name.id.as_str()),
        Expr::Attribute(attribute) => is_private(attribute.attr.as_str()),
        _ => false,
    })
}

/// The module-level functions among `body` that no decorator replaces.
fn undecorated_functions(body: &[Stmt]) -> ModuleFunctions {
    body.iter()
        .filter_map(|stmt| match stmt {
            Stmt::FunctionDef(function) if function.decorator_list.is_empty() => Some((function.name.to_string(), std::rc::Rc::new(function.clone()))),
            _ => None,
        })
        .collect()
}

/// The name the program gives the function that is lowered as `name`.
fn written_function_name(name: &str) -> &str {
    let own = name.strip_prefix(UNDECORATED_PREFIX).unwrap_or(name);
    own.split_once(METHOD_OF).map_or(own, |(method, _)| method)
}

/// The expression `@a` and `@b` over the function `inner` are: `a(b(inner))`.
fn decorators_applied(function: &StmtFunctionDef, inner: Expr) -> Expr {
    function.decorator_list.iter().rev().fold(inner, |value, decorator| {
        let mut call = synthesized_expression("f(x)", decorator.expression.range());
        if let Some(Expr::Call(applied)) = call.as_mut() {
            *applied.func = decorator.expression.clone();
            applied.arguments.args = std::iter::once(value).collect();
        }
        call.unwrap_or_else(|| decorator.expression.clone())
    })
}

/// `function` without its decorators, under the name they take it by.
fn undecorated_function(function: &StmtFunctionDef) -> StmtFunctionDef {
    let mut undecorated = function.clone();
    undecorated.decorator_list = Vec::new().into_iter().collect();
    undecorated.name.id = format!("{UNDECORATED_PREFIX}{}", function.name).into();
    undecorated
}

/// `f = d(f)` for a function whose decorated type only the call says.
fn decorated_assignment(function: &StmtFunctionDef) -> Vec<Stmt> {
    let undecorated = undecorated_function(function);
    let mut stmts = synthesized_statements(&format!("{} = None", function.name), function.range);
    if let [Stmt::Assign(assign)] = stmts.as_mut_slice() {
        *assign.value = decorators_applied(function, name_expr(undecorated.name.as_str(), function.range));
    }
    stmts.insert(0, Stmt::FunctionDef(undecorated));
    stmts
}

impl ModuleBuilder<'_> {
    /// The module with each function whose decorators the program types
    /// rewritten, or `None` when there is none.
    fn decorated_module(&mut self, module: &ModModule) -> Option<ModModule> {
        let name = self.program_module_name();
        let mut decorators = self.program_classes.decorators.of_module(name.as_deref(), &module.body);
        decorators.functions.extend(self.generic_functions.iter().map(|(known, function)| (known.clone(), std::rc::Rc::clone(function))));
        self.decorators = decorators;
        let decorated = module.body.iter().flat_map(|stmt| typed_decorated(stmt, &self.decorators)).map(|function| function.range).collect::<Vec<_>>();
        if decorated.is_empty() {
            return None;
        }
        // What such a decorator prints, it prints when the program runs.
        if let Some(specialization) = self.specialization.as_mut() {
            specialization.outputs.retain(|output| !output.offset.is_some_and(|offset| decorated.iter().any(|range| range.contains(offset.into()))));
        }
        // Nor is the method it makes one the class is built with.
        for class in module.body.iter().filter(|stmt| stmt.is_class_def_stmt()) {
            let typed = typed_decorated(class, &self.decorators).into_iter().map(|method| method.name.to_string()).collect::<Vec<_>>();
            if let Stmt::ClassDef(written) = class {
                self.without_built_methods(written.name.as_str(), &typed);
            }
        }
        let mut rewritten = module.clone();
        rewritten.body = module.body.iter().flat_map(|stmt| match stmt {
            Stmt::FunctionDef(function) if has_typed_decorators(function, &self.decorators.functions) => self.decorated_function(function),
            Stmt::FunctionDef(function) if has_written_decorators(function, &self.decorators) => decorated_assignment(function),
            Stmt::ClassDef(class) => self.decorated_methods(class),
            other => vec![other.clone()],
        }).collect();
        Some(rewritten)
    }

    /// Leave `names` out of the methods that `class` got when the program was
    /// built: they are lowered elsewhere, from what the module writes.
    fn without_built_methods(&mut self, class: &str, names: &[String]) {
        let records = self.specialization.iter_mut().flat_map(|specialization| &mut specialization.module.definitions);
        for record in records.filter(|record| record.binding_name == class) {
            if let smelt_specialize::Definition::Class(built) = &mut record.definition {
                built.methods.retain(|method| !names.contains(&method.name));
            }
        }
    }

    /// The statements that `class` with its decorated methods is: the class,
    /// whose methods call what the decorators answered, and after it each
    /// method as a function with its decorators applied.
    fn decorated_methods(&self, class: &StmtClassDef) -> Vec<Stmt> {
        let mut rewritten = class.clone();
        let mut after = Vec::new();
        for stmt in &mut rewritten.body {
            let Stmt::FunctionDef(method) = stmt else {
                continue;
            };
            let Some(function) = method_function(class, method).filter(|function| has_typed_decorators(function, &self.decorators.functions)) else {
                continue;
            };
            let mut stmts = self.decorated_function(&function);
            if let Some(Stmt::FunctionDef(mut forward)) = stmts.pop() {
                forward.name.id = method.name.id.clone();
                if let Some(receiver) = forward.parameters.posonlyargs.first_mut().or_else(|| forward.parameters.args.first_mut()) {
                    receiver.parameter.annotation = None;
                }
                *method = forward;
            }
            after.extend(stmts);
        }
        after.insert(0, Stmt::ClassDef(rewritten));
        after
    }

    /// The statements that `function` with its decorators is.
    fn decorated_function(&self, function: &StmtFunctionDef) -> Vec<Stmt> {
        let name = function.name.as_str();
        let steps = decorated_signatures(function, &self.decorators.functions).unwrap_or_default();
        let Some(last) = steps.last() else {
            return vec![Stmt::FunctionDef(function.clone())];
        };
        let undecorated = undecorated_function(function);
        let range = function.decorator_list.first().map_or(function.range, |decorator| decorator.expression.range());
        let value = decorators_applied(function, name_expr(undecorated.name.as_str(), range));
        let mut stmts = synthesized_statements(
            &format!("{DECORATED_PREFIX}{name}: {SYNTHESIZED_CALLABLE}[[], None] = None\n{}def {name}(): return {}{DECORATED_PREFIX}{name}()", if last.is_async { "async " } else { "" }, if last.is_async { "await " } else { "" }),
            range,
        );
        if let [Stmt::AnnAssign(assign), Stmt::FunctionDef(forward)] = stmts.as_mut_slice() {
            assign.value = Some(Box::new(value));
            last.annotate(&mut assign.annotation);
            // Where `function` starts, ty's answer is what its own body returns.
            forward.range = TextRange::new(range.start(), function.range.end());
            forward.name.range = function.name.range;
            *forward.parameters = last.parameters.clone();
            forward.returns = Some(Box::new(last.returns.clone()));
            if let Some(Stmt::Return(returned)) = forward.body.first_mut() {
                let call = match returned.value.as_deref_mut() {
                    Some(Expr::Await(awaited)) => Some(awaited.value.as_mut()),
                    other => other,
                };
                if let Some(Expr::Call(forwarded)) = call {
                    forwarded.arguments.args = last.parameters.iter().map(|param| name_expr(param.name().as_str(), range)).collect();
                    if last.is_open
                        && let Some(Expr::Call(open)) = synthesized_expression(&format!("f({})", last.parameters.iter().map(|param| match param {
                            ruff_python_ast::AnyParameterRef::Variadic(packed) if last.parameters.kwarg.as_deref() == Some(packed) => format!("**{}", packed.name),
                            ruff_python_ast::AnyParameterRef::Variadic(packed) => format!("*{}", packed.name),
                            ruff_python_ast::AnyParameterRef::NonVariadic(named) => named.parameter.name.to_string(),
                        }).collect::<Vec<_>>().join(", ")), range)
                    {
                        forwarded.arguments = open.arguments;
                    }
                }
            }
        }
        stmts.insert(0, Stmt::FunctionDef(undecorated));
        stmts
    }
}

impl DecoratedSignature {
    /// Make `annotation`, a synthesized `Callable[[], None]`, this signature.
    fn annotate(&self, annotation: &mut Expr) {
        let Expr::Subscript(subscript) = annotation else {
            return;
        };
        let range = subscript.range;
        let Expr::Tuple(tuple) = subscript.slice.as_mut() else {
            return;
        };
        if self.is_open && let [listed, result] = tuple.elts.as_mut_slice() {
            *listed = synthesized_expression("...", range).unwrap_or_else(|| listed.clone());
            *result = self.returns.clone();
            return;
        }
        let wrapped = |name: &str, inner: Expr| {
            let mut made = synthesized_expression(&format!("{name}[x]"), range);
            if let Some(Expr::Subscript(outer)) = made.as_mut() {
                *outer.slice = inner;
            }
            made
        };
        let mut takes = self.parameters.iter_non_variadic_params().filter_map(|param| {
            let ty = param.parameter.annotation.as_deref()?.clone();
            if param.default.is_some() { wrapped(SYNTHESIZED_OMITTABLE, ty) } else { Some(ty) }
        }).collect::<Vec<_>>();
        if let Some(rest) = self.parameters.vararg.as_deref().and_then(|param| param.annotation.as_deref()) {
            takes.extend(wrapped("list", rest.clone()));
        }
        if let Some(rest) = self.parameters.kwarg.as_deref().and_then(|param| param.annotation.as_deref()) {
            let mut keyed = synthesized_expression("dict[str, x]", range);
            if let Some(Expr::Subscript(outer)) = keyed.as_mut()
                && let Expr::Tuple(pair) = outer.slice.as_mut()
                && let Some(value) = pair.elts.last_mut()
            {
                *value = rest.clone();
            }
            takes.extend(keyed);
        }
        if let [Expr::List(list), result] = tuple.elts.as_mut_slice() {
            list.elts = takes;
            *result = if self.is_async { wrapped(SYNTHESIZED_AWAITABLE, self.returns.clone()).unwrap_or_else(|| self.returns.clone()) } else { self.returns.clone() };
        }
    }
}

/// What the name of a function before its decorators starts with.
const UNDECORATED_PREFIX: &str = "__smelt_undecorated_";
/// What the name of a function's value after its decorators starts with.
const DECORATED_PREFIX: &str = "__smelt_decorated_";
/// What separates the name of a method, or of a function inside a function,
/// from where it is declared, in the name of the module function it becomes.
const METHOD_OF: &str = "__smelt_of_";
/// `Callable`, whatever the module calls it, in an annotation Smelt writes.
const SYNTHESIZED_CALLABLE: &str = "__smelt_callable";
/// `Awaitable` in an annotation Smelt writes.
const SYNTHESIZED_AWAITABLE: &str = "__smelt_awaitable";
/// The type of a parameter that a caller may leave out, as callers pass it.
const SYNTHESIZED_OMITTABLE: &str = "__smelt_omittable";
