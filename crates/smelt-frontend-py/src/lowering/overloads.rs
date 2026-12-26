// Functions and methods with `@overload` signatures.
// Included into lowering.rs via include!, so this file uses plain comments.
//
//     @overload
//     def parse(text: str) -> int: ...
//     @overload
//     def parse(text: bytes) -> bytes: ...
//     def parse(text: str | bytes) -> int | bytes: ...
//
// The signatures are for the callers and the last `def` is the function, whose
// parameters take every form. A person porting it writes a function per form,
// and so does this lowering: a call is of the first form its arguments fit, and
// runs a copy of the function with the types of that form, in which each
// `isinstance` test of a parameter has one answer. A function whose body does
// not have the form's types is called itself, and what it answers is known to
// be what the form says.

/// Whether `function` is a signature under `@overload`.
fn is_overload_form(function: &StmtFunctionDef) -> bool {
    function.decorator_list.iter().any(|decorator| match &decorator.expression {
        Expr::Name(name) => name.id.as_str() == "overload",
        Expr::Attribute(attribute) => attribute.attr.as_str() == "overload",
        _ => false,
    })
}

/// Between the name of a function and the number of one of its overloads:
/// `parse$form1`, which no Python name is.
const FORM: &str = "$form";

/// `implementation` with the types of `form`, one of its overloads.
fn with_overload_form(implementation: &StmtFunctionDef, form: &StmtFunctionDef, index: usize) -> StmtFunctionDef {
    let mut typed = implementation.clone();
    typed.name.id = format!("{}{FORM}{}", implementation.name, index.saturating_add(1)).into();
    typed.returns.clone_from(&form.returns);
    typed.type_params.clone_from(&form.type_params);
    let mut positional = form.parameters.posonlyargs.iter().chain(&form.parameters.args);
    let parameters = typed.parameters.as_mut();
    // One the form does not have is always its default.
    let annotate = |param: &mut ruff_python_ast::ParameterWithDefault, described: Option<&ruff_python_ast::ParameterWithDefault>| match (described, &param.default) {
        (Some(given), _) => param.parameter.annotation.clone_from(&given.parameter.annotation),
        (None, Some(default)) if default.is_none_literal_expr() => param.parameter.annotation = Some(default.clone()),
        _ => {}
    };
    for param in parameters.posonlyargs.iter_mut().chain(&mut parameters.args) {
        annotate(param, positional.next());
    }
    for param in &mut parameters.kwonlyargs {
        let described = form.parameters.kwonlyargs.iter().find(|given| given.name().as_str() == param.name().as_str());
        annotate(param, described);
    }
    typed
}

/// Whether `call` gives each parameter of `form` that needs one an argument,
/// and none that it does not have.
fn fits_parameters(form: &StmtFunctionDef, call: &ruff_python_ast::ExprCall) -> bool {
    let positional = form.parameters.posonlyargs.iter().chain(&form.parameters.args).collect::<Vec<_>>();
    let given = call.arguments.args.len();
    let named = |name: &str| call.arguments.keywords.iter().any(|keyword| keyword.arg.as_ref().is_some_and(|arg| arg.as_str() == name));
    let is_plain = !call.arguments.args.iter().any(Expr::is_starred_expr) && call.arguments.keywords.iter().all(|keyword| keyword.arg.is_some());
    is_plain
        && (given <= positional.len() || form.parameters.vararg.is_some())
        && positional.iter().skip(given).copied().chain(&form.parameters.kwonlyargs).all(|param| param.default.is_some() || named(param.name().as_str()))
        && call.arguments.keywords.iter().filter_map(|keyword| keyword.arg.as_ref()).all(|name| form.parameters.kwarg.is_some() || form.parameters.find(name.as_str()).is_some())
}

