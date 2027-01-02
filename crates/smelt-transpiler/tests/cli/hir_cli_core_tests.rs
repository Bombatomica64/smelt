//! Core CLI integration tests for HIR/MIR rendering and basic build/check flows.

use crate::common;

use std::fs;

use common::{
    TempProject, TestResult, cargo_test_manifest, ensure, ensure_eq, ensure_program_prints, smelt,
    smelt_in, tool_missing, utf8_path,
};

#[test]
fn build_specializes_python_decorators_and_emits_package_artifact() -> TestResult {
    if tool_missing("build_specializes_python_decorators", &["bwrap", "python3"])? {
        return Ok(());
    }
    let project = TempProject::new()?;
    let project_path = project.path();
    fs::create_dir_all(project_path.join("src"))?;
    fs::write(
        project_path.join("Smelt.toml"),
        r#"[project]
name = "python-specialization-cache"
version = "0.1.0"

[sources]
entries = ["src/main.py"]

[output]
target = "./dist"
crate-name = "python_specialization_cache"
build = false
"#,
    )?;
    fs::write(
        project_path.join("src/main.py"),
        r#"def decorate(function):
    def wrapped(name: str) -> str:
        return "wrapped " + function(name)
    return wrapped

@decorate
def greet(name: str) -> str:
    return "hello " + name

print(greet("smelt"))
"#,
    )?;

    let manifest_arg = utf8_path(&project_path.join("Smelt.toml"))?;
    smelt(&["--manifest-path", &manifest_arg, "build"])?;
    let artifact_root = project_path.join("dist/.smelt/specialization/python");
    ensure(
        fs::read_dir(&artifact_root)?
            .filter_map(Result::ok)
            .any(|entry| {
                entry
                    .path()
                    .extension()
                    .is_some_and(|extension| extension == "json")
            }),
        "Python specialization package artifact was not emitted",
    )?;
    Ok(())
}

#[test]
fn dump_hir_prints_compact_hir_for_single_file() -> TestResult {
    let stdout = smelt(&["dump-hir", "examples/typescript/hir/01_number.ts"])?;

    ensure(
        stdout.contains("module examples/typescript/hir/01_number.ts (ModuleId(0))"),
        "missing module header",
    )?;
    ensure(stdout.contains("%0 let count: Float"), "missing count line")?;
    ensure(
        stdout.contains("#3: None = call #2(#1)"),
        "missing call line",
    )?;
    ensure(
        stdout.contains("interned types\n  t0 = Float\n  t1 = None\n"),
        "missing interned types section",
    )?;

    Ok(())
}

#[test]
fn build_hir_reads_entries_relative_to_manifest() -> TestResult {
    let stdout = smelt(&[
        "--manifest-path",
        "examples/typescript/hir/Smelt.toml",
        "build",
        "--hir",
    ])?;

    ensure(
        stdout.contains("module examples/typescript/hir/01_number.ts (ModuleId(0))"),
        "missing module header",
    )?;
    ensure(stdout.contains("s0: let %0: Float = #0"), "missing s0")?;
    ensure(stdout.contains("s1: #3"), "missing s1")?;

    Ok(())
}

#[test]
fn dump_mir_prints_optimized_mir_for_single_file() -> TestResult {
    let stdout = smelt(&["dump-mir", "examples/typescript/hir/05_alias.ts"])?;

    ensure(
        stdout.contains("fn main (FuncId(0)) -> None"),
        "missing fn header",
    )?;
    ensure(
        stdout.contains("%0 user source_value: Float"),
        "missing source value",
    )?;
    ensure(
        stdout.contains("%1 user copied_value: Float"),
        "missing copied value",
    )?;
    ensure(
        // After copy propagation resolves the alias to `%0`, move-on-last-use
        // turns the final use into a move (the value is dead afterwards).
        stdout.contains("%2 = call @console_log(move %0) -> bb1"),
        "missing log call",
    )?;
    // Expectation corrected 2026-12 (bare `undefined` typed apart from
    // `null`): a TypeScript function that ends without a value returns
    // `undefined`, so its MIR return reads `return undefined` (was `return
    // none`, the one absent constant both values shared). The requirement is
    // unchanged: `main` ends with a value-less return.
    ensure(
        stdout.contains("return undefined"),
        "missing return undefined",
    )?;

    Ok(())
}

