// The property store behind every erased object: the field hash and the ordered entry store.

// @smelt:item use_hash when record
use ::std::hash::Hash;

//~ JavaScript object property lookup goes through these maps on EVERY field
//~ read, and `std`'s default `RandomState` is SipHash-1-3: DoS-resistant, and
//~ priced accordingly. Profiling es-toolkit's `partition` under callgrind put
//~ 16.2% of the whole benchmark in `BuildHasher::hash_one` plus
//~ `sip::Hasher::write` — more than six times the 2.7% spent in the transpiled
//~ function itself. Property keys are short strings from the program's own
//~ source, not attacker-controlled input reaching a server, so the collision
//~ resistance buys nothing here.
//~
//~ This is the FxHash construction rustc uses on its own symbol tables: one
//~ multiply-rotate per 8 bytes, no keying. It is also DETERMINISTIC, which
//~ matters beyond speed — `RandomState` seeds per process, so anything that
//~ observes map iteration order (and some erased-value paths do) varies run to
//~ run. That is the suspected mechanism behind the intermittent remeda
//~ `pipe` failure recorded in smeltlist-shared-buffer.md (in git history); a fixed
//~ hasher makes such a failure reproduce every run instead of one in six.
#[derive(Default, Clone, Copy)]
pub struct SmeltFieldHasher(u64);

impl ::std::hash::Hasher for SmeltFieldHasher {
    //~ FxHash's accumulator has weak avalanche in its high bits, and hashbrown
    //~ takes its control byte from the TOP 7 bits — so a raw `self.0` collides
    //~ badly on structured keys. That is not hypothetical: routing the
    //~ Set/Map member index (`SmeltFieldMap<u64, ..>`) through the unfinalized
    //~ form cost es-toolkit `unique` 25.4M -> 30.9M instructions, because every
    //~ extra bucket collision pays a `same_member` comparison and each of those
    //~ erases a value. The splitmix64 finalizer is six cheap ALU ops and
    //~ restores full avalanche, which brought that case back and past its
    //~ starting point.
    fn finish(&self) -> u64 {
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^ (mixed >> 31)
    }
    fn write(&mut self, bytes: &[u8]) {
        let mut hash = self.0;
        let mut rest = bytes;
        while rest.len() >= 8 {
            let (head, tail) = rest.split_at(8);
            let word = u64::from_le_bytes(head.try_into().unwrap_or([0; 8]));
            hash = smelt_field_hash_mix(hash, word);
            rest = tail;
        }
        if !rest.is_empty() {
            let mut buf = [0_u8; 8];
            buf[..rest.len()].copy_from_slice(rest);
            let word = u64::from_le_bytes(buf);
            hash = smelt_field_hash_mix(hash, word);
        }
        self.0 = hash;
    }
}

/// The map behind a JavaScript object/record, keyed by property name.
pub type SmeltFieldMap<K, V> = ::std::collections::HashMap<K, V, ::std::hash::BuildHasherDefault<SmeltFieldHasher>>;

//~ The property store shared by `SmeltRecord` and `SmeltObject`.
//~
//~ The representation it replaces was a `HashMap<K, V>` plus a separate
//~ `Vec<K>` holding JavaScript own-key order, each behind its own
//~ `Rc<RefCell<..>>`: four heap allocations per object, two stored copies of
//~ every key, and a full hash-table probe (hash, control-byte scan, bucket
//~ compare) on every property read. Callgrind put `SmeltObject::get` at
//~ 17.4% of es-toolkit's `partition` on that shape -- the largest single
//~ cost centre in the case -- and object CONSTRUCTION at another large
//~ slice on top.
//~
//~ JavaScript objects are overwhelmingly SMALL: a handful of named fields.
//~ For those a hash table is the wrong structure, and so is hashing at all.
//~ This keeps the key/value pairs in ONE `Vec` in own-key order and, below
//~ `SMELT_FIELD_SCAN_LIMIT` entries, resolves a property by scanning it and
//~ comparing keys directly. `str` equality compares lengths first, so the
//~ handful of differently sized names in a record are rejected without
//~ touching their bytes -- cheaper than the ~40 instructions it takes to
//~ hash even a four-byte key. Objects used as dictionaries do need O(1)
//~ lookup, so a `hash -> first position` index is built and maintained once
//~ a store grows past that limit; only then is a key ever hashed.
//~
//~ Nothing here keys off a field name, a library, or a source spelling: it
//~ is the representation every erased object and every record uses.
/// Hash a property key's bytes into a property store's key space.
//~
//~ Only the dictionary-sized path uses this; a record-sized store scans.
//~ Deliberately not routed through `Hash`/`SmeltFieldHasher`: `<str as Hash>::hash`
//~ makes TWO `Hasher::write` calls -- the bytes, then a `0xff` terminator that
//~ disambiguates concatenations -- and each rebuilds an 8-byte staging buffer.
//~ Property names are short, so this folds the length in directly (which serves
//~ the same disambiguating purpose) and takes the <=8-byte case, nearly every
//~ property name, as a single load and mix. No avalanche finalizer: the value
//~ only ever enters the `index` map, which re-hashes it through
//~ `SmeltFieldHasher`, and that finalizes.
#[inline]
fn smelt_field_hash_bytes(bytes: &[u8]) -> u64 {
    let mut hash = bytes.len() as u64;
    let mut rest = bytes;
    while rest.len() >= 8 {
        let (head, tail) = rest.split_at(8);
        let word = u64::from_le_bytes(head.try_into().unwrap_or([0; 8]));
        hash = smelt_field_hash_mix(hash, word);
        rest = tail;
    }
    if !rest.is_empty() {
        let mut buf = [0_u8; 8];
        buf[..rest.len()].copy_from_slice(rest);
        let word = u64::from_le_bytes(buf);
        hash = smelt_field_hash_mix(hash, word);
    }
    hash
}

