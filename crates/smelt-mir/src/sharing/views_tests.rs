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

/// The element is there for as long as a reference to a field of it is used: here one
/// more use on one of two ways.
#[test]
fn a_view_stays_while_a_field_of_it_is_referred_to() {
    let source = walk(
        "",
        "const name = item.name; if (name.length > 3) { n += name.length; } else { n += 1; }\n\
         \x20   xs.push({ name: \"x\" });",
    );
    assert_eq!(holds(&source, "f", "item"), Holds::GivenBack(2));
}

/// A loop that may not have run leaves no view to give back, though `row`, which may
/// refer to it, is used from before it. Where nothing writes the list, it is kept.
#[test]
fn a_view_that_may_not_be_there_is_not_given_back() {
    let after = |rest: &str| {
        let source = format!(
            "function size(text: string): number {{ return text.length; }}\n\
             export function f(xs: string[], first: string): number {{\n\
             \x20 let row = first;\n\
             \x20 for (const one of xs) row = one;\n\
             \x20 const n = size(row);\n\
             \x20 {rest}\n\
             \x20 return n;\n\
             }}\n"
        );
        holds(&source, "f", "one")
    };
    assert_eq!(after(""), Holds::Kept);
    assert_eq!(after("xs.push(first);"), Holds::Copy);
}

