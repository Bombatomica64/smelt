// Default parameter values, applied by the callee.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// Python evaluates a default once, when the `def` runs, and every call that
// leaves the argument out gets that value: a mutable default is shared by all
// such calls. A caller in TypeScript knows nothing of Python's defaults, so the
// default cannot live at the call site: as the TypeScript frontend does for its
// own defaults, the parameter is `Optional[T]`, a caller that leaves it out
// passes `None`, and the body begins by putting the default in its place. A
// literal default is that literal; any other is a module global holding the
// value, initialized once, so its identity is the one Python shares.

/// A parameter with a default, as its function lowers it.
#[derive(Debug, Clone, Copy)]
struct DefaultedParam {
    /// The declared type, which the body sees.
    declared_ty: TypeId,
    /// `Optional[declared]`, which callers pass (`None` when they leave it out).
    optional_ty: TypeId,
    /// The global holding a non-literal default's one value.
    shared: Option<ItemId>,
}

impl ModuleBuilder<'_> {
    /// Resolve a callback in the defining module before consulting library
    /// signatures. Reuse the type of the same function passed explicitly.
    fn callback_default_type(&mut self, default: &Expr) -> Option<TypeId> {
        let resolved = match default {
            Expr::Name(name) => self.items.get(name.id.as_str()).copied(),
            Expr::Attribute(attr) => self.module_member_item(attr),
            _ => None,
        };
        if let Some(item) = resolved {
            return matches!(self.item_ref(item), Item::Function(function) if function.type_params.is_empty())
                .then(|| self.item_expr_type(item));
        }
        self.library_default_type(default)
    }

    /// A library function used as a default is passed by reference. Its
    /// signature supplies the hint for the same wrapper as an explicit callback.
    /// Only a single, fixed positional signature determines a callable type.
    fn library_default_type(&mut self, default: &Expr) -> Option<TypeId> {
        let name = self.library_function_name(default)?;
        let mut rows = smelt_stdlib::py_library_functions(&name);
        let row = rows.next()?.row();
        if rows.next().is_some() || row.kind != smelt_stdlib::PyLibraryKind::Function {
            return None;
        }
        let declaration = library_declaration(row.signature)?;
        let params = &declaration.parameters;
        if !params.kwonlyargs.is_empty() || params.vararg.is_some() || params.kwarg.is_some() {
            return None;
        }
        let mut inputs = Vec::new();
        for param in params.iter_non_variadic_params() {
            if param.default.is_some() {
                return None;
            }
            inputs.push(self.library_type(param.annotation()?)?);
        }
        let result = self.library_type(declaration.returns.as_deref()?)?;
        Some(self.intern_type(Type::Function(FunctionType::new(inputs, result))))
    }

    /// A call-specific copy has annotations for the supplied arguments.
    /// Infer the remaining parameters from their defaults in the defining
    /// module, without evaluating the defaults or consulting caller locals.
    fn omitted_argument_type(&mut self, default: &Expr) -> Option<TypeId> {
        if self.defer_bodies != BodyLowering::Eager {
            return None;
        }
        match default {
            Expr::NoneLiteral(_) => Some(self.intern_type(Type::UNDEFINED)),
            Expr::Name(name) => match self.item_ref(*self.items.get(name.id.as_str())?) {
                Item::Const(value) => Some(value.ty),
                Item::MutableGlobal(value) => Some(value.ty),
                _ => None,
            },
            _ => self.literal_value_type(default),
        }
    }

    /// How the parameter `name: declared = default` lowers, or `None` when it
    /// needs nothing (a `None` default of a type that already holds `None`).
    ///
    /// # Errors
    ///
    /// A type that holds `None` with a default other than `None`: a caller
    /// passing `None` and a caller leaving the argument out would look alike.
    fn defaulted_param(
        &mut self,
        name: &str,
        declared: TypeId,
        default: &Expr,
        span: Span,
    ) -> Result<Option<DefaultedParam>, SmeltError> {
        let admits_none = self.type_admits_none(declared);
        if admits_none {
            if matches!(default, Expr::NoneLiteral(_)) {
                return Ok(None);
            }
            return Err(SmeltError::unsupported(
                self.span(default.range()),
                format!(
                    "parameter '{name}' admits None and defaults to something else; Smelt cannot tell an omitted argument from None there"
                ),
            ));
        }
        let optional_ty = self.intern_type(Type::Optional(declared, smelt_hir::Absence::Undefined));
        let shared = if Self::default_is_literal(default) {
            None
        } else {
            Some(self.shared_default(name, declared, default, span)?)
        };
        Ok(Some(DefaultedParam { declared_ty: declared, optional_ty, shared }))
    }

    /// Whether `ty` holds `None` (an optional, `None` itself, a union with it, a
    /// type that holds anything).
    fn type_admits_none(&self, ty: TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::Optional(..) | Type::None(_) | Type::Unknown | Type::PyValue) => true,
            Some(Type::Union(members)) => {
                members.iter().any(|member| matches!(self.ctx.krate.types.get(*member), Some(Type::None(_))))
            }
            _ => false,
        }
    }

    /// Whether `ty` has a typed absent value: an optional, or a union with a
    /// `None` member. Unlike [`Self::type_admits_none`], an erased type does
    /// not count, so a literal `None` never crosses into one unchecked.
    fn admits_none_member(&self, ty: TypeId) -> bool {
        !matches!(self.ctx.krate.types.get(ty), Some(Type::Unknown)) && self.type_admits_none(ty)
    }

    /// Whether a default is an immutable literal, which every call may
    /// evaluate afresh without anyone telling.
    fn default_is_literal(default: &Expr) -> bool {
        match default {
            Expr::NumberLiteral(_) | Expr::StringLiteral(_) | Expr::BooleanLiteral(_) | Expr::NoneLiteral(_) => true,
            Expr::UnaryOp(unary) => Self::default_is_literal(&unary.operand),
            Expr::Tuple(tuple) => tuple.elts.iter().all(Self::default_is_literal),
            _ => false,
        }
    }

    /// The module global holding a non-literal default's one value: that of the
    /// method itself for the copy of a method (`class_call_dispatch.rs`).
    fn shared_default(&mut self, name: &str, ty: TypeId, default: &Expr, span: Span) -> Result<ItemId, SmeltError> {
        let is_same = |&&(range, item): &&(TextRange, ItemId)| range == default.range() && matches!(self.item_ref(item), Item::MutableGlobal(global) if global.ty == ty);
        if let Some(&(_, item)) = self.shared_defaults.iter().find(is_same) {
            return Ok(item);
        }
        let mut init_body = Body::new(None, span);
        let value = self.with_fn_scope(FnKind::Sync, |this| this.expression_with_hint(default, &mut init_body, Some(ty)))?;
        Ok(self.shared_value(name, ty, (init_body, value), default.range()))
    }

    /// The module global of type `ty` holding the value `init` computes, written
    /// at `written` for the parameter or class attribute `name`.
    fn shared_value(&mut self, name: &str, ty: TypeId, (mut init_body, value): (Body, smelt_hir::ExprId), written: TextRange) -> ItemId {
        let span = self.span(written);
        init_body.push_stmt(HirStmt::Return(Some(value)));
        let body_id = self.ctx.krate.push_body(init_body);
        let global_name = self.intern_synthesized_name(&format!("smelt_default${name}${}", self.ctx.krate.items.len()));
        let item = self.ctx.krate.push_item(Item::MutableGlobal(smelt_hir::MutableGlobalItem {
            name: global_name,
            ty,
            init: smelt_hir::MutableGlobalInit::Pending,
            visibility: Visibility::Private,
            span,
        }));
        let init_name = self.intern_synthesized_name(&format!("smelt_global_init$default${name}${}", item.0));
        let init_item = self.ctx.krate.push_item(Item::Function(Function {
            name: init_name,
            span,
            type_params: Vec::new(),
            params: Vec::new(),
            rest: None,
            required_params: Some(0),
            length: None,
            return_ty: ty,
            is_async: false,
            is_test: false,
            body: Some(body_id),
            owner: FunctionOwner::Module,
        }));
        if let Some(Item::MutableGlobal(global)) =
            self.ctx.krate.items.get_mut(usize::try_from(item.0).unwrap_or(usize::MAX))
        {
            global.init = smelt_hir::MutableGlobalInit::Initializer(init_item);
        }
        self.pending_module_items.push(init_item);
        self.pending_module_items.push(item);
        self.shared_defaults.push((written, item));
        item
    }

    /// The default values that the definition `stmt` evaluates by running code
    /// or reading a variable that changes (`def f(x: T = made())`, `= Config()`),
    /// in source order.
    ///
    /// Each one's global initializes at the first read, which would be the
    /// first call that leaves the argument out; Python runs it when the module
    /// reaches the definition, so the module body reads it there. A default
    /// that runs nothing (`= []`) cannot tell. A definition that ran other code
    /// while it was specialized has its output replayed as a whole instead, and
    /// answers none here.
    fn default_touches(&self, stmt: &Stmt, module: &ModModule) -> Vec<ItemId> {
        let evaluated = match stmt {
            Stmt::FunctionDef(function) => function.parameters.range,
            Stmt::ClassDef(class) => class.range,
            _ => return Vec::new(),
        };
        let mut defaults = self
            .shared_defaults
            .iter()
            .filter(|(range, item)| evaluated.contains_range(*range) && self.initializer_runs_code(*item))
            .copied()
            .collect::<Vec<_>>();
        if self.specialization.is_some() && !self.runs_only_defaults(stmt, module) {
            return Vec::new();
        }
        defaults.sort_by_key(|(range, _)| range.start());
        defaults.into_iter().map(|(_, item)| item).collect()
    }

    /// Whether the only code the definition `stmt` runs is its default values:
    /// it has no decorator or hook that a specialization runs, and no other
    /// statement of a class body computes a value.
    fn runs_only_defaults(&self, stmt: &Stmt, module: &ModModule) -> bool {
        let class = match stmt {
            Stmt::FunctionDef(function) => return function.decorator_list.is_empty(),
            Stmt::ClassDef(class) => class,
            _ => return false,
        };
        let has_hooks = |candidate: &Stmt| matches!(candidate, Stmt::ClassDef(other) if self.class_requires_specialization(other));
        let inherits = class.arguments.as_deref().is_some_and(|arguments| !arguments.args.is_empty());
        if self.class_requires_specialization(class) || (inherits && module.body.iter().any(has_hooks)) {
            return false;
        }
        let is_shared = |value: &Expr| Self::default_is_literal(value) || self.shared_defaults.iter().any(|(range, _)| *range == value.range());
        // `field(default_factory=f)` reads `f` and leaves its call to the
        // constructor.
        let is_default = |value: &Expr| match self.field_options(value).map(|options| options.default) {
            Ok(MemberDefault::Value(given, _)) => is_shared(&given),
            Ok(MemberDefault::Factory(call, _)) => {
                matches!(call.as_ref(), Expr::Call(made) if matches!(made.func.as_ref(), Expr::Name(_) | Expr::Attribute(_) | Expr::Lambda(_)))
            }
            Ok(MemberDefault::Required) => true,
            Err(_) => is_shared(value),
        };
        class.body.iter().all(|member| match member {
            Stmt::FunctionDef(method) => method.decorator_list.iter().all(|decorator| match &decorator.expression {
                Expr::Name(name) => matches!(name.id.as_str(), "staticmethod" | "classmethod" | "property"),
                Expr::Attribute(accessor) => matches!(accessor.attr.as_str(), "getter" | "setter" | "deleter"),
                _ => false,
            }),
            Stmt::AnnAssign(field) => field.value.as_deref().is_none_or(is_default),
            Stmt::Assign(field) => is_default(&field.value),
            Stmt::Expr(documentation) => documentation.value.is_string_literal_expr(),
            Stmt::Pass(_) => true,
            _ => false,
        })
    }

    /// Whether when the global `item` initializes can be told: its value calls a
    /// function or a method, constructs an instance, or reads a module variable
    /// that is bound more than once.
    fn initializer_runs_code(&self, item: ItemId) -> bool {
        let Item::MutableGlobal(global) = self.item_ref(item) else {
            return false;
        };
        let smelt_hir::MutableGlobalInit::Initializer(init) = global.init else {
            return false;
        };
        let Item::Function(Function { body: Some(body), .. }) = self.item_ref(init) else {
            return false;
        };
        self.ctx.krate.bodies.get(usize::try_from(body.0).unwrap_or(usize::MAX)).is_some_and(|lowered| {
            lowered.exprs.iter().any(|expr| {
                matches!(expr.kind, ExprKind::Call { .. } | ExprKind::ClosureCall { .. } | ExprKind::Method { .. } | ExprKind::New { .. })
                    || matches!(expr.kind, ExprKind::GlobalGet { item: read } if self.is_rebound_global(read))
            })
        })
    }

    /// Whether `item` is a module variable of this module bound more than once.
    fn is_rebound_global(&self, item: ItemId) -> bool {
        self.items.iter().any(|(name, bound)| *bound == item && !self.module_single_binding.contains(name))
    }

    /// The argument `optional`, or `fallback` when the caller left it out, at the
    /// declared type `ty`. A type parameter's argument may be `None` itself, which
    /// is not one left out.
    pub(super) fn argument_or_default(&self, optional: smelt_hir::ExprId, fallback: smelt_hir::ExprId, ty: TypeId) -> ExprKind {
        let (base, ..) = smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, ty);
        if matches!(self.ctx.krate.types.get(base), Some(Type::TypeParam { .. })) {
            ExprKind::OptionalDefault { optional, fallback }
        } else {
            ExprKind::OptionalCoalesce { optional, fallback }
        }
    }

    /// Rebind `name` at the top of the body to the argument, or the default
    /// when the caller left it out.
    #[expect(clippy::too_many_arguments, reason = "the parameter, its default and where the prologue goes")]
    fn default_prologue(
        &mut self,
        name: &str,
        param: smelt_hir::LocalId,
        defaulted: &DefaultedParam,
        default: &Expr,
        body: &mut Body,
    ) -> Result<(), SmeltError> {
        let span = self.span(default.range());
        let optional = body.push_expr(HirExpr { kind: ExprKind::Local(param), ty: defaulted.optional_ty, span });
        let fallback = match defaulted.shared {
            Some(item) => body.push_expr(HirExpr { kind: ExprKind::GlobalGet { item }, ty: defaulted.declared_ty, span }),
            None => self.expression_with_hint(default, body, Some(defaulted.declared_ty))?,
        };
        let local = self.argument_or((name, defaulted.declared_ty), (optional, fallback), span, body);
        self.scope.locals.insert(name.to_owned(), local);
        Ok(())
    }

    /// Bind `name`, declared as a `ty`, to the argument `optional`, or
    /// `fallback` when the caller left it out.
    fn argument_or(&mut self, (name, ty): (&str, TypeId), (optional, fallback): (smelt_hir::ExprId, smelt_hir::ExprId), span: Span, body: &mut Body) -> smelt_hir::LocalId {
        let value = body.push_expr(HirExpr { kind: self.argument_or_default(optional, fallback, ty), ty, span });
        let name_sym = self.intern_name(name);
        let local = body.push_local(LocalDecl { name: Some(name_sym), ty, mutable: true, span });
        let pat = body.push_pattern(HirPattern::Binding(local));
        body.push_stmt(HirStmt::Let { pat, ty, value: Some(value) });
        local
    }
}

