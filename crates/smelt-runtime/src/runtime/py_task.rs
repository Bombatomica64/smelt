// Python's coroutines, tasks and event loop (`asyncio`).
//
// A Python coroutine is held as a `SmeltFuture`, like a JavaScript promise, but
// it runs by Python's rules, which differ in when things happen:
//
// - calling an `async def` runs nothing: the body starts where the coroutine is
//   awaited, inside the code that awaits it;
// - `asyncio.create_task` queues the coroutine, and awaiting a task that has
//   ended takes no turn of the loop;
// - one turn of the loop runs what was ready when it began, and the timers that
//   are due, whatever else is waiting;
// - a task can be cancelled, which raises a `CancelledError` where it waits.
//
// Both languages share the queue of jobs and the futures of `promise.rs`, so a
// Python function can await a TypeScript one.

// @smelt:item SmeltPyTask when py_task
//~ What a promise's body is held as.
type SmeltPyBody<T> = ::std::pin::Pin<Box<dyn ::std::future::Future<Output = Result<T, Box<dyn ::std::error::Error>>>>>;

/// A Python task: a coroutine the event loop runs.
struct SmeltPyTask {
    //~ The job that runs it.
    job: ::std::cell::Cell<u64>,
    //~ The future it waits for, from the turn it stops at to its next one.
    waiting: ::std::cell::RefCell<Option<::std::rc::Rc<dyn SmeltPyAwaited>>>,
    //~ Whether its next turn starts with a `CancelledError`.
    must_cancel: ::std::cell::Cell<bool>,
    //~ How many times it was cancelled, less those a timeout took back.
    cancelling: ::std::cell::Cell<usize>,
    //~ The `CancelledError` this turn starts with, until the code that waited
    //~ takes it.
    error: ::std::cell::RefCell<Option<Box<dyn ::std::error::Error>>>,
    //~ Whether this turn started with an exception.
    is_thrown: ::std::cell::Cell<bool>,
// @smelt:if py_exception_context
    //~ How many exceptions the code that runs the event loop is handling.
    outside: ::std::cell::Cell<usize>,
// @smelt:end
}

/// A future whose value nobody asks for: what a task waits for, and what
/// `asyncio.gather` gathers.
trait SmeltPyAwaited {
    //~ Whether it ended.
    fn py_is_done(&self) -> bool;
    //~ Whether it ended with an exception.
    fn py_failed(&self) -> Option<SmeltUnknown>;
    //~ `future.cancel()`: answers whether there was something to cancel.
    fn py_cancel(&self) -> bool;
    //~ Run `job` in the turn after the one it ends in.
    fn py_when_done(&self, job: SmeltJobFuture);
}
impl<T: Clone + 'static> SmeltPyAwaited for SmeltFuture<T> {
    fn py_is_done(&self) -> bool { self.smelt_is_settled() }
    fn py_failed(&self) -> Option<SmeltUnknown> { self.smelt_settled().and_then(Result::err) }
    fn py_cancel(&self) -> bool {
        if self.smelt_is_settled() { return false; }
        let Some(cancel) = self.cancel.borrow().clone() else {
            self.smelt_settle(Err(smelt_thrown_value(&*smelt_py_cancelled())));
            return true;
        };
        cancel()
    }
    fn py_when_done(&self, job: SmeltJobFuture) { self.smelt_when_settled_run(job); }
}

thread_local! {
    //~ The task whose turn it is.
    static SMELT_PY_CURRENT: ::std::cell::RefCell<Option<::std::rc::Rc<SmeltPyTask>>> = const { ::std::cell::RefCell::new(None) };
    //~ The tasks that have not ended, by their jobs, so in the order they were
    //~ made.
    static SMELT_PY_TASKS: ::std::cell::RefCell<::std::collections::BTreeMap<u64, ::std::rc::Rc<dyn SmeltPyAwaited>>> = const { ::std::cell::RefCell::new(::std::collections::BTreeMap::new()) };
    //~ What is to run later, by when it is due and the order it was scheduled in.
    static SMELT_PY_TIMERS: ::std::cell::RefCell<::std::collections::BTreeMap<SmeltPyTimer, Box<dyn FnOnce() + 'static>>> = const { ::std::cell::RefCell::new(::std::collections::BTreeMap::new()) };
    static SMELT_PY_NEXT_TIMER: ::std::cell::Cell<u64> = const { ::std::cell::Cell::new(0) };
}
type SmeltPyTimer = (::std::time::Duration, u64);