/// One step of [`smelt_field_hash_bytes`]: fold an 8-byte word into the hash.
#[inline]
const fn smelt_field_hash_mix(hash: u64, word: u64) -> u64 {
    const SMELT_FX_SEED: u64 = 0x51_7c_c1_b7_27_22_0a_95;
    (hash.rotate_left(5) ^ word).wrapping_mul(SMELT_FX_SEED)
}

// @smelt:if js_string
/// [`smelt_field_hash_bytes`] of UTF-16 code units' little-endian bytes,
/// read from the units themselves: four units are one 8-byte word.
#[inline]
fn smelt_field_hash_units(units: &[u16]) -> u64 {
    let mut hash = (units.len() * 2) as u64;
    for chunk in units.chunks(4) {
        let word = chunk.iter().rev().fold(0_u64, |word, unit| (word << 16) | u64::from(*unit));
        hash = smelt_field_hash_mix(hash, word);
    }
    hash
}
// @smelt:end

//~ The same-length tie-break the scan was missing.
//~
//~ A record-sized store is resolved by scanning `entries` and comparing
//~ keys. `str` equality rejects a DIFFERENT-length key for free, but two
//~ keys of the SAME length go all the way into `memcmp` -- and a real
//~ record is full of those. On the es-toolkit benchmark records
//~ (`id`/`group`/`value`/`flag`) a read of `"value"` paid a full failing
//~ `memcmp` against `"group"` before reaching its own entry, which is why
//~ callgrind put `__memcmp_avx2_movbe` at 15.3% of `sum_by` next to
//~ `position`'s 21.8%.
//~
//~ This is NOT the `smelt_key_hash` the docstring below rules out: it is
//~ not a hash function, it is three loads and two shifts, and it is stored
//~ ALONGSIDE the key so a mismatching entry is rejected from the entries
//~ vector itself, without dereferencing the key's heap buffer at all.
//~ Length goes in the high half so it still subsumes the free
//~ length-rejection the scan already had.
/// A cheap same-length tie-break for a property key: length, first byte, last byte.
//~
//~ Equal keys MUST produce equal fingerprints, so every `SmeltPropertyKey`
//~ impl delegates here rather than computing its own -- a `String` entry and
//~ the `&str` a lookup borrows against it must agree or the lookup would
//~ report a present key absent. Unequal keys may collide; a fingerprint hit
//~ is always confirmed with full key equality.
#[inline]
fn smelt_field_fingerprint(bytes: &[u8]) -> u32 { smelt_field_fingerprint_of(bytes.len(), bytes.first().copied().unwrap_or(0), bytes.last().copied().unwrap_or(0)) }

//~ The marker print of a key of code units (a JavaScript string): its unit
//~ count and the low bytes of its first and last unit, which is an ASCII
//~ text's `smelt_field_fingerprint` of its bytes. The entry fingerprint of a
//~ code-unit key is its byte view's, which ends in the HIGH byte of the last
//~ unit, zero for every ASCII key, and would leave same-length markers starting
//~ alike (every `__smelt` marker) sharing one bit of `internal_prints`.
#[inline]
#[allow(dead_code)]
fn smelt_field_marker_print_units(units: &[u16]) -> u32 { smelt_field_fingerprint_of(units.len(), units.first().map_or(0, |unit| unit.to_le_bytes()[0]), units.last().map_or(0, |unit| unit.to_le_bytes()[0])) }

#[inline]
const fn smelt_field_fingerprint_of(len: usize, first: u8, last: u8) -> u32 { ((len as u32) << 16) | ((first as u32) << 8) | last as u32 }

//~ The bit of a 64-bit mask a key's fingerprint owns (`internal_prints`):
//~ the top six bits of a multiplicative hash, so keys differing in length or
//~ in their last character spread over the mask.
#[inline]
const fn smelt_fingerprint_bit(fingerprint: u32) -> u64 { 1u64 << (fingerprint.wrapping_mul(0x9E37_79B9) >> 26) }

// @smelt:if js_string
/// [`smelt_field_fingerprint`] of UTF-16 code units' little-endian bytes: the
/// first byte is the low half of the first unit, the last byte the high half
/// of the last.
#[inline]
fn smelt_field_fingerprint_units(units: &[u16]) -> u32 {
    let first = units.first().map_or(0, |unit| u32::from(*unit & 0xFF));
    let last = units.last().map_or(0, |unit| u32::from(*unit >> 8));
    let bytes = u32::try_from(units.len()).unwrap_or(u32::MAX).wrapping_mul(2);
    (bytes << 16) | (first << 8) | last
}

#[inline]
fn smelt_entry_tag(units: &[u16]) -> u64 {
    if units.len() > 7 { return u64::from(smelt_field_fingerprint_units(units)); }
    let mut tag = 0_u64;
    for &unit in units.iter().rev() {
        if unit > 0x7f { return u64::from(smelt_field_fingerprint_units(units)); }
        tag = (tag << 8) | u64::from(unit);
    }
    tag | ((units.len() as u64 + 1) << 56)
}
// @smelt:end

/// One property of a store: its key, its value, and the key's fingerprint.
//~
//~ `fingerprint` is derived from `key` at insert time and is never updated
//~ independently -- the key of an existing entry is never rewritten, only its
//~ value is -- so the two cannot drift apart.
#[derive(Debug)]
pub struct SmeltFieldEntry<K, V> {
    fingerprint: u64,
    key: K,
    value: V,
}

/// Entries a property store scans linearly before it builds a hash index.
//~
//~ Set where an object stops looking like a record and starts looking like a
//~ dictionary: below it a length-first key scan beats hashing plus a probe,
//~ above it dictionary-shaped objects need their O(1) lookup back.
//~
//~ The limit is `SmeltSlots`'s own: up to it a removal shifts, so a store
//~ without an index has no hole and its scan reads one plain vector.
const SMELT_FIELD_SCAN_LIMIT: usize = SMELT_SLOT_SHIFT_LIMIT;

