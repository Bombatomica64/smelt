//! Which loops marked `@parallel` can run on several cores.

use std::collections::BTreeSet;

use smelt_frontend_ts::{FrontendOptions, HirCtx, to_hir_with_options};
use smelt_hir::{FileId, Type};
use smelt_ts_types::{SourceInput, analyze};

use super::{Better, Fold, SplitLoop, SplitLoops};
use crate::testing::fail;
use crate::{Mir, ReadOnlyArguments, lower_hir, opt};

/// What the programs below use.
const SHARED: &str = "
interface P { a: number; b: number }
interface Named { a: number; name: string }
class Cart { total = 0; items: number[] = []; get half(): number { return this.total / 2; } }
let scale = 2;
let calls = 0;
const config = { limit: 3, name: 'c' };
const table: number[] = [1, 2];
table.push(3);
function score(x: number, limit: number): number { return x * 0.5 > limit ? x : limit; }
function slow(x: number): number { let y = x; for (let k = 0; k < 20; k++) y = y * 0.5 + k; return y; }
function walk(x: number): number { return x < 1 ? 0 : walk(x - 1) + 1; }
function count(x: number): number { calls++; return x; }
function sumOf(xs: number[], i: number): number { return xs[i] + 1; }
function near(xs: number[], i: number): number { return i < 1 ? xs[i] : sumOf(xs, i - 1); }
function total(xs: number[], to: number): number { let s = 0; for (let k = 0; k < to; k++) s += xs[k]; return s; }
function place(xs: number[], x: number): number { return xs.indexOf(x); }
function pair(xs: number[], ys: number[], i: number): number { return xs[i] + ys[i]; }
function put(xs: number[], i: number): number { xs[i] = 1; return i; }
function checked(x: number): number { if (x < 0) throw new Error('below'); return x; }
scale = 3;
config.limit = 4;
";

