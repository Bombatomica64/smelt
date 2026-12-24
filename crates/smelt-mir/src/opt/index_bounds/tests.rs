//! Behavioral checks for [`super::InBoundsReads`] on lowered TypeScript.
//!
//! Positive cases pin the reads a hand port would index directly (`!inb` in
//! the MIR text); negative controls pin reads that must stay total because a
//! run exists where the index is out of range, or the analysis cannot rule one
//! out (a call, a resize or an alias between the guard and the read, an
//! unproven `number` bound).

#![expect(
    clippy::panic,
    reason = "a lowering failure or a missing function is a failed test, reported with its MIR"
)]

use super::InBoundsReads;
use crate::{Mir, Operand, Place, Rvalue, Statement, format_compact, lower_hir, opt, validate};
use smelt_frontend_ts::{HirCtx, to_hir};
use smelt_hir::FileId;

/// `source`, lowered and optimized.
fn optimized(source: &str) -> Mir {
    let mut ctx = HirCtx::new();
    to_hir(source, FileId(0), &mut ctx)
        .unwrap_or_else(|error| panic!("HIR lowering failed: {error:?}"));
    let mut mir =
        lower_hir(&ctx.krate).unwrap_or_else(|error| panic!("MIR lowering failed: {error:?}"));
    opt::optimize(&mut mir);
    mir
}

/// The text of the function `name` of `mir`, which has to be valid.
fn function_text(mir: &Mir, name: &str) -> String {
    let errors = validate(mir);
    assert!(errors.is_empty(), "invalid MIR: {errors:?}");
    let text = format_compact(mir);
    let header = format!("fn {name} ");
    let body = text
        .split("\n\n")
        .find(|chunk| chunk.trim_start().starts_with(&header))
        .unwrap_or_else(|| panic!("no function {name} in:\n{text}"));
    body.to_owned()
}

/// The MIR text of the function `name` of `source`, optimized.
fn optimized_function(source: &str, name: &str) -> String {
    function_text(&optimized(source), name)
}

/// Asserts the function `name` of `source` has exactly `expected` proven reads.
fn assert_proven(source: &str, name: &str, expected: usize) {
    let body = optimized_function(source, name);
    assert_eq!(body.matches("!inb").count(), expected, "{body}");
}

#[test]
fn canonical_forward_loop_is_in_bounds() {
    assert_proven(
        "function total(xs: number[]): number { let s = 0; for (let i = 0; i < xs.length; i++) { s += xs[i]; } return s; }\nconsole.log(total([1, 2]));\n",
        "total",
        1,
    );
}

/// The read that computes an index is a read too; the outer one stays total.
#[test]
fn read_inside_an_index_is_in_bounds() {
    assert_proven(
        "function follow(xs: number[]): number { let s = 0; for (let i = 0; i < xs.length; i++) { s += xs[xs[i]]; } return s; }\nconsole.log(follow([1, 0]));\n",
        "follow",
        1,
    );
}

#[test]
fn reverse_loop_is_in_bounds() {
    assert_proven(
        "function rev(xs: string[]): string { let out = \"\"; for (let i = xs.length - 1; i >= 0; i--) { out += xs[i]; } return out; }\nconsole.log(rev([\"a\", \"b\"]));\n",
        "rev",
        1,
    );
}

#[test]
fn hoisted_length_survives_pushes_to_another_confined_list() {
    assert_proven(
        "function copy(): string[] { const out: string[] = []; const row = [10, 20]; for (let i = 0, len = row.length; i < len; i++) { out.push(`${row[i]}`); } return out; }\nconsole.log(copy().join(','));\n",
        "copy",
        1,
    );
}

#[test]
fn offset_guard_proves_both_neighbours() {
    assert_proven(
        "function pairs(xs: number[]): number { let t = 0; for (let i = 0; i + 1 < xs.length; i++) { t += xs[i] * xs[i + 1]; } return t; }\nconsole.log(pairs([1, 2, 3]));\n",
        "pairs",
        2,
    );
}

/// Negative control: `i <= xs.length` lets `i` reach the length.
#[test]
fn inclusive_length_bound_stays_total() {
    assert_proven(
        "function over(xs: number[]): number { let s = 0; for (let i = 0; i <= xs.length; i++) { s += xs[i]; } return s; }\nconsole.log(over([1, 2]));\n",
        "over",
        0,
    );
}

/// Negative control: a callback between the guard and the read may shrink the list.
#[test]
fn callback_between_guard_and_read_stays_total() {
    assert_proven(
        "function run(xs: number[], f: () => void): number { let s = 0; for (let i = 0; i < xs.length; i++) { f(); s += xs[i]; } return s; }\nconst data = [1, 2, 3];\nconsole.log(run(data, () => { data.pop(); }));\n",
        "run",
        0,
    );
}

