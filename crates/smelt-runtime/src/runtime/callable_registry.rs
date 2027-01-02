// Bounded identity side tables for erased callables and reference records.
//
// # What the tables answer
//
// An `Rc<dyn Fn(..)>` is only a code pointer and its captures, but a
// JavaScript function is an object: it has an identity that survives being
// wrapped (`f === f` across an erasure adapter), a `length`, own properties,
// and — when it crossed an erased ABI — a typed callable it came from or an
// erased callable object it was narrowed out of. The generated runtime keeps
// that metadata beside the allocation, keyed by the `Rc`'s ADDRESS
// ([`SmeltAddressTable`]), because both representations of one function (the
// typed `Rc<dyn Fn(A) -> R>` and the erased `SmeltUnknown::Function`) have to
// reach it and neither can carry a field.
//
// # Why the tables are bounded (the leak this module closes)
//
// The registries this replaces (`SMELT_CALLABLE_KEY_GUARDS`,
// `SMELT_FUNCTION_ORIGINS`, `SMELT_FUNCTION_IDENTITIES`,
// `SMELT_FUNCTION_LENGTHS`, `SMELT_CALLABLE_OBJECTS`,
// `SMELT_ERASED_FUNCTION_VALUES`, `SMELT_FUNCTION_PROPERTIES`,
// `SMELT_FUNCTION_CLASSES`, `SMELT_RECEIVER_METHODS`,
// `SMELT_REFERENCE_OBJECT_IDENTITIES`) were nine separate maps that never
// removed an entry: there is no drop hook on an `Rc` to remove it from. A
// request in the Hono showcase erases ~20 callables, so a server leaked
// ~16 KB per request and reached 10 GiB. Sweeping dead keys was tried and
// reclaimed little, because the maps kept their own keys alive: the typed
// origin of an erased adapter, the callable object a typed callback was
// narrowed from, and the host values in the (separate) host-origin map all
// held strong references back into the graph the keys belong to.
//
// The design here makes the life of every entry equal to the life of the
// allocation it describes:
//
// * **One entry per allocation, owning its guard.** Each entry stores a
//   `Weak` to the allocation it is keyed by. A `Weak` keeps the `RcBox`
//   allocated after the value is dropped, so the address cannot be handed to
//   a new allocation while the entry exists — the address-reuse guarantee
//   that fixed remeda's flaky lazy `pipe` (a fresh `map(cb)` evaluator landed
//   on a dead callback's address and inherited its callable-object entry).
//   Because the guard and the metadata are ONE entry, they are removed
//   together: once removed, a recycled address finds nothing, never a stale
//   entry.
// * **Dead entries are swept, amortized.** An insert that finds the table at
//   its sweep threshold first removes every entry whose `Weak` is dead, then
//   resets the threshold to a fixed multiple of the live count. Each entry is examined
//   O(1) times on average, and the table stays within a constant factor of
//   the number of LIVE allocations it describes.
// * **Identity is a shared token, not an address.** Every allocation that
//   denotes one JavaScript function holds the same [`SmeltFunctionIdentity`]
//   (an `Rc`). The token's address is the identity number `===` compares,
//   and it can only be recycled once no entry holds the token — that is,
//   once nothing that could be compared against it is alive. The token also
//   carries the function's `length` and own-property bag, so those die with
//   the last representation of the function instead of being keyed by a
//   number in a map of their own.
// * **No entry may own a path back to its key.** A value stored in an entry
//   that strongly reaches the entry's own allocation would keep the
//   allocation, and so the entry, alive forever. The erasure adapters are
//   arranged so that never happens (see `smelt_register_callable_object`'s
//   callers in `emitter/coercion.rs`). A JavaScript-level cycle — a function
//   whose own `prototype.constructor` is itself — is still a cycle, exactly
//   as it is for any `Rc` graph in the generated runtime.
//
// # Why not carry the metadata inline on the erased value
//
// The alternative (status report §6.1) was an erased callable as a struct
// carrying origin/identity/length. That removes the table for ERASED
// callables only: typed callbacks (`Rc<dyn Fn(A) -> R>` in struct fields and
// parameters, the shape a hand-written port uses) still need identity and
// callable-object metadata, so a side table would remain, and every one of
// the ~200 `SmeltUnknown::Function` construction and match sites would change
// ABI. Tying each entry's life to its allocation bounds the memory for BOTH
// representations through one mechanism and keeps both ABIs as they are.
// Host values do go inline: they already had a slot to go to (the erased
// object store's `origin`, see `reference_origin`).

// Emit `text` line by line at the writer's current indentation.
// @smelt:item SmeltAddressHasher when address_hash
/// Hasher for keys that are allocation addresses (or ids minted from them).
//~
//~ The tables are keyed by `Rc::as_ptr` addresses, which an attacker cannot
//~ choose, so std's DoS-resistant SipHash buys nothing here and cost ~3% of a
//~ Hono request (every erased callable touches the table several times). A
//~ single folded 64x64->128 multiply mixes every key bit into both halves of
//~ the hash: the low bits pick hashbrown's bucket and the top seven are its
//~ control byte, and an address's low bits are always zero (alignment), so a
//~ plain multiply or identity hash would leave buckets unused.
#[derive(Default, Clone, Copy)]
struct SmeltAddressHasher(u64);

impl ::std::hash::Hasher for SmeltAddressHasher {
    #[inline]
    fn finish(&self) -> u64 { self.0 }
    #[inline]
    fn write(&mut self, bytes: &[u8]) { for byte in bytes { self.write_u64(u64::from(*byte)); } }
    #[inline]
    fn write_u64(&mut self, value: u64) {
        let product = u128::from(value ^ self.0) * 0x9E37_79B9_7F4A_7C15_u128;
        self.0 = (product as u64) ^ ((product >> 64) as u64);
    }
    #[inline]
    fn write_usize(&mut self, value: usize) { self.write_u64(value as u64); }
}

