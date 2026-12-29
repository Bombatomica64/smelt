//! Let-temporary elision.
//!
//! HIR-to-MIR lowering evaluates every initializer into a fresh temporary and
//! then moves it into the declared local:
//!
//! ```text
//! %5 = list_flat copy %1, _
//! %2 = move %5          // %2 is `transforms`
//! ```
//!
//! A hand-written port has no such temporary (`let transforms =
//! _transforms.flat();`). [`CopyPropagation`](super::CopyPropagation) never
//! removes it on purpose: aliasing the user local to the temporary would
//! replace the source name with a synthetic one. This pass removes it in the
//! other direction: the defining statement writes straight into the user local
//! and the move disappears, so the source name is kept.
//!
//! # Correctness
//!
//! A pair `t = rv; u = move|copy t` in one block, as adjacent statements, is
//! rewritten to `u = rv` only when every guard holds:
//!
//! * `t` is a compiler temporary defined exactly once and read exactly once
//!   (by the move), so no other statement observes it.
//! * `u` has exactly one initializer (the move), or is a compiler temporary
//!   (a branch join assigned once per arm), so writing it one statement
//!   earlier changes no other read: the only statement in between is the move
//!   itself. A later source reassignment is a whole-local `AssignPlace`, which
//!   leaves the `let mut u = rv` binding intact and does not count.
//! * `rv` does not read `u`. A self-referencing initializer (a closure that
//!   captures its own binding) must keep reading the binding's prior state.
//! * `t` and `u` have the same type, so no conversion was implied by the move.
//! * Neither is function-typed: callable locals carry ABI decisions
//!   (`Rc<dyn Fn>` vs. borrowed callbacks) that copy propagation also leaves
//!   alone.
//! * `u` is not a closure's capture: writing a capture is a store into the
//!   shared cell, not a binding.
//!
//! The same pair ending in a whole-local STORE, `t = rv; store u = move t`
//! (how a reassignment lowers), becomes `store u = rv`. A store's destination
//! already exists and `rv` is evaluated before the write, so neither the
//! single-initializer guard nor the no-self-read guard applies: `item =
//! erased_iterable_take(item)` keeps its one local. The other guards hold as
//! above.
//!
//! A conditional's JOIN temporary is the same pair spread over a branch: each
//! arm ends by writing `t`, jumps to the join, and the join block starts by
//! moving `t` into the declared local:
//!
//! ```text
//! bb1: ..; %5 = rv1; goto bb3
//! bb2: ..; %5 = rv2; goto bb3
//! bb3: %2 = move %5; ..   // %2 is `ctor`
//! ```
//!
//! A hand-written port assigns `ctor` in each arm. Each arm's last statement
//! then writes `u` and the move disappears, under the same guards (single-use
//! temporary, a `u` with one initializer, same non-function type, not a
//! capture, no arm value reading `u`, and no closure of the body capturing
//! `u`, whose capture would turn from a snapshot into a shared cell) plus one of its own: every definition of
//! `t` is the LAST statement of its block, whose terminator is a plain `goto`
//! to the join, and the move is the join's FIRST statement. Nothing runs
//! between a definition and the move on any path, so writing `u` there instead
//! changes no read.
//!
//! An op that can throw inside a `try` is the callee of a call terminator, so
//! its pair spans two blocks:
//!
//! ```text
//! bb1: ..; %5 = op [list_copy copy %1] -> bb2, unwind bb3
//! bb2: %2 = move %5; ..
//! ```
//!
//! The op writes `u` itself under the pair's guards, plus three: `u` has one
//! initializer, the call is the only way into the block that starts with the
//! move, and no closure captures `u`. When the op throws neither spelling writes
//! `u`, so the handler sees the same state.
//!
//! The pass covers function and closure bodies alike.
//!
//! Behaviour requirement: unchanged (the same value reaches the same local).
//! Type-preservation requirement: unchanged types; the generated Rust has one
//! fewer `let` per such binding.

use smelt_hir::Type;

use std::collections::{HashMap, HashSet};

use super::Pass;
use crate::{
    BasicBlock, Body, LocalDecl, LocalId, Mir, Operand, Place, Rvalue, Statement, Terminator,
};

/// The let-temporary elision pass; see the module docs.
#[derive(Debug, Default)]
pub struct LetTempElision;

