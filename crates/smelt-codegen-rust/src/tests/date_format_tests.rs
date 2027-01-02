//! What a program holds of the locale engine and its tables: only what it uses.

use super::*;
use crate::runtime_demand::{self, RuntimeDemand};

/// The generated source of a program, and the names of the crates it depends on.
fn program(ts: &str) -> (String, Vec<&'static str>) {
    let mut ctx = HirCtx::new();
    assert!(to_hir(ts, FileId(0), &mut ctx).is_ok(), "HIR");
    let mut mir = smelt_mir::lower_hir(&ctx.krate).expect("MIR lowering");
    smelt_mir::opt::optimize(&mut mir);
    let demand = RuntimeDemand::of(
        &mir,
        &classify::reference_classes(&mir, &structural_views::StructuralViews::plan(&mir)),
    );
    let crates = runtime_demand::backend_dependencies(&demand)
        .into_iter()
        .flat_map(|dependency| dependency.crates())
        .map(|required| required.name)
        .collect();
    (source_for(ts), crates)
}

/// The crates that only the locale engine and its time zones need.
const LOCALE_CRATES: [&str; 3] = ["icu_calendar", "icu_locale", "jiff"];

/// A program without a locale holds nothing for them: no table, no engine, no crate.
#[test]
fn a_program_without_a_date_format_holds_nothing_of_the_locales() {
    let (source, crates) = program(
        r#"
const date = new Date(2026, 2, 9);
console.log(date.toISOString(), date.toLocaleDateString(), date.toLocaleString(), (1234.5).toLocaleString("de-DE"));
"#,
    );
    for absent in [
        "SmeltDateFormat",
        "SmeltLocaleTable",
        "SMELT_LOCALE_TEXT",
        "SMELT_ZONE_TEXT",
        "SmeltZone",
        "smelt_shown_zone",
    ] {
        assert!(!source.contains(absent), "the program holds `{absent}`");
    }
    for absent in LOCALE_CRATES {
        assert!(!crates.contains(&absent), "the program needs `{absent}`");
    }
}

/// A locale and options that stand in the program are settled by the compiler: the
/// program has the words of that locale that its pattern shows, and no code that
/// reads a locale's tag or chooses a pattern.
#[test]
fn a_written_format_brings_its_own_words_only() {
    let (source, crates) = program(
        r#"
console.log(new Date(0).toLocaleDateString("it-IT", { day: "numeric", month: "long" }));
"#,
    );
    assert!(source.contains("gennaio"), "no Italian month");
    for absent in [
        "January",       // another locale
        "gen|feb",       // the short months, which the pattern does not show
        "luned\u{ec}",   // the weekdays
        "SmeltDateOptions",
        "SmeltDatePatterns",
        "SmeltZone",
        "smelt_range_",
    ] {
        assert!(!source.contains(absent), "the program holds `{absent}`");
    }
    for absent in LOCALE_CRATES {
        assert!(!crates.contains(&absent), "the program needs `{absent}`");
    }
    let table = source
        .split_once("SMELT_LOCALE_TEXT: &str = ")
        .and_then(|(_, rest)| rest.split_once("\"#;"))
        .map_or(usize::MAX, |(table, _)| table.len());
    assert!(table < 400, "the table takes {table} bytes");
}

/// A locale that the program finds out brings every locale, but still only the words
/// that its written options show.
#[test]
fn a_locale_in_a_variable_brings_the_words_its_options_show() {
    let (source, crates) = program(
        r#"
export const day = (locale: string): string =>
  new Date(0).toLocaleDateString(locale, { day: "numeric", month: "long" });
"#,
    );
    assert!(source.contains("gennaio"), "no Italian month");
    assert!(source.contains("stycznia"), "no Polish month");
    for absent in ["luned\u{ec}", "SmeltDateOptions", "SmeltZone"] {
        assert!(!source.contains(absent), "the program holds `{absent}`");
    }
    assert!(crates.contains(&"icu_locale") && crates.contains(&"icu_calendar"));
}
