//! The records of a list that is one array with an erased one, and that typed
//! code rewrites.
//!
//! ```ts
//! const l: Row[] = o.xs; l.shift(); l.push({ a: 1 });
//! ```
//!
//! `l` and `o.xs` are one array (`crate::list_links`), so after the two writes
//! `o.xs` holds the object that was second, and a new one. A `Row` stored by
//! value cannot say which of the two it is: both may read `{ a: 1 }`. A handle
//! can, so such a record is one (`crate::classify::reference_classes`).
//!
//! A list the program only reads keeps its records by value: nothing moves, so
//! each element stays the object at its place. So does a list no code outside
//! its function can name ([`ListLocalClass::is_frame_owned`]), which is not the
//! array of any erased value.
//!
//! [`ListLocalClass::is_frame_owned`]: smelt_mir::ListLocalClass::is_frame_owned

#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-private helper, called from `classify`"
)]

use std::collections::HashSet;

use smelt_hir::Symbol;
use smelt_mir::{BodyKey, LocalId, Mir, Operand, Place, Statement};

use crate::classify::strip_optionals;
use crate::function_identity::block_operations;
use crate::record_identity::{IdentityTypes, element_type, is_erased, operand_type};

/// The record types of the module documentation.
pub(crate) fn rewritten_records(mir: &Mir) -> HashSet<Symbol> {
    let read = crate::list_links::elements_crossing_from(mir, &|ty| is_erased(mir, ty));
    let mut from_erased = IdentityTypes::default();
    #[expect(
        clippy::iter_over_hash_type,
        reason = "the records are collected into a set"
    )]
    for element in read {
        from_erased.collect(mir, element);
    }
    if from_erased.records.is_empty() {
        return from_erased.records;
    }
    let mut written = written_elements(mir);
    written.follow_type_parameters(mir);
    from_erased
        .records
        .intersection(&written.records)
        .copied()
        .collect()
}

/// What the lists hold that some body writes and other code may name.
fn written_elements(mir: &Mir) -> IdentityTypes {
    let owned: HashSet<(BodyKey, LocalId)> = smelt_mir::analyze_list_escapes(mir)
        .into_iter()
        .flat_map(|body| {
            let key = body.key;
            body.locals
                .into_iter()
                .filter(|fact| fact.class.is_frame_owned())
                .map(move |fact| (key, fact.local))
        })
        .collect();
    let functions = mir
        .functions
        .iter()
        .map(|body| (BodyKey::Function(body.id), &body.locals, &body.blocks));
    let closures = mir
        .closures
        .iter()
        .map(|body| (BodyKey::Closure(body.id), &body.locals, &body.blocks));
    let mut written = IdentityTypes::default();
    for (key, locals, blocks) in functions.chain(closures) {
        let mut note = |list: &Operand| {
            if list
                .local()
                .is_some_and(|local| owned.contains(&(key, local)))
            {
                return;
            }
            if let Some(element) =
                operand_type(mir, locals, list).and_then(|ty| element_type(mir, ty))
            {
                written.collect(mir, strip_optionals(mir, element));
            }
        };
        for block in blocks {
            for operation in block_operations(block) {
                smelt_mir::rvalue_mutated_list_operands(operation)
                    .into_iter()
                    .for_each(&mut note);
            }
            for statement in &block.statements {
                if let Statement::AssignPlace {
                    place: Place::Index { base, .. },
                    ..
                } = statement
                {
                    note(&Operand::Copy(Place::Local(*base)));
                }
            }
        }
    }
    written
}
