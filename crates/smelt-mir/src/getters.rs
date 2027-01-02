//! Which member reads can run a getter.
//!
//! A read of a class member declared `get x()` (a Python property) calls its
//! function, whether the class declares the getter or inherits it. An interface
//! stores a getter of the object literal or the class instance behind it, and
//! runs it on each read: a member of an interface counts when an object literal
//! computes it, or when a class with a getter of that name, or the type of such a
//! literal, can be assigned to the interface ([`ClassShape::fits`]). A class is an
//! object too, with its static accessors ([`static_sides`]). An object literal with a `get` and no declared type is a
//! string-keyed record of erased values, and a read of any member of such a
//! record can call it.
//!
//! A read of a wholly erased value is counted when the program has a getter of
//! that name ([`GetterNames`]): one an object stores, or one a class declares,
//! whose instance the value may be. Counting every such read would add an erased
//! temporary ahead of each.

use std::collections::{HashMap, HashSet};

use smelt_hir::{Symbol, Type, TypeId, TypeInterner, TypeParamDef};

use crate::getter_names::{GetterNames, ReadKey, STATIC_GETTER, STATIC_SETTER};
use crate::json_extras::decode_targets;
use crate::stray_properties::{PropertyKey, property_writes};
use crate::{
    BasicBlock, Callee, Constant, HirOrigin, Mir, MirDescriptor, Operand, Read, Rvalue, Terminator,
};

/// The getters of one program.
#[derive(Debug, Default)]
pub(crate) struct Getters {
    /// Each class with the name of a getter an instance of it or of a subclass
    /// has, and each interface with the name of a member a getter can answer. A
    /// host class is here only when a class of the program extends it. A type
    /// parameter has the pairs of the types its bound names; two of one name
    /// share theirs.
    members: HashSet<(Symbol, Symbol)>,
    /// Those an object literal or a property descriptor stores in a record keyed by
    /// name. A typed one is then a view of the object that stores it, and a read of
    /// it can call the getter too.
    stored: GetterNames,
    /// These and those the classes declare: what an erased value can have.
    declared: GetterNames,
    /// Each interface whose type declares all that its records keep, and whether one
    /// of its fields can be a getter an object stores.
    in_spreads: HashMap<Symbol, bool>,
}

/// What a type says about the values it admits, as far as it can rule out that
/// one type is assignable to another.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
enum Kind {
    /// A boolean.
    Bool,
    /// A number.
    Number,
    /// A `bigint`.
    BigInt,
    /// A string.
    Text,
    /// A function, a method included.
    Function,
    /// Any other type: it rules nothing out.
    Open,
}

impl Kind {
    /// That of `ty`, its absences left out.
    fn of(types: &TypeInterner, ty: TypeId) -> Self {
        let present = types.get(smelt_hir::type_normalize::peel_optional(types, ty).0);
        if matches!(present, Some(Type::Bool)) {
            Self::Bool
        } else if matches!(present, Some(Type::Int | Type::PyInt | Type::Float)) {
            Self::Number
        } else if matches!(present, Some(Type::BigInt)) {
            Self::BigInt
        } else if matches!(present, Some(Type::String | Type::PyStr)) {
            Self::Text
        } else if matches!(present, Some(Type::Function(_))) {
            Self::Function
        } else {
            Self::Open
        }
    }

    /// Whether a value of this kind can be one of `other`.
    fn meets(self, other: Self) -> bool {
        self == other || self == Self::Open || other == Self::Open
    }
}

/// A class as the getter analysis sees it.
#[derive(Debug, Default, Clone)]
struct ClassShape {
    /// Its bases.
    bases: Vec<Symbol>,
    /// The names of its instance getters.
    getters: HashSet<Symbol>,
    /// Its fields, getters and methods.
    members: HashMap<Symbol, Kind>,
    /// Whether it extends a class the program does not declare, whose members
    /// are not listed.
    has_host_base: bool,
}

/// A member an interface declares.
#[derive(Debug, Clone, Copy)]
struct Wanted {
    /// Its name.
    name: Symbol,
    /// The kind of its type.
    kind: Kind,
    /// Whether a value must have it.
    is_required: bool,
}

