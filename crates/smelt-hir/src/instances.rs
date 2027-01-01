//! The one place that says which body a use of a generic declaration reaches.
//!
//! A frontend asks for a declaration at a binding of its type parameters and,
//! where it knows more than the declaration says, at a signature
//! ([`InstanceKey`]). Equal requests are one instance, whatever call, module or
//! alias they come from. The registry lowers nothing: it says what to lower
//! next ([`Instances::next_ready`]) and is told what came of it
//! ([`Instances::settle`]).
//!
//! # Outcomes
//!
//! An instance is [pending](Outcome::Pending) from its request on, so a body
//! that calls itself finds the request it is lowered for. It becomes a
//! [body](Outcome::Body) or [nothing](Outcome::Unresolved), and a body may
//! still be taken back, when one it calls was. It never changes otherwise, so
//! the work ends when every request is settled and no count of rounds is
//! needed.
//!
//! A use of an instance that came to nothing reaches the declaration itself,
//! which works for every binding. It says nothing about another binding: one
//! caller that knows no type costs the callers that do nothing.
//!
//! # Requests without end
//!
//! `f<T>(x: T) { .. f<[T]>([x]) .. }` asks for `T`, `[T]`, `[[T]]`, and so on.
//! A request that a body makes, directly or through others, for its own
//! declaration at types its own are embedded in is not taken
//! ([`Unresolved::ExpandingRecursion`]). By Kruskal's theorem an endless chain
//! of requests always comes to such a pair, since a program has finitely many
//! type constructors.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::{FileId, ItemId, Step, Symbol, Type, TypeId, TypeInterner};

/// How a function is called: the types it takes and gives, and the arguments a
/// call may leave out or pack.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CallSignature {
    /// The type of each parameter, a rest parameter's as the list it is.
    pub params: Vec<TypeId>,
    /// Which parameter takes the rest of the arguments.
    pub rest: Option<usize>,
    /// How many arguments a call cannot leave out.
    pub required_params: Option<usize>,
    /// What a call gives.
    pub return_ty: TypeId,
}

/// A type parameter of a declaration, or of one that encloses it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Binder {
    /// The parameter.
    pub name: Symbol,
    /// Whether the body names it. One neither the body nor the signature names
    /// makes no difference to an instance.
    pub is_read: bool,
}

/// A generic declaration, as its instances are asked for.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Declaration {
    /// The declaration.
    pub item: ItemId,
    /// The type parameters in scope of its body, the outermost first.
    pub binders: Vec<Binder>,
    /// The signature it declares.
    pub signature: CallSignature,
}

/// Which declaration an instance is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Definition {
    /// The one of an item.
    Item(ItemId),
    /// One that runs only as its instances, and so has no item: what its module
    /// knows as `name`.
    Written {
        /// The module it is written in.
        module: FileId,
        /// Its name there.
        name: Symbol,
    },
}

/// What a use says about a parameter of the declaration that is not a type.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Given {
    /// A value parameter takes values of this type.
    Slot(TypeId),
    /// A value parameter is this class, which the body names.
    Class(Definition),
    /// A `ParamSpec` stands for these parameters.
    Parameters(Vec<GivenParameter>),
}

/// One parameter of the list a `ParamSpec` stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct GivenParameter {
    /// Its name, where a call may use it.
    pub name: Option<Symbol>,
    /// Its type, as a call passes it.
    pub ty: TypeId,
    /// How it is passed.
    pub kind: ParameterKind,
}

/// How a call passes a parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ParameterKind {
    /// Always.
    Required,
    /// It may be left out.
    Defaulted,
    /// It takes the rest of the positional arguments, of this type each.
    Rest(TypeId),
    /// It takes the rest of the named arguments, of this type each.
    Keywords(TypeId),
    /// It takes the rest of the named arguments as a value of this type, which names each.
    NamedKeywords(TypeId),
}

