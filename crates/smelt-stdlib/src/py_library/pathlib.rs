//! `pathlib`.

use super::PyLibraryKind::{ClassMethod, Constructor, Method, Property};
use super::PyLibraryRow;

/// A function of the path's text alone, which cannot fail.
const fn text(name: &'static str, signature: &'static str, rust: &'static str) -> PyLibraryRow {
    PyLibraryRow::new(Method, name, signature, rust)
        .never_raises()
        .only_answers()
}

/// An attribute.
const fn part(name: &'static str, signature: &'static str, rust: &'static str) -> PyLibraryRow {
    PyLibraryRow::new(Property, name, signature, rust)
        .never_raises()
        .only_answers()
}

/// A function of the path's text alone, which raises for some.
const fn checked(name: &'static str, signature: &'static str, rust: &'static str) -> PyLibraryRow {
    PyLibraryRow::new(Method, name, signature, rust).only_answers()
}

/// A question to the file system whose failure is an answer.
const fn asks(name: &'static str, signature: &'static str, rust: &'static str) -> PyLibraryRow {
    PyLibraryRow::new(Method, name, signature, rust)
        .never_raises()
        .calls_nothing()
}

/// A use of the file system, which can fail.
const fn does(name: &'static str, signature: &'static str, rust: &'static str) -> PyLibraryRow {
    PyLibraryRow::new(Method, name, signature, rust).calls_nothing()
}