impl Pass for LetTempElision {
    /// Applies the pass to `mir`, returning true if it was modified.
    fn run(&self, mir: &mut Mir) -> bool {
        let mut changed = false;
        for function in &mut mir.functions {
            changed |= elide_body(
                &function.locals,
                &mut function.blocks,
                &HashSet::new(),
                &mir.types,
            );
        }
        for closure in &mut mir.closures {
            let captures = closure
                .captures
                .iter()
                .filter_map(|capture| capture.target_local)
                .collect();
            changed |= elide_body(&closure.locals, &mut closure.blocks, &captures, &mir.types);
        }
        changed
    }
}

/// Elides every qualifying temporary in one body; true if modified. `captures`
/// are the locals that never take a pair's user role.
fn elide_body(
    locals: &[LocalDecl],
    blocks: &mut [BasicBlock],
    captures: &HashSet<LocalId>,
    types: &smelt_hir::TypeInterner,
) -> bool {
    // Counted once, as in `TempCopyForwarding`: eliding a pair touches only that
    // pair's locals, and a recount per statement is quadratic in the body.
    let facts = BodyFacts::of(Body { locals, blocks }, captures, types);
    let mut changed = false;
    for block_index in 0..blocks.len() {
        let mut index: usize = 0;
        loop {
            let body = Body { locals, blocks };
            let Some(ElidablePair { at, user, store }) =
                next_pair(body, &facts, block_index, index)
            else {
                break;
            };
            let Some(block) = blocks.get_mut(block_index) else {
                break;
            };
            if let Some(statement) = block.statements.get_mut(at) {
                if store {
                    if let Statement::Assign { value, .. } = statement {
                        let stored = std::mem::replace(
                            value,
                            Rvalue::Use(Operand::Copy(Place::Local(user))),
                        );
                        *statement = Statement::AssignPlace {
                            place: Place::Local(user),
                            value: stored,
                        };
                    }
                } else if let Statement::Assign { dest, .. } = statement {
                    *dest = user;
                }
            }
            let after = at.saturating_add(1);
            if after < block.statements.len() {
                block.statements.remove(after);
            }
            changed = true;
            index = after;
        }
    }
    for index in 0..blocks.len() {
        let Some((user, target)) = elidable_op_result(Body { locals, blocks }, &facts, index)
        else {
            continue;
        };
        if let Some(Terminator::Call { dest, .. }) = blocks
            .get_mut(index)
            .and_then(|block| block.terminator.as_mut())
        {
            *dest = user;
        }
        if let Some(block) = blocks.get_mut(target) {
            block.statements.remove(0);
        }
        changed = true;
    }
    // Joins go last: a join rewrite gives its user local one initializer per
    // arm, which the pair guard reads as a reassigned binding. Each arm's own
    // `t2 = rv; t = move t2` pair has to collapse first, so joins wait until a
    // round elides no pair, and then take fresh facts.
    if changed {
        return true;
    }
    let fresh = BodyFacts::of(Body { locals, blocks }, captures, types);
    elide_joins(locals, blocks, &fresh)
}

/// Elides every branch-join temporary of a body (see the module docs); true
/// if modified. Joins that share no block are independent (each touches its own
/// temporary, the last statement of each arm and the first statement of the
/// join), so those are found against one snapshot and applied together. In a
/// chain of joins (`bb3: %5 = move %4; goto bb4`, `bb4: %2 = move %5`) one
/// statement is the first of a join and the last of an arm: the second join is
/// left for the next round, which sees the first one rewritten.
fn elide_joins(locals: &[LocalDecl], blocks: &mut [BasicBlock], facts: &BodyFacts<'_>) -> bool {
    let joins = {
        let body = Body { locals, blocks };
        let mut touched = HashSet::new();
        (0..blocks.len())
            .filter_map(|join| elidable_join(body, facts, join))
            .filter(|found| {
                let own = || found.arms.iter().copied().chain([found.join]);
                let free = own().all(|block| !touched.contains(&block));
                if free {
                    touched.extend(own());
                }
                free
            })
            .collect::<Vec<_>>()
    };
    for ElidableJoin { join, user, arms } in &joins {
        for arm in arms {
            if let Some(Statement::Assign { dest, .. }) = blocks
                .get_mut(*arm)
                .and_then(|block| block.statements.last_mut())
            {
                *dest = *user;
            }
        }
        if let Some(block) = blocks.get_mut(*join)
            && !block.statements.is_empty()
        {
            block.statements.remove(0);
        }
    }
    !joins.is_empty()
}

