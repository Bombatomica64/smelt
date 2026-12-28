//! Fixture tests for the element-borrow analysis.
//!
//! Each test lowers a small TypeScript program through the real frontend and
//! MIR pipeline and asserts how one list's element reads may borrow, in one
//! function, with the verdict of each read in a statement that runs code.

use super::{
    ElementBorrow, ElementLocalVerdict, HazardRoute, ListBorrowFacts, OwnedUse, RangeHazard,
    SiteVerdict, method_walks_that_write,
};
use crate::test_programs::{lowered, mir_of};
use crate::{BodyKey, LocalId, LocalKind};

/// How a list's element reads borrow, and the verdict of each read that runs
/// code.
type Borrowing = (ElementBorrow, Vec<SiteVerdict>);

/// How element reads of the list parameter or binding `list` in `function`
/// borrow, and the verdicts of its reads in statements that run code.
///
/// An absent function or binding, or a list none of whose reads runs code, is
/// an error, so a fixture that stops producing the shape it is about fails
/// loudly.
fn borrow_of(source: &str, function: &str, list: &str) -> Result<Borrowing, String> {
    let mir = mir_of(source)?;
    let facts = ListBorrowFacts::compute(&mir);
    let func = mir
        .functions
        .iter()
        .find(|func| mir.symbols.get(func.name) == Some(function))
        .ok_or_else(|| format!("no function `{function}`"))?;
    let named = |kind: &LocalKind| match kind {
        LocalKind::UserBinding(symbol)
        | LocalKind::Param {
            symbol: Some(symbol),
        } => mir.symbols.get(*symbol) == Some(list),
        LocalKind::Param { symbol: None } | LocalKind::Temp => false,
    };
    let position = func
        .locals
        .iter()
        .position(|decl| named(&decl.kind))
        .ok_or_else(|| format!("no local `{list}` in `{function}`"))?;
    let local = LocalId(u32::try_from(position).map_err(|error| error.to_string())?);
    let body = BodyKey::Function(func.id);
    let verdicts: Vec<SiteVerdict> = facts
        .sites()
        .iter()
        .filter(|site| site.body == body && site.list == local)
        .map(|site| site.verdict)
        .collect();
    if verdicts.is_empty() {
        return Err(format!(
            "no element read of `{list}` in `{function}` runs code"
        ));
    }
    Ok((facts.element_borrow(body, local), verdicts))
}

/// `sumBy`: a loop invoking a callback parameter on each element.
const SUM_BY: &str = "function sumBy(items: number[], f: (x: number) => number): number {\n\
     \x20 let total = 0;\n\
     \x20 for (let i = 0; i < items.length; i++) {\n\
     \x20   total += f(items[i]);\n\
     \x20 }\n\
     \x20 return total;\n\
     }\n";

#[test]
fn a_callback_that_touches_no_list_lets_the_loop_hold_its_borrow() {
    let source = format!(
        "{SUM_BY}export function run(xs: number[]): number {{\n\
         \x20 return sumBy(xs, (x) => x * 2);\n\
         }}\n"
    );
    assert_eq!(
        borrow_of(&source, "sum_by", "items"),
        Ok((
            ElementBorrow::Hold,
            vec![SiteVerdict::CallerChecked { bindings: 1 }]
        ))
    );
}

#[test]
fn a_function_only_called_from_outside_holds_its_borrow() {
    let source = "export function sumBy(items: number[], f: (x: number) => number): number {\n\
         \x20 let total = 0;\n\
         \x20 for (let i = 0; i < items.length; i++) {\n\
         \x20   total += f(items[i]);\n\
         \x20 }\n\
         \x20 return total;\n\
         }\n";
    assert_eq!(
        borrow_of(source, "sum_by", "items"),
        Ok((
            ElementBorrow::Hold,
            vec![SiteVerdict::CallerChecked { bindings: 0 }]
        ))
    );
}

