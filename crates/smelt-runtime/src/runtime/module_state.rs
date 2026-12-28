// The evaluation of modules asked for while the program runs: `import("./m")`,
// and a `require("./m")` that stands after code that runs.
//
// JavaScript evaluates a module once, its imports first, whoever asks for it and
// however often. Each module such a request can reach has a `SmeltModule` that
// says how far its evaluation is (ECMA-262, 16.2.1.6.1.3 `Evaluate`). The
// program's start-up asks for the same state, so a module that `main` evaluated
// is not evaluated again.
//
// The state is a `thread_local!`, as all module state is: each test file runs
// its own instances of the modules it imports.

// @smelt:item SmeltModule when module_state
/// What evaluating a module runs, after its imports.
#[allow(dead_code)]
enum SmeltModuleBody {
    /// Its top-level statements.
    Run(fn() -> Result<(), Box<dyn ::std::error::Error>>),
    /// The same, of a module that awaits at top level.
    Wait(fn() -> ::std::pin::Pin<Box<dyn ::std::future::Future<Output = Result<(), Box<dyn ::std::error::Error>>>>>),
}

/// How far the evaluation of a module is.
#[derive(Clone)]
#[allow(dead_code)]
enum SmeltModuleState {
    /// Nothing asked for it yet.
    New,
    /// Its imports or its statements run now: an import cycle that comes back to
    /// it goes on without it.
    Running,
    /// It, or a module it imports, awaits. Whoever imports it waits for it.
    Waiting(SmeltFuture<()>),
    /// It is evaluated.
    Done,
    /// Its evaluation threw this value, which every importer gets.
    Failed(SmeltUnknown),
}

/// A module that code can ask for.
#[allow(dead_code)]
struct SmeltModule {
    /// The modules it imports, in source order.
    imports: &'static [&'static ::std::thread::LocalKey<SmeltModule>],
    /// What it runs.
    body: SmeltModuleBody,
    /// How far it is.
    state: ::std::cell::RefCell<SmeltModuleState>,
}

