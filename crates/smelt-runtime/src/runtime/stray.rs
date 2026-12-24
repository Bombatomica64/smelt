// Values a view left in a property its record's field cannot hold.
//
// TypeScript lets `function rename(o: { v: number | string }) { o.v = "s"; }`
// take a `{ v: number }`. The object then holds the string: every view that
// declares the property wide enough reads it, `JSON.stringify` writes it, and
// the record's own `f64` field cannot. Such a value is kept beside the object's
// cell, in the table its erased views already use for one (`live_view.rs`,
// `SmeltOpenShape::extras`), so it belongs to the object and not to a view.
//
// A typed read of the property while it is there throws a `TypeError`: the
// expression's type has no way to answer the value the object holds. A typed
// write puts the property back in its field.
//
// Only the properties a program can leave in that state ask these functions
// (`crate::stray_storage` in the code generator).

// @smelt:item smelt_stray_get when strays
impl<V: 'static> SmeltAddressTable<V> {
    //~ The metadata of the allocation at `key`, to change.
    fn get_mut(&mut self, key: usize) -> Option<&mut V> { self.entries.get_mut(&key).map(|entry| entry.value_mut()) }
}
/// What the property `key` of the object at `address` holds in place of its
/// field's value: `Some(None)` when a view deleted it.
#[allow(clippy::option_option)]
fn smelt_stray_get(address: usize, key: &str) -> Option<Option<SmeltUnknown>> {
    smelt_open_shape_read(address, |shape| {
        if let Some((_, value)) = shape.extras.iter().find(|(name, _)| name.as_js_str() == key) { return Some(Some(value.clone())); }
        shape.deleted.iter().any(|name| name.as_js_str() == key).then_some(None)
    })
    .flatten()
}
/// Throw for the property `key` read at a type that has no `held`; `None` when
/// the property is missing.
fn smelt_stray_refuse(key: &str, held: Option<&SmeltUnknown>) -> ! {
    let held = match held {
        None | Some(SmeltUnknown::Undefined) => "undefined".to_owned(),
        Some(SmeltUnknown::Null) => "null".to_owned(),
        Some(SmeltUnknown::Bool(_)) => "a boolean".to_owned(),
        Some(SmeltUnknown::Number(value)) => smelt_console_number(*value),
        Some(SmeltUnknown::String(_)) => "a string".to_owned(),
        Some(SmeltUnknown::Array(_)) => "an array".to_owned(),
        Some(SmeltUnknown::Function(_)) => "a function".to_owned(),
        Some(_) => "an object".to_owned(),
    };
    smelt_throw_builtin_error("TypeError", format!("property '{key}' holds {held}, which its declared type does not allow"))
}
/// Throw when the property `key` of the object at `address` holds a value its
/// field cannot; `required` when it cannot be missing either.
fn smelt_stray_check(address: usize, key: &str, required: bool) {
    match smelt_stray_get(address, key) {
        None => {}
        Some(None) if !required => {}
        Some(held) => smelt_stray_refuse(key, held.as_ref()),
    }
}
/// `value`, kept for the property `key`, at a view's type `T`, which `take`
/// makes of it; `nulls` and `undefineds` say which absence that type has.
#[allow(dead_code)]
fn smelt_stray_seen<T: SmeltFromUnknown + IntoSmeltUnknown>(key: &str, value: SmeltUnknown, nulls: bool, undefineds: bool, take: impl FnOnce(SmeltUnknown) -> T) -> T {
    let refused = match value { SmeltUnknown::Null => !nulls, SmeltUnknown::Undefined => !undefineds, _ => false };
    if refused || !smelt_stray_fits::<T>(&value) { smelt_stray_refuse(key, Some(&value)) }
    take(value)
}
/// The cell of a record about to be read at the type of its field `key`.
#[allow(dead_code)]
fn smelt_typed_read<'a, T: ?Sized>(cell: &'a ::std::rc::Rc<T>, key: &str, required: bool) -> &'a ::std::rc::Rc<T> { smelt_stray_check(::std::rc::Rc::as_ptr(cell).cast::<()>() as usize, key, required); cell }
/// The cell of a record whose field `key` is about to be assigned.
#[allow(dead_code)]
fn smelt_typed_write<'a, T: ?Sized>(cell: &'a ::std::rc::Rc<T>, key: &str) -> &'a ::std::rc::Rc<T> { smelt_stray_clear(::std::rc::Rc::as_ptr(cell).cast::<()>() as usize, key); cell }
/// The property `key` of the object at `address` holds its field's value again.
fn smelt_stray_clear(address: usize, key: &str) {
    //~ The value is dropped after the table is released: dropping it can run
    //~ code that reads the table.
    let dropped = SMELT_OPEN_SHAPES.with(|shapes| {
        let mut shapes = shapes.borrow_mut();
        if shapes.len() == 0 { return None; }
        let shape = shapes.get_mut(address)?;
        //~ A deleted property written again is a new one, last in key order.
        if let Some(position) = shape.deleted.iter().position(|name| name.as_js_str() == key) {
            let name = shape.deleted.remove(position);
            shape.order.retain(|other| *other != name);
            shape.order.push(name);
        }
        shape.extras.iter().position(|(name, _)| name.as_js_str() == key).map(|position| shape.extras.remove(position))
    });
    drop(dropped);
}
/// Change what the object of `cell` keeps beside its fields; `order` answers
/// its own keys the first time.
fn smelt_stray_change<R>(cell: &::std::rc::Rc<dyn ::std::any::Any>, order: impl FnOnce() -> Vec<JsString>, change: impl FnOnce(&mut SmeltOpenShape) -> R) -> R {
    let exists = smelt_open_shape_read(::std::rc::Rc::as_ptr(cell).cast::<()>() as usize, |_| ()).is_some();
    let order = if exists { Vec::new() } else { order() };
    SMELT_OPEN_SHAPES.with(|shapes| {
        if shapes.borrow().wants_sweep(cell) { smelt_sweep_address_table(shapes); }
        change(shapes.borrow_mut().slot(cell, || SmeltOpenShape { order, extras: Vec::new(), deleted: Vec::new() }))
    })
}
/// Keep `value`, which the field `key` cannot hold, as that property of the
/// object of `cell`.
fn smelt_stray_put(cell: &::std::rc::Rc<dyn ::std::any::Any>, order: impl FnOnce() -> Vec<JsString>, key: &str, value: SmeltUnknown) {
    let replaced = smelt_stray_change(cell, order, |shape| {
        if let Some(slot) = shape.extras.iter_mut().find(|(name, _)| name.as_js_str() == key) { return Some(::std::mem::replace(&mut slot.1, value)); }
        let name = JsString::from(key);
        if shape.deleted.contains(&name) { shape.deleted.retain(|other| *other != name); shape.order.retain(|other| *other != name); }
        if !shape.order.contains(&name) { shape.order.push(name.clone()); }
        shape.extras.push((name, value));
        None
    });
    drop(replaced);
}
/// Keep beside `cell`, a record just built from `object`, the values its fields
/// cannot hold: those of the properties `absent`, whose types hold only an absence,
/// each named with whether it may be `null` and `undefined`.
#[allow(dead_code)]
fn smelt_stray_keep(cell: &::std::rc::Rc<dyn ::std::any::Any>, object: &SmeltObject, absent: &[(&str, bool, bool)]) {
    for (key, nulls, undefineds) in absent {
        let Some(value) = smelt_erased_member(object, key) else { continue };
        if match value { SmeltUnknown::Null => *nulls, SmeltUnknown::Undefined => *undefineds, _ => false } { continue; }
        smelt_stray_put(cell, || object.iter().into_iter().map(|(name, _)| name).collect(), key, value);
    }
}
/// Delete the property `key`, whose field cannot be empty, from the object of
/// `cell`.
#[allow(dead_code)]
fn smelt_stray_remove(cell: &::std::rc::Rc<dyn ::std::any::Any>, order: impl FnOnce() -> Vec<JsString>, key: &str) {
    let removed = smelt_stray_change(cell, order, |shape| {
        let name = JsString::from(key);
        shape.order.retain(|other| *other != name);
        if !shape.deleted.contains(&name) { shape.deleted.push(name.clone()); }
        shape.extras.iter().position(|(other, _)| *other == name).map(|position| shape.extras.remove(position))
    });
    drop(removed);
}
/// The own keys of `object`, from its fields.
#[allow(dead_code)]
fn smelt_stray_order(object: &dyn SmeltLiveObject) -> Vec<JsString> { smelt_live_present(object).into_iter().map(|(key, _)| key).collect() }
/// Whether `value` is one of `T`'s, for a type with no single runtime tag: it
/// comes back unchanged. A value a record type is asked to hold is converted,
/// which checks it.
#[allow(dead_code)]
fn smelt_stray_fits<T: SmeltFromUnknown + IntoSmeltUnknown>(value: &SmeltUnknown) -> bool {
    if matches!(value, SmeltUnknown::Null | SmeltUnknown::Undefined) { return matches!(T::smelt_from_unknown(value.clone()).into_smelt_unknown(), SmeltUnknown::Null | SmeltUnknown::Undefined); }
    T::HOLDS_RECORD || matches!(value, SmeltUnknown::Array(_) | SmeltUnknown::Object(_) | SmeltUnknown::Function(_)) || T::smelt_from_unknown(value.clone()).into_smelt_unknown().same_js_key(value)
}
/// `entries`, the fields of the object at `address`, as the object has them.
#[allow(dead_code)]
fn smelt_stray_overlay(address: usize, entries: &mut Vec<(String, SmeltUnknown)>) {
    let Some((extras, deleted)) = smelt_open_shape_read(address, |shape| (shape.extras.clone(), shape.deleted.clone())) else { return };
    entries.retain(|(name, _)| !deleted.iter().any(|key| key.as_js_str() == name.as_str()));
    for (key, value) in extras {
        match entries.iter_mut().find(|(name, _)| key.as_js_str() == name.as_str()) { Some(entry) => entry.1 = value, None => entries.push((key.to_string(), value)) }
    }
}
// @smelt:item-end

// The copy `structuredClone` makes of an object holds what the object does.
// @smelt:item smelt_stray_clone when strays & structured_clone_typed & structured_clone
/// Give the object of `copy` what the one at `source` keeps beside its fields,
/// cloned.
fn smelt_stray_clone(source: usize, copy: &::std::rc::Rc<dyn ::std::any::Any>) {
    let Some((order, extras, deleted)) = smelt_open_shape_read(source, |shape| (shape.order.clone(), shape.extras.clone(), shape.deleted.clone())) else { return };
    let extras = extras.into_iter().map(|(key, value)| (key, smelt_structured_clone(value))).collect();
    smelt_stray_change(copy, Vec::new, |shape| { shape.order = order; shape.extras = extras; shape.deleted = deleted; });
}
// @smelt:item-end
