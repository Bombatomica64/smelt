//! Which index keys and settled reads move, and which only look final, on
//! lowered TypeScript. The same shapes run against Node in the `index_keys`
//! parity fixture of `smelt-transpiler`.

use super::super::testing::{dump_of_f, optimized};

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

/// The closure reads its capture whenever it runs, here after the write.
#[test]
fn a_captured_key_stays() {
    assert_keys(
        "export function f(r: Record<string, string>, n: number): () => string { const k = name(n); const g = () => k + \"!\"; r[k] = \"v\"; return g; }\n",
        &["copy"],
    );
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
