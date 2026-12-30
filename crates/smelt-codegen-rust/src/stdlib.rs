//! Rust backend stdlib dependency discovery.

#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-visible helpers are shared with the parent module"
)]

use std::collections::BTreeMap;

use smelt_hir::Type;
use smelt_mir::{Constant, Mir, Operand, Read, Rvalue, Statement};

/// Iterates over all rvalues that can require generated backend dependencies.
pub(crate) fn rvalues(mir: &Mir) -> impl Iterator<Item = &Rvalue> {
    let function_rvalues = mir.functions.iter().flat_map(|function| {
        function
            .blocks
            .iter()
            .flat_map(|block| block.statements.iter().filter_map(Statement::value))
    });
    let closure_rvalues = mir.closures.iter().flat_map(|closure| {
        closure
            .blocks
            .iter()
            .flat_map(|block| block.statements.iter().filter_map(Statement::value))
    });
    function_rvalues.chain(closure_rvalues)
}

/// The pattern and flags of a `RegExp` construction whose two texts are written
/// in the source: a regex literal, or a `new RegExp` the frontend found valid.
pub(crate) fn regexp_literal<'a>(
    mir: &Mir,
    class: smelt_hir::Symbol,
    args: &'a [Operand],
) -> Option<(&'a str, &'a str)> {
    let [
        Operand::Const(Constant::String(pattern)),
        Operand::Const(Constant::String(flags)),
    ] = args
    else {
        return None;
    };
    (stdlib_class_of_class_symbol(mir, class) == Some(smelt_stdlib::StdlibClass::RegExp))
        .then_some((pattern, flags))
}

/// Resolve a class symbol to its shared stdlib class identity, if any.
///
/// The one place that answers "is this `Type::Class` a modeled host class",
/// so the pay-for-use gates, the type resolver and the member emitters cannot
/// disagree about it.
///
/// Declines for a name the SOURCE declares as a class. A program that writes
/// its own `class File extends Blob` owns that name: the crate emits a real
/// `File` struct, `Type::Class { File }` means that struct, and the modeled
/// host class of the same spelling is not in play. Without the check the two
/// halves of one statement disagreed -- the declaration's type came from this
/// resolver (`SmeltBlob`) while the constructor came from the class item
/// (`File::new(..)`), which is `error[E0308]` in the generated crate -- and the
/// pay-for-use gate pulled in a runtime type the crate never uses.
///
/// A named class EXPRESSION never reaches this check: its name is bound only
/// inside the class's own body, so the frontend gives it its own type symbol
/// (`host_shadowing_class_expression_name`) rather than taking the spelling
/// away from the host class.
///
/// Interfaces are deliberately NOT consulted. A source `interface Headers`
/// declares a shape over the host value rather than replacing it, and the
/// ambient `ResponseInit`/`RequestInit` interfaces resolve through here on
/// purpose.
pub(crate) fn stdlib_class_of_class_symbol(
    mir: &Mir,
    name: smelt_hir::Symbol,
) -> Option<smelt_stdlib::StdlibClass> {
    if mir.has_class(name) {
        return None;
    }
    // The RENDERING decides this, not the recorded original name: a class
    // expression that took an internal type symbol keeps the source spelling as
    // its original name so reflection can answer `File`, and asking the
    // original name here would hand that class the host runtime type again.
    mir.symbols
        .get(name)
        .or_else(|| mir.names.get(name))
        .and_then(smelt_stdlib::typescript_stdlib_class)
}

/// Collect the distinct host constructor names that the crate reassigns, paired
/// with the sanitized upper-cased `thread_local!` slot suffix.
///
/// The returned pairs `(slot_suffix, display_name)` drive per-name slot
/// emission: one `SMELT_HOST_OVERRIDE_<slot_suffix>` slot per name, and the
/// `display_name` feeds the native-handle marker's `name` field. Sorted and
/// de-duplicated so slot emission is deterministic.
#[must_use]
pub(crate) fn host_override_slot_names(mir: &Mir) -> Vec<(String, String)> {
    let mut names = BTreeMap::new();
    for rvalue in rvalues(mir) {
        let (Rvalue::HostGlobalRead { class }
        | Rvalue::HostGlobalWrite { class, .. }
        | Rvalue::HostGlobalPresent { class }) = rvalue
        else {
            continue;
        };
        if let Some(name) = mir.symbols.get(*class) {
            names.insert(host_override_slot_suffix(name), name.to_owned());
        }
    }
    names.into_iter().collect()
}

