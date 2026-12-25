// A record read at another value type (`SmeltSeenRecord`).
//
// `Record<string, string> | Record<string, string[]>` is one object, whichever
// arm the program reads it at, and so is a `Record<string, string>` in a slot
// of `Record<string, string | string[]>`. One record is the storage, the one
// with the widest values; every other type it is read at is a view, which
// converts each value as it is read or written. A value the view's type has no
// place for throws the `TypeError` of a union in an excluded arm when it is
// read, and only then: its key is listed, asked for and deleted as any other.

// @smelt:item SmeltSeenRecord when record_views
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
    //~ The storage, a `SmeltRecord` of its own value type.
    fn seen_storage(&self) -> &dyn ::std::any::Any;
// @smelt:if live_views
    //~ The storage as its erased views read it (`SmeltLiveDict`), when its
    //~ values convert to and from the erased carrier.
    fn seen_object(&self) -> Option<::std::rc::Rc<dyn SmeltLiveObject>>;
// @smelt:end
}

/// The view of `storage`, whose values are `S`, at the value type `V`.
struct SmeltSeenAs<S, V> {
    storage: SmeltRecord<JsString, S>,
    read: Box<dyn Fn(S) -> V>,
    write: Box<dyn Fn(V) -> S>,
// @smelt:if live_views
    object: Option<fn(&SmeltRecord<JsString, S>) -> ::std::rc::Rc<dyn SmeltLiveObject>>,
// @smelt:end
}

impl<S: Clone + 'static, V: Clone> SmeltSeenRecord<JsString, V> for SmeltSeenAs<S, V> {
    fn seen_keys(&self) -> Vec<JsString> { self.storage.keys().collect() }
    fn seen_has(&self, key: JsStr<'_>) -> bool { self.storage.contains_key(key.units()) }
    fn seen_get(&self, key: JsStr<'_>) -> Option<V> { self.storage.get(key.units()).map(|value| (self.read)(value)) }
    fn seen_set(&self, key: JsStr<'_>, value: &V) { drop(self.storage.insert(key.to_js_string(), (self.write)(value.clone()))); }
    fn seen_remove(&self, key: JsStr<'_>) { drop(self.storage.remove(key.units())); }
    fn seen_refresh(&self, cell: &::std::cell::RefCell<SmeltFieldStore<JsString, V>>) {
        //~ Every value is converted before the store is borrowed: a value the
        //~ view has no place for throws.
        let entries = self.storage.iter().map(|(key, value)| (key, (self.read)(value))).collect::<Vec<_>>();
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
    fn seen_storage(&self) -> &dyn ::std::any::Any { &self.storage }
// @smelt:if live_views
    fn seen_object(&self) -> Option<::std::rc::Rc<dyn SmeltLiveObject>> { self.object.map(|object| object(&self.storage)) }
// @smelt:end
}

// @smelt:if live_views
/// `record` as its erased views read it: the storage of a view, the typed
/// object behind a live view, else itself.
#[allow(dead_code)]
fn smelt_storage_object<S: SmeltFromUnknown + IntoSmeltUnknown + Clone + 'static>(record: &SmeltRecord<JsString, S>) -> ::std::rc::Rc<dyn SmeltLiveObject> {
    if let Some(object) = record.store.seen.get().and_then(|seen| seen.seen_object()) { return object; }
    if let Some(object) = record.store.live.borrow().as_ref().map(|link| ::std::rc::Rc::clone(&link.object)) { return object; }
// @smelt:if argument_aliases
    let erase = |value: &S| value.clone().smelt_shared_erasure();
// @smelt:else
//=     let erase = |value: &S| value.clone().into_smelt_unknown();
// @smelt:end
    ::std::rc::Rc::new(SmeltLiveDict { record: record.clone(), erase: ::std::rc::Rc::new(erase) })
}
// @smelt:end

#[allow(dead_code)]
impl<S: Clone + 'static> SmeltRecord<JsString, S> {
    //~ This record at the value type `V`, of which `S` has every value: the
    //~ storage itself when that is of `V`, else a view of this record.
    fn smelt_seen_as<V: Clone + 'static>(&self, read: impl Fn(S) -> V + 'static, write: impl Fn(V) -> S + 'static) -> SmeltRecord<JsString, V> {
        self.smelt_storage_at().unwrap_or_else(|| self.smelt_view(read, write/*@if live_views*/, None/*@end*/))
    }
    //~ This record at the value type `V`, which has every value of `S` and
    //~ more. The storage must take them, so the entries move to a record of
    //~ `V` and this one, under every name it has, becomes the view of that. A
    //~ record that is a view already is viewed once more: its storage can then
    //~ be of a type that lacks one of `V`'s values, whose write throws.
    fn smelt_widened<V: Clone + 'static>(&self, widen: impl Fn(S) -> V + 'static, narrow: impl Fn(V) -> S + 'static) -> SmeltRecord<JsString, V> {
        self.smelt_storage_at().unwrap_or_else(|| if self.smelt_is_storage() { self.smelt_moved(widen, narrow/*@if live_views*/, None/*@end*/) } else { self.smelt_view(widen, narrow/*@if live_views*/, None/*@end*/) })
    }
// @smelt:if live_views
    //~ [`Self::smelt_seen_as`] of a record whose values convert to and from the
    //~ erased carrier: an erased view of the view is one of the storage.
    fn smelt_seen_as_data<V: Clone + 'static>(&self, read: impl Fn(S) -> V + 'static, write: impl Fn(V) -> S + 'static) -> SmeltRecord<JsString, V> where S: SmeltFromUnknown + IntoSmeltUnknown {
        self.smelt_storage_at().unwrap_or_else(|| self.smelt_view(read, write, Some(smelt_storage_object::<S>)))
    }
    //~ [`Self::smelt_widened`] in the same way.
    fn smelt_widened_data<V: SmeltFromUnknown + IntoSmeltUnknown + Clone + 'static>(&self, widen: impl Fn(S) -> V + 'static, narrow: impl Fn(V) -> S + 'static) -> SmeltRecord<JsString, V> where S: SmeltFromUnknown + IntoSmeltUnknown {
        self.smelt_storage_at().unwrap_or_else(|| if self.smelt_is_storage() { self.smelt_moved(widen, narrow, Some(smelt_storage_object::<V>)) } else { self.smelt_view(widen, narrow, Some(smelt_storage_object::<S>)) })
    }
