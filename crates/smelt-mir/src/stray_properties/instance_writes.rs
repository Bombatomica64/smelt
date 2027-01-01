//! What the program writes in the instances of its generic classes through another
//! instantiation than their own.
//!
//! ```ts
//! const narrow = new Holder<number>(1);
//! const wide: Holder<unknown> = narrow;
//! wide.value = "free";
//! ```
//!
//! `narrow.value` is then a text. A write counts at the type of the handle it goes
//! through ([`InstanceWrite::through`]); in a method (`this.value = value`) and in a
//! generic function that type has type parameters, and the write counts at what each call
//! makes of them. Where no call says it, it counts at every instance of the class. A
//! function used as a value is a closure that calls it, so it has a call; a method read as
//! a value (`wide.set.bind(wide)`) counts as called on the object it is read from.
//!
//! A handle that only ever held objects made at its own type, like the `this` of a
//! constructor, shows no other instance: a write through it is of the type its object
//! has.
//!
//! A function may have no Rust type for its type parameters, which the calls then hand
//! over erased: its handle is a `Holder<unknown>` whatever object it is given. Only the
//! code generator knows which functions those are, so such a write is told apart
//! ([`InstanceWrite::if_erased`]).
//!
//! Neither does any handle in Python: a type parameter that a class writes is invariant
//! there, so a `Holder[int]` is given for no other `Holder`.

use std::collections::{HashMap, HashSet};

use smelt_hir::record_views::counts_as_number;
use smelt_hir::type_normalize::peel_optional;
use smelt_hir::{Language, Symbol, Type, TypeArgumentValue, TypeArguments, TypeId, TypeInterner};

use super::{
    Property, PropertyKey, Record, Seen, changed_property, mentions_param, receiver_types, records,
    seen_as, written_property,
};
use crate::int_bools::operand_ty;
use crate::opt::shared_locals::SharedLocals;
use crate::type_arguments::substitute_and_intern;
use crate::{
    BodyOwner, Callee, ClosureId, FuncId, HirOrigin, LocalId, Mir, MirBody, MirFunction, Operand,
    Place, Rvalue, Statement, Terminator,
};

/// How deep a type argument may be nested before a write counts at every instance: a
/// generic function that calls itself at `Holder<Holder<T>>` names ever more types.
const MAX_NESTING: usize = 8;

/// A property of a generic class that a write through another instantiation can leave
/// without a value of its type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct InstanceWrite {
    /// The class of those instances.
    pub owner: Symbol,
    /// The type of the instances whose property it is.
    pub held: TypeId,
    /// The name of that property.
    pub property: Symbol,
    /// The class of the handle that the program writes through, `owner` or one it
    /// extends.
    pub class: Symbol,
    /// The type of that handle.
    pub through: TypeId,
    /// The property's type there.
    pub wide: TypeId,
    /// Whether the handle has that type only where the function that writes through it
    /// erases its type parameters.
    pub if_erased: bool,
}

/// A write in one body, or what a call in it makes of another's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Write<'mir> {
    /// The function whose body it is in, its closures' included.
    function: FuncId,
    /// The type of the handle, in the type parameters of that function.
    through: TypeId,
    /// The property.
    key: PropertyKey<'mir>,
    /// The parameter that is the handle, by its position, where one is.
    param: Option<usize>,
}

/// The type each type parameter stands for.
type Bindings = HashMap<Symbol, TypeId>;

/// The properties written through handles of each type.
type Writes<'mir> = HashMap<TypeId, HashSet<PropertyKey<'mir>>>;

/// What a program writes through the handles of each type.
#[derive(Default)]
struct AllWrites<'mir> {
    /// Through those of the types its calls say.
    said: Writes<'mir>,
    /// Through those of a function that erases its type parameters, if it does.
    if_erased: Writes<'mir>,
}

/// A class instance type: the class and its type arguments.
struct Instance {
    /// The class.
    class: Symbol,
    /// The type arguments.
    args: Vec<TypeId>,
}

