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
// @smelt:if py_process
    //~ What an exception of `subprocess` tells besides its arguments.
    process: Option<::std::rc::Rc<SmeltPyProcessError>>,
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
        // @smelt:if py_os_error
        if let Some(system) = &args.1 { return system.text(); }
        // @smelt:end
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

/// A constructor argument of an exception: the two texts it is shown as.
#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct SmeltPyExceptionArg {
    //~ `str(arg)`.
    text: String,
    //~ `repr(arg)`.
    repr: String,
// @smelt:if py_exception_values
    //~ The argument itself. `None` for one that the runtime made of a text,
    //~ which is that text.
    value: Option<SmeltPyValue>,
// @smelt:end
}

/// A key that a `KeyError` is raised for: the value, or what its type argument made
/// of it.
#[allow(dead_code)]
trait SmeltPyErrorKey {
    fn key_arg(&self) -> SmeltPyExceptionArg;
}
impl<K: SmeltPyRepr/*@if py_exception_values*/ + SmeltPyTyped/*@end*/> SmeltPyErrorKey for K {
    fn key_arg(&self) -> SmeltPyExceptionArg { SmeltPyException::typed_arg(self) }
}
impl SmeltPyErrorKey for SmeltPyExceptionArg {
    fn key_arg(&self) -> Self { self.clone() }
}

// @smelt:if py_exception_values
#[allow(dead_code)]
impl SmeltPyExceptionArg {
    fn value(&self) -> SmeltPyValue { self.value.clone().unwrap_or_else(|| SmeltPyValue::Str(self.text.clone())) }
}
// @smelt:end

#[allow(dead_code)]
impl SmeltPyException {
    //~ An instance of the class whose chain is `classes`, built from `args`.
    fn new(classes: &'static [&'static str], args: Vec<SmeltPyExceptionArg>) -> Self {
        // @smelt:if py_os_error
        if classes.contains(&"OSError") { return Self::of_os_error(classes, args); }
        // @smelt:end
        Self { classes, args: args.into(), instance: None, /*@if py_exception_context*/context: SmeltPyExceptionContext::default(), /*@end*//*@if py_os_error*/system: None, /*@end*//*@if py_process*/process: None, /*@end*/}
    }

    //~ The exception a `raise` of a user exception class's instance raises.
    fn from_instance(instance: ::std::rc::Rc<dyn SmeltPyExceptionObject>) -> Self {
        Self { classes: instance.py_classes(), args: ::std::rc::Rc::from(Vec::new()), /*@if py_exception_context*/context: instance.py_context(), /*@end*//*@if py_os_error*/system: None, /*@end*//*@if py_process*/process: None, /*@end*/instance: Some(instance) }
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
        SmeltPyExceptionArg { text: value.py_str(), repr: value.py_repr()/*@if py_exception_values*/, value: None/*@end*/ }
    }

    //~ [`Self::arg`], of a value that is no text.
    fn typed_arg<T: SmeltPyRepr/*@if py_exception_values*/ + SmeltPyTyped/*@end*/>(value: &T) -> SmeltPyExceptionArg {
        SmeltPyExceptionArg { /*@if py_exception_values*/value: Some(value.clone().into_py_value()), /*@end*/..Self::arg(value) }
    }
// @smelt:if py_exception_values

    //~ [`Self::arg`], of a value of no static type.
    fn arg_value(value: SmeltPyValue) -> SmeltPyExceptionArg {
        SmeltPyExceptionArg { text: value.py_str(), repr: value.py_repr(), value: Some(value) }
    }
// @smelt:end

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
        Self { classes: &[], args: vec![SmeltPyExceptionArg { text, repr/*@if py_exception_values*/, value: None/*@end*/ }].into(), instance: None, /*@if py_exception_context*/context: SmeltPyExceptionContext::default(), /*@end*//*@if py_os_error*/system: None, /*@end*//*@if py_process*/process: None, /*@end*/}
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
            .map_or_else(|| SmeltPyExceptionArgs(self.args.clone()/*@if py_os_error*/, self.system.clone()/*@end*/), |instance| instance.py_args())
    }

// @smelt:if py_exception_values
    //~ `e.value` of a `StopIteration`: its first argument, or `None` when it
    //~ was raised without one.
    fn value(&self) -> SmeltPyValue { self.args().0.first().map_or(SmeltPyValue::None, SmeltPyExceptionArg::value) }
