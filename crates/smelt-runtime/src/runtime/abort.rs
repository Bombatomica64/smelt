// `AbortController` and `AbortSignal`.
//
// A value of either type is a typed handle on one shared record, so what
// `controller.abort()` does is seen through every binding of the signal. The
// functions on the record serve the handles and an untyped value alike.
// @smelt:item smelt_abort_signal_object when unknown
/// Resolve the AbortSignal record behind an abort controller or signal object.
fn smelt_abort_signal_object(object: &SmeltObject) -> Option<SmeltObject> { if object.contains_key("__smelt_abortsignal") { return Some(object.clone()); } match object.get("signal") { Some(SmeltUnknown::Object(signal)) if signal.contains_key("__smelt_abortsignal") => Some(signal), _ => None } }
//~ The spec's two default reasons. Both are `DOMException`s, so the
//~ record carries the DOMException marker as well as the error brand:
//~ `error.name` and `error.message` read off the error fields, and
//~ `reason instanceof DOMException` answers through the marker, which is
//~ how Node reports them.
/// The `AbortError` reason `abort()` uses when the caller names none.
fn smelt_abort_default_reason() -> SmeltUnknown { SmeltUnknown::Object(SmeltObject::new(Vec::from([("__smelt_error".to_owned(), SmeltUnknown::String("AbortError".into())), ("__smelt_domexception".to_owned(), SmeltUnknown::Bool(true)), ("message".to_owned(), SmeltUnknown::String("This operation was aborted".into())), ("stack".to_owned(), SmeltUnknown::Undefined), ("cause".to_owned(), SmeltUnknown::Undefined)]))) }
/// The `TimeoutError` reason `AbortSignal.timeout(ms)` aborts with.
fn smelt_abort_timeout_reason() -> SmeltUnknown { SmeltUnknown::Object(SmeltObject::new(Vec::from([("__smelt_error".to_owned(), SmeltUnknown::String("TimeoutError".into())), ("__smelt_domexception".to_owned(), SmeltUnknown::Bool(true)), ("message".to_owned(), SmeltUnknown::String("The operation was aborted due to timeout".into())), ("stack".to_owned(), SmeltUnknown::Undefined), ("cause".to_owned(), SmeltUnknown::Undefined)]))) }
//~ `abort(undefined)` is `abort()`: Node answers the default `AbortError`
//~ for both, so an absent argument and an explicit `undefined` are the
//~ same request. Every other value -- `null`, a string, a number, a plain
//~ object -- is carried VERBATIM (`abort(null)`'s reason is `null`), which is
//~ why the reason is an erased value and not an error type.
/// The reason an `abort`/`AbortSignal.abort` argument list asks for.
fn smelt_abort_reason_argument(args: &[SmeltUnknown]) -> SmeltUnknown { match args.first() { None | Some(SmeltUnknown::Undefined) => smelt_abort_default_reason(), Some(reason) => reason.clone() } }
//~ Only the slots a signal always has. An un-aborted signal's `reason`
//~ is `undefined`, which is what reading an absent key answers, and the
//~ follow list is created by `smelt_abort_signal_follow` when something
//~ actually follows -- so neither is stored up front, and a program that
//~ never asks about either pays nothing for them. See the matching note
//~ in `abort_controller_constructor_expression`.
/// Build a fresh AbortSignal record, optionally already aborted.
fn smelt_abort_signal_record(reason: Option<SmeltUnknown>) -> SmeltObject { let aborted = reason.is_some(); let mut fields = Vec::from([("__smelt_abortsignal".to_owned(), SmeltUnknown::Bool(true)), ("aborted".to_owned(), SmeltUnknown::Bool(aborted)), ("__smelt_abort_listeners".to_owned(), SmeltUnknown::Array(Vec::new().into()))]); if let Some(reason) = reason { fields.push(("reason".to_owned(), reason)); } SmeltObject::new(fields) }
//~ Firing is idempotent (a second `abort()` is a no-op in the spec, and
//~ the first reason stands), sets the reason BEFORE running listeners --
//~ Node's listeners already see `signal.reason` -- and clears the list so
//~ a listener registered after the abort never runs.
//~
//~ Then it propagates to the signals FOLLOWING this one. A dependent
//~ signal is what `new Request(url, { signal })` holds: a distinct object
//~ (`request.signal !== init.signal` in Node) that aborts with the same
//~ reason when its source does. Propagation is depth-first through the
//~ same function, so a chain of dependents settles in one call, and the
//~ idempotence check above is what stops a cycle.
/// Mark an AbortSignal aborted with a reason, fire its listeners, and propagate to its dependents.
fn smelt_abort_signal_fire(signal: &SmeltObject, reason: SmeltUnknown) {
    if matches!(signal.get("aborted"), Some(SmeltUnknown::Bool(true))) { return; }
    signal.insert("aborted".to_owned(), SmeltUnknown::Bool(true));
    signal.insert("reason".to_owned(), reason.clone());
    smelt_abort_signal_pin(signal, vec![SmeltUnknown::Bool(false)]);
    let event = SmeltObject::new(Vec::from([("type".to_owned(), SmeltUnknown::String("abort".into())), ("target".to_owned(), SmeltUnknown::Object(signal.clone()))]));
    smelt_abort_signal_notify(signal, &SmeltUnknown::Object(event));
    signal.insert("__smelt_abort_listeners".to_owned(), SmeltUnknown::Array(Vec::new().into()));
    for follower in smelt_abort_signal_list(signal, "__smelt_abort_follows") { if let SmeltUnknown::Function(follower) = follower { let _ = follower(vec![reason.clone()]); } }
}
/// The functions a signal keeps under `name`.
fn smelt_abort_signal_list(signal: &SmeltObject, name: &str) -> Vec<SmeltUnknown> { match signal.get(name) { Some(SmeltUnknown::Array(values)) => values.into_vec(), _ => Vec::new() } }
//~ `onabort` has its turn where it was first set, which a `null` among the listeners
//~ marks; one that untyped code set comes last. As in the DOM a listener added
//~ while they run is called too, and one removed is not.
/// Call `onabort` and every `abort` listener of a signal with `event`.
fn smelt_abort_signal_notify(signal: &SmeltObject, event: &SmeltUnknown) {
    if signal.contains_key("onabort") { smelt_abort_signal_listen(signal, "abort", SmeltUnknown::Null); }
    let mut at = 0;
    while let Some(SmeltUnknown::Array(listeners)) = signal.get("__smelt_abort_listeners") {
        let Some(listener) = listeners.get(at) else { break };
        let called = if matches!(listener, SmeltUnknown::Null) { signal.get("onabort") } else { Some(listener.clone()) };
        if let Some(SmeltUnknown::Function(called)) = called { let _ = called(vec![event.clone()]); }
        let left = smelt_abort_signal_list(signal, "__smelt_abort_listeners");
        if let Some(own) = left.iter().position(|known| known.js_strict_eq(&listener)) { at = own + 1; }
    }
}
//~ A listener is registered once however often it is added, as in the DOM.
/// `signal.addEventListener(kind, listener)`; only `abort` is ever fired.
fn smelt_abort_signal_listen(signal: &SmeltObject, kind: &str, listener: SmeltUnknown) {
    if kind != "abort" || !matches!(listener, SmeltUnknown::Function(_) | SmeltUnknown::Null) { return; }
    let mut listeners = smelt_abort_signal_list(signal, "__smelt_abort_listeners");
    if listeners.iter().any(|known| known.js_strict_eq(&listener)) { return; }
    listeners.push(listener);
    signal.insert("__smelt_abort_listeners".to_owned(), SmeltUnknown::Array(listeners.into()));
    smelt_abort_signal_pin(signal, Vec::new());
}
/// `signal.removeEventListener(kind, listener)`.
fn smelt_abort_signal_unlisten(signal: &SmeltObject, kind: &str, listener: &SmeltUnknown) {
    if kind != "abort" { return; }
    let mut listeners = smelt_abort_signal_list(signal, "__smelt_abort_listeners");
    listeners.retain(|known| !known.js_strict_eq(listener));
    signal.insert("__smelt_abort_listeners".to_owned(), SmeltUnknown::Array(listeners.into()));
}
//~ It throws the REASON ITSELF, not a wrapper: a string reason arrives at a
//~ `catch` as that string. `smelt_throw` is the channel a source `throw` uses, so
//~ the two cannot be told apart.
/// `signal.throwIfAborted()`.
fn smelt_abort_signal_check(signal: &SmeltObject) -> Result<(), Box<dyn std::error::Error>> { if matches!(signal.get("aborted"), Some(SmeltUnknown::Bool(true))) { return Err(smelt_throw(signal.get("reason").unwrap_or(SmeltUnknown::Undefined))); } Ok(()) }
/// The object of `new AbortController()`.
fn smelt_abort_controller_record() -> SmeltObject { SmeltObject::new(Vec::from([("__smelt_abortcontroller".to_owned(), SmeltUnknown::Bool(true)), ("signal".to_owned(), SmeltUnknown::Object(smelt_abort_signal_record(None)))])) }
/// Register `dependent` to abort whenever `source` does, settling it now when `source` already has.
fn smelt_abort_signal_follow(source: &SmeltObject, dependent: &SmeltObject) { if matches!(source.get("aborted"), Some(SmeltUnknown::Bool(true))) { let reason = source.get("reason").unwrap_or(SmeltUnknown::Undefined); smelt_abort_signal_fire(dependent, reason); return; } let mut follows = smelt_abort_signal_list(source, "__smelt_abort_follows"); follows.retain(smelt_abort_follower_is_live); follows.push(smelt_abort_follower(dependent)); source.insert("__smelt_abort_follows".to_owned(), SmeltUnknown::Array(follows.into())); }
//~ A source signal holds its dependents WEAKLY, as the spec's "dependent
//~ signals" set does: a long-lived source (one controller for a whole
//~ server, every request built with `{ signal }`) must not keep every
//~ request's signal alive. A follower is a callable over a weak handle:
//~ called with the reason it aborts the dependent (if still alive), called
//~ with no arguments it only answers whether the dependent is alive, which
//~ is how each new registration prunes the dead ones.
//~
//~ The spec's one exception: a dependent with `abort` listeners is kept
//~ alive while a source can still abort it (`AbortSignal.any([s])
//~ .addEventListener('abort', f)` with the result dropped must still call
//~ `f`). The dependent carries a hidden `__smelt_abort_pin` callable over
//~ the follower's state; `addEventListener('abort')` calls it, which makes
//~ the follower hold the dependent strongly until the dependent aborts
//~ (`smelt_abort_signal_fire` unpins). That strong slot is a cycle through
//~ the dependent's own store for exactly as long as JavaScript keeps the
//~ pair alive, except when every source dies without aborting: then the
//~ pinned pair is never freed (JavaScript would collect it).
/// A source signal's entry for `dependent`, holding it weakly (strongly while pinned).
fn smelt_abort_follower(dependent: &SmeltObject) -> SmeltUnknown {
    let state: ::std::rc::Rc<::std::cell::RefCell<(SmeltWeakObject, Option<SmeltObject>)>> = ::std::rc::Rc::new(::std::cell::RefCell::new((dependent.downgrade(), None)));
    let pin_state = ::std::rc::Rc::clone(&state);
    let pin = SmeltUnknown::Function(::std::rc::Rc::new(move |args: Vec<SmeltUnknown>| { let mut state = pin_state.borrow_mut(); state.1 = if matches!(args.first(), Some(SmeltUnknown::Bool(false))) { None } else { state.0.upgrade() }; Ok(SmeltUnknown::Undefined) }));
    dependent.insert("__smelt_abort_pin".to_owned(), pin);
    SmeltUnknown::Function(::std::rc::Rc::new(move |args: Vec<SmeltUnknown>| { let dependent = { let state = state.borrow(); state.1.clone().or_else(|| state.0.upgrade()) }; let Some(dependent) = dependent else { return Ok(SmeltUnknown::Bool(false)) }; if let Some(reason) = args.into_iter().next() { smelt_abort_signal_fire(&dependent, reason); } Ok(SmeltUnknown::Bool(true)) }))
}
/// Whether a follower entry's dependent signal is still alive.
fn smelt_abort_follower_is_live(follower: &SmeltUnknown) -> bool { match follower { SmeltUnknown::Function(probe) => matches!(probe(Vec::new()), Ok(SmeltUnknown::Bool(true))), _ => false } }
/// Call a signal's hidden pin (`smelt_abort_follower`) with `args`, if it is a dependent.
fn smelt_abort_signal_pin(signal: &SmeltObject, args: Vec<SmeltUnknown>) { if let Some(SmeltUnknown::Function(pin)) = signal.get("__smelt_abort_pin") { let _ = pin(args); } }
// @smelt:if request
//~ A request's signal lives IN the request (`SmeltRequest::signal`, a
//~ field emitted only with the `SmeltUnknown` carrier, which a signal
//~ needs), shared by its handle copies and freed with the last one. It
//~ used to sit beside the request in a table keyed by the request's id,
//~ which no request ever left.
//~
//~ Created on FIRST READ and remembered, which is what makes
//~ `request.signal === request.signal` true, and what lets a request
//~ built with no `init.signal` still answer a signal — every request has
//~ one in the spec, so the member is never null.
/// The request's signal, minting and remembering one on first read.
fn smelt_request_signal_record(request: &SmeltRequest) -> SmeltObject { request.signal.get_or_init(|| smelt_abort_signal_record(None)).clone() }
/// `request.signal`.
fn smelt_request_signal(request: &SmeltRequest) -> SmeltUnknown { SmeltUnknown::Object(smelt_request_signal_record(request)) }
//~ The spec's dependent signal: `new Request(url, { signal })` does not
//~ HOLD the given signal, it holds a new one that follows it. Node
//~ answers `false` for `request.signal === init.signal` and still aborts
//~ the request's signal when the source aborts, reason included -- and a
//~ source that is ALREADY aborted settles the dependent at construction,
//~ which `smelt_abort_signal_follow` does.
/// Make a request's signal follow the `init.signal` it was constructed with.
fn smelt_request_follow_signal(request: &SmeltRequest, source: SmeltUnknown) { let dependent = smelt_request_signal_record(request); if let SmeltUnknown::Object(source) = source { if let Some(source) = smelt_abort_signal_object(&source) { smelt_abort_signal_follow(&source, &dependent); } } }
// @smelt:end
/// Return an erased AbortController/AbortSignal method bound to its shared record.
fn smelt_abort_method(object: SmeltObject, method: &str) -> SmeltUnknown {
    let method = method.to_owned();
    SmeltUnknown::Function(::std::rc::Rc::new(move |args: Vec<SmeltUnknown>| {
        let Some(signal) = smelt_abort_signal_object(&object) else { return Ok(SmeltUnknown::Undefined) };
        let kind = match args.first() { Some(SmeltUnknown::String(kind)) => kind.to_string(), _ => String::new() };
        let listener = args.get(1).map_or(SmeltUnknown::Undefined, Clone::clone);
        match method.as_str() {
            "abort" => smelt_abort_signal_fire(&signal, smelt_abort_reason_argument(&args)),
            "addEventListener" => smelt_abort_signal_listen(&signal, &kind, listener),
            "removeEventListener" => smelt_abort_signal_unlisten(&signal, &kind, &listener),
            "throwIfAborted" => smelt_abort_signal_check(&signal)?,
            _ => { smelt_abort_signal_dispatch(&signal, args.first()); return Ok(SmeltUnknown::Bool(true)); }
        }
        Ok(SmeltUnknown::Undefined)
    }))
}
//~ The program's own event reaches the listeners; it does not abort the signal.
/// `signal.dispatchEvent(event)`.
fn smelt_abort_signal_dispatch(signal: &SmeltObject, event: Option<&SmeltUnknown>) { if let Some(event) = event { if matches!(smelt_get_unknown_field(event, "type"), SmeltUnknown::String(kind) if kind.eq_str("abort")) { smelt_abort_signal_notify(signal, event); } } }