/// `body` after [`SHARED`], lowered with the checker's facts and optimized.
fn program(body: &str) -> Mir {
    const PATH: &str = "src/main.ts";
    let source = format!("{SHARED}{body}");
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

/// The answer for `body`, where the records named in `handles` are shared.
fn answer(body: &str, handles: &[&str]) -> SplitLoops {
    let mir = program(body);
    let is_direct = |record| {
        let name = mir.symbols.get(record).unwrap_or_default();
        !handles.contains(&name) && name != "Cart"
    };
    SplitLoops::of(&mir, &is_direct, &ReadOnlyArguments::compute(&mir))
}

/// The one loop of `body`, which is split.
fn split(body: &str) -> SplitLoop {
    let found = answer(body, &[]);
    assert_eq!(found.refused, Vec::new(), "{body}");
    let [one] = <[SplitLoop; 1]>::try_from(found.split)
        .unwrap_or_else(|all| fail(format!("one loop: {all:?}\n{body}")));
    one
}

/// Why the one loop of `body` stays on one core.
fn reason_with(body: &str, handles: &[&str]) -> String {
    let found = answer(body, handles);
    assert_eq!(found.split, Vec::new(), "{body}");
    let [refused] = found.refused.as_slice() else {
        fail(format!("one reason: {found:?}\n{body}"));
    };
    let Some(stays) = &refused.stays else {
        return "no loop".to_owned();
    };
    let text = stays.why.text();
    match &stays.callee {
        Some(name) => format!("{name}: {text}"),
        None => text,
    }
}

/// [`reason_with`], with every record stored directly.
fn reason(body: &str) -> String {
    reason_with(body, &[])
}

/// A function `f` with the parameters `params`, whose body is `before`, the marked `turns`
/// and `after`.
fn function(params: &str, before: &str, turns: &str, after: &str) -> String {
    format!("export function f({params}) {{ {before}\n// @parallel\n{turns}\n{after} }}")
}

#[test]
fn a_count_a_best_value_and_a_flag_are_folds() {
    for (before, turn, is_it) in [
        ("let n = 0;", "if (x > 1) n++;", "sum"),
        ("let n = 0;", "if (x > 1) n += 3;", "sum"),
        ("let n = 0;", "n += Math.floor(x);", "sum"),
        ("let n = 0;", "n = Math.max(n, x);", "max"),
        ("let n = -1;", "if (x > n) n = x;", "first largest"),
        ("let n = -1;", "if (n >= x) n = x;", "last smallest"),
        ("let n = false;", "if (x > 1) n = true;", "flag"),
    ] {
        let body = function(
            "xs: number[]",
            before,
            &format!("for (const x of xs) {{ {turn} }}"),
            "return n;",
        );
        let found = split(&body);
        let kind = match found.folds.as_slice() {
            [Fold::Sum(_)] => "sum",
            [Fold::Flag(..)] => "flag",
            [Fold::Best(_, Better::Max)] => "max",
            [Fold::Best(_, Better::FirstLargest)] => "first largest",
            [Fold::Best(_, Better::LastSmallest)] => "last smallest",
            other => fail(format!("{other:?}: {turn}")),
        };
        assert_eq!(kind, is_it, "{turn}");
        assert!(!found.can_stop, "{turn}");
    }
}

#[test]
fn lists_that_are_filled_are_folds() {
    let pushed = function(
        "xs: number[]",
        "const out: number[] = [];",
        "for (const x of xs) if (x > 1) out.push(x * 2);",
        "return out;",
    );
    assert!(matches!(split(&pushed).folds.as_slice(), [Fold::Push(_)]));
    let stored = function(
        "ids: Uint8Array, n: number",
        "const wide = new Uint16Array(n);",
        "for (let i = 0; i < n; i++) wide[i] = ids[i] * 2 + 1;",
        "return wide;",
    );
    assert!(matches!(split(&stored).folds.as_slice(), [Fold::Store(_)]));
}

#[test]
fn methods_of_a_list_are_split() {
    for (turns, stops) in [
        ("return xs.map((x, i) => score(x, i));", false),
        ("return xs.filter((x) => x % 2 === 0);", false),
        ("return xs.some((x) => x > limit);", true),
        ("return xs.findIndex((x) => score(x, limit) > 3);", true),
        ("return xs.reduce((a, x) => Math.max(a, x), 0);", false),
        ("return xs.map((x, i) => x * ys[i]);", false),
    ] {
        let body = function("xs: number[], ys: number[], limit: number", "", turns, "");
        assert_eq!(split(&body).can_stop, stops, "{turns}");
    }
}

#[test]
fn a_loop_that_can_leave_early_says_so() {
    for turns in [
        "for (let i = 0; i < xs.length; i++) if (xs[i] > 3) return i;",
        "for (const x of xs) { if (x > 3) break; n++; }",
        "for (const x of xs) n += checked(x) > 2 ? 1 : 0;",
        "for (const x of xs) { if (x < 0) throw new Error(`bad ${x}`); n++; }",
    ] {
        let body = function("xs: number[]", "let n = 0;", turns, "return n;");
        assert!(split(&body).can_stop, "{turns}");
    }
}

#[test]
fn the_variables_of_the_module_that_a_turn_reads_are_known() {
    let body = function(
        "xs: number[]",
        "let n = 0;",
        "for (const x of xs) if (x > scale) n++;",
        "return n;",
    );
    assert_eq!(split(&body).globals.len(), 1);
}

#[test]
fn the_fields_of_an_object_are_read_once() {
    let body = "class Grid { size = 4; ids = new Uint8Array(4);
        wide(): Uint32Array { const out = new Uint32Array(this.size);
        // @parallel
        for (let i = 0; i < this.size; i++) out[i] = this.ids[i] | 256;
        return out; } }
        console.log(new Grid().wide().length);";
    assert!(matches!(split(body).folds.as_slice(), [Fold::Store(_)]));
}

