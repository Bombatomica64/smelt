// `type(x) is type(y)` and `type(x) is C`: whether a value is of exactly a
// class, not of one below it.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// `x` is of exactly `C` when it is an instance of `C` and of no class below it,
// and `x` and `y` are of one class when both are of exactly one of the classes
// the static type of either allows.

impl ModuleBuilder<'_> {
    /// Lower `c` when it compares the class of a value, spelled `type(x)` or
    /// `x.__class__`, to that of another or to a class it names.
    fn exact_class_comparison(&mut self, c: &ruff_python_ast::ExprCompare, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let ([op @ (CmpOp::Is | CmpOp::Eq | CmpOp::IsNot | CmpOp::NotEq)], [right]) = (c.ops.as_ref(), c.comparators()) else {
            return Ok(None);
        };
        let left = c.first_operand();
        let span = self.span(c.range);
        let block = body.push_block(span);
        let answer = match (self.class_subject(left), self.class_subject(right)) {
            (None, None) => return Ok(None),
            (Some(one), Some(other)) => {
                let (first, second) = (self.expression(one, body)?, self.expression(other, body)?);
                if let Some(answer) = self.exception_classes_compared([Ok(first), Ok(second)], span, body) {
                    answer
                } else {
                    let [left_local, right_local] = [first, second].map(|value| self.bind_temporary(value, span, body, block));
                    self.is_one_class(left_local, right_local, span, body)?
                }
            }
            (Some(subject), None) | (None, Some(subject)) => {
                let named = if self.class_subject(left).is_some() { right } else { left };
                if let Some(class) = expr_simple_name(named).filter(|name| self.exception_class_chain(name).is_some()) {
                    let value = self.expression(subject, body)?;
                    let Some(answer) = self.exception_classes_compared([Ok(value), Err(class)], span, body) else {
                        return Err(SmeltError::unsupported(span, format!("comparing the class of a value to `{class}` is supported where the value is an exception")));
                    };
                    return Ok(Some(self.told(*op, answer, span, body)));
                }
                let targets = self.instance_targets(named, span)?;
                let [target] = targets.as_slice() else {
                    return Ok(None);
                };
                let value = self.expression(subject, body)?;
                let local = self.bind_temporary(value, span, body, block);
                self.is_exactly(local, *target, span, body)?
            }
        };
        let told = self.told(*op, answer, span, body);
        Self::block_result(Some(block), told, body).map(Some)
    }

    /// What `op` answers of two classes that `are_one`.
    fn told(&mut self, op: CmpOp, are_one: smelt_hir::ExprId, span: Span, body: &mut Body) -> smelt_hir::ExprId {
        if !matches!(op, CmpOp::IsNot | CmpOp::NotEq) {
            return are_one;
        }
        let ty = self.intern_type(Type::Bool);
        body.push_expr(HirExpr { kind: ExprKind::UnaryOp { op: UnaryOp::Not, operand: are_one }, ty, span })
    }

    /// What `type(x) is C` proves where it holds: what `isinstance(x, C)` does.
    /// `C` is the class of the other value in `type(x) is type(y)`.
    fn class_comparison_facts(&mut self, c: &ruff_python_ast::ExprCompare, body: &Body) -> Option<NarrowingFacts> {
        let ([op], [right]) = (c.ops.as_ref(), c.comparators()) else {
            return None;
        };
        let left = c.first_operand();
        let mut proven = Vec::new();
        for (tested, other) in [(left, right), (right, left)] {
            let Some(name) = self.class_subject(tested).and_then(expr_simple_name) else {
                continue;
            };
            let class = match self.class_subject(other) {
                Some(value) => self.scope.locals.get(expr_simple_name(value)?).map(|local| Self::local_ty(body, *local)).and_then(|ty| self.compared_class(ty)).and_then(|class| self.ctx.krate.symbols.get(class)).map(str::to_owned),
                None => expr_simple_name(other).map(str::to_owned),
            };
            let Some(Expr::Call(test)) = class.and_then(|spelled| synthesized_expression(&format!("isinstance({name}, {spelled})"), c.range)) else {
                continue;
            };
            proven.extend(self.isinstance_facts(&test, body).unwrap_or_default().then_facts);
        }
        match op {
            CmpOp::Is | CmpOp::Eq => Some(NarrowingFacts { then_facts: proven, else_facts: Vec::new() }),
            CmpOp::IsNot | CmpOp::NotEq => Some(NarrowingFacts { then_facts: Vec::new(), else_facts: proven }),
            _ => None,
        }
    }

    /// The `x` of `type(x)` or `x.__class__`.
    fn class_subject<'e>(&self, expr: &'e Expr) -> Option<&'e Expr> {
        match expr {
            Expr::Call(call) if expr_simple_name(&call.func) == Some("type") && !self.program_binds_name("type") && call.arguments.keywords.is_empty() => {
                let [subject] = call.arguments.args.as_ref() else {
                    return None;
                };
                Some(subject)
            }
            Expr::Attribute(attribute) if attribute.attr.as_str() == "__class__" => Some(&attribute.value),
            _ => None,
        }
    }

    /// Whether the values of `one` and `other` are of one class.
    fn is_one_class(&mut self, one: smelt_hir::LocalId, other: smelt_hir::LocalId, span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let candidates = [one, other].map(|local| self.classes_of(Self::local_ty(body, local)));
        let ty = self.intern_type(Type::Bool);
        let classes = match candidates {
            [Some(left), Some(right)] => left.into_iter().filter(|class| right.contains(class)).collect(),
            [Some(classes), None] | [None, Some(classes)] => classes,
            [None, None] => return Err(SmeltError::unsupported(span, "comparing the classes of two values is supported where one is an instance of a class")),
        };
        let mut answer: Option<smelt_hir::ExprId> = None;
        for class in classes {
            let left = self.is_exactly(one, class, span, body)?;
            let right = self.is_exactly(other, class, span, body)?;
            let both = self.short_circuit(BinOp::And, left, right, span, body);
            answer = Some(answer.map_or(both, |previous| self.short_circuit(BinOp::Or, previous, both, span, body)));
        }
        Ok(answer.unwrap_or_else(|| body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::Bool(false)), ty, span })))
    }

    /// The classes an instance held at type `ty` may be of; `None` when that is
    /// not a class of the program.
    fn classes_of(&mut self, ty: TypeId) -> Option<Vec<PyInstanceTarget>> {
        let Some(&Type::Class { name, .. }) = self.ctx.krate.types.get(ty) else {
            return None;
        };
        self.class_item_named(name)?;
        let source = self.ctx.krate.symbols.get(name)?.to_owned();
        let program = std::rc::Rc::clone(&self.program_classes);
        let below = program.hierarchy().below(&source).iter().map(|class| PyInstanceTarget::Class(self.intern_name(class)));
        Some(std::iter::once(PyInstanceTarget::Class(name)).chain(below).collect())
    }

    /// Whether the value of `local` is of exactly the class `target`.
    fn is_exactly(&mut self, local: smelt_hir::LocalId, target: PyInstanceTarget, span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let below: Vec<PyInstanceTarget> = match target {
            PyInstanceTarget::Class(class) => {
                let name = self.ctx.krate.symbols.get(class).unwrap_or_default().to_owned();
                let program = std::rc::Rc::clone(&self.program_classes);
                program.hierarchy().below(&name).iter().map(|found| PyInstanceTarget::Class(self.intern_name(found))).collect()
            }
            PyInstanceTarget::Int => vec![PyInstanceTarget::Bool],
            _ => Vec::new(),
        };
        let is_instance = self.is_instance_of_any(local, &[target], span, body)?;
        if below.is_empty() {
            return Ok(is_instance);
        }
        let is_below = self.is_instance_of_any(local, &below, span, body)?;
        let ty = self.intern_type(Type::Bool);
        let is_not_below = body.push_expr(HirExpr { kind: ExprKind::UnaryOp { op: UnaryOp::Not, operand: is_below }, ty, span });
        Ok(self.short_circuit(BinOp::And, is_instance, is_not_below, span, body))
    }

    /// `isinstance` of the value of `local` and `targets`.
    fn is_instance_of_any(&mut self, local: smelt_hir::LocalId, targets: &[PyInstanceTarget], span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let value_ty = Self::local_ty(body, local);
        let ty = self.intern_type(Type::Bool);
        let value = body.push_expr(HirExpr { kind: ExprKind::Local(local), ty: value_ty, span });
        let constant = match self.instance_test(value, targets, span, body)? {
            InstanceTest::Dynamic(test) => return Ok(test),
            InstanceTest::Always => true,
            InstanceTest::Never => false,
        };
        Ok(body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::Bool(constant)), ty, span }))
    }
}