// @smelt:if smelt_list
    //~ The items of `e.args`.
    fn values(&self) -> SmeltList<SmeltPyValue> { SmeltList::new(self.args().0.iter().map(SmeltPyExceptionArg::value).collect()) }
// @smelt:end
// @smelt:end

    //~ `repr(e.args)`: the tuple of the arguments' `repr`s.
    fn args_repr(&self) -> String {
        self.args().py_repr()
    }
}

/// `e.args` of an exception: a tuple whose elements have no static type, so
/// it is shown, and offers nothing else.
#[derive(Clone, Debug, Default)]
#[allow(dead_code)]
struct SmeltPyExceptionArgs(
    ::std::rc::Rc<[SmeltPyExceptionArg]>,
    // @smelt:if py_os_error
    //~ What `OSError.__init__` read in them.
    Option<::std::rc::Rc<SmeltPySystemError>>,
    // @smelt:end
);

#[allow(dead_code)]
impl SmeltPyExceptionArgs {
    //~ The `args` `BaseException.__init__(*args)` stores.
    fn new(args: Vec<SmeltPyExceptionArg>) -> Self {
        Self(args.into()/*@if py_os_error*/, None/*@end*/)
    }
    // @smelt:if py_os_error
    //~ Those `OSError.__init__(*args)` stores, in a class of the program.
    fn of_os_error(args: Vec<SmeltPyExceptionArg>) -> Self {
        let (kept, system) = SmeltPySystemError::told_by(args, false);
        Self(kept.into(), system.map(::std::rc::Rc::new))
    }
    // @smelt:end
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
smelt_key_by_erasure!(SmeltPyExceptionArgs);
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
        // @smelt:if py_process
        if let Some(process) = &self.process { return formatter.write_str(&process.text()); }
        // @smelt:end
        match &*self.args {
            [] => Ok(()),
            [only] if self.classes.contains(&"KeyError") => formatter.write_str(&only.repr),
            [only] => formatter.write_str(&only.text),
            _ => formatter.write_str(&self.args_repr()),
        }
    }
}

// @smelt:if py_exit
#[allow(dead_code)]
impl SmeltPyException {
    //~ What a `SystemExit` ends the program with: its argument, `None` when it
    //~ has none.
    fn exit_status(&self) -> SmeltPyExitStatus {
        let args = self.args();
        let [code] = &*args.0 else {
            return if args.0.is_empty() { SmeltPyExitStatus::Success } else { SmeltPyExitStatus::Text(args.py_repr()) };
        };
        match code.repr.as_str() {
            "None" => SmeltPyExitStatus::Success,
            "True" | "False" => SmeltPyExitStatus::Flag(code.repr == "True"),
            shown => SmeltPyInt::parse(shown, 10).map_or_else(|_| SmeltPyExitStatus::Text(code.text.clone()), SmeltPyExitStatus::Number),
        }
    }
    // @smelt:if py_value
    fn exit_code(&self) -> SmeltPyValue {
        match self.exit_status() {
            SmeltPyExitStatus::Success => SmeltPyValue::None,
            SmeltPyExitStatus::Flag(flag) => SmeltPyValue::Bool(flag),
            SmeltPyExitStatus::Number(number) => SmeltPyValue::Int(number),
            SmeltPyExitStatus::Text(text) => SmeltPyValue::Str(text),
        }
    }
    // @smelt:end
}
// @smelt:end

// @smelt:if py_os_error
/// What the system said of a call that failed, and of which file: the arguments of
/// an `OSError`, which the program may make itself.
#[allow(dead_code)]
#[derive(Debug)]
struct SmeltPySystemError { number: SmeltPyExceptionArg, reason: SmeltPyExceptionArg, file: Option<SmeltPyExceptionArg>, other: Option<SmeltPyExceptionArg> }

#[allow(dead_code)]
impl SmeltPySystemError {
    //~ What `OSError(*args)` reads in its arguments, two to five of them (the
    //~ fourth is a number only Windows has), and those `e.args` keeps: not the
    //~ files. The third of a `BlockingIOError` may be a count instead.
    fn told_by(mut args: Vec<SmeltPyExceptionArg>, may_count: bool) -> (Vec<SmeltPyExceptionArg>, Option<Self>) {
        let given = |arg: Option<&SmeltPyExceptionArg>| arg.filter(|arg| arg.repr != "None").cloned();
        let ([number, reason] | [number, reason, _] | [number, reason, _, _] | [number, reason, _, _, _]) = &*args else { return (args, None) };
        let file = given(args.get(2)).filter(|file| !may_count || file.whole().is_none());
        let other = file.as_ref().and_then(|_| given(args.get(4)));
        let system = Self { number: number.clone(), reason: reason.clone(), file, other };
        if system.file.is_some() { args.truncate(2); }
        (args, Some(system))
    }

