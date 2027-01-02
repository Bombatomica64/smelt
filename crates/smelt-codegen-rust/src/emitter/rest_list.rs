//! The rest parameter as an array of the callee's own.
//!
//! JavaScript collects rest arguments into a new array on every call. The call
//! `f(...items)` passes the list `items` itself, so the callee takes it as its
//! own on entry: a list nothing else holds is taken over, a shared one is
//! copied (`SmeltList::into_own`). A list literal built for the call is never
//! shared, and costs no copy.
//!
//! The callee decides because every way to call it ends there: a direct call,
//! a call through a value, `apply`, `bind`. A frame that only reads the list
//! and runs no other code cannot tell it from a copy, and takes it as it is.

use smelt_hir::Type;
use smelt_mir::program_code::Scope;
use smelt_mir::{LocalId, MirFunction, Terminator};

use super::{EmitError, FunctionEmitter};

impl FunctionEmitter<'_> {
    /// The statement that makes the rest parameter this frame's own, or `None`
    /// for a frame without one or that cannot observe who else holds it.
    pub(super) fn own_rest_list_prologue(&self) -> Result<Option<String>, EmitError> {
        let Some(local) = rest_list_param(self.function) else {
            return Ok(None);
        };
        let is_list = matches!(
            self.mir.types.get(self.local_decl(local)?.ty),
            Some(Type::List(_))
        );
        if !is_list || self.only_reads_rest_list() {
            return Ok(None);
        }
        let name = self.local_name(local)?;
        let mutability = if self.local_binding_needs_mut(local) {
            "mut "
        } else {
            ""
        };
        Ok(Some(format!("let {mutability}{name} = {name}.into_own();")))
    }

    /// Whether this frame neither writes nor keeps its rest list, and runs no
    /// code that could write it meanwhile.
    fn only_reads_rest_list(&self) -> bool {
        let count = self.function.params.len();
        let code = self.context.program_code(self.mir);
        let scope = Scope {
            types: &self.mir.types,
            locals: &self.function.locals,
            language: self.function.language,
        };
        let runs_no_code = self.function.blocks.iter().all(|block| {
            let terminator = block.terminator.as_ref();
            !matches!(terminator, Some(Terminator::Call { .. }))
                && !code.site_may_run(scope, None, terminator)
                && block
                    .statements
                    .iter()
                    .all(|statement| !code.site_may_run(scope, Some(statement), None))
        });
        runs_no_code
            && self.function.rest.is_some_and(|rest| {
                self.context
                    .read_only_arguments(self.mir)
                    .argument_is_read_only(self.function.id, rest, count)
            })
    }
}

/// The rest parameter of `function`.
pub(super) fn rest_list_param(function: &MirFunction) -> Option<LocalId> {
    function
        .rest
        .and_then(|index| function.params.get(index))
        .copied()
}
