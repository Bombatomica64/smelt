// Attributes an instance may be left without: `side: float` with no value.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// A declaration without a value gives the instance nothing. When building an
// instance of the class, or of one related to it, can end without the attribute
// or look for it before it is there (`construction_flow.rs`), its field is
// stored as an optional: absent until the first store, and a read of an absent
// one raises the `AttributeError` CPython does. The rest of the lowering sees
// the attribute at its declared type: only a read, a store and a copy of the
// field know how it is kept.
//
// A type with a None of its own is kept in a one-item tuple, so that None is a
// value like any other; so is a one-item tuple, which keeps the two apart.
//
// Classes whose constructor is not in the source (a NamedTuple, a class with
// `__new__` or a metaclass) keep plain fields; a dataclass's is known.

/// The classes above and below one class of the program.
#[derive(Debug, Default)]
struct ClassRelatives {
    /// Its MRO: the classes an instance's attributes are looked up in, nearest
    /// first, itself included.
    mro: Vec<String>,
    /// Whether that is all of it: every base is one of the program's, or one
    /// that gives its instances no attributes and its own constructor no part
    /// in them.
    is_complete: bool,
    /// The classes that inherit from it, each after those it inherits from.
    below: Vec<String>,
}

/// How the classes of the program are related.
#[derive(Debug, Default)]
struct ClassHierarchy {
    /// Each class by its last name, `None` for a name several classes share.
    written: HashMap<String, Option<String>>,
    /// Each class, by qualified name, with its relatives.
    relatives: HashMap<String, ClassRelatives>,
}

impl ClassHierarchy {
    /// Relate the classes in `sketches`.
    fn of(sketches: &std::collections::BTreeMap<String, ClassSketch>) -> Self {
        let mut hierarchy = Self::default();
        for class in sketches.keys() {
            hierarchy.written.entry(bare_class_name(class).to_owned()).and_modify(|found| *found = None).or_insert_with(|| Some(class.clone()));
        }
        for class in sketches.keys() {
            let mut relatives = ClassRelatives { is_complete: true, ..ClassRelatives::default() };
            hierarchy.add_to_mro(sketches, class, &mut Vec::new(), &mut relatives);
            // A class several bases share comes after all of them.
            let mut seen = HashSet::new();
            relatives.mro.reverse();
            relatives.mro.retain(|above| seen.insert(above.clone()));
            relatives.mro.reverse();
            hierarchy.relatives.insert(class.clone(), relatives);
        }
        // A class has a longer MRO than any it inherits from.
        let mut by_depth = sketches.keys().map(|class| (hierarchy.mro(class).to_vec(), class)).collect::<Vec<_>>();
        by_depth.sort_by_key(|(mro, _)| mro.len());
        for (mro, class) in by_depth {
            for above in mro.iter().filter(|above| *above != class) {
                if let Some(relatives) = hierarchy.relatives.get_mut(above) {
                    relatives.below.push(class.clone());
                }
            }
        }
        hierarchy
    }

    /// Add `class` and what is above it to the MRO in `relatives`; `below` are
    /// the classes on the way to it.
    fn add_to_mro<'a>(&'a self, sketches: &'a std::collections::BTreeMap<String, ClassSketch>, class: &'a str, below: &mut Vec<&'a str>, relatives: &mut ClassRelatives) {
        let Some(sketch) = sketches.get(class) else {
            return;
        };
        relatives.mro.push(class.to_owned());
        below.push(class);
        for base in &sketch.bases {
            match self.written.get(base) {
                Some(Some(found)) if !below.contains(&found.as_str()) => self.add_to_mro(sketches, found, below, relatives),
                Some(_) => relatives.is_complete = false,
                None => relatives.is_complete &= matches!(base.as_str(), "object" | "ABC" | "Generic" | "Protocol") || builtin_exception_chain(base).is_some(),
            }
        }
        below.pop();
    }

    /// The MRO of `class`.
    fn mro(&self, class: &str) -> &[String] {
        self.relatives.get(class).map_or(&[], |relatives| relatives.mro.as_slice())
    }

    /// The classes that inherit from `class`.
    fn below(&self, class: &str) -> &[String] {
        self.relatives.get(class).map_or(&[], |relatives| relatives.below.as_slice())
    }
}

