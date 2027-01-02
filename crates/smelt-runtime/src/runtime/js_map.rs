// `SmeltJsMap`: JavaScript `Map` with SameValueZero keys and insertion order.

// JS `Map` container. Carries a stable object `id` so that the identity a
// `Map` value has in JavaScript survives the erasure round-trip: when the
// map crosses a dynamic boundary (`IntoSmeltUnknown`) it becomes a
// marker-bearing `SmeltUnknown::Object` stamped with `__smelt_map` and its
// `id`, and un-erasing (`SmeltFromUnknown`) restores that same `id`. The
// marker is what lets `smelt_object_to_string_tag` report `[object Map]`
// and the `isMap`/`isEqualWith` runtime probes recognize the value once it
// is erased — a plain `SmeltUnknown::Object` (a JS object literal) cannot
// carry that identity, which is why the marker boundary exists.
// A JavaScript `Map` is a REFERENCE value: every binding that names one
// Map object shares a single backing store, so `otherName.set(k, v)` is
// observable through every alias, and passing a Map into a function hands
// over the same object (not a copy). The backing `entries` therefore live
// behind a shared `Rc<RefCell<..>>`: `#[derive(Clone)]` produces an ALIAS
// (bumps the refcount, copies the stable `id`) rather than a deep copy, so
// a `.clone()` inserted by codegen when a Map flows through an expression
// or a recursive call still mutates the one shared store. Value-copy
// semantics here silently drops writes — e.g. `isEqualWith`'s cycle guard
// (`stack.set(a, b)` before recursing) never persists, so circular inputs
// recurse forever and abort. A genuinely independent Map is only produced
// by an explicit JS construction (`new Map(other)`), which lowers through
// `From`/`from_iter`/`new` and allocates a fresh store. Keys compare by
// SameValueZero via `SmeltKey::same_key` (objects/arrays/functions
// by reference identity, primitives by value, `NaN` matches `NaN`).
// `Clone` is the alias-producing derive described above (it bumps the `Rc`
// refcount and copies the stable `id`); `Debug` is hand-written below so the
// store and its index stay invisible and the rendering keeps reading
// `SmeltJsMap { id: 1, entries: [..] }`.
// @smelt:item SmeltJsMap when js_keyed
#[derive(Clone)]
pub struct SmeltJsMap<K, V> {
    id: usize,
    //~ Whether this is a `WeakMap`: the same keyed store (keys by identity,
    //~ which is what SameValueZero gives an object key), but an instance of
    //~ `WeakMap`, never of `Map`, and erased under `__smelt_weakmap`. Entries
    //~ are held strongly: a dropped key's entry is unreachable through the
    //~ map's API (a `WeakMap` cannot be iterated or sized), so only memory,
    //~ never a value a program reads, differs from a collecting `WeakMap`.
    weak: bool,
// @smelt:if py_wide
    store: ::std::rc::Rc<SmeltPyCell<SmeltJsMapStore<K, V>>>,
// @smelt:else
//=     store: ::std::rc::Rc<::std::cell::RefCell<SmeltJsMapStore<K, V>>>,
// @smelt:end
}

//~ The entries of a `SmeltJsMap` plus the hash index over their keys.
//~
//~ A lookup does NOT scan `entries`: every key is also recorded in a
//~ `SmeltJsSlotIndex` under `SmeltKey::key_hash`, whose contract is that
//~ two `same_key`-equal keys always hash the same, so the index only narrows
//~ which slots a comparison has to look at and the surviving candidates are
//~ still confirmed with `same_key`. A hash collision therefore costs a
//~ comparison and never changes an answer. Without it `contains_key`, `get`,
//~ `insert` and `remove` were all linear, so building an n-entry Map — what
//~ `groupBy`/`countBy`/`uniqBy`/memoization caches do on every call — cost
//~ O(n^2) key comparisons.
//~
//~ The index lives INSIDE the `RefCell` alongside the entries because a JS Map
//~ is a reference value: a write through any alias must be seen by every other
//~ alias, and an index kept outside the shared store would go stale the moment
//~ another handle inserted. `entries` keeps insertion order and the position a
//~ running loop is at (`SmeltSlots`).
// @smelt:if live_containers
//~ A tag of its own: to tell three kinds apart by the values an index cannot have
//~ costs a lookup by number about 7 %.
#[repr(u8)]
// @smelt:end
#[derive(Clone, Debug)]
enum SmeltMapIndex {
    General(SmeltJsSlotIndex),
    //~ Consecutive integer keys already have a slot index: key - first.
    Consecutive(i32),
    //~ No table: none of the entries has one yet, or they are few and searched from
    //~ the front (`SmeltKey::SCANNED`, `SMELT_SLOT_SCAN_LIMIT`).
    Scanned,
    // @smelt:if live_containers
    //~ The entries are where `SmeltJsMapStore::seen` says, and none is here. A lookup
    //~ branches on the index anyway: to ask for this before that, in the same borrow,
    //~ costs it nothing.
    Elsewhere,
    // @smelt:end
}

