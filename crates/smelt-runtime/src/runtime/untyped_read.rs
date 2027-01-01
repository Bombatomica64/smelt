// An untyped value read where the program declares a type.
//
// `x as number`, an `any` handed to a `string` parameter, `JSON.parse(text)`
// kept as a `number[]`: each kind of read is one function here, which the
// program calls at every place that has one. What a read refuses (`null`
// where the type has none) is asked before, by `smelt_not_null`.
//
// Each is one test of the kind the program declares, inlined where it reads, and
// a call for every other kind, so a read in a loop costs no more than the test.
//
// A read is no conversion: `Number(x)` is `smelt_unknown_to_number`, and
// `String(x)` is `smelt_erased_to_js_string`. A truth value is read as
// `smelt_erased_truthy` asks, and a function as `smelt_erased_callable` does.

// @smelt:item smelt_untyped_number when untyped_number & unknown
/// The number an erased value holds: a date's time, a text's or a boolean's
/// number, `NaN` for what has none.
#[inline]
fn smelt_untyped_number(value: &SmeltUnknown) -> f64 {
    if let SmeltUnknown::Number(value) = value { *value } else { smelt_untyped_other_number(value) }
}

/// [`smelt_untyped_number`] of a value that is seldom a number.
#[inline(never)]
fn smelt_untyped_other_number(value: &SmeltUnknown) -> f64 {
    match value {
        SmeltUnknown::Number(value) => *value,
        // @smelt:if boxed_primitives
        SmeltUnknown::Object(object) if let Some(primitive) = smelt_boxed_primitive(object) => smelt_unknown_to_number(&primitive),
        // @smelt:end
        SmeltUnknown::Object(object) => match object.get("__smelt_date") { Some(SmeltUnknown::Number(value)) => value, _ => f64::NAN },
        SmeltUnknown::String(value) => smelt_js_string_to_number(value),
        SmeltUnknown::Bool(value) => f64::from(u8::from(*value)),
        // @smelt:if bigint
        SmeltUnknown::BigInt(_) => smelt_bigint_type_error("Cannot convert a BigInt value to a number"),
        // @smelt:end
        // @smelt:if py_value
        SmeltUnknown::Python(value) => value.to_js_number(),
        // @smelt:end
        SmeltUnknown::Null | SmeltUnknown::Undefined | SmeltUnknown::Symbol(_) | SmeltUnknown::Array(_) | SmeltUnknown::Function(_) | SmeltUnknown::Promise(_) => f64::NAN,
    }
}

// @smelt:item-end

// @smelt:item smelt_untyped_text when untyped_text & unknown
/// The text an erased value holds: a string's own, else the text of the value.
/// An absent value has none, and reads as the empty text.
#[inline]
fn smelt_untyped_text(value: SmeltUnknown) -> JsString {
    match value { SmeltUnknown::String(value) => value, other => JsString::from(smelt_untyped_utf8_text(&other)) }
}

/// [`smelt_untyped_text`] as UTF-8.
#[inline(never)]
fn smelt_untyped_utf8_text(value: &SmeltUnknown) -> String {
    match value {
        SmeltUnknown::String(value) => value.to_string(),
        // @smelt:if boxed_primitives
        SmeltUnknown::Object(object) if let Some(primitive) = smelt_boxed_primitive(object) => smelt_erased_to_js_string(&primitive).to_string(),
        // @smelt:end
        SmeltUnknown::Null | SmeltUnknown::Undefined => String::new(),
        other => other.to_string(),
    }
}

// @smelt:item-end

// @smelt:item smelt_untyped_list when untyped_list & unknown
/// The list an erased value holds: an array as `array` answers it, and the
/// items of anything else that iterates, `limit` of an iterator's at most, in a
/// new list. An absent value holds none.
fn smelt_untyped_list_with<T>(value: SmeltUnknown, limit: usize, array: impl FnOnce(SmeltArray) -> SmeltList<T>, item: impl Fn(SmeltUnknown) -> T) -> SmeltList<T> {
    match value {
        SmeltUnknown::Null | SmeltUnknown::Undefined => SmeltList::new(Vec::new()),
        SmeltUnknown::Array(values) => array(values),
        SmeltUnknown::String(text) => SmeltList::new(text.code_point_strings().into_iter().map(|point| item(SmeltUnknown::String(point))).collect()),
        SmeltUnknown::Object(object) => SmeltList::new(smelt_object_items(&object, limit).into_iter().map(item).collect()),
        _ => smelt_throw_not_iterable("value"),
    }
}