/// The ordered property store behind a JavaScript object or record.
//~
//~ `entries` is held in JavaScript own-key order (array-index keys first, in
//~ ascending numeric order, then the remaining string keys in insertion
//~ order), so `keys()`/`iter()` read the order as a fact rather than
//~ re-deriving it. `index` maps a key hash to the FIRST entry slot
//~ carrying it and exists ONLY while the store is larger than
//~ `SMELT_FIELD_SCAN_LIMIT` — a small store never hashes a key at all.
#[derive(Debug)]
pub struct SmeltFieldStore<K, V> {
    entries: SmeltSlots<SmeltFieldEntry<K, V>>,
    index: Option<SmeltFieldMap<u64, usize>>,
    //~ Whether two keys ever shared one hash since the index was built: it
    //~ remembers one of them, so a removal then rebuilds it.
    collided: bool,
// @smelt:if removals
    //~ How many keys were removed, up to `u16::MAX`. It fits in the padding.
    removals: u16,
// @smelt:end
    //~ How many keys live in the runtime's internal `__smelt` namespace.
    internal: u32,
    //~ One bit per internal key's fingerprint (`smelt_fingerprint_bit`): a
    //~ marker whose bit is clear is absent without a scan. Insertion sets
    //~ bits; a removal leaves them (a stale bit costs only that scan), and
    //~ the mask clears with the last internal key.
    internal_prints: u64,
// @smelt:if reference_origins
    //~ The live typed value this store is an erased view of, if any (see `smelt_with_origin`).
    origin: Option<Box<dyn ::std::any::Any>>,
// @smelt:end
// @smelt:if unknown
    //~ A token that lives exactly as long as this store, made on first
    //~ request (`smelt_liveness`). A side table keyed by object identity
    //~ holds its `Weak` to learn whether this store can still name the
    //~ object, without a type-generic weak handle on the store itself
    //~ (which would require `K`/`V: 'static` of every record).
    liveness: Option<::std::rc::Rc<()>>,
// @smelt:end
}

impl<K, V> SmeltFieldStore<K, V> {
// @smelt:if unknown
    //~ A weak handle that dies with this store (see `liveness`).
    #[allow(dead_code)]
    fn smelt_liveness(&mut self) -> ::std::rc::Weak<()> { ::std::rc::Rc::downgrade(self.liveness.get_or_insert_with(|| ::std::rc::Rc::new(()))) }
// @smelt:end
    //~ Build an empty store sized for `capacity` entries.
    fn with_capacity(capacity: usize) -> Self { Self { entries: SmeltSlots::with_capacity(capacity), index: None, collided: false/*@if removals*/, removals: 0/*@end*/, internal: 0, internal_prints: 0/*@if reference_origins*/, origin: None/*@end*//*@if unknown*/, liveness: None/*@end*/ } }
    #[inline]
    fn len(&self) -> usize { self.entries.len() }
    //~ The key/value pairs in JavaScript own-key order.
    #[inline]
    fn entries(&self) -> impl Iterator<Item = &SmeltFieldEntry<K, V>> { self.entries.iter() }
    //~ Whether any key is in the internal `__smelt` namespace (markers, slots).
    //~
    //~ Every marker probe (`smelt_object_has_host_marker`, the byte-buffer
    //~ marker, `for...in`'s regexp/error/arguments checks) asks about keys in
    //~ that namespace, and almost every object has none: a store that says so
    //~ answers all of them without scanning its entries once per marker.
    #[inline]
    fn has_internal_keys(&self) -> bool { self.internal != 0 }
    //~ Whether no internal key of this store has `fingerprint`'s mask bit,
    //~ so no key in the `__smelt` namespace with that fingerprint is held.
    #[inline]
    #[allow(dead_code)]
    const fn lacks_internal_fingerprint(&self, fingerprint: u32) -> bool { self.internal_prints & smelt_fingerprint_bit(fingerprint) == 0 }
}

impl<K, V> Default for SmeltFieldStore<K, V> {
    fn default() -> Self { Self { entries: SmeltSlots::new(), index: None, collided: false/*@if removals*/, removals: 0/*@end*/, internal: 0, internal_prints: 0/*@if reference_origins*/, origin: None/*@end*//*@if unknown*/, liveness: None/*@end*/ } }
}