#[derive(Clone, Debug)]
struct SmeltJsMapStore<K, V> {
    entries: SmeltSlots<(K, V)>,
    index: SmeltMapIndex,
    // @smelt:if live_containers
    //~ The map this one answers from in place of its own entries, which are then
    //~ none (`seen_container.rs`).
    //~ An access looks there only when it found nothing here, so a map of its own
    //~ types pays for no check.
    seen: Option<Box<SmeltSeenDict<K, V>>>,
    // @smelt:end
}

impl<K, V> SmeltJsMapStore<K, V> {
    const fn new() -> Self { Self { entries: SmeltSlots::new(), index: SmeltMapIndex::Scanned/*@if live_containers*/, seen: None/*@end*/ } }
}

impl<K: SmeltKey, V> SmeltJsMapStore<K, V> {
    //~ The hash of `key`, or the `TypeError` of one that has none. Asked before the
    //~ store is borrowed: a Python class may look at the map in its `__hash__`. A key
    //~ that is searched for runs no such code, and is hashed only where there is a
    //~ table (`hash_for`).
    // @smelt:if py_unhashable
    fn hash_of(key: &K) -> Option<u64> { if K::SCANNED { return None; } key.checked_hash().unwrap_or_else(|[name, part]| smelt_panic_throw(smelt_py_unusable(name, "a dict key", part))) }
    // @smelt:else
//=     fn hash_of(key: &K) -> Option<u64> { if K::SCANNED { None } else { key.key_hash() } }
    // @smelt:end
    //~ The hash the table knows `key` by, where `asked` is what `hash_of` answered.
    #[inline]
    fn hash_for(&self, key: &K, asked: Option<u64>) -> Option<u64> { if K::SCANNED && matches!(self.index, SmeltMapIndex::General(_)) { key.key_hash() } else { asked } }
    //~ Build the store of `new Map(entries)`: the entries are `set` in order,
    //~ so a key seen again keeps its FIRST position and takes its LAST value,
    //~ as JavaScript's Map constructor does. Each entry costs one hash. It used
    //~ to keep duplicate keys as separate slots: `new Map([["p", 1], ["p", 3]])`
    //~ answered `size` 2 and `get("p")` 1.
    fn from_entries(entries: Vec<(K, V)>) -> Self {
        let mut store = Self { entries: SmeltSlots::with_capacity(entries.len()), index: SmeltMapIndex::Scanned/*@if live_containers*/, seen: None/*@end*/ };
        for (key, value) in entries {
            let hash = store.hash_for(&key, Self::hash_of(&key));
            if let Some(slot) = store.position(&key, hash) {
                store.replace(slot, value);
            } else {
                store.append(key, value, hash);
            }
        }
        store
    }
    //~ The slot of `key`'s entry.
    fn position(&self, key: &K, hash: Option<u64>) -> Option<usize> {
        match &self.index {
            SmeltMapIndex::General(index) => index.slots(hash).iter().copied().find(|slot| self.entries.get(*slot).is_some_and(|entry| entry.0.same_key(key))),
            SmeltMapIndex::Consecutive(first) => {
                let key = key.integer_key()?;
                let slot = first.abs_diff(key) as usize;
                (key >= *first && slot < self.entries.slot_count()).then_some(slot)
            }
            SmeltMapIndex::Scanned => self.entries.find_slot(|entry| entry.0.same_key(key)),
            // @smelt:if live_containers
            SmeltMapIndex::Elsewhere => None,
            // @smelt:end
        }
    }

    //~ Whether the entries, one more included, can do without a table: they are few,
    //~ and have none.
    const fn is_scanned(&self, count: usize) -> bool { K::SCANNED && count <= SMELT_SLOT_SCAN_LIMIT && !matches!(self.index, SmeltMapIndex::General(_)) }

    //~ The table, made of the entries when there is none yet. Never allocate
    //~ from a key or span. Every alias sees the same transition. Only a table
    //~ has entries with a hole between them, so a slot is a place in the order.
    fn general_index(&mut self) -> &mut SmeltJsSlotIndex {
        if matches!(self.index, SmeltMapIndex::Consecutive(_) | SmeltMapIndex::Scanned) {
            let mut index = SmeltJsSlotIndex::with_capacity(self.entries.len());
            for (slot, (key, _)) in self.entries.iter().enumerate() {
                index.remember(slot, key.key_hash());
            }
            self.index = SmeltMapIndex::General(index);
        }
        let SmeltMapIndex::General(index) = &mut self.index else { unreachable!("converted above") };
        index
    }