impl Wanted {
    /// The member `name` of type `ty`.
    fn of(types: &TypeInterner, name: Symbol, ty: TypeId, optional: bool) -> Self {
        Self {
            name,
            kind: Kind::of(types, ty),
            is_required: !optional && !matches!(types.get(ty), Some(Type::Optional(..))),
        }
    }
}

impl ClassShape {
    /// Lists `members`.
    fn has(&mut self, types: &TypeInterner, members: impl Iterator<Item = (Symbol, TypeId)>) {
        self.members
            .extend(members.map(|(name, ty)| (name, Kind::of(types, ty))));
    }

    /// Lists the methods `names`.
    fn has_methods(&mut self, names: impl IntoIterator<Item = Symbol>) {
        self.members
            .extend(names.into_iter().map(|name| (name, Kind::Function)));
    }

    /// Lists `getters`.
    fn has_getters(
        &mut self,
        types: &TypeInterner,
        getters: impl Iterator<Item = (Symbol, TypeId)>,
    ) {
        for (name, ty) in getters {
            self.getters.insert(name);
            self.members.insert(name, Kind::of(types, ty));
        }
    }

    /// The members of `interfaces` that one of these getters answers, in an
    /// interface an instance can be assigned to.
    fn seen_as(&self, interfaces: &Interfaces) -> Vec<(Symbol, Symbol)> {
        if self.getters.is_empty() {
            return Vec::new();
        }
        let mut answered = Vec::new();
        for (interface, wanted) in interfaces {
            let mut own = wanted
                .iter()
                .filter(|want| self.getters.contains(&want.name))
                .peekable();
            if own.peek().is_some() && self.fits(wanted) {
                answered.extend(own.map(|want| (*interface, want.name)));
            }
        }
        answered
    }

    /// Whether an instance can be assigned to an interface with the members
    /// `wanted`: it has every required one, and each it has at a type that can be
    /// the declared one. Answers yes when the types do not decide.
    fn fits(&self, wanted: &[Wanted]) -> bool {
        wanted.iter().all(|want| {
            self.members.get(&want.name).map_or_else(
                || !want.is_required || self.has_host_base,
                |kind| kind.meets(want.kind),
            )
        })
    }
}

/// The classes of a program by name.
type Classes = HashMap<Symbol, ClassShape>;

/// The interfaces and object shapes of a program, with their members.
type Interfaces = Vec<(Symbol, Vec<Wanted>)>;

impl Getters {
    /// Those of `krate`.
    pub(crate) fn of_hir(krate: &smelt_hir::Crate) -> Self {
        let mut classes = Classes::new();
        let mut interfaces = Interfaces::new();
        for item in &krate.items {
            if let smelt_hir::Item::Class(class) = item {
                let shape = classes.entry(class.name).or_default();
                shape.bases = class.program_bases();
                shape.has(&krate.types, class.fields.iter().map(|it| (it.name, it.ty)));
                shape.has_methods(class.abstract_methods.iter().map(|method| method.name));
                shape.has_getters(
                    &krate.types,
                    class
                        .descriptors
                        .iter()
                        .filter(|member| member.getter.is_some() && !member.is_static)
                        .map(|member| (member.name, member.read_ty)),
                );
            } else if let smelt_hir::Item::Interface(interface) = item {
                let fields = interface.fields.iter();
                let wanted = fields.map(|it| Wanted::of(&krate.types, it.name, it.ty, it.optional));
                interfaces.push((interface.name, wanted.collect()));
            } else if let smelt_hir::Item::Function(function) = item
                && let smelt_hir::FunctionOwner::ClassMethod { class, method } = function.owner
            {
                classes.entry(class).or_default().has_methods([method]);
            }
        }
        let mut params = Vec::new();
        for item in &krate.items {
            if let smelt_hir::Item::Class(class) = item {
                params.extend(&class.type_params);
            } else if let smelt_hir::Item::Function(function) = item {
                params.extend(&function.type_params);
            }
        }
        let spelled = |name| krate.names.get(name).or_else(|| krate.symbols.source(name));
        let functions = krate.items.iter().filter_map(|item| {
            let smelt_hir::Item::Function(function) = item else {
                return None;
            };
            let smelt_hir::FunctionOwner::ClassStaticMethod { class, method } = function.owner
            else {
                return None;
            };
            Some((class, spelled(method)?, function.return_ty))
        });
        let statics = krate.items.iter().filter_map(|item| {
            let smelt_hir::Item::Class(class) = item else {
                return None;
            };
            Some((class.name, &class.static_fields))
        });
        let fields = statics.flat_map(|(class, own)| own.iter().map(move |it| (class, it)));
        let sides = static_sides(
            (&krate.types, spelled),
            (&classes, &interfaces),
            fields.map(|(class, it)| (class, it.name, it.ty)),
            functions,
        );
        Self {
            stored: GetterNames::stored(krate),
            declared: GetterNames::declared(krate),
            ..Self::of(&classes, &sides, &interfaces, &krate.accessor_fields)
                .bounded(&krate.types, &params)
        }
    }

