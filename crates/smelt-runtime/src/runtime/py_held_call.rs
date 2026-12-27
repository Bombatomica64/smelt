// The calls of a Python function value whose argument count only the run tells
// (`f(*xs, **extra)` where `f` is a parameter, a field, an item of a list).
//
// The type of the value says how many arguments the calls it describes pass.
// What the function does with another number is its own: it has defaults, or
// CPython's error names what is missing. The code that makes the value notes,
// on its identity, a second function that takes the arguments packed and binds
// them as a call of the function by its name does. An adapter between two
// callable types shares the identity, and so the note.

// @smelt:item smelt_py_call_held when py_held_call
/// A function that takes its arguments packed.
#[allow(dead_code)]
type SmeltPyPackedCall<R> = ::std::rc::Rc<dyn Fn(SmeltList<SmeltPyValue>, SmeltRecord<String, SmeltPyValue>) -> Result<R, Box<dyn ::std::error::Error>>>;

/// How a call of a function value binds its arguments.
#[derive(Clone)]
#[allow(dead_code)]
struct SmeltPyDescribed {
    //~ The function as the error of a repeated keyword names it.
    callee: &'static str,
    //~ A `SmeltPyPackedCall`: what the function answers is held as a dynamic
    //~ value, or in a tuple when that has no such form (a future).
    call: ::std::rc::Rc<dyn ::std::any::Any>,
}

/// Note on `function` that `whole` calls it with packed arguments.
//~
//~ The note lives as long as the identity, so it does not keep `function`.
#[allow(dead_code)]
fn smelt_py_describe_function<F: ?Sized + 'static, R: 'static>(callee: &'static str, function: &::std::rc::Rc<F>, whole: impl Fn(::std::rc::Rc<F>, SmeltList<SmeltPyValue>, SmeltRecord<String, SmeltPyValue>) -> Result<R, Box<dyn ::std::error::Error>> + 'static) {
    let described = ::std::rc::Rc::downgrade(function);
    let call: SmeltPyPackedCall<R> = ::std::rc::Rc::new(move |items, names| described.upgrade().map_or_else(|| Err(smelt_py_call_error("the function is gone")), |function| whole(function, items, names)));
    *smelt_canonical_function_identity(function).0.described.borrow_mut() = Some(SmeltPyDescribed { callee, call: ::std::rc::Rc::new(call) });
}

/// The noted call of the function `identity` names, when it answers an `R`.
#[allow(dead_code)]
fn smelt_py_described_call<R: 'static>(identity: &SmeltFunctionIdentity) -> Option<SmeltPyPackedCall<R>> {
    identity.0.described.borrow().as_ref().and_then(|described| described.call.downcast_ref::<SmeltPyPackedCall<R>>().cloned())
}

/// `function(*items, **names[0], **names[1])`.
#[allow(dead_code)]
fn smelt_py_call_held<F: ?Sized + 'static, R: 'static>(function: &::std::rc::Rc<F>, items: &SmeltList<SmeltPyValue>, names: &SmeltList<SmeltRecord<String, SmeltPyValue>>, otherwise: impl Fn(::std::rc::Rc<F>, SmeltList<SmeltPyValue>, SmeltRecord<String, SmeltPyValue>) -> Result<R, Box<dyn ::std::error::Error>>) -> Result<R, Box<dyn ::std::error::Error>> {
    let identity = smelt_canonical_function_identity(function);
    let passed: SmeltRecord<String, SmeltPyValue> = SmeltRecord::new();
    for group in names.borrow().iter() {
        for (name, value) in group.iter() {
            if passed.contains_key(&name) {
                let callee = identity.0.described.borrow().as_ref().map_or("function", |described| described.callee);
                return Err(smelt_py_call_error(&format!("{callee}() got multiple values for keyword argument '{name}'")));
            }
            passed.insert(name, value);
        }
    }
    match smelt_py_described_call::<R>(&identity) {
        Some(call) => call(items.clone(), passed),
        None => otherwise(function.clone(), items.clone(), passed),
    }
}

// @smelt:item-end