    fn replace(&mut self, slot: usize, value: V) -> V { ::std::mem::replace(&mut self.entries.get_mut(slot).expect("an indexed slot holds its entry").1, value) }

    //~ Remove the entry of `slot`, where `hash` is what found it (`hash_for`).
    fn remove(&mut self, slot: usize, hash: Option<u64>) -> V {
        if self.is_scanned(self.entries.slot_count()) {
            self.index = SmeltMapIndex::Scanned;
            return self.entries.take(slot).0.1;
        }
        let hash = self.stored_hash(slot, hash);
        self.general_index().forget(slot, hash);
        let ((_, value), moves) = self.entries.take(slot);
        self.general_index().renumber(&moves);
        value
    }

    //~ The hash of the key in `slot`: `hash`, unless the search went without one.
    fn stored_hash(&self, slot: usize, hash: Option<u64>) -> Option<u64> { if K::SCANNED && !matches!(self.index, SmeltMapIndex::General(_)) { self.entries.get(slot).and_then(|(key, _)| key.key_hash()) } else { hash } }

    //~ Add an entry the map does not hold, where `hash` is what did not find it.
    fn append(&mut self, key: K, value: V, hash: Option<u64>) {
        let slot = self.entries.slot_count();
        if slot == 0 && let Some(first) = key.integer_key() {
            self.index = SmeltMapIndex::Consecutive(first);
        }
        if !matches!(self.index, SmeltMapIndex::Consecutive(first)
            if key.integer_key().is_some_and(|k| k >= first && first.abs_diff(k) as usize == slot)) {
            if self.is_scanned(slot + 1) {
                self.index = SmeltMapIndex::Scanned;
            } else {
                let hash = if K::SCANNED && !matches!(self.index, SmeltMapIndex::General(_)) { key.key_hash() } else { hash };
                self.general_index().remember(slot, hash);
            }
        }
        self.entries.push((key, value));
    }
}

impl<K: ::std::fmt::Debug, V: ::std::fmt::Debug> ::std::fmt::Debug for SmeltJsMap<K, V> { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { let mut smelt_debug = formatter.debug_struct("SmeltJsMap"); smelt_debug.field("id", &self.id); if self.weak { smelt_debug.field("weak", &self.weak); } smelt_debug.field("entries", &self.store.borrow().entries).finish() } }

