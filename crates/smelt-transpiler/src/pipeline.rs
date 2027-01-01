//! CLI pipeline helpers for AST/HIR/MIR rendering and crate emission.

use std::{
    io,
    io::Write as _,
    path::{Path, PathBuf},
    process::Command as ProcessCommand,
};

use smelt_frontend_ts::project_relative;
use smelt_hir::format_compact;

use crate::type_gate::TypeErrorPolicy;
use crate::{
    config::{Allocator, Config, OutputKind, ReleaseProfile},
    erasure, file_sections, lowering, parallel_report,
    source_files::resolve_manifest_path,
    stubs, timing, typedness_report,
};

/// Parses a Python file and dumps the Ruff AST for CLI debugging.
///
/// Delegates to the [`crate::python`] module so the Ruff-backed frontend stays
/// behind the `python` feature; TypeScript-only builds report that Python
/// support was not compiled in.
pub(crate) fn dump_python_ast(file: &str) -> Result<(), Box<dyn std::error::Error>> {
    crate::python::dump_ast(file)
}

/// Prints HIR in compact or debug format.
pub(crate) fn print_hir(
    krate: &smelt_hir::Crate,
    modules: &[(String, smelt_hir::ModuleId)],
    mode: crate::cli_parser::HirMode,
) {
    let mut stdout = io::stdout().lock();
    match mode {
        crate::cli_parser::HirMode::Debug => {
            let _ignored = writeln!(stdout, "{krate:#?}");
        }
        crate::cli_parser::HirMode::Compact => {
            let _ignored = write!(stdout, "{}", format_compact(krate, modules));
        }
    }
}

/// Prints optimized MIR in compact format.
pub(crate) fn print_mir(krate: &smelt_hir::Crate) -> Result<(), Box<dyn std::error::Error>> {
    let mir = lowering::lower_to_emittable_mir(krate, None)?.mir;
    let mut stdout = io::stdout().lock();
    write!(stdout, "{}", smelt_mir::format_compact(mir.mir()))?;
    Ok(())
}

/// Builds a Rust crate from manifest configuration, with the manifest's own
/// `[erasure]` settings (no CLI overrides) and `type_errors` deciding the
/// type gate.
pub(crate) fn build_rust_crate(
    config: &Config,
    manifest_path: &Path,
    type_errors: TypeErrorPolicy,
) -> Result<(), Box<dyn std::error::Error>> {
    let settings = erasure::ErasureSettings::new(config.erasure_layers(), &[])?;
    build_rust_crate_with_erasure(config, manifest_path, &settings, type_errors)
}

/// Builds a Rust crate from manifest configuration.
///
/// Besides the crate, writes `<output>/smelt-erasure.json` (every erasure the
/// frontends and the backend decided, resolved to source lines) and the
/// typedness sidecar, and prints the erasures `settings` marks `warn`/`deny`;
/// any `deny` fails the build after the output is written.
///
/// The type checkers run first: under [`TypeErrorPolicy::Deny`] a checker
/// error (or a language no checker could vouch for) fails the build before
/// anything is lowered or written (see `crate::type_gate`).
///
/// Every fallible analysis runs before the output directory is touched, so a
/// failure leaves the previous output as it was; once the crate is emitted,
/// only the sidecar writes themselves can fail, and the crate and both
/// sidecars always describe the same build.
pub(crate) fn build_rust_crate_with_erasure(
    config: &Config,
    manifest_path: &Path,
    settings: &erasure::ErasureSettings,
    type_errors: TypeErrorPolicy,
) -> Result<(), Box<dyn std::error::Error>> {
    let lowered = timing::measure(
        "manifest.lower",
        || -> Result<_, Box<dyn std::error::Error>> {
            lowering::ManifestLowering::for_manifest(config, manifest_path)?
                .check()?
                .into_inner(type_errors)?
                .lower()
        },
    )?;
    let lowering::LoweredCrate {
        krate,
        modules,
        sources,
        mir: made,
    } = lowered;
    timing::measure("stubs.emit", || {
        stubs::emit_type_declarations(&krate, &modules)
    })?;
    let lowering::EmittableMir {
        mir,
        settled: settled_erasures,
    } = lowering::lower_to_emittable_mir(&krate, made)?;
    let settled = smelt_codegen_rust::SettledProgram::of_planned(&mir)?;
    // The one representation decision of the build: the sidecar measures it,
    // the crate is emitted from it.
    let crate_kind = codegen_crate_kind(config.output_kind());
    let program = timing::measure("rust.representation_plan", || {
        settled.prepare_for(crate_kind)
    })?;
    let manifest_dir = manifest_path.parent().unwrap_or_else(|| Path::new("."));
    // Measured before emitting: a failure here must not leave a fresh crate
    // beside the previous build's typedness sidecar.
    let files = file_sections::source_files(&krate, &sources, manifest_dir);
    let measured = timing::measure("typedness.measure", || program.measure_typedness())?;
    let typedness = typedness_report::TypednessReport::from_programs(
        typedness_report::programs_of(&measured, manifest_dir),
        Some(typedness_report::test_programs(&files)),
    );
    let output_dir = resolve_manifest_path(manifest_dir, config.output_target());
    let crate_name = config.generated_crate_name();
    let named_modules = modules
        .iter()
        .map(|(path, module)| (project_relative(manifest_dir, Path::new(path)), *module))
        .collect::<Vec<_>>();
    let mut backend_erasures = timing::measure("rust.emit_crate", || {
        program.emit_crate_with_modules(
            &krate,
            &named_modules,
            &output_dir,
            &smelt_codegen_rust::EmitOptions::new(crate_name)
                .with_crate_kind(crate_kind)
                .with_allocator(codegen_allocator(config.rust_allocator()))
                .with_release_profile(codegen_release_profile(config.rust_release_profile()))
                .with_avx2(config.rust_avx2())
                .with_source_comments(config.source_comments())
                .with_package(generated_package(config))
                .with_dependencies(config.rust_dependencies()),
        )
    })?;
    backend_erasures.extend(settled_erasures);
    let erasures = erasure::resolve(&krate, &sources, &backend_erasures, manifest_dir, settings);
    erasure::write_sidecar(&output_dir, &erasures, files)?;
    typedness_report::write_report_if_changed(
        &output_dir.join(typedness_report::SIDECAR_FILE_NAME),
        &typedness,
    )?;
    let denied = erasure::print_diagnostics(&erasures);
    print_refused_columns(&krate, &sources, program.refused_columns(), manifest_dir);
    parallel_report::print(&parallel_report::warnings(
        &krate,
        &sources,
        program.refused_splits(),
        manifest_dir,
    ));
    if denied > 0 {
        return Err(erasure::denied_error(denied));
    }

    if config.should_build_output() {
        timing::measure("rust.cargo_build", || build_generated_crate(&output_dir))?;
    }

    Ok(())
}

