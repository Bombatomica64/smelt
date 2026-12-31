// Generator and async generator state machines.

// Synchronous TypeScript generators are true resumable computations.
// The producer future itself has an anonymous type, so the public ABI
// stores only a typed resume closure; yielded and returned values remain
// concrete and never cross the dynamic `SmeltUnknown` boundary.
// @smelt:item SmeltGeneratorResult when iterator_result
#[derive(Clone, Debug)]
pub enum SmeltGeneratorResult<Y, R> { Yielded(Y), Complete(R) }
//~ `Throw` injects an exception at the suspended `yield`: the error channel's
//~ own `Box<dyn Error>`, which carries whatever the source language throws
//~ (JavaScript's thrown value, wrapped by `smelt_throw`; Python's
//~ `SmeltPyException`), so a `catch`/`except` around the `yield` sees it
//~ exactly as it sees a throw from a call.
//~ `Next` and `Return` say whether the resume carried a value: `gen.next()`
//~ and `for...of` send `Next(None)`, `gen.next(v)` sends `Next(Some(v))`. A
//~ generator body reads `None` as its resume type's default (as before); a
//~ hand-written iterator's `next(sent?)` sees `undefined`
//~ (`SmeltGenerator::from_protocol`), and `yield*` forwards it unchanged.
#[derive(Debug)]
pub enum SmeltGeneratorCommand<N, R> { Next(Option<N>), Return(Option<R>), Throw(Box<dyn ::std::error::Error>) }
//~ A hand-written iterator's protocol method called with no argument
//~ (`next()`, `return()`), and one called with the value sent.
type SmeltProtocolCall<Y, R> = ::std::rc::Rc<dyn Fn() -> Result<SmeltGeneratorResult<Y, R>, Box<dyn ::std::error::Error>>>;
type SmeltProtocolSend<A, Y, R> = ::std::rc::Rc<dyn Fn(A) -> Result<SmeltGeneratorResult<Y, R>, Box<dyn ::std::error::Error>>>;
// @smelt:if unknown
//~ What a generator's last completed step holds. The types cannot tell: a
//~ `finally` that returns 0 completes a step as `return(0)` does, and a body
//~ that returns nothing has no room for the value of a `return(v)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SmeltCompletion {
    //~ What the body returned.
    Own,
    //~ What the caller handed to `return(v)`.
    Returned,
    //~ Nothing: the generator had finished before.
    Finished,
}
// @smelt:end
pub struct SmeltGenerator<Y, R, N> {
    resume: ::std::rc::Rc<::std::cell::RefCell<Box<dyn FnMut(SmeltGeneratorCommand<N, R>) -> Result<SmeltGeneratorResult<Y, R>, Box<dyn ::std::error::Error>>>>>,
    completed: ::std::rc::Rc<::std::cell::RefCell<Option<R>>>,
    //~ Whether the body has been entered (a first `next`/`send` ran it).
    started: ::std::rc::Rc<::std::cell::Cell<bool>>,
    //~ Whether this is a generator body, finished for good once completed and
    //~ not yet entered before its first resume. A hand-written iterator's
    //~ carrier (`from_protocol`) is neither: its methods run on every call,
    //~ as JavaScript calls them.
    latches: bool,
    //~ The object a hand-written iterator carrier adapts (`return this`), so
    //~ `===` sees the adapter as that object (`it[Symbol.iterator]() === it`).
    source: Option<::std::rc::Rc<dyn ::std::any::Any>>,
    // @smelt:if py_exception_context
    //~ The exceptions its body is handling where it is suspended.
    handled: ::std::rc::Rc<::std::cell::RefCell<Vec<SmeltPyException>>>,
    // @smelt:end
    // @smelt:if unknown
    //~ How the last step completed, for an untyped caller; every handle on one
    //~ generator, an adapted one too, shares it. A body with a `finally` or a
    //~ `yield*` around a suspension records it itself.
    completion: ::std::rc::Rc<::std::cell::Cell<SmeltCompletion>>,
    // @smelt:end
}
impl<Y, R, N> Clone for SmeltGenerator<Y, R, N> { fn clone(&self) -> Self { Self { resume: self.resume.clone(), completed: self.completed.clone(), started: self.started.clone(), latches: self.latches, source: self.source.clone()/*@if py_exception_context*/, handled: self.handled.clone()/*@end*//*@if unknown*/, completion: self.completion.clone()/*@end*/ } } }
//~ A generator is an object: two are `===` exactly when they are the same
//~ one (`it[Symbol.iterator]() === it`), which is sharing one state machine,
//~ or adapting the same hand-written iterator object.
impl<Y, R, N> PartialEq for SmeltGenerator<Y, R, N> { fn eq(&self, other: &Self) -> bool { self.identity() == other.identity() } }
impl<Y, R, N> SmeltGenerator<Y, R, N> {
    //~ The JavaScript identity of the carrier: the address of the object a
    //~ hand-written iterator carrier adapts (the cell a reference class's
    //~ handle shares, so `===` against that object compares addresses), else
    //~ of its own state machine.
    #[allow(dead_code)]
    fn identity(&self) -> usize { self.source.as_ref().map_or_else(|| ::std::rc::Rc::as_ptr(&self.resume).cast::<()>() as usize, |source| ::std::rc::Rc::as_ptr(source).cast::<()>() as usize) }
}
impl<Y, R, N> ::std::fmt::Debug for SmeltGenerator<Y, R, N> { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { formatter.write_str("SmeltGenerator") } }
//~ The placeholder of a field of this type until its constructor stores one: a
//~ generator that is done, as a promise's is one that is resolved.
impl<Y, R: Clone + Default, N> Default for SmeltGenerator<Y, R, N> { fn default() -> Self { Self::new(|_| Ok(SmeltGeneratorResult::Complete(R::default()))) } }
impl<Y, R: Clone + Default, N> SmeltGenerator<Y, R, N> {
    //~ Hide the producer future type while retaining concrete yield/return types.
    fn new(resume: impl FnMut(SmeltGeneratorCommand<N, R>) -> Result<SmeltGeneratorResult<Y, R>, Box<dyn ::std::error::Error>> + 'static) -> Self { Self { resume: ::std::rc::Rc::new(::std::cell::RefCell::new(Box::new(resume))), completed: ::std::rc::Rc::new(::std::cell::RefCell::new(None)), started: ::std::rc::Rc::new(::std::cell::Cell::new(false)), latches: true, source: None/*@if py_exception_context*/, handled: ::std::rc::Rc::default()/*@end*//*@if unknown*/, completion: ::std::rc::Rc::new(::std::cell::Cell::new(SmeltCompletion::Own))/*@end*/ } }
    // @smelt:if unknown
    //~ How a generator delegating to this one with `yield*` completes when a
    //~ `return(v)` it forwarded completes this one.
    #[allow(dead_code)]
    fn answered(&self) -> SmeltCompletion { if self.completion.get() == SmeltCompletion::Own { SmeltCompletion::Own } else { SmeltCompletion::Returned } }
    //~ This generator, whose body records in `completion` how it completes.
    #[allow(dead_code)]
    fn completing(self, completion: ::std::rc::Rc<::std::cell::Cell<SmeltCompletion>>) -> Self { Self { completion, ..self } }
    // @smelt:end
    //~ Resume execution until the next suspension point or completion, or
    //~ until the body throws: the throw is returned, so a `try` around
    //~ `.next()` catches it, and the generator is done from then on (a later
    //~ `next()` answers `{ value: undefined, done: true }`).
    //~
    //~ A `Return` or `Throw` sent before the body was ever entered completes
    //~ the generator without running it (ECMAScript's `GeneratorResumeAbrupt`
    //~ in state suspended-start; CPython's `gen.throw`/`gen.close` on a
    //~ just-started generator): the return value is answered, the throw raised.
    fn try_resume(&self, command: SmeltGeneratorCommand<N, R>) -> Result<SmeltGeneratorResult<Y, R>, Box<dyn ::std::error::Error>> {
        if self.latches {
            if self.completed.borrow().is_some() { /*@if unknown*/self.completion.set(SmeltCompletion::Finished); /*@end*/return Ok(SmeltGeneratorResult::Complete(R::default())); }
            // @smelt:if unknown
            if matches!(command, SmeltGeneratorCommand::Return(_)) { self.completion.set(SmeltCompletion::Returned); }
            // @smelt:end
            if !self.started.replace(true) {
                match command {
                    SmeltGeneratorCommand::Next(_) => {}
                    SmeltGeneratorCommand::Return(value) => { let value = value.unwrap_or_default(); *self.completed.borrow_mut() = Some(value.clone()); return Ok(SmeltGeneratorResult::Complete(value)); }
                    SmeltGeneratorCommand::Throw(error) => { *self.completed.borrow_mut() = Some(R::default()); return Err(error); }
                }
            }
        }
// @smelt:if py_exception_context
        //~ The exceptions the body is handling are handled while it runs, above
        //~ those of whoever resumes it.
        let outer = smelt_py_handled(|handled| { let outer = handled.len(); handled.append(&mut self.handled.borrow_mut()); outer });
// @smelt:end
        let result = (self.resume.borrow_mut())(command);
// @smelt:if py_exception_context
        *self.handled.borrow_mut() = smelt_py_handled(|handled| handled.split_off(outer));
// @smelt:end
        match &result {
            Ok(SmeltGeneratorResult::Complete(value)) => *self.completed.borrow_mut() = Some(value.clone()),
            Err(_) => *self.completed.borrow_mut() = Some(R::default()),
            Ok(SmeltGeneratorResult::Yielded(_)) => {}
        }
        result
    }
    //~ [`Self::try_resume`] for a consumer with no `try` to deliver a throw to:
    //~ the throw unwinds as an uncaught one.
    fn resume(&self, command: SmeltGeneratorCommand<N, R>) -> SmeltGeneratorResult<Y, R> { self.try_resume(command).unwrap_or_else(|error| smelt_panic_throw(error)) }
    //~ Whether the body has been entered: a generator neither resumed yet nor
    //~ completed is just-started.
    #[allow(dead_code)]
    fn is_started(&self) -> bool { self.started.get() }
}
impl<Y: 'static, R: Clone + Default + 'static, N: 'static> SmeltGenerator<Y, R, N> {
    // @smelt:if unknown
    //~ A hand-written iterator object as the carrier: each command calls the
    //~ iterator's own protocol method, as JavaScript's consumers do.
    //~
    //~ * `Next(None)` calls `next()`, `Next(Some(v))` calls `next(v)`
    //~   (`next_with`; a `next` that declares no parameter ignores `v`).
    //~ * `Return(..)` calls `return()` / `return(v)` and answers its step,
    //~   which may even be a `Yielded` one; without `return` the carrier
    //~   completes with the value it was sent.
    //~ * `Throw(e)` calls `throw(e)` (with the thrown value the error box
    //~   carries); without `throw` it closes the iterator
    //~   (its `return()`) and throws the `TypeError` `yield*` throws then
    //~   (ECMA-262 `yield*`, step "throw is undefined").
    //~
    //~ The carrier does not latch: a `next()` after a `done` step calls the
    //~ iterator again. `source` is the adapted object (identity, see `PartialEq`).
    #[allow(dead_code, clippy::too_many_arguments)]
    fn from_protocol(source: Option<::std::rc::Rc<dyn ::std::any::Any>>, next: SmeltProtocolCall<Y, R>, next_with: Option<SmeltProtocolSend<N, Y, R>>, close: Option<SmeltProtocolCall<Y, R>>, close_with: Option<SmeltProtocolSend<R, Y, R>>, throw_with: Option<SmeltProtocolSend<Box<dyn ::std::error::Error>, Y, R>>) -> Self {
        //~ An iterator with no `return` ends with the value `return(v)` hands it.
        let completion = ::std::rc::Rc::new(::std::cell::Cell::new(SmeltCompletion::Own));
        let completes = completion.clone();
        let resume = move |command: SmeltGeneratorCommand<N, R>| match command {
            SmeltGeneratorCommand::Next(Some(sent)) => next_with.as_ref().map_or_else(|| next(), |next_with| next_with(sent)),
            SmeltGeneratorCommand::Next(None) => next(),
            SmeltGeneratorCommand::Return(Some(value)) => match (&close_with, &close) { (Some(close_with), _) => close_with(value), (None, Some(close)) => close(), (None, None) => { completes.set(SmeltCompletion::Returned); Ok(SmeltGeneratorResult::Complete(value)) } },
            SmeltGeneratorCommand::Return(None) => close.as_ref().map_or_else(|| { completes.set(SmeltCompletion::Returned); Ok(SmeltGeneratorResult::Complete(R::default())) }, |close| close()),
            SmeltGeneratorCommand::Throw(error) => if let Some(throw_with) = &throw_with { throw_with(error) } else {
                if let Some(close) = &close { close()?; }
                Err(smelt_no_throw_method())
            },
        };
        Self { resume: ::std::rc::Rc::new(::std::cell::RefCell::new(Box::new(resume))), completed: ::std::rc::Rc::new(::std::cell::RefCell::new(None)), started: ::std::rc::Rc::new(::std::cell::Cell::new(true)), latches: false, source, /*@if py_exception_context*/handled: ::std::rc::Rc::default(), /*@end*/completion }
    }
    //~ The typed view of an erased iterator (`map.keys()` read back from
    //~ `unknown`, a hand-written one held as `any`): each command calls the
    //~ protocol method the object has, and the step it answers is converted.
    //~ Nothing is read ahead, so an endless iterator works. An object with no
    //~ `next` throws the `TypeError` calling it throws.
    #[allow(dead_code)]
    fn from_erased(iterator: SmeltUnknown, sent: impl Fn(N) -> SmeltUnknown + 'static, returned_in: impl Fn(R) -> SmeltUnknown + 'static, yielded: impl Fn(SmeltUnknown) -> Y + 'static, returned: impl Fn(SmeltUnknown) -> R + 'static) -> Self {
        let resume = move |command: SmeltGeneratorCommand<N, R>| {
            let step = match command {
                SmeltGeneratorCommand::Next(value) => smelt_erased_protocol_call(&iterator, "next", value.map(&sent).into_iter().collect())?.ok_or_else(smelt_no_iterator_method)?,
                SmeltGeneratorCommand::Return(value) => { let given = value.map(&returned_in); match smelt_erased_protocol_call(&iterator, "return", given.clone().into_iter().collect())? { Some(step) => step, None => return Ok(SmeltGeneratorResult::Complete(given.map_or_else(R::default, &returned))) } }
                SmeltGeneratorCommand::Throw(error) => smelt_erased_throw(&iterator, &*error)?,
            };
            Ok(smelt_erased_step(&step, &yielded, &returned))
        };
        Self { latches: false, ..Self::new(resume) }
    }
    // @smelt:end
    //~ This generator seen at another generator type (a `Generator<number>`
    //~ handed to an `Iterator<number>` slot, whose resume type is `undefined`
    //~ rather than the erased one): the same state machine, each value sent in
    //~ converted to this generator's types (`sent`, `returned_in`) and each
    //~ step out to the view's (`yielded`, `returned_out`). A throw passes
    //~ through. The view does not latch (the generator it adapts does, so a
    //~ `return()` reaches a generator another holder already started), and it
    //~ is the same object to `===`.
    #[allow(dead_code)]
    fn adapt<Y2: 'static, R2: Clone + Default + 'static, N2: 'static>(&self, sent: impl Fn(N2) -> N + 'static, returned_in: impl Fn(R2) -> R + 'static, yielded: impl Fn(Y) -> Y2 + 'static, returned_out: impl Fn(R) -> R2 + 'static) -> SmeltGenerator<Y2, R2, N2> {
        let inner = self.clone();
        let resume = move |command: SmeltGeneratorCommand<N2, R2>| {
            let command = match command { SmeltGeneratorCommand::Next(value) => SmeltGeneratorCommand::Next(value.map(&sent)), SmeltGeneratorCommand::Return(value) => SmeltGeneratorCommand::Return(value.map(&returned_in)), SmeltGeneratorCommand::Throw(error) => SmeltGeneratorCommand::Throw(error) };
            inner.try_resume(command).map(|step| match step { SmeltGeneratorResult::Yielded(value) => SmeltGeneratorResult::Yielded(yielded(value)), SmeltGeneratorResult::Complete(value) => SmeltGeneratorResult::Complete(returned_out(value)) })
        };
        let identity: ::std::rc::Rc<dyn ::std::any::Any> = match &self.source { Some(source) => source.clone(), None => self.resume.clone() };
        SmeltGenerator { resume: ::std::rc::Rc::new(::std::cell::RefCell::new(Box::new(resume))), completed: ::std::rc::Rc::new(::std::cell::RefCell::new(None)), started: ::std::rc::Rc::new(::std::cell::Cell::new(true)), latches: false, source: Some(identity)/*@if py_exception_context*/, handled: ::std::rc::Rc::default()/*@end*//*@if unknown*/, completion: self.completion.clone()/*@end*/ }
    }
}
//~ A collection iterator (`map.keys()`, `set.values()`, `map.entries()`):
//~ single-pass over the collection's live store. `step` answers the first item
//~ at or after a position, with the position it is at, until there is none. The
//~ collection's positions outlive a deletion, so nothing is skipped. It is a
//~ generator, so it has
//~ `next()`, is consumed by `for...of`/spread/`Array.from`, and is its own
//~ iterator, as JavaScript's is. Once it has answered that nothing is left it
//~ stays finished, whatever is added later. It has no `return()`, so a loop left
//~ early or a destructuring does not close it: a later one goes on from there.
fn smelt_live_iterator<Y: 'static>(mut step: impl FnMut(usize) -> Option<(usize, Y)> + 'static) -> SmeltGenerator<Y, (), ()> {
    let mut next = Some(0_usize);
    // @smelt:if unknown
    let completion = ::std::rc::Rc::new(::std::cell::Cell::new(SmeltCompletion::Own));
    let completes = completion.clone();
    // @smelt:end
    let resume = move |command| match command {
        SmeltGeneratorCommand::Next(_) => { let found = next.and_then(&mut step); next = found.as_ref().map(|(position, _)| position.saturating_add(1)); Ok(found.map_or(SmeltGeneratorResult::Complete(()), |(_, value)| SmeltGeneratorResult::Yielded(value))) }
        SmeltGeneratorCommand::Return(_) => { /*@if unknown*/completes.set(SmeltCompletion::Returned); /*@end*/Ok(SmeltGeneratorResult::Complete(())) }
        SmeltGeneratorCommand::Throw(error) => Err(error),
    };
    SmeltGenerator { latches: false/*@if unknown*/, completion/*@end*/, ..SmeltGenerator::new(resume) }
}
impl<Y, R: Clone + Default, N: Default> SmeltGenerator<Y, R, N> {
    //~ Drain the generator's remaining yields in order (`Array.from(gen)` / `[...gen]`).
    #[allow(dead_code)]
    fn collect_yields(&self) -> Vec<Y> { let mut items = Vec::new(); while let SmeltGeneratorResult::Yielded(value) = self.resume(SmeltGeneratorCommand::Next(None)) { items.push(value); } items }
    //~ [`Self::collect_yields`] that returns a throw from the body instead of
    //~ unwinding, so a `try` around `[...gen]` catches it.
    //~ At most `count` yields, then close the generator (`IteratorClose`:
    //~ resume it with `Return`, which runs its pending `finally` blocks or a
    //~ hand-written iterator's `return()`), as array destructuring without a
    //~ rest element does (`const [a, b] = it`). One that completed first is
    //~ not closed. A throw from the body or the close is returned.
    #[allow(dead_code)]
    fn try_take_yields(&self, count: usize) -> Result<Vec<Y>, Box<dyn ::std::error::Error>> { let mut items = Vec::new(); while items.len() < count { match self.try_resume(SmeltGeneratorCommand::Next(None))? { SmeltGeneratorResult::Yielded(value) => items.push(value), SmeltGeneratorResult::Complete(_) => return Ok(items) } } self.try_resume(SmeltGeneratorCommand::Return(None))?; Ok(items) }
    //~ At most `count` yields of a built-in iterator, which has no `return()`
    //~ and so stays open.
    #[allow(dead_code)]
    fn take_yields(&self, count: usize) -> Vec<Y> { let mut items = Vec::new(); while items.len() < count && let SmeltGeneratorResult::Yielded(value) = self.resume(SmeltGeneratorCommand::Next(None)) { items.push(value); } items }
    #[allow(dead_code)]
    fn try_collect_yields(&self) -> Result<Vec<Y>, Box<dyn ::std::error::Error>> { let mut items = Vec::new(); while let SmeltGeneratorResult::Yielded(value) = self.try_resume(SmeltGeneratorCommand::Next(None))? { items.push(value); } Ok(items) }
}
// @smelt:if unknown
//~ The protocol method `name` of an erased iterator, called with `args`. `None`
//~ when it has none. A built-in iterator's sit under the hidden prefix.
/// Call an erased iterator's `next`, `return` or `throw`.
#[allow(dead_code)]
fn smelt_erased_protocol_call(iterator: &SmeltUnknown, name: &str, args: Vec<SmeltUnknown>) -> Result<Option<SmeltUnknown>, Box<dyn ::std::error::Error>> {
    let SmeltUnknown::Object(object) = iterator else { return Ok(None) };
    /*@if this_channel*/let _smelt_this_guard = smelt_push_this(iterator.clone());/*@end*/
    match object.get(name).or_else(|| object.get(&format!("__smelt_method:{name}"))) { Some(SmeltUnknown::Function(method)) => method(args).map(Some), _ => Ok(None) }
}
/// The error of iterating a value that is no iterator.
#[allow(dead_code)]
fn smelt_no_iterator_method() -> Box<dyn ::std::error::Error> { smelt_throw(SmeltUnknown::Object(SmeltObject::new(Vec::from([("__smelt_error".to_owned(), SmeltUnknown::String("TypeError".into())), ("message".to_owned(), SmeltUnknown::String("iterator.next is not a function".into())), ("stack".to_owned(), SmeltUnknown::Undefined), ("cause".to_owned(), SmeltUnknown::Undefined)])))) }
/// The error of `yield*` when a throw reaches an iterator with no `throw()`, which
/// is closed first.
#[allow(dead_code)]
fn smelt_no_throw_method() -> Box<dyn ::std::error::Error> { smelt_throw(SmeltUnknown::Object(SmeltObject::new(Vec::from([("__smelt_error".to_owned(), SmeltUnknown::String("TypeError".into())), ("message".to_owned(), SmeltUnknown::String("The iterator does not provide a 'throw' method.".into())), ("stack".to_owned(), SmeltUnknown::Undefined), ("cause".to_owned(), SmeltUnknown::Undefined)])))) }
/// The step the erased `iterator` answers a throw with, closed first when it has no
/// `throw()`.
#[allow(dead_code)]
fn smelt_erased_throw(iterator: &SmeltUnknown, error: &(dyn ::std::error::Error + 'static)) -> Result<SmeltUnknown, Box<dyn ::std::error::Error>> {
    if let Some(step) = smelt_erased_protocol_call(iterator, "throw", vec![smelt_thrown_value(error)])? { return Ok(step); }
    smelt_erased_protocol_call(iterator, "return", Vec::new())?;
    Err(smelt_no_throw_method())
}
/// The typed step an erased `{ value, done }` is.
#[allow(dead_code)]
fn smelt_erased_step<Y, R>(step: &SmeltUnknown, yielded: impl Fn(SmeltUnknown) -> Y, returned: impl Fn(SmeltUnknown) -> R) -> SmeltGeneratorResult<Y, R> {
    let field = |name: &str| match step { SmeltUnknown::Object(step) => step.get(name).unwrap_or(SmeltUnknown::Undefined), _ => SmeltUnknown::Undefined };
    if matches!(field("done"), SmeltUnknown::Bool(true)) { SmeltGeneratorResult::Complete(returned(field("value"))) } else { SmeltGeneratorResult::Yielded(yielded(field("value"))) }
}
//~ One run of an `async function*` body, to its next `yield` or its end.
type SmeltGeneratorStep<Y, R> = ::std::pin::Pin<Box<dyn ::std::future::Future<Output = Result<SmeltGeneratorResult<Y, R>, Box<dyn ::std::error::Error>>>>>;
//~ Where an `async function*` body is.
#[derive(Clone, Copy, PartialEq)]
enum SmeltBodyState { Unstarted, Started, Finished }
pub struct SmeltAsyncGenerator<Y, R, N> {
    resume: ::std::rc::Rc<dyn Fn(SmeltGeneratorCommand<N, R>) -> SmeltFuture<SmeltGeneratorResult<Y, R>>>,
    //~ What an iterator of another kind completed with; a body keeps its own
    //~ state.
    completed: Option<::std::rc::Rc<::std::cell::RefCell<Option<R>>>>,
}
impl<Y, R, N> Clone for SmeltAsyncGenerator<Y, R, N> { fn clone(&self) -> Self { Self { resume: self.resume.clone(), completed: self.completed.clone() } } }
impl<Y, R, N> ::std::fmt::Debug for SmeltAsyncGenerator<Y, R, N> { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { formatter.write_str("SmeltAsyncGenerator") } }
//~ The placeholder of a field until its constructor stores one, as above.
impl<Y: Clone + 'static, R: Clone + Default + 'static, N> Default for SmeltAsyncGenerator<Y, R, N> { fn default() -> Self { Self::new(|_| SmeltFuture::resolved(SmeltGeneratorResult::Complete(R::default()))) } }
impl<Y: Clone + 'static, R: Clone + 'static, N> SmeltAsyncGenerator<Y, R, N> {
    fn new(resume: impl Fn(SmeltGeneratorCommand<N, R>) -> SmeltFuture<SmeltGeneratorResult<Y, R>> + 'static) -> Self { Self { resume: ::std::rc::Rc::new(resume), completed: Some(::std::rc::Rc::new(::std::cell::RefCell::new(None))) } }
    fn resume(&self, command: SmeltGeneratorCommand<N, R>) -> SmeltFuture<SmeltGeneratorResult<Y, R>> { let Some(completed) = self.completed.clone() else { return (self.resume)(command) }; if let Some(value) = completed.borrow().clone() { return SmeltFuture::from_future(Box::pin(async move { Ok(SmeltGeneratorResult::Complete(value)) })); } let future = (self.resume)(command); SmeltFuture::from_future(Box::pin(async move { let result = future.await?; if let SmeltGeneratorResult::Complete(value) = &result { *completed.borrow_mut() = Some(value.clone()); } Ok(result) })) }
    //~ The generator of an `async function*` body, `step` running it to its next
    //~ `yield`. Each call of `next`, `return` or `throw` is a request. One made
    //~ while the body is idle starts it now, up to its first `await`; one made
    //~ while it runs waits for those before it. A body that has not started
    //~ does not run for a `return` or a `throw`, and a finished one answers
    //~ `{ value: undefined, done: true }`.
    fn started(step: impl Fn(SmeltGeneratorCommand<N, R>) -> SmeltGeneratorStep<Y, R> + 'static) -> Self where R: Default, N: 'static {
        let step = ::std::rc::Rc::new(step);
        let requests = ::std::rc::Rc::new(::std::cell::RefCell::new(::std::collections::VecDeque::new()));
        let state = ::std::rc::Rc::new(::std::cell::Cell::new(SmeltBodyState::Unstarted));
        let running = ::std::rc::Rc::new(::std::cell::Cell::new(false));
        let resume = move |command| {
            let (promise, settle) = SmeltFuture::with_resolvers();
            requests.borrow_mut().push_back((command, settle));
            if running.replace(true) { return promise; }
            let (step, requests, state, running) = (step.clone(), requests.clone(), state.clone(), running.clone());
            smelt_spawn_now(Box::pin(async move {
                loop {
                    let next = requests.borrow_mut().pop_front();
                    let Some((command, settle)) = next else { break };
                    if state.get() == SmeltBodyState::Unstarted { state.set(if matches!(command, SmeltGeneratorCommand::Next(_)) { SmeltBodyState::Started } else { SmeltBodyState::Finished }); }
                    //~ The value handed to `return(v)` is awaited.
                    if matches!(command, SmeltGeneratorCommand::Return(_)) { let _ = SmeltFuture::resolved(()).smelt_await().await; }
                    let settled = if state.get() == SmeltBodyState::Finished {
                        match command { SmeltGeneratorCommand::Next(_) => Ok(SmeltGeneratorResult::Complete(R::default())), SmeltGeneratorCommand::Return(value) => Ok(SmeltGeneratorResult::Complete(value.unwrap_or_default())), SmeltGeneratorCommand::Throw(error) => Err(error) }
                    } else {
                        smelt_promise_body(step(command)).await
                    };
                    if !matches!(settled, Ok(SmeltGeneratorResult::Yielded(_))) { state.set(SmeltBodyState::Finished); }
                    settle.smelt_settle_result(settled);
                }
                running.set(false);
            }));
            promise
        };
        Self { resume: ::std::rc::Rc::new(resume), completed: None }
    }
    //~ [`SmeltGenerator::from_erased`] of an asynchronous iterator: each step is
    //~ the promise its method answers.
    #[allow(dead_code)]
    fn from_erased(iterator: SmeltUnknown, sent: impl Fn(N) -> SmeltUnknown + 'static, returned_in: impl Fn(R) -> SmeltUnknown + 'static, yielded: impl Fn(SmeltUnknown) -> Y + 'static, returned: impl Fn(SmeltUnknown) -> R + 'static) -> Self where R: Default {
        let (yielded, returned) = (::std::rc::Rc::new(yielded), ::std::rc::Rc::new(returned));
        let absent = returned.clone();
        let call = move |command: SmeltGeneratorCommand<N, R>| match command {
            SmeltGeneratorCommand::Next(value) => smelt_erased_protocol_call(&iterator, "next", value.map(&sent).into_iter().collect())?.map(Ok).ok_or_else(smelt_no_iterator_method),
            SmeltGeneratorCommand::Return(value) => { let given = value.map(&returned_in); Ok(smelt_erased_protocol_call(&iterator, "return", given.clone().into_iter().collect())?.ok_or_else(|| given.map_or_else(R::default, &*absent))) }
            SmeltGeneratorCommand::Throw(error) => smelt_erased_throw(&iterator, &*error).map(Ok),
        };
        Self::new(move |command| { let (yielded, returned) = (yielded.clone(), returned.clone()); match call(command) { Ok(Ok(step)) => SmeltFuture::from_erased(step, move |settled| Ok(smelt_erased_step(&settled, &*yielded, &*returned))), Ok(Err(value)) => SmeltFuture::from_future(Box::pin(async move { Ok(SmeltGeneratorResult::Complete(value)) })), Err(error) => SmeltFuture::from_future(Box::pin(async move { Err(error) })) } })
    }
}
//~ Genuine dynamic boundary: a generator crossing into source `unknown`
//~ (e.g. a `function*` value stored in an erased callable slot, or a
//~ generator object handed to an `unknown`-typed parameter) is a live
//~ resumable state machine. No concrete type, generated union, or
//~ scoped generic can represent it on the erased side — the receiver
//~ only knows the JavaScript iterator protocol. The adapter therefore
//~ reproduces exactly that protocol: an object with a callable `next`
//~ that resumes the same shared state machine and returns erased
//~ `{ value, done }` steps, plus a `__smelt_generator` marker for tag
//~ checks. The emitter knows the generator's types, so it hands
//~ `into_erased` the conversions of the four values that cross: the one sent
//~ to `next(v)` and the one handed to `return(v)`, checked as any untyped
//~ value read at a type is, and the yielded and returned ones.
impl<Y: 'static, R: Clone + Default + 'static, N: 'static> SmeltGenerator<Y, R, N> {
    #[allow(dead_code)]
    fn into_erased(self, sent: impl Fn(SmeltUnknown) -> N + 'static, returned_in: impl Fn(SmeltUnknown) -> R + 'static, yielded: impl Fn(Y) -> SmeltUnknown + 'static, returned_out: impl Fn(R) -> SmeltUnknown + 'static) -> SmeltUnknown {
        let generator = self;
        let closes = generator.latches || generator.source.is_some();
        //~ Its marker and `next` are not own enumerable properties (they live on
        //~ the iterator prototype in JavaScript), so they sit under the hidden
        //~ `__smelt_method:` prefix: `JSON.stringify(map.keys())` is `{}` and
        //~ `Object.keys` of it is empty. `[Symbol.iterator]()` answers the
        //~ iterator itself, through a weak handle so the object is no cycle.
        let object = SmeltObject::new(Vec::from([("__smelt_method:__smelt_generator".to_owned(), SmeltUnknown::Bool(true))]));
        //~ The value last handed to `return(v)`: the step that completes with
        //~ it holds that very value, not its typed copy. A `finally` that
        //~ yields completes on a later `next()`, so it is kept until then.
        let given = ::std::rc::Rc::new(::std::cell::RefCell::new(SmeltUnknown::Undefined));
        let handed = given.clone();
        let step: ::std::rc::Rc<dyn Fn(SmeltGeneratorCommand<N, R>) -> Result<SmeltUnknown, Box<dyn std::error::Error>>> = ::std::rc::Rc::new(move |command| {
            //~ The call `iterator.next()` names the iterator, which is no receiver of
            //~ what the body calls.
            /*@if this_channel*/smelt_reset_this();/*@end*/
            let returning = matches!(command, SmeltGeneratorCommand::Return(_));
            let (value, done) = match generator.try_resume(command)? {
                SmeltGeneratorResult::Yielded(value) => (yielded(value), false),
                SmeltGeneratorResult::Complete(value) => (match generator.completion.get() {
                    SmeltCompletion::Own => returned_out(value),
                    SmeltCompletion::Finished if !returning => SmeltUnknown::Undefined,
                    SmeltCompletion::Returned | SmeltCompletion::Finished => handed.borrow().clone(),
                }, true),
            };
            Ok(SmeltUnknown::Object(SmeltObject::new(Vec::from([("value".to_owned(), value), ("done".to_owned(), SmeltUnknown::Bool(done))]))))
        });
        //~ A collection's iterator has neither `return` nor `throw`.
        if closes {
            let (close, raise) = (step.clone(), step.clone());
            object.insert("__smelt_method:return", SmeltUnknown::Function(::std::rc::Rc::new(move |args: Vec<SmeltUnknown>| { let value = args.into_iter().next().unwrap_or(SmeltUnknown::Undefined); *given.borrow_mut() = value.clone(); close(SmeltGeneratorCommand::Return((!matches!(value, SmeltUnknown::Undefined)).then(|| returned_in(value)))) })));
            object.insert("__smelt_method:throw", SmeltUnknown::Function(::std::rc::Rc::new(move |args: Vec<SmeltUnknown>| raise(SmeltGeneratorCommand::Throw(smelt_throw(args.into_iter().next().unwrap_or(SmeltUnknown::Undefined)))))));
        }
        object.insert("__smelt_method:next", SmeltUnknown::Function(::std::rc::Rc::new(move |args: Vec<SmeltUnknown>| step(SmeltGeneratorCommand::Next(args.into_iter().next().filter(|value| !matches!(value, SmeltUnknown::Undefined)).map(&sent))))));
        let itself = object.downgrade();
        object.insert("__smelt_symbol_iterator", SmeltUnknown::Function(::std::rc::Rc::new(move |_args: Vec<SmeltUnknown>| Ok(itself.upgrade().map_or(SmeltUnknown::Undefined, SmeltUnknown::Object)))));
        SmeltUnknown::Object(object)
    }
}
//~ The conversion where only the runtime names the types (a generator inside a
//~ value erased as a whole). A type it cannot make from the value sent is a
//~ `TypeError`, never a value the caller did not send.
/// The erased `value` sent into a generator, where the generator receives a `T`.
fn smelt_sent_value<T: 'static>(value: SmeltUnknown) -> T {
    let nothing: Box<dyn ::std::any::Any> = Box::new(());
    let held: Box<dyn ::std::any::Any> = match value.clone() { SmeltUnknown::Number(value) => Box::new(value), SmeltUnknown::String(value) => Box::new(value), SmeltUnknown::Bool(value) => Box::new(value), _ => Box::new(()) };
    let sent: Box<dyn ::std::any::Any> = Box::new(value);
    *sent.downcast::<T>().or_else(|_| held.downcast::<T>()).or_else(|_| nothing.downcast::<T>()).unwrap_or_else(|_| smelt_throw_builtin_error("TypeError", "a value sent to a generator is not of the type the generator receives".to_owned()))
}
smelt_key_of_no_identity!({ Y, R, N } SmeltGenerator<Y, R, N>);
impl<Y: IntoSmeltUnknown + 'static, R: IntoSmeltUnknown + Clone + Default + 'static, N: Default + 'static> IntoSmeltUnknown for SmeltGenerator<Y, R, N> {
    fn into_smelt_unknown(self) -> SmeltUnknown { self.into_erased(smelt_sent_value, smelt_sent_value, IntoSmeltUnknown::into_smelt_unknown, IntoSmeltUnknown::into_smelt_unknown) }
}
//~ Async flavor of the same boundary: `next`, `return` and `throw` return an
//~ erased promise that resolves to the `{ value, done }` step, mirroring the async
//~ iterator protocol an erased consumer would drive, and
//~ `[Symbol.asyncIterator]()` answers the iterator itself through a weak
//~ handle, as the synchronous one does.
impl<Y: Clone + 'static, R: Clone + 'static, N: 'static> SmeltAsyncGenerator<Y, R, N> {
    #[allow(dead_code)]
    fn into_erased(self, sent: impl Fn(SmeltUnknown) -> N + 'static, returned_in: impl Fn(SmeltUnknown) -> R + 'static, yielded: impl Fn(Y) -> SmeltUnknown + 'static, returned_out: impl Fn(R) -> SmeltUnknown + 'static) -> SmeltUnknown {
        let (yielded, returned_out) = (::std::rc::Rc::new(yielded), ::std::rc::Rc::new(returned_out));
        let generator = self;
        let step: ::std::rc::Rc<dyn Fn(SmeltGeneratorCommand<N, R>) -> SmeltUnknown> = ::std::rc::Rc::new(move |command| {
            /*@if this_channel*/smelt_reset_this();/*@end*/
            let (yielded, returned_out) = (yielded.clone(), returned_out.clone());
            let future = generator.resume(command);
            SmeltUnknown::Promise(SmeltPromise::from_future(Box::pin(async move {
                let (value, done) = match future.await? { SmeltGeneratorResult::Yielded(value) => (yielded(value), false), SmeltGeneratorResult::Complete(value) => (returned_out(value), true) };
                Ok(SmeltUnknown::Object(SmeltObject::new(Vec::from([("value".to_owned(), value), ("done".to_owned(), SmeltUnknown::Bool(done))]))))
            })))
        });
        let (close, raise) = (step.clone(), step.clone());
        let given = |args: Vec<SmeltUnknown>| args.into_iter().next().filter(|value| !matches!(value, SmeltUnknown::Undefined));
        let object = SmeltObject::new(Vec::from([
            ("__smelt_method:__smelt_generator".to_owned(), SmeltUnknown::Bool(true)),
            ("__smelt_method:next".to_owned(), SmeltUnknown::Function(::std::rc::Rc::new(move |args: Vec<SmeltUnknown>| Ok(step(SmeltGeneratorCommand::Next(given(args).map(&sent))))))),
            ("__smelt_method:return".to_owned(), SmeltUnknown::Function(::std::rc::Rc::new(move |args: Vec<SmeltUnknown>| Ok(close(SmeltGeneratorCommand::Return(given(args).map(&returned_in))))))),
            ("__smelt_method:throw".to_owned(), SmeltUnknown::Function(::std::rc::Rc::new(move |args: Vec<SmeltUnknown>| Ok(raise(SmeltGeneratorCommand::Throw(smelt_throw(args.into_iter().next().unwrap_or(SmeltUnknown::Undefined)))))))),
        ]));
        let itself = object.downgrade();
        object.insert("__smelt_symbol_async_iterator", SmeltUnknown::Function(::std::rc::Rc::new(move |_args: Vec<SmeltUnknown>| Ok(itself.upgrade().map_or(SmeltUnknown::Undefined, SmeltUnknown::Object)))));
        SmeltUnknown::Object(object)
    }
}
smelt_key_of_no_identity!({ Y, R, N } SmeltAsyncGenerator<Y, R, N>);
impl<Y: IntoSmeltUnknown + Clone + 'static, R: IntoSmeltUnknown + Clone + 'static, N: Default + 'static> IntoSmeltUnknown for SmeltAsyncGenerator<Y, R, N> {
    fn into_smelt_unknown(self) -> SmeltUnknown { self.into_erased(smelt_sent_value, smelt_sent_value, IntoSmeltUnknown::into_smelt_unknown, IntoSmeltUnknown::into_smelt_unknown) }
}

// @smelt:end
// @smelt:item-end
