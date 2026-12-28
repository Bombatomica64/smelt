//! Native operations on Python filesystem paths.

/// A path operation with a statically known result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PyPathOp {
    /// `SmeltPyPath::new`.
    New,
    /// `SmeltPyPath::join`.
    Join,
    /// `SmeltPyPath::parent`.
    Parent,
    /// `SmeltPyPath::name`.
    Name,
    /// `SmeltPyPath::text`.
    Text,
    /// `SmeltPyPath::relative`.
    Relative,
    /// `SmeltPyPath::is_dir`.
    IsDir,
    /// `SmeltPyPath::is_file`.
    IsFile,
    /// `SmeltPyPath::exists`.
    Exists,
    /// `SmeltPyPath::entries`.
    Entries,
    /// `SmeltPyPath::read`.
    Read,
    /// `SmeltPyPath::read_lossy`.
    ReadLossy,
    /// `SmeltPyPath::resolve`.
    Resolve,
}

impl PyPathOp {
    /// Runtime method for this operation.
    #[must_use]
    pub const fn rust_name(self) -> &'static str {
        match self {
            Self::New => "new",
            Self::Join => "join",
            Self::Parent => "parent",
            Self::Name => "name",
            Self::Text => "text",
            Self::Relative => "relative",
            Self::IsDir => "is_dir",
            Self::IsFile => "is_file",
            Self::Exists => "exists",
            Self::Entries => "entries",
            Self::Read => "read",
            Self::ReadLossy => "read_lossy",
            Self::Resolve => "resolve",
        }
    }

    /// Whether the operation can raise a Python exception.
    #[must_use]
    pub const fn fallible(self) -> bool {
        matches!(
            self,
            Self::Relative | Self::Entries | Self::Read | Self::ReadLossy | Self::Resolve
        )
    }
}