/// Without a file, the dump is of the manifest's sources: a file the manifest
/// excludes is not lowered, whatever it holds.
#[test]
fn dump_mir_without_a_file_follows_the_manifest() -> TestResult {
    let project = TempProject::new()?;
    let project_path = project.path();
    fs::create_dir_all(project_path.join("src"))?;
    fs::write(
        project_path.join("Smelt.toml"),
        r#"[project]
name = "dumped"
version = "0.1.0"

[sources]
roots = ["src"]
entries = ["src/kept.ts"]
exclude = ["src/left_out.ts"]

[output]
target = "./dist"
"#,
    )?;
    fs::write(
        project_path.join("src/kept.ts"),
        "export type { Left } from './left_out';\nexport function kept(n: number): number { return n + 1; }\n",
    )?;
    fs::write(
        project_path.join("src/left_out.ts"),
        "export interface Left { n: number }\nexport function leftOut(): number { return missingName; }\n",
    )?;

    let stdout = smelt_in(project_path, &["dump-mir"])?;
    ensure(stdout.contains("fn kept"), "missing the kept function")?;
    ensure(!stdout.contains("leftOut"), "an excluded file was lowered")
}

#[test]
fn build_emits_compilable_rust_crate() -> TestResult {
    let project = TempProject::new()?;
    let project_path = project.path();
    fs::create_dir_all(project_path.join("src"))?;
    fs::write(
        project_path.join("Smelt.toml"),
        r#"[project]
name = "generated-app"
version = "0.1.0"

[sources]
entries = ["src/main.ts"]

[output]
target = "./dist"
crate-name = "generated_app"
build = true
"#,
    )?;
    fs::write(
        project_path.join("src/main.ts"),
        "const message = \"hello smelt\";\nconsole.log(message);\n",
    )?;

    let manifest_arg = utf8_path(&project_path.join("Smelt.toml"))?;
    smelt(&["--manifest-path", &manifest_arg, "build"])?;

    let generated = fs::read_to_string(project_path.join("dist/src/main.rs"))?;
    ensure(generated.contains("fn main()"), "missing fn main")?;
    ensure(
        generated.contains("smelt_console_log(format_args!("),
        "missing console.log",
    )?;

    Ok(())
}

#[test]
fn build_can_emit_library_crate_root() -> TestResult {
    let project = TempProject::new()?;
    let project_path = project.path();
    fs::create_dir_all(project_path.join("src"))?;
    fs::create_dir_all(project_path.join("dist/src"))?;
    fs::write(project_path.join("dist/src/main.rs"), "fn main() {}\n")?;
    fs::write(
        project_path.join("Smelt.toml"),
        r#"[project]
name = "generated-library"
version = "0.1.0"

[sources]
entries = ["src/main.ts"]

[output]
target = "./dist"
crate-name = "generated_library"
kind = "library"
build = true
"#,
    )?;
    fs::write(
        project_path.join("src/main.ts"),
        "export function add(left: number, right: number): number { return left + right; }\n",
    )?;

    let manifest_arg = utf8_path(&project_path.join("Smelt.toml"))?;
    smelt(&["--manifest-path", &manifest_arg, "build"])?;

    let generated = fs::read_to_string(project_path.join("dist/src/lib.rs"))?;
    let source_module = fs::read_to_string(project_path.join("dist/src/source_main.rs"))?;
    ensure(
        generated.contains("#[path = \"source_main.rs\"]"),
        "library root did not include source module",
    )?;
    ensure(
        source_module.contains("fn add("),
        "missing generated library function",
    )?;
    ensure(
        !project_path.join("dist/src/main.rs").exists(),
        "stale program crate root was not removed",
    )?;

    Ok(())
}

