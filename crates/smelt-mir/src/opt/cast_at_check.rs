//! Convert a cast value where the program checks it.
//!
//! `const items = data.items as Item[]` does nothing in JavaScript: a `data.items` that is
//! no list matters where `items` is used. So the declaration holds an absence too, and a
//! use of the list checks it. Where one check is all that reads the variable, a
//! hand-written port needs no `Option`:
//!
//! ```ts
//! const items = data.items as Item[];   // let held = data.get("items");
//! if (!data.ready) return 0;            // if !data.ready { return 0.0; }
//! return items.length;                  // let items = to_items(present(held)); items.len()
//! ```
//!
//! The declaration then keeps the value as it is, and the check converts it. A check that
//! runs again and again, in a loop, moves to the declaration instead, where it is sure to
//! follow at once: `for (let i = 0; i < items.length; i++)`.
//!
//! Requirements. Behaviour: nothing but the check reads the variable, so nothing sees that
//! it is converted later; and the check runs at most once for each time the declaration
//! does ([`runs_again`]), so the value is converted once and stays one object. One that is
//! moved up is one nothing can tell from the first ([`unobserved`]). What the
//! program does to the value in between, it does to the object JavaScript shares. (A check
//! inside a `try` is a call, not a statement, and is left.) Types: the check gives the type
//! the cast has without its absences.

use std::collections::{HashMap, HashSet};

use smelt_hir::type_normalize::peel_optional;
use smelt_hir::{Type, TypeId};

use super::Pass;
use super::checked_element::{check_after, unobserved};
use super::proven_unwrap::rename_reads;
use super::shared_locals::SharedLocals;
use crate::{
    BasicBlock, BlockId, LocalDecl, LocalId, LocalInit, LocalKind, Mir, MirBody, Operand, Place,
    Rvalue, Statement,
};

/// See the module docs. A fixpoint pass: the cast is in the declaration once the temporary
/// between them is gone, and [`super::PresentOnce`] left one check before.
#[derive(Debug, Default)]
pub struct CastAtCheck;

impl Pass for CastAtCheck {
    fn run(&self, mir: &mut Mir) -> bool {
        let shared = SharedLocals::of(mir);
        let none = HashSet::new();
        let functions: Vec<_> = mir
            .functions
            .iter()
            .enumerate()
            .map(|(index, function)| {
                let written = shared.of_function(index).unwrap_or(&none);
                casts(function.as_mir_body(), mir, written)
            })
            .collect();
        let closures: Vec<_> = mir
            .closures
            .iter()
            .enumerate()
            .map(|(index, closure)| {
                let written = shared.of_closure(index).unwrap_or(&none);
                casts(closure.as_mir_body(), mir, written)
            })
            .collect();
        let mut changed = false;
        for (function, found) in mir.functions.iter_mut().zip(functions) {
            changed |= convert_at_checks(&mut function.locals, &mut function.blocks, found);
        }
        for (closure, found) in mir.closures.iter_mut().zip(closures) {
            changed |= convert_at_checks(&mut closure.locals, &mut closure.blocks, found);
        }
        changed
    }
}

/// A statement: its block, and its place there.
type Position = (BlockId, usize);

/// A cast that one check alone reads.
struct Cast {
    /// The declaration.
    declared: Position,
    /// The variable it declares.
    variable: LocalId,
    /// The check.
    check: Position,
    /// Whether the check moves to the declaration.
    moves_up: bool,
    /// The temporary of the check.
    present: LocalId,
    /// The type of the value before the cast.
    erased: TypeId,
}

