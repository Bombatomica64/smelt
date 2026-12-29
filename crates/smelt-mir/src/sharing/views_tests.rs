//! Which locals of a TypeScript source refer to an element where it is, and where
//! they give the list back.

use std::collections::HashSet;

use super::{Facts, LoanEnd, References};
use crate::testing::{fail, optimized};
use crate::{BodyOwner, LocalKind};

/// How the variable `local` holds the element it is given.
#[derive(Debug, PartialEq, Eq)]
enum Holds {
    /// It owns a copy.
    Copy,
    /// It refers to the element, and keeps the list until it is assigned again or
    /// the function ends.
    Kept,
    /// It refers to the element, and gives the list back in this many places.
    GivenBack(usize),
}

/// How the variable `local` of `function` holds the element it is given.
fn holds(source: &str, function: &str, local: &str) -> Holds {
    let mir = optimized(source);
    let none: HashSet<smelt_hir::Symbol> = HashSet::new();
    let found = References::of(&mir, &none, false, &Facts::of(&mir, &none))
        .unwrap_or_else(|| fail("no answer".to_owned()));
    let is_wanted = |name| mir.symbols.get(name);
    let Some(body) = mir
        .functions
        .iter()
        .find(|it| is_wanted(it.name) == Some(function))
    else {
        fail(format!("no function `{function}`"))
    };
    let named = |kind: &LocalKind| matches!(kind, LocalKind::UserBinding(symbol) if mir.symbols.get(*symbol) == Some(local));
    let ids: Vec<_> = body
        .locals
        .iter()
        .zip(0..)
        .filter(|(decl, _)| named(&decl.kind))
        .map(|(_, index)| crate::LocalId(index))
        .collect();
    if ids.is_empty() {
        fail(format!("no local `{local}` in `{function}`"))
    }
    let views = found.views.get(&BodyOwner::Function(body.id));
    let Some((all, id)) = views.and_then(|it| {
        let id = ids.iter().find(|id| it.views.contains_key(id))?;
        Some((it, *id))
    }) else {
        return Holds::Copy;
    };
    let ends: Vec<LoanEnd> = all
        .ends
        .iter()
        .filter(|(view, _)| *view == id)
        .map(|(_, end)| *end)
        .collect();
    if ends.is_empty() {
        Holds::Kept
    } else {
        Holds::GivenBack(ends.len())
    }
}

/// A loop over the records `xs`, in a function `f` with some parameters besides.
fn walk(others: &str, body: &str) -> String {
    format!(
        "type R = {{ name: string }};\n\
         function size(r: R): number {{ return r.name.length + r.name.length; }}\n\
         export function f(xs: R[]{others}): number {{\n\
         \x20 let n = 0;\n\
         \x20 for (let i = 0; i < xs.length; i++) {{\n\
         \x20   const item = xs[i];\n\
         \x20   {body}\n\
         \x20 }}\n\
         \x20 return n;\n\
         }}\n"
    )
}

/// es-toolkit's `countBy`: the element is only handed to a callback.
const COUNT_BY: &str = "function countBy<T>(arr: T[], mapper: (item: T, index: number) => string): number {\n\
     \x20 let n = 0;\n\
     \x20 for (let i = 0; i < arr.length; i++) {\n\
     \x20   const item = arr[i];\n\
     \x20   const key = mapper(item, i);\n\
     \x20   n += key.length;\n\
     \x20 }\n\
     \x20 return n;\n\
     }\n";

#[test]
fn an_element_only_handed_to_a_callback_is_read_in_place() {
    let source = format!(
        "{COUNT_BY}export function run(xs: {{ name: string }}[]): number {{\n\
         \x20 return countBy(xs, (x) => x.name);\n\
         }}\n"
    );
    assert_eq!(holds(&source, "count_by", "item"), Holds::Kept);
}

/// The callback runs while the element is handed to it, and writes the list.
#[test]
fn an_element_handed_to_a_callback_that_pushes_to_its_list_is_copied() {
    let source = format!(
        "{COUNT_BY}export function run(xs: {{ name: string }}[]): number {{\n\
         \x20 return countBy(xs, (x) => {{ xs.push(x); return x.name; }});\n\
         }}\n"
    );
    assert_eq!(holds(&source, "count_by", "item"), Holds::Copy);
}