#[allow(dead_code)]
impl SmeltModule {
    /// A module nothing asked for yet.
    const fn new(imports: &'static [&'static ::std::thread::LocalKey<Self>], body: SmeltModuleBody) -> Self {
        Self { imports, body, state: ::std::cell::RefCell::new(SmeltModuleState::New) }
    }

    /// Note how far `module` is.
    fn set(module: &'static ::std::thread::LocalKey<Self>, state: SmeltModuleState) {
        module.with(|this| { *this.state.borrow_mut() = state; });
    }

    /// `run`, a throw it makes across a callable that returns no error included.
    fn caught(run: fn() -> Result<(), Box<dyn ::std::error::Error>>) -> Result<(), Box<dyn ::std::error::Error>> {
        smelt_panic_catch_enter();
        let ran = ::std::panic::catch_unwind(run);
        smelt_panic_catch_leave();
        match ran {
            Ok(ran) => ran,
            Err(panic) if panic.downcast_ref::<SmeltPanic>().is_some() => Err(smelt_throw(smelt_panic_error_value(&*panic))),
            Err(panic) => ::std::panic::resume_unwind(panic),
        }
    }

    /// Evaluate `module` unless it is evaluated already: what is left to wait
    /// for, or the error its evaluation threw.
    fn evaluate(module: &'static ::std::thread::LocalKey<Self>) -> Result<Option<SmeltFuture<()>>, Box<dyn ::std::error::Error>> {
        match module.with(|this| this.state.borrow().clone()) {
            SmeltModuleState::New => {}
            SmeltModuleState::Running | SmeltModuleState::Done => return Ok(None),
            SmeltModuleState::Waiting(evaluation) => return Ok(Some(evaluation)),
            SmeltModuleState::Failed(error) => return Err(smelt_throw(error)),
        }
        Self::set(module, SmeltModuleState::Running);
        let started = Self::start(module);
        Self::set(module, match &started {
            Ok(None) => SmeltModuleState::Done,
            Ok(Some(evaluation)) => SmeltModuleState::Waiting(evaluation.clone()),
            Err(error) => SmeltModuleState::Failed(smelt_thrown_value(&**error)),
        });
        // The state keeps the error; a second copy would be another object.
        started.or_else(|_| Self::evaluate(module))
    }

    /// Evaluate the imports of `module`, then run it, at once if none of them
    /// has to be waited for.
    fn start(module: &'static ::std::thread::LocalKey<Self>) -> Result<Option<SmeltFuture<()>>, Box<dyn ::std::error::Error>> {
        let mut awaited = Vec::new();
        for import in module.with(|this| this.imports) {
            awaited.extend(Self::evaluate(import)?);
        }
        let run = match module.with(|this| match this.body { SmeltModuleBody::Run(run) => Ok(run), SmeltModuleBody::Wait(wait) => Err(wait) }) {
            Ok(run) if awaited.is_empty() => return Self::caught(run).map(|()| None),
            other => other,
        };
        let evaluation = SmeltFuture::from_future_primed(Box::pin(async move {
            let evaluated = async {
                for import in awaited { import.await?; }
                match run { Ok(run) => run(), Err(wait) => wait().await }
            }.await;
            Self::set(module, match &evaluated {
                Ok(()) => SmeltModuleState::Done,
                Err(error) => SmeltModuleState::Failed(smelt_thrown_value(&**error)),
            });
            evaluated
        }));
        Ok(Some(evaluation.smelt_observed()))
    }

    /// Evaluate `module` and wait for it.
    fn settle(module: &'static ::std::thread::LocalKey<Self>) -> ::std::pin::Pin<Box<dyn ::std::future::Future<Output = Result<(), Box<dyn ::std::error::Error>>>>> {
        Box::pin(async move { match Self::evaluate(module)? { Some(evaluation) => evaluation.await, None => Ok(()) } })
    }

    /// `import("./m")`: the promise of `namespace` once `module` is evaluated,
    /// after the code that runs now.
    fn import<T: Clone + 'static>(module: &'static ::std::thread::LocalKey<Self>, namespace: T) -> SmeltFuture<T> {
        SmeltFuture::from_combinator(Box::pin(async move { Self::settle(module).await?; Ok(namespace) }))
    }

    /// [`Self::import`] of a namespace with its members: `namespace` reads them
    /// once `module` is evaluated.
    fn import_object<T: Clone + 'static>(module: &'static ::std::thread::LocalKey<Self>, namespace: ::std::rc::Rc<dyn Fn() -> T>) -> SmeltFuture<T> {
        SmeltFuture::from_combinator(Box::pin(async move { Self::settle(module).await?; Ok(namespace()) }))
    }

    /// `require("./m")`: evaluate `module` here.
    fn require(module: &'static ::std::thread::LocalKey<Self>) {
        match Self::evaluate(module) {
            Ok(None) => {}
            Ok(Some(_)) => smelt_throw_builtin_error("Error", "require() cannot be used on an ESM graph with top-level await.".to_owned()),
            Err(error) => smelt_panic_throw(error),
        }
    }

    /// The program's entry, `module`, starts on its own statements, which await:
    /// a module that imports it waits until [`Self::finish`].
    fn wait_for_entry(module: &'static ::std::thread::LocalKey<Self>) {
        Self::set(module, SmeltModuleState::Waiting(SmeltFuture::with_resolvers().0));
    }

    /// The program's entry, `module`, has run its last statement.
    fn finish(module: &'static ::std::thread::LocalKey<Self>) {
        if let SmeltModuleState::Waiting(evaluation) = module.with(|this| this.state.borrow().clone()) {
            evaluation.smelt_settle(Ok(()));
        }
        Self::set(module, SmeltModuleState::Done);
    }
}
// @smelt:item-end
