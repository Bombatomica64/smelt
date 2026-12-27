//! What the emitter does with a program or a decision that contradicts
//! itself: it says so, and never writes a default in its place.
//!
//! The frontends produce none of these, so each test breaks a lowered program,
//! or writes one pair's decision for another pair.

use smelt_hir::TypeId;
use smelt_mir::Mir;

use super::conversion_tests::reading_f;
use super::*;
use crate::emit_source;

/// The MIR of `program`.
#[track_caller]
fn lowered(program: &str) -> Mir {
    let mut ctx = HirCtx::new();
    if let Err(error) = to_hir(program, FileId(0), &mut ctx) {
        panic!("HIR of {program}: {error:?}");
    }
    let Ok(mir) = smelt_mir::lower_hir(&ctx.krate) else {
        panic!("MIR lowering failed: {program}");
    };
    mir
}

/// A type that is no longer in the program is found before the program is
/// planned: no decision is made about it, and no text is written for it.
#[test]
fn a_stale_type_is_an_error() {
    let mut mir = lowered("export function f(a: number): number { return a + 1; }");
    let before = smelt_mir::validate(&mir);
    assert!(before.is_empty(), "{before:?}");
    let stale = TypeId(u32::MAX);
    assert!(mir.types.get(stale).is_none());
    let Some(local) = mir
        .functions
        .iter_mut()
        .find(|function| !function.params.is_empty())
        .and_then(|function| function.locals.first_mut())
    else {
        panic!("f has a parameter");
    };
    local.ty = stale;
    let found = smelt_mir::validate(&mir);
    assert!(
        found
            .iter()
            .any(|error| error.message.contains("unknown type")),
        "{found:?}"
    );
}

/// The conversion decided for one pair of types is no text for another pair.
#[test]
fn a_conversion_decided_for_other_types_is_an_error() {
    let program = "interface Wide { x: number; y?: string }\n\
        interface Narrow { x: number }\n\
        export function f(a: Wide, b: Narrow, c: Record<string, number>, d: number[], e: (number | string)[], g: string): void {}";
    let mir = lowered(program);
    let wrong = reading_f(&mir, |emitter, function| {
        let types: Vec<TypeId> = function
            .params
            .iter()
            .filter_map(|param| function.locals.get(param.index()).map(|local| local.ty))
            .collect();
        let [wide, narrow, table, numbers, mixed, text] = types.as_slice() else {
            panic!("six parameters: {types:?}");
        };
        let decided = [
            ("a record", (*wide, *narrow)),
            ("the entries of a dictionary", (*table, *narrow)),
            ("a list", (*numbers, *mixed)),
        ];
        let mut accepted = Vec::new();
        for (what, pair) in decided {
            assert!(
                emitter.decision_written_for(pair, pair).is_ok(),
                "{what} at its own types"
            );
            if let Ok(written) = emitter.decision_written_for(pair, (*text, *text)) {
                accepted.push(format!("{what}: {written}"));
            }
        }
        accepted
    });
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A closure that captures a value of a type parameter another function
/// declares does not name that parameter: Rust has none of that name there.
#[test]
fn a_captured_foreign_type_parameter_is_never_named() {
    let mut mir = lowered(
        "export function f<Own>(a: Own): () => Own { return () => a; }\n\
         export function g<Foreign>(b: Foreign): () => Foreign { return () => b; }",
    );
    let names = |source: &str, function: &str, param: &str| {
        rust_fn(source, function)
            .split(|letter: char| !letter.is_alphanumeric())
            .any(|word| word == param)
    };
    let Ok(before) = emit_source(&mir) else {
        panic!("the program itself is emitted");
    };
    assert!(names(&before, "f", "Own") && names(&before, "g", "Foreign"));
    // The two functions have one shape: `f` and its closure take the types of `g`
    // and its closure, and `f` goes on declaring only `Own`.
    let given = |program: &Mir, name: &str| {
        program
            .functions
            .iter()
            .position(|function| program.symbols.get(function.name) == Some(name))
    };
    let (Some(own), Some(other)) = (given(&mir, "f"), given(&mir, "g")) else {
        panic!("both functions are there");
    };
    let (Some(source), [first, second]) = (
        mir.functions.get(other).cloned(),
        mir.closures.as_mut_slice(),
    ) else {
        panic!("each function makes one closure");
    };
    first.locals.clone_from(&second.locals);
    first.return_ty = second.return_ty;
    for (capture, taken) in first.captures.iter_mut().zip(&second.captures) {
        capture.ty = taken.ty;
    }
    let Some(function) = mir.functions.get_mut(own) else {
        panic!("f is there");
    };
    function.locals = source.locals;
    function.return_ty = source.return_ty;
    let found = smelt_mir::validate(&mir);
    assert!(found.is_empty(), "only the owner is wrong: {found:?}");
    let Ok(after) = emit_source(&mir) else {
        panic!("a parameter without an owner here is an erased value");
    };
    assert!(!names(&after, "f", "Foreign"), "{}", rust_fn(&after, "f"));
}
