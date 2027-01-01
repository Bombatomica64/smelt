// `SmeltObject`: the erased JavaScript object.

// @smelt:item SmeltObject when unknown
#[derive(Debug)]
pub struct SmeltObject {
    id: usize,
// @smelt:if reference_origins
    store: ::std::rc::Rc<SmeltStoreCell<JsString, SmeltUnknown>>,
// @smelt:else
//=     store: ::std::rc::Rc<::std::cell::RefCell<SmeltFieldStore<JsString, SmeltUnknown>>>,
// @smelt:end
}

impl Clone for SmeltObject { fn clone(&self) -> Self { Self { id: self.id, store: self.store.clone() } } }

//~ A handle on an erased object that does not keep it alive: what an object
//~ stores to answer ITSELF (an iterator's `[Symbol.iterator]()` returns the
//~ iterator) without a reference cycle that would never be freed.
#[derive(Clone)]
struct SmeltWeakObject {
    id: usize,
// @smelt:if reference_origins
    store: ::std::rc::Weak<SmeltStoreCell<JsString, SmeltUnknown>>,
// @smelt:else
//=     store: ::std::rc::Weak<::std::cell::RefCell<SmeltFieldStore<JsString, SmeltUnknown>>>,
// @smelt:end
}

impl SmeltObject {
    /// A handle on this object that does not keep it alive.
    fn downgrade(&self) -> SmeltWeakObject { SmeltWeakObject { id: self.id, store: ::std::rc::Rc::downgrade(&self.store) } }
}

impl SmeltWeakObject {
    /// The object, while anything else still holds it.
    fn upgrade(&self) -> Option<SmeltObject> { self.store.upgrade().map(|store| SmeltObject { id: self.id, store }) }
}
// @smelt:item-end

//~ Typed JavaScript records read source property names through these, with
//~ or without the erased object in the program.
// @smelt:item impl_SmeltRecord_JsString_V when record & js_string
impl<V> SmeltRecord<JsString, V> {
    //~ Whether the record has the key spelled by the runtime text `key`.
    #[allow(dead_code)]
    fn has_text_key(&self, key: &str) -> bool { key.with_js_key(|key| /*@if linked_stores*/self.store.live_has(key.units()).unwrap_or_else(|| /*@end*/self.store.borrow().contains_key(key.units())/*@if linked_stores*/)/*@end*/) }
    //~ The value at the key spelled by the runtime text `key`.
    #[allow(dead_code)]
    fn get_text(&self, key: &str) -> Option<V> where V: Clone { key.with_js_key(|key| /*@if linked_stores*/self.store.live_get(key.units()).or_store(|| /*@end*/self.store.borrow().get(key.units()).cloned()/*@if linked_stores*/)/*@end*/) }
}
// @smelt:item-end

// @smelt:item SmeltObjectKey when js_string
//~ Seven one-byte code units and the length fit in a word. Length plus
//~ one in the top byte separates every exact key (including empty and
//~ NUL-padded names) from the ordinary 32-bit fingerprints.
#[inline]
fn smelt_short_name(bytes: &[u8]) -> u64 {
    let mut tag = [0_u8; 8];
    tag[..bytes.len()].copy_from_slice(bytes);
    tag[7] = u8::try_from(bytes.len()).expect("at most seven ASCII bytes") + 1;
    u64::from_le_bytes(tag)
}