#[test]
fn a_callback_pushing_to_the_callers_alias_releases_the_borrow() {
    let source = format!(
        "{SUM_BY}export function run(xs: number[]): number {{\n\
         \x20 return sumBy(xs, (x) => {{ xs.push(x); return x; }});\n\
         }}\n"
    );
    assert_eq!(
        borrow_of(&source, "sum_by", "items"),
        Ok((
            ElementBorrow::Release,
            vec![SiteVerdict::Hazard(HazardRoute::CapturedAlias)]
        ))
    );
}

#[test]
fn a_callback_writing_the_array_it_is_handed_releases_the_borrow() {
    let source = "function each(items: number[], f: (x: number, i: number, a: number[]) => void): void {\n\
         \x20 for (let i = 0; i < items.length; i++) {\n\
         \x20   f(items[i], i, items);\n\
         \x20 }\n\
         }\n\
         export function run(xs: number[]): void {\n\
         \x20 each(xs, (x, i, a) => { a.push(x); });\n\
         }\n";
    assert_eq!(
        borrow_of(source, "each", "items"),
        Ok((
            ElementBorrow::Release,
            vec![SiteVerdict::Hazard(HazardRoute::ArgumentMutated)]
        ))
    );
}

/// `meanBy` wraps its callback in a closure and hands it to `sumBy`.
const MEAN_BY: &str = "function meanBy(items: number[], f: (x: number) => number): number {\n\
     \x20 return sumBy(items, (x) => f(x)) / items.length;\n\
     }\n";

#[test]
fn a_wrapper_chain_is_checked_at_the_outermost_binding() {
    let safe = format!(
        "{SUM_BY}{MEAN_BY}export function run(xs: number[]): number {{\n\
         \x20 return meanBy(xs, (x) => x + 1);\n\
         }}\n"
    );
    assert_eq!(
        borrow_of(&safe, "sum_by", "items"),
        Ok((
            ElementBorrow::Hold,
            vec![SiteVerdict::CallerChecked { bindings: 2 }]
        ))
    );

    // `ys` may be the very list `xs` is: two parameters may alias.
    let hazard = format!(
        "{SUM_BY}{MEAN_BY}export function run(xs: number[], ys: number[]): number {{\n\
         \x20 return meanBy(xs, (x) => {{ ys.push(x); return x; }});\n\
         }}\n"
    );
    assert_eq!(
        borrow_of(&hazard, "sum_by", "items"),
        Ok((
            ElementBorrow::Release,
            vec![SiteVerdict::Hazard(HazardRoute::CapturedAlias)]
        ))
    );
}

#[test]
fn a_fresh_list_only_read_by_callees_is_out_of_every_callbacks_reach() {
    let source = format!(
        "{SUM_BY}{MEAN_BY}export function run(xs: number[]): number {{\n\
         \x20 const copy = xs.slice();\n\
         \x20 return meanBy(copy, (x) => {{ xs.push(x); return x; }});\n\
         }}\n"
    );
    let outcome = borrow_of(&source, "sum_by", "items");
    assert_eq!(outcome.map(|(borrow, _)| borrow), Ok(ElementBorrow::Hold));
}

#[test]
fn a_callee_writing_the_list_in_the_reading_statement_releases_the_borrow() {
    let source = "function bump(a: number[], v: number): number {\n\
         \x20 a.push(v);\n\
         \x20 return v;\n\
         }\n\
         export function run(xs: number[]): number {\n\
         \x20 let total = 0;\n\
         \x20 for (let i = 0; i < xs.length; i++) {\n\
         \x20   total += bump(xs, xs[i]);\n\
         \x20 }\n\
         \x20 return total;\n\
         }\n";
    let outcome = borrow_of(source, "run", "xs");
    assert!(
        outcome
            .as_ref()
            .is_ok_and(|(borrow, verdicts)| *borrow == ElementBorrow::Release
                && verdicts.contains(&SiteVerdict::Hazard(HazardRoute::ArgumentMutated))),
        "{outcome:?}"
    );
}

