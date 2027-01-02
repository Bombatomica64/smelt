// A `Map` or `Set` seen at other key, value or member types than its own.
//
// `const wide: Map<string, unknown> = scores` makes no other Map. Generated code
// has one Rust type for each, so the second is a handle that answers every
// access from the first, converting what it touches (`SmeltJsMapStore::seen`).
//
// A value the first cannot hold (`wide.set("k", "free")` of a `Map<string,
// number>`, or a write through `any`) is kept as it is: from then on the
// entries live in a store of untyped values, each in its place, and every
// handle, the first one's too, reads them there. A read at a type that is not
// the value's throws the `TypeError` a dictionary's entry throws.

// @smelt:item SmeltSeenCrossing when live_containers
/// How one key, value or member crosses between its type and the erased carrier.
struct SmeltSeenCrossing<T> { widen: ::std::rc::Rc<dyn Fn(&T) -> SmeltUnknown>, narrow: ::std::rc::Rc<dyn Fn(SmeltUnknown) -> T> }
impl<T> Clone for SmeltSeenCrossing<T> { fn clone(&self) -> Self { Self { widen: ::std::rc::Rc::clone(&self.widen), narrow: ::std::rc::Rc::clone(&self.narrow) } } }
impl<T: Clone> SmeltSeenCrossing<T> {
    fn new(widen: impl Fn(T) -> SmeltUnknown + 'static, narrow: impl Fn(SmeltUnknown) -> T + 'static) -> Self { Self { widen: ::std::rc::Rc::new(move |value| widen(value.clone())), narrow: ::std::rc::Rc::new(narrow) } }
}
impl<T> SmeltSeenCrossing<T> {
    /// `value` at this type, or the `TypeError` of an entry that is none.
    fn read(&self, value: &SmeltUnknown) -> T {
        //~ `undefined` never throws: it is converted, as a dictionary's is.
        if matches!(value, SmeltUnknown::Undefined) { return (self.narrow)(SmeltUnknown::Undefined); }
        smelt_converted(|| (self.narrow)(value.clone())).ok().filter(|typed| smelt_entry_fits(value, &(self.widen)(typed), true)).unwrap_or_else(|| smelt_throw_builtin_error("TypeError", format!("an entry of this collection holds {}, which its declared type does not allow", smelt_held_text(Some(value)))))
    }
    /// `value`, met on a walk of the collection, at this type. A walk hands out every
    /// entry, also one its loop does not look at: one that is no `T` is converted, and
    /// one of which no `T` can be made is passed over.
    fn walked(&self, value: &SmeltUnknown) -> Option<T> { smelt_converted(|| (self.narrow)(value.clone())).ok() }
    /// `value` to be stored at this type, if it is one.
    fn hold(&self, value: &SmeltUnknown) -> Option<T> {
        /*@if argument_aliases*/let _smelt_adopts = smelt_adopt_containers("", 0, true); /*@end*/smelt_converted(|| (self.narrow)(value.clone())).ok().filter(|typed| smelt_entry_fits(value, &(self.widen)(typed), false))
    }
    /// The key or member an erased one names, if it can be one of this type.
    fn named(&self, value: &SmeltUnknown) -> Option<T> { smelt_converted(|| (self.narrow)(value.clone())).ok().filter(|typed| (self.widen)(typed).same_key(value)) }
}

impl<T: SmeltFromUnknown + SmeltSharedErasure + Clone + 'static> SmeltSeenCrossing<T> {
    /// The crossing of a type that has its conversions itself.
    fn of() -> Self { Self::new(T::smelt_shared_erasure, T::smelt_from_unknown) }
}

/// The first position from `from` on that `is_walked` accepts, of those `next` finds.
fn smelt_next_walked(from: usize, next: impl Fn(usize) -> usize, is_walked: impl Fn(usize) -> bool) -> usize {
    let mut at = next(from);
    while at != usize::MAX && !is_walked(at) { at = next(at + 1); }
    at
}

