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

impl ModuleBuilder<'_> {
    /// `ty`, a type written in the instantiated declaration, with each bound
    /// parameter replaced by its binding.
    fn instantiate(&mut self, ty: TypeId, instantiation: &Instantiation) -> TypeId {
        if instantiation.bound.is_empty() {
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

    /// Whether `ty`, written in the instantiated declaration, still mentions a
    /// parameter `instantiation` has not bound.
    fn mentions_unbound(&self, ty: TypeId, instantiation: &Instantiation) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::TypeParam { name }) => {
                instantiation.params.contains(name) && instantiation.binding(*name).is_none()
            }
            Some(kind) => kind.children().any(|child| self.mentions_unbound(child, instantiation)),
            None => false,
        }
    }

    /// Record what matching `declared` (written in the instantiated
    /// declaration) against `supplied` says about its parameters.
    ///
    /// The walk descends where the two types have one shape; where they do
    /// not, nothing is learned and the later argument check decides.
    fn collect_type_evidence(
        &self,
        declared: TypeId,
        supplied: TypeId,
        position: EvidencePosition,
        instantiation: &mut Instantiation,
    ) {
        let types = &self.ctx.krate.types;
        let (Some(declared_ty), Some(supplied_ty)) = (types.get(declared), types.get(supplied)) else {
            return;
        };
        if let Some((item, held)) = self.immutable_items_beside(declared, supplied) {
            for part in held {
                self.collect_type_evidence(item, part, position, instantiation);
            }
            return;
        }
        match (declared_ty, supplied_ty) {
            (Type::TypeParam { name }, _) => {
                if instantiation.params.contains(name) {
                    instantiation.found.push((*name, position, supplied));
                }
            }
            (Type::Optional(declared_item, _), Type::Optional(supplied_item, _)) => {
                self.collect_type_evidence(*declared_item, *supplied_item, position, instantiation);
            }
            (Type::Optional(declared_item, _), absent) if absent.is_bare_absent() => {
                if let Some(Type::TypeParam { name }) = types.get(*declared_item)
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
            _ => {}
        }
    }

    /// Bind each parameter the evidence speaks about.
    ///
    /// A mutable container fixes its element type; otherwise the binding is
    /// the common type of the values passed in (`common_type`), and a parameter only a callback
    /// receives is what that callback accepts. Evidence the binding does not
    /// satisfy is not dropped: the argument it came from then fails the check
    /// against its instantiated parameter.
    fn solve_type_evidence(&self, instantiation: &mut Instantiation) {
        for param in instantiation.params.clone() {
            let at = |wanted: EvidencePosition| {
                instantiation
                    .found
                    .iter()
                    .filter(|(name, position, _)| *name == param && *position == wanted)
                    .map(|(_, _, ty)| *ty)
                    .collect::<Vec<_>>()
            };
            let absent = instantiation.absent.iter().find(|(name, _)| *name == param);
            let binding = at(EvidencePosition::Exact)
                .first()
                .copied()
                .or_else(|| self.common_type(&at(EvidencePosition::Lower)))
                .or_else(|| at(EvidencePosition::Upper).first().copied())
                .or_else(|| absent.map(|(_, ty)| *ty));
            if let Some(binding_ty) = binding {
                instantiation.bound.insert(param, binding_ty);
            }
        }
    }

    /// The one of `types` that every other is a value of: the base beside a
    /// class extending it, `int | None` beside `int`. The first when there is
    /// none, which the argument that disagrees with it then fails against.
    ///
    /// `ty` would join `1` and `"x"` to the new union `int | str`; only a union
    /// one of the arguments already has is found here.
    fn common_type(&self, types: &[TypeId]) -> Option<TypeId> {
        types
            .iter()
            .copied()
            .find(|candidate| types.iter().all(|ty| self.is_value_of(*ty, *candidate)))
            .or_else(|| types.first().copied())
    }

    /// Whether a value of type `value` is one of type `target` with its own
    /// representation kept: the same type, an arm of the union or optional
    /// `target`, a `bool` where an `int` is wanted, or a subclass instance (the
    /// code generator upcasts it to the base's handle, as it does for
    /// `b: Base = Leaf()`). A union is one when each of its arms is, with the
    /// representation the arm already has.
    pub(crate) fn is_value_of(&self, value: TypeId, target: TypeId) -> bool {
        if value == target {
            return true;
        }
        let types = &self.ctx.krate.types;
        match (types.get(target), types.get(value)) {
            // Anything goes into an `Any`, and an `Any` is accepted anywhere
            // and checked where it is read ([`Self::at_dynamic_slot`]).
            (Some(Type::PyValue), _) | (_, Some(Type::PyValue)) => true,
            // A `bool` is an `int`, and either one goes where a `float` is
            // declared, as the `float` it equals ([`Self::number_at_slot`]).
            (Some(Type::PyInt), Some(Type::Bool)) | (Some(Type::Float), Some(Type::Bool | Type::PyInt)) => true,
            (Some(Type::Optional(inner, _)), value_ty) => {
                value_ty.is_some_and(Type::is_bare_absent)
                    || self.is_value_of(value, *inner)
                    || matches!(value_ty, Some(Type::Optional(payload, _))
                        if self.converts_parts(*payload, *inner) && self.is_value_of(*payload, *inner))
            }
            // A tuple is one when each of its items is. Asked before the next
            // arm, which one `int` at a `float` is enough for, whatever the
            // other items are.
            (Some(Type::Tuple(slots)), Some(Type::Tuple(items))) => {
                slots.len() == items.len() && items.iter().zip(slots).all(|(item, slot)| self.is_value_of(*item, *slot))
            }
            _ if self.converts_parts(value, target) => true,
            (target_ty, Some(Type::Union(arms))) => arms.iter().all(|arm| {
                let widens = self.number_part(target, *arm).is_some() && target_ty != Some(&Type::Float);
                !widens && self.is_value_of(*arm, target)
            }),
            (Some(Type::Union(arms)), _) => arms.iter().any(|arm| self.is_value_of(value, *arm)),
            (
                Some(Type::Class { name: base, args: base_args }),
                Some(Type::Class { name: leaf, args: leaf_args }),
            ) => base_args.is_empty() && leaf_args.is_empty() && self.class_extends(*leaf, *base),
            _ => false,
        }
    }

    /// Whether a value of type `value` equals an item of type `item` exactly
    /// when the two are the same once converted. An `int` among `float`s is
    /// not: `2**53 + 1` rounds to a `float` it does not equal.
    pub(crate) fn is_same_item(&self, value: TypeId, item: TypeId) -> bool {
        self.is_value_of(value, item) && !self.has_int_at_float(value, item)
    }

    /// Whether a value of type `needle` can be looked up among items of type
    /// `item`: it is one, or it is an optional of one, whose `None` is no item.
    pub(crate) fn is_lookup_of(&self, needle: TypeId, item: TypeId) -> bool {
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

    /// `value`, with each `int` and `bool` of it as the `float` a slot of type
    /// `slot` declares; the code generator converts everything else.
    pub(crate) fn float_at_slot(&mut self, value: smelt_hir::ExprId, slot: TypeId, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        if self.converts_parts(Self::expr_ty(body, value), slot) {
            return self.numbers_at_slot(value, slot, body);
        }
        Ok(value)
    }
}
