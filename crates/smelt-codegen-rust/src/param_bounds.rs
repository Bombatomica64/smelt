//! What the generic Python bodies of a program ask of a value of a type parameter.
//!
//! A body that only writes such a value needs a type argument with a Python text, and
//! one that compares two of them a type argument with `==`. Rust says both as bounds,
//! `SmeltPyRepr` and `PartialEq`, and every type parameter carries the sum of what the
//! bodies ask. The bounds hold where every value of the program meets them; in any other
//! program, or where a body asks more, the type parameters carry `SmeltPyTyped`
//! (`runtime_demand::Need::PyTypedParams`), which answers everything at run time.
//!
//! A type parameter that keys a dictionary or is in a set carries the hash of its keys
//! in any program, by itself (`classes::map_key_bounds`).

#![expect(
    clippy::redundant_pub_crate,
    reason = "asked by the demand, which picks the bounds"
)]

use std::collections::HashSet;

use smelt_hir::{BinOp, Language, Symbol, Type, TypeId};
use smelt_mir::{BasicBlock, Constant, LocalDecl, Mir, MirClassProtocol, Operand, Rvalue};
use smelt_stdlib::StdlibClass;

use crate::emitter::object_equality::runs_written_equality;
use crate::generic_inspection::{inspected_type, is_equality};
use crate::reachable_types::ReachableTypes;
use crate::runtime_demand::{assigned_values, reads_type_param};

/// How a body compares the values of a type parameter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum ParamEquality {
    /// One with another: `left == right`.
    Values,
    /// As items of a container too, where the same object is found without `==`.
    Items,
}

/// What a body asks of the values of its type parameters.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ParamAsks {
    /// Their text.
    pub(crate) text: bool,
    /// Whether they are equal.
    pub(crate) equality: Option<ParamEquality>,
    /// A comparison that no trait answers: with a value of another type, or by identity.
    pub(crate) more: bool,
}

impl ParamAsks {
    /// What all bodies of `mir` ask.
    pub(crate) fn of(mir: &Mir) -> Self {
        crate::record_identity::bodies(mir)
            .fold(Self::default(), |all, (locals, blocks, language)| {
                all.and(Self::of_body(mir, locals, blocks, language))
            })
    }

    /// What one body asks.
    pub(crate) fn of_body(
        mir: &Mir,
        locals: &[LocalDecl],
        blocks: &[BasicBlock],
        language: Language,
    ) -> Self {
        let written = Self {
            text: writes_type_param_text(mir, locals, blocks)
                || raises_type_param_key(mir, locals, blocks),
            ..Self::default()
        };
        if language != Language::Python {
            return written;
        }
        assigned_values(blocks).fold(written, |all, value| {
            all.and(Self::of_comparison(mir, locals, value))
        })
    }

    /// What both ask.
    fn and(self, other: Self) -> Self {
        Self {
            text: self.text || other.text,
            equality: self.equality.max(other.equality),
            more: self.more || other.more,
        }
    }

