// Classes generic over a `ParamSpec`.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// A class cannot be written once per parameter list: its values are stored,
// passed and compared by their type. Its `ParamSpec` is therefore an ordinary
// type parameter, which stands for the tuple of the arguments:
//
//     class Task[**P, R]:
//         def __init__(self, f: Callable[P, R]) -> None: ...
//         def run(self, *args: P.args, **kwargs: P.kwargs) -> R:
//             return self.f(*args, **kwargs)
//
// has a field `Fn(P) -> R` and a method `run(self, args: P) -> R`, which
// passes the tuple on. A function given for the callable is called with the
// tuple's items (`lambda t: add(t[0], t[1])`), and a call of the method makes
// the tuple (`task.run((1, 2))`).

/// What the name of a parameter that takes the tuple starts with.
const PACKED_TUPLE: &str = "__smelt_packed_tuple_";

/// Rewrites one class, or the uses of the classes of a module.
struct SpecClasses<'a> {
    /// The classes generic over a `ParamSpec`.
    classes: &'a std::collections::BTreeSet<String>,
    /// The `ParamSpec` of the class being rewritten.
    spec: Option<String>,
    /// The parameters that take its arguments.
    packed: HashSet<String>,
}

/// `tuple[..]` of `items`.
fn tuple_annotation(items: Vec<Expr>, range: TextRange) -> Option<Expr> {
    let mut made = synthesized_expression("tuple[()]", range)?;
    if let Expr::Subscript(subscript) = &mut made
        && let Expr::Tuple(tuple) = subscript.slice.as_mut()
    {
        tuple.elts = items;
    }
    Some(made)
}

impl SpecClasses<'_> {
    /// Whether `expr` names the `ParamSpec`.
    fn is_spec(&self, expr: &Expr) -> bool {
        matches!((expr, &self.spec), (Expr::Name(name), Some(spec)) if name.id.as_str() == spec)
    }

    /// Replace `*args: P.args, **kwargs: P.kwargs` by one parameter.
    fn pack_parameters(&self, parameters: &mut ruff_python_ast::Parameters) {
        let is_packed = |param: &ruff_python_ast::Parameter| matches!(param.annotation.as_deref(), Some(Expr::Attribute(attribute)) if self.is_spec(&attribute.value));
        if !parameters.vararg.as_deref().is_some_and(is_packed) {
            return;
        }
        let Some(vararg) = parameters.vararg.take() else {
            return;
        };
        parameters.kwarg = None;
        let spec = self.spec.as_deref().unwrap_or_default();
        parameters.args.push(positional_parameter(&format!("{PACKED_TUPLE}{}", vararg.name), name_expr(spec, vararg.range)));
    }
}

impl ruff_python_ast::visitor::transformer::Transformer for SpecClasses<'_> {
    fn visit_stmt(&self, stmt: &mut Stmt) {
        ruff_python_ast::visitor::transformer::walk_stmt(self, stmt);
        if let Stmt::FunctionDef(function) = stmt {
            self.pack_parameters(&mut function.parameters);
        }
    }

    fn visit_expr(&self, expr: &mut Expr) {
        ruff_python_ast::visitor::transformer::walk_expr(self, expr);
        match expr {
            // `Task[[int, str], bool]`: the list is the tuple.
            Expr::Subscript(subscript) if expr_type_name(&subscript.value).is_some_and(|name| self.classes.contains(name)) => {
                let items = match subscript.slice.as_mut() {
                    Expr::Tuple(tuple) => tuple.elts.as_mut_slice(),
                    single => std::slice::from_mut(single),
                };
                for item in items {
                    if let Expr::List(list) = item
                        && let Some(tuple) = tuple_annotation(list.elts.clone(), list.range)
                    {
                        *item = tuple;
                    }
                }
            }
            // `Callable[P, R]` takes the tuple.
            Expr::Subscript(subscript) if self.spec.is_some() && expr_type_name(&subscript.value) == Some("Callable") => {
                if let Expr::Tuple(tuple) = subscript.slice.as_mut()
                    && let Some(first) = tuple.elts.first_mut()
                    && let Some(taken) = self.taken(first)
                {
                    *first = taken;
                }
            }
            Expr::Call(call) => {
                let is_packed = |value: &Expr| matches!(value, Expr::Name(name) if self.packed.contains(name.id.as_str()));
                for arg in &mut call.arguments.args {
                    if let Expr::Starred(starred) = arg
                        && let Expr::Name(name) = starred.value.as_ref()
                        && is_packed(&starred.value)
                    {
                        *arg = name_expr(&format!("{PACKED_TUPLE}{}", name.id), starred.range);
                    }
                }
                call.arguments.keywords = call.arguments.keywords.iter().filter(|keyword| keyword.arg.is_some() || !is_packed(&keyword.value)).cloned().collect();
            }
            _ => {}
        }
    }
}

