// What a value of a type parameter with a bound can do.
// Included into lowering.rs via include!, so this file uses plain comments.
//
//     class Named(Protocol):
//         def name(self) -> str: ...
//
//     def label[A: Named](a: A) -> A:
//         print(a.name())
//         return a
//
// `a` is an `A`, and has the members of `Named`. The function stays generic:
//
//     fn label<A: NamedLike + ..>(a: A) -> A { println!("{}", a.name()); a }
//
// A member of `a` is looked up in the bound, and read from or called on the `A`
// itself: the code generator writes the trait from those uses
// (`Rvalue::BoundMethod`, `Rvalue::BoundField`), as it does for a TypeScript
// `A extends Named`.
//
// An operator is answered by the type argument, whatever it is: `a < b` is
// `SmeltPyTyped::smelt_order(&a, ..)`, which every `T` of a Python function
// has. So a protocol of operators alone (`__lt__`, `__len__`, `Hashable`) needs
// no trait of its own, and takes an `int` as well as an instance of a class.
//
// A value of a parameter bounded by `int`, `float` or `str` is read as one
// where an operator or a method needs it, as `isinstance` would
// (`NarrowKey::Tested`), and stays an `N` where it is stored or returned.

/// The operators a type argument answers for its own values.
const ANSWERED_OPERATORS: [&str; 15] = [
    "__lt__", "__le__", "__gt__", "__ge__", "__eq__", "__ne__", "__hash__", "__str__", "__repr__", "__add__", "__sub__", "__mul__", "__truediv__", "__len__", "__abs__",
];

/// The operators that order two values.
const ORDER_OPERATORS: [&str; 4] = ["__lt__", "__le__", "__gt__", "__ge__"];

/// The type an operator of a bound answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OperatorResult {
    /// `Self`: the type parameter.
    Param,
    /// A type that names no parameter.
    Type(TypeId),
}

/// The operators of a bound, with what each answers where the bound says it.
type BoundOperators = std::collections::BTreeMap<String, Option<OperatorResult>>;

/// What a generic function carries of a bound.
#[derive(Debug, Clone, PartialEq, Eq)]
enum CarriedBound {
    /// The members of a class or protocol of the program.
    Members(TypeId),
    /// Operators alone.
    Operators(std::rc::Rc<BoundOperators>),
    /// A value of a builtin type.
    Value(TypeId),
}

/// The bound of a type parameter in scope.
#[derive(Debug, Clone)]
struct ParamBound {
    /// The bound, as written.
    written: Expr,
    /// What the function carries of it. `None` for one that a call still has to
    /// make concrete.
    carried: Option<CarriedBound>,
}

/// The names of the type parameters in scope.
#[derive(Debug, Clone, Default)]
struct ScopedParams {
    /// Each of them.
    names: Vec<String>,
    /// Those of a class that holds itself at a larger argument each time, which are any
    /// value ([`smelt_hir::endless_params`]).
    erased: Vec<String>,
}

impl ScopedParams {
    /// The parameters `names`, each with a type of its own.
    const fn of(names: Vec<String>) -> Self {
        Self { names, erased: Vec::new() }
    }
}

/// The bounds of the type parameters in scope, by the parameter's name.
type ParamBounds = std::collections::BTreeMap<String, ParamBound>;

