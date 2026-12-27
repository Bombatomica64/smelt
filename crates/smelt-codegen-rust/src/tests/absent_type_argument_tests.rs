//! Generic bodies at the types a call can give their parameter, the ones that
//! hold `null` or `undefined` above all.
//!
//! Whether a `T` can be absent itself follows from what the calls of the program
//! give it, and a body asks an absent `T` through the erased runtime. So the
//! plan must know the first before it chooses the second: a body tested at
//! `number` alone says nothing about `number | null`. The programs here have
//! no other use of the runtime, which would hide one the plan missed.

use super::*;
use crate::emit_source;

/// Generic declarations, each with a call of them: `$T` is the type argument,
/// `$V` a value of it and `$D` another one.
const BODIES: &[(&str, &str)] = &[
    (
        "function h<T>(xs: readonly T[]): T | null { return xs.length ? xs[0]! : null; }
function f<T>(xs: readonly T[], d: T): T { return h(xs) ?? d; }",
        "f<$T>([$V], $D)",
    ),
    (
        "function h<T>(xs: readonly T[]): T | undefined { return xs[0]; }
function f<T>(xs: readonly T[], d: T): T { return h(xs) ?? d; }",
        "f<$T>([$V], $D)",
    ),
    (
        "function h<T>(xs: readonly T[]): T | null { return xs.length ? xs[0]! : null; }
function f<T>(xs: readonly T[], d: T): T { const v = h(xs); return v === null ? d : v; }",
        "f<$T>([$V], $D)",
    ),
    (
        "function f<T>(xs: readonly T[], d: T): T { const v = xs[0]; return v === undefined ? d : v; }",
        "f<$T>([$V], $D)",
    ),
    (
        "function f<T>(xs: readonly T[], d: T): T { const v = xs[0]; return v == null ? d : v; }",
        "f<$T>([$V], $D)",
    ),
    (
        "interface B<T> { v?: T }
function f<T>(xs: readonly T[], d: T): T { const b: B<T> = { v: xs[0] }; return b.v ?? d; }",
        "f<$T>([$V], $D)",
    ),
    (
        "class C<T> { v: T | null = null; set(x: T): this { this.v = x; return this; } or(d: T): T { return this.v ?? d; } }
function f<T>(xs: readonly T[], d: T): T { return new C<T>().set(xs[0]!).or(d); }",
        "f<$T>([$V], $D)",
    ),
    (
        r#"function f<T>(xs: readonly T[], d: T): T { const m = new Map<string, T>(); m.set("a", xs[0]!); return m.get("a") ?? d; }"#,
        "f<$T>([$V], $D)",
    ),
    (
        r#"function f<T>(xs: readonly T[]): boolean { const m = new Map<string, T>(); m.set("a", xs[0]!); return m.has("a") && m.get("a") === xs[0]; }"#,
        "f<$T>([$V])",
    ),
    (
        "function f<T>(r: Record<string, T>, k: string, d: T): T { return r[k] ?? d; }",
        r#"f<$T>({ a: $V }, "a", $D)"#,
    ),
    (
        "function f<T>(xs: readonly T[], d: T): T { return xs.find(() => true) ?? d; }",
        "f<$T>([$V], $D)",
    ),
    (
        "function u<T, R>(x: T | null, k: (x: T) => R): R | null { return x === null ? null : k(x); }
function f<T>(xs: readonly T[], d: T): T { return u(xs[0]!, (x) => x) ?? d; }",
        "f<$T>([$V], $D)",
    ),
    (
        "function g<T>(x?: T | null): T | null { return x ?? null; }
function f<T>(xs: readonly T[], d: T): T { return g(xs[0]) ?? d; }",
        "f<$T>([$V], $D)",
    ),
    (
        "function f<T>(xs: readonly T[], d: T): T { return xs.length > 1 ? f(xs.slice(1), d) : xs[0] ?? d; }",
        "f<$T>([$V], $D)",
    ),
    (
        "function f<T>(d: T, x: T = d): T { return x; }",
        "f<$T>($D, $V)",
    ),
    (
        "function f<T>(o: { v?: T }, d: T): T { const { v = d } = o; return v; }",
        "f<$T>({ v: $V }, $D)",
    ),
    (
        "function f<T>(xs: readonly T[], d: T): T { return xs[0] || d; }",
        "f<$T>([$V], $D)",
    ),
    (
        r#"function f<T>(x: T): string { return x ? "yes" : "no"; }"#,
        "f<$T>($V)",
    ),
    (
        "function f<T>(x: T): string { return typeof x; }",
        "f<$T>($V)",
    ),
    (
        "function f<T>(x: T): string { return JSON.stringify([x]); }",
        "f<$T>($V)",
    ),
    (
        "function f<T>(xs: readonly T[]): number { return xs.filter((x) => x != null).length; }",
        "f<$T>([$V])",
    ),
    (
        "function f<T>(xs: readonly T[]): NonNullable<T>[] { return xs.filter((x): x is NonNullable<T> => x != null); }",
        "f<$T>([$V])",
    ),
    (
        "function f<T>(xs: readonly T[], d: T): boolean { return xs.includes(d); }",
        "f<$T>([$V], $V)",
    ),
    (
        "function f<T>(a: T, b: T): boolean { return a === b; }",
        "f<$T>($V, $V)",
    ),
    (
        "function f<T>(xs: readonly T[], d: T): T { const g = (): T => xs[0] ?? d; return g(); }",
        "f<$T>([$V], $D)",
    ),
    (
        "function f<T>(xs: readonly T[]): T | undefined { return xs.at(-1); }",
        "f<$T>([$V])",
    ),
    (
        "function f<T>(xs: readonly T[], d: T): T { const c = [...xs]; return c.pop() ?? d; }",
        "f<$T>([$V], $D)",
    ),
    (
        "function f<T>(xs: readonly T[], d: T): T { let v: T | undefined = xs[0]; v ??= d; return v; }",
        "f<$T>([$V], $D)",
    ),
    (
        "function f<T>(xs: readonly T[], k: (x: T) => T | undefined, d: T): T { return k(xs[0]!) ?? d; }",
        "f<$T>([$V], (x) => x, $D)",
    ),
    (
        "function f<T>(p: [T, T]): T { return p[0] ?? p[1]; }",
        "f<$T>([$V, $D])",
    ),
    (
        "function f<T>(xs: readonly T[], d: T): T { const v = [...new Set(xs)][0]; return v ?? d; }",
        "f<$T>([$V], $D)",
    ),
    (
        "function f<T>(xs: readonly T[], d: T): T { return xs.reduce((a, b) => a ?? b, d); }",
        "f<$T>([$V], $D)",
    ),
];

