// Methods made concrete for the types of the arguments they are called with.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// A method is a function whose first argument is the instance, and a call of
// one that no subclass overrides names the function it runs. So a method whose
// parameters accept several Rust types, or whose class has a type parameter
// with a bound or constraints, is lowered per type as a function is
// (`lowering/argument_instances.rs`):
//
//     class Cage[A: Animal]:
//         def noise(self) -> str:
//             return self.animal.say()
//
// `Cage(Dog()).noise()` calls the function `noise` of a `Cage[Dog]`, in whose
// body `self.animal` is a `Dog`. The class keeps the method when it lowers on
// its own as well.

impl ProgramClasses {
    /// The classes whose method `name` a call on an instance held as a `class`
    /// may run.
    fn givers(&self, class: &str, name: &str) -> std::collections::BTreeSet<&str> {
        let below = self.hierarchy().below(class);
        let held = below.iter().filter_map(|under| self.function_giver(under, name));
        held.chain(self.function_giver(class, name)).collect()
    }
}

impl ModuleBuilder<'_> {
    /// Only a call can supply a missing signature. Report an uncalled
    /// method immediately, even when another module fails before the
    /// whole-program check for uninstantiated definitions.
    fn defer_method_signature(&mut self, class: &str, method: &str, error: &SmeltError) -> bool {
        self.program_classes.calls.iter().any(|(_, called)| called == method)
            && self.lowers_per_call(&format!("{method}{METHOD_OF}{class}"), error)
    }

    /// The method `name` of the module's class `class` as a function of its
    /// instance, generic over the parameters of both. `None` for a decorated
    /// method, one that makes or compares an instance, and one whose body depends on where it stands.
    fn function_of_method(&self, class_name: &str, name: &str) -> Option<StmtFunctionDef> {
        let class = self.module_classes.get(class_name)?;
        let method = class.body.iter().rev().find_map(|stmt| match stmt {
            Stmt::FunctionDef(function) if function.name.as_str() == name => Some(function),
            _ => None,
        })?;
        if matches!(name, "__init__" | "__new__" | "__post_init__" | "__eq__" | "__ne__") || !method.decorator_list.is_empty() || depends_on_its_class(method) {
            return None;
        }
        let mut function = self.with_receiver(method, class)?;
        function.name.id = format!("{name}{METHOD_OF}{class_name}").into();
        Some(function)
    }

    /// `method` of `class` with the type of its instance written, generic over
    /// the parameters of both.
    fn with_receiver(&self, method: &StmtFunctionDef, class: &StmtClassDef) -> Option<StmtFunctionDef> {
        let class_name = class.name.as_str();
        let params = self.class_type_param_names(class);
        let annotation = if params.is_empty() { class_name.to_owned() } else { format!("{class_name}[{}]", params.join(", ")) };
        let mut function = method.clone();
        let parameters = function.parameters.as_mut();
        let receiver = parameters.posonlyargs.first_mut().or_else(|| parameters.args.first_mut())?;
        receiver.parameter.annotation = Some(Box::new(synthesized_expression(&annotation, receiver.range)?));
        let mut declared = class.type_params.clone();
        // The class's own `TypeVarTuple`, which it holds as a tuple.
        if let (Some(list), Some(tuple)) = (declared.as_deref_mut(), self.tuple_classes.get(class_name)) {
            for param in list.type_params.iter_mut().filter(|param| param.name().as_str() == tuple.param) {
                *param = ruff_python_ast::TypeParam::TypeVarTuple(ruff_python_ast::TypeParamTypeVarTuple { range: param.range(), node_index: ruff_python_ast::AtomicNodeIndex::NONE, name: param.name().clone(), default: None });
            }
        }
        if let Some(list) = &declared {
            match &mut function.type_params {
                Some(own) => own.type_params.extend(list.type_params.iter().cloned()),
                none => *none = Some(list.clone()),
            }
        }
        Some(function)
    }

    /// Whether a call of `function`, a method as a function of its instance, may
    /// ask for a copy of it.
    fn is_open_method(&self, function: &StmtFunctionDef) -> bool {
        if function.parameters.iter_non_variadic_params().skip(1).any(|param| param.annotation().is_none()) {
            return true;
        }
        let given = function.parameters.iter().skip(1).filter_map(|param| param.annotation());
        self.has_overload_forms(function.name.as_str()) || self.answers_open_callable(function) || !self.tuple_params_of(function).is_empty() || !self.fixed_type_params(function).is_empty() || given.into_iter().any(|annotation| self.is_open_annotation(annotation) || is_class_annotation(annotation))
    }

    /// The method that `call` runs, as a function of its instance, and the call
    /// of that function. `None` when its instances do not all have the same one.
    fn called_method(&mut self, call: &ruff_python_ast::ExprCall, body: &mut Body) -> Option<(StmtFunctionDef, ruff_python_ast::ExprCall)> {
        let Expr::Attribute(attribute) = call.func.as_ref() else {
            return None;
        };
        let name = attribute.attr.as_str();
        if !self.program_classes.writes_method(name) || matches!(attribute.value.as_ref(), Expr::Name(root) if self.class_named(root.id.as_str())) {
            return None;
        }
        let receiver = GivenArgument { name: String::new(), annotation: Expr::clone(&attribute.value), declared: None, value: Expr::clone(&attribute.value), is_rest: false };
        let ty = self.argument_type(&receiver, body)?;
        let Some(Type::Class { name: held, .. }) = self.ctx.krate.types.get(ty) else {
            return None;
        };
        let class = self.ctx.krate.symbols.source(*held)?.to_owned();
        let program = std::rc::Rc::clone(&self.program_classes);
        let givers = program.givers(&class, name);
        let mut functions = givers.iter().filter_map(|giver| self.method_of_program(giver, name)).collect::<Vec<_>>();
        functions.retain(|function| self.is_open_method(function));
        if givers.len() != 1 {
            for function in functions {
                self.record_uncopied_call(function.name.as_str());
            }
            return None;
        }
        let function = functions.pop()?;
        let mut direct = call.clone();
        direct.func = Box::new(name_expr(function.name.as_str(), attribute.range));
        direct.arguments.args = std::iter::once(receiver.value).chain(call.arguments.args.iter().cloned()).collect();
        Some((function, direct))
    }

    /// The name a copy of `name`, defined in or as the top-level `definition`,
    /// is made under.
    fn instance_key(&self, definition: &str, name: &str) -> String {
        if self.module_classes.contains_key(definition) { format!("{name}{METHOD_OF}{definition}") } else { definition.to_owned() }
    }

    /// Record that the body being lowered calls `callee` itself, not a copy.
    fn record_uncopied_call(&mut self, callee: &str) {
        let within = self.lowering_body.clone().unwrap_or_default();
        self.uncopied_calls.insert((within, callee.to_owned()));
    }

    /// Whether `solution` only passes on type parameters of the caller, so that
    /// a copy would be the function itself.
    fn names_own_params(&self, solution: &CallSolution) -> bool {
        let mut free = std::collections::BTreeSet::new();
        for ty in solution.types.values() {
            self.free_type_params(*ty, &mut free);
        }
        !free.is_empty() && solution.slots.is_empty() && solution.classes.is_empty()
    }

    /// Take the body of the function or method that `key` names out of the
    /// program, and the method out of its class in `module`: it runs only as
    /// its copies.
    fn drop_body(&mut self, module: &Module, key: &str) {
        let Some(body) = self.own_bodies.get(key).copied() else {
            return;
        };
        let mut dropped = HashSet::new();
        for (index, item) in self.ctx.krate.items.iter_mut().enumerate() {
            if let Item::Function(function) = item
                && function.body == Some(body)
            {
                function.body = None;
                dropped.extend(u32::try_from(index).map(ItemId));
            }
        }
        for item in &module.items {
            if let Some(Item::Class(class)) = usize::try_from(item.0).ok().and_then(|index| self.ctx.krate.items.get_mut(index)) {
                class.methods.retain(|method| !dropped.contains(method));
            }
        }
    }

    /// Whether `name` names a class here.
    fn class_named(&self, name: &str) -> bool {
        !self.scope.locals.contains_key(name) && self.items.get(name).is_some_and(|item| matches!(self.item_ref(*item), Item::Class(_)))
    }
}
