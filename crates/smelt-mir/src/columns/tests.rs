//! Which record types can have their lists stored as one array per field.

use std::collections::HashSet;

use smelt_frontend_ts::{FrontendOptions, HirCtx, to_hir_with_options};
use smelt_hir::FileId;
use smelt_ts_types::{SourceInput, analyze};

use super::{Columns, Kept};
use crate::testing::fail;
use crate::{Mir, lower_hir, opt};

/// What every program starts with: a record, a list of new ones, and two loops that read
/// one field of four.
const READINGS: &str = "
interface Reading { station: number; rain: number; wind: number; note: string }
function readings(count: number): Reading[] {
  const out: Reading[] = [];
  for (let i = 0; i < count; i++) out.push({ station: i, rain: i * 2, wind: i % 7, note: 'n' });
  return out;
}
function rain(all: Reading[]): number { let sum = 0; for (const one of all) sum += one.rain; return sum; }
function windy(all: Reading[]): number { let n = 0; for (let i = 0; i < all.length; i++) if (all[i].wind > 3) n++; return n; }
";

/// `body` after [`READINGS`], lowered with the checker's facts and optimized.
fn program(body: &str) -> Mir {
    const PATH: &str = "src/main.ts";
    let source = format!("{READINGS}{body}");
    let facts = analyze(vec![SourceInput::new(PATH, source.as_str())])
        .unwrap_or_else(|error| fail(error.to_string()));
    let mut ctx = HirCtx::new();
    let options = FrontendOptions {
        ts_facts: Some(&facts),
        ..FrontendOptions::default()
    };
    let lowered = to_hir_with_options(&source, FileId(0), PATH, &mut ctx, options);
    assert!(lowered.is_ok(), "HIR: {lowered:?}");
    let mut mir = lower_hir(&ctx.krate).unwrap_or_else(|errors| fail(format!("MIR: {errors:?}")));
    opt::optimize(&mut mir);
    mir
}

/// What keeps `Reading` as rows in [`READINGS`] with `body`, or nothing.
fn kept(body: &str) -> Option<Kept> {
    let mir = program(body);
    let answer = Columns::of(&mir, &HashSet::new());
    let named = |record: &smelt_hir::Symbol| mir.symbols.get(*record) == Some("Reading");
    let reason = answer.kept.iter().find(|(record, _)| named(record));
    let is_stored = answer.stored.iter().any(named);
    assert_ne!(reason.is_some(), is_stored, "one answer: {answer:?}");
    reason.map(|(_, (why, _))| *why)
}

/// Loops, callbacks that keep nothing, and calls that hand the list on.
#[test]
fn a_type_whose_elements_are_only_read_by_field_is_columns() {
    for body in [
        "console.log(rain(readings(9)), windy(readings(9)));",
        "const all = readings(9); console.log(all.some((one) => one.rain > 3), all.length);",
        "console.log(readings(9).reduce((sum, one) => sum + one.wind, 0));",
        "console.log(readings(9).map((one) => one.note).join());",
        "console.log(rain([1, 2].map((at): Reading => ({ station: at, rain: at, wind: at, note: 'm' }))));",
        "const all = readings(9); for (const { wind, note } of all) console.log(wind, note);",
        "const all: Reading[] = [{ station: 1, rain: 2, wind: 3, note: 'a' }]; console.log(rain(all));",
        "const all = readings(9); try { console.log(all[100].note); } catch { console.log('none'); }",
        "console.log([rain, windy].map((measure) => measure(readings(4))));",
        "const by: Record<string, Reading[]> = {}; (by['a'] ??= []).push({ station: 1, rain: 2, wind: 3, note: 'a' }); console.log(rain(by['a']));",
        "const all = readings(2); const some = all.length > 3 ? all : undefined; console.log(rain(some ?? []));",
        "const by = new Map([['a', readings(2)]]); for (const [name, all] of by) console.log(name, rain(all));",
    ] {
        assert_eq!(kept(body), None, "{body}");
    }
}

