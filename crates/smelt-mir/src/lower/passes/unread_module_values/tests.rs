//! Which assignments of a module body the pass removes, read from the lowered
//! MIR of small programs, and the regexes it takes for valid. What the
//! programs print is pinned by the parity fixtures in `smelt-transpiler`.

use smelt_frontend_ts::{HirCtx, to_hir};
use smelt_hir::FileId;

use super::is_valid_regexp;
use crate::{Constant, HirOrigin, Mir, Operand, Rvalue, lower_hir, validate};

/// Fails the test with `message`.
fn fail(message: String) -> ! {
    std::panic::resume_unwind(Box::new(message))
}

/// The MIR of `source`.
fn lower_source(source: &str) -> Mir {
    let mut ctx = HirCtx::new();
    let hir = to_hir(source, FileId(0), &mut ctx);
    assert!(hir.is_ok(), "HIR: {hir:?}");
    let mir = lower_hir(&ctx.krate).unwrap_or_else(|errors| fail(format!("MIR: {errors:?}")));
    assert_eq!(validate(&mir), Vec::new());
    mir
}

/// The values the module body of `source` assigns.
fn module_values(source: &str) -> Vec<Rvalue> {
    let mir = lower_source(source);
    mir.functions
        .iter()
        .filter(|function| {
            matches!(function.origin, HirOrigin::Body(_))
                && mir.symbols.get(function.name) != Some("read")
        })
        .flat_map(|function| &function.blocks)
        .flat_map(|block| &block.statements)
        .filter_map(|statement| statement.value().cloned())
        .collect()
}

/// Whether the module body of `source` assigns nothing.
fn is_emptied(source: &str) -> bool {
    module_values(source).is_empty()
}

/// Tables, the parts they are built from, regexes, symbols and arithmetic on
/// numbers and strings go when nothing reads them.
#[test]
fn unread_inert_values_are_removed() {
    for source in [
        "const n = 5 - 1; const half = n >>> 1;",
        "const a = 'a'; const b = `x${a}y`;",
        "const nested = [[1], [2]];",
        "const record: Record<string, string> = { a: 'b' };",
        "const map = new Map([['a', 'b']]);",
        "const set = new Set(['a']);",
        "const some = ['a']; const all = new Set([...some, 'b', ...some]);",
        "const some = ['a']; const copy = [...some];",
        "const pattern = /a+/g;",
        "const symbol = Symbol('s');",
        "const day = new Date(0);",
    ] {
        assert!(is_emptied(source), "{source}: {:?}", module_values(source));
    }
}

/// A value something reads stays: a statement, a closure's capture, and the
/// read in an assignment that itself stays.
#[test]
fn values_that_are_read_stay() {
    for source in [
        "const xs = [1, 2]; console.log(xs.length);",
        "const xs = [1, 2]; [3].forEach((n) => { xs.push(n); });",
        "const frozen = Object.freeze({ a: 1 });",
        "let last: number[] = [1]; for (const n of [1, 2]) { last = [n]; } console.log(last);",
    ] {
        assert!(!is_emptied(source), "{source}");
    }
}

/// The name the source gave a computed value stays with it; another name for a
/// value the source names already goes.
#[test]
fn the_name_of_a_computed_value_stays() {
    let name = |value: &Rvalue| matches!(value, Rvalue::Use(Operand::Copy(_) | Operand::Move(_)));
    let called =
        module_values("function read(): number { return 1; }\nconst unusedResult = read();");
    assert!(called.iter().any(name), "{called:?}");
    let aliased = module_values("const xs = [1]; const ys = xs; console.log(xs);");
    assert_eq!(
        aliased.iter().filter(|value| name(value)).count(),
        1,
        "`xs` alone: {aliased:?}"
    );
}

/// A local that a call also writes keeps its first assignment, which declares
/// it; one that a statement with an effect writes keeps that statement.
#[test]
fn a_local_a_call_writes_keeps_its_assignments() {
    let values = module_values(
        "function read(): number { return 1; }\nlet n = 7;\nif (read() > 0) { n = read(); }",
    );
    assert!(
        values
            .iter()
            .any(|value| matches!(value, Rvalue::Use(Operand::Const(_)))),
        "{values:?}"
    );
}

/// An operation that can throw or run source code keeps its statement: a
/// bigint division, an object's `valueOf`, the spread of a value that may not
/// be iterable.
#[test]
fn operations_that_can_throw_stay() {
    for source in [
        "const zero = 0n; const bad = 1n / zero;",
        "const box: any = { valueOf() { return 1; } }; const sum = box + 1;",
        "const maybe: any = 1; const spread = [...maybe];",
    ] {
        assert!(!is_emptied(source), "{source}");
    }
}

/// `new RegExp(..)` throws a `SyntaxError` for a bad pattern or bad flags.
#[test]
fn an_invalid_regexp_stays() {
    let text = |value: &str| Operand::Const(Constant::String(value.to_owned()));
    assert!(is_valid_regexp(&[text("^(?<year>\\d{4})$"), text("gu")]));
    assert!(is_valid_regexp(&[text("a")]));
    for (pattern, flags) in [
        ("[", ""),
        ("(", "g"),
        ("a", "gg"),
        ("a", "q"),
        ("a", "uv"),
        ("\\p{Nope}", "u"),
    ] {
        assert!(
            !is_valid_regexp(&[text(pattern), text(flags)]),
            "/{pattern}/{flags}"
        );
    }
    assert!(!is_emptied("const bad = new RegExp('[');"));
    assert!(!is_emptied(
        "const parts = ['[']; const bad = new RegExp(parts[0]);"
    ));
}