/// `HashMap` keyed by an allocation address, hashed with [`SmeltAddressHasher`].
type SmeltAddressMap<V> = ::std::collections::HashMap<usize, V, ::std::hash::BuildHasherDefault<SmeltAddressHasher>>;
// @smelt:item-end

// @smelt:item SmeltAllocationGuard when function_identity
/// Whether the allocation an address-table key names is still alive.
trait SmeltAllocationGuard { fn is_live(&self) -> bool; }

impl<T: ?Sized> SmeltAllocationGuard for ::std::rc::Weak<T> {
    #[inline]
    fn is_live(&self) -> bool { self.strong_count() != 0 }
}

/// The size below which an address table never sweeps.
const SMELT_ADDRESS_TABLE_MIN_SWEEP: usize = 256;

/// How far past its surviving size a table grows before the next sweep.
//~
//~ A sweep scans every entry once and then lets the table reach this multiple
//~ of what survived, so each insert pays `GROWTH / (GROWTH - 1)` liveness
//~ checks on average and the table stays within `GROWTH` times its live size.
//~ Four keeps the scan near one check per insert for a small, bounded table.
const SMELT_ADDRESS_TABLE_GROWTH: usize = 4;

/// One address-table entry: the metadata, and the `Weak` reserving its key.
struct SmeltAddressSlot<V, F: ?Sized> { value: V, guard: ::std::rc::Weak<F> }

/// An address-table entry seen without its allocation's type.
//~
//~ One boxed slot per entry keeps the map's own entries a pointer wide, so a
//~ rehash moves a few words per entry whatever the metadata holds.
trait SmeltAddressEntry<V> {
    fn value(&self) -> &V;
    fn value_mut(&mut self) -> &mut V;
    fn is_live(&self) -> bool;
}

impl<V, F: ?Sized> SmeltAddressEntry<V> for SmeltAddressSlot<V, F> {
    #[inline]
    fn value(&self) -> &V { &self.value }
    #[inline]
    fn value_mut(&mut self) -> &mut V { &mut self.value }
    #[inline]
    fn is_live(&self) -> bool { self.guard.strong_count() != 0 }
}

/// Metadata keyed by the address of a live `Rc` allocation.
//~
//~ Every entry owns a `Weak` to the allocation it is keyed by, which keeps
//~ the address reserved for exactly as long as the entry exists, so an
//~ address never names two allocations. Entries whose allocation has died
//~ are removed by an amortized sweep when the table reaches `sweep_at`, which
//~ is then reset to `SMELT_ADDRESS_TABLE_GROWTH` times the surviving count:
//~ the table stays proportional to the number of LIVE allocations it describes.
struct SmeltAddressTable<V> {
    entries: SmeltAddressMap<Box<dyn SmeltAddressEntry<V>>>,
    sweep_at: usize,
}

impl<V: 'static> SmeltAddressTable<V> {
    fn new() -> Self { Self { entries: SmeltAddressMap::default(), sweep_at: SMELT_ADDRESS_TABLE_MIN_SWEEP } }
    //~ Number of entries, live or not yet swept.
    #[allow(dead_code)]
    fn len(&self) -> usize { self.entries.len() }
    //~ The metadata of the allocation at `key`, when it has any.
    //~
    //~ `key` must come from a live handle (`Rc::as_ptr`), so a hit is always
    //~ that allocation's own entry: a dead entry's address is still reserved
    //~ by its guard and cannot belong to a live allocation.
    #[inline]
    fn get(&self, key: usize) -> Option<&V> { self.entries.get(&key).map(|entry| entry.value()) }
    //~ The metadata of `allocation`, created with `init` on first use.
    //~
    //~ The caller sweeps first when [`Self::wants_sweep`] says so (see
    //~ `smelt_sweep_address_table`); this never drops an entry itself.
    fn slot<F: ?Sized + 'static>(&mut self, allocation: &::std::rc::Rc<F>, init: impl FnOnce() -> V) -> &mut V {
        let key = ::std::rc::Rc::as_ptr(allocation) as *const () as usize;
        self.entries.entry(key).or_insert_with(|| Box::new(SmeltAddressSlot { value: init(), guard: ::std::rc::Rc::downgrade(allocation) })).value_mut()
    }
    //~ Whether inserting an entry for `allocation` should sweep first.
    #[inline]
    fn wants_sweep<F: ?Sized>(&self, allocation: &::std::rc::Rc<F>) -> bool {
        self.entries.len() >= self.sweep_at && !self.entries.contains_key(&(::std::rc::Rc::as_ptr(allocation) as *const () as usize))
    }
    //~ Remove every entry whose allocation has died, returning them undropped.
    fn take_dead(&mut self) -> Vec<Box<dyn SmeltAddressEntry<V>>> {
        self.entries.extract_if(|_, entry| !entry.is_live()).map(|(_, entry)| entry).collect()
    }
    //~ Set the next threshold from the entries that survived a full sweep.
    fn finish_sweep(&mut self) {
        if self.entries.capacity() > 2 * SMELT_ADDRESS_TABLE_GROWTH * self.entries.len().max(SMELT_ADDRESS_TABLE_MIN_SWEEP) { self.entries.shrink_to(SMELT_ADDRESS_TABLE_GROWTH * self.entries.len()); }
        self.sweep_at = (SMELT_ADDRESS_TABLE_GROWTH * self.entries.len()).max(SMELT_ADDRESS_TABLE_MIN_SWEEP);
    }
}

