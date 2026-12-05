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

/// Builds the crate of `manifest` in a one-slot pool under `pool` and runs it.
fn build_and_run(pool: &Path, manifest: &Path) -> TestResult<String> {
    let slot = BuildSlot::acquire_from(pool, 1, manifest)?;
    let mut build = Command::new("cargo");
    build
        .args(["build", "--quiet", "--manifest-path"])
        .arg(manifest);
    slot.apply(&mut build, manifest);
    let status = build.status()?;
    ensure_eq(&status.success(), &true, "the probe crate builds")?;
    let binary = manifest
        .parent()
        .ok_or("manifest has a directory")?
        .join("target/debug/pool_probe");
    let output = Command::new(binary).output()?;
    drop(slot);
    Ok(String::from_utf8(output.stdout)?)
}

/// Two crates of one name built one after the other in the same slot, the
/// first still on disk, each run their own `main`.
#[test]
fn a_reused_slot_builds_each_crate_of_one_name_from_its_own_sources() -> TestResult {
    if common::tool_missing(
        "a_reused_slot_builds_each_crate_of_one_name_from_its_own_sources",
        &["cargo"],
    )? {
        return Ok(());
    }
    let (pool, first, second) = (
        TempProject::new()?,
        TempProject::new()?,
        TempProject::new()?,
    );
    probe_crate(first.path(), "first program")?;
    probe_crate(second.path(), "second program")?;
    // The second crate's sources are written before the first builds, so
    // they are no newer than the unit the first leaves behind.
    let first_out = build_and_run(pool.path(), &first.path().join("Cargo.toml"))?;
    ensure_eq(
        &first_out.as_str(),
        &"first program\n",
        "first crate's output",
    )?;
    let second_out = build_and_run(pool.path(), &second.path().join("Cargo.toml"))?;
    ensure_eq(
        &second_out.as_str(),
        &"second program\n",
        "second crate's output",
    )
}