impl<K: Eq + ::std::hash::Hash + SmeltPropertyKey, V> SmeltFieldStore<K, V> {
    //~ Rebuild the hash index, or drop it when the store is small enough to scan.
    fn reindex(&mut self) {
        self.collided = false;
        if self.entries.len() <= SMELT_FIELD_SCAN_LIMIT { self.entries.close_holes(); self.index = None; return; }
        let mut index: SmeltFieldMap<u64, usize> = SmeltFieldMap::with_capacity_and_hasher(self.entries.len(), ::std::default::Default::default());
        self.entries.close_holes();
        for (slot, entry) in self.entries.iter().enumerate() { if *index.entry(entry.key.smelt_key_hash()).or_insert(slot) != slot { self.collided = true; } }
        self.index = Some(index);
    }
    //~ Return the slot of the entry holding `key`, or `None`.
    //~
    //~ A small store is SCANNED, comparing keys directly: `str` equality checks
    //~ the length first, so a handful of differently sized property names are
    //~ rejected without touching their bytes, and the key is never hashed. That
    //~ is the whole point — hashing a short key costs more than the scan it
    //~ would save. Two keys of the SAME length are the case that costs, so
    //~ each entry carries a `smelt_field_fingerprint` — length, first byte,
    //~ last byte — that is compared first and rejects such a key out of the
    //~ entries vector, without dereferencing its bytes. A fingerprint hit is
    //~ still confirmed with full key equality, so the answer is unchanged.
    //~ Past `SMELT_FIELD_SCAN_LIMIT` entries the store is a
    //~ dictionary rather than a record, and the hash index resolves the
    //~ position directly; a hash collision between two DISTINCT keys is
    //~ vanishingly unlikely but not impossible, so a failed key confirmation
    //~ falls back to the scan rather than reporting the key absent.
    //~ A key in the runtime's `__smelt` namespace is absent from a store
    //~ whose `internal_prints` lacks its fingerprint's bit (kept by every
    //~ insert and removal), without a scan: the erased property read probes a
    //~ dozen markers per miss, of objects that mostly hold one or two.
    #[inline]
    fn position<Q>(&self, key: &Q) -> Option<usize> where K: ::std::borrow::Borrow<Q>, Q: Eq + SmeltPropertyKey + ?Sized {
        if self.internal_prints == 0 && key.smelt_is_internal_key() { return None; }
        if self.internal_prints & smelt_fingerprint_bit(key.smelt_marker_print()) == 0 && key.smelt_is_internal_key() { return None; }
        self.position_by_tag(key, key.smelt_entry_tag())
    }
    //~ `position` of a key whose tag is known.
    #[inline]
    fn position_by_tag<Q>(&self, key: &Q, fingerprint: u64) -> Option<usize> where K: ::std::borrow::Borrow<Q>, Q: Eq + SmeltPropertyKey + ?Sized {
        let holds = |entry: &SmeltFieldEntry<K, V>| entry.fingerprint == fingerprint && entry.key.borrow() == key;
        // A store without an index has no hole: one plain vector is scanned.
        let Some(index) = self.index.as_ref() else { return self.entries.values.iter().position(holds) };
        let start = *index.get(&key.smelt_key_hash())?;
        if self.entries.get(start).is_some_and(holds) { return Some(start); }
        self.entries.find_slot(holds)
    }
    #[inline]
    fn get<Q>(&self, key: &Q) -> Option<&V> where K: ::std::borrow::Borrow<Q>, Q: Eq + SmeltPropertyKey + ?Sized {
        self.entries.get(self.position(key)?).map(|entry| &entry.value)
    }
    fn get_mut<Q>(&mut self, key: &Q) -> Option<&mut V> where K: ::std::borrow::Borrow<Q>, Q: Eq + SmeltPropertyKey + ?Sized {
        let slot = self.position(key)?;
        self.entries.get_mut(slot).map(|entry| &mut entry.value)
    }
    #[inline]
    fn contains_key<Q>(&self, key: &Q) -> bool where K: ::std::borrow::Borrow<Q>, Q: Eq + SmeltPropertyKey + ?Sized {
        self.position(key).is_some()
    }
    //~ Remove `key`, returning its value. A dictionary-sized store keeps its
    //~ index: it forgets the one slot, and follows the others when they move.
    fn remove<Q>(&mut self, key: &Q) -> Option<V> where K: ::std::borrow::Borrow<Q>, Q: Eq + SmeltPropertyKey + ?Sized {
        let slot = self.position(key)?;
        let (entry, moves) = self.entries.take(slot);/*@if removals*/ self.removals = self.removals.saturating_add(1);/*@end*/
        if entry.key.smelt_is_internal_key() { self.internal -= 1; if self.internal == 0 { self.internal_prints = 0; } }
        if let Some(index) = self.index.as_mut() {
            if self.collided || self.entries.slot_count() <= SMELT_FIELD_SCAN_LIMIT { self.reindex(); return Some(entry.value); }
            index.remove(&key.smelt_key_hash());
            if !moves.is_none() { for slot in index.values_mut() { *slot = moves.of(*slot); } }
        }
        Some(entry.value)
    }
    //~ Insert or overwrite `key`, keeping JavaScript own-key order.
    //~
    //~ A new key almost always appends, which keeps the index valid with a
    //~ single added mapping; only an array-index key landing before an existing
    //~ entry shifts later positions and forces a rebuild.
    fn insert(&mut self, key: K, value: V) -> Option<V> {
        let fingerprint = key.smelt_entry_tag();
        if let Some(entry) = self.position_by_tag(&key, fingerprint).and_then(|slot| self.entries.get_mut(slot)) { return Some(::std::mem::replace(&mut entry.value, value)); }
        if key.smelt_is_internal_key() { self.internal += 1; self.internal_prints |= smelt_fingerprint_bit(key.smelt_marker_print()); }
// @smelt:if js_key_order
        if let Some(index) = key.smelt_array_index() && self.entries.last_value().is_some_and(|last| last.key.smelt_array_index().is_none_or(|existing| existing > index)) {
            let entries = ::std::mem::take(&mut self.entries);
            self.entries = entries.with_inserted(SmeltFieldEntry { fingerprint, key, value }, |entry| entry.key.smelt_array_index().is_some_and(|existing| existing < index));
            self.reindex();
            return None;
        }
// @smelt:end
        let slot = self.entries.slot_count();
        let hash = if self.index.is_some() { key.smelt_key_hash() } else { 0 };
        self.entries.push(SmeltFieldEntry { fingerprint, key, value });
        match self.index.as_mut() {
            Some(index) => if *index.entry(hash).or_insert(slot) != slot { self.collided = true; },
            None => if self.entries.len() > SMELT_FIELD_SCAN_LIMIT { self.reindex(); },
        }
        None
    }
}

// @smelt:item-end

// @smelt:item SmeltPendingFill when reference_origins & record
/// A snapshot an erased view builds the first time its store is read.
struct SmeltPendingFill<K, V> {
    build: Box<dyn FnOnce() -> Vec<(K, V)>>,
    insert: fn(&mut SmeltFieldStore<K, V>, Vec<(K, V)>),
}

