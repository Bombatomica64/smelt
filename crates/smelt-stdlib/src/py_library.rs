//! The functions and classes of Python's standard library that Smelt maps to a
//! Rust function or type of its runtime, one row each.
//!
//! A row states the facts the compiler needs: the qualified name an expression
//! resolves to, the signature as Python writes it, the Rust function that does
//! the work, and what a call may do besides answering. The frontend binds a
//! call's arguments by the signature and types them by its annotations, so a
//! new function is a row here and a function in `smelt-runtime`, with no code
//! of its own in any pass.
//!
//! A name may have several rows. They are its overloads: the first whose
//! signature takes the call as it is written is the one called, so a common
//! shape (`path.read_text()`) can have a Rust function without the parameters
//! it leaves out. The last row takes everything the name takes.
//!
//! `scripts/check_py_library.py` compares every signature with `CPython`'s.

mod bytes;
mod calendar;
mod files;
mod pathlib;
mod threading;
mod urls;

use serde::{Deserialize, Serialize};

/// What a row's name is in Python.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_enums,
    reason = "the script that compares the rows with CPython knows every kind"
)]
pub enum PyLibraryKind {
    /// A function of a module: `os.getcwd`.
    Function,
    /// A class, called: `pathlib.Path`.
    Constructor,
    /// A method of a class's instances, or an operator's method.
    Method,
    /// An attribute the class computes: `Path.name`.
    Property,
    /// A method called on the class: `Path.cwd`.
    ClassMethod,
    /// A value read directly from a class, such as `datetime.timezone.utc`.
    ClassAttribute,
}

/// One function of Python's standard library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PyLibraryRow {
    /// The name with its module, as `pathlib.Path.read_text`.
    pub name: &'static str,
    /// What the name is.
    pub kind: PyLibraryKind,
    /// Parameters and answer as Python writes them: `(self, *other: StrPath) -> Path`.
    /// A class is called by its own name. Some annotations say more than a type:
    ///
    /// * `StrPath` takes a text or a path, and passes it as it is.
    /// * `Utf8` takes `None` or a name of UTF-8 written in the call, and passes
    ///   nothing: the function is the one for UTF-8.
    /// * `OpenTextMode` and `OpenBinaryMode` take a mode of `open` written in
    ///   the call.
    /// * `Unused` takes any value and passes nothing.
    pub signature: &'static str,
    /// The runtime's function, called with each parameter by reference.
    pub rust: &'static str,
    /// Whether a call can raise.
    raises: bool,
    /// Whether a call reads or changes anything but its arguments' values, or
    /// changes one of them.
    has_effect: bool,
    /// Whether a call runs a function the program gave it.
    calls_back: bool,
}

impl PyLibraryRow {
    /// A row that says nothing of what a call may do: it may do everything.
    const fn new(
        kind: PyLibraryKind,
        name: &'static str,
        signature: &'static str,
        rust: &'static str,
    ) -> Self {
        Self {
            name,
            kind,
            signature,
            rust,
            raises: true,
            has_effect: true,
            calls_back: true,
        }
    }

    /// The same row, of a function that never raises.
    const fn never_raises(self) -> Self {
        Self {
            raises: false,
            ..self
        }
    }

    /// The same row, of a function that calls none of the program's.
    const fn calls_nothing(self) -> Self {
        Self {
            calls_back: false,
            ..self
        }
    }

    /// The same row, of a function whose answer is all it does, and which
    /// answers the same for the same arguments.
    const fn only_answers(self) -> Self {
        Self {
            has_effect: false,
            calls_back: false,
            ..self
        }
    }

    /// How many operands come before those of a `*args`, when the runtime's
    /// function takes one.
    #[must_use]
    pub fn fixed_operands(&self) -> Option<usize> {
        let (before, packed) = self.signature.split_once('*')?;
        let is_passed = packed.starts_with(|letter: char| letter.is_ascii_lowercase())
            && ![": Unused", ": StarredPaths"]
                .iter()
                .any(|word| packed.contains(word));
        is_passed.then(|| before.matches(',').count())
    }

