//! Whether the types of a program let an operation run its code, for either IR.

#![expect(
    clippy::redundant_pub_crate,
    reason = "the lowering and the MIR analyses share these items"
)]

use std::collections::HashSet;

use smelt_hir::{Conversion, Crate, Item, Language, Runs, Symbol, Type, TypeId, TypeInterner};
use smelt_stdlib::runtime_symbols::markers::SMELT_SYMBOL_TO_PRIMITIVE;

use crate::getter_names::ReadKey;
use crate::getters::{Getters, makes_erased_getters, stores_getters};
use crate::{Mir, ObjectProtocols};

/// How many types deep a value is searched for one that brings its own conversion.
const TYPE_DEPTH: usize = 8;

/// What is known of a value that an operation is given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Given {
    /// It is a constant.
    Constant,
    /// It has this type.
    Typed(TypeId),
    /// Nothing.
    Unknown,
}

/// The values of one body: HIR's `ExprId`s or MIR's `Operand`s.
pub(crate) trait Values<V> {
    /// The types of the program.
    fn types(&self) -> &TypeInterner;

    /// The language of the body.
    fn language(&self) -> Language;

    /// What is known of `value`.
    fn given(&self, value: &V) -> Given;

    /// The property that `index` names.
    fn key(&self, index: &V) -> ReadKey;
}

/// What the types of a program let an operation run.
#[derive(Debug)]
pub(crate) struct CodeRules {
    /// Every member read that can run a getter.
    pub(crate) getters: Getters,
    /// Whether an erased record of the program can hold a getter.
    pub(crate) erased_getters: bool,
    /// Whether an object of the program can store a getter as its own property.
    stored_getters: bool,
    /// What the runtime may call on an object of the program.
    protocols: ObjectProtocols,
    /// Classes and interfaces a value of which may convert itself to a primitive.
    converting_classes: HashSet<Symbol>,
    /// Classes an instance of which may answer a comparison itself.
    comparing_classes: HashSet<Symbol>,
}

impl CodeRules {
    /// Those of `mir`.
    pub(crate) fn of_mir(mir: &Mir) -> Self {
        let members = Members::of_mir(mir);
        Self {
            getters: Getters::of_mir(mir),
            erased_getters: makes_erased_getters(mir),
            stored_getters: stores_getters(mir),
            protocols: mir.object_protocols,
            converting_classes: members.with(converts),
            comparing_classes: members.with(compares),
        }
    }

    /// Those of `krate`, where `protocols` is [`Mir::object_protocols`].
    pub(crate) fn of_hir(krate: &Crate, protocols: ObjectProtocols) -> Self {
        let members = Members::of_hir(krate);
        let getters = Getters::of_hir(krate);
        let stored_getters = getters.are_stored();
        let declares_getter = krate.items.iter().any(|item| {
            matches!(item, Item::Class(class)
                if class.descriptors.iter().any(|member| member.getter.is_some()))
        });
        Self {
            getters,
            erased_getters: stored_getters || declares_getter,
            stored_getters,
            protocols,
            converting_classes: members.with(converts),
            comparing_classes: members.with(compares),
        }
    }