/// Negative control: truncating through `length` between the guard and the read.
#[test]
fn length_assignment_stays_total() {
    assert_proven(
        "function cut(xs: number[]): number { let s = 0; for (let i = 0; i < xs.length; i++) { xs.length = 0; s += xs[i]; } return s; }\nconsole.log(cut([1, 2]));\n",
        "cut",
        0,
    );
}

/// Negative control: an alias of the list shrinks it.
#[test]
fn alias_pop_stays_total() {
    assert_proven(
        "function alias(xs: number[]): number { const ys = xs; let s = 0; for (let i = 0; i < xs.length; i++) { ys.pop(); s += xs[i]; } return s; }\nconsole.log(alias([1, 2, 3]));\n",
        "alias",
        0,
    );
}

/// Negative control: a getter read between the guard and the read may mutate.
#[test]
fn mutating_getter_stays_total() {
    assert_proven(
        "class Box { constructor(public xs: number[]) {} get drop(): number { this.xs.pop(); return 0; } }\nfunction get(b: Box, xs: number[]): number { let s = 0; for (let i = 0; i < xs.length; i++) { s += b.drop; s += xs[i]; } return s; }\nconst data = [1, 2, 3];\nconsole.log(get(new Box(data), data));\n",
        "get",
        0,
    );
}

/// Negative control: a `number` bound (here `2.5`) is not an integer, so no
/// strict-to-non-strict step is taken and nothing relates it to the length.
#[test]
fn unproven_number_bound_stays_total() {
    assert_proven(
        "function upTo(xs: number[], n: number): number { let s = 0; for (let i = 0; i < n; i++) { s += xs[i]; } return s; }\nconsole.log(upTo([1, 2], 2.5));\n",
        "up_to",
        0,
    );
}

/// Negative control: a direct call between the guard and the read shrinks the
/// list through a module binding the call never names. Only the rule that a
/// call forgets every non-confined length rules the read out.
#[test]
fn static_call_between_guard_and_read_stays_total() {
    assert_proven(
        "const data: number[] = [1, 2, 3, 4];\nfunction shrink(): void { data.pop(); data.pop(); }\nfunction walk(xs: number[]): number { let s = 0; for (let i = 0; i < xs.length; i++) { shrink(); s += xs[i]; } return s; }\nconsole.log(walk(data));\n",
        "walk",
        0,
    );
}

/// Negative control: a write past the end grows `xs`, so `xs.length <= ys.length`
/// from before it says nothing about the longer list.
#[test]
fn store_past_the_end_stays_total() {
    assert_proven(
        "function grow(xs: number[], ys: number[]): number { let s = 0; const n = ys.length; if (xs.length <= n) { xs[n + 1] = 7; for (let i = 0; i < xs.length; i++) { s += ys[i]; } } return s; }\nconsole.log(grow([1], [2, 3]));\n",
        "grow",
        0,
    );
}

/// The near-miss of [`store_past_the_end_stays_total`]: without the write the
/// guard proves the read of the other list.
#[test]
fn guard_between_two_lengths_proves_the_other_list() {
    assert_proven(
        "function both(xs: number[], ys: number[]): number { let s = 0; const n = ys.length; if (xs.length <= n) { for (let i = 0; i < xs.length; i++) { s += ys[i]; } } return s; }\nconsole.log(both([1], [2, 3]));\n",
        "both",
        1,
    );
}

/// Negative control: `xs.length = n` may lengthen the list as well as cut it,
/// so nothing known about its length survives, and `n` is not taken for it.
#[test]
fn growing_length_assignment_stays_total() {
    assert_proven(
        "function longer(xs: number[], ys: number[]): number { let s = 0; const n = ys.length; if (xs.length <= n) { xs.length = 9; for (let i = 0; i < xs.length; i++) { s += ys[i]; } } return s; }\nconsole.log(longer([1], [2, 3]));\n",
        "longer",
        0,
    );
    assert_proven(
        "function told(xs: number[]): number { let s = 0; xs.length = 4; for (let i = 0; i < 4; i++) { s += xs[i]; } return s; }\nconsole.log(told([1]));\n",
        "told",
        0,
    );
}

/// `n - k` of two variables: `i < n - k` and `k >= 0` give `i < n`.
#[test]
fn difference_of_two_variables_keeps_the_bound() {
    assert_proven(
        "function skip(xs: number[], ys: number[]): number { let s = 0; const n = xs.length; const k = ys.length; const end = n - k; for (let i = 0; i < end; i++) { s += xs[i]; } return s; }\nconsole.log(skip([1, 2, 3], [1]));\n",
        "skip",
        1,
    );
}

/// Negative control: with `n + k` for `n - k` the loop runs past the end.
#[test]
fn sum_of_two_variables_stays_total() {
    assert_proven(
        "function past(xs: number[], ys: number[]): number { let s = 0; const n = xs.length; const k = ys.length; const end = n + k; for (let i = 0; i < end; i++) { s += xs[i]; } return s; }\nconsole.log(past([1, 2, 3], [1]));\n",
        "past",
        0,
    );
}

