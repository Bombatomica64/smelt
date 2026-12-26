//! How a type is stored, and how a value of one type becomes one of another,
//! are decided from the types alone: no test here renders anything.

use super::*;
use crate::SettledProgram;
use crate::emitter::FunctionEmitter;
use crate::emitter::plan::PlannedContext;

/// Declarations the types below may name.
const DECLARATIONS: &str = "interface Point { x: number }\n\
    interface Callable { (n: number): number; label: string }\n";

/// How `source` and `target` are stored and how the first becomes the second,
/// inside a function that declares `T`.
#[track_caller]
fn decided(source: &str, target: &str) -> (String, String, String) {
    let program = format!(
        "{DECLARATIONS}export function f<T>(a: {source}, b: {target}, t: T): T {{ return t; }}"
    );
    let mut ctx = HirCtx::new();
    if let Err(error) = to_hir(&program, FileId(0), &mut ctx) {
        panic!("HIR of {program}: {error:?}");
    }
    let Ok(mir) = smelt_mir::lower_hir(&ctx.krate) else {
        panic!("MIR lowering failed: {program}");
    };
    let Ok(settled) = SettledProgram::of(&mir) else {
        panic!("settling failed: {program}");
    };
    let Ok(prepared) = settled.prepare() else {
        panic!("planning failed: {program}");
    };
    let Ok(context) = PlannedContext::for_reading(&prepared) else {
        panic!("no emit context: {program}");
    };
    let settled_mir = prepared.mir();
    let Some(function) = settled_mir
        .functions
        .iter()
        .find(|function| settled_mir.symbols.get(function.name) == Some("f"))
    else {
        panic!("no function `f`: {program}");
    };
    let Ok(emitter) = FunctionEmitter::new(settled_mir, &context, function) else {
        panic!("no emitter: {program}");
    };
    let ty = |index: usize| {
        function
            .params
            .get(index)
            .and_then(|param| function.locals.get(param.index()))
            .map(|local| local.ty)
    };
    let (Some(from), Some(to)) = (ty(0), ty(1)) else {
        panic!("no parameters: {program}");
    };
    match emitter.decisions_between(from, to) {
        Ok(decisions) => decisions,
        Err(error) => panic!("{source} at {target}: {error:?}"),
    }
}

/// Each row is a source, a target and the conversion between them.
#[track_caller]
fn assert_conversions(rows: &[(&str, &str, &str)]) {
    let found: Vec<_> = rows
        .iter()
        .map(|(source, target, _)| (*source, *target, decided(source, target).2))
        .collect();
    let wanted: Vec<_> = rows
        .iter()
        .map(|(source, target, how)| (*source, *target, (*how).to_owned()))
        .collect();
    assert_eq!(found, wanted);
}

#[test]
fn a_type_is_stored_one_way() {
    let rows = [
        ("number", "Native(\"f64\")"),
        ("string", "Native(\"JsString\")"),
        ("undefined", "Native(\"()\")"),
        ("null", "Native(\"JsNull\")"),
        ("unknown", "Erased(Unknown)"),
        ("Date", "Native(\"SmeltDate\")"),
        ("T", "Generic("),
        ("T[]", "List("),
        ("Set<number>", "Set("),
        ("Map<string, number>", "Map {"),
        ("Record<string, number>", "Dict { storage: Record"),
        ("[number, string]", "Tuple("),
        ("number | undefined", "Optional("),
        ("number | string", "Enum("),
        ("Point", "Record {"),
        ("(n: number) => string", "Callable("),
        ("(...rest: unknown[]) => unknown", "ErasedCallable"),
        ("Promise<number>", "Future("),
    ];
    for (ty, wanted) in rows {
        let (stored, _, _) = decided(ty, "number");
        assert!(stored.starts_with(wanted), "{ty} is stored as {stored}");
    }
}

#[test]
fn a_scalar_conversion_is_decided_by_its_types() {
    assert_conversions(&[
        ("number", "number", "Same"),
        ("Point", "Point", "Same"),
        ("string", "number", "Number(Parsed { js: true })"),
        ("number", "string", "Number(Printed { js: true })"),
        ("boolean", "string", "Number(Printed { js: true })"),
        ("string | number | symbol", "string", "KeyOfUnion"),
        ("string | number", "string", "Undecided(Union)"),
    ]);
}

#[test]
fn a_value_at_a_boolean_is_its_truthiness_but_an_erased_one_is_not() {
    assert_conversions(&[
        ("string", "boolean", "Truth"),
        ("string | number", "boolean", "Truth"),
        ("number[]", "boolean", "Truth"),
        ("boolean", "boolean", "Same"),
        ("unknown", "boolean", "Undecided(Structure)"),
        ("T", "boolean", "Undecided(Structure)"),
    ]);
}

#[test]
fn a_type_parameter_is_present_in_each_absence_around_it() {
    assert_conversions(&[
        ("T", "T", "Same"),
        ("T", "T | undefined", "Present { layers: 1 }"),
        ("T", "T | null", "Present { layers: 1 }"),
        ("T", "T | null | undefined", "Present { layers: 2 }"),
        ("number", "number | undefined", "Undecided(Structure)"),
    ]);
}

#[test]
fn a_function_is_converted_by_the_shape_wanted() {
    let typed = "(n: number) => number";
    assert_conversions(&[
        (typed, typed, "Undecided(OwnCallable)"),
        (typed, "(...rest: unknown[]) => unknown", "ThroughErased"),
        (typed, "Callable", "Undecided(CallableInterface)"),
        (
            typed,
            "Callable | undefined",
            "Undecided(CallableInterface)",
        ),
        (typed, "Point", "Undecided(Structure)"),
        ("Point", "Record<string, number>", "Undecided(RecordAsDict)"),
        ("RegExpMatchArray", "string[]", "Undecided(MatchView)"),
    ]);
}
