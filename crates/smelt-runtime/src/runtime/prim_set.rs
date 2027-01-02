// `SmeltPrimSet`: the insertion-ordered `Set` of primitives that needs no erased carrier.

// A source `Set` whose elements can key a Rust hash map: `SmeltPrimSet`.
//
// JavaScript specifies `Set` iteration as INSERTION ORDER, which a bare
// `::std::collections::HashSet` does not have: code that de-duplicates while
// preserving order, one of the commonest JS idioms there is, would silently
// scramble its output.
//
// The shape is the record store's: ordered entries (`SmeltSlots`) plus a hash
// index of their slots for lookup, so `has`/`add`/`delete` stay hashed while iteration,
// `forEach`, spread and `Array.from` answer in source order. Its method set
// and signatures deliberately match `SmeltJsSet`'s (below, under
// `needs_unknown`), so one emitted call text serves either backing.
//
// It exists SEPARATELY from `SmeltJsSet` because that container's membership
// runs every element through `IntoSmeltUnknown` for SameValueZero, which
// pulls the whole erased-value carrier into any program holding a set. For
// `bool`/`i64`/`String` (and optionals/unions of those) SameValueZero IS Rust
// equality, so nothing is lost by hashing the values directly, and pay-for-use
// is kept.
//
// A JS `Set` is a reference value: `const b = a; b.add(x)` adds to `a`, a set
// mutated inside a function is mutated for its caller, and a module-level set
// filled by a function is filled for everyone. So the members live in ONE
// store behind `Rc<RefCell<..>>` and `.clone()` is another handle to it with
// the same `id`, exactly like `SmeltList` and `SmeltJsMap`. A genuine copy —
// `new Set(a)`, Python `set(a)`, the result of set algebra — is a NEW set
// (`fresh_copy`, `FromIterator`) with its own id and buffer.
//
// Members are read by snapshot: `iter()` and the set-algebra helpers answer
// owned members in insertion order (the `SmeltJsMap` shape), because a borrow
// out of the `RefCell` cannot outlive its guard. Iterating a snapshot also
// means a body that adds to the set it iterates cannot invalidate the walk.
// @smelt:item SmeltPrimSetStore when prim_set
#[derive(Debug, Clone)]
pub struct SmeltPrimSetStore<T> {
    entries: SmeltSlots<T>,
    //~ Empty while the members are few: they are then searched from the front.
    index: ::std::collections::HashMap<T, usize>,
    // @smelt:if live_containers
    //~ The set this one answers from in place of its own members (`seen_container.rs`).
    seen: Option<Box<SmeltSeenMembers<T>>>,
    // @smelt:end
}

impl<T: Clone + ::std::cmp::Eq + ::std::hash::Hash> SmeltPrimSetStore<T> {
    // @smelt:if py_object_hash
    //~ Python hashes a value before it compares it, and both may run code of the
    //~ program, or find that the value has no hash: such a set always has its index.
    fn position(&self, value: &T) -> Option<usize> { self.index.get(value).copied() }
    fn append(&mut self, value: T) { self.index.insert(value.clone(), self.entries.slot_count()); self.entries.push(value); }
    // @smelt:else
//=     fn position(&self, value: &T) -> Option<usize> { if self.index.is_empty() { self.entries.find_slot(|member| member == value) } else { self.index.get(value).copied() } }
//=     fn append(&mut self, value: T) {
//=         let slot = self.entries.slot_count();
//=         if slot >= SMELT_SLOT_SCAN_LIMIT && self.index.is_empty() { self.index.reserve(slot + 1); self.index.extend(self.entries.iter().cloned().zip(0..)); }
//=         if !self.index.is_empty() { self.index.insert(value.clone(), slot); }
//=         self.entries.push(value);
//=     }
    // @smelt:end
}

