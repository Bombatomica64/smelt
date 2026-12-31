// Runtime model of `Array.prototype` / `String.prototype` methods on erased values.
//
// **Dynamic boundary.** Everything here operates on `SmeltUnknown` because it
// runs exactly where the static shape is gone: a method call whose receiver is
// typed `any` (or is a property read off one, a type parameter, an erased
// class) is lowered as a property read through `smelt_get_unknown_field`
// followed by the erased call ABI. Which prototype answers the read is decided
// by the receiver's RUNTIME tag, as JavaScript's own property lookup decides
// it, so no concrete type, generated union or scoped generic can stand in for
// the receiver at the emit site: the same `value.slice(1)` is a list slice for
// one caller and a string slice for the next. A statically typed receiver
// never reaches this module — typed lists and strings lower to their own
// typed operations before codegen ever sees an erased read (see
// `emitter/place.rs`, whose erased-read arm is gated on the receiver's type).
//
// What the module emits:
//
// * `smelt_unbound_prototype_method` -- the member READ: a method name from
//   the shared tables in [`smelt_stdlib::erased_prototype_methods`] (or the
//   number formatting methods) becomes that method's one UNBOUND function,
//   anything else is `None` (so the caller falls back to `undefined`). The
//   function takes its receiver from the call through the `this` channel, as
//   JavaScript does, so a detached `const m = arr.map; m(f)` throws while
//   `arr.map(f)`, `m.call(arr, f)` and `m.bind(arr)` work; an erased array's
//   handle shares its storage, so `push`/`sort`/`splice` mutate the
//   receiver exactly as JavaScript does.
// * `smelt_array_prototype_apply` / `smelt_string_prototype_apply` — the
//   member CALL, one arm per method, with JavaScript's argument rules:
//   callbacks receive `(element, index, array)` (`reduce` receives the
//   accumulator first), relative positions count from the end, a missing
//   callback throws `TypeError: undefined is not a function`, and an empty
//   `reduce` without an initial value throws its `TypeError`.
// * the small coercion helpers those arms share (`ToBoolean`,
//   `ToIntegerOrInfinity`, `ToString`, position clamping) and the `TypeError`
//   thrower the erased call ABI also uses for a non-callable callee
//   (`smelt_throw_not_callable`).
//
// Two deliberate simplifications, both documented at their arms: an Array
// method called on an array-LIKE receiver works on a copy (a mutating method
// does not write back to the object), and string positions count Unicode
// scalar values, the same unit every other erased string operation in the
// prelude (`length`, indexing) already uses.

// Write a block of generated Rust source one line at a time.
//
// The generated helpers are kept as readable multi-line Rust text in this
// module (rather than one `writer.line` per statement) so the emitted code
// can be reviewed as the Rust it is.
// @smelt:item SmeltDynCallable when unknown
/// The callable an erased value holds: a function, or a callable object's `__smelt_call`.
type SmeltDynCallable = ::std::rc::Rc<dyn Fn(Vec<SmeltUnknown>) -> Result<SmeltUnknown, Box<dyn std::error::Error>>>;

/// JavaScript `ToBoolean` of an erased value.
fn smelt_erased_truthy(value: &SmeltUnknown) -> bool {
    match value {
        SmeltUnknown::Null | SmeltUnknown::Undefined => false,
        SmeltUnknown::Bool(value) => *value,
        SmeltUnknown::Number(value) => *value != 0.0 && !value.is_nan(),
        SmeltUnknown::String(value) => !value.is_empty(),
        // @smelt:if bigint
        SmeltUnknown::BigInt(value) => !::num_traits::Zero::is_zero(value),
        // @smelt:end
        // @smelt:if py_value
        SmeltUnknown::Python(value) => value.truthy(),
        // @smelt:end
        _ => true,
    }
}

/// JavaScript `ToIntegerOrInfinity` of an erased argument (`NaN` and `undefined` are `0`).
fn smelt_erased_integer(value: &SmeltUnknown) -> f64 {
    let number = smelt_unknown_to_number(value);
    if number.is_nan() { 0.0 } else { number.trunc() }
}

/// A RELATIVE position argument (`slice`, `splice`, `fill`): negative counts from the end.
//~
//~ A missing or `undefined` argument takes `default`; the result is clamped to `0..=len`.
fn smelt_erased_relative_position(value: Option<&SmeltUnknown>, len: usize, default: usize) -> usize {
    match value {
        None | Some(SmeltUnknown::Undefined) => default,
        Some(value) => {
            let relative = smelt_erased_integer(value);
            let len = len as f64;
            (if relative < 0.0 { (len + relative).max(0.0) } else { relative.min(len) }) as usize
        }
    }
}

/// A CLAMPED position argument (`substring`, `startsWith`, string `indexOf`): negatives are `0`.
//~
//~ A missing or `undefined` argument takes `default`; the result is clamped to `0..=len`.
fn smelt_erased_clamped_position(value: Option<&SmeltUnknown>, len: usize, default: usize) -> usize {
    match value {
        None | Some(SmeltUnknown::Undefined) => default,
        Some(value) => smelt_erased_integer(value).clamp(0.0, len as f64) as usize,
    }
}

/// The in-range index `at(index)` selects, or `None` when it falls outside `0..len`.
fn smelt_erased_at_index(value: Option<&SmeltUnknown>, len: usize) -> Option<usize> {
    let relative = value.map_or(0.0, smelt_erased_integer);
    let index = if relative < 0.0 { len as f64 + relative } else { relative };
    (index >= 0.0 && index < len as f64).then_some(index as usize)
}

/// `Number.isNaN`/`isFinite`/`isInteger`/`isSafeInteger` of an erased value:
/// whether it is a Number whose value passes `test`. These predicates never
/// coerce, so a string, `null` or any other tag answers `false`.
#[allow(dead_code)]
fn smelt_erased_number_is(value: &SmeltUnknown, test: impl FnOnce(f64) -> bool) -> bool {
    matches!(value, SmeltUnknown::Number(number) if test(*number))
}

/// JavaScript `ToString` of an erased value; an array joins its elements with `,`.
fn smelt_erased_to_js_string(value: &SmeltUnknown) -> JsString {
    match value {
        SmeltUnknown::String(text) => text.clone(),
        SmeltUnknown::Array(values) => JsString::join(values.iter().map(|item| match item { SmeltUnknown::Null | SmeltUnknown::Undefined => JsString::new(), other => smelt_erased_to_js_string(&other) }), JsString::from(",")),
        SmeltUnknown::Object(object) => JsString::from(smelt_erased_object_to_string(object)),
        other => JsString::from(other.to_string()),
    }
}

// @smelt:if object_to_primitive
/// JavaScript `ToPrimitive` of an object under `hint` (`string`, `number` or
/// `default`): the primitive its own `[Symbol.toPrimitive]`, `toString` or
/// `valueOf` answers, called with the object as `this`. Own members come
/// before inherited ones. `None` when the inherited `toString` is what
/// answers, which the caller spells.
fn smelt_object_to_primitive(object: &SmeltObject, hint: &str) -> Option<SmeltUnknown> {
    let member = |name: &str| object.get(name).or_else(|| object.get(&format!("__smelt_proto:{name}"))).or_else(|| object.get(&format!("__smelt_method:{name}"))).map(|value| smelt_resolve_accessor(value, || SmeltUnknown::Object(object.clone()))).filter(|value| !matches!(value, SmeltUnknown::Undefined));
    let call = |method: &SmeltUnknown, args: Vec<SmeltUnknown>| {
        let method = smelt_erased_callable(method)?;
// @smelt:end
// @smelt:if object_to_primitive & this_channel
        let _smelt_this_guard = smelt_push_this(SmeltUnknown::Object(object.clone()));
// @smelt:end
// @smelt:if object_to_primitive
        let answer = smelt_erased_invoke(&method, args);
        (!matches!(answer, SmeltUnknown::Object(_) | SmeltUnknown::Array(_) | SmeltUnknown::Function(_) | SmeltUnknown::Promise(_))).then_some(answer)
    };
    let no_primitive = || -> ! { smelt_panic_throw(smelt_prototype_type_error("Cannot convert object to primitive value".to_owned())) };
    if let Some(method) = member("__smelt_symbol_to_primitive").filter(|value| !matches!(value, SmeltUnknown::Null)) {
        return Some(call(&method, Vec::from([SmeltUnknown::String(hint.into())])).unwrap_or_else(|| no_primitive()));
    }
    for name in if hint == "string" { ["toString", "valueOf"] } else { ["valueOf", "toString"] } {
        match member(name) {
            Some(method) => if let Some(answer) = call(&method, Vec::new()) { return Some(answer); },
            None if name == "toString" => return None,
// @smelt:end
// @smelt:if object_to_primitive & boxed_primitives
            None if let Some(primitive) = smelt_boxed_primitive(object) => return Some(primitive),
// @smelt:end
// @smelt:if object_to_primitive
            None => {}
        }
    }
    no_primitive()
}