/// Rule (#716): a library lists an object of an exported function by its declared
/// properties where no module of it passes a wider one.
///
/// Nobody else can: a Rust caller would have to build the struct, which has the declared
/// fields alone, and the crate keeps both the struct and the function to itself.
#[test]
fn a_library_lists_the_declared_properties_of_what_it_exports() -> TestResult {
    let project = TempProject::new()?;
    let project_path = project.path();
    fs::create_dir_all(project_path.join("src"))?;
    fs::write(
        project_path.join("Smelt.toml"),
        r#"[project]
name = "listing-library"
version = "0.1.0"

[sources]
entries = ["src/main.ts", "src/wider.ts"]

[output]
target = "./dist"
crate-name = "listing_library"
kind = "library"
build = true
"#,
    )?;
    fs::write(
        project_path.join("src/main.ts"),
        r"export type Totals = { food: number; rent: number };
export type Pair = { x: number; y: number };
export function total(t: Totals): number[] { return Object.values(t); }
export function pair(p: Pair): unknown[] { return Object.values(p); }
",
    )?;
    fs::write(
        project_path.join("src/wider.ts"),
        r#"import { pair } from "./main";
const big = { x: 1, y: 2, z: "s" };
export function wider(): unknown[] { return pair(big); }
"#,
    )?;

    let manifest_arg = utf8_path(&project_path.join("Smelt.toml"))?;
    smelt(&["--manifest-path", &manifest_arg, "build"])?;

    let source = fs::read_to_string(project_path.join("dist/src/source_main.rs"))?;
    ensure(
        source.contains("pub(crate) fn total(t: Totals)")
            && source.contains("vec![t.food, t.rent]"),
        format!("the exported function does not read the fields:\n{source}"),
    )?;
    ensure(
        !source.contains("vec![p.x, p.y]"),
        format!("a pair another module passes wider lost its `z`:\n{source}"),
    )
}

/// Rule (#716): an error class that a library exports takes the options of `Error`, which
/// its users may give; one that it keeps to itself takes them only where it gives them.
///
/// Compiled against from outside it cannot be yet: a generated library exports nothing.
#[test]
fn an_error_class_a_library_exports_takes_options() -> TestResult {
    let takes_options = |exported: &str| -> TestResult<bool> {
        let project = TempProject::new()?;
        let project_path = project.path();
        fs::create_dir_all(project_path.join("src"))?;
        fs::write(
            project_path.join("Smelt.toml"),
            r#"[project]
name = "error-library"
version = "0.1.0"

[sources]
entries = ["src/main.ts"]

[output]
target = "./dist"
crate-name = "error_library"
kind = "library"
build = false
"#,
        )?;
        fs::write(
            project_path.join("src/main.ts"),
            format!(
                "class Missing extends Error {{}}\n\
                 export function find(name: string): string {{\n\
                   if (name === '') throw new Missing('no name');\n\
                   return name;\n\
                 }}\n{exported}"
            ),
        )?;
        let manifest_arg = utf8_path(&project_path.join("Smelt.toml"))?;
        smelt(&["--manifest-path", &manifest_arg, "build"])?;
        let source = fs::read_to_string(project_path.join("dist/src/lib.rs"))?;
        Ok(source.contains("fn new(message: Option<JsString>, options: "))
    };
    for exported in [
        "export { Missing };",
        "export { Missing as Gone };",
        "export default Missing;",
        "export const errors = { Missing };",
        "export class Deep extends Missing {}",
    ] {
        ensure(
            takes_options(exported)?,
            format!("a user of the library cannot give options after `{exported}`"),
        )?;
    }
    ensure(
        !takes_options("export const first = (): string => find('a');")?,
        "a class of the library's own takes options nobody gives it",
    )
}

