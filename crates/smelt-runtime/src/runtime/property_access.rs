// Reading and writing properties of erased values.

// Erased dynamic indexed assignment `target[key] = value`. Mirrors JS:
// an object gets a string property; an array with a numeric index sets
// (and extends) that element; an absent value or a primitive holds no
// property, so it throws; an array with a
// non-index key keeps its identity and stores that key in the named-property table.
// Centralizing this keeps each call site a single call instead of an
// inline `match` that repeats `SmeltUnknown` at every assignment.
// @smelt:item smelt_index_assign when unknown
fn smelt_index_assign(target: &mut SmeltUnknown, key: impl Into<JsString>, value: SmeltUnknown) {
    let key: JsString = key.into();
    /*@if construct*/if smelt_proxy_set(target, &key.to_string_lossy(), &value) { return; }/*@end*/
    match target {
        //~ A byte-backed host object's indexed slots are its bytes, not ordinary
        //~ record properties: `view[i] = byte` has to land in `bytes` so a later
        //~ `view[i]` read and a `slice()` observe it. Writes to any other key, or to
        //~ a record without byte storage, fall through to the property insert.
        SmeltUnknown::Object(map) if smelt_host_buffer_set_element(map, &key.to_string_lossy(), value.clone()) => {}
        //~ A keyed write through a reference instance's erased view reaches the
        //~ instance, as a `.field` write does; one through a class value
        //~ reaches the class's live static storage, leaving no stale own copy.
        SmeltUnknown::Object(map) => { /*@if write_through*/smelt_object_write_through(map, &key.to_string_lossy(), &value);/*@end*/ /*@if class_value*/let smelt_static_key = key.to_string_lossy(); let smelt_static_value = value.clone(); /*@end*/smelt_object_put(map, key, value);/*@if class_value*/ smelt_class_static_write(map, &smelt_static_key, &smelt_static_value);/*@end*/ }
        //~ A JavaScript function is an object, so a keyed write onto one is a
        //~ real store into its own-property bag (`smelt-runtime`'s `function_object.rs`) --
        //~ not a reason to replace the function with a record, which is what the
        //~ fallback arm below would do and which loses the callable.
        SmeltUnknown::Function(function) => { smelt_set_function_property(function, &key.to_string_lossy(), value); }
        //~ A JS array keeps being an array when a non-index key is written to it:
        //~ `a[0] = x` sets an element, `a.x = v` sets a named property in the
        //~ array's side table (`SmeltArray::props`).
        SmeltUnknown::Array(array) => {
            let key_text = key.to_string_lossy();
            if let Some(index) = smelt_canonical_array_index(&key_text) { array.set_index(index as usize, value); }
            else { array.set_named_property(key_text, value); }
        }
        other => smelt_set_non_object_property(other, key, value),
    }
}

// @smelt:item-end

// @smelt:item smelt_reflect_get when reflect_get
/// `Reflect.get(target, key, receiver)`: the read `target[key]`, a getter with
/// `receiver` as its `this`.
fn smelt_reflect_get(target: &SmeltUnknown, key: &SmeltUnknown, receiver: SmeltUnknown) -> SmeltUnknown {
    if let SmeltUnknown::Object(object) = target && let Some(accessor) = smelt_written_accessor(object, &JsString::from(smelt_property_key(key))) {
        return smelt_resolve_accessor(SmeltUnknown::Object(accessor), || receiver);
    }
    smelt_index_key(target, key)
}

// @smelt:item-end

// @smelt:item smelt_reflect_set when reflect_set
/// `Reflect.set(target, key, value, receiver)`: the write `target[key] = value`, and
/// whether it was made. A property that refuses it answers `false` where the
/// assignment throws. A setter gets `receiver` as its `this`; a value is stored in
/// it, which is the target unless the call names another object.
fn smelt_reflect_set(target: &SmeltUnknown, key: &SmeltUnknown, value: SmeltUnknown, receiver: Option<SmeltUnknown>) -> bool {
    let key = JsString::from(smelt_property_key(key));
    let receiver = receiver.unwrap_or_else(|| target.clone());
    if !matches!(target, SmeltUnknown::Object(_) | SmeltUnknown::Array(_) | SmeltUnknown::Function(_)/*@if py_value*/ | SmeltUnknown::Python(_)/*@end*/) {
        smelt_throw_builtin_error("TypeError", "Reflect.set called on non-object".to_owned());
    }
// @smelt:if construct
    //~ A `set` trap answers for its proxy. A receiver that is one stores in its
    //~ target: a trap that hands its own receiver on writes the object it traps.
    if let Some((held, handler)) = smelt_proxy_parts(target) {
        let Some(answer) = smelt_proxy_trap(&handler, "set", Vec::from([held.clone(), smelt_proxy_key(&key.to_string_lossy()), value.clone(), receiver])) else {
            return smelt_reflect_set(&held, &SmeltUnknown::String(key), value, None);
        };
        if let SmeltUnknown::Object(proxy) = target { smelt_proxy_sync(proxy); }
        return smelt_erased_truthy(&answer);
    }
    let mut holder = smelt_proxy_parts(&receiver).map_or_else(|| receiver.clone(), |(held, _)| held);
// @smelt:else
//=     let mut holder = receiver.clone();
// @smelt:end
// @smelt:if object_integrity
    for object in [target, &holder] {
        let level = smelt_unknown_integrity_id(object).map_or(0, |id| smelt_integrity_level(Some(id)));
        if level > 0 && smelt_unknown_refused_change(level, object, 0, &key.to_string_lossy()).is_some() { return false; }
    }
// @smelt:end
// @smelt:if boxed_primitives
    if [target, &holder].into_iter().any(|object| matches!(object, SmeltUnknown::Object(object) if smelt_refused_character_write(object, &key).is_some())) { return false; }
// @smelt:end
// @smelt:if define_properties
    if [target, &holder].into_iter().any(|object| smelt_property_holder(object).is_some_and(|id| !smelt_property_attributes(id, key.as_js_str()).writable)) { return false; }
// @smelt:end
    if let SmeltUnknown::Object(object) = target && let Some(accessor) = smelt_written_accessor(object, &key) {
        let Some(SmeltUnknown::Function(setter)) = accessor.get("__smelt_setter") else { return false };
// @smelt:if this_channel
        let _smelt_this_guard = smelt_push_this(receiver);
// @smelt:end
        (setter)(Vec::from([value])).unwrap_or_else(|error| smelt_panic_throw(error));
        return true;
    }
    smelt_index_assign(&mut holder, key, value);
    true
}

// @smelt:item-end

// @smelt:item smelt_delete_item when unknown
/// Delete the own property `key` of an array or a function (`delete value[key]`).
/// `false` for the `length` of an array, which cannot be deleted.
//~
//~ An emptied slot of an array reads `undefined`, as one of a typed list does.
fn smelt_delete_item(value: &SmeltUnknown, key: &JsString) -> bool {
    let key = key.to_string_lossy();
    match value {
        SmeltUnknown::Array(array) => {
            if key == "length" { return false; }
            match smelt_canonical_array_index(&key).map(|index| index as usize) {
                Some(index) => if index < array.len() { array.vacate(index); },
                None => SMELT_ARRAY_PROPS.with(|props| { if let Some(entry) = props.borrow_mut().entries.get_mut(&array.id()) { entry.props.retain(|(name, _)| *name != key); } }),
            }
        }
        SmeltUnknown::Function(function) => if let Some(bag) = smelt_canonical_function_identity(function).0.properties.borrow().as_ref() { bag.remove(&*key); },
        _ => {}
    }
    true
}

// @smelt:item-end

// @smelt:item smelt_deleted when unknown
/// What `delete value[key]` answers: `true`, or the `TypeError` strict code throws
/// when the property stays.
fn smelt_deleted(is_deleted: bool, value: &SmeltUnknown, key: &JsString) -> bool {
    if is_deleted { return true; }
    let key = key.to_string_lossy();
    /*@if construct*/if smelt_proxy_parts(value).is_some() { smelt_throw_builtin_error("TypeError", format!("'deleteProperty' on proxy: trap returned falsish for property '{key}'")); }/*@end*/
    //~ Besides a proxy only these two refuse: an array its `length`, a String object
    //~ its `length` and its characters. Another kind that does needs its name here.
    let holder = if matches!(value, SmeltUnknown::Array(_)) { "Array" } else { "String" };
    smelt_throw_builtin_error("TypeError", format!("Cannot delete property '{key}' of [object {holder}]"))
}

// @smelt:item-end

// @smelt:item smelt_set_non_object_property when unknown
/// The `TypeError` message for writing `key` on `target` in strict code, when
/// `target` is a value that holds no property: an absent one, or a primitive.
fn smelt_property_write_error(target: &SmeltUnknown, key: &JsString) -> Option<String> {
    /*@if boxed_primitives*/if let SmeltUnknown::Object(object) = target && let Some(refused) = smelt_refused_character_write(object, key) { return Some(refused); }/*@end*/
    /*@if define_properties*/if let SmeltUnknown::Object(object) = target { return smelt_read_only_write(object, key.as_js_str()); }/*@end*/
    let key = key.to_string_lossy();
    let name = match smelt_own_symbol_key_value(&key) { Some(SmeltUnknown::Symbol(symbol)) => smelt_symbol_to_string(&symbol), _ => key };
    let (kind, primitive) = match target {
        SmeltUnknown::Undefined | SmeltUnknown::Null => {
            let absent = if smelt_unknown_is_undefined(target) { "undefined" } else { "null" };
            return Some(format!("Cannot set properties of {absent} (setting '{name}')"));
        }
        SmeltUnknown::String(text) => {
            if name == "length" || smelt_canonical_array_index(&name).is_some_and(|index| (index as usize) < text.len()) {
                return Some(format!("Cannot assign to read only property '{name}' of string '{text}'"));
            }
            ("string", text.to_string())
        }
        SmeltUnknown::Symbol(symbol) => ("symbol", smelt_symbol_to_string(symbol)),
        SmeltUnknown::Bool(_) => ("boolean", smelt_property_key(target)),
        SmeltUnknown::Number(_) => ("number", smelt_property_key(target)),
        /*@if bigint*/SmeltUnknown::BigInt(_) => ("bigint", smelt_property_key(target)),/*@end*/
        _ => return None,
    };
    Some(format!("Cannot create property '{name}' on {kind} '{primitive}'"))
}

