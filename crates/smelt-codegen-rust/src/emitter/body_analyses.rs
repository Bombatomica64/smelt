//! Whole-crate analyses of a program's bodies, computed on first use.
//!
//! Each is a function of the MIR bodies alone: not of the representation
//! plan, the runtime the crate carries, or what has been rendered. So every
//! context that reads one settled program shares them
//! (`super::plan::RepresentationPlan`) instead of computing its own.

use std::cell::{OnceCell, RefCell};
use std::collections::{HashMap, HashSet};

use smelt_hir::Symbol;
use smelt_mir::arm_fields::ArmFields;
use smelt_mir::borrow_region::FieldNames;
use smelt_mir::list_borrow::ListBorrowFacts;
use smelt_mir::narrowing::AssertedOptionals;
use smelt_mir::written_parameters::WrittenParameters;
use smelt_mir::{BodyKey, FuncId, LocalId, Mir, ReadOnlyArguments};

/// The analyses of one program; see the module docs.
#[derive(Default)]
pub(super) struct BodyAnalyses {
    /// Which call arguments each callee only reads.
    read_only_arguments: OnceCell<ReadOnlyArguments>,
    /// Per function, the list locals `smelt_mir::list_escape` proves the frame
    /// owns (local, or handed off by a move).
    frame_owned_lists: OnceCell<HashMap<FuncId, HashSet<LocalId>>>,
    /// Which list element reads may hold their list's borrow.
    list_borrow_facts: OnceCell<ListBorrowFacts>,
    /// Which temporaries only name a field for the operation after them.
    field_names: OnceCell<FieldNames>,
    /// Which narrowings of a union only serve to read a field.
    arm_fields: OnceCell<ArmFields>,
    /// Which optional locals are asserted present without a test.
    asserted_optionals: OnceCell<AssertedOptionals>,
    /// The bodies whose element locals are copies because a view could not be
    /// given back where it must be. Only rendering finds that out, so the
    /// program is written again with them (`crate::crate_builder::emit_root`).
    copied_elements: RefCell<HashSet<BodyKey>>,
    /// Which parameters each function writes into.
    written_parameters: OnceCell<WrittenParameters>,
}

impl BodyAnalyses {
    /// See [`super::EmitContext::read_only_arguments`].
    pub(super) fn read_only_arguments(&self, mir: &Mir) -> &ReadOnlyArguments {
        self.read_only_arguments
            .get_or_init(|| ReadOnlyArguments::compute(mir))
    }

    /// See [`super::EmitContext::frame_owned_lists`].
    pub(super) fn frame_owned_lists(&self, mir: &Mir, id: FuncId) -> Option<&HashSet<LocalId>> {
        self.frame_owned_lists
            .get_or_init(|| {
                smelt_mir::analyze_list_escapes(mir)
                    .into_iter()
                    .filter_map(|body| {
                        let BodyKey::Function(function) = body.key else {
                            return None;
                        };
                        let owned = body
                            .locals
                            .iter()
                            .filter(|fact| fact.class.is_frame_owned())
                            .map(|fact| fact.local)
                            .collect::<HashSet<_>>();
                        (!owned.is_empty()).then_some((function, owned))
                    })
                    .collect()
            })
            .get(&id)
    }

    /// See [`super::EmitContext::written_parameters`]. The `handles` follow from
    /// the program.
    pub(super) fn written_parameters(
        &self,
        mir: &Mir,
        handles: &HashSet<Symbol>,
    ) -> &WrittenParameters {
        self.written_parameters
            .get_or_init(|| WrittenParameters::of(mir, handles))
    }

    /// See [`super::EmitContext::list_borrow_facts`].
    pub(super) fn list_borrow_facts(&self, mir: &Mir) -> &ListBorrowFacts {
        self.list_borrow_facts
            .get_or_init(|| ListBorrowFacts::compute(mir))
    }

    /// See [`super::EmitContext::copies_elements`].
    pub(super) fn copies_elements(&self, body: BodyKey) -> bool {
        self.copied_elements.borrow().contains(&body)
    }

    /// See [`super::EmitContext::copy_elements_of`].
    pub(super) fn copy_elements_of(&self, body: BodyKey) {
        self.copied_elements.borrow_mut().insert(body);
    }

    /// See [`super::EmitContext::bodies_copying_elements`].
    pub(super) fn bodies_copying_elements(&self) -> usize {
        self.copied_elements.borrow().len()
    }

    /// See [`super::EmitContext::field_names`].
    pub(super) fn field_names(&self, mir: &Mir) -> &FieldNames {
        self.field_names.get_or_init(|| FieldNames::compute(mir))
    }

    /// See [`super::EmitContext::arm_fields`]. The `handles` follow from the
    /// program.
    pub(super) fn arm_fields(&self, mir: &Mir, handles: &HashSet<Symbol>) -> &ArmFields {
        self.arm_fields
            .get_or_init(|| ArmFields::compute(mir, handles))
    }

    /// See [`super::EmitContext::asserts_optional`].
    pub(super) fn asserted_optionals(&self, mir: &Mir) -> &AssertedOptionals {
        self.asserted_optionals
            .get_or_init(|| AssertedOptionals::compute(mir))
    }
}
