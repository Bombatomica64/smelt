//! Which second tests go, on lowered TypeScript. The behaviour of the same shapes
//! against Node is pinned by the `tests_answered_before` parity fixture in
//! `smelt-transpiler`.

use super::RepeatedTest;
use crate::opt::Pass;
use crate::testing::{dump_of_f, fail, optimized};
use crate::{BasicBlock, BlockId, Terminator};

/// Asserts that the function `f` of `source` has `expected` branches.
#[track_caller]
fn assert_branches(source: &str, expected: usize) {
    let mir = optimized(source);
    let mut functions = mir.functions.iter();
    let function = functions
        .find(|function| mir.symbols.get(function.name) == Some("f"))
        .unwrap_or_else(|| fail("no function `f`".to_owned()));
    let blocks = function.blocks.iter();
    let branches = blocks.filter(|it| matches!(it.terminator, Some(Terminator::Switch { .. })));
    assert_eq!(branches.count(), expected, "{source}\n{}", dump_of_f(&mir));
}

/// Each arm of the first test goes on to its own arm of the second, and of a third.
#[test]
fn a_flag_is_asked_once() {
    for (body, expected) in [
        ("let n = on ? 1 : 2; n += on ? 10 : 20; return n;", 1),
        (
            "let n = 0; if (on) n = m; else n = 2; if (on) n *= 2; else n *= 3; if (on) n -= 1; else n -= 2; return n;",
            1,
        ),
        (
            "const big = m > 3; let n = big ? 1 : 2; n += big ? 10 : 20; return n;",
            1,
        ),
        (
            "let n = 0; for (let i = 0; i < m; i++) { const odd = i % 2 === 1; if (odd) n += 1; else n += 2; if (odd) n += 10; else n += 20; } return n;",
            2,
        ),
    ] {
        assert_branches(
            &format!("export function f(on: boolean, m: number): number {{ {body} }}\n"),
            expected,
        );
    }
}

/// A flag that may have changed, a way in that knows no answer, and a test behind
/// something else that both ways do.
#[test]
fn a_test_with_an_open_answer_stays() {
    for (body, expected) in [
        (
            "let big = m > 3; let n = big ? 1 : 2; if (m === 5) big = !big; n += big ? 10 : 20; return n;",
            3,
        ),
        (
            "let n = 0; if (m > 3) n = on ? 1 : 2; n += on ? 10 : 20; return n;",
            3,
        ),
        (
            "const seen: number[] = []; let n = on ? 1 : 2; seen.push(m); n += on ? 10 : 20; return n + seen.length;",
            2,
        ),
        (
            "let big = m > 3; const flip = () => { big = !big; }; let n = big ? 1 : 2; flip(); n += big ? 10 : 20; return n;",
            2,
        ),
    ] {
        assert_branches(
            &format!("export function f(on: boolean, m: number): number {{ {body} }}\n"),
            expected,
        );
    }
}

/// A test whose two answers lead to one block says nothing of the answer there.
#[test]
fn a_test_with_one_way_on_knows_nothing() {
    let mut mir = optimized("export function f(on: boolean): number { return on ? 1 : 2; }\n");
    let names = &mir.symbols;
    let mut functions = mir.functions.iter_mut();
    let function = functions
        .find(|function| names.get(function.name) == Some("f"))
        .unwrap_or_else(|| fail("no function `f`".to_owned()));
    let count = u32::try_from(function.blocks.len()).unwrap_or_else(|it| fail(it.to_string()));
    let (between, second) = (BlockId(count), BlockId(count + 1));
    let first = function
        .blocks
        .first_mut()
        .unwrap_or_else(|| fail("no block".to_owned()));
    let mut test = first.terminator.clone();
    let span = first.span;
    let block = |id, terminator| BasicBlock {
        id,
        statements: Vec::new(),
        terminator,
        method_walk: false,
        span,
    };
    let after = [
        block(between, Some(Terminator::Goto(second))),
        block(second, test.clone()),
    ];
    if let Some(Terminator::Switch {
        then_block,
        else_block,
        ..
    }) = &mut test
    {
        (*then_block, *else_block) = (between, between);
    }
    first.terminator = test;
    function.blocks.extend(after);
    let before = dump_of_f(&mir);
    assert_eq!(before.matches("switch").count(), 2, "{before}");
    assert!(!RepeatedTest.run(&mut mir), "{}", dump_of_f(&mir));
}