/// Write `key` on a value that is no object, array or function: JavaScript
/// throws for an absent value and for a primitive.
fn smelt_set_non_object_property(target: &mut SmeltUnknown, key: impl Into<JsString>, value: SmeltUnknown) {
    let key = key.into();
    //~ A Python instance is written through the object its class gives.
    // @smelt:if py_value
    if let SmeltUnknown::Python(held) = &*target && let SmeltUnknown::Object(view) = SmeltPyValue::clone(held).into_js() {
        smelt_object_put(&view, key.clone(), value.clone());
        /*@if write_through*/smelt_object_write_through(&view, &key.to_string(), &value);/*@end*/
        return;
    }
    // @smelt:end
    smelt_check_property_write(target, &key);
    *target = SmeltUnknown::Object(SmeltObject::new(Vec::from([(key, value)])));
}

/// Throw what writing `key` on `target` throws, if it does.
fn smelt_check_property_write(target: &SmeltUnknown, key: &JsString) {
    if let Some(message) = smelt_property_write_error(target, key) { smelt_throw_builtin_error("TypeError", message); }
}

/// Throw JavaScript's `TypeError` for an operation that needs an object and
/// was given an absent value (`delete v.x`, `Object.assign(v, ..)`).
#[allow(dead_code)]
fn smelt_throw_absent_object() -> ! { smelt_throw_builtin_error("TypeError", "Cannot convert undefined or null to object".to_owned()) }

// @smelt:item-end

// @smelt:item smelt_check_method when unknown & method_check
/// Throw what calling `method` on `value` throws when `value` has no such method.
//~ It stands before an operation the call was lowered to, which answers for a
//~ value it knows. A value whose members the runtime models (a host object, a
//~ class instance) is left to the operation: only a primitive, an array and a
//~ plain object are known here to lack a method.
fn smelt_check_method(value: &SmeltUnknown, method: &str, callee: &str) {
    let inherited = || smelt_object_prototype_member(method).is_some();
    let has = match value {
        SmeltUnknown::Undefined | SmeltUnknown::Null => smelt_throw_absent_member(value, method),
        SmeltUnknown::String(_) => smelt_string_has_method(method) || inherited(),
        SmeltUnknown::Number(_) => matches!(method, "toFixed" | "toPrecision" | "toExponential") || inherited(),
        SmeltUnknown::Bool(_) => inherited(),
        SmeltUnknown::Array(_) => smelt_array_has_method(method) || inherited(),
        SmeltUnknown::Object(object) if !object.store.borrow().has_internal_keys() => matches!(smelt_plain_object_field(object.get(method), method, || value.clone()), SmeltUnknown::Function(_) | SmeltUnknown::Object(_)),
        _ => true,
    };
    if !has { smelt_throw_not_callable(callee); }
}
/// Whether `Array.prototype` itself has `method`.
fn smelt_array_has_method(method: &str) -> bool {
    matches!(method, "at" | "concat" | "copyWithin" | "entries" | "every" | "fill" | "filter" | "find" | "findIndex" | "findLast" | "findLastIndex" | "flat" | "flatMap" | "forEach" | "includes" | "indexOf" | "join" | "keys" | "lastIndexOf" | "map" | "pop" | "push" | "reduce" | "reduceRight" | "reverse" | "shift" | "slice" | "some" | "sort" | "splice" | "toReversed" | "toSorted" | "toSpliced" | "unshift" | "values" | "with")
}
/// Whether `String.prototype` itself has `method`.
fn smelt_string_has_method(method: &str) -> bool {
    matches!(method, "at" | "charAt" | "charCodeAt" | "codePointAt" | "concat" | "endsWith" | "includes" | "indexOf" | "isWellFormed" | "lastIndexOf" | "localeCompare" | "match" | "matchAll" | "normalize" | "padEnd" | "padStart" | "repeat" | "replace" | "replaceAll" | "search" | "slice" | "split" | "startsWith" | "substr" | "substring" | "toLocaleLowerCase" | "toLocaleUpperCase" | "toLowerCase" | "toUpperCase" | "toWellFormed" | "trim" | "trimEnd" | "trimLeft" | "trimRight" | "trimStart")
}
// @smelt:item-end

// JavaScript property-key coercion: `obj[key]` stringifies whatever `key`
// is. Lives in the prelude rather than as a nested `fn` at every dynamic
// property-key site, which would make a generated file like es-toolkit's
// `compat/object/mergeWith` megabytes larger.
//
// A symbol key keeps its `__smelt_symbol:` prefix, which is the storage
// form symbol-keyed properties use, so a symbol round-trips as a distinct
// key rather than colliding with its own description string.
// @smelt:item smelt_property_key when unknown
fn smelt_property_key(value: &SmeltUnknown) -> String { /*@if object_to_primitive*/if let SmeltUnknown::Object(object) = value && let Some(primitive) = smelt_object_to_primitive(object, "string") { return smelt_property_key(&primitive); } /*@end*/match value { SmeltUnknown::String(value) => value.to_string(), SmeltUnknown::Symbol(value) => smelt_symbol_property_key(value), SmeltUnknown::Number(value) => smelt_number_to_string(*value), /*@if bigint*/SmeltUnknown::BigInt(value) => value.to_string(), /*@end*//*@if py_value*/SmeltUnknown::Python(value) => value.to_string(), /*@end*/SmeltUnknown::Bool(value) => value.to_string(), SmeltUnknown::Null => "null".to_owned(), SmeltUnknown::Undefined => "undefined".to_owned(), SmeltUnknown::Array(values) => values.clone().into_vec().iter().map(|value| if matches!(value, SmeltUnknown::Null | SmeltUnknown::Undefined) { String::new() } else { smelt_property_key(value) }).collect::<Vec<_>>().join(","), SmeltUnknown::Object(_) => "[object Object]".to_owned(), SmeltUnknown::Function(_) => "function () { [native code] }".to_owned(), SmeltUnknown::Promise(_) => "[object Promise]".to_owned() } }

// @smelt:item-end

// JavaScript `Array.prototype.concat` normalizes each argument with
// `IsConcatSpreadable`: an array contributes its elements, and any other
// value contributes itself as one element. When the argument's static
// type is erased the frontend cannot pick a side, so it emits
// `Rvalue::ConcatSpread` and the decision lands here, at runtime.
// @smelt:item smelt_concat_spread when concat_spread & unknown
fn smelt_concat_spread(value: SmeltUnknown) -> Vec<SmeltUnknown> { match value { SmeltUnknown::Array(values) => values.into_vec(), other => ::std::vec![other] } }

// @smelt:item-end

// One key test shared by every erased-Map accessor, so a read and a write
// cannot disagree about which entry a key names. A `{ __smelt_map: [..] }`
// entry is a two-element array, and Map key identity is SameValueZero.
// @smelt:item smelt_map_entry_key_is when unknown
/// Whether an erased Map entry (a `[key, value]` pair) is keyed by `key`.
fn smelt_map_entry_key_is(entry: &SmeltUnknown, key: &SmeltUnknown) -> bool {
    let SmeltUnknown::Array(pair) = entry else { return false };
    pair.get(0).is_some_and(|entry_key| entry_key.same_key(key))
}

//~ A property missing from a record's own entries, read through the
//~ prototype entries an erased object carries (`__smelt_proto:` for
//~ `Object.create`, `__smelt_method:` for a class method), else `undefined`.
#[allow(dead_code)]
fn smelt_record_inherited(record: &SmeltRecord<JsString, SmeltUnknown>, key: &str) -> SmeltUnknown { record.get(&JsString::from(format!("__smelt_proto:{key}"))).or_else(|| record.get(&JsString::from(format!("__smelt_method:{key}")))).unwrap_or(SmeltUnknown::Undefined) }

/// Whether `object` is an accessor marker: the erased form of an object
/// literal's `get`/`set`, holding its getter under `__smelt_get`, its setter
/// under `__smelt_setter` (not `__smelt_set`, the erased Set's tag), or both; one of a
/// base class without a setter also names that class (`__smelt_declared_by`).
#[allow(dead_code)]
fn smelt_is_accessor(object: &SmeltObject) -> bool {
    let keys = object.keys();
    !keys.is_empty() && keys.len() <= 2 && keys.iter().all(|key| key.eq_str("__smelt_get") || key.eq_str("__smelt_setter") || key.eq_str("__smelt_declared_by"))
}

/// What a property read of an object answers for the stored `value`: an
/// accessor (`{ __smelt_get: getter }`, an object literal's `get`) is
/// called, with the object the property was read from as its `this`, as
/// JavaScript's [[Get]] passes the receiver to a getter; an accessor with a
/// setter and no getter reads as `undefined`. `receiver` builds that object's
/// erased view and runs only for a getter.
#[allow(dead_code)]
fn smelt_resolve_accessor(value: SmeltUnknown, receiver: impl FnOnce() -> SmeltUnknown) -> SmeltUnknown {
    match value {
        SmeltUnknown::Object(accessor) if smelt_is_accessor(&accessor) => match accessor.get("__smelt_get") {
            Some(SmeltUnknown::Function(smelt_getter)) => {
// @smelt:if this_channel
                let _smelt_this_guard = smelt_push_this(receiver());
// @smelt:else
//=                 drop(receiver);
// @smelt:end
                (smelt_getter)(Vec::new()).unwrap_or_else(|error| smelt_panic_throw(error))
            }
            _ => SmeltUnknown::Undefined,
        },
        value => value,
    }
}

