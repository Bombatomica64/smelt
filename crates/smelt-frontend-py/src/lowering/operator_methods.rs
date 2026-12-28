// `a + b`, `a -= b` and the other operators of two operands where the program
// writes a class that answers them.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// Each is the calls Python makes, in its order (`binary_op1` in CPython):
//
// - `a.__isub__(b)`, for `a -= b` alone;
// - `b.__rsub__(a)` first when the class of `b` is below that of `a` and has
//   another `__rsub__` (`operand_order.rs`);
// - `a.__sub__(b)`;
// - `b.__rsub__(a)`, unless both are of one class;
// - `TypeError`.
//
// The next one is asked only where the one before may answer `NotImplemented`,
// which its type says (`declined_operators.rs`). So `a + b` of a class whose
// `__add__` always answers is `a.__add__(b)`. Each call is lowered as one the
// program could have written, so overloads, defaults, type parameters and wider
// parameters need nothing here.

/// An operator as it is written: with its operands, or as an assignment.
#[derive(Clone, Copy)]
struct AskedOperator {
    /// The operator.
    op: PythonArithmetic,
    /// Whether it is `a -= b`.
    in_place: bool,
}

/// What Python asks two operands.
#[derive(Clone, Copy)]
struct AskedMethods {
    /// The method of the left one, `__sub__`.
    own: &'static str,
    /// The method of the right one, `__rsub__`.
    reflected: &'static str,
    /// The method of the left one that changes it, `__isub__`.
    updating: Option<&'static str>,
    /// For what.
    kind: AskedKind,
}

/// For what two operands are asked.
#[derive(Clone, Copy, PartialEq, Eq)]
enum AskedKind {
    /// An arithmetic operator.
    Operator,
    /// `text % value`, which formats the value whatever its class.
    Text,
    /// An order.
    Order,
}

/// An operand held in a local, which a synthesized call names.
struct HeldOperand {
    /// The local.
    local: smelt_hir::LocalId,
    /// A read of it.
    read: Expr,
    /// The class it is held at.
    class: Option<String>,
}

