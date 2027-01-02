//! The shared cases of `proofs/cases/chains.json`, which `AnTT` runs on its model of
//! the decision, and the lists that need not exist in small programs.

#![expect(
    clippy::panic_in_result_fn,
    reason = "a test states what it expects with an assertion"
)]

use std::collections::HashSet;

use serde_json::Value;
use smelt_hir::{Symbol, SymbolInterner};

use super::{ListChains, one_loop};
use crate::BodyOwner;
use crate::footprint::Footprint;
use crate::list_borrow::ListBorrowFacts;
use crate::test_programs::mir_of;

/// The cases, as `AnTT` reads them.
const CASES: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../proofs/cases/chains.json"
));

/// What the programs below walk.
const PRELUDE: &str = "type Row = { id: number; qty: number; name: string };\n\
    let seen = 0;\n\
    function log(row: Row): number { console.log(row.id); return row.id; }\n\
    function check(row: Row): boolean { if (row.qty < 0) throw new Error('qty'); return true; }\n";

/// The footprint of a piece of a case. A name stands for a field.
fn footprint(piece: &Value, symbols: &mut SymbolInterner) -> Footprint {
    let mut fields = |key: &str| -> Vec<Symbol> {
        let listed = piece.get(key).and_then(Value::as_array);
        let names = listed.into_iter().flatten().filter_map(Value::as_str);
        names.map(|name| symbols.intern(name)).collect()
    };
    let (reads, writes) = (fields("reads"), fields("writes"));
    let shows = piece.get("shows").and_then(Value::as_bool);
    Footprint::of_fields(reads, writes, shows.unwrap_or(false))
}

#[test]
fn the_shared_cases() -> Result<(), String> {
    let file: Value = serde_json::from_str(CASES).map_err(|error| error.to_string())?;
    let cases = file.get("cases").and_then(Value::as_array);
    for case in cases.filter(|it| !it.is_empty()).ok_or("no cases")? {
        let mut symbols = SymbolInterner::default();
        let listed = case.get("pieces").and_then(Value::as_array);
        let footprints: Vec<Footprint> = listed
            .ok_or("no pieces")?
            .iter()
            .map(|piece| footprint(piece, &mut symbols))
            .collect();
        let stops = case
            .get("stops")
            .and_then(Value::as_bool)
            .ok_or("no stops")?;
        let pieces: Vec<&Footprint> = footprints.iter().collect();
        assert_eq!(
            Some(one_loop(&pieces, stops)),
            case.get("answer").and_then(Value::as_bool),
            "{case}"
        );
    }
    Ok(())
}

/// The parameters and the answer of `f`, its body, and how many lists it saves.
type Program<'a> = (&'a str, &'a str, usize);

/// How many lists of `f`, given by its parameters, its answer and its body, need not
/// exist.
fn saved(signature: &str, body: &str) -> Result<usize, String> {
    let mir = mir_of(&format!(
        "{PRELUDE}export function f{signature} {{ {body} }}"
    ))?;
    let (_, writes) = ListBorrowFacts::with_writes(&mir);
    let chains = ListChains::of(&mir, &writes);
    let function = mir
        .functions
        .iter()
        .find(|function| mir.symbols.get(function.name) == Some("f"))
        .ok_or("no function `f`")?;
    let owner = BodyOwner::Function(function.id);
    Ok(chains.passed_on.get(&owner).map_or(0, HashSet::len))
}