impl<K, V> SmeltJsMap<K, V> {
    //~ What a loop or an iterator over the map steps through: the first
    //~ entry's position at or after `from` (`usize::MAX` when none is left), and
    //~ the key, value or entry at a position that answered. All are read live,
    //~ and a position outlives any removal (`SmeltSlots`).
    #[allow(dead_code)]
    #[inline]
    fn smelt_next_position(&self, from: usize) -> usize { /*@if py_wide*/if let Some(wide) = self.wide_dict() { return wide.entries.smelt_next_position(from); } /*@end*//*@if py_typed_dict & py_wide*/if let Some(position) = self.store.row_position(from) { return position; } /*@end*/let found = self.store.borrow().entries.next_position(from); /*@if live_containers*/if found == usize::MAX && let Some(answer) = self.when_seen(|wide| wide.next(from)) { return answer; } /*@end*/found }
    #[allow(dead_code)]
    #[inline]
    fn smelt_key_at(&self, position: usize) -> Option<K> where K: Clone { /*@if py_wide*/if let Some(wide) = self.wide_dict() { return wide.entries.smelt_key_at(position).map(|key| wide.key.read(&key)); } /*@end*//*@if py_typed_dict & py_wide*/if let Some(found) = self.store.row_key(position) { return found; } /*@end*/let found = self.store.borrow().entries.at(position).map(|(key, _)| key.clone()); /*@if live_containers*/if found.is_none() && let Some(answer) = self.when_seen(|wide| wide.entries.smelt_key_at(position).and_then(|key| wide.key.walked(&key))) { return answer; } /*@end*/found }
    #[allow(dead_code)]
    #[inline]
    fn smelt_value_at(&self, position: usize) -> Option<V> where V: Clone { /*@if py_wide*/if let Some(wide) = self.wide_dict() { return wide.entries.smelt_value_at(position).map(|value| wide.value.read(&value)); } /*@end*//*@if py_typed_dict & py_wide*/if let Some(found) = self.store.row_value(position) { return found; } /*@end*/let found = self.store.borrow().entries.at(position).map(|(_, value)| value.clone()); /*@if live_containers*/if found.is_none() && let Some(answer) = self.when_seen(|wide| wide.entries.smelt_value_at(position).and_then(|value| wide.value.walked(&value))) { return answer; } /*@end*/found }
    #[allow(dead_code)]
    #[inline]
    fn smelt_entry_at(&self, position: usize) -> Option<(K, V)> where K: Clone, V: Clone { /*@if py_wide*/if let Some(wide) = self.wide_dict() { return wide.entries.smelt_entry_at(position).map(|entry| wide.entry(&entry)); } /*@end*//*@if py_typed_dict & py_wide*/if let Some(found) = self.store.row_entry(position) { return found; } /*@end*/let found = self.store.borrow().entries.at(position).cloned(); /*@if live_containers*/if found.is_none() && let Some(answer) = self.when_seen(|wide| wide.entries.smelt_entry_at(position).and_then(|entry| wide.entry(&entry))) { return answer; } /*@end*/found }
    // @smelt:if slot_walk
    //~ The same by slot, for a loop that does not write it (`SmeltSlots::next_slot`).
    #[allow(dead_code)]
    #[inline]
    fn smelt_next_slot(&self, from: usize) -> usize { /*@if py_wide*/if let Some(wide) = self.wide_dict() { return wide.entries.smelt_next_slot(from); } /*@end*//*@if py_typed_dict & py_wide*/if let Some(slot) = self.store.row_position(from) { return slot; } /*@end*/let found = self.store.borrow().entries.next_slot(from); /*@if live_containers*/if found == usize::MAX && let Some(answer) = self.when_seen(|wide| wide.next(from)) { return answer; } /*@end*/found }
    #[allow(dead_code)]
    #[inline]
    fn smelt_key_in(&self, slot: usize) -> Option<K> where K: Clone { /*@if py_wide*/if let Some(wide) = self.wide_dict() { return wide.entries.smelt_key_in(slot).map(|key| wide.key.read(&key)); } /*@end*//*@if py_typed_dict & py_wide*/if let Some(found) = self.store.row_key(slot) { return found; } /*@end*/let found = self.store.borrow().entries.get(slot).map(|(key, _)| key.clone()); /*@if live_containers*/if found.is_none() && let Some(answer) = self.when_seen(|wide| wide.entries.smelt_key_in(slot).and_then(|key| wide.key.walked(&key))) { return answer; } /*@end*/found }
    #[allow(dead_code)]
    #[inline]
    fn smelt_value_in(&self, slot: usize) -> Option<V> where V: Clone { /*@if py_wide*/if let Some(wide) = self.wide_dict() { return wide.entries.smelt_value_in(slot).map(|value| wide.value.read(&value)); } /*@end*//*@if py_typed_dict & py_wide*/if let Some(found) = self.store.row_value(slot) { return found; } /*@end*/let found = self.store.borrow().entries.get(slot).map(|(_, value)| value.clone()); /*@if live_containers*/if found.is_none() && let Some(answer) = self.when_seen(|wide| wide.entries.smelt_value_in(slot).and_then(|value| wide.value.walked(&value))) { return answer; } /*@end*/found }
    #[allow(dead_code)]
    #[inline]
    fn smelt_entry_in(&self, slot: usize) -> Option<(K, V)> where K: Clone, V: Clone { /*@if py_wide*/if let Some(wide) = self.wide_dict() { return wide.entries.smelt_entry_in(slot).map(|entry| wide.entry(&entry)); } /*@end*//*@if py_typed_dict & py_wide*/if let Some(found) = self.store.row_entry(slot) { return found; } /*@end*/let found = self.store.borrow().entries.get(slot).cloned(); /*@if live_containers*/if found.is_none() && let Some(answer) = self.when_seen(|wide| wide.entries.smelt_entry_in(slot).and_then(|entry| wide.entry(&entry))) { return answer; } /*@end*/found }
    // @smelt:end
// @smelt:if py_wide
    fn new() -> Self { Self { id: smelt_next_object_id(), weak: false, store: ::std::rc::Rc::new(SmeltPyCell::new(SmeltJsMapStore::new())) } }
// @smelt:else
//=     fn new() -> Self { Self { id: smelt_next_object_id(), weak: false, store: ::std::rc::Rc::new(::std::cell::RefCell::new(SmeltJsMapStore::new())) } }
// @smelt:end
    //~ This map as a `WeakMap` (`new WeakMap()`), set once at construction.
    #[allow(dead_code)]
    const fn into_weak(mut self) -> Self { self.weak = true; self }
    //~ Whether this is a `WeakMap` rather than a `Map` (`instanceof`).
    #[allow(dead_code)]
    const fn is_weak(&self) -> bool { self.weak }
    //~ `clear` removes every entry without comparing keys, so it needs no
    //~ `SmeltKey`/`Clone` bounds and lives on the unbounded impl block. It
    //~ empties the shared store, so every alias sees the clear.
    fn clear(&self) { /*@if py_wide*/if let Some(wide) = self.wide_dict() { let mut held = wide.entries; return held.clear(); } /*@end*//*@if live_containers*/if let Some(answer) = self.when_seen(|wide| wide.entries.clear()) { return answer; } /*@end*//*@if py_typed_dict & py_wide*/let _given = self.store.giving_back(); /*@end*/let mut store = self.store.borrow_mut(); store.entries.clear(); store.index = SmeltMapIndex::Scanned; }
}