/// The instance that `ty` is the type of.
fn instance(types: &TypeInterner, ty: TypeId) -> Option<Instance> {
    let Some(Type::Class { name, args }) = types.get(ty) else {
        return None;
    };
    Some(Instance {
        class: *name,
        args: args.clone(),
    })
}

/// How many types are around the innermost one of `ty`.
fn nesting(types: &TypeInterner, ty: TypeId) -> usize {
    types
        .get(ty)
        .and_then(|found| found.children().map(|child| nesting(types, child)).max())
        .map_or(0, |inner| inner.saturating_add(1))
}

/// Whether a value of type `wide` may be of a kind that the type `held` does not have. A
/// container is one kind with another of its sort: its elements are converted, or refused,
/// where the container is.
fn leaves(types: &TypeInterner, held: TypeId, wide: TypeId) -> bool {
    if held == wide {
        return false;
    }
    match (types.get(held), types.get(wide)) {
        (Some(Type::Unknown) | None, _) | (_, None) => false,
        (_, Some(Type::Union(arms))) => arms.iter().any(|arm| leaves(types, held, *arm)),
        (Some(Type::Union(arms)), _) => arms.iter().all(|arm| leaves(types, *arm, wide)),
        (Some(Type::Optional(stored, own)), Some(Type::Optional(seen, asked))) => {
            own != asked || leaves(types, *stored, *seen)
        }
        (Some(Type::Optional(stored, _)), _) => leaves(types, *stored, wide),
        (Some(stored), Some(seen)) => {
            std::mem::discriminant(stored) != std::mem::discriminant(seen)
                && !counts_as_number(types, wide, held)
        }
    }
}

/// The sort of value a scalar of type `ty` is.
fn scalar_sort(types: &TypeInterner, ty: TypeId) -> Option<Type> {
    let own = types.get(ty)?;
    if matches!(own, Type::Float | Type::Int | Type::FixedInt(_)) {
        return Some(Type::Float);
    }
    if matches!(own, Type::String | Type::Variants(_)) {
        return Some(Type::String);
    }
    matches!(own, Type::Bool | Type::BigInt | Type::Symbol).then(|| own.clone())
}

/// Whether a value of `mir` can be taken at a type that is not its own: one is of no
/// known type somewhere, or is asserted to be of another.
fn has_untyped(mir: &Mir) -> bool {
    let mut found = false;
    mir.visit_types(&mut |ty| found |= !found && is_untyped(&mir.types, ty));
    found
        || mir
            .bodies()
            .flat_map(|body| body.blocks)
            .flat_map(|block| &block.statements)
            .any(|statement| matches!(statement.value(), Some(Rvalue::UnknownCast { .. })))
}

/// Whether a value of type `ty` is, or holds, one of no known type.
fn is_untyped(types: &TypeInterner, ty: TypeId) -> bool {
    types.get(ty).is_none_or(|found| {
        *found == Type::Unknown || found.children().any(|child| is_untyped(types, child))
    })
}

/// Whether no value is of both types. A `Holder<number>` is no `Holder<string>`, so in
/// a program that is typed throughout ([`has_untyped`]) no handle of the one shows an
/// object made as the other.
fn disjoint(types: &TypeInterner, held: TypeId, wide: TypeId) -> bool {
    match (types.get(held), types.get(wide)) {
        (Some(Type::Union(arms)), _) => arms.iter().all(|arm| disjoint(types, *arm, wide)),
        (_, Some(Type::Union(arms))) => arms.iter().all(|arm| disjoint(types, held, *arm)),
        _ => scalar_sort(types, held)
            .zip(scalar_sort(types, wide))
            .is_some_and(|(own, seen)| own != seen),
    }
}