    /// Those of `mir`.
    pub(crate) fn of_mir(mir: &Mir) -> Self {
        Self::of_mir_with(mir, |member| member.getter.is_some(), |_| false)
    }

    /// The setters of `mir`, which stores run. Where there is only a getter, a store
    /// throws and runs nothing.
    pub(crate) fn for_stores(mir: &Mir) -> Self {
        Self {
            stored: mir.setter_names.clone(),
            declared: mir.setter_names.clone(),
            ..Self::of_mir_with(mir, |member| member.setter.is_some(), |_| false)
        }
    }

    /// Those of `mir` whose class member `counts`, where an object may have been given
    /// each property `added` admits.
    fn of_mir_with(
        mir: &Mir,
        counts: impl Fn(&MirDescriptor) -> bool,
        added: impl Fn(Symbol) -> bool,
    ) -> Self {
        let mut classes = Classes::new();
        for class in &mir.classes {
            let shape = classes.entry(class.name).or_default();
            shape.bases = class
                .base
                .iter()
                .chain(&class.extra_bases)
                .copied()
                .collect();
            shape.has(&mir.types, class.fields.iter().map(|it| (it.name, it.ty)));
            shape.has_methods(class.abstract_methods.iter().map(|method| method.name));
            shape.has_getters(
                &mir.types,
                class
                    .descriptors
                    .iter()
                    .filter(|member| counts(member) && !member.is_static)
                    .map(|member| (member.name, member.read_ty)),
            );
        }
        for function in &mir.functions {
            if let HirOrigin::ClassMethod { class, method, .. } = function.origin {
                classes.entry(class).or_default().has_methods([method]);
            }
        }
        let interfaces: Interfaces = mir
            .interfaces
            .iter()
            .map(|interface| {
                let fields = interface.fields.iter();
                let wanted = fields.map(|it| {
                    let may_lack = it.optional || added(it.name);
                    Wanted::of(&mir.types, it.name, it.ty, may_lack)
                });
                (interface.name, wanted.collect())
            })
            .collect();
        let of_classes = mir.classes.iter().flat_map(|class| &class.type_params);
        let of_functions = mir
            .functions
            .iter()
            .flat_map(|function| &function.type_params);
        let params: Vec<_> = of_classes.chain(of_functions).collect();
        let spelled = |name| mir.names.get(name).or_else(|| mir.symbols.source(name));
        let functions = mir.functions.iter().filter_map(|function| {
            let HirOrigin::ClassStaticMethod { class, method, .. } = function.origin else {
                return None;
            };
            Some((class, spelled(method)?, function.return_ty))
        });
        let fields = mir.classes.iter().flat_map(|class| {
            let own = class.static_fields.iter();
            own.map(|it| (class.name, it.name, it.ty))
        });
        let sides = static_sides(
            (&mir.types, spelled),
            (&classes, &interfaces),
            fields,
            functions,
        );
        let mut in_spreads = HashMap::new();
        // A record decoded from JSON may keep properties that its type does not declare.
        if decode_targets(mir).is_empty() {
            for interface in &mir.interfaces {
                let mut names = interface.fields.iter().map(|field| field.name);
                let is_told = names.any(|name| mir.stored_getters.may_be(name));
                in_spreads.insert(interface.name, is_told);
            }
        }
        Self {
            stored: mir.stored_getters.clone(),
            declared: mir.declared_getters.clone(),
            in_spreads,
            ..Self::of(&classes, &sides, &interfaces, &mir.accessor_fields)
                .bounded(&mir.types, &params)
        }
    }

