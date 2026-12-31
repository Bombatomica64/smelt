//! Persistent specialization cache and package-artifact storage.
//!
//! A specialization artifact is the durable seam between host execution and
//! frontend lowering. Cache hits and packaged dependency artifacts use the
//! same validated, versioned representation.
//!
//! A key is the same in every checkout of a project, so an artifact spells the
//! files of the project from its root. What else may name the directory, such as a
//! value computed from `__file__`, is true only there: such an artifact is found
//! by the project in that directory alone.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{HostLanguage, SpecializationCacheKey, SpecializationManifest, validate_manifest};

/// One cache-addressed specialization manifest suitable for package transport.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpecializationArtifact {
    /// Cache key covering every input that produced the manifest.
    pub cache_key: SpecializationCacheKey,
    /// Materialized definition-time result.
    pub manifest: SpecializationManifest,
    /// The only project directory the result holds in, when it depends on it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub only_in: Option<String>,
}

/// How an artifact spells the directory of its project.
const PROJECT: &str = "<project>";

/// Filesystem-backed specialization artifact store.
#[derive(Debug, Clone)]
pub struct SpecializationArtifactStore {
    /// Root containing language-specific artifact directories.
    root: PathBuf,
    /// The directory of the project the artifacts are read and written for.
    project: String,
}

impl SpecializationArtifactStore {
    /// Creates a store rooted at `root`, for the project in the directory `project`.
    #[must_use]
    pub fn new(root: impl Into<PathBuf>, project: &Path) -> Self {
        Self {
            root: root.into(),
            project: project.display().to_string(),
        }
    }

    /// Returns the artifact path for one language and cache key.
    #[must_use]
    pub fn artifact_path(&self, language: HostLanguage, key: &SpecializationCacheKey) -> PathBuf {
        self.root
            .join(language_directory(language))
            .join(format!("{}.json", key.as_str()))
    }

    /// Loads and validates an artifact when it exists.
    ///
    /// # Errors
    ///
    /// Returns an error for unreadable, malformed, mismatched, or structurally
    /// invalid artifacts. A missing artifact is a normal cache miss.
    pub fn load(
        &self,
        language: HostLanguage,
        key: &SpecializationCacheKey,
    ) -> Result<Option<SpecializationManifest>, ArtifactError> {
        let path = self.artifact_path(language, key);
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(ArtifactError::Io(error)),
        };
        let mut json: Value = serde_json::from_slice(&bytes)?;
        rewrite_places(&mut json, PROJECT, &self.project);
        let artifact: SpecializationArtifact = serde_json::from_value(json)?;
        if artifact.only_in.is_some_and(|only| only != self.project) {
            return Ok(None);
        }
        if &artifact.cache_key != key {
            return Err(ArtifactError::CacheKeyMismatch {
                expected: key.as_str().to_owned(),
                actual: artifact.cache_key.as_str().to_owned(),
            });
        }
        if artifact.manifest.language != language {
            return Err(ArtifactError::LanguageMismatch {
                expected: language,
                actual: artifact.manifest.language,
            });
        }
        validate_manifest(&artifact.manifest).map_err(ArtifactError::InvalidManifest)?;
        Ok(Some(artifact.manifest))
    }

    /// Writes an artifact only when its serialized bytes changed.
    ///
    /// Returns `true` when the filesystem was updated and `false` when the
    /// existing artifact was byte-identical.
    ///
    /// # Errors
    ///
    /// Returns an error for serialization or filesystem failures.
    pub fn store(
        &self,
        key: &SpecializationCacheKey,
        manifest: &SpecializationManifest,
    ) -> Result<bool, ArtifactError> {
        validate_manifest(manifest).map_err(ArtifactError::InvalidManifest)?;
        let artifact = SpecializationArtifact {
            cache_key: key.clone(),
            manifest: manifest.clone(),
            only_in: None,
        };
        let mut json = serde_json::to_value(&artifact)?;
        rewrite_places(&mut json, &self.project, PROJECT);
        if names(&json, &self.project)
            && let Value::Object(fields) = &mut json
        {
            fields.insert("only_in".to_owned(), self.project.clone().into());
        }
        let bytes = serde_json::to_vec_pretty(&json)?;
        let path = self.artifact_path(manifest.language, key);
        write_if_changed(&path, &bytes)
    }

    /// Whether `path` is an artifact file this store wrote: it lies at
    /// `<root>/<language>/<key>.json` and holds an artifact whose cache key is
    /// `<key>` (the layout and content [`Self::store`] writes).
    ///
    /// `smelt clean` asks this to tell the build's own artifacts from files
    /// someone put in the output directory.
    #[must_use]
    pub fn wrote(&self, path: &Path) -> bool {
        let Ok(relative) = path.strip_prefix(&self.root) else {
            return false;
        };
        let mut components = relative.components();
        let (Some(language), Some(file), None) =
            (components.next(), components.next(), components.next())
        else {
            return false;
        };
        let known_language = [HostLanguage::Python, HostLanguage::TypeScript]
            .into_iter()
            .any(|known| language.as_os_str() == language_directory(known));
        let Some(stem) = Path::new(file.as_os_str())
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.strip_suffix(".json"))
        else {
            return false;
        };
        known_language
            && fs::read(path)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<SpecializationArtifact>(&bytes).ok())
                .is_some_and(|artifact| artifact.cache_key.as_str() == stem)
    }

    /// Copies a cached artifact into a package artifact directory.
    ///
    /// The package layout is identical to the cache layout, so consumers can
    /// point a store directly at an unpacked dependency artifact.
    ///
    /// # Errors
    ///
    /// Returns an error when the cache entry is absent or cannot be validated
    /// or written.
    pub fn publish(
        &self,
        package_root: &Path,
        language: HostLanguage,
        key: &SpecializationCacheKey,
    ) -> Result<bool, ArtifactError> {
        let manifest = self
            .load(language, key)?
            .ok_or_else(|| ArtifactError::Missing(key.as_str().to_owned()))?;
        Self::new(package_root, Path::new(&self.project)).store(key, &manifest)
    }
}