// @smelt:item-end

// @smelt:item SmeltAbortSignal when abort
/// A value typed `AbortSignal`: a handle on its shared record.
#[derive(Clone)]
pub struct SmeltAbortSignal {
    //~ An object the program asserts to be a signal (`{ aborted: true } as unknown
    //~ as AbortSignal`) answers with its own properties.
    value: SmeltUnknown,
}

#[allow(dead_code)]
impl SmeltAbortSignal {
    fn of(record: SmeltObject) -> Self { Self { value: SmeltUnknown::Object(record) } }
    fn record(&self) -> Option<SmeltObject> { match &self.value { SmeltUnknown::Object(object) => smelt_abort_signal_object(object), _ => None } }
    fn call(&self, method: &str, args: Vec<SmeltUnknown>) -> SmeltUnknown { smelt_call_erased(self.property(method), args, method) }
    /// `AbortSignal.abort(reason)`.
    pub fn aborted_with(reason: SmeltUnknown) -> Self { Self::of(smelt_abort_signal_record(Some(smelt_abort_reason_argument(&[reason])))) }
    //~ It holds its sources as `new Request(url, { signal })` does: weakly the
    //~ other way, so a long-lived source keeps no dependent alive.
    /// `AbortSignal.any(signals)`: aborts when the first of them does.
    pub fn any(signals: impl IntoIterator<Item = Self>) -> Self { let own = smelt_abort_signal_record(None); for source in signals { if let Some(source) = source.record() { smelt_abort_signal_follow(&source, &own); } } Self::of(own) }
    // @smelt:if timers
    //~ A TIMER of the queue `setTimeout` uses, as WHATWG says, not a task that
    //~ sleeps: the clock advances to the earliest timer, so a longer `setTimeout`
    //~ would win the race it was meant to lose.
    /// `AbortSignal.timeout(ms)`.
    pub fn timeout(ms: f64) -> Self { let own = smelt_abort_signal_record(None); let fired = own.clone(); let _ = smelt_set_timeout(::std::rc::Rc::new(::std::cell::RefCell::new(move || { smelt_abort_signal_fire(&fired, smelt_abort_timeout_reason()); Ok(()) })), ms); Self::of(own) }
    // @smelt:end
    /// `signal.aborted`.
    pub fn aborted(&self) -> bool { bool::smelt_from_unknown(self.property("aborted")) }
    /// `signal.onabort = listener`.
    pub fn set_onabort(&self, listener: SmeltUnknown) { if let Some(own) = self.record() { smelt_abort_signal_listen(&own, "abort", SmeltUnknown::Null); } self.set_property("onabort", listener); }
    /// `signal.addEventListener(kind, listener)`.
    pub fn add_event_listener(&self, kind: &JsString, listener: SmeltUnknown) { match self.record() { Some(own) => smelt_abort_signal_listen(&own, &kind.to_string(), listener), None => { self.call("addEventListener", vec![SmeltUnknown::String(kind.clone()), listener]); } } }
    /// `signal.removeEventListener(kind, listener)`.
    pub fn remove_event_listener(&self, kind: &JsString, listener: SmeltUnknown) { match self.record() { Some(own) => smelt_abort_signal_unlisten(&own, &kind.to_string(), &listener), None => { self.call("removeEventListener", vec![SmeltUnknown::String(kind.clone()), listener]); } } }
    /// `signal.dispatchEvent(event)`.
    pub fn dispatch_event(&self, event: SmeltUnknown) -> bool { match self.record() { Some(own) => { smelt_abort_signal_dispatch(&own, Some(&event)); true } None => bool::smelt_from_unknown(self.call("dispatchEvent", vec![event])) } }
    /// `signal.throwIfAborted()`.
    pub fn throw_if_aborted(&self) -> Result<(), Box<dyn std::error::Error>> {
        if let Some(own) = self.record() { return smelt_abort_signal_check(&own); }
        match self.property("throwIfAborted") { SmeltUnknown::Function(own) => own(Vec::new()).map(drop), _ => smelt_throw_not_callable("throwIfAborted") }
    }
}