/// An exported table of a library that is a `match`: a Rust caller could name neither the
/// cell it had nor the type it has now, so the change is not seen outside the crate.
#[test]
fn an_exported_table_of_a_library_has_no_public_name() -> TestResult {
    let project = TempProject::new()?;
    let root = project.path();
    fs::create_dir_all(root.join("src"))?;
    fs::write(
        root.join("Smelt.toml"),
        "[project]\nname = \"tables\"\nversion = \"0.1.0\"\n\n\
         [sources]\nentries = [\"src/main.ts\"]\n\n\
         [output]\ntarget = \"./dist\"\ncrate-name = \"tables\"\nkind = \"library\"\nbuild = true\n",
    )?;
    fs::write(
        root.join("src/main.ts"),
        "export const ASKED: Record<string, number> = { a: 1 };\n\
         export const GIVEN: Record<string, number> = { b: 2 };\n\
         export function ask(key: string): number { return ASKED[key] ?? 0; }\n\
         export function given(): Record<string, number> { return GIVEN; }\n",
    )?;
    let manifest = utf8_path(&root.join("Smelt.toml"))?;
    smelt(&["--manifest-path", &manifest, "build"])?;
    let mut generated = String::new();
    for entry in fs::read_dir(root.join("dist/src"))? {
        generated.push_str(&fs::read_to_string(entry?.path())?);
    }
    let named = |part: &str, name: &str| {
        generated
            .lines()
            .any(|line| line.contains(part) && line.contains(name))
    };
    ensure(
        named("struct SmeltTable_", "ASKED_"),
        "the table that is only asked is no `match`",
    )?;
    ensure(
        named("static SMELT_GLOBAL_", "GIVEN_"),
        "the table that is given away lost its container",
    )?;
    for line in generated.lines().map(str::trim_start) {
        ensure(
            !line.starts_with("pub ")
                || !(line.contains("SmeltTable_") || line.contains("SMELT_GLOBAL_")),
            format!("code outside the crate can name a table: {line}"),
        )?;
    }
    Ok(())
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "end-to-end CLI fixture: the inline project sources and the assertions over the\n             generated output belong to one scenario, and splitting them into helpers would\n             hide what this test actually builds"
)]
fn build_python_rich_like_null_file_package_fixture() -> TestResult {
    let project = TempProject::new()?;
    let project_path = project.path();
    fs::create_dir_all(project_path.join("src/rich"))?;
    fs::create_dir_all(project_path.join("tests"))?;
    fs::write(
        project_path.join("Smelt.toml"),
        r#"[project]
name = "rich-null-file"
version = "0.1.0"

[sources]
entries = ["src/rich/_null_file.py", "src/rich/__init__.py", "tests/test_null_file.py", "src/main.py"]

[output]
target = "./dist"
crate-name = "rich_null_file"
build = false
"#,
    )?;
    fs::write(
        project_path.join("src/rich/_null_file.py"),
        r#"
class NullFile:
    def write(self, text: str) -> int:
        return 0
    def __enter__(self) -> NullFile:
        return self
    def __exit__(self, *_args: object) -> None:
        pass
    def __iter__(self) -> NullFile:
        return self
    def __next__(self) -> str:
        raise StopIteration
    def __str__(self) -> str:
        return ""

NULL_FILE = NullFile()
"#,
    )?;
    fs::write(
        project_path.join("src/rich/__init__.py"),
        r#"
from ._null_file import NULL_FILE, NullFile

__all__ = ["NULL_FILE", "NullFile"]
"#,
    )?;
    fs::write(
        project_path.join("tests/test_null_file.py"),
        r#"
from rich import NULL_FILE, NullFile

def test_null_file_protocols():
    value: NullFile = NULL_FILE
    text: str = str(value)
    assert text == ""
    with value as handle:
        assert handle.write("ignored") == 0
    for line in value:
        assert line == ""
"#,
    )?;
    fs::write(
        project_path.join("src/main.py"),
        "\nprint(\"rich-null-file\")\n",
    )?;

    let manifest_arg = utf8_path(&project_path.join("Smelt.toml"))?;
    smelt(&["--manifest-path", &manifest_arg, "build"])?;
    let test_stdout = cargo_test_manifest(&project_path.join("dist/Cargo.toml"))?;
    ensure(
        test_stdout.contains("test result: ok"),
        "generated Rich-like NullFile tests did not pass",
    )?;

    Ok(())
}

/// Dotted and aliased spellings of `enum.IntEnum`, `abc.ABC` and
/// `builtins.object` lower to the same classes as their plain spellings, and
/// the built program prints what `CPython` prints for the source.
///
/// The source has no decorator and no `metaclass=`, so it builds without the
/// specialization sandbox and the frontend's own name resolution decides every
/// base.
#[test]
fn build_runs_python_classes_with_dotted_stdlib_bases() -> TestResult {
    let project = TempProject::new()?;
    let project_path = project.path();
    fs::create_dir_all(project_path.join("src"))?;
    fs::write(
        project_path.join("Smelt.toml"),
        r#"[project]
name = "py-dotted-bases"
version = "0.1.0"

[sources]
entries = ["src/main.py"]

[output]
target = "./dist"
crate-name = "py_dotted_bases"
build = false
"#,
    )?;
    fs::write(
        project_path.join("src/main.py"),
        r"
import enum as e
from abc import ABC as Base
import builtins


class Color(e.IntEnum):
    RED = 1
    GREEN = 2


class Status(e.IntEnum):
    OK = 200


class Shape(Base):
    def sides(self) -> int:
        return 0


class Square(Shape):
    def __init__(self) -> None:
        self.n = 4

    def sides(self) -> int:
        return self.n


class Plain(builtins.object):
    def value(self) -> int:
        return 7


print(Color.GREEN + 1)
print(Status.OK)
print(Square().sides())
print(Plain().value())
",
    )?;

    let manifest_arg = utf8_path(&project_path.join("Smelt.toml"))?;
    smelt(&["--manifest-path", &manifest_arg, "build"])?;

    // CPython 3.12 prints these four lines for the same source.
    ensure_program_prints(project_path, "3\n200\n4\n7\n", "unexpected stdout")?;

    Ok(())
}

