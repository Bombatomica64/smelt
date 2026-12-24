//! Read a captured variable before the statement that runs a closure writing it.
//!
//! ```text
//! let mut n = 1;
//! let step = |x| { n = 5; x };
//! step(n)            =>   let given = n; step(given)
//! ```
//!
//! The variable lives in a cell the closure shares. Reading it inside the call
//! would keep the cell borrowed while the closure writes it
//! ([`crate::list_borrow::captured_reads`]). JavaScript and Python read each
//! operand before the call, so the value is the same.
//!
//! Runs once, last: copy propagation would put the read back into the call.
#![expect(
    clippy::redundant_pub_crate,
    reason = "the pass over reads inside a `try` types its temporaries by the same table"
)]

use std::collections::HashMap;

use smelt_hir::{Type, TypeId};

use super::Pass;
use crate::list_borrow::{CapturedReads, captured_reads, operand_base};
use crate::{
    BasicBlock, BodyKey, LocalDecl, LocalId, LocalInit, LocalKind, Mir, Operand, Place, ReadMut,
    Rvalue, Statement,
};

/// See the module docs.
#[derive(Debug, Default)]
pub struct CapturedOperands;

/// The declared type of each field and getter, by class or record.
pub(crate) type FieldTypes = HashMap<(smelt_hir::Symbol, smelt_hir::Symbol), TypeId>;

impl Pass for CapturedOperands {
    /// The emitted program borrows a cell twice without it.
    fn is_required(&self) -> bool {
        true
    }

    fn run(&self, mir: &mut Mir) -> bool {
        let mut reads = captured_reads(mir);
        if reads.is_empty() {
            return false;
        }
        // Later statements first, so the positions of the earlier ones hold.
        reads.sort_by_key(|read| std::cmp::Reverse(read.site));
        let fields = plain_fields(mir);
        let types = &mir.types;
        let settle = |key: BodyKey, locals: &mut Vec<LocalDecl>, blocks: &mut [BasicBlock]| {
            for read in reads.iter().filter(|read| read.body == key) {
                let ty = |declared: &[LocalDecl], place: &Place| {
                    place_ty(types, &fields, declared, place)
                };
                read_first(read, locals, blocks, &ty);
            }
        };
        for function in &mut mir.functions {
            settle(
                BodyKey::Function(function.id),
                &mut function.locals,
                &mut function.blocks,
            );
        }
        for closure in &mut mir.closures {
            settle(
                BodyKey::Closure(closure.id),
                &mut closure.locals,
                &mut closure.blocks,
            );
        }
        true
    }
}

/// The type of what a place reads, given the locals of its body.
type PlaceTypes<'a> = dyn Fn(&[LocalDecl], &Place) -> Option<TypeId> + 'a;

/// Bind every operand of the statement `read` names that reads one of its
/// variables to a local of its own, right before the statement.
fn read_first(
    read: &CapturedReads,
    locals: &mut Vec<LocalDecl>,
    blocks: &mut [BasicBlock],
    ty: &PlaceTypes<'_>,
) {
    let (site, position) = read.site;
    let Some(block) = usize::try_from(site)
        .ok()
        .and_then(|index| blocks.get_mut(index))
    else {
        return;
    };
    let mut first = Vec::new();
    let mut bind = |operand: &mut Operand| {
        if operand_base(operand).is_some_and(|base| read.locals.contains(&base)) {
            bind_operand(operand, locals, &mut first, ty);
        }
    };
    let at = usize::try_from(position)
        .unwrap_or(usize::MAX)
        .min(block.statements.len());
    if let Some(statement) = block.statements.get_mut(at) {
        let changed_in_place = statement
            .value()
            .and_then(Rvalue::mutated_receiver)
            .cloned();
        statement.reads_mut(|part| {
            if let ReadMut::Operand(operand) = part
                && Some(&*operand) != changed_in_place.as_ref()
            {
                bind(operand);
            }
        });
    } else if let Some(terminator) = &mut block.terminator {
        terminator.reads_mut(bind);
    }
    block.statements.splice(at..at, first);
}