/// The accessor a write of the property `key` of `object` meets: the object's own,
/// else, where it has no such property, the one of its class or its prototype.
fn smelt_written_accessor(object: &SmeltObject, key: &JsString) -> Option<SmeltObject> {
    let accessor = |held: Option<SmeltUnknown>| match held { Some(SmeltUnknown::Object(found)) if smelt_is_accessor(&found) => Some(found), _ => None };
    if let Some(own) = object.get(key) { return accessor(Some(own)); }
    if !object.store.borrow().has_internal_keys() { return None; }
    let name = key.to_string_lossy();
    accessor(object.get(&format!("__smelt_method:{name}")).or_else(|| object.get(&format!("__smelt_proto:{name}"))))
}

/// `object[key] = value` as JavaScript's [[Set]] does it: an accessor of the
/// property runs its setter with `object` as `this`, or throws where it has only
/// a getter; any other key stores the value.
#[allow(dead_code)]
fn smelt_object_put(object: &SmeltObject, key: impl Into<JsString>, value: SmeltUnknown) {
    let key: JsString = key.into();
    /*@if boxed_primitives*/if let Some(refused) = smelt_refused_character_write(object, &key) { smelt_throw_builtin_error("TypeError", refused); }/*@end*/
    let installs = matches!(&value, SmeltUnknown::Object(new) if smelt_is_accessor(new));
    let Some(accessor) = (!installs).then(|| smelt_written_accessor(object, &key)).flatten() else {
// @smelt:if define_properties
        if let Some(refused) = smelt_read_only_write(object, key.as_js_str()) { smelt_throw_builtin_error("TypeError", refused); }
// @smelt:end
        object.insert(key, value);
        return;
    };
    let Some(SmeltUnknown::Function(setter)) = accessor.get("__smelt_setter") else {
        let class = match accessor.get("__smelt_declared_by").or_else(|| object.get("__smelt_class")) { Some(SmeltUnknown::String(name)) => name.to_string_lossy(), _ => "Object".to_owned() };
        smelt_throw_builtin_error("TypeError", format!("Cannot set property {} of #<{class}> which has only a getter", key.to_string_lossy()));
    };
// @smelt:if this_channel
    let _smelt_this_guard = smelt_push_this(SmeltUnknown::Object(object.clone()));
// @smelt:end
    (setter)(Vec::from([value])).unwrap_or_else(|error| smelt_panic_throw(error));
}

// @smelt:if guarded_write
/// Whether a write of the property `key` of `target` may run code of the program: a
/// setter, or the storage of an instance or a class behind the value.
fn smelt_write_may_run_code(target: &SmeltUnknown, key: &JsString) -> bool {
    match target {
        SmeltUnknown::Object(object) => SmeltRecord::<JsString, SmeltUnknown> { id: object.id, store: object.store.clone() }.smelt_is_view() || object.store.borrow().has_internal_keys() || smelt_written_accessor(object, key).is_some(),
        SmeltUnknown::Function(_) => true,
        _ => false,
    }
}

impl<K, V> SmeltRecord<K, V> {
    /// Whether this record is a view of another object, which its writes reach.
    fn smelt_is_view(&self) -> bool {
// @smelt:if live_views
        self.store.is_live()
// @smelt:else
//=         false
// @smelt:end
    }
}

// @smelt:end
impl SmeltRecord<JsString, SmeltUnknown> {
    /// This record as an erased object over the SAME store: the identity and
    /// every write are shared, which is what a getter's or setter's `this`
    /// must be.
    #[allow(dead_code)]
    fn shared_object(&self) -> SmeltObject { SmeltObject { id: self.id, store: self.store.clone() } }
}

/// `record[key] = value` on a string-keyed record of erased values, with
/// [[Set]]'s accessor rule (see `smelt_object_put`).
#[allow(dead_code)]
fn smelt_record_put(record: &SmeltRecord<JsString, SmeltUnknown>, key: impl Into<JsString>, value: SmeltUnknown) {
    smelt_object_put(&record.shared_object(), key, value);
}

/// An own value of the erased record `record`, read as a property read reads
/// it (`Object.values`, `Object.entries`): an accessor runs with the record as
/// its `this`, any other value is itself.
#[allow(dead_code)]
fn smelt_record_own_value(record: &SmeltRecord<JsString, SmeltUnknown>, value: SmeltUnknown) -> SmeltUnknown {
    smelt_resolve_accessor(value, || SmeltUnknown::Object(record.shared_object()))
}

/// The properties a copy of `value` takes (`{ ...value }`, `Object.assign`, an
/// object rest): its own enumerable ones, under string and symbol keys, each
/// read as a property read reads it, so an accessor runs.
//~
//~ The prototype's members and the markers that say what kind of object it is
//~ (its class, a `Map`'s entries, an error's `message`) are not among them, so
//~ the copy is a plain object. An array gives its indices and named
//~ properties, a string its code units, a function its members, a class value
//~ its static fields.
#[allow(dead_code)]
fn smelt_copied_properties(value: &SmeltUnknown) -> Vec<(JsString, SmeltUnknown)> {
    match value {
        SmeltUnknown::Object(object) => smelt_copied_entries(object),
        SmeltUnknown::Function(function) => smelt_function_members(function),
        SmeltUnknown::Array(values) => values.own_keys().into_iter().map(|key| { let value = smelt_get_array_field(values, &key); (key.into(), value) }).collect(),
        SmeltUnknown::String(text) => text.units().iter().enumerate().map(|(index, unit)| (JsString::from(index.to_string()), SmeltUnknown::String(JsString::from_units(&[*unit])))).collect(),
        _ => Vec::new(),
    }
}

/// The properties of `object` as a copy of it (`{ ...object }`,
/// `Object.assign`, an object rest) takes them: its own enumerable ones, each
/// read, so an accessor runs. What its prototype holds stays behind, and so
/// does the class of an instance: the copy is a plain object.
#[allow(dead_code)]
fn smelt_copied_entries(object: &SmeltObject) -> Vec<(JsString, SmeltUnknown)> {
    if let Some(elements) = smelt_host_buffer_own_elements(&SmeltUnknown::Object(object.clone())) { return elements.into_iter().enumerate().map(|(index, element)| (JsString::from(index.to_string()), element)).collect(); }
    /*@if construct*/smelt_proxy_sync(object);/*@end*/
    let shape = smelt_for_in_object_shape(object);
// @smelt:if class_value
    //~ A class value's own statics are in their storage.
    let statics = smelt_class_value_view(object);
    let entries = statics.as_ref().map_or_else(|| object.iter(), SmeltRecord::iter);
// @smelt:else
//=     let entries = object.iter();
// @smelt:end
    entries
        .filter(|(key, _)| smelt_is_for_in_shape_key(shape, key) || !shape.host && key.eq_str_prefix("__smelt_symbol")/*@if define_properties*/ && !smelt_is_hidden_property(object.id, key.as_js_str())/*@end*/)
        .map(|(key, value)| (key, smelt_resolve_accessor(value, || SmeltUnknown::Object(object.clone()))))
        .collect()
}

/// A dotted property read on a string-keyed record of erased values: the own
/// entry, else the prototype entries, with an accessor called.
#[allow(dead_code)]
fn smelt_record_property(record: &SmeltRecord<JsString, SmeltUnknown>, key: &(impl SmeltHostText + ?Sized)) -> SmeltUnknown { let key = key.host_text(); let key: &str = &key;
    smelt_resolve_accessor(record.get(&JsString::from(key)).unwrap_or_else(|| smelt_record_inherited(record, key)), || SmeltUnknown::Object(record.shared_object()))
}
// @smelt:item-end

// @smelt:item smelt_get_object_field
// @smelt:if unknown
//~ A plain object's own fields determine every read. A call slot affects
//~ invocation only, so an own hit on an otherwise plain callable also
//~ needs no prototype or host lookup. Check the actual key, never a
//~ fingerprint hit. Keep misses on callables and live views on the full
//~ path. Release storage borrows before the caller runs an accessor.
#[inline]
fn smelt_ordinary_field(map: &SmeltObject, field: &str) -> Option<SmeltUnknown> {
    let internal = map.store.borrow().internal;
    if internal == 0 { return Some(map.get(field).unwrap_or(SmeltUnknown::Undefined)); }
    if internal == 1 /*@if live_views*/&& !map.store.is_live() /*@end*/&& map.contains_key("__smelt_call") {
        return map.get(field);
    }
    None
}