/// Sweep `table` until no entry dies, then reset its threshold.
//~
//~ Dropping a dead entry can release the last handle on allocations other
//~ entries describe (a callback's entry held the erased adapter of another),
//~ so one pass leaves entries that are dead the moment its garbage is dropped.
//~ Setting the threshold from that inflated count let a table of such chains
//~ grow without bound; sweeping again until a pass frees nothing sets it from
//~ the TRUE live count. Garbage is dropped outside the table borrow, because
//~ dropping it can run code that reads the table.
fn smelt_sweep_address_table<V: 'static>(table: &::std::cell::RefCell<SmeltAddressTable<V>>) {
    loop {
        let dead = table.borrow_mut().take_dead();
        if dead.is_empty() { break; }
        drop(dead);
    }
    table.borrow_mut().finish_sweep();
}

// @smelt:if unknown
thread_local! {
    //~ The erased object id of each live reference record cell.
    static SMELT_REFERENCE_OBJECT_IDENTITIES: ::std::cell::RefCell<SmeltAddressTable<usize>> = ::std::cell::RefCell::new(SmeltAddressTable::new());
}

/// Return a stable erased-object id for a reference record's shared cell.
//~
//~ A reference record (a class or object shape whose fields are written
//~ after construction) is a handle over one `Rc<RefCell<..>>`, and every
//~ handle on that cell is the SAME JavaScript object. Erasing any of them
//~ must therefore produce an object that compares `===` equal to the
//~ others, which means one id per cell rather than a fresh id per erasure.
//~ The entry lives exactly as long as the cell (see `SmeltAddressTable`), so
//~ a recycled cell address gets a fresh id rather than a dead object's.
#[allow(dead_code)]
fn smelt_reference_object_identity<T: ?Sized + 'static>(cell: &::std::rc::Rc<T>) -> usize {
    SMELT_REFERENCE_OBJECT_IDENTITIES.with(|identities| {
        if identities.borrow().wants_sweep(cell) { smelt_sweep_address_table(identities); }
        *identities.borrow_mut().slot(cell, smelt_next_object_id)
    })
}

//~ The erased views of reference records still being built, by object id. A
//~ record reachable from itself (`p.self = p`) answers a nested erasure with its
//~ open view instead of recursing, which is also the cycle JavaScript holds.
thread_local! { static SMELT_OPEN_REFERENCE_VIEWS: ::std::cell::RefCell<SmeltAddressMap<SmeltObject>> = ::std::cell::RefCell::default(); }

#[allow(dead_code)]
fn smelt_open_reference_view(id: usize) -> Option<SmeltObject> { SMELT_OPEN_REFERENCE_VIEWS.with(|views| views.borrow().get(&id).cloned()) }

#[allow(dead_code)]
fn smelt_begin_reference_view(id: usize, view: &SmeltObject) { SMELT_OPEN_REFERENCE_VIEWS.with(|views| views.borrow_mut().insert(id, view.clone())); }

//~ Publish the finished entries through every handle the cycle already holds.
#[allow(dead_code)]
fn smelt_finish_reference_view(id: usize, view: SmeltObject, entries: Vec<(String, SmeltUnknown)>) -> SmeltUnknown {
    SMELT_OPEN_REFERENCE_VIEWS.with(|views| views.borrow_mut().remove(&id));
    for (key, value) in entries { view.insert(key, value); }
    SmeltUnknown::Object(view)
}

// @smelt:end
// @smelt:item-end

// @smelt:item SmeltFunctionIdentityState when function_identity
// @smelt:if class_value
/// Answers the class value that a function is.
type SmeltClassOfFunction = ::std::rc::Rc<dyn Fn() -> Option<SmeltUnknown>>;

// @smelt:end
//~ The state of one JavaScript function value, shared by every allocation
//~ that denotes it (a typed callable, its erasure adapters, the typed
//~ callbacks recovered from those).
#[derive(Default)]
struct SmeltFunctionIdentityState {
    //~ `Function.prototype.length`, once some representation recorded it.
    length: ::std::cell::Cell<Option<f64>>,
    //~ `Function.prototype.name`, once some representation recorded it.
    name: ::std::cell::RefCell<Option<String>>,
// @smelt:if function_names
    //~ What `console.log` calls it, when that is not `Function`.
    kind: ::std::cell::Cell<Option<&'static str>>,
// @smelt:end
// @smelt:if unknown
    //~ Own JavaScript properties (`f.prototype`, `f.placeholder = ..`).
    properties: ::std::cell::RefCell<Option<SmeltObject>>,
// @smelt:end
// @smelt:if class_value
    //~ What answers the class value, where the function is a class at a constructor
    //~ type.
    class: ::std::cell::RefCell<Option<SmeltClassOfFunction>>,
// @smelt:end
// @smelt:if py_held_call
    //~ How a call of a Python function binds its arguments.
    described: ::std::cell::RefCell<Option<SmeltPyDescribed>>,
// @smelt:end
    //~ Whether the function is a JavaScript CONSTRUCTOR (a plain `function`
    //~ declaration or expression), which alone owns a `prototype` object. An
    //~ arrow, a method, an async function and a generator have none, so
    //~ `f.prototype` reads `undefined` for them (`smelt_mark_constructor`).
    constructor: ::std::cell::Cell<bool>,
// @smelt:if object_integrity
    //~ The id its integrity level is kept by, once it is asked for one.
    object_id: ::std::cell::OnceCell<usize>,
// @smelt:end
}

/// A JavaScript function identity: a shared token every linked allocation holds.
//~
//~ Its address is the number `===` compares (`key`). The number can only be
//~ reused after the token is freed, which happens once no table entry holds
//~ it — when nothing that could still be compared against it is alive.
#[derive(Clone, Default)]
struct SmeltFunctionIdentity(::std::rc::Rc<SmeltFunctionIdentityState>);

