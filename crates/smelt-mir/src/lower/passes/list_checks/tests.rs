//! Where the list-check pass puts a check, read from the lowered MIR of small
//! TypeScript programs. What a check does at run time is pinned by the parity
//! fixtures in `smelt-transpiler`.

use std::collections::{HashMap, HashSet};

use smelt_frontend_ts::{HirCtx, to_hir};
use smelt_hir::FileId;

use crate::{format_compact, lower_hir, validate};

/// Fails the test with `message`.
fn fail(message: String) -> ! {
    std::panic::resume_unwind(Box::new(message))
}

/// The dump of `f`, declared with `body` over `xs: number[]`, and of nothing
/// else.
fn lowered(body: &str) -> String {
    lowered_after("function put(xs: unknown[]): void { xs.push('s') }", body)
}

/// [`lowered`], in a program that declares `other` instead of an `unknown[]`
/// parameter.
fn lowered_after(other: &str, body: &str) -> String {
    let source =
        format!("{other}\nfunction f(xs: number[], go: () => void): number {{\n{body}\n}}\n");
    let mut ctx = HirCtx::new();
    let hir = to_hir(&source, FileId(0), &mut ctx);
    assert!(hir.is_ok(), "HIR: {hir:?}");
    let mir = lower_hir(&ctx.krate).unwrap_or_else(|errors| fail(format!("MIR: {errors:?}")));
    assert_eq!(validate(&mir), Vec::new());
    let dump = format_compact(&mir);
    let start = dump
        .find("\nfn f ")
        .unwrap_or_else(|| fail(format!("no `f` in:\n{dump}")));
    dump[start..].to_owned()
}

/// How many list checks `dump` makes.
fn checks(dump: &str) -> usize {
    dump.matches("@list_check").count()
}

/// Whether some list check of `dump` runs again without the function being
/// called again: its block leads back to itself.
fn check_is_on_a_cycle(dump: &str) -> bool {
    let mut leads_to: HashMap<&str, HashSet<&str>> = HashMap::new();
    let mut checked = Vec::new();
    let mut block = "";
    for line in dump.lines().map(str::trim) {
        if let Some(label) = line
            .strip_suffix(':')
            .filter(|label| label.starts_with("bb"))
        {
            block = label;
            continue;
        }
        if line.contains("@list_check") {
            checked.push(block);
        }
        leads_to.entry(block).or_default().extend(
            line.split(|found: char| !found.is_ascii_alphanumeric())
                .filter(|word| word.starts_with("bb")),
        );
    }
    checked.into_iter().any(|start| {
        let mut seen = HashSet::new();
        let mut pending = vec![start];
        while let Some(from) = pending.pop() {
            for next in leads_to.get(from).into_iter().flatten() {
                if *next == start {
                    return true;
                }
                if seen.insert(*next) {
                    pending.push(*next);
                }
            }
        }
        false
    })
}

/// Outside a `try` a read throws through the call around it.
#[test]
fn a_read_outside_a_try_is_not_checked() {
    let dump = lowered("put(xs)\nreturn xs[0]");
    assert_eq!(checks(&dump), 0, "{dump}");
}

/// The list is checked where the `try` first reads all of it, and no more until
/// a call.
#[test]
fn a_checked_list_stays_settled_until_a_call() {
    let once = lowered(
        "try { put(xs); return xs.join('0').length + xs.join('1').length + xs.length } catch { return 0 }",
    );
    assert_eq!(checks(&once), 1, "{once}");
    let again = lowered(
        "try { const a = xs.join('0').length; go(); return a + xs.join('1').length } catch { return 0 }",
    );
    assert_eq!(checks(&again), 2, "{again}");
}

/// An operation that hands no element to code needs no check: a search for a
/// value of the list's own type, a reversal, a cut nobody reads.
#[test]
fn an_operation_that_hands_over_no_element_is_not_checked() {
    let dump = lowered(
        "const own: number[] = xs\ntry { put(xs); xs.reverse(); xs.splice(0, 1); xs.fill(2); return xs.indexOf(0) + xs.lastIndexOf(1) + (xs.includes(2) ? 1 : 0) + own.indexOf(own[0]) } catch { return 0 }",
    );
    assert_eq!(checks(&dump), 1, "only the read of `own[0]`: {dump}");
    assert_eq!(dump.matches(" unwind ").count(), 2, "and `put`: {dump}");
}