/// The local `u` and the index of the block that starts with `u = move t`,
/// when block `index` ends in an op that writes the temporary `t` and every
/// guard of the module docs holds.
fn elidable_op_result(
    body: Body<'_>,
    facts: &BodyFacts<'_>,
    index: usize,
) -> Option<(LocalId, usize)> {
    let Some(Terminator::Call {
        callee: crate::Callee::Op(op, Some(_)),
        dest: temp,
        target,
        ..
    }) = &body.blocks.get(index)?.terminator
    else {
        return None;
    };
    let at = body.blocks.iter().position(|block| block.id == *target)?;
    let Statement::Assign {
        dest: user,
        value:
            Rvalue::Use(moved @ (Operand::Copy(Place::Local(_)) | Operand::Move(Place::Local(_)))),
    } = body.blocks.get(at)?.statements.first()?
    else {
        return None;
    };
    let mut reads_user = false;
    op.reads(|operand| reads_user |= operand.reads_local(*user));
    let entries = body
        .blocks
        .iter()
        .filter_map(|block| block.terminator.as_ref())
        .map(|terminator| {
            terminator
                .successors()
                .into_iter()
                .filter(|next| next == target)
                .count()
        })
        .sum::<usize>();
    let ty = body.local_decl(*temp)?.ty;
    (moved.local() == Some(*temp)
        && facts.single_use.contains(temp)
        && facts.initializers.get(user) == Some(&1)
        && !facts.captures.contains(user)
        && !facts.closure_captured.contains(user)
        && !reads_user
        && entries == 1
        && body.local_decl(*user)?.ty == ty
        && !matches!(facts.types.get(ty), Some(Type::Function(_))))
    .then_some((*user, at))
}

/// One elidable branch join: the block whose first statement moves the
/// temporary, the local it initializes, and the arm blocks whose last
/// statement defines the temporary.
struct ElidableJoin {
    /// Index of the join block.
    join: usize,
    /// The local `u` the join initializes.
    user: LocalId,
    /// Indexes of the blocks ending in a definition of the temporary.
    arms: Vec<usize>,
}

/// The join rewrite of block `join`, when it starts with `u = move|copy t` for
/// a branch-join temporary `t` that every guard of the module docs allows.
fn elidable_join(body: Body<'_>, facts: &BodyFacts<'_>, join: usize) -> Option<ElidableJoin> {
    let join_block = body.blocks.get(join)?;
    let Statement::Assign {
        dest,
        value: Rvalue::Use(moved @ (Operand::Copy(_) | Operand::Move(_))),
    } = join_block.statements.first()?
    else {
        return None;
    };
    let (user, temp) = (*dest, moved.local()?);
    let temp_decl = body.local_decl(temp)?;
    let user_decl = body.local_decl(user)?;
    let is_function = |ty| matches!(facts.types.get(ty), Some(Type::Function(_)));
    if temp == user
        || facts.captures.contains(&user)
        || facts.closure_captured.contains(&user)
        || !matches!(temp_decl.kind, crate::LocalKind::Temp)
        || facts.reads.get(&temp) != Some(&1)
        || facts.initializers.get(&user) != Some(&1)
        || temp_decl.ty != user_decl.ty
        || is_function(temp_decl.ty)
    {
        return None;
    }
    let mut arms = Vec::new();
    let mut definitions = 0_usize;
    for (index, block) in body.blocks.iter().enumerate() {
        let defines = |statement: &Statement| statement.defs() == Some(temp);
        let count = block
            .statements
            .iter()
            .filter(|statement| defines(statement))
            .count();
        if count == 0 {
            continue;
        }
        definitions = definitions.saturating_add(count);
        let Some(Statement::Assign {
            dest: arm_dest,
            value,
        }) = block.statements.last()
        else {
            return None;
        };
        let reads_user = {
            let mut reads = false;
            value.reads(|operand| reads |= operand.reads_local(user));
            reads
        };
        let jumps_to_join =
            matches!(block.terminator, Some(Terminator::Goto(target)) if target == join_block.id);
        if count != 1 || *arm_dest != temp || reads_user || !jumps_to_join {
            return None;
        }
        arms.push(index);
    }
    // A definition by a terminator (a call's destination) is not a statement
    // this rewrite can redirect.
    (!arms.is_empty() && facts.assigned.get(&temp) == Some(&definitions)).then_some(ElidableJoin {
        join,
        user,
        arms,
    })
}