/// The casts of `body` to convert at their check. A closure writes the locals in `shared`.
fn casts(body: MirBody<'_>, mir: &Mir, shared: &HashSet<LocalId>) -> Vec<Cast> {
    let statements = || {
        body.blocks.iter().flat_map(|block| {
            let own = block.statements.iter().enumerate();
            own.map(|(at, statement)| ((block.id, at), statement))
        })
    };
    // What is read off an erased value has no declared type: it is erased too.
    let Some(erased) = mir.types.lookup(&Type::Unknown) else {
        return Vec::new();
    };
    let is_erased = |value: &Operand| {
        value.place().is_some_and(|place| {
            crate::int_bools::place_ty(mir, body, place).is_none_or(|held| held == erased)
        })
    };
    let mut declared: HashMap<LocalId, Position> = HashMap::new();
    for (position, statement) in statements() {
        if let Statement::Assign {
            dest,
            value: Rvalue::UnknownCast { value, target },
        } = statement
            && peel_optional(&mir.types, *target).0 != *target
            && is_erased(value)
        {
            declared.insert(*dest, position);
        }
    }
    if declared.is_empty() {
        return Vec::new();
    }
    let view = body.view();
    let (reads, writes) = (view.read_counts(), view.assignment_counts());
    let once = |counts: &HashMap<LocalId, usize>, local| counts.get(&local) == Some(&1);
    let ty = |local| view.local_decl(local).map(|decl| decl.ty);
    statements()
        .filter_map(|(check, statement)| {
            let Statement::Assign {
                dest: present,
                value: Rvalue::PresentValue { value, .. },
            } = statement
            else {
                return None;
            };
            let variable = value.local()?;
            let position = *declared.get(&variable)?;
            let given = peel_optional(&mir.types, ty(variable)?).0;
            let moves_up = runs_again(body.blocks, check.0, position.0);
            let is_first = || {
                let quiet = |later: &Statement| unobserved(later, view, &mir.types, shared);
                body.blocks
                    .get(position.0.index())
                    .and_then(|block| check_after(&body, block, position.1, variable, quiet))
                    .is_some_and(|found| (found.block, found.at) == check)
            };
            (once(&reads, variable)
                && once(&writes, variable)
                && once(&writes, *present)
                && view.is_temp(*present)
                && ty(*present) == Some(given)
                && !shared.contains(&variable)
                && (!moves_up || is_first()))
            .then_some(Cast {
                declared: position,
                variable,
                check,
                moves_up,
                present: *present,
                erased,
            })
        })
        .collect()
}

/// Whether `check` can run again without `declared` running in between.
fn runs_again(blocks: &[BasicBlock], check: BlockId, declared: BlockId) -> bool {
    let mut seen = HashSet::from([declared]);
    let mut pending = vec![check];
    while let Some(next) = pending.pop() {
        let ways = blocks
            .get(next.index())
            .and_then(|block| block.terminator.as_ref())
            .map(|end| end.successors())
            .unwrap_or_default();
        for way in ways {
            if way == check && check != declared {
                return true;
            }
            if seen.insert(way) {
                pending.push(way);
            }
        }
    }
    false
}

