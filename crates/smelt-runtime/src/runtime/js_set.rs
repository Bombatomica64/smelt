// `SmeltJsSet`: JavaScript `Set` over erased members.

// JS `Set` container with SameValueZero membership and insertion order.
//
// Rust `HashSet` demands `Eq + Hash`, which is impossible for `f64`,
// generated unions, and generic type parameters, and is the wrong
// equality besides: JavaScript `Set` compares objects/functions by
// reference identity and treats `NaN` as equal to itself. Rather than
// require a per-element `Eq + Hash`, membership projects each element
// through its `IntoSmeltUnknown` erasure and compares the resulting
// runtime values with `SmeltJsKeyEq::same_js_key` (the same erased-key
// projection `SmeltJsMap` uses for keys). This makes one uniform,
// JS-correct container work for every element type that can be erased.
// Elements are stored in insertion order (`SmeltSlots`), like a real JS
// `Set`'s.
// Carries a stable object `id` — exactly like `SmeltJsMap` — so the
// identity a `Set` value has in JavaScript survives the erasure
// round-trip: when the set crosses a dynamic boundary
// (`IntoSmeltUnknown`) it becomes a marker-bearing `SmeltUnknown::Object`
// stamped with `__smelt_set` and its `id`, and un-erasing
// (`SmeltFromUnknown`) restores that same `id`. The marker is what lets
// `smelt_object_to_string_tag` report `[object Set]` and the
// `isSet`/`isEqualWith` runtime probes recognize the value once it is
// erased — a plain `SmeltUnknown::Array` cannot carry Set identity, which
// is why the marker boundary exists.
// Membership uses a bitmap for dense integer inputs. Otherwise it uses
// a hash index keyed by `smelt_js_member_hash_key` — a hash of
// the member's erased runtime value that is consistent with
// `same_js_key`, i.e. two members that compare SameValueZero-equal always
// land in the same bucket (see that function for the per-variant argument).
// Without it `insert` was `contains` + `push`, so building an n-member set
// — what `uniq`/`difference`/`intersection` do on every call — cost
// O(n^2) erasures. The index only narrows which slots a comparison has to look at, and the
// surviving candidates are still confirmed with `same_member`, so a hash
// collision costs a comparison and never changes an answer.
// `unhashed` holds the slots of members that have no hashable identity —
// erased functions, whose `same_js_key` arm resolves through a mutable
// function-identity registry (`smelt_link_function_identity_key`) that can
// be rewritten after a member is inserted, which would leave a stored hash
// stale. Those members keep the linear scan.
//
// Members and index live in one store behind `Rc<RefCell<..>>`, and
// `.clone()` is another handle to the same set (same `id`): a JS `Set` is a
// reference value, so `const b = a; b.add(x)` adds to `a`, and a captured or
// module-level set that a function fills is filled for its caller. A genuine
// copy (`new Set(a)`, set algebra) is a NEW set with its own id and store
// (`fresh_copy`, `FromIterator`). This is `SmeltJsMap`'s treatment, and the
// same as `SmeltPrimSet`'s; see that type for the copy-on-write store this
// replaced and the writes it lost. Members are read by owned snapshot
// (`iter()`, the set-algebra helpers), because a borrow out of the `RefCell`
// cannot outlive its guard.
// @smelt:item SmeltJsSet when js_keyed
//~ How a `Set` tests membership: SameValueZero between two members, the
//~ hash-index key consistent with it, and an optional lossless integer key.
//~ A value that erases (`IntoSmeltUnknown`) tests through its erasure's
//~ overridable member methods, as it always has. A typed function
//~ (`Rc<dyn Fn(..)>`) is a member by reference identity, the identity typed
//~ `===` compares (`Rc::ptr_eq`), with no erasure: JavaScript's `Set` holds a
//~ function as the object it is.
pub trait SmeltJsMember: Clone {
    fn js_same_member(&self, other: &Self) -> bool;
    fn js_member_hash_key(&self) -> Option<u64>;
    fn js_member_integer_key(&self) -> Option<i32> { None }
}
// @smelt:if unknown
impl<T: Clone + IntoSmeltUnknown> SmeltJsMember for T {
    fn js_same_member(&self, other: &Self) -> bool { self.smelt_same_member(other) }
// @smelt:if py_unhashable
    fn js_member_hash_key(&self) -> Option<u64> { self.py_member_hash().unwrap_or_else(|[name, part]| smelt_panic_throw(smelt_py_unusable(name, "a set element", part))) }
// @smelt:else
//=     fn js_member_hash_key(&self) -> Option<u64> { self.smelt_member_hash_key() }
// @smelt:end
    fn js_member_integer_key(&self) -> Option<i32> { self.smelt_integer_key() }
}
// @smelt:end
// @smelt:if function_identity
impl<F: ?Sized + 'static> SmeltJsMember for ::std::rc::Rc<F> {
    fn js_same_member(&self, other: &Self) -> bool { smelt_same_function_identity(self, other) }
    fn js_member_hash_key(&self) -> Option<u64> { Some(smelt_js_hash_one(&smelt_canonical_function_identity(self).key())) }
}
// @smelt:end
pub struct SmeltJsSet<T> {
    id: usize,
    //~ Whether this is a `WeakSet` (see `SmeltJsMap::weak`): an instance of
    //~ `WeakSet`, never of `Set`, erased under `__smelt_weakset`.
    weak: bool,
// @smelt:if py_wide
    store: ::std::rc::Rc<SmeltPyCell<SmeltJsSetStore<T>>>,
// @smelt:else
//=     store: ::std::rc::Rc<::std::cell::RefCell<SmeltJsSetStore<T>>>,
// @smelt:end
}

