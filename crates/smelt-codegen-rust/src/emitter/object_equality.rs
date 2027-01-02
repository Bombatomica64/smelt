//! Python's `==` between an instance of a class and a value of another type.
//!
//! `x == y` asks the `__eq__` of the one, then that of the other, and when neither
//! says it asks whether the two are one object. An instance has the `__eq__` of the
//! first class of its method resolution order that has one, and a slot of a class
//! may hold an instance of any class below it. So the answer for two types is that
//! of each pair of classes their slots may hold.
//!
//! `proofs/src/Objects.antt` proves that the answer is that of any two such values.

use std::collections::{HashMap, HashSet};

use smelt_hir::{ClassKind, PyEnumData, Symbol, Type, TypeId};
use smelt_mir::{HirOrigin, Mir, MirClass, MirClassProtocol, MirField};
use smelt_stdlib::StdlibClass;

use crate::class_polymorphism::polymorphic_ancestors;
use crate::classes::class_self_type;
use crate::runtime_demand::type_holds;
use crate::stdlib::stdlib_class_of_class_symbol;

/// How two values of different types compare, where one is an instance of a class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ObjectEquality {
    /// No two of them are equal.
    Never,
    /// They are equal when they are one object, which both slots hold by handle.
    SameObject,
    /// Only the values can say.
    Asks,
}

impl ObjectEquality {
    /// What holds of two pairs of classes at once.
    const fn and(self, other: Self) -> Self {
        match (self, other) {
            (Self::Asks, _) | (_, Self::Asks) => Self::Asks,
            (Self::SameObject, _) | (_, Self::SameObject) => Self::SameObject,
            (Self::Never, Self::Never) => Self::Never,
        }
    }
}

/// The kinds of builtin values: only two of one kind can be equal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum ValueKind {
    /// `None`.
    None,
    /// `int`, `float`, `bool`, and an `IntEnum`.
    Number,
    /// `str`, and a `StrEnum`.
    Text,
    /// `list`.
    List,
    /// `tuple`, and a named one.
    Tuple,
    /// `set`, `frozenset`, and a view of a dictionary.
    Set,
    /// `dict`, a `TypedDict`, and the dictionaries of `collections`.
    Dict,
    /// `range`.
    Range,
    /// `collections.deque`.
    Deque,
    /// `bytes`.
    Bytes,
    /// `pathlib.Path`.
    Path,
}

impl ValueKind {
    /// That of the values of a builtin type; `None` for any other.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other type has no value of a builtin kind"
    )]
    const fn of(kind: &Type) -> Option<Self> {
        Some(match kind {
            Type::None(_) => Self::None,
            Type::PyInt | Type::Float | Type::Bool => Self::Number,
            Type::PyStr | Type::Variants(_) => Self::Text,
            Type::List(_) => Self::List,
            Type::Tuple(_) => Self::Tuple,
            Type::Set(_) => Self::Set,
            Type::Dict(..) => Self::Dict,
            _ => return None,
        })
    }

    /// That of the values of `class`, one of Python's library that the runtime writes;
    /// `None` for one that compares by which object it is.
    fn of_library(class: StdlibClass) -> Option<Self> {
        use smelt_stdlib::PyLibraryClass as Library;
        [
            (StdlibClass::PyTuple, Self::Tuple),
            (StdlibClass::PyFrozenSet, Self::Set),
            (StdlibClass::PyDictView, Self::Set),
            (StdlibClass::PyCounter, Self::Dict),
            (StdlibClass::PyDefaultDict, Self::Dict),
            (StdlibClass::PyOrderedDict, Self::Dict),
            (StdlibClass::PyRangeObject, Self::Range),
            (StdlibClass::PyDeque, Self::Deque),
            (StdlibClass::PyLibrary(Library::Bytes), Self::Bytes),
            (StdlibClass::PyLibrary(Library::Path), Self::Path),
        ]
        .into_iter()
        .find_map(|(known, kind)| (known == class).then_some(kind))
    }
}

/// What an `__eq__` says of another object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OwnEquality {
    /// That of `object`: nothing, but of itself.
    Silent,
    /// That of `@dataclass`: an instance of the same class has equal fields.
    Fields,
    /// A written one that takes nothing for equal but instances of related classes.
    Relatives,
    /// That of a builtin value: another one of its kind has equal contents.
    Value(ValueKind),
    /// Any other.
    Written,
}