/// The functions of `pathlib`.
pub(super) const ROWS: &[PyLibraryRow] = &[
    PyLibraryRow::new(
        Constructor,
        "pathlib.Path",
        "(arg: StrPath, /) -> Path",
        "SmeltPyPath::new",
    )
    .never_raises()
    .only_answers(),
    PyLibraryRow::new(
        Constructor,
        "pathlib.Path",
        "(*args: StrPath) -> Path",
        "SmeltPyPath::of",
    )
    .never_raises()
    .only_answers(),
    PyLibraryRow::new(
        Constructor,
        "pathlib.Path",
        "(*args: StarredPaths) -> Path",
        "SmeltPyPath::of_list",
    )
    .never_raises()
    .only_answers(),
    text(
        "pathlib.Path.__truediv__",
        "(self, key: StrPath) -> Path",
        "SmeltPyPath::join",
    ),
    text(
        "pathlib.Path.__rtruediv__",
        "(self, key: StrPath) -> Path",
        "SmeltPyPath::join_onto",
    ),
    text(
        "pathlib.Path.joinpath",
        "(self, arg: StrPath, /) -> Path",
        "SmeltPyPath::join",
    ),
    text(
        "pathlib.Path.joinpath",
        "(self, *pathsegments: StrPath) -> Path",
        "SmeltPyPath::join_all",
    ),
    text(
        "pathlib.Path.joinpath",
        "(self, *pathsegments: StarredPaths) -> Path",
        "SmeltPyPath::join_list",
    ),
    text(
        "pathlib.Path.__fspath__",
        "(self) -> str",
        "SmeltPyPath::text",
    ),
    text(
        "pathlib.Path.as_posix",
        "(self) -> str",
        "SmeltPyPath::text",
    ),
    part("pathlib.Path.name", "(self) -> str", "SmeltPyPath::name"),
    part("pathlib.Path.stem", "(self) -> str", "SmeltPyPath::stem"),
    part(
        "pathlib.Path.suffix",
        "(self) -> str",
        "SmeltPyPath::suffix",
    ),
    part(
        "pathlib.Path.suffixes",
        "(self) -> list[str]",
        "SmeltPyPath::suffixes",
    ),
    part(
        "pathlib.Path.parent",
        "(self) -> Path",
        "SmeltPyPath::parent",
    ),
    part(
        "pathlib.Path.parents",
        "(self) -> tuple[Path, ...]",
        "SmeltPyPath::parents",
    ),
    part(
        "pathlib.Path.parts",
        "(self) -> tuple[str, ...]",
        "SmeltPyPath::parts",
    ),
    part("pathlib.Path.anchor", "(self) -> str", "SmeltPyPath::root"),
    part("pathlib.Path.root", "(self) -> str", "SmeltPyPath::root"),
    part("pathlib.Path.drive", "(self) -> str", "SmeltPyPath::drive"),
    text(
        "pathlib.Path.is_absolute",
        "(self) -> bool",
        "SmeltPyPath::is_absolute",
    ),
    text(
        "pathlib.Path.is_relative_to",
        "(self, other: StrPath) -> bool",
        "SmeltPyPath::is_relative_to",
    ),
    checked(
        "pathlib.Path.relative_to",
        "(self, other: StrPath, *, walk_up: bool = False) -> Path",
        "SmeltPyPath::relative_to",
    ),
    checked(
        "pathlib.Path.with_name",
        "(self, name: str) -> Path",
        "SmeltPyPath::with_name",
    ),
    checked(
        "pathlib.Path.with_stem",
        "(self, stem: str) -> Path",
        "SmeltPyPath::with_stem",
    ),
    checked(
        "pathlib.Path.with_suffix",
        "(self, suffix: str) -> Path",
        "SmeltPyPath::with_suffix",
    ),
    checked(
        "pathlib.Path.match",
        "(self, path_pattern: StrPath) -> bool",
        "SmeltPyPath::matches",
    ),
    text(
        "pathlib.Path.full_match",
        "(self, pattern: StrPath) -> bool",
        "SmeltPyPath::matches_whole",
    ),
    checked(
        "pathlib.Path.as_uri",
        "(self) -> str",
        "SmeltPyPath::as_uri",
    ),
    asks(
        "pathlib.Path.exists",
        "(self) -> bool",
        "SmeltPyPath::exists",
    ),
    does(
        "pathlib.Path.stat",
        "(self) -> stat_result",
        "SmeltPyPath::stat",
    ),
    does(
        "pathlib.Path.stat",
        "(self, *, follow_symlinks: bool = True) -> stat_result",
        "SmeltPyPath::stat_at",
    ),
    does(
        "pathlib.Path.lstat",
        "(self) -> stat_result",
        "SmeltPyPath::lstat",
    ),
    part(
        "os.stat_result.st_mode",
        "(self) -> int",
        "SmeltPyStat::mode",
    ),
    part("os.stat_result.st_ino", "(self) -> int", "SmeltPyStat::ino"),
    part("os.stat_result.st_dev", "(self) -> int", "SmeltPyStat::dev"),
    part(
        "os.stat_result.st_nlink",
        "(self) -> int",
        "SmeltPyStat::nlink",
    ),
    part("os.stat_result.st_uid", "(self) -> int", "SmeltPyStat::uid"),
    part("os.stat_result.st_gid", "(self) -> int", "SmeltPyStat::gid"),
    part(
        "os.stat_result.st_size",
        "(self) -> int",
        "SmeltPyStat::size",
    ),
    part(
        "os.stat_result.st_atime",
        "(self) -> float",
        "SmeltPyStat::atime",
    ),
    part(
        "os.stat_result.st_mtime",
        "(self) -> float",
        "SmeltPyStat::mtime",
    ),
    part(
        "os.stat_result.st_ctime",
        "(self) -> float",
        "SmeltPyStat::ctime",
    ),
    part(
        "os.stat_result.st_atime_ns",
        "(self) -> int",
        "SmeltPyStat::atime_ns",
    ),
    part(
        "os.stat_result.st_mtime_ns",
        "(self) -> int",
        "SmeltPyStat::mtime_ns",
    ),
    part(
        "os.stat_result.st_ctime_ns",
        "(self) -> int",
        "SmeltPyStat::ctime_ns",
    ),
    asks(
        "pathlib.Path.exists",
        "(self, *, follow_symlinks: bool = True) -> bool",
        "SmeltPyPath::exists_at",
    ),
    asks(
        "pathlib.Path.is_file",
        "(self) -> bool",
        "SmeltPyPath::is_file",
    ),
    asks(
        "pathlib.Path.is_file",
        "(self, *, follow_symlinks: bool = True) -> bool",
        "SmeltPyPath::is_file_at",
    ),
    asks(
        "pathlib.Path.is_dir",
        "(self) -> bool",
        "SmeltPyPath::is_dir",
    ),
    asks(
        "pathlib.Path.is_dir",
        "(self, *, follow_symlinks: bool = True) -> bool",
        "SmeltPyPath::is_dir_at",
    ),
    asks(
        "pathlib.Path.is_symlink",
        "(self) -> bool",
        "SmeltPyPath::is_symlink",
    ),
    does(
        "pathlib.Path.iterdir",
        "(self) -> Iterator[Path]",
        "SmeltPyPath::iterdir",
    ),
    does(
        "pathlib.Path.glob",
        "(self, pattern: StrPath) -> Iterator[Path]",
        "SmeltPyPath::glob",
    ),
    does(
        "pathlib.Path.rglob",
        "(self, pattern: StrPath) -> Iterator[Path]",
        "SmeltPyPath::rglob",
    ),
    does(
        "pathlib.Path.resolve",
        "(self, strict: bool = False) -> Path",
        "SmeltPyPath::resolve",
    ),
    does(
        "pathlib.Path.absolute",
        "(self) -> Path",
        "SmeltPyPath::absolute",
    ),
    does(
        "pathlib.Path.expanduser",
        "(self) -> Path",
        "SmeltPyPath::expanduser",
    ),
    does(
        "pathlib.Path.readlink",
        "(self) -> Path",
        "SmeltPyPath::readlink",
    ),
    does(
        "pathlib.Path.samefile",
        "(self, other_path: StrPath) -> bool",
        "SmeltPyPath::samefile",
    ),
    does(
        "pathlib.Path.read_text",
        "(self, encoding: Utf8 = None) -> str",
        "SmeltPyPath::read_text",
    ),
    does(
        "pathlib.Path.read_text",
        "(self, encoding: str | None = None, errors: str | None = None, newline: str | None = None) -> str",
        "SmeltPyPath::read_text_with",
    ),
    does(
        "pathlib.Path.write_text",
        "(self, data: str, encoding: Utf8 = None) -> int",
        "SmeltPyPath::write_text",
    ),
    does(
        "pathlib.Path.write_text",
        "(self, data: str, encoding: str | None = None, errors: str | None = None, newline: str | None = None) -> int",
        "SmeltPyPath::write_text_with",
    ),
    does(
        "pathlib.Path.read_bytes",
        "(self) -> bytes",
        "SmeltPyPath::read_bytes",
    ),
    does(
        "pathlib.Path.write_bytes",
        "(self, data: bytes) -> int",
        "SmeltPyPath::write_bytes",
    ),
    does(
        "pathlib.Path.unlink",
        "(self, missing_ok: bool = False) -> None",
        "SmeltPyPath::unlink",
    ),
    does(
        "pathlib.Path.mkdir",
        "(self, mode: int = 0o777, parents: bool = False, exist_ok: bool = False) -> None",
        "SmeltPyPath::mkdir",
    ),
    does("pathlib.Path.rmdir", "(self) -> None", "SmeltPyPath::rmdir"),
    does(
        "pathlib.Path.rename",
        "(self, target: StrPath) -> Path",
        "SmeltPyPath::rename",
    ),
    does(
        "pathlib.Path.replace",
        "(self, target: StrPath) -> Path",
        "SmeltPyPath::rename",
    ),
    does(
        "pathlib.Path.touch",
        "(self, mode: int = 0o666, exist_ok: bool = True) -> None",
        "SmeltPyPath::touch",
    ),
    does(
        "pathlib.Path.chmod",
        "(self, mode: int) -> None",
        "SmeltPyPath::chmod",
    ),
    does(
        "pathlib.Path.symlink_to",
        "(self, target: StrPath, target_is_directory: bool = False) -> None",
        "SmeltPyPath::symlink_to",
    ),
    does(
        "pathlib.Path.hardlink_to",
        "(self, target: StrPath) -> None",
        "SmeltPyPath::hardlink_to",
    ),
    PyLibraryRow::new(
        ClassMethod,
        "pathlib.Path.cwd",
        "() -> Path",
        "SmeltPyPath::cwd",
    )
    .calls_nothing(),
    PyLibraryRow::new(
        ClassMethod,
        "pathlib.Path.home",
        "() -> Path",
        "SmeltPyPath::home",
    )
    .calls_nothing(),
    does(
        "pathlib.Path.open",
        "(self, mode: OpenTextMode = 'r', *, encoding: Utf8Label = None) -> TextIOWrapper",
        "SmeltPyTextFile::open",
    ),
    does(
        "pathlib.Path.open",
        "(self, mode: OpenTextMode = 'r', buffering: int = -1, encoding: str | None = None, errors: str | None = None, newline: str | None = None) -> TextIOWrapper",
        "SmeltPyTextFile::open_with",
    ),
    does(
        "pathlib.Path.open",
        "(self, mode: OpenBinaryMode) -> BinaryIO",
        "SmeltPyBinaryFile::open",
    ),
    does(
        "pathlib.Path.open",
        "(self, mode: OpenBinaryMode, buffering: int = -1) -> BinaryIO",
        "SmeltPyBinaryFile::open_with",
    ),
];