impl SmeltFunctionIdentity {
    //~ The identity number two callables share when they are one JS function.
    #[inline]
    fn key(&self) -> usize { ::std::rc::Rc::as_ptr(&self.0) as usize }
// @smelt:if object_integrity
    //~ The object id of the function, which no later object takes.
    fn object_id(&self) -> usize { *self.0.object_id.get_or_init(smelt_next_object_id) }
// @smelt:end
    //~ A fresh identity for a function the source declares as a constructor.
    #[allow(dead_code)]
    fn constructor() -> Self { let identity = Self::default(); identity.0.constructor.set(true); identity }
    //~ This identity with its `Function.prototype.name` recorded.
    #[allow(dead_code)]
    fn named(self, name: &str) -> Self { *self.0.name.borrow_mut() = Some(name.to_owned()); self }
// @smelt:if function_names
    //~ This identity with what `console.log` calls its function recorded.
    #[allow(dead_code)]
    fn of_kind(self, kind: &'static str) -> Self { self.0.kind.set(Some(kind)); self }
// @smelt:end
}

impl PartialEq for SmeltFunctionIdentity {
    fn eq(&self, other: &Self) -> bool { ::std::rc::Rc::ptr_eq(&self.0, &other.0) }
}

/// Everything the runtime knows about one callable allocation.
#[derive(Default)]
struct SmeltCallableMeta {
    //~ The JavaScript function this allocation denotes; minted on first need.
    identity: Option<SmeltFunctionIdentity>,
// @smelt:if unknown
    //~ The typed callable an erased adapter wraps, held WEAKLY (`Box<Weak<F>>`
    //~ for its `Rc<F>` type; see `SmeltFunctionOrigin`).
    //~
    //~ The adapter captures this callable, so while the adapter is alive (the
    //~ only time it can be looked up) the upgrade succeeds. A strong handle
    //~ here would outlive the adapter until the next sweep, and that stale
    //~ count is what `SmeltClosureShare` reads: a class-field arrow erased
    //~ through an object view looked shared when its instance's last handle
    //~ went, so the instance was pinned for the rest of the program — every
    //~ Hono 4 `Context`, one per request.
    wrapped: Option<Box<dyn ::std::any::Any>>,
    //~ The erased value a typed callable was narrowed from (a callable object,
    //~ or the full-arity function an arity-narrowing adapter forwards to).
    callable_object: Option<SmeltUnknown>,
    //~ The outer erased function built for this inner `SmeltErasedFunction`
    //~ callback, weak so it does not pin a transient erasure.
    erased_value: Option<::std::rc::Weak<dyn Fn(Vec<SmeltUnknown>) -> Result<SmeltUnknown, Box<dyn std::error::Error>>>>,
    //~ The classes a stored constructor value constructs.
    classes: Option<Vec<&'static str>>,
// @smelt:end
}

thread_local! {
    //~ Metadata of every callable allocation that crossed an erased ABI.
    static SMELT_CALLABLES: ::std::cell::RefCell<SmeltAddressTable<SmeltCallableMeta>> = ::std::cell::RefCell::new(SmeltAddressTable::new());
}

/// Stable key for a callable allocation (address of its `Rc`).
fn smelt_callable_object_key<F: ?Sized>(function: &::std::rc::Rc<F>) -> usize {
    ::std::rc::Rc::as_ptr(function) as *const () as usize
}

/// Update `function`'s metadata, creating its entry on first use.
//~
//~ `update` must not call back into the callable table.
fn smelt_update_callable<F: ?Sized + 'static, R>(function: &::std::rc::Rc<F>, update: impl FnOnce(&mut SmeltCallableMeta) -> R) -> R {
    SMELT_CALLABLES.with(|table| {
        if table.borrow().wants_sweep(function) { smelt_sweep_address_table(table); }
        update(table.borrow_mut().slot(function, SmeltCallableMeta::default))
    })
}

/// Read `function`'s metadata without creating an entry.
fn smelt_read_callable<F: ?Sized, R>(function: &::std::rc::Rc<F>, read: impl FnOnce(&SmeltCallableMeta) -> Option<R>) -> Option<R> {
    let key = smelt_callable_object_key(function);
    SMELT_CALLABLES.with(|table| table.borrow().get(key).and_then(read))
}

/// The canonical JavaScript identity of a callable, minted on first use.
//~
//~ Holding the result is what keeps its number from being reused, so a
//~ caller that stores the number must also keep `function` alive (the
//~ event emitter keeps the listener beside its identity).
fn smelt_canonical_function_identity<F: ?Sized + 'static>(function: &::std::rc::Rc<F>) -> SmeltFunctionIdentity {
    smelt_update_callable(function, |meta| meta.identity.get_or_insert_with(SmeltFunctionIdentity::default).clone())
}

/// The JavaScript function identity number of a callable allocation.
//~
//~ Defaults to the allocation's own address, so two callables that were never
//~ linked stay distinct. An address and a token address cannot coincide: both
//~ name live allocations.
fn smelt_function_identity_of(key: usize) -> usize { SMELT_CALLABLES.with(|table| table.borrow().get(key).and_then(|meta| meta.identity.as_ref().map(SmeltFunctionIdentity::key))).unwrap_or(key) }

/// Record that `derived` wraps `origin`, so both denote one JavaScript function.
fn smelt_link_function_identity<D: ?Sized + 'static, O: ?Sized + 'static>(derived: &::std::rc::Rc<D>, origin: &::std::rc::Rc<O>) { smelt_link_function_identity_key(derived, smelt_canonical_function_identity(origin)); }

