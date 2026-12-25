// Python `enum.IntEnum` classes: `Enum` classes (`lowering/enums.rs`) whose
// members are also the `int`s they stand for.
//
// A member is the class's instance everywhere it is kept: `repr` shows
// `<Level.LOW: 1>`, a list, a dict and an `Any` hold the member. Where an
// operation takes an `int` (arithmetic, an order, `==` with a number, an index,
// a format spec, a slot declared `int`), it takes the member's number, which is
// the field `value`, or the literal itself where the member is named.
//
// A `__new__` that builds the member (`obj = int.__new__(cls, value)`, then
// attributes of `obj`) is the class's constructor: `NAME = 200, "OK"` calls it
// with the member's name before the values.
//
// A member stored in a slot declared `int` is its number there, as an `int` in
// one declared `float` is that `float`: `repr` of it shows `1`
// (`docs/python-differences.md`).

/// The constructor parameter that takes a member's name.
const MEMBER_NAME: &str = "__smelt_member_name";

/// Turns the body of `__new__` into that of `__init__`: the new object, named
/// `instance` there, is `self`, and its `_value_` the field `value`.
struct NewObjectIsSelf<'a> {
    /// The local the new object is kept in.
    instance: &'a str,
    /// The class parameter, whose attributes `self` has too.
    class: &'a str,
}

impl ruff_python_ast::visitor::transformer::Transformer for NewObjectIsSelf<'_> {
    fn visit_expr(&self, expr: &mut Expr) {
        ruff_python_ast::visitor::transformer::walk_expr(self, expr);
        match expr {
            Expr::Name(name) if name.id.as_str() == self.instance || name.id.as_str() == self.class => name.id = "self".into(),
            Expr::Attribute(attribute)
                if attribute.attr.as_str() == "_value_" && matches!(attribute.value.as_ref(), Expr::Name(name) if name.id.as_str() == "self") =>
            {
                attribute.attr = ruff_python_ast::Identifier::new("value", attribute.attr.range);
            }
            _ => {}
        }
    }
}

/// The local and the number of `obj = int.__new__(cls, number)`.
fn new_int_object(statement: &Stmt) -> Option<(&str, &Expr)> {
    let Stmt::Assign(assign) = statement else {
        return None;
    };
    let ([Expr::Name(target)], Expr::Call(call)) = (assign.targets.as_slice(), assign.value.as_ref()) else {
        return None;
    };
    let (Expr::Attribute(callee), [_, number]) = (call.func.as_ref(), call.arguments.args.as_ref()) else {
        return None;
    };
    let is_int_new = callee.attr.as_str() == "__new__" && matches!(callee.value.as_ref(), Expr::Name(name) if name.id.as_str() == "int");
    is_int_new.then_some((target.id.as_str(), number))
}

/// The method `name` of the class statement `class`.
fn method_named<'a>(class: &'a StmtClassDef, name: &str) -> Option<&'a ruff_python_ast::StmtFunctionDef> {
    class.body.iter().find_map(|statement| match statement {
        Stmt::FunctionDef(function) if function.name.as_str() == name => Some(function),
        _ => None,
    })
}