pub struct SmeltPrimSet<T> {
    id: usize,
// @smelt:if py_wide
    store: ::std::rc::Rc<SmeltPyCell<SmeltPrimSetStore<T>>>,
// @smelt:else
//=     store: ::std::rc::Rc<::std::cell::RefCell<SmeltPrimSetStore<T>>>,
// @smelt:end
}

impl<T> SmeltPrimSet<T> {
    //~ The positions of the members, read live (see `SmeltJsMap::smelt_next_position`).
    #[allow(dead_code)]
    #[inline]
    fn smelt_next_position(&self, from: usize) -> usize { /*@if py_wide*/if let Some(wide) = self.wide_set() { return wide.members.smelt_next_position(from); } /*@end*/let found = self.store.borrow().entries.next_position(from); /*@if live_containers*/if found == usize::MAX && let Some(answer) = self.when_seen(|wide| wide.next(from)) { return answer; } /*@end*/found }
    #[allow(dead_code)]
    #[inline]
    fn smelt_member_at(&self, position: usize) -> Option<T> where T: Clone { /*@if py_wide*/if let Some(wide) = self.wide_set() { return wide.members.smelt_member_at(position).map(|member| wide.member.read(&member)); } /*@end*/let found = self.store.borrow().entries.at(position).cloned(); /*@if live_containers*/if found.is_none() && let Some(answer) = self.when_seen(|wide| wide.members.smelt_member_at(position).and_then(|member| wide.member.walked(&member))) { return answer; } /*@end*/found }
    #[allow(dead_code)]
    #[inline]
    fn smelt_entry_at(&self, position: usize) -> Option<(T, T)> where T: Clone { self.smelt_member_at(position).map(|member| (member.clone(), member)) }
    // @smelt:if slot_walk
    //~ The same by slot, for a loop that does not write it (`SmeltSlots::next_slot`).
    #[allow(dead_code)]
    #[inline]
    fn smelt_next_slot(&self, from: usize) -> usize { /*@if py_wide*/if let Some(wide) = self.wide_set() { return wide.members.smelt_next_slot(from); } /*@end*/let found = self.store.borrow().entries.next_slot(from); /*@if live_containers*/if found == usize::MAX && let Some(answer) = self.when_seen(|wide| wide.next(from)) { return answer; } /*@end*/found }
    #[allow(dead_code)]
    #[inline]
    fn smelt_member_in(&self, slot: usize) -> Option<T> where T: Clone { /*@if py_wide*/if let Some(wide) = self.wide_set() { return wide.members.smelt_member_in(slot).map(|member| wide.member.read(&member)); } /*@end*/let found = self.store.borrow().entries.get(slot).cloned(); /*@if live_containers*/if found.is_none() && let Some(answer) = self.when_seen(|wide| wide.members.smelt_member_in(slot).and_then(|member| wide.member.walked(&member))) { return answer; } /*@end*/found }
    #[allow(dead_code)]
    #[inline]
    fn smelt_entry_in(&self, slot: usize) -> Option<(T, T)> where T: Clone { self.smelt_member_in(slot).map(|member| (member.clone(), member)) }
    // @smelt:end
    fn new() -> Self { Self::with_id(smelt_next_object_id()) }
// @smelt:if py_wide
    fn with_id(id: usize) -> Self { Self { id, store: ::std::rc::Rc::new(SmeltPyCell::new(SmeltPrimSetStore { entries: SmeltSlots::new(), index: ::std::collections::HashMap::new()/*@if live_containers*/, seen: None/*@end*/ })) } }
// @smelt:else
//=     fn with_id(id: usize) -> Self { Self { id, store: ::std::rc::Rc::new(::std::cell::RefCell::new(SmeltPrimSetStore { entries: SmeltSlots::new(), index: ::std::collections::HashMap::new()/*@if live_containers*/, seen: None/*@end*/ })) } }
// @smelt:end
    fn len(&self) -> usize { /*@if py_wide*/if let Some(wide) = self.wide_set() { return wide.members.len(); } /*@end*/let found = self.store.borrow().entries.len(); /*@if live_containers*/if found == 0 && let Some(answer) = self.when_seen(|wide| wide.members.len()) { return answer; } /*@end*/found }
    fn is_empty(&self) -> bool { /*@if py_wide*/if let Some(wide) = self.wide_set() { return wide.members.is_empty(); } /*@end*/let found = self.store.borrow().entries.is_empty(); /*@if live_containers*/if found && let Some(answer) = self.when_seen(|wide| wide.members.is_empty()) { return answer; } /*@end*/found }
}