fn smelt_get_object_field(map: &SmeltObject, field: &(impl SmeltHostText + ?Sized)) -> SmeltUnknown { let field = field.host_text(); let field: &str = &field;
    if let Some(own) = smelt_ordinary_field(map, field) { return smelt_resolve_accessor(own, || SmeltUnknown::Object(map.clone())); }
// @smelt:end
// @smelt:if vitest_mock
    //~ Vitest exposes a `.mock` accessor on every mock function carrying
    //~ its recorded activity (`mockFn.mock.calls`, `mockFn.mock.results`).
    //~ The erased mock object only stores the `__smelt_vitest_mock` marker
    //~ and its configuration methods, so synthesize the `.mock` object
    //~ from the live registry state on read. `calls` is an array of the
    //~ recorded argument arrays; `results` mirrors the recorded return
    //~ values, so `mockFn.mock.calls.length` flows through the ordinary
    //~ array-length path.
    if field == "mock" { if let Some(state) = smelt_vitest_mock_state(&SmeltUnknown::Object(map.clone())) { let state = state.borrow(); let calls = state.calls.iter().map(|call| SmeltUnknown::Array(call.clone().into())).collect::<Vec<_>>(); let results = state.results.clone(); let mock = SmeltObject::new(Vec::<(JsString, SmeltUnknown)>::new()); mock.insert("calls".to_owned(), SmeltUnknown::Array(calls.into())); mock.insert("results".to_owned(), SmeltUnknown::Array(results.into())); return SmeltUnknown::Object(mock); } }
// @smelt:end
// @smelt:if class_value
    //~ A class value answers its mutable statics from their live storage
    //~ (`smelt_class_static_write`), never from a copy; an own property wins.
    if let Some(value) = map.get("__smelt_method:__smelt_static_get").filter(|_| !map.contains_key(field)).and_then(|hook| match hook { SmeltUnknown::Function(getter) => getter(vec![SmeltUnknown::String(field.into())]).ok(), _ => None }).filter(|value| !matches!(value, SmeltUnknown::Undefined)) { return value; }
// @smelt:end
// @smelt:if unknown
    //~ An erased `Map` is a marker object `{ __smelt_map: [[k, v], ...] }`.
    //~ Real Maps expose `.size` through `Map.prototype`, which the marker
    //~ object does not store as an own field, so synthesize it from the entry
    //~ count when a `.size` read reaches an erased Map. This keeps generic
    //~ `unknown`-typed code that probes `value.size` (e.g. `isEmptyish`)
    //~ correct without materializing the typed `SmeltJsMap`.
    //~ Error markers do not store `name` as an own field (the base
    //~ `new Error(msg)` shape is just `{ __smelt_error, message }`). Real errors
    //~ inherit `name` from their prototype, so synthesize it when absent — from
    //~ the class name the marker records, which is what makes
    //~ `new TypeError('t').name` read `"TypeError"` rather than `"Error"`.
    if field == "name" && !map.contains_key("name") && !map.contains_key("__smelt_method:name") { if let Some(SmeltUnknown::String(class_name)) = map.get("__smelt_error") { return SmeltUnknown::String(class_name); } }
    if field == "stack" && let Some(stack) = smelt_first_stack(map) { return stack; }
    if field == "code" && !map.contains_key("code") && let Some(code) = smelt_dom_exception_code(map) { return code; }
    //~ A class instance answers `.constructor` with its interned per-class value.
    //~ An own `constructor` field still wins (source code can assign one), and a
    //~ plain object keeps `undefined` — which is what lets two plain objects pass
    //~ the `isPlainObject(a) && isPlainObject(b)` arm instead.
    //~ An instance of a class that is a new class at each evaluation of its
    //~ declaration carries the value of the one that built it.
    // @smelt:if evaluation_classes
    if field == "constructor" && !map.contains_key("constructor") && let Some(class @ SmeltUnknown::Object(_)) = map.get("__smelt_method:constructor") { return class; }
    // @smelt:end
    if field == "constructor" && !map.contains_key("constructor") { if let Some(SmeltUnknown::String(class_name)) = map.get("__smelt_class") { smelt_note_class_builder(map, &class_name); return smelt_class_value_of(&class_name.to_string_lossy()); } }
    //~ A class prototype answers `constructor` with its class, and a class
    //~ value answers `prototype` with its prototype: `C.prototype.constructor
    //~ === C` (docs/design/class-prototypes.md).
    if field == "constructor" && !map.contains_key("constructor") && let Some(tag) = smelt_class_prototype_tag(map) { return smelt_class_value_of(&tag.to_string_lossy()); }
    if field == "prototype" && !map.contains_key("prototype") && let Some(SmeltUnknown::String(covered)) = map.get("__smelt_class_value") { return smelt_class_prototype(covered.to_string_lossy().split(',').next().unwrap_or_default()); }
    //~ Byte-backed host objects (`ArrayBuffer`, `Buffer`, `DataView`, ...) hold
    //~ their storage in a `bytes` list, so an indexed read (`buffer[1]`, and the
    //~ `a[i]` walk es-toolkit's `isEqualWith` runs over a typed-array-tagged
    //~ value) must resolve against those bytes rather than answering
    //~ `undefined`. Non-index fields and non-byte-backed records are untouched.
    if let Some(element) = smelt_host_buffer_element(map, field) { return element; }
    //~ `blob.constructor === Blob` holds in JavaScript, and the clone specs
    //~ assert it on a cloned host object. A marker-bearing record therefore
    //~ answers `.constructor` with the interned constructor value for its
    //~ identity — the very object a bare `Blob` reference evaluates to. An own
    //~ `constructor` field still wins (source code can assign one), and an
    //~ unmarked record keeps `undefined`, which is what makes two plain objects
    //~ compare as equal instances.
    if field == "constructor" && !map.contains_key("constructor") { if let Some(class) = smelt_marker_constructor_class(map) { return smelt_builtin_namespace(class); } }
    //~ The ambient global object's properties ARE the modeled JavaScript
    //~ globals. `globalThis.Error` already resolved to the modeled
    //~ constructor through the static-member normalization in the frontend,
    //~ but the same read spelled with a runtime key (`globalThis[type]`, the
    //~ shape every lodash-derived typed-array/error spec loop uses) answered
    //~ `undefined`, so `new (globalThis[type])(...)` fabricated a
    //~ null-returning closure call and every value it produced compared
    //~ equal to every other. Resolving the name against the interned
    //~ builtin-constructor registry — the same table the static spelling
    //~ uses — makes the two spellings agree. A name this profile models no
    //~ constructor for is still genuinely absent, and an own field set on
    //~ the global object still wins.
    if map.contains_key("__smelt_global_object") && !map.contains_key(field) && smelt_builtin_construct_kind(field).is_some() { return smelt_builtin_namespace(field); }
    //~ A boxed string (`new String('ab')`) is an exotic String object: its
    //~ payload's own properties — `length` and the indexed characters — are
    //~ properties of the WRAPPER too, so `new String('ab').length` is 2 and
    //~ `[0]` is `"a"`. They are not stored as own entries (that would make
    //~ them enumerable and would double them in a clone), so they are
    //~ synthesized on read, exactly like the erased `Map`'s `.size` below. An
    //~ own field still wins, and the payload's *methods* stay on the
    //~ prototype rather than becoming own members.
    if let Some(SmeltUnknown::String(text)) = map.get("__smelt_string").and_then(|_| map.get("value")).filter(|_| !map.contains_key(field)) { if field == "length" { return SmeltUnknown::Number(smelt_units_to_number(text.len())); } if let Some(index) = smelt_canonical_array_index(field) { return text.char_at(index as usize).map_or(SmeltUnknown::Undefined, SmeltUnknown::String); } }
    //~ A builtin read as a value is a marker record (`smelt_builtin_namespace`),
    //~ and JavaScript answers property reads on it: `Array.prototype` is the
    //~ builtin's prototype object and `Array.isArray` is a function value. Both
    //~ are the functions their calls run. An own field still wins, and an
    //~ unmodeled member stays `undefined` rather than becoming a callable that
    //~ cannot run.
    if !map.contains_key(field) { if let Some(SmeltUnknown::String(class)) = map.get("__smelt_builtin_namespace").and_then(|_| map.get("name")) { if field == "prototype" { return smelt_builtin_prototype_object(&class.to_string_lossy()); } if let Some(member) = smelt_builtin_member_value(&class.to_string_lossy(), field) { return member; } } }
    if let Some(SmeltUnknown::String(class)) = map.get("__smelt_builtin_prototype") { if field == "constructor" && !map.contains_key("constructor") { return smelt_builtin_namespace(&class.to_string_lossy()); }/*@if prototype_members*/ if map.contains_key(field) { return map.get(field).unwrap_or(SmeltUnknown::Undefined); }/*@end*/ if let Some(member) = smelt_builtin_prototype_method(&class.to_string_lossy(), field) { return member; } }
    //~ A live view (`smelt_live_container`) answers from the typed container
    //~ it was erased from; its marker array is refreshed before any other
    //~ read below walks it.
    //~ `get`/`has` and the mutators ask the typed store directly (no refresh:
    //~ they never walk the marker array); `size` likewise.
// @smelt:if live_containers
    if ["__smelt_map", "__smelt_set", "__smelt_weakmap", "__smelt_weakset"].iter().any(|marker| map.contains_key(marker)) && smelt_live_hook(map).is_some() { match field { "size" => { if let Some(size) = smelt_live_container_call(map, "size", Vec::new()) { return size; } } "get" | "has" => { let view = map.clone(); let op = field.to_owned(); return SmeltUnknown::Function(::std::rc::Rc::new(move |args: Vec<SmeltUnknown>| Ok(smelt_live_container_call(&view, &op, args).unwrap_or(SmeltUnknown::Undefined)))); } "set" | "add" | "delete" | "clear" => {} _ => smelt_live_container_refresh(map) } }
// @smelt:end
    if field == "size" { if let Some(SmeltUnknown::Array(pairs)) = map.get("__smelt_map") { return SmeltUnknown::Number(pairs.len() as f64); } }
    //~ Same synthesis for an erased `Set` (`{ __smelt_set: [members...] }`):
    //~ real Sets expose `.size` through `Set.prototype`, absent from the marker
    //~ object's own fields, so derive it from the member count.
    if field == "size" { if let Some(SmeltUnknown::Array(members)) = map.get("__smelt_set") { return SmeltUnknown::Number(members.len() as f64); } }
    //~ Erased `Map` prototype methods, the exact counterpart of the erased-Set
    //~ block below. Only `.size` used to be synthesized, so every other
    //~ `Map.prototype` read on an erased Map answered `undefined` — and a
    //~ *call* of that `undefined` collapsed to a null callback rather than
    //~ failing, which made the miss silent. es-toolkit `isEqualWith` walks a
    //~ Map with `for (const [key, value] of a.entries())` after checking
    //~ `a.size !== b.size`: with `entries()` yielding nothing, the loop body
    //~ never ran and two same-size Maps with completely different contents
    //~ compared EQUAL.
    //~
    //~ Entries are read from the `{ __smelt_map: [[k, v], ...] }` marker array.
    //~ `get`/`has` apply SameValueZero (`same_key`) and take the FIRST
    //~ matching pair, which is the only one a Map can hold. `forEach` invokes
    //~ the callback with `(value, key, map)` per JS semantics — note the
    //~ argument order is the reverse of the stored pair. As in the erased-Set
    //~ block, the direct `m.forEach(cb)` spelling never reaches here: the
    //~ erased-iterable coercion claims it first and walks the marker array,
    //~ handing the callback `(entry, index)`. The arm covers the spellings that
    //~ do go through a field read (`m["forEach"]`, a detached method value).
    //~
    //~ The mutators (`set`/`delete`/`clear`) are synthesized too, because a
    //~ Map does NOT always reach a mutation site at its typed `SmeltJsMap`:
    //~ a declared `Map<K, V> | SomeCacheInterface` erases the whole union to
    //~ `SmeltUnknown`, and es-toolkit's `memoize` mutates its cache through
    //~ exactly that spelling (`cache.set(key, result)`). With the mutators
    //~ missing, the read answered `undefined`, the call collapsed to a null
    //~ callback, and every write vanished silently — a memoizing function
    //~ never memoized. The marker array is the map's own shared storage
    //~ (`SmeltArray` is an `Rc<RefCell<..>>` handle), so an insert, a delete
    //~ and a clear all land in the same entries every later read walks. Key
    //~ identity is SameValueZero (`same_key`) and the return values are
    //~ JavaScript's: `set` answers the map, `delete` a boolean, `clear`
    //~ `undefined`.
    //~ An erased `WeakMap` (`{ __smelt_weakmap: [..] }`) has the same store
    //~ but only `get`/`has`/`set`/`delete`: it is neither iterable nor sized.
    let weak_map = map.contains_key("__smelt_weakmap");
    if let Some(SmeltUnknown::Array(pairs)) = map.get(if weak_map { "__smelt_weakmap" } else { "__smelt_map" })
        && (!weak_map || matches!(field, "get" | "has" | "set" | "delete"))
    {
        //~ The live handle, kept alongside the read-only snapshot the accessors
        //~ below close over: a mutator must reach the shared storage, not a copy.
        let entry_store = pairs.clone();
        match field {
            "keys" | "values" => { let view = SmeltUnknown::Object(map.clone()); let part = usize::from(field == "values"); return SmeltUnknown::Function(::std::rc::Rc::new(move |_args: Vec<SmeltUnknown>| Ok(smelt_erased_collection_iterator(&view, move |item| match item { SmeltUnknown::Array(entry) => entry.get(part).unwrap_or(SmeltUnknown::Undefined), _ => SmeltUnknown::Undefined })))); }
            "entries" => { let view = SmeltUnknown::Object(map.clone()); return SmeltUnknown::Function(::std::rc::Rc::new(move |_args: Vec<SmeltUnknown>| Ok(smelt_erased_collection_iterator(&view, |item| match item { SmeltUnknown::Array(entry) => SmeltUnknown::Array(SmeltArray::new(entry.into_vec())), item => item })))); }
            "get" => { let store = entry_store; return SmeltUnknown::Function(::std::rc::Rc::new(move |args: Vec<SmeltUnknown>| { let needle = args.into_iter().next().unwrap_or(SmeltUnknown::Undefined); Ok(store.iter().find(|pair| smelt_map_entry_key_is(pair, &needle)).and_then(|pair| match pair { SmeltUnknown::Array(entry) => entry.get(1), _ => None }).unwrap_or(SmeltUnknown::Undefined)) })); }
            "has" => { let store = entry_store; return SmeltUnknown::Function(::std::rc::Rc::new(move |args: Vec<SmeltUnknown>| { let needle = args.into_iter().next().unwrap_or(SmeltUnknown::Undefined); Ok(SmeltUnknown::Bool(store.iter().any(|pair| smelt_map_entry_key_is(&pair, &needle)))) })); }
            "forEach" => { let receiver = SmeltUnknown::Object(map.clone()); return SmeltUnknown::Function(::std::rc::Rc::new(move |args: Vec<SmeltUnknown>| { if let Some(SmeltUnknown::Function(callback)) = args.into_iter().next() && let Some(mut next_item) = smelt_collection_steps(&receiver) { let mut from = 0_usize; while let Some((at, item)) = next_item(from) { from = at.saturating_add(1); if let SmeltUnknown::Array(entry) = item { let part = |at: usize| entry.get(at).unwrap_or(SmeltUnknown::Undefined); callback(vec![part(1), part(0), receiver.clone()])?; } } } Ok(SmeltUnknown::Undefined) })); }
// @smelt:if live_containers
            "set" | "delete" | "clear" if smelt_live_hook(map).is_some() => { let view = map.clone(); let receiver = SmeltUnknown::Object(map.clone()); let op = field.to_owned(); return SmeltUnknown::Function(::std::rc::Rc::new(move |args: Vec<SmeltUnknown>| { let answer = smelt_live_container_call(&view, &op, args).unwrap_or(SmeltUnknown::Undefined); smelt_live_container_refresh(&view); Ok(if op == "set" { receiver.clone() } else { answer }) })); }
// @smelt:end
            "set" => { let store = entry_store.clone(); let receiver = SmeltUnknown::Object(map.clone()); return SmeltUnknown::Function(::std::rc::Rc::new(move |args: Vec<SmeltUnknown>| { let mut args = args.into_iter(); let key = args.next().unwrap_or(SmeltUnknown::Undefined); let value = args.next().unwrap_or(SmeltUnknown::Undefined); let existing = store.iter().position(|pair| smelt_map_entry_key_is(&pair, &key)); let entry = SmeltUnknown::Array(vec![key, value].into()); match existing { Some(index) => store.set_index(index, entry), None => store.push(entry) } Ok(receiver.clone()) })); }
            "delete" => { let store = entry_store.clone(); return SmeltUnknown::Function(::std::rc::Rc::new(move |args: Vec<SmeltUnknown>| { let needle = args.into_iter().next().unwrap_or(SmeltUnknown::Undefined); let kept = store.iter().filter(|pair| !smelt_map_entry_key_is(pair, &needle)).collect::<Vec<_>>(); let removed = kept.len() != store.len(); store.replace_all(kept); Ok(SmeltUnknown::Bool(removed)) })); }
            "clear" => { let store = entry_store.clone(); return SmeltUnknown::Function(::std::rc::Rc::new(move |_args: Vec<SmeltUnknown>| { store.replace_all(Vec::new()); Ok(SmeltUnknown::Undefined) })); }
            _ => {}
        }
    }
    //~ Erased `Set` prototype methods. A real Set exposes
    //~ `values`/`keys`/`entries`/`has`/`forEach` through `Set.prototype`, which
    //~ the `{ __smelt_set: [...] }` marker object does not store as own fields.
    //~ Synthesize them so generic `unknown`-typed code that iterates or probes
    //~ an erased Set (e.g. `es-toolkit` `isEqualWith`'s `Array.from(a.values())`
    //~ membership walk) sees the members instead of `undefined`. Each returns a
    //~ fresh closure over a clone of the member array. `values`/`keys` yield the
    //~ member array (Set keys equal values); `entries` yields `[value, value]`
    //~ pairs; `has` applies SameValueZero (`same_key`); `forEach` invokes the
    //~ callback with `(value, value, set)` per JS semantics.
    //~ An erased `WeakSet` has only `add`/`has`/`delete` (see `WeakMap` above).
    let weak_set = map.contains_key("__smelt_weakset");
    if let Some(SmeltUnknown::Array(members)) = map.get(if weak_set { "__smelt_weakset" } else { "__smelt_set" })
        && (!weak_set || matches!(field, "add" | "has" | "delete"))
    {
        let member_store = members.clone();
        match field {
            "values" | "keys" | "entries" => { let view = SmeltUnknown::Object(map.clone()); let pairs = field == "entries"; return SmeltUnknown::Function(::std::rc::Rc::new(move |_args: Vec<SmeltUnknown>| Ok(smelt_erased_collection_iterator(&view, move |member| if pairs { SmeltUnknown::Array(SmeltArray::new(::std::vec![member.clone(), member])) } else { member })))); }
            "has" => { let store = member_store; return SmeltUnknown::Function(::std::rc::Rc::new(move |args: Vec<SmeltUnknown>| { let needle = args.into_iter().next().unwrap_or(SmeltUnknown::Undefined); Ok(SmeltUnknown::Bool(store.iter().any(|member| member.same_key(&needle)))) })); }
            //~ The mutators write the marker's own member array in place, so every
            //~ alias of the erased set sees them (`new (Cache || Set)()`).
            //~ A live view instead writes the typed set it was erased from and
            //~ refreshes its marker array.
// @smelt:if live_containers
            "add" | "delete" | "clear" if smelt_live_hook(map).is_some() => { let view = map.clone(); let receiver = SmeltUnknown::Object(map.clone()); let op = field.to_owned(); return SmeltUnknown::Function(::std::rc::Rc::new(move |args: Vec<SmeltUnknown>| { let answer = smelt_live_container_call(&view, &op, args).unwrap_or(SmeltUnknown::Undefined); smelt_live_container_refresh(&view); Ok(if op == "add" { receiver.clone() } else { answer }) })); }
// @smelt:end
            "add" => { let store = member_store; let receiver = SmeltUnknown::Object(map.clone()); return SmeltUnknown::Function(::std::rc::Rc::new(move |args: Vec<SmeltUnknown>| { let value = args.into_iter().next().unwrap_or(SmeltUnknown::Undefined); if !store.iter().any(|member| member.same_key(&value)) { store.push(value); } Ok(receiver.clone()) })); }
            "delete" => { let store = member_store; return SmeltUnknown::Function(::std::rc::Rc::new(move |args: Vec<SmeltUnknown>| { let needle = args.into_iter().next().unwrap_or(SmeltUnknown::Undefined); let kept = store.iter().filter(|member| !member.same_key(&needle)).collect::<Vec<_>>(); let removed = kept.len() != store.len(); store.replace_all(kept); Ok(SmeltUnknown::Bool(removed)) })); }
            "clear" => { let store = member_store; return SmeltUnknown::Function(::std::rc::Rc::new(move |_args: Vec<SmeltUnknown>| { store.replace_all(Vec::new()); Ok(SmeltUnknown::Undefined) })); }
            "forEach" => { let receiver = SmeltUnknown::Object(map.clone()); return SmeltUnknown::Function(::std::rc::Rc::new(move |args: Vec<SmeltUnknown>| { if let Some(SmeltUnknown::Function(callback)) = args.into_iter().next() && let Some(mut next_item) = smelt_collection_steps(&receiver) { let mut from = 0_usize; while let Some((at, member)) = next_item(from) { from = at.saturating_add(1); callback(vec![member.clone(), member, receiver.clone()])?; } } Ok(SmeltUnknown::Undefined) })); }
            _ => {}
        }
    }
    //~ A missing property reads as JS `undefined`, distinct from an
    //~ explicit `null` value (`obj.missing === undefined`, `!== null`).
    //~ Prototype-chain read. `Object.create(proto)` stores the prototype's
    //~ members behind a `__smelt_proto:` prefix so they stay out of own-key
    //~ enumeration; an own field shadows the inherited one, exactly as in JS.
    //~ A class instance answers a method read from its prototype slot, the
    //~ same way `Object.create(proto)` answers an inherited property from
    //~ `__smelt_proto:`. Both are consulted only after the own property
    //~ misses, exactly as JavaScript's prototype chain does.
    let smelt_field_value = match map.get(field) { Some(value) => Some(value), None => match map.get(&format!("__smelt_proto:{field}")) { Some(value) => Some(value), None if field.starts_with('#') => None, None => map.get(&format!("__smelt_method:{field}")).or_else(|| match map.get("__smelt_class") { Some(SmeltUnknown::String(tag)) => smelt_class_inherited_method(&tag.to_string_lossy(), field), _ => None }) } };
    smelt_resolve_accessor(smelt_field_value.unwrap_or(SmeltUnknown::Undefined), || SmeltUnknown::Object(map.clone()))
}