/// Says for each type marked `@columns` that keeps rows what prevents it, at the place that
/// does. The program is as right either way, so it is a warning.
fn print_refused_columns(
    krate: &smelt_hir::Crate,
    sources: &lowering::LoweredSources,
    refused: &[smelt_codegen_rust::RefusedColumns],
    manifest_dir: &Path,
) {
    let mut stderr = io::stderr().lock();
    for one in refused {
        let place = erasure::place_text(krate, sources, manifest_dir, one.at);
        let _ignored = writeln!(
            stderr,
            "warning[columns]: {place}: lists of `{}` keep whole records: {}",
            one.record, one.why
        );
    }
}

/// Checks manifest entries and emits declaration stubs without Rust generation.
///
/// Prints the type checkers' report and the frontend erasures `settings`
/// marks `warn`/`deny` (the backend's erasures are only known to `build`). Any
/// `deny` fails the check, and so does a checker error under `type_errors`
/// [`TypeErrorPolicy::Deny`] (`--deny-type-errors`).
pub(crate) fn check_manifest(
    config: &Config,
    manifest_path: &Path,
    settings: &erasure::ErasureSettings,
    type_errors: TypeErrorPolicy,
) -> Result<(), Box<dyn std::error::Error>> {
    let lowered = timing::measure(
        "manifest.lower",
        || -> Result<_, Box<dyn std::error::Error>> {
            lowering::ManifestLowering::for_manifest(config, manifest_path)?
                .check()?
                .into_inner(type_errors)?
                .lower()
        },
    )?;
    timing::measure("stubs.emit", || {
        stubs::emit_type_declarations(&lowered.krate, &lowered.modules)
    })?;
    let manifest_dir = manifest_path.parent().unwrap_or_else(|| Path::new("."));
    let erasures = erasure::resolve(
        &lowered.krate,
        &lowered.sources,
        &unsettled_implicit_any(&lowered.krate),
        manifest_dir,
        settings,
    );
    let denied = erasure::print_diagnostics(&erasures);
    parallel_report::print(&parallel_report::unbuilt_warnings(
        &lowered.krate,
        &lowered.sources,
        manifest_dir,
    ));
    if denied > 0 {
        return Err(erasure::denied_error(denied));
    }
    Ok(())
}

/// The `explicit-any` record of every implicit type parameter in `krate`
/// (`docs/design/any-as-generic.md`). `check` runs no backend, so it cannot
/// tell which of them `build` lifts; it reports each as the `any` its
/// annotation wrote, with the record the frontend retracted.
fn unsettled_implicit_any(krate: &smelt_hir::Crate) -> Vec<smelt_hir::ErasureRecord> {
    krate
        .items
        .iter()
        .filter_map(|item| {
            if let smelt_hir::Item::Function(function) = item {
                Some(function)
            } else {
                None
            }
        })
        .flat_map(|function| &function.type_params)
        .filter(|param| param.implicit_param.is_some())
        .map(|param| {
            smelt_hir::ErasureRecord::new(smelt_hir::ErasureReason::ExplicitAny, param.span, "")
        })
        .collect()
}