/// Each way an element is used whole, or a list needs its records whole.
#[test]
fn a_type_whose_elements_are_used_whole_is_rows() {
    for (body, why) in [
        (
            "function first(all: Reading[]): Reading { return all[0]; } console.log(first(readings(2)).rain);",
            Kept::Held,
        ),
        (
            "function show(one: Reading): void { console.log(one.rain); } show(readings(2)[0]);",
            Kept::UsedWhole,
        ),
        ("console.log(readings(2));", Kept::Operation),
        ("console.log(JSON.stringify(readings(2)));", Kept::Operation),
        (
            "console.log(rain(readings(9).filter((one) => one.wind > 2)));",
            Kept::Operation,
        ),
        (
            "const by = new Map<number, Reading>(); for (const one of readings(3)) by.set(one.station, one); console.log(by.size);",
            Kept::Held,
        ),
        (
            "const all = readings(2); all[0] = { station: 1, rain: 2, wind: 3, note: 'a' }; console.log(rain(all));",
            Kept::Operation,
        ),
        (
            "const all = readings(2); const other: unknown = all; console.log(other === all);",
            Kept::Operation,
        ),
        (
            "const all = readings(2); const again: Reading[] = []; for (const one of all) again.push(one); console.log(rain(again));",
            Kept::NotNew,
        ),
        (
            "const all = readings(2); const seen = new Set<Reading[]>(); seen.add(all); console.log(seen.has(all), rain(all));",
            Kept::Held,
        ),
        (
            "function count<T>(all: T[]): number { return all.length; } console.log(count(readings(2)));",
            Kept::Operation,
        ),
        (
            "const some: Reading[] | undefined = readings(1).length > 3 ? readings(2) : undefined; console.log(some?.length, some === undefined ? 0 : rain(some));",
            Kept::Operation,
        ),
        (
            "function pick(at: number): Reading[] | string { return at > 1 ? readings(2) : 'a'; } console.log(pick(1).length);",
            Kept::Held,
        ),
        (
            "class Day { readonly all = readings(2); } console.log(new Day());",
            Kept::Operation,
        ),
        (
            "function twice(): Reading[] { const one: Reading = { station: 1, rain: 2, wind: 3, note: 'a' }; return [one, one]; } console.log(rain(twice()));",
            Kept::NotNew,
        ),
    ] {
        assert_eq!(kept(body), Some(why), "{body}");
    }
}

/// A record that is written has several names, which all have to see it.
#[test]
fn a_type_whose_records_are_written_is_rows() {
    let body =
        "const all = readings(2); for (const one of all) one.rain = 0; console.log(rain(all));";
    assert_eq!(kept(body), Some(Kept::Written));
}

/// A list of the objects of a class: the constructor makes a new one, and the methods of
/// the class use their own object as they like.
#[test]
fn a_class_is_a_record_unless_a_method_is_called_on_an_element() {
    const HIT: &str = "
class Hit {
  constructor(readonly at: number, readonly path: string, readonly size: number, readonly agent: string) {}
  line(): string { return this.at + this.path; }
}
const hits: Hit[] = [];
for (let i = 0; i < 4; i++) hits.push(new Hit(i, 'a', i, 'b'));
let sum = 0; for (const hit of hits) sum += hit.size;
let last = 0; for (const hit of hits) last = hit.at;
console.log(sum, last);
";
    for (body, why) in [
        ("console.log(new Hit(1, 'a', 2, 'b').line());", None),
        (
            "for (const hit of hits) console.log(hit.line());",
            Some(Kept::UsedWhole),
        ),
        (
            "class Wide extends Hit {} console.log(new Wide(1, 'a', 2, 'b').at);",
            None,
        ),
    ] {
        let mir = program(&format!("{HIT}{body}"));
        let answer = Columns::of(&mir, &HashSet::new());
        let mut names = mir.classes.iter().map(|own| own.name);
        let Some(hit) = names.find(|name| mir.symbols.get(*name) == Some("Hit")) else {
            fail("no class".to_owned());
        };
        let is_derived = body.contains("extends");
        assert_eq!(answer.kept.get(&hit).map(|(kept, _)| *kept), why, "{body}");
        let is_stored = answer.stored.contains(&hit);
        assert_eq!(is_stored, why.is_none() && !is_derived, "{body}");
    }
}

/// `@columns` replaces the count of loops and nothing else; `@rows` is the last word.
#[test]
fn a_mark_decides_where_the_rule_leaves_a_choice() {
    use smelt_hir::list_layout::ListLayout;

    const STEPS: &str = "
interface Step { at: number; cost: number; label: string; next: number }
const steps: Step[] = []; steps.push({ at: 1, cost: 2, label: 'a', next: 2 });
let cost = 0; for (const one of steps) cost += one.cost; console.log(cost);
";
    let more =
        "for (const one of steps) cost += one.next; for (const one of steps) cost += one.at;";
    let whole = "function show(one: Step): void { console.log(one.at); } show(steps[0]);";
    for (body, mark, why) in [
        ("", None, Some(Kept::FewLoops)),
        ("", Some(ListLayout::Columns), None),
        (more, None, None),
        (more, Some(ListLayout::Rows), Some(Kept::Marked)),
        (whole, Some(ListLayout::Columns), Some(Kept::UsedWhole)),
    ] {
        let mut mir = program(&format!("{STEPS}{body}"));
        let step = mir
            .interfaces
            .iter()
            .find(|own| mir.symbols.get(own.name) == Some("Step"));
        let Some((step, span)) = step.map(|own| (own.name, own.fields[0].span)) else {
            fail("no interface".to_owned());
        };
        mir.list_layouts
            .extend(mark.map(|mark| (step, (mark, span))));
        let answer = Columns::of(&mir, &HashSet::new());
        assert_eq!(
            answer.kept.get(&step).map(|(kept, _)| *kept),
            why,
            "{mark:?} {body}"
        );
        assert_eq!(
            answer.stored.contains(&step),
            why.is_none(),
            "{mark:?} {body}"
        );
    }
}
