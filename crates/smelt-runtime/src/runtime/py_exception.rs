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
        Self { classes, args: args.into(), instance: None }
    }

    //~ The exception a `raise` of a user exception class's instance raises.
    fn from_instance(instance: ::std::rc::Rc<dyn SmeltPyExceptionObject>) -> Self {
        Self { classes: instance.py_classes(), args: ::std::rc::Rc::from(Vec::new()), instance: Some(instance) }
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
        Self { classes: &[], args: vec![SmeltPyExceptionArg { text, repr }].into(), instance: None }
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
        match &*self.args {
            [] => Ok(()),
            [only] if self.classes.contains(&"KeyError") => formatter.write_str(&only.repr),
            [only] => formatter.write_str(&only.text),
            _ => formatter.write_str(&self.args_repr()),
        }
    }
}

/// The line that ends a traceback, which an exception nothing catches prints.
impl ::std::fmt::Debug for SmeltPyException {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        let text = self.to_string();
        formatter.write_str(self.type_name())?;
        if text.is_empty() { Ok(()) } else { write!(formatter, ": {text}") }
    }
}

impl ::std::error::Error for SmeltPyException {}

/// Two exceptions are equal when they are one object, as Python has it.
impl PartialEq for SmeltPyException {
    fn eq(&self, other: &Self) -> bool {
        match (&self.instance, &other.instance) {
            (Some(one), Some(other)) => ::std::ptr::addr_eq(::std::rc::Rc::as_ptr(one), ::std::rc::Rc::as_ptr(other)),
            (None, None) => ::std::rc::Rc::ptr_eq(&self.args, &other.args),
            _ => false,
        }
    }
}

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
