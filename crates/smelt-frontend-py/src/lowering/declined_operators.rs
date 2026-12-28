// `NotImplemented`: what a method answers for an operand it does not take.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// ```python
// def __add__(self, other: object) -> "Money":
//     if not isinstance(other, Money):
//         return NotImplemented
//     return Money(self.cents + other.cents)
// ```
//
// No checker has it in the type of the method. Here it is: the method answers an
// `Option<Money>`, and `NotImplemented` is its `None`. That is the absent value
// Python has no other use for (`Absence::Null`), so a method that answers
// `Money | None` keeps its `None` apart. What asks the method, an operator or a
// call, reads from the type that it may decline.
//
// `==` and `!=` are answered otherwise (`equality_methods.rs`).

/// The name of the type of `NotImplemented` in an annotation written here.
const NOT_IMPLEMENTED_TYPE: &str = "__smelt_NotImplementedType";

/// Finds where a function mentions `NotImplemented`, and the methods whose
/// answers it gives as its own.
#[derive(Default)]
struct DeclineFinder {
    /// Whether it does.
    is_named: bool,
    /// Whether it returns it.
    is_returned: bool,
    /// The methods, each with whether it is asked of `self` or `super()`.
    passed_on: Vec<(String, bool)>,
    /// The names of the locals that hold what such a method answered.
    answers: HashMap<String, (String, bool)>,
}

impl DeclineFinder {
    /// What `body` says.
    fn of(body: &[Stmt]) -> Self {
        let mut finder = Self::default();
        ruff_python_ast::visitor::Visitor::visit_body(&mut finder, body);
        finder
    }

    /// The method `value` is a call of, and whether of `self` or `super()`.
    fn asked_method(value: &Expr) -> Option<(String, bool)> {
        let Expr::Call(call) = value else {
            return None;
        };
        let Expr::Attribute(method) = call.func.as_ref() else {
            return None;
        };
        let is_own = match method.value.as_ref() {
            Expr::Name(receiver) => receiver.id.as_str() == "self",
            Expr::Call(inner) => matches!(inner.func.as_ref(), Expr::Name(name) if name.id.as_str() == "super"),
            _ => false,
        };
        Some((method.attr.to_string(), is_own))
    }
}

impl<'a> ruff_python_ast::visitor::Visitor<'a> for DeclineFinder {
    fn visit_expr(&mut self, expr: &'a Expr) {
        self.is_named |= is_not_implemented(expr);
        ruff_python_ast::visitor::walk_expr(self, expr);
    }

    fn visit_stmt(&mut self, stmt: &'a Stmt) {
        match stmt {
            // Another function or class.
            Stmt::FunctionDef(_) | Stmt::ClassDef(_) => return,
            Stmt::Assign(assign) => {
                if let ([Expr::Name(name)], Some(asked)) = (assign.targets.as_slice(), Self::asked_method(&assign.value)) {
                    self.answers.insert(name.id.to_string(), asked);
                }
            }
            Stmt::Return(returned) => {
                let mut given: Vec<&Expr> = returned.value.as_deref().into_iter().collect();
                while let Some(value) = given.pop() {
                    match value {
                        Expr::If(choice) => given.extend([choice.body.as_ref(), choice.orelse.as_ref()]),
                        Expr::Name(name) if self.answers.contains_key(name.id.as_str()) => self.passed_on.extend(self.answers.get(name.id.as_str()).cloned()),
                        other => {
                            self.is_returned |= is_not_implemented(other);
                            self.passed_on.extend(Self::asked_method(other));
                        }
                    }
                }
            }
            _ => {}
        }
        ruff_python_ast::visitor::walk_stmt(self, stmt);
    }
}

/// Finds the functions, and the statements outside one, that name
/// `NotImplemented` or answer it.
struct DeclinePlaces<'a> {
    /// The methods that may answer it, each with its class.
    methods: &'a std::collections::BTreeSet<(String, String)>,
    /// The classes around the statement.
    class: Vec<String>,
    /// Where they are.
    found: Vec<TextRange>,
}

