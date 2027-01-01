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
    NODE_ORACLE, TempProject, TestResult, build_generated_tests, cargo_run_manifest,
    cargo_test_manifest, ensure, ensure_eq, ensure_program_prints, nested_cargo,
    node_runs_typescript, output_within, program_run_limit, remembered, run_generated_tests,
    smelt_in, tool_missing, workspace_root,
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
            // `import z = A.x` is a statement that runs where it stands, not
            // an import declaration.
            let (mut lines, rest): (Vec<_>, Vec<_>) = text.lines().partition(|line| {
                line.strip_prefix("import ").is_some_and(|rest| {
                    !rest
                        .split_once(' ')
                        .is_some_and(|(_, after)| after.starts_with("= "))
                })
            });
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

/// What the golden output of a fixture was taken from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Oracle {
    /// Node, which the test runs as well.
    Node,
    /// The JavaScript `tsc` emits for the program, run once by hand: Node's
    /// type stripping does not rewrite what `tsc` rewrites there.
    TscEmit,
}

/// Build `case` in both import orders, compare its output with the golden and
/// with Node, and run `check` on the generated sources of each build.
fn verify(
    case: &str,
    arguments: &[&str],
    check: impl Fn(&GeneratedSources) -> TestResult,
) -> TestResult {
    verify_against(case, arguments, Oracle::Node, check)
}

/// [`verify`], with the golden taken from `oracle`.
fn verify_against(
    case: &str,
    arguments: &[&str],
    oracle: Oracle,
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
        if oracle == Oracle::Node
            && let Some(node) = node_stdout(root, case)?
        {
            ensure_eq(&node, &expected, format!("{case} {order:?}: Node"))?;
        }
        smelt_in(root, arguments)?;
        check(&GeneratedSources::read(root)?)?;
        ensure_program_prints(root, &expected, format!("{case} {order:?}: generated Rust"))?;
    }
    Ok(())
}

/// The name of the generated file that has no source of its own: the types and
/// the start of the program.
const CRATE_ROOT: &str = "the crate root";

/// The generated Rust files, each under the source its header names.
struct GeneratedSources(BTreeMap<String, String>);