/// A step by a variable that is never negative keeps the counter's bounds.
#[test]
fn step_by_a_variable_keeps_the_lower_bound() {
    assert_proven(
        "function strides(xs: number[], ys: number[]): number { let s = 0; const step = ys.length; for (let i = 0; i < xs.length; i += step) { s += xs[i]; if (step === 0) { break; } } return s; }\nconsole.log(strides([1, 2, 3], [1, 1]));\n",
        "strides",
        1,
    );
}

/// Asserts that a loop's read is not proven once `change` alters the length of
/// `xs` before it, and that it is without `change`.
///
/// Each change runs on a parameter and on a list the function builds itself,
/// whose length outlives calls, and there both by name and through an alias.
fn assert_length_change_is_seen(change: &str, place: LengthChange) {
    let locals = "const xs = [1, 2, 3]; const n = ys.length;";
    let params = "const n = ys.length;";
    for (signature, prologue) in [
        ("xs: number[], ys: number[]", params),
        ("ys: number[]", locals),
    ] {
        for (alias, name) in [("", "xs"), ("const zs = xs;", "zs")] {
            let program = |step: &str| {
                let body = match place {
                    LengthChange::Grows => format!(
                        "if (xs.length <= n) {{ {step} for (let i = 0; i < xs.length; i++) {{ s += ys[i]; }} }}"
                    ),
                    LengthChange::Shrinks => {
                        format!("for (let i = 0; i < xs.length; i++) {{ {step} s += xs[i]; }}")
                    }
                };
                format!(
                    "export function run({signature}): number {{ let s = 0; {prologue} {alias} {body} return s; }}\n"
                )
            };
            assert_proven(&program(&change.replace("LIST", name)), "run", 0);
            assert_proven(&program(""), "run", 1);
        }
    }
}

/// Which way a change of length breaks a proof: a longer `xs` passes the end of
/// another list its length bounded, a shorter one ends before the counter.
#[derive(Clone, Copy)]
enum LengthChange {
    /// `xs` may become longer.
    Grows,
    /// `xs` may become shorter.
    Shrinks,
}

/// A write past the end fills the gap up to it, so the list grows by any amount.
#[test]
fn gap_filling_write_forgets_the_length() {
    assert_length_change_is_seen("LIST[n + 3] = 7;", LengthChange::Grows);
}

/// `xs.length = n` with a larger `n` fills the list up to it.
#[test]
fn growing_resize_forgets_the_length() {
    assert_length_change_is_seen("LIST.length = 9;", LengthChange::Grows);
}

/// `xs.length = n` with a smaller `n` cuts the list, so the lower bound the
/// guard gave is gone too.
#[test]
fn shrinking_resize_forgets_the_length() {
    assert_length_change_is_seen("LIST.length = 1;", LengthChange::Shrinks);
}

/// Asserts that the loop of `run` proves `expected` reads of `xs`, where
/// `prologue` names the list and the loop runs `step` before the read. `cut`
/// shortens the list its record holds, and is given the caller's own record.
fn assert_read_beside_a_record(signature: &str, prologue: &str, step: &str, expected: usize) {
    let source = format!(
        "interface Bag {{ items: number[]; name: string; }}\n\
         function cut(bag: {{ items: number[] }}): void {{ bag.items.length = 1; }}\n\
         function cutAny<T>(bag: {{ items: T[] }}): void {{ bag.items.pop(); }}\n\
         function cutInner(outer: {{ bag: {{ items: number[] }} }}): void {{ cut(outer.bag); }}\n\
         export function run({signature}): number {{ let s = 0; {prologue} for (let i = 0; i < xs.length; i++) {{ {step} s += xs[i]; }} return s; }}\n"
    );
    assert_proven(&source, "run", expected);
}

/// A callee changes the caller's record through its parameter, so a call given
/// a record forgets the length of every list the record may hold: one stored in
/// it, one read out of it, and a parameter that may be in it.
#[test]
fn call_given_a_record_forgets_the_lists_in_it() {
    let stored = "const xs = [1, 2, 3]; const bag: Bag = { items: xs, name: \"b\" };";
    for (signature, prologue) in [
        ("", stored),
        ("bag: Bag", "const xs = bag.items;"),
        ("bag: Bag, xs: number[]", ""),
    ] {
        for step in ["cut(bag);", "cutAny(bag);", "cutInner({ bag });"] {
            assert_read_beside_a_record(signature, prologue, step, 0);
        }
        assert_read_beside_a_record(signature, prologue, "", 1);
    }
}

/// The near-miss of [`call_given_a_record_forgets_the_lists_in_it`]: no record
/// the call is given can hold a list that only `run` names.
#[test]
fn call_given_a_record_keeps_a_list_that_is_not_in_it() {
    for step in ["cut(bag);", "cutAny(bag);", "cutInner({ bag });"] {
        assert_read_beside_a_record("bag: Bag", "const xs = [1, 2, 3];", step, 1);
    }
}

/// The list methods that call back into the program between two elements.
const CALLBACK_METHODS: [&str; 5] = ["filter", "some", "find", "forEach", "map"];

