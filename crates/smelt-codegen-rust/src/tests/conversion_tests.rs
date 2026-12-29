//! How a type is stored, and how a value of one type becomes one of another,
//! are decided from the types alone: no test here renders anything.

use super::*;
use crate::SettledProgram;
use crate::emitter::FunctionEmitter;
use crate::emitter::plan::PlannedContext;
use smelt_mir::{Mir, MirFunction};

/// Declarations the types below may name.
const DECLARATIONS: &str = "interface Point { x: number }\n\
    interface Callable { (n: number): number; label: string }\n";

/// How `source` and `target` are stored and how the first becomes the second,
/// inside a function that declares `T`.
#[track_caller]
fn decided(source: &str, target: &str) -> (String, String, String) {
    decided_beside("", source, target)
}

/// [`decided`] in a program that also has the declarations `beside`.
#[track_caller]
fn decided_beside(beside: &str, source: &str, target: &str) -> (String, String, String) {
    let program = format!(
        "{DECLARATIONS}{beside}export function f<T>(a: {source}, b: {target}, t: T): T {{ return t; }}"
    );
    let mut ctx = HirCtx::new();
    if let Err(error) = to_hir(&program, FileId(0), &mut ctx) {
        panic!("HIR of {program}: {error:?}");
    }
    let Ok(mir) = smelt_mir::lower_hir(&ctx.krate) else {
        panic!("MIR lowering failed: {program}");
    };
    reading_f(&mir, |emitter, function| {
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
    })
}

/// What `read` finds in the function `f` of `mir`, by the emitter that would
/// write it.
#[track_caller]
pub(super) fn reading_f<R>(
    mir: &Mir,
    read: impl FnOnce(&FunctionEmitter<'_>, &MirFunction) -> R,
) -> R {
    let Ok(settled) = SettledProgram::of(mir) else {
        panic!("settling failed");
    };
    let Ok(prepared) = settled.prepare() else {
        panic!("planning failed");
    };
    let Ok(context) = PlannedContext::for_reading(&prepared) else {
        panic!("no emit context");
    };
    let settled_mir = prepared.mir();
    let Some(function) = settled_mir
        .functions
        .iter()
        .find(|function| settled_mir.symbols.get(function.name) == Some("f"))
    else {
        panic!("no function `f`");
    };
    let Ok(emitter) = FunctionEmitter::new(settled_mir, &context, function) else {
        panic!("no emitter");
    };
    read(&emitter, function)
}

/// Each row is a source, a target and how the conversion between them starts.
#[track_caller]
fn assert_conversions(rows: &[(&str, &str, &str)]) {
    assert_conversions_beside("", rows);
}

/// [`assert_conversions`] in a program that also has the declarations `beside`.
#[track_caller]
fn assert_conversions_beside(beside: &str, rows: &[(&str, &str, &str)]) {
    let found: Vec<_> = rows
        .iter()
        .map(|(source, target, how)| {
            let conversion = decided_beside(beside, source, target).2;
            let shown = if conversion.starts_with(how) {
                (*how).to_owned()
            } else {
                conversion
            };
            (*source, *target, shown)
        })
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
        ("string | number", "string", "Union(OutOf(Arms("),
    ]);
}

#[test]
fn a_value_at_a_boolean_is_its_truthiness_but_an_erased_one_is_not() {
    assert_conversions(&[
        ("string", "boolean", "Truth"),
        ("string | number", "boolean", "Truth"),
        ("number[]", "boolean", "Truth"),
        ("boolean", "boolean", "Same"),
        ("unknown", "boolean", "Recover"),
        ("T", "boolean", "ThroughErased"),
    ]);
}

#[test]
fn a_type_parameter_is_present_in_each_absence_around_it() {
    assert_conversions(&[
        ("T", "T", "Same"),
        ("T", "T | undefined", "Present { layers: 1 }"),
        ("T", "T | null", "Present { layers: 1 }"),
        ("T", "T | null | undefined", "Present { layers: 2 }"),
        ("number", "number | undefined", "Optional(Present)"),
    ]);
}