impl<T: Clone + ::std::cmp::Eq + ::std::hash::Hash> SmeltPrimSet<T> {
    //~ A NEW set with the same members in the same order: its own id and its
    //~ own store, so later writes to either set leave the other unchanged.
// @smelt:if py_wide
    fn fresh_copy(&self) -> Self where T: 'static { /*@if live_containers*/if let Some(seen) = self.seen_set() { let members = ::std::rc::Rc::clone(&seen.members); return Self::smelt_copied_over(seen, members.iter()); } /*@end*/Self { id: smelt_next_object_id(), store: ::std::rc::Rc::new(SmeltPyCell::new(self.store.borrow().clone())) } }
// @smelt:else
//=     fn fresh_copy(&self) -> Self where T: 'static { /*@if live_containers*/if let Some(seen) = self.seen_set() { let members = ::std::rc::Rc::clone(&seen.members); return Self::smelt_copied_over(seen, members.iter()); } /*@end*/Self { id: smelt_next_object_id(), store: ::std::rc::Rc::new(::std::cell::RefCell::new(self.store.borrow().clone())) } }
// @smelt:end
    //~ The members, in insertion order, as an owned snapshot.
    fn iter(&self) -> ::std::vec::IntoIter<T> { /*@if live_containers*/if let Some(answer) = self.when_seen(|wide| wide.walked().into_iter()) { return answer; } /*@end*/self.store.borrow().entries.to_vec().into_iter() }
    fn contains(&self, value: &T) -> bool { /*@if py_wide*/if let Some(wide) = self.wide_set() { return wide.contains(value); } /*@end*/let store = self.store.borrow(); /*@if live_containers*/if store.seen.is_some() { let own = value.clone(); return self.answer_seen(store, move |wide| wide.contains(&own)).unwrap_or(false); } /*@end*/store.position(value).is_some() }
    //~ `add` on an element already present is a no-op in JS, and in
    //~ particular does NOT move it to the end of the iteration order.
    fn insert(&self, value: T) -> bool { /*@if py_wide*/if let Some(wide) = self.wide_set() { return wide.insert(&value); } /*@end*/let mut store = self.store.borrow_mut(); if store.position(&value).is_some() { return false; } /*@if live_containers*/if store.seen.is_some() { drop(store); return self.when_seen(|wide| wide.insert(&value)).unwrap_or(false); } /*@end*/store.append(value); true }
    fn remove(&self, value: &T) -> bool { /*@if py_wide*/if let Some(wide) = self.wide_set() { return wide.remove(value); } /*@end*/let mut store = self.store.borrow_mut(); let Some(slot) = store.position(value) else { /*@if live_containers*/if store.seen.is_some() { drop(store); return self.when_seen(|wide| wide.remove(value)).unwrap_or(false); } /*@end*/return false; }; store.index.remove(value); let (_removed, moves) = store.entries.take(slot); if !moves.is_none() { for slot in store.index.values_mut() { *slot = moves.of(*slot); } } true }
    fn clear(&self) { /*@if py_wide*/if let Some(wide) = self.wide_set() { let mut held = wide.members; return held.clear(); } /*@end*//*@if live_containers*/if let Some(answer) = self.when_seen(|wide| wide.members.clear()) { return answer; } /*@end*/let mut store = self.store.borrow_mut(); store.entries.clear(); store.index.clear(); }
    fn extend<I: IntoIterator<Item = T>>(&self, iter: I) { for value in iter { self.insert(value); } }
    fn is_disjoint(&self, other: &Self) -> bool { self.iter().all(|value| !other.contains(&value)) }
    fn is_subset(&self, other: &Self) -> bool { self.iter().all(|value| other.contains(&value)) }
    fn is_superset(&self, other: &Self) -> bool { other.is_subset(self) }
    //~ The set-algebra helpers answer owned members in insertion order,
    //~ matching `SmeltJsSet`'s signatures and ordering.
    fn union(&self, other: &Self) -> ::std::vec::IntoIter<T> { let mut out = self.iter().collect::<Vec<_>>(); out.extend(other.iter().filter(|value| !self.contains(value))); out.into_iter() }
    fn intersection(&self, other: &Self) -> ::std::vec::IntoIter<T> { self.iter().filter(|value| other.contains(value)).collect::<Vec<_>>().into_iter() }
    fn difference(&self, other: &Self) -> ::std::vec::IntoIter<T> { self.iter().filter(|value| !other.contains(value)).collect::<Vec<_>>().into_iter() }
    fn symmetric_difference(&self, other: &Self) -> ::std::vec::IntoIter<T> { let mut out = self.iter().filter(|value| !other.contains(value)).collect::<Vec<_>>(); out.extend(other.iter().filter(|value| !self.contains(value))); out.into_iter() }
}

