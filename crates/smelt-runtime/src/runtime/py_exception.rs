// A raised Python exception.
//
// Python's `raise` hands any instance of a `BaseException` subclass to the
// nearest `except` clause naming one of its classes. The generated crate carries
// every such instance, builtin or user-defined, as one `SmeltPyException`: the
// names of its class and of every base up to `BaseException`, which is what
// `except` matches against, and either the `str`/`repr` of each constructor
// argument (a builtin exception) or the instance of the user exception class
// itself, a typed class that implements `SmeltPyExceptionObject` (see
// `docs/design/python-exceptions.md`). It crosses the error channel as a
// `Box<dyn Error>` and is recovered by downcasting.

// @smelt:item SmeltPyException when py_exception
/// A raised Python exception: its class chain and its constructor arguments,
/// or the instance of the user exception class that was raised.
//~ The default is a placeholder an unassigned binding starts as: no class and
//~ no arguments.
#[derive(Clone, Default)]
#[allow(dead_code)]
struct SmeltPyException {
    //~ The class's own name first, then each base up to `BaseException`. Empty
    //~ for an error the runtime raised without naming a Python class.
    classes: &'static [&'static str],
    //~ `str` and `repr` of each constructor argument, in order (a builtin
    //~ exception; a user instance keeps its own live `args`).
    args: ::std::rc::Rc<[SmeltPyExceptionArg]>,
    //~ The raised instance of a user exception class, shared with every name
    //~ bound to it.
    instance: Option<::std::rc::Rc<dyn SmeltPyExceptionObject>>,
// @smelt:if py_exception_context
    //~ Its `__context__`, which every name bound to it shares.
    context: SmeltPyExceptionContext,
// @smelt:end
// @smelt:if py_os_error
    //~ What an `OSError` tells besides its arguments.
    system: Option<::std::rc::Rc<SmeltPySystemError>>,
// @smelt:end
}

// @smelt:if panic_route
//~ A panic payload is `Send` and an exception is not, so it waits here for the
//~ `except` that catches the panic, like `SMELT_PANIC_VALUE`.
thread_local! {
    /// The Python exception the last panic-routed error was, if it was one.
    static SMELT_PANIC_EXCEPTION: ::std::cell::RefCell<Option<SmeltPyException>> = const { ::std::cell::RefCell::new(None) };
}
fn smelt_park_exception(error: &(dyn ::std::error::Error + 'static)) { SMELT_PANIC_EXCEPTION.with(|parked| parked.replace(error.downcast_ref::<SmeltPyException>().cloned())); }
// @smelt:end

/// An instance of a user exception class: a generated class handle whose
/// class derives from a builtin exception class.
//~ The generated crate implements it for every exception class from the class's
//~ `ClassProtocol::PyException`.
#[allow(dead_code)]
trait SmeltPyExceptionObject: ::std::fmt::Debug {
    //~ The instance's own storage, for the downcast an `except C as e` binds.
    fn smelt_any(&self) -> ::std::rc::Rc<dyn ::std::any::Any>;
    //~ The chain of the instance's runtime class: its own name first, then each
    //~ base up to `BaseException`.
    fn py_classes(&self) -> &'static [&'static str];
// @smelt:if py_exception_class
    //~ The same chain as the class it is of.
    fn py_class(&self) -> SmeltPyExceptionClass;
// @smelt:end
// @smelt:if py_exception_context
    //~ What holds the instance's `__context__`.
    fn py_context(&self) -> SmeltPyExceptionContext;
// @smelt:end
    //~ The instance's live `args`.
    fn py_args(&self) -> SmeltPyExceptionArgs;
    //~ `str(e)`: the class's `__str__`.
    fn py_text(&self) -> String;
    //~ `repr(e)`: the class's `__repr__`.
    fn py_text_repr(&self) -> String;
    //~ `BaseException.__str__`: nothing for no argument, the argument's `str`
    //~ for one (its `repr` for a `KeyError`), the arguments' tuple otherwise.
    fn py_default_str(&self) -> String {
        let args = self.py_args();
        match &*args.0 {
            [] => String::new(),
            [only] if self.py_classes().contains(&"KeyError") => only.repr.clone(),
            [only] => only.text.clone(),
            _ => args.py_repr(),
        }
    }
    //~ `BaseException.__repr__`: the runtime class's name and the arguments'
    //~ `repr`s.
    fn py_default_repr(&self) -> String {
        let name = smelt_py_exception_name(self.py_classes());
        format!("{name}({})", self.py_args().0.iter().map(|arg| arg.repr.as_str()).collect::<Vec<_>>().join(", "))
    }
}

/// The name Python prints for the class of an exception whose chain is
/// `classes`: that of its own class.
fn smelt_py_exception_name(classes: &'static [&'static str]) -> &'static str {
    let name = classes.first().copied().unwrap_or("Exception");
    /*@if shared_class_names*/let name = smelt_class_display_name(name);/*@end*/
    /*@if py_nested_exception*/let name = name.rsplit('.').next().unwrap_or(name);/*@end*/
    name
}

