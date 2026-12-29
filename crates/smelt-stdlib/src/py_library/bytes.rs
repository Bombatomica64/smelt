//! `bytes`, as far as a program that reads and writes binary files needs it.

use super::PyLibraryKind::Method;
use super::PyLibraryRow;

/// A function of the bytes alone, which cannot fail.
const fn text(name: &'static str, signature: &'static str, rust: &'static str) -> PyLibraryRow {
    PyLibraryRow::new(Method, name, signature, rust)
        .never_raises()
        .only_answers()
}

/// The methods of `bytes`.
pub(super) const ROWS: &[PyLibraryRow] = &[
    PyLibraryRow::new(
        Method,
        "builtins.str.encode",
        "(self, encoding: str = 'utf-8', errors: str = 'strict') -> bytes",
        "SmeltPyBytes::encoded",
    )
    .only_answers(),
    PyLibraryRow::new(
        Method,
        "builtins.bytes.decode",
        "(self, encoding: str = 'utf-8', errors: str = 'strict') -> str",
        "SmeltPyBytes::decode",
    )
    .only_answers(),
    PyLibraryRow::new(
        super::PyLibraryKind::ClassMethod,
        "builtins.bytes.fromhex",
        "(string: str, /) -> bytes",
        "SmeltPyBytes::from_hex",
    )
    .only_answers(),
    PyLibraryRow::new(
        Method,
        "builtins.bytes.hex",
        "(self, sep: str, bytes_per_sep: int = 1) -> str",
        "SmeltPyBytes::grouped_hex",
    )
    .only_answers(),
    text("builtins.bytes.hex", "(self) -> str", "SmeltPyBytes::hex"),
    text(
        "builtins.bytes.startswith",
        "(self, prefix: bytes, /) -> bool",
        "SmeltPyBytes::starts_with",
    ),
    text(
        "builtins.bytes.endswith",
        "(self, suffix: bytes, /) -> bool",
        "SmeltPyBytes::ends_with",
    ),
    text(
        "builtins.bytes.__len__",
        "(self) -> int",
        "SmeltPyBytes::len",
    ),
    text(
        "builtins.bytes.__add__",
        "(self, value: bytes, /) -> bytes",
        "SmeltPyBytes::plus",
    ),
    text(
        "builtins.bytes.__contains__",
        "(self, key: bytes, /) -> bool",
        "SmeltPyBytes::contains",
    ),
];