/// Link `derived` to an already-resolved canonical identity.
//~
//~ Needed where the origin callable is moved into the wrapper being built, so
//~ its identity has to be read before the move.
fn smelt_link_function_identity_key<D: ?Sized + 'static>(derived: &::std::rc::Rc<D>, canonical: SmeltFunctionIdentity) { smelt_update_callable(derived, |meta| meta.identity = Some(canonical)); }

/// Make `function` one more representation of the function `token` names.
//~
//~ A function item has several allocations (its erased value, a typed `Rc`
//~ per callable type), each of which may already have recorded metadata on its
//~ own identity (the erased value registers `Function.prototype.length`).
//~ Linking alone would drop that; joining moves what the token lacks onto it
//~ first, then links, so every representation reads one length and one
//~ property bag.
#[allow(dead_code)]
fn smelt_join_function_identity<F: ?Sized + 'static>(function: &::std::rc::Rc<F>, token: &SmeltFunctionIdentity) {
    let own = smelt_canonical_function_identity(function);
    if own == *token { return; }
    if token.0.length.get().is_none() { token.0.length.set(own.0.length.get()); }
    if token.0.name.borrow().is_none() { let moved = own.0.name.borrow_mut().take(); *token.0.name.borrow_mut() = moved; }
// @smelt:if unknown
    if token.0.properties.borrow().is_none() {
        let moved = own.0.properties.borrow_mut().take();
        *token.0.properties.borrow_mut() = moved;
    }
// @smelt:end
    smelt_link_function_identity_key(function, token.clone());
}

// @smelt:if unknown
/// Return the stable key for an erased callback wrapper.
#[allow(dead_code)]
fn smelt_erased_function_key(function: &::std::rc::Rc<dyn Fn(Vec<SmeltUnknown>) -> Result<SmeltUnknown, Box<dyn std::error::Error>>>) -> usize {
    smelt_callable_object_key(function)
}

/// A typed callable that can be recorded as an erased adapter's origin.
//~
//~ The record is a `Weak` (see `SmeltCallableMeta::wrapped`); typed callables
//~ are `Rc<dyn Fn(..)>`, so this is implemented for `Rc` alone.
trait SmeltFunctionOrigin: Sized + 'static {
    //~ The weak record kept in the callable table.
    fn smelt_origin_record(&self) -> Box<dyn ::std::any::Any>;
    //~ The callable back out of a record, while it is alive and of this type.
    fn smelt_from_origin_record(record: &dyn ::std::any::Any) -> Option<Self>;
}

impl<F: ?Sized + 'static> SmeltFunctionOrigin for ::std::rc::Rc<F> {
    fn smelt_origin_record(&self) -> Box<dyn ::std::any::Any> { Box::new(::std::rc::Rc::downgrade(self)) }
    fn smelt_from_origin_record(record: &dyn ::std::any::Any) -> Option<Self> { record.downcast_ref::<::std::rc::Weak<F>>().and_then(::std::rc::Weak::upgrade) }
}

/// Retain typed callback identity while it crosses an erased ABI.
fn smelt_register_function_origin<T: SmeltFunctionOrigin>(function: &::std::rc::Rc<impl ?Sized + 'static>, origin: T) {
    let record = origin.smelt_origin_record();
    smelt_update_callable(function, |meta| meta.wrapped = Some(record));
}

/// Recover a typed callback previously passed through an erased ABI.
fn smelt_restore_function_origin<T: SmeltFunctionOrigin>(function: &::std::rc::Rc<impl ?Sized + 'static>) -> Option<T> {
    smelt_read_callable(function, |meta| meta.wrapped.as_deref().and_then(T::smelt_from_origin_record))
}

/// Remember the callable object a typed callback was narrowed from.
//~
//~ The object must not strongly reach `function` itself, or the entry would
//~ keep its own key alive; the erasure adapters register a fresh forwarding
//~ callable when the narrowed callback IS the object's own origin.
fn smelt_register_callable_object<F: ?Sized + 'static>(function: &::std::rc::Rc<F>, object: SmeltUnknown) {
    if let SmeltUnknown::Object(_) = &object {
        smelt_update_callable(function, |meta| meta.callable_object = Some(object));
    }
}

/// Remember the full-arity erased function a narrowing adapter forwards to.
//~
//~ An adapter that calls a wider callback through a signature with FEWER
//~ parameters (`((ctx, next) => ..) as Next`) is still that wider JavaScript
//~ function: a type assertion changes nothing at runtime, so a call reaching
//~ it through an erased `Function` must pass every argument it has. The
//~ adapter's `Rc<dyn Fn(..)>` cannot accept them, so it records the
//~ full-arity erased function here and shares its identity; erasing the
//~ adapter then answers that function. It preserves the source callable, it
//~ erases nothing.
fn smelt_register_narrowed_callable<F: ?Sized + 'static>(function: &::std::rc::Rc<F>, wide: SmeltUnknown) {
    if let SmeltUnknown::Function(wide_function) = &wide {
        let identity = smelt_canonical_function_identity(wide_function);
        smelt_update_callable(function, |meta| { meta.identity = Some(identity); meta.callable_object = Some(wide); });
    }
}

/// Recover the callable object a typed callback was narrowed from.
fn smelt_lookup_callable_object<F: ?Sized>(function: &::std::rc::Rc<F>) -> Option<SmeltUnknown> {
    smelt_read_callable(function, |meta| meta.callable_object.clone())/*@if class_value*/.or_else(|| smelt_class_of_function(function))/*@end*/
}

