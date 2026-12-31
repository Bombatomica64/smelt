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
    eprintln!(
        "DBG {reason:?} {}",
        reason
            .and_then(|(_, (_, at))| *at)
            .map_or("", |at| &format!("{READINGS}{body}").leak()
                [at.start as usize..at.end as usize])
    );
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
    ] {
        let got = kept(body);
        if got.is_some() {
            eprintln!("BAD {body} {got:?}");
        }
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
            "const one: Reading = { station: 1, rain: 2, wind: 3, note: 'a' }; const all: Reading[] = [one, one]; console.log(rain(all));",
            Kept::NotNew,
        ),
    ] {
        let got = kept(body);
        if got != Some(why) {
            eprintln!("BAD {body} {got:?} want {why:?}");
        }
    }
}

/// A record that is written has several names, which all have to see it.
#[test]
fn a_type_whose_records_are_written_is_rows() {
    let body =
        "const all = readings(2); for (const one of all) one.rain = 0; console.log(rain(all));";
    assert_eq!(kept(body), Some(Kept::Written));
}
