//! Which statements get a guard, read from the lowered MIR of small TypeScript
//! programs. What a refused change says is pinned by the parity fixtures in
//! `smelt-transpiler`.

use smelt_frontend_ts::{HirCtx, to_hir};
use smelt_hir::{FileId, PropertyChange};

use crate::{Callee, Rvalue, Terminator, lower_hir, validate};

/// Fails the test with `message`.
fn fail(message: String) -> ! {
    std::panic::resume_unwind(Box::new(message))
}

/// The changes guarded in `f`, declared with `body`, each with whether a refusal goes
/// to a handler. `freezes` says whether the program freezes some object.
fn guards(body: &str, freezes: bool) -> Vec<(PropertyChange, bool)> {
    let freezing = if freezes {
        "Object.freeze({ a: 1 });"
    } else {
        ""
    };
    let source = format!(
        "interface R {{ a: number; next: R }}\n\
         class C {{ #p = 1; a = 1; set(v: number) {{ this.#p = v; return this.#p; }} }}\n\
         let held: number[] = [];\n\
         function next(): number {{ return 1; }}\n\
         function make(): R {{ throw new Error(); }}\n\
         function f(o: R, xs: number[], d: Record<string, number>, v: any, m: Map<string, number>, k: string, u: Uint8Array) {{\n{body}\n}}\n\
         {freezing}\n"
    );
    let mut ctx = HirCtx::new();
    ctx.sets_integrity_levels = freezes;
    let hir = to_hir(&source, FileId(0), &mut ctx);
    assert!(hir.is_ok(), "HIR of {body}: {hir:?}");
    let mir = lower_hir(&ctx.krate).unwrap_or_else(|errors| fail(format!("MIR: {errors:?}")));
    assert_eq!(validate(&mir), Vec::new(), "{body}");
    let function = mir
        .functions
        .iter()
        .find(|function| mir.symbols.get(function.name) == Some("f"))
        .unwrap_or_else(|| fail("no `f`".to_owned()));
    function
        .blocks
        .iter()
        .filter_map(|block| {
            let Some(Terminator::Call {
                callee: Callee::Op(value, _),
                unwind,
                ..
            }) = &block.terminator
            else {
                return None;
            };
            let Rvalue::ObjectIntegrityGuard { change, .. } = value.as_ref() else {
                return None;
            };
            Some((*change, unwind.is_some()))
        })
        .collect()
}

#[test]
fn every_change_of_a_property_is_guarded_whatever_names_the_object() {
    use PropertyChange as Is;
    /// Statements, and the changes among them.
    type Case<'a> = (&'a str, &'a [Is]);
    let cases: &[Case<'_>] = &[
        ("o.a = 1;", &[Is::Write]),
        ("make().a = next();", &[Is::Write]),
        ("o.next.next.a += 1;", &[Is::Write]),
        ("d[k + next()] = 1;", &[Is::Write]),
        ("v[k] = 1;", &[Is::Write]),
        ("xs[0]++;", &[Is::Write]),
        ("held[0] = 1;", &[Is::Write]),
        ("({ a: o.a } = o);", &[Is::Write]),
        ("delete d[k];", &[Is::Delete]),
        ("delete v.a;", &[Is::Delete]),
        ("delete xs[0];", &[Is::Delete]),
        ("xs.push(1);", &[Is::Push(1)]),
        ("xs.push(...xs);", &[Is::Push(0)]),
        ("xs.unshift(1, 2);", &[Is::Unshift(2)]),
        ("xs.pop();", &[Is::Pop]),
        ("xs.shift();", &[Is::Shift]),
        ("xs.splice(0, 1, 5);", &[Is::Splice(1)]),
        ("xs.sort();", &[Is::Reorder]),
        ("xs.reverse();", &[Is::Reorder]),
        ("xs.fill(0);", &[Is::Fill]),
        ("xs.copyWithin(0, 1);", &[Is::CopyWithin]),
        ("xs.length = 0;", &[Is::Resize]),
        ("v.list[0] = 1;", &[Is::Write]),
        ("v.inner.b = 1; v[k].b += 1;", &[Is::Write, Is::Write]),
        // No property changes.
        ("m.set(k, 1); m.delete(k);", &[]),
        ("const c = [...xs, 1]; const r = { ...d, b: 1 };", &[]),
        ("let n = 1; n = 2;", &[]),
        // No level protects the elements of a typed array.
        ("u[0] = 1; u[k.length] += 1;", &[]),
    ];
    for (body, expected) in cases {
        let found: Vec<Is> = guards(body, true)
            .into_iter()
            .map(|(change, _)| change)
            .collect();
        assert_eq!(&found, expected, "{body}");
        assert_eq!(guards(body, false), Vec::new(), "{body}, nothing frozen");
    }
}

#[test]
fn a_refused_change_goes_to_the_handler_around_it() {
    let body = "o.a = 1; try { o.a = 2; xs.push(1); } catch { o.a = 3; }";
    let handled: Vec<bool> = guards(body, true).into_iter().map(|(_, to)| to).collect();
    assert_eq!(handled.iter().filter(|to| **to).count(), 2, "{handled:?}");
    assert_eq!(handled.len(), 4);
}