impl OwnEquality {
    /// That of the objects of `class`, one of Python's library; `None` where no rule here
    /// says it.
    fn of_library(class: StdlibClass) -> Option<Self> {
        use smelt_stdlib::PyLibraryClass as Library;
        let is_silent = matches!(
            class,
            StdlibClass::PyException
                | StdlibClass::PyLibrary(
                    Library::TextFile
                        | Library::BinaryFile
                        | Library::Match
                        | Library::ArgumentParser
                        | Library::Commands
                        | Library::Completed
                        | Library::TemporaryDirectory
                )
        );
        let kind = || ValueKind::of_library(class).map(Self::Value);
        if is_silent {
            Some(Self::Silent)
        } else {
            kind()
        }
    }

    /// That of the instances of `class`.
    fn of(mir: &Mir, class: &MirClass) -> Self {
        let mut order = mir.class_mro(class.name).into_iter();
        order
            .find_map(|above| Self::declared(mir, mir.class_named(above)?))
            .unwrap_or(Self::Silent)
    }

    /// The one `class` has itself.
    fn declared(mir: &Mir, class: &MirClass) -> Option<Self> {
        let said = |by: fn(&MirClassProtocol) -> Option<Self>| class.protocols.iter().find_map(by);
        let is_written = || {
            let mut methods = class.methods.iter().filter_map(|id| mir.function(*id));
            methods.any(|function| {
                matches!(function.origin, HirOrigin::ClassMethod { method, .. }
                    if mir.symbols.get(method) == Some("__eq__"))
            })
        };
        // The front end writes the `__eq__` of a `TypedDict` itself.
        said(|protocol| {
            matches!(protocol, MirClassProtocol::PyTypedDict { .. })
                .then_some(Self::Value(ValueKind::Dict))
        })
        // It resolves the `__eq__` of a class with this protocol.
        .or_else(|| {
            said(|protocol| {
                let MirClassProtocol::Eq { written, .. } = protocol else {
                    return None;
                };
                Some(written.map_or(Self::Relatives, |_| Self::Written))
            })
        })
        .or_else(|| is_written().then_some(Self::Written))
        .or_else(|| {
            said(|protocol| {
                if let MirClassProtocol::PyEnum { also } = protocol {
                    return Some(Self::Value(match also.as_ref()? {
                        PyEnumData::Int => ValueKind::Number,
                        PyEnumData::Str => ValueKind::Text,
                    }));
                }
                matches!(protocol, MirClassProtocol::PyNamedTuple)
                    .then_some(Self::Value(ValueKind::Tuple))
            })
        })
        .or_else(|| match &class.kind {
            ClassKind::DataclassLike { compared, .. } => compared.as_ref().map(|_| Self::Fields),
            ClassKind::Plain | ClassKind::Abstract => None,
        })
    }
}

/// Whether the `==` of an instance of `class` runs an `__eq__` the program wrote, which
/// need not take the instance for equal to itself.
pub(crate) fn runs_written_equality(mir: &Mir, class: &MirClass) -> bool {
    matches!(
        OwnEquality::of(mir, class),
        OwnEquality::Written | OwnEquality::Relatives
    )
}

/// What a slot of one type may hold.
pub(super) struct Held {
    /// The class of each such value, `None` for none of the program, with its `__eq__`.
    kinds: Vec<(Option<Symbol>, OwnEquality)>,
    /// Whether the slot holds the object by handle.
    is_handle: bool,
    /// Whether it is a value of Python's library that the runtime writes. No rule
    /// compares one with a value of its kind and another type.
    is_of_library: bool,
    /// Whether it is an exception. One of Python's classes is of the runtime's one type
    /// for them, which also holds an instance of any exception class of the program.
    is_exception: bool,
}