/// The turn of a task, or of a job that is none; the turn it interrupted goes on
/// when this one is dropped.
struct SmeltPyTurn(Option<::std::rc::Rc<SmeltPyTask>>);
impl SmeltPyTurn {
    fn of(task: Option<::std::rc::Rc<SmeltPyTask>>) -> Self { Self(SMELT_PY_CURRENT.replace(task)) }
}
impl Drop for SmeltPyTurn {
    fn drop(&mut self) { SMELT_PY_CURRENT.set(self.0.take()); }
}
fn smelt_py_current() -> Option<::std::rc::Rc<SmeltPyTask>> { SMELT_PY_CURRENT.with_borrow(Clone::clone) }

fn smelt_py_cancelled() -> Box<dyn ::std::error::Error> { SmeltPyException::new(&["CancelledError", "BaseException"], Vec::new()).into_error() }
fn smelt_py_is_cancelled(error: &(dyn ::std::error::Error + 'static)) -> bool { SmeltPyException::from_error(error).caught_by(&["CancelledError"], false) }

//~ `error`, which a future ended with, as the code that waited for it raises it.
fn smelt_py_raise(error: Box<dyn ::std::error::Error>) -> Box<dyn ::std::error::Error> {
    /*@if py_exception_context*/let raised = SmeltPyException::from_error(&*error).raised().into_error(); drop(error); let error = raised;/*@end*/
    error
}

//~ `error`, which resumes the code that waited for it. Unlike a `raise`, this
//~ tells of what that code is handling and not of what is handled around it.
fn smelt_py_thrown(error: Box<dyn ::std::error::Error>) -> Box<dyn ::std::error::Error> {
// @smelt:if py_exception_context
    let outside = smelt_py_current().map_or(0, |task| task.outside.get());
    if smelt_py_handled(|handled| handled.len()) <= outside {
        let exception = SmeltPyException::from_error(&*error);
        drop(error);
        exception.context.0.borrow_mut().get_or_insert_default();
        return exception.into_error();
    }
// @smelt:end
    smelt_py_raise(error)
}

impl SmeltPyTask {
    //~ `task.cancel()`: what it waits for is cancelled, which ends its wait with
    //~ a `CancelledError`; one that waits for nothing starts its next turn with
    //~ it.
    fn cancel(&self) -> bool {
        self.cancelling.set(self.cancelling.get().saturating_add(1));
        let waiting = self.waiting.borrow().clone();
        if waiting.is_some_and(|future| future.py_cancel()) { return true; }
        self.must_cancel.set(true);
        smelt_wake_job(self.job.get());
        true
    }

    //~ Start a turn.
    fn start_turn(&self) {
        let failure = self.waiting.take().and_then(|future| future.py_failed());
        let failed = failure.is_some();
// @smelt:if py_exception_context
        //~ The loop raises the `CancelledError` of a future that was cancelled.
        if let Some(error) = failure.map(smelt_throw).filter(|error| smelt_py_is_cancelled(&**error)) { drop(smelt_py_raise(error)); }
// @smelt:end
        let is_cancelled = self.must_cancel.replace(false);
        self.error.replace(is_cancelled.then(smelt_py_cancelled));
        self.is_thrown.set(failed || is_cancelled);
        /*@if py_exception_context*/self.outside.set(smelt_py_handled(|handled| handled.len()));/*@end*/
    }
}

//~ The body of a coroutine. An exception that took the panic route ends it like
//~ one that was raised.
//~
//~ A coroutine is suspended with the exceptions it is handling: they are put back
//~ above those of the code that awaits it when it goes on. A task whose wait
//~ ended with an exception is resumed from the inside out, as CPython throws into
//~ a chain of coroutines: a coroutine sees nothing of what those awaiting it are
//~ handling until its turn ends, and an exception that leaves one is raised again
//~ in the next.
fn smelt_py_body<T: 'static>(body: SmeltPyBody<T>) -> SmeltPyBody<T> {
// @smelt:if panic_route
    struct SmeltPyBodyCatch;
    impl Drop for SmeltPyBodyCatch { fn drop(&mut self) { smelt_panic_catch_leave(); } }
    let mut raising = body;
    let body: SmeltPyBody<T> = Box::pin(::std::future::poll_fn(move |cx| {
        smelt_panic_catch_enter();
        let polled = { let _armed = SmeltPyBodyCatch; ::std::panic::catch_unwind(::std::panic::AssertUnwindSafe(|| raising.as_mut().poll(cx))) };
        match polled {
            Ok(poll) => poll,
            Err(panic) if panic.is::<SmeltPanic>() => ::std::task::Poll::Ready(Err(SmeltPyException::from_panic(&*panic).into_error())),
            Err(panic) => ::std::panic::resume_unwind(panic),
        }
    }));
// @smelt:end
// @smelt:if py_exception_context
    let mut handling = body;
    let mut own: Option<Vec<SmeltPyException>> = None;
    let body: SmeltPyBody<T> = Box::pin(::std::future::poll_fn(move |cx| {
        let thrown = smelt_py_current().filter(|task| own.is_some() && task.is_thrown.get());
        let hidden = thrown.as_ref().map(|task| smelt_py_handled(|handled| handled.split_off(task.outside.get().min(handled.len()))));
        let outer = smelt_py_handled(|handled| { let outer = handled.len(); handled.extend(own.take().unwrap_or_default()); outer });
        let polled = handling.as_mut().poll(cx).map_err(|error| {
            let exception = SmeltPyException::from_error(&*error);
            drop(error);
            exception.noted().into_error()
        });
        own = Some(smelt_py_handled(|handled| { let own = handled.split_off(outer.min(handled.len())); handled.extend(hidden.unwrap_or_default()); own }));
        match polled {
            ::std::task::Poll::Ready(Err(error)) if thrown.is_some() => ::std::task::Poll::Ready(Err(smelt_py_thrown(error))),
            polled => polled,
        }
    }));
// @smelt:end
    body
}

/// The coroutine that calling an `async def` answers: `body` runs where the
/// coroutine is awaited.
fn smelt_py_coroutine<T: 'static>(body: SmeltPyBody<T>) -> SmeltFuture<T> { SmeltFuture::with_state(SmeltFutureState::Coroutine(smelt_py_body(body))) }

//~ Wait until `poll` answers, unless the task is cancelled there.
async fn smelt_py_wait<T>(mut poll: impl FnMut(&mut ::std::task::Context<'_>) -> ::std::task::Poll<T>) -> Result<T, Box<dyn ::std::error::Error>> {
    let task = smelt_py_current();
    let mut is_resumed = false;
    ::std::future::poll_fn(|cx| {
        let error = if ::std::mem::replace(&mut is_resumed, true) { task.as_ref().and_then(|task| task.error.take()) } else { None };
        error.map_or_else(|| poll(cx).map(Ok), |error| ::std::task::Poll::Ready(Err(smelt_py_thrown(error))))
    }).await
}

#[allow(dead_code)]
impl<T: Clone + 'static> SmeltFuture<T> {
    //~ The body of a coroutine nothing has awaited yet; it can be awaited once.
    fn smelt_py_take_body(&self) -> Option<SmeltPyBody<T>> {
        let mut state = self.state.borrow_mut();
        match ::std::mem::replace(&mut *state, SmeltFutureState::Awaited) {
            SmeltFutureState::Coroutine(body) => Some(body),
            other => { *state = other; None }
        }
    }

    //~ Python's `await`. A coroutine runs here, a part of the code that awaits
    //~ it. Any other future is waited for, unless it has ended.
    async fn smelt_py_await(self) -> Result<T, Box<dyn ::std::error::Error>> {
        if let Some(body) = self.smelt_py_take_body() { return body.await; }
        if matches!(&*self.state.borrow(), SmeltFutureState::Awaited) {
            let message = "cannot reuse already awaited coroutine".to_owned();
            return Err(smelt_py_raise(SmeltPyException::new(&["RuntimeError", "Exception", "BaseException"], vec![SmeltPyException::arg(&message)]).into_error()));
        }
        self.handled.set(true);
        self.smelt_drive_here().await?;
        let mut raise: fn(Box<dyn ::std::error::Error>) -> Box<dyn ::std::error::Error> = smelt_py_raise;
        if !self.smelt_is_settled() {
            if smelt_in_job() {
                raise = smelt_py_thrown;
                let mut is_parked = false;
                smelt_py_wait(|cx| {
                    if self.smelt_is_settled() { return ::std::task::Poll::Ready(()); }
                    if !::std::mem::replace(&mut is_parked, true) { self.waiters.borrow_mut().push(SmeltWaiter::Await(cx.waker().clone())); }
                    if let Some(task) = smelt_py_current() { task.waiting.replace(Some(::std::rc::Rc::new(self.smelt_detached()))); }
                    ::std::task::Poll::Pending
                }).await?;
            } else if !smelt_py_run_until(&|| self.smelt_is_settled()).await {
                return Err(smelt_unsettled_await());
            }
        }
        self.smelt_settled().map_or_else(|| Err(smelt_unsettled_await()), |settled| settled.map_err(|reason| raise(smelt_throw(reason))))
    }

    //~ Run the body of an adapter (an HTTP request) that has not started.
    async fn smelt_drive_here(&self) -> Result<(), Box<dyn ::std::error::Error>> {
        let body = {
            let mut state = self.state.borrow_mut();
            match ::std::mem::replace(&mut *state, SmeltFutureState::Running) {
                SmeltFutureState::Pending(body) => Some(body),
                other => { *state = other; None }
            }
        };
        if let Some(mut body) = body {
            let settled = smelt_py_wait(|cx| body.as_mut().poll(cx)).await?;
            self.smelt_settle_result(settled);
        }
        Ok(())
    }

    //~ `asyncio.create_task(self)`: queued behind what is ready.
    fn smelt_py_task(self) -> Self {
        let mut body = self.smelt_py_take_body().unwrap_or_else(|| Box::pin(self.smelt_py_await()));
        let promise = Self { notes_rejection: false, ..Self::with_state(SmeltFutureState::Running) };
        let task = ::std::rc::Rc::new(SmeltPyTask { job: ::std::cell::Cell::new(0), waiting: ::std::cell::RefCell::new(None), must_cancel: ::std::cell::Cell::new(false), cancelling: ::std::cell::Cell::new(0), error: ::std::cell::RefCell::new(None), is_thrown: ::std::cell::Cell::new(false), /*@if py_exception_context*/outside: ::std::cell::Cell::new(0), /*@end*/});
        let settle = promise.smelt_detached();
        let running = task.clone();
        let mut is_started = false;
        let job = smelt_job_insert(Box::pin(::std::future::poll_fn(move |cx| {
            let _turn = SmeltPyTurn::of(Some(running.clone()));
            running.start_turn();
            //~ One cancelled before its first turn never starts.
            let cancelled = if is_started { None } else { running.error.take() };
            let polled = cancelled.map_or_else(|| body.as_mut().poll(cx), |error| ::std::task::Poll::Ready(Err(error)));
            is_started = true;
            polled.map(|settled| {
                SMELT_PY_TASKS.with_borrow_mut(|tasks| tasks.remove(&running.job.get()));
                settle.smelt_settle_result(settled);
            })
        })), true);
        task.job.set(job);
        promise.cancel.replace(Some(::std::rc::Rc::new(move || task.cancel())));
        SMELT_PY_TASKS.with_borrow_mut(|tasks| tasks.insert(job, ::std::rc::Rc::new(promise.smelt_detached())));
        promise
    }

    //~ `asyncio.ensure_future(self)`: a coroutine as a task, any other future
    //~ as it is.
    fn smelt_py_ensure(self) -> Self {
        //~ A JavaScript promise: whoever asked reads what it ends with.
        self.handled.set(true);
        let is_running = matches!(&*self.state.borrow(), SmeltFutureState::Running | SmeltFutureState::Resolved(_) | SmeltFutureState::Rejected(_));
        if is_running { self } else { self.smelt_py_task() }
    }

    //~ The value a future that ended without an exception has.
    fn smelt_py_result(&self) -> Result<T, Box<dyn ::std::error::Error>> { self.smelt_settled().map_or_else(|| Err(smelt_unsettled_await()), |settled| settled.map_err(smelt_throw)) }
}

/// `asyncio.gather` of `children`: `collect` makes its answer once they all
/// ended, and the first exception of one is its own unless `keeps_errors`.
#[allow(dead_code)]
fn smelt_py_gather<T: Clone + 'static>(children: Vec<::std::rc::Rc<dyn SmeltPyAwaited>>, keeps_errors: bool, collect: impl Fn() -> Result<T, Box<dyn ::std::error::Error>> + 'static) -> SmeltFuture<T> {
    let outer = SmeltFuture { notes_rejection: false, ..SmeltFuture::with_state(SmeltFutureState::Running) };
    if children.is_empty() { outer.smelt_settle_result(collect()); return outer; }
    let is_cancelled = ::std::rc::Rc::new(::std::cell::Cell::new(false));
    let (cancelled, waited) = (is_cancelled.clone(), children.clone());
    outer.cancel.replace(Some(::std::rc::Rc::new(move || {
        let mut is_any = false;
        for child in &waited { is_any |= child.py_cancel(); }
        if is_any { cancelled.set(true); }
        is_any
    })));
    let left = ::std::cell::Cell::new(children.len());
    let settle = outer.smelt_detached();
    let ended = ::std::rc::Rc::new(move |child: &dyn SmeltPyAwaited| {
        left.set(left.get().saturating_sub(1));
        match child.py_failed().filter(|_| !keeps_errors) {
            Some(reason) => settle.smelt_settle(Err(reason)),
            None if left.get() > 0 => {}
            None if is_cancelled.get() => settle.smelt_settle_result(Err(smelt_py_cancelled())),
            None => settle.smelt_settle_result(collect()),
        }
    });
    let (done, pending): (Vec<_>, Vec<_>) = children.into_iter().partition(|child| child.py_is_done());
    for child in pending {
        let (ended, source) = (ended.clone(), child.clone());
        child.py_when_done(Box::pin(async move { ended(&*source); }));
    }
    for child in done { ended(&*child); }
    outer
}

