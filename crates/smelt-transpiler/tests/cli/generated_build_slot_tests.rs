//! The pooled build directories generated crates compile in
//! ([`BuildSlot`](crate::common::BuildSlot)) never hand one crate another
//! crate's program.
//!
//! Generated crates of different tests share package names, and Cargo does not
//! hash a workspace-root package's path into its unit metadata: a unit left in
//! the slot by the previous crate of that name, whose sources still exist
//! unchanged, is judged fresh, and Cargo uplifts the PREVIOUS program into the
//! new crate's target directory. Dropping the slot removes the crate's own
//! units, so the next crate always compiles its own sources.

use std::{fs, path::Path, process::Command};

use crate::common::{self, BuildSlot, TempProject, TestResult, ensure_eq};

/// A Cargo profile generated crates are built in.
struct Profile {
    /// The name `--profile` takes.
    name: &'static str,
    /// Its directory under `target/`.
    directory: &'static str,
}

/// Every profile the harness builds generated crates in.
const PROFILES: [Profile; 2] = [
    Profile {
        name: "dev",
        directory: "debug",
    },
    Profile {
        name: "release",
        directory: "release",
    },
];

/// Writes a dependency-free crate named `pool_probe` that prints `message`.
fn probe_crate(root: &Path, message: &str) -> TestResult {
    fs::create_dir_all(root.join("src"))?;
    fs::write(
        root.join("Cargo.toml"),
        "[workspace]\n\n[package]\nname = \"pool_probe\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )?;
    fs::write(
        root.join("src/main.rs"),
        format!("fn main() {{\n    println!(\"{message}\");\n}}\n"),
    )?;
    Ok(())
}

/// Builds the crate of `manifest` with `profile` in a one-slot pool under
/// `pool` and runs it.
fn build_and_run(pool: &Path, manifest: &Path, profile: &Profile) -> TestResult<String> {
    let mut slot = BuildSlot::acquire_from(pool, 1, manifest)?;
    let mut build = Command::new("cargo");
    build
        .args(["build", "--quiet", "--profile", profile.name])
        .arg("--manifest-path")
        .arg(manifest);
    slot.apply(&mut build, manifest);
    let status = build.status()?;
    ensure_eq(&status.success(), &true, "the probe crate builds")?;
    let binary = manifest
        .parent()
        .ok_or("manifest has a directory")?
        .join("target")
        .join(profile.directory)
        .join("pool_probe");
    let output = Command::new(binary).output()?;
    drop(slot);
    Ok(String::from_utf8(output.stdout)?)
}

/// Two crates of one name built one after the other in the same slot, the
/// first still on disk, each run their own `main`, in either profile.
#[test]
fn a_reused_slot_builds_each_crate_of_one_name_from_its_own_sources() -> TestResult {
    if common::tool_missing(
        "a_reused_slot_builds_each_crate_of_one_name_from_its_own_sources",
        &["cargo"],
    )? {
        return Ok(());
    }
    for profile in &PROFILES {
        let (pool, first, second) = (
            TempProject::new()?,
            TempProject::new()?,
            TempProject::new()?,
        );
        probe_crate(first.path(), "first program")?;
        probe_crate(second.path(), "second program")?;
        // The second crate's sources are written before the first builds, so
        // they are no newer than the unit the first leaves behind.
        let first_out = build_and_run(pool.path(), &first.path().join("Cargo.toml"), profile)?;
        ensure_eq(
            &first_out.as_str(),
            &"first program\n",
            "first crate's output",
        )?;
        let second_out = build_and_run(pool.path(), &second.path().join("Cargo.toml"), profile)?;
        ensure_eq(
            &second_out.as_str(),
            &"second program\n",
            "second crate's output",
        )?;
    }
    Ok(())
}

/// Dropping a slot keeps the dependencies' units, which is what the pool is
/// for: the next crate with the same dependency does not compile it again.
#[test]
fn a_reused_slot_keeps_the_dependency_builds() -> TestResult {
    if common::tool_missing("a_reused_slot_keeps_the_dependency_builds", &["cargo"])? {
        return Ok(());
    }
    let (pool, dependency, first, second) = (
        TempProject::new()?,
        TempProject::new()?,
        TempProject::new()?,
        TempProject::new()?,
    );
    fs::create_dir_all(dependency.path().join("src"))?;
    fs::write(
        dependency.path().join("Cargo.toml"),
        "[package]\nname = \"pool_probe_dependency\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )?;
    fs::write(dependency.path().join("src/lib.rs"), "")?;
    let mut compiled = Vec::new();
    for project in [&first, &second] {
        probe_crate(project.path(), "program")?;
        let manifest = project.path().join("Cargo.toml");
        let package = fs::read_to_string(&manifest)?;
        fs::write(
            &manifest,
            format!(
                "{package}\n[dependencies]\npool_probe_dependency = {{ path = \"{}\" }}\n",
                dependency.path().display()
            ),
        )?;
        let mut slot = BuildSlot::acquire_from(pool.path(), 1, &manifest)?;
        let mut build = Command::new("cargo");
        // Colour would put escape codes inside the line looked for below.
        build
            .args(["build", "--color", "never", "--manifest-path"])
            .arg(&manifest);
        slot.apply(&mut build, &manifest);
        let output = build.output()?;
        ensure_eq(&output.status.success(), &true, "the probe crate builds")?;
        compiled
            .push(String::from_utf8(output.stderr)?.contains("Compiling pool_probe_dependency"));
    }
    ensure_eq(
        &compiled,
        &vec![true, false],
        "only the first crate compiles the shared dependency",
    )
}