// @smelt:if live_views
/// The typed record a store is a live view of, with this view's conversions.
//~
//~ `object` speaks JavaScript property names and erased values, which is the
//~ one vocabulary every view of a record shares; `key`, `wrap` and `unwrap`
//~ turn them into this store's key and value types and back (an erased view's
//~ are the identity, a typed dictionary view's convert each value). `same`
//~ says whether two values of the view are the same reference, and `apply`
//~ installs a fresh entry list (`SmeltFieldStore::resync`): both are stored
//~ as functions so the cell's own methods need no bound on `K` or `V`.
struct SmeltLiveLink<K, V> {
    object: ::std::rc::Rc<dyn SmeltLiveObject>,
    key: fn(JsString) -> K,
    wrap: ::std::rc::Rc<dyn Fn(SmeltUnknown) -> V>,
    unwrap: ::std::rc::Rc<dyn Fn(&V) -> SmeltUnknown>,
    same: fn(&V, &V) -> bool,
    apply: fn(&mut SmeltFieldStore<K, V>, Vec<(K, V)>, fn(&V, &V) -> bool),
    //~ Whether a value of the view is a reference (an erased array, object
    //~ or function): the view then keeps the handle it hands out, so a
    //~ second read of the same property is the same value (`live_get`).
    keeps: fn(&V) -> bool,
// @smelt:if strays
    //~ Whether an erased value is one of `V`'s, asked of a value the object
    //~ keeps beside its fields (`smelt_stray_get`). `None` when only the
    //~ conversion can tell.
    fits: Option<::std::rc::Rc<dyn Fn(&SmeltUnknown) -> bool>>,
// @smelt:end
}

// @smelt:end
// @smelt:if linked_stores
/// Who answers a read of one key of a store.
enum SmeltLiveRead<V> {
    //~ The store itself: it is not a live view, or the key is the runtime's own.
    Store,
    //~ The record the store is a live view of: its value, or no such property.
    Record(Option<V>),
}

impl<V> SmeltLiveRead<V> {
    //~ The record's answer, or the store's own when the read is the store's.
    #[inline]
    fn or_store(self, store: impl FnOnce() -> Option<V>) -> Option<V> { match self { Self::Record(found) => found, Self::Store => store() } }
}

// @smelt:end
/// The `RefCell` around a field store, building a pending snapshot on first use.
//~
//~ See `lazy_view` in the code generator: `borrow`/`borrow_mut` are the
//~ `RefCell` ones after materializing; `origin`/`origin_mut` skip it and reach
//~ nothing but the `origin` slot.
pub struct SmeltStoreCell<K, V> {
// @smelt:if py_wide
    cell: SmeltPyCell<SmeltFieldStore<K, V>>,
// @smelt:else
//=     cell: ::std::cell::RefCell<SmeltFieldStore<K, V>>,
// @smelt:end
    pending: ::std::cell::Cell<Option<SmeltPendingFill<K, V>>>,
// @smelt:if live_views
    //~ The typed record this store is a live view of, if any (see `live_view.rs`).
    live: ::std::cell::RefCell<Option<SmeltLiveLink<K, V>>>,
// @smelt:end
// @smelt:if record_views
    //~ The record of another value type this store is a view of, if any
    //~ (`record_view.rs`). Set at most once.
    seen: ::std::cell::OnceCell<::std::rc::Rc<dyn SmeltSeenRecord<K, V>>>,
// @smelt:end
}

