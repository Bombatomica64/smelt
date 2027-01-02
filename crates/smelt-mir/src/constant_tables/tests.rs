//! Which module tables are a `match`.

use super::ConstantTables;
use crate::testing::{fail, optimized};

/// The names of the globals of `source` that are constant tables, as MIR spells them.
fn tables(source: &str) -> Vec<String> {
    let mir = optimized(source);
    let tables = ConstantTables::of(&mir);
    (0_u32..)
        .zip(&mir.globals)
        .filter(|(index, _)| tables.get(*index).is_some())
        .filter_map(|(_, global)| mir.symbols.get(global.name))
        .map(|name| name.rsplit("__").next().unwrap_or(name).to_owned())
        .collect()
}

/// The shared cases of `proofs/cases/constants.json`, which `AnTT` runs on its model.
#[test]
fn a_table_is_a_match_where_it_is_only_asked() {
    #[derive(serde::Deserialize)]
    struct Case {
        name: String,
        uses: Vec<String>,
        answer: String,
    }
    #[derive(serde::Deserialize)]
    struct Cases {
        cases: Vec<Case>,
    }
    let cases: Cases =
        serde_json::from_str(include_str!("../../../../proofs/cases/constants.json"))
            .unwrap_or_else(|error| fail(error.to_string()));
    assert!(!cases.cases.is_empty());
    for case in cases.cases {
        let uses: String = case
            .uses
            .iter()
            .map(|used| match used.as_str() {
                "asks" => "sum += TABLE[key] ?? 0;",
                "shares" => "seen.push(TABLE);",
                "writes" => "TABLE[key] = 1;",
                "other_written" => "const other: Record<string, number> = { b: 2 }; other[key] = 3; seen.push(other);",
                other => fail(format!("no use `{other}`")),
            })
            .collect();
        let source = format!(
            "const TABLE: Record<string, number> = {{ a: 1, b: 2 }};\n\
             const seen: Record<string, number>[] = [];\n\
             export function f(key: string): number {{ let sum = 0; {uses} return sum; }}\n"
        );
        assert_eq!(
            tables(&source) == ["table"],
            case.answer == "match",
            "{}",
            case.name
        );
    }
}

/// Every kind of container, and each way to ask it.
#[test]
fn each_lookup_keeps_a_table() {
    let source = r#"
const BY_NAME: Record<string, string> = { a: "1", b: "2" };
const BY_CODE = new Map<number, string>([[200, "OK"], [404, "Not Found"]]);
const WORDS = new Set<string>(["if", "else"]);
export function f(name: string, code: number): boolean {
  return (BY_NAME[name] ?? "") === (BY_CODE.get(code) ?? "") || WORDS.has(name) || BY_CODE.has(code) || name in BY_NAME;
}
"#;
    assert_eq!(tables(source), ["by_name", "by_code", "words"]);
}

/// A negative number is a constant too, as a key and as a value.
#[test]
fn negative_numbers_are_constants() {
    let source = "const SIGNS = new Map<number, number>([[-1, -0.5], [1, 0.5]]);\n\
                  export function f(n: number): number { return SIGNS.get(n) ?? 0; }\n";
    assert_eq!(tables(source), ["signs"]);
}

/// A table is a `match` only up to the size where that is as fast as the container: fewer
/// numbers far apart than numbers close together.
#[test]
fn a_large_table_keeps_the_container() {
    let of_texts = |count: usize| {
        let entries: Vec<String> = (0..count).map(|n| format!("k{n}: {n}")).collect();
        let listed = entries.join(", ");
        format!(
            "const TABLE: Record<string, number> = {{ {listed} }};\n\
             export function f(key: string): number {{ return TABLE[key] ?? 0; }}\n"
        )
    };
    let of_numbers = |count: usize, step: usize| {
        let keys = (0..).step_by(step).take(count);
        let entries: Vec<String> = keys.map(|key: usize| format!("[{key}, 1]")).collect();
        let listed = entries.join(", ");
        format!(
            "const TABLE = new Map<number, number>([{listed}]);\n\
             export function f(key: number): number {{ return TABLE.get(key) ?? 0; }}\n"
        )
    };
    for (source, is_match) in [
        (of_texts(200), true),
        (of_texts(201), false),
        (of_numbers(300, 8), true),
        (of_numbers(300, 9), false),
        (of_numbers(8, 1000), true),
        (of_numbers(9, 1000), false),
    ] {
        assert_eq!(tables(&source) == ["table"], is_match, "{source}");
    }
}

/// A local that is one table or the other keeps the container of both.
#[test]
fn a_local_of_two_tables_keeps_both() {
    for other in ["{ a: 2 }", "{ a: Math.random() }"] {
        for (first, second) in [("LOW", "HIGH"), ("HIGH", "LOW")] {
            let source = format!(
                "const LOW: Record<string, number> = {{ a: 1 }};\n\
                 const HIGH: Record<string, number> = {other};\n\
                 export function f(high: boolean, key: string): number {{\n\
                   let table = {first};\n\
                   if (high) {{ table = {second}; }}\n\
                   return table[key] ?? 0;\n\
                 }}\n"
            );
            assert_eq!(tables(&source), Vec::<String>::new(), "{source}");
        }
    }
}

/// A use that is no lookup keeps the container.
#[test]
fn any_other_use_keeps_the_container() {
    let asked = "const TABLE: Record<string, number> = { a: 1 };\n\
                 export function f(key: string): number { return TABLE[key] ?? 0; }\n";
    assert_eq!(tables(asked), ["table"]);
    for used in [
        "return Object.keys(TABLE).length;",
        "let n = 0; for (const k in TABLE) n += TABLE[k] ?? 0; return n;",
        "delete TABLE[key]; return 0;",
        "return given(TABLE);",
        "const all: any = TABLE; all[key] = 5; return TABLE[key] ?? 0;",
        "const t = TABLE; return [1].map((n) => (t[key] = n)).length;",
        "return ({ ...TABLE })[key] ?? 0;",
        "return TABLE === other ? 1 : 0;",
    ] {
        let source = format!(
            "const TABLE: Record<string, number> = {{ a: 1 }};\n\
             let other: Record<string, number> = {{}};\n\
             export function given(t: Record<string, number>): number {{ t.z = 1; return 1; }}\n\
             export function f(key: string): number {{ {used} }}\n"
        );
        assert!(!tables(&source).contains(&"table".to_owned()), "{used}");
    }
}

/// An initializer that does more than list constants runs where it stands.
#[test]
fn a_computed_entry_keeps_the_container() {
    for init in ["{ a: read() }", "{ a: 1, b: Number(\"2\") }", "{}"] {
        let source = format!(
            "function read(): number {{ console.log(\"read\"); return 1; }}\n\
             const TABLE: Record<string, number> = {init};\n\
             export function f(key: string): number {{ return (TABLE[key] ?? 0) + read(); }}\n"
        );
        assert_eq!(tables(&source), Vec::<String>::new(), "{init}");
    }
}

/// A key that is no whole number has no arm to be found by.
#[test]
fn a_fraction_as_a_key_keeps_the_container() {
    let source = "const HALVES = new Map<number, string>([[0.5, \"half\"], [1, \"one\"]]);\n\
                  export function f(n: number): string { return HALVES.get(n) ?? \"\"; }\n";
    assert_eq!(tables(source), Vec::<String>::new());
}