/// One that hands over some of them throws where it reaches the foreign one,
/// so it is itself what unwinds to the handler.
#[test]
fn an_operation_that_hands_over_single_elements_unwinds_itself() {
    for used in [
        "xs.find((x) => x > 1) ?? 0",
        "xs.some((x) => x > 1) ? 1 : 0",
        "xs.slice(0, 1).length",
        "xs.splice(0, 1).length",
        "xs.reduce((sum, x) => sum + x, 0)",
    ] {
        let dump = lowered(&format!(
            "try {{ put(xs); return {used} }} catch {{ return 0 }}"
        ));
        assert_eq!(checks(&dump), 0, "{used}: {dump}");
        assert_eq!(dump.matches(" unwind ").count(), 2, "{used}: {dump}");
    }
}

/// A check's throw goes to the handler of the statement it stands before.
#[test]
fn a_check_unwinds_to_its_own_handler() {
    let dump =
        lowered("try { try { put(xs); return xs[0] } catch { return xs[1] } } catch { return 0 }");
    let handlers: HashSet<&str> = dump
        .lines()
        .filter(|line| line.contains("@list_check"))
        .filter_map(|line| line.split(" unwind ").nth(1))
        .collect();
    assert_eq!(handlers.len(), 2, "{dump}");
}

/// The only call comes after the read, so only the back edge brings it there.
#[test]
fn a_call_later_in_a_loop_unsettles_its_first_read() {
    let dump = lowered(
        "let sum = 0\ntry { sum = xs.join('0').length; for (let i = 0; i < 3; i++) { sum += xs.join('1').length; go() } } catch { return 0 }\nreturn sum",
    );
    assert_eq!(checks(&dump), 2, "{dump}");
    let quiet = lowered(
        "let sum = 0\ntry { sum = xs.join('0').length; for (let i = 0; i < 3; i++) { sum += xs.join('1').length } } catch { return 0 }\nreturn sum",
    );
    assert_eq!(checks(&quiet), 1, "{quiet}");
}

/// An operation that runs a callback before the `try` is no call of the body,
/// and the callback can write any list.
#[test]
fn a_callback_before_the_try_unsettles_its_first_read() {
    let dump = lowered(
        "const a = xs.join('0').length;\n[1, 2].forEach(() => go())\ntry { return a + xs.join('0').length } catch { return 0 }",
    );
    assert_eq!(checks(&dump), 1, "{dump}");
    let quiet = lowered(
        "const a = xs.join('0').length\ntry { return a + xs.join('0').length } catch { return 0 }",
    );
    assert_eq!(checks(&quiet), 0, "{quiet}");
}

/// A store into an erased list can put any value in a typed one.
#[test]
fn an_erased_store_unsettles_every_list() {
    let dump = lowered(
        "const view: unknown[] = xs\ntry { const a = xs.join('0').length; view[0] = 's'; return a + xs.join('0').length } catch { return 0 }",
    );
    assert_eq!(checks(&dump), 2, "{dump}");
    let typed = lowered(
        "const other: number[] = xs\ntry { const a = xs.join('0').length; other[0] = 2; return a + xs.join('0').length } catch { return 0 }",
    );
    assert_eq!(checks(&typed), 1, "a typed store is not foreign:\n{typed}");
}

/// No other code can write a list the function hands to nothing.
#[test]
fn a_list_handed_to_nothing_is_not_checked() {
    let dump = lowered(
        "const own: number[] = [1]\ntry { go(); own.push(2); return own[0] + own.length } catch { return 0 }",
    );
    assert_eq!(checks(&dump), 0, "{dump}");
}

/// Comparing a list or handing it on reads no element of it.
#[test]
fn a_list_that_is_not_read_is_not_checked() {
    let dump = lowered(
        "const other: number[] = xs\ntry { put(xs); return xs === other ? 1 : 2 } catch { return 0 }",
    );
    assert_eq!(checks(&dump), 0, "{dump}");
}

