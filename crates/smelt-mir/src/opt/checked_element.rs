//! Read and check a list element in one step.
//!
//! A list says nothing about which elements it has, so an element that is tested
//! or used as an object is read as an `Option` ([`Rvalue::OptionalIndex`]), and
//! its use as an object checks it ([`Rvalue::PresentValue`]). Where the check
//! always follows the read and nothing else reads the value, a hand-written port
//! holds no `Option`:
//!
//! ```ts
//! const p = parts[i]!;       // let p: Part = parts.get(i).cloned().unwrap_or_else(..);
//! return p.w * p.h;          // p.w * p.h
//! ```
//!
//! The two become one read that throws where there is no element
//! ([`IndexBounds::Required`]).
//!
//! Requirements. Behaviour: every way from the read comes to the check
//! ([`check_after`]), and the statements between them ([`unobserved`]) run no source code, cannot throw, and write only
//! locals no closure shares, so nothing can tell that the throw comes before them.
//! (A check inside a `try` is a call, not a statement, and is left.) Types: the local then holds the element's own
//! type, which is what the check gave.

use super::Pass;
use super::proven_unwrap::rename_reads;
use super::shared_locals::SharedLocals;
use crate::{
    BasicBlock, BlockId, Body, Constant, IndexBounds, LocalDecl, LocalId, LocalInit, LocalKind,
    Mir, MirBody, NegativeIndex, Operand, Place, Rvalue, Statement, Terminator,
};
use smelt_hir::{AbsentMessage, Type, TypeId};
use std::collections::HashSet;

/// See the module docs. A fixpoint pass: the read and its check are next to each
/// other once the copies between them are forwarded.
#[derive(Debug, Default)]
pub struct CheckedElement;

impl Pass for CheckedElement {
    fn run(&self, mir: &mut Mir) -> bool {
        let shared = SharedLocals::of(mir);
        let none = HashSet::new();
        let functions: Vec<_> = mir
            .functions
            .iter()
            .enumerate()
            .map(|(index, function)| {
                let written = shared.of_function(index).unwrap_or(&none);
                checked_reads(function.as_mir_body(), mir, written)
            })
            .collect();
        let closures: Vec<_> = mir
            .closures
            .iter()
            .enumerate()
            .map(|(index, closure)| {
                let written = shared.of_closure(index).unwrap_or(&none);
                checked_reads(closure.as_mir_body(), mir, written)
            })
            .collect();
        let mut changed = false;
        for (function, reads) in mir.functions.iter_mut().zip(&functions) {
            changed |= read_checked(&mut function.locals, &mut function.blocks, reads);
        }
        for (closure, reads) in mir.closures.iter_mut().zip(&closures) {
            changed |= read_checked(&mut closure.locals, &mut closure.blocks, reads);
        }
        changed
    }
}

/// A list read whose value the next statement checks, and nothing else reads.
struct CheckedRead {
    /// The block of the read.
    block: BlockId,
    /// The place of the read.
    at: usize,
    /// The block of the check.
    checked_in: BlockId,
    /// The place of the check.
    check: usize,
    /// The local that takes the element, absent or not.
    element: LocalId,
    /// The temporary of the check.
    present: LocalId,
    /// The list read.
    list: Operand,
    /// The type of the list.
    list_ty: TypeId,
    /// The place in it.
    index: Operand,
    /// What the check throws.
    message: String,
}

/// Whether nothing can tell that `statement` did not run before a throw: it
/// assigns a local that is not in `shared`, reads only locals, constants and list
/// elements that throw nothing, and runs no source code.
pub(super) fn unobserved(
    statement: &Statement,
    view: Body<'_>,
    types: &smelt_hir::TypeInterner,
    shared: &HashSet<LocalId>,
) -> bool {
    let Statement::Assign { dest, value } = statement else {
        return false;
    };
    let ty = |local: LocalId| view.local_decl(local).and_then(|decl| types.get(decl.ty));
    let quiet = |operand: &Operand| match operand {
        Operand::Const(_) | Operand::Copy(Place::Local(_)) | Operand::Move(Place::Local(_)) => true,
        Operand::Copy(Place::Index { base, bounds, .. })
        | Operand::Move(Place::Index { base, bounds, .. }) => {
            matches!(ty(*base), Some(Type::List(_))) && !matches!(bounds, IndexBounds::Required(_))
        }
        Operand::Copy(_) | Operand::Move(_) => false,
    };
    let number = |operand: &Operand| match operand {
        Operand::Const(constant) => matches!(constant, Constant::Int(_) | Constant::Float(_)),
        Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) => {
            matches!(ty(*local), Some(Type::Float))
        }
        Operand::Copy(_) | Operand::Move(_) => false,
    };
    if shared.contains(dest) {
        return false;
    }
    if let Rvalue::Use(operand) = value {
        quiet(operand)
    } else if let Rvalue::Binary { lhs, rhs, .. } = value {
        number(lhs) && number(rhs)
    } else if let Rvalue::OptionalIndex { receiver, .. } = value {
        receiver
            .local()
            .is_some_and(|list| matches!(ty(list), Some(Type::List(_))))
    } else {
        false
    }
}