impl Held {
    /// What a slot of type `kind` holds; `None` for one that is no class of the
    /// program, no function, no value of a builtin kind, and no object of the library
    /// whose `==` is known here.
    fn at(mir: &Mir, is_handle: impl Fn(Symbol) -> bool, kind: &Type) -> Option<Self> {
        let of_no_class = |own| Self {
            kinds: vec![(None, own)],
            is_handle: false,
            is_of_library: false,
            is_exception: false,
        };
        let of_class = |class: &MirClass| (Some(class.name), OwnEquality::of(mir, class));
        if let Type::Class { name, .. } = kind {
            let Some(class) = mir.class_named(*name) else {
                let library = stdlib_class_of_class_symbol(mir, *name)?;
                let mut held = Self {
                    is_of_library: true,
                    is_exception: library == StdlibClass::PyException,
                    ..of_no_class(OwnEquality::of_library(library)?)
                };
                if held.is_exception {
                    let program = mir.classes.iter().filter(|class| is_exception(mir, class));
                    held.kinds.extend(program.map(of_class));
                }
                return Some(held);
            };
            return Some(Self {
                kinds: mir.classes_deriving_from(*name).map(of_class).collect(),
                is_handle: is_handle(*name),
                is_of_library: false,
                is_exception: is_exception(mir, class),
            });
        }
        if matches!(kind, Type::Function(_)) {
            return Some(of_no_class(OwnEquality::Silent));
        }
        ValueKind::of(kind).map(|value| of_no_class(OwnEquality::Value(value)))
    }

    /// What a slot of type `kind` holds, if that is a class of the program.
    pub(super) fn of_class(mir: &Mir, kind: &Type) -> Option<Self> {
        let is_own = matches!(kind, Type::Class { name, .. } if mir.class_named(*name).is_some());
        is_own.then(|| Self::at(mir, |_| false, kind)).flatten()
    }

    /// What an object equal to one of these has in common with it; `None` where it may
    /// have nothing, because a written `__eq__` says so.
    fn commons(&self) -> Option<Vec<Common>> {
        let mut commons = Vec::new();
        commons.extend(self.is_exception.then_some(Common::Exception));
        for (class, own) in &self.kinds {
            commons.extend(class.map(Common::Class));
            match own {
                OwnEquality::Written => return None,
                OwnEquality::Relatives => commons.push(Common::Relatives),
                OwnEquality::Value(kind) => commons.push(Common::Kind(*kind)),
                OwnEquality::Silent | OwnEquality::Fields => {}
            }
        }
        Some(commons)
    }

    /// Whether each value is one of a builtin kind that compares as its number, its
    /// text or its items do. The entries of a `TypedDict` are not read here.
    fn is_plain_value(&self) -> bool {
        let is_plain = |own| matches!(own, OwnEquality::Value(kind) if kind != ValueKind::Dict);
        !self.is_of_library && self.kinds.iter().all(|(_, own)| is_plain(*own))
    }

    /// Whether each value is held by handle and an `__eq__` the program writes may
    /// say of one that it is not equal to itself.
    fn may_differ_from_itself(&self) -> bool {
        let is_told = |own| matches!(own, OwnEquality::Written | OwnEquality::Relatives);
        self.is_handle && self.kinds.iter().any(|(_, own)| is_told(*own))
    }

    /// How a value of one slot compares with one of another.
    fn compared_with(&self, other: &Self) -> ObjectEquality {
        if self.is_exception && other.is_exception && (self.is_of_library || other.is_of_library) {
            let mut kinds = self.kinds.iter().chain(&other.kinds);
            return if self.is_of_library
                && other.is_of_library
                && kinds.all(|(_, own)| *own == OwnEquality::Silent)
            {
                ObjectEquality::SameObject
            } else {
                ObjectEquality::Asks
            };
        }
        let pairs = self
            .kinds
            .iter()
            .flat_map(|one| other.kinds.iter().map(move |beside| (*one, *beside)));
        let equality = pairs.fold(ObjectEquality::Never, |known, (one, beside)| {
            known.and(of_pair(one, beside))
        });
        if equality == ObjectEquality::SameObject && !(self.is_handle && other.is_handle) {
            return ObjectEquality::Asks;
        }
        equality
    }
}

/// Whether the instances of `class`, one of the program, are exceptions.
fn is_exception(mir: &Mir, class: &MirClass) -> bool {
    let mut above = mir.class_mro(class.name).into_iter();
    above.any(|name| {
        mir.class_named(name).is_some_and(|found| {
            let mut protocols = found.protocols.iter();
            protocols.any(|protocol| matches!(protocol, MirClassProtocol::PyException { .. }))
        })
    })
}

