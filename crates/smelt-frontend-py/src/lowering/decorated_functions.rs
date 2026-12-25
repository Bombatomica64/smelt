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
    let named = |callee: &Expr| match callee {
        Expr::Name(name) => functions.get(name.id.as_str()).map(std::rc::Rc::as_ref).filter(|function| !function.is_async && function.decorator_list.is_empty()),
        _ => None,
    };
    match expr {
        Expr::Call(call) => {
            let factory = named(&call.func)?;
            let (takes, answers) = callable_parts(factory.returns.as_deref()?)?;
            match takes {
                Expr::List(list) => match list.elts.as_slice() {
                    [only] => Some((factory, only, answers)),
                    _ => None,
                },
                _ => None,
            }
        }
        _ => {
            let decorator = named(expr)?;
            let mut params = decorator.parameters.iter_non_variadic_params();
            let first = params.next()?;
            if params.any(|param| param.default.is_none()) {
                return None;
            }
            Some((decorator, first.parameter.annotation.as_deref()?, decorator.returns.as_deref()?))
        }
    }
}

/// Whether every decorator of `function` is one the program types, so that the
/// function lowers as `f = d(f)`.
fn has_typed_decorators(function: &StmtFunctionDef, functions: &ModuleFunctions) -> bool {
    !function.decorator_list.is_empty() && function.returns.is_some() && decorated_signatures(function, functions).is_some()
}

/// The signature of `function` under each of its decorators, the one applied
/// first first.
fn decorated_signatures(function: &StmtFunctionDef, functions: &ModuleFunctions) -> Option<Vec<DecoratedSignature>> {
    let mut signature = DecoratedSignature { parameters: (*function.parameters).clone(), returns: function.returns.as_deref()?.clone(), is_async: function.is_async };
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
        if ruff_python_ast::comparable::ComparableExpr::from(takes) == ruff_python_ast::comparable::ComparableExpr::from(answers) {
            return Some(self);
        }
        let (given, _) = callable_parts(takes)?;
        let (taken, result) = callable_parts(answers)?;
        let types = self.types_for(takes, given)?;
        let mut returns = result.clone();
        types.visit_expr(&mut returns);
        let (returns, is_async) = match awaited_annotation(&returns) {
            Some(inner) => (inner.clone(), true),
            None => (returns, false),
        };
        let parameters = match taken {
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
        Some(Self { parameters, returns, is_async })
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

/// `source` without the decorators that lower as ordinary code, for the check
/// of what has to run when the program is built. Every other character keeps
/// its place.
#[must_use]
pub fn without_typed_decorators(source: &str) -> String {
    let Ok(parsed) = ruff_python_parser::parse_module(source) else {
        return source.to_owned();
    };
    let body = &parsed.syntax().body;
    let functions = undecorated_functions(body);
    let mut kept = source.to_owned();
    for stmt in body {
        if let Stmt::FunctionDef(function) = stmt
            && has_typed_decorators(function, &functions)
        {
            for decorator in &function.decorator_list {
                let range = std::ops::Range::<usize>::from(decorator.range);
                let blank = source.get(range.clone()).unwrap_or_default().chars().map(|character| if character == '\n' { "\n".to_owned() } else { " ".repeat(character.len_utf8()) }).collect::<String>();
                kept.replace_range(range, &blank);
            }
        }
    }
    kept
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

impl ModuleBuilder<'_> {
    /// The module with each function whose decorators the program types
    /// rewritten, or `None` when there is none.
    fn decorated_module(&mut self, module: &ModModule) -> Option<ModModule> {
        // What such a decorator prints, it prints when the program runs.
        for stmt in &module.body {
            if let (Stmt::FunctionDef(function), Some(specialization)) = (stmt, self.specialization.as_mut())
                && has_typed_decorators(function, &self.generic_functions)
            {
                specialization.outputs.retain(|output| !output.offset.is_some_and(|offset| function.range.contains(offset.into())));
            }
        }
        if !module.body.iter().any(|stmt| matches!(stmt, Stmt::FunctionDef(function) if has_typed_decorators(function, &self.generic_functions))) {
            return None;
        }
        let mut rewritten = module.clone();
        rewritten.body = module.body.iter().flat_map(|stmt| match stmt {
            Stmt::FunctionDef(function) if has_typed_decorators(function, &self.generic_functions) => self.decorated_function(function),
            other => vec![other.clone()],
        }).collect();
        Some(rewritten)
    }

    /// The statements that `function` with its decorators is.
    fn decorated_function(&self, function: &StmtFunctionDef) -> Vec<Stmt> {
        let name = function.name.as_str();
        let steps = decorated_signatures(function, &self.generic_functions).unwrap_or_default();
        let Some(last) = steps.last() else {
            return vec![Stmt::FunctionDef(function.clone())];
        };
        let mut undecorated = function.clone();
        undecorated.decorator_list = Vec::new().into_iter().collect();
        undecorated.name.id = format!("__smelt_undecorated_{name}").into();
        let range = function.decorator_list.first().map_or(function.range, |decorator| decorator.expression.range());
        let value = function.decorator_list.iter().rev().fold(name_expr(undecorated.name.as_str(), range), |inner, decorator| {
            let mut call = synthesized_expression("f(x)", decorator.expression.range());
            if let Some(Expr::Call(applied)) = call.as_mut() {
                applied.func = Box::new(decorator.expression.clone());
                applied.arguments.args = [inner].into_iter().collect();
            }
            call.unwrap_or_else(|| decorator.expression.clone())
        });
        let mut stmts = synthesized_statements(
            &format!("__smelt_decorated_{name}: {SYNTHESIZED_CALLABLE}[[], None] = None\n{}def {name}(): return {}__smelt_decorated_{name}()", if last.is_async { "async " } else { "" }, if last.is_async { "await " } else { "" }),
            range,
        );
        if let [Stmt::AnnAssign(assign), Stmt::FunctionDef(forward)] = stmts.as_mut_slice() {
            assign.value = Some(Box::new(value));
            last.annotate(&mut assign.annotation);
            forward.range = function.range;
            forward.name.range = function.name.range;
            forward.parameters = Box::new(last.parameters.clone());
            forward.returns = Some(Box::new(last.returns.clone()));
            if let Some(Stmt::Return(returned)) = forward.body.first_mut() {
                let call = match returned.value.as_deref_mut() {
                    Some(Expr::Await(awaited)) => Some(awaited.value.as_mut()),
                    other => other,
                };
                if let Some(Expr::Call(call)) = call {
                    call.arguments.args = last.parameters.iter().map(|param| name_expr(param.name().as_str(), range)).collect();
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
        let wrapped = |name: &str, inner: Expr| {
            let mut made = synthesized_expression(&format!("{name}[x]"), range);
            if let Some(Expr::Subscript(outer)) = made.as_mut() {
                outer.slice = Box::new(inner);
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
            list.elts = takes.into_iter().collect();
            *result = if self.is_async { wrapped(SYNTHESIZED_AWAITABLE, self.returns.clone()).unwrap_or_else(|| self.returns.clone()) } else { self.returns.clone() };
        }
    }
}

/// `Callable`, whatever the module calls it, in an annotation Smelt writes.
const SYNTHESIZED_CALLABLE: &str = "__smelt_callable";
/// `Awaitable` in an annotation Smelt writes.
const SYNTHESIZED_AWAITABLE: &str = "__smelt_awaitable";
/// The type of a parameter that a caller may leave out, as callers pass it.
const SYNTHESIZED_OMITTABLE: &str = "__smelt_omittable";
