//! Native operations on Python filesystem paths.

/// A path operation with a statically known result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PyPathOp {
    /// `smelt_py_path::path`.
    New,
    /// `smelt_py_path::join`.
    Join,
    /// `smelt_py_path::parent`.
    Parent,
    /// `smelt_py_path::name`.
    Name,
    /// `smelt_py_path::text`.
    Text,
    /// `smelt_py_path::relative`.
    Relative,
    /// `::std::path::Path::is_dir`.
    IsDir,
    /// `::std::path::Path::is_file`.
    IsFile,
    /// `::std::path::Path::exists`.
    Exists,
    /// `smelt_py_path::entries`.
    Entries,
    /// `smelt_py_path::read`.
    Read,
    /// `smelt_py_path::read_lossy`.
    ReadLossy,
    /// Open a UTF-8 stream with a specified mode.
    Open,
    /// Read from the current position through EOF.
    FileRead,
    /// Write to the current position.
    FileWrite,
    /// Close the file for every alias.
    Close,
    /// Read the file without decoding or newline conversion.
    ReadBytes,
    /// Write unmodified bytes and return their count.
    WriteBytes,
    /// Write UTF-8 and report the number of characters.
    Write,
    /// Remove the file or symbolic link.
    Unlink,
    /// Make a directory with the two independent pathlib creation policies.
    Mkdir {
        /// Create missing ancestors.
        parents: bool,
        /// Allow an existing directory.
        exist_ok: bool,
    },
    /// `smelt_py_path::resolve`.
    Resolve,
}

impl PyPathOp {
    /// Runtime method for this operation.
    #[must_use]
    pub const fn rust_name(self) -> &'static str {
        match self {
            Self::New => "smelt_py_path::path",
            Self::Join => "smelt_py_path::join",
            Self::Parent => "smelt_py_path::parent",
            Self::Name => "smelt_py_path::name",
            Self::Text => "smelt_py_path::text",
            Self::Relative => "smelt_py_path::relative",
            Self::IsDir => "::std::path::Path::is_dir",
            Self::IsFile => "::std::path::Path::is_file",
            Self::Exists => "::std::path::Path::exists",
            Self::Entries => "smelt_py_path::entries",
            Self::Read => "smelt_py_path::read",
            Self::ReadLossy => "smelt_py_path::read_lossy",
            Self::Open => "smelt_py_path::open",
            Self::FileRead => "smelt_py_path::file_read",
            Self::FileWrite => "smelt_py_path::file_write",
            Self::Close => "smelt_py_path::close",
            Self::ReadBytes => "smelt_py_path::read_bytes",
            Self::WriteBytes => "smelt_py_path::write_bytes",
            Self::Write => "smelt_py_path::write",
            Self::Unlink => "smelt_py_path::unlink",
            Self::Mkdir { .. } => "smelt_py_path::mkdir",
            Self::Resolve => "smelt_py_path::resolve",
        }
    }

    /// Whether the operation can raise a Python exception.
    #[must_use]
    pub const fn fallible(self) -> bool {
        matches!(
            self,
            Self::Relative
                | Self::Entries
                | Self::Read
                | Self::ReadLossy
                | Self::Resolve
                | Self::Open
                | Self::FileRead
                | Self::FileWrite
                | Self::ReadBytes
                | Self::WriteBytes
                | Self::Write
                | Self::Unlink
                | Self::Mkdir { .. }
        )
    }
}