/// `ToPrimitive` of an erased value: an object that converts itself is the
/// primitive it answers, any other value is unchanged.
#[allow(dead_code)]
fn smelt_erased_to_primitive(value: SmeltUnknown, hint: &str) -> SmeltUnknown {
    match &value {
        SmeltUnknown::Object(object) => smelt_object_to_primitive(object, hint).unwrap_or(value),
        _ => value,
    }
}

// @smelt:end
/// JavaScript `ToString` of an erased object: the string of the primitive it
/// converts itself to, the text of an error (`name: message`, or the half that
/// is not empty), or its tag (`[object Object]`).
//~
//~ A `String`, `Number` or `Boolean` object has the text of its primitive.
//~
//~ An error is a record carrying the `__smelt_error` class marker. Its own
//~ `name` field wins over the marker's class name, so `new TypeError('m')` is
//~ `TypeError: m`.
//~
//~ `object_to_primitive` holds when an object of the program declares a
//~ converting member (`Mir::objects_convert_themselves`).
#[allow(dead_code)]
fn smelt_erased_object_to_string(object: &SmeltObject) -> String {
// @smelt:if object_to_primitive
    if let Some(primitive) = smelt_object_to_primitive(object, "string") {
        if matches!(primitive, SmeltUnknown::Symbol(_)) { smelt_panic_throw(smelt_prototype_type_error("Cannot convert a Symbol value to a string".to_owned())); }
        return smelt_erased_to_js_string(&primitive).to_string();
    }
// @smelt:end
    if let Some(class) = object.get("__smelt_error") {
        let name = match (object.get("name"), class) {
            (Some(SmeltUnknown::String(name)), _) | (_, SmeltUnknown::String(name)) => name.to_string(),
            _ => "Error".to_owned(),
        };
        let message = match object.get("message") { Some(SmeltUnknown::String(message)) => message.to_string(), _ => String::new() };
        return if message.is_empty() { name } else if name.is_empty() { message } else { format!("{name}: {message}") };
    }
// @smelt:if date_timezone_context
    if let Some(text) = smelt_erased_zoned_date_to_string(object) { return text; }
// @smelt:end
// @smelt:if boxed_primitives
    if let Some(primitive) = smelt_boxed_primitive(object) { return smelt_erased_to_js_string(&primitive).to_string(); }
// @smelt:end
    smelt_object_to_string_tag(&SmeltUnknown::Object(object.clone()))
}

/// The callable an erased value holds, if it is one.
fn smelt_erased_callable(value: &SmeltUnknown) -> Option<SmeltDynCallable> {
    match value {
        SmeltUnknown::Function(function) => Some(function.clone()),
        SmeltUnknown::Object(object) => match object.get("__smelt_call") { Some(SmeltUnknown::Function(function)) => Some(function), _ => None },
        _ => None,
    }
}

/// The callback argument of an iteration method, or JavaScript's `TypeError` when it is not callable.
fn smelt_erased_callback(value: Option<&SmeltUnknown>) -> SmeltDynCallable {
    let value = value.map_or(SmeltUnknown::Undefined, SmeltUnknown::clone);
    match smelt_erased_callable(&value) {
        Some(function) => function,
        None => smelt_throw_not_callable(&match &value { SmeltUnknown::Object(_) => "#<Object>".to_owned(), other => smelt_erased_to_js_string(other).to_string_lossy() }),
    }
}

/// Invoke an erased callable, re-raising what it throws.
fn smelt_erased_invoke(function: &SmeltDynCallable, args: Vec<SmeltUnknown>) -> SmeltUnknown {
    (function)(args).unwrap_or_else(|error| smelt_panic_throw(error))
}

/// Call an erased value, re-raising what it throws; one that holds no function
/// throws JavaScript's `TypeError: <name> is not a function`.
#[allow(dead_code)]
fn smelt_call_erased(callee: SmeltUnknown, args: Vec<SmeltUnknown>, name: &str) -> SmeltUnknown {
    let function = match callee {
        SmeltUnknown::Function(function) => Some(function),
        holder => smelt_erased_callable(&holder),
    };
    match function {
        Some(function) => smelt_erased_invoke(&function, args),
        None => smelt_throw_not_callable(name),
    }
}

//~ Emit the method-name tables, rendered from the shared stdlib registry.
//~
//~ The frontend's ambiguity rule and this lookup read the same rows, so a
//~ method is dispatched at run time exactly when the frontend defers it.
/// `Array.prototype` methods an erased array answers (see `smelt_array_prototype_apply`).
const SMELT_ERASED_ARRAY_METHODS: [&str; 37] = ["map", "filter", "forEach", "reduce", "reduceRight", "some", "every", "find", "findIndex", "findLast", "findLastIndex", "includes", "indexOf", "lastIndexOf", "join", "slice", "concat", "at", "flat", "flatMap", "push", "pop", "shift", "unshift", "splice", "reverse", "sort", "fill", "copyWithin", "toReversed", "toSorted", "toSpliced", "with", "keys", "values", "entries", "toString"];
/// `String.prototype` methods an erased string answers (see `smelt_string_prototype_apply`).
const SMELT_ERASED_STRING_METHODS: [&str; 21] = ["at", "charAt", "charCodeAt", "codePointAt", "concat", "endsWith", "includes", "indexOf", "lastIndexOf", "padEnd", "padStart", "repeat", "slice", "startsWith", "substring", "toLowerCase", "toUpperCase", "trim", "trimEnd", "trimStart", "toString"];
/// `Number.prototype` methods an erased number answers (see `smelt_prototype_method_apply`).
const SMELT_ERASED_NUMBER_METHODS: [&str; 5] = ["toFixed", "toPrecision", "toExponential", "toString", "valueOf"];

/// The builtin prototype an erased method read resolves on.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum SmeltPrototypeFamily { Array, String, Number }

impl SmeltPrototypeFamily {
    /// The constructor name JavaScript spells the family's `TypeError`s with.
    const fn name(self) -> &'static str { match self { Self::Array => "Array", Self::String => "String", Self::Number => "Number" } }
}

//~ `Function.prototype.length` of the modeled prototype methods, as Node
//~ reports them: one declared parameter unless listed here.
/// The `length` of `family.prototype[name]`.
fn smelt_prototype_method_length(family: SmeltPrototypeFamily, name: &str) -> f64 {
    match (family, name) {
        (_, "slice" | "splice" | "substring" | "copyWithin" | "toSpliced" | "with") => 2.0,
        (SmeltPrototypeFamily::Number, "valueOf") => 0.0,
        (SmeltPrototypeFamily::Number, _) => 1.0,
        (_, "flat" | "pop" | "shift" | "reverse" | "toReversed" | "keys" | "values" | "entries" | "toString" | "toLowerCase" | "toUpperCase" | "trim" | "trimEnd" | "trimStart") => 0.0,
        _ => 1.0,
    }
}

/// `family.prototype[field]` as the UNBOUND function JavaScript's member read
/// answers; `None` when `field` is not a modeled method of the family.
//~
//~ A prototype method takes its receiver from the CALL, not from the read:
//~ `arr.map(f)` calls `Array.prototype.map` with `this = arr`, while
//~ `const m = arr.map; m(f)` calls the same function with `this =
//~ undefined` and throws. So the read answers one function per method --
//~ cached, so `a.map === b.map` holds and its `length` is registered once --
//~ and the function reads `this` from the receiver channel when called. The
//~ emitter installs that receiver at every erased call: the base object of a
//~ member call, `undefined` for a plain call (`erased_call_receiver`), and
//~ `.call`/`.apply`/`.bind` install their explicit receiver as they always
//~ have (`smelt_function_method`, `smelt_bind_this`).
//~
//~ A program with no receiver channel (no `this` read, and no erased read
//~ that could produce one of these methods -- see `Need::ThisChannel`) cannot
//~ observe the difference, and carries no channel: there the read binds
//~ `receiver`, which is what a member call would have supplied.
fn smelt_unbound_prototype_method(family: SmeltPrototypeFamily, receiver: &SmeltUnknown, field: &str) -> Option<SmeltUnknown> {
    let name: &'static str = match family {
        SmeltPrototypeFamily::Array => SMELT_ERASED_ARRAY_METHODS.into_iter().find(|name| *name == field)?,
        SmeltPrototypeFamily::String => SMELT_ERASED_STRING_METHODS.into_iter().find(|name| *name == field)?,
        SmeltPrototypeFamily::Number => SMELT_ERASED_NUMBER_METHODS.into_iter().find(|name| *name == field)?,
    };
