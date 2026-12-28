// `SmeltRecord`: a string-keyed record that keeps its JavaScript object identity.

// @smelt:item SmeltRecord when record
#[derive(Debug)]
pub struct SmeltRecord<K, V> {
    id: usize,
// @smelt:if reference_origins
    store: ::std::rc::Rc<SmeltStoreCell<K, V>>,
// @smelt:else
// @smelt:if py_wide
//=     store: ::std::rc::Rc<SmeltPyCell<SmeltFieldStore<K, V>>>,
// @smelt:else
//=     store: ::std::rc::Rc<::std::cell::RefCell<SmeltFieldStore<K, V>>>,
// @smelt:end
// @smelt:end
}

// @smelt:item-end

// @smelt:item impl_Clone_for_SmeltRecord_K_V when record
impl<K, V> Clone for SmeltRecord<K, V> {
    fn clone(&self) -> Self { Self { id: self.id, store: self.store.clone() } }
}

// @smelt:item-end

// @smelt:item impl_serde_Serialize_for_SmeltRecord_K_V when dep_serde_json & record
impl<K, V> serde::Serialize for SmeltRecord<K, V> where K: Eq + ::std::hash::Hash + Clone/*@if define_properties*/ + SmeltPropertyKey/*@end*/ + serde::Serialize, V: serde::Serialize {
    //~ Serialize record entries in JavaScript insertion order.
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
// @smelt:if mixed_entries
        if let Some(object) = self.smelt_viewed() { return serde::Serialize::serialize(&object, serializer); }
// @smelt:end
// @smelt:if strays
        if let Some(entries) = self.store.live_carried() {
            let mut map = serde::Serializer::serialize_map(serializer, Some(entries.len()))?;
            for (key, seen) in entries { match seen { Ok(value) => serde::ser::SerializeMap::serialize_entry(&mut map, &key, &value)?, Err(value) => serde::ser::SerializeMap::serialize_entry(&mut map, &key, &value)? } }
            return serde::ser::SerializeMap::end(map);
        }
// @smelt:end
        /*@if linked_stores*/self.store.sync(); /*@end*/let store = self.store.borrow();
        let mut map = serde::Serializer::serialize_map(serializer, Some(store.len()))?;
        for entry in store.entries()/*@if define_properties*/.filter(|entry| smelt_lists(self.id, &entry.key))/*@end*/ { serde::ser::SerializeMap::serialize_entry(&mut map, &entry.key, &entry.value)?; }
        serde::ser::SerializeMap::end(map)
    }
}

//~ The inverse: a JSON object read into a record field of a struct
//~ that derives `Deserialize` (`idp?: Record<string, string>` on an
//~ interface parsed with `JSON.parse`). Entries go through `insert`,
//~ so the record's key order is JavaScript's own-key order — the
//~ order `JSON.parse` would give the object.
impl<'de, K, V> serde::Deserialize<'de> for SmeltRecord<K, V> where K: Eq + ::std::hash::Hash + Clone + SmeltPropertyKey + serde::Deserialize<'de>, V: serde::Deserialize<'de> {
    //~ Deserialize a JSON object into a record, entry by entry.
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct SmeltRecordVisitor<K, V>(::std::marker::PhantomData<(K, V)>);
        impl<'de, K, V> serde::de::Visitor<'de> for SmeltRecordVisitor<K, V> where K: Eq + ::std::hash::Hash + Clone + SmeltPropertyKey + serde::Deserialize<'de>, V: serde::Deserialize<'de> {
            type Value = SmeltRecord<K, V>;
            fn expecting(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { formatter.write_str("an object") }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let record = SmeltRecord::new();
                while let Some((key, value)) = map.next_entry::<K, V>()? { record.insert(key, value); }
                Ok(record)
            }
        }
        deserializer.deserialize_map(SmeltRecordVisitor(::std::marker::PhantomData))
    }
}

// @smelt:item-end

// @smelt:item SmeltOwnedOptionCloned when record
trait SmeltOwnedOptionCloned<T> {
    //~ Return owned optional values unchanged when generated shared lookup code calls `.cloned()`.
    fn cloned(self) -> Option<T>;
}

impl<T> SmeltOwnedOptionCloned<T> for Option<T> {
    fn cloned(self) -> Option<T> { self }
}