/// Specialization artifact storage failure.
#[derive(Debug)]
pub enum ArtifactError {
    /// Filesystem operation failed.
    Io(io::Error),
    /// Artifact JSON was malformed.
    Decode(serde_json::Error),
    /// Artifact filename key and embedded key differ.
    CacheKeyMismatch {
        /// Key requested by the caller.
        expected: String,
        /// Key embedded in the artifact.
        actual: String,
    },
    /// Artifact was stored under the wrong language.
    LanguageMismatch {
        /// Language requested by the caller.
        expected: HostLanguage,
        /// Language embedded in the manifest.
        actual: HostLanguage,
    },
    /// Manifest failed structural validation.
    InvalidManifest(Vec<crate::ManifestError>),
    /// A requested cache entry did not exist.
    Missing(String),
}

impl std::fmt::Display for ArtifactError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "specialization artifact I/O failed: {error}"),
            Self::Decode(error) => {
                write!(
                    formatter,
                    "specialization artifact JSON is invalid: {error}"
                )
            }
            Self::CacheKeyMismatch { expected, actual } => write!(
                formatter,
                "specialization artifact cache key mismatch: expected {expected}, found {actual}"
            ),
            Self::LanguageMismatch { expected, actual } => write!(
                formatter,
                "specialization artifact language mismatch: expected {}, found {}",
                language_name(*expected),
                language_name(*actual),
            ),
            Self::InvalidManifest(errors) => write!(
                formatter,
                "specialization artifact manifest is invalid: {}",
                errors
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("; ")
            ),
            Self::Missing(key) => write!(formatter, "specialization cache entry {key} is missing"),
        }
    }
}

impl std::error::Error for ArtifactError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Decode(error) => Some(error),
            Self::CacheKeyMismatch { .. }
            | Self::LanguageMismatch { .. }
            | Self::InvalidManifest(_)
            | Self::Missing(_) => None,
        }
    }
}

impl From<io::Error> for ArtifactError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for ArtifactError {
    fn from(error: serde_json::Error) -> Self {
        Self::Decode(error)
    }
}

/// Stable directory spelling used by caches and package artifacts.
const fn language_directory(language: HostLanguage) -> &'static str {
    match language {
        HostLanguage::Python => "python",
        HostLanguage::TypeScript => "typescript",
    }
}

/// Human-readable host language spelling used by diagnostics.
const fn language_name(language: HostLanguage) -> &'static str {
    match language {
        HostLanguage::Python => "Python",
        HostLanguage::TypeScript => "TypeScript",
    }
}