// @smelt:end
// @smelt:item-end

// `Object.prototype`'s members, as a lookup FALLBACK rather than stored
// entries.
//
// In JavaScript every plain object inherits them: `'toString' in {}` is
// `true`, `({}).toString` is a function, and `({}).toString ===
// Object.prototype.toString` — one function, on the prototype, so any two
// reads are `===`. Smelt models an object as its own entries, so these
// members have to come from somewhere else, and they must NOT be entries:
// enumeration (`Object.keys`, `for...in`), structural equality and JSON
// would then see them, making `{}` a two-key object unequal to `{}`.
//
// Each member is built once per key and cached with one canonical identity
// (`smelt_method_identity`, the same registry class-method reads use),
// which is what makes the `===` above hold. The receiver is taken from the
// first argument, matching the explicit-`this` spelling
// (`Object.prototype.toString.call(v)`); the frontend lowers that spelling
// to a direct helper call, so this path serves value-position reads
// (`const f = Object.prototype.toString`) and presence checks.
//
// `constructor` is deliberately NOT in the table: `smelt_get_object_field`
// already answers it for a class instance and for a marker-bearing host
// record, and a plain object answering `undefined` there is what lets
// es-toolkit `isEqualWith` fall through to its `isPlainObject(a) &&
// isPlainObject(b)` arm.
// @smelt:item SMELT_OBJECT_PROTOTYPE_MEMBERS when unknown
thread_local! {
    //~ One cached `Object.prototype` member value per key, so repeated reads are `===`.
    static SMELT_OBJECT_PROTOTYPE_MEMBERS: ::std::cell::RefCell<::std::collections::HashMap<&'static str, SmeltUnknown>> = ::std::cell::RefCell::new(::std::collections::HashMap::new());
}