/// The search of one program.
struct Search<'mir, 'types> {
    /// The program.
    mir: &'mir Mir,
    /// Its types, and those its calls give.
    types: &'types mut TypeInterner,
    /// The function each closure is made in.
    makers: HashMap<ClosureId, FuncId>,
    /// The variables of each body that a closure can write.
    shared: SharedLocals,
    /// The [`built_locals`] of the bodies asked about.
    built: HashMap<BodyOwner, HashSet<LocalId>>,
}

impl<'mir> Search<'mir, '_> {
    /// The function whose type parameters the body `owner` names.
    fn function_of(&self, owner: BodyOwner) -> Option<FuncId> {
        match owner {
            BodyOwner::Function(id) => Some(id),
            BodyOwner::Closure(id) => self.makers.get(&id).copied(),
        }
    }

    /// Whether the variable `local` of `body` is one of its [`built_locals`].
    fn is_built(&mut self, body: MirBody<'_>, local: LocalId) -> bool {
        self.built
            .entry(body.owner)
            .or_insert_with(|| built_locals(self.mir, &self.shared, body))
            .contains(&local)
    }

    /// The generic class of the program that `ty` is an instance of.
    fn generic(&self, ty: TypeId) -> bool {
        instance(self.types, ty)
            .is_some_and(|found| !found.args.is_empty() && self.mir.has_class(found.class))
    }

    /// `ty`, an instance type, as the instance of its ancestor `class` it is.
    fn as_ancestor(&mut self, ty: TypeId, class: Symbol) -> Option<TypeId> {
        let mut current = ty;
        for _ in 0..=self.mir.classes.len() {
            let own = instance(self.types, current)?;
            if own.class == class {
                return Some(current);
            }
            let declared = self.mir.classes.iter().find(|it| it.name == own.class)?;
            let base = declared.base?;
            let at = bindings(&declared.type_params, own.args);
            let args = declared
                .base_args
                .iter()
                .map(|arg| substitute_and_intern(self.types, *arg, &at))
                .collect();
            current = self.types.intern(Type::Class { name: base, args });
        }
        None
    }

    /// Every write the bodies of the program do themselves, but for those in Python (see
    /// the module docs).
    fn own_writes(&mut self) -> Vec<Write<'mir>> {
        let mut found = Vec::new();
        for body in self.mir.bodies() {
            let Some(function) = self.function_of(body.owner) else {
                continue;
            };
            let written_in = self.mir.function(function).map(|own| own.language);
            if written_in == Some(Language::Python) {
                continue;
            }
            for (base, ty, key) in body_writes(self.mir, body) {
                let mut seen = receiver_types(self.types, ty);
                seen.retain(|through| self.generic(*through));
                if seen.is_empty() || base.is_some_and(|local| self.is_built(body, local)) {
                    continue;
                }
                let param = base.and_then(|local| position(body, local));
                found.extend(seen.into_iter().map(|through| Write {
                    function,
                    through,
                    key,
                    param,
                }));
            }
        }
        found
    }

    /// What the call `site` makes of the type parameters of `target`, a function it may
    /// run: once for each type its receiver may have, for a method.
    fn at_call(&mut self, site: &Site<'mir>, target: &MirFunction) -> Vec<Bindings> {
        let stated: Bindings = target
            .type_params
            .iter()
            .filter_map(|param| match site.stated.of(param.name) {
                Some(TypeArgumentValue::Resolved(ty)) => Some((param.name, ty)),
                _ => None,
            })
            .collect();
        // A method takes the parameters of its class from the object it is called on.
        let HirOrigin::ClassMethod { class, .. } = target.origin else {
            return vec![stated];
        };
        let Some(receiver) = site.receiver(self.mir) else {
            return vec![stated];
        };
        receiver_types(self.types, receiver)
            .into_iter()
            .filter_map(|seen| {
                let mut at = self.of_receiver(seen, class)?;
                at.extend(&stated);
                Some(at)
            })
            .collect()
    }

    /// The type parameters of `class`, a method of which a call on a value of type
    /// `receiver` may run: those the type says. `None` if no such call runs it.
    fn of_receiver(&mut self, receiver: TypeId, class: Symbol) -> Option<Bindings> {
        let own = self.mir.classes.iter().find(|it| it.name == class)?;
        if let Some(seen) = self.as_ancestor(receiver, class) {
            return Some(bindings(&own.type_params, instance(self.types, seen)?.args));
        }
        // No class: the object's own method takes the value, at the object's own type.
        let shown = instance(self.types, receiver)?;
        // A method that overrides the one the call names.
        let args = own
            .type_params
            .iter()
            .map(|param| self.types.intern(Type::TypeParam { name: param.name }))
            .collect();
        let itself = self.types.intern(Type::Class { name: class, args });
        let base = self.as_ancestor(itself, shown.class)?;
        let params = instance(self.types, base)?.args;
        Some(
            params
                .into_iter()
                .zip(shown.args)
                .filter_map(|(param, given)| match self.types.get(param) {
                    Some(Type::TypeParam { name }) => Some((*name, given)),
                    _ => None,
                })
                .collect(),
        )
    }

    /// What `write`, in a function that the call `site` may run, is there, `at` being
    /// what the call makes of its type parameters. `None` where the handle only holds
    /// objects made at the type it is written through.
    fn seen_from_call(
        &mut self,
        write: Write<'mir>,
        site: &Site<'mir>,
        at: &Bindings,
    ) -> Option<Write<'mir>> {
        let through = substitute_and_intern(self.types, write.through, at);
        let handle = write
            .param
            .and_then(|index| site.local(index))
            .filter(|local| {
                site.body
                    .local_decl(*local)
                    .is_some_and(|decl| peel_optional(self.types, decl.ty).0 == through)
            });
        if handle.is_some_and(|local| self.is_built(site.body, local)) {
            return None;
        }
        Some(Write {
            function: self.function_of(site.body.owner)?,
            through,
            param: handle.and_then(|local| position(site.body, local)),
            ..write
        })
    }

    /// The types of the handles that the program writes through, with what it writes.
    fn concrete_writes(&mut self) -> AllWrites<'mir> {
        let mut found = AllWrites::default();
        let mut pending = self.own_writes();
        if pending.is_empty() {
            return found;
        }
        // The writes that count at every instance, by the class.
        let mut everywhere = HashSet::new();
        let calls = Calls::of(self.mir);
        let mut seen: HashSet<Write<'mir>> = pending.iter().copied().collect();
        while let Some(write) = pending.pop() {
            if !mentions_param(self.types, write.through) {
                let keys = found.said.entry(write.through).or_default();
                keys.insert(write.key);
                continue;
            }
            let Some(target) = self.mir.function(write.function) else {
                continue;
            };
            if let Some(through) = self.at_erased(target, write.through) {
                let keys = found.if_erased.entry(through).or_default();
                keys.insert(write.key);
            }
            // One that only a closure has: the function it is made of is used as a value,
            // for calls of any type (`const act = store`).
            if !self.declares_all(target, write.through) {
                everywhere.extend(self.at_every_instance(write));
                continue;
            }
            for site in calls.that_may_run(write.function, target) {
                for at in self.at_call(site, target) {
                    // A parameter that the call says nothing of.
                    let unsaid = !names_only(self.types, write.through, &at);
                    let Some(next) = self.seen_from_call(write, site, &at) else {
                        continue;
                    };
                    if unsaid || nesting(self.types, next.through) > MAX_NESTING {
                        everywhere.extend(self.at_every_instance(write));
                    } else if seen.insert(next) {
                        pending.push(next);
                    }
                }
            }
        }
        self.add_everywhere(&everywhere, &mut found.said);
        found
    }

    /// `through`, the type of a handle in `function`, where the type parameters of the
    /// function are erased. `None` if it names others too: a class has a Rust type for
    /// those it stores.
    fn at_erased(&mut self, function: &MirFunction, through: TypeId) -> Option<TypeId> {
        let unknown = self.types.intern(Type::Unknown);
        let at = function
            .type_params
            .iter()
            .map(|param| (param.name, unknown))
            .collect();
        names_only(self.types, through, &at)
            .then(|| substitute_and_intern(self.types, through, &at))
    }

    /// `write` as one that counts at every instance: the class and the property.
    fn at_every_instance(&self, write: Write<'mir>) -> Option<(Symbol, PropertyKey<'mir>)> {
        Some((instance(self.types, write.through)?.class, write.key))
    }

    /// Adds to `found` the writes `everywhere`, which count at every instance of a class.
    fn add_everywhere(
        &self,
        everywhere: &HashSet<(Symbol, PropertyKey<'mir>)>,
        found: &mut Writes<'mir>,
    ) {
        if everywhere.is_empty() {
            return;
        }
        for through in type_ids(self.types) {
            let Some(own) = instance(self.types, through) else {
                continue;
            };
            let mut keys = everywhere
                .iter()
                .filter(|(class, _)| *class == own.class)
                .map(|(_, key)| *key)
                .peekable();
            if keys.peek().is_some() && !mentions_param(self.types, through) {
                found.entry(through).or_default().extend(keys);
            }
        }
    }

    /// Whether every type parameter in `ty` is one of `function` or of its class.
    fn declares_all(&self, function: &MirFunction, ty: TypeId) -> bool {
        let class = match function.origin {
            HirOrigin::ClassMethod { class, .. }
            | HirOrigin::ClassConstructor { class, .. }
            | HirOrigin::ClassStaticMethod { class, .. } => {
                self.mir.classes.iter().find(|it| it.name == class)
            }
            HirOrigin::Body(_) => None,
        };
        let own = class.into_iter().flat_map(|it| &it.type_params);
        let itself = own
            .chain(&function.type_params)
            .map(|param| (param.name, ty))
            .collect();
        names_only(self.types, ty, &itself)
    }

    /// Those of the types `instances` whose objects are instances of `class`.
    fn objects_of(
        &mut self,
        instances: &[TypeId],
        class: Symbol,
        declared: &HashMap<Symbol, Record>,
    ) -> Vec<Object> {
        let mut found = Vec::new();
        for held in instances.iter().copied() {
            let is_one = instance(self.types, held)
                .and_then(|own| declared.get(&own.class))
                .is_some_and(|own| own.ancestry.contains(&class));
            if is_one
                && let Some(shown) = self.as_ancestor(held, class)
                && let Some(Seen::Record(owner, stored)) = seen_as(self.types, declared, held)
            {
                found.push(Object {
                    held,
                    shown,
                    owner,
                    stored,
                });
            }
        }
        found
    }
}

