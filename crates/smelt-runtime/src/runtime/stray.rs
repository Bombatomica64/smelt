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
#[inline]
fn smelt_stray_get(address: usize, key: &str) -> Option<Option<SmeltUnknown>> {
    if !SMELT_SHAPES_KEEP.with(::std::cell::Cell::get) { return None; }
    smelt_open_shape_read(address, |shape| {
        if let Some((_, value)) = shape.extras.iter().find(|(name, _)| name.as_js_str() == key) { return Some(Some(value.clone())); }
        shape.deleted.iter().any(|name| name.as_js_str() == key).then_some(None)
    })
    .flatten()
}
/// Whether the object at `address` keeps a value beside its field `key`, or lost
/// that property.
#[allow(dead_code)]
#[inline]
fn smelt_property_kept(address: usize, key: &str) -> bool {
    SMELT_SHAPES_KEEP.with(::std::cell::Cell::get)
        && smelt_open_shape_read(address, |shape| shape.extras.iter().any(|(name, _)| name.as_js_str() == key) || shape.deleted.iter().any(|name| name.as_js_str() == key)) == Some(true)
}
// @smelt:item-end

// @smelt:item smelt_class_with_side when class_sides
/// The class value `class`, which a conversion to an interface recognises as `side`.
fn smelt_class_with_side<T: 'static>(class: SmeltUnknown, side: T) -> SmeltUnknown {
    match class { SmeltUnknown::Object(held) => SmeltUnknown::Object(held.smelt_with_origin(side)), other => other }
}
// @smelt:item-end

// @smelt:item smelt_side_get when side_properties
/// The property `key` of the class value `class`, which is no static field of the class.
#[allow(clippy::option_option)]
fn smelt_side_get(class: &SmeltUnknown, key: &str) -> Option<Option<SmeltUnknown>> {
    match class { SmeltUnknown::Object(held) => match smelt_get_unknown_field(class, key) { SmeltUnknown::Undefined if !held.contains_key(key) => None, value => Some(Some(value)) }, _ => None }
}
/// Assign that property, or delete it.
fn smelt_side_put(class: &SmeltUnknown, key: &str, value: Option<SmeltUnknown>) {
    let SmeltUnknown::Object(held) = class else { return };
    match value { Some(value) => smelt_object_put(held, key, value), None => { held.remove(key); } }
}
// @smelt:item-end

// @smelt:item smelt_stray_refuse when refuses_held_values
/// `held` as an error names it: a number by its value, anything else by its
/// kind. `None` is a missing property.
fn smelt_held_text(held: Option<&SmeltUnknown>) -> String {
    match held {
        None | Some(SmeltUnknown::Undefined) => "undefined".to_owned(),
        Some(SmeltUnknown::Null) => "null".to_owned(),
        Some(SmeltUnknown::Bool(_)) => "a boolean".to_owned(),
        Some(SmeltUnknown::Number(value)) => smelt_console_number(*value),
        Some(SmeltUnknown::String(_)) => "a string".to_owned(),
        Some(SmeltUnknown::Array(_)) => "an array".to_owned(),
        Some(SmeltUnknown::Function(_)) => "a function".to_owned(),
        Some(_) => "an object".to_owned(),
    }
}
/// Throw for the property `key` read at a type that has no `held`; `None` when
/// the property is missing.
fn smelt_stray_refuse(key: &str, held: Option<&SmeltUnknown>) -> ! {
    let held = smelt_held_text(held);
    smelt_throw_builtin_error("TypeError", format!("property '{key}' holds {held}, which its declared type does not allow"))
}
// @smelt:item-end

// @smelt:item smelt_refuse_claim when claimed_read
/// Throw for `held`, what a call answered where its declared type says `expected`.
#[cold]
fn smelt_refuse_claim(expected: &str, held: &SmeltUnknown) -> ! {
    smelt_throw_builtin_error("TypeError", format!("expected {expected}, got {}", smelt_held_text(Some(held))))
}
/// `value`, which a call answered where its declared type is a list.
fn smelt_require_list(value: SmeltUnknown) -> SmeltUnknown {
    if matches!(value, SmeltUnknown::Array(_)) { value } else { smelt_refuse_claim("array", &value) }
}
// @smelt:item-end