/// What a value of the library class `kind` holds that its `==` compares; `None` where
/// a function or an instance of the program is among it, which Rust may not compare.
fn library_parts(mir: &Mir, kind: &Type) -> Option<Vec<TypeId>> {
    let is_of_program = |part: &Type| {
        matches!(part, Type::Function(_))
            || matches!(part, Type::Class { name, .. } if mir.class_named(*name).is_some())
    };
    if type_holds(mir, kind, is_of_program) {
        return None;
    }
    let parts = kind.children().map(|part| match mir.types.get(part) {
        // The set that a frozen set is stored as is no value of the program.
        Some(Type::Set(member)) if is_frozen_set(mir, kind) => *member,
        _ => part,
    });
    Some(parts.collect())
}

/// Whether `kind` is Python's `frozenset`.
fn is_frozen_set(mir: &Mir, kind: &Type) -> bool {
    matches!(kind, Type::Class { name, .. }
        if stdlib_class_of_class_symbol(mir, *name) == Some(StdlibClass::PyFrozenSet))
}

/// How two objects compare, by the class and the `__eq__` of each.
fn of_pair(
    (class, own): (Option<Symbol>, OwnEquality),
    (other, beside): (Option<Symbol>, OwnEquality),
) -> ObjectEquality {
    match (own, beside) {
        (OwnEquality::Written, _) | (_, OwnEquality::Written) => ObjectEquality::Asks,
        (OwnEquality::Silent, _) if class.is_some() && class == other => ObjectEquality::SameObject,
        _ if class.is_some() && class == other => ObjectEquality::Asks,
        (OwnEquality::Relatives, OwnEquality::Relatives) => ObjectEquality::Asks,
        (OwnEquality::Value(kind), OwnEquality::Value(opposite)) if kind == opposite => {
            ObjectEquality::Asks
        }
        _ => ObjectEquality::Never,
    }
}

/// What two objects have in common when [`Held::compared_with`] does not say they are never equal,
/// unless one of them has a written `__eq__`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[expect(
    variant_size_differences,
    reason = "eight bytes that are a key for a moment"
)]
enum Common {
    /// Their class.
    Class(Symbol),
    /// The kind of builtin value they compare as.
    Kind(ValueKind),
    /// An `__eq__` that takes instances of related classes for equal.
    Relatives,
    /// That both are exceptions: one of the library may be of a class of the program.
    Exception,
}

/// Several slots, by what an object has in common with those they hold: each is compared
/// with the few that may be equal to it, and not with all.
#[derive(Default)]
pub(super) struct Rivals {
    /// How many slots there are.
    count: usize,
    /// The slots that hold an object with each.
    sharing: HashMap<Common, Vec<usize>>,
    /// Those that may hold one equal to any object.
    open: Vec<usize>,
}

impl Rivals {
    /// Those of the slots that hold `slots`; `None` is one of which nothing is known.
    pub(super) fn of<'held>(slots: impl IntoIterator<Item = Option<&'held Held>>) -> Self {
        let mut made = Self::default();
        for slot in slots {
            match slot.and_then(Held::commons) {
                Some(commons) => {
                    for common in commons {
                        made.sharing.entry(common).or_default().push(made.count);
                    }
                }
                None => made.open.push(made.count),
            }
            made.count = made.count.saturating_add(1);
        }
        made
    }

    /// The slots that may hold an object equal to one of `held`, in order.
    pub(super) fn like(&self, held: Option<&Held>) -> Vec<usize> {
        let Some(commons) = held.and_then(Held::commons) else {
            return (0..self.count).collect();
        };
        let sharing = commons.iter().filter_map(|common| self.sharing.get(common));
        let mut found: Vec<usize> = sharing.flatten().chain(&self.open).copied().collect();
        found.sort_unstable();
        found.dedup();
        found
    }
}

/// How a value of type `one` compares with one of the other type `other`, neither of
/// them an optional or a union; `is_handle` says which classes have shared instances.
pub(crate) fn object_equality(
    mir: &Mir,
    is_handle: impl Fn(Symbol) -> bool,
    one: &Type,
    other: &Type,
) -> ObjectEquality {
    match (
        Held::at(mir, &is_handle, one),
        Held::at(mir, &is_handle, other),
    ) {
        (Some(held), Some(beside)) => held.compared_with(&beside),
        _ => ObjectEquality::Asks,
    }
}