impl<K: SmeltKey + Clone, V: Clone> SmeltJsMap<K, V> {
    fn len(&self) -> usize { /*@if py_wide*/if let Some(wide) = self.wide_dict() { return wide.entries.len(); } /*@end*//*@if py_typed_dict & py_wide*/if let Some(count) = self.store.in_row(|row, held| (row.count)(held)) { return count; } /*@end*/let found = self.store.borrow().entries.len(); /*@if live_containers*/if found == 0 && let Some(answer) = self.when_seen(|wide| wide.entries.len()) { return answer; } /*@end*/found }
    #[inline]
    fn contains_key(&self, key: &K) -> bool { /*@if py_wide*/if let Some(wide) = self.wide_dict() { return wide.entries.contains_key(&(wide.key.widen)(key)); } /*@end*//*@if py_typed_dict & py_wide*/if let Some(found) = self.store.in_row(|row, held| (row.item_at)(held, key).is_some()) { return found; } /*@end*/let hash = SmeltJsMapStore::<K, V>::hash_of(key); let store = self.store.borrow(); let hash = store.hash_for(key, hash); /*@if live_containers*/if matches!(store.index, SmeltMapIndex::Elsewhere) { let own = key.clone(); return self.answer_seen(store, move |wide| wide.entries.contains_key(&(wide.key.widen)(&own))).unwrap_or(false); } /*@end*/store.position(key, hash).is_some() }
    #[inline]
    fn get(&self, key: &K) -> Option<V> { /*@if py_wide*/if let Some(wide) = self.wide_dict() { return wide.get_held(&(wide.key.widen)(key)); } /*@end*//*@if py_typed_dict & py_wide*/if let Some(found) = self.store.in_row(|row, held| (row.item_at)(held, key)) { return found; } /*@end*/let hash = SmeltJsMapStore::<K, V>::hash_of(key); let store = self.store.borrow(); let hash = store.hash_for(key, hash); /*@if live_containers*/if matches!(store.index, SmeltMapIndex::Elsewhere) { let own = key.clone(); store.find_seen(move |wide| wide.get_held(&(wide.key.widen)(&own))) } else /*@end*/{ store.position(key, hash).and_then(|slot| store.entries.get(slot)).map(|(_, value)| value.clone()) } }
    // @smelt:if map_views
    //~ The store to answer from. What was converted for an earlier answer goes first.
    #[inline]
    // @smelt:if live_containers
    fn looked_at(&self) -> ::std::cell::Ref<'_, SmeltJsMapStore<K, V>> { let store = self.store.borrow(); if matches!(store.index, SmeltMapIndex::Elsewhere) { drop(store); self.forget_kept(); self.store.borrow() } else { store } }
    // @smelt:else
//=     fn looked_at(&self) -> ::std::cell::Ref<'_, SmeltJsMapStore<K, V>> { self.store.borrow() }
    // @smelt:end
    //~ `get` without a copy. The map is borrowed until the answer is dropped, which
    //~ keeps a value of another type converted for as long (`SmeltSeenDict::kept`).
    //~ The answer is a borrow of this cell either way, and the conversion is given a copy
    //~ of `key`: a loop then keeps the count of borrows and the key in registers.
    #[inline]
    fn get_ref(&self, key: &K) -> Option<::std::cell::Ref<'_, V>> { let hash = SmeltJsMapStore::<K, V>::hash_of(key); ::std::cell::Ref::filter_map(self.looked_at(), |store| { /*@if live_containers*/if matches!(store.index, SmeltMapIndex::Elsewhere) { return store.keep_seen(&key.clone()); } /*@end*/store.entries.get(store.position(key, store.hash_for(key, hash))?).map(|(_, value)| value) }).ok() }
    // @smelt:end
    fn insert(&self, key: K, value: V) -> Option<V> { /*@if py_wide*/if let Some(wide) = self.wide_dict() { return { wide.insert(key, value); None }; } /*@end*//*@if py_typed_dict & py_wide*/let _given = self.store.giving_back(); /*@end*/let hash = SmeltJsMapStore::<K, V>::hash_of(&key); let mut store = self.store.borrow_mut(); let hash = store.hash_for(&key, hash); let existing = store.position(&key, hash); if let Some(slot) = existing { Some(store.replace(slot, value)) } else { /*@if live_containers*/if matches!(store.index, SmeltMapIndex::Elsewhere) { self.answer_seen(store, move |wide| wide.insert(&key, &value)); return None; } /*@end*/store.append(key, value, hash); None } }
    fn remove(&self, key: &K) -> Option<V> { /*@if py_wide*/if let Some(wide) = self.wide_dict() { return wide.remove_held(&(wide.key.widen)(key)); } /*@end*//*@if py_typed_dict & py_wide*/let _given = self.store.giving_back(); /*@end*/let hash = SmeltJsMapStore::<K, V>::hash_of(key); let mut store = self.store.borrow_mut(); let hash = store.hash_for(key, hash); let Some(slot) = store.position(key, hash) else { /*@if live_containers*/if matches!(store.index, SmeltMapIndex::Elsewhere) { drop(store); return self.when_seen(|wide| wide.remove_held(&(wide.key.widen)(key))).flatten(); } /*@end*/return None; }; Some(store.remove(slot, hash)) }
    // @smelt:if py_tuple_keys
    #[allow(dead_code)]
    fn pop_last(&self) -> Option<(K, V)> { let key = self.store.borrow().entries.last_value()?.0.clone(); let value = self.remove(&key)?; Some((key, value)) }
    // @smelt:end
    //~ `new Map(map)`: its entries, in a map of its own.
    #[allow(dead_code)]
    // @smelt:if py_wide
    fn fresh_copy(&self) -> Self where K: 'static, V: 'static { /*@if live_containers*/if let Some(seen) = self.seen_dict() { let entries = ::std::rc::Rc::clone(&seen.entries); return Self::smelt_copied_over(seen, entries.iter()); } /*@end*/Self { id: smelt_next_object_id(), weak: false, store: ::std::rc::Rc::new(SmeltPyCell::new(self.store.borrow().clone())) } }
    // @smelt:else
//=     fn fresh_copy(&self) -> Self where K: 'static, V: 'static { /*@if live_containers*/if let Some(seen) = self.seen_dict() { let entries = ::std::rc::Rc::clone(&seen.entries); return Self::smelt_copied_over(seen, entries.iter()); } /*@end*/Self { id: smelt_next_object_id(), weak: false, store: ::std::rc::Rc::new(::std::cell::RefCell::new(self.store.borrow().clone())) } }
    // @smelt:end
    //~ `Map.prototype.delete`, whatever the entry holds.
    #[allow(dead_code)]
    fn delete(&self, key: &K) -> bool { /*@if live_containers*/if let Some(answer) = self.when_seen(|wide| wide.entries.remove(&(wide.key.widen)(key))) { return answer; } /*@end*/self.remove(key).is_some() }
    fn iter(&self) -> ::std::vec::IntoIter<(K, V)> { /*@if live_containers*/if let Some(answer) = self.when_seen(|wide| wide.walked().into_iter()) { return answer; } /*@end*/self.store.borrow().entries.to_vec().into_iter() }
    fn keys(&self) -> ::std::vec::IntoIter<K> { /*@if py_wide*/if let Some(wide) = self.wide_dict() { return wide.entries.keys().map(|key| wide.key.read(&key)).collect::<Vec<_>>().into_iter(); } /*@end*//*@if live_containers*/if let Some(answer) = self.when_seen(|wide| wide.entries.keys().filter_map(|key| wide.key.walked(&key)).collect::<Vec<_>>().into_iter()) { return answer; } /*@end*/self.store.borrow().entries.iter().map(|(key, _)| key.clone()).collect::<Vec<_>>().into_iter() }
    fn values(&self) -> ::std::vec::IntoIter<V> { /*@if live_containers*/if let Some(answer) = self.when_seen(|wide| wide.walked().into_iter().map(|(_, value)| value).collect::<Vec<_>>().into_iter()) { return answer; } /*@end*/self.store.borrow().entries.iter().map(|(_, value)| value.clone()).collect::<Vec<_>>().into_iter() }
    //~ Move values out of the last handle in insertion order. An alias still
    //~ observes the original map, so snapshot only the values in that case.
    fn into_values(self) -> Vec<V> {
        // @smelt:if live_containers
        if let Some(answer) = self.when_seen(|wide| wide.walked().into_iter().map(|(_, value)| value).collect()) { return answer; }
        // @smelt:end
        match ::std::rc::Rc::try_unwrap(self.store) {
            Ok(cell) => cell.into_inner().entries.into_vec().into_iter().map(|(_, value)| value).collect(),
            Err(shared) => shared.borrow().entries.iter().map(|(_, value)| value.clone()).collect(),
        }
    }
    fn extend<I: IntoIterator<Item = (K, V)>>(&self, iter: I) { for (key, value) in iter { self.insert(key, value); } }
    //~ Borrow the value stored under `key` for mutation, inserting `default`
    //~ first when the key is absent. This is the accessor a source
    //~ `dict[key].push(item)` lowers to (see
    //~ `smelt_mir::opt::DictEntryInPlaceMutation`): the entry is mutated
    //~ THROUGH the map, so neither the old value nor the updated one is ever
    //~ copied. Without it, growing n grouped entries cost O(n^2) element
    //~ clones because every mutation copied the whole entry out and back.
    //~
    //~ The returned `RefMut` is a live borrow of the shared store, so the
    //~ caller must not touch the same map while holding it; codegen therefore
    //~ evaluates the key, the default, and the pushed item BEFORE the call.
    //~ The slot is resolved (or appended) under one `borrow_mut`, which is
    //~ released before the guard is taken, so the guard projects a settled
    //~ slot index. Insertion order and `SameValueZero` key identity come from
    //~ the same `position`/`remember` pair `insert` uses, so a fused mutation
    //~ is indistinguishable from the copy-out/copy-back form it replaces —
    //~ and, the store being shared, it is visible through every alias.
// @smelt:if py_wide
    fn entry_or_insert(&self, key: K, default: impl FnOnce() -> V) -> SmeltPyEntry<'_, V> {
        if let Some(wide) = self.wide_dict() { return wide.update(&key, default); }
// @smelt:if py_typed_dict
        if let Some(given) = self.store.giving_back() { return SmeltPyEntry::Given(self.own_entry(key, default), Box::new(given)); }
// @smelt:end
        SmeltPyEntry::Own(self.own_entry(key, default))
    }
    //~ The entry in this map's own store.
    fn own_entry(&self, key: K, default: impl FnOnce() -> V) -> ::std::cell::RefMut<'_, V> {