/// The two texts a constructor argument of an exception is ever shown as.
#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct SmeltPyExceptionArg {
    //~ `str(arg)`.
    text: String,
    //~ `repr(arg)`.
    repr: String,
}

#[allow(dead_code)]
impl SmeltPyException {
    //~ An instance of the class whose chain is `classes`, built from `args`.
    fn new(classes: &'static [&'static str], args: Vec<SmeltPyExceptionArg>) -> Self {
        Self { classes, args: args.into(), instance: None, /*@if py_exception_context*/context: SmeltPyExceptionContext::default(), /*@end*//*@if py_os_error*/system: None, /*@end*/}
    }

    //~ The exception a `raise` of a user exception class's instance raises.
    fn from_instance(instance: ::std::rc::Rc<dyn SmeltPyExceptionObject>) -> Self {
        Self { classes: instance.py_classes(), args: ::std::rc::Rc::from(Vec::new()), /*@if py_exception_context*/context: instance.py_context(), /*@end*//*@if py_os_error*/system: None, /*@end*/instance: Some(instance) }
    }

    //~ The instance `downcast` finds, when it is one.
    fn instance_if<T>(&self, downcast: impl FnOnce(::std::rc::Rc<dyn ::std::any::Any>) -> Option<T>) -> Option<T> {
        self.instance.as_ref().and_then(|instance| downcast(instance.smelt_any()))
    }

    //~ The instance an `except C as e` clause binds, recovered by `downcast`
    //~ (one attempt per concrete class of `C`). The clause's class test matched
    //~ first, so the instance is one of them.
    fn instance_as<T>(&self, downcast: impl FnOnce(::std::rc::Rc<dyn ::std::any::Any>) -> Option<T>) -> T {
        self.instance_if(downcast)
            .unwrap_or_else(|| panic!("an `except` clause bound an exception of another class: {self}"))
    }

    //~ One constructor argument, kept as its `str` and its `repr`.
    fn arg<T: SmeltPyRepr + ?Sized>(value: &T) -> SmeltPyExceptionArg {
        SmeltPyExceptionArg { text: value.py_str(), repr: value.py_repr() }
    }

    //~ The exception a caught error carries. An error raised without a Python
    //~ class keeps its message as its one argument and has no class.
    fn from_error(error: &(dyn ::std::error::Error + 'static)) -> Self {
// @smelt:if unknown
        if let Some(SmeltThrown { value: SmeltUnknown::Object(record) }) = error.downcast_ref::<SmeltThrown>() && let Some(exception) = record.smelt_origin::<Self>() { return exception; }
// @smelt:end
        error.downcast_ref::<Self>().cloned().unwrap_or_else(|| Self::from_message(error.to_string()))
    }

// @smelt:if unknown
    //~ This exception as a thrown value: the record of an error that only has
    //~ a text, which remembers the exception for `from_error`. A promise keeps
    //~ its rejection so, and a TypeScript `catch` binds it.
    fn thrown_value(&self) -> SmeltUnknown {
        let text: Box<dyn ::std::error::Error> = self.to_string().into();
        match smelt_thrown_value(&*text) {
            SmeltUnknown::Object(record) => SmeltUnknown::Object(record.smelt_with_origin(self.clone())),
            other => other,
        }
    }
// @smelt:end

// @smelt:if panic_route
    //~ The exception a caught panic carries: the one a `raise` parked, or for
    //~ an error the runtime raised without a Python class its message.
    fn from_panic(panic: &(dyn ::std::any::Any + Send)) -> Self {
        let parked = SMELT_PANIC_EXCEPTION.with(::std::cell::RefCell::take);
        parked.filter(|_| panic.is::<SmeltPanic>()).unwrap_or_else(|| Self::from_message(smelt_panic_message(panic)))
    }
// @smelt:end

    //~ An error the runtime raised without a Python class, whose one argument
    //~ is its message.
    fn from_message(text: String) -> Self {
        let repr = text.py_repr();
        Self { classes: &[], args: vec![SmeltPyExceptionArg { text, repr }].into(), instance: None, /*@if py_exception_context*/context: SmeltPyExceptionContext::default(), /*@end*//*@if py_os_error*/system: None, /*@end*/}
    }

    //~ Whether an `except` clause naming `classes` catches this exception.
    //~
    //~ An error with no class is caught by a clause naming only builtin
    //~ classes exactly when `catches_unclassified` says so: it is some builtin
    //~ exception, but which one the runtime did not record.
    fn caught_by(&self, classes: &[&str], catches_unclassified: bool) -> bool {
        if self.classes.is_empty() {
            return catches_unclassified;
        }
        classes.iter().any(|class| self.classes.contains(class))
    }

    //~ The object it is, whatever name holds it.
    fn object_id(&self) -> usize {
        self.instance.as_ref().map_or_else(|| ::std::rc::Rc::as_ptr(&self.args).cast::<u8>().addr(), |instance| ::std::rc::Rc::as_ptr(&instance.smelt_any()).cast::<u8>().addr())
    }

    //~ As a member of a union: an exception equals itself only.
    fn smelt_same_member(&self, other: &Self) -> bool { self.object_id() == other.object_id() }
    fn smelt_member_hash_key(&self) -> Option<u64> { u64::try_from(self.object_id()).ok() }

    //~ This exception as the error a `raise` propagates.
    fn into_error(self) -> Box<dyn ::std::error::Error> {
        Box::new(self)
    }

    //~ `type(e).__name__`.
    fn type_name(&self) -> &'static str {
        smelt_py_exception_name(self.instance.as_ref().map_or(self.classes, |instance| instance.py_classes()))
    }