/// What the objects of one instance type are to a class they are instances of.
struct Object {
    /// Their type.
    held: TypeId,
    /// The instance of that class they are.
    shown: TypeId,
    /// Their own class.
    owner: Symbol,
    /// The properties they store.
    stored: Vec<Property>,
}

/// Every type of `types`.
fn type_ids(types: &TypeInterner) -> impl Iterator<Item = TypeId> + use<> {
    (0..u32::try_from(types.all().len()).unwrap_or(u32::MAX)).map(TypeId)
}

/// Whether every type parameter in `ty` is one that `at` says the type of.
fn names_only(types: &TypeInterner, ty: TypeId, at: &Bindings) -> bool {
    types.get(ty).is_none_or(|found| {
        !matches!(found, Type::TypeParam { name } if !at.contains_key(name))
            && found.children().all(|child| names_only(types, child, at))
    })
}

/// The writes of `mir` in instances of generic classes through another instantiation,
/// their types interned in `types`, which has those of `mir`.
#[must_use]
pub fn instance_writes(mir: &Mir, types: &mut TypeInterner) -> Vec<InstanceWrite> {
    if mir.classes.iter().all(|class| class.type_params.is_empty()) {
        return Vec::new();
    }
    let is_typed = !has_untyped(mir);
    let mut search = Search {
        mir,
        types,
        makers: mir.closure_owners(),
        shared: SharedLocals::of(mir),
        built: HashMap::new(),
    };
    let writes = search.concrete_writes();
    if writes.said.is_empty() && writes.if_erased.is_empty() {
        return Vec::new();
    }
    let instances: Vec<TypeId> = type_ids(search.types)
        .filter(|ty| {
            instance(search.types, *ty).is_some_and(|found| mir.has_class(found.class))
                && !mentions_param(search.types, *ty)
        })
        .collect();
    let declared = records(mir, search.types);
    let mut found = Vec::new();
    let mut objects: HashMap<Symbol, Vec<Object>> = HashMap::new();
    let said = writes.said.into_iter().map(|write| (write, false));
    let erased = writes.if_erased.into_iter().map(|write| (write, true));
    for ((through, keys), if_erased) in said.chain(erased) {
        let (Some(handle), Some(view)) = (
            instance(search.types, through),
            seen_as(search.types, &declared, through),
        ) else {
            continue;
        };
        let class = handle.class;
        let held = objects
            .entry(class)
            .or_insert_with(|| search.objects_of(&instances, class, &declared));
        for object in held.iter().filter(|object| object.shown != through) {
            for own in object
                .stored
                .iter()
                .filter(|own| keys.iter().any(|key| own.is(*key)))
            {
                if let Some(wide) = view.property(own)
                    && leaves(search.types, own.ty, wide)
                    && !(is_typed && disjoint(search.types, own.ty, wide))
                {
                    found.push(InstanceWrite {
                        owner: object.owner,
                        held: object.held,
                        property: own.symbol,
                        class,
                        through,
                        wide,
                        if_erased,
                    });
                }
            }
        }
    }
    found
}