    /// Whether the types of `at` let an operation run `code`.
    pub(crate) fn may_run<V>(&self, at: &impl Values<V>, code: &Runs<'_, V>) -> bool {
        match code {
            Runs::Invokes(..) | Runs::Anything => true,
            Runs::Calls(called) => called.iter().any(|value| may_be_callable(at, value)),
            Runs::Converts(to, read) => {
                !self.converts_by_rule(at.language(), *to)
                    && any_runs(at, read, &self.converting_classes)
            }
            Runs::Compares(read) => {
                !self.comparing_classes.is_empty() && any_runs(at, read, &self.comparing_classes)
            }
            // A `Map` takes its keys as they are.
            Runs::Names(object, key) => {
                let is_map = matches!(
                    at.given(object),
                    Given::Typed(ty) if matches!(at.types().get(ty), Some(Type::JsMap(..)))
                );
                !is_map && self.is_own_key(at, key)
            }
            Runs::Keys(keys) => keys.iter().any(|key| self.is_own_key(at, key)),
            Runs::OwnGetters(read) => {
                self.stored_getters && read.iter().any(|value| is_object(at, value))
            }
            Runs::Extracts(value, target) => {
                let reads = || reads_properties(at.types(), *target, 0);
                self.stored_getters && is_object(at, value) && reads()
                    || is_collection(at.types(), *target) && self.iterates(at, value)
            }
            Runs::Iterates(walked) => walked.iter().any(|value| self.iterates(at, value)),
            Runs::Spreads(sources) => sources.iter().any(|source| match at.given(source) {
                Given::Typed(ty) => self.getters.spread_may_run(at.types(), ty),
                Given::Constant | Given::Unknown => true,
            }),
            Runs::Accessors(read) => {
                self.erased_getters && read.iter().any(|value| is_object(at, value))
            }
            Runs::Member(receiver, field) => self.read_runs(at, receiver, ReadKey::Named(*field)),
            Runs::Element(receiver, index) => self.read_runs(at, receiver, at.key(index)),
            Runs::Length(receiver) => self.read_runs(at, receiver, ReadKey::Computed),
        }
    }

    /// Whether the property `key` of `receiver` may be a getter.
    fn read_runs<V>(&self, at: &impl Values<V>, receiver: &V, key: ReadKey) -> bool {
        match at.given(receiver) {
            Given::Typed(ty) => self.getters.read_may_run(at.types(), ty, key),
            Given::Constant | Given::Unknown => true,
        }
    }

    /// Whether stepping through `value` may run an iterator of the program. A list, a
    /// `Map` and the other collections walk themselves, and a generator of a known type
    /// is stepped by operations of its own.
    fn iterates<V>(&self, at: &impl Values<V>, value: &V) -> bool {
        self.protocols.iterate
            && match at.given(value) {
                Given::Constant => false,
                Given::Typed(ty) => !is_walked_by_rule(at.types(), ty),
                Given::Unknown => true,
            }
    }

    /// Whether a conversion `to` this runs no program code in `language`, whatever is
    /// converted. JavaScript calls nothing for a truth value, and for a text or a
    /// number only a member that some object of the program has. `JSON.stringify` calls
    /// `toJSON`, and Python's `bool(x)` may call `x.__bool__`.
    fn converts_by_rule(&self, language: Language, to: Conversion) -> bool {
        language == Language::TypeScript
            && match to {
                Conversion::Truth => true,
                Conversion::Primitive => !self.protocols.convert,
                Conversion::Json => false,
            }
    }

    /// Whether `key`, made the name of a property, may run a conversion the source
    /// wrote. TypeScript lets no other object than an untyped one be a key.
    pub(crate) fn is_own_key<V>(&self, at: &impl Values<V>, key: &V) -> bool {
        let Given::Typed(ty) = at.given(key) else {
            return false;
        };
        match at.types().get(ty) {
            Some(Type::Unknown) => self.protocols.convert || !self.comparing_classes.is_empty(),
            Some(Type::Class { name, .. }) => {
                self.converting_classes.contains(name) || self.comparing_classes.contains(name)
            }
            _ => false,
        }
    }
}

/// Whether one of `values`, or one it holds, may be an instance of one of `classes`.
fn any_runs<V>(at: &impl Values<V>, values: &[&V], classes: &HashSet<Symbol>) -> bool {
    values.iter().any(|value| match at.given(value) {
        Given::Constant => false,
        Given::Typed(ty) => type_runs(at.types(), ty, classes, 0),
        Given::Unknown => true,
    })
}

/// Whether `value` may be an object with properties of its own.
fn is_object<V>(at: &impl Values<V>, value: &V) -> bool {
    match at.given(value) {
        Given::Constant => false,
        Given::Typed(ty) => !matches!(
            at.types().get(ty),
            Some(
                Type::Bool
                    | Type::Int
                    | Type::PyInt
                    | Type::Float
                    | Type::FixedInt(_)
                    | Type::BigInt
                    | Type::String
                    | Type::PyStr
                    | Type::Symbol
                    | Type::PropKey
                    | Type::None(_)
            )
        ),
        Given::Unknown => true,
    }
}