/// A `Map` as its handles at other types reach it: with erased keys and values.
trait SmeltErasedMap {
    fn smelt_next_position(&self, from: usize) -> usize;
    fn smelt_entry_at(&self, position: usize) -> Option<(SmeltUnknown, SmeltUnknown)>;
    fn len(&self) -> usize;
    fn contains_key(&self, key: &SmeltUnknown) -> bool;
    fn get(&self, key: &SmeltUnknown) -> Option<SmeltUnknown>;
    fn insert(&self, key: SmeltUnknown, value: SmeltUnknown);
    fn remove(&self, key: &SmeltUnknown) -> bool;
    fn clear(&self);
    //~ The typed map behind it.
    fn typed(&self) -> &dyn ::std::any::Any;
}
impl dyn SmeltErasedMap + '_ {
    fn smelt_key_at(&self, position: usize) -> Option<SmeltUnknown> { self.smelt_entry_at(position).map(|(key, _)| key) }
    fn smelt_value_at(&self, position: usize) -> Option<SmeltUnknown> { self.smelt_entry_at(position).map(|(_, value)| value) }
    // @smelt:if slot_walk
    fn smelt_next_slot(&self, from: usize) -> usize { self.smelt_next_position(from) }
    fn smelt_entry_in(&self, slot: usize) -> Option<(SmeltUnknown, SmeltUnknown)> { self.smelt_entry_at(slot) }
    fn smelt_key_in(&self, slot: usize) -> Option<SmeltUnknown> { self.smelt_key_at(slot) }
    fn smelt_value_in(&self, slot: usize) -> Option<SmeltUnknown> { self.smelt_value_at(slot) }
    // @smelt:end
    fn iter(&self) -> impl Iterator<Item = (SmeltUnknown, SmeltUnknown)> { let mut from = 0; ::std::iter::from_fn(move || { let at = self.smelt_next_position(from); from = at.checked_add(1)?; self.smelt_entry_at(at) }) }
    fn keys(&self) -> impl Iterator<Item = SmeltUnknown> { self.iter().map(|(key, _)| key) }
}

/// A typed map with the crossings of its keys and values.
struct SmeltSeenMap<K, V> { map: SmeltJsMap<K, V>, key: SmeltSeenCrossing<K>, value: SmeltSeenCrossing<V> }
impl<K: SmeltKey + Clone + 'static, V: Clone + 'static> SmeltErasedMap for SmeltSeenMap<K, V> {
    fn smelt_next_position(&self, from: usize) -> usize { if let Some(wide) = self.map.seen_dict() { return wide.entries.smelt_next_position(from); } self.map.smelt_next_position(from) }
    fn smelt_entry_at(&self, position: usize) -> Option<(SmeltUnknown, SmeltUnknown)> { if let Some(wide) = self.map.seen_dict() { return wide.entries.smelt_entry_at(position); } self.map.smelt_entry_at(position).map(|(key, value)| ((self.key.widen)(&key), (self.value.widen)(&value))) }
    fn len(&self) -> usize { self.map.len() }
    fn contains_key(&self, key: &SmeltUnknown) -> bool { if let Some(wide) = self.map.seen_dict() { return wide.entries.contains_key(key); } self.key.named(key).is_some_and(|key| self.map.contains_key(&key)) }
    fn get(&self, key: &SmeltUnknown) -> Option<SmeltUnknown> { if let Some(wide) = self.map.seen_dict() { return wide.entries.get(key); } self.map.get(&self.key.named(key)?).map(|value| (self.value.widen)(&value)) }
    fn insert(&self, key: SmeltUnknown, value: SmeltUnknown) {
        if let Some(wide) = self.map.seen_dict() { return wide.entries.insert(key, value); }
        if let (Some(key), Some(value)) = (self.key.hold(&key), self.value.hold(&value)) { self.map.insert(key, value); return; }
        self.map.widen(&self.key, &self.value).insert(key, value);
    }
    fn remove(&self, key: &SmeltUnknown) -> bool { if let Some(wide) = self.map.seen_dict() { return wide.entries.remove(key); } self.key.named(key).is_some_and(|key| self.map.remove(&key).is_some()) }
    fn clear(&self) { self.map.clear(); }
    fn typed(&self) -> &dyn ::std::any::Any { &self.map }
}
/// The store of untyped values itself.
impl SmeltErasedMap for SmeltJsMap<SmeltUnknown, SmeltUnknown> {
    fn smelt_next_position(&self, from: usize) -> usize { Self::smelt_next_position(self, from) }
    fn smelt_entry_at(&self, position: usize) -> Option<(SmeltUnknown, SmeltUnknown)> { Self::smelt_entry_at(self, position) }
    fn len(&self) -> usize { Self::len(self) }
    fn contains_key(&self, key: &SmeltUnknown) -> bool { Self::contains_key(self, key) }
    fn get(&self, key: &SmeltUnknown) -> Option<SmeltUnknown> { Self::get(self, key) }
    fn insert(&self, key: SmeltUnknown, value: SmeltUnknown) { Self::insert(self, key, value); }
    fn remove(&self, key: &SmeltUnknown) -> bool { Self::remove(self, key).is_some() }
    fn clear(&self) { Self::clear(self); }
    fn typed(&self) -> &dyn ::std::any::Any { self }
}

