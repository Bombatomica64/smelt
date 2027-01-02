//! What a declaration states about the texts of its value
//! ([`smelt_hir::literal_texts`]).

use smelt_hir::literal_texts::LiteralTextNote;

use super::*;

/// The unions `source` declares, each as the text of its declaration and what it
/// states: the texts, with the alias that names them, and what is inside by position.
fn stated(source: &str) -> Result<Vec<String>, String> {
    let mut ctx = HirCtx::new();
    lower_checked_ok(source, &mut ctx)?;
    let mut found = Vec::new();
    for LiteralTextNote { span, texts, .. } in &ctx.krate.literal_texts {
        let start = usize::try_from(span.start).map_err(|error| error.to_string())?;
        let end = usize::try_from(span.end).map_err(|error| error.to_string())?;
        let declares = source.get(start..end).ok_or("a span outside the module")?;
        found.push(format!("{declares} = {texts}"));
    }
    found.sort();
    Ok(found)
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

/// A shared list is stored where it is written, so that place states the same.
#[test]
fn a_constant_list_states_its_items() -> Result<(), String> {
    check(
        "type Mode = 'slow' | 'fast';
const verbs = ['get', 'post', 'get'] as const;
const modes: readonly Mode[] = ['fast'];
const mixed = ['get', 1] as const;
const plain = ['get', 'post'];
",
        &[
            "['fast'] = 0: Mode(fast|slow)",
            "['get', 'post', 'get'] as const = 0: (get|post)",
            "modes = 0: Mode(fast|slow)",
            "verbs = 0: (get|post)",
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

#[test]
fn a_function_type_states_what_it_takes_and_gives() -> Result<(), String> {
    check(
        "type Mode = 'slow' | 'fast';
interface Box<T> { value: T }
interface Shop { pick(name: string, mode?: Mode): Mode; fix: (mode: Mode) => void }
let next: (mode: Mode, by: number) => Mode[] = () => [];
let boxed: Box<Mode> = { value: 'fast' };
let named: { [name: string]: Mode } = {};
",
        &[
            "boxed = 0: Mode(fast|slow)",
            "fix: (mode: Mode) => void = 0: Mode(fast|slow)",
            "mode = Mode(fast|slow)",
            "mode = Mode(fast|slow)",
            "mode = Mode(fast|slow)",
            "named = 1: Mode(fast|slow)",
            "next = 0: Mode(fast|slow), 2: 0: Mode(fast|slow)",
            "pick(name: string, mode?: Mode): Mode; = 1: Mode(fast|slow), 2: Mode(fast|slow)",
        ],
    )
}