/// Whether `ty` is a collection, which an untyped value becomes by being iterated.
fn is_collection(types: &TypeInterner, ty: TypeId) -> bool {
    let present = smelt_hir::type_normalize::peel_optional(types, ty).0;
    matches!(
        types.get(present),
        Some(Type::List(_) | Type::Set(_) | Type::JsMap(..) | Type::Tuple(_))
    )
}

/// Whether the runtime steps through a value of type `ty` with nothing of the program.
fn is_walked_by_rule(types: &TypeInterner, ty: TypeId) -> bool {
    let present = smelt_hir::type_normalize::peel_optional(types, ty).0;
    if let Some(Type::Union(arms)) = types.get(present) {
        return arms.iter().all(|arm| is_walked_by_rule(types, *arm));
    }
    is_collection(types, present)
        || matches!(
            types.get(present),
            Some(
                Type::Dict(..)
                    | Type::String
                    | Type::PyStr
                    | Type::Variants(_)
                    | Type::Int
                    | Type::PyInt
                    | Type::Float
                    | Type::Bool
                    | Type::BigInt
                    | Type::None(_)
            )
        )
}

/// Whether making a value of type `ty` from an untyped one reads properties of it, or of
/// one it holds. A value taken as `unknown`, as a function or as a primitive is not
/// looked into.
fn reads_properties(types: &TypeInterner, ty: TypeId, depth: usize) -> bool {
    let inner = |part: &TypeId| reads_properties(types, *part, depth.saturating_add(1));
    if depth > TYPE_DEPTH {
        return true;
    }
    match types.get(ty) {
        Some(
            Type::Unknown
            | Type::Bool
            | Type::Int
            | Type::PyInt
            | Type::Float
            | Type::FixedInt(_)
            | Type::BigInt
            | Type::String
            | Type::Variants(_)
            | Type::PyStr
            | Type::Symbol
            | Type::PropKey
            | Type::None(_)
            | Type::Never
            | Type::Function(_),
        ) => false,
        Some(Type::List(item) | Type::Set(item) | Type::Optional(item, _)) => inner(item),
        Some(Type::JsMap(key, value)) => inner(key) || inner(value),
        Some(Type::Tuple(items) | Type::Union(items)) => items.iter().any(inner),
        _ => true,
    }
}

/// Whether `value` may be a function: anything but a constant, a scalar, a string or a
/// collection.
fn may_be_callable<V>(at: &impl Values<V>, value: &V) -> bool {
    match at.given(value) {
        Given::Constant => false,
        Given::Typed(ty) => !matches!(
            at.types().get(ty),
            Some(
                Type::Bool
                    | Type::Int
                    | Type::PyInt
                    | Type::Float
                    | Type::FixedInt(_)
                    | Type::BigInt
                    | Type::String
                    | Type::Variants(_)
                    | Type::PyStr
                    | Type::Symbol
                    | Type::PropKey
                    | Type::None(_)
                    | Type::List(_)
                    | Type::Set(_)
                    | Type::Dict(..)
                    | Type::JsMap(..)
                    | Type::Tuple(_)
            )
        ),
        Given::Unknown => true,
    }
}

/// Whether a value of type `ty`, or one it holds, may bring its own
/// conversion or comparison: a dynamic or generic value, or an instance of one
/// of `classes`, which have such a method in their hierarchy.
fn type_runs(types: &TypeInterner, ty: TypeId, classes: &HashSet<Symbol>, depth: usize) -> bool {
    let inner = |item: &TypeId| type_runs(types, *item, classes, depth.saturating_add(1));
    if depth > TYPE_DEPTH {
        return true;
    }
    match types.get(ty) {
        Some(
            Type::Bool
            | Type::Int
            | Type::PyInt
            | Type::Float
            | Type::FixedInt(_)
            | Type::BigInt
            | Type::String
            | Type::Variants(_)
            | Type::PyStr
            | Type::Symbol
            | Type::PropKey
            | Type::None(_)
            | Type::Never
            | Type::Function(_),
        ) => false,
        Some(Type::List(item) | Type::Set(item) | Type::Optional(item, _)) => inner(item),
        Some(Type::Dict(key, value) | Type::JsMap(key, value)) => inner(key) || inner(value),
        Some(Type::Tuple(items) | Type::Union(items)) => items.iter().any(inner),
        Some(Type::Class { name, .. }) => classes.contains(name),
        _ => true,
    }
}