/// Moves the files and directories `json` places below `from` to `to`: what a
/// manifest keeps under `path`, `file` and `read_only_roots`. No text of the program
/// itself is under these keys: where a key is one of its names, the value is a
/// [`ValueId`](crate::ValueId), a number.
fn rewrite_places(json: &mut Value, from: &str, to: &str) {
    let rewrite = |place: &mut Value| {
        let after = place.as_str().and_then(|path| path.strip_prefix(from));
        if let Some(below) = after.filter(|rest| rest.is_empty() || rest.starts_with(['/', '\\'])) {
            *place = format!("{to}{below}").into();
        }
    };
    match json {
        Value::Object(fields) => {
            for (name, field) in fields {
                match (name.as_str(), field) {
                    ("path" | "file", place @ Value::String(_)) => rewrite(place),
                    ("read_only_roots", Value::Array(roots)) => roots.iter_mut().for_each(rewrite),
                    (_, inner) => rewrite_places(inner, from, to),
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                rewrite_places(item, from, to);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
}

/// Whether a text in `json` contains `directory`.
fn names(json: &Value, directory: &str) -> bool {
    match json {
        Value::String(text) => text.contains(directory),
        Value::Array(items) => items.iter().any(|item| names(item, directory)),
        Value::Object(fields) => fields.values().any(|field| names(field, directory)),
        Value::Null | Value::Bool(_) | Value::Number(_) => false,
    }
}

/// Files written by this process. Each gets a temporary name of its own from it: two
/// threads may write one file at once.
static WRITES: AtomicU64 = AtomicU64::new(0);

/// Creates parent directories and preserves mtime for identical bytes. Builds
/// that share a cache find the whole file or none.
fn write_if_changed(path: &Path, bytes: &[u8]) -> Result<bool, ArtifactError> {
    if fs::read(path).is_ok_and(|current| current == bytes) {
        return Ok(false);
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let nth = WRITES.fetch_add(1, Ordering::Relaxed);
    let written = path.with_extension(format!("{}.{nth}.tmp", std::process::id()));
    fs::write(&written, bytes)?;
    fs::rename(&written, path)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use crate::{
        GraphValue, GraphValueKind, HashInputs, MANIFEST_SCHEMA_VERSION, SandboxPolicyRecord,
        StaticType, ValueGraph, ValueId,
    };

    use super::*;

    /// Boxed dynamic error type shared by the artifact tests.
    type TestResult = Result<(), Box<dyn std::error::Error>>;

    #[test]
    fn artifact_round_trip_preserves_cycles_and_identity() -> TestResult {
        let temp = tempfile::tempdir()?;
        let store = SpecializationArtifactStore::new(temp.path(), Path::new("/project"));
        let key = key()?;
        let manifest = manifest();
        if !store.store(&key, &manifest)? {
            return Err("first artifact write did not update the filesystem".into());
        }
        if store.store(&key, &manifest)? {
            return Err("identical artifact bytes were rewritten".into());
        }
        let loaded = store
            .load(HostLanguage::Python, &key)?
            .ok_or("artifact cache miss")?;
        if loaded != manifest {
            return Err("artifact round trip changed the manifest".into());
        }
        Ok(())
    }

    #[test]
    fn packaged_artifact_uses_the_cache_layout() -> TestResult {
        let cache = tempfile::tempdir()?;
        let package = tempfile::tempdir()?;
        let store = SpecializationArtifactStore::new(cache.path(), Path::new("/project"));
        let key = key()?;
        store.store(&key, &manifest())?;
        if !store.publish(package.path(), HostLanguage::Python, &key)? {
            return Err("package artifact was not written".into());
        }
        let packaged = SpecializationArtifactStore::new(package.path(), Path::new("/project"))
            .load(HostLanguage::Python, &key)?;
        if packaged.is_none() {
            return Err("package artifact could not be loaded as a cache entry".into());
        }
        Ok(())
    }

    /// A checkout finds what another one stored, with the files where it has
    /// them; not a result that holds the other's directory as a value.
    #[test]
    fn another_checkout_finds_only_what_holds_there() -> TestResult {
        let temp = tempfile::tempdir()?;
        let [one, other] = ["/one/project", "/other/project"]
            .map(|project| SpecializationArtifactStore::new(temp.path(), Path::new(project)));
        let key = key()?;
        let in_project = |project: &str, value: &str| {
            let mut manifest = manifest();
            manifest.sandbox_policy.read_only_roots = vec![project.to_owned(), "/usr".to_owned()];
            manifest.effects = vec![crate::EffectReplay::Output {
                stderr: false,
                text: value.to_owned(),
                path: Some(format!("{project}/src/main.py")),
                line: Some(1),
            }];
            manifest
        };
        one.store(&key, &in_project("/one/project", "text"))?;
        if other.load(HostLanguage::Python, &key)? != Some(in_project("/other/project", "text")) {
            return Err("the other checkout does not find its own files".into());
        }
        let located = in_project("/one/project", "/one/project/data");
        one.store(&key, &located)?;
        if other.load(HostLanguage::Python, &key)?.is_some() {
            return Err("a value of one directory was used in another".into());
        }
        if one.load(HostLanguage::Python, &key)? != Some(located) {
            return Err("the project lost its own result".into());
        }
        Ok(())
    }

    /// Text of the program under names a manifest keeps places under is not one of
    /// its places: it stays as it is, and holds only in its own directory.
    #[test]
    fn a_text_of_the_program_is_no_place_of_the_manifest() -> TestResult {
        let temp = tempfile::tempdir()?;
        let [one, other] = ["/one/project", "/other/project"]
            .map(|project| SpecializationArtifactStore::new(temp.path(), Path::new(project)));
        let key = key()?;
        let text = GraphValue {
            id: ValueId(1),
            ty: StaticType::String,
            value: GraphValueKind::String("/one/project/data".to_owned()),
        };
        let names = ["path", "file", "read_only_roots"];
        let settings = GraphValue {
            id: ValueId(0),
            ty: StaticType::Named("main.Settings".to_owned()),
            value: GraphValueKind::Instance {
                class: "main.Settings".to_owned(),
                fields: names.map(|name| (name.to_owned(), ValueId(1))).into(),
            },
        };
        let mut manifest = manifest();
        manifest.values.nodes = vec![settings, text];
        one.store(&key, &manifest)?;
        if one.load(HostLanguage::Python, &key)?.as_ref() != Some(&manifest) {
            return Err("a text of the program changed".into());
        }
        if other.load(HostLanguage::Python, &key)?.is_some() {
            return Err("a text of one directory was used in another".into());
        }
        Ok(())
    }

    fn key() -> Result<SpecializationCacheKey, serde_json::Error> {
        let project =
            crate::ProjectRoot::new(Path::new("/project")).map_err(serde::de::Error::custom)?;
        SpecializationCacheKey::compute(&crate::CacheKeyInput::new(
            HostLanguage::Python,
            "test-runtime".to_owned(),
            hashes(),
            Vec::new(),
            project.portable_policy(&policy()),
        ))
    }

    fn manifest() -> SpecializationManifest {
        SpecializationManifest {
            smelt_version: "test".to_owned(),
            schema_version: MANIFEST_SCHEMA_VERSION,
            language: HostLanguage::Python,
            host_runtime_version: "test-runtime".to_owned(),
            hashes: hashes(),
            sandbox_policy: policy(),
            modules: Vec::new(),
            values: ValueGraph { nodes: Vec::new() },
            effects: Vec::new(),
            required_adapters: Vec::new(),
        }
    }

    fn hashes() -> HashInputs {
        HashInputs {
            source: "source".to_owned(),
            dependencies: "dependencies".to_owned(),
            lockfile: "lockfile".to_owned(),
            environment: "environment".to_owned(),
            policy: "policy".to_owned(),
            callable_provenance: "provenance".to_owned(),
        }
    }

    fn policy() -> SandboxPolicyRecord {
        SandboxPolicyRecord {
            backend: "test".to_owned(),
            network: false,
            read_only_roots: Vec::new(),
            writable_roots: Vec::new(),
            environment: BTreeMap::new(),
            wall_time_ms: 1,
            cpu_time_ms: 1,
            memory_bytes: 1,
            process_limit: 1,
            output_bytes: 1,
            subprocesses: false,
            native_extensions: Vec::new(),
        }
    }
}
