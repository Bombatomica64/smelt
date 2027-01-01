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

/// The parameters and the answer of `f`, its body, and what it saves.
type Program<'a> = (&'a str, &'a str, Saved);

/// The number of lists, and of loops over one.
type Saved = (usize, usize);

/// How many lists of `f`, given by its parameters, its answer and its body, need not
/// exist, and how many loops walk one of them.
fn saved(signature: &str, body: &str) -> Result<Saved, String> {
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
    let lists = chains.passed_on.get(&owner).map_or(0, HashSet::len);
    Ok((lists, chains.walks_of(owner).count()))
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
            (2, 0),
        ),
        (
            "(xs: Row[]): string",
            "return xs.filter((r) => r.qty > 2).map((r) => r.name).join(',');",
            (2, 0),
        ),
        (
            "(xs: (string | undefined)[]): string",
            "return xs.filter(Boolean).map((x) => x).join(',');",
            (2, 0),
        ),
        (
            "(xs: [string, number][]): string",
            "return xs.filter(([, v]) => v > 1).map(([k, v]) => `${k}=${v}`).join('&');",
            (2, 0),
        ),
        (
            "(xs: Row[]): number",
            "return xs.filter((r) => r.qty > 2).length;",
            (1, 0),
        ),
        (
            "(xs: Row[]): boolean",
            "return xs.filter((r) => r.qty > 2).length > 0;",
            (1, 0),
        ),
        (
            "(xs: Row[]): boolean",
            "return xs.map((r) => r.qty).some((q) => q > 2);",
            (1, 0),
        ),
        (
            "(xs: Row[]): boolean",
            "return xs.map((r) => r.qty).every((q) => q > 2);",
            (1, 0),
        ),
        (
            "(xs: Row[]): number",
            "return xs.map((r) => r.qty).find((q) => q > 2) ?? 0;",
            (1, 0),
        ),
        (
            "(xs: Row[]): number",
            "return xs.map((r) => r.qty).findIndex((q) => q > 2);",
            (1, 0),
        ),
        (
            "(xs: Row[]): number",
            "return Math.max(...xs.map((r) => r.qty));",
            (1, 0),
        ),
        (
            "(xs: Row[]): number",
            "return new Set(xs.map((r) => r.name)).size;",
            (1, 0),
        ),
        (
            "(xs: number[][]): number[]",
            "return xs.flatMap((x) => x).filter((x) => x > 1);",
            (1, 0),
        ),
        (
            "(xs: number[], least: number): number[]",
            "return xs.filter((x, i) => i > least).map((x) => x + least);",
            (1, 0),
        ),
    ])
}

#[test]
fn a_loop_takes_the_items_as_they_come() -> Result<(), String> {
    check(&[
        (
            "(xs: Row[]): number",
            "let t = 0; for (const q of xs.map((r) => r.qty)) { if (q > 50) break; t += q; } return t;",
            (1, 1),
        ),
        (
            "(xs: Row[]): string[]",
            "const out: string[] = []; xs.filter((r) => r.qty > 2).forEach((r) => { out.push(r.name); }); return out;",
            (1, 1),
        ),
        // `ListWrites` takes two parameters to be maybe one list, whatever their items.
        (
            "(xs: Row[], out: string[]): void",
            "xs.filter((r) => r.qty > 2).forEach((r) => { out.push(r.name); });",
            (0, 0),
        ),
        // The callback reads what the loop writes.
        (
            "(xs: Row[]): number",
            "let t = 0; for (const q of xs.filter((r) => r.qty > t)) { t += q.qty; } return t;",
            (0, 0),
        ),
        (
            "(xs: Row[]): void",
            "for (const r of xs.filter((r) => r.qty > 2)) { r.qty = 0; }",
            (0, 0),
        ),
        // The loop adds to the list walked.
        (
            "(xs: Row[]): void",
            "for (const r of xs.filter((r) => r.id > 2)) { xs.push(r); }",
            (0, 0),
        ),
    ])
}