/// `params` with the type each is given.
fn bindings(params: &[smelt_hir::TypeParamDef], args: Vec<TypeId>) -> Bindings {
    params.iter().map(|param| param.name).zip(args).collect()
}

/// The position of the parameter `local` of `body`, a function.
fn position(body: MirBody<'_>, local: LocalId) -> Option<usize> {
    matches!(body.owner, BodyOwner::Function(_))
        .then(|| body.params.iter().position(|param| *param == local))
        .flatten()
}

/// A write in a body: the variable that holds the object, the object's type and the
/// property.
type BodyWrite<'mir> = (Option<LocalId>, TypeId, PropertyKey<'mir>);

/// The object and the property of each write in `body`, with the variable that holds the
/// object where one does.
fn body_writes<'mir>(mir: &'mir Mir, body: MirBody<'mir>) -> Vec<BodyWrite<'mir>> {
    let mut found = Vec::new();
    for block in body.blocks {
        for statement in &block.statements {
            if let Statement::AssignPlace {
                place: place @ Place::Global { .. },
                ..
            } = statement
            {
                found.extend(
                    PropertyKey::of_place(mir, body, place).map(|(ty, key)| (None, ty, key)),
                );
            } else if let Some((base, key)) = written_property(statement)
                && let Some(decl) = body.local_decl(base)
            {
                found.push((Some(base), decl.ty, key));
            }
        }
        if let Some(Terminator::Call {
            callee: Callee::Op(value, _),
            ..
        }) = &block.terminator
            && let Some((base, key)) = changed_property(value)
            && let Some(decl) = body.local_decl(base)
        {
            found.push((Some(base), decl.ty, key));
        }
    }
    found
}