/// Whether JavaScript makes an object a primitive with its member `name`.
pub(crate) fn makes_primitive(name: &str) -> bool {
    matches!(name, "toString" | "valueOf" | SMELT_SYMBOL_TO_PRIMITIVE)
}

/// Whether JavaScript or Python converts an object with its member `name`.
fn converts(name: &str) -> bool {
    makes_primitive(name) || matches!(name, "toJSON" | "__str__" | "__repr__" | "__format__")
}

/// Whether Python compares or looks up an object with its member `name`.
fn compares(name: &str) -> bool {
    matches!(
        name,
        "__eq__" | "__ne__" | "__lt__" | "__le__" | "__gt__" | "__ge__" | "__hash__"
    )
}

/// The members of the classes and the interfaces of a program.
struct Members<'a> {
    /// The classes.
    classes: Vec<Declared<'a>>,
    /// The interfaces.
    interfaces: Vec<Declared<'a>>,
}

/// One class or interface.
struct Declared<'a> {
    /// Its name.
    name: Symbol,
    /// The names of its members.
    members: Vec<&'a str>,
    /// What a class extends or implements.
    parents: Vec<Symbol>,
}

impl Declared<'_> {
    /// Whether it declares a member that `counts`.
    fn has(&self, counts: fn(&str) -> bool) -> bool {
        self.members.iter().any(|name| counts(name))
    }
}

impl<'a> Members<'a> {
    /// Those of `mir`.
    fn of_mir(mir: &'a Mir) -> Self {
        let spelled = |name: Symbol| mir.symbols.source(name);
        let classes = mir.classes.iter().map(|class| {
            let methods = class.methods.iter().filter_map(|method| {
                let position = usize::try_from(method.0).ok()?;
                mir.functions.get(position).map(|function| function.name)
            });
            let declared = (class.fields.iter().map(|field| field.name))
                .chain(class.descriptors.iter().map(|member| member.name))
                .chain(class.abstract_methods.iter().map(|sig| sig.name))
                .chain(methods);
            let parents = class.base.iter().chain(&class.extra_bases);
            Declared {
                name: class.name,
                members: declared.filter_map(spelled).collect(),
                parents: parents.chain(&class.implements).copied().collect(),
            }
        });
        let interfaces = mir.interfaces.iter().map(|interface| {
            let declared = (interface.fields.iter().map(|field| field.name))
                .chain(interface.methods.iter().map(|sig| sig.name));
            Declared {
                name: interface.name,
                members: declared.filter_map(spelled).collect(),
                parents: Vec::new(),
            }
        });
        Self {
            classes: classes.collect(),
            interfaces: interfaces.collect(),
        }
    }

    /// Those of `krate`.
    fn of_hir(krate: &'a Crate) -> Self {
        let spelled = |name: Symbol| krate.symbols.source(name);
        let mut found = Self {
            classes: Vec::new(),
            interfaces: Vec::new(),
        };
        for item in &krate.items {
            if let Item::Class(class) = item {
                let methods = class.methods.iter().filter_map(|method| {
                    let position = usize::try_from(method.0).ok()?;
                    if let Item::Function(function) = krate.items.get(position)? {
                        Some(function.name)
                    } else {
                        None
                    }
                });
                let declared = (class.fields.iter().map(|field| field.name))
                    .chain(class.descriptors.iter().map(|member| member.name))
                    .chain(class.abstract_methods.iter().map(|sig| sig.name))
                    .chain(methods);
                let parents = class.program_bases().into_iter();
                let implemented = class.implements.iter().map(|heritage| heritage.parent);
                found.classes.push(Declared {
                    name: class.name,
                    members: declared.filter_map(spelled).collect(),
                    parents: parents.chain(implemented).collect(),
                });
            } else if let Item::Interface(interface) = item {
                let declared = (interface.fields.iter().map(|field| field.name))
                    .chain(interface.methods.iter().map(|sig| sig.name));
                found.interfaces.push(Declared {
                    name: interface.name,
                    members: declared.filter_map(spelled).collect(),
                    parents: Vec::new(),
                });
            }
        }
        found
    }