/// The view is there from the start on, in a straight function and in a loop.
#[test]
fn a_view_taken_by_the_first_statement_is_given_back() {
    for body in [
        "const item = items[0]; const n = item.name.length; items.push(more); return n;",
        "do { const item = items[0]; const n = item.name.length; items.push(more);\n\
         if (n > 3) return n; } while (true);",
    ] {
        let source = format!(
            "interface R {{ name: string }}\n\
             export function f(items: R[], more: R): number {{ {body} }}\n"
        );
        assert_eq!(holds(&source, "f", "item"), Holds::GivenBack(1), "{body}");
    }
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

/// A function that only looks at the element does not keep it: the way that ends there
/// makes no copy.
#[test]
fn an_element_given_to_a_look_is_copied_where_it_is_kept() {
    let source = "function long(text: string): boolean { return text.length > 3; }\n\
         export function keep(items: string[], kept: string[]): number {\n\
         \x20 for (let i = 0; i < items.length; i++) {\n\
         \x20   const item = items[i];\n\
         \x20   if (long(item)) return i;\n\
         \x20   kept.push(item);\n\
         \x20 }\n\
         \x20 return -1;\n\
         }\n";
    assert_ne!(holds(source, "keep", "item"), Holds::Copy);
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

/// The part of `o` that leaves it takes the list along, so the view of an element has to
/// be over by then. While a part beside that one leaves, the view stays, up to the last
/// read of the list, which takes it out of `o`.
#[test]
fn a_view_is_over_before_the_part_with_its_list_leaves() {
    let given = |part: &str, after: &str| {
        format!(
            "type R = {{ name: string }};\n\
             type Tree = {{ rows: R[]; label: string[] }};\n\
             type Order = {{ tree: Tree; other: Tree }};\n\
             function made(n: number): Order {{ const t = (): Tree => ({{ rows: [{{ name: `n${{n}}` }}], label: [] }}); return {{ tree: t(), other: t() }}; }}\n\
             export function f(n: number, i: number): number {{\n\
             \x20 const o = made(n);\n\
             \x20 const item = o.tree.rows[i];\n\
             \x20 let size = item.name.length + item.name.length;\n\
             \x20 const gone = {part}; size += gone.label.length; {after}\n\
             \x20 return size;\n\
             }}\n"
        )
    };
    let used = "size += item.name.length + o.tree.rows.length;";
    assert_eq!(
        holds(&given("o.tree", ""), "f", "item"),
        Holds::GivenBack(1)
    );
    assert_eq!(
        holds(&given("o.other", used), "f", "item"),
        Holds::GivenBack(1)
    );
}

/// Whether the variable `local` of `f` refers to a part of another variable.
fn refers(body: &str, local: &str) -> bool {
    let source = format!(
        "type Home = {{ street: string; no: string }};\n\
         type User = {{ name: string; home: Home }};\n\
         function put(list: User[], u: User): void {{ list[0] = u; }}\n\
         function size(u: User): number {{ return u.name.length + u.name.length; }}\n\
         function made(name: string): User {{ return {{ name, home: {{ street: name, no: name }} }}; }}\n\
         export function f(into: User[], u: User, v: User, first: boolean): number {{\n\
         {body}\n}}\n"
    );
    let mir = optimized(&source);
    let none: HashSet<smelt_hir::Symbol> = HashSet::new();
    let found = References::of(&mir, &none, false, &Facts::of(&mir, &none))
        .unwrap_or_else(|| fail("no answer".to_owned()));
    let is_wanted = |kind: &LocalKind| matches!(kind, LocalKind::UserBinding(symbol) if mir.symbols.get(*symbol) == Some(local));
    let owner = mir.bodies().find(|it| {
        let mut kinds = it.locals.iter().map(|decl| &decl.kind);
        kinds.any(is_wanted)
    });
    let Some(row) = owner else {
        fail(format!("no local `{local}`"))
    };
    let references = found.views.get(&row.owner).map(|it| &it.references);
    let mut ids = row.locals.iter().zip(0..);
    ids.any(|(decl, index)| {
        is_wanted(&decl.kind) && references.is_some_and(|all| all.contains(&crate::LocalId(index)))
    })
}

#[test]
fn a_field_that_is_only_looked_at_is_read_in_place() {
    let looked =
        "const name = u.name; into.push(v); return name.length + name.length + u.name.length;";
    assert!(refers(looked, "name"));
}

/// The program moves `u` into the list: it is its last use.
#[test]
fn a_field_of_a_variable_that_is_given_away_is_no_reference() {
    let given = "const name = u.name; into.push(u); return name.length + name.length;";
    assert!(!refers(given, "name"));
    // One copy of `w` would do for both, and the program moves it.
    let both = "const w: User = { name: \"w\" + u.name, home: v.home };\n\
         const name = w.name; const no = w.home.no; into.push(w);\n\
         return name.length + name.length + no.length + no.length;";
    assert!(!refers(both, "name"));
    // `home` owns a copy then, and `street` refers to that.
    let through = "const home = u.home; const street = home.street; into.push(u);\n\
         return street.length + street.length + home.street.length;";
    assert!(!refers(through, "home"));
    assert!(refers(through, "street"));
    // Nothing uses the two inner records once `w` is given away, only what was reached
    // through them.
    let further = "const w: User = { name: \"w\" + u.name, home: v.home };\n\
         const street = w.home.street; const no = w.home.no; into.push(w);\n\
         return street.length + street.length + no.length + no.length;";
    assert!(!refers(further, "street"));
}

/// Of two single copies, the one of the text and not of the record it is in.
#[test]
fn the_smaller_of_two_copies_is_made() {
    let read = "const home = u.home; const street = home.street; into.push(u);\n\
         return street.length + street.length;";
    assert!(refers(read, "home"));
    assert!(!refers(read, "street"));
}

#[test]
fn a_local_given_one_of_two_variables_refers_to_it() {
    let variables = "let w = u; if (first) w = v; return w.name.length + w.name.length;";
    assert!(refers(variables, "w"));
}

/// The move is free, and what refers to a part of the value then needs no other
/// variable to stay.
#[test]
fn a_name_that_is_handed_a_value_nothing_needs_again_owns_it() {
    let handed = "const w = made(u.name); const home = w.home;\n\
         return home.no.length + home.street.length + w.name.length + w.home.no.length;";
    assert!(!refers(handed, "w"));
    assert!(refers(handed, "home"));
    let needed = "const w = made(u.name); const other = w; const name = other.name;\n\
         return name.length + name.length + w.name.length + other.home.no.length;";
    let part = "const { home } = made(u.name); const street = home.street;\n\
         return street.length + street.length + home.street.length + home.no.length;";
    assert!(!refers(part, "home"));
    assert!(refers(part, "street"));
    assert!(!refers(needed, "w"));
    assert!(refers(needed, "other"));
    assert!(refers(needed, "name"));
}

/// A reference holds no copy, so a local that is given one somewhere owns.
#[test]
fn a_local_that_is_given_a_copy_on_one_way_is_no_reference() {
    let kept = "let name = u.name; if (first) name = v.name; return name.length + name.length + u.name.length + v.name.length;";
    assert!(refers(kept, "name"));
    let rebound = "let w = v; let name = u.name; if (first) name = w.name;\n\
         w = { name: \"w\", home: u.home };\n\
         into.push(w); return name.length + name.length + u.name.length + v.name.length;";
    assert!(!refers(rebound, "name"));
}

/// A function that writes into a list takes it by a `&mut`, which no other name of the
/// list outlives, although both are handles of one list.
#[test]
fn a_name_of_a_list_that_is_given_to_be_written_is_no_reference() {
    let read = "const ws = [u, v]; const xs = ws; let n = 0;\n\
         for (let i = 0; i < 2; i++) { n += size(xs[i]); WRITE n += size(xs[i]); }\n\
         return n + ws.length;";
    assert!(refers(&read.replace("WRITE", ""), "xs"));
    assert!(!refers(&read.replace("WRITE", "put(ws, v);"), "xs"));
}

/// A function `f` that looks `k` up in the `Map` `items`, with some parameters besides.
fn lookup(others: &str, body: &str) -> String {
    format!(
        "type R = {{ name: string; n: number }};\n\
         function size(r: R): number {{ return r.name.length + r.name.length; }}\n\
         function drops(r: R, from: Map<string, R>): number {{ from.delete(r.name); return size(r); }}\n\
         export function f(items: Map<string, R>, k: string, more: R{others}): number {{\n\
         \x20 const found = items.get(k);\n\
         \x20 if (found === undefined) return 0;\n\
         \x20 {body}\n\
         }}\n"
    )
}

#[test]
fn the_value_of_a_key_that_is_only_looked_at_is_read_in_place() {
    for body in [
        "return found.name.length + found.name.length;",
        "return size(found) + size(found);",
        "found.n += 1; return found.n + size(found);",
    ] {
        assert_eq!(
            holds(&lookup("", body), "f", "found"),
            Holds::Kept,
            "{body}"
        );
    }
}

/// Each statement may write the `Map`, and the value is used after it.
#[test]
fn a_value_used_after_its_map_is_written_is_copied() {
    for write in [
        "items.delete(k);",
        "items.clear();",
        "items.set(k, more);",
        "const other = items; other.delete(k);",
        "others.delete(k);",
        "(items as any).clear();",
        "act();",
        "[1].forEach(() => { items.delete(k); });",
        "const drop = (): void => { items.delete(k); }; drop();",
        "drops(found, items);",
    ] {
        let source = lookup(
            ", others: Map<string, R>, act: () => void",
            &format!("{write} return size(found);"),
        );
        let called = format!(
            "{source}export function run(all: Map<string, R>, r: R): number {{ return f(all, r.name, r, all, () => {{ all.clear(); }}); }}\n"
        );
        assert_eq!(holds(&called, "f", "found"), Holds::Copy, "{write}");
    }
}

#[test]
fn a_view_gives_its_map_back_before_the_map_is_written() {
    for write in ["items.delete(k);", "items.clear();", "items.set(k, more);"] {
        let source = lookup("", &format!("const n = size(found); {write} return n;"));
        assert_ne!(holds(&source, "f", "found"), Holds::Copy, "{write}");
        assert_ne!(holds(&source, "f", "found"), Holds::Kept, "{write}");
    }
}

/// Other code runs while the value is in use: it is taken out before that, and the
/// `Map` given back.
#[test]
fn a_value_used_after_a_wait_is_not_kept_in_place() {
    let source = "type R = { name: string };\n\
         export async function f(items: Map<string, R>, k: string): Promise<number> {\n\
         \x20 const found = items.get(k);\n\
         \x20 if (found === undefined) return 0;\n\
         \x20 await Promise.resolve();\n\
         \x20 return found.name.length + found.name.length;\n\
         }\n";
    assert_eq!(holds(source, "f", "found"), Holds::GivenBack(1));
}

/// A write of a `Set`, of a list or of another `Map` that is made here is none of the
/// `Map` that is read.
#[test]
fn a_write_of_another_container_ends_no_value_of_a_map() {
    for write in [
        "const seen = new Set<string>(); seen.add(k);",
        "const all: string[] = []; all.push(k);",
        "const own = new Map<string, R>(); own.set(k, more);",
    ] {
        let source = lookup("", &format!("{write} return size(found);"));
        assert_eq!(holds(&source, "f", "found"), Holds::Kept, "{write}");
    }
}
