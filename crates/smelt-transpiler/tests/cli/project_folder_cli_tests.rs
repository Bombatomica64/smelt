//! What `smelt build` writes does not depend on the folder a project lies in.

use std::{collections::BTreeMap, fs, path::Path};

use crate::common::{TempProject, TestResult, ensure, ensure_eq, smelt_in};

/// A file's path in its folder, and its text.
type Files = BTreeMap<String, String>;

/// Every file under `root`.
fn files_in(root: &Path) -> TestResult<Files> {
    let mut files = Files::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder)? {
            let path = entry?.path();
            if path.is_dir() {
                folders.push(path);
            } else {
                let name = path.strip_prefix(root)?.display().to_string();
                files.insert(name, fs::read_to_string(&path)?);
            }
        }
    }
    Ok(files)
}

/// Writes the project `sources`, and its manifest with the lines `settings` under
/// `[sources]` and `output` under `[output]`.
fn write_project(
    project: &Path,
    sources: &[(&str, &str)],
    settings: &str,
    output: &str,
) -> TestResult {
    for (path, text) in sources {
        let file = project.join(path);
        fs::create_dir_all(file.parent().unwrap_or(project))?;
        fs::write(file, text)?;
    }
    fs::write(
        project.join("Smelt.toml"),
        format!(
            "[project]\nname = \"placed\"\nversion = \"0.1.0\"\n\n[sources]\n{settings}\n\n\
             [output]\ntarget = \"./dist\"\nbuild = false\n{output}\n"
        ),
    )?;
    Ok(())
}

/// Builds the project `sources` in two folders of another name and depth, and
/// returns what it wrote: once from inside, once with the whole path of its
/// manifest. `../shared/` is beside the project.
fn built_anywhere(sources: &[(&str, &str)], settings: &str) -> TestResult<Files> {
    let temp = TempProject::new()?;
    let build = |folder: &str, from_inside: bool| -> TestResult<Files> {
        let project = temp.path().join(folder);
        write_project(&project, sources, settings, "")?;
        if from_inside {
            smelt_in(&project, &["build"])?;
        } else {
            let manifest = project.join("Smelt.toml").display().to_string();
            smelt_in(temp.path(), &["--manifest-path", &manifest, "build"])?;
        }
        files_in(&project.join("dist"))
    };
    let near = build("app", true)?;
    let deep = build("some/longer/way/to/the-project", false)?;
    ensure_eq(
        &deep.keys().collect::<Vec<_>>(),
        &near.keys().collect::<Vec<_>>(),
        "the files of the two builds",
    )?;
    for (name, text) in &near {
        ensure_eq(
            &deep.get(name),
            &Some(text),
            format!("{name} in another folder"),
        )?;
    }
    Ok(near)
}

/// Checks that exactly `sources` head the generated modules.
fn ensure_sources(files: &Files, sources: &[&str]) -> TestResult {
    let mut named = files
        .values()
        .filter_map(|text| {
            text.lines()
                .find_map(|line| line.strip_prefix("// source: "))
        })
        .collect::<Vec<_>>();
    named.sort_unstable();
    ensure_eq(&named, &sources.to_vec(), "the sources the modules name")
}

/// Two modules, a test file and a module outside the project.
const TYPESCRIPT: &[(&str, &str)] = &[
    (
        "src/main.ts",
        "import { area } from './shapes/square';\nimport { twice } from '../../shared/twice';\n\
                 function show(side: number): string { return `${twice(area(side))}`; }\n\
                 console.log(show(3));\n",
    ),
    (
        "src/shapes/square.ts",
        "export function area(side: number): number {\n  if (side < 0) throw new RangeError('side');\n  return side * side;\n}\n",
    ),
    (
        "src/shapes/square.spec.ts",
        "import { expect, test } from 'vitest';\nimport { area } from './square';\n\
                 test('area', () => { expect(area(2)).toBe(4); });\n",
    ),
    (
        "../shared/twice.ts",
        "export function twice(value: any): number { return value * 2; }\n",
    ),
];