    //~ `str(e)` of an `OSError`.
    fn text(&self) -> String {
        let files = match (&self.file, &self.other) {
            (Some(file), Some(other)) => format!(": {} -> {}", file.repr, other.repr),
            (Some(file), None) => format!(": {}", file.repr),
            _ => String::new(),
        };
        format!("[Errno {}] {}{files}", self.number.text, self.reason.text)
    }
}

#[allow(dead_code)]
impl SmeltPyExceptionArg {
    //~ The `int` this is: nothing else has such a `repr`.
    fn whole(&self) -> Option<i64> { self.repr.parse().ok() }
    // @smelt:if py_value
    fn dynamic(self) -> SmeltPyValue {
        // @smelt:if py_path
        //~ Nor has anything but a `Path` this one: that of a text is in quotes.
        if self.repr.starts_with("PosixPath(") { return SmeltPyPath::new(self.text).into_py_value(); }
        // @smelt:end
        self.whole().map_or_else(|| SmeltPyValue::Str(self.text), |number| SmeltPyValue::Int(number.into()))
    }
    // @smelt:end
}

#[allow(dead_code)]
impl SmeltPyException {
    //~ An `OSError` built from `args`, of the subclass its number has.
    fn of_os_error(classes: &'static [&'static str], args: Vec<SmeltPyExceptionArg>) -> Self {
        let (kept, system) = SmeltPySystemError::told_by(args, classes.first() == Some(&"BlockingIOError"));
        let number = system.as_ref().and_then(|system| system.number.whole());
        let own = number.filter(|_| classes.first() == Some(&"OSError")).and_then(smelt_py_os_error_class);
        Self { classes: own.unwrap_or(classes), args: kept.into(), instance: None, /*@if py_exception_context*/context: SmeltPyExceptionContext::default(), /*@end*/system: system.map(::std::rc::Rc::new), /*@if py_process*/process: None, /*@end*/}
    }

    //~ `e.errno`, `e.strerror`, `e.filename` and `e.filename2`: `None` for an
    //~ exception made from a text alone.
    fn told(&self) -> Option<::std::rc::Rc<SmeltPySystemError>> { self.args().1 }
    // @smelt:if py_int
    fn os_errno(&self) -> Option<SmeltPyInt> { self.told().and_then(|system| system.number.whole()).map(Into::into) }
    // @smelt:end
    fn os_strerror(&self) -> Option<String> { self.told().filter(|system| system.reason.repr != "None").map(|system| system.reason.text.clone()) }
    // @smelt:if py_value
    fn os_filename(&self) -> SmeltPyValue { self.told().and_then(|system| system.file.clone()).map_or(SmeltPyValue::None, SmeltPyExceptionArg::dynamic) }
    fn os_filename2(&self) -> SmeltPyValue { self.told().and_then(|system| system.other.clone()).map_or(SmeltPyValue::None, SmeltPyExceptionArg::dynamic) }
    // @smelt:end
}