/// What makes two requests one instance.
///
/// Built by [`Instances::key`] and [`Instances::key_at`], which leave out what
/// makes no difference: a parameter nothing reads, and a signature that the
/// binding already gives. [`InstanceKey::written`] is the key of a declaration
/// the registry has not been told of.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct InstanceKey {
    /// The declaration, never its name alone.
    declaration: Definition,
    /// What its type parameters are, in the order they are declared.
    binding: Vec<(Symbol, TypeId)>,
    /// The signature asked for, where the declared one at `binding` differs: an
    /// overload's, or a result only the use knows.
    asked: Option<CallSignature>,
    /// What the use says about parameters that are not types, by their names in
    /// order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    given: Vec<(Symbol, Given)>,
}

impl InstanceKey {
    /// The key of `declaration` at `binding`, called as `asked` says, or as it
    /// declares.
    fn new(
        types: &TypeInterner,
        declaration: &Declaration,
        binding: &[(Symbol, TypeId)],
        asked: Option<&CallSignature>,
    ) -> Self {
        let settled = |signature: &CallSignature| CallSignature {
            params: signature
                .params
                .iter()
                .map(|ty| types.settled(*ty))
                .collect(),
            return_ty: types.settled(signature.return_ty),
            ..signature.clone()
        };
        let bound: HashMap<Symbol, TypeId> = binding
            .iter()
            .map(|(name, ty)| (*name, types.settled(*ty)))
            .collect();
        let declared = &declaration.signature;
        let slots = || declared.params.iter().chain([&declared.return_ty]);
        let binding = declaration
            .binders
            .iter()
            .filter(|binder| {
                binder.is_read || slots().any(|slot| types.mentions_param(*slot, binder.name))
            })
            .filter_map(|binder| Some((binder.name, *bound.get(&binder.name)?)))
            .collect();
        let is_declared = |asked: &CallSignature| {
            asked.rest == declared.rest
                && asked.required_params == declared.required_params
                && asked.params.len() == declared.params.len()
                && slots()
                    .zip(asked.params.iter().chain([&asked.return_ty]))
                    .all(|(slot, ty)| is_instance(types, types.settled(*slot), &bound, *ty))
        };
        Self {
            declaration: Definition::Item(declaration.item),
            binding,
            asked: asked.map(settled).filter(|asked| !is_declared(asked)),
            given: Vec::new(),
        }
    }

    /// The key of `declaration`, whose type parameters are `binding`, where the
    /// use gives `given` for others of its parameters.
    #[must_use]
    pub fn written(
        types: &TypeInterner,
        declaration: Definition,
        binding: impl IntoIterator<Item = (Symbol, TypeId)>,
        given: impl IntoIterator<Item = (Symbol, Given)>,
    ) -> Self {
        let settled = |found: Given| match found {
            Given::Slot(ty) => Given::Slot(types.settled(ty)),
            Given::Class(class) => Given::Class(class),
            Given::Parameters(list) => Given::Parameters(
                list.into_iter()
                    .map(|parameter| GivenParameter {
                        ty: types.settled(parameter.ty),
                        kind: match parameter.kind {
                            ParameterKind::Rest(item) => ParameterKind::Rest(types.settled(item)),
                            ParameterKind::Keywords(value) => {
                                ParameterKind::Keywords(types.settled(value))
                            }
                            ParameterKind::NamedKeywords(class) => {
                                ParameterKind::NamedKeywords(types.settled(class))
                            }
                            kind @ (ParameterKind::Required | ParameterKind::Defaulted) => kind,
                        },
                        ..parameter
                    })
                    .collect(),
            ),
        };
        let mut binding: Vec<_> = binding
            .into_iter()
            .map(|(name, ty)| (name, types.settled(ty)))
            .collect();
        binding.sort_by_key(|(name, _)| name.0);
        let mut given: Vec<_> = given
            .into_iter()
            .map(|(name, found)| (name, settled(found)))
            .collect();
        given.sort_by_key(|(name, _)| name.0);
        Self {
            declaration,
            binding,
            asked: None,
            given,
        }
    }