// @smelt:if py_exception_class
    //~ `type(e)`. An error raised without a Python class is an `Exception`.
    fn class(&self) -> SmeltPyExceptionClass {
        match &self.instance {
            Some(instance) => instance.py_class(),
            None if self.classes.is_empty() => SmeltPyExceptionClass { classes: &["Exception", "BaseException"], shown: "" },
            None => SmeltPyExceptionClass { classes: self.classes, shown: "" },
        }
    }
// @smelt:end

// @smelt:if py_exception_context
    //~ `e.__context__`.
    fn context(&self) -> Option<Self> {
        self.context.0.borrow().as_ref()?.as_deref().cloned()
    }

    //~ This exception, which a `raise` raises: it says which exception was
    //~ being handled.
    fn raised(self) -> Self {
        let Some(handled) = smelt_py_handled(|handled| handled.last().cloned()) else {
            self.context.0.borrow_mut().get_or_insert_default();
            return self;
        };
        self.raised_during(&handled)
    }

    //~ This exception, which the runtime may have raised: the first of its
    //~ chain is what was raised while another was being handled, unless a
    //~ `raise` raised it.
    fn noted(self) -> Self {
        let Some(handled) = smelt_py_handled(|handled| handled.last().cloned()) else { return self };
        let chain = self.chain();
        if !chain.iter().any(|raised| raised.is(&handled))
            && let Some(first) = chain.into_iter().next_back().filter(|first| first.context.0.borrow().is_none())
        {
            first.raised_during(&handled);
        }
        self
    }

    //~ A handler of this exception starts.
    fn handling(&self) { smelt_py_handled(|handled| handled.push(self.clone())); }

    //~ The handler of this exception, the innermost one, ends.
    fn handled(&self) {
        let ended = smelt_py_handled(Vec::pop);
        debug_assert!(ended.is_some_and(|exception| exception.is(self)), "handlers end in the order they started");
    }

    //~ This exception, raised while `handled` was being handled.
    fn raised_during(self, handled: &Self) -> Self {
        if !self.is(handled) {
            //~ One `handled` was itself raised during is so no longer: a chain
            //~ of contexts never comes back to where it starts.
            for earlier in handled.chain() {
                if earlier.context().is_some_and(|context| context.is(&self)) {
                    earlier.context.0.replace(Some(None));
                }
            }
            self.context.0.replace(Some(Some(Box::new(handled.clone()))));
        }
        self
    }

    //~ This exception and each one it says was being handled, latest first.
    fn chain(&self) -> Vec<Self> {
        ::std::iter::successors(Some(self.clone()), Self::context).collect()
    }