    /// What `value` asks if it compares values of a type parameter: by `==`, by `is`, or
    /// by the search `in` and `list.index` make.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "only the operations that compare ask for an equality"
    )]
    fn of_comparison(mir: &Mir, locals: &[LocalDecl], value: &Rvalue) -> Self {
        let holds_param = |operand: &Operand| reads_type_param(mir, locals, operand);
        let equal = |equality| Self {
            equality: Some(equality),
            ..Self::default()
        };
        let more = Self {
            more: true,
            ..Self::default()
        };
        match value {
            Rvalue::Binary { op, lhs, rhs } if is_equality(*op) => {
                let read = |operand| inspected_type(mir, locals, operand);
                let (left, right) = (read(lhs), read(rhs));
                let two_instantiations = left.zip(right).is_some_and(|(one, other)| {
                    crate::emitter::python_value::instantiates_one_class_twice(mir, one, other)
                });
                if two_instantiations {
                    return more;
                }
                if !holds_param(lhs) && !holds_param(rhs) {
                    return Self::default();
                }
                if is_absent(mir, lhs, left) || is_absent(mir, rhs, right) {
                    return Self::default();
                }
                let is_contents = matches!(op, BinOp::Eq | BinOp::NotEq);
                match left.filter(|_| is_contents && left == right) {
                    Some(ty) if is_param(mir, ty) => equal(ParamEquality::Values),
                    Some(_) => equal(ParamEquality::Items),
                    None => more,
                }
            }
            Rvalue::ListContains { list, item }
            | Rvalue::ListCount { list, item }
            | Rvalue::ListIndex { list, item, .. }
            | Rvalue::ListRemove { list, item }
            | Rvalue::ListSearch { list, item, .. }
                if holds_param(item) =>
            {
                let held = inspected_type(mir, locals, list).and_then(|ty| mir.types.get(ty));
                match (held, inspected_type(mir, locals, item)) {
                    (Some(Type::List(slot)), Some(given)) if *slot == given => {
                        equal(ParamEquality::Items)
                    }
                    _ => more,
                }
            }
            Rvalue::TupleContains { item, .. } if holds_param(item) => more,
            Rvalue::PyCollectionOp {
                method, receiver, ..
            } if method.compares_values() && holds_param(receiver) => equal(ParamEquality::Items),
            _ => Self::default(),
        }
    }

    /// Whether every value the program `mir` can have meets the bounds for this.
    pub(crate) fn are_met(self, mir: &Mir, reachable: &ReachableTypes) -> bool {
        let as_objects = crate::object_text::object_text_classes(mir);
        let types = || reachable.ids().filter_map(|ty| mir.types.get(ty));
        !self.more
            && (!self.text || types().all(|ty| has_text(mir, &as_objects, ty)))
            && self
                .equality
                .is_none_or(|equality| types().all(|ty| compares_natively(mir, equality, ty)))
    }
}

/// Whether `operand`, of type `ty`, is `None`.
fn is_absent(mir: &Mir, operand: &Operand, ty: Option<TypeId>) -> bool {
    matches!(
        operand,
        Operand::Const(Constant::None | Constant::Undefined)
    ) || ty.is_some_and(|known| matches!(mir.types.get(known), Some(Type::None(_))))
}

/// Whether `ty` is a type parameter, or one that may be `None`.
fn is_param(mir: &Mir, ty: TypeId) -> bool {
    let (held, ..) = smelt_hir::type_normalize::peel_optional(&mir.types, ty);
    matches!(mir.types.get(held), Some(Type::TypeParam { .. }))
}

/// Whether Rust's `==` compares the values of type `ty` as Python does, where a body
/// compares those of a type parameter as `equality` says.
///
/// A container takes an item for equal to itself before it asks `==`, and Rust's does
/// not. The two differ for `nan` and for an instance with an `__eq__` of the program.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "a type with no `==` here keeps the wider bound"
)]
fn compares_natively(mir: &Mir, equality: ParamEquality, ty: &Type) -> bool {
    let class_of = |found: &Type| match found {
        Type::Class { name, .. } => mir.class_named(*name),
        _ => None,
    };
    let differs_from_itself = |found: &Type| {
        matches!(found, Type::Float)
            || class_of(found).is_some_and(|class| runs_written_equality(mir, class))
    };
    let is_function = |held| matches!(mir.types.get(held), Some(Type::Function(_)));
    let holds_such = || {
        ty.children()
            .any(|held| mir.types.holds(held, differs_from_itself))
    };
    match ty {
        Type::Function(_) | Type::FixedInt(_) | Type::TypeParam { .. } | Type::PyInt => true,
        _ if equality == ParamEquality::Items && differs_from_itself(ty) => false,
        Type::Optional(..) => true,
        Type::Union(members) => !members.iter().any(|member| is_function(*member)),
        Type::List(_) | Type::Set(_) | Type::Dict(..) | Type::Tuple(_) => {
            !ty.children().any(is_function) && !holds_such()
        }
        Type::Class { name, .. } => {
            !holds_such()
                && mir.class_named(*name).map_or_else(
                    || {
                        crate::stdlib::stdlib_class_of_class_symbol(mir, *name)
                            .is_some_and(library_class_compares)
                    },
                    |class| {
                        let mut fields = class.fields.iter();
                        !fields.any(|field| {
                            mir.types
                                .holds(field.ty, |held| matches!(held, Type::Function(_)))
                        })
                    },
                )
        }
        scalar => crate::emitter::is_printed_scalar(scalar),
    }
}