impl<'a> ruff_python_ast::visitor::Visitor<'a> for DeclinePlaces<'_> {
    fn visit_stmt(&mut self, stmt: &'a Stmt) {
        match stmt {
            Stmt::ClassDef(class) => {
                self.class.push(class.name.to_string());
                self.visit_body(&class.body);
                self.class.pop();
            }
            Stmt::FunctionDef(function) => {
                let place = (self.class.join("."), function.name.to_string());
                if self.methods.contains(&place) || DeclineFinder::of(&function.body).is_named {
                    self.found.push(function.range);
                } else {
                    self.visit_body(&function.body);
                }
            }
            other if DeclineFinder::of(std::slice::from_ref(other)).is_named => self.found.push(other.range()),
            _ => {}
        }
    }
}

/// Whether `expr` is `NotImplemented`.
fn is_not_implemented(expr: &Expr) -> bool {
    matches!(expr, Expr::Name(name) if name.id.as_str() == "NotImplemented")
}

/// The type a method answers with where it does not decline, as `returns` says it.
fn answer_annotation(returns: &Expr) -> &Expr {
    match returns {
        Expr::BinOp(either) if matches!(either.right.as_ref(), Expr::Name(name) if name.id.as_str() == NOT_IMPLEMENTED_TYPE) => &either.left,
        whole => whole,
    }
}

/// Whether an operator or an order asks the method `name`.
fn is_operator_method(name: &str) -> bool {
    ARITHMETIC_METHODS.contains(&name) || ORDERS.iter().any(|order| order.own == name)
}

/// Gives each method that may decline the return type that says so.
struct DecliningMethods<'a> {
    /// The class and the name of each.
    methods: &'a std::collections::BTreeSet<(String, String)>,
}

impl DecliningMethods<'_> {
    /// Rewrite `function`, a method of `class`, when it is one.
    fn rewrite(&self, function: &mut StmtFunctionDef, class: &str) {
        let is_declining = self.methods.iter().any(|(owner, method)| owner == class && method == function.name.as_str());
        if is_declining && let Some(returned) = function.returns.take() {
            let range = returned.range();
            function.returns = Some(Box::new(Expr::BinOp(ruff_python_ast::ExprBinOp {
                node_index: ruff_python_ast::AtomicNodeIndex::NONE,
                range,
                left: returned,
                op: Operator::BitOr,
                right: Box::new(name_expr(NOT_IMPLEMENTED_TYPE, range)),
            })));
        }
    }

    /// Rewrite the methods of the class `class`, whose qualified name is `name`.
    fn rewrite_class(&self, class: &mut StmtClassDef, name: &str) {
        for stmt in &mut class.body {
            match stmt {
                Stmt::FunctionDef(function) => self.rewrite(function, name),
                Stmt::ClassDef(inner) => {
                    let inner_name = format!("{name}.{}", inner.name);
                    self.rewrite_class(inner, &inner_name);
                }
                _ => {}
            }
        }
    }
}

impl ProgramClasses {
    /// The methods that may answer `NotImplemented`, each with its class: one
    /// that returns it, or the answer of another that may, and those an instance
    /// of a related class has in its place.
    fn declining_methods(&self) -> std::collections::BTreeSet<(String, String)> {
        let mut found = std::collections::BTreeSet::<(String, String)>::new();
        let mut passing = Vec::new();
        for (class, sketch) in &self.sketches {
            for function in sketch.functions.iter().filter(|function| !matches!(function.name.as_str(), "__eq__" | "__ne__")) {
                let said = DeclineFinder::of(&function.body);
                let place = (class.clone(), function.name.to_string());
                if said.is_returned {
                    found.insert(place);
                } else if !said.passed_on.is_empty() {
                    passing.push((place, said.passed_on));
                }
            }
        }
        if found.is_empty() {
            return found;
        }
        loop {
            let mut added = Vec::new();
            for (class, method) in &found {
                added.extend(self.answering_beside(class, method).into_iter().map(|related| (related, method.clone())));
            }
            for ((class, method), asked) in &passing {
                let may_decline = asked.iter().any(|(other, is_own)| {
                    let related = |owner: &String| self.hierarchy().mro(class).contains(owner) || self.hierarchy().below(class).contains(owner);
                    found.iter().any(|(owner, name)| name == other && if *is_own { related(owner) } else { is_operator_method(other) })
                });
                if may_decline {
                    added.push((class.clone(), method.clone()));
                }
            }
            let known = found.len();
            found.extend(added);
            if found.len() == known {
                return found;
            }
        }
    }