impl ProgramClasses {
    /// How the classes are related.
    fn hierarchy(&self) -> &ClassHierarchy {
        self.hierarchy.get_or_init(|| ClassHierarchy::of(&self.sketches))
    }

    /// What the classes of the MRO of `class` say.
    fn sketches_above<'a>(&'a self, class: &str) -> impl Iterator<Item = &'a ClassSketch> {
        self.hierarchy().mro(class).iter().filter_map(|above| self.sketches.get(above))
    }

    /// Whether a `with` over what `manager` makes may end an exception.
    fn may_swallow(&self, manager: &str) -> bool {
        matches!(manager, "suppress" | "raises")
            || self.context_managers.contains(manager)
            || matches!(self.hierarchy().written.get(manager), Some(Some(class)) if self.sketches_above(class).any(|sketch| sketch.has_function("__exit__") || sketch.has_function("__aexit__")))
    }

    /// What building an instance of `class` does with attribute `name`.
    fn construction_use(&self, class: &str, name: &str) -> AttributeUse {
        let mut construction = Construction::new(self, class, name);
        let left = construction.initialize(0, Presence::Unset);
        match left {
            _ if construction.observed => AttributeUse::Observed,
            Some(Presence::Unset) => AttributeUse::Untouched,
            // One that never returns leaves no instance without it.
            None | Some(Presence::Set) => AttributeUse::Stored,
            Some(Presence::MaybeSet) => AttributeUse::Observed,
        }
    }

    /// Whether an instance of `class` has the attribute `name` by what the
    /// classes above it say, itself included.
    fn has_attribute(&self, class: &str, name: &str) -> bool {
        self.sketches_above(class).any(|sketch| sketch.has_attribute(name))
    }

    /// Whether a class above `class` gives its instances the attribute `name`.
    fn is_inherited_attribute(&self, class: &str, name: &str) -> bool {
        self.hierarchy().mro(class).iter().filter(|above| *above != class).filter_map(|above| self.sketches.get(above)).any(|sketch| sketch.has_attribute(name))
    }

    /// Whether `class` has a function `name`, a property's among them. An
    /// instance then always finds something under that name, and what a property
    /// returns is no field of it.
    fn has_function(&self, class: &str, name: &str) -> bool {
        self.sketches_above(class).any(|sketch| sketch.has_function(name))
    }

    /// Whether `name` is a property of the instances of `class`.
    fn has_property(&self, class: &str, name: &str) -> bool {
        self.sketches_above(class).flat_map(|sketch| &sketch.functions).any(|function| function.name.as_str() == name && is_decorated_with(&function.decorator_list, "property"))
    }

    /// Whether building an instance of exactly `class` can leave it without the
    /// attribute `name`, or look for it too early.
    fn leaves_unset(&self, class: &str, name: &str) -> bool {
        let is_complete = self.hierarchy().relatives.get(class).is_some_and(|relatives| relatives.is_complete);
        // What an instance has of an attribute its class answers for is only
        // what is stored on it.
        if self.is_live(class, name) {
            return !is_complete || self.sketches.get(class).is_some_and(|sketch| sketch.is_rebuilt) || self.construction_use(class, name) != AttributeUse::Stored;
        }
        let sketches = self.sketches_above(class).collect::<Vec<_>>();
        if !is_complete
            || sketches.iter().any(|sketch| sketch.valued.contains(name))
            || ["__new__", "__getattr__", "__getattribute__", name].into_iter().any(|function| self.has_function(class, function))
            || self.sketches.get(class).is_some_and(|sketch| sketch.bases.iter().any(|base| base == "Protocol"))
        {
            return false;
        }
        // An abstract method nothing overrides: there are no instances.
        let is_abstract = |function: &StmtFunctionDef| {
            let nearest = sketches.iter().find_map(|sketch| sketch.functions.iter().rev().find(|found| found.name.as_str() == function.name.as_str()));
            nearest.is_some_and(|found| is_decorated_with(&found.decorator_list, "abstractmethod"))
        };
        if sketches.iter().any(|sketch| sketch.functions.iter().any(is_abstract)) {
            return false;
        }
        self.construction_use(class, name) != AttributeUse::Stored
    }

    /// The classes whose field `name` is that of `class`: those it inherits it
    /// from, and all that inherit it from them.
    fn sharing_attribute(&self, class: &str, name: &str) -> Vec<&str> {
        let hierarchy = self.hierarchy();
        let mut sharing: Vec<&str> = self.sketches.get_key_value(class).map(|(own, _)| own.as_str()).into_iter().collect();
        let mut next = 0;
        while let Some(current) = sharing.get(next).copied() {
            next = next.saturating_add(1);
            let above = hierarchy.mro(current).iter().filter(|owner| self.has_attribute(owner, name));
            for related in above.chain(hierarchy.below(current)) {
                if !sharing.contains(&related.as_str()) {
                    sharing.push(related);
                }
            }
        }
        sharing
    }

    /// Whether an instance with the field `name` of `class` may be without the
    /// attribute, which decides how all of them keep it.
    fn may_be_unset(&self, class: &str, name: &str) -> bool {
        let asked = (class.to_owned(), name.to_owned());
        if let Some(&known) = self.unset.borrow().get(&asked) {
            return known;
        }
        let sharing = self.sharing_attribute(class, name);
        let is_rebuilt = sharing.iter().filter_map(|owner| self.sketches.get(*owner)).any(|sketch| sketch.is_rebuilt);
        let answer = !self.has_function(class, name) && (!is_rebuilt || self.is_live(class, name)) && sharing.iter().any(|owner| self.leaves_unset(owner, name));
        self.unset.borrow_mut().insert(asked, answer);
        answer
    }
}

