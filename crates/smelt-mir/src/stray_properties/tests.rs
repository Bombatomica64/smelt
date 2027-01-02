//! Which reads may meet a value their type does not have, asked of the MIR of
//! small TypeScript programs. What such a read does at run time is pinned by the
//! CLI tests of record views in `smelt-transpiler`.

use smelt_frontend_ts::{HirCtx, to_hir};
use smelt_hir::FileId;

use super::{PropertyKey, StrayProperties};
use crate::opt::optimize;
use crate::{Mir, lower_hir};

/// Fails the test with `message`.
fn fail(message: String) -> ! {
    std::panic::resume_unwind(Box::new(message))
}

/// The optimized MIR of `source`, which is what the code generator asks about.
fn lowered(source: &str) -> Mir {
    let mut ctx = HirCtx::new();
    if let Err(errors) = to_hir(source, FileId(0), &mut ctx) {
        fail(format!("HIR: {errors:?}"));
    }
    let mut mir = lower_hir(&ctx.krate).unwrap_or_else(|errors| fail(format!("MIR: {errors:?}")));
    optimize(&mut mir);
    mir
}

/// Whether reading `v` of the first parameter of the function `read` of `source`
/// can throw.
fn read_can_throw(source: &str) -> bool {
    let mir = lowered(source);
    let receiver = mir
        .functions
        .iter()
        .find(|function| mir.symbols.get(function.name) == Some("read"))
        .and_then(|function| {
            let first = function.params.first()?;
            Some(function.locals.get(first.index())?.ty)
        })
        .unwrap_or_else(|| fail("no `read`".to_owned()));
    StrayProperties::of(&mir).read_can_throw(receiver, PropertyKey::Named(&"v".to_owned()))
}

/// A write through a wider record leaves the property so for every type the
/// object may be read at that does not have the written one.
#[test]
fn a_wider_write_reaches_the_reads_of_the_object() {
    let types = "interface Own { v: number; w: string }\n\
        interface Wide { v: number | string }\n\
        interface Part { v: number }\n\
        function set(o: Wide): void { o.v = 'a'; }\n";
    for (at, expected) in [("Own", true), ("Part", true), ("Wide", false)] {
        let source = format!("{types}function read(o: {at}) {{ return o.v; }}\n");
        assert_eq!(read_can_throw(&source), expected, "{at}");
    }
}

/// Neither a wider type nobody writes through, nor a write of another property,
/// nor one at the property's own type, leaves it so.
#[test]
fn other_writes_leave_the_property_alone() {
    for write in [
        "function set(o: Wide): unknown { return o.v; }",
        "function set(o: Wide): void { o.w = 'a'; }",
        "function set(o: Own): void { o.v = 2; }",
    ] {
        let source = format!(
            "interface Own {{ v: number; w: string }}\n\
             interface Wide {{ v: number | string; w: string }}\n\
             {write}\nfunction read(o: Own) {{ return o.v; }}\n"
        );
        assert!(!read_can_throw(&source), "{write}");
    }
}

/// A record without the writer's other properties is never seen as it.
#[test]
fn an_unrelated_record_is_left_alone() {
    assert!(!read_can_throw(
        "interface Own { v: number }\n\
         interface Wide { v: number | string; other: string }\n\
         function set(o: Wide): void { o.v = 'a'; }\n\
         function read(o: Own) { return o.v; }\n"
    ));
}

/// A generic write counts at the types calls state and at the erased value, which the
/// function writes where it keeps no Rust generic: here, only at the record's own shape.
#[test]
fn a_generic_write_counts_at_its_type_arguments() {
    for (own, stated, expected) in [
        ("v: number", "number", true),
        ("v: number", "number | string", true),
        // The caller's object is no `Slot` of any type: it has another property.
        ("w: number", "number", false),
        // A property of any type holds whatever is written.
        ("v: unknown", "number | string", false),
    ] {
        let read = own.split(':').next().unwrap_or_default();
        let source = format!(
            "interface Own {{ {own} }}\ninterface Slot<T> {{ v: T }}\n\
             function set<T>(o: Slot<T>, next: T): void {{ o.v = next; }}\n\
             function read(o: Own) {{ return o.{read}; }}\n\
             const slot: Slot<{stated}> = {{ v: 1 }};\nset<{stated}>(slot, 2);\n"
        );
        assert_eq!(read_can_throw(&source), expected, "{own} {stated}");
    }
}

/// A dictionary parameter writes any property of the records it can be handed,
/// by name or by a key only known at run time.
#[test]
fn a_dictionary_write_reaches_a_record() {
    for (value, key, expected) in [
        ("number | string", "'v'", true),
        ("number | string", "key", true),
        ("number", "key", false),
        ("number | string", "'w'", false),
    ] {
        let source = format!(
            "type Own = {{ v: number; w: number }};\n\
             function set(o: Record<string, {value}>, key: string): void {{ o[{key}] = 2; }}\n\
             function read(o: Own) {{ return o.v; }}\n"
        );
        assert_eq!(read_can_throw(&source), expected, "{value} {key}");
    }
}