    /// The name inside its class or module: `read_text`.
    #[must_use]
    pub fn member(&self) -> &'static str {
        self.name.rsplit('.').next().unwrap_or(self.name)
    }
}

/// A class of Python's standard library whose instances are a runtime type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_structs,
    reason = "a row is its columns, and only the table here builds one"
)]
pub struct PyLibraryClassRow {
    /// The class.
    pub class: PyLibraryClass,
    /// The qualified name, as `pathlib.Path`.
    pub name: &'static str,
    /// The reserved symbol the class has in the IR.
    pub symbol: &'static str,
    /// The runtime's type.
    pub rust: &'static str,
    /// Whether the class has an order (`<`) of its own.
    pub is_ordered: bool,
    /// The other names `typing` and a type checker give the class, with their
    /// modules.
    pub aliases: &'static [&'static str],
}

/// The library classes, by which a pass or the runtime demand tells them apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[expect(
    clippy::exhaustive_enums,
    reason = "a pass names the classes it treats apart, and a new one is wired where it does not compile"
)]
pub enum PyLibraryClass {
    /// `pathlib.Path`.
    Path,
    /// `bytes`.
    Bytes,
    /// What `open` answers for a text file.
    TextFile,
    /// What `open` answers for a binary file.
    BinaryFile,
    /// A primitive Python lock.
    Lock,
    /// A Python thread notification flag.
    Event,
    /// A parsed Python URL.
    ParseResult,
    /// `os.stat_result`.
    Stat,
    /// `zoneinfo.ZoneInfo`.
    ZoneInfo,
    /// `datetime.date`.
    Date,
    /// `datetime.datetime`.
    DateTime,
    /// A timezone attached to a datetime.
    TzInfo,
    /// `datetime.timedelta`.
    TimeDelta,
}

/// The row of `pathlib.Path`.
const PATH: PyLibraryClassRow = PyLibraryClassRow {
    class: PyLibraryClass::Path,
    name: "pathlib.Path",
    symbol: "__SmeltPyPath",
    rust: "SmeltPyPath",
    is_ordered: true,
    aliases: &["pathlib.PosixPath"],
};

/// The row of `builtins.bytes`.
const BYTES: PyLibraryClassRow = PyLibraryClassRow {
    class: PyLibraryClass::Bytes,
    name: "builtins.bytes",
    symbol: "__SmeltPyBytes",
    rust: "SmeltPyBytes",
    is_ordered: true,
    aliases: &[],
};

/// The row of `io.TextIOWrapper`.
const TEXT_FILE: PyLibraryClassRow = PyLibraryClassRow {
    class: PyLibraryClass::TextFile,
    name: "io.TextIOWrapper",
    symbol: "__SmeltPyTextFile",
    rust: "SmeltPyTextFile",
    is_ordered: false,
    aliases: &["typing.TextIO"],
};

/// The row of `io.BufferedIOBase`.
const BINARY_FILE: PyLibraryClassRow = PyLibraryClassRow {
    class: PyLibraryClass::BinaryFile,
    name: "io.BufferedIOBase",
    symbol: "__SmeltPyBinaryFile",
    rust: "SmeltPyBinaryFile",
    is_ordered: false,
    aliases: &[
        "typing.BinaryIO",
        "io.BufferedReader",
        "io.BufferedWriter",
        "io.BufferedRandom",
    ],
};

/// The row of `os.stat_result`.
const STAT: PyLibraryClassRow = PyLibraryClassRow {
    class: PyLibraryClass::Stat,
    name: "os.stat_result",
    symbol: "__SmeltPyStat",
    rust: "SmeltPyStat",
    is_ordered: false,
    aliases: &[],
};

/// The row of `zoneinfo.ZoneInfo`.
const ZONE: PyLibraryClassRow = PyLibraryClassRow {
    class: PyLibraryClass::ZoneInfo,
    name: "zoneinfo.ZoneInfo",
    symbol: "__SmeltPyZoneInfo",
    rust: "SmeltPyZoneInfo",
    is_ordered: false,
    aliases: &[],
};

