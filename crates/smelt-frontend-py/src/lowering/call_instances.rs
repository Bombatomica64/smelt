// Generic functions made concrete where they are called.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// A `ParamSpec` stands for a whole parameter list, which no Rust type
// parameter does. A function with one is therefore lowered once per parameter
// list it is called with, the way a person writes the wrapper out: for
//
//     def loud[**P, R](f: Callable[P, R]) -> Callable[P, R]:
//         def inner(*args: P.args, **kwargs: P.kwargs) -> R:
//             return f(*args, **kwargs)
//         return inner
//
// `loud(add)` calls the function in which `P` is `add`'s `(int, int)`, `inner`
// takes those two parameters and passes them on. Its other type parameters
// stay generic.
//
// The same is done for a call whose callee is itself a call (`retry(3)(f)`)
// where only the outer argument says what the inner function's type
// parameters are: no argument of `retry(3)` does.

/// One parameter of the list a `ParamSpec` stands for.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct PackedParameter {
    /// Its name, where the callable that gives the list declares it.
    name: Option<String>,
    /// Its type, as a call passes it.
    ty: TypeId,
    /// How it is passed.
    kind: ParameterKind,
}

/// What a call says about the type parameters of the function it calls.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
struct CallSolution {
    /// The parameter list of its `ParamSpec`.
    pack: Option<Vec<PackedParameter>>,
    /// The types of others, by name, in the order found.
    types: std::collections::BTreeMap<String, TypeId>,
    /// The types of the parameters that take a value as it is, by name.
    slots: std::collections::BTreeMap<String, TypeId>,
    /// The classes given to `type[T]` parameters, by the parameter's name.
    classes: std::collections::BTreeMap<String, String>,
}

/// What was lowered for an instance.
#[derive(Debug, Clone)]
struct MadeCopy {
    /// The place of the module that writes the function.
    slot: usize,
    /// The function, by its name there.
    function: String,
    /// What a call names, or why there is nothing to call.
    name: Result<String, SmeltError>,
}

/// How many types the name of a copy says.
const COPY_NAME_WORDS: usize = 3;

/// `name`, of a class or a function, as the words of a Rust function's name:
/// `HttpClient` is `http_client`.
fn snake_name(name: &str) -> String {
    let own = name.rsplit('.').next().unwrap_or(name);
    let mut words = String::new();
    let mut after_lower = false;
    for letter in own.chars() {
        if letter.is_uppercase() && after_lower {
            words.push('_');
        }
        after_lower = letter.is_lowercase() || letter.is_ascii_digit();
        words.extend(letter.to_lowercase());
    }
    words
}

/// The names an instance uses for the types a call found.
struct InstanceNames<'a> {
    /// The function's name.
    function: &'a str,
    /// The `ParamSpec`, when the function has one.
    spec: Option<&'a str>,
    /// The parameters the `ParamSpec` stands for.
    pack: Vec<InstanceParameter>,
    /// The name of the type of each solved type parameter.
    types: HashMap<&'a str, String>,
    /// The parameters written `*args: P.args` and `**kwargs: P.kwargs`.
    packed: HashSet<String>,
    /// Where the function is written.
    range: TextRange,
}

/// A packed parameter as the instance declares it.
struct InstanceParameter {
    /// Its name there.
    name: String,
    /// The name of its type, as a callable takes it.
    ty: String,
    /// The annotation of the parameter.
    annotation: String,
    /// `*` or `**` before it, when it takes the rest.
    stars: &'static str,
    /// ` = None` when it may be left out.
    default: &'static str,
}

impl InstanceNames<'_> {
    /// Whether `annotation` is `P.args` or `P.kwargs`.
    fn is_packed(&self, annotation: Option<&Expr>) -> bool {
        matches!(annotation, Some(Expr::Attribute(attribute))
            if matches!(attribute.value.as_ref(), Expr::Name(name) if Some(name.id.as_str()) == self.spec))
    }

    /// The parameters that `P` leaves in a callable's parameter list.
    fn listed(&self, range: TextRange) -> impl Iterator<Item = Expr> {
        self.pack.iter().map(move |packed| name_expr(&packed.ty, range))
    }

    /// The parameter list a `Callable`'s first argument stands for: `P`, or
    /// `Concatenate[int, P]`.
    fn parameter_list(&self, written: &Expr) -> Option<Expr> {
        let range = written.range();
        let elts = match written {
            Expr::Name(name) if Some(name.id.as_str()) == self.spec => self.listed(range).collect(),
            Expr::Subscript(subscript) if expr_type_name(&subscript.value) == Some("Concatenate") => {
                let Expr::Tuple(tuple) = subscript.slice.as_ref() else {
                    return None;
                };
                let (_, leading) = tuple.elts.split_last()?;
                leading.iter().cloned().chain(self.listed(range)).collect::<Vec<_>>()
            }
            _ => return None,
        };
        Some(Expr::List(ruff_python_ast::ExprList { node_index: ruff_python_ast::AtomicNodeIndex::NONE, range, elts, ctx: ruff_python_ast::ExprContext::Load }))
    }

    /// Replace `*args: P.args, **kwargs: P.kwargs` by the parameters `P` is.
    fn unpack_parameters(&self, parameters: &mut ruff_python_ast::Parameters) {
        if !self.is_packed(parameters.vararg.as_deref().and_then(|param| param.annotation.as_deref())) {
            return;
        }
        parameters.vararg = None;
        parameters.kwarg = None;
        let Some(given) = self.pack_parameters() else {
            return;
        };
        parameters.args.extend(given.args);
        parameters.vararg = given.vararg;
        parameters.kwarg = given.kwarg;
    }

    /// The parameters `P` is, as a `def` declares them.
    fn pack_parameters(&self) -> Option<ruff_python_ast::Parameters> {
        let list = self.pack.iter().map(|packed| format!("{}{}: {}{}", packed.stars, packed.name, packed.annotation, packed.default)).collect::<Vec<_>>();
        match synthesized_statements(&format!("def packed({}): pass", list.join(", ")), self.range).pop() {
            Some(Stmt::FunctionDef(function)) => Some(*function.parameters),
            _ => None,
        }
    }

    /// Pass the parameters `P` is where a call passes `*args, **kwargs` on.
    fn forward(&self, arguments: &mut ruff_python_ast::Arguments) {
        let is_packed = |value: &Expr| matches!(value, Expr::Name(name) if self.packed.contains(name.id.as_str()));
        let Some(position) = arguments.args.iter().position(|arg| matches!(arg, Expr::Starred(starred) if is_packed(&starred.value))) else {
            return;
        };
        let range = arguments.range;
        let mut args = arguments.args.iter().cloned().collect::<Vec<_>>();
        args.splice(position..=position, self.pack.iter().map(|packed| name_expr(&packed.name, range)));
        arguments.args = args.into_iter().collect();
        arguments.keywords = arguments.keywords.iter().filter(|keyword| keyword.arg.is_some() || !is_packed(&keyword.value)).cloned().collect();
    }
}