/// The nearest class that the classes `one` and `other` both are or derive from, when
/// its slots hold an instance of either by handle (it is one of `polymorphic`): the
/// `==` of two such slots asks the two objects.
pub(super) fn class_of_both(
    mir: &Mir,
    polymorphic: &HashSet<Symbol>,
    one: &Type,
    other: &Type,
) -> Option<TypeId> {
    let (Type::Class { name, .. }, Type::Class { name: beside, .. }) = (one, other) else {
        return None;
    };
    let slots_of = |class: Symbol| {
        let own = polymorphic.contains(&class).then_some(class);
        own.into_iter()
            .chain(polymorphic_ancestors(mir, polymorphic, class))
    };
    let shared = slots_of(*name).find(|slot| slots_of(*beside).any(|found| found == *slot))?;
    // A slot of a generic class is one for each list of type arguments.
    let class = mir.class_named(shared)?;
    class
        .type_params
        .is_empty()
        .then(|| class_self_type(mir, shared))?
}

/// Whether an object of type `kind`, held by handle, may be unequal to itself.
/// Python finds such a one in a container all the same.
pub(crate) fn may_differ_from_itself(
    mir: &Mir,
    is_handle: impl Fn(Symbol) -> bool,
    kind: &Type,
) -> bool {
    Held::at(mir, is_handle, kind).is_some_and(|held| held.may_differ_from_itself())
}

/// The fields of `kind`, in order, when each value of it is a named tuple and
/// compares as the tuple of them.
pub(super) fn named_tuple_fields(mir: &Mir, kind: &Type) -> Option<Vec<MirField>> {
    let Type::Class { name, .. } = kind else {
        return None;
    };
    let class = mir.class_named(*name)?;
    let is_tuple = |protocol: &_| matches!(protocol, MirClassProtocol::PyNamedTuple);
    let held = Held::at(mir, |_| false, kind)?;
    let is_value = |(_, own): &(_, OwnEquality)| *own == OwnEquality::Value(ValueKind::Tuple);
    (class.protocols.iter().any(is_tuple) && held.kinds.iter().all(is_value))
        .then(|| class.fields.clone())
}

/// What `==` of two values of the types `members`, the arms of a union or the two
/// sides, asks: each part of them may be compared with each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MembersEquality {
    /// The types decide it.
    Typed,
    /// Some pair is compared as its two objects say.
    Objects,
    /// Some part has no type that says what it is.
    Erased,
}

/// See [`MembersEquality`]; `handles` are the classes with shared instances,
/// `polymorphic` those of them that have a class below, and `are_items` says whether
/// the members are compared as the items of a container.
pub(crate) fn members_equality(
    mir: &Mir,
    handles: &HashSet<Symbol>,
    polymorphic: &HashSet<Symbol>,
    members: &[TypeId],
    are_items: bool,
) -> MembersEquality {
    let mut parts = Vec::from(members);
    let mut seen = HashSet::new();
    let mut asks = false;
    let (mut objects, mut values) = (Vec::new(), Vec::new());
    let (mut is_dynamic, mut has_function) = (false, false);
    while let Some(ty) = parts.pop() {
        if !seen.insert(ty) {
            continue;
        }
        let Some(kind) = mir.types.get(ty) else {
            return MembersEquality::Erased;
        };
        if let Type::Optional(..) | Type::Union(_) = kind {
            parts.extend(kind.children());
            continue;
        }
        // A value of no static type compares itself with any that holds no function.
        if *kind == Type::PyValue {
            is_dynamic = true;
            continue;
        }
        if matches!(kind, Type::Function(_)) {
            has_function = true;
        }
        let Some(held) = Held::at(mir, |name| handles.contains(&name), kind) else {
            // An object of a class outside the program: an exception, a date.
            if !matches!(kind, Type::Class { .. }) {
                return MembersEquality::Erased;
            }
            asks = true;
            continue;
        };
        if is_builtin_value(kind) {
            parts.extend(kind.children());
            values.push((kind, held));
        } else if held.is_of_library {
            match library_parts(mir, kind) {
                Some(held_parts) => parts.extend(held_parts),
                None => asks = true,
            }
            objects.push((kind, held));
        } else {
            let fields = named_tuple_fields(mir, kind).into_iter().flatten();
            parts.extend(fields.map(|field| field.ty));
            objects.push((kind, held));
        }
    }
    if is_dynamic && has_function {
        return MembersEquality::Erased;
    }
    let rivals = Rivals::of(objects.iter().chain(&values).map(|(_, held)| Some(held)));
    let is_typed = objects.iter().enumerate().all(|(at, (kind, one))| {
        let later = rivals.like(Some(one)).into_iter().filter(|slot| *slot > at);
        let mut others = later.filter_map(|slot| {
            let value = || values.get(slot.checked_sub(objects.len())?);
            objects.get(slot).or_else(value)
        });
        others.all(|(beside, other)| {
            one.compared_with(other) != ObjectEquality::Asks
                || one.is_plain_value() && other.is_plain_value()
                || (are_items || !one.may_differ_from_itself())
                    && class_of_both(mir, polymorphic, kind, beside).is_some()
        })
    });
    if asks || !is_typed {
        MembersEquality::Objects
    } else {
        MembersEquality::Typed
    }
}

