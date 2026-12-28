// Which operand of `a < b` or `a != b` Python asks first.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// Python asks the left one, unless the class of the right one is below that of
// the left one: then the right one's reflected method runs (`b.__gt__(a)` for
// `a < b`), inherited or not. Both are the classes the operands are of when the
// program runs, which `a: Dog` and `b: Dog` do not say where `Dog` has
// subclasses. The topmost class for which this matters gets a method that
// chooses, as a Rust port would write it once:
//
// ```python
// def __smelt_lt(self, other: Dog) -> bool:
//     return other.__gt__(self) if <other is of a class below that of self> else self.__lt__(other)
// ```
//
// Comparisons of its instances, and of a type parameter one stands for, call it.
// So they do where the method may answer `NotImplemented`: the one that chooses
// asks the next, or raises.

/// An order: its method, the one it is reflected to, and the one that chooses
/// between them.
struct OrderMethods {
    /// `__lt__` for `a < b`.
    own: &'static str,
    /// `__gt__` for `a < b`.
    reflected: &'static str,
    /// The method the topmost class gets.
    chosen: &'static str,
    /// The operator.
    text: &'static str,
}

/// The four orders.
const ORDERS: [OrderMethods; 4] = [
    OrderMethods { own: "__lt__", reflected: "__gt__", chosen: "__smelt_lt", text: "<" },
    OrderMethods { own: "__le__", reflected: "__ge__", chosen: "__smelt_le", text: "<=" },
    OrderMethods { own: "__gt__", reflected: "__lt__", chosen: "__smelt_gt", text: ">" },
    OrderMethods { own: "__ge__", reflected: "__le__", chosen: "__smelt_ge", text: ">=" },
];

/// Instances of exactly one class, and those of the classes below it that are
/// asked first when compared to one.
struct AskedFirst {
    /// The class of the left operand.
    left: String,
    /// The classes of the right one.
    right: Vec<String>,
}

/// The operands of a comparison, evaluated.
#[derive(Clone, Copy)]
struct HeldPair {
    /// The left one.
    left: smelt_hir::LocalId,
    /// The right one.
    right: smelt_hir::LocalId,
    /// Where they are compared.
    span: Span,
}

impl ProgramClasses {
    /// When Python asks the right one of two operands held at `left` and at
    /// `right` first, by its `method`.
    fn right_asked_first(&self, left: &str, right: &str, method: &str) -> Vec<AskedFirst> {
        let hierarchy = self.hierarchy();
        let held_at = |class: &str| std::iter::once(class.to_owned()).chain(hierarchy.below(class).iter().cloned()).collect::<Vec<_>>();
        let answering: Vec<String> = held_at(right).into_iter().filter(|class| self.function_giver(class, method).is_some()).collect();
        let below = |class: String| {
            let lower: Vec<String> = answering.iter().filter(|found| hierarchy.below(&class).contains(found)).cloned().collect();
            (!lower.is_empty()).then_some(AskedFirst { left: class, right: lower })
        };
        held_at(left).into_iter().filter_map(below).collect()
    }

    /// The topmost of the classes an instance held at `class` is of whose
    /// `order` a method chooses.
    fn choosing_class(&self, class: &str, order: &OrderMethods) -> Option<&str> {
        self.hierarchy().mro(class).iter().rev().map(String::as_str).find(|above| self.chooses(above, order))
    }

    /// Whether two instances of `class` need more than one method asked: their
    /// classes say which is first, or that may decline. Each takes the other
    /// operand and answers a `bool`.
    fn chooses(&self, class: &str, order: &OrderMethods) -> bool {
        let Some((_, own)) = self.written_function(class, order.own) else {
            return false;
        };
        let above: Vec<&str> = self.hierarchy().mro(class).iter().map(|name| bare_class_name(name)).collect();
        let takes_one = |function: &StmtFunctionDef| {
            let takes = function.parameters.args.last().and_then(|other| other.parameter.annotation.as_deref()).is_some_and(|annotation| {
                let written = match annotation {
                    Expr::StringLiteral(text) => Some(text.value.to_str()),
                    named => last_name(named),
                };
                written.is_some_and(|name| matches!(name, "object" | "Any") || above.contains(&name))
            });
            let answers = function.returns.as_deref().map(answer_annotation).and_then(last_name) == Some("bool");
            takes && answers && function.decorator_list.is_empty() && function.parameters.iter().count() == 2
        };
        let asked = self.right_asked_first(class, class, order.reflected);
        (!asked.is_empty() || self.may_decline(class, order.own)) && takes_one(own) && asked.iter().flat_map(|pair| &pair.right).all(|lower| self.written_function(lower, order.reflected).is_some_and(|(_, function)| takes_one(function)))
    }
}