//~ A hash index over the slots of an insertion-ordered container.
//~
//~ Shared by `SmeltJsSet` (its members) and `SmeltJsMap` (its keys): both keep
//~ their entries in insertion order (`SmeltSlots`), and both
//~ use this to narrow a lookup to the slots whose entry hashes the same instead
//~ of scanning every one. The bookkeeping is identical for either container
//~ because it only ever handles slot numbers, never the entries themselves.
//~ `unhashed` holds the slots of entries with no stable hashable identity —
//~ erased functions, whose identity resolves through a registry a later
//~ `smelt_link_function_identity_key` call can rewrite, so a hash taken at
//~ insert time is not guaranteed to stay valid. Those keep the linear scan,
//~ which cannot go stale.
//~ The index is keyed by a value that has ALREADY been hashed:
//~ `SmeltJsKeyEq::js_key_hash` runs the key through `SmeltFieldHasher`,
//~ whose `finish` applies a splitmix64 finalizer, so the `u64` handed to
//~ the index has full avalanche in every bit. Hashing it a second time
//~ inside the index map would buy no distribution and cost a whole extra
//~ hash round on the hottest path a `groupBy`/`countBy`/`Set` has --
//~ `SmeltJsMapStore::position` and `smelt_js_member_hash_key` together were
//~ 31% of es-toolkit's `group_by`. `SmeltPreHashedHasher` therefore passes
//~ the key straight through.
#[derive(Default, Clone, Copy)]
pub struct SmeltPreHashedHasher(u64);

impl ::std::hash::Hasher for SmeltPreHashedHasher {
    fn finish(&self) -> u64 { self.0 }
    fn write_u64(&mut self, value: u64) { self.0 = value; }
    //~ Only `write_u64` is ever called: the map below is keyed by `u64` and
    //~ `<u64 as Hash>::hash` calls exactly that. The byte path is unreachable
    //~ for this map, but a `Hasher` impl must supply it, so fold the bytes the
    //~ same way `SmeltFieldHasher` does rather than leaving a silent no-op that
    //~ would collide everything if the key type ever changed.
    fn write(&mut self, bytes: &[u8]) {
        let mut hasher = SmeltFieldHasher(self.0);
        ::std::hash::Hasher::write(&mut hasher, bytes);
        self.0 = ::std::hash::Hasher::finish(&hasher);
    }
}

/// A map keyed by an already-hashed `u64`, which is passed through unmixed.
pub type SmeltPreHashedMap<V> = ::std::collections::HashMap<u64, V, ::std::hash::BuildHasherDefault<SmeltPreHashedHasher>>;

//~ The overwhelming majority of hash keys index exactly ONE slot: a
//~ `groupBy` over n distinct keys has n buckets of one entry each until a
//~ genuine hash collision, and duplicate JavaScript keys cannot coexist in
//~ a Map at all. A `Vec<usize>` per bucket therefore charged one heap
//~ allocation per distinct key for a single `usize`, on the very path this
//~ container exists to make fast. `SmeltSlotList` stores that lone slot
//~ inline and only allocates once a bucket actually holds two.
#[derive(Clone, Debug)]
enum SmeltSlotList {
    One(usize),
    Many(Vec<usize>),
}