//~ JavaScript own-property key order (`OrdinaryOwnPropertyKeys`) is NOT
//~ plain insertion order: keys that spell a canonical array index come
//~ first in ascending numeric order, and only then do the remaining
//~ string keys follow in insertion order. `SmeltRecord`/`SmeltObject`
//~ therefore keep `entries` in that canonical order at INSERT time
//~ (`SmeltFieldStore::insert`), so `keys()`/`iter()`/`serialize` can read the
//~ order as a fact instead of re-deriving (or, as they once did, re-sorting)
//~ it. In a Python program (`js_key_order` off) every key appends: a Python
//~ dict keeps plain insertion order.
/// Return the canonical array index a JavaScript property key spells.
//~
//~ Only the canonical decimal spelling of a `u32` below `u32::MAX` is an
//~ array index, so `"01"`, `"+1"`, `"1.0"` and `"-1"` stay string keys.
fn smelt_canonical_array_index(key: &str) -> Option<u32> {
    if key.is_empty() || key.len() > 10 { return None; }
    if key.len() > 1 && key.starts_with('0') { return None; }
    if !key.bytes().all(|byte| byte.is_ascii_digit()) { return None; }
    key.parse::<u32>().ok().filter(|index| *index != u32::MAX)
}

/// A key of an erased JavaScript object or record.
//~
//~ Generated code only ever instantiates records with `String` keys; the
//~ trait exists so the shared ordering logic can ask a generic `K` whether
//~ it spells an array index without the containers hard-coding `String`,
//~ and so a lookup can hash a borrowed `str` key the same way the stored
//~ `String` was hashed. Both impls must agree on `smelt_key_hash` and on
//~ `smelt_key_fingerprint`, which is why both delegate to the shared
//~ `smelt_field_hash_bytes`/`smelt_field_fingerprint` functions.
pub trait SmeltPropertyKey {
    fn smelt_array_index(&self) -> Option<u32>;
    fn smelt_key_hash(&self) -> u64;
    //~ The stored-entry tie-break for this key; see `smelt_field_fingerprint`.
    fn smelt_key_fingerprint(&self) -> u32;
    //~ The property store can keep a complete short name in the space of
    //~ a fingerprint and its padding. Marker masks still use their own print.
    fn smelt_entry_tag(&self) -> u64 { u64::from(self.smelt_key_fingerprint()) }
    //~ The print whose bit marks an internal key in a store's
    //~ `internal_prints`: an ASCII text's is `smelt_field_fingerprint` of its
    //~ bytes, whichever form spells it, so a marker spelled as `&str` finds the
    //~ bit a `JsString` key set.
    fn smelt_marker_print(&self) -> u32 { self.smelt_key_fingerprint() }
    //~ Whether this key is in the runtime's internal `__smelt` namespace.
    fn smelt_is_internal_key(&self) -> bool;
// @smelt:if py_wide
    //~ This key as a dynamic value, when it can be made of a borrowed one.
    #[inline]
    fn smelt_py_key(&self) -> Option<SmeltPyValue> { None }
// @smelt:end
// @smelt:if named_keys
    //~ The JavaScript property name this key spells, for a store that is a
    //~ live view of a typed record (`live_view.rs`). Only a JavaScript string
    //~ key names a record's property; no other key type is ever a view's.
    #[inline]
    fn smelt_live_key(&self) -> Option<JsStr<'_>> { None }
// @smelt:end
}

