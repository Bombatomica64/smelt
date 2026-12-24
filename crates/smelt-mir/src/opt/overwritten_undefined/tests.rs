//! Unit tests for [`OverwrittenUndefined`](super::OverwrittenUndefined): the
//! removal, then each guard from the module docs declining on its own.

use std::collections::HashSet;

use smelt_hir::{FileId, Span, Symbol, Type, TypeInterner};

use super::run_body;
use crate::{
    BasicBlock, BlockId, ClosureId, Constant, LocalDecl, LocalId, LocalInit, LocalKind, Operand,
    Place, Rvalue, Statement, Terminator,
};

const X: LocalId = LocalId(0);
const CONDITION: LocalId = LocalId(1);
const CLOSURE: LocalId = LocalId(2);

/// Three `Float` locals, `x` initialized as `declared` says.
fn locals(declared: LocalInit) -> Vec<LocalDecl> {
    let mut types = TypeInterner::default();
    let ty = types.intern(Type::Float);
    [declared, LocalInit::Definite, LocalInit::Definite]
        .into_iter()
        .map(|init| LocalDecl {
            ty,
            kind: LocalKind::UserBinding(Symbol(0)),
            span: Span::new(FileId(0), 0, 0),
            init,
        })
        .collect()
}

/// `x = value`.
fn store(value: Constant) -> Statement {
    Statement::Assign {
        dest: X,
        value: Rvalue::Use(Operand::Const(value)),
    }
}

/// `closure = || .. x ..`.
fn capture() -> Statement {
    Statement::Assign {
        dest: CLOSURE,
        value: Rvalue::Closure {
            id: ClosureId(0),
            captures: vec![read()],
        },
    }
}

/// `copy x`.
fn read() -> Operand {
    Operand::Copy(Place::Local(X))
}

/// What a test block runs, and how it ends.
type BlockText = (Vec<Statement>, Terminator);

/// The body whose block `n` holds the `n`th statements and terminator.
fn body(blocks: Vec<BlockText>) -> Vec<BasicBlock> {
    (0_u32..)
        .zip(blocks)
        .map(|(id, (statements, terminator))| BasicBlock {
            id: BlockId(id),
            statements,
            terminator: Some(terminator),
            method_walk: false,
            span: Span::new(FileId(0), 0, 0),
        })
        .collect()
}

/// `switch condition ? then : else_`.
fn branch(then_block: u32, else_block: u32) -> Terminator {
    Terminator::Switch {
        cond: Operand::Copy(Place::Local(CONDITION)),
        then_block: BlockId(then_block),
        else_block: BlockId(else_block),
    }
}

/// Runs the pass on `blocks`; answers how many `x = undefined` it left.
fn remaining(init: LocalInit, captured: &[LocalId], mut blocks: Vec<BasicBlock>) -> usize {
    let count = |of: &[BasicBlock]| {
        of.iter()
            .flat_map(|block| &block.statements)
            .filter(|statement| super::undefined_store(statement).is_some())
            .count()
    };
    let before = count(&blocks);
    let shared: HashSet<LocalId> = captured.iter().copied().collect();
    let changed = run_body(&locals(init), &mut blocks, &shared);
    let after = count(&blocks);
    assert_eq!(changed, after != before, "the pass reports what it did");
    after
}

/// `let x; if (c) { x = 1 } else { <else_> } return x`.
fn declared_then_branch(else_: Vec<Statement>) -> Vec<BasicBlock> {
    body(vec![
        (vec![store(Constant::Undefined)], branch(1, 2)),
        (
            vec![store(Constant::Float(1.0))],
            Terminator::Goto(BlockId(3)),
        ),
        (else_, Terminator::Goto(BlockId(3))),
        (Vec::new(), Terminator::Return(read())),
    ])
}

#[test]
fn a_store_every_path_overwrites_is_removed() {
    let blocks = declared_then_branch(vec![store(Constant::Float(2.0))]);
    assert_eq!(remaining(LocalInit::Definite, &[], blocks), 0);
}

#[test]
fn a_store_one_path_reads_is_kept() {
    let blocks = declared_then_branch(Vec::new());
    assert_eq!(remaining(LocalInit::Definite, &[], blocks), 1);
}

#[test]
fn the_store_that_ends_a_dead_zone_is_kept() {
    let blocks = declared_then_branch(vec![store(Constant::Float(2.0))]);
    assert_eq!(remaining(LocalInit::MaybeUnbound, &[], blocks), 1);
}

#[test]
fn a_store_to_a_closures_own_capture_is_kept() {
    let blocks = declared_then_branch(vec![store(Constant::Float(2.0))]);
    assert_eq!(remaining(LocalInit::Definite, &[X], blocks), 1);
}

#[test]
fn a_store_a_closure_built_earlier_can_see_is_kept() {
    let blocks = body(vec![(
        vec![
            capture(),
            store(Constant::Undefined),
            store(Constant::Float(1.0)),
        ],
        Terminator::Return(read()),
    )]);
    assert_eq!(remaining(LocalInit::Definite, &[], blocks), 1);
}

#[test]
fn a_store_a_closure_of_an_earlier_iteration_can_see_is_kept() {
    let blocks = body(vec![
        (
            vec![
                store(Constant::Undefined),
                store(Constant::Float(1.0)),
                capture(),
            ],
            branch(0, 1),
        ),
        (Vec::new(), Terminator::Return(read())),
    ]);
    assert_eq!(remaining(LocalInit::Definite, &[], blocks), 1);
}

#[test]
fn a_store_overwritten_before_the_closure_is_built_is_removed() {
    let blocks = body(vec![(
        vec![
            store(Constant::Undefined),
            store(Constant::Float(1.0)),
            capture(),
        ],
        Terminator::Return(read()),
    )]);
    assert_eq!(remaining(LocalInit::Definite, &[], blocks), 0);
}

#[test]
fn the_assignments_left_define_the_local() {
    let assign = |value| Statement::AssignPlace {
        place: Place::Local(X),
        value: Rvalue::Use(Operand::Const(Constant::Float(value))),
    };
    let mut blocks = declared_then_branch(vec![assign(2.0_f64)]);
    if let Some(then_block) = blocks.get_mut(1) {
        then_block.statements = vec![assign(1.0_f64)];
    }
    assert!(run_body(
        &locals(LocalInit::Definite),
        &mut blocks,
        &HashSet::new()
    ));
    for arm in blocks.iter().skip(1).take(2) {
        assert!(
            matches!(
                arm.statements.as_slice(),
                [Statement::Assign { dest: X, .. }]
            ),
            "{:?}",
            arm.statements
        );
    }
}
