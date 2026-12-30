//! Python clocks read external state on every call.
use super::{PyLibraryKind::Function, PyLibraryRow};

/// Wall time uses the Unix epoch. Both elapsed-time clocks share a monotonic origin.
pub(super) const ROWS: &[PyLibraryRow] = &[
    PyLibraryRow::new(Function, "time.time", "() -> float", "SmeltPyClock::wall")
        .calls_nothing()
        .never_raises(),
    PyLibraryRow::new(
        Function,
        "time.monotonic",
        "() -> float",
        "SmeltPyClock::monotonic",
    )
    .calls_nothing()
    .never_raises(),
    PyLibraryRow::new(
        Function,
        "time.perf_counter",
        "() -> float",
        "SmeltPyClock::monotonic",
    )
    .calls_nothing()
    .never_raises(),
];