// @smelt:end

    //~ `self is other`.
    fn is(&self, other: &Self) -> bool {
        self.object_id() == other.object_id()
    }

    // @smelt:if py_qualified_name
    //~ `type(e).__qualname__`.
    fn qualified_type_name(&self) -> &'static str {
        smelt_py_qualified_name(self.instance.as_ref().map_or(self.classes, |instance| instance.py_classes()), "Exception")
    }

    // @smelt:end

    //~ `e.args`.
    fn args(&self) -> SmeltPyExceptionArgs {
        self.instance
            .as_ref()
            .map_or_else(|| SmeltPyExceptionArgs(self.args.clone()), |instance| instance.py_args())
    }

    //~ `e.value` of a `StopIteration`: its first argument, or `None` when it
    //~ was raised without one.
    fn value(&self) -> SmeltPyExceptionArg {
        self.args().0.first().cloned().unwrap_or_else(|| SmeltPyExceptionArg { text: "None".to_owned(), repr: "None".to_owned() })
    }

    //~ `repr(e.args)`: the tuple of the arguments' `repr`s.
    fn args_repr(&self) -> String {
        self.args().py_repr()
    }
}

/// `e.args` of an exception: a tuple whose elements have no static type, so
/// it is shown, and offers nothing else.
#[derive(Clone, Debug, Default)]
#[allow(dead_code)]
struct SmeltPyExceptionArgs(::std::rc::Rc<[SmeltPyExceptionArg]>);

#[allow(dead_code)]
impl SmeltPyExceptionArgs {
    //~ The `args` `BaseException.__init__(*args)` stores.
    fn new(args: Vec<SmeltPyExceptionArg>) -> Self {
        Self(args.into())
    }
}

impl SmeltPyRepr for SmeltPyExceptionArgs {
    fn py_repr(&self) -> String {
        match &*self.0 {
            [only] => format!("({},)", only.repr),
            args => format!("({})", args.iter().map(|arg| arg.repr.as_str()).collect::<Vec<_>>().join(", ")),
        }
    }
}

// @smelt:if unknown
//~ The erased view of a user exception class lists its `args`, each as its
//~ text, which is all an argument keeps.
impl IntoSmeltUnknown for SmeltPyExceptionArgs {
    fn into_smelt_unknown(self) -> SmeltUnknown {
        self.0.iter().map(|arg| SmeltUnknown::String(arg.text.as_str().into())).collect::<Vec<SmeltUnknown>>().into_smelt_unknown()
    }
}

// @smelt:end
impl ::std::fmt::Display for SmeltPyExceptionArgs {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter.write_str(&self.py_repr())
    }
}

//~ One argument of an exception (`StopIteration.value`), which has no static
//~ type: its `str` and `repr` are all it offers.
impl SmeltPyRepr for SmeltPyExceptionArg {
    fn py_repr(&self) -> String {
        self.repr.clone()
    }
    fn py_str(&self) -> String {
        self.text.clone()
    }
}

impl ::std::fmt::Display for SmeltPyExceptionArg {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter.write_str(&self.text)
    }
}

/// The `IndexError` of a sequence read past either end.
#[allow(dead_code)]
fn smelt_py_index_error(message: &str) -> Box<dyn ::std::error::Error> {
    SmeltPyException::new(&["IndexError", "LookupError", "Exception", "BaseException"], vec![SmeltPyException::arg(&message.to_owned())]).into_error()
}

