//! Typed reads, inside a `try`, of a property that holds another type's value.
//!
//! TypeScript lets a wider view put a string into a `number` property, and the
//! generated program throws a `TypeError` where that property is then read as a
//! number (`smelt_codegen_rust::stray_storage`). The `try` around the read has to
//! catch it (`smelt_mir::stray_properties`), wherever in the block it is.
//!
//! Node hands the string on instead, so these programs are not parity fixtures.
//! Each runs its functions twice: on an untouched object, where a read answers the
//! number as Node does, and on one a view wrote, where it is the throw.

use std::{fs, path::Path};

use crate::common::{
    TempProject, TestResult, cargo_run_manifest, ensure, ensure_eq, generated_fn, smelt_in,
};

/// Builds and runs the fixture `name`, checks it prints `expected` and answers
/// the generated Rust of its module.
fn generated(name: &str, expected: &str) -> TestResult<String> {
    let temp = TempProject::new()?;
    let root = temp.path();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/stray-reads")
        .join(format!("{name}.ts"));
    fs::create_dir_all(root.join("src"))?;
    fs::copy(fixture, root.join("src/main.ts"))?;
    fs::write(
        root.join("Smelt.toml"),
        "[project]\nname = \"reads\"\nversion = \"0.1.0\"\n\n[sources]\nentries = [\"src/main.ts\"]\nroots = [\"src\"]\n\n\
         [output]\ntarget = \"dist\"\ncrate-name = \"reads\"\nkind = \"program\"\nbuild = false\n",
    )?;
    smelt_in(root, &["build"])?;
    let output = cargo_run_manifest(&root.join("dist/Cargo.toml"))?;
    ensure_eq(&output, &expected.to_owned(), format!("{name}: output"))?;
    let mut program = String::new();
    for file in fs::read_dir(root.join("dist/src"))? {
        let path = file?.path();
        if path.extension().is_some_and(|extension| extension == "rs") {
            program.push_str(&fs::read_to_string(path)?);
        }
    }
    Ok(program)
}

/// Behaviour: a read in a declaration, `return`, condition, argument, assignment
/// or loop is caught, and so is one through another view, a list, a record, `?.`,
/// a closure or destructuring, past a `finally`, in a generator and after an
/// `await`; a list element too. What ran before the read stays done.
///
/// Type preservation, on the same source: the checked read answers a number, and
/// a `try` that reads no such property is not guarded.
#[test]
fn a_try_catches_a_read_of_another_types_value() -> TestResult {
    let program = generated("statements", STATEMENTS)?;
    for name in ["added", "returned", "stored"] {
        let function = generated_fn(&program, name)?;
        ensure(
            function.contains("catch_unwind") && !function.contains("SmeltUnknown"),
            format!("`{name}` reads a number under its `try`:\n{function}"),
        )?;
    }
    let tag = generated_fn(&program, "tagged")?;
    ensure(
        !tag.contains("catch_unwind"),
        format!("a property no view widens is read as it is:\n{tag}"),
    )
}

/// Behaviour: the read is caught as part of a spread, a `structuredClone`, a union
/// of records, `+=`, `++`, a conditional, an index, a literal, a `throw` and a
/// method of a class or its subclass. JSON writes the string.
#[test]
fn a_try_catches_an_operation_that_reads_one() -> TestResult {
    generated("operations", OPERATIONS).map(drop)
}

/// Behaviour: a dictionary view of the object throws as its own property does,
/// where one value is read (`d.a`, `d[k]`, `d.a ?? 0`, `+=`) and where every
/// value is (`Object.values`, `Object.entries`, a spread or `Object.assign` into
/// a dictionary of the same type). Its keys, its other properties and JSON answer
/// as Node does, and a typed write puts the property right.
#[test]
fn a_dictionary_view_throws_for_another_types_value() -> TestResult {
    generated(
        "dictionaries",
        include_str!("../fixtures/stray-reads/dictionaries.txt"),
    )
    .map(drop)
}

/// Behaviour: a number, a boolean and `null` read as `string` throw too, though
/// Node prints most of these programs (`7!`, `none`): the answer is the one the
/// typed property gives. A dictionary that admits the value reads it.
#[test]
fn a_text_dictionary_throws_for_what_node_would_print() -> TestResult {
    generated(
        "dictionary_texts",
        include_str!("../fixtures/stray-reads/dictionary_texts.txt"),
    )
    .map(drop)
}