    /// The classes whose `method` a call of the one of `class` may run, or that
    /// a protocol asks for both.
    fn answering_beside(&self, class: &str, method: &str) -> Vec<String> {
        let hierarchy = self.hierarchy();
        let writes = |name: &&String| self.sketches.get(*name).is_some_and(|sketch| sketch.has_function(method));
        let is_asked_by_protocol = self.sketches.iter().any(|(_, sketch)| sketch.bases.iter().any(|base| base == "Protocol") && sketch.has_function(method));
        if is_asked_by_protocol {
            return self.sketches.keys().filter(writes).cloned().collect();
        }
        let above = hierarchy.mro(class).iter();
        above.clone().chain(above.flat_map(|name| hierarchy.below(name))).filter(writes).cloned().collect()
    }

    /// Whether the `method` of an instance held at `class` may answer
    /// `NotImplemented`.
    fn may_decline(&self, class: &str, method: &str) -> bool {
        self.function_giver(class, method).is_some_and(|giver| self.declining.contains(&(giver.to_owned(), method.to_owned())))
    }

    /// Say in the methods this keeps that they may decline.
    fn mark_declining_methods(&mut self) {
        let methods = self.declining_methods();
        let declining = DecliningMethods { methods: &methods };
        for (class, sketch) in &mut self.sketches {
            for function in &mut sketch.functions {
                declining.rewrite(function, class);
            }
        }
        self.declining = methods;
    }
}

