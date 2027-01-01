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
        (
            "U",
            "type U = { a?: string } & ({ b: 1 } | { b?: 2 }) & Record<string, unknown>;",
            1,
        ),
        ("D", "interface D { a?: string }", 0),
    ] {
        let body = "try { return v.a; } catch { return 2; }";
        let mir = lower_source(&format!(
            "{declaration}\nfunction f(v: {ty}) {{\n{body}\n}}\n"
        ));
        // The value read is converted to the result's type, which is guarded too.
        let reads = guarded(&mir)
            .into_iter()
            .filter(|value| !matches!(value, Rvalue::UnknownCast { .. }));
        assert_eq!(reads.count(), expected, "{ty}");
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

/// A property a class answers with a getter is guarded through an interface: a
/// read is one, and a write runs the accessor first and then stores the value only
/// where the property holds one. A property no getter answers is left alone.
#[test]
fn an_accessor_behind_an_interface_is_guarded() {
    let types = "interface Has { n: number }\ninterface Plain { m: number }\n\
        class G { get n(): number { return 1; } }\n";
    let source = |param: &str, body: &str| {
        lower_source(&format!(
            "{types}function f(h: {param}): number {{\n{body}\n}}\n"
        ))
    };
    let read = source("Has", "try { return h.n; } catch { return 0; }");
    assert!(matches!(guarded(&read)[..], [check] if is_read(check)));
    let written = source("Has", "try { h.n = 2; } catch { return 0; } return 1;");
    assert!(matches!(
        guarded(&written)[..],
        [Rvalue::AccessorSet { .. }]
    ));
    let stores = function(&written)
        .blocks
        .iter()
        .filter(|block| matches!(block.statements[..], [Statement::AssignPlace { .. }]));
    assert_eq!(stores.count(), 1);
    let plain = source("Plain", "try { h.m = 2; return h.m; } catch { return 0; }");
    assert_eq!(guarded(&plain).len(), 0);
}

/// So is a property a class seen as an object answers with a static accessor. One the
/// class has as a plain static, and one of a class that does not fit, are left alone.
#[test]
fn a_static_accessor_behind_an_interface_is_guarded() {
    let guards = |class: &str, body: &str| {
        let mir = lower_source(&format!(
            "interface Has {{ n: number; w: number }}\nclass Held {{ {class} }}\n\
             function f(h: Has): number {{ try {{ {body} }} catch {{ return 0; }} return 1; }}\n"
        ));
        guarded(&mir).len()
    };
    let getter = "static w = 1; static get n(): number { return 1; }";
    assert_eq!(guards(getter, "return h.n;"), 1);
    assert_eq!(guards(getter, "h.n = 2;"), 1);
    assert_eq!(guards("static w = 1; static n = 1;", "h.n = 2;"), 0);
    assert_eq!(
        guards("static get n(): number { return 1; }", "return h.n;"),
        0
    );
}

/// A class seen as an object keeps its static at the static's own type, so a write or a
/// `delete` its view admits may be refused, and is guarded. A write at the static's own
/// type is left alone.
#[test]
fn a_write_a_static_may_refuse_is_guarded() {
    let written = |view: &str, body: &str| {
        let mir = lower_source(&format!(
            "class Held {{ static n = 1; }}\ninterface Seen {{ {view} }}\n\
             function f(h: Seen): void {{ try {{ {body} }} catch {{ return; }} }}\n\
             export function run(): void {{ f(Held); }}\n"
        ));
        guarded(&mir).into_iter().cloned().collect::<Vec<_>>()
    };
    assert!(matches!(
        written("n: number | string", "h.n = 2;")[..],
        [Rvalue::AccessorSet { .. }]
    ));
    assert!(matches!(
        written("n?: number", "delete h.n;")[..],
        [Rvalue::DictRemoveKey { .. }]
    ));
    assert_eq!(written("n: number", "h.n = 2;").len(), 0);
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

/// A write to an erased value or a record runs the accessor in the guard when the
/// program has one of that name, a class's static one included, and stores the value
/// only where the property holds one. Another name keeps its plain write.
#[test]
fn a_write_that_may_meet_an_accessor_is_guarded() {
    let written = |accessor: &str, param: &str, body: &str| {
        let mir = lower_source(&format!(
            "{accessor}\nfunction f(o: {param}) {{ try {{ {body} }} catch {{ return; }} }}\n"
        ));
        guarded(&mir)
            .iter()
            .filter(|value| matches!(value, Rvalue::KeyedAccessorSet { .. }))
            .count()
    };
    let class = "class C { set n(v: number) {} }";
    assert_eq!(written(class, "any", "o.n = 1;"), 1);
    assert_eq!(written(class, "any", "o.m = 1;"), 0);
    assert_eq!(written(class, "Record<string, unknown>", "o.n = 1;"), 1);
    assert_eq!(
        written("class C { static set n(v: number) {} }", "any", "o.n = 1;"),
        1
    );
    assert_eq!(written("class C { n = 1; }", "any", "o.n = 1;"), 0);
}

/// `Object.assign` writes whatever keys its sources have: it is guarded when the
/// program has any accessor its target may store.
#[test]
fn an_assign_that_may_run_a_setter_is_guarded() {
    let assigned = |declared: &str| {
        let mir = lower_source(&format!(
            "{declared}\nfunction f(o: Record<string, unknown>, from: any) {{ try {{ Object.assign(o, from); }} catch {{ return; }} }}\n"
        ));
        guarded(&mir)
            .iter()
            .filter(|value| matches!(value, Rvalue::DictAssign { .. }))
            .count()
    };
    assert_eq!(assigned("const s = { set n(v: number) {} };"), 1);
    assert_eq!(assigned("const s = { n: 1 };"), 0);
}

/// A dictionary of typed values throws for one of another type, which only a program
/// that writes an untyped object can have given it.
#[test]
fn a_dictionary_read_is_guarded_where_entries_may_mix() {
    let reads = |other: &str| {
        let mir = lower_source(&format!(
            "function f(d: Record<string, number>, k: string): number {{ try {{ return d[k]; }} catch {{ return 0; }} }}\n{other}\n"
        ));
        guarded(&mir).len()
    };
    let plain = reads("function g(o: any): unknown { return o.a; }");
    assert!(reads("function g(o: any): void { o.a = 1; }") > plain);
}

/// The `get` of a typed `Map` is guarded where another name of a map may have stored an
/// entry ([`super::super::map_entries`]), and only the `get`.
#[test]
fn a_map_read_is_guarded_where_an_entry_may_be_foreign() {
    let guarded_reads = |store: &str, read: &str| {
        let mir = lower_source(&format!(
            "class Box {{ m: Map<string, number> = new Map(); o?: Map<string, number>; }}\nfunction g(m: Map<string, number>, k: string): void {{ {store} }}\nfunction f(m: Map<string, number>, b: Box): void {{ try {{ {read} }} catch {{ return; }} }}\n"
        ));
        guarded(&mir)
            .into_iter()
            .filter(|value| {
                matches!(
                    value,
                    Rvalue::DictGet { .. }
                        | Rvalue::OptionalMethod { .. }
                        | Rvalue::DictContainsKey { .. }
                        | Rvalue::DictProjection { .. }
                )
            })
            .count()
    };
    let read = "m.get('a');";
    for store in [
        "(m as any).set(k, 'x');",
        "(m as any)[k](k, 'x');",
        "(m as any)['set'](k, 'x');",
        "(m as any)?.[k](k, 'x');",
        "const w: { set(k: string, v: unknown): unknown } = m; w.set(k, 'x');",
        "const w: Map<string, unknown> = m; w.set(k, 'x');",
    ] {
        assert_eq!(guarded_reads(store, read), 1, "{store}");
    }
    for store in ["m.set(k, 1);", "(m as any)['size'];", "(m as any).get(k);"] {
        assert_eq!(guarded_reads(store, read), 0, "{store}");
    }
    let store = "(m as any).set(k, 'x');";
    for (found, count) in [("b.m.get('a');", 1), ("b.o?.get('a');", 1)] {
        assert_eq!(guarded_reads(store, found), count, "{found}");
    }
    for other in ["m.has('a');", "for (const v of m.values()) v;"] {
        assert_eq!(guarded_reads(store, other), 0, "{other}");
    }
}
