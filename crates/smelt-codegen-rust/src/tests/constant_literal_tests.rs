//! Large list, set and dictionary literals of constants (`emitter::constant_literal`).

use super::*;

/// `count` entries, each written by `entry`, as the body of a literal.
fn listed(count: usize, entry: impl Fn(usize) -> String) -> String {
    (0..count).map(entry).collect::<Vec<_>>().join(", ")
}

/// Sixteen entries are written one by one, as before, and seventeen are an array.
#[test]
fn a_literal_of_more_than_sixteen_constants_is_an_array() {
    let program = |count| {
        source_for(&format!(
            "export function texts(): string[] {{ return [{}]; }}",
            listed(count, |index| format!("\"t{index}\""))
        ))
    };
    let short = rust_fn(&program(16), "texts");
    assert!(!short.contains("SMELT_ENTRIES"), "{short}");
    assert_eq!(short.matches("smelt_text!(").count(), 16, "{short}");
    let long = rust_fn(&program(17), "texts");
    assert!(
        long.contains("static SMELT_ENTRIES: [&str; 17] = [\"t0\", \"t1\","),
        "{long}"
    );
    assert!(
        long.contains(".iter().cloned()"),
        "the texts are shared: {long}"
    );
}

/// The code of a large literal does not grow with its entries: the time `rustc` needs for
/// one piece of code per entry grows with the square of their number.
#[test]
fn a_large_literal_has_no_code_per_entry() {
    for (name, ty, entry) in [
        ("list", "string[]", "\"t@\""),
        ("record", "Record<string, number>", "t@: @"),
        ("keyed", "Record<number, string>", "@: \"t@\""),
    ] {
        let program = |count: usize| {
            let entries = listed(count, |index| entry.replace('@', &index.to_string()));
            let literal = if ty.ends_with("[]") {
                format!("[{entries}]")
            } else {
                format!("{{ {entries} }}")
            };
            let source = source_for(&format!(
                "export function {name}(): {ty} {{ return {literal}; }}"
            ));
            rust_fn(&source, name)
        };
        let calls = |text: &str| text.matches('(').count() + text.matches('!').count();
        let few = program(20);
        let more = program(200);
        // A pair in the array has a parenthesis of its own.
        let pairs = if ty.ends_with("[]") { 0 } else { 180 };
        assert_eq!(calls(&more), calls(&few) + pairs, "{name}: {more}");
        assert!(!more.contains("smelt_text!"), "{name}: {more}");
    }
}

/// Numbers need nothing kept between two evaluations, and a Python text is copied by each.
#[test]
fn only_javascript_texts_are_kept() {
    let numbers_program = source_for(&format!(
        "export function numbers(): number[] {{ return [{}]; }}",
        listed(20, |index| index.to_string())
    ));
    let numbers = rust_fn(&numbers_program, "numbers");
    assert!(
        numbers.contains("SmeltList::from_iter({ static SMELT_ENTRIES: [f64; 20] = [0.0, 1.0,"),
        "{numbers}"
    );
    assert!(
        numbers.contains("SMELT_ENTRIES.iter().copied() })"),
        "{numbers}"
    );
    let signed_program = source_for(&format!(
        "export function numbers(): number[] {{ return [{}, -0]; }}",
        listed(20, |index| format!("-{}", index + 1))
    ));
    let signed = rust_fn(&signed_program, "numbers");
    assert!(
        signed.contains("[f64; 21] = [-1.0, -2.0,") && signed.contains("-20.0, -0.0];"),
        "a negative number is a constant: {signed}"
    );
    let python_program = source_for_py(&format!(
        "def table() -> dict[str, int]:\n    return {{{}}}\n",
        listed(20, |index| format!("\"t{index}\": {index}"))
    ));
    let python = rust_fn(&python_program, "table");
    assert!(
        python.contains("static SMELT_ENTRIES: [(&str, i64); 20] = [(\"t0\", 0),"),
        "{python}"
    );
    assert!(
        python.contains("(smelt_part_0.to_owned(), SmeltPyInt::Small(smelt_part_1))"),
        "{python}"
    );
    assert!(!python.contains("SMELT_BUILT"), "{python}");
}

/// A computed entry, or one of another type than the others, is written in its place.
#[test]
fn a_literal_with_a_computed_entry_is_written_out() {
    let source = source_for(&format!(
        "export function texts(extra: string): string[] {{ return [{}, extra]; }}
         export function unions(): (string | number)[] {{ return [{}, 1]; }}",
        listed(20, |index| format!("\"t{index}\"")),
        listed(20, |index| format!("\"t{index}\"")),
    ));
    assert!(!source.contains("SMELT_ENTRIES"), "{source}");
}
