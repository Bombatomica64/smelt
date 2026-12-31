//! Reads the object of a spread where the spread stands.
//!
//! ```text
//! %0 = copy a                  %0 = copy a
//! %1 = call change()           %4 = copy %0.s
//! %2 = record_spread           %1 = call change()
//!      {n: %1, s: %0.s}        %2 = record_spread {n: %1, s: %4}
//! ```
//!
//! [`spread_reads`] says which spreads need it. Every other one reads its object as
//! the literal is built. What a later property replaces is not read, unless the
//! fields are not all there is to read ([`Taking::Object`]): the literal then takes
//! them from a copy of the object made there.
//!
//! A literal that merges whole objects ([`Taking::Merge`]) merges in two steps, the
//! first where the spread stands. The lowering binds the object of each such spread
//! to a temporary there ([`LoweringCtx::lower_spread_literal`]), which is dropped
//! again where one step is enough.

use smelt_hir::{Expr, ExprId, RecordMerge, Symbol, TypeId};

use super::super::context::LoweringCtx;
use super::checked_reads::push_temp;
use super::wide_reads::body_mut;
use crate::list_borrow::{SpreadRead, Taking, record_name, spread_reads};
use crate::{
    BasicBlock, BlockId, Callee, LocalDecl, LocalId, LowerError, Mir, Operand, Place, ReadMut,
    Rvalue, Statement, Terminator,
};

/// A declared field of a record: its name, its type and whether it may be missing.
type DeclaredField = (Symbol, TypeId, bool);

/// The parts of a literal that merges objects: the new object, what is merged into
/// it, and which of those are the literal's own properties.
type MergingLiteral<'hir> = (ExprId, &'hir [ExprId], &'hir [usize]);

impl LoweringCtx<'_> {
    /// Lowers the literal `expr`, which merges `sources` into the new object
    /// `target`. Each spread but the last binds its object where it stands.
    pub(in crate::lower) fn lower_spread_literal(
        &mut self,
        expr: &Expr,
        (target, sources, own): MergingLiteral<'_>,
    ) -> Result<Operand, LowerError> {
        let into = self.lower_expr(target)?;
        let mut merged = Vec::new();
        for (at, source) in sources.iter().enumerate() {
            let value = self.lower_expr(*source)?;
            let is_bound = !own.contains(&at) && at.saturating_add(1) < sources.len();
            merged.push(if is_bound {
                let read = self.hir_expr(*source)?;
                let (ty, span) = (read.ty, read.span);
                self.assign_temp(ty, span, Rvalue::Use(value))?
            } else {
                value
            });
        }
        let value = Rvalue::DictAssign {
            target: into,
            sources: merged,
            merge: RecordMerge::Literal { own: own.to_vec() },
        };
        self.finish_op(expr, value)
    }
}

/// Reads the object of each spread of `mir` where the spread stands, if it has to
/// be.
///
/// # Errors
///
/// A body has too many locals.
pub(in crate::lower) fn read_spreads_in_order(mir: &mut Mir) -> Result<(), LowerError> {
    let mut spreads = spread_reads(mir);
    // The last first: what is put after a statement moves those after it.
    spreads.sort_by_key(|spread| std::cmp::Reverse(spread.bound));
    for spread in spreads {
        let fields = declared_fields(mir, spread);
        let Some((locals, blocks)) = body_mut(mir, spread.body) else {
            continue;
        };
        let mut read = Reading {
            locals,
            blocks,
            spread,
        };
        match (spread.taking, spread.is_first) {
            (Taking::Fields, true) => read.read_fields(fields)?,
            (Taking::Object, true) => read.copy_object(&fields)?,
            (Taking::Merge, true) => read.merge_first()?,
            (Taking::Merge, false) => read.drop_binding(),
            (Taking::Fields | Taking::Object, false) => {}
        }
    }
    Ok(())
}

/// The fields that the type of the object of `spread` declares.
fn declared_fields(mir: &Mir, spread: SpreadRead) -> Vec<DeclaredField> {
    record_name(&mir.types, spread.ty)
        .and_then(|name| mir.interface_named(name))
        .map(|declared| &declared.fields)
        .into_iter()
        .flatten()
        .map(|field| (field.name, field.ty, field.optional))
        .collect()
}

/// The body of a spread, as its object is read.
struct Reading<'mir> {
    /// The locals of the body.
    locals: &'mir mut Vec<LocalDecl>,
    /// Its blocks.
    blocks: &'mir mut Vec<BasicBlock>,
    /// The spread.
    spread: SpreadRead,
}

