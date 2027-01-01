// Python `enum.IntEnum` classes: `Enum` classes (`lowering/enums.rs`) whose
// members are also the `int`s they stand for. `enum.StrEnum` is the same with
// `str`s, and `(int, Enum)` and `(str, Enum)` differ from the two only in what
// `str(member)` is.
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

/// The name of the function that answers the number or text of a value, which no
/// program can write: what is lowered again as source calls it.
const VALUE_OF: &str = "__smelt_value_of";

/// The method `name` of the class statement `class`.
fn method_named<'a>(class: &'a StmtClassDef, name: &str) -> Option<&'a StmtFunctionDef> {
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
    fn keeps_given_number(init: &StmtFunctionDef) -> bool {
        let first = init.parameters.iter_non_variadic_params().nth(2).map(|param| param.parameter.name.as_str());
        init.body.iter().any(|statement| {
            matches!(statement, Stmt::Assign(assign)
                if matches!(assign.targets.as_slice(), [Expr::Attribute(target)] if target.attr.as_str() == "value")
                    && matches!(assign.value.as_ref(), Expr::Name(name) if Some(name.id.as_str()) == first))
        })
    }

    /// The class of `ty`, when it is an `Enum` of which the members are also `int`s
    /// or `str`s.
    fn data_enum_of(&self, ty: TypeId) -> Option<&crate::enum_class::EnumClass> {
        let Some(Type::Class { name, .. }) = self.ctx.krate.types.get(ty) else {
            return None;
        };
        let class = self.ctx.enum_classes.get(self.ctx.krate.symbols.get(*name)?)?;
        class.also.is_some().then_some(class)
    }

    /// What the members of the class of `ty` also are, when it is such an `Enum`.
    fn enum_data(&self, ty: TypeId) -> Option<smelt_hir::PyEnumData> {
        self.data_enum_of(ty)?.also
    }

    /// The `int` or `str` that every value of type `ty` is, where some are members
    /// of an `Enum`: the enum itself, or a union of it with that type.
    fn enum_value_type(&self, ty: TypeId) -> Option<TypeId> {
        let types = &self.ctx.krate.types;
        let at = |data| types.lookup(match data {
            smelt_hir::PyEnumData::Int => &Type::PyInt,
            smelt_hir::PyEnumData::Str => &Type::PyStr,
        });
        if let Some(data) = self.enum_data(ty) {
            return at(data);
        }
        let Some(Type::Union(arms)) = types.get(ty) else {
            return None;
        };
        let shared = arms.iter().find_map(|arm| self.enum_data(*arm)).and_then(at)?;
        arms.iter().all(|arm| *arm == shared || self.enum_data(*arm).and_then(at) == Some(shared)).then_some(shared)
    }

    /// Whether a value of type `source` is a member of an `Enum` that a slot of
    /// type `slot` holds as its number or text.
    fn is_member_at_value(&self, source: TypeId, slot: TypeId) -> bool {
        self.enum_value_type(source).is_some() && self.number_part(slot, source).is_some()
    }

    /// `value` as the number or text it is when it is a member of an `IntEnum` or
    /// a `StrEnum`; any other value is returned as it is.
    fn member_value(&mut self, value: smelt_hir::ExprId, body: &mut Body) -> smelt_hir::ExprId {
        let ty = Self::expr_ty(body, value);
        if self.data_enum_of(ty).is_none() && self.enum_value_type(ty).is_some() {
            let span = Self::expr_span(body, value);
            // Every arm is one or has one, so there is nothing to refuse.
            return self.union_member_dispatch(value, span, body, |this, member, inner| Ok(this.member_value(member, inner))).unwrap_or(value);
        }
        let Some(class) = self.data_enum_of(ty) else {
            return value;
        };
        let written = match usize::try_from(value.0).ok().and_then(|index| body.exprs.get(index)).map(|expr| &expr.kind) {
            Some(ExprKind::GlobalGet { item }) => class.values.get(item).cloned(),
            _ => None,
        };
        let Some(field) = self.class_item_named(class.class).and_then(|item| {
            item.fields.iter().find(|field| self.ctx.krate.symbols.get(field.name) == Some("value")).cloned()
        }) else {
            return value;
        };
        let kind = written.map_or(ExprKind::Field { receiver: value, field: field.name }, ExprKind::Literal);
        let span = Self::expr_span(body, value);
        body.push_expr(HirExpr { kind, ty: field.ty, span })
    }

    /// Hold the number or text of the enum member `receiver` in `block`, and name it
    /// there instead, where `asked` of it is what its value answers and its class
    /// does not. Whether it is one.
    fn hold_member_value(&mut self, receiver: &mut Expr, asked: &str, block: smelt_hir::BlockId, body: &mut Body) -> Result<bool, SmeltError> {
        // A program without such an enum has no member of one.
        if self.ctx.enum_classes.values().all(|class| class.also.is_none()) {
            return Ok(false);
        }
        let read = GivenArgument { name: String::new(), annotation: receiver.clone(), declared: None, value: receiver.clone(), is_rest: false };
        let Some(ty) = self.static_receiver_type(receiver, body).or_else(|| self.argument_type(&read, body)) else {
            return Ok(false);
        };
        let builtin = match self.enum_value_type(ty).and_then(|value| self.ctx.krate.types.get(value)) {
            Some(Type::PyInt) => "int",
            Some(Type::PyStr) => "str",
            _ => return Ok(false),
        };
        if !smelt_stdlib::py_builtin_attributes::is_builtin_attribute(builtin, asked) || self.class_method_dispatch(ty, asked).is_some() {
            return Ok(false);
        }
        let member = self.expression(receiver, body)?;
        let value = self.member_value(member, body);
        let (value_ty, span) = (Self::expr_ty(body, value), Self::expr_span(body, value));
        let local = body.push_local(LocalDecl { name: None, ty: value_ty, mutable: false, span });
        let pat = body.push_pattern(HirPattern::Binding(local));
        body.push_stmt_to_block(block, HirStmt::Let { pat, ty: value_ty, value: Some(value) });
        let name = format!("__smelt_held_{}", local.0);
        self.scope.locals.insert(name.clone(), local);
        *receiver = name_expr(&name, receiver.range());
        Ok(true)
    }

    /// `member.upper()`: a method of the `int` or `str` an enum member also is.
    fn member_value_method(&mut self, call: &ruff_python_ast::ExprCall, body: &mut Body, type_hint: Option<TypeId>) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expr::Attribute(attribute) = call.func.as_ref() else {
            return Ok(None);
        };
        let mut callee = attribute.clone();
        let block = body.push_block(self.span(call.range()));
        if !self.hold_member_value(&mut callee.value, attribute.attr.as_str(), block, body)? {
            return Ok(None);
        }
        let mut held = call.clone();
        *held.func = Expr::Attribute(callee);
        let answer = self.expression_with_hint(&Expr::Call(held), body, type_hint)?;
        Self::block_result(Some(block), answer, body).map(Some)
    }

    /// Whether values of type `ty` are numbers or texts that a function of the
    /// library takes as such: members of an `IntEnum` or a `StrEnum`, those beside
    /// their type, and `int`s beside `float`s.
    fn is_value_beside(&self, ty: TypeId) -> bool {
        self.enum_value_type(ty).is_some() || self.is_number_union(ty)
    }

    /// Whether `ty` is `int | float`, members of an `IntEnum` among them or not.
    fn is_number_union(&self, ty: TypeId) -> bool {
        let is_int = |arm: &TypeId| matches!(self.ctx.krate.types.get(*arm), Some(Type::PyInt)) || self.enum_data(*arm) == Some(smelt_hir::PyEnumData::Int);
        let is_float = |arm: &TypeId| matches!(self.ctx.krate.types.get(*arm), Some(Type::Float));
        matches!(self.ctx.krate.types.get(ty), Some(Type::Union(arms)) if arms.iter().any(is_float) && arms.iter().all(|arm| is_int(arm) || is_float(arm)))
    }

    /// `value` as the number or text the library takes it for: a member as its
    /// value, and an `int` beside `float`s as a `float`. Any other as it is.
    fn library_value(&mut self, value: smelt_hir::ExprId, body: &mut Body) -> smelt_hir::ExprId {
        if !self.is_number_union(Self::expr_ty(body, value)) {
            return self.member_value(value, body);
        }
        let span = Self::expr_span(body, value);
        let as_float = |this: &mut Self, member, inner: &mut Body| {
            let number = this.member_value(member, inner);
            Ok(this.promote_int_to_float(number, inner))
        };
        self.union_member_dispatch(value, span, body, as_float).unwrap_or(value)
    }

    /// The call `VALUE_OF(value)`, which [`Self::library_call_of_values`] and
    /// [`Self::numbers_of_members`] write.
    fn value_of_call(&mut self, call: &ruff_python_ast::ExprCall, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let (Expr::Name(name), [value]) = (call.func.as_ref(), &*call.arguments.args) else {
            return Ok(None);
        };
        if name.id.as_str() != VALUE_OF {
            return Ok(None);
        }
        let lowered = self.expression(value, body)?;
        Ok(Some(self.library_value(lowered, body)))
    }

    /// Whether `call` calls a function that takes its arguments as numbers or
    /// texts: a method of a `str`, or a function of a module for them.
    fn takes_library_values(&mut self, call: &ruff_python_ast::ExprCall, body: &Body) -> bool {
        if let Some(callee) = self.qualified_callee(call) {
            // `repeat` answers the object it is given.
            return ["math.", "random.", "re.", "time.", "itertools."].iter().any(|module| callee.starts_with(module)) && callee != "itertools.repeat";
        }
        if let Expr::Name(name) = call.func.as_ref() {
            return matches!(name.id.as_str(), "enumerate" | "range" | "chr" | "hex" | "bin" | "oct") && !self.program_binds_name(name.id.as_str());
        }
        let Expr::Attribute(method) = call.func.as_ref() else {
            return false;
        };
        let is_text = method.value.is_string_literal_expr()
            || self.static_receiver_type(&method.value, body).is_some_and(|ty| self.ctx.krate.types.get(ty) == Some(&Type::PyStr));
        is_text && !matches!(method.attr.as_str(), "format" | "join") && smelt_stdlib::py_builtin_attributes::is_builtin_attribute("str", method.attr.as_str())
    }

    /// `call` with the members and numbers it is given as the values its function
    /// takes; `None` where it is given none, or takes any object.
    fn library_call_of_values(&mut self, call: &ruff_python_ast::ExprCall, body: &Body) -> Option<ruff_python_ast::ExprCall> {
        if call.arguments.is_empty() || !self.takes_library_values(call, body) {
            return None;
        }
        let mut valued = call.clone();
        let mut is_changed = false;
        let keywords = valued.arguments.keywords.iter_mut().map(|keyword| &mut keyword.value);
        for argument in valued.arguments.args.iter_mut().chain(keywords) {
            if self.is_library_value(argument, body) {
                *argument = call_expr(name_expr(VALUE_OF, argument.range()), vec![argument.clone()], argument.range());
                is_changed = true;
            }
        }
        is_changed.then_some(valued)
    }

    /// Whether `argument` is, by what it says, a member or a number that a function
    /// of the library takes as its value.
    fn is_library_value(&mut self, argument: &Expr, body: &Body) -> bool {
        let is_member = matches!(argument, Expr::Attribute(attribute)
            if matches!(attribute.value.as_ref(), Expr::Name(class)
                if self.ctx.enum_classes.get(class.id.as_str()).is_some_and(|found| found.also.is_some() && attribute.attr.as_str() != "value")));
        is_member || self.static_receiver_type(argument, body).is_some_and(|ty| self.is_value_beside(ty))
    }

    /// `member[0]`, `member[1:]`: an item or a slice of the `str` it also is.
    fn member_value_item(&mut self, sub: &ruff_python_ast::ExprSubscript, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let mut held = sub.clone();
        let block = body.push_block(self.span(sub.range));
        if !self.hold_member_value(&mut held.value, "__getitem__", block, body)? {
            return Ok(None);
        }
        let item = self.expression(&Expr::Subscript(held), body)?;
        Self::block_result(Some(block), item, body).map(Some)
    }

    /// `value` as what a format spec formats: the value of a member of an `IntEnum`
    /// or a `StrEnum`, the `str` of one of a `(str, Enum)`.
    fn formatted_member(&mut self, value: smelt_hir::ExprId, span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        if self.data_enum_of(Self::expr_ty(body, value)).is_some_and(|class| !class.shows_value) {
            return self.python_text_expr(value, false, span, body);
        }
        Ok(self.member_value(value, body))
    }

    /// `value` as the text it is when it is a member of a `StrEnum`: what is
    /// iterated, measured or searched.
    fn member_text(&mut self, value: smelt_hir::ExprId, body: &mut Body) -> smelt_hir::ExprId {
        let text = self.enum_value_type(Self::expr_ty(body, value)).and_then(|ty| self.ctx.krate.types.get(ty));
        if text == Some(&Type::PyStr) { self.member_value(value, body) } else { value }
    }

    /// The operands of `op` where either is a number beside the other. Members
    /// of one `IntEnum` are equal when they are the same one; they have the
    /// order of their numbers, and equal the members of another by them.
    fn numbers_compared(&mut self, op: CmpOp, (lhs, rhs): (smelt_hir::ExprId, smelt_hir::ExprId), body: &mut Body) -> (smelt_hir::ExprId, smelt_hir::ExprId) {
        let (left, right) = (Self::expr_ty(body, lhs), Self::expr_ty(body, rhs));
        let (is_left, is_right) = (self.enum_value_type(left).is_some(), self.enum_value_type(right).is_some());
        let asks_identity = matches!(op, CmpOp::Is | CmpOp::IsNot) || (left == right && matches!(op, CmpOp::Eq | CmpOp::NotEq));
        // An `__eq__` that the class writes is asked first.
        let asks_a_method = matches!(op, CmpOp::Eq | CmpOp::NotEq) && (self.is_compared_by_method(left) || self.is_compared_by_method(right));
        if asks_a_method || asks_identity && (is_left || is_right) {
            return (lhs, rhs);
        }
        if is_left && is_right {
            return (self.member_value(lhs, body), self.member_value(rhs, body));
        }
        (self.number_beside(lhs, right, body), self.number_beside(rhs, left, body))
    }

    /// `needle in haystack` where only one of them has `IntEnum` members, as
    /// the two are compared: a member among numbers by its own, a number among
    /// members by theirs.
    fn member_lookup(&mut self, needle: smelt_hir::ExprId, haystack: smelt_hir::ExprId, span: Span, body: &mut Body) -> Result<(smelt_hir::ExprId, smelt_hir::ExprId), SmeltError> {
        let is_number = |this: &Self, ty: TypeId| matches!(this.ctx.krate.types.get(ty), Some(Type::PyInt | Type::Float | Type::Bool | Type::PyStr));
        let needle_ty = Self::expr_ty(body, needle);
        let is_member = self.data_enum_of(needle_ty).is_some();
        match self.ctx.krate.types.get(Self::expr_ty(body, haystack)).cloned() {
            Some(Type::Tuple(items)) if is_member && !items.contains(&needle_ty) && items.iter().any(|item| is_number(self, *item)) => {
                Ok((self.member_value(needle, body), haystack))
            }
            Some(Type::List(item)) if is_number(self, needle_ty) && self.data_enum_of(item).is_some() => {
                Ok((needle, self.numbers_of_members(haystack, TextRange::new(span.start.into(), span.end.into()), body)?))
            }
            _ => Ok((needle, haystack)),
        }
    }

    /// `expr` as an operand that is a number: an `IntEnum` member is its own.
    fn number_operand(&mut self, expr: &Expr, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let value = self.expression(expr, body)?;
        Ok(self.member_value(value, body))
    }

    /// `list`, whose items may be members of an `IntEnum` or a `StrEnum`, or `int`s
    /// beside `float`s, as the list of their values.
    fn numbers_of_members(&mut self, list: smelt_hir::ExprId, range: TextRange, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let Some(Type::List(item)) = self.ctx.krate.types.get(Self::expr_ty(body, list)) else {
            return Ok(list);
        };
        if !self.is_value_beside(*item) {
            return Ok(list);
        }
        let span = self.span(range);
        let block = body.push_block(span);
        let members = self.bind_temporary(list, span, body, block);
        let name = "__smelt_members";
        let shadowed = self.scope.locals.insert(name.to_owned(), members);
        let mapped = synthesized_expression(&format!("[{VALUE_OF}(__smelt_member) for __smelt_member in {name}]"), range)
            .ok_or_else(|| SmeltError::unsupported(span, "internal: the values of the members do not parse"))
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
    fn member_construction(&mut self, name: &str, given: &[Expr], init: &StmtFunctionDef, body: &mut Body) -> Result<Vec<smelt_hir::ExprId>, SmeltError> {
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