impl ModuleBuilder<'_> {
    /// `lhs <op> rhs` or `lhs <op>= rhs`, where a method of the program answers
    /// it. `None` for any other operands.
    fn operator_by_method(&mut self, asked: AskedOperator, (lhs, rhs): AskedPair, span: Span, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Some(arithmetic) = asked.op.as_method() else {
            return Ok(None);
        };
        // A value of no static type is asked when the program runs.
        if [lhs, rhs].into_iter().any(|side| self.is_python_value(Self::expr_ty(body, side))) {
            return Ok(None);
        }
        let [own, reflected, updating] = arithmetic.methods();
        let [left_class, right_class] = [lhs, rhs].map(|side| self.class_source_name(Self::expr_ty(body, side)));
        let program = std::rc::Rc::clone(&self.program_classes);
        let has = |class: &Option<String>, method: &str| class.as_deref().is_some_and(|name| program.function_giver(name, method).is_some());
        // `text % value` formats the value, whatever its class.
        let is_text = matches!(self.ctx.krate.types.get(Self::expr_ty(body, lhs)), Some(Type::PyStr)) && arithmetic == smelt_hir::PyArithmeticOp::Mod;
        let is_updated = asked.in_place && has(&left_class, updating);
        let is_reflected = has(&right_class, reflected) && !is_text;
        let asked_first = if is_updated { updating } else { own };
        // Each member of a union is asked for itself (`union_binary_dispatch`).
        let types = &self.ctx.krate.types;
        if matches!(types.get(Self::expr_ty(body, lhs)), Some(Type::Union(_))) {
            return Ok(None);
        }
        if let Some(Type::Union(members)) = types.get(Self::expr_ty(body, rhs)).cloned() {
            let receiver = Self::expr_ty(body, lhs);
            let is_one_question = members.iter().all(|member| {
                !has(&self.class_source_name(*member), reflected) && self.takes_operand(receiver, asked_first, *member)
            });
            if !is_one_question {
                return Ok(None);
            }
        }
        if !is_updated && !is_reflected && !has(&left_class, own) {
            return Ok(None);
        }
        let block = body.push_block(span);
        let left = self.held_operand(lhs, left_class, block, body);
        let right = self.held_operand(rhs, right_class, block, body);
        let methods = AskedMethods { own, reflected, updating: is_updated.then_some(updating), kind: if is_text { AskedKind::Text } else { AskedKind::Operator } };
        let Some(told) = self.asked_in_order((&left, &right), methods, body)? else {
            return Ok(None);
        };
        let refusal = self.operator_refusal(asked, (&left, &right), body);
        let given = self.answer_or_raise(told, &refusal, body)?;
        Self::block_result(Some(block), given, body).map(Some)
    }

    /// What the operands `left` and `right` answer, each asked in Python's order:
    /// the next one where the one before may decline.
    fn asked_in_order(&mut self, (left, right): (&HeldOperand, &HeldOperand), methods: AskedMethods, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let program = std::rc::Rc::clone(&self.program_classes);
        let has = |operand: &HeldOperand, method: &str| operand.class.as_deref().is_some_and(|name| program.function_giver(name, method).is_some());
        let is_reflected = has(right, methods.reflected) && methods.kind != AskedKind::Text;
        let mut answer = if is_reflected { self.reflected_answer(left, right, methods, body)? } else { None };
        if has(left, methods.own) {
            let first = self.asked_operand(left, methods.own, right, body)?;
            answer = Some(self.unless_declined(first, answer, body)?);
        }
        if methods.kind != AskedKind::Text {
            answer = self.right_answer_first((left, methods.own), (right, methods.reflected), answer, body)?;
        }
        if let Some(updating) = methods.updating {
            let first = self.asked_operand(left, updating, right, body)?;
            answer = Some(self.unless_declined(first, answer, body)?);
        }
        Ok(answer)
    }

    /// `-x`, `+x` or `~x` where a method of the class of `x` answers it.
    fn unary_by_method(&mut self, op: RuffUnaryOp, operand: smelt_hir::ExprId, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let method = match op {
            RuffUnaryOp::USub => "__neg__",
            RuffUnaryOp::UAdd => "__pos__",
            RuffUnaryOp::Invert => "__invert__",
            RuffUnaryOp::Not => return Ok(None),
        };
        if self.class_method_dispatch(Self::expr_ty(body, operand), method).is_none() {
            return Ok(None);
        }
        self.protocol_method_expr(ProtocolMethodCall { receiver: operand, method: method.to_owned(), args: Vec::new() }, body).map(Some)
    }

    /// `lhs <op>= rhs` where nothing changes `lhs` in place but a method of it:
    /// the value `lhs` is bound to afterwards.
    fn updated_value(&mut self, op: PythonArithmetic, (lhs, rhs): AskedPair, span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        if let Some(answer) = self.operator_by_method(AskedOperator { op, in_place: true }, (lhs, rhs), span, body)? {
            return Ok(answer);
        }
        let updates = |ty: TypeId| {
            self.class_source_name(ty).zip(op.as_method()).is_some_and(|(class, arithmetic)| self.program_classes.function_giver(&class, arithmetic.methods()[2]).is_some())
        };
        let [left, right] = [lhs, rhs].map(|side| match self.ctx.krate.types.get(Self::expr_ty(body, side)) {
            Some(Type::Union(members)) => (members.as_slice(), true),
            _ => (&[][..], false),
        });
        let is_updated_member = left.0.iter().any(|member| updates(*member)) || right.1 && updates(Self::expr_ty(body, lhs));
        if is_updated_member {
            return self.union_binary_dispatch(lhs, rhs, span, body, |this, left, right, inner| this.updated_value(op, (left, right), span, inner));
        }
        self.python_arithmetic(op, lhs, rhs, span, body)
    }

    /// `sum(items, start)` of values that are no numbers: `start + item`, for one
    /// item after the other. `None` for numbers.
    ///
    /// The total is of the type of the start, of the first addition and of the
    /// next one: `sum([Money(1)])` is an `int` where there are no items.
    fn added_up(&mut self, items: smelt_hir::ExprId, start: Option<&Expr>, range: TextRange, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Some(item_ty) = self.list_element_type(Self::expr_ty(body, items)) else {
            return Ok(None);
        };
        if !self.is_added_by_operator(item_ty) {
            return Ok(None);
        }
        let span = self.span(range);
        let block = body.push_block(span);
        let held = self.bind_temporary(items, span, body, block);
        let first = if let Some(given) = start {
            self.expression_with_hint(given, body, Some(item_ty))?
        } else {
            let int = self.intern_type(Type::PyInt);
            body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::Int(0)), ty: int, span })
        };
        let item = body.push_local(self.synthetic_local("__smelt_item", item_ty, false, span));
        let mut ty = Self::expr_ty(body, first);
        for _ in 0_u8..4 {
            let step = body.push_block(span);
            let total = body.push_local(self.synthetic_local("__smelt_total", ty, true, span));
            let (left, right) = (Self::held_read(total, span, body), Self::held_read(item, span, body));
            let sum = self.python_arithmetic(PythonArithmetic::Plain(BinOp::Add), left, right, span, body)?;
            let either = self.either_type((ty, Self::expr_ty(body, sum)), span)?;
            if either != ty {
                ty = either;
                continue;
            }
            let (Some(begin), Some(value)) = (self.read_at_type(first, ty, body)?, self.read_at_type(sum, ty, body)?) else {
                break;
            };
            let total_pat = body.push_pattern(HirPattern::Binding(total));
            body.push_stmt_to_block(block, HirStmt::Let { pat: total_pat, ty, value: Some(begin) });
            let target = Self::held_read(total, span, body);
            body.push_stmt_to_block(step, HirStmt::Assign { target, value });
            let (iter, pat) = (Self::held_read(held, span, body), body.push_pattern(HirPattern::Binding(item)));
            body.push_stmt_to_block(block, HirStmt::For { pat, iter, body: step, walk: smelt_hir::ListWalk::Iterator });
            let answer = Self::held_read(total, span, body);
            return Self::block_result(Some(block), answer, body).map(Some);
        }
        Err(SmeltError::unsupported(span, "the total of this sum() has no one type"))
    }

    /// Whether `+` of a value of type `ty` is a list's or a method's.
    fn is_added_by_operator(&self, ty: TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::List(_)) => true,
            Some(Type::Union(members)) => members.iter().any(|member| self.is_added_by_operator(*member)),
            Some(Type::Class { .. }) => self.class_source_name(ty).is_some_and(|class| ["__add__", "__radd__"].iter().any(|method| self.program_classes.function_giver(&class, method).is_some())),
            _ => false,
        }
    }

    /// `value`, an operand of class `class`, held in a local of `block`.
    fn held_operand(&mut self, value: smelt_hir::ExprId, class: Option<String>, block: smelt_hir::BlockId, body: &mut Body) -> HeldOperand {
        let span = Self::expr_span(body, value);
        let local = self.bind_temporary(value, span, body, block);
        self.named_operand(local, class, span)
    }

    /// The operand in `local`, by a name a synthesized expression reads.
    fn named_operand(&mut self, local: smelt_hir::LocalId, class: Option<String>, span: Span) -> HeldOperand {
        let name = format!("__smelt_held_{}", local.0);
        self.scope.locals.insert(name.clone(), local);
        HeldOperand { local, read: name_expr(&name, TextRange::new(span.start.into(), span.end.into())), class }
    }

    /// `receiver.method(argument)`.
    fn asked_operand(&mut self, receiver: &HeldOperand, method: &str, argument: &HeldOperand, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let range = receiver.read.range().cover(argument.read.range());
        let call = method_call_expr(&receiver.read, method, vec![argument.read.clone()], range);
        let Expr::Call(asked) = &call else {
            return Err(SmeltError::unsupported(self.span(range), "internal: an operator that is no call"));
        };
        let [receiver_ty, given] = [receiver, argument].map(|operand| Self::local_ty(body, operand.local));
        if !self.takes_operand(receiver_ty, method, given) {
            // A method for other operands: one that may decline does, and the
            // use of `argument` in any other raises.
            let answer = self.method_answer(receiver_ty, method).unwrap_or(receiver_ty);
            let (payload, _) = self.declined_payload(answer);
            let declined = self.not_implemented(self.span(range), body);
            let ty = self.declining_type(payload);
            return Ok(body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value: declined }, ty, span: self.span(range) }));
        }
        self.call_expression_with_hint(asked, body, None)
    }

    /// Whether the `method` of an instance of type `receiver` may take an operand of
    /// type `given`, by what it says it takes.
    fn takes_operand(&mut self, receiver: TypeId, method: &str, given: TypeId) -> bool {
        let Some(dispatch) = self.class_method_dispatch(receiver, method) else {
            return true;
        };
        let Item::Function(function) = self.item_ref(dispatch.item) else {
            return true;
        };
        let (taken, owner) = (function.params.last().map(|param| param.ty), function.owner);
        match (taken, owner) {
            (Some(ty), FunctionOwner::ClassMethod { class, .. }) => {
                let own = self.member_type(self.held_as(receiver), class, ty);
                self.may_take(own, given)
            }
            _ => true,
        }
    }

    /// Whether some value of type `given` may be one of type `taken`.
    fn may_take(&self, taken: TypeId, given: TypeId) -> bool {
        let types = &self.ctx.krate.types;
        let program = &self.program_classes;
        match (types.get(taken), types.get(given)) {
            (_, Some(Type::Union(parts))) => parts.iter().any(|part| self.may_take(taken, *part)),
            (Some(Type::Union(parts)), _) => parts.iter().any(|part| self.may_take(*part, given)),
            (_, Some(Type::Optional(inner, _))) => self.may_take(taken, *inner),
            (Some(Type::Optional(inner, _)), _) => self.may_take(*inner, given),
            (Some(Type::Class { name: above, .. }), Some(Type::Class { name, .. })) => {
                let [one, other] = [above, name].map(|symbol| self.ctx.krate.symbols.source(*symbol));
                let related = |upper: &str, lower: &str| program.hierarchy().mro(lower).iter().any(|class| class == upper);
                above == name
                    || self.protocol_members(*above).is_some()
                    || one.zip(other).is_none_or(|(upper, lower)| !program.declares(upper) || !program.declares(lower) || related(upper, lower) || related(lower, upper))
            }
            (Some(Type::PyInt | Type::Float), Some(Type::PyInt | Type::Float | Type::Bool)) => true,
            (Some(Type::Class { name, .. }), Some(Type::PyInt | Type::Float | Type::Bool | Type::PyStr)) => self.protocol_members(*name).is_some(),
            (Some(one @ (Type::PyInt | Type::Float | Type::Bool | Type::PyStr)), Some(other @ (Type::PyInt | Type::Float | Type::Bool | Type::PyStr))) => one == other,
            (Some(Type::PyInt | Type::Float | Type::Bool | Type::PyStr), Some(Type::Class { .. })) => self.data_enum_of(given).is_some(),
            _ => true,
        }
    }

    /// What `right` answers by `method` when it is asked last: an
    /// operator does not ask an operand of the very class that declined.
    fn reflected_answer(&mut self, left: &HeldOperand, right: &HeldOperand, methods: AskedMethods, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let program = std::rc::Rc::clone(&self.program_classes);
        let held_at = |operand: &HeldOperand| operand.class.as_deref().map_or_else(Vec::new, |class| program.held_at(class));
        let (above, below) = (held_at(left), held_at(right));
        let shared = above.iter().filter(|class| below.contains(class)).count();
        if methods.kind == AskedKind::Operator && shared == 1 && above.len() == 1 && below.len() == 1 {
            return Ok(None);
        }
        let told = self.asked_operand(right, methods.reflected, left, body)?;
        if shared == 0 || methods.kind == AskedKind::Order {
            return Ok(Some(told));
        }
        let span = Self::expr_span(body, told);
        let Some(mut same) = synthesized_expression("type(left) is type(right)", left.read.range()) else {
            return Ok(Some(told));
        };
        let names = [("left", left), ("right", right)].map(|(written, operand)| (written, format!("__smelt_held_{}", operand.local.0)));
        ruff_python_ast::visitor::transformer::Transformer::visit_expr(&TemplateNames(&names.each_ref().map(|(written, name)| (*written, name.as_str()))), &mut same);
        let cond = self.expression(&same, body)?;
        let (payload, _) = self.declined_payload(Self::expr_ty(body, told));
        let ty = self.declining_type(payload);
        let then_expr = self.not_implemented(span, body);
        Ok(Some(body.push_expr(HirExpr { kind: ExprKind::Conditional { cond, then_expr, else_expr: told }, ty, span })))
    }

    /// `answer`, unless the class of `right` is below that of `left`: then what
    /// `right` says first, and only then what `left` does.
    fn right_answer_first(
        &mut self,
        (left, own): (&HeldOperand, &str),
        (right, reflected): (&HeldOperand, &str),
        answer: Option<smelt_hir::ExprId>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Some(mut chosen) = answer else {
            return Ok(None);
        };
        let span = Self::expr_span(body, chosen);
        let pair = HeldPair { left: left.local, right: right.local, span };
        for (asking, cond) in self.right_is_asked(reflected, pair, body)? {
            let block = body.push_block(span);
            let told = if Some(&asking) == right.class.as_ref() {
                self.asked_operand(right, reflected, left, body)?
            } else {
                let value = self.read_at_class(right.local, &asking, span, body);
                let receiver = self.held_operand(value, Some(asking), block, body);
                self.asked_operand(&receiver, reflected, left, body)?
            };
            let is_written = left.class.as_deref().is_some_and(|class| self.program_classes.function_giver(class, own).is_some());
            let next = if is_written && self.declined_payload(Self::expr_ty(body, told)).1 { Some(self.asked_operand(left, own, right, body)?) } else { None };
            let whole = self.unless_declined(told, next, body)?;
            let then_expr = Self::block_result(Some(block), whole, body)?;
            let ty = self.either_answer(Self::expr_ty(body, then_expr), Self::expr_ty(body, chosen), span)?;
            chosen = body.push_expr(HirExpr { kind: ExprKind::Conditional { cond, then_expr, else_expr: chosen }, ty, span });
        }
        Ok(Some(chosen))
    }

    /// The message, as an f-string, for operands neither of which answers. A
    /// sequence has its own.
    fn operator_refusal(&self, asked: AskedOperator, (left, right): (&HeldOperand, &HeldOperand), body: &Body) -> String {
        use smelt_hir::PyArithmeticOp as Op;
        let sequence = |operand: &HeldOperand| match self.ctx.krate.types.get(Self::local_ty(body, operand.local)) {
            Some(Type::PyStr) => Some("str"),
            Some(Type::List(_)) => Some("list"),
            Some(Type::Tuple(_)) => Some("tuple"),
            _ => None,
        };
        let (first, second) = (self.shown_class(left, body), self.shown_class(right, body));
        let arithmetic = asked.op.as_method();
        match (arithmetic, sequence(left), sequence(right)) {
            (Some(Op::Add), Some(kind), _) => return format!("can only concatenate {kind} (not {}) to {kind}", second.replace('\'', "\\\"")),
            (Some(Op::Mul), Some(_), _) => return format!("can't multiply sequence by non-int of type {second}"),
            (Some(Op::Mul), _, Some(_)) => return format!("can't multiply sequence by non-int of type {first}"),
            _ => {}
        }
        let text = match (asked.in_place, arithmetic) {
            (false, Some(Op::Pow)) => "** or pow()",
            (true, Some(op)) => op.spellings().1,
            (false, Some(op)) => op.spellings().0,
            (_, None) => "",
        };
        format!("unsupported operand type(s) for {text}: {first} and {second}")
    }

    /// Whether the class of `rhs` has a reflected method for `op`: then `lhs <op>=
    /// rhs` asks it, and a container does not take the items of `rhs`.
    fn is_reflected_by(&self, op: Operator, rhs: smelt_hir::ExprId, body: &Body) -> bool {
        let class = self.class_source_name(Self::expr_ty(body, rhs));
        let arithmetic = Self::python_arithmetic_op(op).and_then(PythonArithmetic::as_method);
        class.zip(arithmetic).is_some_and(|(name, asked)| self.program_classes.function_giver(&name, asked.methods()[1]).is_some())
    }

    /// How a message names the class of `operand`: as an f-string names it.
    fn shown_class(&self, operand: &HeldOperand, body: &Body) -> String {
        let has_lower = operand.class.as_deref().is_some_and(|class| !self.program_classes.hierarchy().below(class).is_empty());
        let shown = match self.ctx.krate.types.get(Self::local_ty(body, operand.local)) {
            Some(Type::PyInt) => "int",
            Some(Type::PyStr) => "str",
            Some(Type::Float) => "float",
            Some(Type::Bool) => "bool",
            Some(Type::List(_)) => "list",
            Some(Type::Dict(..)) => "dict",
            Some(Type::Set(_)) => "set",
            Some(Type::Tuple(_)) => "tuple",
            Some(Type::None(_)) => "NoneType",
            _ => match &operand.class {
                Some(class) if !has_lower => bare_class_name(class),
                _ => return format!("'{{type(__smelt_held_{}).__name__}}'", operand.local.0),
            },
        };
        format!("'{shown}'")
    }
}

impl ProgramClasses {
    /// Whether `x <op>= y` of an instance `x` of `class` gives one of `class`.
    fn updates_to_itself(&self, class: &str, op: Operator) -> bool {
        let Some([own, _, updating]) = ModuleBuilder::python_arithmetic_op(op).and_then(PythonArithmetic::as_method).map(smelt_hir::PyArithmeticOp::methods) else {
            return false;
        };
        let gives_itself = |method: &str| {
            let (_, function) = self.written_function(class, method)?;
            let returned = match answer_annotation(function.returns.as_deref()?) {
                Expr::StringLiteral(text) => text.value.to_str(),
                named => last_name(named)?,
            };
            Some(returned == bare_class_name(class) || returned == "Self")
        };
        match (gives_itself(updating), gives_itself(own)) {
            (Some(updated), added) => updated && (added != Some(false) || !self.may_decline(class, updating)),
            (None, added) => added == Some(true),
        }
    }

    /// The classes an instance held at `class` may be of.
    fn held_at(&self, class: &str) -> Vec<String> {
        std::iter::once(class.to_owned()).chain(self.hierarchy().below(class).iter().cloned()).collect()
    }
}
