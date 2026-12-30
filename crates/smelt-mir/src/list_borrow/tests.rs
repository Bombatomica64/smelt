//! Fixture tests for the element-borrow analysis.
//!
//! Each test lowers a small TypeScript program through the real frontend and
//! MIR pipeline and asserts how one list's element reads may borrow, in one
//! function, with the verdict of each read in a statement that runs code.

use super::{ElementBorrow, HazardRoute, ListBorrowFacts, SiteVerdict, method_walks_that_write};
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
fn a_fresh_list_that_a_callback_has_under_another_name_is_in_its_reach() {
    let source = format!(
        "{SUM_BY}{MEAN_BY}export function run(xs: number[]): number {{\n\
         \x20 const copy = xs.slice();\n\
         \x20 const other = copy;\n\
         \x20 return meanBy(copy, (x) => {{ other.push(x); return x; }});\n\
         }}\n"
    );
    let outcome = borrow_of(&source, "sum_by", "items");
    assert_eq!(
        outcome.map(|(borrow, _)| borrow),
        Ok(ElementBorrow::Release)
    );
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