#[test]
fn one_callback_may_do_more() -> Result<(), String> {
    check(&[
        (
            "(xs: Row[]): number[]",
            "return xs.filter((r) => r.qty > 2).map((r) => log(r));",
            (1, 0),
        ),
        (
            "(xs: Row[]): number",
            "return xs.map((r) => log(r)).filter((x) => x > 1).length;",
            (2, 0),
        ),
        (
            "(xs: Row[]): string",
            "return xs.filter((r) => check(r)).map((r) => r.name).join('-');",
            (2, 0),
        ),
        // Two that print would take turns.
        (
            "(xs: Row[]): boolean[]",
            "return xs.map((r) => log(r)).map((x) => { console.log(x); return true; });",
            (0, 0),
        ),
        // `some` stops, and the rows after it would not be printed.
        (
            "(xs: Row[]): boolean",
            "return xs.map((r) => log(r)).some((x) => x > 1);",
            (0, 0),
        ),
        // The separator is read after the loop that writes it.
        (
            "(xs: Row[]): string",
            "let s = ''; return xs.map((r) => { s = r.name; return r.name; }).join(s);",
            (0, 0),
        ),
    ])
}

#[test]
fn what_one_writes_no_other_may_read() -> Result<(), String> {
    check(&[
        (
            "(xs: Row[]): number[]",
            "return xs.filter((r) => r.qty > 2).map((r) => { r.qty = 9; return r.id; });",
            (0, 0),
        ),
        (
            "(xs: Row[]): number[]",
            "return xs.filter((r) => r.id > 2).map((r) => { r.qty = 9; return r.id; });",
            (1, 0),
        ),
        (
            "(xs: Row[]): number[]",
            "let n = 0; return xs.filter((r) => r.id > n).map((r) => { n = r.id; return r.id; });",
            (0, 0),
        ),
        (
            "(xs: number[]): number[]",
            "return xs.filter((x) => x > 2).map((x) => { xs.push(x); return x; });",
            (0, 0),
        ),
        (
            "(xs: Row[]): number[]",
            "return xs.filter((r) => r.id > seen).map((r) => { seen += 1; return r.id; });",
            (0, 0),
        ),
    ])
}

#[test]
fn a_list_that_is_seen_is_made() -> Result<(), String> {
    check(&[
        (
            "(xs: number[]): number",
            "return xs.filter((x) => x > 2).map((x, i, all) => x + all.length).length;",
            (0, 0),
        ),
        (
            "(xs: number[]): number[]",
            "const ys = xs.filter((x) => x > 2); return ys.map((y) => y + ys.length);",
            (0, 0),
        ),
        (
            "(xs: number[]): number[][]",
            "const ys = xs.filter((x) => x > 2); return [ys, ys.map((y) => y + 1)];",
            (0, 0),
        ),
        (
            "(xs: number[], g: (x: number) => number): number",
            "return xs.map(g).filter((x) => x > 1).length;",
            (1, 0),
        ),
    ])
}

#[test]
fn a_callback_with_a_name_is_as_the_closure() -> Result<(), String> {
    check(&[
        (
            "(xs: Row[], least: number): number[]",
            "const many = (r: Row): boolean => r.qty > least; return xs.filter(many).map((r) => r.id);",
            (1, 0),
        ),
        // What the closure it stands for captures is read too.
        (
            "(xs: Row[]): number[]",
            "let n = 0; const many = (r: Row): boolean => r.qty > n; \
             return xs.filter(many).map((r) => { n = r.id; return r.id; });",
            (0, 0),
        ),
        // It may be another closure by then.
        (
            "(xs: Row[]): number[]",
            "let many = (r: Row): boolean => r.qty > 2; many = (r) => log(r) > 2; \
             return xs.filter(many).map((r) => log(r));",
            (0, 0),
        ),
        (
            "(xs: Row[], many: (r: Row) => boolean): number[]",
            "return xs.filter(many).map((r) => r.id);",
            (0, 0),
        ),
    ])
}

#[test]
fn a_variable_of_the_callback_itself_is_not_shared() -> Result<(), String> {
    check(&[(
        "(xs: Row[], ids: number[]): number[]",
        "return xs.filter((r) => { const id = r.id; return ids.some((x) => x === id); }) \
         .map((r) => r.qty).filter((q) => q > 1);",
        (2, 0),
    )])
}

#[test]
fn records_are_read_and_made() -> Result<(), String> {
    check(&[
        (
            "(o: Record<string, number>): string",
            "return Object.keys(o).filter((k) => o[k] > 1).map((k) => k + '=' + o[k]).join('&');",
            (2, 0),
        ),
        (
            "(xs: Row[]): number",
            "return xs.map((r) => ({ key: r.name, total: r.qty })).length;",
            (1, 0),
        ),
        // `total` is an `any` here, and comparing it may call a `valueOf`.
        (
            "(xs: Row[]): number",
            "return xs.map((r) => ({ key: r.name, total: r.qty })).filter((r) => r.total > 50).length;",
            (1, 0),
        ),
    ])
}