#[test]
fn build_runs_python_value_returning_or_none() -> TestResult {
    let project = TempProject::new()?;
    let project_path = project.path();
    fs::create_dir_all(project_path.join("src"))?;
    fs::write(
        project_path.join("Smelt.toml"),
        r#"[project]
name = "py-or-none"
version = "0.1.0"

[sources]
entries = ["src/main.py"]

[output]
target = "./dist"
crate-name = "py_or_none"
build = false
"#,
    )?;
    fs::write(
        project_path.join("src/main.py"),
        r#"
class Obj:
    id: str

    def __init__(self, id: str) -> None:
        self.id = id

obj: Obj = Obj("a")
value: str | None = obj.id or None
print(value)
"#,
    )?;

    let manifest_arg = utf8_path(&project_path.join("Smelt.toml"))?;
    smelt(&["--manifest-path", &manifest_arg, "build"])?;

    // CPython prints `a`: `obj.id or None` is the truthy string. This asserted
    // `Some("a")` -- Rust's `Option` Debug leaking into program output through
    // `console.log`/`print`, which no source language produces.
    ensure_program_prints(project_path, "a\n", "unexpected stdout")?;

    Ok(())
}

#[test]
fn check_emits_typescript_declaration_stubs_for_linked_modules() -> TestResult {
    let project = TempProject::new()?;
    let project_path = project.path();
    fs::create_dir_all(project_path.join("src"))?;
    fs::write(
        project_path.join("Smelt.toml"),
        r#"[project]
name = "linked-ts"
version = "0.1.0"

[sources]
entries = ["src/math.ts", "src/main.ts"]

[output]
target = "./dist"
crate-name = "linked_ts"
build = false
"#,
    )?;
    fs::write(
        project_path.join("src/math.ts"),
        "export interface Options { in: number; }\nexport function add(a: number, b: number): number { return a + b; }\n",
    )?;
    fs::write(
        project_path.join("src/main.ts"),
        "import { add } from './math';\nconst result = add(2, 3);\nconsole.log(result);\n",
    )?;

    let manifest_arg = utf8_path(&project_path.join("Smelt.toml"))?;
    smelt(&["--manifest-path", &manifest_arg, "check"])?;

    let declaration = fs::read_to_string(project_path.join("src/math.d.ts"))?;
    let entry_declaration = fs::read_to_string(project_path.join("src/main.d.ts"))?;
    let python_stub = fs::read_to_string(project_path.join("src/math.pyi"))?;
    let entry_python_stub = fs::read_to_string(project_path.join("src/main.pyi"))?;
    ensure(
        declaration.contains("export declare function add(a: number, b: number): number;"),
        "missing TypeScript declaration",
    )?;
    ensure(
        declaration.contains("\"in\": number;"),
        "reserved TypeScript declaration property was not quoted",
    )?;
    ensure(
        entry_declaration.contains("Generated by smelt"),
        "missing entry declaration",
    )?;
    ensure(
        python_stub.contains("def add(a: float, b: float) -> float: ..."),
        "missing Python stub",
    )?;
    ensure(
        entry_python_stub.contains("Generated by smelt"),
        "missing entry Python stub",
    )?;

    Ok(())
}

