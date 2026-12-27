//! What an operator, a cast and a test do is decided from the
//! types of their operands alone: no test here renders anything.

use super::conversion_tests::reading_f;
use super::*;

/// Declarations the types below may name.
const DECLARATIONS: &str = "interface Point { x: number }\n\
    type Shape = { kind: \"a\"; n: number } | { kind: \"b\"; s: string };\n";

/// The decisions of `f(a: left, b: right)`, which returns `expression`.
#[track_caller]
fn decided(left: &str, right: &str, expression: &str) -> Vec<String> {
    let program = format!(
        "{DECLARATIONS}export function f<T>(a: {left}, b: {right}, t: T) {{ return {expression}; }}"
    );
    let mut ctx = HirCtx::new();
    if let Err(error) = to_hir(&program, FileId(0), &mut ctx) {
        panic!("HIR of {program}: {error:?}");
    }
    let Ok(mir) = smelt_mir::lower_hir(&ctx.krate) else {
        panic!("MIR lowering failed: {program}");
    };
    decisions_of(&mir)
}

/// The decisions of the Python function `f(a: left, b: right)`, which returns
/// `expression`.
#[track_caller]
fn decided_in_python(left: &str, right: &str, answer: &str, expression: &str) -> Vec<String> {
    let program = format!("def f(a: {left}, b: {right}) -> {answer}:\n    return {expression}\n");
    let mut ctx = py_frontend::HirCtx::new();
    if let Err(error) = py_frontend::to_hir(&program, FileId(0), &mut ctx) {
        panic!("HIR of {program}: {error:?}");
    }
    let Ok(mir) = smelt_mir::lower_hir(&ctx.krate) else {
        panic!("MIR lowering failed: {program}");
    };
    decisions_of(&mir)
}

/// The decisions of the function `f` of `mir`.
#[track_caller]
fn decisions_of(mir: &Mir) -> Vec<String> {
    reading_f(mir, |emitter, function| {
        match emitter.operator_decisions(function) {
            Ok(found) => found,
            Err(error) => panic!("{error:?}"),
        }
    })
}

