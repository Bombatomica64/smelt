//! `open` and the files it answers.

use super::PyLibraryKind::{Function, Method, Property};
use super::PyLibraryRow;

/// A use of an open file. It fails once the file is closed.
const fn uses(name: &'static str, signature: &'static str, rust: &'static str) -> PyLibraryRow {
    PyLibraryRow::new(Method, name, signature, rust).calls_nothing()
}

/// What an open file tells of itself without a look at the disk. It may change
/// from one read to the next.
const fn tells(name: &'static str, signature: &'static str, rust: &'static str) -> PyLibraryRow {
    PyLibraryRow::new(Property, name, signature, rust)
        .never_raises()
        .calls_nothing()
}

/// `builtins.open`.
const fn open(signature: &'static str, rust: &'static str) -> PyLibraryRow {
    PyLibraryRow::new(Function, "builtins.open", signature, rust).calls_nothing()
}

/// What the exception of a failed call to the system says of it.
const fn failure(name: &'static str, signature: &'static str, rust: &'static str) -> PyLibraryRow {
    PyLibraryRow::new(Property, name, signature, rust)
        .never_raises()
        .only_answers()
}

/// `open`, the methods of files, and the exceptions their calls raise.
pub(super) const ROWS: &[PyLibraryRow] = &[
    failure(
        "builtins.SystemExit.code",
        "(self) -> object",
        "SmeltPyException::exit_code",
    ),
    failure(
        "builtins.OSError.errno",
        "(self) -> int | None",
        "SmeltPyException::os_errno",
    ),
    failure(
        "builtins.OSError.strerror",
        "(self) -> str | None",
        "SmeltPyException::os_strerror",
    ),
    failure(
        "builtins.OSError.filename",
        "(self) -> object",
        "SmeltPyException::os_filename",
    ),
    failure(
        "builtins.OSError.filename2",
        "(self) -> object",
        "SmeltPyException::os_filename2",
    ),
    open(
        "(file: StrPath, mode: OpenTextMode = 'r', *, encoding: Utf8Label = None) -> TextIOWrapper",
        "SmeltPyTextFile::open",
    ),
    open(
        "(file: StrPath, mode: OpenTextMode = 'r', buffering: int = -1, encoding: str | None = None, errors: str | None = None, newline: str | None = None) -> TextIOWrapper",
        "SmeltPyTextFile::open_with",
    ),
    open(
        "(file: StrPath, mode: OpenBinaryMode) -> BinaryIO",
        "SmeltPyBinaryFile::open",
    ),
    open(
        "(file: StrPath, mode: OpenBinaryMode, buffering: int = -1) -> BinaryIO",
        "SmeltPyBinaryFile::open_with",
    ),
    uses(
        "io.TextIOWrapper.read",
        "(self, size: int | None = -1, /) -> str",
        "SmeltPyTextFile::read",
    ),
    uses(
        "io.TextIOWrapper.readline",
        "(self, size: int = -1, /) -> str",
        "SmeltPyTextFile::readline",
    ),
    uses(
        "io.TextIOWrapper.readlines",
        "(self, hint: int | None = -1, /) -> list[str]",
        "SmeltPyTextFile::readlines",
    ),
    uses(
        "io.TextIOWrapper.write",
        "(self, text: str, /) -> int",
        "SmeltPyTextFile::write",
    ),
    uses(
        "io.TextIOWrapper.writelines",
        "(self, lines: list[str], /) -> None",
        "SmeltPyTextFile::writelines",
    ),
    uses(
        "io.TextIOWrapper.flush",
        "(self) -> None",
        "SmeltPyTextFile::flush",
    ),
    uses(
        "io.TextIOWrapper.close",
        "(self) -> None",
        "SmeltPyTextFile::close",
    ),
    uses(
        "io.TextIOWrapper.seek",
        "(self, cookie: int, whence: int = 0, /) -> int",
        "SmeltPyTextFile::seek",
    ),
    uses(
        "io.TextIOWrapper.tell",
        "(self) -> int",
        "SmeltPyTextFile::tell",
    ),
    uses(
        "io.TextIOWrapper.truncate",
        "(self, pos: int | None = None, /) -> int",
        "SmeltPyTextFile::truncate",
    ),
    uses(
        "io.TextIOWrapper.readable",
        "(self) -> bool",
        "SmeltPyTextFile::readable",
    ),
    uses(
        "io.TextIOWrapper.writable",
        "(self) -> bool",
        "SmeltPyTextFile::writable",
    ),
    uses(
        "io.TextIOWrapper.seekable",
        "(self) -> bool",
        "SmeltPyTextFile::seekable",
    ),
    uses(
        "io.TextIOWrapper.isatty",
        "(self) -> bool",
        "SmeltPyTextFile::isatty",
    ),
    uses(
        "io.TextIOWrapper.fileno",
        "(self) -> int",
        "SmeltPyTextFile::fileno",
    ),
    uses(
        "io.TextIOWrapper.__iter__",
        "(self) -> Iterator[str]",
        "SmeltPyTextFile::lines",
    ),
    uses(
        "io.TextIOWrapper.__next__",
        "(self) -> str",
        "SmeltPyTextFile::next_line",
    ),
    uses(
        "io.TextIOWrapper.__enter__",
        "(self) -> TextIOWrapper",
        "SmeltPyTextFile::enter",
    ),
    uses(
        "io.TextIOWrapper.__exit__",
        "(self, *args: Unused) -> None",
        "SmeltPyTextFile::exit",
    ),
    // It takes no error of the last write along: nobody is there to catch it.
    PyLibraryRow::new(
        Method,
        "io.TextIOWrapper.__del__",
        "(self) -> None",
        "SmeltPyTextFile::let_go",
    )
    .never_raises()
    .calls_nothing(),
    tells(
        "io.TextIOWrapper.closed",
        "(self) -> bool",
        "SmeltPyTextFile::closed",
    ),
    tells(
        "io.TextIOWrapper.name",
        "(self) -> str",
        "SmeltPyTextFile::name",
    ),
    tells(
        "io.TextIOWrapper.mode",
        "(self) -> str",
        "SmeltPyTextFile::mode",
    ),
    tells(
        "io.TextIOWrapper.encoding",
        "(self) -> str",
        "SmeltPyTextFile::encoding",
    ),
    uses(
        "io.BufferedIOBase.read",
        "(self, size: int | None = -1, /) -> bytes",
        "SmeltPyBinaryFile::read",
    ),
    uses(
        "io.BufferedIOBase.readline",
        "(self, size: int = -1, /) -> bytes",
        "SmeltPyBinaryFile::readline",
    ),
    uses(
        "io.BufferedIOBase.readlines",
        "(self, hint: int | None = -1, /) -> list[bytes]",
        "SmeltPyBinaryFile::readlines",
    ),
    uses(
        "io.BufferedIOBase.write",
        "(self, b: bytes, /) -> int",
        "SmeltPyBinaryFile::write",
    ),
    uses(
        "io.BufferedIOBase.writelines",
        "(self, lines: list[bytes], /) -> None",
        "SmeltPyBinaryFile::writelines",
    ),
    uses(
        "io.BufferedIOBase.flush",
        "(self) -> None",
        "SmeltPyBinaryFile::flush",
    ),
    uses(
        "io.BufferedIOBase.close",
        "(self) -> None",
        "SmeltPyBinaryFile::close",
    ),
    uses(
        "io.BufferedIOBase.seek",
        "(self, offset: int, whence: int = 0, /) -> int",
        "SmeltPyBinaryFile::seek",
    ),
    uses(
        "io.BufferedIOBase.tell",
        "(self) -> int",
        "SmeltPyBinaryFile::tell",
    ),
    uses(
        "io.BufferedIOBase.__iter__",
        "(self) -> Iterator[bytes]",
        "SmeltPyBinaryFile::lines",
    ),
    uses(
        "io.BufferedIOBase.__next__",
        "(self) -> bytes",
        "SmeltPyBinaryFile::next_line",
    ),
    uses(
        "io.BufferedIOBase.__enter__",
        "(self) -> BinaryIO",
        "SmeltPyBinaryFile::enter",
    ),
    uses(
        "io.BufferedIOBase.__exit__",
        "(self, *args: Unused) -> None",
        "SmeltPyBinaryFile::exit",
    ),
    // It takes no error of the last write along: nobody is there to catch it.
    PyLibraryRow::new(
        Method,
        "io.BufferedIOBase.__del__",
        "(self) -> None",
        "SmeltPyBinaryFile::let_go",
    )
    .never_raises()
    .calls_nothing(),
    tells(
        "io.BufferedIOBase.closed",
        "(self) -> bool",
        "SmeltPyBinaryFile::closed",
    ),
    tells(
        "io.BufferedIOBase.name",
        "(self) -> str",
        "SmeltPyBinaryFile::name",
    ),
    tells(
        "io.BufferedIOBase.mode",
        "(self) -> str",
        "SmeltPyBinaryFile::mode",
    ),
];
