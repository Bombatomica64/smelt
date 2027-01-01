//! The inferred result of a generic function (`smelt-frontend-ts`,
//! `lowering/inferred_results.rs`) is the one that would be written there.

use std::fs;

use crate::common::{TempProject, TestResult, ensure, ensure_eq, smelt, utf8_path};

/// Generic functions, each as what stands before its result type, the type, and the rest.
const FUNCTIONS: [(&str, &str, &str); 5] = [
    (
        "function pair<A, B>(a: A, b: B)",
        ": { a: A; b: B }",
        " { return { a, b }; }",
    ),
    (
        "function cell<A>(a: A)",
        ": { items: A[]; get: () => A; by: Map<string, A> }",
        " { return { items: [a], get: () => a, by: new Map([[\"k\", a]]) }; }",
    ),
    (
        "const swap = <A, B>(p: { a: A; b: B })",
        ": { b: B; a: A }",
        " => ({ b: p.b, a: p.a });",
    ),
    (
        "class Box<T> { kept: T[] = []; add<U>(item: T, other: U)",
        ": { item: T; other: U; size: number }",
        " { this.kept.push(item); return { item, other, size: this.kept.length }; } }",
    ),
    (
        "function counted<T>(items: T[])",
        ": { count: number; items: T[] }",
        " { return { count: items.length, items }; }",
    ),
];

/// What calls them.
const USES: &str = r#"
console.log(pair(1, "x"), pair([1], true).a, cell(2).items.join(), cell("s").by.get("k"));
console.log(swap(pair(1, "y")), new Box<number>().add(3, "o"), counted([1, 2]).count);
export {};
"#;

/// The Rust of the program `source`.
fn generated(source: &str) -> TestResult<String> {
    let project = TempProject::new()?;
    let root = project.path();
    fs::create_dir_all(root.join("src"))?;
    fs::write(
        root.join("Smelt.toml"),
        "[project]\nname = \"inferred\"\nversion = \"0.1.0\"\n\n[sources]\nentries = [\"src/main.ts\"]\n\n\
         [output]\ntarget = \"./dist\"\ncrate-name = \"inferred\"\nbuild = false\n",
    )?;
    fs::write(root.join("src/main.ts"), source)?;
    let manifest = utf8_path(&root.join("Smelt.toml"))?;
    smelt(&["--manifest-path", &manifest, "build"])?;
    let mut files: Vec<_> = fs::read_dir(root.join("dist/src"))?
        .map(|entry| entry.map(|found| found.path()))
        .collect::<Result<_, _>>()?;
    files.sort();
    let texts: Vec<_> = files
        .iter()
        .map(fs::read_to_string)
        .collect::<Result<_, _>>()?;
    Ok(texts.concat())
}

/// Requirement: with the result types written and without them, the Rust is the same.
#[test]
fn an_inferred_generic_result_gives_the_rust_of_the_written_one() -> TestResult {
    let program = |written: bool| {
        let functions = FUNCTIONS.map(|(head, result, rest)| {
            format!("{head}{}{rest}\n", if written { result } else { "" })
        });
        functions.concat() + USES
    };
    ensure_eq(
        &generated(&program(false))?,
        &generated(&program(true))?,
        "the two spellings give different Rust",
    )
}

/// Requirement: more calls at the same types emit no more functions or structs.
#[test]
fn calls_at_one_type_add_no_instance() -> TestResult {
    let program = |calls: usize| -> String {
        let used: String = (0..calls)
            .map(|call| format!("console.log(pair({call}, \"x\").a);\n"))
            .collect();
        format!("function pair<A, B>(a: A, b: B) {{ return {{ a, b }}; }}\n{used}export {{}};\n")
    };
    let items = |rust: &str| {
        let starts = ["fn ", "pub(crate) fn ", "struct ", "pub struct ", "impl"];
        rust.lines()
            .filter(|line| starts.iter().any(|start| line.starts_with(start)))
            .count()
    };
    let (one, many) = (generated(&program(1))?, generated(&program(8))?);
    ensure(
        one.contains("fn pair<A: "),
        "the function is no longer generic",
    )?;
    ensure_eq(&items(&many), &items(&one), "calls add items")
}
