//! Which optional parameters count as asserted, on TypeScript lowered through
//! the real frontend and MIR pipeline.

use serde_json::Value;
use smelt_frontend_ts::{HirCtx, to_hir};
use smelt_hir::FileId;

use super::AssertedOptionals;
use crate::{BodyOwner, LocalId, lower_hir, opt};

/// The shared cases, which `AnTT` checks against its model of the rule.
const CASES: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../proofs/cases/presence.json"
));

/// Which of `f`'s two optional parameters count as asserted.
#[derive(Debug, PartialEq, Eq)]
struct Asserted {
    /// `v: T | null`.
    v: bool,
    /// `u: T | undefined`.
    u: bool,
    /// `w?: T | null`.
    w: bool,
}

/// Whether `body`, of a function `f` over `v: T | null`, `u: T | undefined`
/// and `other: T`, asserts `v`, `u` and `w` present without proof.
fn asserted(body: &str) -> Result<Asserted, String> {
    asserted_in(&format!(
        "declare function use(x: unknown): void;\n\
         function again<T>(x: T | null): T | null {{ return x; }}\n\
         export function f<T extends object>(v: T | null, u: T | undefined, other: T, w?: T | null): T {{ {body} }}\n"
    ))
}

/// A body that keeps what `step` takes from a parameter. It runs `step` twice:
/// a value taken once is returned as it is, with no read of its own.
fn in_a_loop(step: &str) -> String {
    format!("let kept: T = other; for (let i = 0; i < 2; i++) {{ {step} }} return kept;")
}

/// Which parameters of the function `f` of `source` count as asserted.
fn asserted_in(source: &str) -> Result<Asserted, String> {
    let mut ctx = HirCtx::new();
    to_hir(source, FileId(0), &mut ctx)
        .map_err(|error| format!("HIR lowering failed: {error:?}"))?;
    let mut mir =
        lower_hir(&ctx.krate).map_err(|errors| format!("MIR lowering failed: {errors:?}"))?;
    opt::optimize(&mut mir);
    let function = mir
        .functions
        .iter()
        .find(|function| mir.symbols.get(function.name) == Some("f"))
        .ok_or("no function `f`")?;
    let facts = AssertedOptionals::compute(&mir);
    let of = |index: usize| {
        function
            .params
            .get(index)
            .is_some_and(|param| facts.contains(BodyOwner::Function(function.id), *param))
    };
    // What one strict test leaves of `w` is read through a temporary.
    let is_other = |local: &LocalId| !function.params.iter().take(2).any(|param| param == local);
    let w = (0..function.locals.len())
        .filter_map(|index| u32::try_from(index).ok().map(LocalId))
        .filter(is_other)
        .any(|local| facts.contains(BodyOwner::Function(function.id), local));
    Ok(Asserted {
        v: of(0),
        u: of(1),
        w,
    })
}

/// Reads a presence test proves, in every shape a narrowing takes.
#[test]
fn a_tested_read_is_not_asserted() {
    for body in [
        "return v === null ? other : v;",
        "if (v === null) return other; return v;",
        "if (v !== null) { return v; } return other;",
        "if (v == null) { throw new Error('x'); } const w = v; return w;",
        "if (v == undefined) { return other; } return v;",
        "return v ? v : other;",
        "if (!v) return other; return v;",
        "return v !== null && u !== undefined ? v : other;",
        "return v !== null && u !== undefined ? u : other;",
        "if (v === null || u === undefined) return other; return u;",
        "const missing = v === null; if (missing) return other; return v;",
        "for (let i = 0; i < 3; i++) { if (v === null) continue; return v; } return other;",
        "try { if (v === null) return other; use(1); return v; } catch { return other; }",
        "return w instanceof Map ? w : other;",
        "return w ? w : other;",
        "if (w == null) return other; return w;",
        "if (w === null || w === undefined) return other; return w;",
        "return v instanceof Map ? v : other;",
        "if (!(v instanceof Date)) return other; return v;",
        "return Array.isArray(v) ? v : other;",
        "if (typeof v === 'function') return v; return other;",
    ] {
        let nothing = Asserted {
            v: false,
            u: false,
            w: false,
        };
        assert_eq!(asserted(body), Ok(nothing), "{body}");
    }
}