/// The locals of `body` that only ever hold objects made at the local's own type.
fn built_locals(mir: &Mir, shared: &SharedLocals, body: MirBody<'_>) -> HashSet<LocalId> {
    let mut made: HashSet<LocalId> = HashSet::new();
    let mut copied: Vec<(LocalId, LocalId)> = Vec::new();
    let mut other: HashSet<LocalId> = body.params.iter().copied().collect();
    // A closure may give a variable it writes another object.
    other.extend(shared.of_body(body.owner).into_iter().flatten());
    let ty = |local: LocalId| Some(peel_optional(&mir.types, body.local_decl(local)?.ty).0);
    for block in body.blocks {
        for statement in &block.statements {
            let Some(dest) = statement.assigned_local() else {
                continue;
            };
            match statement.value() {
                Some(Rvalue::Struct { .. }) => {
                    made.insert(dest);
                }
                Some(Rvalue::Use(operand))
                    if operand.local().is_some_and(|from| ty(from) == ty(dest)) =>
                {
                    copied.extend(operand.local().map(|from| (dest, from)));
                    made.insert(dest);
                }
                Some(_) | None => {
                    other.insert(dest);
                }
            }
        }
        let Some(Terminator::Call { callee, dest, .. }) = &block.terminator else {
            other.extend(block.terminator.iter().filter_map(Terminator::defs));
            continue;
        };
        let constructs = match callee {
            Callee::Static(id, _) => mir
                .function(*id)
                .is_some_and(|target| matches!(target.origin, HirOrigin::ClassConstructor { .. })),
            Callee::BaseInit(_) => true,
            Callee::Indirect(_) | Callee::Builtin(_) | Callee::Op(..) => false,
        };
        if constructs { &mut made } else { &mut other }.insert(*dest);
    }
    made.retain(|local| !other.contains(local));
    loop {
        let before = made.len();
        for (dest, from) in &copied {
            if !made.contains(from) {
                made.remove(dest);
            }
        }
        if made.len() == before {
            return made;
        }
    }
}