/// The row of `datetime.date`.
const DATE: PyLibraryClassRow = PyLibraryClassRow {
    class: PyLibraryClass::Date,
    name: "datetime.date",
    symbol: "__SmeltPyDate",
    rust: "SmeltPyDate",
    is_ordered: true,
    aliases: &[],
};

/// A URL broken into Python's six components.
const PARSE_RESULT: PyLibraryClassRow = PyLibraryClassRow {
    class: PyLibraryClass::ParseResult,
    name: "urllib.parse.ParseResult",
    symbol: "__SmeltPyParseResult",
    rust: "SmeltPyParseResult",
    is_ordered: false,
    aliases: &[],
};

/// A shared notification flag.
const EVENT: PyLibraryClassRow = PyLibraryClassRow {
    class: PyLibraryClass::Event,
    name: "threading.Event",
    symbol: "__SmeltPyEvent",
    rust: "SmeltPyEvent",
    is_ordered: false,
    aliases: &[],
};

/// Python exposed the concrete class as `_thread.LockType` before 3.13.
const LOCK: PyLibraryClassRow = PyLibraryClassRow {
    class: PyLibraryClass::Lock,
    name: "threading.Lock",
    symbol: "__SmeltPyLock",
    rust: "SmeltPyLock",
    is_ordered: false,
    aliases: &["_thread.LockType", "_thread.lock"],
};

/// The row of `datetime.datetime`.
const DATETIME: PyLibraryClassRow = PyLibraryClassRow {
    class: PyLibraryClass::DateTime,
    name: "datetime.datetime",
    symbol: "__SmeltPyDateTime",
    rust: "SmeltPyDateTime",
    is_ordered: false,
    aliases: &[],
};

/// Fixed offsets and named zones share the tzinfo interface.
const TZINFO: PyLibraryClassRow = PyLibraryClassRow {
    class: PyLibraryClass::TzInfo,
    name: "datetime.tzinfo",
    symbol: "__SmeltPyTzInfo",
    rust: "SmeltPyTzInfo",
    is_ordered: false,
    aliases: &["datetime.timezone"],
};

/// The row of `datetime.timedelta`.
const DELTA: PyLibraryClassRow = PyLibraryClassRow {
    class: PyLibraryClass::TimeDelta,
    name: "datetime.timedelta",
    symbol: "__SmeltPyTimeDelta",
    rust: "SmeltPyTimeDelta",
    is_ordered: true,
    aliases: &[],
};

/// Every library class.
pub const PY_LIBRARY_CLASSES: &[PyLibraryClassRow] = &[
    PATH,
    BYTES,
    TEXT_FILE,
    BINARY_FILE,
    LOCK,
    EVENT,
    PARSE_RESULT,
    STAT,
    ZONE,
    DATE,
    DATETIME,
    TZINFO,
    DELTA,
];

/// The names of the classes an exception class is one of, itself first.
type ExceptionChain = &'static [&'static str];

/// The exception classes of the library's modules.
const EXCEPTIONS: &[(&str, ExceptionChain)] = &[
    (
        "asyncio.CancelledError",
        &["CancelledError", "BaseException"],
    ),
    (
        "asyncio.TimeoutError",
        &["TimeoutError", "OSError", "Exception", "BaseException"],
    ),
    (
        "zoneinfo.ZoneInfoNotFoundError",
        &[
            "ZoneInfoNotFoundError",
            "KeyError",
            "LookupError",
            "Exception",
            "BaseException",
        ],
    ),
    (
        "io.UnsupportedOperation",
        &[
            "UnsupportedOperation",
            "OSError",
            "ValueError",
            "Exception",
            "BaseException",
        ],
    ),
];

/// The classes an instance of the library's exception class `name`
/// (`io.UnsupportedOperation`) is one of, that class first.
#[must_use]
pub fn py_library_exception_chain(name: &str) -> Option<&'static [&'static str]> {
    EXCEPTIONS
        .iter()
        .find(|(class, _)| *class == name)
        .map(|(_, chain)| *chain)
}

/// Every table of functions, one for each module.
const TABLES: &[&[PyLibraryRow]] = &[
    pathlib::ROWS,
    files::ROWS,
    bytes::ROWS,
    calendar::ROWS,
    threading::ROWS,
    urls::ROWS,
];