#[test]
fn a_statement_writing_the_list_it_reads_releases_the_borrow() {
    let source = "export function shiftLeft(xs: string[]): void {\n\
         \x20 for (let i = 1; i < xs.length; i++) {\n\
         \x20   xs[i - 1] = xs[i];\n\
         \x20 }\n\
         }\n";
    let outcome = borrow_of(source, "shift_left", "xs");
    assert!(
        outcome
            .as_ref()
            .is_ok_and(|(borrow, verdicts)| *borrow == ElementBorrow::Release
                && verdicts.contains(&SiteVerdict::Hazard(HazardRoute::StatementWrite))),
        "{outcome:?}"
    );
}

/// The verdict on the element local `local` of `function`: a binding
/// `local = list[..]` the analysis found. An absent function or local, or a
/// local the analysis did not take for an element local, is an error.
fn element_local_of(
    source: &str,
    function: &str,
    local: &str,
) -> Result<ElementLocalVerdict, String> {
    let mir = mir_of(source)?;
    let facts = ListBorrowFacts::compute(&mir);
    let func = mir
        .functions
        .iter()
        .find(|func| mir.symbols.get(func.name) == Some(function))
        .ok_or_else(|| format!("no function `{function}`"))?;
    let position = func
        .locals
        .iter()
        .position(|decl| {
            matches!(decl.kind, LocalKind::UserBinding(symbol) if mir.symbols.get(symbol) == Some(local))
        })
        .ok_or_else(|| format!("no local `{local}` in `{function}`"))?;
    let id = LocalId(u32::try_from(position).map_err(|error| error.to_string())?);
    let body = BodyKey::Function(func.id);
    let found = facts
        .element_locals()
        .iter()
        .find(|candidate| candidate.body == body && candidate.local == id)
        .ok_or_else(|| format!("`{local}` in `{function}` is not an element local"))?;
    let view = facts.element_view(body, id) == Some(found.list);
    if view != (found.verdict == ElementLocalVerdict::View) {
        return Err(format!(
            "`element_view` disagrees with the verdict {:?}",
            found.verdict
        ));
    }
    Ok(found.verdict)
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
fn an_element_local_only_handed_to_a_pure_callback_is_a_view() {
    let source = format!(
        "{COUNT_BY}export function run(xs: {{ name: string }}[]): number {{\n\
         \x20 return countBy(xs, (x) => x.name);\n\
         }}\n"
    );
    assert_eq!(
        element_local_of(&source, "count_by", "item"),
        Ok(ElementLocalVerdict::View)
    );
}

#[test]
fn an_element_local_across_a_callback_pushing_to_an_alias_is_released() {
    let source = format!(
        "{COUNT_BY}export function run(xs: {{ name: string }}[]): number {{\n\
         \x20 return countBy(xs, (x) => {{ xs.push(x); return x.name; }});\n\
         }}\n"
    );
    assert_eq!(
        element_local_of(&source, "count_by", "item"),
        Ok(ElementLocalVerdict::Released(RangeHazard::Write(
            HazardRoute::CapturedAlias
        )))
    );
}

/// A write outside the reading statement still ends the view: the local
/// lives across it.
#[test]
fn an_element_local_across_a_write_to_its_list_is_released() {
    let source = "export function rotate(items: string[]): string {\n\
         \x20 let out = \"\";\n\
         \x20 for (let i = 0; i < items.length; i++) {\n\
         \x20   const item = items[i];\n\
         \x20   items[i] = \"x\";\n\
         \x20   out += item;\n\
         \x20 }\n\
         \x20 return out;\n\
         }\n";
    let verdict = element_local_of(source, "rotate", "item");
    assert!(
        matches!(
            verdict,
            Ok(ElementLocalVerdict::Released(RangeHazard::Write(_)))
        ),
        "{verdict:?}"
    );
}

#[test]
fn an_element_local_pushed_elsewhere_needs_its_copy() {
    let source = "export function keep(items: { v: number }[]): { v: number }[] {\n\
         \x20 const kept: { v: number }[] = [];\n\
         \x20 for (let i = 0; i < items.length; i++) {\n\
         \x20   const item = items[i];\n\
         \x20   if (item.v > 0) kept.push(item);\n\
         \x20 }\n\
         \x20 return kept;\n\
         }\n";
    assert_eq!(
        element_local_of(source, "keep", "item"),
        Ok(ElementLocalVerdict::Owned(OwnedUse::Stored))
    );
}

/// The components of a tuple element are read in place.
#[test]
fn a_tuple_element_read_by_component_is_a_view() {
    let source = "export function total(entries: [string, { v: number }][]): number {\n\
         \x20 let sum = 0;\n\
         \x20 for (let i = 0; i < entries.length; i++) {\n\
         \x20   const entry = entries[i];\n\
         \x20   sum += entry[1].v + entry[0].length;\n\
         \x20 }\n\
         \x20 return sum;\n\
         }\n";
    assert_eq!(
        element_local_of(source, "total", "entry"),
        Ok(ElementLocalVerdict::View)
    );
}

/// How many loops of `source` need the length their list had at the start.
fn bounded_walks(source: &str) -> Result<usize, String> {
    Ok(method_walks_that_write(&lowered(source)?).len())
}

/// `forEach` needs the starting length only where its body can add elements.
#[test]
fn only_a_for_each_that_can_write_its_list_keeps_the_starting_length() {
    let walk = |body: &str| {
        bounded_walks(&format!(
            "export function f(xs: number[]): number {{\n\
             \x20 const out: number[] = [];\n\
             \x20 {body}\n\
             \x20 return out.length;\n\
             }}\n"
        ))
    };
    assert_eq!(walk("xs.forEach((x) => { xs.push(x); });"), Ok(1));
    assert_eq!(walk("xs.forEach((x) => { out.push(x); });"), Ok(0));
    assert_eq!(walk("let n = 0; xs.forEach((x) => { n += x; });"), Ok(0));
    assert_eq!(walk("for (const x of xs) { xs.push(x); }"), Ok(0));
}

/// How the array methods of `run` borrow the lists they walk, in order, in the
/// optimized program: lowering copies a list that the optimizer then moves.
fn walks_of(body: &str) -> Result<Vec<ElementBorrow>, String> {
    let mir = mir_of(&format!(
        "export function run(f: any): void {{ {body} }}\n\
         export function keep(all: number[]): number {{ return all.length; }}\n\
         run((all: any) => {{ all.pop(); }});"
    ))?;
    let facts = ListBorrowFacts::compute(&mir);
    let mut walks = Vec::new();
    for function in &mir.functions {
        for block in &function.blocks {
            let last = super::site_value(None, block.terminator.as_ref());
            for value in block
                .statements
                .iter()
                .filter_map(crate::Statement::value)
                .chain(last)
            {
                if let crate::Rvalue::ListCallback { callback, .. }
                | crate::Rvalue::ListReduce { callback, .. } = value
                {
                    let called = callback.local().ok_or("the callback is no local")?;
                    walks.push(facts.walk_borrow(BodyKey::Function(function.id), called));
                }
            }
        }
    }
    Ok(walks)
}

#[test]
fn a_list_handed_to_the_callback_that_walks_it_is_no_longer_confined() {
    // The list has no name but the one that moves into the call.
    let released = Ok(vec![ElementBorrow::Release]);
    assert_eq!(
        walks_of("[1, 2].map((x, i, all) => { all.pop(); return x; });"),
        released
    );
    assert_eq!(
        walks_of("[1, 2].reduce((sum, x, i, all) => { all.push(x); return sum; }, 0);"),
        released
    );
    // A callback that only reads the list, or does not take it, whatever the
    // unknown code it calls does.
    let held = Ok(vec![ElementBorrow::Hold]);
    assert_eq!(walks_of("[1, 2].map((x, i, all) => keep(all));"), held);
    assert_eq!(
        walks_of("const out: number[] = []; [1, 2].map((x) => { out.push(x); return x; });"),
        held
    );
    assert_eq!(walks_of("[1, 2].map((x) => f(x));"), held);
    assert_eq!(walks_of("[1, 2].map((x, i, all) => f(x));"), held);
    assert_eq!(walks_of("[1, 2].map((x, i, all) => f(all));"), released);
}