impl ModuleBuilder<'_> {
    /// `class`, an `IntEnum`, with its `__new__` as the `__init__` its members
    /// are built by; `None` when it has none.
    fn with_member_constructor(&self, class: &StmtClassDef) -> Result<Option<StmtClassDef>, SmeltError> {
        let Some(new) = method_named(class, "__new__") else {
            return Ok(None);
        };
        let unsupported = || {
            SmeltError::unsupported(
                self.span(new.range),
                format!("class '{}': the __new__ of an IntEnum must build its member as `obj = int.__new__(cls, value)` and return it", class.name),
            )
        };
        let (instance, number) = new.body.iter().find_map(new_int_object).ok_or_else(unsupported)?;
        // The member is one number: what `int.__new__` is given and `_value_`
        // keeps.
        let keeps_another = new.body.iter().any(|statement| {
            matches!(statement, Stmt::Assign(assign)
                if matches!(assign.targets.as_slice(), [Expr::Attribute(target)] if target.attr.as_str() == "_value_")
                    && ruff_python_ast::comparable::ComparableExpr::from(assign.value.as_ref()) != ruff_python_ast::comparable::ComparableExpr::from(number))
        });
        if keeps_another {
            return Err(unsupported());
        }
        let class_param = new.parameters.iter_non_variadic_params().next().ok_or_else(unsupported)?.parameter.name.as_str();
        let renamed = NewObjectIsSelf { instance, class: class_param };
        let Stmt::FunctionDef(mut init) = self.synthesized_stmt(
            &format!("def __init__(self, {MEMBER_NAME}: str) -> None:\n    self.name = {MEMBER_NAME}\n    self.value = 0\n"),
            new.name.range,
        )?
        else {
            return Err(unsupported());
        };
        init.range = new.range;
        let given = new.parameters.args.iter().skip(1).cloned();
        init.parameters.args.extend(given);
        init.parameters.kwonlyargs.clone_from(&new.parameters.kwonlyargs);
        if let Some(Stmt::Assign(value)) = init.body.last_mut() {
            *value.value = number.clone();
        }
        let rest = new.body.iter().filter(|statement| {
            let returns_it = matches!(statement, Stmt::Return(answer) if matches!(answer.value.as_deref(), Some(Expr::Name(name)) if name.id.as_str() == instance));
            !returns_it && new_int_object(statement).is_none()
        });
        init.body.extend(rest.cloned());
        ruff_python_ast::visitor::transformer::Transformer::visit_body(&renamed, &mut init.body);
        let mut extended = class.clone();
        for statement in &mut extended.body {
            if matches!(statement, Stmt::FunctionDef(function) if function.name.as_str() == "__new__") {
                *statement = Stmt::FunctionDef(init.clone());
            }
        }
        Ok(Some(extended))
    }

    /// Whether the number of a member that `init` builds is the first value its
    /// declaration gives.
    fn keeps_given_number(init: &ruff_python_ast::StmtFunctionDef) -> bool {
        let first = init.parameters.iter_non_variadic_params().nth(2).map(|param| param.parameter.name.as_str());
        init.body.iter().any(|statement| {
            matches!(statement, Stmt::Assign(assign)
                if matches!(assign.targets.as_slice(), [Expr::Attribute(target)] if target.attr.as_str() == "value")
                    && matches!(assign.value.as_ref(), Expr::Name(name) if Some(name.id.as_str()) == first))
        })
    }

    /// The `IntEnum` class of `ty`, when it is one.
    fn int_enum_of(&self, ty: TypeId) -> Option<&crate::enum_class::EnumClass> {
        let Some(Type::Class { name, .. }) = self.ctx.krate.types.get(ty) else {
            return None;
        };
        let class = self.ctx.enum_classes.get(self.ctx.krate.symbols.get(*name)?)?;
        class.numbers.is_some().then_some(class)
    }

    /// Whether a value of type `source` is an `IntEnum` member that a slot of
    /// type `slot` holds as its number.
    fn is_member_at_number(&self, source: TypeId, slot: TypeId) -> bool {
        self.int_enum_of(source).is_some() && self.number_part(slot, source).is_some()
    }

    /// `value` as the number it is when it is an `IntEnum` member; any other
    /// value is returned as it is.
    fn member_number(&self, value: smelt_hir::ExprId, body: &mut Body) -> smelt_hir::ExprId {
        let ty = Self::expr_ty(body, value);
        let Some(class) = self.int_enum_of(ty) else {
            return value;
        };
        let written = match usize::try_from(value.0).ok().and_then(|index| body.exprs.get(index)).map(|expr| &expr.kind) {
            Some(ExprKind::GlobalGet { item }) => class.numbers.as_ref().and_then(|numbers| numbers.get(item)).copied(),
            _ => None,
        };
        let Some(field) = self.class_item_named(class.class).and_then(|item| {
            item.fields.iter().find(|field| self.ctx.krate.symbols.get(field.name) == Some("value")).cloned()
        }) else {
            return value;
        };
        let kind = written.map_or(ExprKind::Field { receiver: value, field: field.name }, |number| ExprKind::Literal(Literal::Int(number)));
        let span = Self::expr_span(body, value);
        body.push_expr(HirExpr { kind, ty: field.ty, span })
    }

    /// The operands of `op` where either is a number beside the other. Members
    /// of one `IntEnum` are equal when they are the same one; they have the
    /// order of their numbers, and equal the members of another by them.
    fn numbers_compared(&self, op: CmpOp, (lhs, rhs): (smelt_hir::ExprId, smelt_hir::ExprId), body: &mut Body) -> (smelt_hir::ExprId, smelt_hir::ExprId) {
        let (left, right) = (Self::expr_ty(body, lhs), Self::expr_ty(body, rhs));
        let (is_left, is_right) = (self.int_enum_of(left).is_some(), self.int_enum_of(right).is_some());
        let asks_identity = matches!(op, CmpOp::Is | CmpOp::IsNot) || (left == right && matches!(op, CmpOp::Eq | CmpOp::NotEq));
        if asks_identity && (is_left || is_right) {
            return (lhs, rhs);
        }
        if is_left && is_right {
            return (self.member_number(lhs, body), self.member_number(rhs, body));
        }
        (self.number_beside(lhs, right, body), self.number_beside(rhs, left, body))
    }

    /// `needle in haystack` where only one of them has `IntEnum` members, as
    /// the two are compared: a member among numbers by its own, a number among
    /// members by theirs.
    fn member_lookup(&mut self, needle: smelt_hir::ExprId, haystack: smelt_hir::ExprId, span: Span, body: &mut Body) -> Result<(smelt_hir::ExprId, smelt_hir::ExprId), SmeltError> {
        let is_number = |this: &Self, ty: TypeId| matches!(this.ctx.krate.types.get(ty), Some(Type::PyInt | Type::Float | Type::Bool));
        let needle_ty = Self::expr_ty(body, needle);
        let is_member = self.int_enum_of(needle_ty).is_some();
        match self.ctx.krate.types.get(Self::expr_ty(body, haystack)).cloned() {
            Some(Type::Tuple(items)) if is_member && !items.contains(&needle_ty) && items.iter().any(|item| is_number(self, *item)) => {
                Ok((self.member_number(needle, body), haystack))
            }
            Some(Type::List(item)) if is_number(self, needle_ty) && self.int_enum_of(item).is_some() => {
                Ok((needle, self.numbers_of_members(haystack, TextRange::new(span.start.into(), span.end.into()), body)?))
            }
            _ => Ok((needle, haystack)),
        }
    }

    /// `expr` as an operand that is a number: an `IntEnum` member is its own.
    fn number_operand(&mut self, expr: &Expr, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let value = self.expression(expr, body)?;
        Ok(self.member_number(value, body))
    }

    /// `list`, whose items may be `IntEnum` members, as the list of their
    /// numbers.
    fn numbers_of_members(&mut self, list: smelt_hir::ExprId, range: TextRange, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let Some(Type::List(item)) = self.ctx.krate.types.get(Self::expr_ty(body, list)) else {
            return Ok(list);
        };
        if self.int_enum_of(*item).is_none() {
            return Ok(list);
        }
        let span = self.span(range);
        let block = body.push_block(span);
        let members = self.bind_temporary(list, span, body, block);
        let name = "__smelt_members";
        let shadowed = self.scope.locals.insert(name.to_owned(), members);
        let mapped = synthesized_expression(&format!("[__smelt_member.value for __smelt_member in {name}]"), range)
            .ok_or_else(|| SmeltError::unsupported(span, "internal: the numbers of the members do not parse"))
            .and_then(|expr| self.expression(&expr, body));
        self.scope.locals.remove(name);
        self.scope.locals.extend(shadowed.map(|local| (name.to_owned(), local)));
        Self::block_result(Some(block), mapped?, body)
    }

    /// The expressions a member's declaration gives for its value: those of
    /// `NAME = 200, "OK"` and of `NAME = Class.__new__(200, "OK")`, or the one
    /// of `NAME = 200`.
    fn member_arguments<'a>(class_name: &str, value: &'a Expr) -> &'a [Expr] {
        match value {
            Expr::Tuple(tuple) => &tuple.elts,
            Expr::Call(call) if Self::is_class_dunder_new_call(class_name, call) => &call.arguments.args,
            single => std::slice::from_ref(single),
        }
    }

    /// The arguments that build the member declared as `given` through the
    /// constructor `init`: its name, then the values, then the defaults of the
    /// parameters it gives none.
    fn member_construction(&mut self, name: &str, given: &[Expr], init: &ruff_python_ast::StmtFunctionDef, body: &mut Body) -> Result<Vec<smelt_hir::ExprId>, SmeltError> {
        let str_ty = self.intern_type(Type::PyStr);
        let span = self.span(init.range);
        let mut args = vec![body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::String(name.to_owned())), ty: str_ty, span })];
        // `self` and the member's name come before the parameters of `__new__`.
        for (index, param) in init.parameters.iter_non_variadic_params().skip(2).enumerate() {
            let declared = &param.parameter;
            let ty = match declared.annotation.as_deref() {
                Some(annotation) => Some(self.annotation_to_hir(annotation)?),
                None => self.resolved_param_ty(declared),
            };
            let value = given.get(index).or(param.default.as_deref()).ok_or_else(|| {
                SmeltError::unsupported(span, format!("the member '{name}' gives no value for '{}'", declared.name))
            })?;
            args.push(self.expression_with_hint(value, body, ty)?);
        }
        Ok(args)
    }
}
