// The timer queue and the event loop's exit drain.

// @smelt:item SmeltTimer when timers
struct SmeltTimer {
    //~ The heap entry that is this timer's current schedule: an interval
    //~ re-armed for its next period gets a new one, and an entry whose sequence
    //~ number is not this one is stale and skipped.
    seq: u64,
    //~ When it is due, exactly. The heap orders by whole milliseconds, as Node
    //~ does; the clock reaches this instant before the callback runs.
    due: ::std::time::Duration,
    callback: ::std::rc::Rc<::std::cell::RefCell<dyn FnMut() -> Result<(), Box<dyn std::error::Error>>>>,
    //~ `Some(period)` marks a repeating `setInterval` timer that re-arms
    //~ itself `period` ms after each fire; `None` is a one-shot `setTimeout`.
    period_ms: Option<u64>,
}

//~ What wakes the event loop of one thread while it waits.
#[derive(Default)]
struct SmeltLoopWake {
    notify: tokio::sync::Notify,
    //~ The jobs that another thread woke since the loop last looked.
    from_afar: ::std::sync::Mutex<Vec<u64>>,
}
impl SmeltLoopWake {
    fn wake_from_afar(&self, job: u64) {
        self.from_afar.lock().unwrap_or_else(::std::sync::PoisonError::into_inner).push(job);
        self.notify.notify_one();
    }
    fn woken_from_afar(&self) -> Vec<u64> { ::std::mem::take(&mut *self.from_afar.lock().unwrap_or_else(::std::sync::PoisonError::into_inner)) }
}

thread_local! {
    static SMELT_NEXT_TIMER_ID: ::std::cell::Cell<u64> = const { ::std::cell::Cell::new(1) };
    //~ Scheduling order: timers due at the same instant fire in the order they
    //~ were scheduled, as in Node.
    static SMELT_NEXT_TIMER_SEQ: ::std::cell::Cell<u64> = const { ::std::cell::Cell::new(1) };
    //~ The live timers by id: `clearTimeout` removes one in O(1), and its heap
    //~ entry is skipped when it comes up.
    static SMELT_TIMERS: ::std::cell::RefCell<::std::collections::HashMap<u64, SmeltTimer>> = ::std::cell::RefCell::new(::std::collections::HashMap::new());
    //~ The schedule, earliest first: `(due, seq, id)`.
    static SMELT_TIMER_HEAP: ::std::cell::RefCell<::std::collections::BinaryHeap<::std::cmp::Reverse<(u64, u64, u64)>>> = const { ::std::cell::RefCell::new(::std::collections::BinaryHeap::new()) };
    //~ Wakes an event loop waiting on real I/O or an open handle when a job is
    //~ queued (`smelt_run_until`).
    static SMELT_LOOP_WAKE: ::std::sync::Arc<SmeltLoopWake> = ::std::sync::Arc::default();
    //~ Open handles that keep the program alive, in Node's sense.
    static SMELT_LIVE_HANDLES: ::std::cell::Cell<usize> = const { ::std::cell::Cell::new(0) };
}

//~ Start a test function from an empty event loop. The clock is left as it
//~ is: time a test file's earlier test fast-forwarded has passed for the
//~ later ones too, as real time has under vitest.
fn smelt_reset_timers() {
    SMELT_NEXT_TIMER_ID.with(|next| next.set(1));
    SMELT_NEXT_TIMER_SEQ.with(|next| next.set(1));
    let dropped = SMELT_TIMERS.with(|timers| ::std::mem::take(&mut *timers.borrow_mut()));
    drop(dropped);
    SMELT_TIMER_HEAP.with(|heap| heap.borrow_mut().clear());
    smelt_reset_jobs();
}

//~ Tell an event loop waiting on I/O that a job was queued.
fn smelt_loop_notify() { let _ = SMELT_LOOP_WAKE.try_with(|wake| wake.notify.notify_one()); }

//~ How many open handles keep the program alive.
fn smelt_live_handles() -> usize { SMELT_LIVE_HANDLES.with(::std::cell::Cell::get) }

/// Register a handle that must keep the program from exiting.
#[allow(dead_code)]
fn smelt_retain_handle() { SMELT_LIVE_HANDLES.with(|handles| handles.set(handles.get().saturating_add(1))); }
/// Release a handle registered by `smelt_retain_handle`.
#[allow(dead_code)]
fn smelt_release_handle() { SMELT_LIVE_HANDLES.with(|handles| handles.set(handles.get().saturating_sub(1))); }

