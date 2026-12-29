//! Batched `CPython` guest orchestration and manifest decoding.

use std::{
    fmt, fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use serde::Serialize;

use crate::{
    HashInputs, HostLanguage, MANIFEST_SCHEMA_VERSION, SandboxBackend, SandboxError,
    SandboxPolicyRecord, SandboxRequest, SandboxRunner, SpecializationManifest, validate_manifest,
};

/// Embedded, versioned `CPython` specialization guest.
#[expect(
    clippy::redundant_pub_crate,
    reason = "the cache key hashes the guest; plain pub trips unreachable_pub"
)]
pub(crate) const PYTHON_GUEST: &str = include_str!("../guest/python.py");

/// Monotonic suffix for process-local scratch directories.
static SCRATCH_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// One Python module imported by its canonical source-graph name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PythonModule {
    /// Importable dotted module name.
    pub name: String,
    /// Canonical source path used for cache-key and graph validation.
    pub path: PathBuf,
}

/// Inputs for one batched `CPython` specialization process.
#[derive(Debug, Clone)]
pub struct PythonSpecializationRequest {
    /// Smelt compiler version.
    pub smelt_version: String,
    /// `CPython` executable inside the read-only runtime roots.
    pub python_executable: PathBuf,
    /// Import root for the resolved source graph.
    pub project_root: PathBuf,
    /// Directories the guest imports installed packages from, searched after
    /// `project_root` in this order. The guest runs `-I -S`, so no `site`
    /// directory is on its path unless named here. Each must lie inside a
    /// read-only root of the sandbox policy.
    pub import_paths: Vec<PathBuf>,
    /// Candidate modules in dependency/import order.
    pub modules: Vec<PythonModule>,
    /// Precomputed invalidation hashes.
    pub hashes: HashInputs,
    /// Effective hard-sandbox policy except the per-run scratch path.
    pub sandbox_policy: SandboxPolicyRecord,
}

/// `CPython` specialization failure.
///
/// Its `Debug` is its `Display` (the CLI prints errors with `{:?}`), so a
/// guest rejection reads as a diagnostic rather than a struct dump.
pub enum PythonSpecializationError {
    /// Scratch/request filesystem operation failed.
    Io(io::Error),
    /// Hard-sandbox preparation or execution failed.
    Sandbox(SandboxError),
    /// Guest exited unsuccessfully.
    Guest {
        /// Platform exit code when available.
        status: Option<i32>,
        /// Bounded guest diagnostic output.
        stderr: String,
    },
    /// Guest output did not match the manifest schema.
    Decode(serde_json::Error),
    /// Guest emitted a structurally invalid manifest.
    InvalidManifest(Vec<crate::ManifestError>),
    /// Request paths or module graph were invalid.
    InvalidRequest(String),
}

impl PythonSpecializationError {
    /// Whether the program's own module-level code raised, rather than the
    /// guest refusing a value it cannot describe.
    #[must_use]
    pub fn raised_by_the_program(&self) -> bool {
        matches!(self, Self::Guest { status: Some(_), stderr } if guest_diagnostic(stderr).is_none())
    }
}

impl fmt::Display for PythonSpecializationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "Python specialization I/O failed: {error}"),
            Self::Sandbox(error) => {
                write!(formatter, "Python specialization sandbox failed: {error}")
            }
            // The guest raises a `RuntimeError` whose message is a Smelt
            // diagnostic (`smelt::<code>: <message>`) when it meets a value it
            // cannot materialize; that line is the error, and the Python
            // traceback through the guest's own code says nothing about the
            // program.
            Self::Guest { stderr, .. } if let Some((code, message)) = guest_diagnostic(stderr) => {
                write!(
                    formatter,
                    "error[{code}]: {message}\n  note: raised while running the program's module-level code to specialize its definitions; a value of this kind cannot be materialized at module level"
                )
            }
            Self::Guest { status, stderr } => write!(
                formatter,
                "Python specialization guest exited with status {}: {stderr}",
                status.map_or_else(|| "signal".to_owned(), |code| code.to_string())
            ),
            Self::Decode(error) => {
                write!(
                    formatter,
                    "Python specialization manifest was invalid JSON: {error}"
                )
            }
            Self::InvalidManifest(errors) => write!(
                formatter,
                "Python specialization manifest failed validation: {}",
                errors
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("; ")
            ),
            Self::InvalidRequest(message) => {
                write!(
                    formatter,
                    "invalid Python specialization request: {message}"
                )
            }
        }
    }
}

impl fmt::Debug for PythonSpecializationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, formatter)
    }
}

/// The Smelt diagnostic a guest traceback ends in, as `(code, message)`: the
/// last line `RuntimeError: smelt::<code>: <message>` (the message may wrap
/// onto the following lines, which are kept).
fn guest_diagnostic(stderr: &str) -> Option<(&str, String)> {
    let marker = "RuntimeError: ";
    let start = stderr
        .rfind("RuntimeError: smelt::")?
        .checked_add(marker.len())?;
    let (code, wrapped) = stderr.get(start..)?.split_once(": ")?;
    if code.contains(char::is_whitespace) {
        return None;
    }
    Some((
        code,
        wrapped.lines().map(str::trim).collect::<Vec<_>>().join(" "),
    ))
}