impl GeneratedSources {
    /// Read the crate generated in `root`.
    fn read(root: &Path) -> TestResult<Self> {
        let mut sources = BTreeMap::new();
        for file in rust_files(&root.join("dist/src"))? {
            let text = fs::read_to_string(&file)?;
            let header = text
                .lines()
                .find_map(|line| line.strip_prefix("// source: "))
                .or_else(|| file.ends_with("main.rs").then_some(CRATE_ROOT));
            if let Some(source) = header {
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

/// A package's generic function, called with types of the program: an interface
/// under another name, an alias, a class. The package knows none of them.
///
/// Each type has one body of it, at the declared type, however often it is asked
/// for.
#[test]
fn package_functions_at_the_types_of_the_program() -> TestResult {
    verify("declared-types", &["build"], |rust| {
        let partition = rust.text("liba/src/partition.ts")?;
        for (instance, element) in ["Order", "Line", "Item"].iter().enumerate() {
            let list = format!("SmeltList<{element}>");
            let signature = format!("fn partition_at_{instance}(data: &{list}, ");
            let declaration = partition
                .lines()
                .find(|line| line.contains(&signature))
                .ok_or_else(|| format!("no `{signature}` in:\n{partition}"))?;
            ensure(
                declaration.ends_with(&format!("-> ({list}, {list}) {{"))
                    && !declaration.contains("SmeltUnknown"),
                format!("not at `{element}`: {declaration}"),
            )?;
        }
        let bodies = partition.matches("fn partition_at_").count();
        ensure(bodies == 3, format!("{bodies} instances:\n{partition}"))
    })
}

/// Members that `declare module` adds to an interface, a generic interface, a
/// class and a generic class of another module, and to an interface of a package,
/// from several modules, with a parent and a type of the adding module.
///
/// Each is a member of the declared type, at its own type: a type parameter is
/// the one of the declaration added to.
#[test]
fn members_added_by_other_modules() -> TestResult {
    verify("added-members", &["build"], |rust| {
        let types = rust.text(CRATE_ROOT)?;
        for (name, members) in [
            (
                "Box_Inner<T>",
                &[
                    "size: f64,",
                    "value: T,",
                    "tag: Tag,",
                    "show: ::std::rc::Rc<dyn Fn(&T) -> JsString>,",
                ][..],
            ),
            (
                "TreeInner<T>",
                &["items: SmeltList<T>,", "last: Option<T>,"],
            ),
            (
                "PointInner",
                &[
                    "x: f64,",
                    "label: Option<JsString>,",
                    "weight: Option<f64>,",
                ],
            ),
            (
                "OptionsInner",
                &["a: f64,", "extra: SmeltPresence<JsString>,"],
            ),
        ] {
            let declared = types
                .split_once(&format!("struct {name} {{\n"))
                .and_then(|(_, rest)| rest.split("\n}").next())
                .ok_or_else(|| format!("no struct `{name}`"))?;
            for member in members {
                ensure(
                    declared.lines().any(|line| line.trim() == *member),
                    format!("`{name}` has no `{member}`:\n{declared}"),
                )?;
            }
        }
        Ok(())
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

/// The statics and the value of classes whose base class a call computes, read
/// through an import cycle: the class comes from a function of their module, from a
/// constant that holds one or what it answered, and from a module lowered later.
/// Each static field is a number of the class that has it.
#[test]
fn computed_base_class_statics_through_an_import_cycle() -> TestResult {
    verify("computed-base-statics", &["build"], |rust| {
        let types = rust.0.get(CRATE_ROOT).ok_or("no crate root")?;
        let statics = types
            .lines()
            .filter(|line| line.trim() == "size: f64,")
            .count();
        ensure(
            statics == 4,
            format!("{statics} of the 4 classes hold a number `size` of their own"),
        )
    })
}

/// A class whose base class a call computes is refused with that reason where
/// it cannot be lowered: its statics through an import cycle where no function
/// makes the base, and a function that returns a class it does not declare.
#[test]
fn computed_base_class_statics_are_refused_by_reason() -> TestResult {
    let through_a_cycle = [
        (
            "src/a.ts",
            "import { show } from \"./b.ts\";\nconst all = { mk(n: number) { return class { static size = n; x = 1; }; } };\nexport class Tree extends all.mk(3) {}\nexport function run(): void { console.log(show()); }\n",
        ),
        (
            "src/b.ts",
            "import { Tree } from \"./a.ts\";\nexport function show(): string { return String(Tree.size); }\n",
        ),
    ];
    let given_class = [(
        "src/main.ts",
        "class B { size(): number { return 4; } }\nfunction mk() { return B; }\nclass Tree extends mk() {}\nconsole.log(new Tree().size());\n",
    )];
    for (files, message) in [
        (
            &through_a_cycle[..],
            "the value of class `Tree` cannot be read here yet: a call computes its base class",
        ),
        (
            &given_class[..],
            "a class whose base class is computed by a call is not supported yet",
        ),
    ] {
        let project = project("computed-base", ImportOrder::Written)?;
        let root = project.path();
        for (file, text) in files {
            fs::write(root.join(file), text)?;
        }
        let Err(error) = smelt_in(root, &["build"]) else {
            return Err(format!("a program was accepted that says: {message}").into());
        };
        ensure(error.to_string().contains(message), error.to_string())?;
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
        // `named` is handed to a function before `NAMED`, so it may run: its
        // read is checked, and the check leaves its signature as it is.
        let text = rust.text("src/a.ts")?;
        ensure(
            text.contains("fn named() -> f64"),
            format!("a check changed the signature of `named`\n{text}"),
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
        remembered(root, || {
            let Err(error) = cargo_run_manifest(&root.join("dist/Cargo.toml")) else {
                return Err(format!("`const A{annotation} = B` ran without an error").into());
            };
            ensure(
                error
                    .to_string()
                    .contains("ReferenceError: Cannot access 'A' before initialization"),
                format!("`const A{annotation} = B`: {error}"),
            )
        })?;
    }
    Ok(())
}

/// A binding read through an import cycle by a module lowered before its own
/// gets the type a function body gives it, as it does with no cycle: the early
/// phase lowers the body (`import_cycles::type_reserved_functions_by_body`),
/// and the module's own lowering declares the function at that type. That
/// holds through a chain of calls and through a namespace import of a module
/// that lowers in between.
#[test]
fn slots_read_through_an_import_cycle_have_their_body_type() -> TestResult {
    verify("body-typed", &["build"], |_| Ok(()))?;
    let cycle = project("body-typed", ImportOrder::Written)?;
    smelt_in(cycle.path(), &["build"])?;
    let alone = project("body-typed", ImportOrder::Written)?;
    // The same reads, from a module that is not in the cycle.
    fs::write(
        alone.path().join("src/b.ts"),
        "export function show(): string {\n  return \"-\";\n}\n",
    )?;
    fs::write(
        alone.path().join("src/main.ts"),
        "import d, { o, u } from \"./a.ts\";\n\nconsole.log(o.n, o.tag, u.n, u.tag, d.n, d.tag);\n",
    )?;
    smelt_in(alone.path(), &["build"])?;
    for name in ["o", "u"] {
        ensure_eq(
            &slot_type(cycle.path(), name)?,
            &slot_type(alone.path(), name)?,
            format!("`{name}` read through the cycle"),
        )?;
    }
    // `export default mk()` through the cycle holds what `mk` returns, as the
    // emitted `mk` states it. (Without the cycle the slot is still erased; see
    // the PR's "Not fixed".)
    ensure_eq(
        &slot_type(cycle.path(), "default")?,
        &return_type(cycle.path(), "mk")?,
        "`default` read through the cycle",
    )
}

/// The return type the free function `name` has in the crate built in `root`.
fn return_type(root: &Path, name: &str) -> TestResult<String> {
    let prefix = format!("pub(crate) fn {name}() -> ");
    for file in rust_files(&root.join("dist/src"))? {
        let text = fs::read_to_string(&file)?;
        if let Some(ty) = text.lines().find_map(|line| {
            line.strip_prefix(&prefix)
                .and_then(|rest| rest.strip_suffix(" {"))
        }) {
            return Ok(ty.to_owned());
        }
    }
    Err(format!("no function `{name}` in {}", root.display()).into())
}

/// The type of the module slot holding the binding `name` in the crate built
/// in `root`.
fn slot_type(root: &Path, name: &str) -> TestResult<String> {
    let text = fs::read_to_string(root.join("dist/src/main.rs"))?;
    let wanted = name.to_uppercase();
    text.lines()
        .find_map(|line| {
            let (slot, ty) = line
                .trim()
                .strip_prefix("static SMELT_GLOBAL_")?
                .split_once(": ::std::cell::RefCell<")?;
            let named_slot = slot.strip_prefix("SMELT_IDENTITY__").unwrap_or(slot);
            let (named, index) = named_slot.rsplit_once('_')?;
            (named == wanted && index.chars().all(|digit| digit.is_ascii_digit()))
                .then(|| ty.split_once("> = ").map(|(slot_ty, _)| slot_ty.to_owned()))
                .flatten()
        })
        .ok_or_else(|| format!("no slot for `{name}`\n{text}").into())
}

/// A binding is initialized where its own declarator ends: a later declarator
/// of one statement reads an earlier one (`const a = 1, b = read()`), a
/// destructuring one included, also through an import cycle, and an earlier
/// declarator reading a later one throws, as in Node.
#[test]
fn bindings_are_initialized_where_their_declarator_ends() -> TestResult {
    verify("declarator-markers", &["build"], |_| Ok(()))
}

/// A function passed to a call or stored in an object may run from there on,
/// so a read it makes before the binding is initialized throws, as in Node.
/// The check throws through the panic channel: the functions on the way keep
/// their signatures, and an initializer the check guards runs once.
#[test]
fn reads_through_callbacks_and_stored_functions() -> TestResult {
    verify("early-callbacks", &["build"], |rust| {
        let text = rust.text("src/main.ts")?;
        for signature in ["fn show() -> ()", "fn read() -> f64"] {
            ensure(
                text.contains(signature),
                format!("a check changed `{signature}`\n{text}"),
            )?;
        }
        Ok(())
    })
}

/// A function returned from another function, or reached through a cast, may
/// run from there on: its read of a later binding is checked, and the lines
/// it prints before the read come first, as in Node.
#[test]
fn reads_through_returned_and_cast_functions() -> TestResult {
    verify("early-returned-and-cast", &["build"], |_| Ok(()))
}

/// `export default x`, `export const c = x` and `const c = x` of an imported
/// `let` copy the value `x` holds there, as for the module's own `let`.
#[test]
fn copies_of_imported_lets() -> TestResult {
    verify("changing-imports", &["build"], |_| Ok(()))
}

/// A test file's run evaluates the modules it imports first, each once, in
/// the order Node does: a stored function's checked read of a later binding
/// then finds it initialized, and a module body's effects are seen.
#[test]
fn test_files_evaluate_their_imports() -> TestResult {
    verify("test-file-imports", &["build"], |_| Ok(()))?;
    for order in [ImportOrder::Written, ImportOrder::Reversed] {
        let project = project("test-file-imports", order)?;
        let root = project.path();
        let manifest = fs::read_to_string(root.join("Smelt.toml"))?.replace(
            "entries = [\"src/main.ts\"]",
            "roots = [\"src\"]\nentries = [\"src/main.ts\"]\ntest-globs = [\"**/*.test.ts\"]",
        );
        fs::write(root.join("Smelt.toml"), manifest)?;
        smelt_in(root, &["build"])?;
        remembered(root, || {
            let printed = cargo_test_manifest(&root.join("dist/Cargo.toml"))?;
            ensure(
                printed.contains("test result: ok. 2 passed"),
                format!("test-file-imports {order:?}: generated tests\n{printed}"),
            )
        })?;
    }
    Ok(())
}

/// A test file that imports the program's entry evaluates its modules in
/// Node's order: its imports depth-first, each module once, the entry's body
/// without re-running the modules the entry imports. Compared with Node running
/// the same imports, in both import orders.
#[test]
fn test_file_importing_the_entry_evaluates_in_node_order() -> TestResult {
    let case = "test-file-entry-order";
    for order in [ImportOrder::Written, ImportOrder::Reversed] {
        let project = project(case, order)?;
        let root = project.path();
        let manifest = fs::read_to_string(root.join("Smelt.toml"))?.replace(
            "entries = [\"src/main.ts\"]",
            "roots = [\"src\"]\nentries = [\"src/main.ts\"]\ntest-globs = [\"**/*.test.ts\"]",
        );
        fs::write(root.join("Smelt.toml"), manifest)?;
        smelt_in(root, &["build"])?;
        remembered(root, || {
            let build = build_generated_tests(&mut nested_cargo(), &root.join("dist/Cargo.toml"))?;
            let output = run_generated_tests(build.executables(), |run| {
                run.arg("--nocapture");
            })?;
            let printed = String::from_utf8(output.stdout)?;
            ensure(
                output.status.success(),
                format!("{case} {order:?}: generated tests\n{printed}"),
            )?;
            let actual = printed
                .lines()
                .find(|line| line.starts_with("ACTUAL "))
                .ok_or_else(|| format!("{case} {order:?}: no ACTUAL line\n{printed}"))?
                .to_owned();
            if !node_runs_typescript() {
                tool_missing(case, &[NODE_ORACLE])?;
                return Ok(());
            }
            // Node runs the test file's own imports, in its order, and prints the
            // same value.
            let test_file = fs::read_to_string(root.join("src/main.test.ts"))?;
            let mut script = test_file
                .lines()
                .filter(|line| line.starts_with("import ") && !line.contains("vitest"))
                .map(|line| line.replace("\"./", "\"./src/"))
                .collect::<Vec<_>>()
                .join("\n");
            script.push_str("\nconsole.log(\"ACTUAL\", total() + xv);\n");
            fs::write(root.join("order.ts"), script)?;
            let mut node = Command::new("node");
            node.current_dir(root).args([
                "--experimental-transform-types",
                "--no-warnings",
                "order.ts",
            ]);
            let node_output = output_within(&mut node, program_run_limit(), case)?;
            let expected = String::from_utf8(node_output.stdout)?.trim_end().to_owned();
            ensure_eq(
                &actual,
                &expected,
                format!("{case} {order:?}: test file order against Node"),
            )
        })?;
    }
    Ok(())
}

/// A module that only declares functions or types has no function for its body,
/// and the modules that run code keep their order, each run once: one reached
/// only through such modules, one that such a module and another import in a
/// cycle, a test file's imports, and an entry that awaits.
#[test]
fn modules_that_do_nothing_are_left_out() -> TestResult {
    let case = "idle-modules";
    let bodies = |rust: &GeneratedSources| -> TestResult {
        // `chunk` keeps its own name: no body shares it.
        ensure(
            rust.text("src/chunk.ts")?.contains("fn chunk("),
            "`chunk` keeps its name in `chunk.ts`",
        )?;
        ensure_eq(
            &rust.text("src/chunk.ts")?.matches("fn ").count(),
            &1,
            "functions of `chunk.ts`",
        )?;
        ensure_eq(
            &rust.text("src/even.ts")?.matches("fn ").count(),
            &1,
            "functions of `even.ts`",
        )?;
        ensure(
            rust.text("src/shapes.ts").is_err(),
            "`shapes.ts` has types only, so no file of its own",
        )?;
        for file in ["src/log.ts", "src/zero.ts", "src/first.ts"] {
            ensure(
                rust.text(file)?.contains("() -> () {"),
                format!("`{file}` has a body that runs"),
            )?;
        }
        Ok(())
    };
    verify(case, &["build"], bodies)?;
    let project = project(case, ImportOrder::Written)?;
    let root = project.path();
    let manifest = fs::read_to_string(root.join("Smelt.toml"))?.replace(
        "entries = [\"src/main.ts\"]",
        "roots = [\"src\"]\nentries = [\"src/main.ts\"]\ntest-globs = [\"**/*.test.ts\"]",
    );
    fs::write(root.join("Smelt.toml"), manifest)?;
    smelt_in(root, &["build"])?;
    remembered(root, || {
        let printed = cargo_test_manifest(&root.join("dist/Cargo.toml"))?;
        ensure(
            printed.contains("test result: ok. 2 passed"),
            format!("{case}: generated tests\n{printed}"),
        )
    })
}

/// An error thrown while a module loads ends the program before the entry
/// runs, also when only modules that do nothing lead to it.
#[test]
fn module_behind_an_idle_one_throws_at_load() -> TestResult {
    let project = project("idle-then-throws", ImportOrder::Written)?;
    let root = project.path();
    if let Err(node) = node_stdout(root, "idle-then-throws") {
        ensure(
            node.to_string().contains("module failed"),
            format!("Node reports the module's error: {node}"),
        )?;
    }
    smelt_in(root, &["build"])?;
    remembered(root, || {
        let Err(failure) = cargo_run_manifest(&root.join("dist/Cargo.toml")) else {
            return Err("the program ends with the module's error".into());
        };
        let report = failure.to_string();
        ensure(
            report.contains("stdout:\nbefore 2\n\nstderr:") && report.contains("module failed"),
            format!("the first line printed, then the error: {report}"),
        )
    })
}

/// The Python side of [`modules_that_do_nothing_are_left_out`]: import-time
/// effects run in `python3`'s order, `__name__` is each module's own, and a
/// module attribute is read from outside.
#[test]
fn python_modules_that_do_nothing_are_left_out() -> TestResult {
    let case = "idle-python";
    let project = project(case, ImportOrder::Written)?;
    let root = project.path();
    let expected = fs::read_to_string(
        workspace_root()?
            .join("crates/smelt-transpiler/tests/fixtures/import-binding")
            .join(case)
            .join("stdout"),
    )?;
    if common::python_runs_corpus() {
        let output = output_within(
            Command::new("python3")
                .current_dir(root)
                .args(["-B", "src/main.py"]),
            program_run_limit(),
            case,
        )?;
        ensure_eq(
            &String::from_utf8(output.stdout)?,
            &expected,
            format!("{case}: python3"),
        )?;
    } else {
        tool_missing(case, &[common::PYTHON_ORACLE])?;
    }
    let manifest =
        fs::read_to_string(root.join("Smelt.toml"))?.replace("src/main.ts", "src/main.py");
    fs::write(root.join("Smelt.toml"), manifest)?;
    smelt_in(root, &["build"])?;
    ensure_eq(
        &GeneratedSources::read(root)?
            .text("src/quiet.py")?
            .matches("fn ")
            .count(),
        &1,
        "functions of `quiet.py`",
    )?;
    ensure_program_prints(root, &expected, format!("{case}: generated Rust"))
}

/// The declarations of one enum merge into one object, imported or read in
/// its own module: a later declaration continues the earlier one and reads its
/// members (`C = B + 1`, `D = A + 5`).
#[test]
fn merged_enum_declarations() -> TestResult {
    verify("enum-merging", &["build"], |_| Ok(()))
}

/// A field typed by an interface of overloaded call signatures, set to an `as
/// any` arrow, is called through an erased function; the result is checked back
/// into the class its signatures return, named through an export alias
/// (`export { Base as Alias }`), and that class's method is called on it.
#[test]
fn overloaded_field_result_is_the_class() -> TestResult {
    verify("overloaded-field-alias", &["build"], |_| Ok(()))?;
    let project = project("overloaded-field-alias", ImportOrder::Written)?;
    smelt_in(project.path(), &["build"])?;
    let mut typed = false;
    for file in rust_files(&project.path().join("dist/src"))? {
        typed |= fs::read_to_string(&file)?.contains("let again: Base;");
    }
    ensure(
        typed,
        "the call result `again` is the class `Base`, not `SmeltUnknown`",
    )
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

/// The generated Rust of `case`, built in the written import order, as one
/// text.
fn generated_text(case: &str) -> TestResult<String> {
    let project = project(case, ImportOrder::Written)?;
    smelt_in(project.path(), &["build"])?;
    let mut text = String::new();
    for file in rust_files(&project.path().join("dist/src"))? {
        text.push_str(&fs::read_to_string(&file)?);
    }
    Ok(text)
}

/// Each block of a namespace is a scope: a constant, a function, a class or a
/// nested namespace's constant that a block does not export is that block's
/// own, beside the same name in another block, exported or not, and is no
/// member of the namespace object. In one module and through an import.
#[test]
fn namespace_blocks_keep_their_own_declarations() -> TestResult {
    verify("namespace-blocks", &["build"], |_| Ok(()))?;
    let text = generated_text("namespace-blocks")?;
    for class in ["struct Kinds_1_K", "struct Kinds_2_K"] {
        ensure(
            text.contains(class),
            format!("each block's class `K` is a class of its own: no `{class}`"),
        )?;
    }
    Ok(())
}

/// A bare name in a later block of a namespace names what an earlier block
/// exports (`x` is `Util.x`), while each block keeps its own `t`. Node's type
/// stripping leaves the bare `x` unbound, so the golden is what the program
/// `tsc` emits prints.
#[test]
fn namespace_blocks_read_earlier_exports_by_bare_name() -> TestResult {
    verify_against("namespace-blocks-bare", &["build"], Oracle::TscEmit, |_| {
        Ok(())
    })
}

/// A namespace member is a property of the namespace object, which any module
/// can assign: `area.scale = 3` from an importer of a function merged with a
/// namespace, `=`, `+=` and `++` on a member nothing in its own module writes,
/// through a re-export, through `import * as`, inside a function, and on a
/// namespace merged with an imported class. The declaring module reads the
/// value the importer wrote, from one slot of the member's own type. An object
/// member read through the namespace is one object at every read.
#[test]
fn namespace_members_assigned_by_importers() -> TestResult {
    verify("namespace-writes", &["build"], |_| Ok(()))?;
    let text = generated_text("namespace-writes")?;
    for slot in ["AREA_SCALE", "COUNTER_N", "LEVEL_VALUE", "TALLY_COUNT"] {
        ensure(
            text.lines().any(|line| {
                line.contains(&format!("SMELT_GLOBAL_{slot}_"))
                    && line.contains("::std::cell::Cell<f64>")
            }),
            format!("the member importers assign is one `f64` slot: no `{slot}` slot"),
        )?;
    }
    Ok(())
}

/// A namespace is an `undefined` `var` until its first block runs: a member
/// read before then throws Node's `TypeError`, and once the first block ran
/// reads find the namespace, its later blocks included.
#[test]
fn namespace_member_read_before_its_first_block() -> TestResult {
    verify("namespace-early", &["build"], |_| Ok(()))
}

/// A `var` read before its declaration runs is `undefined`, from a function
/// of its own module and through an import cycle; a type that admits
/// `undefined` reads it as such.
#[test]
fn vars_read_before_their_declaration() -> TestResult {
    verify("var-early", &["build"], |_| Ok(()))
}

/// An exported constant whose initializer has no modelled type (`typeof
/// globalThis` built by `||` over an immediately called function) is still
/// the value its declaration made: the importer sees the global object itself,
/// not a stand-in that answers `function` and fails `===`.
#[test]
fn an_erased_exported_constant_is_its_real_value() -> TestResult {
    verify("erased-host", &["build"], |_| Ok(()))
}

/// An export that copies an imported `let` or `var` (`export const x = v`,
/// `export let`, `export var`, two declarators, `const x = v; export { x }`,
/// `export default v`, and through an import cycle) is the value the original
/// held when the declaration ran, read at module level and from a function,
/// after the original was reassigned. Each copy is one slot of its own
/// declared type.
#[test]
fn exported_copies_of_imported_bindings() -> TestResult {
    verify("exported-copies", &["build"], |_| Ok(()))?;
    let text = generated_text("exported-copies")?;
    for slot in [
        "COPY_VAR",
        "COPY_LET",
        "COPY_MOVING",
        "LET_COPY",
        "VAR_COPY",
        "PAIR_A",
        "PAIR_B",
        "NAMED",
        "DEFAULT",
        "VIA_CYCLE",
    ] {
        ensure(
            text.lines().any(|line| {
                line.contains(&format!("static SMELT_GLOBAL_{slot}_"))
                    && line.contains("::std::cell::Cell<f64>")
            }),
            format!("the exported copy is one `f64` slot: no `{slot}` slot"),
        )?;
    }
    // A copy of every kind of value, by `const`, `let` and `var`, annotated
    // (`_T`) or not, is one slot of the declaration's static type (`OBJ`'s is
    // the struct of `{ v: number }`).
    for (kind, ty) in [
        ("OBJ", "::std::cell::RefCell<SmeltRecord6a113f18551fd6bb>"),
        ("ARR", "::std::cell::RefCell<SmeltList<f64>>"),
        ("INST", "::std::cell::RefCell<Box_>"),
        ("FN", "::std::cell::RefCell<::std::rc::Rc<dyn Fn() -> f64>>"),
        ("STR", "::std::cell::RefCell<JsString>"),
        ("OPT", "::std::cell::RefCell<Option<f64>>"),
        ("UNION", "::std::cell::RefCell<SmeltUnion"),
    ] {
        for declared in ["CONST", "LET", "VAR"] {
            for annotated in ["", "_T"] {
                let slot = format!("static SMELT_GLOBAL_{kind}_{declared}{annotated}_");
                ensure(
                    text.lines()
                        .any(|line| line.contains(&slot) && line.contains(ty)),
                    format!("the copy is one `{ty}` slot: no `{slot}` slot"),
                )?;
            }
        }
    }
    ensure(
        !text.contains("= smelt_unmodeled_import();"),
        "every copy reads its own slot",
    )?;
    Ok(())
}

/// `M["k"]`, `` M[`k`] `` and `M[key]` of a `const key = "k"` read and write
/// the member `k` of a namespace `M` (`import * as M`, `import { Ns as M }`, a
/// local `namespace M`), and only of it: a parameter, local, catch, loop,
/// destructured, arrow, function or class binding spelled `M` is its own
/// object, whose missing key reads `undefined`. So is a local binding spelled
/// like an import a function hands to `reduce`, `map`, `join` or
/// `instanceof`.
#[test]
fn namespace_keys_resolve_by_binding() -> TestResult {
    verify("namespace-key-shadowing", &["build"], |_| Ok(()))
}

/// Every write to a namespace `let` or `var` member is one: in its own block,
/// in a later block, at module level, nested in `if`, loops, `try` and
/// `switch`, compound, `++`/`--` and through array destructuring, in a nested
/// namespace too, and so is a module-level write to an `export let`. The
/// member is one slot every reader, importers included, reads.
#[test]
fn namespace_members_written_anywhere() -> TestResult {
    verify("namespace-member-writes", &["build"], |_| Ok(()))?;
    let text = generated_text("namespace-member-writes")?;
    for slot in ["A_X", "A_V", "A_N", "B_C_DEPTH", "PLAIN", "UNREAD", "Q_Q"] {
        ensure(
            text.lines().any(|line| {
                line.contains(&format!("static SMELT_GLOBAL_{slot}_"))
                    && line.contains("::std::cell::Cell<f64>")
            }),
            format!("the written member is one `f64` slot: no `{slot}` slot"),
        )?;
    }
    Ok(())
}

/// An exported binding initialized by code runs that code once, where the
/// declaration stands, and every reader shares the value it made: a call
/// (`export const n = tick()`), an object or array holding one, a default
/// export, a namespace member (`namespace N { export const a = init() }`),
/// written through by importers and read by the declaring module. A module's
/// import of its own exports (`import self from "./boxes.ts"`, a function
/// declared below its reader, a class, a `let`, an anonymous default
/// function, an object or array constant, a class instance, a default and a
/// named import of one binding together, the entry module's own export)
/// reads the declaration itself. Each value keeps its own type.
#[test]
fn exported_bindings_are_initialized_once() -> TestResult {
    verify("exported-once", &["build"], |_| Ok(()))?;
    let text = generated_text("exported-once")?;
    for erased in ["SmeltUnknown", "smelt_unmodeled_import"] {
        ensure(
            !text.contains(erased),
            format!("every binding keeps its type: found `{erased}`"),
        )?;
    }
    for (slot, ty) in [
        ("N", "::std::cell::Cell<f64>"),
        ("S", "::std::cell::RefCell<JsString>"),
        (
            "SMELT_IDENTITY__O",
            "::std::cell::RefCell<SmeltRecord708c88751cb8083e>",
        ),
        ("SMELT_IDENTITY__XS", "::std::cell::RefCell<SmeltList<f64>>"),
        (
            "DEFAULT",
            "::std::cell::RefCell<SmeltRecordefdb45b0b578550a>",
        ),
        ("N_A", "::std::cell::RefCell<SmeltList<f64>>"),
        ("LEVEL", "::std::cell::Cell<f64>"),
        ("MADE", "::std::cell::RefCell<Made>"),
    ] {
        ensure(
            text.lines().any(|line| {
                line.contains(&format!("static SMELT_GLOBAL_{slot}_")) && line.contains(ty)
            }),
            format!("the exported value is one `{ty}` slot: no `{slot}` slot"),
        )?;
    }
    self_imports_share_their_declaration_slot(&text)
}

/// An exported object literal takes its record from its importers' uses as from
/// its own module's: a named, renamed and default import, a member of a
/// namespace import, `export { x as y } from`, an exported alias, a list of
/// literals, and a parameter typed by an interface only the importer declares.
/// The object is one to all of them. A literal whose uses nobody can list keeps
/// its dictionary: one whose importer observes its keys (`keyed`), one
/// whose module's namespace object is handed on (`whole`) or loaded while the
/// program runs (`late`), and one the entry module exports again (`shown`).
#[test]
fn exported_literals_take_the_record_of_their_importers() -> TestResult {
    verify("exported-literals", &["build"], |_| Ok(()))?;
    let text = generated_text("exported-literals")?;
    for (binding, record) in [
        ("SMELT_IDENTITY__POINT", true),
        ("SMELT_IDENTITY__NESTED", true),
        ("SMELT_IDENTITY__ROWS", true),
        ("SMELT_IDENTITY__SETTINGS", true),
        ("SMELT_IDENTITY__FALLBACK", true),
        ("SMELT_IDENTITY__AGAIN", true),
        ("SMELT_IDENTITY__WIDENED", true),
        ("SMELT_IDENTITY__KEYED", false),
        ("SMELT_IDENTITY__SEEN_WHOLE", false),
        ("SMELT_IDENTITY__LATE", false),
        ("SMELT_IDENTITY__SHOWN", false),
    ] {
        let slot = text
            .lines()
            .find(|line| line.contains(&format!("static SMELT_GLOBAL_{binding}_")))
            .ok_or_else(|| format!("no `{binding}` slot"))?;
        ensure(
            slot.contains("SmeltUnknown") != record,
            format!("`{binding}` is a record struct ({record}): {slot}"),
        )?;
    }
    Ok(())
}

/// A self-import of a binding whose initializer runs code (`selfobj.ts`, and
/// the entry module's own `stamp`) is that binding: the alias and the
/// declaration's name read ONE typed slot, whichever name created it, and an
/// alias of a `let` or a class instance has no slot of its own.
fn self_imports_share_their_declaration_slot(text: &str) -> TestResult {
    for (names, ty) in [
        (
            ["OBJ", "O2"],
            "::std::cell::RefCell<SmeltRecord0f8f4eda01efa67f>",
        ),
        (["LIST", "L2"], "::std::cell::RefCell<SmeltList<f64>>"),
        (
            ["STAMP", "STAMPED"],
            "::std::cell::RefCell<SmeltRecord<JsString, f64>>",
        ),
    ] {
        let slots = text
            .lines()
            .filter(|line| {
                names.iter().any(|name| {
                    line.contains(&format!("static SMELT_GLOBAL_SMELT_IDENTITY__{name}_"))
                })
            })
            .collect::<Vec<_>>();
        ensure(
            slots.len() == 1 && slots.iter().all(|line| line.contains(ty)),
            format!("`{names:?}` share one `{ty}` slot: {slots:?}"),
        )?;
    }
    for alias in ["LV2", "M2"] {
        ensure(
            !text.contains(&format!("static SMELT_GLOBAL_{alias}_")),
            format!("the self-import `{alias}` has a slot of its own"),
        )?;
    }
    Ok(())
}

/// An import of the module's own binding read before the declaration runs is
/// in the binding's temporal dead zone, as its own name is: Node throws a
/// `ReferenceError`, in the entry module and in an imported one. After the
/// declaration it is the binding (`v2 === val`), never an unmodeled import.
#[test]
fn self_import_read_before_its_declaration() -> TestResult {
    verify("self-import-early", &["build"], |_| Ok(()))?;
    let text = generated_text("self-import-early")?;
    ensure(
        !text.contains("= smelt_unmodeled_import();"),
        "a self-import reads the declaration, not an unmodeled import",
    )
}

/// An exported binding whose initializer waits is evaluated once, by the
/// entry module's body where its declaration runs, and the module's own
/// functions push into that one list: `load` runs once and three pushes land.
/// A private one a function reads is one slot the body stores and writes; one
/// only the body reads is a local, even where another function writes a local
/// of the same name.
#[test]
fn exported_awaited_binding_is_stored_by_the_module_body() -> TestResult {
    verify("exported-awaited", &["build"], |_| Ok(()))?;
    let text = generated_text("exported-awaited")?;
    let slots = |name: &str| {
        text.lines()
            .filter(|line| line.contains(&format!("static SMELT_GLOBAL_{name}_")))
            .collect::<Vec<_>>()
    };
    ensure(
        slots("STORE")
            .iter()
            .any(|line| line.contains("SmeltRecord7590633ea3aa0d5b"))
            && text.contains(
                "struct SmeltRecord7590633ea3aa0d5bInner {\n    items: SmeltList<f64>,\n}",
            ),
        "the awaited export is one slot of the struct of `{ items: number[] }`",
    )?;
    ensure(
        slots("TOTAL").len() == 1,
        format!("one slot for the private `total`: {:?}", slots("TOTAL")),
    )?;
    ensure(
        slots("SUM").is_empty(),
        "a binding only the body reads takes no slot",
    )
}

/// `key in table` on an exported object another module writes and deletes
/// keys of asks the live object, both in the declaring module and in the
/// importer: the answer is never folded from the literal's keys.
#[test]
fn membership_in_a_written_export_reads_the_live_object() -> TestResult {
    verify("exported-in-changing", &["build"], |_| Ok(()))
}

/// An exported binding whose initializer is evaluated is created once, where
/// its declaration runs, and every reader reads that one value, whatever its
/// type: a call declared `any` or `unknown`, an object literal, a method call,
/// `new`, an immediately called arrow and a conditional, read by a function of
/// the declaring module, one importer and two importers. The call count stays
/// at one per binding and the importers see the same object. A value the
/// source types `any` or `unknown` is a `SmeltUnknown` slot, one per binding,
/// and the `{ n: number }` the method declares is a slot of its struct.
#[test]
fn exported_any_values_are_made_once() -> TestResult {
    verify("exported-once-any", &["build"], |_| Ok(()))?;
    let text = generated_text("exported-once-any")?;
    for (slot, ty) in [
        ("AS_ANY", "RefCell<SmeltUnknown>"),
        ("AS_UNKNOWN", "RefCell<SmeltUnknown>"),
        ("VIA_METHOD", "RefCell<SmeltRecordac140f540d8c3b67>"),
        ("CONSTRUCTED", "RefCell<Made>"),
        (
            "SMELT_IDENTITY__LITERAL",
            "RefCell<SmeltRecord<JsString, f64>>",
        ),
        ("IIFE", "RefCell<SmeltRecord<"),
        ("CHOSEN", "RefCell<SmeltRecord<"),
    ] {
        let slots = text
            .lines()
            .filter(|line| line.contains(&format!("static SMELT_GLOBAL_{slot}_")))
            .collect::<Vec<_>>();
        ensure(
            slots.len() == 1 && slots.iter().all(|line| line.contains(ty)),
            format!("`{slot}` is one `{ty}` slot: {slots:?}"),
        )?;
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

/// A binding named like a value namespace is that binding where it is in
/// scope (a parameter, a variable, a catch or loop binding, a destructured
/// name, an inner function or class), for a namespace of the module and for an
/// imported one; and the name a class expression gives itself is the class in
/// its own body, even beside a parameter named like the binding.
#[test]
fn namespace_names_are_shadowed_by_local_bindings() -> TestResult {
    verify("namespace-shadowing", &["build"], |_| Ok(()))
}

/// Inside a namespace a type name and a value name resolve apart: a member
/// constant does not capture an outer type of its name, and a member
/// interface does not capture an outer constant. The parameter keeps its
/// declared type.
#[test]
fn namespace_references_resolve_types_and_values_apart() -> TestResult {
    verify("namespace-names", &["build"], |_| Ok(()))?;
    let text = generated_text("namespace-names")?;
    ensure(
        text.contains("fn labels_show(v: JsString) -> JsString"),
        "`show(v: label): label` keeps `string` for the type `label`",
    )
}

/// `import y = A.x` of a member that changes copies it where the statement
/// stands, in a namespace and at the top level, as one slot of the member's
/// type; an alias of a namespace (`import S = Shapes`, and `import X = A.B`
/// of an imported one, read in values and types, at the top level or in a
/// namespace block) names it, and a class read
/// through its namespace in a later block is the class.
#[test]
fn namespace_aliases_copy_changing_members_and_name_the_rest() -> TestResult {
    verify("namespace-aliases", &["build"], |_| Ok(()))?;
    let text = generated_text("namespace-aliases")?;
    for slot in ["COPIES_Y", "Z"] {
        ensure(
            text.lines().any(|line| {
                line.contains(&format!("static SMELT_GLOBAL_{slot}_"))
                    && line.contains("::std::cell::Cell<f64>")
            }),
            format!("the copy is one `f64` slot: no `{slot}` slot"),
        )?;
    }
    Ok(())
}

/// A string key off a namespace (`A.B["w"] = 7`, `Cfg["level"]`) is the
/// member it names, read and written from an importer; a namespace reached
/// through a namespace import (`M.Shown`) is the namespace object.
#[test]
fn namespace_members_by_string_key() -> TestResult {
    verify("namespace-keys", &["build"], |_| Ok(()))?;
    let text = generated_text("namespace-keys")?;
    ensure(
        text.lines().any(|line| {
            line.contains("static SMELT_GLOBAL_A_B_W_") && line.contains("::std::cell::Cell<f64>")
        }),
        "`A.B.w`, written by its importer, is one `f64` slot",
    )
}

/// The namespace shapes with no correct lowering yet are refused by what they
/// are, never lowered to a wrong value: a member read before the block that
/// declares it ran (`undefined` in JavaScript, a `TypeError` for a call), a
/// namespace function declaring `this` (a call through the namespace passes
/// the namespace object), `import z = A.x` of an imported member that is no
/// namespace (JavaScript copies it), and a namespace read before its first
/// block (`undefined`). A message quotes the source's spelling, never the
/// path a name is lowered by.
#[test]
fn namespace_shapes_without_a_lowering_are_refused() -> TestResult {
    let cases = [
        (
            "namespace U { export const x = 1; export function getY(): number { return U.y; } }\n\
             console.log(String(U.getY()));\n\
             namespace U { export const y = 2; }\n",
            "",
            "`U.y` can be read before the namespace block that declares it runs",
        ),
        (
            "namespace U { export function first(): string { return \"a\"; } }\n\
             let r = \"\";\n\
             try { r = U.second(); } catch (e) { r = \"threw\"; }\n\
             console.log(r, U.first());\n\
             namespace U { export function second(): string { return \"b\"; } }\n",
            "",
            "`U.second` can be read before the namespace block that declares it runs",
        ),
        (
            "namespace N { export const v = 1; export function get(this: { v: number }): number { return this.v; } }\n\
             console.log(N.get());\n",
            "",
            "the function `get` of namespace `N` declares `this`",
        ),
        (
            "import { A } from \"./m.ts\";\nimport z = A.x;\nA.set(5);\nconsole.log(A.x, z);\n",
            "export namespace A { export let x = 1; export function set(v: number): void { x = v; } }\n",
            "`import .. = A.x` names a member of another module that is no namespace",
        ),
        // The namespace itself is `undefined` before its first block runs.
        (
            "console.log(typeof Late);\nnamespace Late { export const v = 1; }\nconsole.log(typeof Late);\n",
            "",
            "`Late` can be read before its first namespace block runs",
        ),
        // A message names what the source spells, never a block's own path.
        (
            "import { Outer } from \"./m.ts\";\nnamespace L { export import D = Outer.In; }\nconsole.log(L.D.v);\n",
            "export namespace Outer { export namespace In { export const v = 5; } }\n",
            "unresolved identifier `L.D`",
        ),
    ];
    for (main, imported, message) in cases {
        let project = project("namespace-early", ImportOrder::Written)?;
        let root = project.path();
        fs::write(root.join("src/main.ts"), main)?;
        if !imported.is_empty() {
            fs::write(root.join("src/m.ts"), imported)?;
        }
        let Err(error) = smelt_in(root, &["build"]) else {
            return Err(format!("accepted:\n{main}").into());
        };
        ensure(
            error.to_string().contains(message),
            format!("{main}: {error}"),
        )?;
    }
    Ok(())
}

/// A body that stands above the exported binding it reads (a function, an
/// exported arrow, a class method, a namespace function, and a self-import
/// alias of the binding) reads the initialized binding when it is called after
/// the module evaluated, and throws `ReferenceError` when called before the
/// declaration ran. Rule (ECMA-262): a function body resolves a module binding
/// when it runs, wherever it stands and whether or not the binding is exported.
/// The exported object and array literals read there are each ONE typed slot
/// (the struct of its declared object type, `SmeltList<f64>`), never an empty default
/// fabricated at the reader.
#[test]
fn exported_binding_read_from_a_body_above_it() -> TestResult {
    verify("exported-read-above", &["build"], |sources| {
        let lib = sources.text("lib.ts")?;
        for fabricated in ["SmeltRecord::from([])", "Vec::new()"] {
            ensure(
                !lib.contains(fabricated),
                format!("a read above its declaration fabricated `{fabricated}`"),
            )?;
        }
        Ok(())
    })?;
    let text = generated_text("exported-read-above")?;
    for (slot, ty) in [
        ("OBJ", "::std::cell::RefCell<SmeltRecord588eebb19150d038>"),
        ("ARR", "::std::cell::RefCell<SmeltList<f64>>"),
        (
            "NS_ONLY",
            "::std::cell::RefCell<SmeltRecord806a8ece36d1f09e>",
        ),
    ] {
        let slots = text
            .lines()
            .filter(|line| line.contains(&format!("static SMELT_GLOBAL_{slot}_")))
            .collect::<Vec<_>>();
        ensure(
            slots.len() == 1 && slots.iter().all(|line| line.contains(ty)),
            format!("`{slot}` is one `{ty}` slot: {slots:?}"),
        )?;
    }
    Ok(())
}

/// What a module assigns while it is evaluated counts for a read through the
/// namespace the promise of `import("./state")` gives, wherever the namespace
/// goes. It does not count once an import hands the namespace out: `early.ts`,
/// which `state.ts` imports, has it while `state.ts` still runs, and Node prints
/// `undefined`.
#[test]
fn a_namespace_an_import_hands_out_early_proves_nothing() -> TestResult {
    let main = "import { level } from \"./read.ts\";\n\
         import(\"./state.ts\").then((state) => console.log(level(state)));\n";
    let read = "export function level(state: typeof import(\"./state.ts\")): number { return state.level; }\n";
    let state = "export let level: number;\nlevel = 3;\n";
    let early = "import * as state from \"./state.ts\";\nimport { level } from \"./read.ts\";\n\
         console.log(level(state));\n";
    let build = |state_text: &str| -> TestResult<Result<String, String>> {
        let project = TempProject::new()?;
        let root = project.path();
        fs::create_dir_all(root.join("src"))?;
        for (name, text) in [
            ("main", main),
            ("read", read),
            ("state", state_text),
            ("early", early),
        ] {
            fs::write(root.join(format!("src/{name}.ts")), text)?;
        }
        fs::write(
            root.join("Smelt.toml"),
            "[project]\nname = \"early-namespace\"\nversion = \"0.1.0\"\n\n[sources]\n\
             entries = [\"src/main.ts\"]\n\n[output]\ntarget = \"./dist\"\n\
             crate-name = \"early_namespace\"\nbuild = false\n",
        )?;
        Ok(smelt_in(root, &["build"]).map_err(|error| error.to_string()))
    };
    if let Err(message) = build(state)? {
        return Err(format!("the promised namespace is refused: {message}").into());
    }
    let refusal = build(&format!("import \"./early.ts\";\n{state}"))?.err();
    ensure(
        refusal.as_ref().is_some_and(|message| {
            message.contains("smelt::absent-read") && message.contains("cannot prove `level`")
        }),
        format!("expected a refusal of the read in `read.ts`, got: {refusal:?}"),
    )
}

/// A read of a module `let` in another module is refused where the program
/// really runs it before the assignment (`SmeltError::absent_read`): the walk
/// follows calls across modules in evaluation order. An importer calls the
/// reader before the setter; a module of an import cycle runs, before its own
/// assignment, a function of its importer that calls the reader. Node prints
/// `undefined` for both. The setter called first compiles
/// (`node_parity_tests::absent_read_setter_in_another_module`).
#[test]
fn reads_another_module_can_run_unassigned_are_refused() -> TestResult {
    let getter_first = (
        "import { setLevel, getLevel } from \"./state.ts\";\nconsole.log(getLevel());\nsetLevel(3);\n",
        "let level: number;\n\
         export function setLevel(n: number): void { level = n; }\n\
         export function getLevel(): number { return level; }\n",
        [
            "state.ts:3:45: error[smelt::absent-read]: cannot prove `level` (declared at line 1, \
             column 5) is assigned whenever this read runs: the statement at line 2 of `",
            "main.ts` runs it on a path that has not assigned it yet",
        ],
    );
    let cycle = (
        "import { getLevel } from \"./state.ts\";\n\
         export function show(): number { return getLevel(); }\nconsole.log(show());\n",
        "import { show } from \"./main.ts\";\nlet level: number;\n\
         export function getLevel(): number { return level; }\nconsole.log(show());\nlevel = 3;\n",
        [
            "state.ts:3:45: error[smelt::absent-read]: cannot prove `level` (declared at line 2, \
             column 5) is assigned whenever this read runs: the statement at line 4 runs it on a \
             path that has not assigned it yet",
            "",
        ],
    );
    for (main, state, refusal) in [getter_first, cycle] {
        let project = TempProject::new()?;
        let root = project.path();
        fs::create_dir_all(root.join("src"))?;
        fs::write(root.join("src/main.ts"), main)?;
        fs::write(root.join("src/state.ts"), state)?;
        fs::write(
            root.join("Smelt.toml"),
            "[project]\nname = \"absent-read\"\nversion = \"0.1.0\"\n\n[sources]\n\
             entries = [\"src/main.ts\"]\n\n[output]\ntarget = \"./dist\"\n\
             crate-name = \"absent_read\"\nbuild = false\n",
        )?;
        let Err(error) = smelt_in(root, &["build"]) else {
            return Err(format!("accepted:\n{main}\n{state}").into());
        };
        let message = error.to_string();
        for part in refusal {
            ensure(
                message.contains(part),
                format!("expected `{part}`, got: {message}"),
            )?;
        }
    }
    Ok(())
}