    /// Those `classes` declare or inherit, those of the `interfaces` such a class
    /// or its static side, one of `sides`, fits, and the `computed` properties of object
    /// literals.
    fn of(
        classes: &Classes,
        sides: &Classes,
        interfaces: &Interfaces,
        computed: &[(Symbol, Symbol)],
    ) -> Self {
        let declared: HashSet<(Symbol, Symbol)> = classes
            .iter()
            .flat_map(|(class, shape)| shape.getters.iter().map(|name| (*class, *name)))
            .collect();
        let edges = || {
            classes
                .iter()
                .flat_map(|(class, shape)| shape.bases.iter().map(|base| (*class, *base)))
        };
        // A value of a class can be an instance of a subclass that has the getter.
        let overriding = along(declared, &edges().collect::<Vec<_>>());
        let mut members: HashSet<(Symbol, Symbol)> = overriding
            .into_iter()
            .chain(computed.iter().copied())
            .collect();
        for class in classes.keys() {
            let whole = with_inherited(classes, *class);
            members.extend(whole.getters.iter().map(|name| (*class, *name)));
            members.extend(whole.seen_as(interfaces));
        }
        for class in sides.keys() {
            members.extend(with_inherited(sides, *class).seen_as(interfaces));
        }
        // An object literal's own shape is seen as others too.
        for (interface, wanted) in interfaces {
            let own = ClassShape {
                getters: computed
                    .iter()
                    .filter(|(owner, _)| owner == interface)
                    .map(|(_, name)| *name)
                    .collect(),
                members: wanted.iter().map(|it| (it.name, it.kind)).collect(),
                ..ClassShape::default()
            };
            members.extend(own.seen_as(interfaces));
        }
        Self {
            members,
            stored: GetterNames::default(),
            declared: GetterNames::default(),
            in_spreads: HashMap::new(),
        }
    }

    /// With the type parameters `params`, each read as the types of its bound.
    fn bounded(mut self, types: &TypeInterner, params: &[&TypeParamDef]) -> Self {
        let edges: Vec<(Symbol, Symbol)> = params
            .iter()
            .filter_map(|param| Some((param.name, param.constraint?)))
            .flat_map(|(name, bound)| {
                named_arms(types, bound)
                    .into_iter()
                    .map(move |arm| (arm, name))
            })
            .collect();
        self.members = along(self.members, &edges);
        self
    }

    /// Whether a read of the property `key` of a value of type `receiver` can run a
    /// getter.
    pub(crate) fn read_may_run(
        &self,
        types: &TypeInterner,
        receiver: TypeId,
        key: ReadKey,
    ) -> bool {
        let present = smelt_hir::type_normalize::peel_optional(types, receiver).0;
        if let Some(Type::Class { name: owner, .. } | Type::TypeParam { name: owner }) =
            types.get(present)
        {
            return match key {
                ReadKey::Named(name) => self.members.contains(&(*owner, name)),
                ReadKey::Number | ReadKey::Computed => {
                    self.members.iter().any(|(class, _)| class == owner)
                }
            };
        }
        if let Some(Type::Union(members)) = types.get(present) {
            return members
                .iter()
                .any(|arm| self.read_may_run(types, *arm, key));
        }
        if matches!(types.get(present), Some(Type::Unknown)) {
            return self.declared.may_answer(key);
        }
        if let Some(Type::Dict(named_by, _)) = types.get(present) {
            return is_untyped_record(types, present)
                || matches!(types.get(*named_by), Some(Type::String | Type::PropKey))
                    && self.stored.may_answer(key);
        }
        false
    }

