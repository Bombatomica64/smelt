// Property attributes: `Object.defineProperty`, `Object.defineProperties`,
// `Reflect.defineProperty` and `Object.getOwnPropertyDescriptor`.
//
// A property an assignment or a literal makes is writable, enumerable and
// configurable, and Smelt stores nothing about it. One a descriptor defines may
// not be. What it is instead lives in one table keyed by the object's identity,
// as integrity levels do (`integrity.rs`): every view of the object shares it, and
// an id is never reused. The value stays where any property's value is, so reads,
// `in` and `Object.hasOwn` need no rule of their own; only what lists an object's
// enumerable properties asks the table.
//
// The table exists only in a crate that defines properties by a descriptor.

// @smelt:item SMELT_PROPERTY_ATTRIBUTES when define_properties
/// What a property allows.
#[derive(Clone, Copy, PartialEq)]
struct SmeltPropertyAttributes { writable: bool, enumerable: bool, configurable: bool }

/// The attributes of a property an assignment makes.
const SMELT_OPEN_PROPERTY: SmeltPropertyAttributes = SmeltPropertyAttributes { writable: true, enumerable: true, configurable: true };

thread_local! {
    /// The attributes of each property that is not an open one, by object identity.
    static SMELT_PROPERTY_ATTRIBUTES: ::std::cell::RefCell<SmeltAddressMap<Vec<(JsString, SmeltPropertyAttributes)>>> = ::std::cell::RefCell::default();
}

/// The attributes of the property `key` of the object `id`.
fn smelt_property_attributes(id: usize, key: JsStr<'_>) -> SmeltPropertyAttributes {
    SMELT_PROPERTY_ATTRIBUTES.with(|table| table.borrow().get(&id).and_then(|held| held.iter().find(|(name, _)| name.as_js_str() == key)).map_or(SMELT_OPEN_PROPERTY, |(_, attributes)| *attributes))
}

/// Record the attributes of the property `key` of the object `id`. A deleted property
/// is an open one when it is written again.
fn smelt_set_property_attributes(id: usize, key: JsStr<'_>, attributes: SmeltPropertyAttributes) {
    SMELT_PROPERTY_ATTRIBUTES.with(|table| {
        let mut table = table.borrow_mut();
        if attributes == SMELT_OPEN_PROPERTY {
            if let Some(held) = table.get_mut(&id) { held.retain(|(name, _)| name.as_js_str() != key); }
            return;
        }
        let held = table.entry(id).or_default();
        match held.iter_mut().find(|(name, _)| name.as_js_str() == key) { Some(slot) => slot.1 = attributes, None => held.push((key.to_js_string(), attributes)) }
    });
}

/// `id` where the object has a property no enumeration lists, for a walk over its keys.
fn smelt_hides_properties(id: usize) -> Option<usize> {
    SMELT_PROPERTY_ATTRIBUTES.with(|table| table.borrow().get(&id).is_some_and(|held| held.iter().any(|(_, attributes)| !attributes.enumerable)).then_some(id))
}

