//! Async control-flow expression operations.

use serde::{Deserialize, Serialize};

use crate::FileId;

/// Runtime-backed async operation represented in HIR.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AsyncOp {
    /// Wait for all futures and produce all outputs.
    All,
    /// Resolve when the first future completes.
    Race,
    /// `Promise.any`: fulfil with the first future that fulfils; reject with
    /// an `AggregateError` of every reason when all of them reject.
    Any,
    /// Wait for all futures and keep settled outputs.
    AllSettled,
    /// Sleep for a duration in milliseconds.
    Sleep,
    /// Run the event loop until the program is allowed to exit.
    ///
    /// The last statement of an async module body (see
    /// `append_module_exit_drain`). It is not `Sleep(0)`, because draining the
    /// microtask queue and the due timers is only half of what Node does before
    /// exiting: it also stays alive while a REFERENCED HANDLE is open. A listening
    /// `http.Server` is such a handle, which is why `createServer(..).listen(3000)`
    /// serves in Node instead of returning immediately. A mid-program
    /// `await sleep(0)` must NOT wait on handles — it would never return while a
    /// server was up — so the two cannot be the same operation.
    ExitDrain,
    /// Produce an already-rejected promise (`Promise.reject(reason)`).
    ///
    /// Operands are `[duration, reason?]`, mirroring `Resolve`: the duration
    /// models the microtask deferral and the optional reason is the rejection
    /// value, which enters the ordinary `throw` channel unchanged.
    Reject,
    /// Produce an already-settled promise of a value (`Promise.resolve(v)`).
    ///
    /// Operands are `[duration, value?]`: the duration models JavaScript's
    /// microtask deferral (`Promise.resolve` never resolves synchronously) and
    /// the optional value is the resolution value. `Sleep` cannot stand in for
    /// this — it produces `Future<()>`, so the resolution value is lost and the
    /// `Future<()>` -> `Future<T>` coercion has to invent a `T`.
    Resolve,
    /// Schedule a callback to run after a duration in milliseconds.
    SetTimeout,
    /// Cancel a scheduled timeout callback.
    ClearTimeout,
    /// Schedule a callback to run repeatedly every N milliseconds.
    SetInterval,
    /// Cancel a scheduled repeating-interval callback.
    ClearInterval,
    /// Create a future by executing a JavaScript `Promise` executor.
    Promise,
    /// Run a Promise success continuation.
    Then,
    /// Run a Promise rejection continuation.
    Catch,
    /// `promise.finally(onFinally)`: run `onFinally` (no arguments) when the
    /// promise settles either way, then settle with the ORIGINAL outcome —
    /// unless `onFinally` throws or returns a rejected promise, whose rejection
    /// then wins (ECMA-262 `Promise.prototype.finally`).
    Finally,
    /// Schedule an ignored future for cooperative local execution.
    SpawnLocal,
    /// Create a task from a future.
    CreateTask,
    /// Wait for a future with a timeout.
    WaitFor,
    /// Perform an HTTP GET request and return the response body as text.
    HttpGetText,
    /// `fetch(url)`: an HTTP GET answering a whole `Response`.
    ///
    /// Distinct from [`Self::HttpGetText`], which answers just the body text.
    /// `fetch` in TypeScript resolves to a `Response` — the status, the header
    /// list and a body a caller reads separately — so collapsing it to the text
    /// threw away everything but one field. `HttpGetText` remains because
    /// Python's `requests.get(url).text` really is the fused operation, and
    /// because a `Response` whose only use is `.text()` can still be lowered to
    /// it later without changing this op's meaning.
    HttpFetch,
    /// `import("./m")`: the promise of the operand, which stands for the
    /// namespace of the module of this file, once the module is evaluated.
    ImportModule(FileId),
    /// `require("./m")` after code that runs: evaluate the module of this file
    /// here. No promise: it throws what the module throws.
    EvaluateModule(FileId),
}

impl AsyncOp {
    /// Whether this operation schedules work on the timer or promise task
    /// queues. `race` drives the same task queue.
    #[must_use]
    pub const fn arms_a_timer(self) -> bool {
        matches!(
            self,
            Self::Sleep
                | Self::ExitDrain
                | Self::Resolve
                | Self::Reject
                | Self::SetTimeout
                | Self::ClearTimeout
                | Self::SetInterval
                | Self::ClearInterval
                | Self::Promise
                | Self::Then
                | Self::Catch
                | Self::Finally
                | Self::Race
                | Self::SpawnLocal
        )
    }
}
