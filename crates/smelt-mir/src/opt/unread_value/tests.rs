//! Which unread assignments go and which stay, on lowered TypeScript. The same
//! shapes run against Node in the `unread_values` parity fixture of
//! `smelt-transpiler`.

use super::super::testing::{dump_of_f, optimized};

/// Asserts that `f` of `source` contains `text` exactly when `kept`.
#[track_caller]
fn assert_kept(source: &str, text: &str, kept: bool) {
    let dump = dump_of_f(&optimized(source));
    assert_eq!(dump.contains(text), kept, "{source}\n{dump}");
}

/// A copy, a stored field, a length and a strict test do nothing else.
#[test]
fn a_value_that_only_loads_goes() {
    for body in [
        "const t = xs;",
        "const t = xs; const u = t;",
        "const n = xs.length;",
        "const n = xs.length; const m = n;",
        "const n = xs === ys;",
        "const v = a.items;",
        "const v = r === xs;",
        "let t = xs; t = ys;",
    ] {
        assert_kept(
            &format!(
                "class A {{ items: string[] = []; }}\nexport function f(xs: string[], ys: string[], a: A, r: any): number {{ {body} return 1; }}\n"
            ),
            " = ",
            false,
        );
    }
}

/// A getter runs when its property is read, whichever class has it.
#[test]
fn a_field_some_getter_answers_stays() {
    let source = |other: &str| {
        format!(
            "class A {{ items: string[] = []; }}\n{other}\nexport function f(a: A): number {{ const v = a.items; return 1; }}\n"
        )
    };
    assert_kept(
        &source("class B { items: string[] = []; }"),
        ".field",
        false,
    );
    assert_kept(
        &source("class B { get items(): string[] { return []; } }"),
        ".field",
        true,
    );
    assert_kept(
        "class B { get items(): string[] { return []; } }\nexport function f(b: B): number { const v = b.items; return 1; }\n",
        ".field",
        true,
    );
}

/// So does a getter, or a proxy, behind a value whose shape is not known, and
/// an operation with an effect.
#[test]
fn a_value_that_can_run_code_or_throw_stays() {
    for (body, text) in [
        ("const v = r.name;", "= copy %0.field"),
        ("const v = d[\"name\"];", "= copy %1["),
        ("const v = r == s;", "=="),
        ("const v = g();", "= closure_call"),
        ("const v = xs[0];", "= copy %4["),
        ("const v = m!;", "= present move %5"),
        (
            "const h = () => late; const v = late; let late = \"a\"; h();",
            "%8 = copy %7",
        ),
    ] {
        assert_kept(
            &format!(
                "export function f(r: any, d: Record<string, unknown>, s: unknown, g: () => string, xs: string[], m?: string): number {{ {body} return 1; }}\n"
            ),
            text,
            true,
        );
    }
}

/// A type parameter can stand for an object with a `valueOf` too.
#[test]
fn a_loose_test_of_a_type_parameter_stays() {
    assert_kept(
        "export function f<T>(a: T, b: T): number { const v = a == b; return 1; }\n",
        "==",
        true,
    );
}

/// The first assignment declares the binding the branches write.
#[test]
fn a_declaration_written_again_stays() {
    assert_kept(
        "export function f(a: string, b: string, c: string, pick: boolean): string { let s = a; if (pick) { s = b; } else { s = c; } return s; }\n",
        "= move %0",
        true,
    );
}

/// A handler reads what the `try` had written when the call threw.
#[test]
fn a_value_a_handler_reads_stays() {
    let source = |handler: &str| {
        format!(
            "export function f(a: string, b: string, c: string, g: () => void): string {{ let s = a; try {{ s = b; g(); s = c; }} {handler} return s; }}\n"
        )
    };
    for handler in [
        "catch { return s; }",
        "finally { console.log(s); }",
        "catch { s = s + \"!\"; }",
    ] {
        assert_kept(&source(handler), "= move %1", true);
    }
}

/// A closure reads its capture whenever it runs, and a loop its last value.
#[test]
fn a_value_read_out_of_sequence_stays() {
    assert_kept(
        "export function f(a: string, b: string): string { let s = a; const h = () => s; s = b; return h(); }\n",
        "= move %1",
        true,
    );
    assert_kept(
        "export function f(xs: string[], a: string): string { let last = a; for (const x of xs) { if (last === \"stop\") { return x; } last = x; } return a; }\n",
        "%2 = move %3",
        true,
    );
}

/// Only one branch converts, or names a call's result, and it keeps the other's
/// write.
#[test]
fn the_writes_of_one_local_stay_together() {
    for (params, value) in [
        ("r: unknown, d: Date", "r || d"),
        ("r: string, p: boolean", "p ? r : ask()"),
    ] {
        assert_kept(
            &format!(
                "function ask(): string {{ console.log(\"asked\"); return \"yes\"; }}\nexport function f({params}): number {{ const v = {value}; return 1; }}\n"
            ),
            "= move %0\n",
            true,
        );
    }
}

/// The name of a call's result says what the call was for.
#[test]
fn a_named_result_stays() {
    assert_kept(
        "function ask(): string { console.log(\"asked\"); return \"yes\"; }\nexport function f(): number { const answer = ask(); return 1; }\n",
        "%0 = move %1",
        true,
    );
}

/// Also when the binding is read, but not after it takes that result.
#[test]
fn a_named_result_written_over_stays() {
    assert_kept(
        "function ask(): string { console.log(\"asked\"); return \"yes\"; }\nexport function f(): string { let last = \"a\"; console.log(last); last = ask(); last = \"b\"; return last; }\n",
        "= move",
        true,
    );
}

/// A named constant is a declaration.
#[test]
fn a_named_constant_stays() {
    for (value, text) in [("5", "= 5"), ("[1, 2]", "%0 = [")] {
        assert_kept(
            &format!("export function f(): number {{ const limit = {value}; return 1; }}\n"),
            text,
            true,
        );
    }
}