impl SmeltSlotList {
    //~ The slots in this bucket, in insertion order.
    fn slots(&self) -> &[usize] { match self { Self::One(slot) => ::std::slice::from_ref(slot), Self::Many(slots) => slots.as_slice() } }
    fn slots_mut(&mut self) -> &mut [usize] { match self { Self::One(slot) => ::std::slice::from_mut(slot), Self::Many(slots) => slots.as_mut_slice() } }
    //~ Append `slot`, promoting a one-slot bucket to an allocated one.
    fn push(&mut self, slot: usize) { match self { Self::One(first) => *self = Self::Many(::std::vec![*first, slot]), Self::Many(slots) => slots.push(slot) } }
    //~ Drop `removed`. Returns whether the bucket is now empty and should be
    //~ dropped.
    fn forget(&mut self, removed: usize) -> bool {
        match self {
            Self::One(slot) => *slot == removed,
            Self::Many(slots) => {
                slots.retain(|existing| *existing != removed);
                //~ Demote back to the inline form so a bucket that collided once does not
                //~ keep its allocation for the rest of the container's life.
                match slots.len() { 0 => true, 1 => { *self = Self::One(slots[0]); false }, _ => false }
            }
        }
    }
}

#[derive(Clone, Debug)]
struct SmeltJsSlotIndex {
    hashed: SmeltPreHashedMap<SmeltSlotList>,
    unhashed: Vec<usize>,
}

impl SmeltJsSlotIndex {
    fn new() -> Self { Self { hashed: SmeltPreHashedMap::default(), unhashed: Vec::new() } }
    //~ Index the freshly pushed slot `slot` under its entry's hash key.
    fn remember(&mut self, slot: usize, key: Option<u64>) { match key { Some(key) => match self.hashed.entry(key) { ::std::collections::hash_map::Entry::Occupied(mut bucket) => bucket.get_mut().push(slot), ::std::collections::hash_map::Entry::Vacant(bucket) => { bucket.insert(SmeltSlotList::One(slot)); } }, None => self.unhashed.push(slot) } }
    //~ Drop `slot`, whose entry has the hash key `key`, from the index.
    fn forget(&mut self, slot: usize, key: Option<u64>) { match key { Some(key) => if let ::std::collections::hash_map::Entry::Occupied(mut bucket) = self.hashed.entry(key) && bucket.get_mut().forget(slot) { bucket.remove(); }, None => self.unhashed.retain(|existing| *existing != slot) } }
    //~ Follow the entries to the slots a removal moved them to.
    fn renumber(&mut self, moves: &SmeltSlotMoves) { if !moves.is_none() { for slot in self.hashed.values_mut().flat_map(SmeltSlotList::slots_mut).chain(&mut self.unhashed) { *slot = moves.of(*slot); } } }
    //~ The slots that may hold an entry with hash key `key`.
    fn slots(&self, key: Option<u64>) -> &[usize] { match key { Some(key) => self.hashed.get(&key).map_or(&[], SmeltSlotList::slots), None => self.unhashed.as_slice() } }
}

//~ A bulk construction can see the entire domain. For consecutive or
//~ duplicate-heavy integer keys a bitmap answers membership directly.
//~ Entries still hold the original T values in first-appearance order.
#[derive(Clone, Debug)]
enum SmeltSetIndex {
    General(SmeltJsSlotIndex),
    Dense { first: i32, words: Vec<u64> },
}

/// The members of a `SmeltJsSet` plus the membership index over them.
#[derive(Clone, Debug)]
struct SmeltJsSetStore<T> {
    entries: SmeltSlots<T>,
    index: SmeltSetIndex,
    // @smelt:if live_containers
    //~ The set this one answers from in place of its own members (`seen_container.rs`).
    seen: Option<Box<SmeltSeenMembers<T>>>,
    // @smelt:end
}

impl<T> SmeltJsSetStore<T> {
    fn new() -> Self { Self { entries: SmeltSlots::new(), index: SmeltSetIndex::General(SmeltJsSlotIndex::new())/*@if live_containers*/, seen: None/*@end*/ } }
}