impl ruff_python_ast::visitor::transformer::Transformer for InstanceNames<'_> {
    fn visit_stmt(&self, stmt: &mut Stmt) {
        ruff_python_ast::visitor::transformer::walk_stmt(self, stmt);
        if let Stmt::FunctionDef(function) = stmt {
            self.unpack_parameters(&mut function.parameters);
        }
    }

    fn visit_expr(&self, expr: &mut Expr) {
        match expr {
            Expr::Name(name) => {
                if let Some(ty) = self.types.get(name.id.as_str()) {
                    name.id = ty.as_str().into();
                }
            }
            Expr::Subscript(subscript) if expr_type_name(&subscript.value) == Some("Callable") => {
                if let Expr::Tuple(tuple) = subscript.slice.as_mut()
                    && let Some(first) = tuple.elts.first_mut()
                    && let Some(list) = self.parameter_list(first)
                {
                    *first = list;
                }
            }
            // The arguments of a class generic over a `ParamSpec` are a tuple
            // of them (`Task[P, R]`).
            Expr::Subscript(subscript) => {
                let items = match subscript.slice.as_mut() {
                    Expr::Tuple(tuple) => tuple.elts.as_mut_slice(),
                    single => std::slice::from_mut(single),
                };
                for item in items {
                    if matches!(item, Expr::Name(name) if Some(name.id.as_str()) == self.spec)
                        && let Some(tuple) = tuple_annotation(self.listed(item.range()).collect(), item.range())
                    {
                        *item = tuple;
                    }
                }
            }
            Expr::Call(call) => self.forward(&mut call.arguments),
            _ => {}
        }
        ruff_python_ast::visitor::transformer::walk_expr(self, expr);
    }
}

/// Writes each quoted annotation (`"Cage[A]"`) as the type it names, so what a
/// copy replaces in annotations is seen in it.
pub(crate) struct QuotedAnnotations;

impl ruff_python_ast::visitor::transformer::Transformer for QuotedAnnotations {
    fn visit_annotation(&self, annotation: &mut Expr) {
        match annotation {
            Expr::StringLiteral(text) => {
                if let Some(named) = synthesized_expression(text.value.to_str(), text.range) {
                    *annotation = named;
                    self.visit_annotation(annotation);
                }
            }
            Expr::Subscript(subscript) if expr_type_name(&subscript.value) != Some("Literal") => self.visit_annotation(&mut subscript.slice),
            Expr::Tuple(tuple) => tuple.elts.iter_mut().for_each(|item| self.visit_annotation(item)),
            Expr::List(list) => list.elts.iter_mut().for_each(|item| self.visit_annotation(item)),
            Expr::BinOp(union) => {
                self.visit_annotation(&mut union.left);
                self.visit_annotation(&mut union.right);
            }
            _ => {}
        }
    }
}

/// The name an instance gives the parameter `name` of the packed list.
fn packed_name(name: Option<&str>, position: usize) -> String {
    name.map_or_else(|| format!("__smelt_packed_{position}"), |known| format!("__smelt_packed_{known}"))
}

/// The two parts of `Callable[takes, answers]`.
fn callable_parts(annotation: &Expr) -> Option<(&Expr, &Expr)> {
    let Expr::Subscript(subscript) = annotation else {
        return None;
    };
    match subscript.slice.as_ref() {
        Expr::Tuple(tuple) if expr_type_name(&subscript.value) == Some("Callable") => match tuple.elts.as_slice() {
            [takes, answers] => Some((takes, answers)),
            _ => None,
        },
        _ => None,
    }
}

/// Whether `annotation` names one of `names`.
fn mentions_one_of<'a>(annotation: &Expr, names: impl IntoIterator<Item = &'a str>) -> bool {
    let wanted = names.into_iter().collect::<HashSet<_>>();
    ruff_python_ast::helpers::any_over_expr(annotation, |part| matches!(part, Expr::Name(name) if wanted.contains(name.id.as_str())))
}

