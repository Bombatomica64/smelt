//! What a project says of its own sources: its `tsconfig.json`, its
//! `package.json` and those of its packages, and the JSON it imports.

use std::fs;
use std::io;
use std::path::Path;
use std::process::Command;

use smelt_specialize::prereq::missing_prerequisite;

use crate::common::{
    NODE_ORACLE, TempProject, TestResult, ensure, ensure_build_prints, ensure_eq,
    node_runs_typescript, smelt_in, workspace_root,
};
use crate::verified_program;

/// The manifest of each project here.
const MANIFEST: &str = "[project]\nname = \"node-parity\"\nversion = \"0.1.0\"\n\n[sources]\nentries = [\"src/main.ts\"]\n\n[output]\ntarget = \"./dist\"\ncrate-name = \"node_parity\"\nbuild = false\n";

/// What the values of `importer_resolution` are declared as. A parameter typed by
/// the declarations of an installed package has that type.
const TYPED: [&str; 4] = [
    "let versions: SmeltList<f64>;",
    "let text: JsString;",
    "fn doubled(shape: &Shape) -> f64",
    "fn imported__module_common() -> Result<JsString,",
];

/// Copies the directory `from` to `to`, with all that is in it.
fn copy_directory(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for found in fs::read_dir(from)? {
        let entry = found?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_directory(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// The fixture project `name`, with its packages installed: those of the
/// workspace by a link, as a package manager does (`linked`: where, and the
/// directory in `packages`), and the one that is not, from `installed`, where
/// `typed` says.
pub(super) fn installed_project(
    name: &str,
    linked: &[(&str, &str)],
    typed: (&str, &str),
) -> TestResult<TempProject> {
    let fixtures = workspace_root()?.join("crates/smelt-transpiler/tests/fixtures/node-parity");
    let project = TempProject::new()?;
    let root = project.path();
    copy_directory(&fixtures.join(name), root)?;
    let place = |link: &str| -> io::Result<_> {
        let path = root.join(link);
        path.parent().map_or(Ok(()), fs::create_dir_all)?;
        Ok(path)
    };
    for (link, directory) in linked {
        std::os::unix::fs::symlink(root.join("packages").join(directory), place(link)?)?;
    }
    fs::rename(root.join("installed").join(typed.1), place(typed.0)?)?;
    fs::write(root.join("Smelt.toml"), MANIFEST)?;
    Ok(project)
}

/// The Rust the project at `root` was made into.
pub(super) fn generated(root: &Path) -> TestResult<String> {
    Ok(fs::read_dir(root.join("dist/src"))?
        .map(|entry| fs::read_to_string(entry?.path()))
        .collect::<Result<String, _>>()?)
}

/// Runs `src/main.ts` of the project at `root` in Node, with `options`, builds
/// and runs it with Smelt, and compares both with the golden output of `name`. Where Node
/// prints something else on purpose, its own is in `<name>.node.stdout`.
pub(super) fn agrees_with_node(root: &Path, name: &str, options: &[&str]) -> TestResult {
    let fixtures = workspace_root()?.join("crates/smelt-transpiler/tests/fixtures/node-parity");
    let expected = fs::read_to_string(fixtures.join(format!("{name}.stdout")))?;
    let of_node = fixtures.join(format!("{name}.node.stdout"));
    let node = if of_node.exists() {
        fs::read_to_string(of_node)?
    } else {
        expected.clone()
    };
    if node_runs_typescript() {
        let output = Command::new("node")
            .current_dir(root)
            .arg("--experimental-transform-types")
            .args(options)
            .arg("src/main.ts")
            .output()?;
        ensure_eq(
            &String::from_utf8_lossy(&output.stdout).as_ref(),
            &node.as_str(),
            format!("Node: {}", String::from_utf8_lossy(&output.stderr)),
        )?;
    } else {
        missing_prerequisite::<Box<dyn std::error::Error>>(name, NODE_ORACLE)?;
    }
    ensure_build_prints(root, &expected, "the generated program's stdout")
}

/// Behaviour, against Node: JSON imported by each way there is, a workspace
/// package by its name and by a path of its `exports`, the conditions a package
/// is read under (Node's, the project's own, `import` and `require`), a package
/// that is not built and names its source as its types, the project's own
/// `imports`, its aliases from `paths`, and the checks its `tsconfig.json`
/// turns off, in part in the file it extends.
///
/// Type preservation, on the same source: a value from a file only one
/// condition leads to has the type it has there, and so has one of JSON.
#[test]
fn project_resolution() -> TestResult {
    let project = installed_project(
        "project_resolution",
        &[
            ("node_modules/@w/tool", "tool"),
            ("node_modules/dual", "dual"),
            ("node_modules/unbuilt", "unbuilt"),
        ],
        ("node_modules/typed", "typed"),
    )?;
    let root = project.path();
    agrees_with_node(
        root,
        "project_resolution",
        &["--conditions", "source", "--import", "./aliases.mjs"],
    )?;
    let program = generated(root)?;
    ensure(
        ["let loaded: ListNamespace;", "let conditional: JsString;"]
            .iter()
            .all(|typed| program.contains(typed)),
        format!("a value of a package is not of its declared type:\n{program}"),
    )
}

/// Behaviour, against Node: what a specifier names depends on who asks. The same
/// alias in the project and in two of its packages is three files, the same
/// package name in those two is two packages, and a package with a file for
/// `import` and another for `require` is both, in one module and from a
/// `CommonJS` one. A module the manifest leaves out has the alias of its own
/// package, and a package that only one importer has is missing for the other.
///
/// Type preservation, on the same source: each value has the type of the file
/// its importer means, and so has one typed by the package the other importer
/// misses. A type of the module left out is checked as what it is.
#[test]
fn importer_resolution() -> TestResult {
    let project = installed_project(
        "importer_resolution",
        &[
            ("node_modules/left", "left"),
            ("node_modules/right", "right"),
            ("node_modules/dual", "dual"),
            ("packages/left/node_modules/versioned", "first"),
            ("packages/right/node_modules/versioned", "second"),
        ],
        ("packages/left/node_modules/shapes", "shapes"),
    )?;
    let root = project.path();
    let entries = "entries = [\"src/main.ts\"]";
    let excluding = format!("{entries}\nexclude = [\"packages/left/src/hidden.ts\"]");
    fs::write(
        root.join("Smelt.toml"),
        MANIFEST.replace(entries, &excluding),
    )?;
    agrees_with_node(root, "importer_resolution", &["--import", "./aliases.mjs"])?;
    let program = generated(root)?;
    ensure(
        TYPED.iter().all(|typed| program.contains(typed)),
        format!("a value is not of the type its importer gives it:\n{program}"),
    )?;
    // `Kind`, from the module left out, is the string its own alias leads to.
    let left = root.join("packages/left/src/index.ts");
    let wrong = format!(
        "{}export const wrong: Kind = 5;\n",
        fs::read_to_string(&left)?
    );
    fs::write(&left, wrong)?;
    let Err(refused) = smelt_in(root, &["build"]) else {
        return Err("a number is accepted for a type of the module left out".into());
    };
    ensure(
        refused
            .to_string()
            .contains("Type 'number' is not assignable to type 'string'"),
        refused.to_string(),
    )
}

/// Behaviour, against Node: declarations without a type in a project that turns
/// `noImplicitAny` and `noImplicitThis` off. Parameters of functions, methods,
/// setters and arrows, a pattern and a rest among them, class fields, members
/// and signatures of interfaces, a `let`, and `this` in a function.
///
/// The same source is refused where the project says nothing: it is the project's
/// word that lets it pass.
#[test]
fn untyped_declarations() -> TestResult {
    let source = fs::read_to_string(
        workspace_root()?
            .join("crates/smelt-transpiler/tests/fixtures/node-parity/untyped_declarations.ts"),
    )?;
    let project = TempProject::new()?;
    let root = project.path();
    fs::create_dir_all(root.join("src"))?;
    fs::write(root.join("src/main.ts"), source)?;
    fs::write(root.join("Smelt.toml"), MANIFEST)?;
    let Err(refused) = smelt_in(root, &["build"]) else {
        return Err("a strict project with untyped parameters is accepted".into());
    };
    ensure(refused.to_string().contains("TS7006"), refused.to_string())?;
    fs::write(
        root.join("tsconfig.json"),
        r#"{ "compilerOptions": { "noImplicitAny": false, "noImplicitThis": false } }"#,
    )?;
    agrees_with_node(root, "untyped_declarations", &[])
}

/// Behaviour, against Node: the variables a program says the global object has,
/// in a `declare global` block and in a declaration file, written in each way
/// there is (an assignment, an update, a logical one, a pattern, the head of a
/// loop) and read in a module that does not declare them. A `typeof` and an `in`
/// before one is there say so, and a binding of the same name is the binding.
///
/// Type preservation, on the same source: a read in the other module has the
/// type of the declaration, so `last ?? "none"` has a `string | undefined` on
/// its left.
#[test]
fn declared_globals() -> TestResult {
    let fixtures = workspace_root()?.join("crates/smelt-transpiler/tests/fixtures/node-parity");
    let project = TempProject::new()?;
    let root = project.path();
    copy_directory(&fixtures.join("declared_globals"), root)?;
    fs::write(
        root.join("Smelt.toml"),
        MANIFEST.replace(
            "[\"src/main.ts\"]",
            "[\"src/globals.d.ts\", \"src/main.ts\"]",
        ),
    )?;
    agrees_with_node(root, "declared_globals", &[])?;
    let program = generated(root)?;
    ensure(
        [
            "fn count() -> f64",
            "fn label() -> JsString",
            ".unwrap_or(smelt_text!(\"none\").clone())",
        ]
        .iter()
        .all(|typed| program.contains(typed)),
        format!("a read of a global is not of its declared type:\n{program}"),
    )
}

/// Behaviour, against Node: a bare read of a declared global throws a
/// `ReferenceError` until something sets it, where the read is evaluated: not
/// one behind a `false &&`, nor a `typeof` or an `in`.
///
/// Type preservation, on the same source: the read has the declared type.
#[test]
fn unset_declared_globals() -> TestResult {
    let program = verified_program("unset_declared_globals", &[])?;
    ensure(
        program.contains("fn later() -> f64") || program.contains("Fn() -> f64"),
        format!("a read of a global is not of its declared type:\n{program}"),
    )
}

/// Rule (ECMA-262 16.2.1.6.5, module evaluation): a constant's initializer runs
/// once, where the constant is declared. One that reads or calls a declared
/// global keeps the value it had then, for every module that imports the
/// constant, whatever the global is set to after.
///
/// Type preservation, on the same source: the constant has the declared type.
#[test]
fn constants_that_read_declared_globals() -> TestResult {
    let program = verified_program("declared_globals_in_constants", &["setup.ts", "values.ts"])?;
    ensure(
        program.contains("fn total(more: f64) -> f64"),
        format!("a constant read from a global is not of its declared type:\n{program}"),
    )
}

/// A declared global is read, and called, wherever an expression can stand: in a
/// parameter's default (after an earlier parameter too), a class field, a static
/// field, a template string, an exported object and a default export. What is
/// evaluated once keeps its value; what is evaluated at each call sees the
/// latest one.
///
/// Type preservation, on the same source: each has the declared type.
#[test]
fn declared_globals_in_every_place() -> TestResult {
    let program = verified_program("declared_global_uses", &["setup.ts", "uses.ts"])?;
    ensure(
        program.contains("width: f64") && program.contains("unit: JsString"),
        format!("a field set from a global is not of its declared type:\n{program}"),
    )
}

/// Rule (ECMA-262 13.2.5.5): an accessor of an object literal answers what its
/// function returns. An exported object with one is no table of functions, so
/// its getter is called at each read, in the module that imports it too.
#[test]
fn accessors_of_an_exported_object() -> TestResult {
    verified_program("exported_object_accessors", &["lib.ts"]).map(drop)
}
