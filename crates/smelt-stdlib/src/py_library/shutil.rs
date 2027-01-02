//! `shutil` and `tempfile`.

use super::PyLibraryKind::{Constructor, Function, Method, Property};
use super::PyLibraryRow;

/// A function that asks or changes the files.
const fn asks(name: &'static str, signature: &'static str, rust: &'static str) -> PyLibraryRow {
    PyLibraryRow::new(Function, name, signature, rust).calls_nothing()
}

/// A method of a temporary folder.
const fn does(name: &'static str, signature: &'static str, rust: &'static str) -> PyLibraryRow {
    PyLibraryRow::new(Method, name, signature, rust).calls_nothing()
}

/// The rows of `shutil` and `tempfile`.
pub(super) const ROWS: &[PyLibraryRow] = &[
    asks(
        "shutil.copyfile",
        "(src: StrPath, dst: GivenPath, *, follow_symlinks: bool = True) -> GivenPath",
        "SmeltPyShutil::copyfile",
    ),
    asks(
        "shutil.copymode",
        "(src: StrPath, dst: StrPath) -> None",
        "SmeltPyShutil::copymode",
    ),
    asks(
        "shutil.copystat",
        "(src: StrPath, dst: StrPath) -> None",
        "SmeltPyShutil::copystat",
    ),
    asks(
        "shutil.copy",
        "(src: StrPath, dst: GivenPath, *, follow_symlinks: bool = True) -> str | GivenPath",
        "SmeltPyShutil::copy",
    ),
    asks(
        "shutil.copy2",
        "(src: StrPath, dst: GivenPath, *, follow_symlinks: bool = True) -> str | GivenPath",
        "SmeltPyShutil::copy2",
    ),
    asks(
        "shutil.copytree",
        "(src: StrPath, dst: GivenPath, symlinks: bool = False, ignore: None = None, *, ignore_dangling_symlinks: bool = False, dirs_exist_ok: bool = False) -> GivenPath",
        "SmeltPyShutil::copytree",
    ),
    PyLibraryRow::new(
        Function,
        "shutil.copytree",
        "(src: StrPath, dst: GivenPath, symlinks: bool = False, *, ignore: Callable[[str, list[str]], set[str]], ignore_dangling_symlinks: bool = False, dirs_exist_ok: bool = False) -> GivenPath",
        "SmeltPyShutil::copytree_without",
    ),
    PyLibraryRow::new(
        Function,
        "shutil.copytree",
        "(src: StrPath, dst: GivenPath, symlinks: bool, ignore: Callable[[str, list[str]], set[str]], *, ignore_dangling_symlinks: bool = False, dirs_exist_ok: bool = False) -> GivenPath",
        "SmeltPyShutil::copytree_without",
    ),
    asks(
        "shutil.ignore_patterns",
        "(*patterns: str) -> Callable[[str, list[str]], set[str]]",
        "SmeltPyShutil::ignore_patterns",
    )
    .never_raises(),
    asks(
        "shutil.rmtree",
        "(path: StrPath, ignore_errors: bool = False) -> None",
        "SmeltPyShutil::rmtree",
    ),
    asks(
        "shutil.move",
        "(src: StrPath, dst: GivenPath) -> str | GivenPath",
        "SmeltPyShutil::moved",
    ),
    asks(
        "shutil.which",
        "(cmd: str) -> str | None",
        "SmeltPyShutil::which",
    )
    .never_raises(),
    asks(
        "shutil.which",
        "(cmd: str, *, path: str) -> str | None",
        "SmeltPyShutil::which_in",
    )
    .never_raises(),
    asks("tempfile.gettempdir", "() -> str", "SmeltPyShutil::gettempdir"),
    asks(
        "tempfile.mkdtemp",
        "(suffix: str | None = None, prefix: str | None = None, dir: StrPath | None = None) -> str",
        "SmeltPyShutil::mkdtemp",
    ),
    PyLibraryRow::new(
        Constructor,
        "tempfile.TemporaryDirectory",
        "(suffix: str | None = None, prefix: str | None = None, dir: StrPath | None = None, ignore_cleanup_errors: bool = False, *, delete: bool = True) -> TemporaryDirectory",
        "SmeltPyTemporaryDirectory::create",
    )
    .calls_nothing(),
    PyLibraryRow::new(
        Property,
        "tempfile.TemporaryDirectory.name",
        "(self) -> str",
        "SmeltPyTemporaryDirectory::name",
    )
    .never_raises()
    .only_answers(),
    does(
        "tempfile.TemporaryDirectory.cleanup",
        "(self) -> None",
        "SmeltPyTemporaryDirectory::cleanup",
    ),
    does(
        "tempfile.TemporaryDirectory.__enter__",
        "(self) -> str",
        "SmeltPyTemporaryDirectory::name",
    )
    .never_raises(),
    does(
        "tempfile.TemporaryDirectory.__exit__",
        "(self, exc: Unused, value: Unused, tb: Unused) -> None",
        "SmeltPyTemporaryDirectory::exit",
    ),
];