// @smelt:if map_views
/// Values that `SmeltJsMap::get_ref` answers with and that are in no store at their
/// type. A value stays where it is until all are dropped, so one is added while others
/// are looked at.
struct SmeltKept<V>(::std::cell::OnceCell<Box<(V, SmeltKept<V>)>>);
impl<V> SmeltKept<V> {
    const fn new() -> Self { Self(::std::cell::OnceCell::new()) }
    fn keep(&self, value: V) -> &V {
        let mut last = self;
        while let Some(held) = last.0.get() { last = &held.1; }
        &last.0.get_or_init(|| Box::new((value, Self::new()))).0
    }
}
// @smelt:end
/// The map a handle answers from, with the crossings of the handle's own types.
struct SmeltSeenDict<K, V> { entries: ::std::rc::Rc<dyn SmeltErasedMap>, key: SmeltSeenCrossing<K>, value: SmeltSeenCrossing<V>/*@if map_views*/, kept: SmeltKept<V>/*@end*/ }
impl<K, V> Clone for SmeltSeenDict<K, V> { fn clone(&self) -> Self { Self { entries: ::std::rc::Rc::clone(&self.entries), key: self.key.clone(), value: self.value.clone()/*@if map_views*/, kept: SmeltKept::new()/*@end*/ } } }
impl<K, V> SmeltSeenDict<K, V> {
    //~ `undefined` at a type without it is a key that is not there.
    fn get_held(&self, key: &SmeltUnknown) -> Option<V> { let value = self.entries.get(key)?; if matches!(value, SmeltUnknown::Undefined) { self.value.hold(&value) } else { Some(self.value.read(&value)) } }
    fn remove_held(&self, key: &SmeltUnknown) -> Option<V> { let held = self.get_held(key); self.entries.remove(key); held }
    fn insert(&self, key: &K, value: &V) { self.entries.insert((self.key.widen)(key), (self.value.widen)(value)); }
    fn entry(&self, (key, value): &(SmeltUnknown, SmeltUnknown)) -> Option<(K, V)> { Some((self.key.walked(key)?, self.value.walked(value)?)) }
    /// Every entry, for a walk over all of them.
    fn walked(&self) -> Vec<(K, V)> { self.entries.iter().filter_map(|entry| self.entry(&entry)).collect() }
    /// The first position from `from` on whose entry a walk hands out.
    fn next(&self, from: usize) -> usize { smelt_next_walked(from, |at| self.entries.smelt_next_position(at), |at| self.entries.smelt_entry_at(at).is_some_and(|entry| self.entry(&entry).is_some())) }
}
impl<K, V> ::std::fmt::Debug for SmeltSeenDict<K, V> { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { formatter.write_str("SmeltSeenDict") } }
impl<K, V> SmeltJsMapStore<K, V> {
    /// What `answer` finds where the entries are held at another type.
    #[cold]
    #[inline(never)]
    fn find_seen(&self, answer: impl FnOnce(&SmeltSeenDict<K, V>) -> Option<V>) -> Option<V> { answer(self.seen.as_deref()?) }
    // @smelt:if map_views
    /// The value `get_ref` answers with where the entries are held at another type: its
    /// conversion, kept with this map until no answer is looked at any more.
    #[cold]
    #[inline(never)]
    fn keep_seen(&self, key: &K) -> Option<&V> { let seen = self.seen.as_deref()?; seen.get_held(&(seen.key.widen)(key)).map(|value| seen.kept.keep(value)) }
    // @smelt:end
}
impl<K, V> SmeltJsMap<K, V> {
    /// What `answer` makes of the map this one answers from, if there is one. Kept
    /// out of the accesses that ask, which are small enough to be compiled into a loop.
    #[inline]
    fn when_seen<R>(&self, answer: impl FnOnce(SmeltSeenDict<K, V>) -> R) -> Option<R> { if matches!(self.store.borrow().index, SmeltMapIndex::Elsewhere) { self.answer_seen((), answer) } else { None } }
    //~ `held` is the borrow of the one that asks, which ends here: a loop where it also
    //~ ends elsewhere reads the count of borrows back from memory each time.
    #[cold]
    #[inline(never)]
    fn answer_seen<R>(&self, held: impl Sized, answer: impl FnOnce(SmeltSeenDict<K, V>) -> R) -> Option<R> { drop(held); self.seen_dict().map(answer) }
    // @smelt:if map_views
    /// Drops the values kept for `get_ref`, unless one is looked at.
    #[cold]
    #[inline(never)]
    fn forget_kept(&self) {
        let unused = self.store.try_borrow_mut().ok().and_then(|mut store| store.seen.as_mut().map(|seen| ::std::mem::replace(&mut seen.kept, SmeltKept::new())));
        drop(unused);
    }
    // @smelt:end
    // @smelt:if held_entries
    /// Whether the entries of this map are held at another type than its own.
    #[inline]
    fn holds_elsewhere(&self) -> bool { matches!(self.store.borrow().index, SmeltMapIndex::Elsewhere) }
    /// What this map has for `key` where its entries are held at another type: the value as it is.
    #[inline]
    fn held_elsewhere(&self, key: &K) -> Option<SmeltUnknown> { self.when_seen(|wide| wide.entries.get(&(wide.key.widen)(key)).unwrap_or(SmeltUnknown::Undefined)) }
    // @smelt:end
    fn seen_dict(&self) -> Option<SmeltSeenDict<K, V>> { self.store.borrow().seen.as_deref().cloned() }
}
impl<K: SmeltKey + Clone + 'static, V: Clone + 'static> SmeltJsMap<K, V> {
    /// The map `entries` as one of these types: the very one it is, if it has them.
    fn smelt_over(entries: ::std::rc::Rc<dyn SmeltErasedMap>, (id, weak): (usize, bool), key: SmeltSeenCrossing<K>, value: SmeltSeenCrossing<V>) -> Self {
        if let Some(own) = entries.typed().downcast_ref::<Self>() { return own.clone(); }
        let mut seen = Self::new();
        (seen.id, seen.weak) = (id, weak);
        seen.answer_from(SmeltSeenDict { entries, key, value/*@if map_views*/, kept: SmeltKept::new()/*@end*/ });
        seen
    }
    /// A new map with the entries `each` makes of those of `seen`.
    fn smelt_copied_over(seen: SmeltSeenDict<K, V>, entries: impl Iterator<Item = (SmeltUnknown, SmeltUnknown)>) -> Self { Self::smelt_over(::std::rc::Rc::new(entries.collect::<SmeltJsMap<_, _>>()), (smelt_next_object_id(), false), seen.key, seen.value) }
    fn answer_from(&self, seen: SmeltSeenDict<K, V>) { let own = ::std::mem::replace(&mut *self.store.borrow_mut(), SmeltJsMapStore { seen: Some(Box::new(seen)), index: SmeltMapIndex::Elsewhere, ..SmeltJsMapStore::new() }); drop(own); }
    /// This map with erased keys and values.
    fn smelt_erased(&self, key: &SmeltSeenCrossing<K>, value: &SmeltSeenCrossing<V>) -> ::std::rc::Rc<dyn SmeltErasedMap> { self.seen_dict().map_or_else(|| ::std::rc::Rc::new(SmeltSeenMap { map: self.clone(), key: key.clone(), value: value.clone() }) as ::std::rc::Rc<dyn SmeltErasedMap>, |wide| wide.entries) }
    /// This map as one of other types.
    fn smelt_seen_at<A: SmeltKey + Clone + 'static, B: Clone + 'static>(self, (key, value): ((impl Fn(K) -> SmeltUnknown + 'static, impl Fn(SmeltUnknown) -> K + 'static), (impl Fn(V) -> SmeltUnknown + 'static, impl Fn(SmeltUnknown) -> V + 'static)), (seen_key, seen_value): (SmeltSeenCrossing<A>, SmeltSeenCrossing<B>)) -> SmeltJsMap<A, B> { SmeltJsMap::smelt_over(self.smelt_erased(&SmeltSeenCrossing::new(key.0, key.1), &SmeltSeenCrossing::new(value.0, value.1)), (self.id, self.weak), seen_key, seen_value) }
    /// Move the entries, each in its place, to a store that holds any value.
    fn widen(&self, key: &SmeltSeenCrossing<K>, value: &SmeltSeenCrossing<V>) -> ::std::rc::Rc<dyn SmeltErasedMap> {
        let entries = self.store.borrow().entries.same_places(|(own, held)| ((key.widen)(own), (value.widen)(held)));
        let mut index = SmeltJsSlotIndex::new();
        for slot in 0..entries.slot_count() { if let Some((own, _)) = entries.get(slot) { index.remember(slot, own.key_hash()); } }
        let mut wide = SmeltJsMap::<SmeltUnknown, SmeltUnknown>::new();
        (wide.id, wide.weak) = (self.id, self.weak);
        *wide.store.borrow_mut() = SmeltJsMapStore { entries, index: SmeltMapIndex::General(index), seen: None };
        let entries: ::std::rc::Rc<dyn SmeltErasedMap> = ::std::rc::Rc::new(wide);
        self.answer_from(SmeltSeenDict { entries: ::std::rc::Rc::clone(&entries), key: key.clone(), value: value.clone()/*@if map_views*/, kept: SmeltKept::new()/*@end*/ });
        entries
    }
}