/// One elidable pair: where it starts, the local it writes, and how.
struct ElidablePair {
    /// Index of the pair's first statement (`t = rv`).
    at: usize,
    /// The local `u` the pair writes.
    user: LocalId,
    /// Whether the pair ends in a whole-local store (`store u = move t`)
    /// rather than an initialization (`u = move t`).
    store: bool,
}

/// The next elidable pair of the block at or after `index`. `None` when the
/// block has no more pairs.
fn next_pair(
    body: Body<'_>,
    facts: &BodyFacts<'_>,
    block_index: usize,
    mut index: usize,
) -> Option<ElidablePair> {
    let len = body.blocks.get(block_index)?.statements.len();
    while index.saturating_add(1) < len {
        if let Some((user, store)) = elidable_pair(body, facts, block_index, index) {
            return Some(ElidablePair {
                at: index,
                user,
                store,
            });
        }
        index = index.saturating_add(1);
    }
    None
}

/// The user local `u` when statements `index` and `index + 1` of the block
/// are an elidable `t = rv; u = move t` pair, and whether the second is a
/// whole-local store (`store u = move t`).
fn elidable_pair(
    body: Body<'_>,
    facts: &BodyFacts<'_>,
    block_index: usize,
    index: usize,
) -> Option<(LocalId, bool)> {
    let statements = &body.blocks.get(block_index)?.statements;
    let Statement::Assign {
        dest: temp_dest,
        value,
    } = statements.get(index)?
    else {
        return None;
    };
    let second = statements.get(index.saturating_add(1))?;
    let (user_dest, moved, store) = if let Statement::Assign {
        dest,
        value: Rvalue::Use(moved @ (Operand::Copy(_) | Operand::Move(_))),
    } = second
    {
        (*dest, moved, false)
    } else if let Statement::AssignPlace {
        place: Place::Local(dest),
        value: Rvalue::Use(moved @ (Operand::Copy(_) | Operand::Move(_))),
    } = second
    {
        (*dest, moved, true)
    } else {
        return None;
    };
    let (temp, user) = (*temp_dest, user_dest);
    let moves_temp = moved.local() == Some(temp);
    if !moves_temp || temp == user || facts.captures.contains(&user) {
        return None;
    }
    let temp_decl = body.local_decl(temp)?;
    let user_decl = body.local_decl(user)?;
    let reads_user = {
        let mut reads = false;
        value.reads(|operand| reads |= operand.reads_local(user));
        reads
    };
    let is_function = |ty| matches!(facts.types.get(ty), Some(Type::Function(_)));
    // A compiler-temporary `u` may be the JOIN of several branches (one
    // assignment per arm of a conditional); writing it one statement early in
    // this arm changes no other read either, and it has no `let` binding of
    // its own to keep single.
    let user_is_temp = matches!(user_decl.kind, crate::LocalKind::Temp);
    (facts.single_use.contains(&temp)
        && (store || facts.initializers.get(&user) == Some(&1) || user_is_temp)
        && (store || !reads_user)
        && temp_decl.ty == user_decl.ty
        && !is_function(temp_decl.ty))
    .then_some((user, store))
}

/// What the guards ask of a whole body, computed in one walk.
struct BodyFacts<'a> {
    /// Locals that never take a pair's user role.
    captures: &'a HashSet<LocalId>,
    /// The crate's types.
    types: &'a smelt_hir::TypeInterner,
    /// Temporaries assigned once and read once.
    single_use: HashSet<LocalId>,
    /// Per local, how many definitions are not source reassignments: every
    /// definition minus whole-local `AssignPlace`s.
    initializers: HashMap<LocalId, usize>,
    /// Per local, every definition, by statement or terminator.
    assigned: HashMap<LocalId, usize>,
    /// Per local, how many times it is read.
    reads: HashMap<LocalId, usize>,
    /// Locals a closure of this body captures. A join never writes one: a
    /// binding initialized once per path is captured by value, one written
    /// in two places becomes a shared cell, and a closure made in each loop
    /// iteration would then see the last iteration's value
    /// (`for (const v of t) fns.push(() => v)`).
    closure_captured: HashSet<LocalId>,
}