/// Behaviour: a `try` catches such a read in its own body, a read of every value
/// included.
///
/// Type preservation, on the same source: the values are read as numbers.
#[test]
fn a_try_catches_a_dictionary_views_read() -> TestResult {
    let program = generated(
        "dictionary_tries",
        include_str!("../fixtures/stray-reads/dictionary_tries.txt"),
    )?;
    let values = generated_fn(&program, "values")?;
    ensure(
        values.contains("catch_unwind") && !values.contains("SmeltUnknown"),
        format!("`values` reads numbers under its `try`:\n{values}"),
    )
}

/// Behaviour: a write through a wider dictionary, a property that may be missing,
/// `null` for `undefined`, and a text where a record is read.
#[test]
fn a_dictionary_view_checks_each_kind_of_value() -> TestResult {
    generated(
        "dictionary_values",
        include_str!("../fixtures/stray-reads/dictionary_values.txt"),
    )
    .map(drop)
}
/// Behaviour: after `o.v = "li"`, a use that needs the string throws where another
/// name of the object stored a number since; Node hands the number on. Where no
/// other name wrote, the string is there.
#[test]
fn a_narrowed_place_throws_where_only_the_narrow_type_will_do() -> TestResult {
    generated("narrowed_assignment", NARROWED_ASSIGNMENT).map(drop)
}

/// Behaviour: a place a test narrowed to a number, changed through a second name,
/// throws where a number is needed, for a property, a generic record's property, an
/// element, an entry and a private field. A `try` around the use catches it.
#[test]
fn a_tested_place_throws_where_a_number_is_needed() -> TestResult {
    generated("narrowed_places", NARROWED_PLACES).map(drop)
}

/// What the program `narrowed_places` prints.
const NARROWED_PLACES: &str = concat!(
    "property 2\n",
    "property TypeError\n",
    "generic 2\n",
    "generic TypeError\n",
    "element 1\n",
    "element TypeError\n",
    "entry 0.5\n",
    "entry TypeError\n",
    "caught 0.5\n",
    "caught -1\n",
    "literal 7\n",
    "literal TypeError\n",
    "list 1\n",
    "list TypeError\n",
    "variable 1\n",
    "variable TypeError\n",
    "private 2\n",
    "private TypeError\n",
    "choice 2\n",
    "choice TypeError\n",
    "times 2\n",
    "plus 2\n",
    "choice 2\n",
    "variable 1\n",
    "argument 0.5\n",
    "inferred 1\n",
    "method 1.0\n",
    "list 1\n",
    "literal {\"a\":1}\n",
    "times TypeError\n",
    "plus TypeError\n",
    "choice TypeError\n",
    "variable TypeError\n",
    "argument TypeError\n",
    "inferred TypeError\n",
    "method TypeError\n",
    "list TypeError\n",
    "literal TypeError\n",
);

/// What the program `narrowed_assignment` prints.
const NARROWED_ASSIGNMENT: &str = concat!(
    "returned li TypeError\n",
    "stored li TypeError\n",
    "method LI TypeError\n",
    "argument took li TypeError\n",
);

/// What the program `statements` prints.
const STATEMENTS: &str = concat!(
    "4 3 yes 3 TypeError after 2\n",
    "read 3\n",
    "6 2 3\n",
    "4 none 3 3\n",
    "finally\n",
    "3 plain\n",
    "inner\n",
    "3\n",
    "3\n",
    "TypeError TypeError TypeError TypeError 0 TypeError after 0\n",
    "logged TypeError\n",
    "TypeError TypeError TypeError\n",
    "TypeError none TypeError TypeError\n",
    "finally\n",
    "TypeError p\n",
    "inner\n",
    "outer TypeError\n",
    "TypeError\n",
    "6\n",
    "slot TypeError\n",
    "item TypeError\n",
    "cell TypeError\n",
    "later TypeError\n",
);

/// What the program `operations` prints.
const OPERATIONS: &str = concat!(
    "1 2\n",
    "2 1 2 1 1 {\"a\":1,\"b\":2}\n",
    "1 2 2 1 2 false\n",
    "8 1 1 number\n",
    "TypeError 2\n",
    "TypeError 2 s TypeError {\"a\":\"s\",\"b\":2}\n",
    "TypeError TypeError TypeError TypeError 2 false\n",
    "TypeError TypeError TypeError\n",
    "1 2\n",
    "TypeError TypeError\n",
);