// @smelt:if !this_channel
//=     let receiver = receiver.clone();
//=     return Some(SmeltUnknown::Function(::std::rc::Rc::new(move |args: Vec<SmeltUnknown>| smelt_prototype_method_apply(family, name, receiver.clone(), args))));
// @smelt:end
// @smelt:if this_channel
    let _ = receiver;
    thread_local! {
        static SMELT_UNBOUND_METHODS: ::std::cell::RefCell<::std::collections::HashMap<(SmeltPrototypeFamily, &'static str), SmeltUnknown>> = ::std::cell::RefCell::new(::std::collections::HashMap::new());
    }
    if let Some(method) = SMELT_UNBOUND_METHODS.with(|methods| methods.borrow().get(&(family, name)).cloned()) { return Some(method); }
    let method: SmeltDynCallable = ::std::rc::Rc::new(move |args: Vec<SmeltUnknown>| {
        let receiver = smelt_this();
        //~ The method's own callbacks are plain calls: they see `undefined`,
        //~ not the receiver this call was given.
        let _smelt_this_guard = smelt_push_this(SmeltUnknown::Undefined);
        smelt_prototype_method_apply(family, name, receiver, args)
    });
    smelt_register_function_length(&method, smelt_prototype_method_length(family, name));
    smelt_register_function_name_once(&method, name);
    let method = SmeltUnknown::Function(method);
    SMELT_UNBOUND_METHODS.with(|methods| methods.borrow_mut().insert((family, name), method.clone()));
    Some(method)
// @smelt:end
}

/// A JavaScript `TypeError` value from a prototype method called on the wrong receiver.
fn smelt_prototype_type_error(message: String) -> Box<dyn ::std::error::Error> { smelt_throw(SmeltUnknown::Object(SmeltObject::new(Vec::from([("__smelt_error".to_owned(), SmeltUnknown::String("TypeError".into())), ("message".to_owned(), SmeltUnknown::String(message.into())), ("stack".to_owned(), SmeltUnknown::Undefined), ("cause".to_owned(), SmeltUnknown::Undefined)])))) }

/// Run `family.prototype[name]` with `receiver` as its `this`.
//~
//~ The receiver rules are the spec's: an `Array` or `String` method throws
//~ for a `null`/`undefined` receiver ("called on null or undefined"), a
//~ `String` method coerces any other receiver with `ToString`, an `Array`
//~ method reads any other receiver as an array-like (a string's characters,
//~ an object's `length` and indices) -- a COPY, so a mutating method called
//~ on an array-like object does not write back -- and a `Number` method
//~ accepts only a number.
fn smelt_prototype_method_apply(family: SmeltPrototypeFamily, name: &'static str, receiver: SmeltUnknown, args: Vec<SmeltUnknown>) -> Result<SmeltUnknown, Box<dyn ::std::error::Error>> {
    let nullish = || smelt_prototype_type_error(format!("{}.prototype.{name} called on null or undefined", family.name()));
    //~ A `Number` method also accepts a `Number` wrapper object, by its value.
    let receiver = if family == SmeltPrototypeFamily::Number { smelt_unbox_primitive(receiver) } else { receiver };
    match (family, receiver) {
        (SmeltPrototypeFamily::Number, SmeltUnknown::Number(value)) => {
            if name == "valueOf" { return Ok(SmeltUnknown::Number(value)); }
            let argument = args.first().filter(|argument| !matches!(argument, SmeltUnknown::Undefined)).map(smelt_unknown_to_number);
            smelt_number_format_checked(name, value, argument).map(|text| SmeltUnknown::String(text.into())).map_err(smelt_number_range_error)
        }
        (SmeltPrototypeFamily::Number, _) => Err(smelt_prototype_type_error(format!("Number.prototype.{name} requires that 'this' be a Number"))),
        (_, SmeltUnknown::Null | SmeltUnknown::Undefined) => Err(nullish()),
        (SmeltPrototypeFamily::String, SmeltUnknown::String(text)) => Ok(smelt_string_prototype_apply(&text, name, args)),
        (SmeltPrototypeFamily::String, other) => Ok(smelt_string_prototype_apply(smelt_erased_to_js_string(&other), name, args)),
        (SmeltPrototypeFamily::Array, SmeltUnknown::Array(values)) => Ok(smelt_array_prototype_apply(&values, name, args)),
        (SmeltPrototypeFamily::Array, other) => {
            let items: Vec<SmeltUnknown> = match &other {
                SmeltUnknown::String(text) => (0..text.len()).filter_map(|index| text.char_at(index).map(SmeltUnknown::String)).collect(),
                SmeltUnknown::Object(_) => {
                    let length = smelt_erased_integer(&smelt_get_unknown_field(&other, "length")).max(0.0);
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    let length = length.min(f64::from(u32::MAX)) as usize;
                    (0..length).map(|index| smelt_get_unknown_field(&other, &index.to_string())).collect()
                }
                _ => Vec::new(),
            };
            Ok(smelt_array_prototype_apply(&SmeltArray::from(items), name, args))
        }
    }
}

/// Read a property off an erased string: `length`, a character index, or a `String.prototype` method.
fn smelt_get_string_field(text: &JsString, field: &str) -> SmeltUnknown {
    if field == "length" { return SmeltUnknown::Number(smelt_units_to_number(text.len())); }
    if let Some(index) = smelt_canonical_array_index(field) { return text.char_at(index as usize).map_or(SmeltUnknown::Undefined, SmeltUnknown::String); }
    smelt_unbound_prototype_method(SmeltPrototypeFamily::String, &SmeltUnknown::String(text.clone()), field).unwrap_or(SmeltUnknown::Undefined)
}

/// Flatten `items` into `out`, descending `depth` levels of nested arrays (`Array.prototype.flat`).
fn smelt_erased_flatten_into(items: Vec<SmeltUnknown>, depth: f64, out: &mut Vec<SmeltUnknown>) {
    for item in items {
        match item {
            SmeltUnknown::Array(nested) if depth >= 1.0 => smelt_erased_flatten_into(nested.into_vec(), depth - 1.0, out),
            other => out.push(other),
        }
    }
}