//~ Run `callback` `delay` from now. Answers the timer, which can be cancelled.
fn smelt_py_call_later(delay: f64, callback: impl FnOnce() + 'static) -> SmeltPyTimer {
    let due = smelt_mono_now().saturating_add(::std::time::Duration::try_from_secs_f64(delay.max(0.0)).unwrap_or(::std::time::Duration::MAX));
    let timer = (due, SMELT_PY_NEXT_TIMER.get());
    SMELT_PY_NEXT_TIMER.set(timer.1.saturating_add(1));
    SMELT_PY_TIMERS.with_borrow_mut(|timers| timers.insert(timer, Box::new(callback)));
    timer
}
fn smelt_py_cancel_timer(timer: SmeltPyTimer) { let cancelled = SMELT_PY_TIMERS.with_borrow_mut(|timers| timers.remove(&timer)); drop(cancelled); }

/// `asyncio.sleep(delay, result)`, in seconds.
#[allow(dead_code)]
fn smelt_py_sleep<T: Clone + 'static>(delay: f64, result: T) -> SmeltFuture<T> {
    smelt_py_coroutine(Box::pin(async move {
        if delay <= 0.0 {
            //~ One turn of the loop.
            let mut is_over = false;
            smelt_py_wait(|cx| {
                if ::std::mem::replace(&mut is_over, true) { return ::std::task::Poll::Ready(()); }
                cx.waker().wake_by_ref();
                ::std::task::Poll::Pending
            }).await?;
            return Ok(result);
        }
        if delay.is_nan() { return Err(smelt_py_value_error("Invalid delay: NaN (not a number)")); }
        let (future, fire) = SmeltFuture::with_resolvers();
        let future = SmeltFuture { notes_rejection: false, ..future };
        let timer = smelt_py_call_later(delay, move || fire.smelt_settle(Ok(result)));
        let waited = future.smelt_py_await().await;
        smelt_py_cancel_timer(timer);
        waited
    }))
}