// @smelt:else
//=     fn entry_or_insert(&self, key: K, default: impl FnOnce() -> V) -> ::std::cell::RefMut<'_, V> {
// @smelt:end
        let hash = SmeltJsMapStore::<K, V>::hash_of(&key);
        let slot = { let mut store = self.store.borrow_mut(); let hash = store.hash_for(&key, hash); if let Some(slot) = store.position(&key, hash) { slot } else { let slot = store.entries.slot_count(); store.append(key, default(), hash); slot } };
        ::std::cell::RefMut::map(self.store.borrow_mut(), move |store| &mut store.entries.get_mut(slot).expect("an indexed slot holds its entry").1)
    }
}

impl<K, V> Default for SmeltJsMap<K, V> {
    fn default() -> Self { Self::new() }
}

//~ The bulk constructors carry `K: SmeltKey` because they build the key
//~ index up front. Every key type a Map can be built with already satisfies it
//~ (the map's own accessors demand it), so this widens no call site.
impl<K: SmeltKey, V, const N: usize> From<[(K, V); N]> for SmeltJsMap<K, V> {
// @smelt:if py_wide
    fn from(entries: [(K, V); N]) -> Self { Self { id: smelt_next_object_id(), weak: false, store: ::std::rc::Rc::new(SmeltPyCell::new(SmeltJsMapStore::from_entries(Vec::from(entries)))) } }
// @smelt:else
//=     fn from(entries: [(K, V); N]) -> Self { Self { id: smelt_next_object_id(), weak: false, store: ::std::rc::Rc::new(::std::cell::RefCell::new(SmeltJsMapStore::from_entries(Vec::from(entries)))) } }
// @smelt:end
}