/// Apply `Array.prototype[name]` to an erased array receiver.
//~
//~ Iteration reads the array LIVE (`receiver.get(index)`) over the length it had
//~ when the call began, as the specification's algorithms do, so a callback that
//~ mutates the array observes the same values it would in JavaScript. Callbacks
//~ receive `(element, index, array)`.
fn smelt_array_prototype_apply(receiver: &SmeltArray, name: &str, args: Vec<SmeltUnknown>) -> SmeltUnknown {
// @smelt:if object_integrity
    smelt_guard_array_method(receiver, name, &args);
// @smelt:end
    let arg = |index: usize| args.get(index).map_or(SmeltUnknown::Undefined, SmeltUnknown::clone);
    let array = || SmeltUnknown::Array(receiver.clone());
    let len = receiver.len();
    let item = |index: usize| receiver.get(index).unwrap_or(SmeltUnknown::Undefined);
    let call = |function: &SmeltDynCallable, index: usize| smelt_erased_invoke(function, vec![item(index), SmeltUnknown::Number(index as f64), array()]);
    match name {
        "map" => { let function = smelt_erased_callback(args.first()); SmeltUnknown::Array((0..len).map(|index| call(&function, index)).collect::<Vec<_>>().into()) }
        "filter" => { let function = smelt_erased_callback(args.first()); SmeltUnknown::Array((0..len).filter_map(|index| { let value = item(index); smelt_erased_truthy(&call(&function, index)).then_some(value) }).collect::<Vec<_>>().into()) }
        "forEach" => { let function = smelt_erased_callback(args.first()); for index in 0..len { call(&function, index); } SmeltUnknown::Undefined }
        "some" => { let function = smelt_erased_callback(args.first()); SmeltUnknown::Bool((0..len).any(|index| smelt_erased_truthy(&call(&function, index)))) }
        "every" => { let function = smelt_erased_callback(args.first()); SmeltUnknown::Bool((0..len).all(|index| smelt_erased_truthy(&call(&function, index)))) }
        "find" | "findIndex" | "findLast" | "findLastIndex" => {
            let function = smelt_erased_callback(args.first());
            let from_end = name.starts_with("findLast");
            let mut indices: Box<dyn Iterator<Item = usize>> = if from_end { Box::new((0..len).rev()) } else { Box::new(0..len) };
            let found = indices.find(|index| smelt_erased_truthy(&call(&function, *index)));
            if name.ends_with("Index") { SmeltUnknown::Number(found.map_or(-1.0, |index| index as f64)) } else { found.map_or(SmeltUnknown::Undefined, item) }
        }
        "reduce" | "reduceRight" => {
            let function = smelt_erased_callback(args.first());
            let mut indices: Box<dyn Iterator<Item = usize>> = if name == "reduceRight" { Box::new((0..len).rev()) } else { Box::new(0..len) };
            let mut accumulator = if args.len() >= 2 { arg(1) } else { match indices.next() { Some(index) => item(index), None => smelt_throw_builtin_error("TypeError", "Reduce of empty array with no initial value".to_owned()) } };
            for index in indices { accumulator = smelt_erased_invoke(&function, vec![accumulator, item(index), SmeltUnknown::Number(index as f64), array()]); }
            accumulator
        }
        "includes" => { let needle = arg(0); let start = smelt_erased_relative_position(args.get(1), len, 0); SmeltUnknown::Bool((start..len).any(|index| item(index).same_key(&needle))) }
        "indexOf" => { let needle = arg(0); let start = smelt_erased_relative_position(args.get(1), len, 0); SmeltUnknown::Number((start..len).find(|index| item(*index).js_strict_eq(&needle)).map_or(-1.0, |index| index as f64)) }
        "lastIndexOf" => {
            let needle = arg(0);
            let last = match args.get(1) { None => len as f64 - 1.0, Some(value) => { let from = smelt_erased_integer(value); if from < 0.0 { len as f64 + from } else { from.min(len as f64 - 1.0) } } };
            if last < 0.0 { SmeltUnknown::Number(-1.0) } else { SmeltUnknown::Number((0..=last as usize).rev().find(|index| item(*index).js_strict_eq(&needle)).map_or(-1.0, |index| index as f64)) }
        }
        "join" | "toString" => {
            let separator = match args.first() { Some(value) if name == "join" && !matches!(value, SmeltUnknown::Undefined) => smelt_erased_to_js_string(value), _ => JsString::from(",") };
            SmeltUnknown::String(JsString::join((0..len).map(|index| match item(index) { SmeltUnknown::Null | SmeltUnknown::Undefined => JsString::new(), other => smelt_erased_to_js_string(&other) }), &separator))
        }
        "slice" => { let start = smelt_erased_relative_position(args.first(), len, 0); let end = smelt_erased_relative_position(args.get(1), len, len); SmeltUnknown::Array((start..end.max(start)).map(item).collect::<Vec<_>>().into()) }
        "concat" => { let mut result = receiver.clone().into_vec(); for argument in args { match argument { SmeltUnknown::Array(items) => result.extend(items.into_vec()), other => result.push(other) } } SmeltUnknown::Array(result.into()) }
        "at" => smelt_erased_at_index(args.first(), len).map_or(SmeltUnknown::Undefined, item),
        "flat" => { let depth = match args.first() { None | Some(SmeltUnknown::Undefined) => 1.0, Some(value) => smelt_erased_integer(value) }; let mut out = Vec::new(); smelt_erased_flatten_into(receiver.clone().into_vec(), depth, &mut out); SmeltUnknown::Array(out.into()) }
        "flatMap" => { let function = smelt_erased_callback(args.first()); let mapped = (0..len).map(|index| call(&function, index)).collect::<Vec<_>>(); let mut out = Vec::new(); smelt_erased_flatten_into(mapped, 1.0, &mut out); SmeltUnknown::Array(out.into()) }
        "push" => { for argument in args { receiver.push(argument); } SmeltUnknown::Number(receiver.len() as f64) }
        //~ Every mutator goes through the array's own operations, which reach
        //~ the typed list behind a live view (`SmeltLiveList`) as well.
        "pop" => { let end = receiver.len(); if end == 0 { SmeltUnknown::Undefined } else { receiver.splice(end - 1, 1, Vec::new()).pop().unwrap_or(SmeltUnknown::Undefined) } }
        "shift" => { if receiver.is_empty() { SmeltUnknown::Undefined } else { receiver.splice(0, 1, Vec::new()).pop().unwrap_or(SmeltUnknown::Undefined) } }
        "unshift" => { receiver.splice(0, 0, args); SmeltUnknown::Number(receiver.len() as f64) }
        "splice" => {
            let start = smelt_erased_relative_position(args.first(), len, 0);
            let delete_count = match args.len() { 0 => 0, 1 => len - start, _ => { let count = smelt_erased_integer(&arg(1)); if count > 0.0 { (count as usize).min(len - start) } else { 0 } } };
            let removed = receiver.splice(start, delete_count, args.into_iter().skip(2).collect());
            SmeltUnknown::Array(removed.into())
        }
        "reverse" => { let mut values = receiver.clone().into_vec(); values.reverse(); receiver.replace_all(values); array() }
        "sort" => {
            let compare = match args.first() { None | Some(SmeltUnknown::Undefined) => None, Some(value) => match smelt_erased_callable(value) { Some(function) => Some(function), None => smelt_throw_builtin_error("TypeError", "The comparison function must be either a function or undefined".to_owned()) } };
            //~ Sort a snapshot: the comparator is user code and may read the
            //~ array, so no borrow of the storage may be held across it.
            let (mut defined, undefined): (Vec<SmeltUnknown>, Vec<SmeltUnknown>) = receiver.clone().into_vec().into_iter().partition(|value| !matches!(value, SmeltUnknown::Undefined));
            defined.sort_by(|left, right| match &compare {
                Some(function) => { let order = smelt_unknown_to_number(&smelt_erased_invoke(function, vec![left.clone(), right.clone()])); if order < 0.0 { ::std::cmp::Ordering::Less } else if order > 0.0 { ::std::cmp::Ordering::Greater } else { ::std::cmp::Ordering::Equal } }
                None => smelt_erased_to_js_string(left).cmp(&smelt_erased_to_js_string(right)),
            });
            defined.extend(undefined);
            receiver.replace_all(defined);
            array()
        }
        "fill" => { let value = arg(0); let start = smelt_erased_relative_position(args.get(1), len, 0); let end = smelt_erased_relative_position(args.get(2), len, len); for index in start..end { receiver.set_index(index, value.clone()); } array() }
        "copyWithin" => {
            let (target, start, end) = (smelt_erased_relative_position(args.first(), len, 0), smelt_erased_relative_position(args.get(1), len, 0), smelt_erased_relative_position(args.get(2), len, len));
            let moved = (start..end.max(start)).take(len - target).map(item).collect::<Vec<_>>();
            for (index, value) in (target..).zip(moved) { receiver.set_index(index, value); }
            array()
        }
        //~ A changed copy: the change is made to a new array.
        "toReversed" | "toSorted" | "toSpliced" => {
            let copy = SmeltArray::from(receiver.clone().into_vec());
            let change = match name { "toReversed" => "reverse", "toSorted" => "sort", _ => "splice" };
            smelt_array_prototype_apply(&copy, change, args);
            SmeltUnknown::Array(copy)
        }
        "with" => {
            let Some(index) = smelt_erased_at_index(args.first(), len) else { smelt_throw_builtin_error("RangeError", format!("Invalid index : {}", smelt_number_to_string(smelt_erased_integer(&arg(0))))) };
            let copy = SmeltArray::from(receiver.clone().into_vec());
            copy.set_index(index, arg(1));
            SmeltUnknown::Array(copy)
        }
        "keys" | "values" | "entries" => smelt_erased_array_iterator(receiver.clone(), if name == "keys" { 0 } else if name == "values" { 1 } else { 2 }),
        _ => SmeltUnknown::Undefined,
    }
}