impl std::error::Error for PythonSpecializationError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Sandbox(error) => Some(error),
            Self::Decode(error) => Some(error),
            Self::Guest { .. } | Self::InvalidManifest(_) | Self::InvalidRequest(_) => None,
        }
    }
}

impl From<io::Error> for PythonSpecializationError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<SandboxError> for PythonSpecializationError {
    fn from(error: SandboxError) -> Self {
        Self::Sandbox(error)
    }
}

impl From<serde_json::Error> for PythonSpecializationError {
    fn from(error: serde_json::Error) -> Self {
        Self::Decode(error)
    }
}

/// Runs the embedded `CPython` guest through a selected hard sandbox.
#[derive(Debug)]
pub struct PythonSpecializer<B> {
    /// Shared bounded sandbox runner.
    runner: SandboxRunner<B>,
}

impl<B: SandboxBackend> PythonSpecializer<B> {
    /// Creates a `CPython` specializer using `backend`.
    pub const fn new(backend: B) -> Self {
        Self {
            runner: SandboxRunner::new(backend),
        }
    }

    /// Runs all requested modules in one `CPython` process.
    ///
    /// # Errors
    ///
    /// Returns an error for invalid graph paths, unavailable hard sandboxing,
    /// guest rejection/failure, malformed JSON, or manifest validation errors.
    pub fn specialize(
        &self,
        request: &PythonSpecializationRequest,
    ) -> Result<SpecializationManifest, PythonSpecializationError> {
        validate_python_request(request)?;
        let scratch = ScratchDirectory::create()?;
        let mut policy = request.sandbox_policy.clone();
        self.runner.backend_name().clone_into(&mut policy.backend);
        policy.writable_roots = vec![scratch.path().display().to_string()];
        let mut manifest_policy = policy.clone();
        manifest_policy.writable_roots = vec!["<scratch>".to_owned()];
        let input = PythonGuestInput {
            smelt_version: &request.smelt_version,
            schema_version: MANIFEST_SCHEMA_VERSION,
            project_root: &request.project_root,
            import_paths: &request.import_paths,
            modules: &request.modules,
            hashes: &request.hashes,
            sandbox_policy: &manifest_policy,
        };
        let request_path = scratch.path().join("request.json");
        write_if_changed(&request_path, &serde_json::to_vec(&input)?)?;
        let sandbox_request = SandboxRequest {
            executable: request.python_executable.clone(),
            args: vec![
                "-I".into(),
                "-S".into(),
                "-c".into(),
                PYTHON_GUEST.into(),
                request_path.as_os_str().to_owned(),
            ],
            current_dir: request.project_root.clone(),
            scratch_dir: scratch.path().to_path_buf(),
            internal_threads: false,
        };
        let output = self.runner.run(&sandbox_request, &policy)?;
        if !output.status.success() {
            return Err(PythonSpecializationError::Guest {
                status: output.status.code(),
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            });
        }
        decode_manifest(&output.stdout)
    }
}

/// JSON input consumed by the embedded guest.
#[derive(Serialize)]
struct PythonGuestInput<'a> {
    /// Smelt compiler version.
    smelt_version: &'a str,
    /// Manifest schema version.
    schema_version: u32,
    /// Canonical source import root.
    project_root: &'a Path,
    /// Installed-package directories, after `project_root`.
    import_paths: &'a [PathBuf],
    /// Candidate modules in import order.
    modules: &'a [PythonModule],
    /// Cache invalidation hashes.
    hashes: &'a HashInputs,
    /// Exact effective sandbox policy.
    sandbox_policy: &'a SandboxPolicyRecord,
}

/// Decodes and structurally validates guest output.
fn decode_manifest(bytes: &[u8]) -> Result<SpecializationManifest, PythonSpecializationError> {
    let manifest: SpecializationManifest = serde_json::from_slice(bytes)?;
    if manifest.language != HostLanguage::Python {
        return Err(PythonSpecializationError::InvalidRequest(
            "CPython guest emitted a non-Python manifest".to_owned(),
        ));
    }
    validate_manifest(&manifest).map_err(PythonSpecializationError::InvalidManifest)?;
    Ok(manifest)
}

/// Validates source graph paths before any host process starts.
fn validate_python_request(
    request: &PythonSpecializationRequest,
) -> Result<(), PythonSpecializationError> {
    if !request.python_executable.is_file() {
        return Err(PythonSpecializationError::InvalidRequest(format!(
            "CPython executable '{}' does not exist",
            request.python_executable.display()
        )));
    }
    if !request.project_root.is_dir() {
        return Err(PythonSpecializationError::InvalidRequest(format!(
            "project root '{}' is not a directory",
            request.project_root.display()
        )));
    }
    if request.modules.is_empty() {
        return Err(PythonSpecializationError::InvalidRequest(
            "at least one candidate module is required".to_owned(),
        ));
    }
    for path in &request.import_paths {
        let readable = request
            .sandbox_policy
            .read_only_roots
            .iter()
            .any(|root| path.starts_with(root));
        if !path.is_dir() || !readable {
            return Err(PythonSpecializationError::InvalidRequest(format!(
                "import path '{}' must be a directory inside a read-only sandbox root",
                path.display()
            )));
        }
    }
    let canonical_root = fs::canonicalize(&request.project_root)?;
    for module in &request.modules {
        if module.name.trim().is_empty() {
            return Err(PythonSpecializationError::InvalidRequest(
                "candidate module names must be non-empty".to_owned(),
            ));
        }
        let canonical_module = fs::canonicalize(&module.path)?;
        if !canonical_module.starts_with(&canonical_root) {
            return Err(PythonSpecializationError::InvalidRequest(format!(
                "candidate module '{}' is outside project root '{}'",
                module.path.display(),
                request.project_root.display()
            )));
        }
    }
    Ok(())
}

