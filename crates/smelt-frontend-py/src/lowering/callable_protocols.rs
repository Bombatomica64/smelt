// Protocols that say how a function is called.
// Included into lowering.rs via include!, so this file uses plain comments.
//
//     class Reducer[A, B](Protocol):
//         def __call__(self, total: A, item: B, /, *, last: bool = False) -> A: ...
//
// A protocol whose one member is `__call__` accepts any function of that
// signature, as `Callable[[A, B], A]` does, and says in addition what the
// parameters are called and which may be left out. It is an alias of the
// function's type; a parameter of that type is called with what else it says.

/// The `__call__` of `class` that is one function's type, when it is a protocol
/// with no other member.
fn callable_protocol_method(class: &StmtClassDef) -> Option<&StmtFunctionDef> {
    // A method generic on its own is called at a type of its own each time
    // (`lowering/polymorphic_protocols.rs`).
    lone_call_method(class).filter(|method| method.type_params.is_none())
}

/// The `__call__` of `class`, when it is a protocol with no other member.
fn lone_call_method(class: &StmtClassDef) -> Option<&StmtFunctionDef> {
    let bases = class.arguments.as_ref()?.args.iter().map(|base| expr_type_name(ruff_python_ast::helpers::map_subscript(base))).collect::<Vec<_>>();
    if !bases.contains(&Some("Protocol")) || !bases.iter().all(|base| matches!(base, Some("Protocol" | "Generic"))) {
        return None;
    }
    let mut members = class.body.iter().filter(|stmt| !matches!(stmt, Stmt::Pass(_)) && !matches!(stmt, Stmt::Expr(expr) if expr.value.is_string_literal_expr()));
    let (Some(Stmt::FunctionDef(method)), None) = (members.next(), members.next()) else {
        return None;
    };
    let is_plain = method.name.as_str() == "__call__" && method.decorator_list.is_empty();
    let names_itself = method.parameters.iter().filter_map(|param| param.annotation()).chain(method.returns.as_deref()).any(|annotation| mentions_one_of(annotation, [class.name.as_str()]));
    (is_plain && !names_itself).then_some(method)
}

impl ModuleBuilder<'_> {
    /// Make the class `name` of this module an alias of the function it
    /// describes, when it is a protocol that describes one.
    fn declare_callable_protocol(&mut self, name: &str) {
        if self.callable_protocols.contains_key(name) {
            return;
        }
        let Some(class) = self.module_classes.get(name).cloned() else {
            return;
        };
        let Some(method) = callable_protocol_method(&class) else {
            return;
        };
        let params = self.class_type_param_names(&class);
        let signature = method.parameters.iter().filter_map(|param| param.annotation()).chain(method.returns.as_deref());
        let own_vars = self.type_param_names.iter().filter(|var| !params.contains(var)).map(String::as_str).collect::<Vec<_>>();
        if signature.into_iter().any(|annotation| mentions_one_of(annotation, own_vars.iter().copied())) {
            return;
        }
        let mut function = method.clone();
        let receivers = if function.parameters.posonlyargs.is_empty() { &mut function.parameters.args } else { &mut function.parameters.posonlyargs };
        if receivers.is_empty() {
            return;
        }
        receivers.remove(0);
        let described = self.with_type_params(params.clone(), |this| this.described_function(&function));
        if let Ok((ty, callback)) = described {
            let symbols = params.iter().map(|param| self.intern_name(param)).collect();
            self.type_aliases.insert(name.to_owned(), TypeAliasDef { params: symbols, ..TypeAliasDef::of(ty) });
            self.callable_protocols.insert(name.to_owned(), callback);
        }
    }

    /// The type of the functions `function` describes, and how one is called.
    fn described_function(&mut self, function: &StmtFunctionDef) -> Result<(TypeId, LocalCallback), SmeltError> {
        let mut signature = self.nested_signature(function)?;
        for (param, ty) in function.parameters.iter_non_variadic_params().zip(&mut signature.params) {
            if param.default.is_some() && !self.type_admits_none(*ty) {
                *ty = self.intern_type(Type::Optional(*ty, smelt_hir::Absence::Undefined));
            }
        }
        let result = self.nested_result(function)?;
        Ok((self.nested_type(&signature, &result), signature.callback))
    }

    /// Remember that the alias `protocol` at `known` is the callable type `ty`,
    /// for the calls of values that only their type describes.
    fn describe_callable(&mut self, protocol: &str, ty: TypeId, known: &Instantiation) {
        let Some(mut callback) = self.callable_protocols.get(protocol).cloned() else {
            return;
        };
        if let Some(rest) = &mut callback.vararg {
            rest.item_ty = self.instantiate(rest.item_ty, known);
        }
        if let Some(keywords) = &mut callback.kwarg {
            keywords.value_ty = self.instantiate(keywords.value_ty, known);
        }
        let mut described = self.program_classes.described_callables.borrow_mut();
        let known_forms = described.entry(ty).or_default();
        if !known_forms.iter().any(|form| form.names == callback.names && form.shape == callback.shape) {
            known_forms.push(callback);
        }
    }

    /// How a call `call` of a value of type `ty` binds its arguments, where a
    /// protocol says so. Two protocols may describe one type with other names
    /// for its parameters: then it is the one that has the keywords the call
    /// passes, which the checker has compared.
    fn described_callback(&self, ty: TypeId, call: &ruff_python_ast::ExprCall, body: &mut Body) -> Option<LocalCallback> {
        let described = self.program_classes.described_callables.borrow();
        let mut fitting = described.get(&ty)?.iter().filter(|form| call.arguments.keywords.iter().filter_map(|keyword| keyword.arg.as_ref()).all(|name| form.kwarg.is_some() || form.names.iter().any(|own| own == name.as_str())));
        let mut callback = fitting.next().filter(|_| fitting.next().is_none())?.clone();
        let params = self.callable_type(ty)?.params.clone();
        callback.defaults = self.omitted_values(&params, self.span(call.range()), body);
        Some(callback)
    }
}
