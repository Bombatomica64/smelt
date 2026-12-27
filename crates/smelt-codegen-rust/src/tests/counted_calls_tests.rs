//! Calls that may reach a function which counts its arguments
//! (`emitter/counted_calls.rs`).
//!
//! Requirements:
//!
//! * A call that omits an argument has a second way, through the whole
//!   function, only where the function it calls can be one that counts.
//! * What a variable, a getter or a called function can hold is read from what
//!   the program writes there: one function that does not count, beside one of
//!   the same type that does, keeps the plain call.

use super::*;

/// The text that looks for the whole function of a call.
const SECOND_WAY: &str = "smelt_whole_function_at(";

/// The body of `name` in the program where `counts` has the same type as every
/// function `source` calls.
fn call_in(name: &str, source: &str) -> String {
    let program = format!(
        r"
function counts(...given: unknown[]): number {{ return given.length; }}
type Say = (text: string, times?: number) => unknown;
export const held: Say = counts;
export const known: Say[] = [counts];
{source}
"
    );
    rust_fn(&source_for(&program), name)
}

#[test]
fn a_parameter_may_hold_a_function_that_counts() {
    let body = call_in(
        "run",
        "export function run(say: Say): unknown { return say('a'); }\nexport const ran = run(held);",
    );
    assert!(body.contains(SECOND_WAY), "{body}");
}

#[test]
fn a_variable_written_once_holds_what_it_is_given() {
    let body = call_in(
        "run",
        "export function run(): unknown { const say: Say = (text, times) => text + String(times); return say('a'); }",
    );
    assert!(!body.contains(SECOND_WAY), "{body}");
}

#[test]
fn a_getter_answers_the_function_it_makes() {
    let body = call_in(
        "run",
        "class Context { #end = '!'; get say(): Say { return (text, times) => text + this.#end + String(times); } }
export function run(): unknown { const context = new Context(); return context.say('a'); }",
    );
    assert!(!body.contains(SECOND_WAY), "{body}");
}

#[test]
fn a_function_answers_the_function_it_makes() {
    let body = call_in(
        "run",
        "function make(end: string): Say { return (text, times) => text + end + String(times); }
export function run(): unknown { const say = make('!'); return say('a'); }",
    );
    assert!(!body.contains(SECOND_WAY), "{body}");
}

#[test]
fn a_getter_that_answers_a_stored_function_may_count() {
    let body = call_in(
        "run",
        "class Context { constructor(private kept: Say) {} get say(): Say { return this.kept; } }
export function run(): unknown { const context = new Context(held); return context.say('a'); }",
    );
    assert!(body.contains(SECOND_WAY), "{body}");
}