/// A live JavaScript array iterator over an erased array.
//~
//~ `kind` selects what each step yields: `0` the index (`keys`), `1` the element
//~ (`values`), `2` an `[index, element]` pair (`entries`). The iterator obeys the
//~ protocol the erased runtime drives (`next()` returning `{ value, done }`, see
//~ `smelt_unknown_iterator_items`) and is itself iterable through
//~ `__smelt_symbol_iterator`, so `for...of`, spread and `Array.from` accept it.
//~ It reads the array live and, once done, stays done, as JavaScript's does.
fn smelt_erased_array_iterator(receiver: SmeltArray, kind: u8) -> SmeltUnknown {
    let position = ::std::rc::Rc::new(::std::cell::Cell::new(0_usize));
    let next: SmeltDynCallable = ::std::rc::Rc::new(move |_args: Vec<SmeltUnknown>| {
        let index = position.get();
        let step = if index < receiver.len() {
            position.set(index + 1);
            let element = receiver.get(index).unwrap_or(SmeltUnknown::Undefined);
            let value = match kind { 0 => SmeltUnknown::Number(index as f64), 1 => element, _ => SmeltUnknown::Array(vec![SmeltUnknown::Number(index as f64), element].into()) };
            vec![("value".to_owned(), value), ("done".to_owned(), SmeltUnknown::Bool(false))]
        } else {
            position.set(usize::MAX);
            vec![("value".to_owned(), SmeltUnknown::Undefined), ("done".to_owned(), SmeltUnknown::Bool(true))]
        };
        Ok(SmeltUnknown::Object(SmeltObject::new(step)))
    });
    let iterable_next = next.clone();
    let iterator: SmeltDynCallable = ::std::rc::Rc::new(move |_args: Vec<SmeltUnknown>| Ok(SmeltUnknown::Object(SmeltObject::new(vec![("next".to_owned(), SmeltUnknown::Function(iterable_next.clone()))]))));
    SmeltUnknown::Object(SmeltObject::new(vec![("next".to_owned(), SmeltUnknown::Function(next)), ("__smelt_symbol_iterator".to_owned(), SmeltUnknown::Function(iterator))]))
}

/// Pad `text` to `target` code units with repetitions of `fill` (`padStart`/`padEnd`).
fn smelt_erased_padding(len: usize, target: f64, fill: impl SmeltJsText) -> JsString {
    let fill = fill.as_js_str();
    let target_units = smelt_units_from_number(target);
    if fill.is_empty() || target_units <= len { return JsString::new(); }
    let needed = target_units - len;
    fill.repeat(needed.div_ceil(fill.len())).slice(0, needed)
}

/// The code unit index an erased `charAt`-style argument names in a string of
/// `len` units: `None` when it is negative or past the end.
fn smelt_erased_unit_index(value: &SmeltUnknown, len: usize) -> Option<usize> {
    let index = smelt_erased_integer(value);
    if index < 0.0 { return None; }
    Some(smelt_units_from_number(index)).filter(|unit| *unit < len)
}

/// Apply `String.prototype[name]` to an erased string receiver.
//~
//~ Positions count UTF-16 code units, as JavaScript's do.
fn smelt_string_prototype_apply(text: impl SmeltJsText, name: &str, args: Vec<SmeltUnknown>) -> SmeltUnknown {
    let text = text.as_js_str();
    let arg = |index: usize| args.get(index).map_or(SmeltUnknown::Undefined, SmeltUnknown::clone);
    let arg_text = |index: usize| smelt_erased_to_js_string(&arg(index));
    let len = text.len();
    let string = SmeltUnknown::String;
    match name {
        "at" => smelt_erased_at_index(args.first(), len).map_or(SmeltUnknown::Undefined, |index| string(text.slice(index, index + 1))),
        "charAt" => string(smelt_erased_unit_index(&arg(0), len).map_or_else(JsString::new, |index| text.slice(index, index + 1))),
        "charCodeAt" | "codePointAt" => smelt_erased_unit_index(&arg(0), len).map_or_else(
            || if name == "charCodeAt" { SmeltUnknown::Number(f64::NAN) } else { SmeltUnknown::Undefined },
            |index| { let code = if name == "charCodeAt" { text.unit_at(index).map_or(0, u32::from) } else { text.code_point_at(index).unwrap_or(0) }; SmeltUnknown::Number(f64::from(code)) },
        ),
        "concat" => { let mut result = text.to_js_string(); for argument in &args { result.push_str(smelt_erased_to_js_string(argument)); } string(result) }
        "includes" | "indexOf" => { let needle = arg_text(0); let from = smelt_erased_clamped_position(args.get(1), len, 0); let found = text.index_of(&needle, from); if name == "includes" { SmeltUnknown::Bool(found.is_some()) } else { SmeltUnknown::Number(found.map_or(-1.0, smelt_units_to_number)) } }
        "lastIndexOf" => {
            let needle = arg_text(0);
            let from = match args.get(1) { None | Some(SmeltUnknown::Undefined) => len, Some(value) => { let number = smelt_unknown_to_number(value); if number.is_nan() { len } else { smelt_units_from_number(number).min(len) } } };
            SmeltUnknown::Number(text.last_index_of(&needle, from).map_or(-1.0, smelt_units_to_number))
        }
        "startsWith" => { let needle = arg_text(0); let start = smelt_erased_clamped_position(args.get(1), len, 0); SmeltUnknown::Bool(text.sub(start, len).starts_with(&needle)) }
        "endsWith" => { let needle = arg_text(0); let end = smelt_erased_clamped_position(args.get(1), len, len); SmeltUnknown::Bool(text.sub(0, end).ends_with(&needle)) }
        "padStart" | "padEnd" => {
            let fill = match args.get(1) { None | Some(SmeltUnknown::Undefined) => JsString::from(" "), Some(value) => smelt_erased_to_js_string(value) };
            let padding = smelt_erased_padding(len, smelt_erased_integer(&arg(0)), &fill);
            string(if name == "padStart" { padding + text } else { text.to_js_string() + &padding })
        }
        "repeat" => { let count = smelt_erased_integer(&arg(0)); if count < 0.0 || count.is_infinite() { smelt_throw_builtin_error("RangeError", format!("Invalid count value: {}", smelt_erased_to_js_string(&arg(0)))) } string(text.repeat(count as usize)) }
        "slice" => { let start = smelt_erased_relative_position(args.first(), len, 0); let end = smelt_erased_relative_position(args.get(1), len, len); string(text.slice(start, end)) }
        "substring" => { let start = smelt_erased_clamped_position(args.first(), len, 0); let end = smelt_erased_clamped_position(args.get(1), len, len); string(text.slice(start.min(end), start.max(end))) }
        "toLowerCase" => string(text.to_lower_case()),
        "toUpperCase" => string(text.to_upper_case()),
        "trim" => string(text.trim().to_js_string()),
        "trimStart" => string(text.trim_start().to_js_string()),
        "trimEnd" => string(text.trim_end().to_js_string()),
        "toString" => string(text.to_js_string()),
        _ => SmeltUnknown::Undefined,
    }
}