/// The checked list reads of `body`, whose locals in `shared` a closure writes.
fn checked_reads(body: MirBody<'_>, mir: &Mir, shared: &HashSet<LocalId>) -> Vec<CheckedRead> {
    let types = &mir.types;
    let view = body.view();
    let mut found = Vec::new();
    for block in body.blocks {
        for (at, statement) in block.statements.iter().enumerate() {
            let Statement::Assign {
                dest: element,
                value:
                    Rvalue::OptionalIndex {
                        receiver,
                        index,
                        from_end: false,
                    },
            } = statement
            else {
                continue;
            };
            let Some(FoundCheck {
                block: checked_in,
                at: check,
                present,
                message,
            }) = check_after(&body, block, at, *element, |later| {
                unobserved(later, view, types, shared)
            })
            else {
                continue;
            };
            let Some(list_ty) = receiver
                .place()
                .and_then(|place| crate::int_bools::place_ty(mir, body, place))
            else {
                continue;
            };
            // The check gives the element as the list holds it: an element that
            // can be `null` is still checked for it. A missing `number` has a
            // representation of its own.
            let present_ty = view.local_decl(present).map(|decl| decl.ty);
            let holds_objects = matches!(types.get(list_ty), Some(Type::List(item))
                if Some(*item) == present_ty
                    && !matches!(types.get(*item), Some(Type::Float)));
            if holds_objects
                && view.is_temp(present)
                && view.assignment_count(present) == 1
                && view.assignment_count(*element) == 1
                && view.read_count(*element) == 1
                && !shared.contains(element)
            {
                found.push(CheckedRead {
                    block: block.id,
                    at,
                    checked_in,
                    check,
                    element: *element,
                    present,
                    list: receiver.clone(),
                    list_ty,
                    index: index.clone(),
                    message: message.message.clone(),
                });
            }
        }
    }
    found
}

/// A check of an element that follows its read.
pub(super) struct FoundCheck<'mir> {
    /// Its block.
    pub(super) block: BlockId,
    /// Its place in the block.
    pub(super) at: usize,
    /// The temporary of the check.
    present: LocalId,
    /// What it throws.
    message: &'mir AbsentMessage,
}

/// The check of `element` that always follows its read at `at` of `from`. Only statements `quiet`
/// holds for come between them, and only jumps with one way to go: the first
/// use of a `row` is often the condition of a loop over it.
pub(super) fn check_after<'mir>(
    body: &MirBody<'mir>,
    from: &'mir BasicBlock,
    at: usize,
    element: LocalId,
    quiet: impl Fn(&Statement) -> bool,
) -> Option<FoundCheck<'mir>> {
    let (mut block, mut next) = (from, at.saturating_add(1));
    let mut seen = HashSet::new();
    while seen.insert(block.id) {
        for (place, later) in block.statements.iter().enumerate().skip(next) {
            if let Some((present, message)) = check_of(later, element) {
                return Some(FoundCheck {
                    block: block.id,
                    at: place,
                    present,
                    message,
                });
            }
            if !quiet(later) {
                return None;
            }
        }
        let Some(Terminator::Goto(target)) = &block.terminator else {
            return None;
        };
        block = body.blocks.get(target.index())?;
        next = 0;
    }
    None
}

/// The temporary and the message of the check `statement` makes of `element`.
fn check_of(statement: &Statement, element: LocalId) -> Option<(LocalId, &AbsentMessage)> {
    if let Statement::Assign {
        dest,
        value: Rvalue::PresentValue { value, message },
    } = statement
        && value.local() == Some(element)
    {
        Some((*dest, message))
    } else {
        None
    }
}