#[test]
fn check_treats_generated_declarations_as_declaration_inputs() -> TestResult {
    let project = TempProject::new()?;
    let project_path = project.path();
    fs::create_dir_all(project_path.join("src"))?;
    fs::write(
        project_path.join("Smelt.toml"),
        r#"[project]
name = "declaration-input"
version = "0.1.0"

[sources]
entries = ["src/generated.d.ts", "src/generated.pyi"]

[output]
target = "./dist"
crate-name = "declaration_input"
build = false
"#,
    )?;
    fs::write(
        project_path.join("src/generated.d.ts"),
        "// Generated by smelt. Do not edit.\n\nexport interface Options {\n  in: ((Date | number | string) => DateType) | null | null;\n}\n",
    )?;
    fs::write(
        project_path.join("src/generated.pyi"),
        "# Generated by smelt. Do not edit.\n\ndef add(value: float) -> float: ...\n",
    )?;

    let manifest_arg = utf8_path(&project_path.join("Smelt.toml"))?;
    smelt(&["--manifest-path", &manifest_arg, "check"])?;

    ensure(
        !project_path.join("src/generated.d.d.ts").exists(),
        "declaration inputs should not be re-stubbed",
    )?;
    ensure(
        !project_path.join("src/generated.pyi.d.ts").exists(),
        "Python stub inputs should not receive TypeScript stubs",
    )?;
    Ok(())
}

#[test]
fn check_emits_python_stubs_for_linked_modules() -> TestResult {
    let project = TempProject::new()?;
    let project_path = project.path();
    fs::create_dir_all(project_path.join("src"))?;
    fs::write(
        project_path.join("Smelt.toml"),
        r#"[project]
name = "linked-py"
version = "0.1.0"

[sources]
entries = ["src/arith.py", "src/main.py"]

[output]
target = "./dist"
crate-name = "linked_py"
build = false
"#,
    )?;
    fs::write(
        project_path.join("src/arith.py"),
        "def add(a: int, b: int) -> int:\n    return a + b\n",
    )?;
    fs::write(
        project_path.join("src/main.py"),
        "from arith import add\nresult: int = add(2, 3)\nprint(result)\n",
    )?;

    let manifest_arg = utf8_path(&project_path.join("Smelt.toml"))?;
    smelt(&["--manifest-path", &manifest_arg, "check"])?;

    let stub = fs::read_to_string(project_path.join("src/arith.pyi"))?;
    let entry_stub = fs::read_to_string(project_path.join("src/main.pyi"))?;
    let ts_declaration = fs::read_to_string(project_path.join("src/arith.d.ts"))?;
    let entry_ts_declaration = fs::read_to_string(project_path.join("src/main.d.ts"))?;
    ensure(
        stub.contains("def add(a: int, b: int) -> int: ..."),
        "missing Python stub",
    )?;
    ensure(
        entry_stub.contains("Generated by smelt"),
        "missing entry stub",
    )?;
    ensure(
        ts_declaration.contains("export declare function add(a: number, b: number): number;"),
        "missing TypeScript declaration",
    )?;
    ensure(
        entry_ts_declaration.contains("Generated by smelt"),
        "missing entry TypeScript declaration",
    )?;

    Ok(())
}

#[test]
fn build_orders_manifest_entries_by_import_dependencies() -> TestResult {
    let project = TempProject::new()?;
    let project_path = project.path();
    fs::create_dir_all(project_path.join("src"))?;
    fs::write(
        project_path.join("Smelt.toml"),
        r#"[project]
name = "cross-run-reversed"
version = "0.1.0"

[sources]
entries = ["src/main.py", "src/arith.ts"]

[output]
target = "./dist"
crate-name = "cross_run_reversed"
build = false
"#,
    )?;
    fs::write(
        project_path.join("src/arith.ts"),
        "export function add(a: number, b: number): number {\n  return a + b;\n}\n",
    )?;
    fs::write(
        project_path.join("src/main.py"),
        "from arith import add\nresult: float = add(2.0, 3.0)\nprint(result)\n",
    )?;

    let manifest_arg = utf8_path(&project_path.join("Smelt.toml"))?;
    smelt(&["--manifest-path", &manifest_arg, "build"])?;

    // The `print` is in the Python entry and `result` is a Python `float`, so
    // CPython prints `5.0` (`str(5.0)`): Python bodies format numbers the Python
    // way.
    ensure_program_prints(project_path, "5.0\n", "unexpected stdout")?;

    Ok(())
}