/// Each row is the types of `a` and `b`, an expression, and how its last
/// decision starts.
#[track_caller]
fn assert_decisions(rows: &[(&str, &str, &str, &str)]) {
    let mut wrong = Vec::new();
    for (left, right, expression, wanted) in rows {
        let found = decided(left, right, expression);
        if !found.last().is_some_and(|last| last.starts_with(wanted)) {
            wrong.push(format!(
                "a: {left}, b: {right}, {expression}: wanted {wanted}, found {found:?}"
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn an_equality_compares_what_the_types_can_tell_apart() {
    assert_decisions(&[
        ("number", "number", "a === b", "Equality(NumbersOrHoles"),
        ("number", "number", "Object.is(a, b)", "Equality(SameNumber"),
        (
            "string",
            "string",
            "a === b",
            "Infix(Infix { left: Own, right: Own",
        ),
        (
            "string",
            "string",
            "a === \"x\"",
            "Equality(TextConstant(Left))",
        ),
        (
            "number",
            "string",
            "(a as unknown) === b",
            "Equality(Erased)",
        ),
        ("Point", "Point", "a === b", "Equality(Objects("),
        (
            "number[]",
            "number[]",
            "a === b",
            "Equality(Objects(ObjectId, ObjectId))",
        ),
        ("() => void", "() => void", "a === b", "Equality(Function"),
        (
            "Set<number>",
            "Set<number>",
            "a === b",
            "Equality(Objects(IdField, IdField))",
        ),
        ("unknown", "unknown", "a === b", "Equality(Erased)"),
        ("T", "T", "a === b", "Equality(Erased)"),
        (
            "number | string",
            "string",
            "a === b",
            "Equality(UnionArm { union: Left",
        ),
        (
            "string",
            "number | string",
            "a === b",
            "Equality(UnionArm { union: Right",
        ),
    ]);
}

#[test]
fn an_equality_with_an_absent_value_asks_which_one_it_is() {
    assert_decisions(&[
        (
            "number | undefined",
            "number",
            "a === undefined",
            "Equality(Absence { optional: Left, test: Missing }",
        ),
        (
            "number | undefined",
            "number",
            "a === null",
            "Equality(Absence { optional: Left, test: Missing }",
        ),
        (
            "number | null | undefined",
            "number",
            "a === null",
            "Equality(Absence { optional: Left, test: MissingInside }",
        ),
        (
            "number | null | undefined",
            "number",
            "a == null",
            "Equality(Absence { optional: Left, test: MissingInEither }",
        ),
        // `undefined` never is the value of a `number | null`.
        (
            "number | null",
            "number",
            "a === undefined",
            "Equality(Absence { optional: Left, test: Constant(false) }",
        ),
        (
            "Point | undefined",
            "Point",
            "a === b",
            "Equality(OptionalPair(Sides {",
        ),
        (
            "Point | undefined",
            "Point | undefined",
            "a === b",
            "Equality(OptionalPair(Sides {",
        ),
        (
            "(() => void) | undefined",
            "() => void",
            "a === b",
            "Equality(OptionalFunctions",
        ),
        (
            "number | undefined",
            "number | undefined",
            "a === b",
            "Equality(Optional",
        ),
    ]);
}

#[test]
fn arithmetic_reads_each_operand_as_a_number() {
    assert_decisions(&[
        ("number", "number", "a * b", "Infix(Infix { left: At("),
        (
            "any",
            "any",
            "a * b",
            "Infix(Infix { left: ToNumber, right: ToNumber",
        ),
        ("number", "number", "a + b", "Infix(Infix { left: At("),
        (
            "string",
            "number",
            "a + b",
            "Concatenation(Concatenation { left: Text, right: Text",
        ),
        ("any", "any", "a + b", "DynamicAddition"),
        ("any", "any", "a < b", "ErasedOrdering"),
        (
            "string",
            "string",
            "a < b",
            "Infix(Infix { left: Own, right: Own",
        ),
        ("bigint", "bigint", "a * b", "BigInt(Pair)"),
        ("bigint", "number", "a < b", "BigInt(BesideNumber(Left))"),
        ("number", "bigint", "a < b", "BigInt(BesideNumber(Right))"),
        ("number", "number", "a >>> b", "Bits(Unsigned)"),
        ("number", "number", "a << b", "Bits(Int32)"),
        ("number", "number", "a & b", "Bits(Bitwise)"),
        (
            "number",
            "number",
            "-a",
            "Number { conversion: None, is_erased: false }",
        ),
        ("any", "number", "-a", "Number { conversion: Some("),
        ("bigint", "number", "-a", "BigInt { is_erased: false }"),
    ]);
}

#[test]
fn a_cast_is_decided_by_the_type_it_reads() {
    assert_decisions(&[
        ("string", "number", "Number(a)", "Number(Text)"),
        ("boolean", "number", "Number(a)", "Number(Flag)"),
        ("bigint", "number", "Number(a)", "Number(BigInteger)"),
        ("Date", "number", "Number(a)", "Number(Time)"),
        ("null", "number", "Number(a)", "Number(Absent(Null))"),
        (
            "undefined",
            "number",
            "Number(a)",
            "Number(Absent(Undefined))",
        ),
        ("number[]", "number", "Number(a)", "Number(ObjectText)"),
        (
            "string | undefined",
            "number",
            "Number(a)",
            "Number(Optional(Undefined,",
        ),
        (
            "string | null",
            "number",
            "Number(a)",
            "Number(Optional(Null,",
        ),
        ("string | boolean", "number", "Number(a)", "Number(Arms {"),
        (
            "unknown",
            "number",
            "Number(a)",
            "Number(Tag { union: None })",
        ),
        ("number", "number", "String(a)", "Text(Any)"),
        ("symbol", "number", "String(a)", "Text(Symbol)"),
        ("Date", "number", "String(a)", "Itself"),
        ("string", "number", "Boolean(a)", "Truth"),
    ]);
}

#[test]
fn a_truth_test_reads_the_type_of_the_value() {
    let test = "Boolean(a)";
    assert_decisions(&[
        ("boolean", "number", test, "Truth(Flag"),
        ("number", "number", test, "Truth(Number"),
        ("string", "number", test, "Truth(Text"),
        ("bigint", "number", test, "Truth(BigInteger"),
        ("Point", "number", test, "Truth(Always"),
        ("() => void", "number", test, "Truth(Always"),
        ("symbol", "number", test, "Truth(Always"),
        ("undefined", "number", test, "Truth(Never"),
        ("unknown", "number", test, "Truth(Tag { is_union: false }"),
        ("T", "number", test, "Truth(Tag { is_union: false }"),
        ("string | undefined", "number", test, "Truth(Present(Text)"),
        ("Point | null", "number", test, "Truth(Present(Always)"),
        (
            "number | null | undefined",
            "number",
            test,
            "Truth(Present(Present(Number))",
        ),
        ("number | string", "number", test, "Truth(Arms {"),
        ("Shape", "number", test, "Truth(Arms {"),
    ]);
}

#[test]
fn a_number_test_converts_nothing() {
    assert_decisions(&[
        ("number", "number", "Number.isInteger(a)", "Itself"),
        (
            "number | undefined",
            "number",
            "Number.isInteger(a)",
            "Present { is_nested: false }",
        ),
        (
            "number | null | undefined",
            "number",
            "Number.isInteger(a)",
            "Present { is_nested: true }",
        ),
        ("number | string", "number", "Number.isInteger(a)", "Arms {"),
        ("unknown", "number", "Number.isInteger(a)", "Tag"),
        ("string", "number", "Number.isInteger(a)", "Never"),
    ]);
}

#[test]
fn a_python_operator_keeps_the_values_of_its_language() {
    let rows = [
        ("int", "int", "int", "a * b", "PyInt(Pair)"),
        ("int", "float", "bool", "a < b", "PyInt(BesideFloat(Left))"),
        ("float", "int", "bool", "a < b", "PyInt(BesideFloat(Right))"),
        (
            "list[int]",
            "list[float]",
            "bool",
            "a == b",
            "Equality(PythonContainers(",
        ),
        ("str", "str", "str", "a + b", "Concatenation("),
        ("bool", "bool", "bool", "a & b", "Bits(Booleans)"),
        (
            "float",
            "int",
            "str",
            "str(a)",
            "Text(Python { of: Float, is_optional: false })",
        ),
        (
            "bool",
            "int",
            "str",
            "str(a)",
            "Text(Python { of: Flag, is_optional: false })",
        ),
        ("float", "int", "bool", "bool(a)", "Truth(Number)"),
        (
            "int",
            "int",
            "bool",
            "bool(a)",
            "Truth(Python { is_int: true }",
        ),
    ];
    let mut wrong = Vec::new();
    for (left, right, answer, expression, wanted) in rows {
        let found = decided_in_python(left, right, answer, expression);
        if !found.last().is_some_and(|last| last.starts_with(wanted)) {
            wrong.push(format!(
                "a: {left}, b: {right}, {expression}: wanted {wanted}, found {found:?}"
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// It never becomes a value nobody asked for, and the program is not refused.
#[test]
fn a_cast_that_no_rule_covers_throws_a_type_error() {
    // Both frontends refuse a source that would need one, so the operand gets a
    // type `Number` does not read after the lowering.
    let program = "export function f(a: string, b: symbol) { return Number(a); }";
    let mut ctx = HirCtx::new();
    if let Err(error) = to_hir(program, FileId(0), &mut ctx) {
        panic!("HIR of {program}: {error:?}");
    }
    let Ok(mut mir) = smelt_mir::lower_hir(&ctx.krate) else {
        panic!("MIR lowering failed: {program}");
    };
    let casts_of = |lowered: &Mir| {
        decisions_of(lowered)
            .iter()
            .any(|decision| decision.contains("Unconvertible"))
    };
    assert!(!casts_of(&mir));
    let Some(function) = mir.functions.first_mut() else {
        panic!("no function: {program}");
    };
    let types: Vec<_> = function
        .params
        .iter()
        .filter_map(|param| function.locals.get(param.index()).map(|local| local.ty))
        .collect();
    let (Some(first), Some(symbol)) = (function.params.first().copied(), types.get(1)) else {
        panic!("no parameters: {program}");
    };
    if let Some(local) = function.locals.get_mut(first.index()) {
        local.ty = *symbol;
    }
    assert!(casts_of(&mir));
    let Ok(source) = emit_source(&mir) else {
        panic!("a program with such a cast is emitted: {program}");
    };
    assert!(
        rust_fn(&source, "f").contains(
            r#"smelt_panic_raise(SmeltPanic { class: "TypeError".to_owned(), message: "Smelt cast: expected number, got symbol".to_owned() })"#
        ),
        "{source}"
    );
    assert!(
        source.contains("fn smelt_panic_raise("),
        "the runtime has it"
    );
}