/// A `ValueError` with one message argument (`min()` of an empty iterable).
#[allow(dead_code)]
fn smelt_py_value_error(message: &str) -> Box<dyn ::std::error::Error> {
    SmeltPyException::new(&["ValueError", "Exception", "BaseException"], vec![SmeltPyException::arg(&message.to_owned())]).into_error()
}

/// The positions `xs[start:end:step]` reads from a sequence of `len`
/// elements: `CPython`'s `slice.indices` clamping, then its `range`.
//~ A zero
//~ step raises `ValueError`.
#[allow(dead_code)]
fn smelt_py_slice_positions(len: usize, start: Option<i64>, end: Option<i64>, step: i64) -> Result<Vec<usize>, Box<dyn ::std::error::Error>> {
    if step == 0 {
        return Err(SmeltPyException::new(&["ValueError", "Exception", "BaseException"], vec![SmeltPyException::arg(&"slice step cannot be zero".to_owned())]).into_error());
    }
    let len = i64::try_from(len).unwrap_or(i64::MAX);
    let (lower, upper) = if step < 0 { (-1, len - 1) } else { (0, len) };
    let clamp = |bound: i64| if bound < 0 { (bound + len).max(lower) } else { bound.min(upper) };
    let mut position = start.map_or(if step < 0 { upper } else { lower }, clamp);
    let limit = end.map_or(if step < 0 { lower } else { upper }, clamp);
    let mut positions = Vec::new();
    while (step > 0 && position < limit) || (step < 0 && position > limit) {
        positions.extend(usize::try_from(position).ok());
        //~ A step past `i64` is past the end too.
        let Some(next) = position.checked_add(step) else { break };
        position = next;
    }
    Ok(positions)
}

//~ `xs[start:end:step] = items` (`CPython`'s list slice assignment): with no
//~ step or a step of 1 the slice `slice.indices` picks is replaced (the list
//~ may grow or shrink); with another step each picked position takes one
//~ item, and a length mismatch raises `ValueError` before anything changes.
#[allow(dead_code)]
fn smelt_py_slice_assign<T>(list: &mut Vec<T>, start: Option<i64>, end: Option<i64>, step: Option<i64>, items: Vec<T>) -> Result<(), Box<dyn ::std::error::Error>> {
    let step = step.unwrap_or(1);
    if step == 1 {
        let len = i64::try_from(list.len()).unwrap_or(i64::MAX);
        let clamp = |bound: i64| if bound < 0 { (bound + len).max(0) } else { bound.min(len) };
        let from = start.map_or(0, clamp);
        let to = end.map_or(len, clamp).max(from);
        let (from, to) = (usize::try_from(from).unwrap_or(0), usize::try_from(to).unwrap_or(0));
        list.splice(from..to, items);
        return Ok(());
    }
    let positions = smelt_py_slice_positions(list.len(), start, end, step)?;
    if positions.len() != items.len() {
        let message = format!("attempt to assign sequence of size {} to extended slice of size {}", items.len(), positions.len());
        return Err(SmeltPyException::new(&["ValueError", "Exception", "BaseException"], vec![SmeltPyException::arg(&message)]).into_error());
    }
    for (position, item) in positions.into_iter().zip(items) {
        list[position] = item;
    }
    Ok(())
}

impl ::std::fmt::Display for SmeltPyException {
    //~ `str(e)`: nothing for no argument, the argument's `str` for one (its
    //~ `repr` for a `KeyError`, whose `__str__` says so), the arguments'
    //~ tuple otherwise.
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        if let Some(instance) = &self.instance {
            return formatter.write_str(&instance.py_text());
        }
        // @smelt:if py_os_error
        if let Some(system) = &self.system { return formatter.write_str(&system.text()); }
        // @smelt:end
        match &*self.args {
            [] => Ok(()),
            [only] if self.classes.contains(&"KeyError") => formatter.write_str(&only.repr),
            [only] => formatter.write_str(&only.text),
            _ => formatter.write_str(&self.args_repr()),
        }
    }
}

// @smelt:if py_os_error
/// What the system said of a call that failed, and of which file.
#[allow(dead_code)]
struct SmeltPySystemError { number: i32, reason: String, file: Option<String>, other: Option<String> }