/// Has the declaration of each of `found` keep the value as it is, and its check convert
/// it into the variable; true when there were any.
fn convert_at_checks(
    locals: &mut Vec<LocalDecl>,
    blocks: &mut [BasicBlock],
    found: Vec<Cast>,
) -> bool {
    let mut aliases = HashMap::new();
    let mut converted: Vec<(Position, Vec<Statement>)> = Vec::new();
    let mut moved = Vec::new();
    for cast in found {
        let Some(given) = locals.get(cast.present.index()).map(|decl| decl.ty) else {
            continue;
        };
        let Some(span) = locals.get(cast.variable.index()).map(|decl| decl.span) else {
            continue;
        };
        let Ok(held) = u32::try_from(locals.len()).map(LocalId) else {
            continue;
        };
        let Some(Statement::Assign { dest, value }) = statement_at(blocks, cast.declared) else {
            continue;
        };
        let Rvalue::UnknownCast { value: read, .. } = value else {
            continue;
        };
        *value = Rvalue::Use(read.clone());
        *dest = held;
        // The check answers the value it checked, still erased.
        if let Some(Statement::Assign {
            value: Rvalue::PresentValue { value, .. },
            ..
        }) = statement_at(blocks, cast.check)
        {
            *value = Operand::Copy(Place::Local(held));
        }
        locals.push(LocalDecl {
            ty: cast.erased,
            kind: LocalKind::Temp,
            init: LocalInit::Definite,
            span,
        });
        for (local, ty) in [(cast.present, cast.erased), (cast.variable, given)] {
            if let Some(decl) = locals.get_mut(local.index()) {
                decl.ty = ty;
            }
        }
        aliases.insert(cast.present, cast.variable);
        let value = Rvalue::UnknownCast {
            value: Operand::Copy(Place::Local(cast.present)),
            target: given,
        };
        let dest = cast.variable;
        let convert = Statement::Assign { dest, value };
        let check = statement_at(blocks, cast.check).filter(|_| cast.moves_up);
        if let Some(check) = check {
            converted.push((cast.declared, vec![check.clone(), convert]));
            moved.push(cast.check);
        } else {
            converted.push((cast.check, vec![convert]));
        }
    }
    rename_reads(blocks, &aliases);
    // From the last, so the places of the others stay.
    let mut edits: Vec<_> = converted
        .into_iter()
        .map(|((block, at), added)| (block.0, at.saturating_add(1), added))
        .chain(
            moved
                .into_iter()
                .map(|(block, at)| (block.0, at, Vec::new())),
        )
        .collect();
    edits.sort_by_key(|(block, at, _)| std::cmp::Reverse((*block, *at)));
    for (block, at, added) in edits {
        if let Some(own) = blocks.get_mut(BlockId(block).index()) {
            let end = at.saturating_add(usize::from(added.is_empty()));
            own.statements.splice(at..end, added);
        }
    }
    !aliases.is_empty()
}

/// The statement at `position`.
fn statement_at(blocks: &mut [BasicBlock], (block, at): Position) -> Option<&mut Statement> {
    blocks.get_mut(block.index())?.statements.get_mut(at)
}

#[cfg(test)]
#[expect(
    clippy::panic,
    reason = "a test source that does not lower is a broken test"
)]
mod tests {
    //! A cast moves to its check only where that is its one read and runs once for it.

    use crate::{format_compact, lower_hir, opt, validate};
    use smelt_frontend_ts::{HirCtx, to_hir};
    use smelt_hir::FileId;

    /// How many options the optimized body of `f` casts to, and how many lists.
    fn casts(body: &str) -> (usize, usize) {
        let source = format!("function f(row: any, c: boolean): number {{ {body} }}");
        let mut ctx = HirCtx::new();
        to_hir(&source, FileId(0), &mut ctx)
            .unwrap_or_else(|error| panic!("HIR lowering failed: {error:?}"));
        let mut mir =
            lower_hir(&ctx.krate).unwrap_or_else(|error| panic!("MIR lowering failed: {error:?}"));
        opt::optimize(&mut mir);
        let errors = validate(&mir);
        assert!(errors.is_empty(), "invalid MIR: {errors:?}");
        let text = format_compact(&mir);
        let options = text.matches(" user xs: Optional").count();
        (options, text.matches(" user xs: List").count())
    }

    /// Read at once, after a test, or twice in a row: one conversion, no option.
    #[test]
    fn a_cast_with_one_check_is_converted_there() {
        let xs = "const xs = row.v as number[];";
        for body in [
            format!("{xs} return xs.length;"),
            format!("{xs} if (c) return 0; return xs.length;"),
            format!("{xs} return xs.length + xs[0];"),
            format!("let n = 0; while (n < 9) {{ {xs} n += xs.length; }} return n;"),
            format!("{xs} let n = 0; while (n < xs.length) n++; return n;"),
        ] {
            assert_eq!(casts(&body), (0, 1), "{body}");
        }
    }

    /// In a loop below the declaration the list would be converted each time, and with two
    /// checks it would be two lists.
    #[test]
    fn a_cast_that_would_be_converted_again_stays() {
        let xs = "const xs = row.v as number[];";
        for body in [
            format!("{xs} let n = 0; while (n < 9) {{ n++; if (c) n += xs.push(1); }} return n;"),
            format!("{xs} if (c) xs.push(1); return row.w ? xs.push(2) : 0;"),
        ] {
            assert_eq!(casts(&body), (1, 0), "{body}");
        }
    }
}
