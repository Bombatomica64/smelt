//! What a class instance is besides its own properties: the container it holds
//! when its class extends `Map` or `Set`, and its `[Symbol.toStringTag]`.

#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal module: `pub(crate)` states the visibility the items really have"
)]

use smelt_hir::{Symbol, Type};
use smelt_mir::{HirOrigin, Mir, MirClass, MirField, MirFunction};

/// The frontend's name for the getter of `[Symbol.toStringTag]`.
const TAG_GETTER: &str = "__smelt_get___smelt_symbol_to_string_tag";

/// The erased instance's entry holding the container it is the contents of. No
/// member read finds a `#` name, and no enumeration shows the prefix.
pub(crate) const CONTENTS_KEY: &str = "__smelt_method:#contents";

/// `class` and its base classes, nearest first.
fn base_chain<'mir>(mir: &'mir Mir, class: &'mir MirClass) -> impl Iterator<Item = &'mir MirClass> {
    // A chain longer than the class list is a cycle, which no program has.
    std::iter::successors(Some(class), |current| {
        crate::classes::find_class(mir, current.base?)
    })
    .take(mir.classes.len())
}

/// The class standing for a built-in container that `class` is or extends.
pub(crate) fn container_ancestor<'mir>(
    mir: &'mir Mir,
    class: &'mir MirClass,
) -> Option<&'mir MirClass> {
    base_chain(mir, class).find(|level| {
        mir.container_classes
            .iter()
            .any(|(container, _)| *container == level.name)
    })
}

/// The field of an instance of `class` that holds its container, at the type
/// it has there.
pub(crate) fn contents_field(mir: &Mir, class: &MirClass) -> Option<MirField> {
    let contents = container_ancestor(mir, class)?.fields.first()?.name;
    crate::classes::effective_class_fields(mir, class)
        .into_iter()
        .find(|field| field.name == contents)
}

/// The getter an instance of `class` answers `[Symbol.toStringTag]` with, when
/// it always answers a string.
pub(crate) fn tag_getter<'mir>(mir: &'mir Mir, class: &'mir MirClass) -> Option<&'mir MirFunction> {
    let getter = base_chain(mir, class)
        .flat_map(|level| &level.methods)
        .filter_map(|id| mir.function(*id))
        .find(|function| tag_getter_name(mir, function).is_some())?;
    (!getter.can_throw && matches!(mir.types.get(getter.return_ty), Some(Type::String)))
        .then_some(getter)
}

/// The method name of `function`, when it is a `[Symbol.toStringTag]` getter.
fn tag_getter_name(mir: &Mir, function: &MirFunction) -> Option<Symbol> {
    let HirOrigin::ClassMethod { method, .. } = function.origin else {
        return None;
    };
    (mir.symbols.get(method) == Some(TAG_GETTER)).then_some(method)
}

/// Whether some class of the program answers `[Symbol.toStringTag]`.
pub(crate) fn some_class_is_tagged(mir: &Mir) -> bool {
    mir.functions
        .iter()
        .any(|function| tag_getter_name(mir, function).is_some())
}