#[allow(dead_code)]
impl<K, V> SmeltStoreCell<K, V> {
    //~ A cell over an already-populated store.
    #[inline]
// @smelt:if py_wide
    fn new(store: SmeltFieldStore<K, V>) -> Self { Self { cell: SmeltPyCell::new(store), pending: ::std::cell::Cell::new(None)/*@if live_views*/, live: ::std::cell::RefCell::new(None)/*@end*//*@if record_views*/, seen: ::std::cell::OnceCell::new()/*@end*/ } }
// @smelt:else
//=     fn new(store: SmeltFieldStore<K, V>) -> Self { Self { cell: ::std::cell::RefCell::new(store), pending: ::std::cell::Cell::new(None)/*@if live_views*/, live: ::std::cell::RefCell::new(None)/*@end*//*@if record_views*/, seen: ::std::cell::OnceCell::new()/*@end*/ } }
// @smelt:end
    //~ A cell whose entries `build` produces on the first read or write.
    fn lazy(store: SmeltFieldStore<K, V>, build: Box<dyn FnOnce() -> Vec<(K, V)>>, insert: fn(&mut SmeltFieldStore<K, V>, Vec<(K, V)>)) -> Self {
// @smelt:if py_wide
        Self { cell: SmeltPyCell::new(store), pending: ::std::cell::Cell::new(Some(SmeltPendingFill { build, insert }))/*@if live_views*/, live: ::std::cell::RefCell::new(None)/*@end*//*@if record_views*/, seen: ::std::cell::OnceCell::new()/*@end*/ }
// @smelt:else
//=         Self { cell: ::std::cell::RefCell::new(store), pending: ::std::cell::Cell::new(Some(SmeltPendingFill { build, insert }))/*@if live_views*/, live: ::std::cell::RefCell::new(None)/*@end*//*@if record_views*/, seen: ::std::cell::OnceCell::new()/*@end*/ }
// @smelt:end
    }
    //~ Build the pending snapshot, if any, into the store.
    #[inline]
    fn materialize(&self) {
        if let Some(fill) = self.pending.take() {
            let entries = (fill.build)();
            (fill.insert)(&mut self.cell.borrow_mut(), entries);
        }
    }
    //~ Borrow the store, building a pending snapshot first.
    //~
    //~ The store of a LIVE view (`live_view.rs`) is a cache of the record it
    //~ stands for, and borrowing does not refresh it: a read of one data key
    //~ asks the record (`live_get`), a read of the runtime's own `__smelt`
    //~ keys needs no refresh, and every whole-store read of data (keys,
    //~ iteration, length, equality, JSON, inspection) calls `sync` first.
    #[inline]
    fn borrow(&self) -> ::std::cell::Ref<'_, SmeltFieldStore<K, V>> { self.materialize(); self.cell.borrow() }
    //~ Mutably borrow the store, building a pending snapshot first. A write to
    //~ a data key of a live view does NOT go through here alone: `SmeltRecord`
    //~ and `SmeltObject` hand it to the record first (`live_set`/`live_remove`).
    #[inline]
    fn borrow_mut(&self) -> ::std::cell::RefMut<'_, SmeltFieldStore<K, V>> { self.materialize(); self.cell.borrow_mut() }
// @smelt:if linked_stores
    //~ Whether this store is a live view of a typed record.
    #[inline]
    fn is_live(&self) -> bool { /*@if record_views*/if self.seen.get().is_some() { return true; } /*@end*//*@if live_views*/if self.live.borrow().is_some() { return true; } /*@end*/false }
// @smelt:end
// @smelt:if live_views
    //~ Whether a typed record built from this store may become its object: it
    //~ stands for no typed value yet and carries none of the runtime's keys.
    fn is_adoptable(&self) -> bool { !self.is_live() && self.origin().is_none() && !self.borrow().has_internal_keys() }
    //~ What gives a record the identity of this object, where it may adopt it
    //~ (`SmeltOpenRecord`).
    #[allow(dead_code)]
    fn adopter<T: SmeltLiveObject>(&self) -> Option<fn(&T, usize)> { self.is_adoptable().then_some(smelt_live_identify::<T> as fn(&T, usize)) }
// @smelt:end
// @smelt:if linked_stores
    //~ Refresh a live view's data entries from its record, before a
    //~ whole-store read; nothing to do for any other store. A store already
    //~ borrowed was refreshed by that borrower and is left as it is.
    #[inline]
    fn sync(&self) {
// @smelt:if record_views
        if let Some(seen) = self.seen.get() { return seen.seen_refresh(&self.cell/*@if py_wide*/.store/*@end*/); }
// @smelt:end
// @smelt:if live_views
        if self.live.borrow().is_some() { self.sync_live(); }
// @smelt:end
    }
    //~ The keys of a live view: its record's data keys (`smelt_live_keys`,
    //~ which reads no value when the record cannot lack one) followed by the
    //~ runtime's own `__smelt` keys, the order a refresh gives the store.
    //~ `None` for any other store, whose keys are its entries'. The view's
    //~ cached values are left as they are: every read of a value asks the
    //~ record (`live_get`) or refreshes first (`sync`).
    fn live_keys(&self) -> Option<Vec<K>> where K: Clone + SmeltPropertyKey {
// @smelt:if record_views
        if let Some(seen) = self.seen.get() { return Some(seen.seen_keys()); }
// @smelt:end
// @smelt:if live_views
        if let Some(keys) = self.record_keys() { return Some(keys); }
// @smelt:end
        None
    }
// @smelt:end
// @smelt:if live_views
    //~ [`Self::live_keys`] of a view over the erased vocabulary.
    fn record_keys(&self) -> Option<Vec<K>> where K: Clone + SmeltPropertyKey {
        let (object, key) = self.live.borrow().as_ref().map(|link| (::std::rc::Rc::clone(&link.object), link.key))?;
        self.materialize();
        let mut keys = smelt_live_keys(&object).into_iter().map(key).collect::<Vec<_>>();
        if let Ok(store) = self.cell.try_borrow() && store.has_internal_keys() { keys.extend(store.entries().filter(|entry| entry.key.smelt_is_internal_key() && !entry.key.smelt_live_key().is_some_and(|name| object.smelt_owns_internal_key(name))).map(|entry| entry.key.clone())); }
        Some(keys)
    }
    //~ The data entries of a live view, read from its record and not from
    //~ the view's cache, for a reader that only looks at them (serialization)
    //~ and so has no use for a refreshed cache. `None` when the store is not
    //~ a live view, is borrowed, or holds keys of the runtime's own, which
    //~ only a refresh (`sync`) lists with the data.
    fn live_data(&self) -> Option<Vec<(K, V)>> {
        let (object, key, wrap) = self.live.borrow().as_ref().map(|link| (::std::rc::Rc::clone(&link.object), link.key, ::std::rc::Rc::clone(&link.wrap)))?;
        self.materialize();
        if self.cell.try_borrow().map_or(true, |store| store.has_internal_keys()) { return None; }
        Some(smelt_live_entries(&object).into_iter().map(|(name, value)| (key(name), wrap(value))).collect())
    }
    fn sync_live(&self) {
        let Some((object, key, wrap, same, apply)) = self.live.borrow().as_ref().map(|link| (::std::rc::Rc::clone(&link.object), link.key, ::std::rc::Rc::clone(&link.wrap), link.same, link.apply)) else { return };
        if self.cell.try_borrow_mut().is_err() { return; }
// @smelt:if strays
        //~ A value `V` cannot be stays out of the cache: a read of its key asks
        //~ the record, and a read of every value throws first (`check_kept`).
        let entries = self.live_kept().map_or_else(
            || smelt_live_entries(&object).into_iter().map(|(name, value)| (key(name), wrap(value))).collect::<Vec<_>>(),
            |seen| seen.into_iter().filter_map(|(name, value)| value.ok().map(|value| (name, value))).collect::<Vec<_>>(),
        );
// @smelt:else
//=         let entries = smelt_live_entries(&object).into_iter().map(|(name, value)| (key(name), wrap(value))).collect::<Vec<_>>();
// @smelt:end
        if let Ok(mut store) = self.cell.try_borrow_mut() { apply(&mut store, entries, same); }
    }
// @smelt:end
    //~ The origin slot, pending snapshot left unbuilt.
    #[inline]
    fn origin(&self) -> ::std::cell::Ref<'_, Option<Box<dyn ::std::any::Any>>> { ::std::cell::Ref::map(self.cell.borrow(), |store| &store.origin) }
    //~ The origin slot, mutably, pending snapshot left unbuilt.
    #[inline]
    fn origin_mut(&self) -> ::std::cell::RefMut<'_, Option<Box<dyn ::std::any::Any>>> { ::std::cell::RefMut::map(self.cell.borrow_mut(), |store| &mut store.origin) }
}
// @smelt:if linked_stores