#[test]
fn check_orders_manifest_entries_by_type_only_import_dependencies() -> TestResult {
    let project = TempProject::new()?;
    let project_path = project.path();
    fs::create_dir_all(project_path.join("src/isSaturday"))?;
    fs::write(
        project_path.join("Smelt.toml"),
        r#"[project]
name = "type-only-import-order"
version = "0.1.0"

[sources]
entries = ["src/isSaturday/index.ts", "src/index.ts", "src/types.ts"]

[output]
target = "./dist"
crate-name = "type_only_import_order"
build = true
"#,
    )?;
    fs::write(
        project_path.join("src/types.ts"),
        r"export interface ContextOptions<DateType extends Date = Date> {
  in?: DateType;
}
",
    )?;
    fs::write(
        project_path.join("src/index.ts"),
        r#"export type { ContextOptions } from "./types";
"#,
    )?;
    fs::write(
        project_path.join("src/isSaturday/index.ts"),
        r#"import type { ContextOptions } from "../index";

interface LocalOptions<DateType extends Date = Date> extends ContextOptions<DateType> {}

export function touch(options: LocalOptions): void {
  const context = options.in;
}
"#,
    )?;

    let manifest_arg = utf8_path(&project_path.join("Smelt.toml"))?;
    smelt(&["--manifest-path", &manifest_arg, "check"])?;

    Ok(())
}

/// The manifest text used by the two manifest-directory tests below.
///
/// One entry, one module reached only by a TYPE-only import, and an `exclude`
/// glob naming that module. A type-only import still puts the module in the
/// dependency closure, so the exclude is the only thing that keeps it out — and
/// whether it is applied is visible as a file in the generated crate.
const EXCLUDE_PROJECT_MANIFEST: &str = r#"[project]
name = "exclude-cwd"
version = "0.1.0"

[sources]
roots = ["src"]
entries = ["src/main.ts"]
exclude = ["src/notes.ts"]

[output]
target = "./dist"
crate-name = "exclude_cwd"
build = false
"#;

/// Write the exclude fixture into `project_path`.
fn write_exclude_project(project_path: &std::path::Path) -> TestResult {
    fs::create_dir_all(project_path.join("src"))?;
    fs::write(project_path.join("Smelt.toml"), EXCLUDE_PROJECT_MANIFEST)?;
    fs::write(
        project_path.join("src/notes.ts"),
        "export interface Note { id: number }\nexport function noteMarker(): number { return 7 }\n",
    )?;
    fs::write(
        project_path.join("src/main.ts"),
        "import type { Note } from './notes'\nconst note: Note = { id: 1 }\nconsole.log(note.id)\n",
    )?;
    Ok(())
}

/// One generated file: its name and its contents.
type GeneratedSource = (String, String);

/// Read every generated `.rs` file under `dir`, sorted by file name.
fn read_generated_sources(dir: &std::path::Path) -> TestResult<Vec<GeneratedSource>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.extension().is_some_and(|extension| extension == "rs") {
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default()
                .to_owned();
            files.push((name, fs::read_to_string(&path)?));
        }
    }
    files.sort();
    Ok(files)
}

#[test]
fn exclude_globs_resolve_against_the_manifest_directory_not_the_process_directory() -> TestResult {
    // `[sources] exclude` globs are written relative to the MANIFEST, so which
    // directory they are matched against cannot depend on where `smelt` was
    // invoked from. It did: the manifest directory came from
    // `manifest_path.parent()`, which is `Some("")` — not `None` — for a path
    // with no directory component, so the usual `.unwrap_or(".")` never fired.
    // An empty prefix makes `strip_prefix` succeed while stripping nothing, so
    // every canonicalized dependency path stayed absolute and no
    // manifest-relative glob could match it.
    //
    // NON-VACUOUS: before the fix, running from inside the project with
    // `--manifest-path Smelt.toml` emitted `dist/src/notes.rs` for the module
    // the manifest excludes, while the same tree built with an absolute
    // manifest path did not.
    let project = TempProject::new()?;
    let project_path = project.path();
    write_exclude_project(project_path)?;

    for manifest_arg in ["Smelt.toml", "./Smelt.toml"] {
        drop(fs::remove_dir_all(project_path.join("dist")));
        smelt_in(project_path, &["--manifest-path", manifest_arg, "build"])?;
        ensure(
            !project_path.join("dist/src/notes.rs").exists(),
            "an excluded module was lowered for a cwd-relative manifest path",
        )?;
    }

    // The absolute spelling, from an unrelated working directory, has to agree.
    drop(fs::remove_dir_all(project_path.join("dist")));
    let absolute = utf8_path(&project_path.join("Smelt.toml"))?;
    smelt(&["--manifest-path", &absolute, "build"])?;
    ensure(
        !project_path.join("dist/src/notes.rs").exists(),
        "an excluded module was lowered for an absolute manifest path",
    )?;
    ensure(
        project_path.join("dist/src/main.rs").exists(),
        "the entry module was not lowered",
    )?;

    Ok(())
}