/// Every text of the table in `docs/design/multi-core.md` that TypeScript can give.
#[test]
fn a_loop_that_stays_on_one_core_says_why() {
    let n = "let n = 0;";
    for (params, before, turns, why) in [
        (
            "xs: number[]",
            n,
            "while (n < xs[0]) { n = n * 2 + 1; }",
            "it does not count to an end, and walks no list",
        ),
        (
            "m: Map<string, number>",
            n,
            "for (const [, v] of m) if (v > 1) n++;",
            "it walks something other than a list",
        ),
        (
            "xs: number[]",
            n,
            "for (let i = 0; i < xs.length; i++) { n++; if (xs[i] > 2) xs.push(1); }",
            "a turn changes `xs`, which says how long the loop goes on",
        ),
        (
            "xs: number[]",
            "",
            "xs.sort((a, b) => a - b);",
            "a sort gains nothing on several cores",
        ),
        (
            "xs: number[], name: string",
            n,
            "for (const x of xs) if (x > name.length) n++;",
            "`name` is text, which cannot be used on several threads",
        ),
        (
            "names: string[]",
            n,
            "for (const s of names) if (s.length > 2) n++;",
            "`names` holds text, which cannot be used on several threads",
        ),
        (
            "grid: number[][]",
            n,
            "for (const row of grid) n += row.length;",
            "`grid` holds objects, which cannot be used on several threads",
        ),
        (
            "xs: unknown[]",
            n,
            "for (const x of xs) if (x === 1) n++;",
            "`xs` holds values without a type",
        ),
        (
            "xs: number[], cart: Cart",
            n,
            "for (const x of xs) if (x > cart.half) n++;",
            "`half` is a getter, which runs code",
        ),
        (
            "xs: number[], cart: Cart",
            "",
            "for (const x of xs) cart.total = x;",
            "a turn writes `cart`, which others can see",
        ),
        (
            "xs: number[]",
            "",
            "for (const x of xs) if (x > 2) calls++;",
            "a turn writes `calls`, a variable of the module",
        ),
        (
            "xs: number[]",
            "let last = 0;",
            "for (const x of xs) last = x;\nreturn last;",
            "`last` goes from one turn to the next",
        ),
        (
            "xs: number[]",
            "let total = 0;",
            "for (const x of xs) total += x;",
            "`total` adds numbers that may not be whole, and such a sum depends on the order; a count or a largest value can be split",
        ),
        (
            "xs: number[]",
            "let total = 0;",
            "for (const x of xs) if (total < 9 && x > 1) total++;",
            "a turn reads `total`, which the turns add to",
        ),
        (
            "xs: number[]",
            "let state = 0;",
            "for (const x of xs) { if (x > 9) state = 0; else if (x > 3) state++; }",
            "`state` is changed in more than one way",
        ),
        (
            "xs: number[], out: number[]",
            "",
            "for (const x of xs) if (x > 2) out.push(x);",
            "`out` may be a list that is used elsewhere",
        ),
        (
            "out: number[]",
            "",
            "for (let i = 0; i < out.length; i++) out[i] = out[i] + 1;",
            "a turn reads `out`, which another turn may write",
        ),
        (
            "xs: number[], out: number[]",
            "Object.freeze(out);",
            "for (let i = 0; i < xs.length; i++) out[i] = xs[i] + 1;",
            "`object_integrity_guard_Write` is not known to work on several threads",
        ),
        (
            "xs: number[]",
            "",
            "xs.map((x) => `${x}`);",
            "a turn gives text, which cannot leave its thread",
        ),
        (
            "xs: number[]",
            "",
            "xs.map((x) => [x]);",
            "a turn gives a list, which cannot leave its thread",
        ),
        (
            "xs: number[]",
            "",
            "xs.map((x) => ({ a: x, b: 1 }));",
            "a turn gives a new object, which cannot be split yet",
        ),
        (
            "xs: number[]",
            n,
            "for (const x of xs) { let y = x; while (y > 1) y = y / 2; if (y > 0.7) n++; }",
            "a loop in it may not end",
        ),
        (
            "xs: number[]",
            n,
            "for (const x of xs) if (walk(x) > 2) n++;",
            "walk: `walk` calls itself",
        ),
        (
            "xs: number[]",
            n,
            "for (const x of xs) { if (slow(x) > 2) break; n++; }",
            "the loop can stop early, and `slow` has a loop that could not be told to stop",
        ),
        (
            "xs: number[]",
            n,
            "for (const x of xs) if (x > Math.random()) n++;",
            "`numeric_random` is not known to work on several threads",
        ),
        (
            "xs: number[]",
            n,
            "for (const x of xs) if (x > config.limit) n++;",
            "`config` is a variable of the module that holds more than a number or a boolean",
        ),
        (
            "xs: number[], g: (x: number) => number",
            n,
            "for (const x of xs) if (g(x) > 2) n++;",
            "it calls a function that is not known here",
        ),
        (
            "xs: number[]",
            n,
            "for (const x of xs) if (count(x) > 2) n++;",
            "count: a turn writes `calls`, a variable of the module",
        ),
        (
            "xs: number[]",
            n,
            "for (let i = 0; i < xs.length; i++) if (place(xs, i) > 2) n++;",
            "a turn gives the list `xs` to `place`, which cannot be split yet",
        ),
    ] {
        let found = reason(&function(params, before, turns, ""));
        assert_eq!(found, why, "{turns}");
    }
}