impl<T: SmeltJsMember> SmeltJsSetStore<T> {
    //~ Never size an allocation from the magnitude of an input number.
    //~ The inclusive span must fit within the input length, even when the
    //~ endpoints have opposite signs. abs_diff cannot overflow at i32::MIN.
    fn dense(items: &[T]) -> Option<Self> {
        let first = items.first()?.js_member_integer_key()?;
        let (mut low, mut high) = (first, first);
        for item in items {
            let key = item.js_member_integer_key()?;
            low = low.min(key);
            high = high.max(key);
            if low.abs_diff(high) as usize >= items.len() { return None; }
        }
        let mut words = vec![0_u64; low.abs_diff(high) as usize / 64 + 1];
        let mut entries = Vec::new();
        for item in items {
            let offset = low.abs_diff(item.js_member_integer_key()?) as usize;
            let word = &mut words[offset / 64];
            let bit = 1_u64 << (offset % 64);
            if *word & bit == 0 {
                *word |= bit;
                entries.push(item.clone());
            }
        }
        Some(Self { entries: SmeltSlots::from(entries), index: SmeltSetIndex::Dense { first: low, words }/*@if live_containers*/, seen: None/*@end*/ })
    }

    //~ Once membership has ruled out a duplicate, keep the bitmap for
    //~ incremental integer inserts too. Bound growth by cardinality, never
    //~ by the magnitude of an isolated key. A large gap or a lower key switches
    //~ to the ordinary index instead of shifting or extending a sparse range.
    fn try_append_dense(&mut self, value: &T) -> bool {
        if self.entries.is_empty() {
            let Some(first) = value.js_member_integer_key() else { return false };
            self.index = SmeltSetIndex::Dense { first, words: vec![1] };
            return true;
        }
        let SmeltSetIndex::Dense { first, words } = &mut self.index else { return false };
        let Some(key) = value.js_member_integer_key() else { return false };
        let offset = first.abs_diff(key) as usize;
        //~ Allow one missing key per member. Divide before comparing so
        //~ even the full i32 span fits on a 32-bit host.
        if key < *first || offset / 2 > self.entries.len() { return false; }
        if offset / 64 >= words.len() { words.resize(offset / 64 + 1, 0); }
        words[offset / 64] |= 1_u64 << (offset % 64);
        true
    }

    //~ A deletion needs slot numbers. So does insertion outside the bitmap.
    fn writable_index(&mut self) -> &mut SmeltJsSlotIndex {
        if matches!(self.index, SmeltSetIndex::Dense { .. }) {
            let mut index = SmeltJsSlotIndex::new();
            for (slot, item) in self.entries.iter().enumerate() {
                index.remember(slot, item.js_member_hash_key());
            }
            self.index = SmeltSetIndex::General(index);
        }
        let SmeltSetIndex::General(index) = &mut self.index else { unreachable!("converted above") };
        index
    }

    fn contains(&self, value: &T, hash: impl FnOnce() -> Option<u64>) -> bool {
        match &self.index {
            SmeltSetIndex::General(index) => index.slots(hash()).iter().any(|slot| self.entries.get(*slot).is_some_and(|member| member.js_same_member(value))),
            SmeltSetIndex::Dense { first, words } => {
                let Some(key) = value.js_member_integer_key() else { return false };
                if key < *first { return false; }
                let offset = first.abs_diff(key) as usize;
                words.get(offset / 64).is_some_and(|word| word & (1_u64 << (offset % 64)) != 0)
            }
        }
    }

    //~ The slot of the member `value`.
    fn position(&self, value: &T, hash: Option<u64>) -> Option<usize> {
        match &self.index {
            SmeltSetIndex::General(index) => index.slots(hash).iter().copied().find(|slot| self.entries.get(*slot).is_some_and(|member| member.js_same_member(value))),
            //~ The bitmap knows no slots, and the delete that asks turns it into
            //~ an index. Scan only on a hit.
            SmeltSetIndex::Dense { .. } => self.contains(value, || hash).then(|| self.entries.find_slot(|item| item.js_same_member(value))).flatten(),
        }
    }
}

//~ Hand-written `Clone`: the derive would demand `T: Clone` even though
//~ sharing the store needs nothing of `T`.
impl<T> Clone for SmeltJsSet<T> { fn clone(&self) -> Self { Self { id: self.id, weak: self.weak, store: self.store.clone() } } }
//~ Hand-written `Debug` so the store stays invisible and the rendering keeps
//~ reading `SmeltJsSet { id: 1, entries: [..] }`, as it did when the members
//~ were an inline field.
impl<T: ::std::fmt::Debug> ::std::fmt::Debug for SmeltJsSet<T> { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { let mut smelt_debug = formatter.debug_struct("SmeltJsSet"); smelt_debug.field("id", &self.id); if self.weak { smelt_debug.field("weak", &self.weak); } smelt_debug.field("entries", &self.store.borrow().entries).finish() } }