// @smelt:item smelt_stray_check when strays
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
    smelt_stray_seen_as(key, value, |value| smelt_stray_admits::<T>(value, nulls, undefineds), take)
}
/// [`smelt_stray_seen`] of a type that converts by no impl of its own, one with a
/// function in it: `admits` says whether it has the value.
#[allow(dead_code)]
fn smelt_stray_seen_as<T>(key: &str, value: SmeltUnknown, admits: impl FnOnce(&SmeltUnknown) -> bool, take: impl FnOnce(SmeltUnknown) -> T) -> T {
    if !admits(&value) { smelt_stray_refuse(key, Some(&value)) }
    take(value)
}
/// Whether a view's type `T`, with the absences `nulls` and `undefineds`, has the
/// `value` kept for its property.
#[allow(dead_code)]
fn smelt_stray_admits<T: SmeltFromUnknown + IntoSmeltUnknown>(value: &SmeltUnknown, nulls: bool, undefineds: bool) -> bool {
    (match value { SmeltUnknown::Null => nulls, SmeltUnknown::Undefined => undefineds, _ => true }) && smelt_stray_fits::<T>(value)
}
/// The cell of a record about to be read at the type of its field `key`.
#[allow(dead_code)]
fn smelt_typed_read<'a, T: ?Sized>(cell: &'a ::std::rc::Rc<T>, key: &str, required: bool) -> &'a ::std::rc::Rc<T> { smelt_stray_check(::std::rc::Rc::as_ptr(cell).cast::<()>() as usize, key, required); cell }
// @smelt:if stand_ins
/// The cell a typed read borrows: the record's own, or one made to hold what stands
/// in for a kept object.
#[allow(dead_code)]
enum SmeltTypedCell<'a, T: ?Sized> { Own(&'a ::std::rc::Rc<T>), Fresh(::std::rc::Rc<T>) }
impl<T: ?Sized> ::std::ops::Deref for SmeltTypedCell<'_, T> { type Target = T; fn deref(&self) -> &T { match self { Self::Own(cell) => cell, Self::Fresh(cell) => cell } } }
/// `smelt_typed_read` of a field that holds a record: an object kept in its place is
/// read from the cell `settle` makes.
#[allow(dead_code)]
fn smelt_typed_record<'a, T: ?Sized>(cell: &'a ::std::rc::Rc<T>, key: &str, required: bool, settle: impl FnOnce(SmeltUnknown) -> ::std::rc::Rc<T>) -> SmeltTypedCell<'a, T> {
    let address = ::std::rc::Rc::as_ptr(cell).cast::<()>() as usize;
    if let Some(Some(object @ SmeltUnknown::Object(_))) = smelt_stray_get(address, key) { return SmeltTypedCell::Fresh(settle(object)); }
    smelt_stray_check(address, key, required);
    SmeltTypedCell::Own(cell)
}
//~ Whether an object is kept beside some record, so that another may stand in for it.
thread_local! { static SMELT_KEEPS_RECORDS: ::std::cell::Cell<bool> = const { ::std::cell::Cell::new(false) }; }
/// `value`, a kept object, at the record type `T`: itself when it is a `T`, else a new
/// one with its identity. `cell` answers a `T`'s cell.
#[allow(dead_code)]
fn smelt_stand_in<T: SmeltFromUnknown, C: ?Sized + 'static>(value: SmeltUnknown, cell: impl FnOnce(&T) -> ::std::rc::Rc<C>) -> T {
    smelt_stand_in_arm(value, |record, object| smelt_stands_for(&cell(record), object))
}
/// [`smelt_stand_in`] at a union `T`: `mark` calls [`smelt_stands_for`] with the cell of
/// the arm, when that is a record.
#[allow(dead_code)]
fn smelt_stand_in_arm<T: SmeltFromUnknown>(value: SmeltUnknown, mark: impl FnOnce(&T, SmeltObject)) -> T {
    let object = match &value { SmeltUnknown::Object(object) => Some(object.clone()), _ => None };
    let record = T::smelt_from_unknown(value);
    if let Some(object) = object { mark(&record, object); }
    record
}
/// Give the record of `cell` the identity of the `object` it was made from.
fn smelt_stands_for<C: ?Sized + 'static>(cell: &::std::rc::Rc<C>, object: SmeltObject) {
    SMELT_KEEPS_RECORDS.with(|keeps| keeps.set(true));
    SMELT_REFERENCE_OBJECT_IDENTITIES.with(|identities| {
        if identities.borrow().wants_sweep(cell) { smelt_sweep_address_table(identities); }
        let mut is_new = false;
        identities.borrow_mut().slot(cell, || { is_new = true; object.id });
        if is_new { smelt_note_stand_in(cell, object); }
    });
}
//~ The records that stand in for an object of another type, each with that object.
thread_local! { static SMELT_STAND_INS: ::std::cell::RefCell<SmeltAddressTable<SmeltObject>> = ::std::cell::RefCell::new(SmeltAddressTable::new()); }
fn smelt_note_stand_in<T: ?Sized + 'static>(cell: &::std::rc::Rc<T>, object: SmeltObject) {
    SMELT_STAND_INS.with(|known| {
        if known.borrow().wants_sweep(cell) { smelt_sweep_address_table(known); }
        known.borrow_mut().slot(cell, || object);
    });
}
/// The object of another type that the record of `cell` stands in for.
#[allow(dead_code)]
#[inline]
fn smelt_stood_for<T: ?Sized + 'static>(cell: &::std::rc::Rc<T>) -> Option<SmeltUnknown> {
    if !SMELT_KEEPS_RECORDS.with(::std::cell::Cell::get) { return None; }
    SMELT_STAND_INS.with(|known| known.borrow().get(::std::rc::Rc::as_ptr(cell).cast::<()>() as usize).cloned()).map(SmeltUnknown::Object)
}
/// Call the method `name` of `object`, which a record stands in for, or throw when it
/// has none.
#[allow(dead_code)]
fn smelt_own_method(object: &SmeltUnknown, name: &str, args: Vec<SmeltUnknown>) -> SmeltUnknown {
    let method = smelt_get_unknown_field(object, name);
    /*@if this_channel*/let _smelt_this_guard = smelt_push_this(object.clone());/*@end*/
    smelt_call_erased(method, args, &format!("(intermediate value).{name}"))
}
/// The arguments `given`, then those of the rest parameter `rest`.
#[allow(dead_code)]
fn smelt_with_rest(mut given: Vec<SmeltUnknown>, rest: SmeltUnknown) -> Vec<SmeltUnknown> {
    if let SmeltUnknown::Array(rest) = rest { given.extend(rest.into_vec()); }
    given
}
/// What tells the object of a record's cell from any other: its address, until some
/// record may stand in for another.
#[allow(dead_code)]
fn smelt_record_identity<T: ?Sized + 'static>(cell: &::std::rc::Rc<T>) -> usize { if SMELT_KEEPS_RECORDS.with(::std::cell::Cell::get) { smelt_reference_object_identity(cell) } else { ::std::rc::Rc::as_ptr(cell).cast::<()>() as usize } }
// @smelt:end
/// The cell of a record whose field `key` is about to be assigned.
#[allow(dead_code)]
#[inline]
fn smelt_typed_write<'a, T: ?Sized>(cell: &'a ::std::rc::Rc<T>, key: &str) -> &'a ::std::rc::Rc<T> {
    smelt_stray_written(::std::rc::Rc::as_ptr(cell).cast::<()>() as usize, key);
    cell
}
/// The property `key` of the object at `address` is about to be assigned.
#[allow(dead_code)]
#[inline]
fn smelt_stray_written(address: usize, key: &str) { if SMELT_SHAPES_EXIST.with(::std::cell::Cell::get) { smelt_stray_clear(address, key); } }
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
        } else if !shape.order.iter().any(|name| name.as_js_str() == key) {
            //~ One that was absent is new too.
            shape.order.push(JsString::from(key));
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
        shapes.borrow_mut().slot(cell, || SmeltOpenShape { order, extras: Vec::new(), deleted: Vec::new() }).changed(change)
    })
}
/// Keep `value`, which the field `key` cannot hold, as that property of the
/// object of `cell`.
fn smelt_stray_put(cell: &::std::rc::Rc<dyn ::std::any::Any>, order: impl FnOnce() -> Vec<JsString>, key: &str, value: SmeltUnknown) {
    // @smelt:if stand_ins
    if matches!(value, SmeltUnknown::Object(_)) { SMELT_KEEPS_RECORDS.with(|keeps| keeps.set(true)); }
    // @smelt:end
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
/// comes back unchanged, or as a copy of its kind for an object. A value a record
/// type is asked to hold is converted, which checks it.
#[allow(dead_code)]
fn smelt_stray_fits<T: SmeltFromUnknown + IntoSmeltUnknown>(value: &SmeltUnknown) -> bool {
    // @smelt:if int32_values
    if !T::smelt_admits(value) { return false; }
    // @smelt:end
    // @smelt:if !python
    if !T::TAKES_NULL && matches!(value, SmeltUnknown::Null) { return false; }
    // @smelt:end
    if T::REFUSES_UNDEFINED && matches!(value, SmeltUnknown::Undefined) { return false; }
    if matches!(value, SmeltUnknown::Null | SmeltUnknown::Undefined) { return matches!(T::smelt_from_unknown(value.clone()).into_smelt_unknown(), SmeltUnknown::Null | SmeltUnknown::Undefined); }
    if T::HOLDS_RECORD { return true; }
    let held = T::smelt_from_unknown(value.clone()).into_smelt_unknown();
    //~ An object of a type that is no record may be copied on the way: its kind stays.
    match value { SmeltUnknown::Array(_) | SmeltUnknown::Object(_) | SmeltUnknown::Function(_) => ::std::mem::discriminant(&held) == ::std::mem::discriminant(value), _ => held.same_key(value) }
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

// A dictionary view (`SmeltLiveLink`) reads the same object: `Record<string,
// number>` over a record whose `a` holds a string. A typed read of `a`, or of
// every value, throws as the record's own does. What only passes the dictionary
// on or prints it whole asks `live_kept`, and carries the string.
// @smelt:item smelt_admitting when strays & live_views
#[allow(dead_code)]
impl<K, V> SmeltLiveLink<K, V> {
    //~ Whether `value` is one of `V`'s: what `fits` says, else whether its
    //~ conversion back is the same value.
    fn admits(&self, value: &SmeltUnknown) -> bool {
        if let Some(fits) = &self.fits { return fits(value); }
        let back = (self.unwrap)(&(self.wrap)(value.clone()));
        match value {
            SmeltUnknown::Bool(_) | SmeltUnknown::Number(_) | SmeltUnknown::String(_) => back.same_key(value),
            _ => ::std::mem::discriminant(&back) == ::std::mem::discriminant(value),
        }
    }
    //~ The object's entries, each with whether it keeps the value beside its
    //~ fields; `None` when it keeps none.
    fn kept_entries(&self) -> Option<Vec<(JsString, bool, SmeltUnknown)>> {
        let extras = smelt_open_shape_read(self.object.smelt_live_address(), |shape| shape.extras.iter().map(|(name, _)| name.clone()).collect::<Vec<_>>())?;
        (!extras.is_empty()).then(|| smelt_live_entries(&self.object).into_iter().map(|(name, value)| { let kept = extras.contains(&name); (name, kept, value) }).collect())
    }
}
#[allow(dead_code)]
impl<K, V> SmeltStoreCell<K, V> {
    //~ A copy of a view's link, which outlives the borrow of its slot: a
    //~ conversion can run code that reads the store.
    fn live_link(&self) -> Option<SmeltLiveLink<K, V>> {
        self.live.borrow().as_ref().map(|link| SmeltLiveLink { object: ::std::rc::Rc::clone(&link.object), key: link.key, wrap: ::std::rc::Rc::clone(&link.wrap), unwrap: ::std::rc::Rc::clone(&link.unwrap), same: link.same, apply: link.apply, keeps: link.keeps, fits: link.fits.clone() })
    }
    //~ The entries of a view of an object that keeps values beside its fields,
    //~ each value `V` does not have as it is. `None` for every other store,
    //~ whose entries its own methods read.
    fn live_kept(&self) -> Option<Vec<(K, Result<V, SmeltUnknown>)>> {
        let link = self.live_link()?;
        Some(link.kept_entries()?.into_iter().map(|(name, kept, value)| ((link.key)(name), if kept && !link.admits(&value) { Err(value) } else { Ok((link.wrap)(value)) })).collect())
    }
    //~ The same entries for a reader that carries them away: a value the object
    //~ keeps beside its fields is not converted at all.
    fn live_carried(&self) -> Option<Vec<(K, Result<V, SmeltUnknown>)>> {
        let link = self.live_link()?;
        Some(link.kept_entries()?.into_iter().map(|(name, kept, value)| ((link.key)(name), if kept { Err(value) } else { Ok((link.wrap)(value)) })).collect())
    }
    //~ Throw when a view's object keeps a value `V` does not have: every value
    //~ is about to be read.
    fn check_kept(&self) {
        let Some(link) = self.live_link() else { return };
        for (name, kept, value) in link.kept_entries().into_iter().flatten() {
            if kept && !link.admits(&value) { smelt_stray_refuse(&name.to_string_lossy(), Some(&value)); }
        }
    }
    //~ Throw when `value`, just read from the view's object as its property
    //~ `name`, is kept there and `V` does not have it.
    fn check_kept_at(&self, name: JsStr<'_>, value: &SmeltUnknown) {
        let Some(link) = self.live_link() else { return };
        let kept = smelt_open_shape_read(link.object.smelt_live_address(), |shape| shape.extras.iter().any(|(own, _)| own.as_js_str() == name)).unwrap_or(false);
        if kept && !link.admits(value) { smelt_stray_refuse(&name.to_string_lossy(), Some(value)); }
    }
}
#[allow(dead_code)]
impl<K, V> SmeltRecord<K, V> {
    //~ This dictionary, whose values are those `fits` admits.
    fn smelt_admitting(self, fits: impl Fn(&SmeltUnknown) -> bool + 'static) -> Self {
        if let Some(link) = self.store.live.borrow_mut().as_mut() { link.fits = Some(::std::rc::Rc::new(fits)); }
        self
    }
}
#[allow(dead_code)]
impl<K: Eq + ::std::hash::Hash + Clone + SmeltPropertyKey, V: Clone> SmeltRecord<K, V> {
    //~ The entries, for a reader that carries them to a place of another type:
    //~ a value the object keeps beside its fields is handed over as it is.
    fn smelt_carried(&self) -> ::std::vec::IntoIter<(K, Result<V, SmeltUnknown>)> {
        self.store.live_carried().unwrap_or_else(|| self.iter().map(|(key, value)| (key, Ok(value))).collect()).into_iter()
    }
}
#[allow(dead_code)]
impl<K: Eq + ::std::hash::Hash + SmeltPropertyKey, V> SmeltStoreCell<K, V> {
    //~ Throw when a view's object keeps a value `V` does not have for `key`,
    //~ which is about to be read.
    fn check_kept_key(&self, key: &K) {
// @smelt:if viewed_objects
        if self.runs_getters() { return; }
// @smelt:end
        if let Some((object, name)) = self.live_target(key) && let Some(value) = smelt_live_get(&object, name) { self.check_kept_at(name, &value); }
    }
}
#[allow(dead_code)]
impl<K: Eq + ::std::hash::Hash + SmeltPropertyKey, V: PartialEq> SmeltRecord<K, V> {
    //~ Whether two dictionaries are equal when one of them keeps a value `V`
    //~ does not have, which only another view that keeps it equals.
    fn smelt_kept_eq(&self, other: &Self) -> Option<bool> {
        let (left, right) = match (self.store.live_kept(), other.store.live_kept()) {
            (Some(left), Some(right)) => (left, right),
            (None, None) => return None,
            _ => return Some(false),
        };
        Some(left.len() == right.len() && left.iter().all(|(key, value)| right.iter().any(|(found, held)| found == key && held == value)))
    }
}
// @smelt:item-end

// The copy `structuredClone` makes of an object holds what the object does.
// @smelt:item smelt_stray_clone when strays & structured_clone_typed & structured_clone
/// Give the object of `copy` what the one at `source` keeps beside its fields,
/// cloned.
fn smelt_stray_clone(source: usize, copy: &::std::rc::Rc<dyn ::std::any::Any>) {
    let Some((order, extras, deleted)) = smelt_open_shape_read(source, |shape| (shape.order.clone(), shape.extras.clone(), shape.deleted.clone())) else { return };
    let extras = extras.into_iter().map(|(key, value)| (key, smelt_structured_clone(&value))).collect();
    smelt_stray_change(copy, Vec::new, |shape| { shape.order = order; shape.extras = extras; shape.deleted = deleted; });
}
// @smelt:item-end

// @smelt:item smelt_stray_clone_view when strays & live_views & structured_clone_typed & structured_clone
#[allow(dead_code)]
impl<K, V> SmeltRecord<K, V> {
    //~ The copy of a dictionary view whose object keeps values beside its
    //~ fields: a view, of the same type, of a copy of that object. `None` for
    //~ every other dictionary, which is copied entry by entry.
    fn smelt_stray_clone_view(&self) -> Option<Self> {
        let link = self.store.live_link()?;
        let (mut entries, mut kept) = (Vec::new(), Vec::new());
        for (name, beside, value) in link.kept_entries()? {
            if beside { kept.push(name.clone()); }
            entries.push((name, smelt_structured_clone(&value)));
        }
        let order = entries.iter().map(|(name, _)| name.clone()).collect::<Vec<_>>();
        let (extras, fields) = entries.into_iter().partition::<Vec<_>, _>(|(name, _)| kept.contains(name));
        let object = SmeltLiveDict { record: fields.into_iter().collect::<SmeltRecord<JsString, SmeltUnknown>>(), erase: ::std::rc::Rc::new(SmeltUnknown::clone) };
        smelt_open_shape_write(&object, |shape| { shape.order = order; shape.extras = extras; });
        let copy = Self { id: smelt_next_object_id(), store: ::std::rc::Rc::new(SmeltStoreCell::new(SmeltFieldStore::default())) };
        *copy.store.live.borrow_mut() = Some(SmeltLiveLink { object: ::std::rc::Rc::new(object), ..link });
        Some(copy)
    }
}
// @smelt:item-end
