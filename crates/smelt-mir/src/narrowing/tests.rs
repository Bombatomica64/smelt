//! Which optional parameters count as asserted, on TypeScript lowered through
//! the real frontend and MIR pipeline.

use smelt_frontend_ts::{HirCtx, to_hir};
use smelt_hir::FileId;

use super::AssertedOptionals;
use crate::{BodyOwner, lower_hir, opt};

/// Which of `f`'s two optional parameters count as asserted.
#[derive(Debug, PartialEq, Eq)]
struct Asserted {
    /// `v: T | null`.
    v: bool,
    /// `u: T | undefined`.
    u: bool,
}

/// Whether `body`, of a function `f` over `v: T | null`, `u: T | undefined`
/// and `other: T`, asserts `v` and `u` present without proof.
fn asserted(body: &str) -> Result<Asserted, String> {
    let source = format!(
        "declare function use(x: unknown): void;\n\
         function again<T>(x: T | null): T | null {{ return x; }}\n\
         export function f<T extends object>(v: T | null, u: T | undefined, other: T): T {{ {body} }}\n"
    );
    let mut ctx = HirCtx::new();
    to_hir(&source, FileId(0), &mut ctx)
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
    Ok(Asserted { v: of(0), u: of(1) })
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
    ] {
        let nothing = Asserted { v: false, u: false };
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
    ] {
        assert_eq!(asserted(body).map(|found| found.v), Ok(true), "{body}");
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
