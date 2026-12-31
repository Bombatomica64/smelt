// Callables named where a value is wanted: `each(xs, str.upper)`,
// `each(xs, Box)`, `each(xs, store.put)`, `apply(adder, 1)`.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// Such a reference is the lambda that calls it with what it receives:
// `store.put` is `lambda a, r=store: r.put(a)`, whose default holds the
// receiver from where the reference is written, as Python's bound method does.
// The call inside it is then typed, checked and refused as a written one.

/// A callable named as a value, as the lambda that calls it.
#[derive(Clone)]
struct CallableReference {
    /// The lambda.
    lambda: ruff_python_ast::ExprLambda,
    /// The types it takes, when it declares them itself.
    takes: Option<Vec<TypeId>>,
}

impl ModuleBuilder<'_> {
    /// `arg`, a class, builtin, method or callable instance passed for a
    /// callable of `arity` parameters, as the lambda calling it. `None` for
    /// anything whose value already is a function.
    fn callable_reference(&mut self, arg: &Expr, arity: usize, body: &Body) -> Option<CallableReference> {
        let params = (0..arity).map(|position| format!("{GIVEN_ARGUMENT}{position}")).collect::<Vec<_>>();
        let list = params.join(", ");
        if let Some(instance) = self.callable_instance(arg, body) {
            let takes = self.method_takes(instance, "__call__");
            return Self::held_reference(arg, "__call__", (&params, arity), takes);
        }
        if let Some(lambda) = self.operator_lambda(arg) {
            return Some(CallableReference { lambda, takes: None });
        }
        match arg {
            Expr::Name(name) => {
                let spelled = name.id.as_str();
                if self.scope.locals.contains_key(spelled) {
                    return self.nested_reference(spelled, &params, body);
                }
                if let Some(template) = self.lambda_named(spelled).filter(|template| self.reads_as_written(template)) {
                    return Some(CallableReference { lambda: template.lambda, takes: None });
                }
                if let Some(binding) = self.scope.partials.get(spelled) {
                    if self.takes_a_keyword(binding) {
                        return None;
                    }
                    let keywords = binding.keywords.iter().map(|(keyword, hidden)| format!("{keyword}={hidden}"));
                    let passed = binding.positional.iter().cloned().chain(params.iter().cloned()).chain(keywords).collect::<Vec<_>>();
                    return Self::reference_lambda(&format!("lambda {list}: {}({})", binding.callee, passed.join(", ")), name.range, None);
                }
                if self.may_be_copied(spelled) {
                    // One that lowers per call has no value of its own.
                    self.lower_queued_body(spelled);
                    if self.needs_copies(spelled) {
                        return Self::reference_lambda(&format!("lambda {list}: {spelled}({list})"), name.range, None);
                    }
                }
                let takes = match self.items.get(spelled).map(|item| self.item_ref(*item)) {
                    Some(Item::Class(class)) => {
                        let constructor = class.constructor;
                        self.own_parameters(MemberCallee { item: constructor, label: spelled, is_bound: true, receiver: None })
                    }
                    Some(Item::Function(_)) if self.items.get(spelled).is_some_and(|item| self.variadics_of(*item).is_some()) => None,
                    Some(_) => return None,
                    None => {
                        let minor = ruff_python_ast::PythonVersion::default().minor;
                        let imported = self.import_aliases.get(spelled).is_some_and(|target| target.contains('.'));
                        let builtin = !self.program_binds_name(spelled) && ruff_python_stdlib::builtins::is_python_builtin(spelled, minor, false);
                        if !imported && !builtin {
                            return None;
                        }
                        None
                    }
                };
                Self::reference_lambda(&format!("lambda {list}: {spelled}({list})"), name.range, takes)
            }
            Expr::Attribute(attr) => self.member_reference(attr, &params, body),
            Expr::Call(call) if self.qualified_callee(call).as_deref() == Some(FUNCTOOLS_PARTIAL) => self.partial_reference(call, &params),
            _ => None,
        }
    }

    /// Whether `arg` names a function that packs its arguments as the functions
    /// of type `slot`, which a protocol describes, do: it takes the packed ones
    /// as they are. A `Callable[[tuple[int, ...]], None]` passes a tuple as one
    /// item.
    fn packs_as_its_slot(&self, arg: &Expr, slot: TypeId) -> bool {
        let Expr::Name(name) = arg else {
            return false;
        };
        let named = self.items.get(name.id.as_str()).filter(|_| !self.scope.locals.contains_key(name.id.as_str()));
        let Some((item, expected)) = named.copied().zip(self.callable_type(slot)) else {
            return false;
        };
        let takes = match self.item_ref(item) {
            Item::Function(function) => function.params.iter().map(|param| param.ty),
            _ => return false,
        };
        let described = self.program_classes.described_callables.borrow();
        let is_packed = described.get(&slot).is_some_and(|forms| forms.iter().any(|form| form.vararg.is_some() || form.kwarg.is_some()));
        is_packed && self.variadics_of(item).is_some() && takes.eq(expected.params.iter().copied())
    }

    /// The nested function `name` for a caller that passes only `params`: the
    /// other parameters take what a call that leaves them out does. `None` when
    /// its value already takes exactly those.
    fn nested_reference(&self, name: &str, params: &[String], body: &Body) -> Option<CallableReference> {
        let defaults = self.scope.default_sources.get(name)?;
        let callback = self.scope.local_callbacks.get(name)?;
        let local = self.scope.locals.get(name).copied()?;
        let takes = self.callable_type(Self::local_ty(body, local))?.params.len();
        let packed = [callback.vararg.map(|vararg| vararg.index), callback.kwarg.map(|kwarg| kwarg.index)];
        let positional = packed.into_iter().flatten().min().unwrap_or(takes);
        if takes == params.len() && positional == takes || callback.vararg.is_none() && params.len() > positional {
            return None;
        }
        let given = params.len().min(positional);
        let held = (given..positional).map(|index| format!("__smelt_default_{index}"));
        let mut passed = params.iter().take(given).cloned().chain(held.clone()).collect::<Vec<_>>();
        let packed_items = params.get(given..).unwrap_or_default();
        passed.extend(callback.vararg.map(|_| if packed_items.is_empty() { "()".to_owned() } else { format!("({},)", packed_items.join(", ")) }));
        passed.extend(callback.kwarg.map(|_| "{}".to_owned()));
        let own = std::iter::once("__smelt_function".to_owned()).chain(held).map(|slot| format!("{slot}=None"));
        let list = params.iter().cloned().chain(own).collect::<Vec<_>>().join(", ");
        let mut reference = Self::reference_lambda(&format!("lambda {list}: __smelt_function({})", passed.join(", ")), TextRange::default(), None)?;
        let function = synthesized_expression(name, TextRange::default())?;
        let values = std::iter::once(Some(function)).chain(defaults.iter().skip(given).cloned());
        for (slot, value) in reference.lambda.parameters.as_mut()?.args.iter_mut().skip(params.len()).zip(values) {
            slot.default = Some(Box::new(value?));
        }
        Some(reference)
    }

    /// Whether `binding` leaves a parameter that only a keyword reaches. The
    /// partial of a generic function has no value of its own either, but its
    /// calls do have.
    fn takes_a_keyword(&self, binding: &PartialBinding) -> bool {
        let callee = self.items.get(&binding.callee).map(|item| self.item_ref(*item));
        let is_generic = matches!(callee, Some(Item::Function(function)) if !function.type_params.is_empty());
        binding.value.is_none() && !is_generic
    }

    /// `partial(f, 1, k=2)` as `lambda a, h0=f, h1=1, h2=2: h0(h1, a, k=h2)`.
    /// The name of a function or class stays in the call, where it may be a
    /// generic function; a variable is held, as it may be bound again.
    fn partial_reference(&self, call: &ruff_python_ast::ExprCall, params: &[String]) -> Option<CallableReference> {
        if call.arguments.args.iter().any(Expr::is_starred_expr) || call.arguments.keywords.iter().any(|keyword| keyword.arg.is_none()) {
            return None;
        }
        let (function, bound) = call.arguments.args.split_first()?;
        let mut held: Vec<&Expr> = Vec::new();
        let mut slot_of = |value| {
            held.push(value);
            format!("__smelt_held_{}", held.len())
        };
        let callee = match function {
            Expr::Name(name) if !self.is_variable(name.id.as_str()) => name.id.to_string(),
            other => slot_of(other),
        };
        let mut passed = bound.iter().map(&mut slot_of).chain(params.iter().cloned()).collect::<Vec<_>>();
        for keyword in &call.arguments.keywords {
            let name = keyword.arg.as_ref()?;
            passed.push(format!("{name}={}", slot_of(&keyword.value)));
        }
        let own = (1..=held.len()).map(|index| format!("__smelt_held_{index}=None"));
        let list = params.iter().cloned().chain(own).collect::<Vec<_>>().join(", ");
        let source = format!("lambda {list}: {callee}({})", passed.join(", "));
        let mut reference = Self::reference_lambda(&source, call.range(), None)?;
        if let Some(parameters) = reference.lambda.parameters.as_mut() {
            for (slot, value) in parameters.args.iter_mut().skip(params.len()).zip(held) {
                slot.default = Some(Box::new(value.clone()));
            }
        }
        Some(reference)
    }

    /// Whether `name` is a local or a module variable.
    fn is_variable(&self, name: &str) -> bool {
        self.scope.locals.contains_key(name) || self.items.get(name).is_some_and(|item| matches!(self.item_ref(*item), Item::Const(_) | Item::MutableGlobal(_)))
    }

    /// [`Self::callable_reference`] for `owner.member`.
    fn member_reference(&mut self, attr: &ruff_python_ast::ExprAttribute, params: &[String], body: &Body) -> Option<CallableReference> {
        let member = attr.attr.as_str();
        let list = params.join(", ");
        if let Some(receiver) = self.instance_type(&attr.value, body) {
            let is_method = match self.ctx.krate.types.get(receiver)? {
                Type::Class { .. } => self.class_method_dispatch(receiver, member).is_some(),
                Type::List(_) | Type::Dict(..) | Type::Set(_) | Type::PyStr | Type::Tuple(_) => true,
                _ => false,
            };
            let takes = self.method_takes(receiver, member);
            return is_method.then(|| Self::held_reference(&attr.value, member, (params, params.len()), takes)).flatten();
        }
        let Expr::Name(owner) = attr.value.as_ref() else {
            return None;
        };
        let owner_name = owner.id.as_str();
        // A method of the class itself: `Box.of`, or `Box.get` on its first
        // argument.
        if let Some(Item::Class(class)) = self.items.get(owner_name).map(|item| self.item_ref(*item)) {
            let class_name = class.name;
            let class_ty = self.own_class_type(class_name);
            self.class_method_dispatch(class_ty, member)?;
            return Self::reference_lambda(&format!("lambda {list}: {owner_name}.{member}({list})"), attr.range, None);
        }
        if self.import_aliases.contains_key(owner_name) {
            // A function of a module of the program is a value already.
            return self.module_member_item(attr).is_none()
                .then(|| Self::reference_lambda(&format!("lambda {list}: {owner_name}.{member}({list})"), attr.range, None))
                .flatten();
        }
        // An unbound method of a builtin type (`key=str.lower`) is called on
        // its first argument, by the method rules for that argument's type.
        if !matches!(owner_name, "str" | "int" | "float" | "list" | "dict" | "set" | "tuple") || self.program_binds_name(owner_name) {
            return None;
        }
        let (first, rest) = params.split_first()?;
        Self::reference_lambda(&format!("lambda {list}: {first}.{member}({})", rest.join(", ")), attr.range, None)
    }

    /// `x.m` read as a value where `m` is a method that says what it takes.
    fn bound_method_value(&mut self, attr: &ruff_python_ast::ExprAttribute, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Some(receiver) = self.instance_type(&attr.value, body).filter(|_| matches!(attr.ctx, ruff_python_ast::ExprContext::Load)) else {
            return Ok(None);
        };
        let field = self.intern_name(attr.attr.as_str());
        if self.field_type(receiver, field).is_ok() || !matches!(self.ctx.krate.types.get(receiver), Some(Type::Class { .. })) {
            return Ok(None);
        }
        let Some(takes) = self.method_takes(receiver, attr.attr.as_str()) else {
            return Ok(None);
        };
        let params = (0..takes.len()).map(|position| format!("{GIVEN_ARGUMENT}{position}")).collect::<Vec<_>>();
        let passed = self.passed_on(receiver, attr.attr.as_str(), &params);
        let Some(reference) = Self::held_reference_passing(&attr.value, attr.attr.as_str(), &params, &passed, None) else {
            return Ok(None);
        };
        self.lambda_closure(&reference.lambda, &takes, None, body).map(|closure| Some(closure.expr))
    }

    /// The type of `expr` when it is an instance whose class has `__call__`.
    fn callable_instance(&mut self, expr: &Expr, body: &Body) -> Option<TypeId> {
        let instance = self.instance_type(expr, body)?;
        self.class_method_dispatch(instance, "__call__").map(|_| instance)
    }

    /// The type of `expr` where it is known before `expr` is lowered; of a
    /// construction, the class at its own parameters.
    fn instance_type(&mut self, expr: &Expr, body: &Body) -> Option<TypeId> {
        self.static_receiver_type(expr, body).or_else(|| match expr {
            Expr::Call(call) => {
                let callee = match call.func.as_ref() {
                    Expr::Subscript(subscript) => subscript.value.as_ref(),
                    callee => callee,
                };
                let Expr::Name(name) = callee else {
                    return None;
                };
                if self.scope.locals.contains_key(name.id.as_str()) {
                    return None;
                }
                match self.item_ref(*self.items.get(name.id.as_str())?) {
                    Item::Class(class) => {
                        let class_name = class.name;
                        Some(self.own_class_type(class_name))
                    }
                    Item::Function(function) => Some(function.return_ty),
                    _ => None,
                }
            }
            _ => None,
        })
    }

    /// `x(..)` on an instance `x` of a class with `__call__`: `x.__call__(..)`.
    fn instance_call(&mut self, call: &ruff_python_ast::ExprCall, body: &mut Body, type_hint: Option<TypeId>) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if self.callable_instance(&call.func, body).is_none() {
            return Ok(None);
        }
        let mut method = call.clone();
        *method.func = Expr::Attribute(ruff_python_ast::ExprAttribute {
            node_index: ruff_python_ast::AtomicNodeIndex::default(),
            range: call.func.range(),
            value: call.func.clone(),
            attr: ruff_python_ast::Identifier::new("__call__", call.func.range()),
            ctx: ruff_python_ast::ExprContext::Load,
        });
        self.call_expression_with_hint(&method, body, type_hint).map(Some)
    }

    /// `partial(f, 1, k=2)(x)`, called where it is made: `f(1, x, k=2)`. A
    /// keyword value is evaluated before `x`, as the partial does.
    fn called_partial(&mut self, call: &ruff_python_ast::ExprCall, body: &mut Body, type_hint: Option<TypeId>) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expr::Call(made) = call.func.as_ref() else {
            return Ok(None);
        };
        let is_partial = self.qualified_callee(made).as_deref() == Some(FUNCTOOLS_PARTIAL);
        let Some((function, bound)) = made.arguments.args.split_first().filter(|_| is_partial) else {
            return Ok(None);
        };
        let mut direct = call.clone();
        *direct.func = function.clone();
        direct.arguments.args = bound.iter().chain(&call.arguments.args).cloned().collect();
        let mut keywords = made.arguments.keywords.to_vec();
        let given = bound.iter().chain(&call.arguments.args).chain(call.arguments.keywords.iter().map(|keyword| &keyword.value));
        let runs_nothing = given.into_iter().all(|value| value.is_literal_expr() || value.is_name_expr());
        let is_settled = keywords.iter().all(|keyword| keyword.value.is_literal_expr() || runs_nothing && keyword.value.is_name_expr());
        let held = if is_settled {
            None
        } else {
            let block = body.push_block(self.span(call.range()));
            for value in direct.arguments.args.iter_mut().take(bound.len()).chain(keywords.iter_mut().map(|keyword| &mut keyword.value)) {
                self.hold_argument(value, block, body)?;
            }
            Some(block)
        };
        // A keyword of the call replaces the one the partial holds.
        let given_names = call.arguments.keywords.iter().filter_map(|keyword| keyword.arg.as_deref()).collect::<HashSet<_>>();
        keywords.retain(|kept| kept.arg.as_deref().is_none_or(|name| !given_names.contains(name)));
        direct.arguments.keywords = keywords.into_iter().chain(call.arguments.keywords.iter().cloned()).collect();
        let result = self.call_expression_with_hint(&direct, body, type_hint)?;
        Self::block_result(held, result, body).map(Some)
    }

    /// Evaluate the argument `value` in `block` and make it the local that
    /// holds the result. A literal and a lambda give the same value later.
    fn hold_argument(&mut self, value: &mut Expr, block: smelt_hir::BlockId, body: &mut Body) -> Result<(), SmeltError> {
        if value.is_literal_expr() || value.is_lambda_expr() {
            return Ok(());
        }
        self.hold_value(value, block, body).map(|_| ())
    }

    /// Evaluate `value` in `block` and make it the local that holds the result.
    /// The name of the local and its type.
    fn hold_value(&mut self, value: &mut Expr, block: smelt_hir::BlockId, body: &mut Body) -> Result<(String, TypeId), SmeltError> {
        self.hold_typed(value, None, block, body)
    }

    /// [`Self::hold_value`] of a value that goes in a slot of type `type_hint`.
    fn hold_typed(&mut self, value: &mut Expr, type_hint: Option<TypeId>, block: smelt_hir::BlockId, body: &mut Body) -> Result<(String, TypeId), SmeltError> {
        let held = self.expression_with_hint(value, body, type_hint)?;
        let (ty, span) = (Self::expr_ty(body, held), Self::expr_span(body, held));
        let local = self.already_held(held, body, block).unwrap_or_else(|| {
            let local = body.push_local(LocalDecl { name: None, ty, mutable: false, span });
            let pat = body.push_pattern(HirPattern::Binding(local));
            body.push_stmt_to_block(block, HirStmt::Let { pat, ty, value: Some(held) });
            local
        });
        let name = format!("__smelt_held_{}", local.0);
        self.scope.locals.insert(name.clone(), local);
        *value = name_expr(&name, value.range());
        Ok((name, ty))
    }

    /// What the method `member` of an instance of type `receiver` takes, when
    /// its declaration says it without a type parameter.
    fn method_takes(&mut self, receiver: TypeId, member: &str) -> Option<Vec<TypeId>> {
        let item = self.class_method_dispatch(receiver, member)?.item;
        let Item::Function(function) = self.item_ref(item) else {
            return None;
        };
        let (FunctionOwner::ClassMethod { class: owner, .. } | FunctionOwner::ClassStaticMethod { class: owner, .. }) = function.owner else {
            return None;
        };
        let declared = self.parameter_types(MemberCallee { item: Some(item), label: member, is_bound: true, receiver: Some(receiver) });
        let takes = declared.into_iter().map(|ty| self.member_type(receiver, owner, ty)).collect::<Vec<_>>();
        (!takes.iter().any(|ty| self.holds_free_type_param(*ty))).then_some(takes)
    }

    /// The parameters of `callee`, when none of them is of a type parameter.
    fn own_parameters(&self, callee: MemberCallee<'_>) -> Option<Vec<TypeId>> {
        callee.item?;
        let takes = self.parameter_types(callee);
        (!takes.iter().any(|ty| self.holds_free_type_param(*ty))).then_some(takes)
    }

    /// How a function whose parameters are all those of the method `member` of
    /// `receiver`, `params`, passes each on: a packed one unpacked, and one only
    /// a keyword reaches by its name.
    fn passed_on(&self, receiver: TypeId, member: &str, params: &[String]) -> Vec<String> {
        let shape = self.class_method_dispatch(receiver, member).and_then(|method| self.call_shape_of(method.item)).unwrap_or_default();
        let packed = usize::from(shape.parameters.takes_items).saturating_add(usize::from(shape.parameters.takes_names));
        let own = params.len().saturating_sub(packed);
        let receivers = shape.parameters.parameters.len().saturating_sub(own);
        params
            .iter()
            .enumerate()
            .map(|(index, param)| match shape.parameters.parameters.get(index.saturating_add(receivers)) {
                Some((name, _)) if index.saturating_add(receivers) >= shape.parameters.positional => format!("{name}={param}"),
                None if index == own && shape.parameters.takes_items => format!("*{param}"),
                None if index >= own && shape.parameters.takes_names => format!("**{param}"),
                _ => param.clone(),
            })
            .collect()
    }

    /// `receiver.member` as a lambda holding the receiver in a default.
    fn held_reference(receiver: &Expr, member: &str, (params, _): (&[String], usize), takes: Option<Vec<TypeId>>) -> Option<CallableReference> {
        Self::held_reference_passing(receiver, member, params, params, takes)
    }

    /// [`Self::held_reference`], where the call passes `passed`.
    fn held_reference_passing(receiver: &Expr, member: &str, params: &[String], passed: &[String], takes: Option<Vec<TypeId>>) -> Option<CallableReference> {
        const HELD: &str = "__smelt_receiver";
        let list = params.join(", ");
        let separator = if params.is_empty() { "" } else { ", " };
        let source = format!("lambda {list}{separator}{HELD}=None: {HELD}.{member}({})", passed.join(", "));
        let mut reference = Self::reference_lambda(&source, receiver.range(), takes)?;
        let held = reference.lambda.parameters.as_mut()?.args.last_mut()?;
        held.default = Some(Box::new(receiver.clone()));
        Some(reference)
    }

    /// `arg`, a function of the module that is passed values of the types `passed`,
    /// each a value of what it takes and not all of that type: the lambda that calls
    /// it. `None` for one that takes them as they are, or does not take them.
    fn forwarded_function(&mut self, arg: &Expr, passed: &[TypeId]) -> Option<ruff_python_ast::ExprLambda> {
        let Expr::Name(name) = arg else {
            return None;
        };
        let spelled = name.id.as_str();
        if self.scope.locals.contains_key(spelled) {
            return None;
        }
        let Item::Function(function) = self.item_ref(*self.items.get(spelled)?) else {
            return None;
        };
        let takes = function.params.iter().map(|param| param.ty).collect::<Vec<_>>();
        if !function.type_params.is_empty() || function.rest.is_some() || takes == passed || takes.len() != passed.len() {
            return None;
        }
        if !passed.iter().zip(&takes).all(|(given, taken)| self.is_value_of(*given, *taken)) {
            return None;
        }
        let list = (0..takes.len()).map(|position| format!("{GIVEN_ARGUMENT}{position}")).collect::<Vec<_>>().join(", ");
        Self::reference_lambda(&format!("lambda {list}: {spelled}({list})"), name.range, None).map(|reference| reference.lambda)
    }

    /// The lambda `source` spells, placed at `range`.
    fn reference_lambda(source: &str, range: TextRange, takes: Option<Vec<TypeId>>) -> Option<CallableReference> {
        match synthesized_expression(source, range)? {
            Expr::Lambda(lambda) => Some(CallableReference { lambda, takes }),
            _ => None,
        }
    }
}