//~ Reads and writes of ONE key of a view go to what it is a view of: the
//~ record of another value type (`record_view.rs`), or the typed object whose
//~ properties are erased (`live_view.rs`).
#[allow(dead_code)]
impl<K: Eq + ::std::hash::Hash + SmeltPropertyKey, V> SmeltStoreCell<K, V> {
    //~ Read a key of a view: `Store` when this store is not one, or the key
    //~ is the runtime's own.
    fn live_get<Q>(&self, key: &Q) -> SmeltLiveRead<V> where K: ::std::borrow::Borrow<Q> + Eq + ::std::hash::Hash + SmeltPropertyKey, Q: Eq + SmeltPropertyKey + ?Sized, V: Clone {
// @smelt:if record_views
        if let (Some(seen), Some(name)) = (self.seen.get(), key.smelt_live_key()) { return SmeltLiveRead::Record(seen.seen_get(name)); }
// @smelt:end
// @smelt:if live_views
        if self.live.borrow().is_some() { return self.record_get(key); }
// @smelt:end
        SmeltLiveRead::Store
    }
    //~ Whether a view has the key `key`; `None` as for `live_get`.
    fn live_has<Q>(&self, key: &Q) -> Option<bool> where Q: SmeltPropertyKey + ?Sized {
// @smelt:if record_views
        if let (Some(seen), Some(name)) = (self.seen.get(), key.smelt_live_key()) { return Some(seen.seen_has(name)); }
// @smelt:end
// @smelt:if live_views
        if let Some(found) = self.record_has(key) { return Some(found); }
// @smelt:end
        None
    }
    //~ Write a key of a view where the value is stored. `None` when the write
    //~ is this store's alone, else whether this store keeps the value too.
    fn live_set(&self, key: &K, value: &V) -> Option<bool> {
// @smelt:if record_views
        if let (Some(seen), Some(name)) = (self.seen.get(), key.smelt_live_key()) { seen.seen_set(name, value); return Some(false); }
// @smelt:end
// @smelt:if live_views
        if let Some(kept) = self.record_set(key, value) { return Some(kept); }
// @smelt:end
        None
    }
    //~ Delete a key of a view; `false` when the key is this store's alone.
    fn live_remove<Q>(&self, key: &Q) -> bool where Q: SmeltPropertyKey + ?Sized {
// @smelt:if record_views
        if let (Some(seen), Some(name)) = (self.seen.get(), key.smelt_live_key()) { seen.seen_remove(name); return true; }
// @smelt:end
// @smelt:if live_views
        if self.record_remove(key) { return true; }
// @smelt:end
        false
    }
    //~ Refresh the one entry `key`, which is about to be updated in place.
    fn sync_entry(&self, key: &K) where K: Clone {
// @smelt:if record_views
        if let (Some(seen), Some(name)) = (self.seen.get(), key.smelt_live_key()) { return seen.seen_refresh_at(name, &self.cell/*@if py_wide*/.store/*@end*/); }
// @smelt:end
// @smelt:if viewed_objects
        if self.runs_getters() { return self.sync_at(key); }
// @smelt:end
        self.sync();
    }
}
// @smelt:end
// @smelt:if live_views & held_entries
impl<K: Eq + ::std::hash::Hash + SmeltPropertyKey, V> SmeltRecord<K, V> {
    /// Whether this dictionary sees another object.
    #[inline]
    fn holds_elsewhere(&self) -> bool { self.store.live.borrow().is_some() }
    /// What the object this dictionary sees has for `key`, as it is, if it sees one.
    fn held_elsewhere<Q: SmeltPropertyKey + ?Sized>(&self, key: &Q) -> Option<SmeltUnknown> { let (object, name) = self.store.live_target(key)?; Some(smelt_live_get(&object, name).unwrap_or(SmeltUnknown::Undefined)) }
}
// @smelt:end
// @smelt:if live_views

//~ The same for a view over the erased vocabulary: one key is the record's
//~ own, so none needs the whole view refreshed first.
#[allow(dead_code)]
impl<K: Eq + ::std::hash::Hash + SmeltPropertyKey, V> SmeltStoreCell<K, V> {
    //~ The record behind this view and its key's JavaScript spelling, when
    //~ this store is a live view and `key` is not one of the runtime's own.
    #[inline]
    fn live_target<'a, Q: SmeltPropertyKey + ?Sized>(&self, key: &'a Q) -> Option<(::std::rc::Rc<dyn SmeltLiveObject>, JsStr<'a>)> {
        let live = self.live.borrow();
        let link = live.as_ref()?;
        let name = key.smelt_live_key()?;
        //~ A key in the runtime's namespace is the store's own (a marker, a
        //~ prototype slot) unless the object owns it
        //~ (`SmeltLiveObject::smelt_owns_internal_key`): a symbol-keyed
        //~ property is stored under such a key and is the object's.
        if name.units().smelt_is_internal_key() && !link.object.smelt_owns_internal_key(name) { return None; }
        Some((::std::rc::Rc::clone(&link.object), name))
    }
    //~ Read a data key of a live view from its record: `Store` when this
    //~ store is not a live view or the key is the runtime's own, else the
    //~ record's answer (`None` when it has no such property). A value that is
    //~ the same reference as the cached one answers with the cached handle,
    //~ and a reference value read for the first time is cached, so an erased
    //~ array or object read twice through one view is one value, as it was
    //~ while the view was a snapshot. The cache is filled here, by the read
    //~ that hands the value out, so the guarantee does not depend on some
    //~ whole-store read having refreshed the view first (`live_keys` and
    //~ `live_data` answer without one).
    fn record_get<Q>(&self, key: &Q) -> SmeltLiveRead<V> where K: ::std::borrow::Borrow<Q> + Eq + ::std::hash::Hash + SmeltPropertyKey, Q: Eq + SmeltPropertyKey + ?Sized, V: Clone {
        let Some((object, name)) = self.live_target(key) else { return SmeltLiveRead::Store };
        let Some(fresh) = smelt_live_get(&object, name) else { return SmeltLiveRead::Record(None) };
        let Some((wrap, /*@if mixed_entries*/unwrap, /*@end*/same, keeps, own)) = self.live.borrow().as_ref().map(|link| (::std::rc::Rc::clone(&link.wrap), /*@if mixed_entries*/::std::rc::Rc::clone(&link.unwrap), /*@end*/link.same, link.keeps, link.key)) else { return SmeltLiveRead::Store };
// @smelt:if strays
        self.check_kept_at(name, &fresh);
// @smelt:end
// @smelt:if mixed_entries
        let Some(fresh) = smelt_entry_seen(&object, &*wrap, &*unwrap, fresh) else { return SmeltLiveRead::Record(None) };
// @smelt:else
//=         let fresh = wrap(fresh);
// @smelt:end
        if let Ok(store) = self.cell.try_borrow() && store.len() != 0 && let Some(cached) = store.get(key) && same(cached, &fresh) { return SmeltLiveRead::Record(Some(cached.clone())); }
        if keeps(&fresh) && let Ok(mut store) = self.cell.try_borrow_mut() { drop(store.insert(own(name.to_js_string()), fresh.clone())); }
        SmeltLiveRead::Record(Some(fresh))
    }
    //~ Whether the record behind a live view has the data key `key`; `None`
    //~ as for `live_get`.
    fn record_has<Q>(&self, key: &Q) -> Option<bool> where Q: SmeltPropertyKey + ?Sized {
        let (object, name) = self.live_target(key)?;
// @smelt:if viewed_objects
        if let Some(held) = object.smelt_accessors() { return Some(held.owns(name)); }
// @smelt:end
        Some(smelt_live_get(&object, name).is_some())
    }
