//! What the code of a package shows of the types it declares.

use smelt_ts_types::{Analysis, CheckProgram, SourceInput, Spellings, analyze_published};

/// Texts of a source: where a slot holds something else, and where a result is unproved.
type Unkept<'s> = (Vec<&'s str>, Vec<&'s str>);

/// A source, and its [`Unkept`] texts.
type Case<'s> = (&'s str, &'s [&'s str], &'s [&'s str]);

/// The texts at which `source`, code of a package, does not keep a declared type: those
/// that hold something else, and when there is none, the results it does not prove.
fn unkept(source: &str) -> Result<Unkept<'_>, String> {
    let input = SourceInput::new("src/index.ts", source).published(true);
    let program = CheckProgram::of_sources(vec![input]);
    let analysis =
        analyze_published(program, Spellings::Omitted).map_err(|error| error.to_string())?;
    let text = |start: u32, end: u32| {
        let range = usize::try_from(start).ok()?..usize::try_from(end).ok()?;
        source.get(range)
    };
    let (mut contradicted, mut unproved): (Vec<_>, Vec<_>) = match &analysis {
        Analysis::Contradicted(places) => (
            (places
                .iter()
                .filter_map(|place| text(place.start, place.end)))
            .collect(),
            Vec::new(),
        ),
        Analysis::Facts(facts) => (
            Vec::new(),
            (facts.unproved_results().iter())
                .filter_map(|(_, (start, end))| text(*start, *end))
                .collect(),
        ),
    };
    contradicted.sort_unstable();
    unproved.sort_unstable();
    Ok((contradicted, unproved))
}

/// Requires the slots and results of each source that do not keep their type.
fn ensure_unkept(cases: &[Case<'_>]) -> Result<(), String> {
    for (source, contradicted, unproved) in cases {
        let found = unkept(source)?;
        if found.0 != *contradicted || found.1 != *unproved {
            return Err(format!("`{source}` does not keep {found:?}"));
        }
    }
    Ok(())
}

/// A slot holds something else than it declares when it is given a value that no
/// assertion would call one of its type.
#[test]
fn a_slot_given_another_value_is_contradicted() -> Result<(), String> {
    ensure_unkept(&[
        (
            "class A { b: number; constructor() { this.b = 'x'; } }",
            &["number"],
            &[],
        ),
        (
            "class A { b: 1 | 2; constructor(n: number) { this.b = n; } }",
            &[],
            &[],
        ),
        (
            "class A { b: number; constructor(n: any) { this.b = n; } }",
            &[],
            &[],
        ),
        (
            "interface P { q: string } const p: P = { q: '' }; p.q = 1;",
            &["string"],
            &[],
        ),
        (
            "interface P { q: number } const s = { q: 'x' }; export function f(): P { return s; }",
            &["number"],
            &[],
        ),
    ])
}

/// A primitive or a list that the body does not show is unproved; an object is not
/// asked, since it is the same object on both sides.
#[test]
fn a_result_the_body_does_not_show_is_unproved() -> Result<(), String> {
    ensure_unkept(&[
        (
            "export function f(a: number): number { return a + 1; }",
            &[],
            &[],
        ),
        (
            "export function f(a: any): number { return a.b; }",
            &[],
            &["number"],
        ),
        ("export const f = (a: any): string => a;", &[], &["string"]),
        (
            "export function f(a: boolean): number { return a ? '1' : 1; }",
            &[],
            &["number"],
        ),
        (
            "export function f(a: any): number[] { return a.b; }",
            &[],
            &["a.b"],
        ),
        (
            "export function f(a: number): number[] { return [a]; }",
            &[],
            &[],
        ),
        (
            "export async function f(a: any): Promise<number> { return a; }",
            &[],
            &["Promise<number>"],
        ),
        (
            "interface P { q: number } export function f(a: any): P { return a; }",
            &[],
            &[],
        ),
        ("export function f<T>(a: any): T { return a; }", &[], &[]),
    ])
}