//~ A key an erased object is read by: a JavaScript string as it is, and the
//~ runtime's own `&str` keys (markers, spec property names) encoded on the
//~ stack when they are short, so a marker probe allocates nothing.
pub trait SmeltObjectKey {
    //~ Calls `read` with the key as a JavaScript string.
    fn with_js_key<R>(&self, read: impl FnOnce(JsStr<'_>) -> R) -> R;
    //~ The key as ASCII text in the runtime's `__smelt` namespace (a marker
    //~ the runtime spells itself), else `None`.
    fn smelt_marker_text(&self) -> Option<&str> { None }
    //~ Exact tag of a short host key, without building a UTF-16 buffer.
    fn smelt_short_tag(&self) -> Option<u64> { None }
}

impl SmeltObjectKey for str {
    fn with_js_key<R>(&self, read: impl FnOnce(JsStr<'_>) -> R) -> R {
        let mut buffer = [0u16; 64];
        if self.len() <= buffer.len() && self.is_ascii() {
            for (slot, byte) in buffer.iter_mut().zip(self.bytes()) { *slot = u16::from(byte); }
            return read(JsStr::from_units(&buffer[..self.len()]));
        }
        read(JsString::from(self).as_js_str())
    }
    #[inline]
    fn smelt_short_tag(&self) -> Option<u64> {
        (self.len() <= 7 && self.is_ascii()).then(|| smelt_short_name(self.as_bytes()))
    }
    #[inline]
    fn smelt_marker_text(&self) -> Option<&str> { (self.starts_with("__smelt") && self.is_ascii()).then_some(self) }
}
impl SmeltObjectKey for String { fn with_js_key<R>(&self, read: impl FnOnce(JsStr<'_>) -> R) -> R { self.as_str().with_js_key(read) } fn smelt_marker_text(&self) -> Option<&str> { self.as_str().smelt_marker_text() } fn smelt_short_tag(&self) -> Option<u64> { self.as_str().smelt_short_tag() } }
impl SmeltObjectKey for JsStr<'_> { fn with_js_key<R>(&self, read: impl FnOnce(JsStr<'_>) -> R) -> R { read(*self) } }
impl SmeltObjectKey for JsString { fn with_js_key<R>(&self, read: impl FnOnce(JsStr<'_>) -> R) -> R { read(self.as_js_str()) } }
impl<T: SmeltObjectKey + ?Sized> SmeltObjectKey for &T { fn with_js_key<R>(&self, read: impl FnOnce(JsStr<'_>) -> R) -> R { (**self).with_js_key(read) } fn smelt_marker_text(&self) -> Option<&str> { (**self).smelt_marker_text() } fn smelt_short_tag(&self) -> Option<u64> { (**self).smelt_short_tag() } }
// @smelt:item-end

// @smelt:item impl_SmeltObject when unknown
impl SmeltObject {
    //~ A JavaScript object is a REFERENCE value, so recovering an erased one
    //~ at its record type must not copy it: `SmeltObject` and
    //~ `SmeltRecord<JsString, SmeltUnknown>` are the same representation (an id
    //~ plus a shared field store), so the recovery can hand back a second
    //~ handle on the SAME store. Rebuilding the entries instead detached the
    //~ recovered record from the value it came from, and every write through
    //~ it -- `Object.assign(erasedTarget, source)`, a property store on a
    //~ recovered object -- landed in a copy nothing else could see.
    //~ A second handle on this object's own field store.
    fn smelt_shared_record(&self) -> SmeltRecord<JsString, SmeltUnknown> { /*@if construct*/smelt_proxy_sync(self); /*@end*/SmeltRecord { id: self.id, store: ::std::rc::Rc::clone(&self.store) } }
    //~ Build an erased object from entries in source order.
    //~
    //~ The entry sequence is ordered on purpose: JavaScript own-key order is a
    //~ property of how the object was written, and a `HashMap` argument would
    //~ have thrown that away before the constructor could see it. Duplicate
    //~ keys keep the first key's position and take the last value, as in JS.
    fn new<K: Into<JsString>>(entries: Vec<(K, SmeltUnknown)>) -> Self { Self::filled(smelt_next_object_id(), entries) }
    //~ Build an erased object that keeps a source value's reference identity.
    //~ The new store becomes an owner of that identity's recorded prototype
    //~ (`smelt_object_prototype_adopt`): it can name the object as long as
    //~ it lives.
    fn with_id<K: Into<JsString>>(id: usize, entries: Vec<(K, SmeltUnknown)>) -> Self { let object = Self::filled(id, entries); smelt_object_prototype_adopt(id, || object.store.borrow_mut().smelt_liveness()); object }
    //~ A store holding `entries` under the identity `id`.
// @smelt:if reference_origins
    fn filled<K: Into<JsString>>(id: usize, entries: Vec<(K, SmeltUnknown)>) -> Self { let object = Self { id, store: ::std::rc::Rc::new(SmeltStoreCell::new(SmeltFieldStore::with_capacity(entries.len()))) }; for (key, value) in entries { object.insert(key, value); } object }
// @smelt:else
//=     fn filled<K: Into<JsString>>(id: usize, entries: Vec<(K, SmeltUnknown)>) -> Self { let object = Self { id, store: ::std::rc::Rc::new(::std::cell::RefCell::new(SmeltFieldStore::with_capacity(entries.len()))) }; for (key, value) in entries { object.insert(key, value); } object }
// @smelt:end
    fn from_unknown_record(record: SmeltRecord<JsString, SmeltUnknown>) -> Self { Self { id: record.id, store: record.store } }
    fn len(&self) -> usize { /*@if live_views*/if let Some(keys) = self.store.live_keys() { return keys.len(); } /*@end*/self.store.borrow().len() }
    //~ Whether `key` is a runtime marker this object certainly lacks, told
    //~ from its store's internal-key fingerprints (`internal_prints`) before
    //~ the key is encoded: the erased property read probes a dozen markers
    //~ per read of an object holding any. An ASCII text's fingerprint is its
    //~ code units' (same length, same first and last byte). A live view is
    //~ left to its record, which may own a key in the namespace.
    #[inline]
    fn smelt_lacks_marker(&self, key: &(impl SmeltObjectKey + ?Sized)) -> bool {
        let Some(text) = key.smelt_marker_text() else { return false };
        /*@if live_views*/if self.store.is_live() { return false; }/*@end*/
        self.store.borrow().lacks_internal_fingerprint(smelt_field_fingerprint(text.as_bytes()))
    }
    #[inline]
    fn contains_key(&self, key: &(impl SmeltObjectKey + ?Sized)) -> bool { if self.smelt_lacks_marker(key) { return false; } key.with_js_key(|key| /*@if live_views*/self.store.live_has(key.units()).unwrap_or_else(|| /*@end*/self.store.borrow().contains_key(key.units())/*@if live_views*/)/*@end*/) }
    //~ A small ordinary store can answer a short key entirely from the
    //~ entries. Views must still ask the live record, dictionaries use the
    //~ hash index, and the synthetic Date key is longer than seven bytes.
    #[inline]
    fn get(&self, key: &(impl SmeltObjectKey + ?Sized)) -> Option<SmeltUnknown> {
        if /*@if live_views*/!self.store.is_live() && /*@end*/let Some(tag) = key.smelt_short_tag() {
            let store = self.store.borrow();
            if store.index.is_none() {
                return store.entries.iter().find(|entry| entry.fingerprint == tag).map(|entry| entry.value.clone());
            }
        }
        self.get_key(key)
    }
    #[inline]
    //~ An erased view of a concrete `Date` (`IntoSmeltUnknown for SmeltDate`
    //~ keeps the date as the store's origin) IS that date: its time value is
    //~ the date's current one, which a write through the concrete handle may
    //~ have changed since the view was made. The same holds for a `RegExp`
    //~ and its `lastIndex`.
// @smelt:if date
    fn get_key(&self, key: &(impl SmeltObjectKey + ?Sized)) -> Option<SmeltUnknown> { if key.smelt_marker_text() != Some("__smelt_date") && self.smelt_lacks_marker(key) { return None; } key.with_js_key(|key| { /*@if live_views*/if let SmeltLiveRead::Record(found) = self.store.live_get(key.units()) { return found; } /*@end*//*@if regexp_origins*/if key == "lastIndex" && let Some(regexp) = self.smelt_origin::<SmeltRegExp>() { return Some(SmeltUnknown::Number(smelt_units_to_number(*regexp.last_index.borrow()))); } /*@end*/if key == "__smelt_date" && let Some(date) = self.store.origin().as_ref().and_then(|origin| origin.downcast_ref::<SmeltDate>()) { return Some(SmeltUnknown::Number(date.get_time())); } self.store.borrow().get(key.units()).cloned() }) }
// @smelt:else
//=     fn get_key(&self, key: &(impl SmeltObjectKey + ?Sized)) -> Option<SmeltUnknown> { if self.smelt_lacks_marker(key) { return None; } key.with_js_key(|key| { /*@if regexp_origins*/if key == "lastIndex" && let Some(regexp) = self.smelt_origin::<SmeltRegExp>() { return Some(SmeltUnknown::Number(smelt_units_to_number(*regexp.last_index.borrow()))); } /*@end*//*@if live_views*/self.store.live_get(key.units()).or_store(|| /*@end*/self.store.borrow().get(key.units()).cloned()/*@if live_views*/)/*@end*/ }) }
// @smelt:end
    //~ [`Self::get`] spelled like a record's text-keyed read.
    #[allow(dead_code)]
    fn get_text(&self, key: &str) -> Option<SmeltUnknown> { self.get(key) }
    //~ Writing the time value of an erased `Date` view (a setter on a date
    //~ whose static type erased it) sets the date it is a view of, so every
    //~ alias, typed or erased, sees one object as in JavaScript.
// @smelt:if date
    //~ A value a live view's record took and the view does not keep
    //~ (`live_set`: anything but an erased array, object or function) is the
    //~ record's alone: the view's cached entry is not written, since every
    //~ read of it asks the record (`live_get`) or refreshes first (`sync`),
    //~ and a view that only writes such values allocates no store of its
    //~ own. There is no previous value to answer with (the cache never was
    //~ one). A reference value is still stored: it replaces the handle the
    //~ view hands out for that key.
    fn insert(&self, key: impl Into<JsString>, value: SmeltUnknown) -> Option<SmeltUnknown> { let key = key.into(); if key == "__smelt_date" && let SmeltUnknown::Number(time) = &value && let Some(date) = self.store.origin().as_ref().and_then(|origin| origin.downcast_ref::<SmeltDate>()) { date.set_time(*time); } /*@if regexp_origins*/if key == "lastIndex" && let SmeltUnknown::Number(index) = &value && let Some(regexp) = self.smelt_origin::<SmeltRegExp>() { *regexp.last_index.borrow_mut() = smelt_units_from_number(*index); } /*@end*//*@if live_views*/if self.store.live_set(&key, &value) == Some(false) { return None; } /*@end*/self.store.borrow_mut().insert(key, value) }
// @smelt:else
//=     fn insert(&self, key: impl Into<JsString>, value: SmeltUnknown) -> Option<SmeltUnknown> { let key = key.into(); /*@if regexp_origins*/if key == "lastIndex" && let SmeltUnknown::Number(index) = &value && let Some(regexp) = self.smelt_origin::<SmeltRegExp>() { *regexp.last_index.borrow_mut() = smelt_units_from_number(*index); } /*@end*//*@if live_views*/if self.store.live_set(&key, &value) == Some(false) { return None; } /*@end*/self.store.borrow_mut().insert(key, value) }
// @smelt:end
    fn remove(&self, key: &(impl SmeltObjectKey + ?Sized)) -> Option<SmeltUnknown> { /*@if define_properties*/key.with_js_key(|key| smelt_set_property_attributes(self.id, key, SMELT_OPEN_PROPERTY)); /*@end*/key.with_js_key(|key| /*@if live_views*/{ self.store.sync(); self.store.live_remove(key.units()); /*@end*/self.store.borrow_mut().remove(key.units())/*@if live_views*/ }/*@end*/) }
    fn iter(&self) -> ::std::vec::IntoIter<(JsString, SmeltUnknown)> { /*@if live_views*/self.store.sync(); /*@end*/self.store.borrow().entries.collect_with(|entry| (entry.key.clone(), entry.value.clone())).into_iter() }
    fn keys(&self) -> Vec<JsString> { /*@if live_views*/if let Some(keys) = self.store.live_keys() { return keys; } /*@end*/self.store.borrow().entries.collect_with(|entry| entry.key.clone()) }
    fn values(&self) -> Vec<SmeltUnknown> { /*@if live_views*/self.store.sync(); /*@end*/self.store.borrow().entries.collect_with(|entry| entry.value.clone()) }
// @smelt:if reference_origins
    //~ Record the live typed value this erased object is a view of.
    //~
    //~ Called by a reference record's erasure with a clone of its handle, so
    //~ narrowing the erased object back hands out the SAME instance rather than
    //~ a copy rebuilt from the field snapshot.
    #[allow(dead_code)]
    fn smelt_with_origin<T: 'static>(self, origin: T) -> Self { *self.store.origin_mut() = Some(Box::new(origin)); self }
    //~ The live typed value this erased object is a view of, when it is a `T`.
    #[allow(dead_code)]
    fn smelt_origin<T: Clone + 'static>(&self) -> Option<T> { /*@if live_views*/if let Some(link) = self.store.live.borrow().as_ref() { return smelt_live_origin(&*link.object); } /*@end*/self.store.origin().as_ref().and_then(|origin| origin.downcast_ref::<T>()).cloned() }
// @smelt:if live_views
    //~ An erased view of the typed record `record` (see `live_view.rs`): the
    //~ record stays the one object, and this view reads and writes it.
    #[allow(dead_code)]
    fn smelt_live_view<T: SmeltLiveObject + Clone + 'static>(id: usize, record: T) -> Self { Self::smelt_live_view_of(id, ::std::rc::Rc::new(record)) }
    //~ `smelt_live_view` of an object already behind its trait.
    #[allow(dead_code)]
    fn smelt_live_view_of(id: usize, record: ::std::rc::Rc<dyn SmeltLiveObject>) -> Self {
        let object = Self { id, store: ::std::rc::Rc::new(SmeltStoreCell::new(SmeltFieldStore::default())) };
        *object.store.live.borrow_mut() = Some(SmeltLiveLink::erased(record));
        smelt_object_prototype_adopt(id, || object.store.borrow_mut().smelt_liveness());
        object
    }
    //~ Make this erased object the view of `instance`, a class instance: its
    //~ data keys are the instance's own, read and written there, and the store
    //~ holds only what the runtime keeps about the object (class marker,
    //~ prototype members).
    #[allow(dead_code)]
    fn smelt_with_live<T: SmeltLiveObject + 'static>(self, instance: T) -> Self { *self.store.live.borrow_mut() = Some(SmeltLiveLink::erased(::std::rc::Rc::new(instance))); self }
    //~ Make this plain erased object a view of `record`, the typed record
    //~ just built from its properties, so the two are ONE object from here on:
    //~ they share an identity, either side's writes are the other's, and the
    //~ record keeps this object's own key order and undeclared properties.
    //~ The view of a typed dictionary makes that dictionary the record's view
    //~ (`smelt_live_become`). An object that already stands for another
    //~ typed value (a record, a host value) or carries the runtime's own keys is left as it is. Where it
    //~ stands for a record of another type, `record` is a copy of it, and
    //~ the copy has its key order, undeclared properties and integrity level.
    #[allow(dead_code)]
    fn smelt_adopt<T: SmeltLiveObject + Clone + 'static>(&self, record: &T) {
// @smelt:if accessors
        record.smelt_take_accessors(self);
// @smelt:end
        let live = self.store.live.borrow().as_ref().map(|link| ::std::rc::Rc::clone(&link.object));
        if let Some(object) = live {
            //~ Before the object becomes a view: it may keep values its own type refused.
            let entries = self.iter().collect();
            if object.smelt_live_become(::std::rc::Rc::new(record.clone())) {
                smelt_live_adopt(record, self.id, entries);
                return;
            }
            smelt_live_shape(record, entries);
// @smelt:if object_integrity
            //~ Nobody can write to a frozen object, so a copy that refuses writes
            //~ too is that object.
            smelt_integrity_raise(Some(smelt_reference_object_identity(&record.smelt_live_cell())), smelt_integrity_level(Some(self.id)));
// @smelt:end
// @smelt:if define_properties
            let copy = smelt_reference_object_identity(&record.smelt_live_cell());
            let held = SMELT_PROPERTY_ATTRIBUTES.with(|table| table.borrow().get(&self.id).cloned());
            for (key, attributes) in held.into_iter().flatten() { smelt_set_property_attributes(copy, key.as_js_str(), attributes); }
// @smelt:end
            return;
        }
        if !self.store.is_adoptable() { return; }
        let entries = { let store = self.store.borrow(); store.entries().map(|entry| (entry.key.clone(), entry.value.clone())).collect::<Vec<_>>() };
        smelt_live_adopt(record, self.id, entries);
        *self.store.live.borrow_mut() = Some(SmeltLiveLink::erased(::std::rc::Rc::new(record.clone())));
    }
// @smelt:end
    //~ Build an erased object whose entries `build` produces on first use (see `SmeltStoreCell`).
    #[allow(dead_code)]
    fn lazy_with_id<K: Into<JsString>>(id: usize, build: impl FnOnce() -> Vec<(K, SmeltUnknown)> + 'static) -> Self { let object = Self { id, store: ::std::rc::Rc::new(SmeltStoreCell::lazy(SmeltFieldStore::default(), Box::new(move || build().into_iter().map(|(key, value)| (key.into(), value)).collect()), |store, entries| { for (key, value) in entries { store.insert(key, value); } })) }; smelt_object_prototype_adopt(id, || object.store.borrow_mut().smelt_liveness()); object }
// @smelt:end
}
// @smelt:if reference_origins

// @smelt:end
// @smelt:item-end

// @smelt:item impl_Drop_for_erased_containers when unknown
//~ Dropping an erased array or object releases its elements one level at a
//~ time from a heap worklist instead of through nested `Drop` calls, so a
//~ value of any nesting depth (`JSON.parse` of 200 000 nested arrays) is
//~ freed without exhausting the Rust stack. Only the last handle owns the
//~ elements; a shared container is left to its other handles.
impl Drop for SmeltArray {
    fn drop(&mut self) {
// @smelt:if erased_cycles
        //~ Released to a non-zero count: a candidate root (`cycle_collector.rs`).
        smelt_cc_release(&self.values, |values| values.try_borrow().map_or(true, |values| smelt_cc_any_edges(values.len(), values.iter())));
// @smelt:end
        if ::std::rc::Rc::strong_count(&self.values) != 1 { return; }
        let Ok(mut values) = self.values.try_borrow_mut() else { return };
        if !values.iter().any(SmeltUnknown::smelt_is_erased_container) { return; }
        let pending = ::std::mem::take(&mut *values);
        drop(values);
        smelt_drop_erased_values(pending);
    }
}

impl Drop for SmeltObject {
    fn drop(&mut self) {
// @smelt:if erased_cycles
// @smelt:if reference_origins
        smelt_cc_release(&self.store, |store| store.cell/*@if py_wide*/.store/*@end*/.try_borrow().map_or(true, |store| smelt_cc_any_edges(store.entries.len(), store.entries.iter().map(|entry| &entry.value))));
// @smelt:else
//=         smelt_cc_release(&self.store, |store| store.try_borrow().map_or(true, |store| smelt_cc_any_edges(store.entries.len(), store.entries.iter().map(|entry| &entry.value))));
// @smelt:end
// @smelt:end
        if let Some(pending) = smelt_take_object_values(self) { smelt_drop_erased_values(pending); }
    }
}

impl SmeltUnknown {
    //~ Whether dropping this value can recurse: an array or an object.
    const fn smelt_is_erased_container(&self) -> bool { matches!(self, Self::Array(_) | Self::Object(_)) }
}

//~ The values of an object this is the last handle of, taken out of its
//~ store when one of them is itself a container.
fn smelt_take_object_values(object: &SmeltObject) -> Option<Vec<SmeltUnknown>> {
    if ::std::rc::Rc::strong_count(&object.store) != 1 { return None; }
// @smelt:if reference_origins
    let mut store = object.store.cell/*@if py_wide*/.store/*@end*/.try_borrow_mut().ok()?;
// @smelt:else
//=     let mut store = object.store.try_borrow_mut().ok()?;
// @smelt:end
    if !store.entries.iter().any(|entry| entry.value.smelt_is_erased_container()) { return None; }
    Some(::std::mem::take(&mut store.entries).into_vec().into_iter().map(|entry| entry.value).collect())
}

//~ Drop `pending` and everything only it owns, depth-first on the heap.
fn smelt_drop_erased_values(mut pending: Vec<SmeltUnknown>) {
    while let Some(value) = pending.pop() {
        match value {
            SmeltUnknown::Array(array) => {
                if ::std::rc::Rc::strong_count(&array.values) == 1 && let Ok(mut values) = array.values.try_borrow_mut() { pending.append(&mut values); }
            }
            SmeltUnknown::Object(object) => {
                if let Some(mut values) = smelt_take_object_values(&object) { pending.append(&mut values); }
            }
            _ => {}
        }
    }
}
// @smelt:item-end

// @smelt:item impl_SmeltRecord_K_V when reference_origins & unknown
impl<K, V> SmeltRecord<K, V> {
    //~ The live typed value this record's store is an erased view of, when it is a `T`.
    #[allow(dead_code)]
    fn smelt_origin<T: Clone + 'static>(&self) -> Option<T> { /*@if live_views*/if let Some(link) = self.store.live.borrow().as_ref() { return smelt_live_origin(&*link.object); } /*@end*/self.store.origin().as_ref().and_then(|origin| origin.downcast_ref::<T>()).cloned() }
}
// @smelt:if live_views
impl SmeltRecord<JsString, SmeltUnknown> {
    //~ `SmeltObject::smelt_adopt` for the record handle on an erased object's store.
    #[allow(dead_code)]
    fn smelt_adopt<T: SmeltLiveObject + Clone + 'static>(&self, record: &T) { SmeltObject::from_unknown_record(self.clone()).smelt_adopt(record); }
}
impl<V: 'static> SmeltRecord<JsString, V> {
    //~ `SmeltObject::smelt_adopt` for a dictionary of a concrete value type:
    //~ the typed record just built from its entries becomes the one object,
    //~ and this dictionary a live typed view of it (`wrap`/`unwrap` convert
    //~ one value, as `smelt_typed_view`'s do). An object literal kept as a
    //~ `SmeltRecord<JsString, bool>` and passed where an interface is
    //~ expected is then written by the callee, not copied for it.
    #[allow(dead_code)]
    fn smelt_adopt_typed<T: SmeltLiveObject + Clone + 'static>(&self, record: &T, wrap: impl Fn(SmeltUnknown) -> V + 'static, unwrap: impl Fn(&V) -> SmeltUnknown + 'static) {
        if !self.store.is_adoptable() { return; }
        let entries = { let store = self.store.borrow(); store.entries().map(|entry| (entry.key.clone(), unwrap(&entry.value))).collect::<Vec<_>>() };
        smelt_live_adopt(record, self.id, entries);
        *self.store.live.borrow_mut() = Some(SmeltLiveLink { object: ::std::rc::Rc::new(record.clone()), key: |name| name, wrap: ::std::rc::Rc::new(wrap), unwrap: ::std::rc::Rc::new(unwrap), same: |_, _| false, apply: |store, entries, same| store.resync(entries, same), keeps: |_| false/*@if strays*/, fits: None/*@end*/ });
    }
}
// @smelt:end
// @smelt:item-end

// @smelt:item smelt_object_has_host_marker when unknown
/// Return whether an erased object key is visible to JavaScript `for...in` iteration.
fn smelt_object_has_host_marker(object: &SmeltObject) -> bool { object.store.borrow().has_internal_keys() && ["__smelt_abortcontroller", "__smelt_abortsignal", "__smelt_arraybuffer", "__smelt_sharedarraybuffer", "__smelt_int8array", "__smelt_uint8array", "__smelt_uint8clampedarray", "__smelt_int16array", "__smelt_uint16array", "__smelt_int32array", "__smelt_uint32array", "__smelt_float32array", "__smelt_float64array", "__smelt_bigint64array", "__smelt_biguint64array", "__smelt_buffer", "__smelt_dataview", "__smelt_weakmap", "__smelt_weakset", "__smelt_file", "__smelt_blob", "__smelt_headers", "__smelt_urlsearchparams", "__smelt_url", "__smelt_crypto_key", "__smelt_request", "__smelt_response", "__smelt_textencoder", "__smelt_textdecoder", "__smelt_eventemitter", "__smelt_httpserver", "__smelt_incomingmessage", "__smelt_serverresponse", "__smelt_formdata", "__smelt_databasesync", "__smelt_statementsync", "__smelt_readablestream", "__smelt_domexception", "__smelt_intl_collator", "__smelt_intl_displaynames", "__smelt_intl_durationformat", "__smelt_intl_listformat", "__smelt_intl_locale", "__smelt_intl_numberformat", "__smelt_intl_pluralrules", "__smelt_intl_segmenter", "__smelt_number", "__smelt_boolean", "__smelt_string", "__smelt_symbol", "__smelt_builtin_namespace", "__smelt_global_object"].iter().any(|marker| object.contains_key(marker)) }
fn smelt_record_has_host_marker<V>(record: &SmeltRecord<JsString, V>) -> bool { record.store.borrow().has_internal_keys() && ["__smelt_abortcontroller", "__smelt_abortsignal", "__smelt_arraybuffer", "__smelt_sharedarraybuffer", "__smelt_int8array", "__smelt_uint8array", "__smelt_uint8clampedarray", "__smelt_int16array", "__smelt_uint16array", "__smelt_int32array", "__smelt_uint32array", "__smelt_float32array", "__smelt_float64array", "__smelt_bigint64array", "__smelt_biguint64array", "__smelt_buffer", "__smelt_dataview", "__smelt_weakmap", "__smelt_weakset", "__smelt_file", "__smelt_blob", "__smelt_headers", "__smelt_urlsearchparams", "__smelt_url", "__smelt_crypto_key", "__smelt_request", "__smelt_response", "__smelt_textencoder", "__smelt_textdecoder", "__smelt_eventemitter", "__smelt_httpserver", "__smelt_incomingmessage", "__smelt_serverresponse", "__smelt_formdata", "__smelt_databasesync", "__smelt_statementsync", "__smelt_readablestream", "__smelt_domexception", "__smelt_intl_collator", "__smelt_intl_displaynames", "__smelt_intl_durationformat", "__smelt_intl_listformat", "__smelt_intl_locale", "__smelt_intl_numberformat", "__smelt_intl_pluralrules", "__smelt_intl_segmenter", "__smelt_number", "__smelt_boolean", "__smelt_string", "__smelt_symbol", "__smelt_builtin_namespace", "__smelt_global_object"].iter().any(|marker| record.has_text_key(marker)) }
// @smelt:item-end

// @smelt:item impl_PartialEq_for_SmeltObject when unknown
impl PartialEq for SmeltObject { fn eq(&self, other: &Self) -> bool { let mut smelt_seen = ::std::collections::HashSet::new(); smelt_object_structural_eq(self, other, &mut smelt_seen) } }
impl Eq for SmeltObject {}
impl ::std::hash::Hash for SmeltObject { fn hash<H: ::std::hash::Hasher>(&self, state: &mut H) { let mut smelt_seen = ::std::collections::HashSet::new(); smelt_object_structural_hash(self, state, &mut smelt_seen); } }
impl IntoIterator for SmeltObject { type Item = (JsString, SmeltUnknown); type IntoIter = ::std::vec::IntoIter<(JsString, SmeltUnknown)>; fn into_iter(self) -> Self::IntoIter { self.iter() } }

// @smelt:item-end