impl<K: SmeltKey, V> ::std::iter::FromIterator<(K, V)> for SmeltJsMap<K, V> {
// @smelt:if py_wide
    fn from_iter<T: IntoIterator<Item = (K, V)>>(iter: T) -> Self { Self { id: smelt_next_object_id(), weak: false, store: ::std::rc::Rc::new(SmeltPyCell::new(SmeltJsMapStore::from_entries(iter.into_iter().collect()))) } }
// @smelt:else
//=     fn from_iter<T: IntoIterator<Item = (K, V)>>(iter: T) -> Self { Self { id: smelt_next_object_id(), weak: false, store: ::std::rc::Rc::new(::std::cell::RefCell::new(SmeltJsMapStore::from_entries(iter.into_iter().collect()))) } }
// @smelt:end
}

impl<K: Clone, V: Clone> IntoIterator for SmeltJsMap<K, V> {
    type Item = (K, V);
    type IntoIter = ::std::vec::IntoIter<(K, V)>;
// @smelt:if py_wide
    fn into_iter(self) -> Self::IntoIter { /*@if live_containers*/if let Some(answer) = self.when_seen(|wide| wide.walked().into_iter()) { return answer; } /*@end*/::std::rc::Rc::try_unwrap(self.store).map(SmeltPyCell::into_inner).map_or_else(|shared| shared.borrow().entries.to_vec(), |store| store.entries.into_vec()).into_iter() }
// @smelt:else
//=     fn into_iter(self) -> Self::IntoIter { /*@if live_containers*/if let Some(answer) = self.when_seen(|wide| wide.walked().into_iter()) { return answer; } /*@end*/::std::rc::Rc::try_unwrap(self.store).map(::std::cell::RefCell::into_inner).map_or_else(|shared| shared.borrow().entries.to_vec(), |store| store.entries.into_vec()).into_iter() }
// @smelt:end
}