/// Asserts whether `s += xs[i]` is proven after a method of `receiver` whose
/// callback runs `write`, between the guard and that read, for every method of
/// [`CALLBACK_METHODS`]. An inlined callback brings reads of its own, which do
/// not count here.
fn assert_read_after_callbacks(
    signature: &str,
    prologue: &str,
    receiver: &str,
    write: &str,
    proven: bool,
) {
    for method in CALLBACK_METHODS {
        let source = format!(
            "function cut(list: number[]): void {{ list.pop(); }}\n\
             export function run({signature}): number {{ let s = 0; {prologue} for (let i = 0; i < xs.length; i++) {{ {receiver}.{method}((x) => {{ {write} return x > 1; }}); s += xs[i]; }} return s; }}\n"
        );
        let body = optimized_function(&source, "run");
        let sums: Vec<&str> = body
            .lines()
            .filter(|line| line.contains("%1 = move %1 + "))
            .collect();
        assert_eq!(sums.len(), 1, "one read is summed:\n{body}");
        assert_eq!(
            sums.iter().any(|sum| sum.ends_with("!inb")),
            proven,
            "{method}, {write}:\n{body}"
        );
    }
}

/// A callback shortens the list its method runs on: by the list's name, by
/// another name it captured, or through a second function.
#[test]
fn callback_that_shortens_its_list_forgets_the_length() {
    for (signature, prologue) in [
        ("xs: number[]", "const same = xs;"),
        ("ps: number[]", "const xs = [1, 2, 3]; const same = xs;"),
    ] {
        for write in [
            "xs.pop();",
            "xs.splice(1, 2);",
            "xs.length = 0;",
            "same.pop();",
            "same.splice(1, 2);",
            "same.length = 0;",
            "cut(xs);",
            "cut(same);",
        ] {
            assert_read_after_callbacks(signature, prologue, "xs", write, false);
        }
    }
}

/// The near-miss of [`callback_that_shortens_its_list_forgets_the_length`]: the
/// callback shortens another list, and only `run` names this one.
#[test]
fn callback_that_shortens_another_list_keeps_the_length() {
    for write in ["ps.pop();", "ps.length = 0;", "cut(ps);"] {
        assert_read_after_callbacks("ps: number[]", "const xs = [1, 2, 3];", "ps", write, true);
    }
}

/// A flag holds the guard's comparison until a closure that captured it writes
/// it, in the body that declares the flag or in another closure.
#[test]
fn flag_a_closure_writes_is_not_a_guard() {
    let program = |force: &str| {
        format!(
            "export function run(): number {{ let s = 0; const xs = [1, 2, 3]; let ok = false; const force = () => {{ {force} }}; for (let i = 0; i < 6; i++) {{ ok = !(i >= xs.length); force(); if (ok) s += xs[i]; }} return s; }}\n"
        )
    };
    assert_proven(&program("ok = true;"), "run", 0);
    assert_proven(&program("s += 1;"), "run", 1);
}

/// Asserts that a function of a list `xs` with `body` has `expected` proven reads.
fn assert_constant_reads(body: &str, expected: usize) {
    let source = format!("export function run(xs: number[], flag: boolean): number {{ {body} }}\n");
    assert_proven(&source, "run", expected);
}

/// A length test before `xs[0]`, in the ways it is written.
#[test]
fn constant_index_behind_a_length_test_is_in_bounds() {
    for (body, expected) in [
        ("if (xs.length > 0) return xs[0]; return -1;", 1),
        ("if (xs.length >= 1) return xs[0]; return -1;", 1),
        ("if (xs.length === 2) return xs[0] + xs[1]; return -1;", 2),
        ("if (xs.length === 0) return -1; return xs[0];", 1),
        ("if (xs.length < 3) return -1; return xs[2];", 1),
        ("if (xs.length !== 0) return xs[0]; return -1;", 1),
        ("if (xs.length) return xs[0]; return -1;", 1),
        ("if (!xs.length) return -1; return xs[0];", 1),
        ("return xs.length ? xs[0] : -1;", 1),
        ("if (!xs.length) return -1; return xs[xs.length - 1];", 1),
        (
            "const n = xs.length; if (n !== 0) return xs[0]; return -1;",
            1,
        ),
        ("const ys = [1, 2, 3]; return ys[0] + ys[2];", 2),
    ] {
        assert_constant_reads(body, expected);
    }
}

/// `a && b` and `a || b` say what both sides say.
#[test]
fn constant_index_behind_a_joined_test_is_in_bounds() {
    for body in [
        "if (xs.length > 0 && flag) return xs[0]; return -1;",
        "if (flag && xs.length > 0) return xs[0]; return -1;",
        "if (xs.length === 0 || flag) return -1; return xs[0];",
        "if (flag || !xs.length) return -1; return xs[0];",
        "if (flag && xs.length > 0 && xs.length < 9) return xs[0]; return -1;",
        "return xs.length > 0 && flag ? xs[0] : -1;",
    ] {
        assert_constant_reads(body, 1);
    }
}

