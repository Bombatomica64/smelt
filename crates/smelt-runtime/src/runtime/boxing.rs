// Boxed primitives and erased iteration.

// `[Symbol.iterator]()` on an erased iterable may return a plain array,
// a string, nothing, or a live iterator object obeying the JavaScript
// iterator protocol (an erased generator or hand-written `{ next }`
// iterator). Only the protocol itself is observable across the erased
// boundary, so list extraction drains `next()` until `done`.
// @smelt:item smelt_unknown_iterator_items when unknown
/// The items an erased `[Symbol.iterator]()` result gives, at most `limit` of
/// an iterator's: it is stepped no further than that and then closed, as array
/// destructuring does. What a step throws is thrown on.
fn smelt_unknown_iterator_items(source: SmeltUnknown, limit: usize) -> Vec<SmeltUnknown> {
    let object = match source {
        SmeltUnknown::Array(values) => return values.into_vec(),
        SmeltUnknown::Object(object) => object,
        _ => smelt_throw_builtin_error("TypeError", "Result of the Symbol.iterator method is not an object".to_owned()),
    };
    let method = |name: &str| match smelt_get_object_field(&object, name) { SmeltUnknown::Function(method) => Some(method), _ => None };
    let call = |method: &SmeltDynCallable| {
        /*@if this_channel*/let _smelt_this_guard = smelt_push_this(SmeltUnknown::Object(object.clone()));/*@end*/
        smelt_erased_invoke(method, Vec::new())
    };
    let Some(next) = method("next") else { smelt_throw_not_callable("iterator.next") };
    let mut items = Vec::new();
    while items.len() < limit {
        let SmeltUnknown::Object(step) = call(&next) else { smelt_throw_builtin_error("TypeError", "Iterator result is not an object".to_owned()) };
        if smelt_erased_truthy(&smelt_get_object_field(&step, "done")) { return items; }
        items.push(smelt_get_object_field(&step, "value"));
    }
    if let Some(close) = method("return") { call(&close); }
    items
}

/// The items iterating an erased object gives, at most `limit` of an
/// iterator's; a `TypeError` when it is not iterable.
//~
//~ A `Map`, a `Set`, `arguments` and a typed array hold their items; any other
//~ object answers through its `[Symbol.iterator]()`, own or of its prototype.
fn smelt_object_items(object: &SmeltObject, limit: usize) -> Vec<SmeltUnknown> {
    if let Some(elements) = smelt_host_buffer_elements(&SmeltUnknown::Object(object.clone())) { return elements; }
    if let Some(elements) = smelt_arguments_elements(object) { return elements; }
    /*@if live_containers*/smelt_live_container_refresh(object);/*@end*/
    for marker in ["__smelt_map", "__smelt_set"] { if let Some(SmeltUnknown::Array(items)) = object.get(marker) { return items.into_vec(); } }
    let SmeltUnknown::Function(iterator) = smelt_get_object_field(object, "__smelt_symbol_iterator") else { smelt_throw_not_iterable("object") };
    let iterator = {
        /*@if this_channel*/let _smelt_this_guard = smelt_push_this(SmeltUnknown::Object(object.clone()));/*@end*/
        smelt_erased_invoke(&iterator, Vec::new())
    };
    smelt_unknown_iterator_items(iterator, limit)
}

/// Throw JavaScript's `TypeError: <value> is not iterable`.
fn smelt_throw_not_iterable(value: &str) -> ! { smelt_throw_builtin_error("TypeError", format!("{value} is not iterable")) }

//~ A list slot also takes what iterates in JavaScript (`Iterable<T>`): a
//~ string by code points, the elements of a buffer or an `arguments` object,
//~ the entries of a `Map`, the members of a `Set`, and what an iterator yields.
/// The elements of an erased value read as a list, none when it holds none.
fn smelt_unknown_elements(value: SmeltUnknown) -> Vec<SmeltUnknown> {
    match value {
        SmeltUnknown::Array(values) => values.into_vec(),
        SmeltUnknown::String(text) => text.code_point_strings().into_iter().map(SmeltUnknown::String).collect(),
        SmeltUnknown::Object(object) if smelt_is_iterable_object(&object) => smelt_object_items(&object, usize::MAX),
        _ => Vec::new(),
    }
}