/// The `[sources]` of [`TYPESCRIPT`].
const TYPESCRIPT_SETTINGS: &str =
    "entries = [\"src/main.ts\"]\nroots = [\"src\"]\ntest-globs = [\"**/*.spec.ts\"]";

#[test]
fn a_typescript_project_builds_the_same_in_any_folder() -> TestResult {
    let files = built_anywhere(TYPESCRIPT, TYPESCRIPT_SETTINGS)?;
    ensure_sources(
        &files,
        &[
            "../shared/twice.ts",
            "src/main.ts",
            "src/shapes/square.spec.ts",
            "src/shapes/square.ts",
        ],
    )?;
    ensure(
        files
            .get("smelt-erasure.json")
            .is_some_and(|text| text.contains("\"../shared/twice.ts\"")),
        "the erasure report names the file outside the project from it",
    )
}

#[test]
fn a_python_project_builds_the_same_in_any_folder() -> TestResult {
    let files = built_anywhere(
        &[
            (
                "src/main.py",
                "from shapes.square import area\nfrom names import label\n\n\n\
                 def show(side: int) -> str:\n    return label(area(side))\n\n\nprint(show(3))\n",
            ),
            ("src/shapes/__init__.py", ""),
            (
                "src/shapes/square.py",
                "def area(side: int) -> int:\n    assert side >= 0, \"side\"\n    return side * side\n",
            ),
            (
                "src/names.py",
                "def label(value: int) -> str:\n    return f\"<{value}>\"\n",
            ),
        ],
        "entries = [\"src/main.py\"]",
    )?;
    ensure_sources(
        &files,
        &["src/main.py", "src/names.py", "src/shapes/square.py"],
    )
}

/// `[output] source-comments`, and `--source-comments` over it: without the comment
/// nothing else changes, and a report that needs it says so.
#[test]
fn the_source_comment_can_be_left_out() -> TestResult {
    let temp = TempProject::new()?;
    let project = temp.path().join("app");
    let build = |output: &str, arguments: &[&str]| -> TestResult<Files> {
        write_project(&project, TYPESCRIPT, TYPESCRIPT_SETTINGS, output)?;
        smelt_in(&project, &[&["build"][..], arguments].concat())?;
        files_in(&project.join("dist"))
    };
    let report = |arguments: &[&str]| {
        let command = ["smelt-unknown-report", "dist", "--format", "json"];
        smelt_in(&project, &[&command[..], arguments].concat())
    };

    let named = build("", &[])?;
    let occurrences = |text: &str| -> TestResult<serde_json::Value> {
        let counts: serde_json::Value = serde_json::from_str(text)?;
        Ok(counts.get("category_totals").ok_or("no totals")?.clone())
    };
    let counted = occurrences(&report(&[])?)?;
    ensure(
        named
            .values()
            .any(|text| text.contains("\n// source: src/main.ts\n")),
        "the comment is written unless a setting says otherwise",
    )?;
    ensure_eq(
        &build("source-comments = false", &["--source-comments", "true"])?,
        &named,
        "the command line decides before the manifest",
    )?;

    let without = named
        .iter()
        .map(|(name, text)| {
            let kept = text
                .split_inclusive('\n')
                .filter(|line| !line.starts_with("// source: "))
                .collect::<String>();
            (name.clone(), kept)
        })
        .collect::<Files>();
    ensure_eq(
        &build("", &["--source-comments", "false"])?,
        &without,
        "left out on the command line",
    )?;
    ensure_eq(
        &build("source-comments = false", &[])?,
        &without,
        "left out in the manifest",
    )?;
    ensure_eq(
        &occurrences(&report(&[])?)?,
        &counted,
        "the report still knows a module from the runtime",
    )?;
    let refused = report(&["--group", "all=src"])
        .err()
        .map(|error| error.to_string());
    ensure(
        refused.is_some_and(|error| error.contains("--source-comments true")),
        "counts by source need the comment",
    )
}