#[test]
fn a_function_is_converted_by_the_shape_wanted() {
    let typed = "(n: number) => number";
    assert_conversions(&[
        (typed, typed, "Callable(Handle)"),
        (typed, "(text: string) => number", "Callable(Adapted)"),
        (typed, "() => void", "Callable(Adapted)"),
        ("Callable", typed, "Callable(Slot)"),
        (typed, "(...rest: unknown[]) => unknown", "ThroughErased"),
        (typed, "Callable", "Callable(Interface)"),
        (typed, "Callable | undefined", "Callable(Interface)"),
        (typed, "Point", "Callable(Properties)"),
        ("Point", "Record<string, number>", "ThroughErased"),
    ]);
}

#[test]
fn a_list_is_the_same_one_where_the_program_could_tell_a_copy() {
    // A write to one of the two lists is read back through the other.
    let shares = "export function shares(own: number[]): number {\n\
        const seen: unknown[] = own; seen.push(1); return own.length;\n}\n";
    assert_conversions_beside(
        shares,
        &[
            ("number[]", "unknown[]", "Container(List(LinkedToErased))"),
            ("T[]", "unknown[]", "Container(List(LinkedToErased))"),
            ("T[][]", "unknown[]", "Container(List(LinkedToErased))"),
            ("unknown[]", "number[]", "Container(List(LinkedFromErased))"),
            ("unknown[]", "T[]", "Container(List(LinkedFromErased))"),
            (
                "number[]",
                "(number | undefined)[]",
                "Container(List(Copied))",
            ),
        ],
    );
}

#[test]
fn a_container_is_converted_by_its_kind() {
    assert_conversions(&[
        // Nothing in this program writes to a list it sees under two types.
        ("number[]", "unknown[]", "Container(List(Copied))"),
        ("unknown[]", "T[]", "Container(List(Copied))"),
        (
            "number[]",
            "(number | undefined)[]",
            "Container(List(Copied))",
        ),
        ("Set<T>", "Set<unknown>", "Container(Set)"),
        ("[T, number]", "[unknown, number]", "Container(Tuple)"),
        ("[number, number]", "number[]", "Container(TupleToList)"),
        ("number[]", "[number, number]", "Container(ListToTuple)"),
        ("Promise<T>", "Promise<unknown>", "Container(Future)"),
        // No view of the one reads as the other.
        (
            "Record<string, T>",
            "Record<string, unknown>",
            "Container(DictEntries)",
        ),
    ]);
}

#[test]
fn a_value_is_erased_only_where_it_is_not_already() {
    assert_conversions(&[
        ("number", "unknown", "Erase"),
        ("T", "unknown", "Erase"),
        ("T[]", "unknown", "Erase"),
        // An `any` parameter is a type parameter of its own.
        ("any", "unknown", "Erase"),
        ("unknown", "unknown", "Same"),
        ("unknown", "T", "Recover"),
        ("unknown", "number[]", "Recover"),
        ("undefined", "number | undefined", "Absent(Undefined)"),
        ("null", "number | null", "Absent(Null)"),
        ("string", "RegExp", "Host(RegExpOfText)"),
        ("RegExpMatchArray", "string[]", "Host(MatchGroups)"),
    ]);
}

#[test]
fn an_absent_value_keeps_its_layer() {
    assert_conversions(&[
        ("number | undefined", "number", "Optional(Unwrapped)"),
        (
            "number | undefined",
            "string",
            "Optional(UnwrappedConverted)",
        ),
        ("number | undefined", "unknown", "Erase"),
        (
            "number | undefined",
            "number | null | undefined",
            "Optional(IntoOuter)",
        ),
        (
            "number | null",
            "number | null | undefined",
            "Optional(IntoInner)",
        ),
        (
            "number | null | undefined",
            "number | undefined",
            "Optional(OneLayer)",
        ),
        (
            "number | null | undefined",
            "number",
            "Optional(NarrowedOfBoth",
        ),
        ("unknown", "number | null | undefined", "Recover"),
        ("T", "unknown | undefined", "Optional(PresentConverted)"),
        ("T", "number | undefined", "ThroughErased"),
    ]);
}