// @smelt:end
    //~ The storage this record is a view of, when its values are `V`.
    fn smelt_storage_at<V: 'static>(&self) -> Option<SmeltRecord<JsString, V>> { self.store.seen.get()?.seen_storage().downcast_ref().cloned() }
    //~ Whether this record holds its entries itself and nothing beside them.
    fn smelt_is_storage(&self) -> bool { !self.store.is_live() && self.store.origin().is_none()/*@if live_views*/ && smelt_open_shape_read(::std::rc::Rc::as_ptr(&self.store).cast::<()>() as usize, |_| ()).is_none()/*@end*/ }
    fn smelt_view<V: Clone + 'static>(&self, read: impl Fn(S) -> V + 'static, write: impl Fn(V) -> S + 'static/*@if live_views*/, object: Option<fn(&Self) -> ::std::rc::Rc<dyn SmeltLiveObject>>/*@end*/) -> SmeltRecord<JsString, V> {
        let view = SmeltRecord { id: self.id, store: ::std::rc::Rc::new(SmeltStoreCell::new(SmeltFieldStore::default())) };
        drop(view.store.seen.set(::std::rc::Rc::new(SmeltSeenAs { storage: self.clone(), read: Box::new(read), write: Box::new(write)/*@if live_views*/, object/*@end*/ })));
        view
    }
    fn smelt_moved<V: Clone + 'static>(&self, widen: impl Fn(S) -> V + 'static, narrow: impl Fn(V) -> S + 'static/*@if live_views*/, object: Option<fn(&SmeltRecord<JsString, V>) -> ::std::rc::Rc<dyn SmeltLiveObject>>/*@end*/) -> SmeltRecord<JsString, V> {
        let entries = self.store.borrow().entries().map(|entry| (entry.key.clone(), entry.value.clone())).collect::<Vec<_>>();
        let storage = SmeltRecord::with_id_from_entries(self.id, entries.into_iter().map(|(key, value)| (key, widen(value))));
        drop(self.store.seen.set(::std::rc::Rc::new(SmeltSeenAs { storage: storage.clone(), read: Box::new(narrow), write: Box::new(widen)/*@if live_views*/, object/*@end*/ })));
        //~ The entries are the storage's alone now.
        let moved = ::std::mem::take(&mut *self.store.borrow_mut());
        drop(moved);
        storage
    }
}
// @smelt:item-end