/// Calls through one receiver field in the current method's scope.
struct FieldCalls<'a> {
    /// First parameter of the method.
    receiver: &'a str,
    /// Attribute holding the function.
    field: &'a str,
    /// Calls in this scope.
    calls: Vec<&'a ruff_python_ast::ExprCall>,
}

impl<'a> ruff_python_ast::visitor::Visitor<'a> for FieldCalls<'a> {
    fn visit_stmt(&mut self, stmt: &'a Stmt) {
        if !matches!(stmt, Stmt::ClassDef(_) | Stmt::FunctionDef(_)) {
            ruff_python_ast::visitor::walk_stmt(self, stmt);
        }
    }

    fn visit_expr(&mut self, expr: &'a Expr) {
        if let Expr::Call(call) = expr
            && let Expr::Attribute(attr) = call.func.as_ref()
            && attr.attr.as_str() == self.field
            && matches!(attr.value.as_ref(), Expr::Name(name) if name.id.as_str() == self.receiver)
        {
            self.calls.push(call);
        }
        if !matches!(expr, Expr::Lambda(_)) {
            ruff_python_ast::visitor::walk_expr(self, expr);
        }
    }
}

impl ModuleBuilder<'_> {
    /// A function stored by the constructor needs a single signature before
    /// fields are laid out. Ask for the same copy as a direct call would use.
    fn with_callback_instances(&mut self, class: &StmtClassDef) -> Result<Option<StmtClassDef>, SmeltError> {
        let Some((index, init)) = class.body.iter().enumerate().find_map(|(index, stmt)| match stmt {
            Stmt::FunctionDef(method) if method.name.as_str() == "__init__" => Some((index, method)),
            _ => None,
        }) else { return Ok(None); };
        let Some(receiver) = init.parameters.iter_non_variadic_params().next() else { return Ok(None); };
        let mut changed = None;
        if !init.parameters.iter_non_variadic_params().any(|param| {
            matches!(param.default.as_deref(), Some(Expr::Name(name)) if self.lowered_per_call.contains_key(name.id.as_str()))
        }) {
            return Ok(None);
        }
        for stmt in &constructor_statements(init) {
            let Stmt::Assign(assign) = stmt else { continue; };
            let ([Expr::Attribute(attr)], Expr::Name(source)) = (assign.targets.as_slice(), assign.value.as_ref()) else { continue; };
            if !matches!(attr.value.as_ref(), Expr::Name(name) if name.id.as_str() == receiver.name().as_str()) {
                continue;
            }
            let Some(param) = init.parameters.find(source.id.as_str()).filter(|p| p.annotation().is_none()) else { continue; };
            let Some(Expr::Name(default)) = param.default.as_deref() else { continue; };
            let Some(function) = self.generic_functions.get(default.id.as_str()).cloned() else { continue; };
            if self.runs_per_call(default.id.as_str()).is_none() {
                continue;
            }
            let Some(solution) = self.field_call_solution(class, attr.attr.as_str(), &function) else { continue; };
            let copy = self.function_instance(&function, &solution)?;
            let updated = changed.get_or_insert_with(|| class.clone());
            if let Some(Stmt::FunctionDef(method)) = updated.body.get_mut(index) {
                let params = &mut method.parameters;
                for slot in params.posonlyargs.iter_mut().chain(&mut params.args).chain(&mut params.kwonlyargs) {
                    if slot.name() == param.name() {
                        slot.default = Some(Box::new(name_expr(&copy, default.range)));
                    }
                }
            }
        }
        Ok(changed)
    }

    /// Only literal arguments and typed method parameters supply evidence.
    /// A conflicting call cannot describe a single stored function value.
    fn field_call_solution(&mut self, class: &StmtClassDef, field: &str, function: &StmtFunctionDef) -> Option<CallSolution> {
        let mut solution = CallSolution::default();
        for stmt in &class.body {
            let Stmt::FunctionDef(method) = stmt else { continue; };
            let Some(first) = method.parameters.iter_non_variadic_params().next() else { continue; };
            let mut found = FieldCalls { receiver: first.name().as_str(), field, calls: Vec::new() };
            ruff_python_ast::visitor::Visitor::visit_body(&mut found, &method.body);
            for call in found.calls {
                let slots = arguments_for(function, call, |param, value, rest| {
                    // Direct-call copies discard defaults for supplied slots.
                    // A stored function must retain them for subsequent calls.
                    if rest || param.annotation.is_some() || function.parameters.find(param.name.as_str())?.default.is_some() {
                        return None;
                    }
                    let ty = match value {
                        Expr::Name(name) => {
                            let input = method.parameters.find(name.id.as_str())?;
                            self.annotation_to_hir(input.annotation()?).ok()?
                        }
                        _ => self.literal_value_type(value)?,
                    };
                    Some((param.name.to_string(), ty))
                })?;
                for (name, ty) in slots {
                    if solution.slots.insert(name, ty).is_some_and(|known| known != ty) {
                        return None;
                    }
                }
            }
        }
        (!solution.slots.is_empty()).then_some(solution)
    }
}
