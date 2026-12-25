// A record read at another value type (`SmeltSeenRecord`).
//
// `Record<string, string> | Record<string, string[]>` is one object, whichever
// arm the program reads it at, and so is a `Record<string, string>` in a slot
// of `Record<string, string | string[]>`. One record is the storage, the one
// with the widest values; every other type it is read at is a view, which
// converts each value as it is read or written. A value the view's type has no
// place for throws the `TypeError` of a union in an excluded arm when it is
// read, and only then: its key is listed, asked for and deleted as any other,
// and the whole record is printed and serialized as the storage is. `undefined`
// read by its key is what a missing key answers.

// @smelt:item SmeltSeenRecord when record_views & record
/// What a record that is a view of another record asks of it.
//~
//~ The storage's value type is in the implementation (`SmeltSeenAs`) alone.
pub trait SmeltSeenRecord<K, V> {
    //~ The keys, in own-key order.
    fn seen_keys(&self) -> Vec<K>;
    fn seen_has(&self, key: JsStr<'_>) -> bool;
    fn seen_get(&self, key: JsStr<'_>) -> Option<V>;
    fn seen_set(&self, key: JsStr<'_>, value: &V);
    fn seen_remove(&self, key: JsStr<'_>);
    //~ Make `cell`, the view's own store, hold what the storage does.
    fn seen_refresh(&self, cell: &::std::cell::RefCell<SmeltFieldStore<K, V>>);
    //~ The same for the one entry `key`.
    fn seen_refresh_at(&self, key: JsStr<'_>, cell: &::std::cell::RefCell<SmeltFieldStore<K, V>>);
    //~ The record of type `wanted` behind the view, at any depth: what it is a
    //~ view of may be a view itself.
    fn seen_record(&self, wanted: ::std::any::TypeId) -> Option<&dyn ::std::any::Any>;
// @smelt:if unknown
    //~ The storage as an erased object, when its values erase: a live view of
    //~ it where the program has those, else a copy.
    fn seen_object(&self) -> Option<SmeltObject>;
// @smelt:end
}

/// The view of `storage`, whose values are `S`, at the value type `V`. `read`
/// and `write` answer `None` for an `undefined` the other type has no place for.
struct SmeltSeenAs<S, V> {
    storage: SmeltRecord<JsString, S>,
    read: Box<dyn Fn(S) -> Option<V>>,
    write: Box<dyn Fn(V) -> Option<S>>,
// @smelt:if unknown
    object: Box<dyn Fn(&SmeltRecord<JsString, S>) -> Option<SmeltObject>>,
// @smelt:end
}

impl<S: Clone + 'static, V: Clone> SmeltSeenRecord<JsString, V> for SmeltSeenAs<S, V> {
    fn seen_keys(&self) -> Vec<JsString> { self.storage.keys().collect() }
    fn seen_has(&self, key: JsStr<'_>) -> bool { self.storage.contains_key(key.units()) }
    fn seen_get(&self, key: JsStr<'_>) -> Option<V> { self.storage.get(key.units()).and_then(|value| (self.read)(value)) }
    fn seen_set(&self, key: JsStr<'_>, value: &V) { drop(self.storage.insert(key.to_js_string(), smelt_seen_present((self.write)(value.clone())))); }
    fn seen_remove(&self, key: JsStr<'_>) { drop(self.storage.remove(key.units())); }
    fn seen_refresh(&self, cell: &::std::cell::RefCell<SmeltFieldStore<JsString, V>>) {
        //~ Every value is converted before the store is borrowed: a value the
        //~ view has no place for throws.
        let entries = self.storage.iter().map(|(key, value)| (key, smelt_seen_present((self.read)(value)))).collect::<Vec<_>>();
        let Ok(mut store) = cell.try_borrow_mut() else { return };
        let mut fresh = SmeltFieldStore::default();
        for (key, value) in entries { drop(fresh.insert(key, value)); }
        let stale = ::std::mem::replace(&mut *store, fresh);
        drop(store);
        drop(stale);
    }
    fn seen_refresh_at(&self, key: JsStr<'_>, cell: &::std::cell::RefCell<SmeltFieldStore<JsString, V>>) {
        let found = self.seen_get(key);
        let mut store = cell.borrow_mut();
        let stale = match found { Some(value) => store.insert(key.to_js_string(), value), None => store.remove(key.units()) };
        drop(store);
        drop(stale);
    }
    fn seen_record(&self, wanted: ::std::any::TypeId) -> Option<&dyn ::std::any::Any> {
        if ::std::any::Any::type_id(&self.storage) == wanted { return Some(&self.storage); }
        self.storage.store.seen.get()?.seen_record(wanted)
    }
// @smelt:if unknown
    fn seen_object(&self) -> Option<SmeltObject> { (self.object)(&self.storage) }
// @smelt:end
}

/// A value of a view that must be there, as each of all its values must.
fn smelt_seen_present<V>(value: Option<V>) -> V { value.unwrap_or_else(|| smelt_throw_union_arm("a value", "undefined")) }

// @smelt:if unknown
#[allow(dead_code)]
impl<S> SmeltRecord<JsString, S> {
    //~ The erased object this record is a view of already, if it is a view.
    fn smelt_viewed_object(&self) -> Option<SmeltObject> {
        if let Some(seen) = self.store.seen.get() { return seen.seen_object(); }
        /*@if live_views*/if let Some(object) = self.store.live.borrow().as_ref().map(|link| ::std::rc::Rc::clone(&link.object)) { return Some(SmeltObject::smelt_live_view_of(self.id, object)); } /*@end*/
        None
    }
}
// @smelt:end

#[allow(dead_code)]
impl<S: Clone + 'static> SmeltRecord<JsString, S> {
    //~ This record at the value type `V`, of which `S` has every value: the
    //~ storage itself when that is of `V`, else a view of this record.
    fn smelt_seen_as<V: Clone + 'static>(&self, read: impl Fn(S) -> Option<V> + 'static, write: impl Fn(V) -> Option<S> + 'static) -> SmeltRecord<JsString, V> {
        self.smelt_storage_at().unwrap_or_else(|| self.smelt_view(read, write/*@if unknown*/, Box::new(Self::smelt_viewed_object)/*@end*/))
    }
    //~ This record at the value type `V`, which has every value of `S` and
    //~ more. The storage must take them, so the entries move to a record of
    //~ `V` and this one, under every name it has, becomes the view of that. A
    //~ record that is a view already is viewed once more: no type of the
    //~ program has the values of both `V` and its storage (`smelt_stored_at`),
    //~ so the write of one the storage lacks throws.
    fn smelt_widened<V: Clone + 'static>(&self, widen: impl Fn(S) -> Option<V> + 'static, narrow: impl Fn(V) -> Option<S> + 'static) -> SmeltRecord<JsString, V> {
        self.smelt_storage_at().unwrap_or_else(|| if self.smelt_is_storage() { self.smelt_moved(widen, narrow/*@if unknown*/, Box::new(SmeltRecord::smelt_viewed_object)/*@end*/) } else { self.smelt_view(widen, narrow/*@if unknown*/, Box::new(Self::smelt_viewed_object)/*@end*/) })
    }
// @smelt:if unknown
    //~ [`Self::smelt_seen_as`] of a record whose values convert to and from the
    //~ erased carrier: `erase` is one value's conversion.
    fn smelt_seen_as_data<V: Clone + 'static>(&self, read: impl Fn(S) -> Option<V> + 'static, write: impl Fn(V) -> Option<S> + 'static, erase: impl Fn(&S) -> SmeltUnknown + 'static) -> SmeltRecord<JsString, V> where S: SmeltFromUnknown {
        self.smelt_storage_at().unwrap_or_else(|| self.smelt_view(read, write, Self::smelt_object_with(erase)))
    }
    //~ [`Self::smelt_widened`] in the same way; `erase` converts a `V`, which
    //~ is what the storage then holds.
    fn smelt_widened_data<V: SmeltFromUnknown + Clone + 'static>(&self, widen: impl Fn(S) -> Option<V> + 'static, narrow: impl Fn(V) -> Option<S> + 'static, erase: impl Fn(&V) -> SmeltUnknown + 'static) -> SmeltRecord<JsString, V> {
        if let Some(storage) = self.smelt_storage_at() { return storage; }
// @smelt:if live_views
        //~ The entries of a live view are an object's properties, which can hold
        //~ more than `S`: the result is a view of that object, not of `S`.
        let object = self.store.live.borrow().as_ref().map(|link| SmeltObject::smelt_live_view_of(self.id, ::std::rc::Rc::clone(&link.object)));
        let erase = ::std::rc::Rc::new(erase);
        let one = ::std::rc::Rc::clone(&erase);
        if let Some(view) = object.and_then(|object| object.smelt_typed_view(V::smelt_from_unknown, move |value| one(value))) { return view; }
        let erase = move |value: &V| erase(value);
// @smelt:end
        if self.smelt_is_storage() { self.smelt_moved(widen, narrow, SmeltRecord::smelt_object_with(erase)) } else { self.smelt_view(widen, narrow, Box::new(Self::smelt_viewed_object)) }
    }
    //~ What gives a storage of `S` as an erased object, each value by `erase`.
    fn smelt_object_with(erase: impl Fn(&S) -> SmeltUnknown + 'static) -> Box<dyn Fn(&Self) -> Option<SmeltObject>> where S: SmeltFromUnknown {
        let erase = ::std::rc::Rc::new(erase);
        Box::new(move |storage| {
            if let Some(object) = storage.smelt_viewed_object() { return Some(object); }
            let erase = ::std::rc::Rc::clone(&erase);
// @smelt:if live_views
            Some(storage.clone().smelt_live_object(move |value| erase(value)))
// @smelt:else
//=             Some(SmeltObject::with_id(storage.id, storage.iter().map(|(key, value)| (key, erase(&value))).collect()))
// @smelt:end
        })
    }
// @smelt:end
    //~ The record behind this view, when one has the values `V`.
    fn smelt_storage_at<V: 'static>(&self) -> Option<SmeltRecord<JsString, V>> { self.store.seen.get()?.seen_record(::std::any::TypeId::of::<SmeltRecord<JsString, V>>())?.downcast_ref().cloned() }
    //~ This record at the value type `V`, when it is a view of one whose values
    //~ are `W`, which has every value of `V`: a view of that one, since a value
    //~ of `V` that `S` lacks does not pass through this one.
    fn smelt_stored_at<W: Clone + 'static, V: Clone + 'static>(&self, read: impl Fn(W) -> Option<V> + 'static, write: impl Fn(V) -> Option<W> + 'static) -> Option<SmeltRecord<JsString, V>> {
        if let Some(held) = self.smelt_storage_at() { return Some(held); }
        let storage = self.smelt_storage_at::<W>()?;
// @smelt:if unknown
        let seen = ::std::rc::Rc::clone(self.store.seen.get()?);
// @smelt:end
        Some(storage.smelt_view(read, write/*@if unknown*/, Box::new(move |_| seen.seen_object())/*@end*/))
    }
    //~ Whether this record holds its entries itself and nothing beside them.
    fn smelt_is_storage(&self) -> bool { !self.store.is_live() && self.store.origin().is_none()/*@if live_views*/ && smelt_open_shape_read(::std::rc::Rc::as_ptr(&self.store).cast::<()>() as usize, |_| ()).is_none()/*@end*/ }
    fn smelt_view<V: Clone + 'static>(&self, read: impl Fn(S) -> Option<V> + 'static, write: impl Fn(V) -> Option<S> + 'static/*@if unknown*/, object: Box<dyn Fn(&Self) -> Option<SmeltObject>>/*@end*/) -> SmeltRecord<JsString, V> {
        let view = SmeltRecord { id: self.id, store: ::std::rc::Rc::new(SmeltStoreCell::new(SmeltFieldStore::default())) };
        drop(view.store.seen.set(::std::rc::Rc::new(SmeltSeenAs { storage: self.clone(), read: Box::new(read), write: Box::new(write)/*@if unknown*/, object/*@end*/ })));
        view
    }
    fn smelt_moved<V: Clone + 'static>(&self, widen: impl Fn(S) -> Option<V> + 'static, narrow: impl Fn(V) -> Option<S> + 'static/*@if unknown*/, object: Box<dyn Fn(&SmeltRecord<JsString, V>) -> Option<SmeltObject>>/*@end*/) -> SmeltRecord<JsString, V> {
        //~ The entries are the storage's alone from here on.
        let entries = ::std::mem::take(&mut *self.store.borrow_mut());
        let storage = SmeltRecord::with_id_from_entries(self.id, entries.entries().map(|entry| (entry.key.clone(), smelt_seen_present(widen(entry.value.clone())))));
        drop(self.store.seen.set(::std::rc::Rc::new(SmeltSeenAs { storage: storage.clone(), read: Box::new(narrow), write: Box::new(widen)/*@if unknown*/, object/*@end*/ })));
        storage
    }
}
// @smelt:item-end