/// A record that several names reach is behind an `Rc`, and its numbers are in `Cell`s:
/// neither may go to another thread. The same loop is split where the record is stored in
/// the list itself.
#[test]
fn a_record_behind_a_handle_stays_on_its_thread() {
    let body = function(
        "ps: P[]",
        "let n = 0;",
        "for (const p of ps) if (p.a > p.b) n++;",
        "return n;",
    );
    assert!(matches!(split(&body).folds.as_slice(), [Fold::Sum(_)]));
    assert_eq!(
        reason_with(&body, &["P"]),
        "`ps` holds objects, which cannot be used on several threads"
    );
    let given = function("ps: P[]", "", "ps.map((p) => p);", "");
    assert_eq!(
        reason_with(&given, &["P"]),
        "`ps` holds objects, which cannot be used on several threads"
    );
}

#[test]
fn a_record_with_text_in_it_stays_on_its_thread() {
    let body = function(
        "ps: Named[]",
        "let n = 0;",
        "for (const p of ps) if (p.a > 1) n++;",
        "return n;",
    );
    assert_eq!(
        reason(&body),
        "`ps` holds text, which cannot be used on several threads"
    );
}

#[test]
fn a_mark_above_no_loop_says_so() {
    assert_eq!(reason("// @parallel\nexport const a = 1;"), "no loop");
}

#[test]
fn a_program_without_a_mark_is_not_read() {
    let body = "export function f(xs: number[]) { let n = 0; for (const x of xs) n++; return n; }";
    assert_eq!(answer(body, &[]), SplitLoops::default());
}

/// The types that a turn may use are those without a handle. A new type has to be put on
/// one side or the other, and this says on which each is today.
#[test]
fn only_plain_types_are_read_on_several_threads() {
    let mir = program("");
    let read_only = ReadOnlyArguments::compute(&mir);
    let reading = super::Reading::new(&mir, &|_| true, &read_only);
    let plain: BTreeSet<&str> = [
        ("number", Type::Float),
        ("boolean", Type::Bool),
        ("text", Type::String),
        ("no type", Type::Unknown),
        ("big", Type::BigInt),
        ("Python's int", Type::PyInt),
    ]
    .iter()
    .filter_map(|(name, ty)| {
        let id = mir.types.lookup(ty)?;
        (reading.plain(id) == super::turn::Plain::Value).then_some(*name)
    })
    .collect();
    assert_eq!(plain, BTreeSet::from(["boolean", "number"]));
}