/// Apply one `Object.prototype` member to an explicit receiver.
fn smelt_object_prototype_apply(member: &str, args: Vec<SmeltUnknown>) -> SmeltUnknown {
    let mut args = args.into_iter();
    let receiver = args.next().unwrap_or(SmeltUnknown::Undefined);
    match member {
        "Object.prototype.toString" | "Object.prototype.toLocaleString" => SmeltUnknown::String(smelt_object_to_string_tag(&receiver).into()),
        "Object.prototype.valueOf" => smelt_unbox_primitive(receiver),
        "Object.prototype.hasOwnProperty" | "Object.prototype.propertyIsEnumerable" => { let key = smelt_property_key(&args.next().unwrap_or(SmeltUnknown::Undefined)); SmeltUnknown::Bool(smelt_has_own_property(&receiver, &key)/*@if define_properties*/ && (member == "Object.prototype.hasOwnProperty" || smelt_lists_property(&receiver, &*key))/*@end*/) }
        //~ `isPrototypeOf` asks whether the receiver appears on the argument's
        //~ prototype CHAIN: walk `smelt_prototype_sentinel` from the argument,
        //~ comparing each link with the receiver by identity (an object) or by
        //~ spelling (an opaque `"__smelt_proto:*"` sentinel). The walk stops at
        //~ `null`, or where a link no longer advances.
        "Object.prototype.isPrototypeOf" => {
            let mut current = args.next().unwrap_or(SmeltUnknown::Undefined);
            //~ A chain is finite (`setPrototypeOf` refuses a cycle in JavaScript),
            //~ so the bound only guards against a link table Smelt got wrong.
            let mut steps = 0_u32;
            if !matches!(current, SmeltUnknown::Object(_) | SmeltUnknown::Array(_) | SmeltUnknown::Promise(_) | SmeltUnknown::Function(_)) { return SmeltUnknown::Bool(false); }
            loop {
                let next = smelt_prototype_sentinel(&current);
                let same = |left: &SmeltUnknown, right: &SmeltUnknown| match (left, right) { (SmeltUnknown::Object(left), SmeltUnknown::Object(right)) => left.id == right.id, (SmeltUnknown::String(left), SmeltUnknown::String(right)) => left == right, _ => false };
                steps += 1;
                if steps > 10_000 || matches!(next, SmeltUnknown::Null | SmeltUnknown::Undefined) || same(&next, &current) { return SmeltUnknown::Bool(false); }
                if same(&next, &receiver) { return SmeltUnknown::Bool(true); }
                current = next;
            }
        }
        _ => SmeltUnknown::Bool(false),
    }
}

/// Whether every object that has a prototype answers `key` through `Object.prototype`.
fn smelt_is_object_prototype_name(key: &str) -> bool {
    matches!(key, "constructor" | "__proto__" | "__defineGetter__" | "__defineSetter__" | "__lookupGetter__" | "__lookupSetter__") || smelt_object_prototype_member(key).is_some()
}

/// Read an `Object.prototype` member, or `None` when the name is not one.
//~ Its `this` is the receiver: a method call (`proto.isPrototypeOf(x)`) and
//~ `.call(receiver, ..)` both install it on the `this` channel, and the
//~ member passes it on as the leading argument `smelt_object_prototype_apply`
//~ reads. A program with no channel never reaches a member that way.
fn smelt_object_prototype_member(field: &str) -> Option<SmeltUnknown> {
// @smelt:if prototype_members
    if let Some(member) = smelt_prototype_own_member("Object", field) { return Some(member); }
// @smelt:end
    let key: &'static str = match field {
        "toString" => "Object.prototype.toString",
        "toLocaleString" => "Object.prototype.toLocaleString",
        "valueOf" => "Object.prototype.valueOf",
        "hasOwnProperty" => "Object.prototype.hasOwnProperty",
        "isPrototypeOf" => "Object.prototype.isPrototypeOf",
        "propertyIsEnumerable" => "Object.prototype.propertyIsEnumerable",
        _ => return None,
    };
    Some(SMELT_OBJECT_PROTOTYPE_MEMBERS.with(|members| members.borrow_mut().entry(key).or_insert_with(|| { let function: ::std::rc::Rc<dyn Fn(Vec<SmeltUnknown>) -> Result<SmeltUnknown, Box<dyn std::error::Error>>> = ::std::rc::Rc::new(move |args: Vec<SmeltUnknown>| { /*@if this_channel*/let args = { let mut all = ::std::vec![smelt_this()]; all.extend(args); all };/*@end*/ Ok(smelt_object_prototype_apply(key, args)) }); smelt_link_function_identity_key(&function, smelt_method_identity(key)); SmeltUnknown::Function(function) }).clone()))
}

// @smelt:item-end

// Property reads on an erased ARRAY. A JS array answers `length`, its
// element indices, the named properties written through its side table
// (own properties, so they shadow the prototype), and then
// `Array.prototype`'s methods; anything else is `undefined`.
// @smelt:item smelt_get_array_field when unknown
/// Read a property off an erased JavaScript array (`arr.k` / `arr[k]`).
fn smelt_get_array_field(values: &SmeltArray, field: &(impl SmeltHostText + ?Sized)) -> SmeltUnknown { let field = field.host_text(); let field: &str = &field;
    if field == "length" { return SmeltUnknown::Number(values.len() as f64); }
    if let Some(index) = smelt_canonical_array_index(field) { return values.get(index as usize).unwrap_or(SmeltUnknown::Undefined); }
    values.named_property(field).or_else(|| smelt_unbound_prototype_method(SmeltPrototypeFamily::Array, &SmeltUnknown::Array(values.clone()), field)).unwrap_or(SmeltUnknown::Undefined)
}