impl<T> SmeltJsSet<T> {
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
    //~ Build an empty set that keeps a caller-supplied JavaScript object identity.
// @smelt:if py_wide
    fn with_id(id: usize) -> Self { Self { id, weak: false, store: ::std::rc::Rc::new(SmeltPyCell::new(SmeltJsSetStore::new())) } }
// @smelt:else
//=     fn with_id(id: usize) -> Self { Self { id, weak: false, store: ::std::rc::Rc::new(::std::cell::RefCell::new(SmeltJsSetStore::new())) } }
// @smelt:end
    //~ This set as a `WeakSet` (`new WeakSet()`), set once at construction.
    #[allow(dead_code)]
    const fn into_weak(mut self) -> Self { self.weak = true; self }
    //~ Whether this is a `WeakSet` rather than a `Set` (`instanceof`).
    #[allow(dead_code)]
    const fn is_weak(&self) -> bool { self.weak }
    //~ Drop every member, in the shared store: every handle sees the set empty.
    //~ Needs no `T: Clone` and never copies the members it is about to drop.
    fn clear(&self) { /*@if py_wide*/if let Some(wide) = self.wide_set() { let mut held = wide.members; return held.clear(); } /*@end*//*@if live_containers*/if let Some(answer) = self.when_seen(|wide| wide.members.clear()) { return answer; } /*@end*/let mut store = self.store.borrow_mut(); store.entries.clear(); store.index = SmeltSetIndex::General(SmeltJsSlotIndex::new()); }
    fn len(&self) -> usize { /*@if py_wide*/if let Some(wide) = self.wide_set() { return wide.members.len(); } /*@end*/let found = self.store.borrow().entries.len(); /*@if live_containers*/if found == 0 && let Some(answer) = self.when_seen(|wide| wide.members.len()) { return answer; } /*@end*/found }
    fn is_empty(&self) -> bool { /*@if py_wide*/if let Some(wide) = self.wide_set() { return wide.members.is_empty(); } /*@end*/let found = self.store.borrow().entries.is_empty(); /*@if live_containers*/if found && let Some(answer) = self.when_seen(|wide| wide.members.is_empty()) { return answer; } /*@end*/found }
}

