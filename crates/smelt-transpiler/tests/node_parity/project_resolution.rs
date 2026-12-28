//! What a project says of its own sources: its `tsconfig.json`, its
//! `package.json` and those of its packages, and the JSON it imports.

use std::fs;
use std::io;
use std::path::Path;
use std::process::Command;

use smelt_specialize::prereq::missing_prerequisite;

use crate::common::{
    NODE_ORACLE, TempProject, TestResult, cargo_run_manifest, ensure, ensure_eq,
    node_runs_typescript, smelt_in, workspace_root,
};

/// The manifest of each project here.
const MANIFEST: &str = "[project]\nname = \"node-parity\"\nversion = \"0.1.0\"\n\n[sources]\nentries = [\"src/main.ts\"]\n\n[output]\ntarget = \"./dist\"\ncrate-name = \"node_parity\"\nbuild = false\n";

/// Copies the directory `from` to `to`, with all that is in it.
fn copy_directory(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_directory(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// The fixture project, with its packages installed: those of the workspace by
/// a link, as a package manager does, and the one that is not by a copy.
fn installed_project() -> TestResult<TempProject> {
    let fixture = workspace_root()?
        .join("crates/smelt-transpiler/tests/fixtures/node-parity/project_resolution");
    let project = TempProject::new()?;
    let root = project.path();
    copy_directory(&fixture, root)?;
    let modules = root.join("node_modules");
    fs::create_dir_all(modules.join("@w"))?;
    for (name, directory) in [
        ("@w/tool", "tool"),
        ("dual", "dual"),
        ("unbuilt", "unbuilt"),
    ] {
        std::os::unix::fs::symlink(root.join("packages").join(directory), modules.join(name))?;
    }
    fs::rename(root.join("installed/typed"), modules.join("typed"))?;
    fs::write(root.join("Smelt.toml"), MANIFEST)?;
    Ok(project)
}

/// Runs `src/main.ts` of the project at `root` in Node, with `options`, builds
/// and runs it with Smelt, and compares both with the golden output of `name`.
fn agrees_with_node(root: &Path, name: &str, options: &[&str]) -> TestResult {
    let fixtures = workspace_root()?.join("crates/smelt-transpiler/tests/fixtures/node-parity");
    let expected = fs::read_to_string(fixtures.join(format!("{name}.stdout")))?;
    if node_runs_typescript() {
        let output = Command::new("node")
            .current_dir(root)
            .arg("--experimental-transform-types")
            .args(options)
            .arg("src/main.ts")
            .output()?;
        ensure_eq(
            &String::from_utf8_lossy(&output.stdout).as_ref(),
            &expected.as_str(),
            format!("Node: {}", String::from_utf8_lossy(&output.stderr)),
        )?;
    } else {
        missing_prerequisite::<Box<dyn std::error::Error>>(name, NODE_ORACLE)?;
    }
    smelt_in(root, &["build"])?;
    let stdout = cargo_run_manifest(&root.join("dist/Cargo.toml"))?;
    ensure_eq(&stdout, &expected, "the generated program's stdout")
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
    let project = installed_project()?;
    let root = project.path();
    agrees_with_node(
        root,
        "project_resolution",
        &["--conditions", "source", "--import", "./aliases.mjs"],
    )?;
    let program = fs::read_dir(root.join("dist/src"))?
        .map(|entry| fs::read_to_string(entry?.path()))
        .collect::<Result<String, _>>()?;
    ensure(
        ["let loaded: ListNamespace;", "let conditional: JsString;"]
            .iter()
            .all(|typed| program.contains(typed)),
        format!("a value of a package is not of its declared type:\n{program}"),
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