//~ Emit the `TypeError` thrower shared by the method arms and the call ABI.
//~
//~ The thrown value is the same erased `TypeError` record
//~ `new TypeError(message)` builds (see `thrown::error_payload_record_expr`),
//~ so a `catch` sees `e instanceof TypeError` and `e.message` exactly as for a
//~ source-level throw.
/// Throw a JavaScript error of builtin class `class` through the error channel.
fn smelt_throw_builtin_error(class: &str, message: String) -> ! { smelt_panic_throw(smelt_throw(SmeltUnknown::Object(SmeltObject::new(Vec::from([("__smelt_error".to_owned(), SmeltUnknown::String(class.into())), ("message".to_owned(), SmeltUnknown::String(message.into())), ("stack".to_owned(), SmeltUnknown::Undefined), ("cause".to_owned(), SmeltUnknown::Undefined)]))))) }
/// Throw JavaScript's `TypeError: <callee> is not a function`.
//~
//~ `callee` is the source spelling of what was called (`x.map`), as V8 words it.
fn smelt_throw_not_callable(callee: &str) -> ! { smelt_throw_builtin_error("TypeError", format!("{callee} is not a function")) }
/// Throw JavaScript's `TypeError` for a call of a value that holds no function,
/// where the source spelling of the callee is not known.
fn smelt_value_not_callable() -> ! { smelt_throw_not_callable("value") }
//~ The member `key` of an erased object as a record conversion reads it, the
//~ way a JavaScript property read does: the own property (an accessor is run),
//~ else the prototype members, else a host object's modelled members. `None`
//~ when the read answers `undefined`, so an absent property and a present
//~ `undefined` are the same to the conversion, as they are to a reader.
//~ An absent key of an object holding no runtime marker (no proxy, host,
//~ class or prototype key) is what `smelt_get_unknown_field` answers for
//~ it: the `Object.prototype` member of that name, else `undefined`. The
//~ conversion of a lazy result reads every optional field, most absent, and
//~ that read re-looked the key up and re-probed the markers per field.
fn smelt_erased_member(object: &SmeltObject, key: &str) -> Option<SmeltUnknown> { match object.get(key) { Some(SmeltUnknown::Undefined) => None, Some(SmeltUnknown::Object(accessor)) if smelt_is_accessor(&accessor) => Some(smelt_resolve_accessor(SmeltUnknown::Object(accessor), || SmeltUnknown::Object(object.clone()))), Some(value) => Some(value), None if !object.store.borrow().has_internal_keys() => match smelt_plain_object_field(None, key, || SmeltUnknown::Undefined) { SmeltUnknown::Undefined => None, value => Some(value) }, None => match smelt_get_unknown_field(&SmeltUnknown::Object(object.clone()), key) { SmeltUnknown::Undefined => None, value => Some(value) } } }
/// [`smelt_erased_member`] on a string-keyed record view of an erased object.
fn smelt_erased_record_member(record: &SmeltRecord<JsString, SmeltUnknown>, key: &str) -> Option<SmeltUnknown> { smelt_erased_member(&SmeltObject::from_unknown_record(record.clone()), key) }
/// The placeholder an erased class view holds for a method it cannot bridge
/// (`async`, a generator, a parameter the carrier cannot rebuild).
//~ The member
//~ exists, as it does in JavaScript, so the conversion finds it and a
//~ `typeof` sees a function; only a call through the erased view fails, and it
//~ fails naming the method rather than answering a fabricated value.
fn smelt_unbridged_member(name: &'static str) -> SmeltUnknown { SmeltUnknown::Function(::std::rc::Rc::new(move |_smelt_args: Vec<SmeltUnknown>| smelt_throw_builtin_error("TypeError", format!("{name} cannot be called through an erased value")))) }
/// The call slot of a record converted from a non-callable object: a call
/// throws JavaScript's `TypeError`, as calling that object would.
fn smelt_not_callable_slot() -> SmeltUnknown { SmeltUnknown::Function(::std::rc::Rc::new(|_smelt_args: Vec<SmeltUnknown>| smelt_value_not_callable())) }
/// One step of the path a record conversion is at: a field, or a list element.
enum SmeltConvStep { Field(String), Item(usize) }
thread_local! { static SMELT_CONV_PATH: ::std::cell::RefCell<Vec<SmeltConvStep>> = const { ::std::cell::RefCell::new(Vec::new()) }; }
/// Keeps a step on the conversion path; dropping it (unwinding included) leaves the step.
struct SmeltConvFrame;
impl Drop for SmeltConvFrame { fn drop(&mut self) { SMELT_CONV_PATH.with(|path| { path.borrow_mut().pop(); }); } }
/// Enter field `field` of `record` while converting a nested record.
#[allow(dead_code)]
fn smelt_conv_enter(record: &str, field: &str) -> SmeltConvFrame { SMELT_CONV_PATH.with(|path| { let mut path = path.borrow_mut(); let step = if path.is_empty() { format!("{record}.{field}") } else { format!(".{field}") }; path.push(SmeltConvStep::Field(step)); }); SmeltConvFrame }
/// Enter a list whose elements hold records; each element calls [`smelt_conv_next_item`].
#[allow(dead_code)]
fn smelt_conv_enter_list() -> SmeltConvFrame { SMELT_CONV_PATH.with(|path| path.borrow_mut().push(SmeltConvStep::Item(usize::MAX))); SmeltConvFrame }
/// Advance the innermost list frame to its next element.
#[allow(dead_code)]
fn smelt_conv_next_item() { SMELT_CONV_PATH.with(|path| { if let Some(SmeltConvStep::Item(index)) = path.borrow_mut().last_mut() { *index = index.wrapping_add(1); } }); }
/// The path so far, rooted at `record` when no field frame names a root.
fn smelt_conv_path(record: &str) -> String { SMELT_CONV_PATH.with(|path| { let path = path.borrow(); let mut text = if matches!(path.first(), Some(SmeltConvStep::Field(_))) { String::new() } else { record.to_owned() }; for step in path.iter() { match step { SmeltConvStep::Field(field) => text.push_str(field), SmeltConvStep::Item(index) => { text.push('['); text.push_str(&index.to_string()); text.push(']'); } } } text }) }
/// Throw for an erased value converted to a record that lacks required field
/// `field`: `TypeError: expected number, got undefined at Data.items[1].count`.
fn smelt_throw_missing_record_field(expected: &str, record: &str, field: &str) -> ! { let path = smelt_conv_path(record); smelt_throw_builtin_error("TypeError", format!("expected {expected}, got undefined at {path}.{field}")) }
/// Throw for a non-object erased value converted to the record `expected`; the
/// path is named when the record is nested.
fn smelt_throw_not_a_record(expected: &str, value: &SmeltUnknown) -> ! { let received = match value { SmeltUnknown::Undefined => "undefined", SmeltUnknown::Null => "null", SmeltUnknown::Bool(_) => "boolean", SmeltUnknown::Number(_) => "number", SmeltUnknown::String(_) => "string", SmeltUnknown::Array(_) => "array", SmeltUnknown::Function(_) => "function", _ => "a non-object value" }; let nested = SMELT_CONV_PATH.with(|path| !path.borrow().is_empty()); let location = if nested { format!(" at {}", smelt_conv_path(expected)) } else { String::new() }; smelt_throw_builtin_error("TypeError", format!("expected {expected}, got {received}{location}")) }
/// The value of an import with no model: every call answers it, and so does every
/// member read (see `smelt_get_unknown_field`).
fn smelt_unmodeled_import() -> SmeltUnknown { SmeltUnknown::Object(SmeltObject::new(Vec::from([("__smelt_unmodeled".to_owned(), SmeltUnknown::Bool(true)), ("__smelt_call".to_owned(), SmeltUnknown::Function(::std::rc::Rc::new(|_smelt_args: Vec<SmeltUnknown>| Ok(smelt_unmodeled_import()))))]))) }

// @smelt:item-end

// @smelt:item smelt_record_source when unknown & builtin_record
/// The object a record of type `expected` with the properties `members` is
/// converted from: `value` itself, or for a string, number, array, function or
/// other non-object the members JavaScript reads off it (`"abc".length`).
/// Those of a function or an array keep its identity. `null` and `undefined`
/// have no members and throw.
fn smelt_record_source(expected: &str, value: &SmeltUnknown, members: &[&str]) -> SmeltObject {
    let id = match value {
        SmeltUnknown::Object(object) => return object.clone(),
        SmeltUnknown::Null | SmeltUnknown::Undefined => smelt_throw_not_a_record(expected, value),
        SmeltUnknown::Array(array) => array.id(),
        SmeltUnknown::Function(function) => /*@if function_identity*/smelt_function_identity_of(/*@end*/::std::rc::Rc::as_ptr(function).cast::<()>() as usize/*@if function_identity*/)/*@end*/,
        _ => smelt_next_object_id(),
    };
    SmeltObject::with_id(id, members.iter().filter_map(|member| {
        let read = if *member == "__smelt_call" { if matches!(value, SmeltUnknown::Function(_)) { value.clone() } else { SmeltUnknown::Undefined } } else { smelt_get_unknown_field(value, *member) };
        (!matches!(read, SmeltUnknown::Undefined)).then(|| ((*member).to_owned(), read))
    }).collect::<Vec<_>>())
}
// @smelt:item-end

// @smelt:item SmeltSharedErasure when shared_erasure
/// The erased form a container of values of this type shows, which is the value itself.
//~
//~ Asked of what a container holds, when an untyped container becomes a view of
//~ the typed one. Every value with an `IntoSmeltUnknown` has it. A function has
//~ none, since the erased form is written where the signature is known: the
//~ program writes this one for each function type that converts back, and for
//~ the containers of them (`emitter::emit_linked_function_impls`).
pub trait SmeltSharedErasure: Sized { fn smelt_shared_erasure(self) -> SmeltUnknown; }
impl<T: SmeltFromUnknown + IntoSmeltUnknown> SmeltSharedErasure for T { fn smelt_shared_erasure(self) -> SmeltUnknown { self.smelt_into_shared_unknown() } }
/// Whether `typed`, the erased form of what `value` was converted to, is `value` itself
/// and not another object that says the same.
fn smelt_is_linked(value: &SmeltUnknown, typed: &SmeltUnknown) -> bool {
    match (value, typed) {
        (SmeltUnknown::Object(object), _) => /*@if linked_stores*/object.store.is_live() || object.store.origin().is_some() || /*@end*/object.contains_key(SMELT_LIVE_HOOK),
        (SmeltUnknown::Array(array), SmeltUnknown::Array(list)) => array.live_view().is_some() || ::std::rc::Rc::ptr_eq(&array.values, &list.values),
        _ => true,
    }
}
// @smelt:if fits_entries
/// Whether `typed`, the erased form of what `value` was converted to, is what `value` is.
/// Where typed code `reads` it, the text of a number or a boolean will do, which prints the
/// same, and `false` for `null`, which a condition takes the same way.
//~ An object says so itself: its conversion throws, or it is the typed one's view.
//~ A list with a converted element would be another list, and a typed write to it be lost.
fn smelt_entry_fits(value: &SmeltUnknown, typed: &SmeltUnknown, reads: bool) -> bool {
    match (value, typed) {
        (SmeltUnknown::Number(_) | SmeltUnknown::Bool(_), SmeltUnknown::String(_)) | (SmeltUnknown::Null, SmeltUnknown::Bool(_)) => reads,
        //~ An absent `V` erases as `undefined`, whichever absent value its type has.
        (SmeltUnknown::Null, SmeltUnknown::Undefined) => true,
        (SmeltUnknown::Array(array), SmeltUnknown::Array(list)) => smelt_is_linked(value, typed) || { let (items, held) = (array.clone().into_vec(), list.clone().into_vec()); items.len() == held.len() && items.iter().zip(&held).all(|(item, held)| smelt_entry_fits(item, held, false)) },
        (SmeltUnknown::Object(_) | SmeltUnknown::Function(_), _) => matches!(typed, SmeltUnknown::Object(_) | SmeltUnknown::Function(_)),
        _ => smelt_live_same_content(value, typed, 0),
    }
}
// @smelt:end
// @smelt:item-end

// @smelt:item smelt_adopt_containers when unknown & argument_aliases
thread_local! {
    //~ The method and argument number whose containers are being adopted, and
    //~ whether a copy may stand in for one that cannot be.
    static SMELT_ADOPTS: ::std::cell::Cell<Option<(&'static str, usize, bool)>> = const { ::std::cell::Cell::new(None) };
}
/// While this lives, an untyped array, `Map`, `Set` or dictionary converted to
/// its typed form becomes a live view of it.
//~
//~ The argument of an erased call may be a container no typed code has seen
//~ (`JSON.parse`, `const rows: any = []`). The method is the first to give it a
//~ type, and it must get the caller's object, not a copy: what it pushes, keeps
//~ or returns is that array. So the typed container built from it becomes the
//~ store, and the untyped value a view of it, as a typed container handed to
//~ `any` is. Every handle on the untyped value shares the cell that says so.
struct SmeltAdopts(Option<(&'static str, usize, bool)>);
impl Drop for SmeltAdopts {
    fn drop(&mut self) {
        SMELT_ADOPTS.with(|adopts| adopts.set(self.0));
    }
}
// @smelt:if mixed_entries
/// Make the untyped object being converted to a typed dictionary, and the containers in
/// it, views of their typed forms until the answer is dropped.
//~ Within the conversion of an argument it is that one's.
fn smelt_share_containers() -> SmeltAdopts { SmeltAdopts(SMELT_ADOPTS.with(|adopts| { let outer = adopts.get(); adopts.set(outer.or(Some(("", 0, true)))); outer })) }
// @smelt:end
/// Adopt the containers of argument `argument` of `method` until the answer is dropped.
fn smelt_adopt_containers(method: &'static str, argument: usize, copies: bool) -> SmeltAdopts { SmeltAdopts(SMELT_ADOPTS.with(|adopts| adopts.replace(Some((method, argument, copies))))) }
/// A container the typed one cannot stand for: the method would write a copy
/// of it, so the call throws, unless `copies` says a copy does.
fn smelt_refuse_copied_argument() { if let Some((method, argument, false)) = SMELT_ADOPTS.with(::std::cell::Cell::get) { smelt_throw_builtin_error("TypeError", format!("{method}: argument {argument} holds a value its type does not declare")) } }
/// Whether `typed`, the erased form of what `value` was converted to, says all `value` does.
//~
//~ A record, class instance or container that is a view already is the typed
//~ value itself.
fn smelt_adopts_whole(value: &SmeltUnknown, typed: &SmeltUnknown) -> bool {
    match value {
        SmeltUnknown::Object(object) if object.store.is_live() || object.store.origin().is_some() => true,
        SmeltUnknown::Array(array) if array.live_view().is_some() => true,
        _ => smelt_live_same_content(value, typed, 0),
    }
}
// @smelt:if mixed_entries
/// `value`, an entry of an untyped object, as the dictionary of `V`s that sees the object
/// reads it by `convert`: a `TypeError` where it is none. `undefined` is converted: a list
/// of every value has a place for it (`smelt_entry_seen` is the read of one key).
fn smelt_entry_as<V>(value: &SmeltUnknown, convert: impl Fn(SmeltUnknown) -> V, erase: impl Fn(&V) -> SmeltUnknown) -> V {
    //~ The typed form of a container is that container from its first read on.
    let _shares = matches!(value, SmeltUnknown::Array(_) | SmeltUnknown::Object(_)).then(smelt_share_containers);
    let refused = || -> ! { smelt_throw_builtin_error("TypeError", format!("an entry of this dictionary holds {}, which its declared type does not allow", smelt_held_text(Some(value)))) };
    //~ `null` is refused by the conversion itself, which does not know of the dictionary.
    let typed = if matches!(value, SmeltUnknown::Null) { smelt_converted(|| convert(SmeltUnknown::Null)).unwrap_or_else(|_| refused()) } else { convert(value.clone()) };
    //~ As text it is the empty one, falsy as `undefined` is, and not its name.
    if matches!(value, SmeltUnknown::Undefined) { return if matches!(erase(&typed), SmeltUnknown::String(_)) { convert(SmeltUnknown::String(JsString::new())) } else { typed }; }
    if !smelt_entry_fits(value, &erase(&typed), true) { refused() }
    typed
}
/// `value`, just read from `object`, as `wrap` gives it to a view. `undefined`, where the
/// type of a dictionary has none, reads as a key that is not there.
fn smelt_entry_seen<V>(object: &::std::rc::Rc<dyn SmeltLiveObject>, wrap: &dyn Fn(SmeltUnknown) -> V, unwrap: &dyn Fn(&V) -> SmeltUnknown, value: SmeltUnknown) -> Option<V> {
    if !matches!(value, SmeltUnknown::Undefined) || !object.smelt_field_names().is_empty() { return Some(wrap(value)); }
    smelt_converted(|| wrap(value)).ok().filter(|typed| matches!(unwrap(typed), SmeltUnknown::Undefined))
}
impl<V: SmeltFromUnknown + Clone + 'static> SmeltRecord<JsString, V> {
    /// Copy the entries of `source` into this dictionary, a value of another type as it
    /// is; `admit` is asked first, with each key.
    fn smelt_assign(&self, source: &Self, admit: impl Fn(JsString)) {
        let seen = source.store.live.borrow().as_ref().filter(|link| link.object.smelt_field_names().is_empty()).map(|link| (::std::rc::Rc::clone(&link.object), ::std::rc::Rc::clone(&link.unwrap)));
        let Some((object, unwrap)) = seen else {
            for (key, value) in source.iter()/*@if define_properties*/.filter(|(key, _)| !smelt_is_hidden_property(source.id, key.as_js_str()))/*@end*/ { admit(key.clone()); self.insert(key, value); }
            return;
        };
        let target = self.clone().smelt_live_object(move |value| unwrap(value));
        for (key, value) in smelt_live_entries(&object)/*@if define_properties*/.into_iter().filter(|(key, _)| !smelt_is_hidden_property(source.id, key.as_js_str()))/*@end*/ { admit(key.clone()); target.insert(key, value); }
    }
    /// A new dictionary with the same entries.
    fn smelt_copy(&self) -> Self { let copy = Self::new(); copy.smelt_assign(self, |_| ()); copy }
}
// @smelt:end
impl SmeltArray {
    /// `list`, just converted from this array, which becomes a view of it.
    fn smelt_adopt_list<T: SmeltFromUnknown + SmeltSharedErasure + Clone + 'static>(&self, list: SmeltList<T>) -> SmeltList<T> {
        if SMELT_ADOPTS.with(::std::cell::Cell::get).is_none() { return list; }
        //~ Every handle on the array holds the cell. A list of erased values that
        //~ shares its elements (`const all: unknown[] = rows`) does not, and would
        //~ not see the view.
        let handles = ::std::rc::Rc::strong_count(&self.values);
        let shared = SmeltList::<SmeltUnknown>::with_storage(self.id(), self.values.clone());
        if let Some(shared) = (&shared as &dyn ::std::any::Any).downcast_ref::<SmeltList<T>>() { return shared.clone(); }
        let erase: fn(T) -> SmeltUnknown = T::smelt_shared_erasure;
        let Some(cell) = self.live.as_ref().filter(|cell| cell.borrow().is_none() && ::std::rc::Rc::strong_count(cell) == handles) else { smelt_refuse_copied_argument(); return list; };
        let whole = { let (values, items) = (self.values.borrow(), list.borrow()); values.len() == items.len() && values.iter().zip(items.iter()).all(|(value, item)| smelt_adopts_whole(value, &erase(item.clone()))) };
        if !whole { smelt_refuse_copied_argument(); return list; }
        *cell.borrow_mut() = Some(smelt_live_list(list.clone(), erase));
        self.values.borrow_mut().clear();
        list
    }
}
impl SmeltObject {
    /// `dictionary`, just converted from this object, which becomes a view of it.
    //~
    //~ An object with a value `dictionary` does not hold as it is stays the store, and
    //~ the dictionary is the view: each read converts what the object holds then.
    fn smelt_adopt_dictionary<V: SmeltFromUnknown + SmeltSharedErasure + Clone + 'static>(&self, dictionary: SmeltRecord<JsString, V>) -> SmeltRecord<JsString, V> {
        let Some((_, _, copies)) = SMELT_ADOPTS.with(::std::cell::Cell::get) else { return dictionary };
        if self.store.is_live() || self.store.origin().is_some() { smelt_refuse_copied_argument(); return dictionary; }
        let same = self.iter().count() == dictionary.iter().count();
        let held = self.iter().zip(dictionary.iter()).map(|((_, value), (_, item))| { let typed = item.smelt_shared_erasure(); smelt_adopts_whole(&value, &typed).then(|| smelt_is_linked(&value, &typed)) }).collect::<Vec<_>>();
// @smelt:if mixed_entries
        if copies && (self.store.borrow().has_internal_keys() || held.iter().any(|linked| *linked != Some(true))) {
            //~ A typed list, `Map` or `Set` is one object: a view that converted it at
            //~ each read would answer another one each time.
            let apart = self.iter().zip(dictionary.iter()).zip(&held).any(|(((_, value), (_, item)), linked)| *linked != Some(true) && match (&value, item.smelt_shared_erasure()) { (SmeltUnknown::Array(_), SmeltUnknown::Array(_)) => true, (SmeltUnknown::Object(object), SmeltUnknown::Object(_)) => object.store.borrow().has_internal_keys(), _ => false });
            return if apart { dictionary } else { self.smelt_dictionary_view(V::smelt_from_unknown, |value: &V| value.clone().smelt_shared_erasure()) };
        }
// @smelt:end
        if self.store.borrow().has_internal_keys() || !same || held.iter().any(Option::is_none) { smelt_refuse_copied_argument(); return dictionary; }
        let object = SmeltLiveDict { record: dictionary.clone(), erase: ::std::rc::Rc::new(|value: &V| value.clone().smelt_shared_erasure()) };
        *self.store.live.borrow_mut() = Some(SmeltLiveLink::erased(::std::rc::Rc::new(object)));
        dictionary
    }
// @smelt:if mixed_entries
    /// This untyped object as a typed dictionary, which is the same object: `convert`
    /// gives each value its type.
    fn smelt_as_dictionary<V: SmeltFromUnknown + SmeltSharedErasure + Clone + 'static>(self, convert: impl FnMut(SmeltUnknown) -> V) -> SmeltRecord<JsString, V> {
        let erase = |value: &V| value.clone().smelt_shared_erasure();
        if let Some(view) = self.smelt_typed_view(V::smelt_from_unknown, erase)/*@if accessor_dicts*/.or_else(|| self.smelt_accessor_view(V::smelt_from_unknown, erase))/*@end*/ { return view; }
        //~ `undefined` under a key is no value of most types, and no reason to throw here.
        if self.store.borrow().entries().any(|entry| matches!(entry.value, SmeltUnknown::Undefined)) && !matches!(smelt_converted(|| erase(&V::smelt_from_unknown(SmeltUnknown::Undefined))), Ok(SmeltUnknown::Undefined)) { return self.smelt_dictionary_view(V::smelt_from_unknown, erase); }
        let mut convert = convert;
        let _shares = smelt_share_containers();
        let mut fits = true;
        let dictionary = SmeltRecord::with_id_from_entries(self.id, self.iter().map(|(key, value)| {
            let typed = convert(value.clone());
            if !matches!(value, SmeltUnknown::Array(_) | SmeltUnknown::Object(_)) { fits &= smelt_entry_fits(&value, &erase(&typed), false); }
            (key, typed)
        }));
        //~ With no other holder, no untyped name is left that could see the two apart.
        if fits && ::std::rc::Rc::strong_count(&self.store) == 1 { return dictionary; }
        self.smelt_adopt_dictionary(dictionary)
    }
// @smelt:end
    /// Make this untyped `Map` or `Set` a view of the typed one just converted
    /// from it, whose live erased form is `typed`.
    //~
    //~ `new Map()` in untyped code is a map of erased values with a live view.
    //~ While only the view holds that map, the view can hand over to the new one.
    fn smelt_adopt_container(&self, typed: impl FnOnce() -> SmeltUnknown) {
        if SMELT_ADOPTS.with(::std::cell::Cell::get).is_none() { return; }
        let SmeltUnknown::Object(typed) = typed() else { return };
        let marker = ["__smelt_map", "__smelt_set", "__smelt_weakmap", "__smelt_weakset"].into_iter().find(|marker| self.contains_key(marker));
        let whole = marker.is_some_and(|marker| match (self.get(marker), typed.get(marker)) {
            (Some(SmeltUnknown::Array(left)), Some(SmeltUnknown::Array(right))) => { let (left, right) = (left.into_vec(), right.into_vec()); left.len() == right.len() && left.iter().zip(&right).all(|(left, right)| match (left, right) {
                (SmeltUnknown::Array(left), SmeltUnknown::Array(right)) if marker.ends_with("map") => left.clone().into_vec().iter().zip(&right.clone().into_vec()).all(|(left, right)| smelt_adopts_whole(left, right)),
                (left, right) => smelt_adopts_whole(left, right),
            }) }
            _ => false,
        });
        let held = self.contains_key(SMELT_LIVE_HOOK) && smelt_live_container_parked::<bool>(self, "sole") != Some(true);
        if held || !whole { smelt_refuse_copied_argument(); return; }
        if let Some(hook) = typed.get(SMELT_LIVE_HOOK) { self.insert(SMELT_LIVE_HOOK, hook); }
    }
}
// @smelt:item-end

// @smelt:item smelt_require_promise_receiver when promise_receiver
/// Enforce the object and capability-constructor checks of a Promise static.
fn smelt_require_promise_receiver(receiver: &SmeltUnknown, builtin: &str) {
    if !matches!(receiver, SmeltUnknown::Array(_) | SmeltUnknown::Object(_) | SmeltUnknown::Function(_) | SmeltUnknown::Promise(_)) {
        smelt_throw_builtin_error("TypeError", format!("{builtin} called on non-object"));
    }
    // The native Promise does not need to go through the erased constructor:
    // the statically selected async operation supplies its resolving functions.
    if receiver.js_strict_eq(&smelt_builtin_namespace("Promise")) { return; }
    let constructible = smelt_callable_of(receiver).is_some_and(|function| {
        smelt_canonical_function_identity(&function).0.constructor.get()
            || matches!(receiver, SmeltUnknown::Object(object) if object.contains_key("__smelt_class_value"))
    });
    if !constructible {
        let name = match receiver {
            SmeltUnknown::Array(_) => "[object Array]".to_owned(),
            SmeltUnknown::Promise(_) => "#<Promise>".to_owned(),
            SmeltUnknown::Function(function) => {
                let name = smelt_function_value_property(function, "name");
                smelt_erased_to_js_string(&name).to_string()
            }
            _ => "#<Object>".to_owned(),
        };
        smelt_throw_builtin_error("TypeError", format!("{name} is not a constructor"));
    }
    // Run a constructible receiver with the executor just as
    // NewPromiseCapability does. Merely being constructible is insufficient.
    let capability_installed = ::std::rc::Rc::new(::std::cell::Cell::new(false));
    let installed = capability_installed.clone();
    let executor = SmeltUnknown::Function(::std::rc::Rc::new(move |args| {
        let valid = args.first().and_then(smelt_callable_of).is_some()
            && args.get(1).and_then(smelt_callable_of).is_some();
        installed.set(valid);
        Ok(SmeltUnknown::Undefined)
    }));
    smelt_construct(receiver.clone(), vec![executor]);
    if !capability_installed.get() {
        smelt_throw_builtin_error("TypeError", "Promise resolve or reject function is not callable".to_owned());
    }
}
// @smelt:item-end