//~ Schedule timer `id` to fire `delay_ms` after the instant `from`.
fn smelt_schedule_timer(id: u64, from: ::std::time::Duration, delay_ms: u64, callback: ::std::rc::Rc<::std::cell::RefCell<dyn FnMut() -> Result<(), Box<dyn std::error::Error>>>>, period_ms: Option<u64>) {
    let seq = SMELT_NEXT_TIMER_SEQ.with(|next| { let seq = next.get(); next.set(seq.saturating_add(1)); seq });
    let due = from.saturating_add(::std::time::Duration::from_millis(delay_ms));
    SMELT_TIMERS.with(|timers| timers.borrow_mut().insert(id, SmeltTimer { seq, due, callback, period_ms }));
    SMELT_TIMER_HEAP.with(|heap| heap.borrow_mut().push(::std::cmp::Reverse((u64::try_from(due.as_millis()).unwrap_or(u64::MAX), seq, id))));
}

fn smelt_next_timer_id() -> u64 { SMELT_NEXT_TIMER_ID.with(|next| { let id = next.get(); next.set(id.saturating_add(1)); id }) }

fn smelt_set_timeout(callback: ::std::rc::Rc<::std::cell::RefCell<dyn FnMut() -> Result<(), Box<dyn std::error::Error>>>>, delay_ms: f64) -> SmeltUnknown {
    let id = smelt_next_timer_id();
    let delay_ms = if delay_ms.is_finite() && delay_ms > 0.0 { delay_ms as u64 } else { 0 };
    smelt_schedule_timer(id, smelt_mono_now(), delay_ms, callback, None);
    SmeltUnknown::Number(id as f64)
}

fn smelt_set_interval(callback: ::std::rc::Rc<::std::cell::RefCell<dyn FnMut() -> Result<(), Box<dyn std::error::Error>>>>, period_ms: f64) -> SmeltUnknown {
    let id = smelt_next_timer_id();
    //~ Clamp non-positive periods to 1 ms so an interval still advances virtual
    //~ time and cannot fire again at the instant it fired.
    let period_ms = if period_ms.is_finite() && period_ms > 0.0 { period_ms as u64 } else { 1 };
    smelt_schedule_timer(id, smelt_mono_now(), period_ms, callback, Some(period_ms));
    SmeltUnknown::Number(id as f64)
}

//~ A bare `clearTimeout(id)` call reads the global binding, so a test double
//~ installed on the global object (`vi.spyOn(globalThis, 'clearTimeout')`)
//~ sees the program's calls and forwards them to the host function
//~ (`smelt_host_method`'s global-object members), which clears the timer
//~ through `smelt_clear_timer_id`. Only a crate that mocks consults the
//~ global object.
fn smelt_clear_timeout<T: IntoSmeltUnknown>(handle: T) {
    let handle = handle.into_smelt_unknown();/*@if vitest_mock & global_object*/ if smelt_call_global_double("clearTimeout", &handle) { return; }/*@end*/
    smelt_clear_timer_id(&handle);
}

//~ Cancels the timer `handle` names, if it is still pending.
fn smelt_clear_timer_id(handle: &SmeltUnknown) {
    let SmeltUnknown::Number(id) = handle else { return; };
    let cleared = SMELT_TIMERS.with(|timers| timers.borrow_mut().remove(&(*id as u64)));
    drop(cleared);
}

//~ `clearInterval` cancels by id exactly like `clearTimeout`; both share
//~ the single timer queue.
fn smelt_clear_interval<T: IntoSmeltUnknown>(handle: T) {
    let handle = handle.into_smelt_unknown();/*@if vitest_mock & global_object*/ if smelt_call_global_double("clearInterval", &handle) { return; }/*@end*/
    smelt_clear_timer_id(&handle);
}

//~ The earliest live schedule entry, dropping stale ones (cleared timers and
//~ an interval's superseded periods) from the top of the heap.
fn smelt_peek_timer() -> Option<(u64, u64, u64)> {
    loop {
        let top = SMELT_TIMER_HEAP.with(|heap| heap.borrow().peek().map(|entry| entry.0))?;
        let live = SMELT_TIMERS.with(|timers| timers.borrow().get(&top.2).is_some_and(|timer| timer.seq == top.1));
        if live { return Some(top); }
        SMELT_TIMER_HEAP.with(|heap| heap.borrow_mut().pop());
    }
}

