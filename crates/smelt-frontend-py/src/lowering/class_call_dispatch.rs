// Static and class methods called through an instance: `shape.sides()`.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// Such a method has no receiver, so a call names the one function it runs. Where
// a class below the static one gives the method anew, the class of the instance
// decides which, and the call goes through an instance method that every class
// giving the method has its own of: `__smelt$call$sides(self)`, which calls the
// class's `sides`.
//
// A class method has the class it is called on for `cls`, which decides what
// `cls()` builds. So a class that inherits one that uses `cls`, and on which
// the program may call it, has its own copy of it.

/// What the names of the methods that call a static or class method begin with.
const CLASS_CALL: &str = "__smelt$call$";

/// Whether `function` is called without an instance.
fn is_receiver_free(function: &StmtFunctionDef) -> bool {
    is_decorated_with(&function.decorator_list, "staticmethod") || is_decorated_with(&function.decorator_list, "classmethod")
}

/// Whether the class method `function` uses the class it is called on, by `cls`
/// or by `super()`.
fn uses_its_class(function: &StmtFunctionDef) -> bool {
    /// Finds a read of either name.
    struct Finder(bool);
    impl<'a> ruff_python_ast::visitor::Visitor<'a> for Finder {
        fn visit_expr(&mut self, expr: &'a Expr) {
            self.0 |= matches!(expr, Expr::Name(name) if matches!(name.id.as_str(), "cls" | "super"));
            ruff_python_ast::visitor::walk_expr(self, expr);
        }
    }
    let mut finder = Finder(false);
    ruff_python_ast::visitor::Visitor::visit_body(&mut finder, &function.body);
    finder.0 && is_decorated_with(&function.decorator_list, "classmethod")
}

/// Whether the annotation `returned` is `Self`, and whether it is one or `None`.
fn returns_self(returned: &Expr) -> Option<SelfAnswer> {
    let is_self = |expr: &Expr| last_name(expr) == Some("Self");
    match returned {
        Expr::BinOp(union) if matches!(union.op, Operator::BitOr) => {
            let is_none = |expr: &Expr| matches!(expr, Expr::NoneLiteral(_));
            (is_self(&union.left) && is_none(&union.right) || is_none(&union.left) && is_self(&union.right)).then_some(SelfAnswer::Optional)
        }
        Expr::Subscript(optional) if last_name(&optional.value) == Some("Optional") => is_self(&optional.slice).then_some(SelfAnswer::Optional),
        Expr::StringLiteral(text) => ruff_python_parser::parse_expression(text.value.to_str()).ok().and_then(|parsed| returns_self(parsed.expr())),
        other => is_self(other).then_some(SelfAnswer::Always),
    }
}

/// Whether a value is always there.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SelfAnswer {
    /// It is.
    Always,
    /// It may be `None`.
    Optional,
}

impl ProgramClasses {
    /// The class whose function `name` an instance of `class` has.
    fn function_giver(&self, class: &str, name: &str) -> Option<&str> {
        self.hierarchy().mro(class).iter().map(String::as_str).find(|above| self.sketches.get(*above).is_some_and(|sketch| sketch.has_function(name)) || self.copied_method(above, name).is_some())
    }

    /// The function `name` that the body of a class above `class` gives it, and
    /// that class.
    fn written_function(&self, class: &str, name: &str) -> Option<(&str, &StmtFunctionDef)> {
        let found = |above: &'_ String| self.sketches.get(above)?.functions.iter().rev().find(|function| function.name.as_str() == name);
        self.hierarchy().mro(class).iter().find_map(|above| Some((above.as_str(), found(above)?)))
    }

    /// The class method `name` that `class` has a copy of, and the class that
    /// writes it.
    fn copied_method(&self, class: &str, name: &str) -> Option<(&str, &StmtFunctionDef)> {
        let (giver, function) = self.written_function(class, name).filter(|(giver, function)| *giver != class && uses_its_class(function))?;
        let is_called = self.calls.iter().filter(|(_, method)| method == name).any(|(receiver, _)| self.hierarchy().written.get(receiver).is_none_or(|named| named.as_deref().is_none_or(|named_class| named_class == class)));
        is_called.then_some((giver, function))
    }

    /// Add what the copies store through `cls`, each its own class.
    fn add_copied_stores(&mut self) {
        let mut stores = HashSet::new();
        for class in self.sketches.keys() {
            for (_, function) in self.copied_methods(class) {
                let mut copy = ClassAttributeStores { classes: vec![bare_class_name(class).to_owned()], ..ClassAttributeStores::default() };
                ruff_python_ast::visitor::Visitor::visit_body(&mut copy, &function.body);
                stores.extend(copy.stores);
            }
        }
        self.stores.extend(stores);
    }