impl ModuleBuilder<'_> {
    /// The module without its overload signatures, which are kept by the name
    /// of the function or method they describe. `None` when it has none.
    fn without_overload_forms(&mut self, module: &ModModule) -> Option<ModModule> {
        let mut kept = module.clone();
        self.overloads = Self::take_overload_forms(&mut kept.body, "");
        for stmt in &mut kept.body {
            if let Stmt::ClassDef(class) = stmt {
                let forms = Self::take_overload_forms(&mut class.body, &format!("{METHOD_OF}{}", class.name));
                self.overloads.extend(forms);
            }
        }
        (!self.overloads.is_empty()).then_some(kept)
    }

    /// Take the overload signatures out of `stmts`, by the name of what they
    /// describe with `suffix`.
    fn take_overload_forms(stmts: &mut ruff_python_ast::Suite, suffix: &str) -> HashMap<String, Vec<StmtFunctionDef>> {
        let mut forms = HashMap::<String, Vec<StmtFunctionDef>>::new();
        let mut others = Vec::new();
        for stmt in std::mem::take(stmts) {
            match stmt {
                Stmt::FunctionDef(form) if is_overload_form(&form) => forms.entry(format!("{}{suffix}", form.name)).or_default().push(form),
                other => others.push(other),
            }
        }
        stmts.extend(others);
        forms
    }

    /// `call` of a function or method with overloads, as a call of the form its
    /// arguments fit. `None` when it has none, or when they may fit several.
    fn overloaded_call(&mut self, call: &ruff_python_ast::ExprCall, body: &mut Body, type_hint: Option<TypeId>) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if self.overloads.is_empty() && !self.program_classes.has_overloads() || self.undescribed_call == Some(call.range()) {
            return Ok(None);
        }
        let called = self.called_function(call).map(|function| (StmtFunctionDef::clone(&function), call.clone()));
        let Some((function, direct)) = called.or_else(|| self.called_method(call, body)) else {
            return Ok(None);
        };
        let Some(forms) = self.overload_forms(function.name.as_str()) else {
            return Ok(None);
        };
        for (index, form) in forms.iter().enumerate() {
            let described = with_overload_form(&function, form, index);
            if !fits_parameters(form, &direct) || !self.fits_types(&described, &direct, body) {
                continue;
            }
            return self.call_of_form(&described, (call, &direct), type_hint, body).map(Some);
        }
        Ok(None)
    }

    /// The overloads of the function or method `name`, a method's as functions
    /// of its instance.
    fn overload_forms(&mut self, name: &str) -> Option<Vec<StmtFunctionDef>> {
        if let Some((slot, own)) = written_elsewhere(name) {
            let spelled = self.in_module(slot, |this| Some(this.overload_forms(&own)?.iter().map(|form| this.spelled_out(form)).collect::<Vec<_>>()))?;
            return Some(spelled.into_iter().map(|(form, named)| {
                self.take_names(named);
                form
            }).collect());
        }
        let forms = self.overloads.get(name)?;
        let class = name.split_once(METHOD_OF).and_then(|(_, class)| self.module_classes.get(class));
        Some(forms.iter().map(|form| {
            let described = class.and_then(|of| self.with_receiver(form, of)).unwrap_or_else(|| form.clone());
            let mut stmt = Stmt::FunctionDef(described);
            ruff_python_ast::visitor::transformer::Transformer::visit_stmt(&QuotedAnnotations, &mut stmt);
            match stmt {
                Stmt::FunctionDef(unquoted) => unquoted,
                _ => form.clone(),
            }
        }).collect())
    }

    /// Whether the function or method `name` has overloads.
    fn has_overload_forms(&self, name: &str) -> bool {
        match written_elsewhere(name) {
            Some((slot, own)) => self.program_classes.modules.borrow().get(slot).is_some_and(|written| written.names.overloads.contains_key(&own)),
            None => self.overloads.contains_key(name),
        }
    }

    /// Whether the arguments of `call` have the types `form` says.
    fn fits_types(&mut self, form: &StmtFunctionDef, call: &ruff_python_ast::ExprCall, body: &mut Body) -> bool {
        let Some(mut given) = given_arguments(form, call) else {
            return false;
        };
        let params = self.function_type_param_names(form);
        self.with_type_params(params.clone(), |this| {
            for argument in &mut given {
                argument.declared = this.annotation_to_hir(&argument.annotation).ok();
            }
        });
        let mut evidence = Instantiation::new(params.iter().map(|name| self.intern_name(name)).collect());
        let mut pairs = Vec::new();
        for argument in &given {
            if let Some(values) = literal_values(&argument.annotation) {
                let is_one = values.iter().any(|value| ruff_python_ast::comparable::ComparableExpr::from(*value) == ruff_python_ast::comparable::ComparableExpr::from(&argument.value));
                if !is_one {
                    return false;
                }
                continue;
            }
            let Some(declared) = argument.declared else {
                continue;
            };
            let described = GivenArgument { name: argument.name.clone(), annotation: argument.annotation.clone(), declared: None, value: argument.value.clone(), is_rest: argument.is_rest };
            let Some(supplied) = self.argument_type(&described, body) else {
                // A lambda fits what is called.
                if self.callable_type(declared).is_none() {
                    return false;
                }
                continue;
            };
            let span = self.span(argument.value.range());
            self.collect_open_evidence((declared, supplied), span, &mut evidence);
            pairs.push((declared, supplied, self.is_open_annotation(&argument.annotation)));
        }
        self.solve_type_evidence(&mut evidence);
        pairs.into_iter().all(|(declared, supplied, is_open)| {
            let slot = self.instantiate(declared, &evidence);
            self.fits_slot(supplied, slot) || is_open && self.fits_collection(supplied, slot)
        })
    }

    /// Whether a value of type `supplied` is one of type `slot`.
    fn fits_slot(&mut self, supplied: TypeId, slot: TypeId) -> bool {
        self.is_value_of(supplied, slot) || self.type_assignable_to(supplied, slot) || self.structurally_conforms(slot, supplied)
    }

    /// Whether a value of type `supplied` is of the abstract collection that
    /// lowers to `slot`.
    fn fits_collection(&mut self, supplied: TypeId, slot: TypeId) -> bool {
        let (Some(wanted), Some(given)) = (self.ctx.krate.types.get(slot).cloned(), self.ctx.krate.types.get(supplied).cloned()) else {
            return false;
        };
        match (wanted, given) {
            (Type::List(item), Type::Tuple(items)) => items.iter().all(|given_item| self.fits_slot(*given_item, item)),
            (Type::List(item), Type::Set(given_item) | Type::List(given_item) | Type::Dict(given_item, _)) => self.fits_slot(given_item, item),
            (Type::List(item), Type::PyStr) => self.fits_slot(supplied, item),
            (Type::List(item), Type::Generator { yield_ty: given_item, .. }) => self.fits_slot(given_item, item),
            _ => false,
        }
    }

    /// The call `written`, which is `direct` when it is of a method, of the
    /// form `described`: of a copy with its types, or of the function itself.
    fn call_of_form(&mut self, described: &StmtFunctionDef, (written, direct): (&ruff_python_ast::ExprCall, &ruff_python_ast::ExprCall), type_hint: Option<TypeId>, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let copied = match self.call_of_copy(described, direct, body) {
            Ok(None) => self.function_instance(described, &CallSolution::default()).map(|name| {
                let mut rewritten = direct.clone();
                rewritten.func = Box::new(name_expr(&name, direct.func.range()));
                rewritten
            }),
            Ok(Some(rewritten)) => Ok(rewritten),
            Err(error) => Err(error),
        };
        if let Ok(rewritten) = copied {
            return self.call_expression_with_hint(&rewritten, body, type_hint);
        }
        let enclosing = self.undescribed_call.replace(written.range());
        let answered = self.call_expression_with_hint(written, body, type_hint);
        self.undescribed_call = enclosing;
        let value = answered?;
        let params = self.function_type_param_names(described);
        let declared = self.with_type_params(params, |this| described.returns.as_deref().and_then(|annotation| this.annotation_to_hir(annotation).ok()));
        let Some(ty) = declared.filter(|ty| self.type_params_in(*ty).is_empty() && self.flattened_members(Self::expr_ty(body, value)).contains(ty)) else {
            return Ok(value);
        };
        let span = self.span(written.range());
        Ok(body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value }, ty, span }))
    }
}

/// The values of `Literal[..]`.
fn literal_values(annotation: &Expr) -> Option<Vec<&Expr>> {
    let Expr::Subscript(subscript) = annotation else {
        return None;
    };
    (expr_type_name(&subscript.value) == Some("Literal")).then(|| match subscript.slice.as_ref() {
        Expr::Tuple(tuple) => tuple.elts.iter().collect(),
        only => vec![only],
    })
}