impl<T: SmeltJsMember> SmeltJsSet<T> {
    //~ The hash-index key of `value`, or `None` when it has no hashable identity.
    fn member_key(value: &T) -> Option<u64> { value.js_member_hash_key() }
    //~ A NEW set with the same members in the same order: its own id and its
    //~ own store, so later writes to either set leave the other unchanged.
// @smelt:if py_wide
    fn fresh_copy(&self) -> Self where T: 'static { /*@if live_containers*/if let Some(seen) = self.seen_set() { let members = ::std::rc::Rc::clone(&seen.members); return Self::smelt_copied_over(seen, members.iter()); } /*@end*/Self { id: smelt_next_object_id(), weak: false, store: ::std::rc::Rc::new(SmeltPyCell::new(self.store.borrow().clone())) } }
// @smelt:else
//=     fn fresh_copy(&self) -> Self where T: 'static { /*@if live_containers*/if let Some(seen) = self.seen_set() { let members = ::std::rc::Rc::clone(&seen.members); return Self::smelt_copied_over(seen, members.iter()); } /*@end*/Self { id: smelt_next_object_id(), weak: false, store: ::std::rc::Rc::new(::std::cell::RefCell::new(self.store.borrow().clone())) } }
// @smelt:end
    //~ Borrow a list once. A sparse, mixed or non-integer list keeps
    //~ the ordinary SameValueZero path, including function identity.
    #[allow(dead_code)]
    fn from_slice(items: &[T]) -> Self {
        let Some(store) = SmeltJsSetStore::dense(items) else { return items.iter().cloned().collect() };
// @smelt:if py_wide
        Self { id: smelt_next_object_id(), weak: false, store: ::std::rc::Rc::new(SmeltPyCell::new(store)) }
// @smelt:else
//=         Self { id: smelt_next_object_id(), weak: false, store: ::std::rc::Rc::new(::std::cell::RefCell::new(store)) }
// @smelt:end
    }
    fn contains(&self, value: &T) -> bool { /*@if py_wide*/if let Some(wide) = self.wide_set() { return wide.contains(value); } /*@end*/let store = self.store.borrow(); /*@if live_containers*/if matches!(store.index, SmeltSetIndex::General(_)) && store.seen.is_some() { let own = value.clone(); return self.answer_seen(store, move |wide| wide.contains(&own)).unwrap_or(false); } /*@end*/store.contains(value, || Self::member_key(value)) }
    fn insert(&self, value: T) -> bool {
        // @smelt:if py_wide
        if let Some(wide) = self.wide_set() { return wide.insert(&value); }
        // @smelt:end
        let mut key = None;
        if self.store.borrow().contains(&value, || *key.insert(Self::member_key(&value))) { return false; }
        let mut store = self.store.borrow_mut();
        // @smelt:if live_containers
        if store.seen.is_some() { drop(store); return self.when_seen(|wide| wide.insert(&value)).unwrap_or(false); }
        // @smelt:end
        if !store.try_append_dense(&value) {
            let slot = store.entries.slot_count();
            store.writable_index().remember(slot, key.unwrap_or_else(|| Self::member_key(&value)));
        }
        store.entries.push(value);
        true
    }
    fn remove(&self, value: &T) -> bool {
        // @smelt:if py_wide
        if let Some(wide) = self.wide_set() { return wide.remove(value); }
        // @smelt:end
        // @smelt:if live_containers
        if let Some(answer) = self.when_seen(|wide| wide.remove(value)) { return answer; }
        // @smelt:end
        let key = Self::member_key(value);
        let Some(slot) = self.store.borrow().position(value, key) else { return false };
        let mut store = self.store.borrow_mut();
        store.writable_index().forget(slot, key);
        let (_removed, moves) = store.entries.take(slot);
        store.writable_index().renumber(&moves);
        true
    }
    //~ The members, in insertion order, as an owned snapshot.
    fn iter(&self) -> ::std::vec::IntoIter<T> { /*@if live_containers*/if let Some(answer) = self.when_seen(|wide| wide.held().into_iter()) { return answer; } /*@end*/self.store.borrow().entries.to_vec().into_iter() }
    fn extend<I: IntoIterator<Item = T>>(&self, iter: I) { for value in iter { self.insert(value); } }
    fn is_disjoint(&self, other: &Self) -> bool { self.iter().all(|value| !other.contains(&value)) }
    fn is_subset(&self, other: &Self) -> bool { self.iter().all(|value| other.contains(&value)) }
    fn is_superset(&self, other: &Self) -> bool { other.is_subset(self) }
    fn union(&self, other: &Self) -> ::std::vec::IntoIter<T> { let mut out = self.iter().collect::<Vec<_>>(); out.extend(other.iter().filter(|value| !self.contains(value))); out.into_iter() }
    fn intersection(&self, other: &Self) -> ::std::vec::IntoIter<T> { self.iter().filter(|value| other.contains(value)).collect::<Vec<_>>().into_iter() }
    fn difference(&self, other: &Self) -> ::std::vec::IntoIter<T> { self.iter().filter(|value| !other.contains(value)).collect::<Vec<_>>().into_iter() }
    fn symmetric_difference(&self, other: &Self) -> ::std::vec::IntoIter<T> { let mut out = self.iter().filter(|value| !other.contains(value)).collect::<Vec<_>>(); out.extend(other.iter().filter(|value| !self.contains(value))); out.into_iter() }
}

impl<T> Default for SmeltJsSet<T> { fn default() -> Self { Self::new() } }
impl<T: SmeltJsMember, const N: usize> From<[T; N]> for SmeltJsSet<T> { fn from(values: [T; N]) -> Self { values.into_iter().collect() } }
impl<T: SmeltJsMember> ::std::iter::FromIterator<T> for SmeltJsSet<T> { fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self { let mut set = Self::new(); set.extend(iter); set } }
//~ Taking the members by value reclaims the store when this handle is the
//~ last one and copies them only when it is not, so the `T: Clone` bound is
//~ the price of the shared store (every generated element type is `Clone`).
impl<T: Clone> IntoIterator for SmeltJsSet<T> { type Item = T; type IntoIter = ::std::vec::IntoIter<T>; fn into_iter(self) -> Self::IntoIter { /*@if live_containers*/if let Some(answer) = self.when_seen(|wide| wide.held().into_iter()) { return answer; } /*@end*/smelt_js_set_into_members(self.store).into_iter() } }
impl<T: Clone> IntoIterator for &SmeltJsSet<T> { type Item = T; type IntoIter = ::std::vec::IntoIter<T>; fn into_iter(self) -> Self::IntoIter { /*@if live_containers*/if let Some(answer) = self.when_seen(|wide| wide.held().into_iter()) { return answer; } /*@end*/self.store.borrow().entries.to_vec().into_iter() } }
impl<T: SmeltJsMember> PartialEq for SmeltJsSet<T> { fn eq(&self, other: &Self) -> bool { /*@if py_wide*/if let Some(crossing) = self.wide_set().or_else(|| other.wide_set()).map(|wide| wide.member) { return self.wide_members(crossing) == other.wide_members(crossing); } /*@end*/self.len() == other.len() && self.iter().all(|value| other.contains(&value)) } }

