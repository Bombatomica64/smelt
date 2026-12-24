//! Which statements the pass gives an unwind edge, read from the lowered MIR of
//! small TypeScript programs. What a throw does at run time is pinned by the
//! parity fixtures in `smelt-transpiler`.

use smelt_frontend_ts::{HirCtx, to_hir};
use smelt_hir::{FileId, Type};

use crate::{
    Callee, LocalKind, Mir, MirFunction, Rvalue, Statement, Terminator, lower_hir, validate,
};

/// Fails the test with `message`.
fn fail(message: String) -> ! {
    std::panic::resume_unwind(Box::new(message))
}

/// The program that declares `f(v: any, w: any)` with `body`, as `kind` of
/// function.
fn lowered(kind: &str, body: &str) -> Mir {
    lower_source(&format!(
        "{kind} f(v: any, w: any, o: {{ x: unknown }}) {{\n{body}\n}}\n"
    ))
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

/// The function `f` of `mir`.
fn function(mir: &Mir) -> &MirFunction {
    mir.functions
        .iter()
        .find(|function| mir.symbols.get(function.name) == Some("f"))
        .unwrap_or_else(|| fail("no `f`".to_owned()))
}

/// The operations of `f` that have a handler's unwind edge.
fn guarded(mir: &Mir) -> Vec<&Rvalue> {
    function(mir)
        .blocks
        .iter()
        .filter_map(|block| match &block.terminator {
            Some(Terminator::Call {
                callee: Callee::Op(value, _),
                unwind: Some(_),
                ..
            }) => Some(value.as_ref()),
            _ => None,
        })
        .collect()
}

/// How many temporaries of `f` hold an erased value.
fn erased_temps(mir: &Mir) -> usize {
    function(mir)
        .locals
        .iter()
        .filter(|local| {
            matches!(local.kind, LocalKind::Temp) && mir.types.get(local.ty) == Some(&Type::Unknown)
        })
        .count()
}

/// Whether `value` is one read of a place, and nothing else.
fn is_read(value: &Rvalue) -> bool {
    matches!(value, Rvalue::Use(operand) if operand.place().is_some() && operand.local().is_none())
}

/// The statement holding two reads is one guarded operation, and neither read
/// gets a temporary.
#[test]
fn a_statement_is_guarded_with_all_its_reads() {
    let mir = lowered(
        "function",
        "try { if (v.size !== w.size) return 1; } catch { return 2; } return 3;",
    );
    assert!(matches!(guarded(&mir)[..], [Rvalue::Binary { .. }]));
    assert_eq!(erased_temps(&mir), 0);
}

/// Outside a `try` a read has no edge: its throw unwinds to the caller.
#[test]
fn a_read_outside_a_try_is_left_alone() {
    let mir = lowered(
        "function",
        "const same = v.size === w.size; try { o.x = 1; } catch { return 2; } return same;",
    );
    assert_eq!(guarded(&mir).len(), 0);
}

/// A write to a place and a branch cannot be calls: the read is made one before
/// them.
#[test]
fn a_write_and_a_return_take_their_read_first() {
    let write = lowered(
        "function",
        "try { o.x = v.x; } catch { return 2; } return 3;",
    );
    assert!(matches!(guarded(&write)[..], [read] if is_read(read)));
    let answer = lowered("function", "try { return v.x; } catch { return w; }");
    assert!(matches!(guarded(&answer)[..], [read] if is_read(read)));
}

/// A `yield` awaits, so it cannot run where a panic is caught: the value it
/// yields is read before it.
#[test]
fn a_yield_takes_its_read_first() {
    let mir = lowered("function*", "try { yield v.x; } catch { yield w; }");
    assert!(matches!(guarded(&mir)[..], [read] if is_read(read)));
}

/// The read an index holds is guarded, though the list it indexes is typed.
#[test]
fn an_index_read_off_an_erased_value_is_guarded() {
    let mir = lowered(
        "function",
        "const xs = [1, 2]; let n = 0; try { n = xs[v.at] + 1; } catch { return 2; } return n;",
    );
    assert_eq!(guarded(&mir).len(), 1);
}

/// A variable an assignment elsewhere writes too keeps its own assignment: the
/// guarded operation answers into a temporary of its type.
#[test]
fn a_variable_written_twice_is_not_the_calls_own() {
    for body in [
        "let same = false; try { same = v.size === w.size; } catch { return 2; } return same;",
        "let x: any; try { x = w ? v.x : \"off\"; } catch { return 2; } return x;",
    ] {
        let mir = lowered("function", body);
        let blocks = &function(&mir).blocks;
        let guarded_into: Vec<_> = blocks
            .iter()
            .filter_map(|block| match &block.terminator {
                Some(Terminator::Call {
                    dest,
                    unwind: Some(_),
                    ..
                }) => Some(*dest),
                _ => None,
            })
            .collect();
        assert_eq!(guarded_into.len(), 1, "{body}");
        let written_twice = blocks
            .iter()
            .flat_map(|block| &block.statements)
            .filter_map(Statement::defs)
            .any(|dest| guarded_into.contains(&dest));
        assert!(!written_twice, "{body}");
    }
}

/// An object type without a declaration is held erased, and a member of it is
/// guarded; one of a declared type is read as it is.
#[test]
fn only_an_undeclared_object_type_is_guarded() {
    for (ty, declaration, expected) in [
        ("U", "type U = { a?: string } & ({ b: 1 } | { b?: 2 }) & Record<string, unknown>;", 1),
        ("D", "interface D { a?: string }", 0),
    ] {
        let body = "try { return v.a; } catch { return 2; }";
        let mir = lower_source(&format!(
            "{declaration}\nfunction f(v: {ty}) {{\n{body}\n}}\n"
        ));
        assert_eq!(guarded(&mir).len(), expected, "{ty}");
    }
}

/// A typed property that a wider view writes is guarded: the statement when it can
/// be a call, a check before it when it cannot, and neither outside a `try`.
#[test]
fn a_typed_read_that_can_throw_is_guarded() {
    let types = "interface Own { v: number }\ninterface Wide { v: number | string }\n\
        function set(o: Wide): void { o.v = 'a'; }\n";
    let source = |body: &str| lower_source(&format!("{types}function f(o: Own) {{\n{body}\n}}\n"));
    let whole = source("try { const n = o.v + 1; return n; } catch { return 0; }");
    assert!(matches!(guarded(&whole)[..], [Rvalue::Binary { .. }]));
    let checked = source("try { return o.v; } catch { return 0; }");
    assert!(matches!(
        guarded(&checked)[..],
        [Rvalue::PropertyReadCheck { read }] if is_read(&Rvalue::Use(read.clone()))
    ));
    assert_eq!(erased_temps(&checked), 0);
    assert_eq!(guarded(&source("return o.v;")).len(), 0);
}

/// A property a class answers by a getter is read once, under the handler, and an
/// assignment to it is an operation there. A property no getter of the program can
/// answer is only a load.
#[test]
fn an_accessor_behind_an_interface_runs_under_the_handler() {
    let source = |class: &str, body: &str| {
        lower_source(&format!(
            "interface Seen {{ n: number; own: number }}\nclass Held {{ own = 1; {class} }}\n\
             export function see(): Seen {{ return new Held(); }}\n\
             function f(o: Seen) {{\n{body}\n}}\n"
        ))
    };
    let getter = "get n() { return 1; }";
    let read = source(getter, "try { return o.n; } catch { return 0; }");
    assert!(matches!(guarded(&read)[..], [value] if is_read(value)));
    let whole = source(
        getter,
        "try { const n = o.n + 1; return n; } catch { return 0; }",
    );
    assert!(matches!(guarded(&whole)[..], [Rvalue::Binary { .. }]));
    let set = source(getter, "try { o.n = 2; } catch { return 0; } return 1;");
    assert!(matches!(guarded(&set)[..], [Rvalue::PropertySet { .. }]));
    let updated = source(getter, "try { o.n += 2; } catch { return 0; } return 1;");
    assert!(matches!(
        guarded(&updated)[..],
        [Rvalue::Binary { .. }, Rvalue::PropertySet { .. }]
    ));
    for body in [
        "try { return o.own; } catch { return 0; }",
        "try { o.own = 2; } catch { return 0; } return 1;",
    ] {
        assert_eq!(guarded(&source(getter, body)).len(), 0, "{body}");
        assert_eq!(guarded(&source("n = 1;", body)).len(), 0, "{body}");
    }
}

/// A read whose value nothing takes still runs a getter that may answer it.
#[test]
fn a_discarded_read_runs_its_getter() {
    let reads = |class: &str| {
        let mir = lower_source(&format!(
            "interface Seen {{ n: number }}\nclass Held {{ {class} }}\n\
             export function see(): Seen {{ return new Held(); }}\n\
             function f(o: Seen, on: boolean) {{ o.n; on ? o.n : 0; }}\n"
        ));
        function(&mir)
            .blocks
            .iter()
            .flat_map(|block| &block.statements)
            .filter_map(Statement::value)
            .filter(|value| is_read(value))
            .count()
    };
    assert_eq!(reads("get n() { return 1; }"), 2);
    assert_eq!(reads("n = 1;"), 0);
}
