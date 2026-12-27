//! Function identity on records built from a function value
//! (`crate::function_identity`). Behavior against Node is the fixture
//! `smelt-transpiler/tests/fixtures/node-parity/function_identity_records.ts`.

use super::*;

/// Rule: a record a function value is converted into carries the function's
/// token, and `===` between the two compares identities instead of folding to
/// `false`.
#[test]
fn a_record_built_from_a_function_carries_its_identity() {
    let source = source_for(
        "interface Named { name: string; length: number }\n\
         function hello(a: number, b: number): number { return a + b; }\n\
         const n: Named = hello;\n\
         console.log(n === hello, n.name);\n",
    );
    assert!(
        source.contains("_smelt_function: SmeltFunctionToken,"),
        "{source}"
    );
    assert!(
        source.contains("_smelt_function: SmeltFunctionToken::of(&"),
        "{source}"
    );
    assert!(
        source.contains("let smelt_key = smelt_held.0.borrow()._smelt_function.key();"),
        "{source}"
    );
}

/// Rule: a side that may be absent is compared by the address of its object, and
/// neither side is rebuilt as the other's type. `null` and `undefined` stay
/// apart under `===`. A list search looks for the instance's own cell.
#[test]
fn an_optional_instance_compares_by_key_with_its_interface() {
    let source = source_for(
        "interface Loop { self: Loop; n: number }\n\
         class Knot { owner?: Knot; last: Knot | null = null; constructor(public n: number) {} get self(): Loop { return this; } }\n\
         export function owned(k: Knot, l: Loop | undefined): boolean { return k.self === k.owner; }\n\
         export function last(k: Knot, l: Loop | undefined): boolean { return l !== k.last; }\n\
         export function held(k: Knot, ls: (Loop | undefined)[]): number { return ls.indexOf(k); }\n",
    );
    let body = |name: &str| {
        // The runtime has a function of one of these names, and comes first.
        let start = source.rfind(&format!("fn {name}(")).unwrap_or_default();
        let rest = source.get(start..).unwrap_or_default();
        rest.get(..rest.find("\n}").unwrap_or(rest.len()))
            .unwrap_or_default()
            .to_owned()
    };
    for name in ["owned", "last", "held"] {
        assert!(!body(name).contains("KnotInner {"), "{}", body(name));
        assert!(!body(name).contains("LoopInner {"), "{}", body(name));
    }
    for name in ["owned", "last"] {
        assert!(
            body(name).contains("(smelt_left_value).0.smelt_address()"),
            "{}",
            body(name)
        );
    }
    assert!(body("last").contains(".map(Some)"), "{}", body("last"));
    assert!(
        body("held").contains("Some(Loop(LoopSmeltView::Knot(k.0.clone())))"),
        "{}",
        body("held")
    );
}

/// Rule (pay for use): a program that never converts a function into a
/// record emits no token, even for a record of the same shape.
#[test]
fn a_record_no_function_builds_carries_no_token() {
    let source = source_for(
        "interface Named { name: string; length: number }\n\
         const n: Named = { name: 'hello', length: 2 };\n\
         const m: Named = { name: 'other', length: 1 };\n\
         console.log(n === m, n.name);\n",
    );
    assert!(!source.contains("_smelt_function"), "{source}");
    assert!(!source.contains("SmeltFunctionToken"), "{source}");
}