/// Take the members out of a set store, reusing them when this is the last handle.
// @smelt:if py_wide
fn smelt_js_set_into_members<T: Clone>(store: ::std::rc::Rc<SmeltPyCell<SmeltJsSetStore<T>>>) -> Vec<T> { match ::std::rc::Rc::try_unwrap(store) { Ok(store) => store.into_inner().entries.into_vec(), Err(shared) => shared.borrow().entries.to_vec() } }
// @smelt:else
//= fn smelt_js_set_into_members<T: Clone>(store: ::std::rc::Rc<::std::cell::RefCell<SmeltJsSetStore<T>>>) -> Vec<T> { match ::std::rc::Rc::try_unwrap(store) { Ok(store) => store.into_inner().entries.into_vec(), Err(shared) => shared.borrow().entries.to_vec() } }
// @smelt:end
// @smelt:if unknown
//~ Erase a `Set` to a marker-bearing object: `{ __smelt_set: [members...] }`
//~ stamped with the set's stable `id`. This is the dynamic boundary adapter
//~ — the only place a typed `SmeltJsSet` becomes a shapeless `SmeltUnknown`
//~ — and it preserves both the members and the object identity so
//~ `isSet`/`isEqualWith`/`Object.prototype.toString` work on the erased
//~ value and `SmeltFromUnknown` can restore it losslessly. Mirrors the
//~ `SmeltJsMap` `__smelt_map` adapter. Members are sorted by their stable
//~ erased-hash key — as the pre-marker bare-array erasure did — so that
//~ spreading / iterating an erased Set yields a deterministic order and
//~ structural equality over two sets with the same members (but different
//~ insertion order) still compares equal.
impl<T: IntoSmeltUnknown + Clone> IntoSmeltUnknown for SmeltJsSet<T> {
    fn into_smelt_unknown(self) -> SmeltUnknown { self.into_smelt_unknown_with(&T::into_smelt_unknown) }
    // @smelt:if nested_containers
    fn smelt_element_erasure(slot: &mut dyn ::std::any::Any) where Self: Sized + 'static { if let Some(slot) = slot.downcast_mut::<Option<SmeltErasure<T>>>() { *slot = Some(SmeltErasure::of()); } }
    // @smelt:else
//=     fn smelt_element_erasure(slot: &mut dyn ::std::any::Any) where Self: Sized + 'static { if let Some(slot) = slot.downcast_mut::<Option<fn(T) -> SmeltUnknown>>() { *slot = Some(T::into_smelt_unknown); } }
    // @smelt:end
}

impl<T: Clone> SmeltJsSet<T> {
    //~ The erased `__smelt_set` marker object, each member erased by `erase`
    //~ (see `SmeltJsMap::into_smelt_unknown_with`).
    fn into_smelt_unknown_with(self, erase: &dyn Fn(T) -> SmeltUnknown) -> SmeltUnknown { /*@if live_containers*/if let Some(answer) = self.when_seen(|wide| smelt_erased_set_object(self.id, self.weak, &*wide.members)) { return answer; } /*@end*/let id = self.id; let members = smelt_js_set_into_members(self.store).into_iter().map(erase).collect::<Vec<_>>(); let marker = if self.weak { "__smelt_weakset" } else { "__smelt_set" }; let object = Vec::from([(marker.to_owned(), SmeltUnknown::Array(SmeltArray::with_id(smelt_next_object_id(), members)))]); SmeltUnknown::Object(SmeltObject::with_id(id, object)) }
}