/// The subclass of `OSError` that Python has for the number of a failed system
/// call.
#[allow(dead_code)]
fn smelt_py_os_error_class(number: i64) -> Option<&'static [&'static str]> {
    use ::std::io::ErrorKind;
    //~ Those that `std::io` gives no kind of their own: `ESHUTDOWN`, `EALREADY` and
    //~ `EINPROGRESS`.
    let (shut_down, waiting) = if cfg!(target_os = "macos") { (58, [36, 37]) } else { (108, [114, 115]) };
    let number = i32::try_from(number).ok()?;
    Some(match ::std::io::Error::from_raw_os_error(number).kind() {
        ErrorKind::NotFound => &["FileNotFoundError", "OSError", "Exception", "BaseException"],
        ErrorKind::AlreadyExists => &["FileExistsError", "OSError", "Exception", "BaseException"],
        ErrorKind::PermissionDenied => &["PermissionError", "OSError", "Exception", "BaseException"],
        ErrorKind::IsADirectory => &["IsADirectoryError", "OSError", "Exception", "BaseException"],
        ErrorKind::NotADirectory => &["NotADirectoryError", "OSError", "Exception", "BaseException"],
        ErrorKind::ConnectionAborted => &["ConnectionAbortedError", "ConnectionError", "OSError", "Exception", "BaseException"],
        ErrorKind::ConnectionRefused => &["ConnectionRefusedError", "ConnectionError", "OSError", "Exception", "BaseException"],
        ErrorKind::ConnectionReset => &["ConnectionResetError", "ConnectionError", "OSError", "Exception", "BaseException"],
        ErrorKind::Interrupted => &["InterruptedError", "OSError", "Exception", "BaseException"],
        ErrorKind::TimedOut => &["TimeoutError", "OSError", "Exception", "BaseException"],
        ErrorKind::BrokenPipe => &["BrokenPipeError", "ConnectionError", "OSError", "Exception", "BaseException"],
        ErrorKind::WouldBlock => &["BlockingIOError", "OSError", "Exception", "BaseException"],
        _ if number == shut_down => &["BrokenPipeError", "ConnectionError", "OSError", "Exception", "BaseException"],
        _ if waiting.contains(&number) => &["BlockingIOError", "OSError", "Exception", "BaseException"],
        _ if number == 3 => &["ProcessLookupError", "OSError", "Exception", "BaseException"],
        _ if number == 10 => &["ChildProcessError", "OSError", "Exception", "BaseException"],
        _ => return None,
    })
}

/// The exception Python raises for a call to the system that failed, about `file`.
#[allow(dead_code)]
fn smelt_py_os_error(error: &::std::io::Error, file: Option<String>, other: Option<String>) -> Box<dyn ::std::error::Error> { smelt_py_os_error_about(error, file, other, false) }

/// The same, told of a `Path` where the program gave one.
#[allow(dead_code)]
fn smelt_py_os_error_about(error: &::std::io::Error, file: Option<String>, other: Option<String>, is_path: bool) -> Box<dyn ::std::error::Error> {
    let Some(number) = error.raw_os_error() else {
        //~ The standard library refuses such a name before it asks the system.
        let is_name = error.kind() == ::std::io::ErrorKind::InvalidInput;
        return smelt_py_value_error(&if is_name { "embedded null byte".to_owned() } else { error.to_string() });
    };
    let shown = error.to_string();
    let reason = shown.split(" (os error").next().unwrap_or_default();
    let missing = SmeltPyExceptionArg { text: "None".to_owned(), repr: "None".to_owned()/*@if py_exception_values*/, value: Some(SmeltPyValue::None)/*@end*/ };
    let about = |name: Option<String>| name.map_or_else(|| missing.clone(), |name| SmeltPyException::arg(&name));
    let number = SmeltPyExceptionArg { text: number.to_string(), repr: number.to_string()/*@if py_exception_values*/, value: Some(SmeltPyValue::Int(number.into()))/*@end*/ };
    let mut args = vec![number, SmeltPyException::arg(&reason.to_owned())];
    if file.is_some() { args.extend([about(file), missing.clone(), about(other)]); }
    if is_path && let Some(path) = args.get_mut(2) { path.repr = format!("PosixPath({})", path.repr); }
    SmeltPyException::new(&["OSError", "Exception", "BaseException"], args).into_error()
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
// @smelt:if js_keyed
impl SmeltKey for SmeltPyException {
    fn same_key(&self, other: &Self) -> bool { self == other }
    fn key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(&self.object_id())) }
}
// @smelt:end
// @smelt:if unknown
impl IntoSmeltUnknown for SmeltPyException {
    fn into_smelt_unknown(self) -> SmeltUnknown { self.thrown_value() }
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
impl SmeltKey for SmeltPyExceptionClass { fn same_key(&self, other: &Self) -> bool { self == other } fn key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(self)) } }
impl IntoSmeltUnknown for SmeltPyExceptionClass {
    fn into_smelt_unknown(self) -> SmeltUnknown { SmeltUnknown::String(self.py_repr().into()) }
}
impl SmeltKey for SmeltPyTraceback { fn same_key(&self, other: &Self) -> bool { self == other } fn key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(self)) } }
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
smelt_key_by_erasure!(SmeltPyExceptionContext);
impl IntoSmeltUnknown for SmeltPyExceptionContext {
    fn into_smelt_unknown(self) -> SmeltUnknown { SmeltUnknown::Undefined }
}
// @smelt:end
// @smelt:item-end
