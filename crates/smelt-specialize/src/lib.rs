//! Build-time host-runtime specialization for definition-time metaprogramming.
//!
//! This crate owns the boundary between source graph resolution and frontend
//! lowering. Host runtimes materialize definition-time behavior into a
//! versioned [`SpecializationManifest`]; frontends consume that manifest as
//! ordinary typed source structure and never launch host processes.

#![expect(
    clippy::exhaustive_structs,
    clippy::exhaustive_enums,
    reason = "the manifest is a versioned interchange schema whose variants must be explicit"
)]

mod artifact;
mod cache_key;
mod detection;
mod manifest;
mod node;
pub mod prereq;
pub mod process_tree;
mod python;
mod sandbox;

pub use artifact::{ArtifactError, SpecializationArtifact, SpecializationArtifactStore};
pub use cache_key::{
    CacheKeyInput, GuestScriptHash, ProjectRoot, SPECIALIZER_REVISION, SpecializationCacheKey,
    SpecializerIdentity,
};
pub use detection::{
    DetectionReason, ModuleDetection, ModuleInput, calls_decorators_in_place,
    detect_specialization_modules, has_decorators,
};
pub use manifest::{
    AdapterRequirement, BindingMode, CallableProvenance, ClassDefinition, ConstructorShape,
    Definition, DefinitionKind, DescriptorDefinition, EffectReplay, FieldDefinition,
    FunctionDefinition, FunctionSignature, GraphValue, GraphValueKind, HashInputs, HostLanguage,
    InitializerKind, InitializerRecord, ManifestError, MaterializedDefinition, MetadataEntry,
    ModuleRecord, Parameter, ParameterKind, SandboxPolicyRecord, SourceProvenance, SourceSpan,
    SpecializationManifest, StaticType, ValueGraph, ValueId, source_code_hash, validate_manifest,
};
pub use node::{NodeModule, NodeSpecializationError, NodeSpecializationRequest, NodeSpecializer};
pub use python::{
    PythonModule, PythonSpecializationError, PythonSpecializationRequest, PythonSpecializer,
};
pub use sandbox::{
    BackendAvailability, LinuxBubblewrapBackend, MacOsSandboxBackend, OciSandboxBackend,
    PreparedCommand, SandboxBackend, SandboxError, SandboxOutput, SandboxRequest, SandboxRunner,
    WindowsAppContainerBackend, default_platform_backend, platform_backend,
};

/// Current specialization manifest schema version.
///
/// 2: `undefined` is its own static type and value kind (`Undefined`), apart
/// from `null`; a version-1 manifest reported both as `null`.
pub const MANIFEST_SCHEMA_VERSION: u32 = 2;