/// Negative controls: each of these reads can be past the end.
#[test]
fn constant_index_past_what_is_tested_stays_total() {
    for body in [
        "return xs[0];",
        "if (xs.length > 0) return xs[1]; return -1;",
        "if (xs.length >= 0) return xs[0]; return -1;",
        "if (xs.length === 2) return xs[2]; return -1;",
        "if (xs.length === 0) return xs[0]; return -1;",
        "if (xs.length !== 2) return xs[0]; return -1;",
        "if (!xs.length) return xs[0]; return -1;",
        "if (xs.length > 0 || flag) return xs[0]; return -1;",
        "if (xs.length === 0 && flag) return -1; return xs[0];",
        "if (xs.length > 0) { xs.pop(); return xs[0]; } return -1;",
        "if (xs.length > 0) return xs[-1]; return -1;",
        "if (xs.length > 1) return xs[0.5]; return -1;",
        "const ys = [1, 2, 3]; return ys[3];",
        "let ok = xs.length > 0; const set = () => { ok = true; }; set(); if (ok) return xs[0]; return -1;",
        "let ok = false; const set = () => { ok = true; }; if (xs.length > 0) { ok = true; } else { ok = false; set(); } if (ok) return xs[0]; return -1;",
    ] {
        assert_constant_reads(body, 0);
    }
}

/// Asserts that a function of `xs`, `ys` and `n` with `body` has `reads` proven
/// reads and `stores` proven stores.
fn assert_marks(body: &str, reads: usize, stores: usize) {
    let source = format!(
        "export function run(xs: number[], ys: number[], n: number): number {{ {body} return 0; }}\n"
    );
    let text = optimized_function(&source, "run");
    // `xs[i]!inb = value` against `dest = copy xs[i]!inb`.
    let stored = text.matches("!inb = ").count();
    let read = text.replace("!inb = ", " = ").matches("!inb").count();
    assert_eq!((read, stored), (reads, stores), "{body}\n{text}");
}

/// A store into a slot that a guard proves is there.
#[test]
fn store_behind_its_guard_is_in_bounds() {
    for (body, reads, stores) in [
        ("for (let i = 0; i < xs.length; i++) xs[i] = i;", 0, 1),
        ("if (xs.length > 2) { xs[2] = 1; xs[0] = 1; }", 0, 2),
        ("const zs = [1, 2, 3]; zs[2] = n;", 0, 1),
        // The value is read before the store, at an index of its own.
        (
            "for (let i = 0; i + 1 < xs.length; i++) xs[i] = xs[i + 1];",
            1,
            1,
        ),
        (
            "for (let i = 0; i < xs.length; i++) { if (i < ys.length) ys[i] = xs[i]; }",
            1,
            1,
        ),
    ] {
        assert_marks(body, reads, stores);
    }
}

/// Negative controls: a store at the length appends, and one past it fills the
/// gap, so neither is to an element.
#[test]
fn store_at_the_end_or_past_it_stays_total() {
    for body in [
        "xs[xs.length] = 1;",
        "xs[xs.length + 1] = 1;",
        "for (let i = 0; i <= xs.length && i < 9; i++) xs[i] = i;",
        "if (xs.length > 2) xs[3] = 1;",
        "xs[0] = 1;",
        "const zs = [1, 2, 3]; zs[3] = n;",
        "const zs: number[] = []; for (let i = 0; i < 4; i++) zs[i] = i;",
        "for (let i = -1; i < xs.length; i++) xs[i] = 1;",
        "if (n < xs.length) xs[n] = 1;",
    ] {
        assert_marks(body, 0, 0);
    }
}

/// A store to an element leaves every length as it was, also that of a list that
/// may be the same one.
#[test]
fn store_to_an_element_keeps_the_lengths() {
    for (body, reads, stores) in [
        (
            "for (let i = 0; i < xs.length; i++) { xs[i] = 1; n += xs[i]; }",
            1,
            1,
        ),
        (
            "const zs = xs; for (let i = 0; i < xs.length; i++) { zs[i] = 1; n += xs[i]; }",
            1,
            1,
        ),
        (
            "if (xs.length > 3 && ys.length > 3) { xs[3] = 1; ys[3] = 2; n = xs[0] + ys[0]; }",
            2,
            2,
        ),
        (
            "const k = xs.length; for (let i = 0, j = k - 1; i < j; i++, j--) { const t = xs[i]; xs[i] = xs[j]; xs[j] = t; }",
            2,
            2,
        ),
    ] {
        assert_marks(body, reads, stores);
    }
}

/// Negative controls: a store that may append says that the lists it can reach
/// have a new length, and the upper bound another list had is gone.
#[test]
fn store_that_may_append_forgets_the_lengths() {
    let program = |store: &str| {
        format!(
            "const k = ys.length; if (xs.length <= k) {{ {store} for (let i = 0; i < xs.length; i++) n += ys[i]; }}"
        )
    };
    assert_marks(&program("xs[xs.length] = 1;"), 0, 0);
    assert_marks(&program("if (n > 0) xs[0] = 1;"), 0, 0);
    assert_marks(&program("if (xs.length > 0) xs[0] = 1;"), 1, 1);
}

