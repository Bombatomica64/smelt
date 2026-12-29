//! Python primitive locks.
use super::PyLibraryKind::{Constructor, Method};
use super::PyLibraryRow;

/// A lock operation can observe or change shared state.
pub(super) const ROWS: &[PyLibraryRow] = &[
    PyLibraryRow::new(
        Constructor,
        "threading.Lock",
        "() -> Lock",
        "SmeltPyLock::default",
    )
    .calls_nothing()
    .never_raises(),
    PyLibraryRow::new(
        Method,
        "threading.Lock.acquire",
        "(self, /, blocking: bool = True, timeout: float = -1.0) -> bool",
        "SmeltPyLock::acquire",
    )
    .calls_nothing(),
    PyLibraryRow::new(
        Method,
        "threading.Lock.release",
        "(self, /) -> None",
        "SmeltPyLock::release",
    )
    .calls_nothing(),
    PyLibraryRow::new(
        Method,
        "threading.Lock.locked",
        "(self, /) -> bool",
        "SmeltPyLock::locked",
    )
    .calls_nothing()
    .never_raises(),
    PyLibraryRow::new(
        Method,
        "threading.Lock.__enter__",
        "(self, /) -> bool",
        "SmeltPyLock::enter",
    )
    .calls_nothing()
    .never_raises(),
    PyLibraryRow::new(
        Method,
        "threading.Lock.__exit__",
        "(self, /, *exc_info: Unused) -> None",
        "SmeltPyLock::release",
    )
    .calls_nothing(),
];