impl ModuleBuilder<'_> {
    /// `class` with the methods that choose which operand an order asks, or
    /// `None` when it needs none.
    fn with_order_methods(&mut self, class: &StmtClassDef, class_name: &str, class_ty: TypeId) -> Result<Option<StmtClassDef>, SmeltError> {
        let program = std::rc::Rc::clone(&self.program_classes);
        if !self.class_params_of(class_ty).is_empty() {
            return Ok(None);
        }
        let operand = format!("__smelt_ordered_{}", class_name.replace('.', "_"));
        let mut extended: Option<StmtClassDef> = None;
        for order in ORDERS.iter().filter(|order| program.choosing_class(class_name, order) == Some(class_name)) {
            let source = format!("def {}(self, other: {operand}) -> bool:\n    return self {} other\n", order.chosen, order.text);
            let Stmt::FunctionDef(mut method) = self.synthesized_stmt(&source, class.name.range)? else {
                continue;
            };
            let target = extended.get_or_insert_with(|| class.clone());
            method.range = TextRange::empty(class.name.range.end());
            target.body.push(Stmt::FunctionDef(method));
        }
        if extended.is_some() {
            self.type_aliases.insert(operand, TypeAliasDef { params: Vec::new(), ty: class_ty });
        }
        Ok(extended)
    }

    /// `left < right`, or another order, where a class of the program says how:
    /// by `left.__lt__(right)` or `right.__gt__(left)`, whichever Python asks.
    /// `None` when neither is written.
    fn order_by_method(&mut self, op: CmpOp, (left, right): AskedPair, span: Span, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Some(order) = ORDERS.iter().find(|order| order.text == op.as_str()) else {
            return Ok(None);
        };
        let (left_ty, right_ty) = (Self::expr_ty(body, left), Self::expr_ty(body, right));
        let (left_class, right_class) = (self.class_source_name(left_ty), self.class_source_name(right_ty));
        let program = std::rc::Rc::clone(&self.program_classes);
        let is_written = |class: &Option<String>, method: &str| class.as_deref().is_some_and(|name| program.function_giver(name, method).is_some());
        if let Some(choosing) = left_class.as_deref().and_then(|above| program.choosing_class(above, order))
            && right_class.as_deref().is_some_and(|below| choosing == below || program.hierarchy().below(choosing).iter().any(|class| class == below))
            && self.class_method_dispatch(left_ty, order.chosen).is_some()
            && self.lowering_body.as_deref().is_none_or(|lowered| lowered.split_once(METHOD_OF).is_none_or(|(method, _)| method != order.chosen))
        {
            return self.protocol_method_expr(ProtocolMethodCall { receiver: left, method: order.chosen.to_owned(), args: vec![right] }, body).map(Some);
        }
        let asked = [(&left_class, order.own), (&right_class, order.reflected)];
        if asked.into_iter().any(|(class, method)| class.as_deref().is_some_and(|name| program.may_decline(name, method))) {
            // A value of no static type is asked when the program runs.
            if [left_ty, right_ty].into_iter().any(|ty| self.is_python_value(ty)) {
                return Ok(None);
            }
            let is_union = |ty: TypeId| matches!(self.ctx.krate.types.get(ty), Some(Type::Union(_)));
            if is_union(left_ty) || is_union(right_ty) {
                return self.union_binary_dispatch(left, right, span, body, |this, one, other, inner| this.compare_pair(op, one, other, span, inner)).map(Some);
            }
            let methods = AskedMethods { own: order.own, reflected: order.reflected, updating: None, kind: AskedKind::Order };
            let block = body.push_block(span);
            let [first, second] = [(left, left_class), (right, right_class)].map(|(value, class)| self.held_operand(value, class, block, body));
            let Some(told) = self.asked_in_order((&first, &second), methods, body)? else {
                return Ok(None);
            };
            let refusal = format!("'{}' not supported between instances of {} and {}", order.text, self.shown_class(&first, body), self.shown_class(&second, body));
            let given = self.answer_or_raise(told, &refusal, body)?;
            return Self::block_result(Some(block), given, body).map(Some);
        }
        if !is_written(&left_class, order.own) {
            if !is_written(&right_class, order.reflected) {
                return Ok(None);
            }
            let block = body.push_block(span);
            let [first, second] = [left, right].map(|value| self.bind_temporary(value, span, body, block));
            let [operand, receiver] = [first, second].map(|local| Self::held_read(local, span, body));
            let answer = self.protocol_method_expr(ProtocolMethodCall { receiver, method: order.reflected.to_owned(), args: vec![operand] }, body)?;
            return Self::block_result(Some(block), answer, body).map(Some);
        }
        let (Some(above), Some(below)) = (&left_class, &right_class) else {
            return self.protocol_method_expr(ProtocolMethodCall { receiver: left, method: order.own.to_owned(), args: vec![right] }, body).map(Some);
        };
        if program.right_asked_first(above, below, order.reflected).is_empty() {
            return self.protocol_method_expr(ProtocolMethodCall { receiver: left, method: order.own.to_owned(), args: vec![right] }, body).map(Some);
        }
        let block = body.push_block(span);
        let [first, second] = [left, right].map(|value| self.bind_temporary(value, span, body, block));
        let pair = HeldPair { left: first, right: second, span };
        let [receiver, operand] = [first, second].map(|local| Self::held_read(local, span, body));
        let answer = self.protocol_method_expr(ProtocolMethodCall { receiver, method: order.own.to_owned(), args: vec![operand] }, body)?;
        let chosen = self.unless_right_is_asked(order.reflected, pair, answer, body)?;
        Self::block_result(Some(block), chosen, body).map(Some)
    }

    /// `answer`, what the left one of `pair` says, unless Python asks the right
    /// one first: then what that says by `method`.
    fn unless_right_is_asked(&mut self, method: &str, pair: HeldPair, answer: smelt_hir::ExprId, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let HeldPair { left, right, span } = pair;
        let below = self.class_source_name(Self::local_ty(body, right));
        let mut chosen = answer;
        for (asking, cond) in self.right_is_asked(method, pair, body)? {
            let receiver = if Some(&asking) == below.as_ref() {
                Self::held_read(right, span, body)
            } else {
                self.read_at_class(right, &asking, span, body)
            };
            let operand = Self::held_read(left, span, body);
            let told = if method == "__ne__" {
                self.ask_other((method, receiver, operand), span, body)?
            } else {
                Some(self.protocol_method_expr(ProtocolMethodCall { receiver, method: method.to_owned(), args: vec![operand] }, body)?)
            };
            if let Some(then_expr) = told {
                let ty = self.either_type((Self::expr_ty(body, then_expr), Self::expr_ty(body, chosen)), span)?;
                chosen = body.push_expr(HirExpr { kind: ExprKind::Conditional { cond, then_expr, else_expr: chosen }, ty, span });
            }
        }
        Ok(chosen)
    }

    /// The instance in `local`, known to be of `class`, read as one.
    fn read_at_class(&mut self, local: smelt_hir::LocalId, class: &str, span: Span, body: &mut Body) -> smelt_hir::ExprId {
        let name = self.intern_name(class);
        let narrowed = self.leaf_type(Self::local_ty(body, local), name, span);
        self.narrowed_local_read(local, narrowed, span, body)
    }

    /// When Python asks the right one of `pair` first, by its `method`: the class
    /// it is asked at, and whether both are of the classes for that.
    fn right_is_asked(&mut self, method: &str, pair: HeldPair, body: &mut Body) -> Result<Vec<(String, smelt_hir::ExprId)>, SmeltError> {
        let HeldPair { left, right, span } = pair;
        let (left_ty, right_ty) = (Self::local_ty(body, left), Self::local_ty(body, right));
        let (Some(above), Some(below)) = (self.class_source_name(left_ty), self.class_source_name(right_ty)) else {
            return Ok(Vec::new());
        };
        let program = std::rc::Rc::clone(&self.program_classes);
        let mut asked = program.right_asked_first(&above, &below, method);
        if ARITHMETIC_METHODS.contains(&method) {
            // An operator asks it only for a method of its own.
            for case in &mut asked {
                let given = program.function_giver(&case.left, method);
                case.right.retain(|class| program.function_giver(class, method) != given);
            }
        }
        let mut found = Vec::new();
        // The type `right` is asked at is one that has the method.
        for asking in program.topmost_with(&below, method) {
            let mut is_asked: Option<smelt_hir::ExprId> = None;
            for case in &asked {
                let classes = program.topmost(case.right.iter().filter(|class| **class == asking || program.hierarchy().below(&asking).contains(class)));
                if classes.is_empty() {
                    continue;
                }
                let is_left = self.is_of_class(left, &case.left, span, body)?;
                let both = if classes.contains(&below) {
                    is_left
                } else {
                    let targets: Vec<PyInstanceTarget> = classes.iter().map(|class| PyInstanceTarget::Class(self.intern_name(class))).collect();
                    let is_below = self.is_instance_of_any(right, &targets, span, body)?;
                    self.short_circuit(BinOp::And, is_below, is_left, span, body)
                };
                is_asked = Some(is_asked.map_or(both, |previous| self.short_circuit(BinOp::Or, previous, both, span, body)));
            }
            found.extend(is_asked.map(|cond| (asking, cond)));
        }
        Ok(found)
    }

    /// Whether the instance in `local` is of exactly `class`, its static type or
    /// one below it.
    fn is_of_class(&mut self, local: smelt_hir::LocalId, class: &str, span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let target = PyInstanceTarget::Class(self.intern_name(class));
        if self.class_source_name(Self::local_ty(body, local)).as_deref() != Some(class) {
            return self.is_exactly(local, target, span, body);
        }
        let program = std::rc::Rc::clone(&self.program_classes);
        let below: Vec<PyInstanceTarget> = program.topmost(program.hierarchy().below(class).iter()).iter().map(|lower| PyInstanceTarget::Class(self.intern_name(lower))).collect();
        let operand = self.is_instance_of_any(local, &below, span, body)?;
        let ty = self.intern_type(Type::Bool);
        Ok(body.push_expr(HirExpr { kind: ExprKind::UnaryOp { op: UnaryOp::Not, operand }, ty, span }))
    }

    /// A read of `local` at its own type.
    fn held_read(local: smelt_hir::LocalId, span: Span, body: &mut Body) -> smelt_hir::ExprId {
        let ty = Self::local_ty(body, local);
        body.push_expr(HirExpr { kind: ExprKind::Local(local), ty, span })
    }

    /// The name the source gives the class of `ty`.
    fn class_source_name(&self, ty: TypeId) -> Option<String> {
        match self.ctx.krate.types.get(ty) {
            Some(Type::Class { name, .. }) => self.ctx.krate.symbols.source(*name).map(str::to_owned),
            _ => None,
        }
    }
}

impl ProgramClasses {
    /// Those of `classes` that are below no other one.
    fn topmost<'c>(&self, classes: impl Iterator<Item = &'c String>) -> Vec<String> {
        let all: Vec<&String> = classes.collect();
        all.iter().filter(|class| !all.iter().any(|other| self.hierarchy().below(other).contains(class))).map(|class| (*class).clone()).collect()
    }

    /// The topmost of `class` and the classes below it that have `method`.
    fn topmost_with(&self, class: &str, method: &str) -> Vec<String> {
        if self.function_giver(class, method).is_some() {
            return vec![class.to_owned()];
        }
        self.topmost(self.hierarchy().below(class).iter().filter(|lower| self.function_giver(lower, method).is_some()))
    }
}
