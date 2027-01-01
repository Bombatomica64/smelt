//! Which records are wrapped where they are seen at other type arguments.

use smelt_frontend_ts::{HirCtx, to_hir};
use smelt_hir::FileId;

use super::wrapped_records;

/// The type of a property `x` of `Page<V>`, and whether a `Page` with it is wrapped. `Box`
/// is a record of its own, `Holder` a class, and `Plain` a record that is not wrapped.
const PROPERTIES: [(&str, bool); 34] = [
    ("V", true),
    ("V | undefined", true),
    ("number", true),
    ("Box<V>", true),
    ("Box<V> | null", true),
    ("Box<Box<V>>", true),
    ("Page<V> | undefined", true),
    ("V[]", true),
    ("V[][]", true),
    ("(V | undefined)[]", true),
    ("Box<V>[]", true),
    ("(Box<V> | undefined)[]", true),
    ("Box<V>[][]", true),
    ("Page<V>[]", true),
    ("Map<string, V>", true),
    ("Map<V, number>", true),
    ("Set<V>", true),
    ("() => V", true),
    ("(() => Box<V>) | undefined", true),
    ("[string, Box<number>]", true),
    ("Box<V> | string", false),
    ("Box<V>[] | string", false),
    ("(Box<V> | string)[]", false),
    ("V | V[]", false),
    ("Page<V> | string", false),
    ("[V, number]", false),
    ("[Box<V>, number][]", false),
    ("Record<string, V>", false),
    ("Record<string, Box<V>>", false),
    ("Map<string, Box<V>>", false),
    ("Set<Box<V>>", false),
    ("Promise<V>", false),
    ("Holder<V>", false),
    ("Plain<V>[]", false),
];

#[test]
fn a_record_is_wrapped_where_each_property_is_seen_in_place() {
    let mut wrong = Vec::new();
    for (ty, expected) in PROPERTIES {
        let program = format!(
            "interface Box<V> {{ value: V }}
             interface Plain<V> {{ pair: [V, number] }}
             class Holder<V> {{ constructor(public value: V) {{}} }}
             interface Page<V> {{ own: V; x: {ty} }}
             export function read(page: Page<unknown>, plain: Plain<number>, held: Holder<number>): unknown {{
                 return [page.own, plain.pair, held.value];
             }}"
        );
        let mut ctx = HirCtx::new();
        let found = to_hir(&program, FileId(0), &mut ctx);
        let Some(mir) = found
            .ok()
            .and_then(|_| smelt_mir::lower_hir(&ctx.krate).ok())
        else {
            wrong.push(format!("{ty}: no MIR"));
            continue;
        };
        let wrapped = wrapped_records(&mir)
            .iter()
            .any(|record| mir.symbols.get(*record) == Some("Page"));
        if wrapped != expected {
            wrong.push(format!("{ty}: not {expected}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The type of a property `x` of `Page<V>` that gives a `Match`, whose function
/// takes a union that has no type at other type arguments.
const UNTYPED_THERE: [&str; 4] = [
    "() => Match<V>",
    "(() => Match<V> | undefined) | undefined",
    "() => Match<V>[]",
    "() => Outer<V>",
];

/// A page that gives such a record is seen at other type arguments without
/// the type it does not have, though the record is written and so no harmless copy.
#[test]
fn a_record_without_a_type_at_other_arguments_is_not_asked_for_it() {
    let mut wrong = Vec::new();
    for ty in UNTYPED_THERE {
        let program = format!(
            "interface Match<V> {{ own: V; match: <I>(value: I | V) => boolean }}
             interface Outer<V> {{ inner: Match<V> }}
             interface Page<V> {{ own: V; x: {ty} }}
             function write(page: Page<unknown>): void {{ page.own = 1; console.log(page.x); }}
             export function run(page: Page<string>, match: Match<string>): void {{
                 match.own = 'n';
                 write(page);
             }}"
        );
        let mut ctx = HirCtx::new();
        let found = to_hir(&program, FileId(0), &mut ctx);
        let Some(mut mir) = found
            .ok()
            .and_then(|_| smelt_mir::lower_hir(&ctx.krate).ok())
        else {
            wrong.push(format!("{ty}: no MIR"));
            continue;
        };
        smelt_mir::opt::optimize(&mut mir);
        if let Err(error) = crate::emit_source(&mir) {
            wrong.push(format!("{ty}: {error}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
