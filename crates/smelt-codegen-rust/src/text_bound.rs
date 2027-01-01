//! Type parameters whose values a program only writes.
//!
//! A generic body that asks a value of its type parameter for its `str` or `repr`
//! needs a type argument with a Python text, which Rust says as the bound
//! `SmeltPyRepr`. That bound holds where every value of the program has such a text;
//! in any other program the type parameters carry `SmeltPyTyped`
//! (`runtime_demand::Need::PyTypedParams`), which makes a text of each.

#![expect(
    clippy::redundant_pub_crate,
    reason = "asked by the demand, which picks the bound"
)]

use std::collections::HashSet;

use smelt_hir::{Symbol, Type};
use smelt_mir::{Mir, MirClassProtocol};
use smelt_stdlib::StdlibClass;

use crate::reachable_types::ReachableTypes;

/// The longest tuple that the runtime writes.
const WRITTEN_TUPLE: usize = 6;

/// Whether the values of every type the program can spell have a Python text.
pub(crate) fn every_value_has_text(mir: &Mir, reachable: &ReachableTypes) -> bool {
    let as_objects = crate::object_text::object_text_classes(mir);
    reachable
        .ids()
        .filter_map(|ty| mir.types.get(ty))
        .all(|ty| has_text(mir, &as_objects, ty))
}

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
        | StdlibClass::PyDictView => true,
        _ => false,
    }
}