/// A property an object does not declare is given by a view that has it optional,
/// and met by a read at another type that the object can be seen at.
#[test]
fn an_added_property_reaches_the_reads_at_another_type() {
    for (own, expected) in [
        // Seen as both, whoever built it.
        ("interface Own { w: string }", true),
        // It says what `v` is, so it is only one of them.
        ("interface Own { w: string; v?: string }", false),
        // It is neither: `w` is missing.
        ("interface Own { x: string }", false),
    ] {
        let source = format!(
            "{own}\ninterface Text {{ w: string; v?: string }}\n\
             interface Count {{ w: string; v?: number }}\n\
             function make(o: Own): void {{}}\n\
             function set(o: Text): void {{ o.v = 'a'; }}\n\
             function read(o: Count) {{ return o.v; }}\n"
        );
        assert_eq!(read_can_throw(&source), expected, "{own}");
    }
}

/// An entry of a dictionary may be one its values have no arm for when the
/// program has a dictionary with that arm besides all of its own.
#[test]
fn a_wider_dictionary_shares_its_entries() {
    for (wide, expected) in [
        ("number | string", true),
        ("number | null", true),
        // It reads as an entry that is not there.
        ("number | undefined", false),
        // Neither has the values of the other, and nothing is narrower.
        ("string | boolean", false),
        ("number", false),
    ] {
        let source = format!(
            "function read(o: Record<string, number>) {{ return o['v']; }}\n\
             function other(o: Record<string, {wide}>): void {{}}\n"
        );
        assert_eq!(read_can_throw(&source), expected, "{wide}");
    }
}

/// `Object.assign` through `any` writes the entries an object literal states, at the
/// types it states; an object that something else holds may have any other entry.
#[test]
fn an_assigned_literal_writes_its_own_entries() {
    for (write, expected) in [
        ("Object.assign(o, { v: 2 });", false),
        ("Object.assign(o, { w: 'a' });", false),
        ("Object.assign(o, { v: 'a' });", true),
        ("Object.assign(o, { w: 'a' }, { v: 'a' });", true),
        (
            "const from: { w: string; v?: string } = { w: 'a' }; from.v = 'a'; Object.assign(o, from);",
            true,
        ),
        ("o.v = 2;", false),
        ("o.v = 'a';", true),
    ] {
        let source = format!(
            "interface Own {{ [key: string]: number; v: number }}\n\
             function set(o: any): void {{ {write} }}\n\
             function read(o: Own) {{ return o.v; }}\n"
        );
        assert_eq!(read_can_throw(&source), expected, "{write}");
    }
}

/// The shared cases of `proofs/cases/open.json`, which `AnTT` runs on the model:
/// a named property is read past its field exactly where a key the program
/// computes, or a view with a wider type, may have written it.
#[test]
fn a_named_property_of_an_open_record_is_checked() {
    #[expect(
        clippy::struct_excessive_bools,
        reason = "the facts of a shared case, one for each field of the file"
    )]
    #[derive(serde::Deserialize)]
    struct Case {
        name: String,
        open: bool,
        whole: bool,
        removes: bool,
        wide: bool,
        answer: String,
    }
    #[derive(serde::Deserialize)]
    struct Cases {
        cases: Vec<Case>,
    }
    let cases: Cases = serde_json::from_str(include_str!("../../../../proofs/cases/open.json"))
        .unwrap_or_else(|error| fail(error.to_string()));
    assert!(!cases.cases.is_empty());
    for case in cases.cases {
        let signature = match (case.open, case.whole) {
            (true, true) => "[key: string]: number; ",
            (true, false) => "[key: string]: number | string; ",
            (false, _) => "",
        };
        let removal = if case.removes { "delete o[key];" } else { "" };
        let write = if case.wide { "o.v = 'a';" } else { "" };
        let source = format!(
            "interface Own {{ {signature}v: number }}\n\
             interface Wide {{ v: number | string }}\n\
             interface Bag {{ [key: string]: number; other: number }}\n\
             function set(o: Wide): void {{ {write} }}\n\
             function drop(o: Bag, key: string): void {{ {removal} }}\n\
             function read(o: Own) {{ return o.v; }}\n"
        );
        assert_eq!(
            read_can_throw(&source),
            case.answer == "checked",
            "{}",
            case.name
        );
    }
}

/// A generic function may erase its type parameter, and then what it writes in a record
/// over it is of any type.
#[test]
fn a_write_at_a_type_parameter_reaches_the_reads_of_the_object() {
    let types = "interface Own<T> { v: T; w: string }\n\
        function set<T>(o: Own<T>, v: T): void { o.v = v; }\n";
    let other = "interface Own<T> { v: T; w: string }\n\
        function set<T>(o: Own<T>): void { o.w = 'a'; }\n";
    for (program, expected) in [(types, true), (other, false)] {
        let source = format!("{program}function read(o: Own<number>) {{ return o.v; }}\n");
        assert_eq!(read_can_throw(&source), expected, "{program}");
    }
}
