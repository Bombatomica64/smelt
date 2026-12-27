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
//! * A field that code without types can write (`crate::untyped_fields`) keeps
//!   the second way, and so does a static one; a field of another class does not.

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

/// The body of `name` where classes keep functions that count nothing in their
/// fields, and `source` says what else is done with them.
fn field_call_in(name: &str, source: &str) -> String {
    let program = format!(
        r"
function counts(...given: (string | number | undefined)[]): number {{ return given.length; }}
type Say = (text: string, times?: number) => string | number;
export const known: Say[] = [counts];
export class Base {{ say: Say = (text, times) => text + String(times); }}
export class Below extends Base {{ mark = 1; }}
export class Apart {{ tell: Say = (text, times) => text + String(times); }}
export class Tools {{ static speak: Say = (text, times) => text + String(times); }}
export function based(one: Base): string | number {{ return one.say('a'); }}
export function apart(one: Apart): string | number {{ return one.tell('a'); }}
export function fixed(): string | number {{ return Tools.speak('a'); }}
{source}
"
    );
    rust_fn(&source_for(&program), name)
}

#[test]
fn a_field_written_with_types_alone_keeps_the_plain_call() {
    for name in ["based", "apart", "fixed"] {
        let body = field_call_in(
            name,
            "export function run(one: Base): void { one.say = (text) => text; }",
        );
        assert!(!body.contains(SECOND_WAY), "{body}");
    }
}

#[test]
fn a_field_that_an_erased_view_can_write_may_hold_any_function() {
    let ways = [
        "export function run(one: Base, said: Record<string, any>): void { Object.assign(one, said); }",
        // What is written is an object of the class below.
        "export function run(one: Below, key: string): void { const view: any = one; view[key] = counts; }",
        // Or one that a record type without the field shows.
        "export interface Marked { mark: number }
export function show(one: Below): Marked { return one; }
export function run(one: Marked): unknown { return one; }",
    ];
    for way in ways {
        let based = field_call_in("based", way);
        assert!(based.contains(SECOND_WAY), "{way}\n{based}");
        let apart = field_call_in("apart", way);
        assert!(!apart.contains(SECOND_WAY), "{way}\n{apart}");
        let fixed = field_call_in("fixed", way);
        assert!(!fixed.contains(SECOND_WAY), "{way}\n{fixed}");
    }
}

#[test]
fn a_static_field_of_a_class_used_as_a_value_may_hold_any_function() {
    let body = field_call_in(
        "fixed",
        "export function run(): unknown { const all: unknown = Tools; return all; }",
    );
    assert!(body.contains(SECOND_WAY), "{body}");
}

/// `this` in a method of the base is an instance of the class below, and no
/// conversion says so.
#[test]
fn a_base_that_writes_itself_without_types_writes_the_fields_below() {
    let body = field_call_in(
        "lower",
        "export class Writer { put(key: string): void { const view: any = this; view[key] = counts; } }
export class Lower extends Writer { hum: Say = (text, times) => text + String(times); }
export function lower(one: Lower): string | number { return one.hum('a'); }",
    );
    assert!(body.contains(SECOND_WAY), "{body}");
}

#[test]
fn a_computed_key_writes_every_field_of_the_type() {
    let body = field_call_in(
        "paired",
        "export class Pair { hum: Say = (text) => text; buzz: Say = (text) => text; }
export function paired(one: Pair): string | number { return one.hum('a'); }
export function run(one: Pair, key: 'hum' | 'buzz', said: Say): void { one[key] = said; }",
    );
    assert!(body.contains(SECOND_WAY), "{body}");
}

#[test]
fn a_literal_stores_into_the_field_of_its_name() {
    let body = field_call_in(
        "based",
        "export const made: Base = { say: counts };\nexport const ran = based(made);",
    );
    assert!(body.contains(SECOND_WAY), "{body}");
}

/// The one call that omits an argument is of a method: nothing else asks for
/// the whole function.
#[test]
fn a_method_kept_in_a_slot_is_called_whole() {
    let body = rust_fn(
        &source_for(
            r"
export class Base { say(text: string, times?: number): number { return times ?? -1; } twice(): number { return this.say('a') * 2; } }
export class Other extends Base { override say(...all: (string | number | undefined)[]): number { return all.length; } }
export const ran = new Other().twice();
",
        ),
        "twice",
    );
    assert!(body.contains(SECOND_WAY), "{body}");
}

#[test]
fn a_call_that_answers_nothing_keeps_its_arguments_counted() {
    let body = rust_fn(
        &source_for(
            r"
export class Base { note(text: string, times?: number): void { console.log(text, times); } loud(): void { this.note('a'); } }
export class Other extends Base { override note(...all: (string | number | undefined)[]): void { console.log(all.length); } }
export const other = new Other();
other.loud();
",
        ),
        "loud",
    );
    assert!(body.contains(SECOND_WAY), "{body}");
}