// @smelt:end
//~ The hash side of `SmeltJsKeyEq::same_js_key`, used to bucket `SmeltJsSet`
//~ members. The contract a hash index needs is one-directional: whenever two
//~ erased values are `same_js_key`-equal they MUST hash the same. Per variant:
//~
//~ * `Null`/`Undefined`/`Bool`/`String`/`Symbol` compare by value and hash
//~   that same value, tagged by variant (`same_js_key` never equates values
//~   of two different variants: its fallthrough is structural equality, whose
//~   cross-variant arm is `false`).
//~ * `Number` is SameValueZero, which differs from `f64` bit equality in
//~   exactly two places, and both are normalized here: every `NaN` hashes as
//~   one canonical `NaN` (`same_js_key` equates them), and `-0.0` hashes as
//~   `+0.0` (`f64 ==` equates them, but their bit patterns differ). Any other
//~   pair that is `==` and not `NaN` already has identical bits.
//~ * `Array`/`Object`/`Promise` compare by REFERENCE identity — `same_js_key`
//~   looks only at the stable `id` — so the hash is that `id` and nothing
//~   else. Deliberately NOT the structural hash
//~   (`smelt_unknown_stable_hash_key`): that one hashes contents, so mutating
//~   a member already in a set would change its hash and lose it, and two
//~   structurally equal but distinct objects (two distinct JS Set members)
//~   would collide needlessly.
//~ * `Function` returns `None`: `same_js_key` resolves callables through
//~   `smelt_function_identity_of`, a registry a later
//~   `smelt_link_function_identity_key` call can still rewrite, so no hash
//~   taken at insert time is guaranteed to stay valid. `None` members keep
//~   the linear scan, which cannot go stale.
//~ Hash one already-normalized value into the same key space as
//~ `smelt_js_member_hash_key`. Used by the primitive `SmeltJsKeyEq::js_key_hash`
//~ impls, which compare a key only against another key of its own type and so
//~ need self-consistency, not the cross-variant tagging the erased hash does.
fn smelt_js_hash_one<H: ::std::hash::Hash>(value: &H) -> u64 { let mut hasher = SmeltFieldHasher::default(); value.hash(&mut hasher); ::std::hash::Hasher::finish(&hasher) }

// @smelt:item-end

// @smelt:item smelt_js_member_hash_key
// @smelt:if unknown
/// The hash of the object `id` as a `Set` member.
fn smelt_object_member_hash_key(id: usize) -> u64 { let mut hasher = SmeltFieldHasher::default(); 7_u8.hash(&mut hasher); id.hash(&mut hasher); ::std::hash::Hasher::finish(&hasher) }

fn smelt_js_member_hash_key(value: &SmeltUnknown) -> Option<u64> {
    let mut hasher = SmeltFieldHasher::default();
    match value {
        SmeltUnknown::Null => 0_u8.hash(&mut hasher),
        SmeltUnknown::Undefined => 1_u8.hash(&mut hasher),
        SmeltUnknown::Bool(value) => { 2_u8.hash(&mut hasher); value.hash(&mut hasher); },
        SmeltUnknown::Number(value) => { 3_u8.hash(&mut hasher); let bits = if value.is_nan() { f64::NAN.to_bits() } else if *value == 0.0 { 0_f64.to_bits() } else { value.to_bits() }; bits.hash(&mut hasher); },
// @smelt:end
// @smelt:if bigint
        SmeltUnknown::BigInt(value) => { 9_u8.hash(&mut hasher); value.hash(&mut hasher); },
// @smelt:end
// @smelt:if unknown
        SmeltUnknown::String(value) => { 4_u8.hash(&mut hasher); value.hash(&mut hasher); },
        SmeltUnknown::Symbol(value) => { 5_u8.hash(&mut hasher); value.hash(&mut hasher); },
        SmeltUnknown::Array(value) => { 6_u8.hash(&mut hasher); value.id().hash(&mut hasher); },
        SmeltUnknown::Object(value) => return Some(smelt_object_member_hash_key(value.id)),
        SmeltUnknown::Promise(value) => { 8_u8.hash(&mut hasher); value.id.hash(&mut hasher); },
        //~ A Python value may equal a value of another tag (`1` a `Number`), so
        //~ no hash of its own tells it apart.
        /*@if py_value*/SmeltUnknown::Python(_) | /*@end*/SmeltUnknown::Function(_) => return None,
    }
    Some(::std::hash::Hasher::finish(&hasher))
}

// @smelt:end
// @smelt:item-end