    /// The item of the declaration asked for, where it has one.
    #[must_use]
    pub const fn item(&self) -> Option<ItemId> {
        match self.declaration {
            Definition::Item(item) => Some(item),
            Definition::Written { .. } => None,
        }
    }

    /// What its type parameters are.
    #[must_use]
    pub fn binding(&self) -> &[(Symbol, TypeId)] {
        &self.binding
    }

    /// Whether it is called as the declaration says at [`Self::binding`].
    #[must_use]
    pub const fn is_as_declared(&self) -> bool {
        self.asked.is_none()
    }

    /// The types that tell this instance from another of its declaration.
    fn types(&self) -> impl Iterator<Item = TypeId> {
        let asked = self.asked.iter();
        let given = self.given.iter().flat_map(|(_, given)| match given {
            Given::Slot(ty) => vec![*ty],
            Given::Class(_) => Vec::new(),
            Given::Parameters(list) => list.iter().map(|parameter| parameter.ty).collect(),
        });
        self.binding
            .iter()
            .map(|(_, ty)| *ty)
            .chain(asked.flat_map(|asked| asked.params.iter().copied().chain([asked.return_ty])))
            .chain(given)
    }

    /// Whether this key asks for the declaration of `other` at types those of
    /// `other` are embedded in.
    fn grows_from(&self, made_of: &MadeOf<'_>, other: &Self) -> bool {
        self.declaration == other.declaration
            && self != other
            && self.types().count() == other.types().count()
            && other
                .types()
                .zip(self.types())
                .all(|(small, large)| made_of.embeds(small, large))
    }
}

/// Whether `ty` is `declared` with each parameter of `bound` replaced.
fn is_instance(
    types: &TypeInterner,
    declared: TypeId,
    bound: &HashMap<Symbol, TypeId>,
    ty: TypeId,
) -> bool {
    !types.search_pairs((declared, ty), |(declared, ty), from, to| {
        if let Type::TypeParam { name } = from
            && let Some(given) = bound.get(name)
        {
            return Step::found(*given != ty);
        }
        if declared == ty {
            // The same type, unless it mentions a parameter that is something else.
            return Step::found(bound.iter().any(|(name, given)| {
                types.mentions_param(declared, *name) && !is_param(types, *given, *name)
            }));
        }
        Step::found_or_into(!same_constructor(from, to))
    })
}

/// Whether `ty` is the type parameter `name`.
fn is_param(types: &TypeInterner, ty: TypeId, name: Symbol) -> bool {
    matches!(types.get(ty), Some(Type::TypeParam { name: found }) if *found == name)
}

/// Whether two types differ in nothing but the types they are made of.
fn same_constructor(one: &Type, other: &Type) -> bool {
    if one.children().count() != other.children().count() {
        return false;
    }
    let hollow = |ty: &Type| ty.try_map_children(|_| Some(TypeId(0)));
    hollow(one) == hollow(other)
}

/// The fields of a record type, each with its name.
pub type Fields = Vec<(Symbol, TypeId)>;

/// The fields of a record type the compiler made for an object, `None` for any
/// other class.
pub type Shape<'a> = dyn Fn(Symbol) -> Option<Fields> + 'a;

/// A pair of types [`MadeOf::embeds`] is being asked of.
struct Asked {
    /// The smaller and the larger type.
    pair: (TypeId, TypeId),
    /// Whether the two are being compared part by part, not the smaller one
    /// with a part of the larger.
    is_matched: bool,
}

/// What types are made of.
struct MadeOf<'a> {
    /// The types.
    types: &'a TypeInterner,
    /// The records the compiler made: each is a name of its own, so only its
    /// fields say how two of them compare.
    shape: &'a Shape<'a>,
}