impl<'a> BodyFacts<'a> {
    /// The facts of `body`.
    fn of(
        body: Body<'_>,
        captures: &'a HashSet<LocalId>,
        types: &'a smelt_hir::TypeInterner,
    ) -> Self {
        let assigned = body.assignment_counts();
        let mut initializers = assigned.clone();
        for statement in body.blocks.iter().flat_map(|block| &block.statements) {
            if let Statement::AssignPlace {
                place: Place::Local(target),
                ..
            } = statement
                && let Some(count) = initializers.get_mut(target)
            {
                *count = count.saturating_sub(1);
            }
        }
        Self {
            captures,
            types,
            single_use: body.single_use_temps(),
            initializers,
            assigned,
            reads: body.read_counts(),
            closure_captured: body
                .blocks
                .iter()
                .flat_map(|block| &block.statements)
                .filter_map(|statement| {
                    if let Statement::Assign {
                        value:
                            Rvalue::Closure {
                                captures: captured, ..
                            },
                        ..
                    } = statement
                    {
                        Some(captured)
                    } else {
                        None
                    }
                })
                .flatten()
                .filter_map(Operand::local)
                .collect(),
        }
    }
}

#[cfg(test)]
#[expect(
    clippy::indexing_slicing,
    clippy::panic,
    clippy::as_conversions,
    reason = "fixed-shape hand-built MIR fixture: every index and local id is known to exist"
)]
mod tests {
    //! Unit tests for [`LetTempElision`]: the happy path rewrites, and each
    //! guard from the module docs declines on its own.
    //!
    //! Each test builds one function by hand:
    //!
    //! ```text
    //! %0: param a
    //! %1: temp t
    //! %2: user u
    //! bb0: %1 = copy %0 + copy %0; %2 = move %1; return copy %2
    //! ```
    //!
    //! and breaks exactly one guard.

    use smelt_hir::{
        BinOp, BodyId, FileId, FunctionType, Span, Symbol, Type, TypeId, TypeInterner,
    };

    use super::LetTempElision;
    use crate::opt::Pass;
    use crate::{
        FuncId, HirOrigin, LocalDecl, LocalId, LocalKind, Mir, MirFunction, Operand, Place, Rvalue,
        Statement, Terminator,
    };

    const PARAM: LocalId = LocalId(0);
    const TEMP: LocalId = LocalId(1);
    const USER: LocalId = LocalId(2);

    /// A zero-width span; spans play no part in the pass.
    fn span() -> Span {
        Span::new(FileId(0), 0, 0)
    }

    /// `copy %n`.
    fn copy(local: LocalId) -> Operand {
        Operand::Copy(Place::Local(local))
    }

    /// The fixture: one function whose locals have types `tys` (param, temp,
    /// user) and whose entry block runs `statements` then returns `copy %2`.
    fn mir(types: TypeInterner, tys: [TypeId; 3], statements: Vec<Statement>) -> Mir {
        let mut function = MirFunction::new(
            FuncId(0),
            Symbol(0),
            HirOrigin::Body(BodyId(0)),
            tys[2],
            span(),
        );
        let kinds = [
            LocalKind::Param { symbol: None },
            LocalKind::Temp,
            LocalKind::UserBinding(Symbol(1)),
        ];
        for (ty, kind) in tys.into_iter().zip(kinds) {
            function.push_local(LocalDecl {
                ty,
                kind,
                span: span(),
                init: crate::LocalInit::Definite,
            });
        }
        function.params = vec![PARAM];
        let entry = &mut function.blocks[0];
        entry.statements = statements;
        entry.terminator = Some(Terminator::Return(copy(USER)));
        Mir {
            container_classes: Vec::new(),
            has_module_states: false,
            functions: vec![function],
            classes: Vec::new(),
            interfaces: Vec::new(),
            closures: Vec::new(),
            globals: Vec::new(),
            file_paths: std::collections::HashMap::new(),
            types,
            symbols: smelt_hir::SymbolInterner::default(),
            names: smelt_hir::OriginalNameTable::default(),
            accessor_fields: Vec::default(),
            stored_getters: crate::GetterNames::default(),
            declared_getters: crate::GetterNames::default(),
            accessor_names: crate::GetterNames::default(),
            keyed_record_reads: Vec::default(),
            objects_convert_themselves: false,
            presence_fields: Vec::default(),
            json_extras_records: Vec::default(),
            inherited_member_types: Vec::new(),
            constructible_function_items: std::collections::BTreeSet::new(),
            declared_item_values: std::collections::BTreeMap::new(),
            private_functions: std::collections::BTreeSet::new(),
            python_methods: std::collections::BTreeMap::new(),
            test_plans: Vec::new(),
            argument_lists_settled: false,
            function_instances: Vec::new(),
            index: crate::index::MirIndex::default(),
        }
    }