/// `asyncio.wait_for(future, timeout)`, in seconds.
#[allow(dead_code)]
fn smelt_py_wait_for<T: Clone + 'static>(future: SmeltFuture<T>, timeout: Option<f64>) -> SmeltFuture<T> {
    smelt_py_coroutine(Box::pin(async move {
        let Some(timeout) = timeout else { return future.smelt_py_await().await };
        if timeout <= 0.0 {
            let future = future.smelt_py_ensure();
            if !future.smelt_is_settled() {
                let (ended, end) = SmeltFuture::with_resolvers();
                future.smelt_when_settled_run(Box::pin(async move { end.smelt_settle(Ok(true)); }));
                future.py_cancel();
                ended.smelt_py_await().await?;
                return future.smelt_py_result().map_err(|error| if smelt_py_is_cancelled(&*error) { smelt_py_timed_out(error) } else { smelt_py_raise(error) });
            }
            return future.smelt_py_result().map_err(smelt_py_raise);
        }
        //~ Code a JavaScript promise or a test runs has no task to cancel.
        let Some(task) = smelt_py_current() else { return smelt_py_wait_for(future, Some(timeout)).smelt_py_task().smelt_py_await().await };
        let cancelled_before = task.cancelling.get();
        let is_over = ::std::rc::Rc::new(::std::cell::Cell::new(false));
        let (over, cancelled) = (is_over.clone(), task.clone());
        let timer = smelt_py_call_later(timeout, move || { cancelled.cancel(); over.set(true); });
        let answer = future.smelt_py_await().await;
        smelt_py_cancel_timer(timer);
        if !is_over.get() { return answer; }
        task.cancelling.set(task.cancelling.get().saturating_sub(1));
        if task.cancelling.get() > cancelled_before { return answer; }
        answer.map_err(|error| {
            if smelt_py_is_cancelled(&*error) { return smelt_py_timed_out(error); }
            /*@if py_exception_context*/smelt_py_note_timeout(&SmeltPyException::from_error(&*error));/*@end*/
            error
        })
    }))
}