#[test]
fn an_element_used_after_its_list_is_written_is_copied() {
    let source = walk("", "xs[i] = { name: \"x\" }; n += size(item);");
    assert_eq!(holds(&source, "f", "item"), Holds::Copy);
}

#[test]
fn a_view_gives_its_list_back_before_the_list_is_written() {
    let source = walk("", "n += size(item); xs.push({ name: \"x\" });");
    assert_eq!(holds(&source, "f", "item"), Holds::GivenBack(1));
}

/// Two parameters may be the same list.
#[test]
fn a_write_of_another_list_counts_unless_the_two_are_known_to_differ() {
    let source = walk(", ys: R[]", "ys.push({ name: \"x\" }); n += size(item);");
    assert_eq!(holds(&source, "f", "item"), Holds::Copy);
    let own = walk(
        "",
        "const ys: R[] = []; ys.push({ name: \"x\" }); n += size(item) + ys.length;",
    );
    assert_eq!(holds(&own, "f", "item"), Holds::Kept);
}

/// The copy is made where the element is kept, on the way that keeps it.
#[test]
fn an_element_kept_on_one_way_is_copied_there() {
    let source = "export function keep(items: { v: number }[]): { v: number }[] {\n\
         \x20 const kept: { v: number }[] = [];\n\
         \x20 for (let i = 0; i < items.length; i++) {\n\
         \x20   const item = items[i];\n\
         \x20   if (item.v > 0) kept.push(item);\n\
         \x20 }\n\
         \x20 return kept;\n\
         }\n";
    assert_eq!(holds(source, "keep", "item"), Holds::Kept);
}

#[test]
fn a_tuple_element_read_by_component_is_read_in_place() {
    let source = "export function total(entries: [string, { v: number }][]): number {\n\
         \x20 let sum = 0;\n\
         \x20 for (let i = 0; i < entries.length; i++) {\n\
         \x20   const entry = entries[i];\n\
         \x20   sum += entry[1].v + entry[0].length;\n\
         \x20 }\n\
         \x20 return sum;\n\
         }\n";
    assert_eq!(holds(source, "total", "entry"), Holds::Kept);
}

/// Each `return`, `break` and `continue` leaves by its own way, and the list is
/// written on it.
#[test]
fn a_view_is_given_back_on_every_way_out() {
    let left = walk(
        "",
        "if (item.name === \"a\") { xs.pop(); return n; }\n\
         if (item.name === \"b\") { xs.pop(); break; }\n\
         if (item.name === \"c\") { xs.pop(); continue; }\n\
         n += size(item);",
    );
    assert!(matches!(holds(&left, "f", "item"), Holds::GivenBack(_)));
}

/// The throw leaves no statement to give the list back at, and the handler writes
/// the list.
#[test]
fn an_element_used_by_a_call_whose_throw_is_caught_and_writes_is_copied() {
    let thrown = |handler: &str| {
        walk(
            ", check: (r: R) => number",
            &format!("try {{ n += check(item); }} catch {{ {handler} }}"),
        )
    };
    let calls = |source: String| {
        format!(
            "{source}export function run(): number {{ return f([{{ name: \"a\" }}], (r) => {{ if (r.name === \"\") throw new Error(\"no\"); return 1; }}); }}\n"
        )
    };
    assert_eq!(holds(&calls(thrown("n -= 1;")), "f", "item"), Holds::Kept);
    assert_eq!(holds(&calls(thrown("xs.pop();")), "f", "item"), Holds::Copy);
}

/// The inner view borrows both lists, so the outer one stays while it is held.
#[test]
fn an_element_of_an_element_keeps_both_lists() {
    let nested = |after: &str| {
        format!(
            "type R = {{ name: string }};\n\
             export function f(rows: R[][], i: number, j: number): number {{\n\
             \x20 const row = rows[i];\n\
             \x20 const item = row[j];\n\
             \x20 {after}\n\
             }}\n"
        )
    };
    let read = nested("return item.name.length;");
    assert_eq!(holds(&read, "f", "row"), Holds::Kept);
    assert_eq!(holds(&read, "f", "item"), Holds::Kept);
    let written = nested("rows.pop(); return item.name.length;");
    assert_eq!(holds(&written, "f", "item"), Holds::Copy);
}