/// Whether the runtime's `==` of the instances of `class` is Python's. That of a view of
/// a dictionary is not, and the other ones here have none.
const fn library_class_compares(class: StdlibClass) -> bool {
    library_class_has_text(class)
        && !matches!(
            class,
            StdlibClass::PyDictView | StdlibClass::PyExceptionArgs
        )
}

/// Whether a missing dict key a body looks up is, or holds, one of a type
/// parameter: the `KeyError` it raises carries the key's text.
fn raises_type_param_key(mir: &Mir, locals: &[LocalDecl], blocks: &[BasicBlock]) -> bool {
    assigned_values(blocks).any(|value| {
        matches!(
            value,
            Rvalue::PythonDictRead { key, .. } | Rvalue::DictPop { key, default: None, .. }
                if reads_type_param(mir, locals, key)
        ) || matches!(
            value,
            Rvalue::PyCollectionOp { method, args, .. }
                if method.names_missing_key()
                    && args.first().is_some_and(|key| reads_type_param(mir, locals, key))
        )
    })
}

/// Whether a body asks the Python text of a value that is, or holds, one of a
/// type parameter.
fn writes_type_param_text(mir: &Mir, locals: &[LocalDecl], blocks: &[BasicBlock]) -> bool {
    let holds_param = |operand: &Operand| reads_type_param(mir, locals, operand);
    assigned_values(blocks).any(|value| {
        if let Rvalue::PyStr { value: text_of } | Rvalue::PyRepr { value: text_of } = value {
            return holds_param(text_of);
        }
        if let Rvalue::PyExceptionNew { args, .. } | Rvalue::PyExceptionArgsNew { args, .. } = value
        {
            return args.iter().any(holds_param);
        }
        false
    })
}

/// The longest tuple that the runtime writes.
const WRITTEN_TUPLE: usize = 12;

/// Whether the values of type `ty` have a text where those it holds do.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "a type with no text here keeps the wider bound"
)]
fn has_text(mir: &Mir, as_objects: &HashSet<Symbol>, ty: &Type) -> bool {
    let is_function = |held| matches!(mir.types.get(held), Some(Type::Function(_)));
    match ty {
        // No type parameter stands for one: it has no default value, so it is passed
        // untyped (`FunctionEmitter::argument_binds_itself`).
        Type::Function(_) => true,
        // The position of a loop, which no Python value is.
        Type::FixedInt(_) => true,
        _ if ty.children().any(is_function) => false,
        Type::PyInt
        | Type::TypeParam { .. }
        | Type::Optional(..)
        | Type::List(_)
        | Type::Set(_)
        | Type::Dict(..) => true,
        Type::Tuple(items) => items.len() <= WRITTEN_TUPLE,
        Type::Union(members) => !members
            .iter()
            .any(|member| matches!(mir.types.get(*member), Some(Type::Union(_)))),
        Type::Class { name, .. } => mir.class_named(*name).map_or_else(
            || {
                crate::stdlib::stdlib_class_of_class_symbol(mir, *name)
                    .is_some_and(library_class_has_text)
            },
            |class| {
                as_objects.contains(name)
                    || class
                        .protocols
                        .iter()
                        .any(|protocol| matches!(protocol, MirClassProtocol::Repr { .. }))
            },
        ),
        scalar => crate::emitter::is_printed_scalar(scalar),
    }
}

/// Whether the runtime writes the instances of `class`.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "a class of the library with no text here keeps the wider bound"
)]
const fn library_class_has_text(class: StdlibClass) -> bool {
    match class {
        StdlibClass::PyLibrary(library) => !library.holds_options(),
        StdlibClass::PyException
        | StdlibClass::PyExceptionArgs
        | StdlibClass::PyExceptionClass
        | StdlibClass::PyTraceback
        | StdlibClass::PyDeque
        | StdlibClass::PyCounter
        | StdlibClass::PyDefaultDict
        | StdlibClass::PyOrderedDict
        | StdlibClass::PyRangeObject
        | StdlibClass::PyTuple
        | StdlibClass::PyFrozenSet
        | StdlibClass::PyDictView
        // What a loop over `range(..)` counts with; a `range` kept as a value is the
        // object above.
        | StdlibClass::PyRange => true,
        _ => false,
    }
}