//~ `convert` is given the place of an array's item, which may say its type in a
//~ list that stores a tuple. What is no array has no such place.
/// [`smelt_untyped_list_with`] of items `convert` reads, an array copied.
fn smelt_untyped_list<T: 'static>(value: SmeltUnknown, convert: impl Fn(usize, SmeltUnknown) -> T) -> SmeltList<T> {
    smelt_untyped_list_with(value, usize::MAX, |values| values.live_list().unwrap_or_else(|| smelt_copied_items(values, &convert)), |item| convert(usize::MAX, item))
}

/// The items of `values`, converted, in a list that is the same object.
fn smelt_copied_items<T: 'static>(values: SmeltArray, convert: impl Fn(usize, SmeltUnknown) -> T) -> SmeltList<T> {
    let id = values.id();
    let list = SmeltList::with_id(id, values.into_iter().enumerate().map(|(index, item)| convert(index, item)).collect());
    smelt_array_props_adopt(id, &list.storage());
    list
}

// @smelt:if list_links
/// [`smelt_untyped_list`] where an array and the list see each other's writes,
/// which `erase` takes back.
fn smelt_untyped_linked_list<T: Clone + 'static>(value: SmeltUnknown, convert: impl Fn(usize, SmeltUnknown) -> T + Clone + 'static, erase: impl Fn(T) -> SmeltUnknown + Clone + 'static) -> SmeltList<T> {
    let item = convert.clone();
    smelt_untyped_list_with(value, usize::MAX, |values| smelt_typed_array_list(values, convert, erase), |value| item(usize::MAX, value))
}

// @smelt:end
// @smelt:if argument_aliases
/// [`smelt_untyped_list`] where an array becomes a view of the list while the
/// arguments of a method are converted.
fn smelt_untyped_adopted_list<T: SmeltFromUnknown + SmeltSharedErasure + Clone + 'static>(value: SmeltUnknown, convert: impl Fn(usize, SmeltUnknown) -> T) -> SmeltList<T> {
    smelt_untyped_list_with(value, usize::MAX, |values| values.live_list().unwrap_or_else(|| { let source = values.clone(); source.smelt_adopt_list(smelt_copied_items(values, &convert)) }), |item| convert(usize::MAX, item))
}

/// [`smelt_untyped_list`] of items no view converts back: the method may not write it.
fn smelt_untyped_unviewed_list<T: 'static>(value: SmeltUnknown, convert: impl Fn(usize, SmeltUnknown) -> T) -> SmeltList<T> {
    smelt_untyped_list_with(value, usize::MAX, |values| values.live_list().unwrap_or_else(|| { let list = smelt_copied_items(values, &convert); smelt_refuse_copied_argument(); list }), |item| convert(usize::MAX, item))
}

// @smelt:end
// @smelt:item-end

// @smelt:item smelt_untyped_items when untyped_items & unknown
/// [`smelt_untyped_list_with`] of erased items: an array is the list itself.
fn smelt_untyped_items(value: SmeltUnknown, limit: usize) -> SmeltList<SmeltUnknown> {
    smelt_untyped_list_with(value, limit, |values| SmeltList::with_storage(values.id(), values.storage()), |item| item)
}

// @smelt:item-end

// @smelt:item smelt_text_entries when text_entries & unknown
/// The units of `text` under their indices.
fn smelt_text_entries(text: &JsString) -> impl Iterator<Item = (JsString, SmeltUnknown)> {
    text.units().iter().enumerate().map(|(index, unit)| (JsString::from(index.to_string()), SmeltUnknown::String(JsString::from_units(&[*unit]))))
}

// @smelt:item-end

