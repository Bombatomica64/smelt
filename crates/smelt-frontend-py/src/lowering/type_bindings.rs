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

/// An argument of a call whose type parameters are being solved.
#[derive(Clone, Copy)]
enum CallArgument<'call> {
    /// An expression that has a type of its own.
    Lowered(smelt_hir::ExprId),
    /// A lambda for a callable that mentions a parameter yet to be bound.
    Lambda(&'call ruff_python_ast::ExprLambda),
}

impl CallArgument<'_> {
    /// The lowered expression, unless the argument is a waiting lambda.
    const fn lowered(self) -> Option<smelt_hir::ExprId> {
        match self {
            Self::Lowered(expr) => Some(expr),
            Self::Lambda(_) => None,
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
            let binding = exact.or_else(|| self.common_type(&lower)).or(upper).or(absent);
            if let Some(binding_ty) = binding {
                instantiation.bound.insert(param, binding_ty);
            }
        }
    }

    /// The type every value of one of `types` has: the one that accepts all the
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
            if arms.iter().any(|arm| self.is_value_of(*ty, *arm)) {
                continue;
            }
            arms.retain(|arm| !self.is_value_of(*arm, *ty));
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
    /// representation kept: the same type, an arm or some of the arms of the
    /// union or optional `target`, or a subclass instance (the code generator upcasts it to the
    /// base's handle, as it does for `b: Base = Leaf()`).
    fn is_value_of(&self, value: TypeId, target: TypeId) -> bool {
        if value == target {
            return true;
        }
        let types = &self.ctx.krate.types;
        match (types.get(target), types.get(value)) {
            (Some(Type::Optional(inner, _)), Some(Type::Optional(held, _))) => self.is_value_of(*held, *inner),
            (Some(Type::Optional(inner, _)), value_ty) => {
                value_ty.is_some_and(Type::is_bare_absent) || self.is_value_of(value, *inner)
            }
            (Some(Type::Union(arms)), Some(Type::Union(held))) => held.iter().all(|arm| arms.contains(arm)),
            (Some(Type::Union(arms)), _) => arms.contains(&value),
            (
                Some(Type::Class { name: base, args: base_args }),
                Some(Type::Class { name: leaf, args: leaf_args }),
            ) => base_args.is_empty() && leaf_args.is_empty() && self.class_extends(*leaf, *base),
            _ => false,
        }
    }
}