/// A `Set` as its handles at other types reach it: with erased members.
trait SmeltErasedSet {
    fn smelt_next_position(&self, from: usize) -> usize;
    fn smelt_member_at(&self, position: usize) -> Option<SmeltUnknown>;
    fn len(&self) -> usize;
    fn contains(&self, member: &SmeltUnknown) -> bool;
    fn insert(&self, member: SmeltUnknown) -> bool;
    fn remove(&self, member: &SmeltUnknown) -> bool;
    fn clear(&self);
    //~ The typed set behind it.
    fn typed(&self) -> &dyn ::std::any::Any;
}
impl dyn SmeltErasedSet + '_ {
    fn is_empty(&self) -> bool { self.len() == 0 }
    // @smelt:if slot_walk
    fn smelt_next_slot(&self, from: usize) -> usize { self.smelt_next_position(from) }
    fn smelt_member_in(&self, slot: usize) -> Option<SmeltUnknown> { self.smelt_member_at(slot) }
    // @smelt:end
    fn iter(&self) -> impl Iterator<Item = SmeltUnknown> { let mut from = 0; ::std::iter::from_fn(move || { let at = self.smelt_next_position(from); from = at.checked_add(1)?; self.smelt_member_at(at) }) }
}
/// The set a handle answers from, with the crossing of the handle's own members.
struct SmeltSeenMembers<T> { members: ::std::rc::Rc<dyn SmeltErasedSet>, member: SmeltSeenCrossing<T> }
impl<T> Clone for SmeltSeenMembers<T> { fn clone(&self) -> Self { Self { members: ::std::rc::Rc::clone(&self.members), member: self.member.clone() } } }
impl<T> SmeltSeenMembers<T> {
    fn contains(&self, value: &T) -> bool { self.members.contains(&(self.member.widen)(value)) }
    fn insert(&self, value: &T) -> bool { self.members.insert((self.member.widen)(value)) }
    fn remove(&self, value: &T) -> bool { self.members.remove(&(self.member.widen)(value)) }
    /// Every member, for a walk over all of them.
    fn walked(&self) -> Vec<T> { self.members.iter().filter_map(|member| self.member.walked(&member)).collect() }
    /// The first position from `from` on whose member a walk hands out.
    fn next(&self, from: usize) -> usize { smelt_next_walked(from, |at| self.members.smelt_next_position(at), |at| self.members.smelt_member_at(at).is_some_and(|member| self.member.walked(&member).is_some())) }
}
impl<T> ::std::fmt::Debug for SmeltSeenMembers<T> { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { formatter.write_str("SmeltSeenMembers") } }
/// A set of members `T`, whichever of the runtime's two it is.
trait SmeltSetOf<T>: Sized { fn smelt_over_members(members: ::std::rc::Rc<dyn SmeltErasedSet>, object: (usize, bool), member: SmeltSeenCrossing<T>) -> Self; }
/// A typed set with the crossing of its members.
struct SmeltSeenSet<S, T> { set: S, member: SmeltSeenCrossing<T> }

