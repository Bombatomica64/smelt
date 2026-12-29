//! Which reads of a field or a tuple item take it out, and which leave it, on
//! lowered TypeScript. The same shapes run against Node in the `given_up_parts`
//! parity fixture of `smelt-transpiler`.

use std::collections::HashSet;

use smelt_hir::Symbol;

use super::References;
use crate::Mir;
use crate::sharing::Facts;
use crate::testing::{dump_of_f, fail, optimized};

/// What the program under test calls: a pair and a record of its own, and a
/// call that throws.
const HELPERS: &str = "type Line = { name: string; tags: string[] };\n\
    function pair(): [string, string] { return [\"a\", \"b\"]; }\n\
    function line(): Line { return { name: \"n\", tags: [\"t\"] }; }\n\
    function fail(text: string): void { throw new Error(text); }\n";

/// The program `source`, an application, where the answer has moved the parts.
fn given_up(source: &str) -> Mir {
    let mut mir = optimized(source);
    let none: HashSet<Symbol> = HashSet::new();
    let found = References::of(&mir, &none, false, &Facts::of(&mir, &none));
    found
        .unwrap_or_else(|| fail("no answer".to_owned()))
        .give_up_parts(&mut mir);
    mir
}

/// Asserts how `f` of `source` reads parts of its variables (`tuple_index move %0, 1`
/// and `copy %0.field1`), in the order of the dump.
#[track_caller]
fn assert_parts(source: &str, expected: &[&str]) {
    let dump = dump_of_f(&given_up(&format!("{HELPERS}{source}")));
    let words: Vec<&str> = dump.split([' ', '(', '\n']).collect();
    let parts: Vec<&str> = words
        .windows(3)
        .filter_map(|near| match near {
            ["tuple_index", how, _] => Some(*how),
            [before, how @ ("copy" | "move"), place]
                if *before != "tuple_index" && place.contains(".field") =>
            {
                Some(*how)
            }
            _ => None,
        })
        .collect();
    assert_eq!(parts, expected, "{source}\n{dump}");
}

/// Each part is read once, and the other one later. `console.log` only looks at one,
/// where it is.
#[test]
fn parts_nothing_reads_later_move() {
    assert_parts(
        "export function f(): string { const p = pair(); const a = p[0]; console.log(a); return a + p[1]; }\n",
        &["move", "move"],
    );
    assert_parts(
        "export function f(): string[] { const r = line(); const tags = r.tags; console.log(r.name); return tags; }\n",
        &["move", "copy"],
    );
}

/// The next turn reads it again; past the loop nothing does.
#[test]
fn a_part_the_next_turn_reads_stays() {
    assert_parts(
        "export function f(n: number): string { const p = pair(); let out = \"\"; for (let i = 0; i < n; i++) { const a = p[0]; out += a; } return out + p[1]; }\n",
        &["copy", "move"],
    );
}

/// Each turn gives the variable a new pair before the next one reads it.
#[test]
fn a_part_written_again_moves() {
    assert_parts(
        "export function f(n: number): string { let p = pair(); for (let i = 0; i < n; i++) { const a = p[0]; console.log(a); p = pair(); } return \"\"; }\n",
        &["move"],
    );
}

/// The call throws, and the handler or the `finally` reads the part.
#[test]
fn a_part_a_handler_reads_stays() {
    for handler in [
        "catch { console.log(p[0]); }",
        "finally { console.log(p[0]); }",
    ] {
        let dump = dump_of_f(&given_up(&format!(
            "{HELPERS}export function f(): void {{ const p = pair(); try {{ fail(p[0]); }} {handler} }}\n"
        )));
        let first = dump.split("tuple_index ").nth(1);
        assert!(first.is_some_and(|read| read.starts_with("copy")), "{dump}");
    }
}

/// The closure has the pair for itself, so the read of the whole is the last one.
#[test]
fn a_captured_variable_is_given_up_to_the_last_read_of_a_part() {
    assert_parts(
        "export function f(): () => string { const p = pair(); const g = () => p[0] + p[1]; console.log(p[0]); return g; }\n",
        &["move"],
    );
}

/// The whole pair is handed on after the first read, and before the second.
#[test]
fn a_read_of_the_whole_is_a_read_of_each_part() {
    assert_parts(
        "function keep(p: [string, string]): void { console.log(p); }\nexport function f(): string { const p = pair(); console.log(p[0]); keep(p); return p[1]; }\n",
        &["copy", "move"],
    );
}

/// One statement gives no order in which its reads can move.
#[test]
fn a_part_read_twice_in_a_statement_stays() {
    assert_parts(
        "export function f(): string { const r = line(); return r.name + r.name; }\n",
        &["copy", "copy"],
    );
}

/// The function it calls is a member of the record, which it may read.
#[test]
fn a_function_called_in_its_record_reads_the_whole() {
    assert_parts(
        "type Step = { run: (n: number) => number; name: string };\nexport function f(step: Step): string { const name = step.name; console.log(step.run(1)); return name; }\n",
        &["copy", "copy"],
    );
}

/// A getter has the whole object, and the subclass may be what the name holds.
#[test]
fn a_part_a_getter_can_answer_stays() {
    assert_parts(
        "class A { constructor(public name: string, public tag: string) {} }\nclass B extends A { get name(): string { return this.tag; } set name(v: string) {} }\nexport function f(a: A): string { const name = a.name; return name + a.tag; }\n",
        &["copy", "copy"],
    );
}

/// The list is pushed to and put back. It is one handle, so nothing has to write
/// it back, and the record that is returned needs it.
#[test]
fn a_part_that_is_put_back_stays() {
    assert_parts(
        "type Box<T> = { items: T[]; label: string };\nexport function f<T>(r: Box<T>, item: T): Box<T> { r.items.push(item); return r; }\n",
        &["copy"],
    );
}

/// The first name still refers to the part when the second one is given it.
#[test]
fn a_part_another_reference_needs_stays() {
    assert_parts(
        "export function f(): number { const r: Line = { name: \"n\", tags: [\"t\"] }; const a = r.tags; const b = r.tags; console.log(b); return a.length; }\n",
        &["copy", "copy"],
    );
}

/// The generated code reads the list where the program does, not again through the
/// record where the program reads the element.
#[test]
fn a_part_whose_element_is_read_moves() {
    assert_parts(
        "type Steps = { all: { run: (n: number) => number }[]; name: string };\nfunction steps(): Steps { return { all: [{ run: (n) => n }], name: \"n\" }; }\nexport function f(): number { const r = steps(); return r.all[0]!.run(1); }\n",
        &["move", "copy"],
    );
}

/// `+` grows the text on its left.
#[test]
fn a_text_that_grows_moves() {
    assert_parts(
        "export function f(): string { const r = line(); return r.name + r.tags[0]!; }\n",
        &["copy", "move"],
    );
}
