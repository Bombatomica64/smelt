//! What a closure takes from the body that makes it, instead of a copy.
//!
//! A `move` closure owns what it names, so the text of one starts with a copy of
//! each variable it captures. No copy is needed of a number, which Rust copies, nor
//! of a variable the body does not read again
//! ([`smelt_mir::opt::MoveOnLastUse`]): the closure takes that one as it is.
//!
//! A list operation writes the closure it is given in place of its variable, which
//! reads what the closure captures there, after the closure was made. So it names
//! the variable where a captured one can be gone by then.

use super::*;
use crate::rust::RustExpr;

impl FunctionEmitter<'_> {
    /// The line that gives the closure `id` its own `name` of the captured variable
    /// `source`, which the body names `held`. `None` where `move` does that alone.
    pub(super) fn capture_line(
        &self,
        id: smelt_mir::ClosureId,
        source: LocalId,
        (mutability, name): (&str, &str),
        held: &str,
    ) -> Result<Option<String>, EmitError> {
        let taken = self.closure_takes(id, source)?;
        if taken && mutability.is_empty() && name == held {
            return Ok(None);
        }
        let variable = RustExpr::path(held);
        let value = if taken {
            variable
        } else {
            variable.cloned_value()
        };
        Ok(Some(format!(
            "let {mutability}{name} = {value};",
            value = value.delimited()
        )))
    }

    /// Whether the closure `id` has the variable `source` without a copy.
    fn closure_takes(&self, id: smelt_mir::ClosureId, source: LocalId) -> Result<bool, EmitError> {
        let place = Place::Local(source);
        if self.local_binding_is_borrowed(&place)?
            || self.place_reads_element_view(&place)
            || self.place_reads_named_field(&place)
        {
            return Ok(false);
        }
        let in_cell = self.local_uses_shared_capture_storage(source);
        Ok((!in_cell && self.is_copy_type(self.local_decl(source)?.ty))
            || self.gives_up_to_closure(id, source))
    }

    /// Whether every place that makes the closure `id` gives up `source` to it.
    fn gives_up_to_closure(&self, id: smelt_mir::ClosureId, source: LocalId) -> bool {
        let mut sites = self
            .function
            .blocks
            .iter()
            .flat_map(|block| &block.statements)
            .filter_map(|statement| match statement.value() {
                Some(Rvalue::Closure { id: made, captures }) if *made == id => Some(captures),
                _ => None,
            })
            .peekable();
        sites.peek().is_some()
            && sites.all(|captures| captures.iter().any(|capture| gives_up(capture, source)))
    }

    /// Whether the operations that call the closure in `local` write its text
    /// themselves. They name the variable if a captured one can be gone by then, or
    /// the closure can only be written once.
    pub(super) fn closure_is_written_in_place(&self, local: LocalId) -> Result<bool, EmitError> {
        let Some(places) = self.local_write_index().callbacks_in_place.get(&local) else {
            return Ok(true);
        };
        let Some((made, captures)) = self.closure_made_in(local) else {
            return Ok(true);
        };
        let sources: Vec<LocalId> = captures.iter().filter_map(Operand::local).collect();
        let takes = captures
            .iter()
            .any(|capture| sources.iter().any(|source| gives_up(capture, *source)));
        let written_once = matches!(places.as_slice(), [Some(place)] if place.block == made.block)
            && !self.closure_is_named(local)?;
        Ok((!takes || written_once)
            && places
                .iter()
                .all(|place| self.keeps_until(&sources, made, *place)))
    }

    /// Whether the body gives up none of `sources` on its way from the closure
    /// `made` to the operation at `place`.
    fn keeps_until(
        &self,
        sources: &[LocalId],
        made: StatementPlace,
        place: Option<StatementPlace>,
    ) -> bool {
        // In another block, or at each match of a text: whatever the body gives up
        // can be gone.
        let last = place
            .filter(|at| at.block == made.block && at.statement > made.statement)
            .map(|at| at.statement);
        self.function.blocks.iter().all(|block| {
            let here = block.id == made.block;
            let on_the_way = |at: usize| match last {
                Some(last) => here && at > made.statement && at <= last,
                None => !(here && at == made.statement),
            };
            let mut keeps = true;
            let mut look = |operand: &Operand| {
                keeps &= !sources.iter().any(|source| gives_up(operand, *source));
            };
            for (at, statement) in block.statements.iter().enumerate() {
                if on_the_way(at) {
                    statement.reads(|read| {
                        if let Read::Operand(operand) = read {
                            look(operand);
                        }
                    });
                }
            }
            if let Some(terminator) = &block.terminator
                && on_the_way(block.statements.len())
            {
                terminator.reads(look);
            }
            keeps
        })
    }

    /// Whether all that `local` ever holds is the closure of one statement.
    pub(super) fn holds_one_closure(&self, local: LocalId) -> bool {
        self.local_write_count(local) == 1 && self.closure_made_in(local).is_some()
    }

    /// Where the closure in `local` is made, and what it captures.
    fn closure_made_in(&self, local: LocalId) -> Option<(StatementPlace, &[Operand])> {
        self.function.blocks.iter().find_map(|block| {
            block
                .statements
                .iter()
                .enumerate()
                .find_map(|(at, statement)| match statement.value() {
                    Some(Rvalue::Closure { captures, .. }) if statement.defs() == Some(local) => {
                        let made = StatementPlace {
                            block: block.id,
                            statement: at,
                        };
                        Some((made, captures.as_slice()))
                    }
                    _ => None,
                })
        })
    }
}

/// Whether `operand` takes the variable `local`, or a part of it.
fn gives_up(operand: &Operand, local: LocalId) -> bool {
    matches!(
        operand,
        Operand::Move(Place::Local(base) | Place::Field { base, .. }) if *base == local
    )
}

/// A statement of a body, or the terminator of a block, past its last statement.
#[derive(Debug, Clone, Copy)]
pub(super) struct StatementPlace {
    /// Its block.
    pub(super) block: smelt_mir::BlockId,
    /// Its index there.
    pub(super) statement: usize,
}