/// A function of the library, by its place in the tables.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PyLibraryFunction {
    /// The table.
    table: usize,
    /// The row in it.
    row: usize,
}

impl PyLibraryFunction {
    /// What the table says of the function.
    ///
    /// # Panics
    ///
    /// Never for a function [`py_library_functions`] gave.
    #[must_use]
    #[expect(
        clippy::indexing_slicing,
        reason = "only the tables' own positions are ever made"
    )]
    pub const fn row(self) -> &'static PyLibraryRow {
        &TABLES[self.table][self.row]
    }

    /// Whether a call can raise.
    #[must_use]
    pub const fn raises(self) -> bool {
        self.row().raises
    }

    /// Whether a call does anything but answer.
    #[must_use]
    pub const fn has_effect(self) -> bool {
        let row = self.row();
        row.has_effect || row.calls_back
    }

    /// Whether a call runs a function the program gave it.
    #[must_use]
    pub const fn calls_back(self) -> bool {
        self.row().calls_back
    }
}

/// Every function of the library.
pub fn all_py_library_functions() -> impl Iterator<Item = PyLibraryFunction> {
    TABLES
        .iter()
        .enumerate()
        .flat_map(|(table, rows)| (0..rows.len()).map(move |row| PyLibraryFunction { table, row }))
}

/// The overloads of the function `name`, in the order they are tried.
pub fn py_library_functions(name: &str) -> impl Iterator<Item = PyLibraryFunction> {
    all_py_library_functions().filter(move |function| function.row().name == name)
}

/// The class a qualified name denotes: `pathlib.Path`.
#[must_use]
pub fn py_library_class_named(name: &str) -> Option<&'static PyLibraryClassRow> {
    PY_LIBRARY_CLASSES
        .iter()
        .find(|class| class.name == name || class.aliases.contains(&name))
}

/// The class a type checker spells without its module: `Path`.
#[must_use]
pub fn py_library_class_spelled(name: &str) -> Option<&'static PyLibraryClassRow> {
    let is_last = |qualified: &&str| qualified.rsplit('.').next() == Some(name);
    PY_LIBRARY_CLASSES
        .iter()
        .find(|class| is_last(&class.name) || class.aliases.iter().any(is_last))
}

/// The class a reserved symbol of the IR stands for.
#[must_use]
pub fn py_library_class_of_symbol(symbol: &str) -> Option<&'static PyLibraryClassRow> {
    PY_LIBRARY_CLASSES
        .iter()
        .find(|class| class.symbol == symbol)
}

impl PyLibraryClass {
    /// What the table says of the class.
    #[must_use]
    pub const fn row(self) -> &'static PyLibraryClassRow {
        match self {
            Self::Path => &PATH,
            Self::Bytes => &BYTES,
            Self::TextFile => &TEXT_FILE,
            Self::BinaryFile => &BINARY_FILE,
            Self::Lock => &LOCK,
            Self::Event => &EVENT,
            Self::ParseResult => &PARSE_RESULT,
            Self::Stat => &STAT,
            Self::ZoneInfo => &ZONE,
            Self::Date => &DATE,
            Self::DateTime => &DATETIME,
            Self::TzInfo => &TZINFO,
            Self::TimeDelta => &DELTA,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The classes with rows of their own whose instances are no library type.
    const OTHER_OWNERS: &[&str] = &["builtins.str", "builtins.OSError"];

    #[test]
    fn a_class_finds_its_own_row() {
        for row in PY_LIBRARY_CLASSES {
            assert_eq!(row.class.row(), row);
        }
    }

    #[test]
    fn a_function_of_a_class_is_named_after_it() {
        for function in all_py_library_functions() {
            let row = function.row();
            let owner = row.name.rsplit_once('.').map(|(owner, _)| owner);
            let is_member = !matches!(
                row.kind,
                PyLibraryKind::Function | PyLibraryKind::Constructor
            );
            assert_eq!(
                owner.is_some_and(|name| {
                    py_library_class_named(name).is_some() || OTHER_OWNERS.contains(&name)
                }),
                is_member,
                "{}",
                row.name
            );
        }
    }
}