/// The erased value of the typed callable `function`, which `forward` makes a
/// function for and `record_length` gives its length.
//~
//~ The callable object it was read from is that value; an adapter that takes
//~ fewer arguments (`smelt_register_narrowed_callable`) is the function it
//~ forwards to. The identity link lets `===` see through the function made here:
//~ two erasures of one callable make two.
#[allow(dead_code)]
fn smelt_erase_function<F: ?Sized + 'static>(function: &::std::rc::Rc<F>, record_length: impl FnOnce(&SmeltDynCallable), forward: impl FnOnce() -> SmeltDynCallable) -> SmeltUnknown {
    let erased = match smelt_lookup_callable_object(function) {
        Some(SmeltUnknown::Function(wide)) => wide,
        Some(object) => return object,
        None => forward(),
    };
    smelt_link_function_identity(&erased, function);
    record_length(&erased);
    SmeltUnknown::Function(erased)
}

// @smelt:if class_value
/// The class that `function` is, at a constructor type.
//~
//~ It is asked for outside the callable table, which making it may write to.
fn smelt_class_of_function<F: ?Sized>(function: &::std::rc::Rc<F>) -> Option<SmeltUnknown> {
    let class = smelt_read_callable(function, |meta| meta.identity.as_ref().and_then(|identity| identity.0.class.borrow().clone()))?;
    class()
}

/// The identity of every function that is the class `class` at a constructor
/// type: that of the function the class value constructs through, so a class
/// read back from code without types is the same one.
#[allow(dead_code)]
fn smelt_class_identity(class: SmeltUnknown) -> SmeltFunctionIdentity {
    let identity = smelt_erased_callable(&class).map_or_else(SmeltFunctionIdentity::constructor, |build| smelt_canonical_function_identity(&build));
    *identity.0.class.borrow_mut() = Some(::std::rc::Rc::new(move || Some(class.clone())));
    identity
}

/// The identity of every function that is the class whose statics `frame` holds, one
/// made at each evaluation: `class` reads the class as an object.
//~
//~ It is the identity of the frame, which it does not hold: each such function does,
//~ so the class is there while one of them is asked for it, and goes with the last.
#[allow(dead_code)]
fn smelt_made_class_identity<T: 'static>(frame: &::std::rc::Rc<T>, class: fn(::std::rc::Rc<T>) -> SmeltUnknown) -> SmeltFunctionIdentity {
    let identity = smelt_canonical_function_identity(frame);
    identity.0.constructor.set(true);
    identity.0.class.borrow_mut().get_or_insert_with(|| { let frame = ::std::rc::Rc::downgrade(frame); ::std::rc::Rc::new(move || frame.upgrade().map(class)) });
    identity
}
// @smelt:end

// @smelt:if counted_calls
/// The function that the typed callable at `address` holds only a part of.
//~
//~ `f()` through an adapter `Fn(Option<f64>)` cannot say that it passes no
//~ argument; the function the adapter was made for takes a list, and can be
//~ told. The address is the callable's own, borrowed or shared: only one that
//~ is registered, and so allocated, has an entry.
#[allow(dead_code)]
fn smelt_whole_function_at(address: usize) -> Option<::std::rc::Rc<dyn Fn(Vec<SmeltUnknown>) -> Result<SmeltUnknown, Box<dyn std::error::Error>>>> {
    SMELT_CALLABLES.with(|table| table.borrow().get(address).and_then(|meta| match &meta.callable_object { Some(SmeltUnknown::Function(whole)) => Some(whole.clone()), _ => None }))
}

/// `adapted`, the erased callback of the typed callable at `address`, or that of
/// the function it holds only a part of.
#[allow(dead_code)]
fn smelt_whole_callback(address: usize, adapted: ::std::rc::Rc<dyn Fn(Vec<SmeltUnknown>) -> SmeltUnknown>) -> ::std::rc::Rc<dyn Fn(Vec<SmeltUnknown>) -> SmeltUnknown> {
    match smelt_whole_function_at(address) { Some(whole) => ::std::rc::Rc::new(move |args: Vec<SmeltUnknown>| (whole)(args).unwrap_or_else(|error| smelt_panic_throw(error))), None => adapted }
}
// @smelt:end

// @smelt:end
/// Whether two callables denote the same JavaScript function value.
//~
//~ Two allocations can denote one source function once a wrapper sits between
//~ them (an erasure adapter, or the typed callback recovered back out of one),
//~ so a bare `Rc::ptr_eq` is not sufficient. Accepts differently-typed handles
//~ because `===` can compare a typed callback against an erased one.
fn smelt_same_function_identity<L: ?Sized, R: ?Sized>(left: &::std::rc::Rc<L>, right: &::std::rc::Rc<R>) -> bool { let left_key = smelt_callable_object_key(left); let right_key = smelt_callable_object_key(right); left_key == right_key || smelt_function_identity_of(left_key) == smelt_function_identity_of(right_key) }

// @smelt:if unknown
/// Whether two erased callables are the same JavaScript function value.
fn smelt_same_erased_function(left: &::std::rc::Rc<dyn Fn(Vec<SmeltUnknown>) -> Result<SmeltUnknown, Box<dyn std::error::Error>>>, right: &::std::rc::Rc<dyn Fn(Vec<SmeltUnknown>) -> Result<SmeltUnknown, Box<dyn std::error::Error>>>) -> bool { smelt_same_function_identity(left, right) }

// @smelt:end
thread_local! {
    //~ Canonical identity of each class method, keyed by `Class::method`.
    static SMELT_METHOD_IDENTITIES: ::std::cell::RefCell<::std::collections::HashMap<&'static str, SmeltFunctionIdentity>> = ::std::cell::RefCell::new(::std::collections::HashMap::new());
}

/// The canonical JavaScript identity of one class method.
//~
//~ Minted once per key and never freed, so it is stable across every read of
//~ the method and distinct from every other function's identity.
fn smelt_method_identity(key: &'static str) -> SmeltFunctionIdentity {
    SMELT_METHOD_IDENTITIES.with(|identities| identities.borrow_mut().entry(key).or_default().clone())
}