/// Replace `operand` by a new local assigned in `first`. A projection whose
/// type is not known binds the value it projects from.
fn bind_operand(
    operand: &mut Operand,
    locals: &mut Vec<LocalDecl>,
    first: &mut Vec<Statement>,
    ty: &PlaceTypes<'_>,
) {
    let (Operand::Copy(place) | Operand::Move(place)) = operand else {
        return;
    };
    let base = match place {
        Place::Local(base) | Place::Field { base, .. } | Place::Index { base, .. } => *base,
        Place::Global { .. } => return,
    };
    let known = ty(locals, place);
    let read = if known.is_some() {
        place.clone()
    } else {
        Place::Local(base)
    };
    let Some(declared) = locals.get(base.index()).cloned() else {
        return;
    };
    let Ok(id) = u32::try_from(locals.len()) else {
        return;
    };
    let held = LocalId(id);
    locals.push(LocalDecl {
        kind: LocalKind::Temp,
        init: LocalInit::Definite,
        ty: known.unwrap_or(declared.ty),
        ..declared
    });
    first.push(Statement::Assign {
        dest: held,
        value: Rvalue::Use(Operand::Copy(read)),
    });
    if known.is_some() {
        *operand = Operand::Copy(Place::Local(held));
    } else if let Place::Field { base: from, .. } | Place::Index { base: from, .. } = place {
        *from = held;
    }
}

/// The type of what `place` reads, where the declaration alone says it.
pub(crate) fn place_ty(
    types: &smelt_hir::TypeInterner,
    fields: &FieldTypes,
    locals: &[LocalDecl],
    place: &Place,
) -> Option<TypeId> {
    let local = |local: &LocalId| locals.get(local.index()).map(|decl| decl.ty);
    match place {
        Place::Local(read) => local(read),
        Place::Index { base, .. } => {
            if let Type::List(item) = types.get(local(base)?)? {
                Some(*item)
            } else {
                None
            }
        }
        Place::Field { base, field } => {
            if let Type::Class { name, .. } = types.get(local(base)?)? {
                fields.get(&(*name, *field)).copied()
            } else {
                None
            }
        }
        Place::Global { .. } => None,
    }
}

/// The fields and getters of the classes and records without type parameters.
/// A getter's answer is held like any operand: it may write a variable a later
/// operand reads.
pub(crate) fn plain_fields(mir: &Mir) -> FieldTypes {
    let getters = mir
        .classes
        .iter()
        .filter(|class| class.type_params.is_empty())
        .flat_map(|class| {
            class
                .descriptors
                .iter()
                .filter(|member| member.getter.is_some())
                .map(|member| ((class.name, member.name), member.read_ty))
        });
    let classes = mir
        .classes
        .iter()
        .filter(|class| class.type_params.is_empty())
        .map(|class| (class.name, &class.fields));
    let records = mir
        .interfaces
        .iter()
        .filter(|record| record.type_params.is_empty())
        .map(|record| (record.name, &record.fields));
    classes
        .chain(records)
        .flat_map(|(owner, fields)| {
            fields
                .iter()
                .map(move |field| ((owner, field.name), field.ty))
        })
        .filter(|(key, _)| !mir.accessor_fields.contains(key))
        .chain(getters)
        .collect()
}

#[cfg(test)]
mod tests {
    //! An argument is read before the call only where a closure writes its
    //! variable.

    use crate::list_borrow::captured_reads;
    use crate::{format_compact, lower_hir, opt};
    use smelt_frontend_ts::{HirCtx, to_hir};
    use smelt_hir::FileId;

    /// What the pass made of one program.
    struct Optimized {
        /// The optimized MIR.
        text: String,
        /// How many statements still read a variable their call writes.
        left: usize,
    }

    /// A function that calls `step` with `body` as `call` says, optimized.
    fn optimized(body: &str, call: &str) -> Result<Optimized, String> {
        let source = format!(
            "export function f(): number {{\n\
             \x20 let n = 1; let other = 2;\n\
             \x20 const step = (x: number): number => {{ {body} }};\n\
             \x20 const got = {call};\n\
             \x20 return got + other + n;\n\
             }}\n"
        );
        let mut ctx = HirCtx::new();
        to_hir(&source, FileId(0), &mut ctx).map_err(|error| format!("{error:?}"))?;
        let mut mir = lower_hir(&ctx.krate).map_err(|errors| format!("{errors:?}"))?;
        opt::optimize(&mut mir);
        Ok(Optimized {
            text: format_compact(&mir),
            left: captured_reads(&mir).len(),
        })
    }

    #[test]
    fn a_variable_the_callee_writes_is_read_before_the_call() -> Result<(), String> {
        let written = optimized("n = 5; return x;", "step(n)")?;
        let read_only = optimized("return x + n;", "step(n)")?;
        let reads_in_call = |text: &str| text.contains("(copy %1)");
        if written.left == 0 && !reads_in_call(&written.text) && reads_in_call(&read_only.text) {
            Ok(())
        } else {
            Err(format!("{}\n{}", written.text, read_only.text))
        }
    }
}
