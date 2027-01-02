// Instantiating a generic declaration at one use of it.
//
// A type parameter belongs to the declaration that lists it: the `T` of
// `def check(value: T, pred: Callable[[T], bool])` is another parameter than
// the `T` of a function that calls it, or of a generic function passed to it,
// even when all three come from one module `TypeVar`. Each use of a generic
// declaration therefore solves its own `Instantiation`, over that
// declaration's parameters alone, and only types written in the declaration
// are read through it (`instantiate`). A type from anywhere else (an argument's
// type, a callback's own signature) is an answer, never rewritten.
//
// Behavioral requirement: a call type-checks exactly when each argument is
// assignable to its parameter with every occurrence of `T`, inside callables
// and containers too, replaced by one binding; a disagreement is refused.
// Type requirement: the binding is a type the arguments have, never an erased
// one; an argument of a narrower type enters the call at the binding.

/// What one use of a generic declaration binds its type parameters to.
#[derive(Debug, Clone, Default)]
struct Instantiation {
    /// The parameters the declaration lists.
    params: Vec<Symbol>,
    /// The parameters bound so far.
    bound: HashMap<Symbol, TypeId>,
    /// Each type this use supplies at an occurrence of a parameter, in
    /// argument order.
    found: Vec<(Symbol, EvidencePosition, TypeId)>,
    /// Parameters of a `T | None` that was passed a `None`, which says nothing
    /// about `T` while anything else does.
    absent: Vec<(Symbol, TypeId)>,
    /// What the slot the result goes in says of a parameter, and whether that
    /// slot takes no other type.
    wanted: Vec<(Symbol, TypeId, bool)>,
}

impl Instantiation {
    /// An instantiation of a declaration listing `params`, none bound yet.
    fn new(params: Vec<Symbol>) -> Self {
        Self { params, ..Self::default() }
    }

    /// The binding of `param`, when the declaration lists it and it is bound.
    fn binding(&self, param: Symbol) -> Option<TypeId> {
        self.bound.get(&param).copied()
    }
}

/// How a parameter's occurrence relates its binding to the type found there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EvidencePosition {
    /// The binding must accept the type: a value of it is passed in.
    Lower,
    /// The binding must be the type: a mutable container's element.
    Exact,
    /// The type must accept the binding: a callback's parameter.
    Upper,
}

/// An argument of a call whose type parameters are being solved.
#[derive(Clone)]
enum CallArgument<'call> {
    /// An expression that has a type of its own.
    Lowered(smelt_hir::ExprId),
    /// A lambda for a callable that mentions a parameter yet to be bound.
    Lambda(&'call ruff_python_ast::ExprLambda),
    /// A display with an empty container in it, typed by its slot alone.
    Waiting(&'call Expr),
    /// A class, builtin or method for such a callable.
    Reference(Box<CallableReference>),
}

impl CallArgument<'_> {
    /// The lowered expression, unless the argument is a waiting lambda.
    const fn lowered(&self) -> Option<smelt_hir::ExprId> {
        match self {
            Self::Lowered(expr) => Some(*expr),
            Self::Lambda(_) | Self::Waiting(_) | Self::Reference(_) => None,
        }
    }

    /// The lambda still to be lowered.
    const fn lambda(&self) -> Option<&ruff_python_ast::ExprLambda> {
        match self {
            Self::Lowered(_) | Self::Waiting(_) => None,
            Self::Lambda(lambda) => Some(lambda),
            Self::Reference(reference) => Some(&reference.lambda),
        }
    }

    /// The types the callable declares that it takes.
    fn takes(&self) -> Option<&[TypeId]> {
        match self {
            Self::Reference(reference) => reference.takes.as_deref(),
            Self::Lowered(_) | Self::Waiting(_) | Self::Lambda(_) => None,
        }
    }
}

impl EvidencePosition {
    /// The position inside a callable's parameter list.
    const fn flipped(self) -> Self {
        match self {
            Self::Lower => Self::Upper,
            Self::Exact => Self::Exact,
            Self::Upper => Self::Lower,
        }
    }
}

/// Whose type parameters the members a protocol and a class share are asked about.
#[derive(Clone, Copy)]
enum Sought {
    /// Those of the protocol an instance is given for.
    Protocol,
    /// Those of the class a value held at the protocol was found to be of.
    Class,
}