//~ The two sets of the runtime, which differ in how they find a member.
macro_rules! smelt_seen_set {
    ($set:ident, $store:ident, [$($bound:tt)+]) => {
        impl<T> $set<T> {
            /// What `answer` makes of the set this one answers from, if there is one. Kept
            /// out of the accesses that ask, which are small enough to be compiled into a loop.
            #[inline]
            fn when_seen<R>(&self, answer: impl FnOnce(SmeltSeenMembers<T>) -> R) -> Option<R> { if self.store.borrow().seen.is_some() { self.answer_seen((), answer) } else { None } }
            #[cold]
            #[inline(never)]
            fn answer_seen<R>(&self, held: impl Sized, answer: impl FnOnce(SmeltSeenMembers<T>) -> R) -> Option<R> { drop(held); self.seen_set().map(answer) }
            fn seen_set(&self) -> Option<SmeltSeenMembers<T>> { self.store.borrow().seen.as_deref().cloned() }
        }
        impl<T: $($bound)+ + 'static> SmeltErasedSet for SmeltSeenSet<$set<T>, T> {
            fn smelt_next_position(&self, from: usize) -> usize { if let Some(wide) = self.set.seen_set() { return wide.members.smelt_next_position(from); } self.set.smelt_next_position(from) }
            fn smelt_member_at(&self, position: usize) -> Option<SmeltUnknown> { if let Some(wide) = self.set.seen_set() { return wide.members.smelt_member_at(position); } self.set.smelt_member_at(position).map(|member| (self.member.widen)(&member)) }
            fn len(&self) -> usize { self.set.len() }
            fn contains(&self, member: &SmeltUnknown) -> bool { if let Some(wide) = self.set.seen_set() { return wide.members.contains(member); } self.member.named(member).is_some_and(|member| self.set.contains(&member)) }
            fn insert(&self, member: SmeltUnknown) -> bool {
                if let Some(wide) = self.set.seen_set() { return wide.members.insert(member); }
                if let Some(member) = self.member.hold(&member) { return self.set.insert(member); }
                self.set.widen(&self.member).insert(member)
            }
            fn remove(&self, member: &SmeltUnknown) -> bool { if let Some(wide) = self.set.seen_set() { return wide.members.remove(member); } self.member.named(member).is_some_and(|member| self.set.remove(&member)) }
            fn clear(&self) { self.set.clear(); }
            fn typed(&self) -> &dyn ::std::any::Any { &self.set }
        }
        impl<T: $($bound)+ + 'static> SmeltSetOf<T> for $set<T> { fn smelt_over_members(members: ::std::rc::Rc<dyn SmeltErasedSet>, object: (usize, bool), member: SmeltSeenCrossing<T>) -> Self { Self::smelt_over(members, object, member) } }
        impl<T: $($bound)+ + 'static> $set<T> {
            /// This set as one of other members.
            fn smelt_seen_at<A, S: SmeltSetOf<A>>(self, (widen, narrow): (impl Fn(T) -> SmeltUnknown + 'static, impl Fn(SmeltUnknown) -> T + 'static), seen: SmeltSeenCrossing<A>) -> S { S::smelt_over_members(self.smelt_erased(&SmeltSeenCrossing::new(widen, narrow)), (self.id, Self::smelt_is_weak(&self)), seen) }
            /// The set `members` as one of this type: the very one it is, if it has it.
            fn smelt_over(members: ::std::rc::Rc<dyn SmeltErasedSet>, (id, weak): (usize, bool), member: SmeltSeenCrossing<T>) -> Self {
                if let Some(own) = members.typed().downcast_ref::<Self>() { return own.clone(); }
                let seen = Self::with_id(id).smelt_weak(weak);
                seen.answer_from(SmeltSeenMembers { members, member });
                seen
            }
            /// A new set with the `members` made of those of `seen`.
            fn smelt_copied_over(seen: SmeltSeenMembers<T>, members: impl Iterator<Item = SmeltUnknown>) -> Self { Self::smelt_over(::std::rc::Rc::new(members.collect::<SmeltJsSet<_>>()), (smelt_next_object_id(), false), seen.member) }
            fn answer_from(&self, seen: SmeltSeenMembers<T>) { let mut store = Self::with_id(0).store.borrow().clone(); store.seen = Some(Box::new(seen)); let own = ::std::mem::replace(&mut *self.store.borrow_mut(), store); drop(own); }
            /// This set with erased members.
            fn smelt_erased(&self, member: &SmeltSeenCrossing<T>) -> ::std::rc::Rc<dyn SmeltErasedSet> { self.seen_set().map_or_else(|| ::std::rc::Rc::new(SmeltSeenSet { set: self.clone(), member: member.clone() }) as ::std::rc::Rc<dyn SmeltErasedSet>, |wide| wide.members) }
            /// Move the members, each in its place, to a store that holds any value.
            fn widen(&self, member: &SmeltSeenCrossing<T>) -> ::std::rc::Rc<dyn SmeltErasedSet> {
                let entries = self.store.borrow().entries.same_places(|own| (member.widen)(own));
                let mut index = SmeltJsSlotIndex::new();
                for slot in 0..entries.slot_count() { if let Some(own) = entries.get(slot) { index.remember(slot, own.key_hash()); } }
                let wide = SmeltJsSet::<SmeltUnknown>::with_id(self.id);
                *wide.store.borrow_mut() = SmeltJsSetStore { entries, index: SmeltSetIndex::General(index), seen: None };
                let members: ::std::rc::Rc<dyn SmeltErasedSet> = ::std::rc::Rc::new(wide);
                self.answer_from(SmeltSeenMembers { members: ::std::rc::Rc::clone(&members), member: member.clone() });
                members
            }
        }
    };
}
smelt_seen_set!(SmeltJsSet, SmeltJsSetStore, [SmeltKey + Clone]);
/// The store of untyped members itself.
impl SmeltErasedSet for SmeltJsSet<SmeltUnknown> {
    fn smelt_next_position(&self, from: usize) -> usize { Self::smelt_next_position(self, from) }
    fn smelt_member_at(&self, position: usize) -> Option<SmeltUnknown> { Self::smelt_member_at(self, position) }
    fn len(&self) -> usize { Self::len(self) }
    fn contains(&self, member: &SmeltUnknown) -> bool { Self::contains(self, member) }
    fn insert(&self, member: SmeltUnknown) -> bool { Self::insert(self, member) }
    fn remove(&self, member: &SmeltUnknown) -> bool { Self::remove(self, member) }
    fn clear(&self) { Self::clear(self); }
    fn typed(&self) -> &dyn ::std::any::Any { self }
}
impl<T> SmeltJsSet<T> { const fn smelt_weak(mut self, weak: bool) -> Self { self.weak = weak; self } const fn smelt_is_weak(set: &Self) -> bool { set.weak } }
// @smelt:if prim_set
smelt_seen_set!(SmeltPrimSet, SmeltPrimSetStore, [Clone + ::std::cmp::Eq + ::std::hash::Hash]);
//~ A `WeakSet` holds objects, which are no primitives.
impl<T> SmeltPrimSet<T> { const fn smelt_weak(self, _weak: bool) -> Self { self } const fn smelt_is_weak(_set: &Self) -> bool { false } }
// @smelt:end
// @smelt:item-end