#[allow(dead_code)]
impl SmeltPySystemError {
    //~ `str(e)` of an `OSError`.
    fn text(&self) -> String {
        let files = match (&self.file, &self.other) {
            (Some(file), Some(other)) => format!(": {} -> {}", file.py_repr(), other.py_repr()),
            (Some(file), None) => format!(": {}", file.py_repr()),
            _ => String::new(),
        };
        format!("[Errno {}] {}{files}", self.number, self.reason)
    }
}

#[allow(dead_code)]
impl SmeltPyException {
    //~ `e.errno`, `e.strerror`, `e.filename` and `e.filename2`: `None` for an
    //~ exception the program made from a text alone.
    fn os_errno(&self) -> Option<SmeltPyInt> { self.system.as_ref().map(|system| system.number.into()) }
    fn os_strerror(&self) -> Option<String> { self.system.as_ref().map(|system| system.reason.clone()) }
    // @smelt:if py_value
    fn os_filename(&self) -> SmeltPyValue { self.system.as_ref().and_then(|system| system.file.clone()).map_or(SmeltPyValue::None, SmeltPyValue::Str) }
    fn os_filename2(&self) -> SmeltPyValue { self.system.as_ref().and_then(|system| system.other.clone()).map_or(SmeltPyValue::None, SmeltPyValue::Str) }
    // @smelt:end
}

/// The exception CPython raises for a call to the system that failed: the
/// subclass of `OSError` its number has, about `file`.
#[allow(dead_code)]
fn smelt_py_os_error(error: &::std::io::Error, file: Option<String>, other: Option<String>) -> Box<dyn ::std::error::Error> {
    use ::std::io::ErrorKind;
    let Some(number) = error.raw_os_error() else {
        //~ The standard library refuses such a name before it asks the system.
        let is_name = error.kind() == ErrorKind::InvalidInput;
        return smelt_py_value_error(&if is_name { "embedded null byte".to_owned() } else { error.to_string() });
    };
    let classes: &'static [&'static str] = match error.kind() {
        ErrorKind::NotFound => &["FileNotFoundError", "OSError", "Exception", "BaseException"],
        ErrorKind::AlreadyExists => &["FileExistsError", "OSError", "Exception", "BaseException"],
        ErrorKind::PermissionDenied => &["PermissionError", "OSError", "Exception", "BaseException"],
        ErrorKind::IsADirectory => &["IsADirectoryError", "OSError", "Exception", "BaseException"],
        ErrorKind::NotADirectory => &["NotADirectoryError", "OSError", "Exception", "BaseException"],
        ErrorKind::BrokenPipe => &["BrokenPipeError", "ConnectionError", "OSError", "Exception", "BaseException"],
        ErrorKind::Interrupted => &["InterruptedError", "OSError", "Exception", "BaseException"],
        ErrorKind::TimedOut => &["TimeoutError", "OSError", "Exception", "BaseException"],
        ErrorKind::WouldBlock => &["BlockingIOError", "OSError", "Exception", "BaseException"],
        _ => &["OSError", "Exception", "BaseException"],
    };
    let shown = error.to_string();
    let reason = shown.split(" (os error").next().unwrap_or_default().to_owned();
    let shown_number = number.to_string();
    let args = vec![SmeltPyExceptionArg { text: shown_number.clone(), repr: shown_number }, SmeltPyException::arg(&reason)];
    let system = SmeltPySystemError { number, reason, file, other };
    SmeltPyException { system: Some(::std::rc::Rc::new(system)), ..SmeltPyException::new(classes, args) }.into_error()
}
// @smelt:end

/// The line that ends a traceback, which an exception nothing catches prints.
impl ::std::fmt::Debug for SmeltPyException {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        let text = self.to_string();
        formatter.write_str(self.type_name())?;
        if text.is_empty() { Ok(()) } else { write!(formatter, ": {text}") }
    }
}

impl ::std::error::Error for SmeltPyException {}

//~ An exception equals itself only. The frontend refuses `==` where a class
//~ that writes an `__eq__` may be behind the exception.
impl PartialEq for SmeltPyException {
    fn eq(&self, other: &Self) -> bool {
        self.is(other)
    }
}