impl<T> Clone for SmeltPrimSet<T> { fn clone(&self) -> Self { Self { id: self.id, store: self.store.clone() } } }
impl<T: ::std::fmt::Debug> ::std::fmt::Debug for SmeltPrimSet<T> { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { formatter.debug_struct("SmeltPrimSet").field("id", &self.id).field("entries", &self.store.borrow().entries).finish() } }
impl<T> Default for SmeltPrimSet<T> { fn default() -> Self { Self::new() } }
impl<T: Clone + ::std::cmp::Eq + ::std::hash::Hash, const N: usize> From<[T; N]> for SmeltPrimSet<T> { fn from(values: [T; N]) -> Self { values.into_iter().collect() } }
impl<T: Clone + ::std::cmp::Eq + ::std::hash::Hash> ::std::iter::FromIterator<T> for SmeltPrimSet<T> { fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self { let mut set = Self::new(); set.extend(iter); set } }
impl<T: Clone> IntoIterator for SmeltPrimSet<T> { type Item = T; type IntoIter = ::std::vec::IntoIter<T>; fn into_iter(self) -> Self::IntoIter { /*@if live_containers*/if let Some(answer) = self.when_seen(|wide| wide.walked().into_iter()) { return answer; } /*@end*/match ::std::rc::Rc::try_unwrap(self.store) { Ok(store) => store.into_inner().entries.into_vec().into_iter(), Err(store) => store.borrow().entries.to_vec().into_iter() } } }
impl<T: Clone> IntoIterator for &SmeltPrimSet<T> { type Item = T; type IntoIter = ::std::vec::IntoIter<T>; fn into_iter(self) -> Self::IntoIter { /*@if live_containers*/if let Some(answer) = self.when_seen(|wide| wide.walked().into_iter()) { return answer; } /*@end*/self.store.borrow().entries.to_vec().into_iter() } }
//~ Two sets are equal when they hold the same members, as JS structural
//~ comparison helpers (`isEqual`) expect; `===` identity is answered by
//~ the `id` field through `reference_identity_expr`, not by this impl.
impl<T: Clone + ::std::cmp::Eq + ::std::hash::Hash> PartialEq for SmeltPrimSet<T> { fn eq(&self, other: &Self) -> bool { /*@if py_wide*/if let Some(crossing) = self.wide_set().or_else(|| other.wide_set()).map(|wide| wide.member) { return self.wide_members(crossing) == other.wide_members(crossing); } /*@end*/self.len() == other.len() && self.iter().all(|value| other.contains(&value)) } }

