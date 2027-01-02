//! Which unread assignments go and which stay, on lowered TypeScript. The same
//! shapes run against Node in the `unread_values` parity fixture of
//! `smelt-transpiler`.

use crate::testing::{dump_of_f, optimized};

use smelt_hir::{BinOp, FileId, Language, Span, SymbolInterner, Type, TypeInterner};

use super::{Effects, StoredFields, is_valid_regexp};
use crate::{
    BodyOwner, Constant, FuncId, LocalDecl, LocalId, LocalInit, LocalKind, Operand, Place, Rvalue,
};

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

/// A draw moves the generator (`hidden(random)` in the op table), read or not.
#[test]
fn a_draw_stays() {
    for body in ["Math.random();", "const v = Math.random();"] {
        let source = format!("export function f(): number {{ {body} return 1; }}\n");
        assert_kept(&source, "= numeric_random", true);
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

/// The name of a constant, or of a value that is itself not built, names
/// nothing the program computes.
#[test]
fn a_named_constant_goes() {
    for value in ["5", "[1, 2]", "{ a: 1 }", "\"a\" + 1"] {
        assert_kept(
            &format!("export function f(): number {{ const limit = {value}; return 1; }}\n"),
            " = ",
            false,
        );
    }
}

/// Asserts that the unread statements `body` leave an assignment in `f` exactly
/// when `kept`.
#[track_caller]
fn assert_body_kept(body: &str, kept: bool) {
    assert_kept(
        &format!(
            "class Box {{ constructor(public n: number) {{}} valueOf(): number {{ return this.n; }} }}\nexport function f(xs: string[], n: number, s: string, r: any, b: Box, big: bigint, sym: symbol, m?: string): number {{ {body} return 1; }}\n"
        ),
        " = ",
        kept,
    );
}

/// A list, tuple, record, map or set goes with the parts it was built from.
#[test]
fn a_literal_of_values_that_fit_goes() {
    for body in [
        "const t = [n, 2];",
        "const t = [xs, [s]];",
        "const t: [number, string] = [n, s];",
        "const t: Record<string, number> = { a: n };",
        "const t = new Map([[s, n]]);",
        "const t = new Set([s, \"b\"]);",
        "const t: (string | undefined)[] = [s];",
        "const t: (string | number)[] = [s, n];",
        "const t: unknown[] = [s, n];",
    ] {
        assert_body_kept(body, false);
    }
}

/// An item a call, an element read or a conversion computes keeps its literal's
/// computation: an erased value read as a string throws when it is none.
#[test]
fn a_literal_that_computes_an_item_keeps_the_computation() {
    for body in [
        "const t = [r.name];",
        "const t = [xs[0]];",
        "const t: string[] = [r];",
        "const t: Record<string, string> = { a: r };",
        "const t = [r()];",
        "const t = [new Box(1)];",
        "const t = new Map<string, string>([[s, r]]);",
    ] {
        assert_body_kept(body, true);
    }
}

/// A copy of a list goes; the spread of a value that may not be iterable stays.
#[test]
fn a_spread_list_goes() {
    for body in [
        "const t = [...xs];",
        "const t = [...xs, ...xs];",
        "const t = new Set(xs);",
        "const t = new Set([...xs, s, ...xs]);",
    ] {
        assert_body_kept(body, false);
    }
    for body in [
        "const t = [...r];",
        "const t = [...xs, ...r];",
        "const t = new Set(r);",
    ] {
        assert_body_kept(body, true);
    }
}

/// Operators, dates and symbols of primitives go; a bigint division, a symbol
/// turned into text and an object's `valueOf` can throw or run source code.
#[test]
fn an_operator_on_primitives_goes() {
    for body in [
        "const t = n * 2 - n;",
        "const t = s + n;",
        "const t = `${s}-${s}`;",
        "const t = -n;",
        "const t = n < 2;",
        "const t = new Date(n);",
        "const t = Symbol(s);",
    ] {
        assert_body_kept(body, false);
    }
    for body in [
        "const t = big / big;",
        "const t = big % big;",
        "const t = big ** big;",
        "const t = big + 1n;",
        "const t = 1n / 0n;",
        "const t = (big as any) + n;",
        "const t = -big;",
        "const t = r + n;",
        "const t = r * 2;",
        "const t = r < n;",
        "const t = new Date(r);",
    ] {
        assert_body_kept(body, true);
    }
}

/// A regex whose constant pattern compiles goes; `new RegExp` throws a
/// `SyntaxError` for a bad pattern or bad flags.
#[test]
fn a_valid_regexp_goes() {
    for body in ["const t = /a+/g;", "const t = new RegExp(\"^a\", \"u\");"] {
        assert_body_kept(body, false);
    }
    for body in ["const t = new RegExp(\"[\");", "const t = new RegExp(s);"] {
        assert_body_kept(body, true);
    }
    let text = |value: &str| Operand::Const(Constant::String(value.to_owned()));
    assert!(is_valid_regexp(&[text("^(?<year>\\d{4})$"), text("gu")]));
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
}

/// An unread closure goes with its table entry, and with the closures only it
/// builds; the ones that are built keep working ids.
#[test]
fn an_unread_closure_leaves_the_table() {
    let mir = optimized(
        "export function f(s: string): string { const unused = () => () => s + \"u\"; const read = () => s + \"r\"; return read(); }\n",
    );
    assert_eq!(mir.closures.len(), 1, "{}", dump_of_f(&mir));
    assert_body_kept("const t = () => r();", false);
}

/// A closure that reads a binding before it is bound is only made, but the
/// binding's own check needs it bound, so its construction stays.
#[test]
fn a_literal_of_a_binding_read_too_early_stays() {
    assert_body_kept(
        "const h = () => late; const t = [late]; let late = \"a\"; h();",
        true,
    );
}

/// Python asks a key for its hash and an operand for its operator, either of
/// which can raise; JavaScript does neither to the same values. A bigint
/// constant divides by zero in a `RangeError`.
#[test]
fn python_hashes_and_operators_stay() {
    let mut types = TypeInterner::default();
    let int = types.intern(Type::Int);
    let ints = types.intern(Type::List(int));
    let set = types.intern(Type::Set(ints));
    let locals: Vec<LocalDecl> = [int, ints, set]
        .into_iter()
        .map(|ty| LocalDecl {
            ty,
            kind: LocalKind::Temp,
            span: Span::new(FileId(0), 0, 0),
            init: LocalInit::Definite,
        })
        .collect();
    let symbols = SymbolInterner::default();
    let fields = StoredFields::of(&[], &[], &[]);
    let goes = |language: Language, dest: u32, value: &Rvalue| {
        let effects = Effects {
            types: &types,
            symbols: &symbols,
            captures: &[],
            fields: &fields,
            locals: &locals,
            language,
            owner: BodyOwner::Function(FuncId(0)),
        };
        effects.none(LocalId(dest), value)
    };
    let read = |local: u32| Operand::Copy(Place::Local(LocalId(local)));
    let divide = |by: Operand| Rvalue::Binary {
        op: BinOp::Div,
        lhs: read(0),
        rhs: by,
    };
    let set_of_lists = Rvalue::Set(vec![read(1)]);
    let zero = divide(Operand::Const(Constant::Int(0)));
    for value in [(2, &set_of_lists), (0, &zero)] {
        assert!(goes(Language::TypeScript, value.0, value.1), "{value:?}");
        assert!(!goes(Language::Python, value.0, value.1), "{value:?}");
    }
    let bigint = divide(Operand::Const(Constant::BigInt("0".to_owned())));
    assert!(!goes(Language::TypeScript, 0, &bigint));
}
