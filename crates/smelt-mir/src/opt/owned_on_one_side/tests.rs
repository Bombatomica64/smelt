//! Which elements get a second name, on lowered TypeScript. The behaviour of the
//! same shapes against Node is pinned by the `element_owned_on_one_side` parity
//! fixture in `smelt-transpiler`.

use crate::testing::{dump_of_f, fail, optimized};
use crate::{LocalId, Place, Rvalue};

/// Asserts that `expected` elements of `xs` get a second name in the function `f` that
/// does `body` with the element `x`.
#[track_caller]
fn assert_second_names(item: &str, body: &str, expected: usize) {
    let source = format!(
        "export function f(xs: {item}[], seen: {item}[]): number {{ let n = 0; for (let i = 0; i < xs.length; i++) {{ const x = xs[i]; {body} }} return n; }}\n"
    );
    let mir = optimized(&source);
    let mut functions = mir.functions.iter();
    let function = functions
        .find(|function| mir.symbols.get(function.name) == Some("f"))
        .unwrap_or_else(|| fail("no function `f`".to_owned()));
    let given = || {
        let statements = function.blocks.iter().flat_map(|it| &it.statements);
        statements.filter_map(|it| match it.value() {
            Some(Rvalue::Use(value)) => Some((it.defs()?, value.place()?)),
            _ => None,
        })
    };
    let read = given().filter(|(_, from)| matches!(from, Place::Index { .. }));
    let elements: Vec<LocalId> = read.map(|(local, _)| local).collect();
    let names =
        given().filter(|(_, from)| matches!(from, Place::Local(local) if elements.contains(local)));
    assert_eq!(names.count(), expected, "{source}\n{}", dump_of_f(&mir));
}

/// The list is written on one side while the element is needed there. The other side,
/// and what comes before the branch, only looks at it.
#[test]
fn the_side_that_writes_has_its_own() {
    for body in [
        "if (x.length > 3) { xs.pop(); n += x.length; } else n += x.length * 2;",
        "if (x.length > 3) n += x.length * 2; else { xs[i] = \"\"; n += x.length; }",
        "if (x.length > 3) { for (let j = 0; j < 2; j++) { xs.push(\"\"); n += x.length; } } else n += x.length * 2;",
        "if (x.length > 3) { if (n > 5) { xs.pop(); n += x.length; } } else n += x.length * 2;",
    ] {
        assert_second_names("string", body, 1);
    }
}

/// Nothing is gained: no write comes while the element is needed, one comes on both
/// sides or outside of them, the element is needed after both, or it is kept on the
/// other side, or the other side only throws.
#[test]
fn one_name_is_enough() {
    for body in [
        "if (x.length > 3) { n += x.length; xs.pop(); } else n += x.length * 2;",
        "if (x.length > 3) { xs.pop(); n += x.length; } else { xs.pop(); n += x.length * 2; }",
        "xs.pop(); if (x.length > 3) n += x.length; else n += x.length * 2;",
        "if (x.length > 3) xs.pop(); else n += 1; n += x.length;",
        "if (x.length > 3) { xs.pop(); n += x.length; } else seen.push(x);",
        "if (x.length > 3) throw new Error(\"long\"); xs.pop(); n += x.length;",
    ] {
        assert_second_names("string", body, 0);
    }
}

/// A number is copied for nothing.
#[test]
fn a_number_has_one_name() {
    let body = "if (x > 3) { xs.pop(); n += x; } else n += x * 2;";
    assert_second_names("number", body, 0);
}

/// A branch without an `else` gets one, where the list is given back.
#[test]
fn the_way_past_the_side_is_a_block_of_its_own() {
    let source = "export function f(xs: string[]): number { let n = 0; for (let i = 0; i < xs.length; i++) { const x = xs[i]; if (x.length > 3) { xs.pop(); n += x.length; } } return n; }\n";
    let mir = optimized(source);
    let dump = dump_of_f(&mir);
    let branches = dump.lines().filter(|line| line.contains("switch"));
    for line in branches {
        let arms = line.split('?').nth(1).unwrap_or_default().split(':');
        for arm in arms.map(str::trim) {
            let ways = dump
                .lines()
                .filter(|it| it.contains("goto") || it.contains("switch"));
            let into = ways.filter(|it| it.split_whitespace().any(|word| word == arm));
            assert_eq!(into.count(), 1, "{arm}\n{dump}");
        }
    }
}

/// What asks a value of a type parameter takes it, so a second name saves nothing.
#[test]
fn an_erased_element_that_is_asked_has_one_name() {
    let source = "export function f<T extends { size: number }>(xs: T[]): T[] { const kept: T[] = []; for (let i = 0; i < xs.length; i++) { const x = xs[i]; if (x.size > 3) { xs.pop(); kept.push(x); } } return kept; }\n";
    let dump = dump_of_f(&optimized(source));
    assert_eq!(dump.matches(" x: ").count(), 1, "{dump}");
}

/// A way out before the write is spared the copy, and one that throws on the way to it
/// does not count.
#[test]
fn a_way_out_before_the_write_makes_no_copy() {
    for body in [
        "if (x.length > 3) return n; xs.pop(); n += x.length;",
        "if (x.length > 3) return n; if (n > 9) throw new Error(x); xs.pop(); n += x.length;",
    ] {
        assert_second_names("string", body, 1);
    }
}
