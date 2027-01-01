//! How many bodies a generic declaration is emitted as, while the program that
//! calls it grows: as many as it has types, whatever the number of calls.
//!
//! A count of bodies says the same on a busy machine, where a time does not.
//! A new way to make instances of a body adds a case to [`CASES`].

use std::{fmt::Write as _, fs};

use crate::common::{TempProject, TestResult, ensure, ensure_eq, smelt_in};

/// A declaration, and what each call site of the program does with it.
struct Case {
    /// The emitted function that is counted, with its instances (`name_at_2`).
    name: &'static str,
    /// The declaration.
    declaration: &'static str,
    /// The expression of a call site, a number made from `it`, whose type is
    /// written `Kind`.
    call: &'static str,
    /// Whether each type has a body of its own. Otherwise one Rust generic
    /// serves them all.
    per_type: bool,
}

/// The ways a generic body is emitted.
const CASES: [Case; 3] = [
    Case {
        name: "kept",
        declaration: "function kept<T>(item: T): T { return item; }",
        call: "kept(it).tag.length",
        per_type: false,
    },
    Case {
        name: "limited",
        declaration: "type Step<V> = { ends: boolean; next: V[] };
function limited<V>(count: number): (value: V) => Step<V> {
  let left = count;
  return (value) => { left -= 1; return { ends: left <= 0, next: [value] }; };
}",
        call: "limited<Kind>(1)(it).next.length",
        per_type: false,
    },
    Case {
        name: "repeated",
        declaration: "const isCallable = (value: any): value is Function => !!(value && value.constructor && value.call && value.apply);
function repeated<T>(count: number, item: T | ((at: number) => T)): T[] {
  const make = isCallable(item) ? item : () => item;
  const made: T[] = [];
  for (let at = 0; at < count; at++) made.push(make(at));
  return made;
}",
        call: "repeated(2, it).length",
        per_type: true,
    },
];

/// The program with `sites` functions that each call every case, with `kinds`
/// types in turn.
fn program(kinds: usize, sites: usize) -> Result<String, std::fmt::Error> {
    let mut text = String::new();
    for case in &CASES {
        writeln!(text, "{}", case.declaration)?;
    }
    for kind in 0..kinds {
        writeln!(
            text,
            "interface Kind{kind} {{ id{kind}: number; tag: string }}"
        )?;
    }
    writeln!(text, "let sum = 0;")?;
    for (site, kind) in (0..sites).zip((0..kinds).cycle()) {
        let calls = CASES
            .map(|case| case.call.replace("Kind", &format!("Kind{kind}")))
            .join(" + ");
        writeln!(
            text,
            "function use{site}(): void {{ const it: Kind{kind} = {{ id{kind}: {site}, tag: \"t\" }}; sum += {calls}; }}\nuse{site}();"
        )?;
    }
    writeln!(text, "console.log(sum);")?;
    Ok(text)
}

/// The bodies of each case, in the order of [`CASES`], in the Rust that
/// [`program`] is emitted as.
fn bodies(kinds: usize, sites: usize) -> TestResult<[usize; CASES.len()]> {
    let temp = TempProject::new()?;
    let root = temp.path();
    fs::create_dir_all(root.join("src"))?;
    fs::write(root.join("src/main.ts"), program(kinds, sites)?)?;
    fs::write(
        root.join("Smelt.toml"),
        "[project]\nname = \"growth\"\nversion = \"0.1.0\"\n\n[sources]\nentries = [\"src/main.ts\"]\nroots = [\"src\"]\n\n\
         [output]\ntarget = \"dist\"\ncrate-name = \"growth\"\nkind = \"program\"\nbuild = false\n",
    )?;
    smelt_in(root, &["build"])?;
    let emitted = fs::read_to_string(root.join("dist/src/source_main.rs"))?;
    let declared: Vec<&str> = emitted
        .lines()
        .filter_map(|line| line.trim().split_once("fn ")?.1.split(['<', '(']).next())
        .collect();
    Ok(CASES.map(|case| {
        declared
            .iter()
            .filter_map(|name| name.strip_prefix(case.name))
            .filter(|rest| rest.is_empty() || rest.starts_with('_'))
            .count()
    }))
}

/// More calls make no more bodies.
#[test]
fn bodies_do_not_grow_with_the_calls() -> TestResult {
    let few = bodies(1, 10)?;
    for sites in [100, 400] {
        ensure_eq(
            &bodies(1, sites)?,
            &few,
            format!("one type: {sites} calls make other bodies than 10"),
        )?;
    }
    Ok(())
}

/// Each type makes one body, and none where Rust's generic serves them all.
#[test]
fn bodies_follow_the_types() -> TestResult {
    for kinds in [1, 10, 40] {
        for (case, count) in CASES.iter().zip(bodies(kinds, 40)?) {
            // The generic declaration may stay beside its instances.
            let expected = if case.per_type {
                kinds..=kinds.saturating_add(1)
            } else {
                1..=1
            };
            ensure(
                expected.contains(&count),
                format!(
                    "`{}` has {count} bodies for {kinds} types, {expected:?} expected",
                    case.name
                ),
            )?;
        }
    }
    Ok(())
}
