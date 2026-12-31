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

use std::collections::{HashMap, HashSet};

use smelt_hir::{Expr, ExprId, RecordMerge, Symbol, TypeId};

use super::super::context::LoweringCtx;
use super::checked_reads::push_temp;
use super::wide_reads::body_mut;
use crate::list_borrow::{Site, SpreadRead, Taking, for_each_site, record_name, spread_reads};
use crate::{
    BasicBlock, BlockId, Callee, LocalDecl, LocalId, LowerError, Mir, Operand, Place, Read,
    ReadMut, Rvalue, Statement, Terminator,
};

/// A declared field of a record: its name, its type and whether it may be missing.
type DeclaredField = (Symbol, TypeId, bool);

/// Where the object in each local is merged into a literal.
type Literals = HashMap<LocalId, Site>;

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
    let spreads = spread_reads(mir);
    for of_body in spreads.chunk_by(|one, next| one.body == next.body) {
        let fields: Vec<Vec<DeclaredField>> = of_body
            .iter()
            .map(|spread| {
                if spread.is_first && spread.taking != Taking::Merge {
                    declared_fields(mir, *spread)
                } else {
                    Vec::new()
                }
            })
            .collect();
        let Some((locals, blocks)) = of_body
            .first()
            .and_then(|spread| body_mut(mir, spread.body))
        else {
            continue;
        };
        let mut read = Reading {
            locals,
            blocks,
            after: HashMap::new(),
            dropped: HashSet::new(),
        };
        let literals = read.replace_operands(of_body, &fields)?;
        for (spread, declared) in of_body.iter().zip(&fields) {
            match (spread.taking, spread.is_first) {
                (Taking::Object, true) => read.copy_object(*spread, declared)?,
                (Taking::Merge, true) => read.merge_first(*spread, &literals)?,
                (Taking::Fields, _) | (Taking::Object | Taking::Merge, false) => {}
            }
        }
        read.finish();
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

/// A body, as the objects of its spreads are read. It is walked twice, however many
/// spreads it has.
struct Reading<'mir> {
    /// The locals of the body.
    locals: &'mir mut Vec<LocalDecl>,
    /// Its blocks. No statement moves before [`Self::finish`].
    blocks: &'mir mut Vec<BasicBlock>,
    /// The statements to put after one of them.
    after: HashMap<Site, Vec<Statement>>,
    /// Those to leave out.
    dropped: HashSet<Site>,
}