impl SpecClasses<'_> {
    /// The parameter list `P` or `Concatenate[int, P]` is, with the tuple in
    /// the place of `P`.
    fn taken(&self, written: &Expr) -> Option<Expr> {
        let elts = match written {
            Expr::Name(_) if self.is_spec(written) => vec![written.clone()],
            Expr::Subscript(subscript) if expr_type_name(&subscript.value) == Some("Concatenate") => match subscript.slice.as_ref() {
                Expr::Tuple(tuple) if tuple.elts.last().is_some_and(|last| self.is_spec(last)) => tuple.elts.clone(),
                _ => return None,
            },
            _ => return None,
        };
        let mut list = synthesized_expression("[x]", written.range())?;
        if let Expr::List(made) = &mut list {
            made.elts = elts;
        }
        Some(list)
    }
}

/// A call with the arguments of a `ParamSpec` as one tuple.
struct PackedCall {
    /// The call.
    call: ruff_python_ast::ExprCall,
    /// Evaluates its arguments first, in the order written.
    held: Option<smelt_hir::BlockId>,
}

/// The `ParamSpec` that `class` is generic over, with the module's in
/// `declared`.
fn class_param_spec(class: &StmtClassDef, declared: &std::collections::BTreeSet<String>) -> Option<String> {
    let own = class.type_params.iter().flat_map(|params| params.iter()).find_map(|param| match param {
        ruff_python_ast::TypeParam::ParamSpec(spec) => Some(spec.name.to_string()),
        _ => None,
    });
    own.or_else(|| declared.iter().find(|spec| class.bases().iter().any(|base| matches!(base, Expr::Subscript(_)) && mentions_one_of(base, [spec.as_str()]))).cloned())
}

/// The parameters that take the arguments of `spec` in the methods of `class`.
fn packed_in_class(class: &StmtClassDef, spec: &str) -> HashSet<String> {
    let methods = class.body.iter().filter_map(|stmt| match stmt {
        Stmt::FunctionDef(method) => Some(ModuleBuilder::packed_parameters(method, Some(spec))),
        _ => None,
    });
    methods.flatten().collect()
}