//~ The `TimeoutError` raised where the `CancelledError` of a timeout arrived.
fn smelt_py_timed_out(cancelled: Box<dyn ::std::error::Error>) -> Box<dyn ::std::error::Error> {
    let raised = SmeltPyException::new(&["TimeoutError", "OSError", "Exception", "BaseException"], Vec::new());
    /*@if py_exception_context*/let raised = raised.raised_during(&SmeltPyException::from_error(&*cancelled));/*@end*/
    drop(cancelled);
    raised.into_error()
}

// @smelt:if py_exception_context
//~ `error`, raised while the `CancelledError` of a timeout was being handled,
//~ says that a `TimeoutError` was.
fn smelt_py_note_timeout(error: &SmeltPyException) {
    for raised in error.chain() {
        if let Some(cancelled) = raised.context().filter(|context| context.caught_by(&["CancelledError"], false)) {
            let timed_out = SmeltPyException::from_error(&*smelt_py_timed_out(cancelled.into_error()));
            raised.context.0.replace(Some(Some(Box::new(timed_out))));
            return;
        }
    }
}
// @smelt:end

//~ Run Python's event loop until `done()`. One turn runs the jobs that were ready
//~ when it began, then the timers that were due. A loop with nothing ready moves
//~ the clock to its next timer. Answers `false` when nothing can make `done()`
//~ hold any more.
async fn smelt_py_run_until(done: &dyn Fn() -> bool) -> bool {
    while !done() {
        let ready = SMELT_JOBS.with_borrow(|jobs| jobs.ready.len());
        if ready == 0 {
            /*@if output_errors*/smelt_check_output();/*@end*/
            smelt_check_rejections();
            //~ What JavaScript waits for: its timers and real I/O.
            let Some(due) = smelt_py_next_timer() else { return smelt_run_until(done).await };
            if smelt_peek_timer().is_some_and(|(first, ..)| u128::from(first) <= due.as_millis()) { smelt_fire_next_timers(); continue; }
            smelt_py_reach(due);
            tokio::task::yield_now().await;
        }
        let now = smelt_mono_now();
        let due: Vec<SmeltPyTimer> = SMELT_PY_TIMERS.with_borrow(|timers| timers.keys().take_while(|timer| timer.0 <= now).copied().collect());
        for _ in 0..ready {
            let Some(job) = SMELT_JOBS.with_borrow_mut(|jobs| jobs.ready.pop_front()) else { break };
            smelt_run_job(job);
        }
        smelt_py_fire(due);
    }
    true
}
fn smelt_py_next_timer() -> Option<::std::time::Duration> { SMELT_PY_TIMERS.with_borrow(|timers| timers.keys().next().map(|timer| timer.0)) }
//~ Move the clock to `due`. It is read a whole number of milliseconds from now, as
//~ the operating system wakes the loop, so timers due in the same one fire in one
//~ turn.
fn smelt_py_reach(due: ::std::time::Duration) {
    let now = smelt_mono_now();
    let waited = due.saturating_sub(now).as_nanos().div_ceil(1_000_000);
    smelt_virtual_advance_to(now.saturating_add(::std::time::Duration::from_millis(u64::try_from(waited).unwrap_or(u64::MAX))));
}
fn smelt_py_fire(due: Vec<SmeltPyTimer>) {
    for timer in due {
        let callback = SMELT_PY_TIMERS.with_borrow_mut(|timers| timers.remove(&timer));
        if let Some(callback) = callback { callback(); }
    }
}
//~ The next timers of an event loop that runs by JavaScript's rules, with nothing
//~ ready. Answers whether there was one.
fn smelt_py_fire_next_timers() -> bool {
    let Some(due) = smelt_py_next_timer() else { return false };
    if smelt_peek_timer().is_some_and(|(first, ..)| u128::from(first) <= due.as_millis()) { return false; }
    smelt_py_reach(due);
    let now = smelt_mono_now();
    smelt_py_fire(SMELT_PY_TIMERS.with_borrow(|timers| timers.keys().take_while(|timer| timer.0 <= now).copied().collect()));
    true
}