//~ One erased property read for every receiver shape, so `v.k` and `v[k]`
//~ cannot diverge and each rule (marker records, array named properties,
//~ the `Object.prototype` fallback) lands in one place.
//~
//~ Last stop of the chain is `Object.prototype`, whose members every object
//~ inherits — so a read that found no own entry (and no `__smelt_proto:` /
//~ `__smelt_method:` level, both resolved inside `smelt_get_object_field`)
//~ resolves there rather than answering `undefined` for `toString` or
//~ `hasOwnProperty`. It sits HERE, at the property-read seam, and not
//~ inside `smelt_get_object_field`, because helpers that ask that function
//~ for a user-defined OWN override (`smelt_value_of_method`,
//~ `smelt_function_method`) must not be handed the inherited member.
//~
//~ The `"__smelt_proto:object"` arm is the prototype SENTINEL: Smelt
//~ represents `Object.prototype` (and `Object.getPrototypeOf({})`) as that
//~ opaque string rather than as a record, precisely so its members do not
//~ become enumerable entries of every object created from it. A member read
//~ on the sentinel resolves through the same fallback table an ordinary
//~ object uses, which is what makes `Object.prototype.toString` a value.
//~
//~ A FUNCTION is an object too, and its own properties live in the
//~ identity-keyed bag (`smelt-runtime`'s `function_object.rs`) because an
//~ `Rc<dyn Fn(..)>` has nowhere to store them. Routing the read there is
//~ what makes `f.prototype` an object rather than `undefined`, and what
//~ lets a property source code wrote onto a function read back.
/// What a read of `field` answers from a PLAIN object -- one holding no
/// `__smelt` key, so no marker, slot, proxy or host member answers for it --
/// whose own entry for `field` is `own`: the entry (an accessor called with
/// `receiver()` as its `this`), else `Object.prototype`'s member. It is
/// `smelt_get_unknown_field`'s answer for such an object, which reads
/// through it; a typed record erased only to read one field asks it
/// directly instead of building the whole object first.
#[allow(dead_code)]
fn smelt_plain_object_field(own: Option<SmeltUnknown>, field: &str, receiver: impl FnOnce() -> SmeltUnknown) -> SmeltUnknown {
    match smelt_resolve_accessor(own.unwrap_or(SmeltUnknown::Undefined), receiver) { SmeltUnknown::Undefined if field == "constructor" => smelt_builtin_namespace("Object"), SmeltUnknown::Undefined => smelt_object_prototype_member(field).unwrap_or(SmeltUnknown::Undefined), value => value }
}

/// Throw JavaScript's `TypeError` for reading `field` off an absent value.
fn smelt_throw_absent_member(value: &SmeltUnknown, field: &str) -> ! {
    let absent = if smelt_unknown_is_undefined(value) { "undefined" } else { "null" };
    smelt_throw_builtin_error("TypeError", format!("Cannot read properties of {absent} (reading '{field}')"))
}

/// Read a property off any erased value (JS `value.field`); an absent value throws.
fn smelt_get_unknown_field(value: &SmeltUnknown, field: &(impl SmeltHostText + ?Sized)) -> SmeltUnknown { let field = field.host_text(); let field: &str = &field;
    /*@if construct*/if let Some(answer) = smelt_proxy_get(value, field) { return answer; }/*@end*/
// @smelt:if prototype_members
    if let Some(member) = smelt_added_member(value, field) { return member; }
// @smelt:end
    match value {
        SmeltUnknown::Object(object) if object.contains_key("__smelt_unmodeled") => value.clone(),
        //~ A marker-bearing host record resolves its MODELED MEMBERS first.
        //~ `smelt_host_method` answers `None` for a record with an own key of
        //~ that name, so an own property still wins as JavaScript's own-property
        //~ lookup does; what changes is that `(headers as any).get` is the
        //~ header list's `get` rather than `undefined`. The sibling erased-read
        //~ path in `place.rs` already asked; this one did not, so the same read
        //~ answered differently depending on which spelling reached it.
        SmeltUnknown::Object(map) if !map.store.borrow().has_internal_keys() => smelt_plain_object_field(map.get(field), field, || value.clone()),
        //~ A function with properties of its own is stored as an object holding
        //~ the function: what it does not own (`name`, `length`, `call`) is the
        //~ function's to answer.
        SmeltUnknown::Object(map) => match smelt_host_method(map, field).unwrap_or_else(|| smelt_get_object_field(map, field)) { SmeltUnknown::Undefined if let Some(SmeltUnknown::Function(smelt_call)) = map.get("__smelt_call") => smelt_get_unknown_field(&SmeltUnknown::Function(smelt_call), field), SmeltUnknown::Undefined if field == "constructor" => smelt_builtin_namespace("Object"), /*@if boxed_primitives*/SmeltUnknown::Undefined if let Some(member) = smelt_boxed_primitive(map).map(|primitive| smelt_get_unknown_field(&primitive, field)).filter(|member| !matches!(member, SmeltUnknown::Undefined)) => member, /*@end*/SmeltUnknown::Undefined => smelt_object_prototype_member(field).unwrap_or(SmeltUnknown::Undefined), value => value },
        //~ `value.constructor` of a primitive or array is its builtin: the same
        //~ interned value the bare global reads, so `===` holds.
        SmeltUnknown::Array(_) if field == "constructor" => smelt_builtin_namespace("Array"),
        SmeltUnknown::Number(_) if field == "constructor" => smelt_builtin_namespace("Number"),
        SmeltUnknown::Bool(_) if field == "constructor" => smelt_builtin_namespace("Boolean"),
        /*@if bigint*/SmeltUnknown::BigInt(_) if field == "constructor" => smelt_builtin_namespace("BigInt"),/*@end*/
        SmeltUnknown::Symbol(_) if field == "constructor" => smelt_builtin_namespace("Symbol"),
        SmeltUnknown::String(text) if field == "constructor" && !text.starts_with("__smelt_proto:") => smelt_builtin_namespace("String"),
        SmeltUnknown::Array(values) => smelt_get_array_field(values, field),
        SmeltUnknown::String(marker) if *marker == "__smelt_proto:object" => smelt_object_prototype_member(field).unwrap_or(SmeltUnknown::Undefined),
        //~ An erased STRING answers `length`, its character indices and the
        //~ `String.prototype` methods (`smelt-runtime`'s `erased_method.rs`). The other
        //~ `__smelt_proto:` strings are prototype SENTINELS rather than source
        //~ text, so they keep answering `undefined` as before.
        SmeltUnknown::String(text) if !text.starts_with("__smelt_proto:") => smelt_get_string_field(text, field),
        //~ An erased NUMBER answers `Number.prototype`'s methods, then
        //~ `Object.prototype`'s, as the function arm below does.
        SmeltUnknown::Number(_) => smelt_unbound_prototype_method(SmeltPrototypeFamily::Number, value, field).or_else(|| smelt_object_prototype_member(field)).unwrap_or(SmeltUnknown::Undefined),
        //~ Every function inherits `constructor` from `Function.prototype`:
        //~ `value.constructor && value.call && value.apply` is how libraries
        //~ recognise one.
        //~ `call`/`apply`/`bind` read as VALUES (`f.bind(x)` lowers to a read
        //~ and a call) are `Function.prototype`'s, bound to this function.
        //~ A function an unmodeled import was assigned onto answers that import for
        //~ a member it lacks (see `smelt_unknown_assign`).
        SmeltUnknown::Function(function) => match smelt_function_value_property(function, field) { SmeltUnknown::Undefined if field == "constructor" => smelt_builtin_namespace("Function"), SmeltUnknown::Undefined if matches!(field, "call" | "apply" | "bind") => smelt_function_method(value.clone(), field), SmeltUnknown::Undefined => match smelt_function_value_property(function, "__smelt_method:__smelt_unmodeled") { SmeltUnknown::Undefined => smelt_object_prototype_member(field).unwrap_or(SmeltUnknown::Undefined), unmodeled => unmodeled }, value => value },
        //~ A PROMISE reached dynamically still has its continuation members: the
        //~ typed `p.catch(f)` lowers to an `AsyncOp`, and this is the same
        //~ operation for a promise the static types lost (see
        //~ `smelt_promise_member`).
        SmeltUnknown::Promise(promise) => smelt_promise_member(promise, field),
        SmeltUnknown::Undefined | SmeltUnknown::Null => smelt_throw_absent_member(value, field),
        //~ A Python instance is the object its class gives.
        // @smelt:if py_value
        SmeltUnknown::Python(held) => smelt_get_unknown_field(&SmeltPyValue::clone(held).into_js(), field),
        // @smelt:end
        _ => SmeltUnknown::Undefined,
    }
}

//~ The computed read `value[key]` of JavaScript, for an erased receiver: the
//~ key becomes a property key (`ToPropertyKey`) and the read is the one
//~ property chain `value.field` takes, so `a[k]` and `a.k` cannot diverge.
//~ A number that is an array index (a non-negative integer below 2^32 - 1)
//~ reads the element or UTF-16 unit directly, without formatting it; every
//~ other number is the property its string names, so `a[-1]`, `a[1.5]` and
//~ `a[NaN]` read the properties `"-1"`, `"1.5"` and `"NaN"` (normally
//~ `undefined`), never an element. One helper per read site replaces the inline
//~ `match` the emitter used to repeat at every site.
/// Read the element or property `index` of an erased value (JS `value[index]`, `index` a number).
fn smelt_index_number(value: &SmeltUnknown, index: f64) -> SmeltUnknown {
    if index >= 0.0 && index.fract() == 0.0 && index < 4_294_967_295.0 {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let position = index as usize;
        match value {
            SmeltUnknown::Array(values) => return values.get(position).unwrap_or(SmeltUnknown::Undefined),
            SmeltUnknown::String(text) if !text.starts_with("__smelt_proto:") => return text.char_at(position).map_or(SmeltUnknown::Undefined, SmeltUnknown::String),
            _ => {}
        }
    }
    smelt_get_unknown_field(value, &smelt_number_to_string(index))
}