impl MadeOf<'_> {
    /// Whether `small` is `large` with parts left out (homeomorphic embedding):
    /// `number` in `[number]`, `Map<string, T>` in `Map<string, T[]>`, and
    /// `[A]` in `[A, B]`.
    fn embeds(&self, small: TypeId, large: TypeId) -> bool {
        self.embeds_below(small, large, &mut Vec::new())
    }

    /// [`Self::embeds`], asked while the pairs of `asked` are.
    ///
    /// A record may hold itself, so a pair can lead back to itself. If two
    /// types made the same way were met in between, the records are alike all
    /// the way round and the pair holds. If not, the way only went down into
    /// the parts of `large` and found nothing.
    fn embeds_below(&self, small: TypeId, large: TypeId, asked: &mut Vec<Asked>) -> bool {
        if small == large {
            return true;
        }
        let pair = (small, large);
        if let Some(from) = asked.iter().position(|earlier| earlier.pair == pair) {
            return asked.iter().skip(from).any(|earlier| earlier.is_matched);
        }
        let (Some(inner), Some(outer)) = (self.types.get(small), self.types.get(large)) else {
            return false;
        };
        let (inner_parts, outer_parts) = (self.parts(inner), self.parts(outer));
        asked.push(Asked {
            pair,
            is_matched: false,
        });
        let is_below = outer_parts
            .iter()
            .any(|part| self.embeds_below(small, *part, asked));
        if let Some(own) = asked.last_mut() {
            own.is_matched = true;
        }
        let mut held = outer_parts.iter();
        let is_embedded = is_below
            || self.same_label(inner, outer)
                && inner_parts.iter().all(|part| {
                    held.by_ref()
                        .any(|other| self.embeds_below(*part, *other, asked))
                });
        asked.pop();
        is_embedded
    }

    /// The types `ty` is made of.
    fn parts(&self, ty: &Type) -> Vec<TypeId> {
        self.fields(ty).map_or_else(
            || ty.children().collect(),
            |fields| fields.into_iter().map(|(_, field)| field).collect(),
        )
    }

    /// The fields of `ty`, a record the compiler made.
    fn fields(&self, ty: &Type) -> Option<Fields> {
        if let Type::Class { name, .. } = ty {
            (self.shape)(*name)
        } else {
            None
        }
    }

    /// Whether `inner` and `outer` make a type of their parts the same way. A
    /// program has finitely many ways: one that takes any number of parts is
    /// one, whatever the number.
    fn same_label(&self, inner: &Type, outer: &Type) -> bool {
        match (inner, outer) {
            (Type::Tuple(_), Type::Tuple(_))
            | (Type::Union(_), Type::Union(_))
            | (Type::Function(_), Type::Function(_)) => true,
            _ => match (self.fields(inner), self.fields(outer)) {
                (Some(small), Some(large)) => small
                    .iter()
                    .map(|(name, _)| name)
                    .eq(large.iter().map(|(name, _)| name)),
                (None, None) => same_constructor(inner, outer),
                _ => false,
            },
        }
    }
}

/// Why a request came to nothing. The use reaches the declaration itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Unresolved {
    /// The body erases a value at this binding, or says of one what it is not.
    DoesNotSettle,
    /// The body asks for itself at ever larger types.
    ExpandingRecursion,
    /// The module of the declaration was lowered before it was asked for.
    ModuleIsLowered,
}

/// What a request came to.
#[expect(
    variant_size_differences,
    reason = "an item id is one word, and boxing it would cost another"
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Outcome {
    /// Asked for and not lowered yet, or being lowered.
    Pending,
    /// The function lowered for it.
    Body(ItemId),
    /// No body of its own, for this reason.
    Unresolved(Unresolved),
}

/// An instance of the registry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct InstanceId(u32);

impl InstanceId {
    /// Its place in the order the instances were asked for in.
    #[must_use]
    pub const fn index(self) -> u32 {
        self.0
    }
}

/// One request and its state.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Instance {
    /// What was asked for.
    key: InstanceKey,
    /// What came of it.
    outcome: Outcome,
    /// The instance whose body asked for it first.
    asked_by: Option<InstanceId>,
    /// The instances its body cannot be lowered without.
    waits_for: HashSet<InstanceId>,
}