/// The arguments of a call. Their types are looked up where a write needs them, which is
/// in few of a program's calls.
#[derive(Debug, Clone, Copy)]
enum Arguments<'mir> {
    /// Those of a call, a method's receiver apart.
    Operands(Option<&'mir Operand>, &'mir [Operand]),
    /// The receiver alone: the variable it is, where it is one, and its type.
    Receiver(Option<LocalId>, TypeId),
}

/// One call of a function of the program.
struct Site<'mir> {
    /// The body it is in.
    body: MirBody<'mir>,
    /// What it states of the callee's type parameters.
    stated: &'mir TypeArguments,
    /// What it is given.
    args: Arguments<'mir>,
}

impl<'mir> Site<'mir> {
    /// The argument at `index`, a method's receiver being the first.
    fn operand(&self, index: usize) -> Option<&'mir Operand> {
        match self.args {
            Arguments::Operands(Some(receiver), rest) => index
                .checked_sub(1)
                .map_or(Some(receiver), |after| rest.get(after)),
            Arguments::Operands(None, all) => all.get(index),
            Arguments::Receiver(..) => None,
        }
    }

    /// The variable that the argument at `index` is, where it is one.
    fn local(&self, index: usize) -> Option<LocalId> {
        match self.args {
            Arguments::Receiver(local, _) => local.filter(|_| index == 0),
            Arguments::Operands(..) => self.operand(index)?.local(),
        }
    }

    /// The type of the receiver, where the program states it.
    fn receiver(&self, mir: &Mir) -> Option<TypeId> {
        match self.args {
            Arguments::Receiver(_, ty) => Some(ty),
            Arguments::Operands(..) => operand_ty(mir, self.body, self.operand(0)?),
        }
    }
}

/// The calls of a program.
#[derive(Default)]
struct Calls<'mir> {
    /// Those of each function that is no method.
    functions: HashMap<FuncId, Vec<Site<'mir>>>,
    /// Those of a method, by its name: which one runs depends on the object.
    methods: HashMap<Symbol, Vec<Site<'mir>>>,
    /// The names of all methods.
    names: HashSet<Symbol>,
    /// The setters of the program, by the property.
    setters: Vec<(Symbol, Symbol)>,
}