/// Read the property `key` of an erased value (JS `value[key]`, `key` of any type).
fn smelt_index_key(value: &SmeltUnknown, key: &SmeltUnknown) -> SmeltUnknown {
    match key {
        SmeltUnknown::Number(index) => smelt_index_number(value, *index),
        key => smelt_get_unknown_field(value, &smelt_property_key(key)),
    }
}

//~ The two JavaScript property-PRESENCE tests, kept next to the
//~ property-read chain above so the three cannot drift apart.
//~
//~ `Object.hasOwn(value, key)` (and `hasOwnProperty` /
//~ `propertyIsEnumerable`, which Smelt's object model cannot tell apart
//~ from it) answers only for the value's OWN properties, while
//~ `key in value` continues onto the prototype chain -- so
//~ `Object.hasOwn({}, 'toString')` is `false` and `'toString' in {}` is
//~ `true`. Which of the two a containment test wants is carried on
//~ `Rvalue::DictContainsKey` as `PropertyLookup`; emitting one fused
//~ disjunction for both spellings, as the erased containment path used to,
//~ is necessarily wrong for one of them.
//~
//~ "Own" includes the properties Smelt SYNTHESIZES rather than stores as
//~ record entries -- an array's `length` and in-range indices, a boxed
//~ string wrapper's `length` and character indices, a byte view's decoded
//~ elements. Those are own properties in JavaScript too (storing them as
//~ entries is what Smelt avoids, because it would make them enumerable and
//~ would double them in a clone), so they belong here and not on the
//~ prototype half.
/// Whether a boxed-`String` wrapper answers `key` as one of its OWN properties.
fn smelt_boxed_string_own_property(map: &SmeltObject, key: &str) -> bool { let Some(SmeltUnknown::String(text)) = map.get("__smelt_string").and_then(|_| map.get("value")) else { return false; }; key == "length" || smelt_canonical_array_index(key).is_some_and(|index| (index as usize) < text.len()) }
// @smelt:if boxed_primitives
/// Node's message for a write of a character or the `length` of a `String` object.
fn smelt_refused_character_write(object: &SmeltObject, key: &JsString) -> Option<String> {
    let key = key.to_string_lossy();
    smelt_boxed_string_own_property(object, &key).then(|| format!("Cannot assign to read only property '{key}' of object '[object String]'"))
}
// @smelt:end
/// Whether `value` has `key` as an own property (JS `Object.hasOwn`).
fn smelt_has_own_property(value: &SmeltUnknown, key: &(impl SmeltHostText + ?Sized)) -> bool { let key = key.host_text(); let key: &str = &key;
    match value {
        SmeltUnknown::Object(map) if let Some(marker) = smelt_host_buffer_marker(map) => smelt_host_buffer_element_kind(marker).is_some() && smelt_host_buffer_element(map, key).is_some(),
// @smelt:if class_own_names
        SmeltUnknown::Object(map) if smelt_class_own_names(map).is_some() => smelt_own_property_keys(value).into_iter().any(|owned| smelt_property_key(&owned) == key),
// @smelt:end
// @smelt:if own_names
        SmeltUnknown::Null | SmeltUnknown::Undefined => smelt_throw_builtin_error("TypeError", "Cannot convert undefined or null to object".to_owned()),
// @smelt:end
        //~ A class value owns its `prototype`, which a read answers from the
        //~ interned class prototype rather than a stored entry.
        SmeltUnknown::Object(map) => map.contains_key(key) || smelt_boxed_string_own_property(map, key) || /*@if class_value*/smelt_class_value_property(map, key) == Some(true) || /*@end*/(key == "prototype" && map.contains_key("__smelt_class_value")),
        SmeltUnknown::Array(values) => key == "length" || values.named_keys().contains(&key.to_owned()) || smelt_canonical_array_index(key).is_some_and(|index| (index as usize) < values.len() && !values.is_hole(index as usize)),
        SmeltUnknown::String(text) => key == "length" || smelt_canonical_array_index(key).is_some_and(|index| (index as usize) < text.len()),
        //~ Every function owns `name` and `length`; a constructor (a `function`
        //~ declaration or expression, a class) owns its `prototype`, an arrow
        //~ or a method does not; an expando property is its own too.
        SmeltUnknown::Function(function) => match key {
            "name" | "length" => true,
            "prototype" => !matches!(smelt_function_value_property(function, key), SmeltUnknown::Undefined),
            _ => smelt_function_members(function).iter().any(|(owned, _)| owned == key),
        },
        _ => false,
    }
}

//~ The prototype half. An erased `Map`/`Set` marker record exposes `size`
//~ through its prototype (mirroring the virtual `.size` synthesized in
//~ `smelt_get_object_field`), `Symbol.iterator` is on `Array.prototype`
//~ and `String.prototype`, and every object -- array and string wrapper
//~ included -- inherits `Object.prototype`'s members.
// @smelt:if own_names
/// Throw JavaScript's `TypeError` for `key in value` when `value` is no object.
fn smelt_check_in_operand(value: &SmeltUnknown, key: &str) {
    if !matches!(value, SmeltUnknown::Object(_) | SmeltUnknown::Array(_) | SmeltUnknown::Function(_) | SmeltUnknown::Promise(_)) { smelt_throw_builtin_error("TypeError", format!("Cannot use 'in' operator to search for '{key}' in {}", smelt_erased_to_js_string(value))); }
}

// @smelt:end
/// Whether `value` has `key` as an own OR inherited property (JS `key in value`).
fn smelt_has_property(value: &SmeltUnknown, key: &(impl SmeltHostText + ?Sized)) -> bool { let key = key.host_text(); let key: &str = &key;
// @smelt:if own_names
    smelt_check_in_operand(value, key);
// @smelt:end
    /*@if construct*/if let Some(answer) = smelt_proxy_has(value, key) { return answer; }/*@end*/
    if smelt_has_own_property(value, key) { return true; }
// @smelt:if prototype_members
    if smelt_added_member(value, key).is_some() { return true; }
// @smelt:end
// @smelt:if class_own_names
    if smelt_class_inherits_name(value, key) { return true; }
// @smelt:end
    // A buffer view holds its `length`/`byteLength` accessors on this object;
    // in JavaScript they are prototype accessors, so `in` finds them and
    // `Object.hasOwn` does not.
    if let SmeltUnknown::Object(map) = value && smelt_host_buffer_marker(map).is_some() && map.contains_key(key) { return true; }
    match value {
        //~ A method of an erased class instance lives on its prototype, which
        //~ the erased object carries as `__smelt_method:`/`__smelt_proto:`
        //~ entries (the same ones a property READ resolves through), so
        //~ `'getResponse' in err` is true for an erased `HTTPException`.
        SmeltUnknown::Object(map) => ((map.contains_key("__smelt_map") || map.contains_key("__smelt_set")) && key == "size") || (key == "name" && map.contains_key("__smelt_error")) || (key == "code" && map.contains_key("__smelt_domexception")) || map.contains_key(&format!("__smelt_method:{key}")) || map.contains_key(&format!("__smelt_proto:{key}")) || (matches!(key, "call" | "apply" | "bind") && map.contains_key("__smelt_call")) || /*@if class_value*/smelt_class_value_property(map, key).is_some() || /*@end*/smelt_is_object_prototype_name(key),
        SmeltUnknown::Array(_) | SmeltUnknown::String(_) => key == "__smelt_symbol_iterator" || smelt_is_object_prototype_name(key),
        SmeltUnknown::Function(_) => matches!(key, "call" | "apply" | "bind") || smelt_is_object_prototype_name(key),
        _ => false,
    }
}

fn smelt_unknown_is_nullish(value: &SmeltUnknown) -> bool { matches!(value, SmeltUnknown::Null | SmeltUnknown::Undefined) }
fn smelt_unknown_is_undefined(value: &SmeltUnknown) -> bool { matches!(value, SmeltUnknown::Undefined) }
#[allow(dead_code)]
const fn smelt_unknown_is_null(value: &SmeltUnknown) -> bool { matches!(value, SmeltUnknown::Null) }
/// An erased value as the `T | null | undefined` it is: `None` for `undefined`,
/// `Some(None)` for `null`.
#[allow(dead_code)]
#[expect(clippy::option_option, reason = "the two layers are the two absent values of a `T | null | undefined`, `undefined` outside")]
fn smelt_unknown_absences(value: SmeltUnknown) -> Option<Option<SmeltUnknown>> { match value { SmeltUnknown::Undefined => None, SmeltUnknown::Null => Some(None), present => Some(Some(present)) } }
/// The erased value of a `T | null | undefined`: [`smelt_unknown_absences`] back.
#[allow(dead_code)]
#[expect(clippy::option_option, reason = "the two layers are the two absent values of a `T | null | undefined`, `undefined` outside")]
fn smelt_absences_unknown(value: Option<Option<SmeltUnknown>>) -> SmeltUnknown { value.map_or(SmeltUnknown::Undefined, |held| held.unwrap_or(SmeltUnknown::Null)) }
fn smelt_missing_property_value() -> SmeltUnknown { SmeltUnknown::Undefined }
fn smelt_missing_index_value() -> SmeltUnknown { SmeltUnknown::Undefined }

// @smelt:item-end