impl SmeltPropertyKey for str {/*@if py_wide*/ #[inline] fn smelt_py_key(&self) -> Option<SmeltPyValue> { Some(SmeltPyValue::Str(self.to_owned())) }/*@end*/ fn smelt_array_index(&self) -> Option<u32> { smelt_canonical_array_index(self) } #[inline] fn smelt_key_hash(&self) -> u64 { smelt_field_hash_bytes(self.as_bytes()) } #[inline] fn smelt_key_fingerprint(&self) -> u32 { smelt_field_fingerprint(self.as_bytes()) } #[inline] fn smelt_is_internal_key(&self) -> bool { self.starts_with("__smelt") } }
impl SmeltPropertyKey for String {/*@if py_wide*/ #[inline] fn smelt_py_key(&self) -> Option<SmeltPyValue> { Some(SmeltPyValue::Str(self.clone())) }/*@end*/ fn smelt_array_index(&self) -> Option<u32> { smelt_canonical_array_index(self) } #[inline] fn smelt_key_hash(&self) -> u64 { smelt_field_hash_bytes(self.as_bytes()) } #[inline] fn smelt_key_fingerprint(&self) -> u32 { smelt_field_fingerprint(self.as_bytes()) } #[inline] fn smelt_is_internal_key(&self) -> bool { self.starts_with("__smelt") } }
// @smelt:if js_string
//~ A JavaScript string key hashes its code units. `[u16]` is the form a
//~ `JsString` key borrows as (`Borrow<[u16]>`), so a lookup by a `JsStr`
//~ view passes `view.units()` and finds the stored key.
impl SmeltPropertyKey for [u16] { fn smelt_array_index(&self) -> Option<u32> { if self.len() > 10 || !self.iter().all(|unit| (u16::from(b'0')..=u16::from(b'9')).contains(unit)) { return None; } smelt_canonical_array_index(&JsStr::from_units(self).to_string_lossy()) } #[inline] fn smelt_key_hash(&self) -> u64 { smelt_field_hash_units(self) } #[inline] fn smelt_key_fingerprint(&self) -> u32 { smelt_field_fingerprint_units(self) } #[inline] fn smelt_is_internal_key(&self) -> bool { JsStr::from_units(self).eq_str_prefix("__smelt") } /*@if named_keys*/#[inline] fn smelt_live_key(&self) -> Option<JsStr<'_>> { Some(JsStr::from_units(self)) } /*@end*/ #[inline] fn smelt_marker_print(&self) -> u32 { smelt_field_marker_print_units(self) } #[inline] fn smelt_entry_tag(&self) -> u64 { smelt_entry_tag(self) } }
impl SmeltPropertyKey for JsString { fn smelt_array_index(&self) -> Option<u32> { self.units().smelt_array_index() } #[inline] fn smelt_key_hash(&self) -> u64 { self.units().smelt_key_hash() } #[inline] fn smelt_key_fingerprint(&self) -> u32 { self.units().smelt_key_fingerprint() } #[inline] fn smelt_is_internal_key(&self) -> bool { self.units().smelt_is_internal_key() } /*@if named_keys*/#[inline] fn smelt_live_key(&self) -> Option<JsStr<'_>> { Some(self.as_js_str()) } /*@end*/ #[inline] fn smelt_marker_print(&self) -> u32 { self.units().smelt_marker_print() } #[inline] fn smelt_entry_tag(&self) -> u64 { smelt_entry_tag(self.units()) } }
// @smelt:end
// @smelt:if js_key_order
// @smelt:else
//~ A Python dict keyed by `int` or `bool` is a record too. Neither spells a
//~ JavaScript array index, and both hash their bytes the way a string key does.
//= impl SmeltPropertyKey for i64 {/*@if py_wide*/ #[inline] fn smelt_py_key(&self) -> Option<SmeltPyValue> { Some(self.into_py_value()) }/*@end*/ fn smelt_array_index(&self) -> Option<u32> { None } #[inline] fn smelt_key_hash(&self) -> u64 { smelt_field_hash_bytes(&self.to_le_bytes()) } #[inline] fn smelt_key_fingerprint(&self) -> u32 { smelt_field_fingerprint(&self.to_le_bytes()) } #[inline] fn smelt_is_internal_key(&self) -> bool { false } }
//= impl SmeltPropertyKey for bool {/*@if py_wide*/ #[inline] fn smelt_py_key(&self) -> Option<SmeltPyValue> { Some(SmeltPyValue::Bool(*self)) }/*@end*/ fn smelt_array_index(&self) -> Option<u32> { None } #[inline] fn smelt_key_hash(&self) -> u64 { smelt_field_hash_bytes(&[u8::from(*self)]) } #[inline] fn smelt_key_fingerprint(&self) -> u32 { smelt_field_fingerprint(&[u8::from(*self)]) } #[inline] fn smelt_is_internal_key(&self) -> bool { false } }
//~ A Python dict keyed by a tuple of record keys (`dict[tuple[str, int], V]`)
//~ is a record too: tuples compare and hash by value in Python, so the key
//~ hashes the hashes of its members in order, and its fingerprint folds theirs.
//= macro_rules! smelt_tuple_property_key { ($($member:ident $index:tt),+) => { impl<$($member: SmeltPropertyKey),+> SmeltPropertyKey for ($($member,)+) { fn smelt_array_index(&self) -> Option<u32> { None } #[inline] fn smelt_key_hash(&self) -> u64 { let mut smelt_bytes = Vec::new(); $(smelt_bytes.extend_from_slice(&self.$index.smelt_key_hash().to_le_bytes());)+ smelt_field_hash_bytes(&smelt_bytes) } #[inline] fn smelt_key_fingerprint(&self) -> u32 { let mut smelt_print = 0u32; $(smelt_print = smelt_print.rotate_left(7) ^ self.$index.smelt_key_fingerprint();)+ smelt_print } #[inline] fn smelt_is_internal_key(&self) -> bool { false } } }; }
//= smelt_tuple_property_key!(A 0);
//= smelt_tuple_property_key!(A 0, B 1);
//= smelt_tuple_property_key!(A 0, B 1, C 2);
//= smelt_tuple_property_key!(A 0, B 1, C 2, D 3);
//= smelt_tuple_property_key!(A 0, B 1, C 2, D 3, E 4);
//= smelt_tuple_property_key!(A 0, B 1, C 2, D 3, E 4, F 5);
// @smelt:end

impl<K: Eq + ::std::hash::Hash + Clone + SmeltPropertyKey, V> SmeltRecord<K, V> {
    //~ The positions of the record's source keys (internal `__smelt` keys
    //~ skipped), read live (see `SmeltJsMap::smelt_next_position`).
    #[allow(dead_code)]
    #[inline]
    fn smelt_next_position(&self, from: usize) -> usize { /*@if py_wide*/if let Some(wide) = self.wide_dict() { return wide.entries.smelt_next_position(from); } /*@end*/let store = self.store.borrow(); let mut position = store.entries.next_position(from); while store.entries.at(position).is_some_and(|entry| entry.key.smelt_is_internal_key()/*@if define_properties*/ || !smelt_lists(self.id, &entry.key)/*@end*/) { position = store.entries.next_position(position + 1); } position }
    #[allow(dead_code)]
    #[inline]
    fn smelt_entry_at(&self, position: usize) -> Option<(K, V)> where V: Clone { /*@if py_wide*/if let Some(wide) = self.wide_dict() { return wide.entries.smelt_entry_at(position).map(|entry| wide.entry(&entry)); } /*@end*/self.store.borrow().entries.at(position).map(|entry| (entry.key.clone(), entry.value.clone())) }
    #[allow(dead_code)]
    #[inline]
    fn smelt_key_at(&self, position: usize) -> Option<K> { /*@if py_wide*/if let Some(wide) = self.wide_dict() { return wide.entries.smelt_key_at(position).map(|key| wide.key.read(&key)); } /*@end*/self.store.borrow().entries.at(position).map(|entry| entry.key.clone()) }
    #[allow(dead_code)]
    #[inline]
    fn smelt_value_at(&self, position: usize) -> Option<V> where V: Clone { /*@if py_wide*/if let Some(wide) = self.wide_dict() { return wide.entries.smelt_value_at(position).map(|value| wide.value.read(&value)); } /*@end*/self.store.borrow().entries.at(position).map(|entry| entry.value.clone()) }
    // @smelt:if slot_walk
    //~ The same by slot, for a loop that does not write it (`SmeltSlots::next_slot`).
    #[allow(dead_code)]
    #[inline]
    fn smelt_next_slot(&self, from: usize) -> usize { /*@if py_wide*/if let Some(wide) = self.wide_dict() { return wide.entries.smelt_next_slot(from); } /*@end*/let store = self.store.borrow(); let mut slot = store.entries.next_slot(from); while store.entries.get(slot).is_some_and(|entry| entry.key.smelt_is_internal_key()/*@if define_properties*/ || !smelt_lists(self.id, &entry.key)/*@end*/) { slot = store.entries.next_slot(slot + 1); } slot }
    #[allow(dead_code)]
    #[inline]
    fn smelt_entry_in(&self, slot: usize) -> Option<(K, V)> where V: Clone { /*@if py_wide*/if let Some(wide) = self.wide_dict() { return wide.entries.smelt_entry_in(slot).map(|entry| wide.entry(&entry)); } /*@end*/self.store.borrow().entries.get(slot).map(|entry| (entry.key.clone(), entry.value.clone())) }
    #[allow(dead_code)]
    #[inline]
    fn smelt_key_in(&self, slot: usize) -> Option<K> { /*@if py_wide*/if let Some(wide) = self.wide_dict() { return wide.entries.smelt_key_in(slot).map(|key| wide.key.read(&key)); } /*@end*/self.store.borrow().entries.get(slot).map(|entry| entry.key.clone()) }
    #[allow(dead_code)]
    #[inline]
    fn smelt_value_in(&self, slot: usize) -> Option<V> where V: Clone { /*@if py_wide*/if let Some(wide) = self.wide_dict() { return wide.entries.smelt_value_in(slot).map(|value| wide.value.read(&value)); } /*@end*/self.store.borrow().entries.get(slot).map(|entry| entry.value.clone()) }
    // @smelt:end
// @smelt:if reference_origins
    fn new() -> Self { Self { id: smelt_next_object_id(), store: ::std::rc::Rc::new(SmeltStoreCell::new(SmeltFieldStore::default())) } }
// @smelt:else
// @smelt:if py_wide
//=     fn new() -> Self { Self { id: smelt_next_object_id(), store: ::std::rc::Rc::new(SmeltPyCell::new(SmeltFieldStore::default())) } }
// @smelt:else
//=     fn new() -> Self { Self { id: smelt_next_object_id(), store: ::std::rc::Rc::new(::std::cell::RefCell::new(SmeltFieldStore::default())) } }
// @smelt:end
// @smelt:end
// @smelt:if reference_origins
    fn with_id_from_entries<I: IntoIterator<Item = (K, V)>>(id: usize, iter: I) -> Self { let record = Self { id, store: ::std::rc::Rc::new(SmeltStoreCell::new(SmeltFieldStore::default())) }; record.extend(iter); /*@if unknown*/smelt_object_prototype_adopt(id, || record.store.borrow_mut().smelt_liveness()); /*@end*/record }
// @smelt:else
// @smelt:if py_wide
//=     fn with_id_from_entries<I: IntoIterator<Item = (K, V)>>(id: usize, iter: I) -> Self { let record = Self { id, store: ::std::rc::Rc::new(SmeltPyCell::new(SmeltFieldStore::default())) }; record.extend(iter); /*@if unknown*/smelt_object_prototype_adopt(id, || record.store.borrow_mut().smelt_liveness()); /*@end*/record }
// @smelt:else
//=     fn with_id_from_entries<I: IntoIterator<Item = (K, V)>>(id: usize, iter: I) -> Self { let record = Self { id, store: ::std::rc::Rc::new(::std::cell::RefCell::new(SmeltFieldStore::default())) }; record.extend(iter); /*@if unknown*/smelt_object_prototype_adopt(id, || record.store.borrow_mut().smelt_liveness()); /*@end*/record }
// @smelt:end
// @smelt:end
    fn len(&self) -> usize { /*@if py_wide*/if let Some(wide) = self.wide_dict() { return wide.entries.len(); } /*@end*//*@if define_properties*/if smelt_hides(self.id) { return self.keys().len(); } /*@end*//*@if linked_stores*/if let Some(keys) = self.store.live_keys() { return keys.len(); } /*@end*/self.store.borrow().len() }
    fn contains_key<Q>(&self, key: &Q) -> bool where K: ::std::borrow::Borrow<Q>, Q: Eq + ::std::hash::Hash + SmeltPropertyKey + ?Sized { /*@if py_wide*/if let Some(wide) = self.wide_dict() { return wide.held(key).is_some(); } /*@end*//*@if linked_stores*/if let Some(found) = self.store.live_has(key) { return found; } /*@end*/self.store.borrow().contains_key(key) }
    //~ A value a live view's record took and the view does not keep
    //~ (`live_set`: anything but an erased array, object or function) is the
    //~ record's alone: the view's cached entry is not written, since every
    //~ read of it asks the record (`live_get`) or refreshes first (`sync`),
    //~ and a view that only writes such values allocates no store of its
    //~ own. There is no previous value to answer with (the cache never was
    //~ one). A reference value is still stored: it replaces the handle the
    //~ view hands out for that key.
    fn insert(&self, key: K, value: V) -> Option<V> { /*@if py_wide*/if let Some(wide) = self.wide_dict() { return { wide.insert(key, value); None }; } /*@end*//*@if linked_stores*/if self.store.live_set(&key, &value) == Some(false) { return None; } /*@end*/self.store.borrow_mut().insert(key, value) }
    fn remove<Q>(&self, key: &Q) -> Option<V> where K: ::std::borrow::Borrow<Q>, Q: Eq + ::std::hash::Hash + SmeltPropertyKey + ?Sized { /*@if py_wide*/if let Some(wide) = self.wide_dict() { return wide.remove(key); } /*@end*//*@if define_properties*/if let Some(key) = key.smelt_live_key() { smelt_forget_attributes(self.id, key); } /*@end*//*@if viewed_objects*/if self.store.runs_getters() { self.store.live_remove(key); return self.store.borrow_mut().remove(key); } /*@end*//*@if record_views*/if self.store.seen.get().is_some() && self.store.live_remove(key) { return self.store.borrow_mut().remove(key); } /*@end*//*@if linked_stores*/self.store.sync(); /*@end*//*@if linked_stores*/self.store.live_remove(key); /*@end*/self.store.borrow_mut().remove(key) }
    fn get<Q>(&self, key: &Q) -> Option<V> where K: ::std::borrow::Borrow<Q>, Q: Eq + ::std::hash::Hash + SmeltPropertyKey + ?Sized, V: Clone { /*@if py_wide*/if let Some(wide) = self.wide_dict() { return wide.get(key); } /*@end*//*@if linked_stores*/self.store.live_get(key).or_store(|| /*@end*/self.store.borrow().get(key).cloned()/*@if linked_stores*/)/*@end*/ }
    fn iter(&self) -> ::std::vec::IntoIter<(K, V)> where V: Clone { /*@if strays*/self.store.check_kept(); /*@end*//*@if linked_stores*/self.store.sync(); /*@end*/self.store.borrow().entries.collect_with(|entry| (entry.key.clone(), entry.value.clone())).into_iter()/*@if define_properties*/.filter(|(key, _)| smelt_lists(self.id, key)).collect::<Vec<_>>().into_iter()/*@end*/ }
    fn keys(&self) -> ::std::vec::IntoIter<K> { /*@if py_wide*/if let Some(wide) = self.wide_dict() { return wide.entries.keys().map(|key| wide.key.read(&key)).collect::<Vec<_>>().into_iter(); } /*@end*//*@if define_properties*/if smelt_hides(self.id) { return self.all_keys().into_iter().filter(|key| smelt_lists(self.id, key)).collect::<Vec<_>>().into_iter(); } /*@end*//*@if linked_stores*/if let Some(keys) = self.store.live_keys() { return keys.into_iter(); } /*@end*/self.store.borrow().entries.collect_with(|entry| entry.key.clone()).into_iter() }
// @smelt:if define_properties
    //~ The keys of every property, those that no enumeration lists too.
    fn all_keys(&self) -> Vec<K> { /*@if linked_stores*/if let Some(keys) = self.store.live_keys() { return keys; } /*@end*/self.store.borrow().entries.collect_with(|entry| entry.key.clone()) }
// @smelt:end
    fn values(&self) -> ::std::vec::IntoIter<V> where V: Clone { /*@if define_properties*/if smelt_hides(self.id) { return self.iter().map(|(_, value)| value).collect::<Vec<_>>().into_iter(); } /*@end*//*@if strays*/self.store.check_kept(); /*@end*//*@if linked_stores*/self.store.sync(); /*@end*/self.store.borrow().entries.collect_with(|entry| entry.value.clone()).into_iter() }
    fn extend<I: IntoIterator<Item = (K, V)>>(&self, iter: I) { for (key, value) in iter { self.insert(key, value); } }
    fn clear(&self) { /*@if py_wide*/if let Some(wide) = self.wide_dict() { let mut held = wide.entries; return held.clear(); } /*@end*//*@if linked_stores*/if self.store.is_live() { for key in self.keys() { self.remove(&key); } return; } /*@end*//*@if removals*/let removals = self.store.borrow().removals.saturating_add(1); /*@end*/*self.store.borrow_mut() = SmeltFieldStore::default();/*@if removals*/ self.store.borrow_mut().removals = removals;/*@end*/ }
// @smelt:if removals
    //~ How many keys this record has lost, for `kept_every_key`; `usize::MAX`
    //~ when it does not know: past the count's range, or a live view, whose
    //~ keys are another object's.
    fn removal_count(&self) -> usize { /*@if linked_stores*/if self.store.is_live() { return usize::MAX; } /*@end*/match self.store.borrow().removals { u16::MAX => usize::MAX, count => count.into() } }
    //~ Whether no key went since `removal_count` answered `since`. A key
    //~ removed and added again counts as gone: the caller looks it up.
    #[inline]
    fn kept_every_key(&self, since: usize) -> bool { since != usize::MAX && self.removal_count() == since }
// @smelt:end
// @smelt:if js_key_order
// @smelt:else
    //~ Remove and return the last entry (Python `dict.popitem()`); only a
    //~ Python program can ask for it.
//=     fn pop_last(&self) -> Option<(K, V)> { let key = self.store.borrow().entries.last_value()?.key.clone(); let value = self.remove(&key)?; Some((key, value)) }
// @smelt:end
    //~ The default is a CLOSURE, not a value. A JavaScript accumulator loop
    //~ (`groupBy`, `countBy`, `uniqBy`) calls this once per element and the key
    //~ is already present for all but the first, so a by-value default built an
    //~ empty `SmeltList` — two heap allocations — for every element and threw it
    //~ away. Building it only on the absent path costs nothing.
    //~
    //~ The `SmeltRecord` twin of `SmeltJsMap::entry_or_insert`: borrow the
    //~ stored value for in-place mutation instead of copying it out and back.
    //~ `insert` already maintains the JavaScript own-key order, so routing the
    //~ absent-key case through it keeps `keys()`/`iter()` ordering identical to
    //~ the copy-back form this replaces. Takes `&self` because a record is a
    //~ reference value with interior mutability, exactly like `insert`.
// @smelt:if linked_stores
    //~ The guard also hands the value back to the record a live view stands
    //~ for once the caller is done with it (`SmeltEntryMut`).
    fn entry_or_insert(&self, key: K, default: impl FnOnce() -> V) -> SmeltEntryMut<'_, K, V> {
// @smelt:if py_wide
        if let Some(wide) = self.wide_dict() { return SmeltEntryMut { slot: Some(wide.update(&key, default)), store: &self.store, key }; }
// @smelt:end
// @smelt:if strays
        self.store.check_kept_key(&key);
// @smelt:end
        self.store.sync_entry(&key);
        let missing = !self.store.borrow().contains_key(&key);
        //~ A view stores the value in what it is a view of.
        if missing { self.insert(key.clone(), default()); if self.store.is_live() { self.store.sync_entry(&key); } }
        let slot = ::std::cell::RefMut::map(self.store.borrow_mut(), { let key = key.clone(); move |store| store.get_mut(&key).expect("record entry just inserted") });
        SmeltEntryMut { slot: Some(/*@if py_wide*/SmeltPyEntry::Own(/*@end*/slot/*@if py_wide*/)/*@end*/), store: &self.store, key }
    }
// @smelt:else
// @smelt:if py_wide
//=     fn entry_or_insert(&self, key: K, default: impl FnOnce() -> V) -> SmeltPyEntry<'_, V> {
//=         if let Some(wide) = self.wide_dict() { return wide.update(&key, default); }
//=         SmeltPyEntry::Own(self.own_entry(key, default))
//=     }
//=     fn own_entry(&self, key: K, default: impl FnOnce() -> V) -> ::std::cell::RefMut<'_, V> {
// @smelt:else
//=     fn entry_or_insert(&self, key: K, default: impl FnOnce() -> V) -> ::std::cell::RefMut<'_, V> {
// @smelt:end
//=         let missing = !self.store.borrow().contains_key(&key);
//=         if missing { self.insert(key.clone(), default()); }
//=         ::std::cell::RefMut::map(self.store.borrow_mut(), move |store| store.get_mut(&key).expect("record entry just inserted"))
//=     }
// @smelt:end
}
// @smelt:if linked_stores

/// The entry `SmeltRecord::entry_or_insert` lends out for in-place update.
//~
//~ It is the store's own slot, as the plain `RefMut` it stands in for. When
//~ the store is a live view of a typed record, dropping the guard writes the
//~ slot's value into that record, so `view[key] = f(view[key])` fused into one
//~ probe still reaches the object the view stands for.
pub struct SmeltEntryMut<'a, K: Eq + ::std::hash::Hash + SmeltPropertyKey, V> {
// @smelt:if py_wide
    slot: Option<SmeltPyEntry<'a, V>>,
// @smelt:else
//=     slot: Option<::std::cell::RefMut<'a, V>>,
// @smelt:end
    store: &'a SmeltStoreCell<K, V>,
    key: K,
}
impl<K: Eq + ::std::hash::Hash + SmeltPropertyKey, V> ::std::ops::Deref for SmeltEntryMut<'_, K, V> {
    type Target = V;
    fn deref(&self) -> &V { self.slot.as_ref().expect("entry guard holds its slot until dropped") }
}
impl<K: Eq + ::std::hash::Hash + SmeltPropertyKey, V> ::std::ops::DerefMut for SmeltEntryMut<'_, K, V> {
    fn deref_mut(&mut self) -> &mut V { self.slot.as_mut().expect("entry guard holds its slot until dropped") }
}
impl<K: Eq + ::std::hash::Hash + SmeltPropertyKey, V> Drop for SmeltEntryMut<'_, K, V> {
    fn drop(&mut self) {
        if !self.store.is_live() { return; }
        if let Some(slot) = self.slot.take() { let _kept: Option<bool> = self.store.live_set(&self.key, &slot); }
    }
}
// @smelt:end