/// Whether an enumeration of the object `id` leaves out its property `key`.
fn smelt_is_hidden_property(id: usize, key: JsStr<'_>) -> bool { !smelt_property_attributes(id, key).enumerable }

/// Node's message for a write of the property `key` of `object`, where that is read-only.
fn smelt_read_only_write(object: &SmeltObject, key: JsStr<'_>) -> Option<String> {
    if smelt_property_attributes(object.id, key).writable { return None; }
    let class = match object.get("__smelt_class") { Some(SmeltUnknown::String(name)) => name.to_string_lossy(), _ => "Object".to_owned() };
    Some(format!("Cannot assign to read only property '{}' of object '#<{class}>'", key.to_string_lossy()))
}

/// The identity the properties of `value` are recorded under: that of the object, or of
/// what holds a function's own properties.
fn smelt_property_holder(value: &SmeltUnknown) -> Option<usize> {
    match value {
        SmeltUnknown::Object(object) => Some(object.id),
        SmeltUnknown::Array(array) => Some(array.id()),
        SmeltUnknown::Function(function) => smelt_canonical_function_identity(function).0.properties.borrow().as_ref().map(|held| held.id),
        _ => None,
    }
}

/// Whether `value` has the own property `key` and lists it (`propertyIsEnumerable`).
#[allow(dead_code)]
fn smelt_lists_property(value: &SmeltUnknown, key: &(impl SmeltHostText + ?Sized)) -> bool {
    smelt_has_own_property(value, key) && !smelt_property_holder(value).is_some_and(|id| smelt_is_hidden_property(id, JsString::from(&*key.host_text()).as_js_str()))
}
/// [`smelt_lists_property`] of a value whose static type says how it is stored.
#[allow(dead_code)]
fn smelt_listed(value: &SmeltUnknown, key: &SmeltUnknown) -> bool { smelt_lists_property(value, &*smelt_property_key(key)) }
// @smelt:item-end

// @smelt:item smelt_define_properties when define_properties
/// Define the property `key` of `target` as `descriptor` says, or answer why it cannot be.
//~
//~ A property that is there already keeps what the descriptor leaves out: `{ value: 7 }`
//~ changes its value and it stays enumerable. What a descriptor of a new one leaves out
//~ is `undefined` or `false`.
fn smelt_define_property(target: &SmeltUnknown, key: &JsString, descriptor: &SmeltUnknown) -> Result<(), String> {
    let SmeltUnknown::Object(entry) = descriptor else { return Err(format!("Property description must be an object: {descriptor}")) };
// @smelt:if object_integrity
    smelt_define_refusal(target, &key.to_string_lossy(), entry)?;
// @smelt:end
    let known = smelt_has_own_property(target, &*key.to_string_lossy());
    let held = if known { smelt_property_holder(target).map_or(SMELT_OPEN_PROPERTY, |id| smelt_property_attributes(id, key.as_js_str())) } else { SmeltPropertyAttributes { writable: false, enumerable: false, configurable: false } };
    //~ The `stack` of an error is no open property: it stays what it is where the
    //~ descriptor changes nothing, and one that gives a value makes it a plain property.
    let held = if known && smelt_has_stack_accessor(target, key.as_js_str()) {
        let changes = ["get", "set", "value", "writable"].iter().any(|part| entry.contains_key(*part)) || smelt_erased_truthy(&smelt_get_object_field(entry, "enumerable")) || (entry.contains_key("configurable") && !smelt_erased_truthy(&smelt_get_object_field(entry, "configurable")));
        if !changes { return Ok(()); }
        SmeltPropertyAttributes { writable: false, enumerable: false, configurable: true }
    } else { held };
// @smelt:if boxed_primitives
    let name = key.to_string_lossy();
    let is_character = matches!(target, SmeltUnknown::Object(object) if smelt_boxed_string_own_property(object, &name));
    let held = if is_character { SmeltPropertyAttributes { writable: false, enumerable: name != "length", configurable: false } } else { held };
// @smelt:end
    let asks = |flag: &str, held: bool| if entry.contains_key(flag) { smelt_erased_truthy(&smelt_get_object_field(entry, flag)) } else { held };
    let accessor = entry.contains_key("get") || entry.contains_key("set");
    let attributes = SmeltPropertyAttributes { writable: accessor || asks("writable", held.writable), enumerable: asks("enumerable", held.enumerable), configurable: asks("configurable", held.configurable) };
    let value = entry.contains_key("value").then(|| smelt_get_object_field(entry, "value"));
    if known && !held.configurable {
        let rewrites = !held.writable && (attributes.writable || value.as_ref().is_some_and(|value| !smelt_js_same_value(value, &smelt_index_key(target, &SmeltUnknown::String(key.clone())))));
        if accessor || attributes.configurable || attributes.enumerable != held.enumerable || rewrites { return Err(format!("Cannot redefine property: {}", key.to_string_lossy())); }
    }
    //~ A definition that asks for what the character is already has nothing to store.
    /*@if boxed_primitives*/if is_character { return Ok(()); }/*@end*/
    let stored = if accessor { Some(smelt_defined_accessor(target, key, entry, known)) } else if known { value } else { Some(value.unwrap_or(SmeltUnknown::Undefined)) };
    if let Some(stored) = stored {
        match target {
            SmeltUnknown::Object(object) => { object.insert(key.clone(), stored); }
            other => smelt_index_assign(&mut other.clone(), key.clone(), stored),
        }
    }
    if let Some(id) = smelt_property_holder(target) { smelt_set_property_attributes(id, key.as_js_str(), attributes); }
// @smelt:if live_views
    //~ What prints or lists a typed record trusts its declaration until its shape is open.
    if !attributes.enumerable && let SmeltUnknown::Object(object) = target {
        let live = object.store.live.borrow().as_ref().map(|link| ::std::rc::Rc::clone(&link.object));
        if let Some(record) = live && !record.smelt_field_names().is_empty() { smelt_open_shape_write(&*record, |_| ()); }
    }
// @smelt:end
    Ok(())
}

/// The value that stands for the getter and the setter of the descriptor `entry`.
//~
//~ A property that a typed record declares holds a value of its type, so it takes what
//~ the getter answers now.
fn smelt_defined_accessor(target: &SmeltUnknown, key: &JsString, entry: &SmeltObject, known: bool) -> SmeltUnknown {
    let part = |name: &str| match smelt_get_object_field(entry, name) { SmeltUnknown::Function(function) => Some(SmeltUnknown::Function(function)), _ => None };
    let plain = matches!(target, SmeltUnknown::Object(object) if !(known && smelt_is_typed_view(object)));
    if !plain {
        return match part("get") { Some(SmeltUnknown::Function(getter)) => (getter)(Vec::new()).unwrap_or_else(|error| smelt_panic_throw(error)), _ => SmeltUnknown::Undefined };
    }
    let held = match target { SmeltUnknown::Object(object) if known => smelt_written_accessor(object, key), _ => None };
    let kept = |name: &str| held.as_ref().and_then(|accessor| accessor.get(name));
    let parts = [("__smelt_get", part("get").or_else(|| kept("__smelt_get"))), ("__smelt_setter", part("set").or_else(|| kept("__smelt_setter")))];
    let mut fields = parts.into_iter().filter_map(|(name, held)| held.map(|held| (name.to_owned(), held))).collect::<Vec<_>>();
    if fields.is_empty() { fields.push(("__smelt_get".to_owned(), SmeltUnknown::Undefined)); }
    SmeltUnknown::Object(SmeltObject::new(fields))
}

/// The `name` of a function, which a descriptor may have defined.
#[allow(dead_code)]
fn smelt_defined_name(function: &SmeltUnknown) -> JsString { match smelt_get_unknown_field(function, "name") { SmeltUnknown::String(name) => name, _ => JsString::from("") } }

/// Whether `object` is a view of a value of a static type.
fn smelt_is_typed_view(object: &SmeltObject) -> bool {
// @smelt:if live_views
    object.store.is_live()
// @smelt:else
//=     { let _ = object; false }
// @smelt:end
}

/// Define each property of the table `descriptors` on `target`
/// (`Object.defineProperties`), which it answers.
fn smelt_define_properties(target: SmeltUnknown, descriptors: &SmeltUnknown) -> SmeltUnknown {
    if matches!(&target, SmeltUnknown::Null | SmeltUnknown::Undefined | SmeltUnknown::Bool(_) | SmeltUnknown::Number(_) | SmeltUnknown::String(_)) { smelt_throw_builtin_error("TypeError", "Object.defineProperty called on non-object".to_owned()); }
    for (key, descriptor) in smelt_copied_properties(descriptors) {
        if let Err(refused) = smelt_define_property(&target, &key, &descriptor) { smelt_throw_builtin_error("TypeError", refused); }
    }
    target
}

/// Define the property `key` of `target` and answer whether that could be done
/// (`Reflect.defineProperty`).
#[allow(dead_code)]
fn smelt_reflect_define(target: &SmeltUnknown, descriptor: &SmeltUnknown, key: &SmeltUnknown) -> bool {
    if !matches!(target, SmeltUnknown::Object(_) | SmeltUnknown::Array(_) | SmeltUnknown::Function(_)) { smelt_throw_builtin_error("TypeError", "Reflect.defineProperty called on non-object".to_owned()); }
    if !matches!(descriptor, SmeltUnknown::Object(_)) { smelt_throw_builtin_error("TypeError", format!("Property description must be an object: {descriptor}")); }
    smelt_define_property(target, &JsString::from(smelt_property_key(key)), descriptor).is_ok()
}
// @smelt:item-end

// @smelt:item smelt_own_property_descriptor when property_descriptor
/// The getter and the setter of the `stack` of `error`.
fn smelt_stack_accessor(error: &SmeltUnknown) -> [(&'static str, SmeltUnknown); 2] {
    let (read, written) = (error.clone(), error.clone());
    let get = SmeltUnknown::Function(::std::rc::Rc::new(move |_| Ok(smelt_get_unknown_field(&read, "stack"))));
    let set = SmeltUnknown::Function(::std::rc::Rc::new(move |given: Vec<SmeltUnknown>| { smelt_index_assign(&mut written.clone(), "stack", given.into_iter().next().unwrap_or(SmeltUnknown::Undefined)); Ok(SmeltUnknown::Undefined) }));
    [("get", get), ("set", set)]
}
/// `Object.getOwnPropertyDescriptor(value, key)`: what the own property `key` holds and
/// allows; `None` where `value` has no such property.
fn smelt_own_property_descriptor(value: &SmeltUnknown, key: &SmeltUnknown) -> Option<SmeltRecord<JsString, SmeltUnknown>> {
    let key = JsString::from(smelt_property_key(key));
    let name = key.to_string_lossy();
    if !smelt_has_own_property(value, &*name) { return None; }
    let index = smelt_canonical_array_index(&name).is_some();
    let symbol = key.eq_str_prefix("__smelt_symbol");
    // What the kind of the value says of a property the language gives it.
    let (writable, enumerable, configurable) = match value {
        SmeltUnknown::String(_) => (false, index, false),
        SmeltUnknown::Array(_) if name == "length" => (true, false, false),
        SmeltUnknown::Function(_) if name == "name" || name == "length" => (false, false, true),
        SmeltUnknown::Function(_) if name == "prototype" => (true, false, false),
        SmeltUnknown::Object(object) if smelt_boxed_string_own_property(object, &name) => (false, index, false),
        SmeltUnknown::Object(object) => (true, symbol || smelt_is_for_in_object_key(object, &name), true),
        _ => (true, true, true),
    };
// @smelt:if define_properties
    let held = smelt_property_holder(value).map_or(SMELT_OPEN_PROPERTY, |id| smelt_property_attributes(id, key.as_js_str()));
    let (writable, enumerable, configurable) = (writable && held.writable, enumerable && held.enumerable, configurable && held.configurable);
// @smelt:end
// @smelt:if object_integrity
    let level = smelt_unknown_integrity_id(value).map_or(0, |id| smelt_integrity_level(Some(id)));
    let (writable, configurable) = (writable && level < 3, configurable && level < 2);
// @smelt:end
    let accessor = match value { SmeltUnknown::Object(object) => match object.get(&key) { Some(SmeltUnknown::Object(held)) if smelt_is_accessor(&held) => Some(held), _ => None }, _ => None };
    let holds = match accessor {
        _ if smelt_has_stack_accessor(value, key.as_js_str()) => smelt_stack_accessor(value),
        Some(accessor) => [("get", accessor.get("__smelt_get").unwrap_or(SmeltUnknown::Undefined)), ("set", accessor.get("__smelt_setter").unwrap_or(SmeltUnknown::Undefined))],
        None => [("value", smelt_index_key(value, &SmeltUnknown::String(key))), ("writable", SmeltUnknown::Bool(writable))],
    };
    Some(holds.into_iter().chain([("enumerable", SmeltUnknown::Bool(enumerable)), ("configurable", SmeltUnknown::Bool(configurable))]).map(|(name, held)| (JsString::from(name), held)).collect())
}
// @smelt:item-end

// @smelt:item smelt_own_property_descriptors when property_descriptor & own_names
/// `Object.getOwnPropertyDescriptors(value)`: the descriptor of each own property.
#[allow(dead_code)]
fn smelt_own_property_descriptors(value: &SmeltUnknown) -> SmeltUnknown {
    let described = smelt_own_property_keys(value).into_iter().filter_map(|key| Some((smelt_property_key(&key).to_string(), SmeltUnknown::Object(SmeltObject::from_unknown_record(smelt_own_property_descriptor(value, &key)?)))));
    SmeltUnknown::Object(SmeltObject::new(described.collect::<Vec<_>>()))
}
// @smelt:item-end
