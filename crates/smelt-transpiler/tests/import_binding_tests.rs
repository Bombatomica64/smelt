//! An import or a re-export binds the declaration of the module its specifier
//! resolved to, and never another module's declaration of the same name.
//!
//! Each `fixtures/import-binding/<case>` is a program whose modules declare the
//! same names. It is built with its imports in both orders, run, and compared
//! with the committed `stdout` and with Node. The generated Rust is read as
//! well: a wrong binding can print the right text.

mod common;

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use common::{
    NODE_ORACLE, TempProject, TestResult, cargo_run_manifest, ensure, ensure_eq,
    node_runs_typescript, output_within, program_run_limit, smelt_in, tool_missing, workspace_root,
};

/// The order of the import declarations of each module in `src`.
#[derive(Debug, Clone, Copy)]
enum ImportOrder {
    /// As the fixture has them.
    Written,
    /// Last first.
    Reversed,
}

/// The packages a fixture may hold beside its `src`.
const PACKAGES: [&str; 2] = ["liba", "libb"];

/// The program `case` in a directory both Smelt and Node can run.
fn project(case: &str, order: ImportOrder) -> TestResult<TempProject> {
    let fixture = workspace_root()?
        .join("crates/smelt-transpiler/tests/fixtures/import-binding")
        .join(case);
    let project = TempProject::new()?;
    let root = project.path();
    fs::create_dir_all(root)?;
    copy_tree(&fixture.join("src"), &root.join("src"))?;
    if matches!(order, ImportOrder::Reversed) {
        for file in fs::read_dir(root.join("src"))? {
            let path = file?.path();
            let text = fs::read_to_string(&path)?;
            let (mut lines, rest): (Vec<_>, Vec<_>) =
                text.lines().partition(|line| line.starts_with("import "));
            lines.reverse();
            lines.extend(rest);
            fs::write(&path, lines.join("\n"))?;
        }
    }
    let mut manifest = r#"[project]
name = "import-binding"
version = "0.1.0"

[sources]
entries = ["src/main.ts"]

[output]
target = "./dist"
crate-name = "import_binding"
build = false
"#
    .to_owned();
    fs::write(root.join("package.json"), r#"{"type":"module"}"#)?;
    for package in PACKAGES {
        if !fixture.join(package).is_dir() {
            continue;
        }
        copy_tree(&fixture.join(package), &root.join(package))?;
        fs::write(
            root.join(package).join("package.json"),
            format!(
                r#"{{"name":"{package}","version":"1.0.0","type":"module","main":"src/index.ts","types":"src/index.ts"}}"#
            ),
        )?;
        fs::create_dir_all(root.join("node_modules"))?;
        // Node strips the types of a linked package, not of an installed one.
        std::os::unix::fs::symlink(
            Path::new("..").join(package),
            root.join("node_modules").join(package),
        )?;
        manifest.extend(["\n[packages.", package, "]\npath = \"", package, "\"\n"]);
    }
    fs::write(root.join("Smelt.toml"), manifest)?;
    Ok(project)
}

/// Copy the directory `from` to `to`.
fn copy_tree(from: &Path, to: &Path) -> TestResult {
    fs::create_dir_all(to)?;
    for found in fs::read_dir(from)? {
        let entry = found?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// What Node prints for the program, or `None` without a usable `node`.
fn node_stdout(root: &Path, case: &str) -> TestResult<Option<String>> {
    if !node_runs_typescript() {
        return tool_missing(case, &[NODE_ORACLE]).map(|_| None);
    }
    let mut command = Command::new("node");
    command.current_dir(root).args([
        "--experimental-transform-types",
        "--no-warnings",
        "src/main.ts",
    ]);
    let output = output_within(&mut command, program_run_limit(), case)?;
    ensure(
        output.status.success(),
        format!("{case}: {}", String::from_utf8_lossy(&output.stderr)),
    )?;
    Ok(Some(String::from_utf8(output.stdout)?))
}

/// Build `case` in both import orders, compare its output with the golden and
/// with Node, and run `check` on the generated sources of each build.
fn verify(
    case: &str,
    arguments: &[&str],
    check: impl Fn(&GeneratedSources) -> TestResult,
) -> TestResult {
    let expected = fs::read_to_string(
        workspace_root()?
            .join("crates/smelt-transpiler/tests/fixtures/import-binding")
            .join(case)
            .join("stdout"),
    )?;
    for order in [ImportOrder::Written, ImportOrder::Reversed] {
        let project = project(case, order)?;
        let root = project.path();
        if let Some(node) = node_stdout(root, case)? {
            ensure_eq(&node, &expected, format!("{case} {order:?}: Node"))?;
        }
        smelt_in(root, arguments)?;
        check(&GeneratedSources::read(root)?)?;
        let printed = cargo_run_manifest(&root.join("dist/Cargo.toml"))?;
        ensure_eq(
            &printed,
            &expected,
            format!("{case} {order:?}: generated Rust\n{printed}"),
        )?;
    }
    Ok(())
}

/// The generated Rust files, each under the source its header names.
struct GeneratedSources(BTreeMap<String, String>);

impl GeneratedSources {
    /// Read the crate generated in `root`.
    fn read(root: &Path) -> TestResult<Self> {
        let mut sources = BTreeMap::new();
        for file in rust_files(&root.join("dist/src"))? {
            let text = fs::read_to_string(&file)?;
            if let Some(source) = text
                .lines()
                .find_map(|line| line.strip_prefix("// source: "))
            {
                sources.insert(source.to_owned(), text);
            }
        }
        Ok(Self(sources))
    }

    /// The text generated for the source file ending in `source`.
    fn text(&self, source: &str) -> TestResult<&str> {
        self.0
            .iter()
            .find(|(name, _)| name.ends_with(source))
            .map(|(_, text)| text.as_str())
            .ok_or_else(|| format!("no generated file for `{source}`").into())
    }

    /// Check which source files declare the functions named `item` in
    /// TypeScript that `importer` calls, call by call.
    fn ensure_calls(&self, importer: &str, item: &str, declared_in: &[&str]) -> TestResult {
        let text = self.text(importer)?;
        let mut found = Vec::new();
        for call in text.split('(').filter_map(|before| {
            let name = before
                .rsplit(|letter: char| !is_identifier(letter))
                .next()?;
            is_item_name(name, item).then_some(name)
        }) {
            let declaration = format!("fn {call}(");
            let file = self
                .0
                .iter()
                .find(|(_, generated)| generated.contains(&declaration))
                .map(|(file, _)| file.as_str())
                .ok_or_else(|| format!("no generated file declares `{call}`"))?;
            found.push(file);
        }
        ensure(
            found.len() == declared_in.len()
                && found
                    .iter()
                    .zip(declared_in)
                    .all(|(file, expected)| file.ends_with(expected)),
            format!("`{importer}` calls `{item}` of {found:?}, not of {declared_in:?}\n{text}"),
        )
    }
}

/// Whether `name` is the generated name of the TypeScript item `item`:
/// same-named items are told apart by a suffix.
fn is_item_name(name: &str, item: &str) -> bool {
    name.strip_prefix(item).is_some_and(|suffix| {
        suffix.is_empty()
            || suffix.starts_with("__module")
            || suffix
                .strip_prefix('_')
                .is_some_and(|number| number.parse::<u32>().is_ok())
    })
}

/// Whether `letter` can be part of a Rust identifier.
fn is_identifier(letter: char) -> bool {
    letter.is_alphanumeric() || letter == '_'
}

/// The `.rs` files under `directory`, sorted.
fn rust_files(directory: &Path) -> TestResult<Vec<PathBuf>> {
    let mut files = Vec::new();
    for found in fs::read_dir(directory)? {
        let entry = found?;
        if entry.file_type()?.is_dir() {
            files.extend(rust_files(&entry.path())?);
        } else if entry
            .path()
            .extension()
            .is_some_and(|suffix| suffix == "rs")
        {
            files.push(entry.path());
        }
    }
    files.sort();
    Ok(files)
}

/// Two packages export the same names: functions, overloads, a guard, an
/// arrow, constants, an enum, a class, an interface, an alias and a namespace.
/// One exports them through `export *`, the other by name.
#[test]
fn packages_exporting_the_same_names() -> TestResult {
    verify("packages", &["build"], |rust| {
        for (importer, package) in [("src/one.ts", "liba"), ("src/two.ts", "libb")] {
            let items = format!("{package}/src/items.ts");
            let ops = format!("{package}/src/ops.ts");
            rust.ensure_calls(importer, "pick", &[&items, &ops])?;
            rust.ensure_calls(importer, "conv", &[&items, &items])?;
            for name in ["sum", "now", "is_one"] {
                rust.ensure_calls(importer, name, &[&items])?;
            }
        }
        rust.ensure_calls(
            "src/whole.ts",
            "pick",
            &[
                "liba/src/items.ts",
                "libb/src/items.ts",
                "liba/src/ops.ts",
                "libb/src/ops.ts",
            ],
        )
    })
}

/// Default exports (a declaration, an arrow exported `as default`, a class, a
/// value), renames that swap two names, and a renaming chain.
#[test]
fn defaults_and_renames() -> TestResult {
    verify("relative", &["build"], |rust| {
        let calls = |item, files: &[&str]| rust.ensure_calls("src/uses.ts", item, files);
        let (plain, renamed) = ("src/plain.ts", "src/renamed.ts");
        calls(
            "pick",
            &["src/default_a.ts", "src/default_b.ts", "src/default_a.ts"],
        )?;
        calls("a", &[plain, renamed, renamed, renamed, renamed])?;
        calls("b", &[plain, renamed, renamed])
    })
}

/// `export *`: a local export wins, `default` is not exported, a name two
/// stars provide from different modules is not exported, and one they provide
/// from the same module is. TypeScript reports the ambiguous name.
#[test]
fn star_exports() -> TestResult {
    verify("stars", &["build", "--allow-type-errors"], |_| Ok(()))
}

/// Two modules that import each other, and a third declaring the same names.
#[test]
fn import_cycle() -> TestResult {
    verify("cycles", &["build"], |rust| {
        // `even(2)` is folded, which leaves the call through the namespace.
        rust.ensure_calls("src/b.ts", "even", &["src/a.ts"])?;
        for name in ["twice", "is_text"] {
            rust.ensure_calls("src/b.ts", name, &["src/a.ts"])?;
        }
        Ok(())
    })
}

/// Classes two modules read of each other through an import cycle: their
/// statics (fields written and read, methods, accessors, inherited ones), the
/// class as a value (`const C = Tree`, an argument, `instanceof`), and classes
/// that extend them once their module ran. Each import order lowers a different
/// module first, which reads the other's classes before they are declared.
#[test]
fn classes_through_an_import_cycle() -> TestResult {
    verify("class-cycles", &["build"], |rust| {
        rust.ensure_calls("src/b.ts", "grow", &["src/a.ts"])
    })
}

/// What a module declares, read through a namespace import, a namespace
/// re-exported by `export * as`, and named imports, in an import cycle:
/// statics and enum members through the namespace, a class expression, an
/// alias of a class, a value namespace, a function with a static, destructured
/// and uninitialized exports, a `let` the module writes, an anonymous default
/// class.
#[test]
fn declarations_through_namespaces_in_an_import_cycle() -> TestResult {
    verify("namespace-cycles", &["build"], |rust| {
        for name in ["geo_area", "scaled", "add"] {
            rust.ensure_calls("src/b.ts", name, &["src/a.ts"])?;
        }
        Ok(())
    })
}

/// Modules that read the bindings of a module still being evaluated, as
/// Node does: a `const`, `let` or class throws a `ReferenceError`; a `var`
/// reads `undefined`, and a member of it, of an enum or of a namespace throws
/// a `TypeError`; a function declaration is there already. A read in a
/// function called later sees the values.
#[test]
fn reads_before_a_module_is_evaluated() -> TestResult {
    verify("early-evaluation", &["build"], |rust| {
        rust.ensure_calls("src/b.ts", "f", &["src/a.ts", "src/a.ts"])?;
        rust.ensure_calls("src/c.ts", "f", &["src/a.ts", "src/a.ts"])
    })
}

/// A class whose base class a call computes, used through an import cycle by
/// its instances, its type and a subclass.
#[test]
fn computed_base_class_through_an_import_cycle() -> TestResult {
    verify("computed-base", &["build"], |_| Ok(()))
}

/// The statics of a class whose base class a call computes are refused with
/// that reason, with and without an import cycle.
#[test]
fn computed_base_class_statics_are_refused_by_reason() -> TestResult {
    for (file, text, message) in [
        (
            "src/b.ts",
            "import { Tree } from \"./a.ts\";\nexport function show(): string { return String(Tree.size); }\n",
            "the value of class `Tree` cannot be read here yet: a call computes its base class",
        ),
        (
            "src/main.ts",
            "function mk() { class B { static size = 4; } return B; }\nclass Tree extends mk() {}\nconsole.log(Tree.size);\n",
            "a class whose base class is computed by a call is not supported yet",
        ),
    ] {
        let project = project("computed-base", ImportOrder::Written)?;
        let root = project.path();
        fs::write(root.join(file), text)?;
        let Err(error) = smelt_in(root, &["build"]) else {
            return Err(format!("`{file}` was accepted").into());
        };
        ensure(
            error.to_string().contains(message),
            format!("`{file}`: {error}"),
        )?;
    }
    Ok(())
}

/// Copies of a class and of a binding: `export const K2 = Klass` of an
/// imported class beside `export { Klass as K3 }`, constants naming classes
/// after code ran (one typed `typeof Base`), and `export default count`, which
/// copies the `let` once where it stands while `export { count as default }`
/// is the binding itself.
#[test]
fn copies_of_classes_and_bindings() -> TestResult {
    verify("class-copies", &["build"], |_| Ok(()))
}

/// A module that calls into a module importing it, before and after the
/// declarations that module reads: a `const`, a copy of a class and
/// `export default f` throw a `ReferenceError` until their statement ran, as
/// in Node.
#[test]
fn reads_while_the_declaring_module_runs() -> TestResult {
    verify("own-evaluation", &["build"], |rust| {
        // `named` is only named, or handed to a function, before `NAMED`.
        let text = rust.text("src/a.ts")?;
        ensure(
            !text
                .to_lowercase()
                .contains("smelt_check_initialized__named"),
            format!("a read only named before its declaration is checked\n{text}"),
        )
    })
}

/// A copy of a class read through an import cycle before the copying module
/// ran throws a `ReferenceError`, whichever module the cycle runs first; read
/// later, it is the class.
#[test]
fn copy_of_a_class_read_early_through_an_import_cycle() -> TestResult {
    verify("copy-cycles", &["build"], |_| Ok(()))
}

/// Two constants that copy each other through an import cycle, typed and
/// untyped (a type error, TS7022, lowered anyway; resolving it used to
/// overflow the stack), build, and running them throws the `ReferenceError`
/// Node throws.
#[test]
fn constants_copying_each_other_through_an_import_cycle() -> TestResult {
    for (annotation, arguments) in [
        (": object", ["build"].as_slice()),
        ("", ["build", "--allow-type-errors"].as_slice()),
    ] {
        let project = project("copy-cycles", ImportOrder::Written)?;
        let root = project.path();
        for (file, text) in [
            (
                "src/main.ts",
                "import { A } from \"./m1.ts\";\nconsole.log(A);\n".to_owned(),
            ),
            (
                "src/m1.ts",
                format!("import {{ B }} from \"./m2.ts\";\nexport const A{annotation} = B;\n"),
            ),
            (
                "src/m2.ts",
                format!("import {{ A }} from \"./m1.ts\";\nexport const B{annotation} = A;\n"),
            ),
        ] {
            fs::write(root.join(file), text)?;
        }
        smelt_in(root, arguments)?;
        let Err(error) = cargo_run_manifest(&root.join("dist/Cargo.toml")) else {
            return Err(format!("`const A{annotation} = B` ran without an error").into());
        };
        ensure(
            error
                .to_string()
                .contains("ReferenceError: Cannot access 'A' before initialization"),
            format!("`const A{annotation} = B`: {error}"),
        )?;
    }
    Ok(())
}

/// A binding read through an import cycle by a module lowered before its own
/// gets the type the annotation, the checker or its initializer gives it, never
/// an erased one: a call of a function whose return type only its body says is
/// refused with the annotation it needs, and typed with it.
#[test]
fn binding_read_early_through_an_import_cycle_needs_a_known_type() -> TestResult {
    for (annotation, refused) in [("", true), (": { x: number; list: number[] }", false)] {
        let project = project("copy-cycles", ImportOrder::Written)?;
        let root = project.path();
        for (file, text) in [
            ("src/main.ts", "import \"./a.ts\";\n".to_owned()),
            (
                "src/a.ts",
                format!(
                    "import {{ show }} from \"./b.ts\";\nfunction make() {{ return {{ x: 1, list: [1, 2] }}; }}\nexport let o{annotation} = make();\nconsole.log(show());\n"
                ),
            ),
            (
                "src/b.ts",
                "import { o } from \"./a.ts\";\nexport function show(): number { return o.list.length + o.x; }\n"
                    .to_owned(),
            ),
        ] {
            fs::write(root.join(file), text)?;
        }
        let built = smelt_in(root, &["build"]);
        if refused {
            let Err(error) = built else {
                return Err("`export let o = make()` was accepted".into());
            };
            ensure(
                error.to_string().contains(
                    "`o` is read through an import cycle by a module lowered before this one, which cannot know its type yet (a function body of this module gives it): give it a type annotation",
                ),
                format!("`export let o = make()`: {error}"),
            )?;
            continue;
        }
        built?;
        let rust = GeneratedSources::read(root)?;
        ensure(
            !rust.text("src/b.ts")?.contains("SmeltUnknown"),
            format!("`o` is read erased\n{}", rust.text("src/b.ts")?),
        )?;
        ensure_eq(
            &cargo_run_manifest(&root.join("dist/Cargo.toml"))?,
            &"3\n".to_owned(),
            "annotated `o`",
        )?;
    }
    Ok(())
}

/// Two Python modules that define the same name, imported from TypeScript. The
/// TypeScript checker does not resolve a Python module, hence the flag.
#[test]
fn python_modules_defining_the_same_name() -> TestResult {
    for order in [ImportOrder::Written, ImportOrder::Reversed] {
        let project = project("python", order)?;
        let root = project.path();
        smelt_in(root, &["build", "--allow-type-errors"])?;
        GeneratedSources::read(root)?.ensure_calls(
            "src/main.ts",
            "pick",
            &["src/a.py", "src/b.py"],
        )?;
    }
    Ok(())
}

/// Separate processes hash differently, so a binding or a name that depended
/// on map order would differ between these builds.
#[test]
fn builds_are_identical() -> TestResult {
    for (case, arguments) in [
        ("packages", ["build"].as_slice()),
        ("relative", &["build"]),
        ("stars", &["build", "--allow-type-errors"]),
        ("cycles", &["build"]),
        ("class-cycles", &["build"]),
        ("namespace-cycles", &["build"]),
        ("early-evaluation", &["build"]),
    ] {
        let project = project(case, ImportOrder::Written)?;
        let root = project.path();
        let mut first = None;
        for build in 0..8_u8 {
            smelt_in(root, arguments)?;
            let texts = rust_files(&root.join("dist/src"))?
                .into_iter()
                .map(|file| Ok((file.clone(), fs::read_to_string(file)?)))
                .collect::<TestResult<Vec<_>>>()?;
            let expected = first.get_or_insert_with(|| texts.clone());
            ensure(
                *expected == texts,
                format!("{case}: build {build} differs from the first"),
            )?;
        }
    }
    Ok(())
}

/// An import of a name its module does not export, or that two stars make
/// ambiguous, is refused by name. It does not bind a same-named declaration of
/// another module, and neither does Node.
#[test]
fn unresolved_imports_are_refused() -> TestResult {
    for (import, message) in [
        (
            r#"import { h } from "./chain.ts";"#,
            "`h` is imported from `./chain.ts`, where two `export *` provide it from different modules, so it is not exported",
        ),
        (
            r#"import { missing as h } from "./chain.ts";"#,
            "`./chain.ts` has no export named `missing`",
        ),
    ] {
        let project = project("stars", ImportOrder::Written)?;
        let root = project.path();
        fs::write(
            root.join("src/main.ts"),
            format!(
                "import * as decoy from \"./decoy.ts\";\n{import}\nconsole.log(decoy.h(), h());\n"
            ),
        )?;
        let Err(error) = smelt_in(root, &["build", "--allow-type-errors"]) else {
            return Err(format!("`{import}` was accepted").into());
        };
        ensure(
            error.to_string().contains(message),
            format!("`{import}`: {error}"),
        )?;
    }
    Ok(())
}