/// Every instance of a program; see the module docs.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(from = "Stored", into = "Stored")]
pub struct Instances {
    /// The declarations that can have instances.
    declared: HashMap<ItemId, Declaration>,
    /// The instances, in the order they were asked for.
    all: Vec<Instance>,
    /// Where each key is in `all`.
    by_key: HashMap<InstanceKey, InstanceId>,
}

/// [`Instances`] without what follows from the rest.
#[derive(Serialize, Deserialize)]
struct Stored {
    /// The declarations, in the order of their items.
    declared: Vec<Declaration>,
    /// The instances, in the order they were asked for.
    all: Vec<Instance>,
}

impl From<Stored> for Instances {
    fn from(stored: Stored) -> Self {
        let by_key = stored
            .all
            .iter()
            .zip(0..)
            .map(|(instance, index)| (instance.key.clone(), InstanceId(index)))
            .collect();
        let declared = stored.declared.into_iter();
        Self {
            declared: declared.map(|found| (found.item, found)).collect(),
            all: stored.all,
            by_key,
        }
    }
}

impl From<Instances> for Stored {
    fn from(instances: Instances) -> Self {
        let mut declared: Vec<_> = instances.declared.into_values().collect();
        declared.sort_by_key(|found| found.item.0);
        Self {
            declared,
            all: instances.all,
        }
    }
}