    /// `%1 = copy %0 + copy %0`.
    fn define_temp() -> Statement {
        Statement::Assign {
            dest: TEMP,
            value: Rvalue::Binary {
                op: BinOp::Add,
                lhs: copy(PARAM),
                rhs: copy(PARAM),
            },
        }
    }

    /// `%2 = move %1`.
    fn move_into_user() -> Statement {
        Statement::Assign {
            dest: USER,
            value: Rvalue::Use(Operand::Move(Place::Local(TEMP))),
        }
    }

    /// Interner plus a `Float` type.
    fn floats() -> (TypeInterner, TypeId) {
        let mut types = TypeInterner::default();
        let float = types.intern(Type::Float);
        (types, float)
    }

    /// The fixture with every guard satisfied, before `edit` breaks one.
    fn run(edit: impl FnOnce(&mut Mir)) -> (bool, Mir) {
        let (types, float) = floats();
        let mut mir = mir(types, [float; 3], vec![define_temp(), move_into_user()]);
        edit(&mut mir);
        let changed = LetTempElision.run(&mut mir);
        (changed, mir)
    }

    /// Asserts the pass left the function's statements as they were.
    fn assert_declined(edit: impl FnOnce(&mut Mir)) {
        let (types, float) = floats();
        let mut expected = mir(types, [float; 3], vec![define_temp(), move_into_user()]);
        let (changed, mir) = run(|mir| {
            edit(mir);
            expected = mir.clone();
        });
        assert!(!changed, "{:?}", mir.functions[0].blocks[0].statements);
        assert_eq!(
            format!("{:?}", mir.functions[0].blocks),
            format!("{:?}", expected.functions[0].blocks)
        );
    }

    /// Every guard holds: the temp's definition writes the user local and the
    /// move disappears. Same value (`a + a`), same local, same type.
    #[test]
    fn happy_path_writes_user_local_directly() {
        let (changed, mir) = run(|_| {});
        assert!(changed);
        let function = &mir.functions[0];
        let statements = &function.blocks[0].statements;
        assert_eq!(statements.len(), 1, "{statements:?}");
        let Statement::Assign { dest, value } = &statements[0] else {
            panic!("{statements:?}");
        };
        assert_eq!(*dest, USER);
        assert!(
            matches!(value, Rvalue::Binary { op: BinOp::Add, .. }),
            "{value:?}"
        );
        // The user binding keeps its declared type.
        assert_eq!(
            function.locals[USER.0 as usize].ty,
            function.locals[TEMP.0 as usize].ty
        );
        // A fixpoint run finds nothing more to do.
        let mut again = mir;
        assert!(!LetTempElision.run(&mut again));
    }

    /// `t` must be a compiler temporary, not a named binding.
    #[test]
    fn declines_when_source_is_not_temp() {
        assert_declined(|mir| mir.functions[0].locals[1].kind = LocalKind::UserBinding(Symbol(2)));
    }

    /// `t` defined twice: the second definition would lose its destination.
    #[test]
    fn declines_when_temp_defined_twice() {
        assert_declined(|mir| {
            mir.functions[0].blocks[0]
                .statements
                .insert(0, define_temp());
        });
    }

    /// `t` read again after the move: that read would see no value.
    #[test]
    fn declines_when_temp_read_twice() {
        assert_declined(|mir| {
            mir.functions[0].blocks[0].terminator = Some(Terminator::Return(copy(TEMP)));
        });
    }

    /// `u` assigned elsewhere: writing it a statement early is not single-assignment.
    #[test]
    fn declines_when_user_defined_twice() {
        assert_declined(|mir| {
            mir.functions[0].blocks[0].statements.insert(
                0,
                Statement::Assign {
                    dest: USER,
                    value: Rvalue::Use(copy(PARAM)),
                },
            );
        });
    }

    /// `rv` reads `u`: it must keep reading the binding's prior state.
    #[test]
    fn declines_when_initializer_reads_user() {
        assert_declined(|mir| {
            mir.functions[0].blocks[0].statements[0] = Statement::Assign {
                dest: TEMP,
                value: Rvalue::Binary {
                    op: BinOp::Add,
                    lhs: copy(PARAM),
                    rhs: copy(USER),
                },
            };
        });
    }

