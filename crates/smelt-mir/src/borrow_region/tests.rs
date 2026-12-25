//! Which reads of a field the operation after them may name in place.

use std::collections::BTreeSet;

use super::FieldNames;
use crate::list_borrow::tests::mir_of;

/// The classes every program below uses.
const CLASSES: &str = "class Inner { n: number = 1; items: number[] = []; }\n\
     class Box {\n\
       items: number[] = []; kids: Box[] = []; m: Map<string, number> = new Map();\n\
       inner: Inner = new Inner(); self: Box | undefined = undefined;\n\
       get live(): number[] { this.items = []; return this.items; }\n\
       refill(): number { this.items = [1]; return 2; }\n\
     }\n\
     class Said { toString(): string { return \"s\"; } }\n\
     class Talk { said: Said[] = []; }\n";

/// The fields named in place in the function `f` of `program`.
fn named(program: &str) -> Result<BTreeSet<String>, String> {
    let mir = mir_of(&format!("{CLASSES}{program}\n"))?;
    let function = mir
        .functions
        .iter()
        .find(|function| mir.symbols.get(function.name) == Some("f"))
        .ok_or("no function `f`")?;
    let facts = FieldNames::compute(&mir);
    Ok(facts
        .of(function.as_mir_body().owner)
        .into_iter()
        .flat_map(|names| names.values())
        .filter_map(|(_, field)| mir.symbols.get(*field).map(str::to_owned))
        .collect())
}

/// Check that `program` names exactly `fields` in place.
fn expect_named(program: &str, fields: &[&str]) -> Result<(), String> {
    let found = named(program)?;
    let wanted = fields.iter().map(|field| (*field).to_owned()).collect();
    if found == wanted {
        Ok(())
    } else {
        Err(format!("named {found:?}, expected {wanted:?}: {program}"))
    }
}

#[test]
fn an_operation_on_a_field_names_it() -> Result<(), String> {
    for (program, fields) in [
        (
            "export function f(b: Box, x: number): void { b.items.push(x); }",
            &["items"][..],
        ),
        (
            "export function f(b: Box, x: number): void { b.items[0] = x; }",
            &["items"],
        ),
        (
            "export function f(b: Box): number | undefined { return b.items.pop(); }",
            &["items"],
        ),
        (
            "export function f(b: Box, i: number): number { const x = b.items[i] + 1; return x; }",
            &["items"],
        ),
        (
            "export function f(b: Box): number { return b.items[0]; }",
            &["items"],
        ),
        // A field of a field: both.
        (
            "export function f(b: Box, x: number): void { b.inner.items.push(x); }",
            &["inner", "items"],
        ),
        (
            "export function f(b: Box): number { const x = b.inner.n + 1; return x; }",
            &["inner"],
        ),
    ] {
        expect_named(program, fields)?;
    }
    Ok(())
}

#[test]
fn a_field_that_may_change_first_keeps_its_temporary() -> Result<(), String> {
    for program in [
        // The argument replaces the field.
        "export function f(b: Box): void { b.items.push(b.refill()); }",
        // So does code nobody can name.
        "export function f(b: Box, g: () => number): void { b.items.push(g()); }",
        // A getter runs code.
        "export function f(b: Box, x: number): void { b.live.push(x); }",
        // The elements convert themselves.
        "export function f(t: Talk): string { return t.said.join(); }",
        // A callback runs while the list is walked.
        "export function f(b: Box, g: (x: number) => number): number[] { return b.items.map(g); }",
        // The list is kept: a handle is what is wanted.
        "export function f(b: Box): number[] { const kept = b.items; b.items = []; return kept; }",
    ] {
        expect_named(program, &[])?;
    }
    Ok(())
}