    /// Every [`Self::copied_method`] of `class`, in the order of the names.
    fn copied_methods(&self, class: &str) -> Vec<(&str, &StmtFunctionDef)> {
        let above = self.hierarchy().mro(class).iter().filter_map(|above| self.sketches.get(above));
        let names = above.flat_map(|sketch| &sketch.functions).map(|function| function.name.as_str()).collect::<std::collections::BTreeSet<_>>();
        names.into_iter().filter_map(|name| self.copied_method(class, name)).collect()
    }

    /// The classes whose function `name` an instance held as a `class` may
    /// have, when it is not always the same one and one takes no instance.
    fn dispatched_givers(&self, class: &str, name: &str) -> std::collections::BTreeSet<&str> {
        let held = std::iter::once(class).chain(self.hierarchy().below(class).iter().map(String::as_str));
        let givers = held.filter_map(|below| self.function_giver(below, name)).collect::<std::collections::BTreeSet<_>>();
        let is_free = |giver: &&str| {
            self.written_function(giver, name).is_some_and(|(_, function)| is_receiver_free(function))
        };
        if givers.len() > 1 && givers.iter().any(is_free) { givers } else { std::collections::BTreeSet::new() }
    }

    /// The names of the functions of `class` that a call through an instance
    /// held as it, or as one related to it, finds by the instance's class.
    fn dispatched_functions(&self, class: &str) -> std::collections::BTreeSet<String> {
        let written = self.sketches.get(class).into_iter().flat_map(|sketch| &sketch.functions);
        let own = written.chain(self.copied_methods(class).into_iter().map(|(_, function)| function)).map(|function| function.name.to_string());
        own.filter(|name| self.sketches.keys().any(|held| self.dispatched_givers(held, name).contains(class))).collect()
    }
}

/// The names a function loads and those it binds.
#[derive(Default)]
struct FunctionNames {
    /// The names it loads.
    loaded: HashSet<String>,
    /// The names it binds: its parameters and what it assigns.
    bound: HashSet<String>,
}

impl FunctionNames {
    /// Read `function`.
    fn of(function: &StmtFunctionDef) -> Self {
        let mut names = Self::default();
        ruff_python_ast::visitor::Visitor::visit_parameters(&mut names, &function.parameters);
        ruff_python_ast::visitor::Visitor::visit_body(&mut names, &function.body);
        if let Some(returned) = function.returns.as_deref() {
            ruff_python_ast::visitor::Visitor::visit_expr(&mut names, returned);
        }
        names
    }
}

impl<'a> ruff_python_ast::visitor::Visitor<'a> for FunctionNames {
    fn visit_expr(&mut self, expr: &'a Expr) {
        if let Expr::Name(name) = expr {
            let names = if name.ctx.is_load() { &mut self.loaded } else { &mut self.bound };
            names.insert(name.id.to_string());
        }
        ruff_python_ast::visitor::walk_expr(self, expr);
    }

    fn visit_parameter(&mut self, parameter: &'a ruff_python_ast::Parameter) {
        self.bound.insert(parameter.name.to_string());
        ruff_python_ast::visitor::walk_parameter(self, parameter);
    }
}