impl<'mir> Calls<'mir> {
    /// The calls of `mir`.
    fn of(mir: &'mir Mir) -> Self {
        let setters = mir.classes.iter().flat_map(|class| &class.descriptors);
        let mut found = Self {
            names: mir.functions.iter().filter_map(method_name).collect(),
            setters: setters
                .filter(|it| !it.is_static)
                .filter_map(|it| Some((it.name, method_name(mir.function(it.setter?)?)?)))
                .collect(),
            ..Self::default()
        };
        for body in mir.bodies() {
            found.add_calls(mir, body);
            found.add_setters(mir, body);
        }
        found
    }

    /// Adds the calls that `body` names a function or a method in.
    fn add_calls(&mut self, mir: &'mir Mir, body: MirBody<'mir>) {
        let site = |stated, args| Site { body, stated, args };
        for block in body.blocks {
            let called = match &block.terminator {
                Some(Terminator::Call {
                    callee: Callee::Static(id, stated),
                    args,
                    ..
                }) => {
                    let made = site(stated, Arguments::Operands(None, args));
                    match mir.function(*id).and_then(method_name) {
                        Some(name) => self.methods.entry(name).or_default().push(made),
                        None => self.functions.entry(*id).or_default().push(made),
                    }
                    None
                }
                Some(Terminator::Call {
                    callee: Callee::Op(value, _),
                    ..
                }) => Some(value.as_ref()),
                _ => None,
            };
            if let Some(ending) = &block.terminator {
                ending.reads(|operand| self.add_read_method(body, operand));
            }
            let values = block.statements.iter().filter_map(Statement::value);
            for value in values.chain(called) {
                if let Rvalue::OptionalMethod {
                    receiver,
                    method,
                    args,
                    ..
                }
                | Rvalue::UnionMethod {
                    receiver,
                    method,
                    args,
                    ..
                } = value
                {
                    let all = Arguments::Operands(Some(receiver), args);
                    let made = site(&TypeArguments::SYNTHESIZED_USE, all);
                    self.methods.entry(*method).or_default().push(made);
                }
                value.reads(|operand| self.add_read_method(body, operand));
            }
        }
    }

    /// Adds a call of the method that `operand`, in `body`, reads as a property: one that
    /// some class overrides is called so, and any method can be used as a value.
    fn add_read_method(&mut self, body: MirBody<'mir>, operand: &Operand) {
        if let Operand::Copy(Place::Field { base, field })
        | Operand::Move(Place::Field { base, field }) = operand
            && self.names.contains(field)
            && let Some(object) = body.local_decl(*base)
        {
            self.methods.entry(*field).or_default().push(Site {
                body,
                stated: &TypeArguments::SYNTHESIZED_USE,
                args: Arguments::Receiver(Some(*base), object.ty),
            });
        }
    }

    /// Adds the writes in `body` of a property that some class has a setter for.
    fn add_setters(&mut self, mir: &'mir Mir, body: MirBody<'mir>) {
        if self.setters.is_empty() {
            return;
        }
        for (local, ty, key) in body_writes(mir, body) {
            for (_, setter) in self
                .setters
                .iter()
                .filter(|(name, _)| key.names(mir, *name))
            {
                self.methods.entry(*setter).or_default().push(Site {
                    body,
                    stated: &TypeArguments::SYNTHESIZED_USE,
                    args: Arguments::Receiver(local, ty),
                });
            }
        }
    }

    /// The calls that may run the function `id`, which is `target`.
    fn that_may_run(&self, id: FuncId, target: &MirFunction) -> impl Iterator<Item = &Site<'mir>> {
        method_name(target)
            .map_or_else(|| self.functions.get(&id), |name| self.methods.get(&name))
            .into_iter()
            .flatten()
    }
}

/// The name of `function`, a method of a class that an object has.
const fn method_name(function: &MirFunction) -> Option<Symbol> {
    match function.origin {
        HirOrigin::ClassMethod { method, .. } => Some(method),
        HirOrigin::Body(_)
        | HirOrigin::ClassConstructor { .. }
        | HirOrigin::ClassStaticMethod { .. } => None,
    }
}