/// The generated crate's `[package]` metadata, from `[project]` and `[rust]`.
fn generated_package(config: &Config) -> smelt_codegen_rust::PackageMetadata {
    let mut package = smelt_codegen_rust::PackageMetadata::default();
    config.project_version().clone_into(&mut package.version);
    package.edition = config.rust_edition().codegen();
    package.description = config
        .project_description()
        .map(|text| toml::Value::String(text.to_owned()).to_string());
    package
}

/// Converts manifest output kind to the Rust codegen crate kind.
pub(crate) fn codegen_crate_kind(output_kind: OutputKind) -> smelt_codegen_rust::CrateKind {
    match output_kind {
        OutputKind::Program => smelt_codegen_rust::CrateKind::Program,
        OutputKind::Library => smelt_codegen_rust::CrateKind::Library,
    }
}

/// Maps the manifest's allocator choice onto the codegen enum.
fn codegen_allocator(allocator: Allocator) -> smelt_codegen_rust::GeneratedAllocator {
    match allocator {
        Allocator::Mimalloc => smelt_codegen_rust::GeneratedAllocator::Mimalloc,
        Allocator::System => smelt_codegen_rust::GeneratedAllocator::System,
    }
}

/// Maps the manifest's release-profile choice onto the codegen enum.
fn codegen_release_profile(profile: ReleaseProfile) -> smelt_codegen_rust::ReleaseProfile {
    match profile {
        ReleaseProfile::Optimized => smelt_codegen_rust::ReleaseProfile::Optimized,
        ReleaseProfile::Default => smelt_codegen_rust::ReleaseProfile::Default,
        ReleaseProfile::WholeProgram => smelt_codegen_rust::ReleaseProfile::WholeProgram,
    }
}

/// Whether Cargo's `errors` for the crate of `manifest` would not be there
/// without mimalloc: one names it, or a download failed and everything the
/// crate downloads is for mimalloc.
///
/// Only the line of an error counts: `Compiling libmimalloc-sys` is printed
/// whatever goes wrong later.
fn is_about_mimalloc(errors: &str, manifest: &str) -> bool {
    let only_mimalloc = || {
        toml::from_str::<toml::Table>(manifest).is_ok_and(|table| {
            table
                .get("dependencies")
                .and_then(toml::Value::as_table)
                .is_some_and(|needs| needs.keys().eq(["mimalloc"]))
        })
    };
    errors
        .lines()
        .filter_map(|line| line.split_once("error"))
        .any(|(_, error)| {
            error.contains("mimalloc") || (error.contains("failed to download") && only_mimalloc())
        })
}

/// Builds the generated output crate by running `cargo build` in that directory.
fn build_generated_crate(output_dir: &PathBuf) -> Result<(), Box<dyn std::error::Error>> {
    let output = ProcessCommand::new("cargo")
        .arg("build")
        .current_dir(output_dir)
        .output()?;
    if output.status.success() {
        return Ok(());
    }

    let errors = String::from_utf8_lossy(&output.stderr);
    let manifest = std::fs::read_to_string(output_dir.join("Cargo.toml")).unwrap_or_default();
    let hint = if is_about_mimalloc(&errors, &manifest) {
        "\nmimalloc, the program's allocator, is downloaded from crates.io and built with a C compiler; `allocator = \"system\"` under `[rust]` in Smelt.toml does without it"
    } else {
        ""
    };
    Err(io::Error::other(format!(
        "generated crate failed to build\nstdout:\n{}\nstderr:\n{errors}{hint}",
        String::from_utf8_lossy(&output.stdout),
    ))
    .into())
}

#[cfg(test)]
mod tests {
    use super::is_about_mimalloc;

    /// What Cargo prints when mimalloc cannot be had, and when something else
    /// goes wrong in a program that has it.
    #[test]
    fn the_allocator_hint_is_for_errors_of_mimalloc_only() {
        let alone = "[dependencies]\nmimalloc = \"3.7\"\n";
        let more = "[dependencies]\nmimalloc = \"3.7\"\nryu-js = \"1\"\n";
        for (error, manifest, expected) in [
            (
                "error: no matching package named `mimalloc` found\n",
                more,
                true,
            ),
            (
                "    Updating crates.io index\nerror: failed to get `mimalloc` as a dependency of package `p v0.1.0`\n",
                more,
                true,
            ),
            (
                "error: failed to run custom build command for `libmimalloc-sys v3.7.3`\n",
                more,
                true,
            ),
            ("error: failed to download `cc v1.16.0`\n", alone, true),
            ("error: failed to download `ryu-js v1.0.4`\n", more, false),
            (
                "   Compiling libmimalloc-sys v3.7.3\n   Compiling mimalloc v3.7.3\nerror[E0308]: mismatched types\nerror: could not compile `p` (bin \"p\") due to 1 previous error\n",
                alone,
                false,
            ),
        ] {
            assert_eq!(is_about_mimalloc(error, manifest), expected, "{error}");
        }
    }
}