    /// The classes and interfaces a value of which may run source code by a member that
    /// `counts`: each class that declares one (a method, or a property holding one) and
    /// every class related to one by inheritance, since a value of a base type may be
    /// an instance of the class below it. An interface does not tell what else its
    /// objects have, so each counts where a class or an object type declares one.
    fn with(&self, counts: fn(&str) -> bool) -> HashSet<Symbol> {
        let mut found: HashSet<Symbol> = (self.classes.iter())
            .filter(|class| class.has(counts))
            .map(|class| class.name)
            .collect();
        loop {
            let before = found.len();
            for class in &self.classes {
                if found.contains(&class.name) {
                    found.extend(&class.parents);
                } else if class.parents.iter().any(|parent| found.contains(parent)) {
                    found.insert(class.name);
                }
            }
            if found.len() == before {
                break;
            }
        }
        let of_objects = (self.interfaces.iter()).any(|interface| interface.has(counts));
        if of_objects || !found.is_empty() {
            found.extend(self.interfaces.iter().map(|interface| interface.name));
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use smelt_hir::{
        BinOp, Conversion, Crate, Language, Runs, Type, TypeId, TypeInterner, UnaryOp,
    };

    use super::{CodeRules, Given, Values};
    use crate::ObjectProtocols;
    use crate::getter_names::ReadKey;

    /// A body whose values are their types.
    struct Typed(TypeInterner, Language);

    impl Values<TypeId> for Typed {
        fn types(&self) -> &TypeInterner {
            &self.0
        }

        fn language(&self) -> Language {
            self.1
        }

        fn given(&self, value: &TypeId) -> Given {
            Given::Typed(*value)
        }

        fn key(&self, _: &TypeId) -> ReadKey {
            ReadKey::Computed
        }
    }

    /// `Number(x)`, `x + 1`, `-x`, `"a".concat(x)` and every other conversion ask one
    /// rule: an untyped value runs code as soon as some object of the program converts
    /// itself. Only a truth test in TypeScript never does.
    #[test]
    fn converting_an_untyped_value_runs_code() {
        for language in [Language::TypeScript, Language::Python] {
            let mut types = TypeInterner::default();
            let (any, number) = (types.intern(Type::Unknown), types.intern(Type::Float));
            let at = Typed(types, language);
            let rules = |convert| {
                let protocols = ObjectProtocols {
                    convert,
                    iterate: false,
                };
                CodeRules::of_hir(&Crate::new(), protocols)
            };
            let runs = |convert, code: &[Runs<'_, TypeId>]| {
                code.iter().any(|one| rules(convert).may_run(&at, one))
            };
            let is_python = language == Language::Python;
            for op in [BinOp::Add, BinOp::Sub, BinOp::Lt, BinOp::JsLooseEq] {
                assert!(runs(true, &Runs::binary(op, &any, &number)), "{op:?}");
                assert!(runs(true, &Runs::binary(op, &number, &any)), "{op:?}");
                assert!(!runs(true, &Runs::binary(op, &number, &number)), "{op:?}");
            }
            assert!(runs(true, &Runs::unary(UnaryOp::Neg, &any)));
            assert!(runs(true, &[Runs::converts([&number, &any])]));
            assert_eq!(runs(false, &[Runs::converts([&any])]), is_python);
            assert_eq!(runs(true, &Runs::unary(UnaryOp::Not, &any)), is_python);
            assert!(runs(false, &[Runs::Converts(Conversion::Json, vec![&any])]));
        }
    }
}