/// JavaScript finds the slot after it computes the value, so what the value does
/// to the list counts.
#[test]
fn store_asks_after_its_value_is_computed() {
    let program = |value: &str| {
        format!(
            "const cut = (): number => {{ xs.pop(); return 1; }}; for (let i = 0; i < xs.length; i++) xs[i] = {value};"
        )
    };
    assert_marks(&program("cut()"), 0, 0);
    assert_marks(&program("xs.pop() ?? 0"), 0, 0);
    assert_marks(&program("i"), 0, 1);
}

/// The same where one statement does both. Lowering computes such a value in a
/// temporary first, so the test puts it into the store.
#[test]
fn store_whose_own_value_resizes_the_list_stays_total() {
    let mut mir = optimized(
        "export function run(xs: (number | undefined)[]): void { for (let i = 0; i < xs.length; i++) xs[i] = xs.pop(); }\n",
    );
    let mut joined = false;
    for block in mir
        .functions
        .iter_mut()
        .flat_map(|function| &mut function.blocks)
    {
        let Some(position) = block.statements.windows(2).position(|pair| {
            matches!(
                pair,
                [
                    Statement::Assign { dest, .. },
                    Statement::AssignPlace {
                        place: Place::Index { .. },
                        value: Rvalue::Use(Operand::Move(Place::Local(moved))),
                    },
                ] if dest == moved
            )
        }) else {
            continue;
        };
        let before = block.statements.remove(position);
        if let Statement::Assign { value: popped, .. } = before
            && let Some(Statement::AssignPlace { value, .. }) = block.statements.get_mut(position)
        {
            *value = popped;
            joined = true;
        }
    }
    assert!(joined, "no value to put into its store");
    InBoundsReads.run(&mut mir);
    let text = function_text(&mir, "run");
    assert!(text.contains("] = list_pop"), "{text}");
    assert!(!text.contains("!inb"), "{text}");
}

/// `%`, `&`, `>>`, `>>>` and a rounded `/` stay below an operand that is not
/// negative.
#[test]
fn operators_that_shrink_keep_an_index_in_bounds() {
    for (body, reads, stores) in [
        (
            "for (let i = 0; i < xs.length; i++) n += xs[Math.floor(i / 2)];",
            1,
            0,
        ),
        (
            "for (let i = 0; i < xs.length; i++) n += xs[Math.trunc(i / 3)];",
            1,
            0,
        ),
        (
            "for (let i = 0; i < xs.length; i++) n += xs[i >>> 1];",
            1,
            0,
        ),
        ("for (let i = 0; i < xs.length; i++) xs[i % 4] = 1;", 0, 1),
        (
            "const zs = [1, 2, 3, 4]; for (let i = 0; i < 99; i++) zs[i % 4] = i;",
            0,
            1,
        ),
        (
            "const zs = [1, 2, 3, 4]; for (let i = -9; i < 99; i++) zs[i & 3] = i;",
            0,
            1,
        ),
        (
            "const zs = [1, 2, 3, 4]; for (let i = 0; i < zs.length; i++) n += zs[i >> 1];",
            1,
            0,
        ),
    ] {
        assert_marks(body, reads, stores);
    }
}

/// Negative controls: an operand of the wrong sign, a divisor that may be 0, a
/// limit one too high, and a shift of a value that may not be an int32.
#[test]
fn operators_that_do_not_shrink_stay_total() {
    for body in [
        "const zs = [1, 2, 3, 4]; for (let i = -9; i < 99; i++) zs[i % 4] = i;",
        "const zs = [1, 2, 3, 4]; for (let i = 0; i < 99; i++) zs[i % 5] = i;",
        "const zs = [1, 2, 3, 4]; for (let i = 0; i < 99; i++) zs[i & 7] = i;",
        "const zs = [1, 2, 3, 4]; for (let i = -9; i < 99; i++) zs[i & -4] = i;",
        "for (let i = 0; i < 99; i++) xs[i % xs.length] = i;",
        "for (let i = -1; i < xs.length; i++) n += xs[Math.floor(i / 2)];",
        "for (let i = -1; i < xs.length; i++) n += xs[i >> 1];",
        "for (let i = 0; i < xs.length; i++) n += xs[i / 2];",
        "for (let i = 0; i <= xs.length; i++) n += xs[Math.floor(i / 2)];",
        "for (let i = 0; i < 9; i++) n += xs[xs.length >>> 1];",
    ] {
        assert_marks(body, 0, 0);
    }
}

