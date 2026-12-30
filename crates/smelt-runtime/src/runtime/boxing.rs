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
    /*@if boxed_primitives*/if let Some(SmeltUnknown::String(text)) = smelt_boxed_primitive(object) { return text.code_point_strings().into_iter().map(SmeltUnknown::String).collect(); }/*@end*/
    let Some(iterator) = smelt_object_iterator(object) else { smelt_throw_not_iterable("object") };
    smelt_unknown_iterator_items(iterator, limit)
}

/// What the `[Symbol.iterator]()` of an erased object answers, when it has one.
fn smelt_object_iterator(object: &SmeltObject) -> Option<SmeltUnknown> {
    let SmeltUnknown::Function(iterator) = smelt_get_object_field(object, "__smelt_symbol_iterator") else { return None };
    /*@if this_channel*/let _smelt_this_guard = smelt_push_this(SmeltUnknown::Object(object.clone()));/*@end*/
    Some(smelt_erased_invoke(&iterator, Vec::new()))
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

/// `Array.from` of an erased value, as a new array: what it iterates, or the
/// elements under the indices below its `length` when it has no iterator.
fn smelt_array_from(value: SmeltUnknown) -> SmeltList<SmeltUnknown> {
    let iterates = match &value {
        SmeltUnknown::Null => smelt_throw_not_iterable("object null"),
        SmeltUnknown::Undefined => smelt_throw_not_iterable("undefined"),
        SmeltUnknown::Object(object) => smelt_is_iterable_object(object),
        other => matches!(other, SmeltUnknown::Array(_) | SmeltUnknown::String(_)),
    };
    if iterates { return SmeltList::new(smelt_unknown_elements(value)); }
    //~ `ToLength`: `NaN` and negative lengths are 0, and a fraction is cut.
    let length = smelt_unknown_to_number(&smelt_get_unknown_field(&value, "length")).max(0.0).trunc();
    if length > f64::from(u32::MAX) { smelt_throw_builtin_error("RangeError", "Invalid array length".to_owned()); }
    SmeltList::new((0..length as usize).map(|index| smelt_get_unknown_field(&value, &index.to_string())).collect())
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
                let this_arg = args.first().map_or(SmeltUnknown::Undefined, Clone::clone);
                let forwarded: Vec<SmeltUnknown> = if method == "apply" { match args.get(1) { Some(SmeltUnknown::Array(values)) => values.clone().into_vec(), Some(values @ SmeltUnknown::Object(_)) => smelt_array_from(values.clone()).into_vec(), _ => Vec::new() } } else { args.into_iter().skip(1).collect() };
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
        SmeltUnknown::Object(map) => { if let own @ SmeltUnknown::Function(_) = smelt_get_object_field(&map, "valueOf") { return own; } /*@if date_timezone_context*/if let Some(date_method) = smelt_zoned_date_method(&map, "valueOf") { return date_method; } /*@end*/
// @smelt:if !this_channel
//=             let unboxed = smelt_unbox_primitive(SmeltUnknown::Object(map));
//=             return SmeltUnknown::Function(::std::rc::Rc::new(move |_args: Vec<SmeltUnknown>| Ok(unboxed.clone())));
// @smelt:end
        }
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
/// Box a primitive the way `Object(value)` does; objects pass through.
fn smelt_box_value(value: SmeltUnknown) -> SmeltUnknown { let (marker, boxed) = match value { SmeltUnknown::Number(_) => ("__smelt_number", value), SmeltUnknown::Bool(_) => ("__smelt_boolean", value), SmeltUnknown::Symbol(_) => ("__smelt_symbol", value), SmeltUnknown::String(_) => ("__smelt_string", value), SmeltUnknown::Null | SmeltUnknown::Undefined => return SmeltUnknown::Object(SmeltObject::new(Vec::<(JsString, SmeltUnknown)>::new())), other => return other }; let fields = Vec::from([(marker.to_owned(), SmeltUnknown::Bool(true)), ("value".to_owned(), boxed)]); SmeltUnknown::Object(SmeltObject::new(fields)) }

// @smelt:item-end

//~ `SmeltFromUnknown for SmeltJsSet` and `for SmeltJsMap`, for the element
//~ types that have no such implementation: a function, as in a
//~ `Set<(state: S) => void>` of a `Store<S>`, whose conversion the caller spells.
// @smelt:item smelt_set_from_unknown_with when callback_containers & unknown & js_keyed
//~ `erase` is `item`'s inverse, for the erased set to stay this one.
/// The set an erased value holds, each member converted by `item`.
fn smelt_set_from_unknown_with<T: SmeltJsMember + Clone + 'static>(value: SmeltUnknown, erase: impl Fn(T) -> SmeltUnknown + 'static, item: impl Fn(SmeltUnknown) -> T + Copy + 'static) -> SmeltJsSet<T> { match value { SmeltUnknown::Object(object) => { /*@if live_containers*/if let Some(set) = smelt_live_container_take::<SmeltJsSet<T>>(&object) { return set; } /*@end*/let Some(SmeltUnknown::Array(members)) = object.get("__smelt_set") else { return SmeltJsSet::default() }; let mut set = SmeltJsSet::with_id(object.id); for member in members.into_vec() { set.insert(item(member)); } /*@if argument_aliases*/object.smelt_adopt_container(|| set.clone().into_live_smelt_unknown_through(erase, item)); /*@end*/set }, SmeltUnknown::Array(members) => { let mut set = SmeltJsSet::new(); for member in members.into_vec() { set.insert(item(member)); } set }, _ => SmeltJsSet::default() } }
// @smelt:item-end

// @smelt:item smelt_map_from_unknown_with when callback_containers & unknown & js_keyed
/// The map an erased value holds, each entry converted by `key` and `item`.
fn smelt_map_from_unknown_with<K: SmeltJsMember + SmeltJsKeyEq + Clone + 'static, V: Clone + 'static>(value: SmeltUnknown, (erase_key, erase_item): (impl Fn(K) -> SmeltUnknown + 'static, impl Fn(V) -> SmeltUnknown + 'static), key: impl Fn(SmeltUnknown) -> K + Copy + 'static, item: impl Fn(SmeltUnknown) -> V + Copy + 'static) -> SmeltJsMap<K, V> { let SmeltUnknown::Object(object) = value else { return SmeltJsMap::default() }; /*@if live_containers*/if let Some(map) = smelt_live_container_take::<SmeltJsMap<K, V>>(&object) { return map; } /*@end*/let Some(SmeltUnknown::Array(pairs)) = object.get("__smelt_map") else { return SmeltJsMap::default() }; let mut map = SmeltJsMap { id: object.id, weak: false, store: ::std::rc::Rc::new(::std::cell::RefCell::new(SmeltJsMapStore::new())/*@if py_wide*/.into()/*@end*/) }; for pair in pairs.into_vec() { if let SmeltUnknown::Array(entry) = pair { let mut entry = entry.into_vec().into_iter(); if let (Some(name), Some(value)) = (entry.next(), entry.next()) { map.insert(key(name), item(value)); } } } /*@if argument_aliases*/object.smelt_adopt_container(|| map.clone().into_live_smelt_unknown_through(erase_key, erase_item, key, item)); /*@end*/map }
// @smelt:item-end

//~ `into_live_smelt_unknown_with` for the same element types: `restore` reads
//~ an erased member back where the type has no `SmeltFromUnknown`. An erased
//~ key names an element when it reads back to one that erases to the same key.
// @smelt:item into_live_smelt_unknown_through when callback_containers & live_containers & js_keyed
impl<T: SmeltJsMember + Clone + 'static> SmeltJsSet<T> {
    /// Erase this set to a live view whose members `restore` reads back.
    fn into_live_smelt_unknown_through(self, erase: impl Fn(T) -> SmeltUnknown + 'static, restore: impl Fn(SmeltUnknown) -> T + 'static) -> SmeltUnknown {
        let live = self.clone();
        let snapshot = self.into_smelt_unknown_with(&erase);
        smelt_live_stamp(snapshot, move |args: Vec<SmeltUnknown>| {
            let mut set = live.clone();
            let (op, first, _) = smelt_live_args(args);
            let held = |set: &Self| set.iter().find(|member| erase(member.clone()).same_js_key(&first));
            Ok(match op.as_str() {
                "has" => SmeltUnknown::Bool(held(&set).is_some()),
                "add" => { if held(&set).is_none() { set.insert(restore(first)); } SmeltUnknown::Undefined }
                "delete" => SmeltUnknown::Bool(held(&set).is_some_and(|member| set.remove(&member))),
                "clear" => { set.clear(); SmeltUnknown::Undefined }
                "size" => SmeltUnknown::Number(f64::from(u32::try_from(set.len()).unwrap_or(u32::MAX))),
                "entries" => SmeltUnknown::Array(set.iter().map(&erase).collect::<Vec<_>>().into()),
                "next" => smelt_live_step(&first, |from| set.smelt_next_position(from), |at| set.smelt_member_at(at).map(&erase)),
                "handoff" => smelt_live_park(set),
                /*@if argument_aliases*/"sole" => smelt_live_park(::std::rc::Rc::strong_count(&set.store) == 2),/*@end*/
                "id" => SmeltUnknown::Number(f64::from(u32::try_from(set.id).unwrap_or(u32::MAX))),
                _ => SmeltUnknown::Undefined,
            })
        })
    }
}

impl<K: SmeltJsMember + SmeltJsKeyEq + Clone + 'static, V: Clone + 'static> SmeltJsMap<K, V> {
    /// Erase this map to a live view whose keys and values are read back by the two `restore`s.
    fn into_live_smelt_unknown_through(self, erase_key: impl Fn(K) -> SmeltUnknown + 'static, erase_value: impl Fn(V) -> SmeltUnknown + 'static, restore_key: impl Fn(SmeltUnknown) -> K + 'static, restore_value: impl Fn(SmeltUnknown) -> V + 'static) -> SmeltUnknown {
        let live = self.clone();
        let snapshot = self.into_smelt_unknown_with(&erase_key, &erase_value);
        smelt_live_stamp(snapshot, move |args: Vec<SmeltUnknown>| {
            let mut map = live.clone();
            let (op, first, second) = smelt_live_args(args);
            let named = || { let key = restore_key(first.clone()); erase_key(key.clone()).same_js_key(&first).then_some(key) };
            Ok(match op.as_str() {
                "get" => named().and_then(|key| map.get(&key)).map_or(SmeltUnknown::Undefined, &erase_value),
                "has" => SmeltUnknown::Bool(named().is_some_and(|key| map.contains_key(&key))),
                "set" => { map.insert(restore_key(first.clone()), restore_value(second)); SmeltUnknown::Undefined }
                "delete" => SmeltUnknown::Bool(named().is_some_and(|key| map.remove(&key).is_some())),
                "clear" => { map.clear(); SmeltUnknown::Undefined }
                "size" => SmeltUnknown::Number(f64::from(u32::try_from(map.len()).unwrap_or(u32::MAX))),
                "entries" => SmeltUnknown::Array(map.iter().map(|(key, value)| SmeltUnknown::Array(SmeltArray::with_id(smelt_next_object_id(), vec![erase_key(key), erase_value(value)]))).collect::<Vec<_>>().into()),
                "next" => smelt_live_step(&first, |from| map.smelt_next_position(from), |at| map.smelt_entry_at(at).map(|(key, value)| SmeltUnknown::Array(SmeltArray::with_id(smelt_next_object_id(), vec![erase_key(key), erase_value(value)])))),
                "handoff" => smelt_live_park(map),
                /*@if argument_aliases*/"sole" => smelt_live_park(::std::rc::Rc::strong_count(&map.store) == 2),/*@end*/
                "id" => SmeltUnknown::Number(f64::from(u32::try_from(map.id).unwrap_or(u32::MAX))),
                _ => SmeltUnknown::Undefined,
            })
        })
    }
}
// @smelt:item-end

// @smelt:item smelt_own_iterator when unknown & generator
/// The iterator an erased value makes itself, to be stepped one item at a time.
/// `None` for a value that holds its items (see [`smelt_object_items`]) and for
/// one that is not iterable. Throws for `undefined`.
#[allow(dead_code)]
fn smelt_own_iterator(value: &SmeltUnknown) -> Option<SmeltUnknown> {
    if matches!(value, SmeltUnknown::Undefined) { smelt_throw_not_iterable("undefined") }
    let SmeltUnknown::Object(object) = value else { return None };
    let holds_items = ["__smelt_map", "__smelt_set"].into_iter().any(|marker| object.contains_key(marker)) || smelt_host_buffer_elements(value).is_some() || smelt_arguments_elements(object).is_some();
    if holds_items { return None; }
    match smelt_object_iterator(object)? {
        //~ An iterator that crossed the boundary as the items it gives.
        SmeltUnknown::Array(items) => { let mut items = items.into_vec().into_iter(); Some(smelt_live_iterator(move |at| items.next().map(|item| (at, item))).into_smelt_unknown()) }
        iterator => Some(iterator),
    }
}

// @smelt:item-end

// @smelt:item smelt_delegated_items when unknown & generator
/// The items of an erased value as what a `yield*` steps: its iterator has no `return`
/// and no `throw`, so a value returned to it comes back and a throw is a `TypeError`.
#[allow(dead_code)]
fn smelt_delegated_items<Y: 'static, R: Clone + Default + 'static, N: 'static>(step: impl FnMut(usize) -> Option<(usize, Y)> + 'static) -> SmeltGenerator<Y, R, N> {
    let items = smelt_live_iterator(step);
    let next = move || items.try_resume(SmeltGeneratorCommand::Next(None)).map(|step| match step {
        SmeltGeneratorResult::Yielded(value) => SmeltGeneratorResult::Yielded(value),
        SmeltGeneratorResult::Complete(()) => SmeltGeneratorResult::Complete(R::default()),
    });
    SmeltGenerator::from_protocol(None, ::std::rc::Rc::new(next), None, None, None, None)
}