/// Without a list of erased elements no write can be foreign, so a program that
/// has none is lowered as if there were no checks. A generic's `T[]` is one.
#[test]
fn a_program_without_erased_lists_has_no_check() {
    let body = "try { return xs[0] } catch { return 0 }";
    let without = lowered_after("function put(xs: number[]): void { xs.push(1) }", body);
    assert_eq!(checks(&without), 0, "{without}");
    let generic = lowered_after("function put<T>(xs: T[], x: T): void { xs.push(x) }", body);
    assert_eq!(checks(&generic), 1, "{generic}");
    assert_eq!(checks(&lowered(body)), 1);
}

/// A loop that runs no other code is checked once, where it is entered; a call
/// in its body brings the check back to every iteration.
#[test]
fn a_loop_without_a_call_is_checked_before_it() {
    let looped = |call: &str| {
        lowered(&format!(
            "let total = 0\ntry {{ for (let i = 0; xs.join(`${{i}}`).length >= 0; i++) {{ total += i; {call} }} }} catch {{ return -1 }}\nreturn total"
        ))
    };
    let quiet = looped("");
    assert_eq!(checks(&quiet), 1, "{quiet}");
    let calling = looped("go()");
    assert_eq!(checks(&calling), 1, "{calling}");
    // The check's block is on the loop only when a call is.
    assert!(!check_is_on_a_cycle(&quiet), "{quiet}");
    assert!(check_is_on_a_cycle(&calling), "{calling}");
}

/// Another element may be foreign, so a read of one is checked on its own.
#[test]
fn a_read_of_one_element_does_not_settle_the_list() {
    let dump = lowered("try { return xs[0] + xs[1] } catch { return 0 }");
    assert_eq!(checks(&dump), 2, "{dump}");
    let settled = lowered("try { return xs.join('1').length + xs[1] } catch { return 0 }");
    assert_eq!(checks(&settled), 1, "{settled}");
}

/// The length, a push, a store and a test for `undefined` look at no element.
#[test]
fn a_use_that_looks_at_no_element_is_not_checked() {
    let dump = lowered(
        "try { put(xs); xs.push(1); xs[0] = 2; xs.length = 1; xs.pop(); return xs.length } catch { return 0 }",
    );
    assert_eq!(checks(&dump), 0, "{dump}");
    let guarded = |lowering: &str| {
        lowering
            .lines()
            .any(|line| line.contains("@callback_op") && line.contains(" unwind "))
    };
    assert!(!guarded(&dump), "nobody reads what `pop` answers:\n{dump}");
    let optional = lowered(
        "const ys: number[] | undefined = xs.length > 9 ? undefined : xs;\n\
         try { put(xs); return ys?.length ?? 0 } catch { return 0 }",
    );
    assert!(optional.contains("== none"), "{optional}");
    assert_eq!(checks(&optional), 0, "{optional}");
    let used = lowered("try { put(xs); return xs.pop() ?? 0 } catch { return 0 }");
    assert!(guarded(&used), "{used}");
}

/// The two classes the typed pairs below are lists of.
const PAIR: &str = "class Animal { name = 'a' }\nclass Dog extends Animal { tricks = 1 }\n\
    function add(xs: Animal[]): void { xs.push(new Animal()) }\n\
    function g(dogs: Dog[]): void { add(dogs) }";

/// A list of one element type that meets another somewhere can be given a value
/// it cannot hold with nothing erased, and a `number[]` beside it cannot.
#[test]
fn only_the_lists_of_a_typed_pair_are_checked() {
    let read = |list: &str| {
        lowered_after(
            PAIR,
            &format!(
                "const dogs: Dog[] = [new Dog()]\nadd(dogs)\ntry {{ go(); return {list} }} catch {{ return 0 }}"
            ),
        )
    };
    let dogs = read("dogs[0].tricks");
    assert_eq!(checks(&dogs), 1, "{dogs}");
    let numbers = read("xs[0]");
    assert_eq!(checks(&numbers), 0, "{numbers}");
}