// @smelt:if method_slots
/// Whether `function`, what a slot of an object holds, is `method`, the one its class
/// has: nothing else was assigned to it.
fn smelt_is_method<F: ?Sized>(function: &::std::rc::Rc<F>, method: &SmeltFunctionIdentity) -> bool { smelt_function_identity_of(smelt_callable_object_key(function)) == method.key() }

// @smelt:end

/// Record an erased callable's `Function.prototype.length`.
fn smelt_register_function_length<T: ?Sized + 'static>(function: &::std::rc::Rc<T>, length: f64) { smelt_canonical_function_identity(function).0.length.set(Some(length)); }

/// Record an erased callable's `Function.prototype.length` if none is known.
//~
//~ An erasure adapter and the callable it wraps are ONE JavaScript function
//~ and share one identity, so a second registration would overwrite the
//~ arity already recorded; this keeps the first (the source-declared) one.
fn smelt_register_function_length_once<T: ?Sized + 'static>(function: &::std::rc::Rc<T>, length: f64) { let identity = smelt_canonical_function_identity(function); if identity.0.length.get().is_none() { identity.0.length.set(Some(length)); } }

// @smelt:if unknown
/// Read `Function.prototype.length` off an erased value.
//~
//~ A callable object (`{ __smelt_call }`) reports the arity of the callable it
//~ carries; anything else reports `0`, which is what JavaScript answers for a
//~ value with no `length` property.
fn smelt_function_length(value: &SmeltUnknown) -> f64 { smelt_function_length_or(value, 0.0) }

/// Read `Function.prototype.length` off an erased value, answering `fallback`
/// when no representation recorded the arity.
//~
//~ Extracting an erased callable into a `SmeltErasedFunction` uses this so the
//~ struct's `length` is the function's own arity (recorded when it was
//~ erased), not the arity of the variadic signature it is read through: a
//~ `typeof f === "function" && f.length === 1` guard must see the `1` a
//~ one-parameter callback declared.
fn smelt_function_length_or(value: &SmeltUnknown, fallback: f64) -> f64 { let function = match value { SmeltUnknown::Function(function) => Some(function.clone()), SmeltUnknown::Object(object) => match object.get("__smelt_call") { Some(SmeltUnknown::Function(function)) => Some(function), _ => None }, _ => None }; let Some(function) = function else { return fallback; }; smelt_read_callable(&function, |meta| meta.identity.as_ref().and_then(|identity| identity.0.length.get())).unwrap_or(fallback) }

// @smelt:end
/// Read a typed callable's `Function.prototype.length`, answering `fallback`
/// (its static signature's arity) when no erasure recorded one.
//~
//~ A typed `Rc<dyn Fn>` can be a typed VIEW of a function whose runtime arity
//~ differs from the signature it is read through: es-toolkit `partial(fn, a)`
//~ returns a `(...args) => …` function (length 0) that TypeScript types as
//~ `(b, c) => R`. The adapter that re-types it links its identity to the
//~ erased function, so the arity that function recorded is the answer.
fn smelt_callable_length_or<F: ?Sized>(function: &::std::rc::Rc<F>, fallback: f64) -> f64 { smelt_read_callable(function, |meta| meta.identity.as_ref().and_then(|identity| identity.0.length.get())).unwrap_or(fallback) }

/// Record a callable's `Function.prototype.name` if none is known.
//~
//~ The first registration is the one made where the function value was
//~ created (its declaration's or binding's name); a later erasure of the same
//~ function through another binding must not rename it.
#[allow(dead_code)]
fn smelt_register_function_name_once<T: ?Sized + 'static>(function: &::std::rc::Rc<T>, name: &str) { let identity = smelt_canonical_function_identity(function); if identity.0.name.borrow().is_none() { *identity.0.name.borrow_mut() = Some(name.to_owned()); } }

/// Read a typed callable's `Function.prototype.name`, answering `fallback`
/// when no representation recorded one.
#[allow(dead_code)]
fn smelt_callable_name_or<F: ?Sized>(function: &::std::rc::Rc<F>, fallback: &str) -> String { smelt_read_callable(function, |meta| meta.identity.as_ref().and_then(|identity| identity.0.name.borrow().clone())).unwrap_or_else(|| fallback.to_owned()) }

// @smelt:item-end

//~ The conversions of a function between its typed and its erased form. What
//~ depends on the signature comes in as a function pointer, so a crate has one copy
//~ of each for a function type, however many places convert it. A closure that
//~ captured something would not be a pointer: the function it adapts is its
//~ argument.
// @smelt:item smelt_typed_callable when unknown & typed_callable
/// The erased `value` as a typed function: the function it was erased from when
/// that has this type, else `adapter` over it. `forwarder` wraps a function again,
/// for a callable object that is not the function it holds.
//~
//~ An object recorded against the function it holds would own a path back to its
//~ own key (object, `__smelt_call`, captured origin) and never be swept, so it is
//~ recorded against the forwarding function, an allocation only the program holds.
//~
//~ An adapter of a plain erased function records that function as the one it
//~ narrows, so erasing the adapter again answers the function itself, and a call
//~ of it does not run both adapters. The function an erased one was made from
//~ records nothing: the erased one wraps it, and an entry would keep its key alive.
//~
//~ Reading a value that holds no function is legal; only calling it throws.
#[allow(dead_code)]
fn smelt_typed_callable<F: ?Sized + 'static>(value: SmeltUnknown, adapter: fn(SmeltDynCallable) -> ::std::rc::Rc<F>, forwarder: fn(::std::rc::Rc<F>) -> ::std::rc::Rc<F>) -> ::std::rc::Rc<F> {
    let Some(function) = smelt_erased_callable(&value) else { return adapter(::std::rc::Rc::new(|_| smelt_value_not_callable())); };
    let identity = smelt_canonical_function_identity(&function);
    let is_object = matches!(value, SmeltUnknown::Object(_));
    let callback = match smelt_restore_function_origin::<::std::rc::Rc<F>>(&function) {
        Some(original) if is_object => forwarder(original),
        Some(original) => original,
        None => { let typed = adapter(function); if !is_object { smelt_register_narrowed_callable(&typed, value.clone()); } typed }
    };
    smelt_register_callable_object(&callback, value);
    smelt_link_function_identity_key(&callback, identity);
    callback
}
// @smelt:item-end