impl ModuleBuilder<'_> {
    /// Whether the instances of `class` may be without the attribute `name`.
    fn may_be_unset(&self, class: Symbol, name: Symbol) -> bool {
        let symbols = &self.ctx.krate.symbols;
        symbols.get(class).zip(symbols.get(name)).is_some_and(|(class_name, attribute)| self.program_classes.may_be_unset(class_name, attribute))
    }

    /// The type the field `name` of the class `class_name` keeps a `ty` as.
    fn field_storage(&mut self, class_name: &str, name: &str, ty: TypeId) -> TypeId {
        if !self.program_classes.may_be_unset(class_name, name) {
            return ty;
        }
        let present = self.beside_absence(ty);
        self.intern_type(Type::Optional(present, smelt_hir::Absence::Undefined))
    }

    /// `field` of the class `class_name`, declared at its attribute's type, as
    /// the class keeps it.
    fn kept_field(&mut self, class_name: &str, field: &Field) -> Field {
        let name = self.ctx.krate.symbols.get(field.name).unwrap_or_default().to_owned();
        let ty = self.field_storage(class_name, &name, field.ty);
        Field { ty, optional: field.optional || ty != field.ty, ..field.clone() }
    }

    /// The type a `ty` has where None means that there is none: itself, or for
    /// one that cannot be told from that, a tuple of it. A type parameter may
    /// stand for a type with a None.
    fn beside_absence(&mut self, ty: TypeId) -> TypeId {
        let is_ambiguous = self.type_admits_none(ty)
            || match self.ctx.krate.types.get(ty) {
                Some(Type::Tuple(items)) => items.len() == 1,
                Some(Type::TypeParam { .. }) => true,
                // A class body spells its own `T` as a name it does not know.
                Some(Type::Class { name, args }) if args.is_empty() => {
                    self.ctx.krate.symbols.get(*name).is_some_and(|text| self.type_param_names.iter().any(|param| param == text))
                }
                _ => false,
            };
        if is_ambiguous { self.intern_type(Type::Tuple(vec![ty])) } else { ty }
    }

    /// `value` as the type `present` that [`Self::beside_absence`] made of its
    /// type keeps it.
    fn beside_absence_value(&self, value: smelt_hir::ExprId, present: TypeId, body: &mut Body) -> smelt_hir::ExprId {
        let is_wrapped = Self::expr_ty(body, value) != present && matches!(self.ctx.krate.types.get(present), Some(Type::Tuple(items)) if items.len() == 1);
        if !is_wrapped {
            return value;
        }
        let span = Self::expr_span(body, value);
        body.push_expr(HirExpr { kind: ExprKind::TupleLit(vec![value]), ty: present, span })
    }

    /// The type of the value in a field stored as `storage` that may be absent.
    fn stored_value_type(&self, storage: TypeId) -> TypeId {
        let Some(&Type::Optional(present, _)) = self.ctx.krate.types.get(storage) else {
            return storage;
        };
        match self.ctx.krate.types.get(present) {
            Some(Type::Tuple(items)) => match items.as_slice() {
                [item] => *item,
                _ => present,
            },
            _ => present,
        }
    }

    /// Read the attribute `field` of `receiver`.
    fn attribute_read(&mut self, receiver: smelt_hir::ExprId, field: Symbol, span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let class_ty = Self::expr_ty(body, receiver);
        let storage = self.field_storage_type(class_ty, field)?;
        let ty = self.field_type(class_ty, field)?;
        if ty == storage {
            return self.attribute_place(receiver, field, span, body);
        }
        let block = body.push_block(span);
        // The message names the class of the instance, which is read again.
        let named = usize::try_from(receiver.0).ok().and_then(|index| body.exprs.get(index)).and_then(|found| match found.kind {
            ExprKind::Local(local) if Self::local_ty(body, local) == class_ty => Some(local),
            _ => None,
        });
        let owner = named.unwrap_or_else(|| self.bind_temporary(receiver, span, body, block));
        let owner_read = body.push_expr(HirExpr { kind: ExprKind::Local(owner), ty: class_ty, span });
        let stored = body.push_expr(HirExpr { kind: ExprKind::Field { receiver: owner_read, field }, ty: storage, span });
        let given = self.bind_temporary(stored, span, body, block);
        let bool_ty = self.intern_type(Type::Bool);
        let none_ty = self.intern_type(Type::UNDEFINED);
        let tested = body.push_expr(HirExpr { kind: ExprKind::Local(given), ty: storage, span });
        // While the instance has none, its class may answer.
        let owner_name = match self.ctx.krate.types.get(class_ty) {
            Some(&Type::Class { name, .. }) => Some(name),
            _ => None,
        };
        if owner_name.is_some_and(|class| self.is_live_attribute(class, field))
            && let Some(of_class) = self.looked_up_in_class(owner_read, field, span, body)
        {
            let value = self.present_or(tested, of_class, body);
            return Self::block_result(Some(block), value, body);
        }
        let none = body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::None), ty: none_ty, span });
        let is_absent = body.push_expr(HirExpr { kind: ExprKind::BinOp { op: BinOp::Eq, lhs: tested, rhs: none }, ty: bool_ty, span });
        let raise = body.push_block(span);
        let error = self.missing_attribute_error(owner, field, span, body);
        body.push_stmt_to_block(raise, HirStmt::Throw(error));
        body.push_stmt_to_block(block, HirStmt::If { cond: is_absent, then_block: raise, else_block: None });
        let value = self.present_value(given, ty, span, body);
        Self::block_result(Some(block), value, body)
    }

    /// The value of type `ty` in `given`, a field's content that is there.
    fn present_value(&self, given: smelt_hir::LocalId, ty: TypeId, span: Span, body: &mut Body) -> smelt_hir::ExprId {
        let present = match self.ctx.krate.types.get(Self::local_ty(body, given)) {
            Some(&Type::Optional(present, _)) => present,
            _ => ty,
        };
        let content = body.push_expr(HirExpr { kind: ExprKind::Local(given), ty: present, span });
        if present == ty {
            return content;
        }
        body.push_expr(HirExpr { kind: ExprKind::TupleIndex { tuple: content, index: 0 }, ty, span })
    }

    /// `CPython`'s error for reading the attribute `field` that `owner` has not.
    fn missing_attribute_error(&mut self, owner: smelt_hir::LocalId, field: Symbol, span: Span, body: &mut Body) -> smelt_hir::ExprId {
        let attribute = self.ctx.krate.symbols.source(field).unwrap_or_default().to_owned();
        self.attribute_error(owner, ("'", &format!("' object has no attribute '{attribute}'")), span, body)
    }

    /// An `AttributeError` that names the class of the instance `owner` between
    /// the two parts of its message.
    fn attribute_error(&mut self, owner: smelt_hir::LocalId, (before, after): (&str, &str), span: Span, body: &mut Body) -> smelt_hir::ExprId {
        let str_ty = self.intern_type(Type::PyStr);
        let class_name = match self.ctx.krate.types.get(Self::local_ty(body, owner)) {
            Some(&Type::Class { name, .. }) => self.ctx.krate.symbols.get(name).unwrap_or_default().to_owned(),
            _ => String::new(),
        };
        let error = "AttributeError";
        if self.program_classes.hierarchy().below(&class_name).is_empty() {
            let shown = self.program_classes.distinct_classes().shown_name(&class_name).to_owned();
            return self.builtin_exception_with_message(error, &format!("{before}{shown}{after}"), span, body);
        }
        let class = self.runtime_class_name((owner, false), &class_name, span, body);
        let mut push = |kind: ExprKind| body.push_expr(HirExpr { kind, ty: str_ty, span });
        let opening = push(ExprKind::Literal(Literal::String(before.to_owned())));
        let rest = push(ExprKind::Literal(Literal::String(after.to_owned())));
        let opened = push(ExprKind::BinOp { op: BinOp::Add, lhs: opening, rhs: class });
        let message = push(ExprKind::BinOp { op: BinOp::Add, lhs: opened, rhs: rest });
        self.builtin_exception_with_args(error, vec![message], span, body)
    }

    /// The field of `receiver` that keeps its attribute `field`.
    fn attribute_place(&mut self, receiver: smelt_hir::ExprId, field: Symbol, span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let ty = self.field_storage_type(Self::expr_ty(body, receiver), field)?;
        Ok(body.push_expr(HirExpr { kind: ExprKind::Field { receiver, field }, ty, span }))
    }

    /// The type of the value in `place` when it is a field that may be absent.
    fn unset_place_value(&self, place: smelt_hir::ExprId, body: &Body) -> Option<TypeId> {
        let index = usize::try_from(place.0).ok()?;
        let found = body.exprs.get(index)?;
        let ExprKind::Field { receiver, field } = found.kind else {
            return None;
        };
        let Some(&Type::Class { name, .. }) = self.ctx.krate.types.get(Self::expr_ty(body, receiver)) else {
            return None;
        };
        self.may_be_unset(name, field).then(|| self.stored_value_type(found.ty))
    }

    /// The type a value stored in `place` has.
    fn place_value_type(&self, place: smelt_hir::ExprId, body: &Body) -> TypeId {
        self.unset_place_value(place, body).unwrap_or_else(|| Self::expr_ty(body, place))
    }

    /// The value in `place`, the target of an assignment that reads it first.
    fn place_read(&mut self, place: smelt_hir::ExprId, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        if self.unset_place_value(place, body).is_none() {
            return Ok(place);
        }
        let span = Self::expr_span(body, place);
        let index = usize::try_from(place.0).unwrap_or(usize::MAX);
        let Some(&ExprKind::Field { receiver, field }) = body.exprs.get(index).map(|found| &found.kind) else {
            return Ok(place);
        };
        self.attribute_read(receiver, field, span, body)
    }

    /// `value` as the assignment to `place` stores it.
    fn stored_in(&self, value: smelt_hir::ExprId, place: smelt_hir::ExprId, body: &mut Body) -> smelt_hir::ExprId {
        if self.unset_place_value(place, body).is_none() {
            return value;
        }
        match self.ctx.krate.types.get(Self::expr_ty(body, place)) {
            Some(&Type::Optional(present, _)) => self.beside_absence_value(value, present, body),
            _ => value,
        }
    }

    /// The value that the assignment of `stored` to `place` was given, without
    /// the tuple [`Self::stored_in`] may keep it in.
    fn given_value(&self, stored: smelt_hir::ExprId, place: smelt_hir::ExprId, body: &Body) -> smelt_hir::ExprId {
        let Some(value_type) = self.unset_place_value(place, body) else {
            return stored;
        };
        match Self::expr_kind(body, stored) {
            Some(ExprKind::TupleLit(items)) if Self::expr_ty(body, stored) != value_type => items.first().copied().unwrap_or(stored),
            _ => stored,
        }
    }
}