impl ModuleBuilder<'_> {
    /// Bring the bounds of the type parameters `names` in scope, beside those in
    /// `outer`, and answer the ones that were. `declared` is the PEP 695 list
    /// that writes them.
    fn enter_bounds(&mut self, names: &[String], declared: Option<&ruff_python_ast::TypeParams>, outer: ParamBounds) -> ParamBounds {
        let mut bounds = outer;
        for (name, facts) in names.iter().zip(self.type_param_facts(names, declared)) {
            bounds.remove(name);
            let range = facts.constraints.first().map_or_else(TextRange::default, Ranged::range);
            if let Some(written) = facts.declared_bound(range) {
                let carried = self.carried_by(&facts);
                bounds.insert(name.clone(), ParamBound { written, carried });
            }
        }
        std::mem::replace(&mut self.param_bounds, bounds)
    }

    /// What a generic function carries of what `facts` say of a parameter: of its
    /// bound, or the order of the numbers and strings it is constrained to. An
    /// operator whose result has a type of its own (`a + b`) takes the copy for
    /// each constraint, which knows it.
    fn carried_by(&mut self, facts: &TypeParamFacts) -> Option<CarriedBound> {
        if let Some(bound) = &facts.bound {
            return self.carried_bound(bound);
        }
        let types = facts.constraints.iter().map(|constraint| self.annotation_to_hir(constraint).ok()).collect::<Option<Vec<_>>>()?;
        let is_ordered = |ty: &TypeId| matches!(self.ctx.krate.types.get(*ty), Some(Type::PyInt | Type::Float | Type::PyStr));
        (!types.is_empty() && types.iter().all(is_ordered)).then(|| CarriedBound::Operators(BoundOperators::from(ORDER_OPERATORS.map(|order| (order.to_owned(), None))).into()))
    }

    /// What a generic function carries of the bound `written`: the members of a
    /// class or protocol of the program without parameters of its own, the
    /// operators of a protocol that has nothing else, or a builtin type.
    fn carried_bound(&mut self, written: &Expr) -> Option<CarriedBound> {
        if let Some(operators) = self.standard_operators(written) {
            return Some(CarriedBound::Operators(operators.into()));
        }
        let ty = self.annotation_to_hir(written).ok()?;
        let (name, args) = match self.ctx.krate.types.get(ty)? {
            // `object` says nothing more than no bound does.
            Type::PyValue => return Some(CarriedBound::Operators(BoundOperators::new().into())),
            Type::PyInt | Type::Float | Type::PyStr => return Some(CarriedBound::Value(ty)),
            Type::Class { name, args } => (*name, args),
            _ => return None,
        };
        let is_plain = args.is_empty() && self.class_params(name).is_empty();
        let class = self.ctx.krate.symbols.get(name)?;
        if !is_plain || !(self.module_classes.contains_key(class) || self.items.contains_key(class)) {
            return None;
        }
        self.members_bound(name, ty)
    }

    /// The operators of a protocol of the standard library.
    fn standard_operators(&mut self, written: &Expr) -> Option<BoundOperators> {
        let (named, argument) = match written {
            Expr::Subscript(subscript) => (subscript.value.as_ref(), Some(subscript.slice.as_ref())),
            bare => (bare, None),
        };
        let path = self.standard_path(named)?;
        let name = path.strip_prefix("collections.abc.").or_else(|| path.strip_prefix("typing."))?;
        let result = argument.and_then(|ty| self.annotation_to_hir(ty).ok()).map(OperatorResult::Type);
        Some(match name {
            "Hashable" => BoundOperators::from([("__hash__".to_owned(), None)]),
            "Sized" => BoundOperators::from([("__len__".to_owned(), None)]),
            "SupportsAbs" => BoundOperators::from([("__abs__".to_owned(), Some(result?))]),
            _ => return None,
        })
    }

    /// What is carried of the class or protocol `name`, of type `ty`: the
    /// operators of a protocol that has nothing else, and otherwise the
    /// members. `None` for a protocol whose operator answers a protocol, which
    /// no operator reads.
    fn members_bound(&self, name: Symbol, ty: TypeId) -> Option<CarriedBound> {
        let Some((methods, attributes)) = self.protocol_members(name) else {
            return Some(CarriedBound::Members(ty));
        };
        let named = |symbol: Symbol| self.ctx.krate.symbols.get(symbol).unwrap_or_default();
        if methods.is_empty() || !attributes.is_empty() || !methods.iter().all(|(_, method)| ANSWERED_OPERATORS.contains(&named(method.name))) {
            return Some(CarriedBound::Members(ty));
        }
        let protocol = self.ctx.krate.symbols.source(name).unwrap_or_default();
        let result = |method: &MethodSig| {
            let written = self.program_classes.written_function(protocol, named(method.name));
            let is_self = written.is_some_and(|(_, function)| function.returns.as_deref().and_then(last_name) == Some("Self"));
            if is_self {
                return Some(OperatorResult::Param);
            }
            let is_protocol = matches!(self.ctx.krate.types.get(method.return_ty), Some(Type::Class { name: answered, .. }) if self.protocol_members(*answered).is_some());
            (!is_protocol).then_some(OperatorResult::Type(method.return_ty))
        };
        let operators = methods.iter().map(|(_, method)| Some((named(method.name).to_owned(), Some(result(method)?)))).collect::<Option<BoundOperators>>()?;
        Some(CarriedBound::Operators(operators.into()))
    }

    /// What is carried of the bound of `ty`, a type parameter.
    fn carried_bound_of(&self, ty: TypeId) -> Option<&CarriedBound> {
        let Some(Type::TypeParam { name }) = self.ctx.krate.types.get(ty) else {
            return None;
        };
        self.param_bounds.get(self.ctx.krate.symbols.get(*name)?)?.carried.as_ref()
    }

    /// The class or protocol whose members a value of `ty`, a type parameter,
    /// has.
    fn bound_of(&self, ty: TypeId) -> Option<TypeId> {
        match self.carried_bound_of(ty)? {
            CarriedBound::Members(bound) => Some(*bound),
            CarriedBound::Operators(_) | CarriedBound::Value(_) => None,
        }
    }

    /// The type whose members a value of type `ty` has: its bound for a type
    /// parameter with one, else `ty`.
    fn held_as(&self, ty: TypeId) -> TypeId {
        self.bound_of(ty).unwrap_or(ty)
    }

    /// `value`, an instance of an exception class of the program, as the one
    /// type of every exception, where `slot` holds that and no class of the
    /// value.
    fn at_exception_slot(&mut self, value: smelt_hir::ExprId, slot: TypeId, body: &mut Body) -> smelt_hir::ExprId {
        let Some(class) = self.user_exception_class_of(Self::expr_ty(body, value)) else {
            return value;
        };
        let members = self.flattened_members(slot);
        let is_held = members.iter().any(|&member| matches!(self.ctx.krate.types.get(member), Some(&Type::Class { name, .. }) if self.class_extends(class, name)));
        if is_held || !members.iter().any(|&member| self.is_any_exception(member)) {
            return value;
        }
        let span = Self::expr_span(body, value);
        self.raised_exception(value, span, body).unwrap_or(value)
    }

    /// `value`, of a type parameter with a class or a protocol for its bound, as
    /// the bound where a slot of type `slot` takes one. A slot that takes a value
    /// of the parameter itself keeps it.
    fn at_class_bound(&mut self, value: smelt_hir::ExprId, slot: TypeId, body: &mut Body) -> smelt_hir::ExprId {
        let ty = Self::expr_ty(body, value);
        let Some(held) = self.bound_of(ty) else {
            return self.at_exception_slot(value, slot, body);
        };
        let Some(&Type::Class { name: bound, .. }) = self.ctx.krate.types.get(held) else {
            return value;
        };
        let takes_itself = self.holds_python_value(slot) || self.flattened_members(slot).contains(&ty);
        if takes_itself || !self.fits_slot(held, slot) {
            return value;
        }
        let span = Self::expr_span(body, value);
        body.push_expr(HirExpr { kind: ExprKind::BoundValue { value, bound }, ty: held, span })
    }

    /// The builtin type that bounds `ty`, a type parameter.
    fn value_bound(&self, ty: TypeId) -> Option<TypeId> {
        match self.carried_bound_of(ty)? {
            CarriedBound::Value(bound) => Some(*bound),
            CarriedBound::Members(_) | CarriedBound::Operators(_) => None,
        }
    }

    /// `value` read as the builtin type that bounds its own.
    fn at_value_bound(&self, value: smelt_hir::ExprId, body: &mut Body) -> smelt_hir::ExprId {
        let Some(target) = self.value_bound(Self::expr_ty(body, value)) else {
            return value;
        };
        let span = Self::expr_span(body, value);
        let can_fail = self.may_differ_from(Self::expr_ty(body, value), target);
        body.push_expr(HirExpr { kind: ExprKind::PyValueRead { value, target, can_fail }, ty: target, span })
    }

    /// Whether a value of type `ty` may be of another type than `target`. A type
    /// parameter bounded by `int` is only given an `int` or a `bool`, and one
    /// bounded by `str` a `str` ([`Self::keeps_its_bound`]); an `int` given for
    /// a `float` may be past its range.
    fn may_differ_from(&self, ty: TypeId, target: TypeId) -> bool {
        self.value_bound(ty) != Some(target) || self.ctx.krate.types.get(target) == Some(&Type::Float)
    }

    /// The operators that a value of the type parameter `ty` answers.
    fn operators_of(&self, ty: TypeId) -> BoundOperators {
        match self.carried_bound_of(ty) {
            Some(CarriedBound::Operators(operators)) => operators.as_ref().clone(),
            Some(CarriedBound::Members(bound)) => self.member_operators(*bound),
            Some(CarriedBound::Value(_)) | None => BoundOperators::new(),
        }
    }

    /// The orders and the `len` that the class or protocol `bound` has among
    /// its members.
    fn member_operators(&self, bound: TypeId) -> BoundOperators {
        let Some(Type::Class { name, .. }) = self.ctx.krate.types.get(bound) else {
            return BoundOperators::new();
        };
        let members = self.member_signatures(*name);
        members
            .iter()
            .filter_map(|(_, member)| self.ctx.krate.symbols.get(member.name))
            .filter(|method| ORDER_OPERATORS.contains(method) || *method == "__len__")
            .map(|method| (method.to_owned(), None))
            .collect()
    }

    /// Whether a value of type `ty` is ordered by its type argument.
    fn is_ordered_by_argument(&self, ty: TypeId) -> bool {
        let operators = self.operators_of(ty);
        ORDER_OPERATORS.iter().any(|order| operators.contains_key(*order))
    }

    /// Whether `ty` is a tuple or a list some items of which are ordered by a
    /// method, or raise: Rust's `<` orders the others.
    fn is_ordered_by_its_items(&self, ty: TypeId) -> bool {
        let is_nested = |item: TypeId| matches!(self.ctx.krate.types.get(item), Some(Type::Tuple(_) | Type::List(_)));
        let asks = |item: TypeId| if is_nested(item) { self.is_ordered_by_its_items(item) } else { self.orders_itself(item) };
        let has_asked = match self.ctx.krate.types.get(ty) {
            Some(Type::Tuple(items)) => items.iter().any(|item| asks(*item)),
            Some(Type::List(item)) => asks(*item),
            _ => false,
        };
        has_asked && self.orders_itself(ty)
    }

    /// Whether Python orders values of type `ty` and they answer the comparison
    /// themselves: values of an ordered type parameter, and instances of a class
    /// with an order. [`Self::is_python_orderable`] says it of the types Rust
    /// orders.
    fn orders_itself(&self, ty: TypeId) -> bool {
        !self.is_python_orderable(ty) && ["__lt__", "__gt__"].iter().any(|order| self.answers(ty, &BoundOperators::from([((*order).to_owned(), None)])))
    }

    /// `one <op> other` where the type argument of `one` answers the operator,
    /// at the type its bound says. `in_place` is the augmented assignment's
    /// form. `None` for any other operands.
    #[expect(clippy::too_many_arguments, reason = "one operation, its operands and its lowering position")]
    fn arithmetic_by_argument(&mut self, op: PythonArithmetic, in_place: bool, one: smelt_hir::ExprId, other: smelt_hir::ExprId, span: Span, body: &mut Body) -> Option<smelt_hir::ExprId> {
        use smelt_hir::PyValueOp;
        let arithmetic = op.as_method()?;
        let [method, ..] = arithmetic.methods();
        let ty = Self::expr_ty(body, one);
        let result = self.operators_of(ty).get(method).copied()?;
        // The method may be one the program writes.
        self.program_code_ran();
        // `a + b` of two values of a parameter whose operator answers `Self`.
        let is_own = result == Some(OperatorResult::Param) && Self::expr_ty(body, other) == ty;
        let any = if is_own { ty } else { self.intern_type(Type::PyValue) };
        let answer = body.push_expr(HirExpr { kind: ExprKind::PyValueCall { op: if in_place { PyValueOp::InPlace(arithmetic) } else { PyValueOp::Arithmetic(arithmetic) }, left: one, right: other }, ty: any, span });
        Some(Self::answered_at(answer, (ty, result), body))
    }

    /// `len(value)` or `abs(value)`, answered by the type argument of `value`.
    fn measured_by_argument(&mut self, measure: smelt_hir::PyValueMeasure, value: smelt_hir::ExprId, span: Span, body: &mut Body) -> Option<smelt_hir::ExprId> {
        let ty = Self::expr_ty(body, value);
        let method = match measure {
            smelt_hir::PyValueMeasure::Len => "__len__",
            smelt_hir::PyValueMeasure::Abs => "__abs__",
            smelt_hir::PyValueMeasure::Neg => "__neg__",
            smelt_hir::PyValueMeasure::Pos => "__pos__",
            smelt_hir::PyValueMeasure::Invert => "__invert__",
            smelt_hir::PyValueMeasure::Int => "__int__",
            smelt_hir::PyValueMeasure::Float => "__float__",
        };
        let result = self.operators_of(ty).get(method).copied()?;
        // The method may be one the program writes.
        self.program_code_ran();
        let measured = self.intern_type(measure.answer());
        let answer = body.push_expr(HirExpr { kind: ExprKind::PyValueMeasured { measure, value }, ty: measured, span });
        Some(Self::answered_at(answer, (ty, result), body))
    }

    /// `answer`, what the type argument of `param` answers, at the type
    /// `result` its bound says.
    fn answered_at(answer: smelt_hir::ExprId, (param, result): (TypeId, Option<OperatorResult>), body: &mut Body) -> smelt_hir::ExprId {
        let target = match result {
            Some(OperatorResult::Param) => param,
            Some(OperatorResult::Type(ty)) => ty,
            None => return answer,
        };
        if Self::expr_ty(body, answer) == target {
            return answer;
        }
        let span = Self::expr_span(body, answer);
        body.push_expr(HirExpr { kind: ExprKind::PyValueRead { value: answer, target, can_fail: true }, ty: target, span })
    }

    /// Whether a value of type `ty` answers every one of `operators` itself.
    /// One that does not takes a copy of the function.
    fn answers(&self, ty: TypeId, operators: &BoundOperators) -> bool {
        let is_answered = |parts: &[TypeId]| parts.iter().all(|part| self.answers(*part, operators));
        match self.ctx.krate.types.get(ty) {
            Some(Type::PyInt | Type::PyStr | Type::Bool) => true,
            // A set of a type parameter takes no `float`.
            Some(Type::Float) => !operators.contains_key("__hash__"),
            Some(Type::List(item) | Type::Set(item)) => is_answered(&[*item]),
            Some(Type::Dict(key, value)) => is_answered(&[*key, *value]),
            Some(Type::Tuple(items)) => is_answered(items),
            // What it holds when it runs answers, or raises Python's `TypeError`.
            Some(Type::PyValue | Type::None(_)) => !operators.contains_key("__hash__"),
            Some(Type::Union(members)) => !operators.contains_key("__hash__") && is_answered(members),
            Some(Type::Optional(inner, _)) => !operators.contains_key("__hash__") && is_answered(&[*inner]),
            Some(Type::TypeParam { .. }) => {
                let own = self.operators_of(ty);
                self.value_bound(ty).is_some() || operators.keys().all(|operator| own.contains_key(operator))
            }
            Some(&Type::Class { name, ref args }) => args.is_empty() && self.class_answers(name, operators),
            _ => false,
        }
    }

    /// Whether the class `name` of the program answers every one of `operators`
    /// with methods the code generator gives its values
    /// (`emitter::python_operators`).
    fn class_answers(&self, name: Symbol, operators: &BoundOperators) -> bool {
        let Some(class) = self.ctx.krate.symbols.source(name) else {
            return false;
        };
        let program = &self.program_classes;
        if self.protocol_members(name).is_some() || !program.sketches.contains_key(class) {
            return false;
        }
        let members = self.member_signatures(name);
        let answered = |operator: &str| members.iter().find(|(_, member)| self.ctx.krate.symbols.get(member.name) == Some(operator)).map(|(_, member)| (member.params.len(), self.ctx.krate.types.get(member.return_ty)));
        // Where the classes of the operands say which one is asked, a method
        // chooses it.
        let is_chosen = |order: &OrderMethods| program.function_giver(class, order.own).is_none() || program.right_asked_first(class, class, order.reflected).is_empty() || answered(order.chosen).is_some();
        let orders = operators.keys().any(|operator| ORDER_OPERATORS.contains(&operator.as_str()));
        operators.keys().all(|operator| match operator.as_str() {
            order if ORDER_OPERATORS.contains(&order) => {
                let chosen = ORDERS.iter().find(|written| written.own == order).map_or(order, |written| written.chosen);
                [order, chosen].iter().any(|method| answered(method) == Some((1, Some(&Type::Bool))))
            }
            "__len__" => answered("__len__") == Some((0, Some(&Type::PyInt))),
            "__abs__" => answered("__abs__").is_some_and(|(params, _)| params == 0),
            "__add__" => program.function_giver(class, "__add__").is_some(),
            "__sub__" | "__mul__" | "__truediv__" => false,
            _ => true,
        }) && (!orders || ORDERS.iter().all(is_chosen))
    }

    /// The constraint the declaration of the type parameter `name` carries.
    fn declared_constraint(&self, name: &str) -> Option<TypeId> {
        match self.param_bounds.get(name)?.carried.as_ref()? {
            CarriedBound::Members(bound) => Some(*bound),
            CarriedBound::Operators(_) | CarriedBound::Value(_) => None,
        }
    }

    /// Write the bounds that `params`, type parameters of the function being
    /// lowered, have there.
    fn write_bounds(&self, params: &mut [ruff_python_ast::TypeParam]) {
        for param in params {
            if let ruff_python_ast::TypeParam::TypeVar(variable) = param
                && let Some(bound) = self.param_bounds.get(variable.name.as_str())
            {
                variable.bound = Some(Box::new(bound.written.clone()));
            }
        }
    }

    /// Whether a parameter with `facts` takes a `found` without being made
    /// concrete: it is an instance of the class that bounds it, has the members
    /// of the protocol, or answers its operators.
    fn keeps_its_bound(&mut self, facts: &TypeParamFacts, found: Option<TypeId>) -> bool {
        let Some(carried) = self.carried_by(facts) else {
            return false;
        };
        let Some(given) = found else {
            return true;
        };
        match carried {
            CarriedBound::Members(bound) => self.has_members_of(bound, given) && self.answers(given, &self.member_operators(bound)),
            CarriedBound::Operators(operators) => self.answers(given, &operators),
            CarriedBound::Value(bound) => self.value_bound(given) == Some(bound) || matches!(self.ctx.krate.types.get(given), Some(Type::PyInt | Type::Float | Type::PyStr | Type::Bool)),
        }
    }

    /// Whether `given` is an instance of the class `bound`, has the members of
    /// the protocol, or is a type parameter bounded by it.
    fn has_members_of(&mut self, bound: TypeId, given: TypeId) -> bool {
        if let Some(Type::TypeParam { .. }) = self.ctx.krate.types.get(given) {
            return self.bound_of(given) == Some(bound);
        }
        let (Some(&Type::Class { name: wanted, .. }), Some(&Type::Class { name, ref args })) = (self.ctx.krate.types.get(bound), self.ctx.krate.types.get(given)) else {
            return false;
        };
        args.is_empty() && (name == wanted || self.class_extends(name, wanted) || self.structurally_conforms(bound, given))
    }
}