// @smelt:item-end

// @smelt:item smelt_async_iterator when unknown & generator
/// The iterator a `for await` or a `yield*` of an async generator steps: the one
/// an erased value makes for it, else its items, each awaited.
#[allow(dead_code)]
fn smelt_async_iterator(value: SmeltUnknown) -> SmeltUnknown {
    if let SmeltUnknown::Object(object) = &value && let SmeltUnknown::Function(iterator) = smelt_get_object_field(object, "__smelt_symbol_async_iterator") {
        /*@if this_channel*/let _smelt_this_guard = smelt_push_this(SmeltUnknown::Object(object.clone()));/*@end*/
        return smelt_erased_invoke(&iterator, Vec::new());
    }
    let own = smelt_own_iterator(&value).unwrap_or_else(|| {
        if smelt_collection_steps(&value).is_some() { return smelt_erased_collection_iterator(&value, |item| item); }
        let items = match value {
            SmeltUnknown::Array(values) => SmeltList::with_storage(values.id(), values.storage()),
            SmeltUnknown::Object(object) if !smelt_is_iterable_object(&object) => smelt_throw_not_iterable("object"),
            SmeltUnknown::String(_) | SmeltUnknown::Object(_) => SmeltList::new(smelt_unknown_elements(value)),
            SmeltUnknown::Null => smelt_throw_not_iterable("object null"),
            _ => smelt_throw_not_iterable("value"),
        };
        smelt_live_iterator(move |at| items.get_index(at).map(|item| (at, item))).into_smelt_unknown()
    });
    let steps = SmeltGenerator::<SmeltUnknown, SmeltUnknown, SmeltUnknown>::from_erased(own, |value| value, |value| value, |value| value, |value| value);
    SmeltAsyncGenerator::<SmeltUnknown, SmeltUnknown, SmeltUnknown>::new(move |command| {
        let step = steps.try_resume(command);
        SmeltFuture::from_future(Box::pin(async move {
            Ok(match step? {
                SmeltGeneratorResult::Yielded(value) => SmeltGeneratorResult::Yielded(smelt_await_flatten(value).await?),
                SmeltGeneratorResult::Complete(value) => SmeltGeneratorResult::Complete(smelt_await_flatten(value).await?),
            })
        }))
    }).into_smelt_unknown()
}

// @smelt:item-end