impl Reading<'_> {
    /// Reads the fields that the literal takes.
    fn read_fields(&mut self, fields: Vec<DeclaredField>) -> Result<(), LowerError> {
        let mut reads = Vec::new();
        for (field, ty, _) in fields {
            let place = Place::Field {
                base: self.spread.source,
                field,
            };
            let mut is_read = false;
            self.visit_operands(|operand| is_read |= operand.place() == Some(&place));
            if is_read {
                let read = self.new_local(ty)?;
                self.visit_operands(|operand| {
                    if operand.place() == Some(&place) {
                        *operand = Operand::Copy(Place::Local(read));
                    }
                });
                reads.push(Statement::Assign {
                    dest: read,
                    value: Rvalue::Use(Operand::Copy(place)),
                });
            }
        }
        self.insert(reads);
        Ok(())
    }

    /// Copies the object, one of `fields`, and binds the copy instead.
    fn copy_object(&mut self, fields: &[DeclaredField]) -> Result<(), LowerError> {
        let held = self.new_local(self.spread.ty)?;
        if let Some(Statement::Assign { dest, .. }) = self.binding() {
            *dest = held;
        }
        let whole = Operand::Copy(Place::Local(held));
        let copy = Rvalue::RecordSpread {
            entries: fields
                .iter()
                .filter(|(.., optional)| !optional)
                .map(|&(field, ..)| (field, Operand::Copy(Place::Field { base: held, field })))
                .collect(),
            copies: fields
                .iter()
                .filter(|(.., optional)| *optional)
                .map(|(field, ..)| (*field, whole.clone()))
                .collect(),
            sources: vec![whole],
            written: vec![None],
        };
        self.insert(vec![Statement::Assign {
            dest: self.spread.source,
            value: copy,
        }]);
        Ok(())
    }

    /// Merges the object, and what the literal has before it, where the spread
    /// stands.
    fn merge_first(&mut self) -> Result<(), LowerError> {
        let source = self.spread.source;
        let Some((into, _, _)) = literal_of(self.blocks, source) else {
            return Ok(());
        };
        let Some(ty) = into
            .local()
            .and_then(|local| self.locals.get(local.index()))
            .map(|decl| decl.ty)
        else {
            return Ok(());
        };
        let started = self.new_local(ty)?;
        let Some((target, sources, own)) = literal_of(self.blocks, source) else {
            return Ok(());
        };
        let count = sources
            .iter()
            .position(|operand| operand.local() == Some(source))
            .map_or(sources.len(), |at| at.saturating_add(1));
        let later = sources.split_off(count);
        let value = Rvalue::DictAssign {
            target: std::mem::replace(target, Operand::Move(Place::Local(started))),
            sources: std::mem::replace(sources, later),
            merge: RecordMerge::Literal {
                own: own.iter().copied().filter(|at| *at < count).collect(),
            },
        };
        *own = own.iter().filter_map(|at| at.checked_sub(count)).collect();
        self.insert(vec![Statement::Assign {
            dest: started,
            value,
        }]);
        Ok(())
    }

    /// Gives the literal the object itself, and drops the temporary that bound it.
    fn drop_binding(&mut self) {
        let source = self.spread.source;
        let Some(Statement::Assign {
            value: Rvalue::Use(bound),
            ..
        }) = self.binding()
        else {
            return;
        };
        let object = bound.clone();
        self.visit_operands(|operand| {
            if operand.local() == Some(source) {
                *operand = object.clone();
            }
        });
        let (block, position) = self.position();
        if let Some(found) = self.blocks.get_mut(block)
            && position < found.statements.len()
        {
            found.statements.remove(position);
        }
    }

    /// Adds a temporary of type `ty`.
    fn new_local(&mut self, ty: TypeId) -> Result<LocalId, LowerError> {
        let bound = self.locals.get(self.spread.source.index());
        let span = bound
            .ok_or_else(|| LowerError {
                message: "a spread's object is out of range".to_owned(),
                span: None,
            })?
            .span;
        push_temp(self.locals, ty, span).map_err(|message| LowerError {
            message,
            span: Some(span),
        })
    }

    /// The block and the statement that bind the object.
    fn position(&self) -> (usize, usize) {
        let (block, statement) = self.spread.bound;
        (
            BlockId(block).index(),
            usize::try_from(statement).unwrap_or(usize::MAX),
        )
    }

    /// The statement that binds the object.
    fn binding(&mut self) -> Option<&mut Statement> {
        let (block, position) = self.position();
        self.blocks.get_mut(block)?.statements.get_mut(position)
    }

    /// Puts `reads` right after the object is bound.
    fn insert(&mut self, reads: Vec<Statement>) {
        let (block, position) = self.position();
        let after = position.saturating_add(1);
        if let Some(found) = self.blocks.get_mut(block)
            && after <= found.statements.len()
        {
            found.statements.splice(after..after, reads);
        }
    }

    /// Visits every operand that the body reads.
    fn visit_operands(&mut self, mut visit: impl FnMut(&mut Operand)) {
        for block in &mut *self.blocks {
            for statement in &mut block.statements {
                statement.reads_mut(|read| {
                    if let ReadMut::Operand(operand) = read {
                        visit(operand);
                    }
                });
            }
            if let Some(end) = &mut block.terminator {
                end.reads_mut(&mut visit);
            }
        }
    }
}

/// The parts of a merging literal: the new object, the objects merged into it, and
/// which of those are its own properties.
type LiteralParts<'mir> = (
    &'mir mut Operand,
    &'mir mut Vec<Operand>,
    &'mir mut Vec<usize>,
);

/// The literal of `blocks` that merges `source`.
fn literal_of(blocks: &mut [BasicBlock], source: LocalId) -> Option<LiteralParts<'_>> {
    blocks
        .iter_mut()
        .flat_map(|block| {
            let end = if let Some(Terminator::Call {
                callee: Callee::Op(value, _),
                ..
            }) = &mut block.terminator
            {
                Some(&mut **value)
            } else {
                None
            };
            let statements = block.statements.iter_mut();
            statements.filter_map(Statement::value_mut).chain(end)
        })
        .find_map(|value| {
            let Rvalue::DictAssign {
                target,
                sources,
                merge: RecordMerge::Literal { own },
            } = value
            else {
                return None;
            };
            let merges = sources
                .iter()
                .any(|operand| operand.local() == Some(source));
            merges.then_some((target, sources, own))
        })
}