// @smelt:item smelt_erase_callable when unknown & erased_callable
/// The typed `function` as an erased value: the value it was narrowed from, else
/// `adapter` over it, one JavaScript function with it.
#[allow(dead_code)]
fn smelt_erase_callable<F: ?Sized + 'static>(function: ::std::rc::Rc<F>, length: f64, adapter: fn(::std::rc::Rc<F>) -> SmeltDynCallable) -> SmeltUnknown {
    if let Some(object) = smelt_lookup_callable_object(&function) { return object; }
    let identity = smelt_canonical_function_identity(&function);
    let origin = function.clone();
    let erased = adapter(function);
    smelt_register_function_origin(&erased, origin);
    smelt_link_function_identity_key(&erased, identity);
    smelt_register_function_length_once(&erased, length);
    SmeltUnknown::Function(erased)
}
// @smelt:item-end

//~ Arrow-valued class fields lowered as methods (decision F of
//~ `docs/design/decisions-2026-12.md`); only a program with one pays for this
//~ (`own_methods`).
// @smelt:item SMELT_OWN_METHOD_IDENTITIES when own_methods & unknown
thread_local! {
    //~ The identity of each own-property method read off a live reference
    //~ record, per record cell and `Class::method` key.
    static SMELT_OWN_METHOD_IDENTITIES: ::std::cell::RefCell<SmeltAddressTable<Vec<(&'static str, SmeltFunctionIdentity)>>> = ::std::cell::RefCell::new(SmeltAddressTable::new());
}

/// Splice an instance's own-property methods into its erased entries.
//~
//~ Each `(anchor, key, function)` goes before the entry keyed `anchor` (the
//~ own field that followed the method's source field), or after every entry
//~ when there is none or that key is absent, so the keys keep declaration
//~ order (`class_own_methods_method` in the Rust backend).
fn smelt_insert_own_methods(entries: &mut Vec<(String, SmeltUnknown)>, methods: Vec<(Option<&'static str>, String, SmeltUnknown)>) {
    for (anchor, key, function) in methods {
        let at = anchor.and_then(|anchor| entries.iter().position(|(entry, _)| entry == anchor)).unwrap_or(entries.len());
        entries.insert(at, (key, function));
    }
}

/// The JavaScript identity of an own-property method of one instance.
//~
//~ An arrow-valued class field lowered as a method (decision F of
//~ `docs/design/decisions-2026-12.md`) was a function OWNED by each instance:
//~ two reads on one instance are `===`, reads on two instances are not. Keyed
//~ by the instance's shared cell, minted on the first read and held for as
//~ long as the cell lives (`SmeltAddressTable`), so the instance keeps no
//~ token of its own and holds no reference back from it.
fn smelt_own_method_identity<T: ?Sized + 'static>(cell: &::std::rc::Rc<T>, key: &'static str) -> SmeltFunctionIdentity {
    SMELT_OWN_METHOD_IDENTITIES.with(|identities| {
        if identities.borrow().wants_sweep(cell) { smelt_sweep_address_table(identities); }
        let mut identities = identities.borrow_mut();
        let methods = identities.slot(cell, Vec::new);
        if let Some((_, identity)) = methods.iter().find(|(method, _)| *method == key) { return identity.clone(); }
        let identity = SmeltFunctionIdentity::default();
        methods.push((key, identity.clone()));
        identity
    })
}
// @smelt:item-end

//~ `Function.prototype.name` of TYPED function values (`Rc<dyn Fn>`): on the
//~ function's identity, where its length is, so an adapter linked to it and its
//~ erased form answer the same name. A named closure records it where it is
//~ created, and a `.name` read whose function is not statically known asks the
//~ allocation, through the `Rc` or a `&dyn Fn` borrowed from it (both point at
//~ the same one). Only a program that reads a function's name pays for this
//~ (`function_names`).
// @smelt:item smelt_named_function when function_names
/// Record `name` as the `Function.prototype.name` of `function`, unless it has
/// one already; answers `function`.
fn smelt_named_function<F: ?Sized + 'static>(function: ::std::rc::Rc<F>, name: impl AsRef<str>) -> ::std::rc::Rc<F> {
    smelt_register_function_name_once(&function, name.as_ref());
    function
}

/// Record that `console.log` prints `function` as a `kind` (`AsyncFunction`);
/// answers `function`.
fn smelt_function_of_kind<F: ?Sized + 'static>(kind: &'static str, function: ::std::rc::Rc<F>) -> ::std::rc::Rc<F> {
    smelt_canonical_function_identity(&function).0.kind.set(Some(kind));
    function
}

/// The `Function.prototype.name` recorded for the function `function` points
/// into, or `""` (an anonymous function's name) when none is.
fn smelt_typed_function_name<F: ?Sized>(function: &F) -> String {
    let key = ::std::ptr::from_ref(function).cast::<()>() as usize;
    SMELT_CALLABLES.with(|table| table.borrow().get(key).and_then(|meta| meta.identity.as_ref()).and_then(|identity| identity.0.name.borrow().clone())).unwrap_or_default()
}
// @smelt:item-end
