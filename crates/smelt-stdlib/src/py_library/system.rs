//! `sys`, `os` and `os.path`.

use super::PyLibraryKind::{Function, Property};
use super::PyLibraryRow;

/// What a module's variable holds: the same object at every read.
const fn variable(name: &'static str, signature: &'static str, rust: &'static str) -> PyLibraryRow {
    PyLibraryRow::new(Property, name, signature, rust)
        .never_raises()
        .calls_nothing()
}

/// A function that asks or changes the system.
const fn asks(name: &'static str, signature: &'static str, rust: &'static str) -> PyLibraryRow {
    PyLibraryRow::new(Function, name, signature, rust).calls_nothing()
}

/// A question about a file that a failure answers with `False`.
const fn tells(name: &'static str, signature: &'static str, rust: &'static str) -> PyLibraryRow {
    asks(name, signature, rust).never_raises()
}

/// A function of the text of a path alone.
const fn spells(name: &'static str, signature: &'static str, rust: &'static str) -> PyLibraryRow {
    PyLibraryRow::new(Function, name, signature, rust)
        .never_raises()
        .only_answers()
}

/// The rows of `sys`, `os` and `os.path`.
pub(super) const ROWS: &[PyLibraryRow] = &[
    variable("sys.stdin", "() -> TextIOWrapper", "SmeltPyTextFile::stdin"),
    variable(
        "sys.stdout",
        "() -> TextIOWrapper",
        "SmeltPyTextFile::stdout",
    ),
    variable(
        "sys.stderr",
        "() -> TextIOWrapper",
        "SmeltPyTextFile::stderr",
    ),
    variable("sys.argv", "() -> list[str]", "SmeltPyOs::argv"),
    variable("sys.platform", "() -> str", "SmeltPyOs::platform"),
    variable("os.environ", "() -> dict[str, str]", "SmeltPyOs::environ"),
    tells("os.getenv", "(key: str) -> str | None", "SmeltPyOs::getenv"),
    tells(
        "os.getenv",
        "(key: str, default: str) -> str",
        "SmeltPyOs::getenv_or",
    ),
    asks("os.getcwd", "() -> str", "SmeltPyOs::getcwd"),
    asks(
        "os.chmod",
        "(path: StrPath, mode: int) -> None",
        "SmeltPyOs::chmod",
    ),
    asks("os.chdir", "(path: StrPath) -> None", "SmeltPyOs::chdir"),
    asks("os.listdir", "() -> list[str]", "SmeltPyOs::list_here"),
    asks(
        "os.listdir",
        "(path: StrPath) -> list[str]",
        "SmeltPyOs::listdir",
    ),
    asks(
        "os.mkdir",
        "(path: StrPath, mode: int = 511) -> None",
        "SmeltPyOs::mkdir",
    ),
    asks(
        "os.makedirs",
        "(name: StrPath, mode: int = 511, exist_ok: bool = False) -> None",
        "SmeltPyOs::makedirs",
    ),
    asks("os.remove", "(path: StrPath) -> None", "SmeltPyOs::remove"),
    asks("os.unlink", "(path: StrPath) -> None", "SmeltPyOs::remove"),
    asks("os.rmdir", "(path: StrPath) -> None", "SmeltPyOs::rmdir"),
    asks(
        "os.rename",
        "(src: StrPath, dst: StrPath) -> None",
        "SmeltPyOs::rename",
    ),
    asks(
        "os.replace",
        "(src: StrPath, dst: StrPath) -> None",
        "SmeltPyOs::rename",
    ),
    asks(
        "os.readlink",
        "(path: StrPath) -> str",
        "SmeltPyOs::readlink",
    ),
    asks(
        "os.symlink",
        "(src: StrPath, dst: StrPath) -> None",
        "SmeltPyOs::symlink",
    ),
    spells("os.fspath", "(path: StrPath) -> str", "SmeltPyOs::fspath"),
    asks(
        "os.path.getsize",
        "(filename: StrPath) -> int",
        "SmeltPyOs::getsize",
    ),
    asks(
        "os.path.abspath",
        "(path: StrPath) -> str",
        "SmeltPyOs::abspath",
    ),
    asks(
        "os.path.relpath",
        "(path: StrPath) -> str",
        "SmeltPyOs::relpath",
    ),
    asks(
        "os.path.relpath",
        "(path: StrPath, start: StrPath) -> str",
        "SmeltPyOs::relpath_from",
    ),
    tells(
        "os.path.exists",
        "(path: StrPath) -> bool",
        "SmeltPyOs::exists",
    ),
    tells(
        "os.path.lexists",
        "(path: StrPath) -> bool",
        "SmeltPyOs::lexists",
    ),
    tells(
        "os.path.isfile",
        "(path: StrPath) -> bool",
        "SmeltPyOs::isfile",
    ),
    tells("os.path.isdir", "(s: StrPath) -> bool", "SmeltPyOs::isdir"),
    tells(
        "os.path.islink",
        "(path: StrPath) -> bool",
        "SmeltPyOs::islink",
    ),
    spells("os.path.isabs", "(s: StrPath) -> bool", "SmeltPyOs::isabs"),
    spells(
        "os.path.join",
        "(a: StrPath, *p: StrPath) -> str",
        "SmeltPyOs::join",
    ),
    spells(
        "os.path.join",
        "(a: StrPath, *p: StarredPaths) -> str",
        "SmeltPyOs::join_list",
    ),
    spells(
        "os.path.basename",
        "(p: StrPath) -> str",
        "SmeltPyOs::basename",
    ),
    spells(
        "os.path.dirname",
        "(p: StrPath) -> str",
        "SmeltPyOs::dirname",
    ),
    spells(
        "os.path.split",
        "(p: StrPath) -> tuple[str, str]",
        "SmeltPyOs::split",
    ),
    spells(
        "os.path.splitext",
        "(p: StrPath) -> tuple[str, str]",
        "SmeltPyOs::splitext",
    ),
    tells(
        "os.path.expanduser",
        "(path: StrPath) -> str",
        "SmeltPyExpandUser::expand",
    ),
    asks(
        "os.path.realpath",
        "(filename: StrPath, *, strict: bool = False) -> str",
        "SmeltPyPath::realpath",
    ),
    spells(
        "os.path.normpath",
        "(path: StrPath) -> str",
        "SmeltPyOs::normpath",
    ),
];