impl Instances {
    /// Whether nothing can have an instance.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.declared.is_empty()
    }

    /// Say that `declaration` can be lowered at other types.
    pub fn declare(&mut self, declaration: Declaration) {
        self.declared.insert(declaration.item, declaration);
    }

    /// The signature `item` declares; `None` when it can have no instance.
    #[must_use]
    pub fn signature_of(&self, item: ItemId) -> Option<&CallSignature> {
        Some(&self.declared.get(&item)?.signature)
    }

    /// The key of `item` at `binding`, called as `asked` says; `None` when
    /// `item` can have no instance.
    #[must_use]
    pub fn key(
        &self,
        types: &TypeInterner,
        item: ItemId,
        binding: &[(Symbol, TypeId)],
        asked: &CallSignature,
    ) -> Option<InstanceKey> {
        let declaration = self.declared.get(&item)?;
        Some(InstanceKey::new(types, declaration, binding, Some(asked)))
    }

    /// The key of `item` at `binding`, called as it declares.
    #[must_use]
    pub fn key_at(
        &self,
        types: &TypeInterner,
        item: ItemId,
        binding: &[(Symbol, TypeId)],
    ) -> Option<InstanceKey> {
        let declaration = self.declared.get(&item)?;
        Some(InstanceKey::new(types, declaration, binding, None))
    }

    /// Ask for `key`, on behalf of the body lowered for `asked_by`. Asking
    /// again gives the same instance. `shape` says what a record the compiler
    /// made is made of ([`crate::Crate::request_instance`] does).
    pub fn request(
        &mut self,
        (types, shape): (&TypeInterner, &Shape<'_>),
        key: InstanceKey,
        asked_by: Option<InstanceId>,
    ) -> InstanceId {
        if let Some(known) = self.by_key.get(&key) {
            return *known;
        }
        let grows = self
            .askers(asked_by)
            .any(|asker| key.grows_from(&MadeOf { types, shape }, &asker.key));
        let id = InstanceId(u32::try_from(self.all.len()).unwrap_or(u32::MAX));
        self.by_key.insert(key.clone(), id);
        self.all.push(Instance {
            key,
            outcome: if grows {
                Outcome::Unresolved(Unresolved::ExpandingRecursion)
            } else {
                Outcome::Pending
            },
            asked_by,
            waits_for: HashSet::new(),
        });
        id
    }

    /// `from` and the instances that led to it.
    fn askers(&self, from: Option<InstanceId>) -> impl Iterator<Item = &Instance> {
        std::iter::successors(from.and_then(|id| self.instance(id)), |instance| {
            self.instance(instance.asked_by?)
        })
    }

    /// The instance `id`.
    fn instance(&self, id: InstanceId) -> Option<&Instance> {
        self.all.get(id.0 as usize)
    }

    /// The instance asked for as `key`.
    #[must_use]
    pub fn find(&self, key: &InstanceKey) -> Option<InstanceId> {
        self.by_key.get(key).copied()
    }

    /// What `id` was asked for as.
    #[must_use]
    pub fn key_of(&self, id: InstanceId) -> Option<&InstanceKey> {
        self.instance(id).map(|instance| &instance.key)
    }

    /// What came of `id`.
    #[must_use]
    pub fn outcome(&self, id: InstanceId) -> Option<Outcome> {
        self.instance(id).map(|instance| instance.outcome)
    }

    /// The body `key` reaches, once it has one.
    #[must_use]
    pub fn body(&self, key: &InstanceKey) -> Option<ItemId> {
        match self.outcome(self.find(key)?)? {
            Outcome::Body(item) => Some(item),
            Outcome::Pending | Outcome::Unresolved(_) => None,
        }
    }

    /// Every body that was made, with what asked for it.
    pub fn bodies(&self) -> impl Iterator<Item = (&InstanceKey, ItemId)> {
        self.all
            .iter()
            .filter_map(|instance| match instance.outcome {
                Outcome::Body(item) => Some((&instance.key, item)),
                Outcome::Pending | Outcome::Unresolved(_) => None,
            })
    }

    /// Leave `id` until each of `others` is settled.
    pub fn wait(&mut self, id: InstanceId, others: impl IntoIterator<Item = InstanceId>) {
        let open = others
            .into_iter()
            .filter(|other| self.outcome(*other) == Some(Outcome::Pending))
            .collect();
        if let Some(instance) = self.all.get_mut(id.0 as usize) {
            instance.waits_for = open;
        }
    }

    /// Say what came of `id`. A body can still come to nothing; nothing else
    /// changes a settled instance. Returns whether this did.
    pub fn settle(&mut self, id: InstanceId, outcome: Outcome) -> bool {
        let Some(instance) = self.all.get_mut(id.0 as usize) else {
            return false;
        };
        let moves = matches!(
            (instance.outcome, outcome),
            (Outcome::Pending, Outcome::Body(_) | Outcome::Unresolved(_))
                | (Outcome::Body(_), Outcome::Unresolved(_))
        );
        if moves {
            instance.outcome = outcome;
            instance.waits_for.clear();
            for other in &mut self.all {
                other.waits_for.remove(&id);
            }
        }
        moves
    }

    /// The first of the pending instances `among` picks that waits for no
    /// other.
    pub fn next_ready(&self, among: impl Fn(&InstanceKey) -> bool) -> Option<InstanceId> {
        self.all
            .iter()
            .zip(0..)
            .find(|(instance, _)| {
                instance.outcome == Outcome::Pending
                    && instance.waits_for.is_empty()
                    && among(&instance.key)
            })
            .map(|(_, index)| InstanceId(index))
    }

    /// The pending instances `among` picks.
    pub fn pending(&self, among: impl Fn(&InstanceKey) -> bool) -> Vec<InstanceId> {
        self.all
            .iter()
            .zip(0..)
            .filter(|(instance, _)| instance.outcome == Outcome::Pending && among(&instance.key))
            .map(|(_, index)| InstanceId(index))
            .collect()
    }

    /// How many instances of the same declaration were asked for before `id`.
    #[must_use]
    pub fn requests_before(&self, id: InstanceId) -> usize {
        let item = self.key_of(id).and_then(InstanceKey::item);
        let before = self.all.iter().take(id.0 as usize);
        before.filter(|own| own.key.item() == item).count()
    }

    /// How many instances of `declaration` were asked for.
    #[must_use]
    pub fn requests_of(&self, declaration: ItemId) -> usize {
        self.all
            .iter()
            .filter(|instance| instance.key.item() == Some(declaration))
            .count()
    }
}

#[cfg(test)]
mod tests;