impl ModuleBuilder<'_> {
    /// `ty`, a type written in the instantiated declaration, with each bound
    /// parameter replaced by its binding.
    fn instantiate(&mut self, ty: TypeId, instantiation: &Instantiation) -> TypeId {
        if instantiation.bound.is_empty() || self.ctx.krate.types.is_closed_recursion(ty) {
            return ty;
        }
        let Some(kind) = self.ctx.krate.types.get(ty).cloned() else {
            return ty;
        };
        if let Type::TypeParam { name } = kind {
            return instantiation.binding(name).unwrap_or(ty);
        }
        let Some(rebuilt) = kind.try_map_children(|child| Some(self.instantiate(child, instantiation))) else {
            return ty;
        };
        if rebuilt == kind {
            return ty;
        }
        match rebuilt {
            // Python has one `None`: `T | None` at `T = int | None` is
            // `int | None`.
            Type::Optional(inner, absence) => {
                smelt_hir::type_normalize::optional_with(&mut self.ctx.krate.types, inner, absence)
            }
            // `T | int` at `T = float | None` is `float | int | None`, an
            // optional of the union, as an annotation spells it.
            Type::Union(arms) => {
                let absence = self.without_none(&arms);
                let present = absence.as_ref().map_or(arms, |(_, present)| present.clone());
                let raw_union = self.intern_type(Type::Union(present));
                let union = smelt_hir::type_normalize::normalize_type(
                    &mut self.ctx.krate.types,
                    raw_union,
                    smelt_hir::type_normalize::NormalizeOptions::default(),
                );
                match absence {
                    Some((absent, _)) => {
                        smelt_hir::type_normalize::optional_with(&mut self.ctx.krate.types, union, absent)
                    }
                    None => union,
                }
            }
            other => self.intern_type(other),
        }
    }

    /// `arms` with `None` taken out of them, a `None` arm and the `None` of an
    /// optional one, and the absence it is. `None` when no arm admits it.
    fn without_none(&self, arms: &[TypeId]) -> Option<(smelt_hir::Absence, Vec<TypeId>)> {
        let mut found = None;
        let mut present = Vec::with_capacity(arms.len());
        for arm in arms {
            match self.ctx.krate.types.get(*arm) {
                Some(Type::None(absence)) => found = Some(*absence),
                Some(Type::Optional(inner, absence)) => {
                    found = Some(*absence);
                    present.push(*inner);
                }
                _ => present.push(*arm),
            }
        }
        found.map(|absence| (absence, present))
    }

    /// The type of a generic call's value: `declared`, the callee's return
    /// type, under what its arguments `solved`.
    ///
    /// A parameter no argument speaks about is what the `slot` the value goes
    /// in says (`e: Seq[int] = Seq.empty()`), as for a construction. An
    /// instance of a class still open then is one of no static type, as
    /// `Stack()` is.
    fn call_result(&mut self, declared: TypeId, mut solved: Instantiation, slot: Option<TypeId>, span: Span) -> TypeId {
        if !self.mentions_unbound(declared, &solved) {
            return self.instantiate(declared, &solved);
        }
        let class = match self.ctx.krate.types.get(declared) {
            Some(Type::Class { name, .. }) => Some(*name),
            _ => None,
        };
        let taken = match (class, slot) {
            (Some(name), Some(slot_ty)) => self.slot_of_class(slot_ty, name),
            _ => slot.filter(|slot_ty| !self.holds_free_type_param(*slot_ty)),
        };
        let mut open = Instantiation::new(solved.params.iter().copied().filter(|param| solved.binding(*param).is_none()).collect());
        if let Some(slot_ty) = taken {
            self.collect_type_evidence(declared, slot_ty, EvidencePosition::Exact, &mut open);
            self.solve_type_evidence(&mut open);
        }
        if let Some(name) = class {
            let owner = self.ctx.krate.symbols.get(name).unwrap_or_default().to_owned();
            for param in open.params.clone() {
                if open.binding(param).is_none() {
                    let unknown = self.python_value(smelt_hir::ErasureReason::UnfilledGeneric, span, &owner);
                    open.bound.insert(param, unknown);
                }
            }
        }
        solved.bound.extend(open.bound);
        self.instantiate(declared, &solved)
    }

    /// Whether `ty`, written in the instantiated declaration, still mentions a
    /// parameter `instantiation` has not bound.
    fn mentions_unbound(&self, ty: TypeId, instantiation: &Instantiation) -> bool {
        self.ctx.krate.types.holds(ty, |kind| {
            kind.param().is_some_and(|name| instantiation.params.contains(&name) && instantiation.binding(name).is_none())
        })
    }

    /// Record what matching `declared` (written in the instantiated
    /// declaration) against `supplied` says about its parameters.
    ///
    /// The walk descends where the two types have one shape; where they do
    /// not, nothing is learned and the later argument check decides.
    fn collect_type_evidence(
        &mut self,
        declared: TypeId,
        supplied: TypeId,
        position: EvidencePosition,
        instantiation: &mut Instantiation,
    ) {
        let types = &self.ctx.krate.types;
        let (Some(declared_ty), Some(supplied_ty)) = (types.get(declared).cloned(), types.get(supplied).cloned()) else {
            return;
        };
        match (&declared_ty, &supplied_ty) {
            (Type::TypeParam { name }, _) => {
                if instantiation.params.contains(name) {
                    instantiation.found.push((*name, position, supplied));
                }
            }
            (Type::Optional(declared_item, _), Type::Optional(supplied_item, _)) => {
                self.collect_type_evidence(*declared_item, *supplied_item, position, instantiation);
            }
            (Type::Optional(declared_item, _), absent) if absent.is_bare_absent() => {
                if let Some(Type::TypeParam { name }) = self.ctx.krate.types.get(*declared_item)
                    && instantiation.params.contains(name)
                {
                    instantiation.absent.push((*name, supplied));
                }
            }
            (Type::Optional(declared_item, _), _) => {
                self.collect_type_evidence(*declared_item, supplied, position, instantiation);
            }
            (Type::List(declared_item), Type::List(supplied_item)) | (Type::Set(declared_item), Type::Set(supplied_item)) => {
                self.collect_type_evidence(*declared_item, *supplied_item, EvidencePosition::Exact, instantiation);
            }
            (Type::Dict(declared_key, declared_value), Type::Dict(supplied_key, supplied_value))
            | (Type::JsMap(declared_key, declared_value), Type::JsMap(supplied_key, supplied_value)) => {
                self.collect_type_evidence(*declared_key, *supplied_key, EvidencePosition::Exact, instantiation);
                self.collect_type_evidence(*declared_value, *supplied_value, EvidencePosition::Exact, instantiation);
            }
            (Type::Future(declared_item), Type::Future(supplied_item)) => {
                self.collect_type_evidence(*declared_item, *supplied_item, position, instantiation);
            }
            (Type::Tuple(declared_items), Type::Tuple(supplied_items)) if declared_items.len() == supplied_items.len() => {
                for (declared_item, supplied_item) in declared_items.iter().zip(supplied_items) {
                    self.collect_type_evidence(*declared_item, *supplied_item, position, instantiation);
                }
            }
            (
                Type::Generator { is_async, yield_ty, return_ty, next_ty },
                Type::Generator { is_async: supplied_async, yield_ty: supplied_yield, return_ty: supplied_return, next_ty: supplied_next },
            ) if is_async == supplied_async => {
                self.collect_type_evidence(*yield_ty, *supplied_yield, position, instantiation);
                self.collect_type_evidence(*return_ty, *supplied_return, position, instantiation);
                self.collect_type_evidence(*next_ty, *supplied_next, position.flipped(), instantiation);
            }
            (Type::Function(declared_fn), Type::Function(supplied_fn)) if declared_fn.params.len() == supplied_fn.params.len() => {
                for (declared_param, supplied_param) in declared_fn.params.iter().zip(&supplied_fn.params) {
                    self.collect_type_evidence(*declared_param, *supplied_param, position.flipped(), instantiation);
                }
                self.collect_type_evidence(declared_fn.return_ty, supplied_fn.return_ty, position, instantiation);
            }
            // The items of a tuple of a written length for one of any length.
            (Type::Class { .. }, Type::Tuple(items)) if let Some(item) = self.any_length_item(declared) => {
                for supplied_item in items {
                    self.collect_type_evidence(item, *supplied_item, position, instantiation);
                }
            }
            // A value that no arm without parameters takes is of the one arm
            // of its kind: a function given for `str | Callable[[T], bool]`.
            (Type::Union(arms), _) if !matches!(supplied_ty, Type::Union(_)) && !arms.contains(&supplied) => {
                let is_of_kind = |arm: &&TypeId| match (self.ctx.krate.types.get(**arm), &supplied_ty) {
                    (Some(Type::Class { name, .. }), Type::Class { name: given, .. }) => name == given,
                    (Some(Type::Class { .. }), Type::Tuple(_)) => self.any_length_item(**arm).is_some(),
                    (Some(ty), _) => std::mem::discriminant(ty) == std::mem::discriminant(&supplied_ty),
                    (None, _) => false,
                };
                let mut alike = arms.iter().filter(is_of_kind).copied();
                if let (Some(arm), other) = (alike.next(), alike.next()) {
                    if other.is_none() {
                        self.collect_type_evidence(arm, supplied, position, instantiation);
                    }
                } else if self.is_range(supplied) {
                    // It is given as the list of its numbers.
                    let numbers = self.viewed_type(supplied);
                    self.collect_type_evidence(declared, numbers, position, instantiation);
                }
            }
            // An instance can store what a parameter of its class types, as a
            // list can.
            (Type::Class { name, args }, Type::Class { .. }) => {
                let Some(seen) = self.arguments_at(supplied, *name) else {
                    self.collect_protocol_evidence(declared, supplied, instantiation);
                    return;
                };
                for (declared_arg, supplied_arg) in args.iter().zip(seen) {
                    self.collect_type_evidence(*declared_arg, supplied_arg, EvidencePosition::Exact, instantiation);
                }
            }
            _ => {}
        }
    }

    /// Record what the members of `supplied`, an instance given where the
    /// protocol `declared` is asked for, say about the parameters.
    fn collect_protocol_evidence(&mut self, declared: TypeId, supplied: TypeId, instantiation: &mut Instantiation) {
        self.collect_member_evidence((declared, supplied), Sought::Protocol, instantiation);
    }

    /// Record what the members that the types `protocol` and `class` have in common
    /// say about the parameters of the one that is `sought`.
    fn collect_member_evidence(&mut self, (declared, supplied): (TypeId, TypeId), sought: Sought, instantiation: &mut Instantiation) {
        let types = &self.ctx.krate.types;
        let (Some(&Type::Class { name: protocol, .. }), Some(&Type::Class { name: value, .. })) = (types.get(declared), types.get(supplied)) else {
            return;
        };
        let Some((methods, attributes)) = self.protocol_members(protocol) else {
            return;
        };
        let own = self.member_signatures(value);
        let mut pairs = Vec::new();
        for (owner, wanted) in &methods {
            let Some((writer, found)) = own.iter().find(|(_, signature)| signature.name == wanted.name && signature.params.len() == wanted.params.len()) else {
                continue;
            };
            for (wanted_param, given) in wanted.params.iter().zip(&found.params) {
                pairs.push((self.member_type(declared, *owner, wanted_param.ty), self.member_type(supplied, *writer, *given), EvidencePosition::Upper));
            }
            pairs.push((self.member_type(declared, *owner, wanted.return_ty), self.member_type(supplied, *writer, found.return_ty), EvidencePosition::Lower));
        }
        for (owner, field) in &attributes {
            let read = self.member_type(declared, *owner, field.ty);
            if let Ok(stored) = self.field_type(supplied, field.name) {
                pairs.push((read, stored, EvidencePosition::Lower));
            }
        }
        for (asked, answered, position) in pairs {
            match sought {
                Sought::Protocol => self.collect_type_evidence(asked, answered, position, instantiation),
                Sought::Class => self.collect_type_evidence(answered, asked, EvidencePosition::Exact, instantiation),
            }
        }
    }

    /// Record what the slot of type `slot`, where a result declared `returned`
    /// goes, says about the parameters. A slot of no static type says nothing.
    fn collect_destination(&mut self, returned: TypeId, slot: TypeId, instantiation: &mut Instantiation) {
        let mut said = Instantiation::new(instantiation.params.clone());
        self.collect_type_evidence(returned, slot, EvidencePosition::Lower, &mut said);
        for (param, position, ty) in said.found {
            if !self.holds_python_value(ty) {
                instantiation.wanted.push((param, ty, position == EvidencePosition::Exact));
            }
        }
    }

    /// The type the destination gives `param`: of an exact slot when every type
    /// of `passed` goes into it, or of any slot when nothing was passed.
    fn wanted_type(&mut self, param: Symbol, passed: &[TypeId], instantiation: &Instantiation) -> Option<TypeId> {
        instantiation.wanted.iter().filter(|(name, ..)| *name == param).find_map(|&(_, ty, exact)| {
            let fits = (exact || passed.is_empty()) && passed.iter().all(|given| self.is_value_of(*given, ty));
            fits.then_some(ty)
        })
    }

    /// Bind each parameter the evidence speaks about.
    ///
    /// A mutable container fixes its element type; otherwise the binding is
    /// the common type of the values passed in (`common_type`), and a parameter only a callback
    /// receives is what that callback accepts. Evidence the binding does not
    /// satisfy is not dropped: the argument it came from then fails the check
    /// against its instantiated parameter.
    fn solve_type_evidence(&mut self, instantiation: &mut Instantiation) {
        for param in instantiation.params.clone() {
            let at = |wanted: EvidencePosition| {
                instantiation
                    .found
                    .iter()
                    .filter(|(name, position, _)| *name == param && *position == wanted)
                    .map(|(_, _, ty)| *ty)
                    .collect::<Vec<_>>()
            };
            let exact = at(EvidencePosition::Exact).first().copied();
            let lower = at(EvidencePosition::Lower);
            let upper = at(EvidencePosition::Upper).first().copied();
            let absent = instantiation.absent.iter().find(|(name, _)| *name == param).map(|(_, ty)| *ty);
            let wanted = if exact.is_some() || lower.is_empty() && upper.is_some() {
                None
            } else {
                self.wanted_type(param, &lower, instantiation)
            };
            let binding = exact.or(wanted).or_else(|| self.common_type(&lower)).or(upper).or(absent);
            if let Some(binding_ty) = binding {
                instantiation.bound.insert(param, binding_ty);
            }
        }
    }

    /// The type every value of one of `types` keeps in: the one that accepts all the
    /// others (the base beside a class extending it, `int | None` beside
    /// `int`), else the union of those no other accepts, as a type checker
    /// joins `1` and `"x"` to `int | str`.
    ///
    /// An untyped value has no arm to be: the first type stands, and the
    /// argument that disagrees with it then fails its check.
    fn common_type(&mut self, types: &[TypeId]) -> Option<TypeId> {
        let first = *types.first()?;
        let mut arms: Vec<TypeId> = Vec::new();
        for ty in types {
            if arms.iter().any(|arm| self.is_kept_at(*ty, *arm)) {
                continue;
            }
            arms.retain(|arm| !self.is_kept_at(*arm, *ty));
            arms.push(*ty);
        }
        // `None` is the absence of the joined type, not an arm of it.
        if arms.len() > 1
            && let Some((absence, present)) = self.without_none(&arms)
        {
            let joined = self.common_type(&present)?;
            return Some(smelt_hir::type_normalize::optional_with(&mut self.ctx.krate.types, joined, absence));
        }
        if let [only] = arms.as_slice() {
            return Some(*only);
        }
        if arms.iter().any(|arm| matches!(self.ctx.krate.types.get(*arm), Some(Type::Unknown | Type::Never) | None)) {
            return Some(first);
        }
        let union = self.intern_type(Type::Union(arms));
        Some(smelt_hir::type_normalize::normalize_type(
            &mut self.ctx.krate.types,
            union,
            smelt_hir::type_normalize::NormalizeOptions::default(),
        ))
    }

    /// Whether a value of type `value` is one of type `target` with its own
    /// representation kept: the same type, an arm of the union or optional
    /// `target`, a `bool` where an `int` is wanted, or a subclass instance (the
    /// code generator upcasts it to the base's handle, as it does for
    /// `b: Base = Leaf()`). A union is one when each of its arms is, with the
    /// representation the arm already has.
    pub(crate) fn is_value_of(&mut self, value: TypeId, target: TypeId) -> bool {
        if value == target || self.conforming.contains(&(target, value)) {
            return true;
        }
        let types = &self.ctx.krate.types;
        // A union that is part of itself asks this again.
        if types.is_part_of_itself(value) && types.is_part_of_itself(target) {
            self.conforming.push((target, value));
            let is_value = self.is_value_by_shape(value, target);
            self.conforming.pop();
            return is_value;
        }
        self.is_value_by_shape(value, target)
    }

    /// The rule of [`Self::is_value_of`] for two different types.
    fn is_value_by_shape(&mut self, value: TypeId, target: TypeId) -> bool {
        let types = &self.ctx.krate.types;
        let (Some(target_ty), Some(value_ty)) = (types.get(target).cloned(), types.get(value).cloned()) else {
            return false;
        };
        match (&target_ty, &value_ty) {
            // Anything goes into an `Any`, and an `Any` is accepted anywhere
            // and checked where it is read ([`Self::at_dynamic_slot`]).
            (Type::PyValue, _) | (_, Type::PyValue) => true,
            // A `bool` is an `int`, and either one goes where a `float` is
            // declared, as the `float` it equals ([`Self::number_at_slot`]).
            (Type::PyInt, Type::Bool) | (Type::Float, Type::Bool | Type::PyInt) => true,
            // So is a member of an `IntEnum`, as its number, and one of a `StrEnum`
            // where a `str` is.
            (Type::PyInt | Type::Float | Type::PyStr, Type::Class { .. }) => self.number_part(target, value).is_some(),
            (_, Type::Union(_)) if self.is_member_at_value(value, target) => true,
            (Type::Optional(inner, _), _) => {
                value_ty.is_bare_absent()
                    || self.is_value_of(value, *inner)
                    || matches!(value_ty, Type::Optional(payload, _) if self.is_value_of(payload, *inner))
            }
            // A tuple is one when each of its items is. Asked before the next
            // arm, which one `int` at a `float` is enough for, whatever the
            // other items are.
            (Type::Tuple(slots), Type::Tuple(items)) => {
                slots.len() == items.len() && items.iter().zip(slots).all(|(item, slot)| self.is_value_of(*item, *slot))
            }
            _ if self.has_int_at_float(value, target) => true,
            (_, Type::Union(arms)) => arms.iter().all(|arm| {
                let widens = self.number_part(target, *arm).is_some() && target_ty != Type::Float;
                !widens && self.is_value_of(*arm, target)
            }),
            (Type::Union(arms), _) => arms.contains(&value) || arms.iter().any(|arm| self.is_value_of(value, *arm)),
            // The object a type parameter's bound says it is ([`Self::at_class_bound`]).
            (_, Type::TypeParam { .. }) => self.bound_of(value).is_some_and(|bound| self.is_value_of(bound, target) || self.structurally_conforms(target, bound)),
            // A call that never returns has a value of any type.
            (_, Type::Never) => true,
            // A callable that takes at least what it is given and returns at
            // most what is read of it.
            (Type::Function(wanted), Type::Function(given)) => {
                // An `async def` answers an awaitable, as `Callable[.., Awaitable[T]]` says.
                let answers_future = |function: &FunctionType| matches!(self.ctx.krate.types.get(function.return_ty), Some(Type::Future(_)));
                wanted.params.len() == given.params.len()
                    && (wanted.is_async == given.is_async || answers_future(wanted) && answers_future(given))
                    && wanted.rest == given.rest
                    && wanted.params.iter().zip(&given.params).all(|(passed, taken)| self.is_value_of(*passed, *taken))
                    && self.is_value_of(given.return_ty, wanted.return_ty)
            }
            // The builtin exceptions are of one type, which an instance of a
            // user's exception class enters as the exception it is.
            (Type::Class { .. }, Type::Class { .. }) if target == self.py_exception_type() => self.user_exception_class_of(value).is_some(),
            (Type::Class { name: base, args }, Type::Class { .. }) => self.arguments_at(value, *base).as_ref() == Some(args) || self.structurally_conforms(target, value),
            _ => false,
        }
    }

    /// Whether a value of type `value` in a slot of type `target` is still the
    /// object it was: a number in a `float` slot and an `IntEnum` member in an
    /// `int` one are stored as another. An `int` keeps the `bool` it is given.
    fn is_kept_at(&mut self, value: TypeId, target: TypeId) -> bool {
        self.is_same_item(value, target) && !self.is_member_at_value(value, target)
    }

    /// Whether a value of type `value` equals an item of type `item` exactly
    /// when the two are the same once converted. An `int` among `float`s is
    /// not: `2**53 + 1` rounds to a `float` it does not equal.
    pub(crate) fn is_same_item(&mut self, value: TypeId, item: TypeId) -> bool {
        self.is_value_of(value, item) && !self.has_int_at_float(value, item)
    }

    /// Whether a value of type `needle` can be looked up among items of type
    /// `item`: it is one, or it is an optional of one, whose `None` is no item.
    pub(crate) fn is_lookup_of(&mut self, needle: TypeId, item: TypeId) -> bool {
        self.is_same_item(needle, item)
            || matches!(self.ctx.krate.types.get(needle), Some(Type::Optional(inner, _)) if *inner == item)
    }

    /// `expr` lowered as a value stored in a container whose items have type
    /// `target` (`xs.append(3)` on a `list[int | str]`), refused with
    /// `mismatch` when it is no such value. It keeps its own type here, a
    /// number in a `float` slot aside; the code generator converts it to the
    /// item's.
    fn stored_value(&mut self, expr: &Expr, target: TypeId, mismatch: &'static str, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let value = self.expression_with_hint(expr, body, Some(target))?;
        if !self.is_value_of(Self::expr_ty(body, value), target) {
            return Err(SmeltError::unsupported(self.span(expr.range()), mismatch));
        }
        self.float_at_slot(value, target, body)
    }

    /// `value`, a container, in a slot of a container of any values: the `rows` of
    /// `def add(rows: list[dict])` is the caller's own list, of whatever type its dicts
    /// are, and the caller sees what is put in it. Both names are then of one
    /// container, as where it is held as `Any`. `None` where it is a value of the
    /// slot's type already, or none that the slot takes.
    fn shared_container(&mut self, value: smelt_hir::ExprId, slot: TypeId, body: &mut Body) -> Option<smelt_hir::ExprId> {
        let given = Self::expr_ty(body, value);
        if self.is_python_value(given) || self.is_python_value(slot) || self.is_value_of(given, slot) || !self.is_shared_at(given, slot) {
            return None;
        }
        let any = self.intern_type(Type::PyValue);
        let span = Self::expr_span(body, value);
        let held = body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value }, ty: any, span });
        let kind = ExprKind::PyValueRead { value: held, target: slot, can_fail: self.holds_python_value(given) };
        Some(body.push_expr(HirExpr { kind, ty: slot, span }))
    }

    /// Whether a container of type `given` is one of type `slot` but for the parts that
    /// either says nothing of.
    fn is_shared_at(&self, given: TypeId, slot: TypeId) -> bool {
        self.is_shared_within(given, slot, &mut smelt_hir::Relation::default())
    }

    /// [`Self::is_shared_at`] inside the question `asked`.
    fn is_shared_within(&self, given: TypeId, slot: TypeId, asked: &mut smelt_hir::Relation) -> bool {
        let types = &self.ctx.krate.types;
        given == slot
            || asked.ask(types, (given, slot), |inside| match (types.get(given), types.get(slot)) {
                (Some(Type::PyValue), _) | (_, Some(Type::PyValue)) => true,
                (Some(Type::List(item)), Some(Type::List(wanted))) | (Some(Type::Set(item)), Some(Type::Set(wanted))) => self.is_shared_within(*item, *wanted, inside),
                (Some(Type::Dict(key, item)), Some(Type::Dict(wanted_key, wanted))) => self.is_shared_within(*key, *wanted_key, inside) && self.is_shared_within(*item, *wanted, inside),
                (Some(Type::Union(arms)), _) => arms.iter().all(|arm| self.is_shared_within(*arm, slot, inside)),
                (_, Some(Type::Union(arms))) => arms.iter().any(|arm| self.is_shared_within(given, *arm, inside)),
                (Some(Type::Optional(item, _)), Some(Type::Optional(wanted, _))) => self.is_shared_within(*item, *wanted, inside),
                (_, Some(Type::Optional(wanted, _))) => self.is_shared_within(given, *wanted, inside),
                _ => false,
            })
    }

    /// `value` at the type `target` it is a value of, or whose items its items are;
    /// `None` when it is neither. A container is one the caller only reads.
    fn read_at_type(&mut self, value: smelt_hir::ExprId, target: TypeId, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let given = Self::expr_ty(body, value);
        if given == target {
            return Ok(Some(value));
        }
        let kinds = (self.ctx.krate.types.get(given).cloned(), self.ctx.krate.types.get(target).cloned());
        let is_read = match kinds {
            (Some(Type::List(item)), Some(Type::List(wanted))) | (Some(Type::Set(item)), Some(Type::Set(wanted))) => self.is_value_of(item, wanted),
            (Some(Type::Dict(key, item)), Some(Type::Dict(wanted_key, wanted))) => self.is_value_of(key, wanted_key) && self.is_value_of(item, wanted),
            _ => self.is_value_of(given, target),
        };
        if !is_read {
            return Ok(None);
        }
        let held = self.float_at_slot(value, target, body)?;
        if Self::expr_ty(body, held) == target {
            return Ok(Some(held));
        }
        let span = Self::expr_span(body, held);
        Ok(Some(body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value: held }, ty: target, span })))
    }

    /// Whether a slot of type `slot` holds a value of type `given` as another one: an
    /// `int` as a `float`, a `bool` or the member of an `Enum` as the number it is.
    fn is_converted_at(&mut self, given: TypeId, slot: TypeId) -> bool {
        given != slot && (self.number_part(slot, given).is_some() || self.has_int_at_float(given, slot))
    }

    /// Two containers of one kind at one type, that of either or the one with the
    /// items of both; `None` where neither can be read so.
    fn read_together(&mut self, left: smelt_hir::ExprId, right: smelt_hir::ExprId, body: &mut Body) -> Result<Option<(smelt_hir::ExprId, smelt_hir::ExprId)>, SmeltError> {
        let (left_ty, right_ty) = (Self::expr_ty(body, left), Self::expr_ty(body, right));
        let kinds = &self.ctx.krate.types;
        let items = match (kinds.get(left_ty), kinds.get(right_ty)) {
            (Some(&Type::List(one)), Some(&Type::List(other))) => Some(([one, other], true)),
            (Some(&Type::Set(one)), Some(&Type::Set(other))) => Some(([one, other], false)),
            _ => None,
        };
        // A number that the items of the other would make another one stays what it is
        // beside them: `[1.5] + [2]` holds an `int`, `[True] + [2]` a `bool`.
        let converts = items.is_some_and(|([one, other], _)| self.is_converted_at(one, other) || self.is_converted_at(other, one));
        if !converts {
            // Items of no static type may be anything: the others go beside them.
            let is_dynamic = items.is_some_and(|([_, other], _)| self.is_python_value(other));
            if !is_dynamic && let Some(other) = self.read_at_type(right, left_ty, body)? {
                return Ok(Some((left, other)));
            }
            if let Some(one) = self.read_at_type(left, right_ty, body)? {
                return Ok(Some((one, right)));
            }
        }
        let Some((both, is_list)) = items else {
            return Ok(None);
        };
        let item = self.union_from_types(both.to_vec(), Self::expr_span(body, left))?;
        let joined = self.intern_type(if is_list { Type::List(item) } else { Type::Set(item) });
        let one = self.read_at_type(left, joined, body)?;
        Ok(one.zip(self.read_at_type(right, joined, body)?))
    }

    /// `given`, with each `int` and `bool` of it as the `float` a slot of type
    /// `slot` declares, and an `IntEnum` member as the number it does; the code generator converts everything else.
    pub(crate) fn float_at_slot(&mut self, given: smelt_hir::ExprId, slot: TypeId, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let is_member = self.is_member_at_value(Self::expr_ty(body, given), slot);
        let value = if is_member { self.member_value(given, body) } else { given };
        if self.has_int_at_float(Self::expr_ty(body, value), slot) {
            return self.numbers_at_slot(value, slot, body);
        }
        Ok(value)
    }
}
