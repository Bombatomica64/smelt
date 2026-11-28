// `AbortController` and `AbortSignal` records.

// `AbortController`/`AbortSignal` cancellation model. Both erase to
// marker-bearing `SmeltObject`s whose shared `Rc<RefCell<..>>` storage
// makes `controller.abort()` observable through any binding that read
// `controller.signal`. These helpers resolve the signal record behind a
// controller or signal, flip the shared `aborted` flag, and fire (then
// clear) registered `'abort'` listeners.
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
//~ same request. Every other value -- a string, a number, a plain object
//~ -- is carried VERBATIM, which is why the reason is an erased value and
//~ not an error type.
//~
//~ `Null` counts as absent here too, and that is a KNOWN approximation
//~ rather than the spec: Node gives `abort(null)` the reason `null`. HIR
//~ lowers `null` and `undefined` to the same `Type::None`, so the two
//~ spellings are indistinguishable by the time this helper sees them
//~ (the deferred `Type::Null` family -- see the round-9 note in
//~ `standards-round9-progress.md` (in git history) section 8, which records
//~ the same conflation costing the `Optional` string coercion). Given one
//~ answer for both, the default is the right one: `abort(undefined)` is a
//~ spelling real code uses and `abort(null)` is not.
/// The reason an `abort`/`AbortSignal.abort` argument list asks for.
fn smelt_abort_reason_argument(args: &[SmeltUnknown]) -> SmeltUnknown { match args.first() { None | Some(SmeltUnknown::Undefined | SmeltUnknown::Null) => smelt_abort_default_reason(), Some(reason) => reason.clone() } }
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
fn smelt_abort_signal_fire(signal: &SmeltObject, reason: SmeltUnknown) { if matches!(signal.get("aborted"), Some(SmeltUnknown::Bool(true))) { return; } signal.insert("aborted".to_owned(), SmeltUnknown::Bool(true)); signal.insert("reason".to_owned(), reason.clone()); smelt_abort_signal_pin(signal, vec![SmeltUnknown::Bool(false)]); let listeners = match signal.get("__smelt_abort_listeners") { Some(SmeltUnknown::Array(values)) => values.clone().into_vec(), _ => Vec::new() }; signal.insert("__smelt_abort_listeners".to_owned(), SmeltUnknown::Array(Vec::new().into())); for listener in listeners { if let SmeltUnknown::Function(callback) = listener { let event = SmeltObject::new(Vec::from([("type".to_owned(), SmeltUnknown::String("abort".into()))])); let _ = callback(vec![SmeltUnknown::Object(event)]); } } let follows = match signal.get("__smelt_abort_follows") { Some(SmeltUnknown::Array(values)) => values.clone().into_vec(), _ => Vec::new() }; for follower in follows { if let SmeltUnknown::Function(follower) = follower { let _ = follower(vec![reason.clone()]); } } }
/// Register `dependent` to abort whenever `source` does, settling it now when `source` already has.
fn smelt_abort_signal_follow(source: &SmeltObject, dependent: &SmeltObject) { if matches!(source.get("aborted"), Some(SmeltUnknown::Bool(true))) { let reason = source.get("reason").unwrap_or(SmeltUnknown::Undefined); smelt_abort_signal_fire(dependent, reason); return; } let mut follows: Vec<SmeltUnknown> = match source.get("__smelt_abort_follows") { Some(SmeltUnknown::Array(values)) => values.into_vec(), _ => Vec::new() }; follows.retain(smelt_abort_follower_is_live); follows.push(smelt_abort_follower(dependent)); source.insert("__smelt_abort_follows".to_owned(), SmeltUnknown::Array(follows.into())); }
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
//~ `throwIfAborted` throws the REASON ITSELF, not a wrapper: a string
//~ reason arrives at a `catch` as that string. `smelt_throw` is the same
//~ channel a source `throw` uses, so the two cannot be told apart.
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
fn smelt_abort_method(object: SmeltObject, method: &str) -> SmeltUnknown { let method = method.to_owned(); SmeltUnknown::Function(::std::rc::Rc::new(move |args: Vec<SmeltUnknown>| { let signal = smelt_abort_signal_object(&object); match method.as_str() { "abort" => { if let Some(signal) = signal { smelt_abort_signal_fire(&signal, smelt_abort_reason_argument(&args)); } Ok(SmeltUnknown::Undefined) } "dispatchEvent" => { if let Some(signal) = signal { smelt_abort_signal_fire(&signal, smelt_abort_default_reason()); } Ok(SmeltUnknown::Bool(true)) } "throwIfAborted" => { if let Some(signal) = signal { if matches!(signal.get("aborted"), Some(SmeltUnknown::Bool(true))) { return Err(smelt_throw(signal.get("reason").unwrap_or(SmeltUnknown::Undefined))); } } Ok(SmeltUnknown::Undefined) } "addEventListener" => { if let Some(signal) = signal { let event_type = match args.first() { Some(SmeltUnknown::String(value)) => value.to_string(), _ => String::new() }; if event_type == "abort" { if let Some(listener @ SmeltUnknown::Function(_)) = args.get(1).cloned() { let mut listeners = match signal.get("__smelt_abort_listeners") { Some(SmeltUnknown::Array(values)) => values.into_vec(), _ => Vec::new() }; listeners.push(listener); signal.insert("__smelt_abort_listeners".to_owned(), SmeltUnknown::Array(listeners.into())); smelt_abort_signal_pin(&signal, Vec::new()); } } } Ok(SmeltUnknown::Undefined) } "removeEventListener" => { if let Some(signal) = signal { if let Some(target @ SmeltUnknown::Function(_)) = args.get(1).cloned() { let listeners: Vec<SmeltUnknown> = match signal.get("__smelt_abort_listeners") { Some(SmeltUnknown::Array(values)) => values.into_vec(), _ => Vec::new() }.into_iter().filter(|listener| !listener.js_strict_eq(&target)).collect(); signal.insert("__smelt_abort_listeners".to_owned(), SmeltUnknown::Array(listeners.into())); } } Ok(SmeltUnknown::Undefined) } _ => Ok(SmeltUnknown::Undefined) } })) }

// @smelt:item-end