/// Whether `==` of a value of `kind` with one of another builtin type is decided by
/// the two types.
pub(super) const fn is_builtin_value(kind: &Type) -> bool {
    ValueKind::of(kind).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every `__eq__` an object can have.
    fn every_equality() -> Vec<OwnEquality> {
        let kinds = [
            ValueKind::None,
            ValueKind::Number,
            ValueKind::Text,
            ValueKind::List,
            ValueKind::Tuple,
            ValueKind::Set,
            ValueKind::Dict,
            ValueKind::Range,
            ValueKind::Deque,
            ValueKind::Bytes,
            ValueKind::Path,
        ];
        let others = [
            OwnEquality::Silent,
            OwnEquality::Fields,
            OwnEquality::Relatives,
            OwnEquality::Written,
        ];
        let values = kinds.into_iter().map(OwnEquality::Value);
        values.chain(others).collect()
    }

    /// A slot that holds one object.
    fn holding(kind: (Option<Symbol>, OwnEquality)) -> Held {
        Held {
            kinds: vec![kind],
            is_handle: true,
            is_of_library: false,
            is_exception: false,
        }
    }

    /// The slots [`Rivals`] leaves out are the ones [`of_pair`] says `Never` of, for any
    /// two objects: of one class, of two, and of none.
    #[test]
    fn only_slots_that_are_never_equal_are_left_out() {
        let classes = [None, Some(Symbol(1)), Some(Symbol(2))];
        let kinds: Vec<_> = classes
            .into_iter()
            .flat_map(|class| every_equality().into_iter().map(move |own| (class, own)))
            .collect();
        let slots: Vec<Held> = kinds.iter().copied().map(holding).collect();
        let rivals = Rivals::of(slots.iter().map(Some));
        let (mut left_out, mut kept) = (0_usize, 0_usize);
        for (one, slot) in kinds.iter().zip(&slots) {
            let like = rivals.like(Some(slot));
            assert!(like.is_sorted(), "{like:?}");
            for (at, other) in kinds.iter().enumerate() {
                if like.contains(&at) {
                    kept += 1_usize;
                    continue;
                }
                left_out += 1_usize;
                let equality = of_pair(*one, *other);
                assert_eq!(equality, ObjectEquality::Never, "{one:?} and {other:?}");
            }
        }
        assert!(left_out > kept, "{left_out} left out, {kept} kept");
    }

    /// An exception of the library is compared with every exception of the program.
    #[test]
    fn exceptions_are_never_left_out() {
        let exception = |class, is_of_library| Held {
            is_of_library,
            is_exception: true,
            ..holding((class, OwnEquality::Silent))
        };
        let (library, own) = (exception(None, true), exception(Some(Symbol(1)), false));
        let rivals = Rivals::of([Some(&library), Some(&own)]);
        assert_eq!(library.compared_with(&own), ObjectEquality::Asks);
        assert_eq!(rivals.like(Some(&library)), [0, 1]);
        assert_eq!(rivals.like(Some(&own)), [0, 1]);
    }

    /// A slot of which nothing is known is compared with every other.
    #[test]
    fn a_slot_nobody_knows_is_never_left_out() {
        let fields = |class| holding((Some(Symbol(class)), OwnEquality::Fields));
        let (one, other) = (fields(1), fields(2));
        let rivals = Rivals::of([Some(&one), None, Some(&other)]);
        assert_eq!(rivals.like(Some(&one)), [0, 1]);
        assert_eq!(rivals.like(Some(&other)), [1, 2]);
        assert_eq!(rivals.like(None), [0, 1, 2]);
    }
}