    /// Whether a read of the property `key` of a value of type `receiver` can run
    /// a getter that the type does not tell of: the value is erased or a record, or
    /// the program computes the key, and a getter has that name. A record of typed
    /// values is no instance of a class, so only a stored getter can be in it.
    pub(crate) fn may_run_untold_getter(
        &self,
        types: &TypeInterner,
        receiver: TypeId,
        key: ReadKey,
    ) -> bool {
        let present = smelt_hir::type_normalize::peel_optional(types, receiver).0;
        if let Some(Type::Union(arms)) = types.get(present) {
            return arms
                .iter()
                .any(|arm| self.may_run_untold_getter(types, *arm, key));
        }
        if let Some(Type::Dict(_, value)) = types.get(present)
            && !matches!(types.get(*value), Some(Type::Unknown))
        {
            return self.stored.may_answer(key);
        }
        let is_untold = match types.get(present) {
            Some(Type::Unknown | Type::Dict(..)) => true,
            Some(Type::Class { .. } | Type::TypeParam { .. }) => key.name().is_none(),
            _ => false,
        };
        is_untold && self.declared.may_answer(key)
    }

    /// Whether a record of the program can store a getter.
    pub(crate) fn are_stored(&self) -> bool {
        self.stored.may_answer(ReadKey::Computed)
    }

    /// Whether a read of the declared property `member` of a value of type
    /// `receiver` can run a getter: of an instance, of a record, of a type
    /// parameter bounded by one, or of a union with one among its arms.
    pub(crate) fn declared_read_may_run(
        &self,
        types: &TypeInterner,
        receiver: TypeId,
        member: Symbol,
    ) -> bool {
        named_arms(types, receiver)
            .into_iter()
            .any(|owner| self.members.contains(&(owner, member)))
    }

    /// Whether spreading an object of type `source` into a literal can run a getter.
    /// It reads the properties the type declares, and any other the object was parsed
    /// with, but none of a class: those are the prototype's.
    pub(crate) fn spread_may_run(&self, types: &TypeInterner, source: TypeId) -> bool {
        let present = smelt_hir::type_normalize::peel_optional(types, source).0;
        let told = match types.get(present) {
            Some(Type::Class { name, .. }) => self.in_spreads.get(name).copied(),
            _ => None,
        };
        told.unwrap_or_else(|| self.are_stored())
    }

    /// Whether `member` of a class instance or a record of type `receiver` can be
    /// an accessor property.
    pub(crate) fn member_may_be_accessor(
        &self,
        types: &TypeInterner,
        receiver: TypeId,
        member: Symbol,
    ) -> bool {
        let present = smelt_hir::type_normalize::peel_optional(types, receiver).0;
        matches!(types.get(present), Some(Type::Class { name, .. }) if self.members.contains(&(*name, member)))
    }
}

/// Whether `ty` is a string-keyed record of values without a type, which keeps a
/// getter as one of them.
pub(crate) fn is_untyped_record(types: &TypeInterner, ty: TypeId) -> bool {
    matches!(types.get(ty), Some(Type::Dict(key, value))
        if matches!(types.get(*key), Some(Type::String | Type::PyStr))
            && matches!(types.get(*value), Some(Type::Unknown)))
}

/// The classes, interfaces and type parameters `ty` is a union of, its absences
/// left out.
fn named_arms(types: &TypeInterner, ty: TypeId) -> Vec<Symbol> {
    let mut names = Vec::new();
    let mut ahead = vec![ty];
    while let Some(next) = ahead.pop() {
        let present = types.get(smelt_hir::type_normalize::peel_optional(types, next).0);
        if let Some(Type::Union(arms)) = present {
            ahead.extend(arms);
        } else if let Some(Type::Class { name, .. } | Type::TypeParam { name }) = present {
            names.push(*name);
        }
    }
    names
}