impl Eq for SmeltPyException {}
// @smelt:if unknown
impl IntoSmeltUnknown for SmeltPyException {
    fn into_smelt_unknown(self) -> SmeltUnknown { self.thrown_value() }
    fn smelt_same_member(&self, other: &Self) -> bool { self.is(other) }
    fn smelt_member_hash_key(&self) -> Option<u64> { Some(smelt_js_hash_one(&self.object_id())) }
}
// @smelt:end

impl SmeltPyRepr for SmeltPyException {
    fn py_repr(&self) -> String {
        if let Some(instance) = &self.instance {
            return instance.py_text_repr();
        }
        let name = smelt_py_exception_name(self.classes);
        format!("{name}({})", self.args.iter().map(|arg| arg.repr.as_str()).collect::<Vec<_>>().join(", "))
    }
    fn py_str(&self) -> String { self.to_string() }
}

// @smelt:item-end

// @smelt:item SmeltPyExceptionClass when py_exception_class
/// A Python exception class as a value: what `type(e)` answers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[allow(dead_code)]
struct SmeltPyExceptionClass {
    //~ The class's own name, then each base up to `BaseException`.
    classes: &'static [&'static str],
    //~ The name of a program's class after its module's; empty for a builtin.
    shown: &'static str,
}

#[allow(dead_code)]
impl SmeltPyExceptionClass {
    //~ `class.__name__`.
    fn name(self) -> &'static str {
        smelt_py_exception_name(self.classes)
    }

    //~ `issubclass(class, classes)`.
    fn is_below(self, classes: &[&str]) -> bool {
        classes.iter().any(|class| self.classes.contains(class))
    }
}

impl SmeltPyRepr for SmeltPyExceptionClass {
    fn py_repr(&self) -> String {
        format!("<class '{}'>", if self.shown.is_empty() { self.name() } else { self.shown })
    }
}
impl ::std::fmt::Display for SmeltPyExceptionClass {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { formatter.write_str(&self.py_repr()) }
}

/// The traceback of a raised Python exception: that there is one is all the
/// program can tell of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[allow(dead_code)]
struct SmeltPyTraceback;

impl SmeltPyRepr for SmeltPyTraceback {
    fn py_repr(&self) -> String { "<traceback object>".to_owned() }
}
impl ::std::fmt::Display for SmeltPyTraceback {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { formatter.write_str(&self.py_repr()) }
}
// @smelt:if unknown
impl IntoSmeltUnknown for SmeltPyExceptionClass {
    fn into_smelt_unknown(self) -> SmeltUnknown { SmeltUnknown::String(self.py_repr().into()) }
}
impl IntoSmeltUnknown for SmeltPyTraceback {
    fn into_smelt_unknown(self) -> SmeltUnknown { SmeltUnknown::String(self.py_repr().into()) }
}
// @smelt:end
// @smelt:item-end

// @smelt:item SmeltPyExceptionContext when py_exception_context
/// Where a Python exception keeps its `__context__`: the exception that was
/// being handled when it was raised, if there was one. Nothing until a `raise`
/// or a handler tells.
#[derive(Clone, Debug, Default)]
struct SmeltPyExceptionContext(::std::rc::Rc<::std::cell::RefCell<Option<Option<Box<SmeltPyException>>>>>);
thread_local! {
    /// The exceptions being handled, the innermost last.
    //~ A generator and a coroutine keep their own part while they are suspended
    //~ (`SmeltGenerator::try_resume`, `smelt_py_body`).
    static SMELT_PY_HANDLED: ::std::cell::RefCell<Vec<SmeltPyException>> = const { ::std::cell::RefCell::new(Vec::new()) };
}
fn smelt_py_handled<T>(act: impl FnOnce(&mut Vec<SmeltPyException>) -> T) -> T { SMELT_PY_HANDLED.with(|handled| act(&mut handled.borrow_mut())) }
// @smelt:if unknown
//~ JavaScript has no such property.
impl IntoSmeltUnknown for SmeltPyExceptionContext {
    fn into_smelt_unknown(self) -> SmeltUnknown { SmeltUnknown::Undefined }
}
// @smelt:end
// @smelt:item-end
