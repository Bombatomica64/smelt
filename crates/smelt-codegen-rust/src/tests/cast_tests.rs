//! `value as T` of an erased value: what each use reads, and how often it is converted.
//!
//! The outputs are pinned by the `cast_to_*` Node-parity fixtures.

use super::{rust_fn, source_for};

/// How often `fragment` is in the function `name` of `ts`.
fn count(ts: &str, name: &str, fragment: &str) -> usize {
    rust_fn(&source_for(ts), name).matches(fragment).count()
}

/// A `const` read as text twice in a row is converted once.
#[test]
fn a_constant_read_as_text_twice_is_converted_once() {
    let ts = "export function f(value: unknown): string {\n\
              const name = value as string;\n\
              return `${name.trim()}` + label(name);\n}\n\
              function label(name: string): string { return name + name; }\n\
              export function g(value: unknown): string {\n\
              const name = value as string;\n  return label(name) + label(name);\n}\n";
    let source = source_for(ts);
    assert_eq!(
        rust_fn(&source, "f").matches("smelt_untyped_text(").count(),
        1
    );
    let both = rust_fn(&source, "g");
    assert_eq!(both.matches("smelt_untyped_text(").count(), 1, "{both}");
}

/// The declaration converts nothing: a value that is no string throws at the first read
/// that needs one, which a loop, a closure or a branch may never get to.
#[test]
fn a_constant_is_converted_where_it_is_read() {
    let ts = "function take(name: string): number { return name.length; }\n\
              export function f(value: unknown, n: number): number {\n\
              const name = value as string;\n  let sum = 0;\n\
              for (let i = 0; i < n; i++) sum += take(name);\n  return sum;\n}\n\
              export function g(value: unknown, xs: number[]): number[] {\n\
              const name = value as string;\n  return xs.map((x) => x + take(name));\n}\n\
              export function h(value: unknown, some: boolean): number {\n\
              const name = value as string;\n  if (some) return 0;\n\
              return take(name) + take(name);\n}\n";
    let source = source_for(ts);
    for (name, gate) in [("f", "loop {"), ("g", "move |"), ("h", "if some {")] {
        let body = rust_fn(&source, name);
        let (before, after) = body
            .split_once(gate)
            .unwrap_or_else(|| panic!("no `{gate}` in {body}"));
        assert!(!before.contains("smelt_untyped_text("), "{body}");
        assert_eq!(after.matches("smelt_untyped_text(").count(), 1, "{body}");
    }
}

/// One read that shows the value as it is keeps it in the variable.
#[test]
fn a_constant_that_is_shown_holds_the_value() {
    let ts = "export function f(value: unknown): string {\n\
              const name = value as string;\n\
              return name === null ? \"none\" : typeof name;\n}\n";
    let body = rust_fn(&source_for(ts), "f");
    assert!(!body.contains("smelt_untyped_text("), "{body}");
    assert!(body.contains("smelt_typeof("), "{body}");
}

/// Reads that need the text beside one that shows the value leave it as it is.
#[test]
fn a_constant_that_is_shown_and_converted_holds_the_value() {
    let ts = "export function f(value: unknown): string {\n\
              const name = value as string;\n\
              const held: string[] = [name];\n\
              return typeof name + held[0];\n}\n";
    let body = rust_fn(&source_for(ts), "f");
    assert!(body.contains("smelt_typeof(&value)"), "{body}");
    assert!(body.contains("smelt_untyped_text("), "{body}");
}

/// Two casts of one variable in a row are converted once, and again after a write.
#[test]
fn a_cast_repeated_is_converted_once() {
    let twice = "return (value as string).indexOf(\"a\") + (value as string).indexOf(\"b\");";
    let of = |body: &str| {
        count(
            &format!("export function f(value: unknown): number {{\n{body}\n}}\n"),
            "f",
            "smelt_untyped_text(",
        )
    };
    assert_eq!(of(twice), 1);
    assert_eq!(
        of("const first = (value as string).indexOf(\"a\");\n\
            value = JSON.parse(\"1\");\n\
            return first + (value as string).indexOf(\"b\");"),
        2
    );
}

/// Arithmetic converts the value itself, as JavaScript does.
#[test]
fn arithmetic_converts_what_is_cast() {
    let ts = "export function f(value: unknown): number { return (value as number) * 2; }\n";
    let body = rust_fn(&source_for(ts), "f");
    assert!(body.contains("smelt_unknown_to_number("), "{body}");
}

/// A cast of a value that has a static type costs nothing.
#[test]
fn a_cast_of_a_typed_value_is_no_code() {
    let ts = "export function f(name: string): number { return (name as string).length; }\n\
              export function g(name: string): number { return name.length; }\n";
    let source = source_for(ts);
    assert_eq!(
        rust_fn(&source, "f").replace("fn f(", "fn g("),
        rust_fn(&source, "g")
    );
}

/// An object whose conversion to a number writes the list that `f` is walking.
const WRITING: &str = "const kept: Record<string, unknown>[] = [];\n\
    kept.push({ size: { valueOf(): number { kept.push({}); return 1; } } });\n\
    f(kept);\n";

/// Whether a loop that adds up `what` of each entry walks the list in place, in a program
/// that also has `beside`.
fn walks_in_place(what: &str, beside: &str) -> bool {
    let ts = format!(
        "export function f(entries: Record<string, unknown>[]): number {{\n\
         let sum = 0;\n\
         for (const entry of entries) sum += {what};\n\
         return sum;\n}}\n{beside}"
    );
    rust_fn(&source_for(&ts), "f").contains("entries.borrow().iter()")
}

/// A number made of an entry runs code of the program only where an object of it converts
/// itself, and that code could change the list.
#[test]
fn a_number_made_in_a_loop_keeps_the_list_borrowed() {
    let number = "(entry.size as number) * 2";
    assert!(walks_in_place(number, ""));
    assert!(!walks_in_place(number, WRITING));
}

/// A test of an entry runs none, in any JavaScript program.
#[test]
fn a_test_in_a_loop_keeps_the_list_borrowed() {
    let test = "(entry.live as boolean) ? 1 : 2";
    assert!(walks_in_place(test, ""));
    assert!(walks_in_place(test, WRITING));
}

/// A cast that is stored or passed on throws for no value: JavaScript looks at none.
#[test]
fn a_cast_handed_on_is_not_checked() {
    let ts = "type Data = Record<string, unknown>;\n\
              export function f(value: unknown, form: Data, key: string): number {\n\
              const out: Record<string, Data> = {};\n\
              out[\"a\"] = value as Data;\n\
              let nested = form;\n  nested = nested[key] as unknown as Data;\n\
              return Object.keys(nested).length;\n}\n";
    let body = rust_fn(&source_for(ts), "f");
    assert!(!body.contains("where a value is required"), "{body}");
}

/// A slot that takes any value is handed the value under the cast of an arrow, and one
/// that takes a string a string.
#[test]
fn an_arrow_answers_the_value_under_its_cast() {
    let of = |slot: &str| {
        count(
            &format!(
                "function run(make: () => {slot}): void {{ console.log(make()); }}\n\
                 export function f(value: unknown): void {{ run(() => value as string); }}\n"
            ),
            "f",
            "smelt_untyped_text(",
        )
    };
    assert_eq!(of("unknown"), 0);
    assert_eq!(of("string"), 1);
}