/// Whether the property `name` of the record `record` can be a getter of the object it is
/// read from, when that has no static type.
///
/// An object literal's getter of that name can always be, since the literal may be given
/// its other properties later. A class's can where an instance has what the record
/// requires: its own members, and those the program writes to a value without a type.
pub fn untyped_getters(mir: &Mir) -> impl Fn(Symbol, Symbol) -> bool {
    let spelled = |name| mir.names.get(name).or_else(|| mir.symbols.source(name));
    let mut names = HashSet::new();
    let mut is_any = false;
    for (receiver, key) in property_writes(mir) {
        let held = smelt_hir::type_normalize::peel_optional(&mir.types, receiver).0;
        if !matches!(mir.types.get(held), Some(Type::Unknown))
            && !is_untyped_record(&mir.types, held)
        {
            continue;
        }
        match key {
            PropertyKey::Field(name) => names.extend(spelled(name)),
            PropertyKey::Named(name) => {
                names.insert(name.as_str());
            }
            PropertyKey::Computed => is_any = true,
        }
    }
    let added = |name| is_any || spelled(name).is_none_or(|text| names.contains(text));
    let found = Getters::of_mir_with(mir, |member| member.getter.is_some(), added);
    move |record, name| found.stored.may_be(name) || found.members.contains(&(record, name))
}

/// Whether an erased record of `mir` can hold a getter: an object literal or a
/// class of the program declares one, or the program installs property
/// descriptors. Where this is false, a read of an erased record is only a read.
pub(crate) fn makes_erased_getters(mir: &Mir) -> bool {
    mir.classes.iter().any(|class| {
        class
            .descriptors
            .iter()
            .any(|member| member.getter.is_some())
    }) || stores_getters(mir)
}

/// Whether an erased record of `mir` can store a getter as an own property.
///
/// An object literal built as such a record declares one, a typed record that
/// has one is erased, or the program installs property descriptors. An instance
/// keeps its class's getters apart from its properties.
#[must_use]
pub fn stores_getters(mir: &Mir) -> bool {
    !mir.accessor_fields.is_empty()
        || any_block(mir, |block| {
            block.statements.iter().any(|statement| {
                matches!(
                    statement.value(),
                    Some(Rvalue::DefineProperties { .. } | Rvalue::ReflectDefine { .. })
                )
            }) || matches!(
                &block.terminator,
                Some(Terminator::Call { callee: Callee::Op(value, _), .. })
                    if matches!(**value, Rvalue::DefineProperties { .. } | Rvalue::ReflectDefine { .. })
            )
        })
        || spells_marker(mir, smelt_stdlib::runtime_symbols::markers::SMELT_GET)
}

/// Whether the program creates a `Proxy`.
#[must_use]
pub fn makes_proxies(mir: &Mir) -> bool {
    spells_marker(mir, smelt_stdlib::runtime_symbols::markers::SMELT_NEW_PROXY)
}

/// Whether a block of the program is one `found` looks for.
fn any_block(mir: &Mir, found: impl Fn(&BasicBlock) -> bool) -> bool {
    mir.bodies().any(|body| body.blocks.iter().any(&found))
}

/// Whether an operation of the program takes the text `marker`.
fn spells_marker(mir: &Mir, marker: &str) -> bool {
    let marked = |operand: &Operand| matches!(operand, Operand::Const(Constant::String(text)) if text == marker);
    any_block(mir, |block| {
        let mut found = false;
        for statement in &block.statements {
            statement.reads(|read| {
                if let Read::Operand(operand) = read {
                    found |= marked(operand);
                }
            });
        }
        if let Some(end) = &block.terminator {
            end.reads(|operand| found |= marked(operand));
        }
        found
    })
}

/// The class named `name` with what it inherits; its own members win.
fn with_inherited(classes: &Classes, name: Symbol) -> ClassShape {
    let mut whole = ClassShape::default();
    let mut seen = HashSet::new();
    let mut ahead = vec![name];
    while let Some(next) = ahead.pop() {
        if !seen.insert(next) {
            continue;
        }
        let Some(shape) = classes.get(&next) else {
            whole.has_host_base = true;
            continue;
        };
        whole.getters.extend(&shape.getters);
        for (member, kind) in &shape.members {
            whole.members.entry(*member).or_insert(*kind);
        }
        ahead.extend(&shape.bases);
    }
    whole
}

