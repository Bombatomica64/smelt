//! Registering a closure with the cycle collector where it is created.
//!
//! A `Rc<dyn Fn>` cannot report the values its captures own, so a closure whose
//! captures can reach a reference cycle (`crate::cycle_collection`) is created
//! through `smelt_cc_closure`, with the edges its captures will own recorded
//! just before (`smelt_cc_capture`). The edges are recorded from the bindings
//! the capture prelude clones, which name the same allocations the closure
//! then owns; the runtime checks each recorded edge against the target's
//! strong count after the closure exists and drops any the closure did not
//! take, so a capture this module names wrongly can only make the collector
//! keep more, never free a live value.

use super::FunctionEmitter;
use super::local_binding::{CellUpgrade, LocalBinding};
use smelt_mir::MirClosure;

impl FunctionEmitter<'_> {
    /// The statements that record the cycle edges `closure`'s captures own, in
    /// a `smelt_cc_capture` body whose visitor is `smelt_cc`. Empty when no
    /// capture is traced.
    pub(super) fn closure_cycle_edges(
        &self,
        id: smelt_mir::ClosureId,
        closure: &MirClosure,
        aliased: &dyn Fn(smelt_mir::LocalId) -> bool,
    ) -> Vec<String> {
        let plan = self.context.cycle_plan();
        if !plan.is_enabled() {
            return Vec::new();
        }
        // A closure holding a callback its function only borrows (`&F`,
        // `&dyn Fn`), directly or through an enclosing closure's capture of
        // it, is not `'static`: it cannot outlive the frame, so it is on no
        // cycle, and its borrowed capture has no edges to report.
        if closure.captures.iter().any(|capture| {
            self.binds_borrowed_callback(capture.source_local)
                .unwrap_or(true)
        }) {
            return Vec::new();
        }
        let mut edges = Vec::new();
        for capture in &closure.captures {
            let Ok(local) = self.local_decl(capture.source_local) else {
                continue;
            };
            if !plan.traces(capture.ty) && !plan.traces(local.ty) {
                continue;
            }
            // A capture rebound under an alias gets a fresh cell, and a weak
            // capture owns nothing: neither is an edge of the closure.
            if aliased(capture.source_local)
                || self.is_weak_emitter_capture(id, capture)
                || self.is_weak_receiver_capture(id, capture)
                || self.closure_capture_is_non_escaping_self_reference(closure, capture)
            {
                continue;
            }
            let Ok(binding) = self.local_binding(capture.source_local) else {
                continue;
            };
            let edge = if let Some(cell) = binding.shared_cell() {
                if cell.upgrade != CellUpgrade::Strong {
                    continue;
                }
                format!("smelt_cc.cell(&{});", cell.cell)
            } else if self.closure_capture_needs_shared_access(closure, capture)
                || self.local_uses_shared_capture_storage(capture.source_local)
            {
                format!("smelt_cc.cell(&smelt_capture_{});", binding.text())
            } else if *binding == LocalBinding::Receiver {
                "self.smelt_cc_edges(smelt_cc);".to_owned()
            } else {
                format!("{}.smelt_cc_edges(smelt_cc);", binding.text())
            };
            if !edges.contains(&edge) {
                edges.push(edge);
            }
        }
        edges
    }
}

/// `closure` (an `Rc::new(..)` expression) registered with the cycle
/// collector under the recorded `edges`.
///
/// `smelt_cc_closure` hands back the `Rc` it was given, so the block has the
/// type `Rc::new(..)` had and its destination coerces it to `Rc<dyn Fn(..)>`
/// exactly as before; the function type is not spelled a second time.
pub(super) fn registered_closure(edges: &[String], closure: &str) -> String {
    format!(
        "{{ let smelt_cc_captures = smelt_cc_capture(|smelt_cc| {{ {} }}); smelt_cc_closure(smelt_cc_captures, {closure}) }}",
        edges.join(" ")
    )
}

/// The `callback` of an erased function built from `closure` (an `Rc::new`
/// argument) through the adapter `Rc::new(move |smelt_args| {call})`, with
/// both registered with the cycle collector: the typed closure under its
/// captures' `edges`, the adapter under its one edge, to the typed closure.
/// The adapter holds its own clone of `smelt_callback`, so the edge it records
/// is the strong reference the runtime sees it take.
pub(super) fn registered_erased_callback(edges: &[String], closure: &str, call: &str) -> String {
    format!(
        "{{ let smelt_callback = {{ let smelt_cc_captures = smelt_cc_capture(|smelt_cc| {{ {} }}); smelt_cc_closure(smelt_cc_captures, ::std::rc::Rc::new({closure})) }}; \
         let smelt_cc_captures = smelt_cc_capture(|smelt_cc| {{ smelt_cc.closure(&smelt_callback); }}); \
         let smelt_cc_adapter = {{ let smelt_callback = smelt_callback.clone(); ::std::rc::Rc::new(move |smelt_args: Vec<SmeltUnknown>| {call}) }}; \
         smelt_cc_closure(smelt_cc_captures, smelt_cc_adapter) }}",
        edges.join(" ")
    )
}