/// `asyncio.run(coroutine)`.
//~ The tasks still running when the coroutine ends are cancelled, and run until
//~ they end.
#[allow(dead_code)]
async fn smelt_py_run<T: Clone + 'static>(coroutine: SmeltFuture<T>) -> Result<T, Box<dyn ::std::error::Error>> {
    let main = coroutine.smelt_py_task();
    if !smelt_py_run_to_end(&main).await { return Err(smelt_unsettled_await()); }
    let left: Vec<_> = SMELT_PY_TASKS.with_borrow(|tasks| tasks.values().cloned().collect());
    for task in &left { task.py_cancel(); }
    if !left.is_empty() { smelt_py_run_to_end(&smelt_py_gather(left, true, || Ok(true))).await; }
    //~ What those started is never run.
    let dropped = SMELT_PY_TASKS.take();
    for job in dropped.keys() {
        let job = SMELT_JOBS.with_borrow_mut(|jobs| jobs.tasks.remove(job));
        drop(job);
    }
    drop(SMELT_PY_TIMERS.take());
    main.smelt_py_result().map_err(smelt_py_raise)
}
//~ Run the loop to the turn after the one `future` ends in.
async fn smelt_py_run_to_end<T: Clone + 'static>(future: &SmeltFuture<T>) -> bool {
    let is_over = ::std::rc::Rc::new(::std::cell::Cell::new(false));
    let over = is_over.clone();
    future.smelt_when_settled_run(Box::pin(async move { over.set(true); }));
    smelt_py_run_until(&|| is_over.get()).await
}
// @smelt:item-end