/// Type arguments, each with two values.
const ARGUMENTS: &[(&str, &str, &str)] = &[
    ("number", "3", "7"),
    ("number | null", "null", "7"),
    ("number | undefined", "undefined", "7"),
    ("number | null | undefined", "null", "7"),
    ("string | number | null", "null", "7"),
    ("{ k: number } | null", "null", "{ k: 1 }"),
    ("number[] | null", "null", "[1]"),
    ("(() => number) | null", "null", "() => 1"),
    ("[number, string] | null", "null", r#"[1, "a"]"#),
    ("boolean | null", "null", "true"),
];

/// Every body at every type argument is planned with the runtime it is written
/// with. The emitter refuses a program it was not planned for.
#[test]
fn a_body_is_planned_for_the_type_arguments_it_is_given() {
    let mut wrong = Vec::new();
    for (declarations, call) in BODIES {
        for (argument, value, other) in ARGUMENTS {
            let given = call
                .replace("$T", argument)
                .replace("$V", value)
                .replace("$D", other);
            let program = format!("{declarations}\nconsole.log({given});\n");
            let mut ctx = HirCtx::new();
            let lowered = to_hir(&program, FileId(0), &mut ctx);
            assert!(lowered.is_ok(), "{lowered:?}\n{program}");
            let Ok(mut mir) = smelt_mir::lower_hir(&ctx.krate) else {
                panic!("the program lowers:\n{program}");
            };
            smelt_mir::opt::optimize(&mut mir);
            if let Err(error) = emit_source(&mir) {
                wrong.push(format!("{error}\n{program}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