smelt_object_handle!(SmeltAbortSignal);

/// A value typed `AbortController`: a handle on the record that holds its signal.
#[derive(Clone)]
pub struct SmeltAbortController { value: SmeltUnknown }

#[allow(dead_code)]
impl SmeltAbortController {
    /// `new AbortController()`.
    pub fn new() -> Self { Self { value: SmeltUnknown::Object(smelt_abort_controller_record()) } }
    /// `controller.signal`.
    pub fn signal(&self) -> SmeltAbortSignal { SmeltAbortSignal { value: self.property("signal") } }
    /// `controller.abort(reason)`.
    pub fn abort(&self, reason: SmeltUnknown) { match &self.value { SmeltUnknown::Object(object) if object.contains_key("__smelt_abortcontroller") => { if let Some(signal) = smelt_abort_signal_object(object) { smelt_abort_signal_fire(&signal, smelt_abort_reason_argument(&[reason])); } } _ => { smelt_call_erased(self.property("abort"), vec![reason], "abort"); } } }
}

smelt_object_handle!(SmeltAbortController);
// @smelt:item-end

// @smelt:item impl_SmeltInspect_for_SmeltAbortSignal when abort
/// Both print as the object they are.
impl SmeltInspect for SmeltAbortSignal { fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, depth: usize) -> String { self.value.smelt_inspect(ctx, depth) } }
impl SmeltInspect for SmeltAbortController { fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, depth: usize) -> String { self.value.smelt_inspect(ctx, depth) } }
// @smelt:item-end