/// Whether iterating an erased object gives items (see [`smelt_object_items`]).
fn smelt_is_iterable_object(object: &SmeltObject) -> bool {
    ["__smelt_map", "__smelt_set"].into_iter().any(|marker| object.contains_key(marker))
        || smelt_host_buffer_elements(&SmeltUnknown::Object(object.clone())).is_some()
        || smelt_arguments_elements(object).is_some()
        || matches!(smelt_get_object_field(object, "__smelt_symbol_iterator"), SmeltUnknown::Function(_))
}

//~ `Function.prototype.apply`/`call` on an erased receiver. A
//~ `SmeltUnknown::Function` receiver is not an object, so the plain
//~ erased-object field read (`smelt_get_object_field`) finds nothing and
//~ the value falls through to a null callback. This helper binds the
//~ callable directly: `apply` installs the `this` argument and spreads the
//~ trailing array, `call` installs `this` and forwards the remaining
//~ positional arguments. Object receivers keep the ordinary field read so
//~ user-defined `.apply`/`.call` properties still resolve — but a
//~ *callable object* (a JS function carrying properties, erased here to an
//~ object with a `__smelt_call` slot: a vitest mock, `partial.placeholder`,
//~ a debounced function) has no own `apply`/`call`/`bind` property, and in
//~ JavaScript those names resolve on `Function.prototype` of the
//~ underlying callable. Fall back to the `__smelt_call` slot when the own
//~ field read finds nothing, so `mock.apply(this, args)` actually invokes
//~ and records the call instead of yielding `undefined`.
/// Bind `Function.prototype.apply`/`call`/`bind` on an erased receiver, or read the field of an object receiver.
fn smelt_function_method(receiver: SmeltUnknown, method: &str) -> SmeltUnknown {
    match receiver {
        SmeltUnknown::Function(function) => {
            //~ `Function.prototype.bind(thisArg, ...bound)`: the bound function
            //~ installs `thisArg` and prepends the bound arguments. A program with
            //~ no `this` read has no channel to install it in.
            if method == "bind" {
                return SmeltUnknown::Function(::std::rc::Rc::new(move |args: Vec<SmeltUnknown>| {
                    let mut args = args.into_iter();
                    let this_arg = args.next().unwrap_or(SmeltUnknown::Undefined);
                    let bound_arguments: Vec<SmeltUnknown> = args.collect();
                    let argument_count: f64 = bound_arguments.iter().map(|_| 1.0).sum();
                    let target = function.clone();
                    let bound = SmeltUnknown::Function(::std::rc::Rc::new(move |rest: Vec<SmeltUnknown>| { let mut all = bound_arguments.clone(); all.extend(rest); target(all) }));
// @smelt:if this_channel
                    let bound = smelt_bind_this(bound, this_arg);
// @smelt:else
//=                     let _ = this_arg;
// @smelt:end
                    //~ ECMA-262 `Function.prototype.bind`: the target's length
                    //~ less the bound arguments, and its name after "bound ".
                    if let SmeltUnknown::Function(callable) = &bound {
                        let target_identity = smelt_canonical_function_identity(&function);
                        let length = target_identity.0.length.get().unwrap_or(0.0);
                        smelt_register_function_length(callable, (length - argument_count).max(0.0));
                        let name = format!("bound {}", target_identity.0.name.borrow().as_deref().unwrap_or_default());
                        smelt_register_function_name_once(callable, &name);
                    }
                    Ok(bound)
                }));
            }
            let method = method.to_owned();
            SmeltUnknown::Function(::std::rc::Rc::new(move |args: Vec<SmeltUnknown>| {
                let receiver_method = smelt_is_receiver_method(&function);
                let this_arg = args.first().map_or(SmeltUnknown::Undefined, Clone::clone);
                let forwarded: Vec<SmeltUnknown> = if method == "apply" { let mut forwarded = if receiver_method { ::std::vec![this_arg.clone()] } else { Vec::new() }; if let Some(SmeltUnknown::Array(values)) = args.get(1) { forwarded.extend(values.clone().into_vec()); } forwarded } else if receiver_method { args.into_iter().collect() } else { args.into_iter().skip(1).collect() };
                //~ The first argument is the `this` the callee observes for
                //~ this one call, as `SmeltErasedFunction::smelt_bind_this`
                //~ installs it; a program with no `this` read has no channel
                //~ and nothing to observe.
// @smelt:if this_channel
                let _smelt_this_guard = smelt_push_this(this_arg);
// @smelt:else
//=                 let _ = this_arg;
// @smelt:end
                function(forwarded)
            }))
        }
        SmeltUnknown::Object(map) => match smelt_get_object_field(&map, method) { SmeltUnknown::Undefined => match map.get("__smelt_call") { Some(callable @ SmeltUnknown::Function(_)) => smelt_function_method(callable, method), _ => SmeltUnknown::Undefined }, value => value },
        absent @ (SmeltUnknown::Undefined | SmeltUnknown::Null) => smelt_throw_absent_member(&absent, method),
        _ => SmeltUnknown::Undefined,
    }
}