    /// `t = rv; store u = move t`, where `rv` reads `u`: a store's destination
    /// already exists and `rv` runs before the write, so the pair becomes one
    /// store of `rv`.
    #[test]
    fn elides_a_self_reading_store() {
        let (changed, mir) = run(|mir| {
            let statements = &mut mir.functions[0].blocks[0].statements;
            statements.insert(
                0,
                Statement::Assign {
                    dest: USER,
                    value: Rvalue::Use(copy(PARAM)),
                },
            );
            statements[1] = Statement::Assign {
                dest: TEMP,
                value: Rvalue::Binary {
                    op: BinOp::Add,
                    lhs: copy(PARAM),
                    rhs: copy(USER),
                },
            };
            statements[2] = Statement::AssignPlace {
                place: Place::Local(USER),
                value: Rvalue::Use(Operand::Move(Place::Local(TEMP))),
            };
        });
        assert!(
            changed,
            "a store of a temporary takes the temporary's rvalue"
        );
        let statements = &mir.functions[0].blocks[0].statements;
        assert_eq!(statements.len(), 2, "the temporary and its move are gone");
        assert!(matches!(
            &statements[1],
            Statement::AssignPlace { place: Place::Local(dest), value: Rvalue::Binary { rhs, .. } }
                if *dest == USER && rhs.reads_local(USER)
        ));
    }

    /// Different types: the move implied a conversion.
    #[test]
    fn declines_when_types_differ() {
        assert_declined(|mir| {
            let int = mir.types.intern(Type::Int);
            mir.functions[0].locals[1].ty = int;
        });
    }

    /// Function-typed locals keep their callable ABI decisions.
    #[test]
    fn declines_when_function_typed() {
        assert_declined(|mir| {
            let float = mir.functions[0].locals[0].ty;
            let callable = mir.types.intern(Type::Function(FunctionType {
                params: Vec::new(),
                rest: None,
                required_params: None,
                mutable_params: Vec::new(),
                return_ty: float,
                is_async: false,
                may_throw: false,
            }));
            mir.functions[0].locals[1].ty = callable;
            mir.functions[0].locals[2].ty = callable;
        });
    }

    /// The pair must be adjacent: a statement between them may observe `u`.
    #[test]
    fn declines_when_not_adjacent() {
        assert_declined(|mir| {
            mir.functions[0].blocks[0].statements.insert(
                1,
                Statement::AssignPlace {
                    place: Place::Local(PARAM),
                    value: Rvalue::Use(Operand::Const(crate::Constant::Float(1.0))),
                },
            );
        });
    }

    /// The fixture's body moved into a closure, with `%2` a capture when
    /// `user_is_capture` holds.
    fn closure_fixture(user_is_capture: bool) -> Mir {
        let (types, float) = floats();
        let mut mir = mir(types, [float; 3], vec![define_temp(), move_into_user()]);
        let function = mir.functions.remove(0);
        let captures = user_is_capture.then_some(crate::MirClosureCapture {
            source_local: PARAM,
            target_local: Some(USER),
            symbol: Symbol(1),
            ty: float,
            mode: smelt_hir::CaptureMode::ByRef,
        });
        mir.closures.push(crate::MirClosure {
            id: crate::ClosureId(0),
            params: vec![PARAM],
            rest: None,
            required_params: None,
            locals: function.locals,
            captures: captures.into_iter().collect(),
            return_ty: float,
            blocks: function.blocks,
            entry: function.entry,
            escapes: false,
            can_throw: false,
            is_generator: false,
            is_async: false,
            length: None,
            kind: crate::FunctionKind::Plain,
            function_item_key: None,
            name: None,
            this_binding: smelt_hir::ClosureThis::Own,
            language: smelt_hir::Language::TypeScript,
        });
        mir
    }

    /// A closure body is a body: its let temporaries go too.
    #[test]
    fn elides_in_a_closure_body() {
        let mut mir = closure_fixture(false);
        assert!(LetTempElision.run(&mut mir));
        assert_eq!(mir.closures[0].blocks[0].statements.len(), 1);
    }

    /// `x = y + 1` in a closure stores into the cell of capture `x`.
    #[test]
    fn declines_when_user_is_a_capture() {
        assert!(!LetTempElision.run(&mut closure_fixture(true)));
    }

    /// The move must read `t`, not some other local.
    #[test]
    fn declines_when_move_reads_another_local() {
        assert_declined(|mir| {
            mir.functions[0].blocks[0].statements[1] = Statement::Assign {
                dest: USER,
                value: Rvalue::Use(copy(PARAM)),
            };
            mir.functions[0].blocks[0].terminator = Some(Terminator::Return(copy(TEMP)));
        });
    }