impl Reading<'_> {
    /// Gives the literals of `spreads` what they take: the fields read first, one of
    /// `declared`, or the object itself where a merge needs no binding. Answers where
    /// each object is merged.
    fn replace_operands(
        &mut self,
        spreads: &[SpreadRead],
        declared: &[Vec<DeclaredField>],
    ) -> Result<Literals, LowerError> {
        let mut by_field = HashSet::new();
        let mut merged = HashSet::new();
        for spread in spreads {
            match spread.taking {
                Taking::Fields if spread.is_first => by_field.insert(spread.source),
                Taking::Merge => merged.insert(spread.source),
                Taking::Fields | Taking::Object => false,
            };
        }
        let mut literals = HashMap::new();
        let mut taken = HashSet::new();
        for_each_site(self.blocks, |site, statement, terminator| {
            let mut note = |operand: &Operand| match operand.place() {
                Some(Place::Field { base, field }) if by_field.contains(base) => {
                    taken.insert((*base, *field));
                }
                Some(Place::Local(local)) if merged.contains(local) => {
                    literals.insert(*local, site);
                }
                _ => {}
            };
            if let Some(stated) = statement {
                stated.reads(|read| {
                    if let Read::Operand(operand) = read {
                        note(operand);
                    }
                });
            }
            if let Some(end) = terminator {
                end.reads(note);
            }
        });
        let mut reads = HashMap::new();
        let mut given = HashMap::new();
        for (spread, fields) in spreads.iter().zip(declared) {
            let source = spread.source;
            for &(field, ty, _) in fields {
                if taken.contains(&(source, field)) {
                    let read = self.new_local(source, ty)?;
                    reads.insert((source, field), read);
                    self.put_after(*spread, read, Rvalue::Use(field_of(source, field)));
                }
            }
            if spread.taking == Taking::Merge
                && !spread.is_first
                && let Some(Statement::Assign {
                    value: Rvalue::Use(object),
                    ..
                }) = self.binding(*spread)
            {
                given.insert(source, object.clone());
                self.dropped.insert(spread.bound);
            }
        }
        let replace = |operand: &mut Operand| {
            let value = match operand.place() {
                Some(Place::Field { base, field }) => reads
                    .get(&(*base, *field))
                    .map(|read| Operand::Copy(Place::Local(*read))),
                Some(Place::Local(local)) => given.get(local).cloned(),
                _ => None,
            };
            if let Some(given_value) = value {
                *operand = given_value;
            }
        };
        if !(reads.is_empty() && given.is_empty()) {
            for block in &mut *self.blocks {
                for statement in &mut block.statements {
                    statement.reads_mut(|read| {
                        if let ReadMut::Operand(operand) = read {
                            replace(operand);
                        }
                    });
                }
                if let Some(end) = &mut block.terminator {
                    end.reads_mut(replace);
                }
            }
        }
        Ok(literals)
    }

    /// Copies the object of `spread`, with the fields `declared`, and binds the copy
    /// instead.
    fn copy_object(
        &mut self,
        spread: SpreadRead,
        declared: &[DeclaredField],
    ) -> Result<(), LowerError> {
        let held = self.new_local(spread.source, spread.ty)?;
        if let Some(Statement::Assign { dest, .. }) = self.binding(spread) {
            *dest = held;
        }
        let whole = Operand::Copy(Place::Local(held));
        let copy = Rvalue::RecordSpread {
            entries: declared
                .iter()
                .filter(|(.., optional)| !optional)
                .map(|&(field, ..)| (field, field_of(held, field)))
                .collect(),
            copies: declared
                .iter()
                .filter(|(.., optional)| *optional)
                .map(|(field, ..)| (*field, whole.clone()))
                .collect(),
            sources: vec![whole],
            written: vec![None],
        };
        self.put_after(spread, spread.source, copy);
        Ok(())
    }

    /// Merges the object of `spread`, and what its literal has before it, where the
    /// spread stands. The spreads of a literal are merged from the first to the last.
    fn merge_first(&mut self, spread: SpreadRead, literals: &Literals) -> Result<(), LowerError> {
        let source = spread.source;
        let Some(site) = literals.get(&source).copied() else {
            return Ok(());
        };
        let target = literal_at(self.blocks, site).and_then(|(into, ..)| into.local());
        let Some(ty) = target
            .and_then(|local| self.locals.get(local.index()))
            .map(|decl| decl.ty)
        else {
            return Ok(());
        };
        let started = self.new_local(source, ty)?;
        let Some((into, sources, own)) = literal_at(self.blocks, site) else {
            return Ok(());
        };
        let count = sources
            .iter()
            .position(|operand| operand.local() == Some(source))
            .map_or(sources.len(), |at| at.saturating_add(1));
        let later = sources.split_off(count);
        let value = Rvalue::DictAssign {
            target: std::mem::replace(into, Operand::Move(Place::Local(started))),
            sources: std::mem::replace(sources, later),
            merge: RecordMerge::Literal {
                own: own.iter().copied().filter(|at| *at < count).collect(),
            },
        };
        *own = own.iter().filter_map(|at| at.checked_sub(count)).collect();
        self.put_after(spread, started, value);
        Ok(())
    }

    /// Adds a temporary of type `ty` for a spread bound to `source`.
    fn new_local(&mut self, source: LocalId, ty: TypeId) -> Result<LocalId, LowerError> {
        let bound = self.locals.get(source.index());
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

    /// The statement that binds the object of `spread`.
    fn binding(&mut self, spread: SpreadRead) -> Option<&mut Statement> {
        let (block, statement) = spread.bound;
        let found = self.blocks.get_mut(BlockId(block).index())?;
        found.statements.get_mut(usize::try_from(statement).ok()?)
    }

    /// Sets `dest` to `value` right after the object of `spread` is bound.
    fn put_after(&mut self, spread: SpreadRead, dest: LocalId, value: Rvalue) {
        let after = self.after.entry(spread.bound).or_default();
        after.push(Statement::Assign { dest, value });
    }

    /// Puts the new statements in their places.
    fn finish(mut self) {
        let sites = self.after.keys().chain(&self.dropped);
        let changed: HashSet<u32> = sites.map(|site| site.0).collect();
        for index in changed {
            let Some(block) = self.blocks.get_mut(BlockId(index).index()) else {
                continue;
            };
            for (at, statement) in (0..).zip(std::mem::take(&mut block.statements)) {
                if !self.dropped.contains(&(index, at)) {
                    block.statements.push(statement);
                }
                let after = self.after.remove(&(index, at));
                block.statements.extend(after.into_iter().flatten());
            }
        }
    }
}

/// A read of the field `field` of the record in `base`.
const fn field_of(base: LocalId, field: Symbol) -> Operand {
    Operand::Copy(Place::Field { base, field })
}

/// The parts of a merging literal: the new object, the objects merged into it, and
/// which of those are its own properties.
type LiteralParts<'mir> = (
    &'mir mut Operand,
    &'mir mut Vec<Operand>,
    &'mir mut Vec<usize>,
);

/// The merging literal at `site`.
fn literal_at(blocks: &mut [BasicBlock], site: Site) -> Option<LiteralParts<'_>> {
    let block = blocks.get_mut(BlockId(site.0).index())?;
    let value = if site.1 == u32::MAX {
        let Some(Terminator::Call {
            callee: Callee::Op(value, _),
            ..
        }) = &mut block.terminator
        else {
            return None;
        };
        &mut **value
    } else {
        let at = usize::try_from(site.1).ok()?;
        block.statements.get_mut(at)?.value_mut()?
    };
    let Rvalue::DictAssign {
        target,
        sources,
        merge: RecordMerge::Literal { own },
    } = value
    else {
        return None;
    };
    Some((target, sources, own))
}