//~ One timer phase of the event loop, run when the job queue is empty: move
//~ the virtual clock to the earliest due timer (or keep it, when that timer
//~ is already due) and fire, in due order, every timer due by then that was
//~ scheduled before the phase began, running the job queue after each
//~ callback as Node does. A timer a callback schedules waits for a later
//~ phase, even at the same instant. Answers whether any timer is pending.
fn smelt_fire_next_timers() -> bool {
    let Some((_, _, first)) = smelt_peek_timer() else { return false };
    if let Some(due) = SMELT_TIMERS.with(|timers| timers.borrow().get(&first).map(|timer| timer.due)) { smelt_virtual_advance_to(due); }
    let now = smelt_mono_now();
    let barrier = SMELT_NEXT_TIMER_SEQ.with(::std::cell::Cell::get);
    while let Some((due, seq, id)) = smelt_peek_timer() {
        if u128::from(due) > now.as_millis() || seq >= barrier { break; }
        SMELT_TIMER_HEAP.with(|heap| heap.borrow_mut().pop());
        let fired = SMELT_TIMERS.with(|timers| {
            let mut timers = timers.borrow_mut();
            let timer = timers.get(&id)?;
            let callback = timer.callback.clone();
            let (period, exact_due) = (timer.period_ms, timer.due);
            if period.is_none() { timers.remove(&id); }
            Some((callback, period, exact_due))
        });
        let Some((callback, period, exact_due)) = fired else { continue };
        //~ A timer due later in the millisecond the phase began in.
        smelt_virtual_advance_to(exact_due);
        //~ Re-armed before the callback runs, so a `clearInterval` from inside
        //~ it finds the timer; the next fire is a period after this instant (the due one,
        //~ when it fires in its millisecond: running callbacks must not shift
        //~ an interval against the other timers).
        if let Some(period_ms) = period { let from = if now.as_millis() > exact_due.as_millis() { now } else { exact_due }; smelt_schedule_timer(id, from, period_ms, callback.clone(), Some(period_ms)); }
        (&mut *callback.borrow_mut())().unwrap_or_else(|error| smelt_panic_throw(error));
        /*@if output_errors*/smelt_check_output();/*@end*/
        smelt_run_jobs();
        /*@if output_errors*/smelt_check_output();/*@end*/
        smelt_check_rejections();
    }
    true
}

//~ A timer as a future: settles `delay_ms` from now on the virtual clock, in
//~ its turn among the other timers. Awaited inside a job it parks the job
//~ until the timer phase fires it; this is Node's model, where a sleep IS a
//~ timer, so a sleep never moves the clock past a timer due before it.
async fn smelt_sleep_ms(delay_ms: f64) {
    let fired = ::std::rc::Rc::new(::std::cell::Cell::new(false));
    let waker: ::std::rc::Rc<::std::cell::RefCell<Option<::std::task::Waker>>> = ::std::rc::Rc::new(::std::cell::RefCell::new(None));
    let delay_ms = if delay_ms.is_finite() && delay_ms > 0.0 { delay_ms as u64 } else { 0 };
    let (on_fire, wake_on_fire) = (fired.clone(), waker.clone());
    let callback: ::std::rc::Rc<::std::cell::RefCell<dyn FnMut() -> Result<(), Box<dyn std::error::Error>>>> = ::std::rc::Rc::new(::std::cell::RefCell::new(move || { on_fire.set(true); if let Some(waker) = wake_on_fire.borrow_mut().take() { waker.wake(); } Ok(()) }));
    smelt_schedule_timer(smelt_next_timer_id(), smelt_mono_now(), delay_ms, callback, None);
    if !smelt_in_job() {
        //~ Outside every job, the sleeper runs the event loop to its deadline.
        let _ = smelt_run_until(&|| fired.get()).await;
        return;
    }
    ::std::future::poll_fn(|cx| {
        if fired.get() { return ::std::task::Poll::Ready(()); }
        *waker.borrow_mut() = Some(cx.waker().clone());
        ::std::task::Poll::Pending
    }).await;
}

//~ Run the event loop until the program is allowed to exit, as Node does:
//~ the job queue, then every pending timer in due order (a never-cleared
//~ interval keeps the program running), then, while a handle is open (a
//~ listening `http.Server`), the I/O it produces. A mid-program `await`
//~ never waits on handles alone; only this exit drain does (see
//~ [`smelt_hir::AsyncOp::ExitDrain`], which the module body's last
//~ statement lowers to).
#[allow(dead_code)]
async fn smelt_run_until_exit() {
    let _ = smelt_run_until(&|| false).await;
}

// @smelt:item-end
