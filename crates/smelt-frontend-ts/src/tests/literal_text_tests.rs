//! What a declaration states about the texts of its value
//! ([`smelt_hir::literal_texts`]).

use smelt_hir::literal_texts::LiteralTexts;

use super::*;

/// The unions `source` declares, each as the text of its declaration and what it
/// states: the texts, with the alias that names them, and what is inside by position.
fn stated(source: &str) -> Result<Vec<String>, String> {
    let mut ctx = HirCtx::new();
    lower_checked_ok(source, &mut ctx)?;
    let mut found = Vec::new();
    for (span, texts) in &ctx.krate.literal_texts {
        let start = usize::try_from(span.start).map_err(|error| error.to_string())?;
        let end = usize::try_from(span.end).map_err(|error| error.to_string())?;
        let declares = source.get(start..end).ok_or("a span outside the module")?;
        found.push(format!("{declares} = {}", spelled(texts)));
    }
    found.sort();
    Ok(found)
}

/// `texts` in one line.
fn spelled(texts: &LiteralTexts) -> String {
    let own = texts.own.iter().map(|union| {
        let name = union.name.as_deref().unwrap_or_default();
        format!("{name}({})", union.texts().join("|"))
    });
    let inside = texts.inside.iter();
    let inside = inside.map(|(position, part)| format!("{position}: {}", spelled(part)));
    own.chain(inside).collect::<Vec<_>>().join(", ")
}

/// Asserts what `source` states, in the order of the text.
fn check(source: &str, expected: &[&str]) -> Result<(), String> {
    let found = stated(source)?;
    ensure!(found == expected, "stated {found:#?}, not {expected:#?}");
    Ok(())
}

#[test]
fn an_annotation_states_the_union_it_evaluates_to() -> Result<(), String> {
    check(
        "type Mode = 'slow' | 'fast';
interface Sizes { b: number; a: number }
let mode: Mode = 'fast';
let plain: 'x' | 'w' = 'x';
let one: 'only' = 'only';
let keys: keyof Sizes = 'a';
let absent: Mode | null | undefined = null;
let text: string = 'fast';
let mixed: Mode | number = 1;
const unit = 'day';
",
        &[
            "absent = (fast|slow)",
            "keys = (a|b)",
            "mode = Mode(fast|slow)",
            "one = (only)",
            "plain = (w|x)",
        ],
    )
}

#[test]
fn a_union_in_a_container_is_stated_by_its_position() -> Result<(), String> {
    check(
        "type Mode = 'slow' | 'fast';
let list: Mode[] = [];
let map: Map<string, Mode[]> = new Map();
let pair: [number, Mode] = [1, 'fast'];
let later: Promise<Mode> | null = null;
",
        &[
            "later = 0: Mode(fast|slow)",
            "list = 0: Mode(fast|slow)",
            "map = 1: 0: Mode(fast|slow)",
            "pair = 1: Mode(fast|slow)",
        ],
    )
}

#[test]
fn a_type_inside_itself_is_looked_into_once() -> Result<(), String> {
    check(
        "type Tree = [kind: 'leaf' | 'node', children: Tree[]];
let tree: Tree = ['leaf', []];
",
        &["tree = 0: (leaf|node)"],
    )
}