/// Checks [`saved`] of each program.
fn check(programs: &[Program<'_>]) -> Result<(), String> {
    for (signature, body, expected) in programs {
        assert_eq!(saved(signature, body)?, *expected, "{signature} {body}");
    }
    Ok(())
}

#[test]
fn callbacks_that_only_answer_are_one_loop() -> Result<(), String> {
    check(&[
        (
            "(xs: number[]): number",
            "return xs.filter((x) => x > 2).map((x) => x * 2).reduce((a, x) => a + x, 0);",
            2,
        ),
        (
            "(xs: Row[]): string",
            "return xs.filter((r) => r.qty > 2).map((r) => r.name).join(',');",
            2,
        ),
        (
            "(xs: (string | undefined)[]): string",
            "return xs.filter(Boolean).map((x) => x).join(',');",
            2,
        ),
        (
            "(xs: Row[]): number",
            "return xs.filter((r) => r.qty > 2).length;",
            1,
        ),
        (
            "(xs: Row[]): boolean",
            "return xs.filter((r) => r.qty > 2).length > 0;",
            1,
        ),
        (
            "(xs: Row[]): boolean",
            "return xs.map((r) => r.qty).some((q) => q > 2);",
            1,
        ),
        (
            "(xs: Row[]): boolean",
            "return xs.map((r) => r.qty).every((q) => q > 2);",
            1,
        ),
        (
            "(xs: Row[]): number",
            "return xs.map((r) => r.qty).find((q) => q > 2) ?? 0;",
            1,
        ),
        (
            "(xs: Row[]): number",
            "return xs.map((r) => r.qty).findIndex((q) => q > 2);",
            1,
        ),
        (
            "(xs: Row[]): number",
            "return Math.max(...xs.map((r) => r.qty));",
            1,
        ),
        (
            "(xs: Row[]): number",
            "return new Set(xs.map((r) => r.name)).size;",
            1,
        ),
        (
            "(xs: number[][]): number[]",
            "return xs.flatMap((x) => x).filter((x) => x > 1);",
            1,
        ),
        (
            "(xs: number[], least: number): number[]",
            "return xs.filter((x, i) => i > least).map((x) => x + least);",
            1,
        ),
    ])
}

#[test]
fn one_callback_may_do_more() -> Result<(), String> {
    check(&[
        (
            "(xs: Row[]): number[]",
            "return xs.filter((r) => r.qty > 2).map((r) => { console.log(r.id); return r.id; });",
            1,
        ),
        (
            "(xs: Row[]): number",
            "return xs.map((r) => log(r)).filter((x) => x > 1).length;",
            2,
        ),
        (
            "(xs: Row[]): string",
            "return xs.filter((r) => check(r)).map(() => 1).join('-');",
            2,
        ),
        // Two that print would take turns.
        (
            "(xs: Row[]): boolean[]",
            "return xs.map((r) => log(r)).map((x) => { console.log(x); return true; });",
            0,
        ),
        // `some` stops, and the rows after it would not be printed.
        (
            "(xs: Row[]): boolean",
            "return xs.map((r) => log(r)).some((x) => x > 1);",
            0,
        ),
        // The separator is read after the loop that writes it.
        (
            "(xs: Row[]): string",
            "let s = ''; return xs.map((r) => { s = r.name; return r.name; }).join(s);",
            0,
        ),
    ])
}

#[test]
fn what_one_writes_no_other_may_read() -> Result<(), String> {
    check(&[
        (
            "(xs: Row[]): number[]",
            "return xs.filter((r) => r.qty > 2).map((r) => { r.qty = 9; return r.id; });",
            0,
        ),
        (
            "(xs: Row[]): number[]",
            "return xs.filter((r) => r.id > 2).map((r) => { r.qty = 9; return r.id; });",
            1,
        ),
        (
            "(xs: Row[]): number[]",
            "let n = 0; return xs.filter((r) => r.id > n).map((r) => { n = r.id; return r.id; });",
            0,
        ),
        (
            "(xs: number[]): number[]",
            "return xs.filter((x) => x > 2).map((x) => { xs.push(x); return x; });",
            0,
        ),
        (
            "(xs: Row[]): number[]",
            "return xs.filter((r) => r.id > seen).map((r) => { seen += 1; return r.id; });",
            0,
        ),
    ])
}

#[test]
fn a_list_that_is_seen_is_made() -> Result<(), String> {
    check(&[
        (
            "(xs: number[]): number",
            "return xs.filter((x) => x > 2).map((x, i, all) => x + all.length).length;",
            0,
        ),
        (
            "(xs: number[]): number[]",
            "const ys = xs.filter((x) => x > 2); return ys.map((y) => y + ys.length);",
            0,
        ),
        (
            "(xs: number[]): number[][]",
            "const ys = xs.filter((x) => x > 2); return [ys, ys.map((y) => y + 1)];",
            0,
        ),
        (
            "(xs: number[], g: (x: number) => number): number",
            "return xs.map(g).filter((x) => x > 1).length;",
            1,
        ),
    ])
}

#[test]
fn a_callback_with_a_name_may_be_any() -> Result<(), String> {
    check(&[
        // What the closure it stands for captures is read too.
        (
            "(xs: Row[]): number[]",
            "let n = 0; const many = (r: Row): boolean => r.qty > n; \
             return xs.filter(many).map((r) => { n = r.id; return r.id; });",
            0,
        ),
        // It may be another closure by then.
        (
            "(xs: Row[]): number[]",
            "let many = (r: Row): boolean => r.qty > 2; many = (r) => log(r) > 2; \
             return xs.filter(many).map((r) => log(r));",
            0,
        ),
        (
            "(xs: Row[], many: (r: Row) => boolean): number[]",
            "return xs.filter(many).map((r) => r.id);",
            0,
        ),
    ])
}

#[test]
fn a_called_function_does_what_its_body_does() -> Result<(), String> {
    check(&[
        (
            "(xs: Row[]): number[]",
            "return xs.filter((r) => isOpen(r)).map((r) => r.id); } \
             function isOpen(r: Row): boolean { return isMany(r.qty); } \
             function isMany(n: number): boolean { return n > 2;",
            1,
        ),
        (
            "(xs: Row[]): string[]",
            "return xs.filter((r) => check(r)).map((r) => log(r)).map((i) => `${i}`);",
            1,
        ),
        // `take` writes what the first callback reads.
        (
            "(xs: Row[]): number[]",
            "return xs.filter((r) => r.qty > 2).map((r) => take(r)); } \
             function take(r: Row): number { r.qty = 0; return r.id;",
            0,
        ),
        (
            "(xs: Row[]): number[]",
            "return xs.filter((r) => r.id > 2).map((r) => take(r)); } \
             function take(r: Row): number { r.qty = 0; return r.id;",
            1,
        ),
        // It calls itself, and may not end.
        (
            "(xs: Row[]): number[]",
            "return xs.filter((r) => r.id > 2).map((r) => down(r.qty)); } \
             function down(n: number): number { return n > 0 ? down(n - 1) : n;",
            0,
        ),
        // A subclass has another `of`.
        (
            "(xs: Row[], by: Base): number[]",
            "return xs.filter((r) => r.id > 2).map((r) => by.of(r)); } \
             class Base { of(r: Row): number { return r.id; } } \
             class Other extends Base { of(r: Row): number { r.id = 0; return 1; }",
            0,
        ),
    ])
}

#[test]
fn an_object_is_made_of_what_is_read() -> Result<(), String> {
    check(&[
        (
            "(xs: Row[]): { id: number }[]",
            "return xs.filter((r) => r.qty > 0).map((r) => ({ id: r.id }));",
            1,
        ),
        (
            "(xs: Row[]): { row: Row; label: string }[]",
            "return xs.filter((r) => r.qty > 0).map((r) => ({ row: r, label: `${r.id}` }));",
            1,
        ),
        // The object is new, and a row is still written.
        (
            "(xs: Row[]): { id: number }[]",
            "return xs.filter((r) => r.qty > 0).map((r) => { r.qty = 0; return { id: r.id }; });",
            0,
        ),
    ])
}

#[test]
fn a_method_reads_what_it_makes_items_of() -> Result<(), String> {
    check(&[
        // `flatMap` reads the lists it is answered, which its callback does not.
        (
            "(xs: string[][]): string[]",
            "return xs.flatMap((l) => l).map((t) => { xs[1][0] = 'w'; return t; });",
            0,
        ),
        (
            "(xs: number[], a: string[]): string[]",
            "return xs.flatMap((i) => a).map((t) => { a[0] = 'w'; return t; });",
            0,
        ),
        (
            "(xs: number[], a: string[]): string[]",
            "return xs.flatMap((i): string | string[] => a).map((t) => { a[0] = 'w'; return t; });",
            0,
        ),
        // A list of numbers is none of them.
        (
            "(xs: string[][]): string[]",
            "const n = [0]; return xs.flatMap((l) => l).map((t) => { n[0] = 1; return t; });",
            1,
        ),
        // The callback is typed by the item it is given, and nothing is copied.
        (
            "(xs: Row[]): unknown[]",
            "return xs.map((r) => { r.qty = 0; return r; }).map((r: unknown) => r);",
            1,
        ),
        // As `any`, a row is a copy of all it holds.
        (
            "(xs: Row[]): unknown[]",
            "return xs.map((r): unknown => r).map((v) => { xs[0].qty = 0; return v; });",
            0,
        ),
        (
            "(xs: number[]): unknown[]",
            "const out = [0]; return xs.map((x): unknown => x).filter((v) => { out[0] = 1; return true; });",
            1,
        ),
    ])
}

#[test]
fn only_a_list_of_such_items_is_written() -> Result<(), String> {
    check(&[
        // `out` may be `xs`.
        (
            "(xs: Row[], out: Row[]): number[]",
            "return xs.filter((r) => r.qty > 2).map((r) => { out[0] = r; return r.id; });",
            0,
        ),
        (
            "(xs: Row[]): number[]",
            "const out = [0]; return xs.filter((r) => r.qty > 2).map((r) => { out[0] = r.qty; return r.id; });",
            1,
        ),
        (
            "(xs: Row[], out: string[]): number[]",
            "return xs.filter((r) => out.length < 2).map((r) => { out[0] = r.name; return r.id; });",
            0,
        ),
        // The chain has the list itself by then, and not the variable.
        (
            "(xs: Row[]): number[]",
            "return xs.filter((r) => r.qty > 2).map((r) => { xs = []; return r.id; });",
            1,
        ),
    ])
}

#[test]
fn unknown_code_may_run_in_one_of_them() -> Result<(), String> {
    check(&[
        (
            "(xs: number[], g: (x: number) => number): number",
            "return xs.slice().map((x) => g(x)).filter((x) => x > 1).length;",
            2,
        ),
        // `g` may add to `xs`, which the first method walks as it is by then.
        (
            "(xs: number[], g: (x: number) => number): number",
            "return xs.map((x) => g(x)).filter((x) => x > 1).length;",
            2,
        ),
        // `Array.from` goes on to the items that its callback adds.
        (
            "(): string",
            "const xs = [1, 2]; \
             return Array.from(xs, (x) => { if (xs.length < 9) xs.push(x); return x; }).join();",
            0,
        ),
        (
            "(xs: number[]): string",
            "return Array.from(xs, (x) => x * 2).join();",
            1,
        ),
        // Nobody here gives `f` a `g` that adds to `xs`.
        (
            "(xs: number[], g: (x: number) => number): number",
            "return xs.filter((x) => x > 1).map((x) => g(x)).length;",
            2,
        ),
        // Here `h` does, and the source is through with `xs` when it calls `g`.
        (
            "(xs: number[], g: (x: number) => number): number",
            "return xs.filter((x) => x > 1).map((x) => g(x)).length; } \
             export function h(ns: number[]): number { \
             return f(ns, (x) => { ns.push(x); return x; });",
            1,
        ),
    ])
}

#[test]
fn a_record_keyed_by_name_may_be_an_object() -> Result<(), String> {
    let map = "xs.filter((r) => r.qty > 1).map((r) =>";
    check(&[
        // `o` may be one of the rows.
        (
            "(xs: Row[], o: Record<string, number>): number[]",
            &format!("return {map} {{ o[r.name] = 1; return r.id; }});"),
            0,
        ),
    ])
}

/// Another name of the object may leave a value of another type in a field, and then
/// the typed read of it throws: nothing that is seen may come before it. The field next
/// to it, and the same program without that write, are read as any other.
#[test]
fn a_field_with_a_wider_name_may_throw() -> Result<(), String> {
    let loops = "return xs.map((r) => { console.log(r.name); return r; })";
    let wide = "} type Wide = { id: number; qty: number | string; name: string }; \
                export function set(o: Wide): void {";
    check(&[
        (
            "(xs: Row[]): number",
            &format!("{loops}.filter((r) => r.qty > 1).length; {wide} o.qty = 'a';"),
            1,
        ),
        (
            "(xs: Row[]): number",
            &format!("{loops}.filter((r) => r.id > 1).length; {wide} o.qty = 'a';"),
            2,
        ),
        (
            "(xs: Row[]): number",
            &format!("{loops}.filter((r) => r.qty > 1).length; {wide} console.log(o.qty);"),
            2,
        ),
    ])
}

/// `wide` may be a second name of `xs`, or come to be one when two names with other item
/// types share one list. A write through it, in an earlier or in a later callback, is a
/// write in `xs`. No name makes a list of numbers one of strings.
#[test]
fn a_wider_name_of_a_list_may_be_the_list() -> Result<(), String> {
    let earlier = "return xs.map((x) => { wide[2] = W; return x; })\
        .filter((x) => x < xs.length).length + xs.length;";
    let later = "const ys = [1, 2, 3]; return ys.filter((y) => y < xs.length)\
        .map((y) => { wide[2] = W; return y; }).length + xs.length;";
    for (item, written, lists) in [
        ("number | string", "9", 1),
        ("number | null", "9", 1),
        ("unknown", "9", 1),
        ("number", "9", 1),
        ("string", "'a'", 2),
    ] {
        for body in [earlier, later] {
            check(&[(
                &format!("(xs: number[], wide: ({item})[]): number"),
                &body.replace('W', written),
                lists,
            )])?;
        }
    }
    Ok(())
}

/// An operation that `Footprints::operation` does not name may do anything, so it keeps
/// its turn. Each of these may throw, or write what the other callback reads.
#[test]
fn an_operation_without_a_name_may_do_anything() -> Result<(), String> {
    for operation in [
        "delete counts[String(x)]; return x;",
        "return counts[String(x)];",
        "return ys.indexOf(x);",
        "return new Response('', { status: x }).status;",
        "return new Date(x).getTime();",
        "return JSON.stringify(x).length;",
    ] {
        check(&[(
            "(xs: number[], ys: number[], counts: Record<string, number>): number[]",
            &format!(
                "return xs.map((x) => {{ console.log(x); return x + 1; }})\
                 .map((x) => {{ {operation} }});"
            ),
            0,
        )])?;
    }
    Ok(())
}

/// What a loop is read from may stay borrowed only while no callback of it writes, the
/// first or a later one.
#[test]
fn a_loop_that_writes_does_not_only_look() -> Result<(), String> {
    for (body, looks) in [
        (
            "return box.items.map((x) => x + 1).filter((x) => x > 1).length;",
            true,
        ),
        (
            "return box.items.map((x) => { console.log(x); return x; }).length;",
            true,
        ),
        (
            "return box.items.map((x) => { other.label = x; return x; }).length;",
            false,
        ),
        (
            "const xs = box.items; return xs.filter((x) => x > 1).map((x) => { other.label = x; return x; }).length;",
            false,
        ),
    ] {
        let mir = mir_of(&format!(
            "type Box = {{ items: number[]; label: number }};\n\
             export function f(box: Box, other: Box): number {{ {body} }}"
        ))?;
        let (_, writes) = ListBorrowFacts::with_writes(&mir);
        let chains = ListChains::of(&mir, &writes);
        let function = mir.functions.first().ok_or("no function")?;
        let owner = BodyOwner::Function(function.id);
        let passed_on = chains.passed_on.get(&owner).ok_or("no loop")?;
        let last = function
            .blocks
            .iter()
            .flat_map(|block| &block.statements)
            .filter(|it| passed_on.iter().any(|list| it.reads_local(*list)))
            .filter_map(crate::Statement::defs)
            .next_back()
            .ok_or("no last method")?;
        assert_eq!(chains.only_looks(owner, last), looks, "{body}");
    }
    Ok(())
}