impl ModuleBuilder<'_> {
    /// `module` with the methods that may decline saying so. `None` when it has
    /// none.
    fn with_declining_methods(&mut self, module: &ModModule) -> Option<ModModule> {
        let alone = self.program_classes.sketches.is_empty().then(|| {
            let mut program = ProgramClasses::default();
            program.add(ClassAttributeStores::of(module));
            program.declining_methods()
        });
        let methods = alone.unwrap_or_else(|| self.program_classes.declining.clone());
        self.declining_names = methods.iter().map(|(_, method)| method.clone()).collect();
        if methods.is_empty() {
            return None;
        }
        let mut places = DeclinePlaces { methods: &methods, class: Vec::new(), found: Vec::new() };
        ruff_python_ast::visitor::Visitor::visit_body(&mut places, &module.body);
        self.reads_declined = places.found;
        let declining = DecliningMethods { methods: &methods };
        let mut said = module.clone();
        for stmt in &mut said.body {
            if let Stmt::ClassDef(class) = stmt {
                let name = class.name.to_string();
                declining.rewrite_class(class, &name);
            }
        }
        Some(said)
    }

    /// `value`, what the call `call` of the source answers. Where nothing asks
    /// whether that is `NotImplemented`, it is used as an answer, so it raises then.
    fn called_answer(&mut self, call: &ruff_python_ast::ExprCall, value: smelt_hir::ExprId, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        if self.asks_of_declining(call.range()) || !self.may_call_declining(&call.func) {
            return Ok(value);
        }
        let method = match call.func.as_ref() {
            Expr::Attribute(attribute) => attribute.attr.as_str(),
            _ => "the call",
        };
        self.answer_or_raise(value, &format!("{method} answered NotImplemented"), body)
    }

    /// Whether the code at `range` may hold a `NotImplemented` and ask about it.
    fn asks_of_declining(&self, range: TextRange) -> bool {
        self.reads_declined.iter().any(|place| place.contains_range(range))
    }

    /// Whether calling `callee` may run a method that answers `NotImplemented`. The
    /// type of the answer does not say it: a function written in TypeScript that
    /// answers `null` has the same one.
    fn may_call_declining(&self, callee: &Expr) -> bool {
        match callee {
            Expr::Attribute(method) => self.declining_names.contains(method.attr.as_str()),
            Expr::Name(name) if self.items.get(name.id.as_str()).is_some_and(|item| matches!(self.item_ref(*item), Item::Function(_))) => false,
            _ => !self.declining_names.is_empty(),
        }
    }

    /// `NotImplemented`.
    fn not_implemented(&mut self, span: Span, body: &mut Body) -> smelt_hir::ExprId {
        let ty = self.intern_type(Type::NULL);
        body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::None), ty, span })
    }

    /// The type of an answer of type `ty` that may be `NotImplemented` instead.
    fn declining_type(&mut self, ty: TypeId) -> TypeId {
        smelt_hir::type_normalize::optional_with(&mut self.ctx.krate.types, ty, smelt_hir::Absence::Null)
    }

    /// The type of an answer of type `ty` that is not `NotImplemented`, and
    /// whether it may be.
    fn declined_payload(&self, ty: TypeId) -> (TypeId, bool) {
        match self.ctx.krate.types.get(ty) {
            Some(&Type::Optional(inner, smelt_hir::Absence::Null)) => (inner, true),
            _ => (ty, false),
        }
    }

    /// The type of an answer that is of type `one` or `other`.
    fn either_answer(&mut self, one: TypeId, other: TypeId, span: Span) -> Result<TypeId, SmeltError> {
        let ((first, may_decline), (second, may_also)) = (self.declined_payload(one), self.declined_payload(other));
        let ty = self.either_type((first, second), span)?;
        Ok(if may_decline || may_also { self.declining_type(ty) } else { ty })
    }

    /// `told`, or `next` when that is `NotImplemented`.
    fn unless_declined(&mut self, told: smelt_hir::ExprId, next: Option<smelt_hir::ExprId>, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let ((payload, may_decline), span) = (self.declined_payload(Self::expr_ty(body, told)), Self::expr_span(body, told));
        let (Some(then_expr), true) = (next, may_decline) else {
            return Ok(told);
        };
        let ty = self.either_answer(payload, Self::expr_ty(body, then_expr), span)?;
        let block = body.push_block(span);
        let answer = self.bind_temporary(told, span, body, block);
        let cond = self.is_declined(answer, span, body);
        let else_expr = body.push_expr(HirExpr { kind: ExprKind::Local(answer), ty: payload, span });
        let chosen = body.push_expr(HirExpr { kind: ExprKind::Conditional { cond, then_expr, else_expr }, ty, span });
        Self::block_result(Some(block), chosen, body)
    }

    /// Whether `answer` holds `NotImplemented`.
    fn is_declined(&mut self, answer: smelt_hir::LocalId, span: Span, body: &mut Body) -> smelt_hir::ExprId {
        let (lhs, rhs, ty) = (Self::held_read(answer, span, body), self.not_implemented(span, body), self.intern_type(Type::Bool));
        body.push_expr(HirExpr { kind: ExprKind::BinOp { op: BinOp::Eq, lhs, rhs }, ty, span })
    }

    /// `told`, raising a `TypeError` for `NotImplemented`. `refusal` is the
    /// message, as an f-string.
    fn answer_or_raise(&mut self, told: smelt_hir::ExprId, refusal: &str, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let ((payload, may_decline), span) = (self.declined_payload(Self::expr_ty(body, told)), Self::expr_span(body, told));
        if !may_decline {
            return Ok(told);
        }
        let (block, raise) = (body.push_block(span), body.push_block(span));
        let answer = self.bind_temporary(told, span, body, block);
        let cond = self.is_declined(answer, span, body);
        self.inline_template(&format!("raise TypeError(f\"{refusal}\")\n"), &[], TextRange::new(span.start.into(), span.end.into()), body, raise)?;
        body.push_stmt_to_block(block, HirStmt::If { cond, then_block: raise, else_block: None });
        let given = body.push_expr(HirExpr { kind: ExprKind::Local(answer), ty: payload, span });
        Self::block_result(Some(block), given, body)
    }
}