//~ As a key of another map, a map is the object it is.
impl<K, V> SmeltKey for SmeltJsMap<K, V> {
    // @smelt:if py_unhashable_containers
    // @smelt:else
//=     const SCANNED: bool = true;
    // @smelt:end
    fn same_key(&self, other: &Self) -> bool { self.id == other.id } fn key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(&self.id)) } /*@if py_unhashable_containers*/fn checked_hash(&self) -> Result<Option<u64>, [&'static str; 2]> { Err(["dict", "dict"]) } /*@end*/
}
impl<K: SmeltKey + Clone, V: PartialEq + Clone> PartialEq for SmeltJsMap<K, V> {
    fn eq(&self, other: &Self) -> bool { /*@if py_wide*/if let Some(crossing) = smelt_py_dict_crossing(self.wide_dict(), other.wide_dict()) { return self.wide_entries(crossing) == other.wide_entries(crossing); } /*@end*//*@if live_containers*/if self.seen_dict().is_some() || other.seen_dict().is_some() { return self.len() == other.len() && self.iter().all(|(key, value)| other.seen_dict().map_or_else(|| other.get(&key), |wide| wide.entries.get(&(wide.key.widen)(&key)).and_then(|held| wide.value.walked(&held))).is_some_and(|held| value == held)); } /*@end*/let store = self.store.borrow(); store.entries.len() == other.store.borrow().entries.len() && store.entries.iter().all(|(key, value)| other.get(key).is_some_and(|other_value| *value == other_value)) }
}
impl<K: SmeltKey + Clone, V: Eq + Clone> Eq for SmeltJsMap<K, V> {}
// @smelt:if unknown
//~ Erase a `Map` to a marker-bearing object: `{ __smelt_map: [[k, v], ...] }`
//~ stamped with the map's stable `id`. This is the dynamic boundary adapter
//~ — the only place a typed `SmeltJsMap` becomes a shapeless `SmeltUnknown`
//~ — and it preserves both the entries (as an array of `[key, value]` pairs)
//~ and the object identity so `isMap`/`isEqualWith`/`Object.prototype.toString`
//~ work on the erased value and `SmeltFromUnknown` can restore it losslessly.
impl<K: IntoSmeltUnknown + Clone, V: IntoSmeltUnknown + Clone> IntoSmeltUnknown for SmeltJsMap<K, V> {
    // @smelt:if live_containers
    // @smelt:if nested_containers
    fn smelt_element_erasure(slot: &mut dyn ::std::any::Any) where Self: Sized + 'static { if let Some(slot) = slot.downcast_mut::<Option<(SmeltErasure<K>, SmeltErasure<V>)>>() { *slot = Some((SmeltErasure::of(), SmeltErasure::of())); } }
    // @smelt:else
//=     fn smelt_element_erasure(slot: &mut dyn ::std::any::Any) where Self: Sized + 'static { if let Some(slot) = slot.downcast_mut::<Option<(fn(K) -> SmeltUnknown, fn(V) -> SmeltUnknown)>>() { *slot = Some((K::into_smelt_unknown, V::into_smelt_unknown)); } }
    // @smelt:end
    // @smelt:end
    fn into_smelt_unknown(self) -> SmeltUnknown { self.into_smelt_unknown_with(&K::into_smelt_unknown, &V::into_smelt_unknown) }
}

impl<K: Clone, V: Clone> SmeltJsMap<K, V> {
    //~ The erased `__smelt_map` marker object (`__smelt_weakmap` for a
    //~ `WeakMap`), each key and value erased by
    //~ `erase_key`/`erase_value`: the element types' `IntoSmeltUnknown`, or the
    //~ emitter's typed erasure where an element type erases differently from its
    //~ Rust storage (a `number | null` value, whose `None` is `null`).
    fn into_smelt_unknown_with(self, erase_key: &dyn Fn(K) -> SmeltUnknown, erase_value: &dyn Fn(V) -> SmeltUnknown) -> SmeltUnknown { /*@if live_containers*/if let Some(answer) = self.when_seen(|wide| smelt_erased_map_object(self.id, self.weak, &*wide.entries)) { return answer; } /*@end*/let id = self.id; let pairs = self.store.borrow().entries.to_vec().into_iter().map(|(key, value)| SmeltUnknown::Array(SmeltArray::with_id(smelt_next_object_id(), vec![erase_key(key), erase_value(value)]))).collect::<Vec<_>>(); let marker = if self.weak { "__smelt_weakmap" } else { "__smelt_map" }; let object = Vec::from([(marker.to_owned(), SmeltUnknown::Array(SmeltArray::with_id(smelt_next_object_id(), pairs)))]); SmeltUnknown::Object(SmeltObject::with_id(id, object)) }
}

// @smelt:end
// @smelt:item-end