impl ModuleBuilder<'_> {
    /// `answer`, what `method` of an instance of type `receiver_ty` returned: an
    /// instance of that type, not only of the class that writes the method, where
    /// it is declared to return `Self`.
    fn at_own_class(&mut self, answer: smelt_hir::ExprId, receiver_ty: TypeId, method: &str, body: &mut Body) -> smelt_hir::ExprId {
        self.as_self(answer, receiver_ty, |classes, class| classes.written_function(class, method).filter(|(giver, _)| *giver != class).map(|(_, function)| function), body)
    }

    /// The same for what `super().method` returned in a method of `self`, of type
    /// `receiver_ty`.
    fn super_at_own_class(&mut self, answer: smelt_hir::ExprId, receiver_ty: TypeId, method: &str, body: &mut Body) -> smelt_hir::ExprId {
        self.as_self(answer, receiver_ty, |classes, class| {
            let order = classes.hierarchy().mro(class);
            let above = order.iter().find(|above| above.as_str() != class && classes.sketches.get(*above).is_some_and(|sketch| sketch.has_function(method)))?;
            classes.written_function(above, method).map(|(_, function)| function)
        }, body)
    }

    /// `answer` as an instance of `receiver_ty`, when the function `called` finds
    /// for its class returns `Self`.
    fn as_self(
        &mut self,
        answer: smelt_hir::ExprId,
        receiver_ty: TypeId,
        called: impl for<'c> Fn(&'c ProgramClasses, &str) -> Option<&'c StmtFunctionDef>,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let Some(&Type::Class { name, .. }) = self.ctx.krate.types.get(receiver_ty) else {
            return answer;
        };
        let class = self.ctx.krate.symbols.get(name).unwrap_or_default();
        let target = match called(&self.program_classes, class).and_then(|function| returns_self(function.returns.as_deref()?)) {
            Some(SelfAnswer::Always) => receiver_ty,
            Some(SelfAnswer::Optional) => self.intern_type(Type::Optional(receiver_ty, smelt_hir::Absence::Undefined)),
            None => return answer,
        };
        if Self::expr_ty(body, answer) == target {
            return answer;
        }
        let span = Self::expr_span(body, answer);
        body.push_expr(HirExpr { kind: ExprKind::UnknownCast { value: answer, target }, ty: target, span })
    }

    /// `class` with its copies of the class methods it inherits, or `None` when
    /// it has none.
    fn with_class_method_copies(&self, class: &StmtClassDef, class_name: &str) -> Option<StmtClassDef> {
        let copied = self.program_classes.copied_methods(class_name);
        if copied.is_empty() {
            return None;
        }
        let mut extended = class.clone();
        for (index, (giver, function)) in copied.into_iter().enumerate() {
            let mut copy = function.clone();
            // The places in another module's source mean nothing in this one's.
            if !self.module_class_bases.iter().any(|(name, _)| name == bare_class_name(giver)) {
                if !self.knows_names_of(&copy) {
                    continue;
                }
                let relocate = RelocateTemplate { range: class.name.range };
                ruff_python_ast::visitor::transformer::Transformer::visit_parameters(&relocate, &mut copy.parameters);
                ruff_python_ast::visitor::transformer::Transformer::visit_body(&relocate, &mut copy.body);
                if let Some(returned) = copy.returns.as_deref_mut() {
                    ruff_python_ast::relocate::relocate_expr(returned, class.name.range);
                }
            }
            // Methods are told apart by where they start.
            let back = ruff_text_size::TextSize::try_from(index.saturating_add(1)).unwrap_or_default();
            copy.range = TextRange::empty(class.range.end().checked_sub(back).unwrap_or_default());
            extended.body.push(Stmt::FunctionDef(copy));
        }
        Some(extended)
    }

    /// `CPython`'s message for constructing `class` with the arguments of
    /// `call`, `cls(..)` in a class method, when its constructor cannot take
    /// them: a class below the one that writes the method may have another
    /// constructor, and only a call on that class finds out.
    fn construction_mismatch(&self, call: &ruff_python_ast::ExprCall, class: Symbol) -> Option<String> {
        let class_name = self.ctx.krate.symbols.get(class)?;
        let arguments = &call.arguments;
        if arguments.args.iter().any(Expr::is_starred_expr) || arguments.keywords.iter().any(|keyword| keyword.arg.is_none()) {
            return None;
        }
        let Item::Function(function) = self.item_ref(self.constructor_of(class)?) else {
            return None;
        };
        let written = function.params.iter().skip(self.unwritten_parameters(function, true)).filter_map(|param| {
            let name = self.ctx.krate.symbols.get(param.name).filter(|name| !name.starts_with("__smelt"))?;
            Some((name, matches!(self.ctx.krate.types.get(param.ty), Some(Type::Optional(_, smelt_hir::Absence::Undefined)))))
        });
        let params = written.collect::<Vec<_>>();
        let writes_constructor = |above: &&String| self.program_classes.sketches.get(*above).is_some_and(|sketch| sketch.is_dataclass || sketch.has_function("__init__"));
        let shown = bare_class_name(class_name);
        let given = arguments.args.len();
        let Some(writer) = self.program_classes.hierarchy().mro(class_name).iter().find(writes_constructor) else {
            return (given > 0 || !arguments.keywords.is_empty()).then(|| format!("{shown}() takes no arguments"));
        };
        let init = format!("{}.__init__()", bare_class_name(writer));
        if given > params.len() {
            let required = params.iter().filter(|(_, is_defaulted)| !is_defaulted).count().saturating_add(1);
            let most = params.len().saturating_add(1);
            let takes = if required == most { most.to_string() } else { format!("from {required} to {most}") };
            let noun = if most == 1 { "argument" } else { "arguments" };
            return Some(format!("{init} takes {takes} positional {noun} but {} were given", given.saturating_add(1)));
        }
        let keywords = arguments.keywords.iter().filter_map(|keyword| keyword.arg.as_deref()).collect::<Vec<_>>();
        if let Some(unknown) = keywords.iter().find(|name| !params.iter().any(|(param, _)| param == *name)) {
            return Some(format!("{init} got an unexpected keyword argument '{unknown}'"));
        }
        let missing = params.iter().skip(given).filter(|(name, is_defaulted)| !is_defaulted && !keywords.contains(name)).map(|(name, _)| format!("'{name}'")).collect::<Vec<_>>();
        let (last, others) = missing.split_last()?;
        let named = match others {
            [] => last.clone(),
            [first] => format!("{first} and {last}"),
            _ => format!("{}, and {last}", others.join(", ")),
        };
        let noun = if others.is_empty() { "argument" } else { "arguments" };
        Some(format!("{init} missing {} required positional {noun}: {named}", missing.len()))
    }

    /// The value of type `ty` that `call` never gives: its arguments run, then
    /// it raises a `TypeError` with `message`.
    fn raise_after_arguments(&mut self, call: &ruff_python_ast::ExprCall, message: &str, ty: TypeId, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(call.range());
        let block = body.push_block(span);
        let values = call.arguments.args.iter().chain(call.arguments.keywords.iter().map(|keyword| &keyword.value));
        for argument in values {
            let value = self.expression(argument, body)?;
            self.bind_temporary(value, span, body, block);
        }
        let error = self.builtin_exception_with_message("TypeError", message, span, body);
        body.push_stmt_to_block(block, HirStmt::Throw(error));
        Ok(body.push_expr(HirExpr { kind: ExprKind::Block(block), ty, span }))
    }

    /// Whether every name `function`, of another module, uses means the same in
    /// this one: a builtin, or a class or function of the program.
    fn knows_names_of(&self, function: &StmtFunctionDef) -> bool {
        let names = FunctionNames::of(function);
        let is_known = |name: &String| {
            name == "cls" || names.bound.contains(name) || self.items.contains_key(name) || ruff_python_stdlib::builtins::is_python_builtin(name, ruff_python_ast::PythonVersion::default().minor, false)
        };
        names.loaded.iter().all(is_known)
    }

    /// Reserve the methods by which instances of the class in `slot` call its
    /// static and class methods, once each of those has its place. Each comes
    /// with the function it calls.
    fn reserve_class_calls(&mut self, (class_name, class): (&str, Symbol), slot: ItemId, span: Span) -> Vec<(ItemId, ItemId)> {
        let program = std::rc::Rc::clone(&self.program_classes);
        let mut calls = Vec::new();
        for name in program.dispatched_functions(class_name) {
            let registries = [&self.class_static_methods, &self.class_methods];
            let Some(called) = registries.iter().find_map(|registry| registry.get(class_name)?.get(&name).copied()) else {
                continue;
            };
            let Item::Function(function) = self.item_ref(called) else {
                continue;
            };
            let return_ty = function.return_ty;
            let text = format!("{CLASS_CALL}{name}");
            let method = self.intern_synthesized_name(&text);
            let item = self.ctx.krate.push_item(Item::Function(Function {
                name: method,
                span,
                type_params: Vec::new(),
                params: Vec::new(),
                rest: None,
                required_params: None,
                length: None,
                return_ty,
                is_async: false,
                is_test: false,
                body: None,
                owner: FunctionOwner::ClassMethod { class, method },
            }));
            self.class_methods.entry(class_name.to_owned()).or_default().insert(text, item);
            if let Some(Item::Class(found)) = usize::try_from(slot.0).ok().and_then(|index| self.ctx.krate.items.get_mut(index)) {
                found.methods.push(item);
            }
            calls.push((item, called));
        }
        calls
    }

    /// Give each of `calls`, reserved above, its parameters and its body, now
    /// that the function it calls has its own.
    fn finish_class_calls(&mut self, calls: &[(ItemId, ItemId)], class_ty: TypeId, span: Span) {
        for &(item, called) in calls {
            let Item::Function(found) = self.item_ref(called) else {
                continue;
            };
            let function = found.clone();
            let self_name = self.intern_name("self");
            let mut body = Body::new(None, span);
            let declare = |name: Symbol, ty: TypeId, arena: &mut Body| {
                let local = arena.push_local(LocalDecl { name: Some(name), ty, mutable: false, span });
                arena.params.push(local);
                Param { name, local, ty, span }
            };
            let has_receiver = matches!(function.owner, FunctionOwner::ClassMethod { .. });
            let mut params = vec![declare(self_name, class_ty, &mut body)];
            params.extend(function.params.iter().skip(usize::from(has_receiver)).map(|param| declare(param.name, param.ty, &mut body)));
            let mut args = params.iter().map(|param| body.push_expr(HirExpr { kind: ExprKind::Local(param.local), ty: param.ty, span })).collect::<Vec<_>>();
            let receiver = args.remove(0);
            let kind = if has_receiver {
                ExprKind::Method { receiver, method: function.name, args, type_args: smelt_hir::TypeArguments::NOT_ASKED }
            } else {
                let callee = body.push_expr(HirExpr { kind: ExprKind::Item(called, smelt_hir::TypeArguments::NOT_ASKED), ty: self.item_expr_type(called), span });
                ExprKind::Call { callee, args }
            };
            let answer = body.push_expr(HirExpr { kind, ty: function.return_ty, span });
            let root = body.root;
            body.push_stmt_to_block(root, HirStmt::Return(Some(answer)));
            let body_id = self.ctx.krate.push_body(body);
            if let Some(Item::Function(method)) = usize::try_from(item.0).ok().and_then(|index| self.ctx.krate.items.get_mut(index)) {
                method.params = params;
                method.required_params = function.required_params;
                method.return_ty = function.return_ty;
                method.type_params = function.type_params;
                method.body = Some(body_id);
            }
        }
    }

    /// The call `receiver.method(args)`, where `receiver` is an instance and
    /// `method` takes none: by the class of the instance when that decides, and
    /// after the receiver is evaluated.
    fn call_through_instance(&mut self, call: ProtocolMethodCall, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let ProtocolMethodCall { receiver, method, args } = call;
        let receiver_ty = Self::expr_ty(body, receiver);
        let span = Self::expr_span(body, receiver);
        let asked = format!("{CLASS_CALL}{method}");
        if self.is_dispatched_call(receiver_ty, &method) && self.class_method_dispatch(receiver_ty, &asked).is_some() {
            return self.protocol_method_expr(ProtocolMethodCall { receiver, method: asked, args }, body);
        }
        // One that takes the instance evaluates it as its first argument.
        let takes_instance = self.class_method_dispatch(receiver_ty, &method).is_none_or(|found| !found.receiver_free);
        let does_nothing = takes_instance || body.exprs.get(usize::try_from(receiver.0).unwrap_or(usize::MAX)).is_none_or(|expr| matches!(expr.kind, ExprKind::Local(_) | ExprKind::GlobalGet { .. } | ExprKind::Item(..)));
        if does_nothing {
            return self.protocol_method_expr(ProtocolMethodCall { receiver, method, args }, body);
        }
        let block = body.push_block(span);
        let held = self.bind_temporary(receiver, span, body, block);
        let read = body.push_expr(HirExpr { kind: ExprKind::Local(held), ty: receiver_ty, span });
        let answer = self.protocol_method_expr(ProtocolMethodCall { receiver: read, method, args }, body)?;
        Self::block_result(Some(block), answer, body)
    }

    /// The static or class method `name` that `class` inherits, unless it needs
    /// a copy of its own (see [`ProgramClasses::copied_method`]).
    fn inherited_class_function(&self, class: Symbol, name: &str) -> Option<ItemId> {
        let class_name = self.ctx.krate.symbols.get(class)?;
        let (giver, function) = self.program_classes.written_function(class_name, name).filter(|(giver, _)| *giver != class_name)?;
        if !is_receiver_free(function) || uses_its_class(function) {
            return None;
        }
        self.class_static_methods.get(giver)?.get(name).copied()
    }

    /// Whether the class of an instance of static type `ty` decides which
    /// function a call of `name` runs.
    fn is_dispatched_call(&self, ty: TypeId, name: &str) -> bool {
        let Some(&Type::Class { name: class, .. }) = self.ctx.krate.types.get(ty) else {
            return false;
        };
        self.ctx.krate.symbols.get(class).is_some_and(|class_name| !self.program_classes.dispatched_givers(class_name, name).is_empty())
    }
}