#[test]
fn a_union_takes_each_arm_to_its_own() {
    assert_conversions(&[
        ("number", "string | number", "Union(Into(Arm"),
        ("unknown", "string | number", "Union(Into(OfErased"),
        (
            "string | number",
            "string | number | boolean",
            "Union(OutOf(Arms(",
        ),
        ("string | number", "unknown", "Erase"),
        ("string | number", "Point", "ThroughErased"),
        // It is present in every optional, whatever that holds.
        (
            "string | number",
            "unknown | undefined",
            "Optional(PresentConverted)",
        ),
        (
            "string | number",
            "Point | undefined",
            "Optional(PresentConverted)",
        ),
        (
            "string | number",
            "string | undefined",
            "Optional(PresentConverted)",
        ),
        (
            "string | number",
            "string | number | boolean | undefined",
            "Optional(PresentConverted)",
        ),
        (
            "string | number",
            "string | number | undefined",
            "Present { layers: 1 }",
        ),
    ]);
}

#[test]
fn a_record_stays_the_same_object_where_rust_has_a_type_for_it() {
    // A write through the parameter is seen by the caller, so the shapes are
    // handles.
    let views = "interface Named { name: string }\n\
        interface Pet { name: string; age: number }\n\
        interface Aged { name: string; age?: number }\n\
        class Cat { name = \"c\"; lives = 9; }\n\
        export function aged(a: Aged): void { a.name = \"y\"; }\n\
        export function kept(c: Cat): string { aged(c); return c.name; }\n\
        interface Box<V> { held: V }\n\
        class Base { id = 1; label(): string { return \"b\"; } }\n\
        class Sub extends Base { extra = 2; label(): string { return \"s\"; } }\n\
        class Other extends Base { more = 3; label(): string { return \"o\"; } }\n\
        export function rename(n: Named): void { n.name = \"x\"; }\n\
        export function use(p: Pet): string { rename(p); return p.name; }\n\
        export function fill(b: Box<unknown>): void { b.held = 1; }\n\
        export function filled(b: Box<number>): number { fill(b); return b.held; }\n\
        export function shown(b: Base): string { b.id += 1; return b.label(); }\n\
        export function all(): string { return shown(new Sub()) + shown(new Other()); }\n";
    assert_conversions_beside(
        views,
        &[
            ("Pet", "Named", "Record(Shared(Viewed))"),
            // The view has no lives, and the cat no age.
            ("Aged", "Cat", "Record(Behind)"),
            ("Box<number>", "Box<unknown>", "Record(Shared(Retargeted"),
            ("Sub", "Base", "Record(Shared(Upcast))"),
            ("Base", "Sub", "Record(Copied)"),
            ("Sub", "Other", "Record(Impossible)"),
            // They have no property in common.
            ("Point", "Named", "Same"),
        ],
    );
}

#[test]
fn a_record_is_built_where_it_cannot_be_the_same_object() {
    assert_conversions_beside(
        "interface Far { x: number; y?: string }\n\
        interface Init { status?: number; statusText?: string }\n",
        &[
            ("Point", "Far", "Record(Copied)"),
            ("Response", "Init", "Record(HostMembers)"),
            ("Record<string, number>", "Point", "Record(OfEntries)"),
            ("Record<string, unknown>", "Far", "Record(OfEntries)"),
        ],
    );
}

#[test]
fn a_dictionary_at_an_arm_of_its_values_is_that_dictionary() {
    assert_conversions(&[
        (
            "Record<string, string | string[]>",
            "Record<string, string[]>",
            "Record(DictView)",
        ),
        (
            "Record<string, string[]>",
            "Record<string, string | string[]>",
            "Record(DictView)",
        ),
        (
            "Record<string, number>",
            "Record<string, string>",
            "Container(DictEntries)",
        ),
    ]);
}