impl ModuleBuilder<'_> {
    /// `module` with the classes generic over a `ParamSpec` rewritten, or
    /// `None` when it has none.
    fn with_spec_classes_packed(&mut self, module: &ModModule) -> Option<ModModule> {
        use ruff_python_ast::visitor::transformer::Transformer as _;
        let declared = declared_param_specs(module);
        for stmt in &module.body {
            if let Stmt::ClassDef(class) = stmt
                && let Some(spec) = class_param_spec(class, &declared)
            {
                self.spec_classes.insert(class.name.to_string(), spec);
            }
        }
        if self.spec_classes.is_empty() {
            return None;
        }
        let classes = self.spec_classes.keys().cloned().collect::<std::collections::BTreeSet<_>>();
        let mut rewritten = module.clone();
        for stmt in &mut rewritten.body {
            let mut within = SpecClasses { classes: &classes, spec: None, packed: HashSet::new() };
            if let Stmt::ClassDef(class) = stmt
                && let Some(spec) = self.spec_classes.get(class.name.as_str())
            {
                within.packed = packed_in_class(class, spec);
                within.spec = Some(spec.clone());
                for param in class.type_params.iter_mut().flat_map(|params| params.type_params.iter_mut()) {
                    if let ruff_python_ast::TypeParam::ParamSpec(own) = param {
                        *param = ruff_python_ast::TypeParam::TypeVar(ruff_python_ast::TypeParamTypeVar { range: own.range, node_index: ruff_python_ast::AtomicNodeIndex::NONE, name: own.name.clone(), bound: None, default: None });
                    }
                }
            }
            within.visit_stmt(stmt);
        }
        Some(rewritten)
    }

    /// `call` of a member whose last parameter takes the tuple of a
    /// `ParamSpec`'s arguments, with that tuple made. `types` are those of the
    /// parameters.
    fn packed_member_call(&mut self, call: &ruff_python_ast::ExprCall, names: &[String], types: &[TypeId], body: &mut Body) -> Result<Option<PackedCall>, SmeltError> {
        let Some(position) = names.iter().rposition(|name| name.starts_with(PACKED_TUPLE))else {
            return Ok(None);
        };
        // A method of the class passes its own tuple on.
        if matches!(call.arguments.args.get(position), Some(Expr::Name(name)) if name.id.starts_with(PACKED_TUPLE)) {
            return Ok(None);
        }
        // So it does with one it holds: `self.task(*self.args)`.
        if let Some([Expr::Starred(starred)]) = call.arguments.args.get(position..)
            && let Some(ty) = self.unpacked_type(&starred.value, body)
            && matches!(self.ctx.krate.types.get(ty), Some(Type::TypeParam { name }) if self.is_tuple_param(*name))
        {
            let mut passed = call.clone();
            if let Some(last) = passed.arguments.args.last_mut() {
                *last = Expr::clone(&starred.value);
            }
            return Ok(Some(PackedCall { call: passed, held: None }));
        }
        if let Some([only]) = call.arguments.args.get(position..)
            && let Some(ty) = self.static_receiver_type(only, body)
            && matches!(self.ctx.krate.types.get(ty), Some(Type::TypeParam { name }) if self.is_tuple_param(*name))
        {
            return Ok(None);
        }
        let given = self.by_position(call, position, body)?;
        let held = given.as_ref().and_then(|ordered| ordered.held);
        let call = given.as_ref().map_or(call, |ordered| &ordered.call);
        let is_own = |keyword: &ruff_python_ast::Keyword| keyword.arg.as_ref().is_some_and(|name| names.iter().any(|own| own == name.as_str()));
        if let Some(other) = call.arguments.keywords.iter().find(|keyword| !is_own(keyword)) {
            return Err(SmeltError::unsupported(self.span(other.range), "nothing here says which parameter of the `ParamSpec` this keyword names; pass it by position"));
        }
        let mut packed = call.clone();
        let mut args = call.arguments.args.to_vec();
        let mut items = args.split_off(position.min(args.len()));
        let takes = types.get(position).and_then(|ty| match self.ctx.krate.types.get(*ty) {
            Some(Type::Tuple(taken)) => Some(taken.len()),
            _ => None,
        });
        items.extend((items.len()..takes.unwrap_or(0)).filter_map(|_| synthesized_expression("None", call.range())));
        let mut tuple = synthesized_expression("()", call.range());
        if let Some(Expr::Tuple(made)) = tuple.as_mut() {
            made.elts = items;
        }
        if args.len() < position {
            // The parameters left out before it have their defaults.
            let mut keyword = synthesized_expression(&format!("f({}=0)", names.get(position).map_or("", String::as_str)), call.range());
            if let (Some(Expr::Call(made)), Some(value)) = (keyword.as_mut(), tuple)
                && let Some(named) = made.arguments.keywords.first_mut()
            {
                named.value = value;
                packed.arguments.keywords = made.arguments.keywords.iter().chain(&call.arguments.keywords).cloned().collect();
            }
        } else {
            args.extend(tuple);
        }
        packed.arguments.args = args.into();
        Ok(Some(PackedCall { call: packed, held }))
    }

    /// `call` of a member (`task.run(a=1, b=2)`) with the arguments of the
    /// `ParamSpec` that it passes by name after the others, of which `position`
    /// come first. The block evaluates them, in the order written, when that is
    /// another one. `None` when it passes none, or their names are not known.
    fn by_position(&mut self, call: &ruff_python_ast::ExprCall, position: usize, body: &mut Body) -> Result<Option<PackedCall>, SmeltError> {
        if call.arguments.keywords.is_empty() {
            return Ok(None);
        }
        let Some(names) = self.resolved_types.keyword_receiver_type_at(call.arguments.start()).and_then(spelled_parameter_names) else {
            return Ok(None);
        };
        let Some(first) = call.arguments.args.len().checked_sub(position) else {
            return Ok(None);
        };
        let mut args = call.arguments.args.to_vec();
        let mut keywords = call.arguments.keywords.to_vec();
        let place = |keyword: &ruff_python_ast::Keyword| names.iter().position(|name| keyword.arg.as_ref().is_some_and(|known| known.as_str() == name));
        let keeps_order = keywords.iter().enumerate().all(|(index, earlier)| {
            let mut after = keywords.iter().skip(index.saturating_add(1));
            after.all(|later| place(earlier) <= place(later) || self.may_swap(&earlier.value, &later.value))
        });
        let held = if keeps_order {
            None
        } else {
            let block = body.push_block(self.span(call.range()));
            for value in args.iter_mut().chain(keywords.iter_mut().map(|keyword| &mut keyword.value)) {
                self.hold_argument(value, block, body)?;
            }
            Some(block)
        };
        for name in names.iter().skip(first) {
            if keywords.is_empty() {
                break;
            }
            let passed = keywords.iter().position(|keyword| keyword.arg.as_ref().is_some_and(|known| known.as_str() == name));
            // One left out has its default.
            args.extend(passed.map_or_else(|| synthesized_expression("None", call.range()), |index| Some(keywords.remove(index).value)));
        }
        let mut ordered = call.clone();
        ordered.arguments.args = args.into();
        ordered.arguments.keywords = keywords.into();
        Ok(Some(PackedCall { call: ordered, held }))
    }

    /// `call` of a member whose parameters are declared as `declared` and have
    /// the types `types` for its instance, with each callable passed for one
    /// that takes a tuple of arguments as the lambda that unpacks it.
    fn unpacking_call(&mut self, call: &ruff_python_ast::ExprCall, declared: &[(String, TypeId)], types: &[TypeId], body: &Body) -> Option<ruff_python_ast::ExprCall> {
        if self.spec_classes.is_empty() && self.tuple_classes.is_empty() {
            return None;
        }
        let mut unpacking = call.clone();
        let mut is_changed = false;
        let positional = unpacking.arguments.args.iter_mut().enumerate().map(|(index, arg)| (Some(index), arg));
        let named = unpacking.arguments.keywords.iter_mut().map(|keyword| {
            let name = keyword.arg.as_ref().map(ruff_python_ast::Identifier::as_str);
            (declared.iter().position(|(param, _)| Some(param.as_str()) == name), &mut keyword.value)
        });
        for (index, arg) in positional.chain(named) {
            let place = index.and_then(|known| Some((declared.get(known)?.1, *types.get(known)?)));
            if let Some((param, expected)) = place.filter(|(param, expected)| param != expected)
                && let Some(reference) = self.unpacking_reference(arg, param, expected, body)
            {
                *arg = Expr::Lambda(reference.lambda);
                is_changed = true;
            }
        }
        is_changed.then_some(unpacking)
    }

    /// `lambda`, passed for a parameter of type `param`, as the lambda that
    /// unpacks the tuple it is called with, when the other arguments of the call
    /// said that it is one.
    fn unpacking_lambda(&mut self, lambda: &ruff_python_ast::ExprLambda, param: TypeId, instantiation: &Instantiation, body: &Body) -> Option<CallableReference> {
        let expected = self.instantiate(param, instantiation);
        self.unpacking_reference(&Expr::Lambda(lambda.clone()), param, expected, body)
    }

    /// `arg`, a callable passed for one that takes a `ParamSpec`'s arguments
    /// as a tuple (`param`, which is `expected` as far as the call is known), as
    /// the lambda that unpacks them.
    fn unpacking_reference(&mut self, arg: &Expr, param: TypeId, expected: TypeId, body: &Body) -> Option<CallableReference> {
        if self.spec_classes.is_empty() && self.tuple_classes.is_empty() {
            return None;
        }
        let Type::TypeParam { name } = self.ctx.krate.types.get(*self.callable_type(param)?.params.last()?)? else {
            return None;
        };
        let spec = self.ctx.krate.symbols.get(*name)?;
        if !self.is_tuple_param(*name) && !self.spec_classes.values().any(|declared| declared == spec) {
            return None;
        }
        let (last, leading) = self.callable_type(expected)?.params.split_last().map(|(last, leading)| (*last, leading.to_vec()))?;
        // A callable that takes the tuple already is passed as it is.
        if self.static_receiver_type(arg, body).and_then(|ty| self.callable_type(ty)).is_some_and(|given| given.params.last() == Some(&last)) {
            return None;
        }
        let known = match self.ctx.krate.types.get(last)? {
            Type::Tuple(items) => Some(items.clone()),
            // A lambda without parameters takes no arguments.
            _ if matches!(arg, Expr::Lambda(lambda) if leading.is_empty() && lambda.parameters.is_none()) => Some(Vec::new()),
            _ => None,
        };
        let own = (0..leading.len()).map(|index| format!("__smelt_leading_{index}")).collect::<Vec<_>>();
        let items_of = |count: usize| own.iter().cloned().chain((0..count).map(|index| format!("__smelt_arguments[{index}]"))).collect::<Vec<_>>().join(", ");
        let head = own.iter().flat_map(|leading_name| [leading_name.as_str(), ", "]).collect::<String>();
        let Some((given, _)) = self.named_callable(arg, body) else {
            // A lambda or a builtin takes what the class already says.
            let count = known.as_ref()?.len();
            let called = match arg {
                Expr::Lambda(lambda) => lambda.clone(),
                _ => self.callable_reference(arg, leading.len().saturating_add(count), body)?.lambda,
            };
            let tuple = self.intern_type(Type::Tuple(known?));
            let received = leading.into_iter().chain(std::iter::once(tuple)).collect();
            let mut reference = Self::reference_lambda(&format!("lambda {head}__smelt_arguments: f({})", items_of(count)), arg.range(), Some(received))?;
            if let Expr::Call(call) = reference.lambda.body.as_mut() {
                *call.func = Expr::Lambda(called);
            }
            return Some(reference);
        };
        let is_fixed = given.iter().all(|packed| matches!(packed.kind, ParameterKind::Required | ParameterKind::Defaulted));
        let count = given.len().checked_sub(leading.len()).filter(|count| is_fixed && known.as_ref().is_none_or(|items| items.len() == *count))?;
        let types = given.iter().map(|packed| packed.ty).collect::<Vec<_>>();
        let (first, rest) = types.split_at(leading.len());
        let tuple = if known.is_some() { last } else { self.intern_type(Type::Tuple(rest.to_vec())) };
        let received = first.iter().copied().chain(std::iter::once(tuple)).collect();
        let mut reference = Self::reference_lambda(&format!("lambda {head}__smelt_arguments, __smelt_held=None: __smelt_held({})", items_of(count)), arg.range(), Some(received))?;
        reference.lambda.parameters.as_mut()?.args.last_mut()?.default = Some(Box::new(arg.clone()));
        Some(reference)
    }
}

/// The names `module` declares as `ParamSpec("P")`.
fn declared_param_specs(module: &ModModule) -> std::collections::BTreeSet<String> {
    let specs = module.body.iter().filter_map(|stmt| match (type_param_declaration_name(stmt), stmt) {
        (Some(name), Stmt::Assign(assign)) => matches!(assign.value.as_ref(), Expr::Call(call) if expr_type_name(&call.func) == Some("ParamSpec")).then(|| name.to_owned()),
        _ => None,
    });
    specs.collect()
}