// @smelt:item smelt_untyped_entries when untyped_entries & unknown
/// The untyped dictionary an erased value is: an object's own store, the
/// indices of an array or a text, a function's members, and nothing for a value
/// that has no properties.
fn smelt_untyped_entries(value: SmeltUnknown) -> SmeltRecord<JsString, SmeltUnknown> {
    match value {
        // @smelt:if boxed_primitives
        //~ A `String` object has the keys of its text, then its own (without the
        //~ marker and the text it is stored with).
        SmeltUnknown::Object(object) if let Some(SmeltUnknown::String(text)) = smelt_boxed_primitive(&object) => smelt_text_entries(&text).chain(object.smelt_shared_record().iter().filter(|(key, _)| !key.starts_with("__smelt") && key != "value")).collect(),
        // @smelt:end
        // @smelt:if class_value
        //~ A class value's enumerable static fields live in their storage.
        SmeltUnknown::Object(object) => smelt_object_dict_view(&object),
        // @smelt:else
//=         SmeltUnknown::Object(object) => object.smelt_shared_record(),
        // @smelt:end
        SmeltUnknown::Array(values) => values.own_entries().into_iter().map(|(key, value)| (JsString::from(key), value)).collect(),
        SmeltUnknown::String(text) => smelt_text_entries(&text).collect(),
        SmeltUnknown::Function(function) => smelt_function_record(function),
        _ => SmeltRecord::new(),
    }
}

// @smelt:item-end

// @smelt:item smelt_untyped_dictionary when untyped_dictionary & unknown
/// The dictionary of `item`s an erased value holds: an object as `object`
/// answers it, else what is under the indices of an array or a text, in a new one.
fn smelt_untyped_dictionary<V: Clone, Item: Fn(SmeltUnknown) -> V>(value: SmeltUnknown, item: Item, object: impl FnOnce(SmeltObject, &Item) -> SmeltRecord<JsString, V>) -> SmeltRecord<JsString, V> {
    match value {
        SmeltUnknown::Object(values) => object(values, &item),
        SmeltUnknown::Array(values) => values.into_iter().enumerate().map(|(index, value)| (JsString::from(index.to_string()), item(value))).collect(),
        SmeltUnknown::String(text) => smelt_text_entries(&text).map(|(index, unit)| (index, item(unit))).collect(),
        _ => SmeltRecord::new(),
    }
}

/// The properties of `object`, converted, in a dictionary that is the same object.
fn smelt_converted_entries<V: Clone>(object: SmeltObject, item: &impl Fn(SmeltUnknown) -> V) -> SmeltRecord<JsString, V> {
    // @smelt:if class_value
    let object = smelt_object_property_record(object);
    // @smelt:end
    SmeltRecord::with_id_from_entries(object.id, object.iter().map(|(key, value)| (key, item(value))))
}

// @smelt:if argument_aliases
/// [`smelt_converted_entries`], which `object` becomes a view of while the
/// arguments of a method are converted.
fn smelt_adopted_entries<V: SmeltFromUnknown + SmeltSharedErasure + Clone + 'static>(object: SmeltObject, item: &impl Fn(SmeltUnknown) -> V) -> SmeltRecord<JsString, V> {
    let source = object.clone();
    source.smelt_adopt_dictionary(smelt_converted_entries(object, item))
}

/// [`smelt_converted_entries`] of items no view converts back: the method may not write it.
fn smelt_unviewed_entries<V: Clone>(object: SmeltObject, item: &impl Fn(SmeltUnknown) -> V) -> SmeltRecord<JsString, V> {
    let copied = smelt_converted_entries(object, item);
    smelt_refuse_copied_argument();
    copied
}

// @smelt:end
// @smelt:if live_views
/// [`smelt_untyped_dictionary`] where an object that shows a typed value or a
/// class is read and written through the dictionary, `erase` taking an item
/// back. `admitting` tells a view of a typed value which values are items.
fn smelt_untyped_viewed_dictionary<V: Clone + 'static, Item: Fn(SmeltUnknown) -> V + Clone + 'static>(value: SmeltUnknown, item: Item, erase: impl Fn(&V) -> SmeltUnknown + Clone + 'static, admitting: impl FnOnce(SmeltRecord<JsString, V>) -> SmeltRecord<JsString, V>, object: impl FnOnce(SmeltObject, &Item) -> SmeltRecord<JsString, V>) -> SmeltRecord<JsString, V> {
    smelt_untyped_dictionary(value, item, |values, item| {
        // @smelt:if class_value
        if let Some(statics) = values.smelt_class_statics_view(item.clone(), erase.clone()) { return statics; }
        // @smelt:end
        values.smelt_typed_view(item.clone(), erase).map_or_else(|| object(values, item), admitting)
    })
}

// @smelt:end
// @smelt:item-end
