//! Which branches go and which stay, on lowered TypeScript. The behaviour of
//! the same shapes against Node is pinned by the `decided_branches` parity
//! fixture in `smelt-transpiler`.

use smelt_hir::{FileId, Span, Type, TypeInterner};

use super::super::testing::{fail, optimized};
use super::Tests;
use crate::{
    BlockId, Body, LocalDecl, LocalId, LocalInit, LocalKind, MirBody, Operand, Place, Terminator,
    format_compact,
};

/// How many branches `body` has.
fn branches(body: MirBody<'_>) -> usize {
    body.blocks
        .iter()
        .filter(|block| matches!(block.terminator, Some(Terminator::Switch { .. })))
        .count()
}

/// Asserts that the function `f` of `source` has `expected` branches.
#[track_caller]
fn assert_branches(source: &str, expected: usize) {
    let mir = optimized(source);
    let function = mir
        .functions
        .iter()
        .find(|function| mir.symbols.get(function.name) == Some("f"))
        .unwrap_or_else(|| fail("no function `f`".to_owned()));
    assert_eq!(
        branches(function.as_mir_body()),
        expected,
        "{source}\n{}",
        format_compact(&mir)
    );
}

/// A guard on a type the parameter has is settled when it is lowered, so the
/// error it would raise does not make the function fallible.
#[test]
fn a_literal_test_goes_with_the_throw_only_it_reaches() {
    let source = "export function f(g: () => number): number { if (typeof g !== \"function\") { throw new TypeError(\"g\"); } return 1; }\n";
    assert_branches(source, 0);
    let mir = optimized(source);
    assert!(
        mir.functions.iter().all(|function| !function.can_throw),
        "{}",
        format_compact(&mir)
    );
}

/// An object is never falsy; a string, a number and an optional can be.
#[test]
fn only_an_object_is_always_truthy() {
    for (ty, expected) in [
        ("string[]", 0),
        ("Map<string, number>", 0),
        ("() => void", 0),
        ("string", 1),
        ("number", 1),
        ("boolean", 1),
        ("unknown", 1),
        ("string[] | undefined", 1),
        ("string[] | null", 1),
    ] {
        assert_branches(
            &format!(
                "export function f(x: {ty}): number {{ if (!x) {{ return 0; }} return 1; }}\n"
            ),
            expected,
        );
    }
}

/// A length is never absent. A `number` can be the hole a read past the end
/// gives, and a value assigned on two paths is present only if both are.
#[test]
fn only_a_length_is_known_present() {
    for (test, expected) in [
        ("xs.length == null", 0),
        ("xs.length === undefined", 0),
        ("n == null", 1),
        ("n === undefined", 1),
        ("n !== n", 1),
        ("xs[9] === undefined", 1),
        ("ys?.length === undefined", 2),
        ("(!ys ? undefined : ys.length) === undefined", 2),
    ] {
        assert_branches(
            &format!(
                "export function f(xs: number[], n: number, ys?: number[]): number {{ if ({test}) {{ return 0; }} return 1; }}\n"
            ),
            expected,
        );
    }
}

/// The exit test of an infinite loop is all that says where the loop ends; a
/// loop that never repeats has none.
#[test]
fn an_infinite_loop_keeps_its_exit_test() {
    let forever = "export function f(g: () => boolean): number { while (true) { if (g()) { break; } } return 1; }\n";
    assert_branches(forever, 2);
    let nested = "export function f(g: () => boolean): number { while (true) { while (true) { if (g()) { break; } } if (g()) { break; } } return 1; }\n";
    assert_branches(nested, 4);
    let left_at_once =
        "export function f(g: () => void): number { while (true) { g(); break; } return 1; }\n";
    assert_branches(left_at_once, 0);
    let never = "export function f(g: () => void): number { while (false) { g(); } return 1; }\n";
    assert_branches(never, 0);
    let once =
        "export function f(g: () => void): number { do { g(); } while (false); return 1; }\n";
    assert_branches(once, 0);
}

/// A literal inside a loop is an ordinary branch, whichever arm leaves.
#[test]
fn a_literal_in_a_loop_body_goes() {
    let source = "export function f(g: () => boolean): number { while (g()) { if (false) { break; } if (true) { g(); } } return 1; }\n";
    assert_branches(source, 1);
}

/// A call in a settled test still runs.
#[test]
fn a_call_in_a_settled_test_stays() {
    let source =
        "export function f(g: () => string[]): number { if (!g()) { return 0; } return 1; }\n";
    assert_branches(source, 0);
    let dump = format_compact(&optimized(source));
    assert!(dump.contains("closure_call"), "{dump}");
}

/// So does the read a getter answers.
#[test]
fn a_getter_in_a_settled_test_stays() {
    let source = "class Box { reads = 0; get items(): string[] { this.reads++; return []; } }\nexport function f(box: Box): number { if (box.items.length == null) { return 0; } return 1; }\n";
    assert_branches(source, 0);
    let dump = format_compact(&optimized(source));
    let read = dump.split("fn __smelt_get").next();
    assert!(
        read.is_some_and(|body| body.contains("copy %0.field")),
        "{dump}"
    );
}

/// Settling the outer tests of a short circuit leaves a chain of joins, one of
/// which starts with the statement the arm of the next ends with; the
/// let-temporary pass takes them one at a time and loses no assignment.
#[test]
fn a_settled_short_circuit_keeps_its_value() {
    let source = "export function f(n: number, end?: number): boolean { const ok = typeof n === \"number\" && typeof n === \"number\" && (typeof end === \"undefined\" || end > n); if (!ok) { return false; } return true; }\n";
    assert_branches(source, 2);
}

/// A test whose arms do nothing any more is not asked; one that still writes or
/// calls in an arm is.
#[test]
fn a_test_with_two_empty_arms_goes() {
    let source = |body: &str| {
        format!(
            "export function f(c: boolean, r: any, g: () => void): number {{ {body} return 1; }}\n"
        )
    };
    for body in [
        "let n = 0; if (c) { n = 1; } else { n = 2; }",
        "const n = c ? 1 : 2;",
        "if (r) {}",
        "if (c) { if (r) {} } else {}",
    ] {
        assert_branches(&source(body), 0);
    }
    assert_branches(&source("if (c) { g(); }"), 1);
    assert_branches(&source("if (c) { return 2; }"), 1);
    assert_branches(&source("while (c) {}"), 1);
}

/// A test whose arms do the same goes only when asking does nothing. Python asks
/// a value for its `__bool__` or `__len__`, unless it is a `bool`, and a name
/// that may have no value yet raises when it is read.
#[test]
fn a_question_that_can_raise_stays() {
    let mut types = TypeInterner::default();
    let types_asked = [types.intern(Type::Bool), types.intern(Type::Int)];
    let locals: Vec<LocalDecl> = [LocalInit::Definite, LocalInit::MaybeUnbound]
        .into_iter()
        .flat_map(|init| {
            types_asked.map(|ty| LocalDecl {
                ty,
                kind: LocalKind::Temp,
                span: Span::new(FileId(0), 0, 0),
                init,
            })
        })
        .collect();
    let body = Body {
        locals: &locals,
        blocks: &[],
    };
    let tests = Tests::of(body, &types);
    let goes = |javascript: bool| {
        [0, 1, 2, 3].map(|local| {
            let asked = Operand::Copy(Place::Local(LocalId(local)));
            tests.is_pointless(&asked, [BlockId(0), BlockId(0)], javascript)
        })
    };
    assert_eq!(goes(true), [true, true, false, false], "JavaScript");
    assert_eq!(goes(false), [true, false, false, false], "Python");
}