#[test]
fn a_counted_loop_with_a_sum_or_a_filled_list_has_a_piece() {
    // The closure has a local of its own with the number of `xs`.
    let other = "export function g(a: number[]) { return () => a; }\n";
    let sum = function(
        "xs: number[]",
        "let n = 0;",
        "for (let i = 0; i < xs.length; i++) n += Math.floor(xs[i]);",
        "return n;",
    );
    assert!(split(&format!("{other}{sum}")).piece.is_some());
    let filled = function(
        "xs: number[], out: number[]",
        "",
        "for (let i = 0; i < xs.length; i++) out[i] = xs[i] * 2;",
        "",
    );
    assert!(split(&filled).piece.is_some());
    let captured = function(
        "xs: number[], out: number[]",
        "const own = () => xs.length;",
        "for (let i = 0; i < xs.length; i++) out[i] = xs[i] * 2;",
        "return own;",
    );
    assert!(split(&captured).piece.is_none());
}

/// The piece of a loop over `xs` whose turn is `turn`, and the names of the functions that
/// get slices.
fn piece_of(turn: &str) -> Option<(u32, usize)> {
    let body = function(
        "xs: number[], ys: number[], out: number[]",
        "let n = 0;",
        &format!("for (let i = 0; i < xs.length; i++) {{ {turn} }}"),
        "return n;",
    );
    let piece = split(&body).piece?;
    Some((piece.nanoseconds, piece.on_slices.len()))
}

#[test]
fn a_turn_may_call_functions() {
    let plain = piece_of("if (xs[i] > 1) n++;").map(|found| found.0);
    let called = piece_of("if (score(xs[i], 1) > 1) n++;").map(|found| found.0);
    assert!(plain.is_some() && called > plain && called < Some(u32::MAX));
    // Nobody knows how long a loop takes, so the time of the first turn has to tell.
    assert_eq!(piece_of("if (slow(xs[i]) > 1) n++;"), Some((u32::MAX, 0)));
    assert_eq!(piece_of("if (checked(xs[i]) > 1) n++;"), None);
}

/// The step before the loop runs the head once more, a piece runs none of it, and a piece counts
/// by itself: what a turn or the next head needs of it, or a number that was already raised, would
/// be another.
#[test]
fn a_head_that_does_more_than_ask_has_no_piece() {
    let piece = |turns: &str| {
        let params = "xs: number[], out: number[]";
        let before = "let n = 0; let i = 0; let len = 0;";
        let found = answer(&function(params, before, turns, "return n;"), &[]);
        found.split.iter().any(|one| one.piece.is_some())
    };
    assert!(piece("for (; len = xs.length, i < len; i++) out[i] = i;"));
    assert!(piece("while (i < xs.length) { out[i] = xs[i]; i++; }"));
    for turns in [
        "while (++i < xs.length) n += i;",
        "for (; n += 1, i < xs.length; i++) out[i] = i;",
        "for (; len = xs.length, i < len; i++) out[i] = len;",
        "while (i < xs.length) { i++; n += i; }",
        "while (i < xs.length) { i++; if (xs[0] > 1) n += i; }",
    ] {
        assert!(!piece(turns), "{turns}");
    }
}

/// How often a turn finds a better value than all before it is not known in a piece.
#[test]
fn only_the_best_value_hangs_on_its_comparison() {
    assert!(piece_of("if (xs[i] > n) n = xs[i];").is_some());
    assert!(piece_of("if (xs[i] > 3) n = 7;").is_some());
    for turn in [
        "if (xs[i] > n) { n = xs[i]; k++; }",
        "if (xs[i] > n) n = xs[i]; else k++;",
        "const more = xs[i] > n; if (more) n = xs[i]; if (more) k++;",
    ] {
        let turns = format!("for (let i = 0; i < xs.length; i++) {{ {turn} }}");
        let body = function("xs: number[]", "let n = 0, k = 0;", &turns, "return n + k;");
        assert_eq!(
            reason(&body),
            "`n` goes from one turn to the next",
            "{turn}"
        );
    }
}

