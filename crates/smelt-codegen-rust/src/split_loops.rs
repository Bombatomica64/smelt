//! Which loops marked `@parallel` the crate runs on several cores
//! ([`smelt_mir::split_loops`]).
//!
//! The pass answers what the turns do. What the crate adds is which records have no handle:
//! only those are the same bytes on every thread.
#![expect(
    clippy::redundant_pub_crate,
    reason = "the answer is shared by the plan and the emitter"
)]

use smelt_hir::Symbol;
use smelt_mir::Mir;
use smelt_mir::split_loops::SplitLoops;

use crate::emitter::EmitContext;

/// The answer for the marks of `mir` in the crate that `context` describes.
pub(crate) fn decide(mir: &Mir, context: &EmitContext) -> SplitLoops {
    if mir.parallel_marks.is_empty() {
        return SplitLoops::default();
    }
    let mut found = SplitLoops::of(
        mir,
        &|record| is_direct(mir, context, record),
        context.read_only_arguments(mir),
    );
    found.refused.append(&mut found.unbuilt);
    found
        .refused
        .sort_by_key(|one| (one.mark.file.0, one.mark.start));
    found
}

/// Whether a record of the type `record` is stored in the variable or list that has it,
/// with nothing but its fields.
fn is_direct(mir: &Mir, context: &EmitContext, record: Symbol) -> bool {
    let is_plain = mir.class_named(record).map_or_else(
        || {
            mir.interface_named(record)
                .is_some_and(|own| own.type_params.is_empty())
        },
        |own| {
            own.base.is_none()
                && !own.is_abstract
                && own.type_params.is_empty()
                && mir
                    .classes_deriving_from(record)
                    .all(|class| class.name == record)
        },
    );
    is_plain
        && !context.reference_classes().contains(&record)
        // What a JSON text had beside the fields is kept in a map behind an `Rc`.
        && !mir.json_extras_records.contains(&record)
}