/// A list made with a length has it, so a loop up to that length stores into it.
#[test]
fn list_made_with_a_length_has_it() {
    for (body, reads, stores) in [
        (
            "const zs = new Array<number>(xs.length); for (let i = 0; i < xs.length; i++) zs[i] = xs[i];",
            1,
            1,
        ),
        (
            // From 0 up, another pass makes this a loop of pushes.
            "const k = ys.length; const zs: number[] = Array(k); for (let i = 1; i < k; i++) zs[i] = i;",
            0,
            1,
        ),
        (
            "const zs = new Array<number>(2); zs[0] = 1; zs[1] = 2;",
            0,
            2,
        ),
    ] {
        assert_marks(body, reads, stores);
    }
}

/// Negative controls: one past that length, a length that may be a fraction or
/// negative, and a list that is cut after it is made.
#[test]
fn list_made_with_another_length_stays_total() {
    for body in [
        "const zs = new Array<number>(2); zs[2] = 1;",
        "const zs = new Array<number>(n); zs[0] = 1;",
        "const zs = new Array<number>(n); for (let i = 0; i < n; i++) zs[i] = 1;",
        "const zs = new Array<number>(xs.length); for (let i = 0; i <= xs.length; i++) zs[i] = 1;",
        "const zs = new Array<number>(xs.length); zs.pop(); for (let i = 0; i < xs.length; i++) zs[i] = 1;",
        "const zs = new Array<number>(xs.length); xs.push(1); for (let i = 0; i < xs.length; i++) zs[i] = 1;",
        "const zs: number[] = Array.from({ length: xs.length - 3 }); for (let i = 3; i < xs.length; i++) zs[i] = 1;",
        // `zs` is empty where `k` is negative, and its length does not say that `k` is not.
        "const k = xs.length - 3; const zs: number[] = Array.from({ length: k }); n = zs.length + xs[k];",
    ] {
        assert_marks(body, 0, 0);
    }
}

/// Negative control: a temporary that holds any `number` may be negative, so
/// what is left after taking it off is not below the length.
#[test]
fn length_less_an_unproven_number_bounds_nothing() {
    let program = |taken: &str| {
        format!("for (let i = 0; i < 9; i++) if (i < xs.length - {taken}) n += xs[i];")
    };
    assert_marks(&program("n * 2"), 0, 0);
    assert_marks(&program("2"), 1, 0);
}

/// Negative control: an object behind `any` has any `length`, a negative one
/// included, which `Array.from` takes as 0.
#[test]
fn length_of_an_erased_value_is_not_an_integer() {
    assert_proven(
        "export function run(v: any): number { const zs: number[] = Array.from({ length: v.length }); let s = 0; for (let i = 0; i < v.length; i++) { zs[i] = i; s += zs[i]; } return s; }\n",
        "run",
        0,
    );
}

/// The counter of a result list has no bound of its own: it is an integer
/// because it never passes the counter of the loop, and then in bounds for the
/// same reason.
#[test]
fn counter_of_a_result_list_is_in_bounds() {
    for (body, reads, stores) in [
        (
            "let k = 0; for (let i = 0; i < xs.length; i++) { if (xs[i] > 1) { xs[k++] = xs[i]; } } n = k;",
            2,
            1,
        ),
        (
            "const zs = new Array<number>(xs.length); let k = 0; for (let i = 0; i < xs.length; i++) { zs[k++] = xs[i]; }",
            1,
            1,
        ),
        (
            "let k = 0; for (const x of xs) { if (x > 1) { ys.push(x); } } while (k < ys.length) { ys[k++] = 1; }",
            1,
            1,
        ),
    ] {
        assert_marks(body, reads, stores);
    }
}

/// Negative controls: a counter that takes two steps a round, one that steps
/// where the loop does not, and one that takes a step of any `number`.
#[test]
fn counter_that_outruns_the_loop_stays_total() {
    for body in [
        "let k = 0; for (let i = 0; i < ys.length; i++) { xs[k++] = 1; k++; }",
        "let k = 0; for (let i = 0; i < ys.length; i++) { xs[k++] = 1; }",
        "let k = 0; for (;;) { xs[k++] = 1; if (n > 2) break; }",
        "let k = 0; for (let i = 0; i < ys.length; i++) { xs[k] = 1; k += n; }",
        "let k = -1; for (let i = 0; i < xs.length; i++) { if (i > 3) { xs[k++] = 1; } }",
    ] {
        assert_marks(body, 0, 0);
    }
}

/// Half of the way between two bounds is between them.
#[test]
fn midpoint_of_two_bounds_is_in_bounds() {
    for body in [
        "let lo = 0; let hi = xs.length; while (lo < hi) { const mid = Math.floor((lo + hi) / 2); if (xs[mid] < n) { lo = mid + 1; } else { hi = mid; } }",
        "let lo = 0; let hi = xs.length - 1; while (lo <= hi) { const mid = Math.floor((lo + hi) / 2); if (xs[mid] < n) { lo = mid + 1; } else { hi = mid - 1; } }",
        "let lo = 0; let hi = xs.length; while (lo < hi) { const mid = Math.trunc((lo + hi) / 2); if (xs[mid] < n) { lo = mid + 1; } else { hi = mid; } }",
    ] {
        assert_marks(body, 1, 0);
    }
}

