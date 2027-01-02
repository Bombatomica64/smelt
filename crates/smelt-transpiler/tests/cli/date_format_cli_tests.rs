//! Date options that stand in a constant, in the module that uses them or in another.

use crate::common;

use std::fs;

use common::{BUILD, TempProject, TestResult, ensure, smelt_in};

/// The runtime's choice of a pattern for options that the program finds out.
const CHOICE: &str = "SmeltDateOptions";

/// The manifest and the generated source of `main`, beside a module `options`.
fn built(options: &str, main: &str) -> TestResult<String> {
    let project = TempProject::new()?;
    let root = project.path();
    fs::create_dir_all(root.join("src"))?;
    fs::write(root.join("src/options.ts"), options)?;
    fs::write(root.join("src/main.ts"), main)?;
    fs::write(
        root.join("Smelt.toml"),
        "[project]\nname = \"dates\"\nversion = \"0.1.0\"\n\n[sources]\nroots = [\"src\"]\nentries = [\"src/main.ts\"]\n\n[output]\ntarget = \"dist\"\nbuild = false\n",
    )?;
    smelt_in(root, BUILD)?;
    let mut text = fs::read_to_string(root.join("dist/Cargo.toml"))?;
    for entry in fs::read_dir(root.join("dist/src"))? {
        text += &fs::read_to_string(entry?.path())?;
    }
    Ok(text)
}

/// Whether that program chooses a pattern as it runs.
fn chooses(options: &str, main: &str) -> TestResult<bool> {
    Ok(built(options, main)?.contains(CHOICE))
}

/// Fails for each of `absent` that the program holds.
fn holds_none(program: &str, absent: &[&str]) -> TestResult {
    for name in absent {
        ensure(
            !program.contains(name),
            &format!("the program holds `{name}`"),
        )?;
    }
    Ok(())
}

/// A program without a locale holds nothing for them: no table, no engine, no crate.
#[test]
fn a_program_without_a_date_format_holds_nothing_of_the_locales() -> TestResult {
    let program = built(
        "",
        "const date = new Date(2026, 2, 9);\nconsole.log(date.toISOString(), date.toLocaleDateString(), date.toLocaleString(), (1234.5).toLocaleString('de-DE'));\n",
    )?;
    holds_none(
        &program,
        &[
            "SmeltDateFormat",
            "SmeltLocaleTable",
            "SMELT_LOCALE_TEXT",
            "SMELT_ZONE_TEXT",
            "SmeltZone",
            "smelt_shown_zone",
            "icu_calendar",
            "icu_locale",
            "jiff",
        ],
    )
}

/// A locale and options that stand in the program are settled by the compiler: the
/// program has the words of that locale that its pattern shows, and no code that
/// reads a locale's tag or chooses a pattern.
#[test]
fn a_written_format_brings_its_own_words_only() -> TestResult {
    let program = built(
        "",
        "console.log(new Date(0).toLocaleDateString('it-IT', { day: 'numeric', month: 'long' }));\n",
    )?;
    ensure(program.contains("gennaio"), "no Italian month")?;
    holds_none(
        &program,
        &[
            "January",     // another locale
            "gen|feb",     // the short months, which the pattern does not show
            "luned\u{ec}", // the weekdays
            CHOICE,
            "SmeltDatePatterns",
            "SmeltZone",
            "smelt_range_",
            "icu_calendar",
            "icu_locale",
            "jiff",
        ],
    )?;
    let table = program
        .split_once("SMELT_LOCALE_TEXT: &str =")
        .and_then(|(_, rest)| rest.split_once("\"#"))
        .map_or(usize::MAX, |(table, _)| table.len());
    ensure(table < 400, &format!("the table takes {table} bytes"))
}

/// A locale that the program finds out brings every locale, but still only the words
/// that its written options show.
#[test]
fn a_locale_in_a_variable_brings_the_words_its_options_show() -> TestResult {
    let program = built(
        "",
        "export const day = (locale: string): string => new Date(0).toLocaleDateString(locale, { day: 'numeric', month: 'long' });\nconsole.log(day(process.argv[2] ?? 'it'));\n",
    )?;
    for present in ["gennaio", "stycznia", "icu_locale", "icu_calendar"] {
        ensure(program.contains(present), &format!("no `{present}`"))?;
    }
    holds_none(&program, &["luned\u{ec}", CHOICE, "SmeltZone"])
}

/// Options written once are as good as those written in the call, and the compiler
/// settles their pattern, as long as no module can change the object.
#[test]
fn constant_date_options_are_settled_unless_something_changes_them() -> TestResult {
    let options =
        "export const DAY: Intl.DateTimeFormatOptions = { day: 'numeric', month: 'long' };\n";
    let read = "import { DAY } from './options';\nconst FULL = { ...DAY, year: 'numeric' } as const;\nconsole.log(new Date(0).toLocaleDateString('it-IT', DAY), new Date(0).toLocaleDateString('it-IT', { ...DAY, weekday: 'long' }), FULL.year);\n";
    ensure(!chooses(options, read)?, "a constant is not settled")?;

    let changed = "import { DAY } from './options';\nDAY.month = 'short';\nconsole.log(new Date(0).toLocaleDateString('it-IT', DAY));\n";
    ensure(
        chooses(options, changed)?,
        "a write in an importer is not seen",
    )?;

    let handed_on = "import { DAY } from './options';\nfunction change(o: Intl.DateTimeFormatOptions): void { o.month = 'short'; }\nchange(DAY);\nconsole.log(new Date(0).toLocaleDateString('it-IT', DAY));\n";
    ensure(
        chooses(options, handed_on)?,
        "a callee that gets the object is not seen",
    )
}
