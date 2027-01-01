//! Which temporaries hold a text's code units in a plain array.
//!
//! `out += String.fromCharCode(c)` makes a text only to append it. A
//! `JsString` owns its units on the heap, so the text costs two allocations
//! that the append throws away; a hand-written port pushes the unit:
//!
//! ```text
//! let t: [u16; 1] = [(c % 65536.0) as i64 as u16];
//! out = out + JsStr::from_units(&t);
//! ```
//!
//! A temporary is declared `[u16; N]` when it is defined once, by
//! [`Rvalue::StringFromCodes`] of N code units, and read once, as the text a
//! concatenation or an append adds at the end: there it is only borrowed
//! ([`FunctionEmitter::appended_text_borrow`]). Any other read, a capture
//! included, wants the owned text, and the local keeps it.

use std::collections::HashMap;

use smelt_hir::{BinOp, Language, TextCodeKind, Type, TypeId};
use smelt_mir::{Body, LocalId, Mir, MirFunction, Operand, Place, Rvalue, Statement};

/// The temporaries of `function` declared as `[u16; N]`, with their N.
pub(super) fn code_unit_locals(mir: &Mir, function: &MirFunction) -> HashMap<LocalId, usize> {
    // Only a JavaScript string is a sequence of code units.
    if function.language != Language::TypeScript {
        return HashMap::new();
    }
    let body = function.body();
    let statements = || function.blocks.iter().flat_map(|block| &block.statements);
    let mut found: HashMap<LocalId, usize> = statements()
        .filter_map(|statement| match statement {
            Statement::Assign {
                dest,
                value:
                    Rvalue::StringFromCodes {
                        kind: TextCodeKind::CodeUnit,
                        codes,
                    },
            } if !codes.is_empty()
                && is_text(mir, body.local_decl(*dest)?.ty)
                && body.is_single_use_temp(*dest) =>
            {
                Some((*dest, codes.len()))
            }
            Statement::Assign { .. }
            | Statement::AssignPlace { .. }
            | Statement::DictEntryUpdate { .. }
            | Statement::StorageLive(_) => None,
        })
        .collect();
    if found.is_empty() {
        return found;
    }
    found.retain(|local, _| statements().any(|statement| adds(mir, body, statement, *local)));
    for statement in statements() {
        if let Statement::Assign {
            value: Rvalue::Closure { id, .. },
            ..
        } = statement
            && let Some(closure) = usize::try_from(id.0)
                .ok()
                .and_then(|index| mir.closures.get(index))
        {
            for capture in &closure.captures {
                found.remove(&capture.source_local);
            }
        }
    }
    found
}

/// Whether `statement` adds the text `local` holds at the end of another one.
fn adds(mir: &Mir, body: Body<'_>, statement: &Statement, local: LocalId) -> bool {
    let is_piece = |operand: &Operand| matches!(operand, Operand::Copy(Place::Local(read)) | Operand::Move(Place::Local(read)) if *read == local);
    match statement {
        Statement::Assign {
            value: Rvalue::GlobalTextPush { piece, .. },
            ..
        } => is_piece(piece),
        Statement::Assign {
            value: Rvalue::TextConcat { pieces },
            ..
        } => pieces.iter().any(is_piece),
        Statement::Assign {
            dest,
            value:
                Rvalue::Binary {
                    op: BinOp::Add,
                    rhs,
                    ..
                },
        }
        | Statement::AssignPlace {
            place: Place::Local(dest),
            value:
                Rvalue::Binary {
                    op: BinOp::Add,
                    rhs,
                    ..
                },
        } => {
            is_piece(rhs)
                && body
                    .local_decl(*dest)
                    .is_some_and(|decl| is_text(mir, decl.ty))
        }
        // `AppendInPlace` leaves this shape on a string field only.
        Statement::AssignPlace {
            place: place @ Place::Field { .. },
            value:
                Rvalue::Binary {
                    op: BinOp::Add,
                    lhs,
                    rhs,
                },
        } => lhs.place() == Some(place) && is_piece(rhs),
        Statement::Assign { .. }
        | Statement::AssignPlace { .. }
        | Statement::DictEntryUpdate { .. }
        | Statement::StorageLive(_) => false,
    }
}

/// Whether `ty` is a string.
fn is_text(mir: &Mir, ty: TypeId) -> bool {
    mir.types.get(ty).is_some_and(Type::is_text)
}