// @smelt:if viewed_objects
    //~ Whether a read of this store can run a getter (`SmeltAccessorObject`), or throw for
    //~ a value of another type: an operation on one property then reads no other.
    fn runs_getters(&self) -> bool { self.live.borrow().as_ref().is_some_and(|link| link.object.smelt_accessors().is_some()/*@if mixed_entries*/ || link.object.smelt_field_names().is_empty()/*@end*/) }
    //~ `sync_entry` of a view whose reads can run a getter. Where a read can run a getter, no other property may be read for it.
    fn sync_at(&self, key: &K) where K: Clone {
        let Some((object, name)) = self.live_target(key) else { return };
        let Some((wrap/*@if mixed_entries*/, unwrap/*@end*/)) = self.live.borrow().as_ref().map(|link| (::std::rc::Rc::clone(&link.wrap)/*@if mixed_entries*/, ::std::rc::Rc::clone(&link.unwrap)/*@end*/)) else { return };
// @smelt:if mixed_entries
        let found = smelt_live_get(&object, name).and_then(|value| smelt_entry_seen(&object, &*wrap, &*unwrap, value));
// @smelt:else
//=         let found = smelt_live_get(&object, name).map(|value| wrap(value));
// @smelt:end
        let mut store = self.cell.borrow_mut();
        drop(match found { Some(value) => store.insert(key.clone(), value), None => store.remove(key) });
    }
// @smelt:end
    //~ Write a data key of a live view into its record. `None` when this
    //~ store is not a live view or the key is the runtime's own: the write
    //~ is then the store's alone. Otherwise whether the view keeps the
    //~ written value as the handle it hands out for that key (`keeps`): a
    //~ reference value written through a view IS what the view answers a
    //~ later read with (an erased array may be one of several erasures of
    //~ the same list, and the one written is the one the program holds),
    //~ while any other value is the record's alone.
    fn record_set(&self, key: &K, value: &V) -> Option<bool> {
        let (object, name) = self.live_target(key)?;
        let (unwrap, keeps) = self.live.borrow().as_ref().map(|link| (::std::rc::Rc::clone(&link.unwrap), link.keeps))?;
        smelt_live_set(&object, name, unwrap(value));
        Some(keeps(value))
    }
    //~ Delete a data key of a live view from its record; `false` as for `live_set`.
    fn record_remove<Q>(&self, key: &Q) -> bool where Q: SmeltPropertyKey + ?Sized {
        let Some((object, name)) = self.live_target(key) else { return false };
        smelt_live_remove(&object, name);
        true
    }
}

impl<K: Eq + ::std::hash::Hash + SmeltPropertyKey, V> SmeltFieldStore<K, V> {
    //~ Replace this store's data entries with `fresh`, in `fresh`'s order,
    //~ keeping the runtime's own `__smelt` entries. A cached value that is
    //~ the same reference as its fresh one (`same`) is kept, for the reason
    //~ `SmeltStoreCell::live_get` gives.
    fn resync(&mut self, fresh: Vec<(K, V)>, same: fn(&V, &V) -> bool) {
        //~ The usual refresh changes values and no key: update in place.
        if self.entries.len() == fresh.len() && self.entries.iter().zip(&fresh).all(|(entry, (key, _))| entry.key == *key) {
            for (entry, (_, value)) in self.entries.iter_mut().zip(fresh) { if !same(&entry.value, &value) { entry.value = value; } }
            return;
        }
        let mut cached = ::std::mem::take(&mut self.entries).into_vec().into_iter().map(Some).collect::<Vec<_>>();
        self.index = None;
        self.collided = false;
        self.internal = 0;
        self.internal_prints = 0;
        for (key, value) in fresh {
            let kept = cached.iter_mut().find(|slot| slot.as_ref().is_some_and(|entry| entry.key == key)).and_then(Option::take);
            let value = match kept { Some(entry) if same(&entry.value, &value) => entry.value, _ => value };
            self.insert(key, value);
        }
        //~ A symbol key is data (the fresh entries list it when it is still
        //~ there); only the runtime's markers are the cache's own to keep.
        for entry in cached.into_iter().flatten() { if entry.key.smelt_is_internal_key() && !entry.key.smelt_live_key().is_some_and(|name| name.eq_str_prefix("__smelt_symbol")) { self.insert(entry.key, entry.value); } }
    }
}
// @smelt:end

impl<K: ::std::fmt::Debug, V: ::std::fmt::Debug> ::std::fmt::Debug for SmeltStoreCell<K, V> {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { self.borrow().fmt(formatter) }
}

// @smelt:item-end