    /// The branch-join fixture: `%1` is a conditional's join temporary.
    ///
    /// ```text
    /// bb0: switch copy %0 -> bb1, bb2
    /// bb1: %1 = copy %0; goto bb3
    /// bb2: %1 = copy %0 + copy %0; goto bb3
    /// bb3: %2 = move %1; return copy %2
    /// ```
    fn join_fixture(edit: impl FnOnce(&mut Mir)) -> (bool, Mir) {
        let (types, float) = floats();
        let mut mir = mir(types, [float; 3], Vec::new());
        let function = &mut mir.functions[0];
        let arms = [function.push_block(span()), function.push_block(span())];
        let join = function.push_block(span());
        function.blocks[0].terminator = Some(Terminator::Switch {
            cond: copy(PARAM),
            then_block: arms[0],
            else_block: arms[1],
        });
        let values = [
            Rvalue::Use(copy(PARAM)),
            Rvalue::Binary {
                op: BinOp::Add,
                lhs: copy(PARAM),
                rhs: copy(PARAM),
            },
        ];
        for (arm, value) in arms.into_iter().zip(values) {
            let block = &mut function.blocks[arm.0 as usize];
            block
                .statements
                .push(Statement::Assign { dest: TEMP, value });
            block.terminator = Some(Terminator::Goto(join));
        }
        let join_block = &mut function.blocks[join.0 as usize];
        join_block.statements.push(move_into_user());
        join_block.terminator = Some(Terminator::Return(copy(USER)));
        edit(&mut mir);
        let changed = LetTempElision.run(&mut mir);
        (changed, mir)
    }

    /// Every guard holds: each arm writes the user local and the join's move
    /// disappears. Each arm's value reaches the same local, at the same type.
    #[test]
    fn join_temporary_writes_user_local_in_each_arm() {
        let (changed, mir) = join_fixture(|_| {});
        assert!(changed);
        let blocks = &mir.functions[0].blocks;
        for arm in [1, 2] {
            let [Statement::Assign { dest, .. }] = blocks[arm].statements.as_slice() else {
                panic!("{:?}", blocks[arm].statements);
            };
            assert_eq!(*dest, USER);
        }
        assert!(
            blocks[3].statements.is_empty(),
            "{:?}",
            blocks[3].statements
        );
        let mut again = mir;
        assert!(!LetTempElision.run(&mut again));
    }

    /// A statement after an arm's definition runs between it and the move.
    #[test]
    fn join_declines_when_an_arm_continues_after_the_definition() {
        let (changed, _) = join_fixture(|mir| {
            mir.functions[0].blocks[1]
                .statements
                .push(Statement::Assign {
                    dest: USER,
                    value: Rvalue::Use(copy(PARAM)),
                });
        });
        assert!(!changed);
    }

    /// An arm value that reads the user local must keep reading its prior state.
    #[test]
    fn join_declines_when_an_arm_reads_the_user_local() {
        let (changed, _) = join_fixture(|mir| {
            mir.functions[0].blocks[2].statements[0] = Statement::Assign {
                dest: TEMP,
                value: Rvalue::Use(copy(USER)),
            };
        });
        assert!(!changed);
    }

    /// The move must open the join block.
    #[test]
    fn join_declines_when_the_move_is_not_first() {
        let (changed, _) = join_fixture(|mir| {
            mir.functions[0].blocks[3].statements.insert(
                0,
                Statement::Assign {
                    dest: PARAM,
                    value: Rvalue::Use(copy(PARAM)),
                },
            );
        });
        assert!(!changed);
    }

    /// An arm reaching the join through anything but a plain `goto` (here it
    /// returns) is not an arm of this join.
    #[test]
    fn join_declines_when_an_arm_does_not_jump_to_the_join() {
        let (changed, _) = join_fixture(|mir| {
            mir.functions[0].blocks[2].terminator = Some(Terminator::Return(copy(TEMP)));
        });
        assert!(!changed);
    }

    /// A closure capturing the user local snapshots it per initialization; two
    /// initializers would make the capture a shared cell.
    #[test]
    fn join_declines_when_a_closure_captures_the_user_local() {
        let (changed, _) = join_fixture(|mir| {
            mir.functions[0].blocks[3]
                .statements
                .push(Statement::Assign {
                    dest: PARAM,
                    value: Rvalue::Closure {
                        id: crate::ClosureId(0),
                        captures: vec![copy(USER)],
                    },
                });
        });
        assert!(!changed);
    }
}