/// Reads nothing proves, or that a write or the wrong test leaves unproven.
#[test]
fn an_untested_read_is_asserted() {
    for body in [
        "return v!;",
        "return v as T;",
        "if (v === null) use(1); return v as T;",
        "if (v !== null) return other; return v as T;",
        "if (v !== null) { v = again(v); return v!; } return other;",
        "if (v === null) return other; const clear = () => { v = null; }; clear(); return v!;",
        "return v !== null || u !== undefined ? v as T : other;",
        "while (v !== null) { use(1); } return v as T;",
        "if (v instanceof Map) return other; return v as T;",
        "if (Array.isArray(v)) return other; return v as T;",
        "if (v instanceof Map) { v = again(v); return v as T; } return other;",
        &in_a_loop("if (v === null) { v = other; } kept = v;"),
    ] {
        assert_eq!(asserted(body).map(|found| found.v), Ok(true), "{body}");
    }
}

/// A list stored in place of the absent value is there, on both paths.
#[test]
fn a_stored_value_is_present() {
    let found = |step: &str| {
        asserted_in(&format!(
            "export function f<T>(v: T[] | null, other: T): T[] {{\n\
             let kept: T[] = [];\n\
             for (let i = 0; i < 2; i++) {{ {step} }}\n\
             return kept; }}\n"
        ))
        .map(|answer| answer.v)
    };
    assert_eq!(
        found("if (v === null) { v = [other]; } kept = v;"),
        Ok(false)
    );
}

/// One strict test rules out one of two absent values.
#[test]
fn a_test_against_one_of_two_absences_is_not_enough() {
    for body in [
        "if (w === null) return other; return w as T;",
        "if (w === undefined) return other; return w as T;",
        "return w === null && w === undefined ? other : w as T;",
        &in_a_loop("if (typeof w === 'object') { kept = w!; }"),
    ] {
        assert_eq!(asserted(body).map(|found| found.w), Ok(true), "{body}");
    }
}

/// `=== null` proves nothing about a `T | undefined`, whose absence is
/// `undefined`.
#[test]
fn a_test_against_the_other_absence_proves_nothing() {
    assert_eq!(
        asserted("if ((u as unknown) === null) return other; return u as T;").map(|found| found.u),
        Ok(true)
    );
}

/// The TypeScript of a test of `presence.json` on `name`.
fn test_source(test: &Value, name: &str) -> Result<String, String> {
    if let Some([negation, inner]) = test.as_array().map(Vec::as_slice)
        && negation == "not"
    {
        return Ok(format!("!({})", test_source(inner, name)?));
    }
    Ok(match test.as_str() {
        Some("instance") => format!("{name} instanceof Map"),
        Some("array") => format!("Array.isArray({name})"),
        Some("function") => format!("typeof {name} === 'function'"),
        Some("object") => format!("typeof {name} === 'object'"),
        Some("truth") => name.to_owned(),
        Some("is_null") => format!("{name} === null"),
        Some("loosely_null") => format!("{name} == null"),
        _ => return Err(format!("{test} is not a test")),
    })
}

/// The rule says what `AnTT` checked its model to say.
#[test]
fn the_rule_answers_the_shared_cases() -> Result<(), String> {
    let file: Value = serde_json::from_str(CASES).map_err(|error| error.to_string())?;
    let cases = file
        .get("cases")
        .and_then(Value::as_array)
        .ok_or("no cases")?;
    let mut wrong = Vec::new();
    for case in cases {
        let name = match case["absent"].as_str() {
            Some("null") => "v",
            Some("undefined") => "u",
            _ => "w",
        };
        let test = test_source(&case["test"], name)?;
        let taken = format!("kept = {name}!;");
        let branches = if case["outcome"] == true {
            format!("{{ {taken} }}")
        } else {
            format!("{{ }} else {{ {taken} }}")
        };
        let body = in_a_loop(&format!("let answer = {test}; if (answer) {branches}"));
        let found = asserted(&body)?;
        let is_asserted = match name {
            "v" => found.v,
            "u" => found.u,
            _ => found.w,
        };
        if is_asserted != (case["answer"] == "unproved") {
            wrong.push(format!("{}: {body}", case["name"]));
        }
    }
    if wrong.is_empty() {
        Ok(())
    } else {
        Err(wrong.join("\n"))
    }
}