/// Each of `classes` as the object the class itself is: its static fields `(class,
/// name, type)` and its static methods `(class, spelling, return type)`, an accessor
/// among them under the name of its property, and the `name` and `length` of a function.
/// Only the members some interface declares are listed.
fn static_sides<'text>(
    (types, spelled): (&TypeInterner, impl Fn(Symbol) -> Option<&'text str>),
    (classes, interfaces): (&Classes, &Interfaces),
    fields: impl Iterator<Item = (Symbol, Symbol, TypeId)>,
    methods: impl Iterator<Item = (Symbol, &'text str, TypeId)>,
) -> Classes {
    let mut wanted: HashMap<&str, HashSet<Symbol>> = HashMap::new();
    for want in interfaces.iter().flat_map(|(_, members)| members) {
        if let Some(text) = spelled(want.name) {
            wanted.entry(text).or_default().insert(want.name);
        }
    }
    let named = |text: &str| wanted.get(text).into_iter().flatten().copied();
    let mut sides = Classes::new();
    for (class, shape) in classes {
        let side = sides.entry(*class).or_default();
        side.bases.clone_from(&shape.bases);
        for (text, kind) in [("name", Kind::Text), ("length", Kind::Number)] {
            side.members.extend(named(text).map(|name| (name, kind)));
        }
    }
    for (class, name, ty) in fields {
        let side = sides.entry(class).or_default();
        side.members.insert(name, Kind::of(types, ty));
    }
    for (class, text, answered) in methods {
        let side = sides.entry(class).or_default();
        let getter = text.strip_prefix(STATIC_GETTER);
        if let Some(property) = getter.or_else(|| text.strip_prefix(STATIC_SETTER)) {
            // A setter says nothing of the type here.
            let kind = getter.map_or(Kind::Open, |_| Kind::of(types, answered));
            side.getters.extend(named(property));
            side.members
                .extend(named(property).map(|name| (name, kind)));
        } else {
            side.has_methods(named(text));
        }
    }
    sides
}

/// `getters`, and each handed on from the first class of an edge to the second,
/// as far as the edges lead.
fn along(
    mut getters: HashSet<(Symbol, Symbol)>,
    edges: &[(Symbol, Symbol)],
) -> HashSet<(Symbol, Symbol)> {
    let mut fresh: Vec<_> = getters.iter().copied().collect();
    while let Some((owner, name)) = fresh.pop() {
        for (_, next) in edges.iter().filter(|(from, _)| *from == owner) {
            if getters.insert((*next, name)) {
                fresh.push((*next, name));
            }
        }
    }
    getters
}

#[cfg(test)]
mod tests {
    use super::{ClassShape, Classes, Getters};
    use smelt_hir::Symbol;

    /// A read through a class can run the getter a subclass at any depth
    /// answers the member with, and one through a sibling cannot. Python lets
    /// a property replace an attribute the base class declares.
    #[test]
    fn a_class_has_the_getters_of_its_subclasses() {
        let [base, middle, leaf, sibling, step] = [1, 2, 3, 4, 5].map(Symbol);
        let class = |bases: &[Symbol], getters: &[Symbol]| ClassShape {
            bases: bases.to_vec(),
            getters: getters.iter().copied().collect(),
            ..ClassShape::default()
        };
        let classes = Classes::from([
            (base, class(&[], &[])),
            (middle, class(&[base], &[])),
            (leaf, class(&[middle], &[step])),
            (sibling, class(&[base], &[])),
        ]);
        let found = Getters::of(&classes, &Classes::new(), &Vec::new(), &[]).members;
        for owner in [base, middle, leaf] {
            assert!(found.contains(&(owner, step)), "{owner:?} in {found:?}");
        }
        assert!(!found.contains(&(sibling, step)), "{found:?}");
    }
}
