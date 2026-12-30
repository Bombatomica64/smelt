//! Which index keys and settled reads move, and which only look final, on
//! lowered TypeScript. The same shapes run against Node in the `index_keys`
//! parity fixture of `smelt-transpiler`.

use crate::testing::{dump_of_f, optimized};

/// What the program under test calls: a key it computes, and a call that throws.
const HELPERS: &str = "function name(n: number): string { return \"k\" + n; }\nfunction fail(): void { throw new Error(\"no\"); }\n";

/// Asserts how `f` of `source` reads its index keys (`%0[copy %1]`), in the
/// order of the dump.
#[track_caller]
fn assert_keys(source: &str, expected: &[&str]) {
    let dump = dump_of_f(&optimized(&format!("{HELPERS}{source}")));
    let keys: Vec<&str> = dump
        .match_indices('[')
        // A list or a closure's captures follow a space.
        .filter(|(at, _)| !dump.get(..*at).is_some_and(|before| before.ends_with(' ')))
        .filter_map(|(at, _)| dump.get(at.saturating_add(1)..))
        .filter_map(|rest| rest.split(' ').next())
        .filter(|word| matches!(*word, "copy" | "move"))
        .collect();
    assert_eq!(keys, expected, "{source}\n{dump}");
}

/// The key of a read, and the key of a write.
#[test]
fn a_key_nothing_reads_later_moves() {
    assert_keys(
        "export function f(r: Record<string, string>, k: string): string { return r[k]; }\n",
        &["move"],
    );
    assert_keys(
        "export function f(r: Record<string, string>, k: string): void { r[k] = \"v\"; }\n",
        &["move"],
    );
}

/// The write reads the key again.
#[test]
fn a_key_a_later_statement_reads_stays() {
    assert_keys(
        "export function f(r: Record<string, string>, k: string): string { const v = r[k]; return v + k; }\n",
        &["copy"],
    );
}

/// One statement gives no order in which its reads can move.
#[test]
fn a_key_read_twice_in_a_statement_stays() {
    assert_keys(
        "export function f(r: Record<string, string>, k: string): void { r[k] = k; }\n",
        &["copy"],
    );
}

/// The next turn of the loop reads it again.
#[test]
fn a_key_the_next_turn_reads_stays() {
    assert_keys(
        "export function f(r: Record<string, string>, k: string, n: number): string { let out = \"\"; for (let i = 0; i < n; i++) { out = r[k]; } return out; }\n",
        &["copy"],
    );
}

/// The call throws, and the handler or the `finally` reads the key.
#[test]
fn a_key_a_handler_reads_stays() {
    for handler in ["catch { console.log(k); }", "finally { console.log(k); }"] {
        assert_keys(
            &format!(
                "export function f(r: Record<string, string>, k: string): void {{ try {{ r[k] = \"v\"; fail(); }} {handler} }}\n"
            ),
            &["copy"],
        );
    }
}

/// The closure has the key for itself.
#[test]
fn a_captured_key_moves() {
    assert_keys(
        "export function f(r: Record<string, string>, n: number): () => string { const k = name(n); const g = () => k + \"!\"; r[k] = \"v\"; return g; }\n",
        &["move"],
    );
}

/// The closure and the body share the key: one of them assigns it once the
/// closure is made.
#[test]
fn a_captured_key_that_changes_stays() {
    for change in ["k = name(n); r[k] = \"v\";", "g(); r[k] = \"v\";"] {
        assert_keys(
            &format!(
                "export function f(r: Record<string, string>, n: number): () => string {{ let k = name(n); const g = () => {{ {} return k + \"!\"; }}; {change} return g; }}\n",
                if change.starts_with('g') {
                    "k += \"x\";"
                } else {
                    ""
                }
            ),
            &["copy"],
        );
    }
}

/// What the closures made in `f` with the body `body` get of its variable `k`.
fn captured(body: &str) -> Vec<String> {
    let dump = dump_of_f(&optimized(&format!(
        "declare function name(n: number): string;\nexport function f(n: number): unknown {{ {body} }}\n"
    )));
    dump.split(" = closure ")
        .skip(1)
        .filter_map(|made| made.split_once('['))
        .filter_map(|(_, captures)| captures.split_whitespace().next())
        .map(str::to_owned)
        .collect()
}

/// The last closure takes the variable, also one the closures write.
#[test]
fn the_last_closure_takes_what_it_captures() {
    assert_eq!(captured("const k = name(n); return () => k;"), ["move"]);
    assert_eq!(
        captured("const k = name(n); const a = () => k; const b = () => k + k; return [a, b];"),
        ["copy", "move"]
    );
    assert_eq!(
        captured(
            "let k = name(n); const a = () => { k += \"x\"; }; const b = () => k; return [a, b];"
        ),
        ["copy", "move"]
    );
}

/// The body reads the variable again, in the next turn or by its own name, or
/// assigns it.
#[test]
fn a_closure_copies_what_the_body_still_uses() {
    for body in [
        "const k = name(n); const g = () => k; return [g, k];",
        "const k = name(n); const all: unknown[] = []; for (const m of [1, 2]) { all.push(() => k); } return all;",
        "let k = name(n); const g = () => k; k = \"x\"; return g;",
    ] {
        assert_eq!(captured(body), ["copy"], "{body}");
    }
}

/// A captured variable the call can write is read before the call
/// ([`crate::opt::CapturedOperands`]). That read's value is used once.
#[test]
fn a_read_settled_before_a_call_moves() {
    let dump = dump_of_f(&optimized(
        "export function f(): string { let s = \"a\"; const step = (x: string): string => { s = x + \"b\"; return s; }; const out = step(s); return out + s; }\n",
    ));
    let settled = dump
        .lines()
        .find_map(|line| line.trim().strip_suffix(" = copy %1"))
        .map(|held| format!("move {held}"));
    assert!(
        settled.is_some_and(|read| dump.contains(&read)),
        "the call reads the value it was given by a move:\n{dump}"
    );
}