/// What a `try` around the loop catches can only come from a call that throws.
#[test]
fn a_loop_in_a_try_has_a_piece_if_no_call_throws() {
    for (called, has_piece) in [("score(xs[i], 1)", true), ("checked(xs[i])", false)] {
        let body = format!(
            "export function f(xs: number[]) {{ let n = 0; try {{\n// @parallel
            for (let i = 0; i < xs.length; i++) if ({called} > 1) n++;
            checked(n); }} catch (e) {{ return -1; }} return n; }}"
        );
        assert_eq!(split(&body).piece.is_some(), has_piece, "{called}");
    }
}

#[test]
fn a_function_gets_a_list_as_a_slice() {
    let slices = |turn: &str| piece_of(turn).map(|found| found.1);
    assert_eq!(slices("if (sumOf(xs, i) > 1) n++;"), Some(1));
    assert_eq!(slices("out[i] = near(xs, i) + near(ys, i);"), Some(2));
    assert_eq!(slices("out[i] = total(xs, i);"), Some(1));
    assert_eq!(slices("out[i] = pair(xs, ys, i);"), Some(1));
}

#[test]
fn a_list_that_a_function_writes_or_needs_whole_is_not_handed_over() {
    for (turn, why) in [
        (
            "if (put(ys, i) > 2) n++;",
            "a turn gives the list `ys` to `put`, which cannot be split yet",
        ),
        (
            "if (pair(xs, [1, 2], i) > 2) n++;",
            "a turn gives the list `xs` to `pair`, which cannot be split yet",
        ),
        (
            "out[i] = sumOf(out, i);",
            "a turn reads `out`, which another turn may write",
        ),
    ] {
        let params = "xs: number[], ys: number[], out: number[]";
        let turns = format!("for (let i = 0; i < xs.length; i++) {{ {turn} }}");
        assert_eq!(
            reason(&function(params, "let n = 0;", &turns, "return n;")),
            why,
            "{turn}"
        );
    }
}

/// A piece has a slice for each list, which answers an element and the length only.
#[test]
fn a_list_that_a_turn_searches_has_no_piece() {
    assert_eq!(piece_of("if (ys.indexOf(i) > 1) n++;"), None);
    assert_eq!(piece_of("out[i] = xs[i] + out.length;"), None);
}

/// Each thread has module variables of its own, with what they start from, and a list that the
/// turn takes from somewhere is not known before the loop.
#[test]
fn a_list_that_the_turn_itself_takes_has_no_piece() {
    assert_eq!(piece_of("out[i] = xs[i] + table[1];"), None);
    assert_eq!(piece_of("table[i] = xs[i];"), None);
    // So is a second counter, which each turn has from the one before.
    let second = "for (let i = 0, k = 5; i < xs.length; i++, k += 2) out[i] = k;";
    let found = split(&function("xs: number[], out: number[]", "", second, ""));
    assert!(found.piece.is_none());
    for (params, turn) in [
        ("xs: number[], cart: Cart", "cart.items[i] = xs[i];"),
        ("xs: number[], grid: number[][]", "grid[1][i] = xs[i];"),
    ] {
        let turns = format!("for (let i = 0; i < xs.length; i++) {turn}");
        let found = answer(&function(params, "", &turns, ""), &[]);
        assert!(found.split.iter().all(|one| one.piece.is_none()), "{turn}");
    }
    let before = "for (let i = 1; i < xs.length; i++) table[i] = table[i - 1] + 1;";
    assert_eq!(
        reason(&function("xs: number[]", "", before, "")),
        "a turn reads `table`, which another turn may write"
    );
}