impl ModuleBuilder<'_> {
    /// Collect the generic functions of the module, which a call may make
    /// concrete, and its `ParamSpec`s.
    fn collect_generic_functions(&mut self, module: &ModModule) {
        let mut statements = module.body.clone();
        for stmt in &mut statements {
            ruff_python_ast::visitor::transformer::Transformer::visit_stmt(&QuotedAnnotations, stmt);
        }
        self.generic_functions.extend(undecorated_functions(&statements));
        self.param_specs.extend(declared_param_specs(module));
        let classes = statements.into_iter().filter_map(|stmt| if let Stmt::ClassDef(class) = stmt { Some(class) } else { None });
        self.module_classes = classes.map(|class| (class.name.to_string(), std::rc::Rc::new(class))).collect();
    }

    /// The `ParamSpec` that `function` is generic over.
    fn param_spec_of(&self, function: &StmtFunctionDef) -> Option<String> {
        let own = function.type_params.as_deref().and_then(|params| {
            params.iter().find_map(|param| match param {
                ruff_python_ast::TypeParam::ParamSpec(spec) => Some(spec.name.to_string()),
                _ => None,
            })
        });
        own.or_else(|| {
            let annotations = function.parameters.iter().filter_map(|param| param.annotation()).chain(function.returns.as_deref()).collect::<Vec<_>>();
            self.param_specs.iter().find(|spec| annotations.iter().any(|annotation| mentions_one_of(annotation, [spec.as_str()]))).cloned()
        })
    }

    /// A call of a function with a `ParamSpec`, or of the function that a call
    /// answers (`retry(3)(f)`), as the call of the instance it asks for.
    fn instance_function_call(&mut self, call: &ruff_python_ast::ExprCall, body: &mut Body, type_hint: Option<TypeId>) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if let Some(answered) = self.overloaded_call(call, body, type_hint)? {
            return Ok(Some(answered));
        }
        if let Some(answered) = self.unpacked_call(call, body, type_hint)? {
            return Ok(Some(answered));
        }
        let is_generic = match call.func.as_ref() {
            Expr::Call(inner) => self.answering_call(inner, body).is_some(),
            _ => self.called_generic(call).is_some(),
        };
        if !is_generic {
            let Some(rewritten) = self.call_by_argument_types(call, body)? else {
                return Ok(None);
            };
            return self.call_expression_with_hint(&rewritten, body, type_hint).map(Some);
        }
        let block = body.push_block(self.span(call.range()));
        let mut held = Vec::new();
        let Some(rewritten) = self.instance_of_call(call, (&mut held, block), body)? else {
            return Ok(None);
        };
        let result = self.call_expression_with_hint(&rewritten, body, type_hint)?;
        for name in &held {
            self.scope.locals.remove(name);
        }
        let used = (!held.is_empty()).then_some(block);
        Self::block_result(used, result, body).map(Some)
    }

    /// `call` with the function it names replaced by its instance.
    fn instance_of_call(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        (held, block): (&mut Vec<String>, smelt_hir::BlockId),
        body: &mut Body,
    ) -> Result<Option<ruff_python_ast::ExprCall>, SmeltError> {
        let mut rewritten = call.clone();
        if let Expr::Call(answering) = call.func.as_ref() {
            let Some((function, answered)) = self.answering_call(answering, body) else {
                return Ok(None);
            };
            let inner = &answered;
            let (Some((takes, _)), [_, ..]) = (function.returns.as_deref().and_then(callable_parts), call.arguments.args.as_ref()) else {
                return Ok(None);
            };
            if let Some(solution) = self.solve_from_outer(&function, takes, (inner, call), body) {
                let mut callee = inner.clone();
                callee.func = Box::new(name_expr(&self.function_instance(&function, &solution)?, inner.func.range()));
                rewritten.func = Box::new(Expr::Call(callee));
                return Ok(Some(rewritten));
            }
            let params = self.function_type_param_names(&function);
            let open = params.iter().map(String::as_str).filter(|param| !function.parameters.iter().filter_map(|given| given.annotation()).any(|annotation| mentions_one_of(annotation, [*param]))).collect::<Vec<_>>();
            let Expr::List(listed) = takes else {
                return Ok(None);
            };
            if !mentions_one_of(takes, open.iter().copied()) {
                return Ok(None);
            }
            let mut solution = CallSolution::default();
            let mut values = rewritten.arguments.args.iter_mut().collect::<Vec<_>>();
            for (index, annotation) in listed.elts.iter().enumerate() {
                let Some([before @ .., arg]) = values.get_mut(..=index) else {
                    break;
                };
                if let Some(ty) = self.passed_lambda_type(arg, annotation, (&function, inner), body) {
                    self.unify_annotation(annotation, (ty, self.packed_of(ty, &[], None)), (None, &open), &mut solution);
                    continue;
                }
                self.solve_from(annotation, (before, arg), (&function, &open), &mut solution, (held, block, body))?;
            }
            let name = self.function_instance(&function, &solution)?;
            let mut callee = inner.clone();
            callee.func = Box::new(name_expr(&name, inner.func.range()));
            rewritten.func = Box::new(Expr::Call(callee));
            return Ok(Some(rewritten));
        }
        let Some(function) = self.called_generic(call).filter(|function| self.param_spec_of(function).is_some()) else {
            return self.call_by_argument_types(call, body);
        };
        let mut solution = CallSolution::default();
        let spec = self.param_spec_of(&function).unwrap_or_default();
        self.solve_from_passed(&function, call, &mut solution, body)?;
        let own = |name: &str| function.parameters.find(name).is_some();
        let positional = function.parameters.posonlyargs.iter().chain(&function.parameters.args).map(Some).chain(std::iter::repeat(None)).take(rewritten.arguments.args.len());
        let named = rewritten.arguments.keywords.iter().map(|keyword| keyword.arg.as_ref().and_then(|name| function.parameters.find(name.as_str())));
        let annotations = positional.map(|param| param.and_then(|found| found.annotation())).chain(named.map(|param| param.and_then(|found| found.annotation()))).collect::<Vec<_>>();
        let keyword_values = rewritten.arguments.keywords.iter_mut().map(|keyword| &mut keyword.value);
        let mut values = rewritten.arguments.args.iter_mut().chain(keyword_values).collect::<Vec<_>>();
        for (index, annotation) in annotations.into_iter().enumerate() {
            if let (Some(written), Some([before @ .., arg])) = (annotation, values.get_mut(..=index)) {
                self.solve_from(written, (before, arg), (&function, &[spec.as_str()]), &mut solution, (held, block, body))?;
            }
        }
        for keyword in &mut rewritten.arguments.keywords {
            if let Some(name) = keyword.arg.as_mut().filter(|name| !own(name.as_str())) {
                name.id = packed_name(Some(name.as_str()), 0).into();
            }
        }
        let name = self.function_instance(&function, &solution)?;
        rewritten.func = Box::new(name_expr(&name, call.func.range()));
        Ok(Some(rewritten))
    }

    /// What the arguments of `outer` say of the type parameters that `inner`,
    /// the call that answers the function `outer` calls, gives no value for:
    /// `lift(lambda n: n + 1)(Box(2))` takes an `int` in its lambda. `takes` are
    /// the parameters of the function answered. `None` when there is none.
    fn solve_from_outer(&mut self, function: &StmtFunctionDef, takes: &Expr, (inner, outer): (&ruff_python_ast::ExprCall, &ruff_python_ast::ExprCall), body: &mut Body) -> Option<CallSolution> {
        let given = given_arguments(function, inner)?;
        let (waiting, known): (Vec<_>, Vec<_>) = given.iter().partition(|argument| self.has_no_own_type(&argument.value));
        let params = self.function_type_param_names(function);
        let waits = |param: &String| waiting.iter().any(|argument| mentions_one_of(&argument.annotation, [param.as_str()])) && !known.iter().any(|argument| mentions_one_of(&argument.annotation, [param.as_str()]));
        let open = params.iter().filter(|param| waits(param)).cloned().collect::<Vec<_>>();
        let is_plain = outer.arguments.keywords.is_empty() && !outer.arguments.args.iter().any(Expr::is_starred_expr);
        if open.is_empty() || !is_plain || !mentions_one_of(takes, open.iter().map(String::as_str)) {
            return None;
        }
        let supplied = outer.arguments.args.iter().map(|value| {
            let argument = GivenArgument { name: String::new(), annotation: takes.clone(), declared: None, value: value.clone(), is_rest: false };
            self.argument_type(&argument, body)
        });
        let types = supplied.collect::<Option<Vec<_>>>()?;
        let mut solution = CallSolution::default();
        let Expr::List(listed) = takes else {
            let is_spec = matches!(takes, Expr::Name(name) if self.param_spec_of(function).as_deref() == Some(name.id.as_str()));
            solution.pack = Some(types.into_iter().map(|ty| PackedParameter { name: None, ty, kind: ParameterKind::Required }).collect());
            return is_spec.then_some(solution);
        };
        let mut evidence = Instantiation::new(params.iter().map(|name| self.intern_name(name)).collect());
        for (annotation, supplied_type) in listed.elts.iter().zip(types) {
            let declared = self.with_type_params(params.clone(), |this| this.annotation_to_hir(annotation)).ok()?;
            self.collect_open_evidence((declared, supplied_type), self.span(outer.range()), &mut evidence);
        }
        self.solve_type_evidence(&mut evidence);
        for name in open {
            let symbol = self.intern_name(&name);
            solution.types.extend(evidence.binding(symbol).map(|ty| (name, ty)));
        }
        (!solution.types.is_empty()).then_some(solution)
    }

    /// Whether `value` is a function whose types only its use says: a lambda, a
    /// builtin, a generic function.
    fn has_no_own_type(&self, value: &Expr) -> bool {
        let Some(name) = dotted_name(value) else {
            return value.is_lambda_expr();
        };
        let root = name.split_once('.').map_or(name.as_str(), |(root, _)| root);
        if self.scope.locals.contains_key(root) {
            return false;
        }
        let is_generic = self.generic_functions.get(&name).is_some_and(|function| !self.function_type_param_names(function).is_empty());
        is_generic || !self.program_binds_name(root)
    }

    /// Take the parameter list from the arguments `call` passes on, where the
    /// callable it passes has no declared parameters: `run(str.upper, "a")`.
    fn solve_from_passed(&mut self, function: &StmtFunctionDef, call: &ruff_python_ast::ExprCall, solution: &mut CallSolution, body: &mut Body) -> Result<(), SmeltError> {
        let spec = self.param_spec_of(function).unwrap_or_default();
        let given = call.arguments.args.get(positional_parameters(&function.parameters)..).unwrap_or_default();
        let takes_packed = matches!(function.parameters.vararg.as_deref().and_then(|param| param.annotation.as_deref()), Some(Expr::Attribute(_)));
        let mut callables = function.parameters.posonlyargs.iter().chain(&function.parameters.args).zip(&call.arguments.args);
        let is_undeclared = callables.any(|(param, arg)| {
            param.annotation().is_some_and(|annotation| mentions_one_of(annotation, [spec.as_str()])) && (arg.is_lambda_expr() || self.callable_reference(arg, given.len(), body).is_some())
        });
        if !takes_packed || !is_undeclared || !call.arguments.keywords.is_empty() {
            return Ok(());
        }
        // Lowered once for the types: the call lowers them again.
        let types = given.iter().map(|arg| self.expression(arg, body).map(|value| Self::expr_ty(body, value))).collect::<Result<Vec<_>, _>>()?;
        solution.pack = Some(types.into_iter().map(|ty| PackedParameter { name: None, ty, kind: ParameterKind::Required }).collect());
        Ok(())
    }

    /// The function of this module that `call` names.
    fn called_function(&self, call: &ruff_python_ast::ExprCall) -> Option<std::rc::Rc<StmtFunctionDef>> {
        let name = dotted_name(&call.func)?;
        let root = name.split_once('.').map_or(name.as_str(), |(root, _)| root);
        self.generic_functions.get(&name).filter(|_| !self.scope.locals.contains_key(root)).cloned()
    }

    /// The generic function of this module that `call` names.
    fn called_generic(&self, call: &ruff_python_ast::ExprCall) -> Option<std::rc::Rc<StmtFunctionDef>> {
        self.called_function(call).filter(|function| !self.function_type_param_names(function).is_empty())
    }

    /// The type of the lambda `arg`, passed for a parameter annotated
    /// `annotation` of what the call `inner` of `function` answers: that call
    /// says what the lambda takes.
    fn passed_lambda_type(&mut self, arg: &Expr, annotation: &Expr, (function, inner): (&StmtFunctionDef, &ruff_python_ast::ExprCall), body: &mut Body) -> Option<TypeId> {
        let (Expr::Lambda(lambda), (Expr::List(listed), _)) = (arg, callable_parts(annotation)?) else {
            return None;
        };
        let given = given_arguments(function, inner)?;
        let params = self.function_type_param_names(function);
        let mut evidence = Instantiation::new(params.iter().map(|name| self.intern_name(name)).collect());
        for argument in &given {
            let declared = self.with_type_params(params.clone(), |this| this.annotation_to_hir(&argument.annotation)).ok();
            if let (Some(ty), Some(supplied)) = (declared, self.argument_type(argument, body)) {
                self.collect_open_evidence((ty, supplied), self.span(inner.range()), &mut evidence);
            }
        }
        self.solve_type_evidence(&mut evidence);
        let mut takes = Vec::new();
        for written in &listed.elts {
            let declared = self.with_type_params(params.clone(), |this| this.annotation_to_hir(written)).ok()?;
            takes.push(self.instantiate(declared, &evidence));
        }
        let enclosing = std::mem::replace(&mut self.purpose, LoweringPurpose::Type);
        let closure = self.lambda_closure(lambda, &takes, None, body);
        self.purpose = enclosing;
        Some(Self::expr_ty(body, closure.ok()?.expr))
    }

    /// The generic function that `call`, itself called, runs, and the call of
    /// it: of a method (`bus.tagged(7)(f)`) that answers a function of a type
    /// parameter which only its own call gives, the method as a function.
    fn answering_call(&mut self, call: &ruff_python_ast::ExprCall, body: &mut Body) -> Option<(std::rc::Rc<StmtFunctionDef>, ruff_python_ast::ExprCall)> {
        if let Some(function) = self.called_generic(call) {
            return Some((function, call.clone()));
        }
        let (method, direct) = self.called_method(call, body)?;
        self.answers_open_callable(&method).then(|| (std::rc::Rc::new(method), direct))
    }

    /// Whether `function` answers a callable that takes a type parameter which
    /// none of its own parameters mentions.
    fn answers_open_callable(&self, function: &StmtFunctionDef) -> bool {
        let Some((takes, _)) = function.returns.as_deref().and_then(callable_parts) else {
            return false;
        };
        let is_given = |param: &str| function.parameters.iter().filter_map(|given| given.annotation()).any(|annotation| mentions_one_of(annotation, [param]));
        self.function_type_param_names(function).iter().any(|param| mentions_one_of(takes, [param.as_str()]) && !is_given(param))
    }

    /// Add to `solution` what the argument `arg` of a parameter annotated
    /// `annotation` says about the type parameters `open`. An argument whose
    /// type only its lowering tells is evaluated first, into `held`, and so are
    /// those `before` it that may not be evaluated after it.
    #[expect(clippy::too_many_arguments, reason = "the call's facts beside the lowering position")]
    fn solve_from(
        &mut self,
        annotation: &Expr,
        (before, arg): (&mut [&mut Expr], &mut Expr),
        (function, open): (&StmtFunctionDef, &[&str]),
        solution: &mut CallSolution,
        (held, block, body): (&mut Vec<String>, smelt_hir::BlockId, &mut Body),
    ) -> Result<(), SmeltError> {
        let is_known = solution.pack.as_ref().is_some_and(|pack| arg.is_lambda_expr() || self.callable_reference(arg, pack.len(), body).is_some());
        if is_known || !mentions_one_of(annotation, open.iter().copied()) {
            return Ok(());
        }
        let (given, ty) = if let Some(found) = self.named_callable(arg, body) {
            found
        } else {
            for earlier in before {
                if !self.may_swap(earlier, arg) {
                    self.hold_in_place(earlier, (&mut *held, block), None, body)?;
                }
            }
            let (name, ty) = self.hold_value(arg, block, body)?;
            held.push(name);
            (self.packed_of(ty, &[], None), ty)
        };
        let spec = self.param_spec_of(function);
        self.unify_annotation(annotation, (ty, given), (spec.as_deref(), open), solution);
        Ok(())
    }

    /// The parameters and the type of a callable that `arg` names, or that the
    /// call `arg` of a function answers.
    fn named_callable(&mut self, arg: &Expr, body: &Body) -> Option<(Vec<PackedParameter>, TypeId)> {
        let Expr::Name(name) = arg else {
            let Expr::Call(call) = arg else {
                return None;
            };
            let Item::Function(made) = self.item_ref(*self.items.get(call.func.as_name_expr()?.id.as_str())?) else {
                return None;
            };
            let ty = (made.type_params.is_empty() && !made.is_async).then_some(made.return_ty)?;
            return self.callable_type(ty).is_some().then(|| (self.packed_of(ty, &[], None), ty));
        };
        if let Some(&local) = self.scope.locals.get(name.id.as_str()) {
            let callback = self.scope.local_callbacks.get(name.id.as_str());
            let variadics = callback.map(|known| FunctionVariadics { vararg: known.vararg, kwarg: known.kwarg });
            let names = callback.map_or(&[][..], |known| known.names.as_slice());
            let ty = Self::local_ty(body, local);
            return Some((self.packed_of(ty, names, variadics), ty));
        }
        let Item::Function(found) = self.item_ref(*self.items.get(name.id.as_str())?) else {
            return None;
        };
        let function = found.clone();
        let ty = self.function_item_type(&function);
        let names = function.params.iter().map(|param| self.ctx.krate.symbols.get(param.name).unwrap_or_default().to_owned()).collect::<Vec<_>>();
        let variadics = self.items.get(name.id.as_str()).and_then(|item| self.variadics_of(*item));
        Some((self.packed_of(ty, &names, variadics), ty))
    }

    /// The parameter list of the callable type `ty`.
    fn packed_of(&self, ty: TypeId, names: &[String], variadics: Option<FunctionVariadics>) -> Vec<PackedParameter> {
        let Some(function) = self.callable_type(ty) else {
            return Vec::new();
        };
        let required = function.required_params.unwrap_or(function.params.len());
        let kind_of = |index: usize| match variadics {
            Some(FunctionVariadics { vararg: Some(rest), .. }) if rest.index == index => ParameterKind::Rest(rest.item_ty),
            Some(FunctionVariadics { kwarg: Some(rest), .. }) if rest.index == index => {
                if rest.is_typed_dict { ParameterKind::NamedKeywords(rest.value_ty) } else { ParameterKind::Keywords(rest.value_ty) }
            }
            _ if index >= required => ParameterKind::Defaulted,
            _ => ParameterKind::Required,
        };
        function.params.iter().enumerate().map(|(index, param)| PackedParameter { name: names.get(index).cloned(), ty: *param, kind: kind_of(index) }).collect()
    }

    /// Match `annotation` with the callable type `ty`, whose parameters are
    /// `given`, for the type parameters `open`.
    fn unify_annotation(
        &self,
        annotation: &Expr,
        (ty, given): (TypeId, Vec<PackedParameter>),
        (spec, open): (Option<&str>, &[&str]),
        solution: &mut CallSolution,
    ) {
        if let Expr::Name(name) = annotation {
            if open.contains(&name.id.as_str()) {
                solution.types.entry(name.id.to_string()).or_insert(ty);
            }
            return;
        }
        let (Some((takes, answers)), Some(callable)) = (callable_parts(annotation), self.callable_type(ty)) else {
            if let (Expr::Subscript(subscript), Some(Type::Future(inner))) = (annotation, self.ctx.krate.types.get(ty)) {
                let awaited = match subscript.slice.as_ref() {
                    Expr::Tuple(tuple) => tuple.elts.last(),
                    single => Some(single),
                };
                if let Some(answered) = awaited {
                    self.unify_annotation(answered, (*inner, Vec::new()), (spec, open), solution);
                }
            }
            return;
        };
        let (listed, takes_rest) = match takes {
            Expr::List(list) => (list.elts.as_slice(), false),
            Expr::Subscript(subscript) => match subscript.slice.as_ref() {
                Expr::Tuple(tuple) => (tuple.elts.split_last().map_or(&[][..], |(_, leading)| leading), true),
                _ => (&[][..], true),
            },
            Expr::Name(name) => (&[][..], Some(name.id.as_str()) == spec),
            _ => (&[][..], false),
        };
        for (written, packed) in listed.iter().zip(&given) {
            self.unify_annotation(written, (packed.ty, Vec::new()), (spec, open), solution);
        }
        if takes_rest && solution.pack.is_none() {
            solution.pack = Some(given.into_iter().skip(listed.len()).collect());
        }
        self.unify_annotation(answers, (callable.return_ty, Vec::new()), (spec, open), solution);
    }

    /// The name of `function` at `solution`, lowered when first asked for.
    fn function_instance(&mut self, function: &StmtFunctionDef, solution: &CallSolution) -> Result<String, SmeltError> {
        if let Some((slot, written)) = written_elsewhere(function.name.as_str()) {
            return self.instance_elsewhere((slot, &written), solution);
        }
        let span = self.span(function.range);
        let spec = self.param_spec_of(function);
        if spec.is_some() && solution.pack.is_none() {
            return Err(SmeltError::type_constraint(span, format!("the parameters `{}` stands for are not known at this call of '{}'", spec.unwrap_or_default(), function.name)));
        }
        let key = self.instance_key_of(function, solution);
        let known = self.ctx.krate.instances.find(&key);
        if let Some(made) = known.and_then(|id| self.program_classes.made_copies.borrow().get(&id).map(|copy| copy.name.clone())) {
            return made;
        }
        let name = self.copy_name(function.name.as_str(), solution);
        let id = self.ctx.krate.request_instance(key, None);
        let made = MadeCopy { slot: self.module_slot, function: function.name.to_string(), name: Ok(name.clone()) };
        self.program_classes.made_copies.borrow_mut().insert(id, made);
        let lowered = self.lower_copy(function, solution, &name);
        let outcome = lowered.as_ref().map_or(Outcome::Unresolved(Unresolved::DoesNotSettle), |item| Outcome::Body(*item));
        self.ctx.krate.instances.settle(id, outcome);
        match lowered {
            Ok(item) => {
                self.pending_module_items.push(item);
                self.exports.remove(&name);
                Ok(name)
            }
            Err(error) => {
                if let Some(copy) = self.program_classes.made_copies.borrow_mut().get_mut(&id) {
                    copy.name = Err(error.clone());
                }
                Err(error)
            }
        }
    }

    /// The function that `name`, one of its copies, is made from.
    fn written_function_of(&self, name: &str) -> Option<String> {
        self.program_classes.made_copies.borrow().values().find(|copy| copy.name.as_deref() == Ok(name)).map(|copy| copy.function.clone())
    }

    /// What asks for `function` at `solution`, wherever the call is.
    fn instance_key_of(&mut self, function: &StmtFunctionDef, solution: &CallSolution) -> InstanceKey {
        let written = |this: &mut Self, name: &str| Definition::Written { module: this.file_id, name: this.intern_name(name) };
        let declaration = written(self, function.name.as_str());
        let binding = solution.types.iter().map(|(param, ty)| (self.intern_name(param), *ty)).collect::<Vec<_>>();
        let mut given = solution.slots.iter().map(|(param, ty)| (self.intern_name(param), Given::Slot(*ty))).collect::<Vec<_>>();
        for (param, name) in &solution.classes {
            // One the program does not define, `int`, has no item.
            let class = self.items.get(name).copied().map_or_else(|| written(self, name), Definition::Item);
            given.push((self.intern_name(param), Given::Class(class)));
        }
        if let (Some(spec), Some(pack)) = (self.param_spec_of(function), &solution.pack) {
            let list = pack.iter().map(|packed| GivenParameter { name: packed.name.as_ref().map(|name| self.intern_name(name)), ty: packed.ty, kind: packed.kind }).collect();
            given.push((self.intern_name(&spec), Given::Parameters(list)));
        }
        InstanceKey::written(&self.ctx.krate.types, declaration, binding, given)
    }

    /// Lower `function` at `solution` under `name`.
    fn lower_copy(&mut self, function: &StmtFunctionDef, solution: &CallSolution, name: &str) -> Result<ItemId, SmeltError> {
        let spec = self.param_spec_of(function);
        let mut instance = function.clone();
        instance.name.id = name.into();
        let pack = solution.pack.iter().flatten().enumerate().map(|(position, packed)| self.instance_parameter(packed, position)).collect();
        let mut types = solution.types.iter().map(|(param, ty)| (param.as_str(), self.type_named(*ty))).collect::<HashMap<_, _>>();
        types.extend(solution.classes.iter().map(|(param, class)| (param.as_str(), class.clone())));
        self.set_slots(&mut instance, solution);
        let names = InstanceNames { function: function.name.as_str(), spec: spec.as_deref(), pack, types, packed: Self::packed_parameters(function, spec.as_deref()), range: function.range };
        self.declare_instance_params(&mut instance, solution, &names);
        self.refused_container = None;
        let mut lowered = self.lower_instance(&instance, &names);
        if lowered.is_err()
            && let Some(returning) = self.with_slot_results(&instance, function, solution)
        {
            lowered = self.lower_instance(&returning, &names);
        }
        lowered
    }

    /// A name for the copy of `function` that `solution` asks for: `label$dog`,
    /// which no Python name is, and `label_dog` in the generated code.
    fn copy_name(&self, function: &str, solution: &CallSolution) -> String {
        let written = function.trim_start_matches("__smelt_");
        let base = written.split_once(METHOD_OF).map_or_else(|| written.to_owned(), |(method, owner)| {
            let (class, form) = owner.split_at(owner.find('$').unwrap_or(owner.len()));
            format!("{}_{method}{form}", snake_name(class))
        });
        let packed = solution.pack.iter().flatten().map(|parameter| parameter.ty);
        let types = solution.types.values().chain(solution.slots.values()).copied().chain(packed);
        let mut words = types.map(|ty| self.type_word(ty)).chain(solution.classes.values().map(|class| snake_name(class))).collect::<Vec<_>>();
        words.dedup();
        words.truncate(COPY_NAME_WORDS);
        let stem = std::iter::once(base).chain(words).collect::<Vec<_>>().join("$");
        let mut copies = self.program_classes.copies.borrow_mut();
        let name = if copies.contains(&stem) { (2..=copies.len().saturating_add(2)).map(|count| format!("{stem}${count}")).find(|name| !copies.contains(name)).unwrap_or(stem) } else { stem };
        copies.insert(name.clone());
        name
    }

    /// The word for `ty` in the name of a copy.
    fn type_word(&self, ty: TypeId) -> String {
        let of = |outer: &str, inner: TypeId| format!("{outer}_{}", self.type_word(inner));
        match self.ctx.krate.types.get(ty) {
            Some(Type::PyInt) => "int".to_owned(),
            Some(Type::Float) => "float".to_owned(),
            Some(Type::PyStr) => "str".to_owned(),
            Some(Type::Bool) => "bool".to_owned(),
            Some(Type::None(_)) => "none".to_owned(),
            Some(Type::List(item)) => of("list", *item),
            Some(Type::Set(item)) => of("set", *item),
            Some(Type::Dict(key, _)) => of("dict", *key),
            Some(Type::Tuple(_)) => "tuple".to_owned(),
            Some(Type::Class { args, .. }) if self.any_length_item(ty).is_some() => format!("tuple_{}", args.first().map_or_else(String::new, |item| self.type_word(*item))),
            Some(Type::Class { .. }) if self.is_range(ty) => "range".to_owned(),
            Some(Type::Class { args, .. }) if self.frozen_members(ty).is_some() => format!("frozen_{}", args.first().map_or_else(String::new, |members| self.type_word(*members))),
            Some(Type::Optional(inner, _)) => of("optional", *inner),
            Some(Type::Generator { yield_ty, .. }) => of("generator", *yield_ty),
            Some(Type::Function(_)) => "function".to_owned(),
            Some(Type::Class { name, .. } | Type::TypeParam { name }) => snake_name(self.ctx.krate.symbols.source(*name).unwrap_or("class")),
            Some(Type::Union(_)) => "union".to_owned(),
            _ => "any".to_owned(),
        }
    }

    /// Make the copies of each function with constraints that does not lower on
    /// its own: one for every type it is written for, called or not.
    fn write_constraint_copies(&mut self) {
        let mut names = self.lowered_per_call.keys().cloned().collect::<Vec<_>>();
        names.sort_unstable();
        for name in names {
            let Some(function) = self.definition(&name) else {
                continue;
            };
            let fixed = self.fixed_type_params(&function);
            if fixed.is_empty() || self.param_spec_of(&function).is_some() || fixed.iter().any(|(_, facts)| facts.constraints.is_empty()) {
                continue;
            }
            let mut solutions = vec![CallSolution::default()];
            for (param, facts) in fixed {
                let types = facts.constraints.iter().filter_map(|constraint| self.annotation_to_hir(constraint).ok()).collect::<Vec<_>>();
                let extended = |known: &CallSolution, ty: TypeId| {
                    let mut solution = known.clone();
                    solution.types.insert(param.clone(), ty);
                    solution
                };
                solutions = solutions.iter().flat_map(|known| types.iter().map(|ty| extended(known, *ty)).collect::<Vec<_>>()).collect();
            }
            for solution in solutions {
                // A type nothing calls it with refuses nothing.
                drop(self.function_instance(&function, &solution));
            }
        }
    }

    /// Lower `instance` with the types `names` gives its type parameters.
    fn lower_instance(&mut self, instance: &StmtFunctionDef, names: &InstanceNames<'_>) -> Result<ItemId, SmeltError> {
        let mut stmt = Stmt::FunctionDef(instance.clone());
        ruff_python_ast::visitor::transformer::Transformer::visit_stmt(names, &mut stmt);
        let Stmt::FunctionDef(mut lowered) = stmt else {
            return Err(SmeltError::unsupported(self.span(instance.range), "internal: an instance is not a function"));
        };
        self.settle_type_tests(&mut lowered);
        if ruff_python_ast::helpers::any_over_body(&lowered.body, |expr| matches!(expr, Expr::Name(read) if names.packed.contains(read.id.as_str()))) {
            let name = names.function;
            return Err(SmeltError::unsupported(self.span(instance.range), format!("'{name}' reads the arguments of its `ParamSpec` other than to pass them on")));
        }
        let loops = std::mem::take(&mut self.enclosing_loops);
        let handled = std::mem::take(&mut self.handled_exceptions);
        let item = self.eagerly(|this| this.function_def(&lowered));
        self.enclosing_loops = loops;
        self.handled_exceptions = handled;
        item
    }

    /// Give the parameters of `instance` the types of the values passed, and
    /// take out those that a class was given for.
    fn set_slots(&mut self, instance: &mut StmtFunctionDef, solution: &CallSolution) {
        let parameters = instance.parameters.as_mut();
        for list in [&mut parameters.posonlyargs, &mut parameters.args, &mut parameters.kwonlyargs] {
            list.retain(|param| !solution.classes.contains_key(param.name().as_str()));
            for param in list {
                if let Some(slot) = solution.slots.get(param.name().as_str()) {
                    param.parameter.annotation = Some(Box::new(name_expr(&self.type_named(*slot), param.range)));
                    param.default = None;
                }
            }
        }
    }

    /// Give `instance` the type parameters it still has: its own without the
    /// solved ones, and those of the caller that the solution names.
    fn declare_instance_params(&self, instance: &mut StmtFunctionDef, solution: &CallSolution, names: &InstanceNames<'_>) {
        let given = solution.pack.iter().flatten().map(|packed| packed.ty).chain(solution.types.values().copied()).chain(solution.slots.values().copied());
        let mut free = std::collections::BTreeSet::new();
        for ty in given {
            self.free_type_params(ty, &mut free);
        }
        let own = instance.type_params.iter().flat_map(|params| params.iter()).filter(|param| !matches!(param, ruff_python_ast::TypeParam::ParamSpec(_)) && !names.types.contains_key(param.name().as_str())).cloned().collect::<Vec<_>>();
        let added = free.into_iter().filter(|name| !own.iter().any(|param| param.name().as_str() == name)).collect::<Vec<_>>();
        let declared = synthesized_statements(&format!("def f[{}](): pass", added.join(", ")), instance.range).pop();
        let mut extra = match declared {
            Some(Stmt::FunctionDef(function)) => function.type_params.map_or_else(Vec::new, |params| params.type_params.into_iter().collect()),
            _ => Vec::new(),
        };
        self.write_bounds(&mut extra);
        let all = own.into_iter().chain(extra).collect::<Vec<_>>();
        instance.type_params = (!all.is_empty()).then(|| {
            Box::new(ruff_python_ast::TypeParams { range: instance.range, node_index: ruff_python_ast::AtomicNodeIndex::NONE, type_params: all.into_iter().collect() })
        });
    }

    /// Add the names of the type parameters in `ty` to `found`.
    fn free_type_params(&self, ty: TypeId, found: &mut std::collections::BTreeSet<String>) {
        match self.ctx.krate.types.get(ty) {
            Some(Type::TypeParam { name }) => found.extend(self.ctx.krate.symbols.get(*name).map(str::to_owned)),
            Some(kind) => kind.children().for_each(|child| self.free_type_params(child, found)),
            None => {}
        }
    }

    /// The names of the parameters that take a `ParamSpec`'s arguments, in
    /// `function` and in the functions in it.
    fn packed_parameters(function: &StmtFunctionDef, spec: Option<&str>) -> HashSet<String> {
        /// Collects them.
        struct Packed<'a>(Option<&'a str>, HashSet<String>);
        impl ruff_python_ast::visitor::Visitor<'_> for Packed<'_> {
            fn visit_parameter(&mut self, parameter: &ruff_python_ast::Parameter) {
                if let Some(Expr::Attribute(attribute)) = parameter.annotation.as_deref()
                    && matches!(attribute.value.as_ref(), Expr::Name(name) if Some(name.id.as_str()) == self.0)
                {
                    self.1.insert(parameter.name.to_string());
                }
            }
        }
        let mut found = Packed(spec, HashSet::new());
        ruff_python_ast::visitor::Visitor::visit_parameters(&mut found, &function.parameters);
        ruff_python_ast::visitor::Visitor::visit_body(&mut found, &function.body);
        found.1
    }

    /// A packed parameter as an instance declares it.
    fn instance_parameter(&mut self, packed: &PackedParameter, position: usize) -> InstanceParameter {
        let ty = self.type_named(packed.ty);
        let (annotation, stars, default) = match packed.kind {
            ParameterKind::Required => (ty.clone(), "", ""),
            ParameterKind::Defaulted => (ty.clone(), "", " = None"),
            ParameterKind::Rest(item) => (self.type_named(item), "*", ""),
            ParameterKind::Keywords(value) => (self.type_named(value), "**", ""),
            ParameterKind::NamedKeywords(class) => (format!("Unpack[{}]", self.type_named(class)), "**", ""),
        };
        InstanceParameter { name: packed_name(packed.name.as_deref(), position), ty, annotation, stars, default }
    }

    /// A name that an annotation can give the type `ty`.
    fn type_named(&mut self, ty: TypeId) -> String {
        let name = format!("__smelt_type_{}", ty.0);
        self.type_aliases.insert(name.clone(), TypeAliasDef::of(ty));
        name
    }
}