/// Makes each of `reads` one statement whose local holds the present element;
/// true when there were any. A list that is a field is read into a local first:
/// an element is read off a local.
fn read_checked(
    locals: &mut Vec<LocalDecl>,
    blocks: &mut [BasicBlock],
    reads: &[CheckedRead],
) -> bool {
    // What happens at each place of a block: a check goes, a list is read.
    let mut edits = Vec::new();
    for read in reads {
        let element = usize::try_from(read.element.0).unwrap_or(usize::MAX);
        let present = usize::try_from(read.present.0).unwrap_or(usize::MAX);
        let ty = locals.get(present).map(|decl| decl.ty);
        let Some(span) = locals.get(element).map(|decl| decl.span) else {
            continue;
        };
        if let Some((decl, held)) = locals.get_mut(element).zip(ty) {
            decl.ty = held;
        }
        edits.push((read.checked_in, read.check, None));
        let base = read.list.local().unwrap_or_else(|| {
            let base = LocalId(u32::try_from(locals.len()).unwrap_or(u32::MAX));
            locals.push(LocalDecl {
                ty: read.list_ty,
                kind: LocalKind::Temp,
                init: LocalInit::Definite,
                span,
            });
            let value = Rvalue::Use(read.list.clone());
            edits.push((
                read.block,
                read.at,
                Some(Statement::Assign { dest: base, value }),
            ));
            base
        });
        if let Some(Statement::Assign { value, .. }) = blocks
            .get_mut(read.block.index())
            .and_then(|block| block.statements.get_mut(read.at))
        {
            *value = Rvalue::Use(Operand::Copy(Place::Index {
                base,
                index: Box::new(read.index.clone()),
                negative: NegativeIndex::OutOfRange,
                bounds: IndexBounds::Required(read.message.clone()),
            }));
        }
    }
    // From the last, so the places of the others stay.
    edits.sort_by_key(|(block, at, _)| std::cmp::Reverse((block.0, *at)));
    for (block, at, list) in edits {
        if let Some(found) = blocks.get_mut(block.index()) {
            if let Some(statement) = list {
                found.statements.insert(at, statement);
            } else {
                found.statements.remove(at);
            }
        }
    }
    let aliases = reads
        .iter()
        .map(|read| (read.present, read.element))
        .collect();
    rename_reads(blocks, &aliases);
    !reads.is_empty()
}

#[cfg(test)]
#[expect(
    clippy::panic,
    reason = "a test source that does not lower is a broken test"
)]
mod tests {
    //! The read and the check are one step only where the check comes at once.

    use crate::{format_compact, lower_hir, opt, validate};
    use smelt_frontend_ts::{HirCtx, to_hir};
    use smelt_hir::FileId;

    /// The optimized MIR of `source`.
    fn optimized(source: &str) -> String {
        let mut ctx = HirCtx::new();
        to_hir(source, FileId(0), &mut ctx)
            .unwrap_or_else(|error| panic!("HIR lowering failed: {error:?}"));
        let mut mir =
            lower_hir(&ctx.krate).unwrap_or_else(|error| panic!("MIR lowering failed: {error:?}"));
        opt::optimize(&mut mir);
        let errors = validate(&mir);
        assert!(errors.is_empty(), "invalid MIR: {errors:?}");
        format_compact(&mir)
    }

    /// How the optimized body of `f` reads `parts[i]`: held as a value that
    /// may be absent, or as one read that throws.
    fn reads(body: &str) -> (usize, usize) {
        let text = optimized(&format!(
            "interface Part {{ a: number; b: number }}\n\
             function f(parts: Part[], i: number, c: boolean): number {{ {body} }}"
        ));
        (text.matches("?.[").count(), text.matches("!req").count())
    }

    /// An element used at once is read and checked in one step.
    #[test]
    fn an_element_used_at_once_is_one_checked_read() {
        assert_eq!(reads("const p = parts[i]!; return p.a * p.b;"), (0, 1));
        assert_eq!(reads("return parts[i]!.a;"), (0, 1));
    }

    /// A list that is a field is read into a local first.
    #[test]
    fn an_element_of_a_field_is_one_checked_read() {
        let text = optimized(
            "interface Part { a: number; b: number }\n\
             class Box { parts: Part[] = []; at(i: number): number { \
             const p = this.parts[i]!; return p.a * p.b; } }\n\
             console.log(new Box().parts.length);",
        );
        assert_eq!(text.matches("?.[").count(), 0, "{text}");
        assert_eq!(text.matches("!req").count(), 1, "{text}");
    }

    /// The first use is the condition of a loop, which always runs.
    #[test]
    fn a_check_in_a_loop_condition_is_one_with_the_read() {
        let text = optimized(
            "function f(rows: number[][], r: number): number { let sum = 0; \
             const row = rows[r]; \
             for (let c = 0; c < row.length; c++) { sum += row[c]; } return sum; }",
        );
        assert_eq!(text.matches("?.[").count(), 0, "{text}");
        assert_eq!(text.matches("!req").count(), 1, "{text}");
    }

    /// What runs before the check changes nothing outside the function.
    #[test]
    fn quiet_statements_before_the_check_do_not_matter() {
        assert_eq!(
            reads("const p = parts[i]!; const q = parts[i + 1]!; return p.a * q.b;"),
            (0, 2)
        );
        assert_eq!(
            reads("const p = parts[i]!; console.log(i); return p.a;"),
            (1, 0)
        );
    }

    /// The use may not happen, or the element is tested too.
    #[test]
    fn an_element_whose_check_comes_later_stays_optional() {
        assert_eq!(
            reads("const p = parts[i]!; if (c) { return 0; } return p.a;"),
            (1, 0)
        );
        assert_eq!(
            reads("const p = parts[i]!; if (!p) { return 0; } return p.a;"),
            (1, 0)
        );
    }
}