// @smelt:item-end

// @smelt:item impl_SmeltKey_for_SmeltPrimSet when prim_set & js_keyed
//~ As a member of another set, or a key, a set is the object it is.
impl<T> SmeltKey for SmeltPrimSet<T> { fn same_key(&self, other: &Self) -> bool { self.id == other.id } fn key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(&self.id)) } /*@if py_unhashable_containers*/fn checked_hash(&self) -> Result<Option<u64>, [&'static str; 2]> { Err(["set", "set"]) } /*@end*/}
// @smelt:item-end

// @smelt:item impl_SmeltFromUnknown_for_SmeltPrimSet_T when prim_set & unknown
//~ A Set erases to the same `__smelt_set` marker as `SmeltJsSet`: an erased value
//~ must still be a Set to `instanceof`, `toString`, inspection and snapshots.
impl<T: IntoSmeltUnknown + Clone> IntoSmeltUnknown for SmeltPrimSet<T> { /*@if nested_containers*/fn smelt_element_erasure(slot: &mut dyn ::std::any::Any) where Self: Sized + 'static { if let Some(slot) = slot.downcast_mut::<Option<SmeltErasure<T>>>() { *slot = Some(SmeltErasure::of()); } } /*@end*/fn into_smelt_unknown(self) -> SmeltUnknown { self.into_smelt_unknown_with(&T::into_smelt_unknown) } }

impl<T: Clone> SmeltPrimSet<T> {
    //~ The erased `__smelt_set` marker object, each member erased by `erase`
    //~ (see `SmeltJsMap::into_smelt_unknown_with`).
    fn into_smelt_unknown_with(self, erase: &dyn Fn(T) -> SmeltUnknown) -> SmeltUnknown { /*@if live_containers*/if let Some(answer) = self.when_seen(|wide| smelt_erased_set_object(self.id, false, &*wide.members)) { return answer; } /*@end*/let id = self.id; let members = self.into_iter().map(erase).collect::<Vec<_>>(); let object = Vec::from([("__smelt_set".to_owned(), SmeltUnknown::Array(SmeltArray::with_id(smelt_next_object_id(), members)))]); SmeltUnknown::Object(SmeltObject::with_id(id, object)) }
}
/// Recover a primitive `Set` from its erased array, or a `SmeltJsSet` marker.
impl<T: SmeltFromUnknown /*@if shared_erasure*/+ SmeltSharedErasure /*@end*/+ Clone + ::std::cmp::Eq + ::std::hash::Hash + 'static> SmeltFromUnknown for SmeltPrimSet<T> { /*@if nested_containers & live_containers*/fn smelt_into_shared_unknown(self) -> SmeltUnknown where Self: IntoSmeltUnknown + Sized { self.smelt_share(SmeltErasure::of()) } fn smelt_share(self, erasure: SmeltErasure<Self>) -> SmeltUnknown { match erasure.held::<SmeltErasure<T>>() { Some(held) => self.into_live_smelt_unknown_with(held.value), None => (erasure.value)(self) } } /*@end*/fn smelt_from_unknown(value: SmeltUnknown) -> Self { /*@if py_value*/let value = match smelt_py_carried::<Self>(value) { Ok(carried) => return carried, Err(other) => other }; /*@end*/let members = match smelt_not_null(value, "Set") { SmeltUnknown::Array(members) => members, SmeltUnknown::Object(object) => { /*@if live_containers*/if let Some(members) = smelt_live_container_seen(&object) { return Self::smelt_over(members, (object.id, false), SmeltSeenCrossing::of()); } /*@end*/match object.get("__smelt_set") { Some(SmeltUnknown::Array(members)) => members, _ => return Self::default() } }, _ => return Self::default() }; members.into_vec().into_iter().map(T::smelt_from_unknown).collect() } }

// @smelt:item-end