/// Negative controls: a loop that lets the bounds meet at the length, a sum with
/// one more, and a shift, whose sum may pass an int32.
#[test]
fn midpoint_that_may_leave_the_list_stays_total() {
    for body in [
        "let lo = 0; let hi = xs.length; while (lo <= hi) { const mid = Math.floor((lo + hi) / 2); if (xs[mid] < n) { lo = mid + 1; } else { hi = mid - 1; } }",
        "let lo = 0; let hi = xs.length; while (lo < hi) { const mid = Math.floor((lo + hi + 1) / 2); if (xs[mid] < n) { lo = mid; } else { hi = mid - 1; } }",
        "let lo = 0; let hi = xs.length; while (lo < hi) { const mid = (lo + hi) >> 1; if (xs[mid] < n) { lo = mid + 1; } else { hi = mid; } }",
        "let lo = -4; let hi = xs.length; while (lo < hi) { const mid = Math.floor((lo + hi) / 2); if (xs[mid] < n) { lo = mid + 1; } else { hi = mid; } }",
    ] {
        assert_marks(body, 0, 0);
    }
}

/// The remainder by a length is an index where a test says the list has one.
#[test]
fn remainder_by_the_length_of_a_list_with_elements_is_in_bounds() {
    assert_marks(
        "if (xs.length === 0) return 1; for (let i = 0; i < 99; i++) xs[i % xs.length] = i;",
        0,
        1,
    );
    assert_marks(
        "if (xs.length > 0) { for (let i = 0; i < 99; i++) n += xs[i % xs.length]; }",
        1,
        0,
    );
    // The list may be empty after the test.
    assert_marks(
        "if (xs.length === 0) return 1; xs.pop(); for (let i = 0; i < 99; i++) xs[i % xs.length] = i;",
        0,
        0,
    );
}

/// A list that the function made is its own until the function returns it, so no
/// callback can cut it before.
#[test]
fn list_that_is_returned_is_private_until_then() {
    let program = |body: &str| {
        format!(
            "export function run(xs: number[], f: (zs?: number[]) => void): number[] {{ const m = xs.length; const zs = new Array<number>(m); {body} return zs; }}\n"
        )
    };
    let stores = "for (let i = 0; i < m; i++) { f(); zs[i] = i; }";
    assert_proven(&program(stores), "run", 1);
    // The callback has seen `zs`, and may have kept it.
    assert_proven(&program(&format!("f(zs); {stores}")), "run", 0);
    assert_proven(
        &program("for (let i = 0; i < m; i++) { f(zs); zs[i] = i; }"),
        "run",
        0,
    );
}

/// `a && b` computed as one value says both where it holds, and `a || b`
/// neither where it does not.
#[test]
fn joined_comparison_is_a_guard() {
    for (test, proven) in [
        ("const ok = i >= 0 && i < xs.length; if (ok) n += xs[i];", 1),
        (
            "const ok = i >= 0 && i < xs.length; if (!ok) continue; n += xs[i];",
            1,
        ),
        (
            "const no = i < 0 || i >= xs.length; if (no) continue; n += xs[i];",
            1,
        ),
        (
            "const ok = i >= 0 && i < xs.length; if (!ok) n += xs[i];",
            0,
        ),
        ("const ok = i >= 0 || i < xs.length; if (ok) n += xs[i];", 0),
        (
            "const ok = i >= 0 && i < xs.length; ys = xs; ys.pop(); if (ok) n += xs[i];",
            0,
        ),
    ] {
        assert_marks(
            &format!("for (let i = -9; i < 9; i++) {{ {test} }}"),
            proven,
            0,
        );
    }
}

/// Rounding a number resizes nothing, and an operator on an element of a list
/// does not have the list.
#[test]
fn operators_beside_a_list_keep_its_length() {
    assert_marks(
        "let k = n; for (let i = 0; i < xs.length; i++) { k = Math.floor(k / 3); if (Number.isInteger(k)) xs[i] = k; }",
        0,
        1,
    );
    assert_proven(
        "export function run(f: (x: unknown) => any): number { const zs: any[] = [f(1), f(2)]; let n = 0; for (let i = 0; i < zs.length; i++) { zs[i] = zs[i] - 1; n += 1; } return n; }\n",
        "run",
        2,
    );
}

/// How far a counter of a result list gets is how long a list can be, and no
/// less: a product of two such counters is no exact integer.
#[test]
fn product_of_result_counters_stays_a_number() {
    let text = optimized_function(
        "export function run(xs: number[]): number { let k = 0; let s = 0; for (let i = 0; i < xs.length; i++) { if (xs[i] > 1) { s = k * k; xs[k++] = s; } } return s; }\n",
        "run",
    );
    assert!(text.contains("user k: usize"), "{text}");
    assert!(text.contains("user s: Float"), "{text}");
}