//~ JavaScript `Object.prototype.valueOf` / boxed-primitive unwrapping.
//~
//~ `Object(1)` / `new Number(1)` erase to a marker object
//~ `{ __smelt_number: true, value: 1 }`, so `.valueOf()` used to read a
//~ missing own field, fall through to the null callback, and answer `null`.
//~ Deep-equality code branches on exactly this: es-toolkit `isEqualWith`
//~ compares a boxed and an unboxed primitive through
//~ `Object.is(a.valueOf(), b.valueOf())` after their
//~ `Object.prototype.toString` tags matched, and `cloneDeepWith` rebuilds a
//~ wrapper with `new Number(valueToClone.valueOf())`.
//~
//~ Unboxing is defined for every erased value, not just the wrappers: a
//~ primitive is its own `valueOf`, a Date unwraps to its epoch
//~ milliseconds, and any other object is itself (JS
//~ `Object.prototype.valueOf` returns the receiver).
// @smelt:if boxed_primitives
/// The value of a `String`, `Number` or `Boolean` object, whatever other
/// properties it has.
fn smelt_boxed_primitive(object: &SmeltObject) -> Option<SmeltUnknown> { ["__smelt_string", "__smelt_number", "__smelt_boolean"].iter().any(|marker| object.contains_key(marker)).then(|| object.get("value")).flatten() }
/// The primitive a `String`, `Number` or `Boolean` object holds; any other value is unchanged.
fn smelt_out_of_box(value: SmeltUnknown) -> SmeltUnknown { match value { SmeltUnknown::Object(object) if let Some(primitive) = smelt_boxed_primitive(&object) => primitive, other => other } }
// @smelt:end
/// Unwrap a boxed primitive wrapper (or a Date) to the primitive it holds.
fn smelt_unbox_primitive(value: SmeltUnknown) -> SmeltUnknown { match value { SmeltUnknown::Object(map) => { if map.contains_key("__smelt_number") || map.contains_key("__smelt_boolean") || map.contains_key("__smelt_string") || map.contains_key("__smelt_symbol") { return map.get("value").unwrap_or(SmeltUnknown::Undefined); } if let Some(millis @ SmeltUnknown::Number(_)) = map.get("__smelt_date") { return millis; } SmeltUnknown::Object(map) }, other => other } }
//~ Like every prototype method, `valueOf` takes its receiver from the CALL
//~ (`smelt_unbound_prototype_method`): a number answers
//~ `Number.prototype.valueOf`, an object's own override wins, and anything
//~ else answers one shared unbound `Object.prototype.valueOf`, which throws
//~ for a `null`/`undefined` receiver (`const v = x.valueOf; v()`).
/// Read `valueOf` off an erased receiver: its own override or the prototype's unbound method.
fn smelt_value_of_method(receiver: SmeltUnknown) -> SmeltUnknown {
    match receiver {
        absent @ (SmeltUnknown::Undefined | SmeltUnknown::Null) => smelt_throw_absent_member(&absent, "valueOf"),
        SmeltUnknown::Object(map) => { if let own @ SmeltUnknown::Function(_) = smelt_get_object_field(&map, "valueOf") { return own; } /*@if date_timezone_context*/if let Some(date_method) = smelt_zoned_date_method(&map, "valueOf") { return date_method; } /*@end*/}
        number @ SmeltUnknown::Number(_) => { if let Some(method) = smelt_unbound_prototype_method(SmeltPrototypeFamily::Number, &number, "valueOf") { return method; } }
// @smelt:if !this_channel
//=         other => { let unboxed = smelt_unbox_primitive(other); return SmeltUnknown::Function(::std::rc::Rc::new(move |_args: Vec<SmeltUnknown>| Ok(unboxed.clone()))); }
// @smelt:end
        _ => {}
    }
// @smelt:if !this_channel
//=     SmeltUnknown::Undefined
// @smelt:end
// @smelt:if this_channel
    thread_local! { static SMELT_OBJECT_VALUE_OF: SmeltUnknown = { let method: SmeltDynCallable = ::std::rc::Rc::new(|_args: Vec<SmeltUnknown>| match smelt_this() { SmeltUnknown::Null | SmeltUnknown::Undefined => Err(smelt_prototype_type_error("Cannot convert undefined or null to object".to_owned())), receiver => Ok(smelt_unbox_primitive(receiver)) }); smelt_register_function_length(&method, 0.0); SmeltUnknown::Function(method) }; }
    SMELT_OBJECT_VALUE_OF.with(Clone::clone)
// @smelt:end
}
//~ `Object(value)` called as a FUNCTION (not `new`) boxes a primitive and
//~ passes objects through unchanged. `Object(null)` / `Object(undefined)`
//~ yield a fresh empty object. The wrapper shapes match what
//~ `new Number(..)` / `new Boolean(..)` / `new String(..)` build, so the
//~ `Object.prototype.toString` tag arms and `smelt_unbox_primitive` treat
//~ both spellings identically.
//~ Strings are deliberately NOT boxed, mirroring `new String(x)`, which
//~ lowers to the plain string: a
//~ string wrapper would have to re-expose the whole `String.prototype`
//~ surface — `length`, character indexing, and every string method — on a
//~ marker object, and Smelt models a JS string as a Rust `String`. Keeping
//~ both spellings unboxed keeps the two consistent. The visible cost is
//~ that `new String(x) === x` reads as `true` here and `false` in JS.
/// Box a primitive the way `Object(value)` does; objects and strings pass through.
fn smelt_box_value(value: SmeltUnknown) -> SmeltUnknown { let (marker, boxed) = match value { SmeltUnknown::Number(_) => ("__smelt_number", value), SmeltUnknown::Bool(_) => ("__smelt_boolean", value), SmeltUnknown::Symbol(_) => ("__smelt_symbol", value), SmeltUnknown::Null | SmeltUnknown::Undefined => return SmeltUnknown::Object(SmeltObject::new(Vec::<(JsString, SmeltUnknown)>::new())), other => return other }; let fields = Vec::from([(marker.to_owned(), SmeltUnknown::Bool(true)), ("value".to_owned(), boxed)]); SmeltUnknown::Object(SmeltObject::new(fields)) }

// @smelt:item-end