#[test]
fn only_a_list_of_such_items_is_written() -> Result<(), String> {
    check(&[
        // `out` may be `xs`.
        (
            "(xs: Row[], out: Row[]): void",
            "xs.filter((r) => r.qty > 2).forEach((r) => { out.push(r); });",
            (0, 0),
        ),
        (
            "(xs: Row[]): Row[]",
            "const out: Row[] = []; xs.filter((r) => r.qty > 2).forEach((r) => { out.push(r); }); return out;",
            (1, 1),
        ),
        (
            "(xs: Row[], out: string[]): void",
            "xs.filter((r) => out.length < 2).forEach((r) => { out.push(r.name); });",
            (0, 0),
        ),
        // The loop puts another list in the variable.
        (
            "(xs: Row[]): number",
            "for (const r of xs.filter((r) => r.qty > 2)) { xs = []; } return xs.length;",
            (0, 0),
        ),
    ])
}

#[test]
fn unknown_code_may_run_in_one_of_them() -> Result<(), String> {
    check(&[
        (
            "(xs: number[], g: (x: number) => number): number",
            "return xs.slice().map((x) => g(x)).filter((x) => x > 1).length;",
            (2, 0),
        ),
        // `g` may add to `xs`, which the first method walks as it is by then.
        (
            "(xs: number[], g: (x: number) => number): number",
            "return xs.map((x) => g(x)).filter((x) => x > 1).length;",
            (2, 0),
        ),
        // `Array.from` goes on to the items that its callback adds.
        (
            "(): string",
            "const xs = [1, 2]; \
             return Array.from(xs, (x) => { if (xs.length < 9) xs.push(x); return x; }).join();",
            (0, 0),
        ),
        (
            "(xs: number[]): string",
            "return Array.from(xs, (x) => x * 2).join();",
            (1, 0),
        ),
        // Nobody here gives `f` a `g` that adds to `xs`.
        (
            "(xs: number[], g: (x: number) => number): number",
            "return xs.filter((x) => x > 1).map((x) => g(x)).length;",
            (2, 0),
        ),
        // Here `h` does, and the source is through with `xs` when it calls `g`.
        (
            "(xs: number[], g: (x: number) => number): number",
            "return xs.filter((x) => x > 1).map((x) => g(x)).length; } \
             export function h(ns: number[]): number { \
             return f(ns, (x) => { ns.push(x); return x; });",
            (1, 0),
        ),
    ])
}

#[test]
fn a_record_keyed_by_name_may_be_an_object() -> Result<(), String> {
    let by_name = "Record<string, number>";
    let rows = "xs.filter((r) => r.qty > 1)";
    let sums = format!("const sums: {by_name} = {{}}; for (const r of {rows}) ");
    let takes = format!("(xs: Row[], o: {by_name}): void");
    let gives = format!("(xs: Row[]): {by_name}");
    let keep = "const all: (() => void)[] = [];";
    check(&[
        // `o` may be one of the rows.
        (
            &takes,
            &format!("for (const r of {rows}) o[r.name] = 1;"),
            (0, 0),
        ),
        (
            &takes,
            &format!("const n = o; for (const r of {rows}) n[r.name] = 1;"),
            (0, 0),
        ),
        // `sums` is none of them.
        (
            &gives,
            &format!("{sums} sums[r.name] = r.qty; return sums;"),
            (1, 1),
        ),
        (
            &gives,
            &format!("{sums} sums[r.name] = (sums[r.name] ?? 0) + r.qty; return sums;"),
            (1, 1),
        ),
        (
            &gives,
            &format!(
                "const sums: {by_name} = {{}}; {rows}.forEach((r) => {{ sums[r.name] = 1; }}); return sums;"
            ),
            (1, 1),
        ),
        // Unless it gets another name.
        (
            &takes,
            &format!("{sums} sums[r.name] = 1; xs.push(sums as unknown as Row);"),
            (0, 0),
        ),
        (
            &gives,
            &format!(
                "const sums: {by_name} = {{}}; {keep} all.push(() => {{ sums.a = 1; }}); \
                 for (const r of {rows}) sums[r.name] = 1; all[0](); return sums;"
            ),
            (0, 0),
        ),
    ])
}