impl<K: Eq + ::std::hash::Hash + Clone + SmeltPropertyKey, V> Default for SmeltRecord<K, V> {
    fn default() -> Self { Self::new() }
}

impl<K: Eq + ::std::hash::Hash + Clone + SmeltPropertyKey, V, const N: usize> From<[(K, V); N]> for SmeltRecord<K, V> {
    fn from(values: [(K, V); N]) -> Self { values.into_iter().collect() }
}

impl<K: Eq + ::std::hash::Hash + Clone + SmeltPropertyKey, V> ::std::iter::FromIterator<(K, V)> for SmeltRecord<K, V> {
    fn from_iter<T: IntoIterator<Item = (K, V)>>(iter: T) -> Self { let record = Self::new(); record.extend(iter); record }
}

impl<K: Eq + ::std::hash::Hash + Clone + SmeltPropertyKey, V: Clone> IntoIterator for SmeltRecord<K, V> {
    type Item = (K, V);
    type IntoIter = ::std::vec::IntoIter<(K, V)>;
    fn into_iter(self) -> Self::IntoIter { self.iter() }
}

impl<K: Eq + ::std::hash::Hash + SmeltPropertyKey, V: PartialEq> PartialEq for SmeltRecord<K, V> {
    //~ Compared entry-by-entry and order-INSENSITIVELY, matching the `HashMap`
    //~ equality this replaces: JavaScript own-key order is observable through
    //~ enumeration, not through deep equality.
    fn eq(&self, other: &Self) -> bool { /*@if py_wide*/if let Some(crossing) = smelt_py_dict_crossing(self.wide_dict(), other.wide_dict()) { return self.wide_entries(crossing) == other.wide_entries(crossing); } /*@end*//*@if strays*/if let Some(equal) = self.smelt_kept_eq(other) { return equal; } /*@end*//*@if linked_stores*/self.store.sync(); other.store.sync(); /*@end*/let left = self.store.borrow(); let right = other.store.borrow(); left.len() == right.len() && left.entries().all(|entry| right.get(&entry.key).is_some_and(|found| *found == entry.value)) }
}

impl<K: Eq + ::std::hash::Hash + SmeltPropertyKey, V: Eq> Eq for SmeltRecord<K, V> {}

impl<K, V> PartialEq<::std::collections::HashMap<K, V>> for SmeltRecord<K, V> where K: Eq + ::std::hash::Hash, V: PartialEq {
    //~ Compared entry-by-entry rather than with `HashMap::eq`: the record's own
    //~ store is keyed by `SmeltFieldHasher` while the operand here is a stock
    //~ `HashMap` (`RandomState`), and `eq` requires both sides to share a hasher
    //~ type. Equality does not depend on the hasher, so this compares the
    //~ contents directly.
    fn eq(&self, other: &::std::collections::HashMap<K, V>) -> bool { let store = self.store.borrow(); store.len() == other.len() && store.entries().all(|entry| other.get(&entry.key).is_some_and(|found| *found == entry.value)) }
}

// @smelt:item-end