#[test]
fn building_twice_produces_identical_output() -> TestResult {
    // `smelt build` writes a `.d.ts` and a `.pyi` beside every module it lowers,
    // so the second build runs over a source tree that contains the first
    // build's output. Those stubs must never become inputs: a generated
    // `context.d.ts` standing in for the real `context.ts` would quietly change
    // the crate. The property is "a build is a function of the SOURCE", and this
    // pins it by comparing every emitted file byte for byte.
    let project = TempProject::new()?;
    let project_path = project.path();
    write_exclude_project(project_path)?;

    let manifest_arg = utf8_path(&project_path.join("Smelt.toml"))?;
    smelt(&["--manifest-path", &manifest_arg, "build"])?;
    let first = read_generated_sources(&project_path.join("dist/src"))?;
    ensure(!first.is_empty(), "the first build emitted nothing")?;
    ensure(
        project_path.join("src/main.d.ts").exists(),
        "the first build did not write its stubs into the source tree",
    )?;

    smelt(&["--manifest-path", &manifest_arg, "build"])?;
    let second = read_generated_sources(&project_path.join("dist/src"))?;
    ensure_eq(
        &format!("{second:?}"),
        &format!("{first:?}"),
        "a second build over the first build's stubs changed the generated crate",
    )?;

    Ok(())
}

/// A single-file command lowers what a build lowers, so a dependency the frontend
/// rejects fails it, naming that dependency.
#[test]
fn dump_hir_reports_a_dependency_that_fails_to_lower() -> TestResult {
    let project = TempProject::new()?;
    let root = project.path();
    fs::create_dir_all(root)?;
    fs::write(
        root.join("dep.ts"),
        "export const b = Intl.DateTimeFormat(\"en-US\");\n",
    )?;
    fs::write(
        root.join("main.ts"),
        "import { b } from './dep';\nconsole.log(b);\n",
    )?;
    let error = smelt_in(root, &["dump-hir", "main.ts"])
        .err()
        .ok_or("dump-hir accepted a rejected dependency")?;
    ensure(
        error.to_string().contains("dep.ts"),
        format!("the error must name the dependency: {error}"),
    )
}

/// `[project]`, `[rust] edition` and `[rust.dependencies]` reach the generated crate,
/// and it builds and runs under them. A declared crate replaces what Smelt would
/// add for that name, so `Cargo.toml` never holds a key twice.
///
/// The edition was `2021` here; generated code needs 2024 (let-chains in the
/// runtime), so 2024 is now the only edition a manifest may name and an older
/// one is refused when the manifest is read
/// (`config_parser::tests::only_a_compiling_rust_edition_is_accepted`).
#[test]
fn generated_crate_takes_the_manifest_package_edition_and_dependencies() -> TestResult {
    let project = TempProject::new()?;
    let root = project.path();
    fs::create_dir_all(root.join("src"))?;
    fs::write(
        root.join("src/main.ts"),
        "console.log(JSON.stringify({ a: 1 }));\n",
    )?;
    fs::write(
        root.join("Smelt.toml"),
        r#"[project]
name = "packaged"
version = "1.2.3"
description = "says \"hi\""

[sources]
entries = ["src/main.ts"]

[output]
target = "./dist"
build = false

[rust]
edition = "2024"

[rust.dependencies]
itoa = "1"
serde_json = { version = "1", features = ["preserve_order"] }
"#,
    )?;
    smelt_in(root, &["build"])?;
    let manifest = fs::read_to_string(root.join("dist/Cargo.toml"))?;
    for line in [
        "version = \"1.2.3\"",
        "edition = \"2024\"",
        "itoa = \"1\"",
        "serde_json = { features = [\"preserve_order\"], version = \"1\" }",
    ] {
        ensure(
            manifest.contains(line),
            format!("`{line}` is missing from:\n{manifest}"),
        )?;
    }
    ensure(
        manifest.contains("description = "),
        format!("no description in:\n{manifest}"),
    )?;
    ensure_eq(
        &manifest.matches("serde_json =").count(),
        &1,
        format!("a declared crate appears once:\n{manifest}"),
    )?;
    ensure_program_prints(
        root,
        "{\"a\":1}\n",
        "the crate runs under the declared edition",
    )
}
