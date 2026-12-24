//! Which typed lists are read out of an erased value and then written.
//!
//! ```ts
//! const o: unknown = load();
//! const tags: string[] = (o as { tags: string[] }).tags;
//! tags.push("z");              // o's own array has "z" too
//! ```
//!
//! An `unknown` value holds its array as `Vec<SmeltUnknown>`, and `string[]` is
//! a `Vec<JsString>` of the elements converted. Only a write tells the two
//! apart, so the typed list is linked to the array it was read from
//! (`crate::list_links`) where the program can make one: for an element type
//! some list of which comes out of an erased value, and some list of which is
//! written through a name the writing body does not own alone. Any other
//! program converts the elements, as it always did.
//!
//! A field a generic class declares as `(T | number)[]` is stored with erased
//! elements (`FunctionEmitter::substitute_record_field_type_params`), so a read
//! of it at `(string | number)[]` is one of these too.

#![expect(
    clippy::redundant_pub_crate,
    reason = "list planning is shared by the representation plan and the function emitter"
)]

use std::collections::HashSet;

use smelt_hir::{Type, TypeId};
use smelt_mir::value_flow::RecordTypes as _;
use smelt_mir::{BasicBlock, BodyKey, LocalDecl, Mir, Place, Rvalue, Statement};

use crate::classify::DeclaredRecords;
use crate::emitter::EmitContext;

/// The element types of the lists read out of an erased value whose writes the
/// erased value must see (see the module comment).
pub(crate) fn written_elements(mir: &Mir, context: &EmitContext) -> HashSet<TypeId> {
    let written = elements_written(mir, context);
    if written.is_empty() {
        return written;
    }
    let mut read = HashSet::new();
    let mut seen = HashSet::new();
    let mut pairs = smelt_mir::value_flow::ListElementPairs::default();
    crate::classify::for_each_value_flow_into_parts(mir, |source, slot| {
        if is_erased(mir, source) {
            collect_elements(mir, slot, &mut seen, &mut read);
        }
        pairs.follow(mir, &DeclaredRecords(mir), (source, slot));
    });
    read.extend(
        pairs
            .into_found()
            .into_iter()
            .filter(|(from, _)| is_stored_erased(mir, *from))
            .map(|(_, to)| to),
    );
    for (_, _, blocks) in bodies(mir) {
        for statement in blocks.iter().flat_map(|block| &block.statements) {
            if let Some(Rvalue::UnknownCast { target, .. }) = statement.value() {
                collect_elements(mir, *target, &mut seen, &mut read);
            }
        }
    }
    read.retain(|element| written.contains(element));
    read
}

/// The locals and blocks of every body of `mir`.
fn bodies(mir: &Mir) -> impl Iterator<Item = (BodyKey, &[LocalDecl], &[BasicBlock])> {
    let functions = mir.functions.iter().map(|function| {
        (
            BodyKey::Function(function.id),
            function.locals.as_slice(),
            function.blocks.as_slice(),
        )
    });
    let closures = mir.closures.iter().map(|closure| {
        (
            BodyKey::Closure(closure.id),
            closure.locals.as_slice(),
            closure.blocks.as_slice(),
        )
    });
    functions.chain(closures)
}

/// The concrete element types of the lists some body writes through a name it
/// does not own alone.
fn elements_written(mir: &Mir, context: &EmitContext) -> HashSet<TypeId> {
    let mut found = HashSet::new();
    for (key, locals, blocks) in bodies(mir) {
        for statement in blocks.iter().flat_map(|block| &block.statements) {
            let written = if let Statement::AssignPlace {
                place: Place::Index { base, .. },
                ..
            } = statement
            {
                Some(*base)
            } else {
                statement
                    .value()
                    .and_then(Rvalue::mutated_receiver)
                    .and_then(smelt_mir::Operand::local)
            };
            let Some(local) = written else { continue };
            let owned = context
                .frame_owned_lists(mir, key)
                .is_some_and(|lists| lists.contains(&local));
            if owned {
                continue;
            }
            if let Some(&Type::List(item)) = locals
                .get(local.index())
                .map(|decl| crate::classify::strip_optionals(mir, decl.ty))
                .and_then(|ty| mir.types.get(ty))
                && crate::list_links::links_source(mir, item)
            {
                found.insert(item);
            }
        }
    }
    found
}

/// Whether a value of type `ty` is held erased.
fn is_erased(mir: &Mir, ty: TypeId) -> bool {
    matches!(
        mir.types.get(crate::classify::strip_optionals(mir, ty)),
        Some(Type::Unknown)
    )
}

/// Whether a generic declaration stores a value of type `ty` erased: a union
/// with one of its type parameters as an arm.
fn is_stored_erased(mir: &Mir, ty: TypeId) -> bool {
    let is_param = |arm: &TypeId| matches!(mir.types.get(*arm), Some(Type::TypeParam { .. }));
    is_erased(mir, ty)
        || matches!(mir.types.get(ty), Some(Type::Union(arms)) if arms.iter().any(is_param))
}

/// Adds the element types of the lists a value of type `ty` is or holds.
fn collect_elements(
    mir: &Mir,
    ty: TypeId,
    seen: &mut HashSet<TypeId>,
    found: &mut HashSet<TypeId>,
) {
    let mut work = vec![ty];
    while let Some(held) = work.pop() {
        if !seen.insert(held) {
            continue;
        }
        match mir.types.get(held) {
            Some(Type::List(item)) => {
                found.insert(*item);
                work.push(*item);
            }
            Some(Type::Class { name, args }) => {
                work.extend(args);
                work.extend(
                    DeclaredRecords(mir)
                        .fields(*name)
                        .into_iter()
                        .map(|(_, field)| field),
                );
            }
            Some(Type::Function(_)) | None => {}
            Some(other) => work.extend(other.children()),
        }
    }
}