/// The characters that the texts of a Python program name (`\N{EM DASH}`), as a pattern
/// of `re` may: each name in capitals with its character, none when Unicode does not
/// have the name. Where a text leaves `\N{` open, the rest of the pattern is put to it
/// when the program runs, so each text that is itself a name counts too.
#[must_use]
pub(crate) fn python_character_names(mir: &Mir) -> BTreeMap<String, Option<char>> {
    let mut known = BTreeMap::new();
    let mut whole_texts = BTreeMap::new();
    let mut is_left_open = false;
    let mut read = |operand: &Operand| {
        if let Operand::Const(Constant::String(text)) = operand {
            is_left_open |= text
                .rsplit_once("\\N{")
                .is_some_and(|(_, rest)| !rest.contains('}'));
            if let Some(character) = unicode_names2::character(text) {
                whole_texts.insert(text.to_ascii_uppercase(), Some(character));
            }
            let braced = text.split("\\N{").skip(1);
            for (name, _) in braced.filter_map(|rest| rest.split_once('}')) {
                known.insert(name.to_ascii_uppercase(), unicode_names2::character(name));
            }
        }
    };
    for block in mir.bodies().flat_map(|body| body.blocks) {
        for statement in &block.statements {
            statement.reads(|value| {
                if let Read::Operand(operand) = value {
                    read(operand);
                }
            });
        }
        if let Some(terminator) = &block.terminator {
            terminator.reads(&mut read);
        }
    }
    if is_left_open {
        known.extend(whole_texts);
    }
    known
}

/// Sanitize a host constructor name into the upper-cased `thread_local!` slot
/// suffix (`Intl.Locale` -> `INTL_LOCALE`, `Blob` -> `BLOB`).
#[must_use]
pub(crate) fn host_override_slot_suffix(name: &str) -> String {
    name.chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() {
                ch.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect()
}

/// Returns whether a set element type backs a plain Rust `HashSet`.
///
/// Mirrors [`FunctionEmitter::type_is_hash_set_key_safe`] at module scope so
/// the `needs_unknown` gate can decide whether a `Set` forces the `SmeltJsSet`
/// runtime (and therefore the unknown carrier) on. Only value-equality
/// primitives, plus optionals and unions whose members all qualify, back
/// a `HashSet`; everything else uses `SmeltJsSet`.
///
/// A tuple of such members qualifies in a Python program, where a tuple hashes
/// and compares by value. A JavaScript tuple is an array, compared by identity.
pub(crate) fn module_hash_set_key_safe(mir: &Mir, ty: smelt_hir::TypeId) -> bool {
    match mir.types.get(ty) {
        Some(Type::Bool | Type::Int | Type::PyInt | Type::String | Type::PyStr) => true,
        Some(Type::Optional(inner, _)) => module_hash_set_key_safe(mir, *inner),
        // A Python union compares its numbers across arms (`1 == True`), which
        // its enum's own member test does, not a derived hash.
        Some(Type::Union(items)) => {
            items
                .iter()
                .all(|item| module_hash_set_key_safe(mir, *item))
                && !has_python(mir)
        }
        Some(Type::Tuple(items)) => {
            items.iter().all(|item| {
                matches!(mir.types.get(*item), Some(Type::None(_)))
                    || module_hash_set_key_safe(mir, *item)
            }) && has_python(mir)
        }
        _ => false,
    }
}

/// Whether the program has Python source: its tuples are values, as its dicts
/// keep insertion order ([`crate::runtime_demand::Need::PyDictOrder`]).
pub(crate) fn has_python(mir: &Mir) -> bool {
    mir.functions
        .iter()
        .any(|function| function.language == smelt_hir::Language::Python)
}

/// Whether the program has Python source and no other: each of its types is
/// Python's, a `bool | float` as well.
pub(crate) fn is_python(mir: &Mir) -> bool {
    has_python(mir)
        && mir
            .functions
            .iter()
            .all(|function| function.language == smelt_hir::Language::Python)
}

/// The empty tuple, as a Rust type and as its value. Rust's `()` is `None` in a
/// Python program, which can hold both in one union, so there the empty tuple
/// is an array of no elements.
pub(crate) fn empty_tuple(mir: &Mir) -> &'static str {
    if has_python(mir) { "[(); 0]" } else { "()" }
}