/// Process-local scratch directory removed after guest completion.
struct ScratchDirectory {
    /// Unique directory path.
    path: PathBuf,
}

impl ScratchDirectory {
    /// Creates one unique scratch directory.
    fn create() -> Result<Self, io::Error> {
        let sequence = SCRATCH_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "smelt-specialize-python-{}-{sequence}",
            std::process::id()
        ));
        fs::create_dir(&path)?;
        Ok(Self { path })
    }

    /// Returns the scratch path.
    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for ScratchDirectory {
    fn drop(&mut self) {
        let _cleanup_result = fs::remove_dir_all(&self.path);
    }
}

/// Writes a file only when its bytes differ.
fn write_if_changed(path: &Path, bytes: &[u8]) -> Result<(), io::Error> {
    if fs::read(path).is_ok_and(|current| current == bytes) {
        return Ok(());
    }
    fs::write(path, bytes)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::prereq::missing_prerequisite;

    #[test]
    fn guest_source_is_valid_python() -> Result<(), String> {
        let Some(python) = discovered_python() else {
            return missing_prerequisite("guest_source_is_valid_python", "python3 interpreter");
        };
        let status = std::process::Command::new(python)
            .args([
                "-I",
                "-S",
                "-c",
                "compile(__import__('sys').stdin.read(), '<guest>', 'exec')",
            ])
            .stdin(std::process::Stdio::piped())
            .spawn()
            .and_then(|mut child| {
                use std::io::Write as _;
                if let Some(mut stdin) = child.stdin.take() {
                    stdin.write_all(PYTHON_GUEST.as_bytes())?;
                }
                child.wait()
            })
            .map_err(|error| error.to_string())?;
        if !status.success() {
            return Err("embedded CPython guest did not compile".to_owned());
        }
        Ok(())
    }

    #[test]
    fn guest_materializes_wrappers_descriptors_and_cycles() -> Result<(), String> {
        let Some(python) = discovered_python() else {
            return missing_prerequisite(
                "guest_materializes_wrappers_descriptors_and_cycles",
                "python3 interpreter",
            );
        };
        let manifest = run_fixture_guest(&python)?;
        assert_fixture_manifest(&manifest)
    }

    /// A guest traceback ending in a Smelt diagnostic displays as that
    /// diagnostic alone; any other guest failure keeps its full output.
    #[test]
    fn guest_diagnostic_is_the_error_text() -> Result<(), String> {
        let stderr = "Traceback (most recent call last):\n  File \"<string>\", line 297, in dynamic_attribute_override\n    raise RuntimeError(\nRuntimeError: smelt::dynamic-attribute-access: 'collections.deque' inherits deque.__getattribute__ at <unknown>; runtime-dynamic attributes cannot be specialized\n";
        let error = PythonSpecializationError::Guest {
            status: Some(2_i32),
            stderr: stderr.to_owned(),
        };
        let shown = format!("{error:?}");
        if !shown.starts_with("error[smelt::dynamic-attribute-access]: 'collections.deque' inherits deque.__getattribute__")
            || shown.contains("Traceback")
            || shown.contains("Guest {")
        {
            return Err(format!("guest diagnostic not extracted: {shown}"));
        }
        let other = PythonSpecializationError::Guest {
            status: Some(1_i32),
            stderr: "Traceback: boom\n".to_owned(),
        };
        if !format!("{other:?}").contains("Traceback: boom") {
            return Err(
                "a guest failure without a Smelt diagnostic must keep its output".to_owned(),
            );
        }
        Ok(())
    }

    #[test]
    fn guest_rejects_runtime_dynamic_attribute_objects() -> Result<(), String> {
        let Some(python) = discovered_python() else {
            return missing_prerequisite(
                "guest_rejects_runtime_dynamic_attribute_objects",
                "python3 interpreter",
            );
        };
        let stderr = run_rejected_fixture_guest(
            &python,
            "class Dynamic:\n    def __getattr__(self, name):\n        return name\n\ndynamic = Dynamic()\n",
        )?;
        if stderr.contains("smelt::dynamic-attribute-access")
            && stderr.contains("Dynamic.__getattr__")
        {
            Ok(())
        } else {
            Err(format!(
                "dynamic attribute diagnostic is missing or imprecise: {stderr}"
            ))
        }
    }

    #[test]
    fn guest_preserves_import_cycles_reexports_and_singleton_identity() -> Result<(), String> {
        let Some(python) = discovered_python() else {
            return missing_prerequisite(
                "guest_preserves_import_cycles_reexports_and_singleton_identity",
                "python3 interpreter",
            );
        };
        let manifest = run_module_graph_guest(&python)?;
        let module_a = manifest
            .modules
            .iter()
            .find(|module| module.path.ends_with("a.py"))
            .ok_or_else(|| "module a is absent".to_owned())?;
        let module_c = manifest
            .modules
            .iter()
            .find(|module| module.path.ends_with("c.py"))
            .ok_or_else(|| "module c is absent".to_owned())?;
        let product = module_a
            .globals
            .get("Product")
            .ok_or_else(|| "module a Product global is absent".to_owned())?;
        let reexport = module_c
            .globals
            .get("Reexported")
            .ok_or_else(|| "module c re-export is absent".to_owned())?;
        if product != reexport {
            return Err("re-exported class identity was not preserved".to_owned());
        }
        let definition = module_c
            .definitions
            .iter()
            .find(|definition| definition.binding_name == "Reexported")
            .ok_or_else(|| "re-exported class definition is absent".to_owned())?;
        if definition.source.module != "a" {
            return Err("re-export provenance did not retain source module a".to_owned());
        }
        let events = module_a
            .globals
            .get("events")
            .and_then(|value| usize::try_from(value.0).ok())
            .and_then(|value| manifest.values.nodes.get(value))
            .ok_or_else(|| "cycle event list is absent".to_owned())?;
        let crate::GraphValueKind::List(values) = &events.value else {
            return Err("cycle events did not serialize as a list".to_owned());
        };
        let texts = values
            .iter()
            .filter_map(|value| usize::try_from(value.0).ok())
            .filter_map(|value| manifest.values.nodes.get(value))
            .filter_map(|node| match &node.value {
                crate::GraphValueKind::String(text) => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>();
        if texts != ["b", "a"] {
            return Err(format!("import cycle order differs: {texts:?}"));
        }
        Ok(())
    }

    /// Runs the guest unsandboxed over one module `fixture` with `source`, plus
    /// `extra` modules placed in a directory passed as an import path.
    fn run_source_guest(
        python: &Path,
        source: &str,
        extra: &[(&str, &str)],
    ) -> Result<std::process::Output, String> {
        let scratch = ScratchDirectory::create().map_err(|error| error.to_string())?;
        let project = scratch.path().join("project");
        let installed = scratch.path().join("site");
        fs::create_dir(&project).map_err(|error| error.to_string())?;
        fs::create_dir(&installed).map_err(|error| error.to_string())?;
        for (name, text) in extra {
            fs::write(installed.join(format!("{name}.py")), text)
                .map_err(|error| error.to_string())?;
        }
        let module_path = project.join("fixture.py");
        fs::write(&module_path, source).map_err(|error| error.to_string())?;
        let policy = fixture_policy(&project, scratch.path());
        let hashes = fixture_hashes();
        let modules = vec![PythonModule {
            name: "fixture".to_owned(),
            path: module_path,
        }];
        let import_paths = vec![installed];
        let input = PythonGuestInput {
            smelt_version: "test",
            schema_version: MANIFEST_SCHEMA_VERSION,
            project_root: &project,
            import_paths: &import_paths,
            modules: &modules,
            hashes: &hashes,
            sandbox_policy: &policy,
        };
        let request_path = scratch.path().join("request.json");
        write_if_changed(
            &request_path,
            &serde_json::to_vec(&input).map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?;
        std::process::Command::new(python)
            .args(["-I", "-S", "-c"])
            .arg(PYTHON_GUEST)
            .arg(&request_path)
            .output()
            .map_err(|error| error.to_string())
    }

    /// The binding names of the one module in a guest's manifest output.
    fn binding_names(output: &std::process::Output) -> Result<Vec<String>, String> {
        if !output.status.success() {
            return Err(format!(
                "guest failed: {}",
                String::from_utf8_lossy(&output.stderr)
            ));
        }
        let manifest = decode_manifest(&output.stdout).map_err(|error| error.to_string())?;
        Ok(manifest
            .modules
            .iter()
            .flat_map(|module| &module.definitions)
            .map(|definition| definition.binding_name.clone())
            .collect())
    }

    /// A stdlib module that reads the clock as it loads still imports, and so
    /// does a class subclassing a guarded one (as `ssl` does); an instance imported from outside the graph is not
    /// this module's definition; an import path makes a package importable.
    #[test]
    fn guest_imports_logging_guarded_subclasses_and_import_paths() -> Result<(), String> {
        let interpreters = guest_interpreters();
        if interpreters.is_empty() {
            return missing_prerequisite(
                "guest_imports_logging_guarded_subclasses_and_import_paths",
                "python3 interpreter",
            );
        }
        for python in interpreters {
            let source = "import logging\nimport socket\nclass _Connection(socket.socket):\n    pass\nfrom logging import root\nfrom extlib import LIMIT\nvalue: int = LIMIT\n";
            let output = run_source_guest(&python, source, &[("extlib", "LIMIT = 7\n")])?;
            let names = binding_names(&output)?;
            if !names.iter().any(|name| name == "value") || names.iter().any(|name| name == "root")
            {
                return Err(format!(
                    "expected `value` and no imported `root`, got {names:?}"
                ));
            }
        }
        Ok(())
    }

    /// A module that imports `asyncio` loads, although `CPython` ships parts of
    /// it as extension files, and an event loop runs: it wakes itself through a
    /// local socket pair, which connects to nothing.
    #[test]
    fn guest_runs_an_event_loop() -> Result<(), String> {
        let interpreters = guest_interpreters();
        if interpreters.is_empty() {
            return missing_prerequisite("guest_runs_an_event_loop", "python3 interpreter");
        }
        for python in interpreters {
            let source = "import asyncio\nasync def answer() -> int:\n    await asyncio.sleep(0)\n    return 7\nvalue: int = asyncio.run(answer())\n";
            let output = run_source_guest(&python, source, &[])?;
            let names = binding_names(&output)?;
            if !names.iter().any(|name| name == "value") {
                return Err(format!(
                    "{}: expected `value`, got {names:?}",
                    python.display()
                ));
            }
        }
        Ok(())
    }

    /// An extension module that is not the interpreter's own stays rejected.
    #[test]
    fn guest_still_rejects_foreign_extensions() -> Result<(), String> {
        let interpreters = guest_interpreters();
        if interpreters.is_empty() {
            return missing_prerequisite(
                "guest_still_rejects_foreign_extensions",
                "python3 interpreter",
            );
        }
        for python in interpreters {
            let source = "import importlib.util\nspec = importlib.util.spec_from_file_location('foreign', '/nowhere/foreign.so')\nmodule = importlib.util.module_from_spec(spec)\n";
            let output = run_source_guest(&python, source, &[])?;
            let stderr = String::from_utf8_lossy(&output.stderr);
            if output.status.success() || !stderr.contains("'native-extension:foreign.so'") {
                return Err(format!("a foreign extension was loaded:\n{stderr}"));
            }
        }
        Ok(())
    }

    /// `ctypes` runs any native code, so where its extension is a file it stays
    /// refused although it is the interpreter's own, as `CPython`'s test
    /// extensions do. A build that links it in loads it without passing a
    /// guard, and keeps doing so.
    #[test]
    fn guest_rejects_ctypes_where_it_is_a_file() -> Result<(), String> {
        const TEST: &str = "guest_rejects_ctypes_where_it_is_a_file";
        let interpreters = guest_interpreters();
        if interpreters.is_empty() {
            return missing_prerequisite(TEST, "python3 interpreter");
        }
        for python in interpreters {
            for (module, extension) in [("ctypes", "_ctypes"), ("_testcapi", "_testcapi")] {
                let probe = std::process::Command::new(&python)
                    .args(["-I", "-S", "-c"])
                    .arg(format!(
                        "import importlib.util as u; s = u.find_spec('{extension}'); print(s.origin if s else 'absent')"
                    ))
                    .output()
                    .map_err(|error| error.to_string())?;
                let origin = String::from_utf8_lossy(&probe.stdout).trim().to_owned();
                if origin == "absent" {
                    crate::prereq::report_skip(&format!(
                        "{TEST}: {} has no `{extension}`",
                        python.display()
                    ));
                    continue;
                }
                let output = run_source_guest(&python, &format!("import {module}\n"), &[])?;
                let stderr = String::from_utf8_lossy(&output.stderr);
                if origin == "built-in" {
                    crate::prereq::report_skip(&format!(
                        "{TEST}: {} links `{extension}` in, so no file is loaded",
                        python.display()
                    ));
                    if !output.status.success() {
                        return Err(format!("a linked-in `{extension}` was refused:\n{stderr}"));
                    }
                } else if output.status.success()
                    || !stderr.contains(&format!("'native-extension:{extension}."))
                {
                    return Err(format!("`{origin}` was loaded:\n{stderr}"));
                }
            }
        }
        Ok(())
    }

    /// Opening a socket at definition time stays rejected after the guard
    /// became a class, directly or through a subclass.
    #[test]
    fn guest_still_rejects_sockets() -> Result<(), String> {
        let interpreters = guest_interpreters();
        if interpreters.is_empty() {
            return missing_prerequisite("guest_still_rejects_sockets", "python3 interpreter");
        }
        for python in interpreters {
            for source in [
                "import socket\nconnection = socket.socket()\n",
                "import socket\nclass Mine(socket.socket):\n    pass\nconnection = Mine()\n",
                "import socket\nconnection = socket.create_connection(('127.0.0.1', 9))\n",
            ] {
                let output = run_source_guest(&python, source, &[])?;
                let stderr = String::from_utf8_lossy(&output.stderr);
                if output.status.success() || !stderr.contains("'network'") {
                    return Err(format!(
                        "a socket was opened at definition time:\n{source}\n{stderr}"
                    ));
                }
            }
        }
        Ok(())
    }

    /// An import path outside every read-only root is refused before the guest
    /// starts: the sandbox could not read it anyway.
    #[test]
    fn an_import_path_outside_the_read_only_roots_is_refused() -> Result<(), String> {
        let scratch = ScratchDirectory::create().map_err(|error| error.to_string())?;
        let project = scratch.path().join("project");
        fs::create_dir(&project).map_err(|error| error.to_string())?;
        let module_path = project.join("fixture.py");
        fs::write(&module_path, "value: int = 7\n").map_err(|error| error.to_string())?;
        let mut policy = fixture_policy(&project, scratch.path());
        policy.read_only_roots = vec![project.display().to_string()];
        let request = PythonSpecializationRequest {
            smelt_version: "test".to_owned(),
            python_executable: std::env::current_exe().map_err(|error| error.to_string())?,
            project_root: project,
            import_paths: vec![scratch.path().to_path_buf()],
            modules: vec![PythonModule {
                name: "fixture".to_owned(),
                path: module_path,
            }],
            hashes: fixture_hashes(),
            sandbox_policy: policy,
        };
        match validate_python_request(&request) {
            Err(PythonSpecializationError::InvalidRequest(message))
                if message.contains("import path") =>
            {
                Ok(())
            }
            other => Err(format!("an unreadable import path was accepted: {other:?}")),
        }
    }

    /// The OCI fallback runs the real guest in a container: the host's
    /// interpreter is bound into a digest-pinned image, and the manifest comes
    /// back as from the native sandbox.
    #[test]
    fn oci_fallback_runs_the_guest_in_a_container() -> Result<(), String> {
        const TEST: &str = "oci_fallback_runs_the_guest_in_a_container";
        let Some(python) = discovered_python() else {
            return missing_prerequisite(TEST, "python3 interpreter");
        };
        let Some(docker) = crate::prereq::locate_executable("docker", &[]) else {
            return missing_prerequisite(TEST, "docker");
        };
        let daemon = std::process::Command::new(&docker).arg("info").output();
        if !daemon.is_ok_and(|output| output.status.success()) {
            return missing_prerequisite(TEST, "a reachable docker daemon");
        }
        let pulled = std::process::Command::new(&docker)
            .args(["pull", "-q", OCI_TEST_IMAGE])
            .output();
        if !pulled.is_ok_and(|output| output.status.success()) {
            return missing_prerequisite(TEST, "the pinned test image (docker pull)");
        }
        let backend = crate::OciSandboxBackend::new(docker, OCI_TEST_IMAGE.to_owned());
        let scratch = ScratchDirectory::create().map_err(|error| error.to_string())?;
        let project = scratch.path().join("oci-project");
        fs::create_dir(&project).map_err(|error| error.to_string())?;
        let module_path = project.join("fixture.py");
        fs::write(&module_path, "value: int = 7\n").map_err(|error| error.to_string())?;
        let mut policy = fixture_policy(&project, scratch.path());
        policy.read_only_roots = runtime_roots(&project, &python);
        policy.writable_roots.clear();
        policy.memory_bytes = 512 * 1024 * 1024;
        // Container start-up is part of the guest's time on a busy runner.
        policy.wall_time_ms = 30_000;
        let request = PythonSpecializationRequest {
            smelt_version: "test".to_owned(),
            python_executable: python,
            project_root: project,
            import_paths: Vec::new(),
            modules: vec![PythonModule {
                name: "fixture".to_owned(),
                path: module_path,
            }],
            hashes: fixture_hashes(),
            sandbox_policy: policy,
        };
        let manifest = PythonSpecializer::new(Box::new(backend))
            .specialize(&request)
            .map_err(|error| error.to_string())?;
        let names = manifest
            .modules
            .iter()
            .flat_map(|module| &module.definitions)
            .map(|definition| definition.binding_name.as_str())
            .collect::<Vec<_>>();
        if manifest.sandbox_policy.backend == "oci-container" && names == ["value"] {
            return Ok(());
        }
        Err(format!(
            "backend {}, definitions {names:?}",
            manifest.sandbox_policy.backend
        ))
    }

    /// Ubuntu 24.04, pinned: a merged-`/usr` image the host's interpreter is
    /// bound into; nothing of its own runs.
    const OCI_TEST_IMAGE: &str =
        "ubuntu@sha256:fe81560990fae86dc4743202b2cb4d3df98d0bcf949173cecef15ce1127ef852";

    #[test]
    fn sandboxed_specializer_runs_when_backend_is_available() -> Result<(), String> {
        const TEST: &str = "sandboxed_specializer_runs_when_backend_is_available";
        let Some(python) = discovered_python() else {
            return missing_prerequisite(TEST, "python3 interpreter");
        };
        let Some(backend) = available_backend() else {
            return missing_prerequisite(TEST, "bubblewrap hard sandbox (bwrap + prlimit)");
        };
        let scratch = ScratchDirectory::create().map_err(|error| error.to_string())?;
        let project = scratch.path().join("sandbox-project");
        fs::create_dir(&project).map_err(|error| error.to_string())?;
        let module_path = project.join("fixture.py");
        fs::write(&module_path, "value: int = 7\n").map_err(|error| error.to_string())?;
        let mut policy = fixture_policy(&project, scratch.path());
        policy.read_only_roots = runtime_roots(&project, &python);
        policy.writable_roots.clear();
        policy.memory_bytes = 512 * 1024 * 1024;
        let request = PythonSpecializationRequest {
            smelt_version: "test".to_owned(),
            python_executable: python,
            project_root: project,
            import_paths: Vec::new(),
            modules: vec![PythonModule {
                name: "fixture".to_owned(),
                path: module_path,
            }],
            hashes: fixture_hashes(),
            sandbox_policy: policy,
        };
        let manifest = PythonSpecializer::new(backend)
            .specialize(&request)
            .map_err(|error| error.to_string())?;
        if manifest.modules.len() != 1 {
            return Err("sandboxed guest did not emit one module".to_owned());
        }
        Ok(())
    }

    /// Returns existing `CPython` runtime roots plus the fixture project.
    /// Read-only roots a sandboxed guest needs to run `python`.
    ///
    /// The interpreter's own prefix is included: hardcoding `/usr` only works
    /// for a distro-installed runtime, and a runner-installed one lives
    /// elsewhere.
    fn runtime_roots(project: &Path, python: &Path) -> Vec<String> {
        [
            Some(project.to_path_buf()),
            crate::prereq::runtime_prefix(python),
            Some(PathBuf::from("/usr")),
            Some(PathBuf::from("/lib")),
            Some(PathBuf::from("/lib64")),
        ]
        .into_iter()
        .flatten()
        .filter(|path| path.exists())
        .map(|path| path.display().to_string())
        .collect()
    }

    /// Locates a `CPython` interpreter for the guest tests.
    ///
    /// Searches `PATH` before the distro paths so a runner-installed
    /// interpreter is found rather than skipped.
    fn discovered_python() -> Option<PathBuf> {
        crate::prereq::locate_executable("python3", &["/usr/bin/python3", "/usr/local/bin/python3"])
    }

    /// Every interpreter a guard has to hold on: the discovered one, and the
    /// system's. A distribution's `CPython` ships many extension modules as files
    /// where a standalone build links them in, and only a file passes the
    /// guard.
    fn guest_interpreters() -> Vec<PathBuf> {
        let system = PathBuf::from("/usr/bin/python3");
        let mut found: Vec<PathBuf> = discovered_python().into_iter().collect();
        if system.is_file() && !found.contains(&system) {
            found.push(system);
        }
        found
    }

    /// Returns the hard-sandbox backend when it can actually enforce a policy.
    fn available_backend() -> Option<crate::LinuxBubblewrapBackend> {
        let backend = crate::LinuxBubblewrapBackend::discover();
        (backend.availability() == crate::BackendAvailability::Available).then_some(backend)
    }

    /// Runs the embedded guest against a representative fixture.
    fn run_fixture_guest(python: &Path) -> Result<SpecializationManifest, String> {
        let scratch = ScratchDirectory::create().map_err(|error| error.to_string())?;
        let project = scratch.path().join("project");
        fs::create_dir(&project).map_err(|error| error.to_string())?;
        let module_path = project.join("fixture.py");
        fs::write(&module_path, fixture_source()).map_err(|error| error.to_string())?;
        let policy = fixture_policy(&project, scratch.path());
        let hashes = fixture_hashes();
        let modules = vec![PythonModule {
            name: "fixture".to_owned(),
            path: module_path,
        }];
        let input = PythonGuestInput {
            smelt_version: "test",
            schema_version: MANIFEST_SCHEMA_VERSION,
            project_root: &project,
            import_paths: &[],
            modules: &modules,
            hashes: &hashes,
            sandbox_policy: &policy,
        };
        let request_path = scratch.path().join("request.json");
        write_if_changed(
            &request_path,
            &serde_json::to_vec(&input).map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?;
        let output = std::process::Command::new(python)
            .args(["-I", "-S", "-c"])
            .arg(PYTHON_GUEST)
            .arg(&request_path)
            .output()
            .map_err(|error| error.to_string())?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).into_owned());
        }
        decode_manifest(&output.stdout).map_err(|error| error.to_string())
    }

    /// Runs one fixture expected to fail with a guest diagnostic.
    fn run_rejected_fixture_guest(python: &Path, source: &str) -> Result<String, String> {
        let scratch = ScratchDirectory::create().map_err(|error| error.to_string())?;
        let project = scratch.path().join("rejected-project");
        fs::create_dir(&project).map_err(|error| error.to_string())?;
        let module_path = project.join("fixture.py");
        fs::write(&module_path, source).map_err(|error| error.to_string())?;
        let policy = fixture_policy(&project, scratch.path());
        let hashes = fixture_hashes();
        let modules = vec![PythonModule {
            name: "fixture".to_owned(),
            path: module_path,
        }];
        let input = PythonGuestInput {
            smelt_version: "test",
            schema_version: MANIFEST_SCHEMA_VERSION,
            project_root: &project,
            import_paths: &[],
            modules: &modules,
            hashes: &hashes,
            sandbox_policy: &policy,
        };
        let request_path = scratch.path().join("request.json");
        write_if_changed(
            &request_path,
            &serde_json::to_vec(&input).map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?;
        let output = std::process::Command::new(python)
            .args(["-I", "-S", "-c"])
            .arg(PYTHON_GUEST)
            .arg(&request_path)
            .output()
            .map_err(|error| error.to_string())?;
        if output.status.success() {
            return Err("dynamic attribute fixture unexpectedly specialized".to_owned());
        }
        Ok(String::from_utf8_lossy(&output.stderr).into_owned())
    }

    /// Runs a three-module graph containing a cycle and a class re-export.
    fn run_module_graph_guest(python: &Path) -> Result<SpecializationManifest, String> {
        let scratch = ScratchDirectory::create().map_err(|error| error.to_string())?;
        let project = scratch.path().join("module-graph");
        fs::create_dir(&project).map_err(|error| error.to_string())?;
        let sources = [
            (
                "a",
                "events = []\ndef record(value):\n    events.append(value)\nimport b\nrecord(\"a\")\nclass Product:\n    pass\n",
            ),
            ("b", "import a\na.record(\"b\")\n"),
            ("c", "from a import Product as Reexported\n"),
        ];
        let modules = sources
            .iter()
            .map(|(name, source)| {
                let path = project.join(format!("{name}.py"));
                fs::write(&path, source).map_err(|error| error.to_string())?;
                Ok(PythonModule {
                    name: (*name).to_owned(),
                    path,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let policy = fixture_policy(&project, scratch.path());
        let hashes = fixture_hashes();
        let input = PythonGuestInput {
            smelt_version: "test",
            schema_version: MANIFEST_SCHEMA_VERSION,
            project_root: &project,
            import_paths: &[],
            modules: &modules,
            hashes: &hashes,
            sandbox_policy: &policy,
        };
        let request_path = scratch.path().join("module-graph.json");
        write_if_changed(
            &request_path,
            &serde_json::to_vec(&input).map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?;
        let output = std::process::Command::new(python)
            .args(["-I", "-S", "-c"])
            .arg(PYTHON_GUEST)
            .arg(&request_path)
            .output()
            .map_err(|error| error.to_string())?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).into_owned());
        }
        decode_manifest(&output.stdout).map_err(|error| error.to_string())
    }

    /// Returns source covering wrappers, descriptors, and cyclic state.
    fn fixture_source() -> &'static str {
        r#"
def decorate(function):
    prefix = "value="
    def wrapper(value: int) -> str:
        return prefix + function(value)
    wrapper.__wrapped__ = function
    return wrapper

@decorate
def render(value: int) -> str:
    return str(value)

class Descriptor:
    def __set_name__(self, owner, name):
        self.name = name
    def __get__(self, instance, owner) -> int:
        return 1

class Model:
    field: int = Descriptor()
    _value: int = 1

    @property
    def value(self) -> int:
        return self._value

    @value.setter
    def value(self, value: int) -> None:
        self._value = value

cycle = []
cycle.append(cycle)
"#
    }

    /// Builds a representative restrictive policy.
    fn fixture_policy(project: &Path, scratch: &Path) -> SandboxPolicyRecord {
        SandboxPolicyRecord {
            backend: "test".to_owned(),
            network: false,
            read_only_roots: vec![project.display().to_string(), "/usr".to_owned()],
            writable_roots: vec![scratch.display().to_string()],
            environment: BTreeMap::new(),
            wall_time_ms: 1_000,
            cpu_time_ms: 1_000,
            memory_bytes: 128 * 1024 * 1024,
            process_limit: 1,
            output_bytes: 1024 * 1024,
            subprocesses: false,
            native_extensions: Vec::new(),
        }
    }

    /// Builds stable placeholder hashes for guest behavior tests.
    fn fixture_hashes() -> HashInputs {
        HashInputs {
            source: "source".to_owned(),
            dependencies: "dependencies".to_owned(),
            lockfile: "lockfile".to_owned(),
            environment: "environment".to_owned(),
            policy: "policy".to_owned(),
            callable_provenance: "provenance".to_owned(),
        }
    }

    /// Verifies the representative fixture's materialized shape.
    fn assert_fixture_manifest(manifest: &SpecializationManifest) -> Result<(), String> {
        let module = manifest
            .modules
            .first()
            .ok_or_else(|| "guest emitted no module record".to_owned())?;
        let render = module
            .definitions
            .iter()
            .find(|definition| definition.binding_name == "render")
            .ok_or_else(|| "decorated binding was not materialized".to_owned())?;
        let crate::Definition::Function(function) = &render.definition else {
            return Err("decorated binding did not remain callable".to_owned());
        };
        if function.wrapper_chain.is_empty() {
            return Err("decorator wrapper chain was not preserved".to_owned());
        }
        let model = module
            .definitions
            .iter()
            .find(|definition| definition.binding_name == "Model")
            .ok_or_else(|| "class binding was not materialized".to_owned())?;
        let crate::Definition::Class(class) = &model.definition else {
            return Err("Model binding was not a class".to_owned());
        };
        if class
            .descriptors
            .iter()
            .all(|descriptor| descriptor.name != "field")
        {
            return Err("typed descriptor was not materialized".to_owned());
        }
        assert_property_descriptor(manifest, class)?;
        let cycle_id = module
            .globals
            .get("cycle")
            .ok_or_else(|| "cycle global was not serialized".to_owned())?;
        let cycle = manifest
            .values
            .nodes
            .iter()
            .find(|node| node.id == *cycle_id)
            .ok_or_else(|| "cycle graph node was missing".to_owned())?;
        if !matches!(
            &cycle.value,
            crate::GraphValueKind::List(values) if values == &vec![*cycle_id]
        ) {
            return Err("self-referential list identity was not preserved".to_owned());
        }
        Ok(())
    }

    /// Verifies property accessor provenance and non-opaque graph state.
    fn assert_property_descriptor(
        manifest: &SpecializationManifest,
        class: &crate::ClassDefinition,
    ) -> Result<(), String> {
        let property = class
            .descriptors
            .iter()
            .find(|descriptor| descriptor.name == "value")
            .ok_or_else(|| "property descriptor was not materialized".to_owned())?;
        if property.getter.is_none() || property.setter.is_none() {
            return Err("property accessor provenance was not preserved".to_owned());
        }
        let property_value = manifest
            .values
            .nodes
            .iter()
            .find(|node| node.id == property.value)
            .ok_or_else(|| "property value graph node was missing".to_owned())?;
        if !matches!(
            &property_value.value,
            crate::GraphValueKind::Instance {
                class: property_class,
                fields,
            } if property_class == "builtins.property" && fields.is_empty()
        ) {
            return Err("property value must not retain opaque CPython callables".to_owned());
        }
        Ok(())
    }
}
