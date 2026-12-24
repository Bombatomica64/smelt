// Live erased views of typed `Map`s and `Set`s.
//
// A JavaScript `Map` or `Set` is ONE object: every reference to it, typed or
// not, sees every write. The typed containers (`SmeltJsMap`, `SmeltJsSet`,
// `SmeltPrimSet`) already share their store across clones, but erasing one
// (`IntoSmeltUnknown`) builds a marker object holding a SNAPSHOT of its
// entries. A write through the erased value (`(m as any).set(k, v)`, a static
// `Map` read through an erased class value) then landed in the snapshot, and a
// typed write after the erasure was invisible through it.
//
// A live view closes both directions. Erasing a container whose element types
// can be rebuilt from the erased carrier (`into_live_smelt_unknown`, chosen by
// the emitter) stamps one extra hook on the marker object,
// `__smelt_method:__smelt_live`: a closure over the typed handle that answers
// each erased operation against the typed store. The runtime's erased `Map`
// and `Set` methods route through it (`smelt_get_unknown_field`), and every
// reader of the marker array refreshes it from the hook first
// (`smelt_live_container_refresh`), so the snapshot is never what answers.
// Narrowing the view back to the same typed container hands out the SAME
// handle (`smelt_live_container_take`), not a copy rebuilt from the snapshot.
//
// The hook speaks one small protocol: its first argument names the operation.
//
// | op        | args         | answer                                  |
// |-----------|--------------|-----------------------------------------|
// | `get`     | key          | the value, or `undefined`               |
// | `has`     | key / member | `true` when present                     |
// | `set`     | key, value   | `undefined` (Map)                       |
// | `add`     | member       | `undefined` (Set)                       |
// | `delete`  | key / member | `true` when something was removed       |
// | `clear`   |              | `undefined`                             |
// | `size`    |              | the entry count                         |
// | `entries` |              | the marker array's fresh contents       |
// | `handoff` |              | parks a typed clone for `..._take`      |
// | `id`      |              | the typed container's identity          |
//
// A key is looked up only when it converts to the container's key type and
// back to the same JavaScript key (SameValueZero): an erased `5` asked of a
// `Map<string, V>` is a miss, as it is in JavaScript, never the key `""` a
// lossy conversion would produce.

// @smelt:item SMELT_LIVE_HOOK when unknown & live_containers
/// The marker-object key of the hook an erased `Map`/`Set` answers its live operations through.
const SMELT_LIVE_HOOK: &str = "__smelt_method:__smelt_live";

thread_local! {
    //~ The typed handle a live hook parks for `smelt_live_container_take`.
    //~ Written and taken within one call, so it never holds a stale handle.
    static SMELT_LIVE_HANDOFF: ::std::cell::RefCell<Option<Box<dyn ::std::any::Any>>> = const { ::std::cell::RefCell::new(None) };
}

/// The typed key an erased one names, when it round-trips to the same JavaScript key.
fn smelt_live_key<K: SmeltFromUnknown + Clone>(key: &SmeltUnknown, erase: impl Fn(K) -> SmeltUnknown) -> Option<K> { let typed = K::smelt_from_unknown(key.clone()); erase(typed.clone()).same_js_key(key).then_some(typed) }

/// The operation name and the first two operands of one live-hook call.
fn smelt_live_args(args: Vec<SmeltUnknown>) -> (String, SmeltUnknown, SmeltUnknown) { let mut args = args.into_iter(); let op = match args.next() { Some(SmeltUnknown::String(op)) => op.to_string(), _ => String::new() }; let first = args.next().unwrap_or(SmeltUnknown::Undefined); let second = args.next().unwrap_or(SmeltUnknown::Undefined); (op, first, second) }

/// Park `handle` for the `smelt_live_container_take` that asked for it.
fn smelt_live_park<T: 'static>(handle: T) -> SmeltUnknown { SMELT_LIVE_HANDOFF.with(|slot| *slot.borrow_mut() = Some(Box::new(handle))); SmeltUnknown::Undefined }

/// Stamp the live hook `hook` on the erased marker object `erased`.
fn smelt_live_stamp(erased: SmeltUnknown, hook: impl Fn(Vec<SmeltUnknown>) -> Result<SmeltUnknown, Box<dyn std::error::Error>> + 'static) -> SmeltUnknown { if let SmeltUnknown::Object(object) = &erased { object.insert(SMELT_LIVE_HOOK, SmeltUnknown::Function(::std::rc::Rc::new(hook))); } erased }

/// The live hook of an erased `Map`/`Set` view, if it is one.
///
/// Only the object the hook was stamped on is the view: it carries the typed
/// container's own identity. A copy of the marker object (`new Map(erased)`
/// through an erased constructor) has a fresh identity and is an independent
/// Map, so the hook it copied along does not answer for it.
fn smelt_live_hook(object: &SmeltObject) -> Option<::std::rc::Rc<dyn Fn(Vec<SmeltUnknown>) -> Result<SmeltUnknown, Box<dyn std::error::Error>>>> { match object.get(SMELT_LIVE_HOOK) { Some(SmeltUnknown::Function(hook)) => match hook(vec![SmeltUnknown::String("id".into())]) { Ok(SmeltUnknown::Number(id)) if id.to_bits() == f64::from(u32::try_from(object.id).unwrap_or(u32::MAX)).to_bits() => Some(hook), _ => None }, _ => None } }

/// Bring an erased live `Map`/`Set` marker array up to date with the typed container behind it.
///
/// The marker array is the shared `SmeltArray` every handle on the erased value reads, so one
/// refresh serves all of them. A value that is not a live view is left alone.
fn smelt_live_container_refresh(object: &SmeltObject) { let Some(hook) = smelt_live_hook(object) else { return }; for marker in ["__smelt_map", "__smelt_set", "__smelt_weakmap", "__smelt_weakset"] { if let Some(SmeltUnknown::Array(store)) = object.get(marker) && let Ok(SmeltUnknown::Array(fresh)) = hook(vec![SmeltUnknown::String("entries".into())]) { store.replace_all(fresh.into_vec()); } } }

/// Ask the live hook of `object` for one operation, when it is a live view.
fn smelt_live_container_call(object: &SmeltObject, op: &str, args: Vec<SmeltUnknown>) -> Option<SmeltUnknown> { let hook = smelt_live_hook(object)?; let mut call = Vec::with_capacity(args.len() + 1); call.push(SmeltUnknown::String(op.into())); call.extend(args); hook(call).ok() }

/// The typed container `object` is a live view of, when it is a `T`: the same handle, not a copy.
fn smelt_live_container_take<T: 'static>(object: &SmeltObject) -> Option<T> { smelt_live_container_call(object, "handoff", Vec::new())?; SMELT_LIVE_HANDOFF.with(|slot| slot.borrow_mut().take()).and_then(|parked| parked.downcast::<T>().ok()).map(|parked| *parked) }

impl<K: SmeltFromUnknown + SmeltJsKeyEq + Clone + 'static, V: SmeltFromUnknown + Clone + 'static> SmeltJsMap<K, V> {
    //~ Erase this map to a LIVE view: the `__smelt_map` marker object, plus the
    //~ hook through which erased reads and writes reach this very store.
    fn into_live_smelt_unknown(self) -> SmeltUnknown where K: IntoSmeltUnknown, V: IntoSmeltUnknown { self.into_live_smelt_unknown_with(K::into_smelt_unknown, V::into_smelt_unknown) }
    //~ The live view, its keys and values erased by `erase_key`/`erase_value`
    //~ (see `SmeltJsMap::into_smelt_unknown_with`). Lookups still compare keys
    //~ through `IntoSmeltUnknown`: an absent key is a miss whichever word erases it.
    fn into_live_smelt_unknown_with(self, erase_key: impl Fn(K) -> SmeltUnknown + 'static, erase_value: impl Fn(V) -> SmeltUnknown + 'static) -> SmeltUnknown where K: IntoSmeltUnknown { self.into_live_smelt_unknown_by(K::into_smelt_unknown, erase_key, erase_value) }
    //~ The live view of a map whose lookups compare keys as `looked_up` erases them.
    fn into_live_smelt_unknown_by(self, looked_up: fn(K) -> SmeltUnknown, erase_key: impl Fn(K) -> SmeltUnknown + 'static, erase_value: impl Fn(V) -> SmeltUnknown + 'static) -> SmeltUnknown {
        let live = self.clone();
        let snapshot = self.into_smelt_unknown_with(&erase_key, &erase_value);
        smelt_live_stamp(snapshot, move |args: Vec<SmeltUnknown>| {
            let mut map = live.clone();
            let (op, first, second) = smelt_live_args(args);
            Ok(match op.as_str() {
                "get" => smelt_live_key::<K>(&first, looked_up).and_then(|key| map.get(&key)).map_or(SmeltUnknown::Undefined, &erase_value),
                "has" => SmeltUnknown::Bool(smelt_live_key::<K>(&first, looked_up).is_some_and(|key| map.contains_key(&key))),
                "set" => { map.insert(K::smelt_from_unknown(first), V::smelt_from_unknown(second)); SmeltUnknown::Undefined }
                "delete" => SmeltUnknown::Bool(smelt_live_key::<K>(&first, looked_up).is_some_and(|key| map.remove(&key).is_some())),
                "clear" => { map.clear(); SmeltUnknown::Undefined }
                "size" => SmeltUnknown::Number(f64::from(u32::try_from(map.len()).unwrap_or(u32::MAX))),
                "entries" => SmeltUnknown::Array(map.iter().map(|(key, value)| SmeltUnknown::Array(SmeltArray::with_id(smelt_next_object_id(), vec![erase_key(key), erase_value(value)]))).collect::<Vec<_>>().into()),
                "handoff" => smelt_live_park(map),
                "id" => SmeltUnknown::Number(f64::from(u32::try_from(map.id).unwrap_or(u32::MAX))),
                _ => SmeltUnknown::Undefined,
            })
        })
    }
}

impl<T: IntoSmeltUnknown + SmeltFromUnknown + Clone + 'static> SmeltJsSet<T> {
    //~ Erase this set to a LIVE view (see `SmeltJsMap::into_live_smelt_unknown`).
    fn into_live_smelt_unknown(self) -> SmeltUnknown { self.into_live_smelt_unknown_with(T::into_smelt_unknown) }
    //~ The live view, its members erased by `erase` (see `SmeltJsMap::into_live_smelt_unknown_with`).
    fn into_live_smelt_unknown_with(self, erase: impl Fn(T) -> SmeltUnknown + 'static) -> SmeltUnknown {
        let live = self.clone();
        let snapshot = self.into_smelt_unknown_with(&erase);
        smelt_live_stamp(snapshot, move |args: Vec<SmeltUnknown>| {
            let mut set = live.clone();
            let (op, first, _) = smelt_live_args(args);
            Ok(match op.as_str() {
                "has" => SmeltUnknown::Bool(smelt_live_key::<T>(&first, T::into_smelt_unknown).is_some_and(|member| set.contains(&member))),
                "add" => { set.insert(T::smelt_from_unknown(first)); SmeltUnknown::Undefined }
                "delete" => SmeltUnknown::Bool(smelt_live_key::<T>(&first, T::into_smelt_unknown).is_some_and(|member| set.remove(&member))),
                "clear" => { set.clear(); SmeltUnknown::Undefined }
                "size" => SmeltUnknown::Number(f64::from(u32::try_from(set.len()).unwrap_or(u32::MAX))),
                "entries" => SmeltUnknown::Array(set.iter().map(&erase).collect::<Vec<_>>().into()),
                "handoff" => smelt_live_park(set),
                "id" => SmeltUnknown::Number(f64::from(u32::try_from(set.id).unwrap_or(u32::MAX))),
                _ => SmeltUnknown::Undefined,
            })
        })
    }
}
// @smelt:if prim_set

impl<T: IntoSmeltUnknown + SmeltFromUnknown + Clone + ::std::cmp::Eq + ::std::hash::Hash + 'static> SmeltPrimSet<T> {
    //~ Erase this set to a LIVE view (see `SmeltJsMap::into_live_smelt_unknown`).
    fn into_live_smelt_unknown(self) -> SmeltUnknown { self.into_live_smelt_unknown_with(T::into_smelt_unknown) }
    //~ The live view, its members erased by `erase` (see `SmeltJsMap::into_live_smelt_unknown_with`).
    fn into_live_smelt_unknown_with(self, erase: impl Fn(T) -> SmeltUnknown + 'static) -> SmeltUnknown {
        let live = self.clone();
        let snapshot = self.into_smelt_unknown_with(&erase);
        smelt_live_stamp(snapshot, move |args: Vec<SmeltUnknown>| {
            let mut set = live.clone();
            let (op, first, _) = smelt_live_args(args);
            Ok(match op.as_str() {
                "has" => SmeltUnknown::Bool(smelt_live_key::<T>(&first, T::into_smelt_unknown).is_some_and(|member| set.contains(&member))),
                "add" => { set.insert(T::smelt_from_unknown(first)); SmeltUnknown::Undefined }
                "delete" => SmeltUnknown::Bool(smelt_live_key::<T>(&first, T::into_smelt_unknown).is_some_and(|member| set.remove(&member))),
                "clear" => { set.clear(); SmeltUnknown::Undefined }
                "size" => SmeltUnknown::Number(f64::from(u32::try_from(set.len()).unwrap_or(u32::MAX))),
                "entries" => SmeltUnknown::Array(set.iter().map(&erase).collect::<Vec<_>>().into()),
                "handoff" => smelt_live_park(set),
                "id" => SmeltUnknown::Number(f64::from(u32::try_from(set.id).unwrap_or(u32::MAX))),
                _ => SmeltUnknown::Undefined,
            })
        })
    }
}
// @smelt:end
// @smelt:item-end

// Live erased views of typed arrays.
//
// The same contract as a live `Map`/`Set`, for `Array`: a JavaScript array is
// ONE object, so erasing a typed `SmeltList<T>` (`into_live_smelt_unknown`,
// chosen by the emitter when `T` can be rebuilt from the erased carrier) gives
// a `SmeltArray` whose elements ARE the typed list's. The array keeps no buffer
// of its own: every access (`len`, an index read or write, `push`, `splice`,
// a `length` write, `sort`) goes through `SmeltLiveList` to the typed storage,
// converting the elements it touches, so each costs what the typed operation
// costs plus one conversion per element, and nothing is ever stale. Narrowing
// the view back to `SmeltList<T>` hands out the SAME typed handle
// (`SmeltArray::live_typed`). A copy (`[...view]`, `Array.from(view)`,
// `slice`) snapshots the elements into an ordinary erased array, independent
// as in JavaScript.
//
// A value written through the view is converted to `T` (`SmeltFromUnknown`):
// the static type says every element is a `T`, so a write of another kind
// (only possible through `any`) stores `T`'s conversion of it.

// @smelt:item SmeltLiveList when unknown & live_arrays
/// The typed list behind a live erased array, seen element by element as erased values.
trait SmeltLiveList {
    //~ Element count.
    fn element_count(&self) -> usize;
    //~ The element at `index`, erased, or `None` past the end.
    fn element(&self, index: usize) -> Option<SmeltUnknown>;
    //~ Store `value` at `index`, growing the list with `undefined`'s conversion as JS leaves holes.
    fn set_element(&self, index: usize, value: SmeltUnknown);
    //~ Every element, erased: a copy.
    fn elements(&self) -> Vec<SmeltUnknown>;
    //~ Remove `delete` elements at `start`, insert `items` there, answer the removed ones erased.
    fn splice_elements(&self, start: usize, delete: usize, items: Vec<SmeltUnknown>) -> Vec<SmeltUnknown>;
    //~ Replace every element in place.
    fn replace_elements(&self, values: Vec<SmeltUnknown>);
    //~ The typed list itself, for narrowing back to it.
    fn typed_list(&self) -> &dyn ::std::any::Any;
    //~ Whether `value` survives the round trip through the element type, so
    //~ storing it in the typed list loses nothing.
    fn holds(&self, value: &SmeltUnknown) -> bool;
    //~ Grow to `len` elements, the new slots holes (JS `arr.length = n`).
    fn grow_with_holes(&self, len: usize);
    //~ Whether the slot at `index` is a hole.
    fn is_hole(&self, index: usize) -> bool;
    // @smelt:if list_links
    //~ The erased buffer linked to the typed list (`smelt_list_sync`), for
    //~ narrowing the view to an erased-element list. Linking asks nothing of
    //~ the elements, and builds none: a record type has no empty value.
    fn linked_storage(&self) -> ::std::rc::Rc<::std::cell::RefCell<Vec<SmeltUnknown>>>;
    // @smelt:end
}

//~ A typed list seen through a live erased array, with the conversion that erases each element.
//~
//~ `erase` is the element type's `IntoSmeltUnknown` for most lists. Where the
//~ element type erases differently from its Rust storage type's impl, the
//~ emitter hands its own typed erasure of that element type: a `(number |
//~ null)[]` stores `Option<f64>`, whose impl answers `undefined` for `None`,
//~ but the source's absent value is `null`.
struct SmeltLiveListWith<T, E> {
    //~ The typed list: the view's storage, handed back by `typed_list`.
    list: SmeltList<T>,
    //~ The erasure of one element.
    erase: E,
}

impl<T: SmeltFromUnknown + Clone + 'static, E: Fn(T) -> SmeltUnknown /*@if list_links*/+ Clone /*@end*/+ 'static> SmeltLiveList for SmeltLiveListWith<T, E> {
    fn element_count(&self) -> usize { self.list.borrow().len() }
    fn element(&self, index: usize) -> Option<SmeltUnknown> { self.list.borrow().get(index).cloned().map(|value| smelt_list_slot_unknown(value, &self.erase)) }
    //~ The value converts before the write borrow, here and in `splice_elements`: it may be, or hold, this very list.
    fn set_element(&self, index: usize, value: SmeltUnknown) { let value = T::smelt_from_unknown(value); let mut values = self.list.borrow_mut(); if index >= values.len() { values.resize_with(index.saturating_add(1), smelt_list_hole::<T>); } values[index] = value; }
    fn elements(&self) -> Vec<SmeltUnknown> { self.list.borrow().iter().cloned().map(|value| smelt_list_slot_unknown(value, &self.erase)).collect() }
    fn splice_elements(&self, start: usize, delete: usize, items: Vec<SmeltUnknown>) -> Vec<SmeltUnknown> { let items = items.into_iter().map(T::smelt_from_unknown).collect::<Vec<_>>(); let removed = { let mut values = self.list.borrow_mut(); let start = start.min(values.len()); let end = start.saturating_add(delete).min(values.len()); values.splice(start..end, items).collect::<Vec<_>>() }; removed.into_iter().map(&self.erase).collect() }
    fn replace_elements(&self, values: Vec<SmeltUnknown>) { *self.list.borrow_mut() = values.into_iter().map(T::smelt_from_unknown).collect(); }
    fn typed_list(&self) -> &dyn ::std::any::Any { &self.list }
    fn holds(&self, value: &SmeltUnknown) -> bool { smelt_live_same_content(&(self.erase)(T::smelt_from_unknown(value.clone())), value, 0) }
    fn grow_with_holes(&self, len: usize) { let mut values = self.list.borrow_mut(); if len > values.len() { values.resize_with(len, smelt_list_hole::<T>); } }
    fn is_hole(&self, index: usize) -> bool { self.list.borrow().get(index).is_some_and(smelt_list_value_is_hole) }
    // @smelt:if list_links
    fn linked_storage(&self) -> ::std::rc::Rc<::std::cell::RefCell<Vec<SmeltUnknown>>> { self.list.clone().into_linked_unknown_list(T::LIST_ITEM_KIND, self.erase.clone()).storage() }
    // @smelt:end
}

//~ The value a hole of a `SmeltList<T>` is stored as.
//~
//~ JavaScript leaves a hole where a write past the end, or a `length` grown
//~ through an erased handle, skips slots. A `number` element has an
//~ out-of-band value to spare (`smelt_number_hole`, a reserved NaN payload that
//~ any arithmetic turns into an ordinary NaN, as `undefined` becomes in JS), so
//~ a `number[]` keeps its holes. Any other element type has no such value and
//~ takes the conversion of `undefined`, as before.
fn smelt_list_hole<T: SmeltFromUnknown + 'static>() -> T {
    let hole: Box<dyn ::std::any::Any> = Box::new(smelt_number_hole());
    hole.downcast::<T>().map_or_else(|_| T::smelt_from_unknown(SmeltUnknown::Undefined), |hole| *hole)
}

//~ Whether a typed list's slot holds a hole (`smelt_list_hole`).
fn smelt_list_value_is_hole<T: 'static>(value: &T) -> bool { (value as &dyn ::std::any::Any).downcast_ref::<f64>().is_some_and(|value| smelt_is_number_hole(*value)) }

//~ A typed list's slot, erased by `erase`: a hole reads as `undefined`.
fn smelt_list_slot_unknown<T: 'static>(value: T, erase: &impl Fn(T) -> SmeltUnknown) -> SmeltUnknown { if smelt_list_value_is_hole(&value) { SmeltUnknown::Undefined } else { erase(value) } }

//~ Whether `key` names a class's prototype member or method hook on its
//~ erased view (`__smelt_method:`, `__smelt_proto:`): a function value each
//~ erasure mints afresh, which says nothing about the object's content.
fn smelt_live_member_key(key: impl SmeltJsText) -> bool { let key = key.as_js_str(); key.eq_str_prefix("__smelt_method:") || key.eq_str_prefix("__smelt_proto:") }

/// Whether two erased values hold the same content, ignoring object identity.
//~
//~ The question `SmeltLiveList::holds` asks: a value's round trip through
//~ the element type is a NEW object carrying the source's id (a record's
//~ erasure keeps its id), so identity would answer "same" for exactly the
//~ conversions that lost something. Content is compared instead: primitives
//~ by value (`NaN` matching `NaN`), arrays element-wise, objects key by key in
//~ both directions. Past a fixed depth (a cycle, or a structure too deep to be
//~ worth walking) the answer is "different", which only detaches the view
//~ early: the safe direction.
fn smelt_live_same_content(left: &SmeltUnknown, right: &SmeltUnknown, depth: usize) -> bool {
    if depth > 32 { return false; }
    match (left, right) {
        (SmeltUnknown::Number(left), SmeltUnknown::Number(right)) => left.to_bits() == right.to_bits() || (left.is_nan() && right.is_nan()),
        (SmeltUnknown::Array(left), SmeltUnknown::Array(right)) => { let (left, right) = (left.clone().into_vec(), right.clone().into_vec()); left.len() == right.len() && left.iter().zip(&right).all(|(left, right)| smelt_live_same_content(left, right, depth + 1)) }
        (SmeltUnknown::Object(left), SmeltUnknown::Object(right)) => { let left_entries = left.iter().filter(|(key, _)| !smelt_live_member_key(key)).collect::<Vec<_>>(); let right_count = right.iter().filter(|(key, _)| !smelt_live_member_key(key)).count(); left_entries.len() == right_count && left_entries.iter().all(|(key, value)| right.get(&*key.to_string_lossy()).is_some_and(|other| smelt_live_same_content(value, &other, depth + 1))) }
        (left, right) => left == right,
    }
}

impl<T: SmeltFromUnknown + Clone + 'static> SmeltList<T> {
    //~ Erase this list to a LIVE view: the erased array whose elements are this list's.
    fn into_live_smelt_unknown(self) -> SmeltUnknown where T: IntoSmeltUnknown { self.into_live_smelt_unknown_with(IntoSmeltUnknown::into_smelt_unknown) }
    //~ The live view, its elements erased by `erase` (see `SmeltLiveListWith`).
    fn into_live_smelt_unknown_with(self, erase: impl Fn(T) -> SmeltUnknown /*@if list_links*/+ Clone /*@end*/+ 'static) -> SmeltUnknown { SmeltUnknown::Array(SmeltArray { identity: SmeltArrayIdentity::owned(self.id()), values: ::std::rc::Rc::new(::std::cell::RefCell::new(Vec::new())), live: Some(::std::rc::Rc::new(::std::cell::RefCell::new(Some(::std::rc::Rc::new(SmeltLiveListWith { list: self, erase }))))) }) }
}


impl SmeltArray {
    //~ The typed list this array is a live view of, when it is a `SmeltList<T>`: the same handle, not a copy.
    fn live_typed<T: 'static>(&self) -> Option<SmeltList<T>> { self.live_view()?.typed_list().downcast_ref::<SmeltList<T>>().cloned() }
    //~ The typed list this array is still a live view of.
    fn live_view(&self) -> Option<::std::rc::Rc<dyn SmeltLiveList>> { self.live.as_ref()?.borrow().clone() }
    //~ The live view, for a write of `values`. A value the typed list cannot
    //~ hold faithfully (a `number` written into a `string[]` through `any`, an
    //~ object with more fields than the element type) DETACHES the view first:
    //~ its elements move into the array's own erased buffer and the shared
    //~ cell lets go of the typed list, so every handle on this array goes on
    //~ as an ordinary erased array, holding exactly what JavaScript wrote, and
    //~ the typed list keeps what it had (the copy semantics erasure had before
    //~ live views). `None` once detached, or when the write detaches.
    fn live_view_for(&self, values: &[SmeltUnknown]) -> Option<::std::rc::Rc<dyn SmeltLiveList>> { let live = self.live_view()?; if values.iter().all(|value| live.holds(value)) { return Some(live); } *self.values.borrow_mut() = live.elements(); if let Some(cell) = &self.live { *cell.borrow_mut() = None; } None }
}
// @smelt:item-end

// @smelt:item smelt_list_sync when unknown & list_links
//~ A typed list at an erased-element slot (`fill(nums as unknown[])`,
//~ `const all: unknown[] = nums`, the `T[]` parameter of a generic function
//~ whose `T` stays erased) is the SAME array there.
//~
//~ The erased slot is `SmeltList<SmeltUnknown>`, whose buffer cannot be the
//~ typed list's `Vec<E>`. The conversion links the two buffers instead: the
//~ erased list takes the typed list's identity and a buffer of its elements
//~ erased, and a link table entry per buffer records which side wrote last. A
//~ side that is read or written after the OTHER side was mutably borrowed
//~ first pulls the other's elements across (erasing them, or extracting each
//~ with `SmeltFromUnknown`), so a write through either handle is read through
//~ the other however long both live. Reads after reads cost nothing; only the
//~ first access after a write on the other side converts the elements. An
//~ index store or a push spelled `set_index`/`push_item` copies just that one
//~ element across (`smelt_list_mirror`).
//~
//~ A side holding writes the other has not pulled yet is HELD by the link (a
//~ strong handle on its buffer), so dropping its last list (a callee returning
//~ after `xs.reverse()` on its erased parameter) loses nothing: a later list
//~ operation of the program sees that the held side has no list left, pulls
//~ its writes into the other side, and lets the buffer go
//~ (`smelt_list_release_orphans`).
//~
//~ Cost: every entry holds `Weak`s of both buffers, so a buffer with no weak
//~ handle is not linked and its accesses skip the table. A link one of whose
//~ sides is gone is over: the other side's next access drops it, and so does
//~ the sweep a new link runs once the table has doubled. The orphan check runs
//~ once per as many list operations as there are held buffers. All three are
//~ O(1) amortized, however many lists are linked at once.
//~
//~ A value the typed element cannot hold, written through the erased side (a
//~ string pushed into a `number[]` through `unknown[]`, which TypeScript
//~ accepts), stays in the erased buffer, and the typed side's next use of the
//~ list throws a `TypeError` naming both kinds (`smelt_list_throw`): the typed
//~ code observes a value its static type excludes, which is the rule a union
//~ arm the static type excludes follows (`smelt_throw_union_arm`). The erased
//~ side keeps the value and goes on as JavaScript does. `undefined`, which is
//~ also what a slot left empty past the end holds, is the hole of a `number[]`
//~ (`smelt_list_hole`) and a value like any other elsewhere: an element
//~ type that excludes it throws.
//~
//~ The table keys are buffer addresses. Each entry holds `Weak` handles on
//~ both buffers, which keeps their allocations (so the addresses) from being
//~ reused while the entry exists.

//~ How bringing one side of a link up to date went.
enum SmeltListStep {
    //~ In step.
    Done,
    //~ A borrow is outstanding: stay out of step, and try again on the next access.
    Busy,
    //~ A buffer is gone: the link is over.
    Gone,
    //~ The erased side holds a value the typed element cannot hold: the error the typed side's next use throws.
    Foreign(SmeltPanic),
}

struct SmeltListLinkEnd {
    //~ The side that wrote last since the two were in step (0: neither).
    state: ::std::rc::Rc<::std::cell::Cell<u8>>,
    //~ This end's side: 1 typed, 2 erased.
    side: u8,
    //~ The other end's buffer address.
    other: usize,
    //~ The erased side's buffer, which a second conversion of the same typed
    //~ list hands out again: one array has one erased view.
    erased: ::std::rc::Weak<::std::cell::RefCell<Vec<SmeltUnknown>>>,
    //~ The typed side's buffer, which narrowing the erased list back to the
    //~ typed element hands out (`smelt_narrow_linked_list`).
    typed: ::std::rc::Weak<dyn ::std::any::Any>,
    //~ This end's own buffer.
    own: ::std::rc::Weak<dyn ::std::any::Any>,
    //~ A strong handle on this end's buffer while it holds writes the other
    //~ side has not pulled (see the item comment).
    held: Option<::std::rc::Rc<dyn ::std::any::Any>>,
    //~ Whether the other side refused this held side's writes (a value its
    //~ element cannot hold) since the last of them: pulling them again would
    //~ convert the whole buffer to the same answer.
    refused: ::std::cell::Cell<bool>,
    //~ Copy this side's element `index` (`usize::MAX`: none) and any change of
    //~ length to the other side. The O(1) path of an index store or a push, so
    //~ a loop alternating between the two handles never converts the whole list.
    mirror: ::std::rc::Rc<dyn Fn(usize) -> SmeltListStep>,
    //~ Refresh this side's buffer from the other's.
    pull: ::std::rc::Rc<dyn Fn() -> SmeltListStep>,
}
impl SmeltListLinkEnd {
    //~ Whether one side has no buffer left, so nothing needs keeping in step.
    //~ Writes the live side has not pulled keep the other side's buffer (`held`).
    fn is_over(&self) -> bool { self.typed.strong_count() == 0 || self.erased.strong_count() == 0 }
}

thread_local! {
    //~ Every linked buffer, by address.
    static SMELT_LIST_LINKS: ::std::cell::RefCell<::std::collections::HashMap<usize, SmeltListLinkEnd>> = ::std::cell::RefCell::new(::std::collections::HashMap::new());
    //~ The table size at which making a link sweeps the links that are over.
    static SMELT_LIST_SWEEP_AT: ::std::cell::Cell<usize> = const { ::std::cell::Cell::new(16) };
    //~ The addresses of the held ends (`SmeltListLinkEnd::held`), and their
    //~ number: with none, no list can be orphaned.
    static SMELT_LIST_HELD: ::std::cell::RefCell<::std::collections::HashSet<usize>> = ::std::cell::RefCell::new(::std::collections::HashSet::new());
    static SMELT_LIST_HELD_COUNT: ::std::cell::Cell<usize> = const { ::std::cell::Cell::new(0) };
    //~ List operations since the held ends were last checked for orphans.
    static SMELT_LIST_HELD_AGE: ::std::cell::Cell<usize> = const { ::std::cell::Cell::new(0) };
}

/// Bring the buffer `values` up to date with the list it is linked to, and
/// record a write through it (`write`).
#[inline]
fn smelt_list_sync<T>(values: &::std::rc::Rc<::std::cell::RefCell<Vec<T>>>, write: bool) {
    if SMELT_LIST_HELD_COUNT.with(::std::cell::Cell::get) != 0 { smelt_list_release_orphans(); }
    if ::std::rc::Rc::weak_count(values) == 0 { return; }
    smelt_list_sync_at(::std::rc::Rc::as_ptr(values).cast::<()>() as usize, write);
}

/// `smelt_list_sync` for the buffer at `address`, which may be linked.
fn smelt_list_sync_at(address: usize, write: bool) {
    if let Err(error) = smelt_list_settle(address, write) { smelt_list_throw(error); }
}

/// Bring the buffer at `address` up to date, or answer the error of a value
/// written through the other side that its element cannot hold.
fn smelt_list_settle(address: usize, write: bool) -> Result<(), SmeltPanic> {
    let Some((state, side, other, over, pull)) = SMELT_LIST_LINKS.with(|links| links.borrow().get(&address).map(|end| { if write { end.refused.set(false); } let last = end.state.get(); (::std::rc::Rc::clone(&end.state), end.side, end.other, end.is_over(), (last != 0 && last != end.side).then(|| ::std::rc::Rc::clone(&end.pull))) })) else { return Ok(()) };
    if over { smelt_list_unlink(address, other); return Ok(()); }
    if let Some(pull) = pull {
        match pull() {
            SmeltListStep::Done => { state.set(0); smelt_list_hold(other, false); }
            SmeltListStep::Gone => { smelt_list_unlink(address, other); return Ok(()); }
            SmeltListStep::Foreign(error) => return Err(error),
            SmeltListStep::Busy => {}
        }
    }
    if write { state.set(side); smelt_list_hold(address, true); }
    Ok(())
}

/// Copy element `index` of the buffer `values` (and any change of length) to
/// the buffer it is linked to, after an index store or a push through it.
fn smelt_list_mirror<T>(values: &::std::rc::Rc<::std::cell::RefCell<Vec<T>>>, index: usize) {
    if ::std::rc::Rc::weak_count(values) == 0 { return; }
    let address = ::std::rc::Rc::as_ptr(values).cast::<()>() as usize;
    let Some((state, side, other, mirror)) = SMELT_LIST_LINKS.with(|links| links.borrow().get(&address).map(|end| { end.refused.set(false); (::std::rc::Rc::clone(&end.state), end.side, end.other, ::std::rc::Rc::clone(&end.mirror)) })) else { return };
    match mirror(index) {
        SmeltListStep::Done => {}
        SmeltListStep::Gone => smelt_list_unlink(address, other),
        // A value the typed side cannot take stays on this side: the typed
        // side pulls it, and throws, when it next uses the list.
        SmeltListStep::Busy | SmeltListStep::Foreign(_) => { state.set(side); smelt_list_hold(address, true); }
    }
}

/// Hold (`hold`) or release the buffer of the end at `address`.
fn smelt_list_hold(address: usize, hold: bool) {
    let changed = SMELT_LIST_LINKS.with(|links| links.borrow_mut().get_mut(&address).filter(|end| end.held.is_some() != hold).map(|end| { let own = if hold { end.own.upgrade() } else { None }; ::std::mem::replace(&mut end.held, own) }));
    if changed.is_some() { smelt_list_held_changed(&[address], hold); }
}

/// Record that the ends at `addresses` are held (`hold`) or no longer are.
fn smelt_list_held_changed(addresses: &[usize], hold: bool) {
    let count = SMELT_LIST_HELD.with(|ends| { let mut ends = ends.borrow_mut(); for address in addresses { if hold { ends.insert(*address); } else { ends.remove(address); } } ends.len() });
    SMELT_LIST_HELD_COUNT.with(|total| total.set(count));
}

/// Drop both ends of the link between `address` and `other`.
fn smelt_list_unlink(address: usize, other: usize) {
    let ends = SMELT_LIST_LINKS.with(|links| { let mut links = links.borrow_mut(); [links.remove(&address), links.remove(&other)] });
    smelt_list_held_changed(&[address, other], false);
    drop(ends);
}

/// Drop every link one of whose sides is gone, once the table has doubled
/// since the last sweep.
fn smelt_list_sweep_links() {
    let (over, live) = SMELT_LIST_LINKS.with(|links| { let links = links.borrow(); if links.len() < SMELT_LIST_SWEEP_AT.with(::std::cell::Cell::get) { return (Vec::new(), None); } let over = links.iter().filter(|(_, end)| end.side == 1 && end.is_over()).map(|(address, end)| (*address, end.other)).collect::<Vec<_>>(); let live = links.len() - 2 * over.len(); (over, Some(live)) });
    for (address, other) in over { smelt_list_unlink(address, other); }
    if let Some(live) = live { SMELT_LIST_SWEEP_AT.with(|at| at.set((2 * live).max(16))); }
}

/// Pull the writes of every held side whose lists are all gone into the side
/// it is linked to, and let its buffer go (see `smelt_list_sync`). Checks the
/// held ends once per as many calls as there are.
#[cold]
fn smelt_list_release_orphans() {
    let age = SMELT_LIST_HELD_AGE.with(::std::cell::Cell::get) + 1;
    if age < SMELT_LIST_HELD_COUNT.with(::std::cell::Cell::get) { SMELT_LIST_HELD_AGE.with(|at| at.set(age)); return; }
    SMELT_LIST_HELD_AGE.with(|at| at.set(0));
    let orphans = SMELT_LIST_LINKS.with(|links| { let links = links.borrow(); SMELT_LIST_HELD.with(|held| held.borrow().iter().filter_map(|address| links.get(address).map(|end| (*address, end))).filter(|(_, end)| end.held.as_ref().is_some_and(|buffer| ::std::rc::Rc::strong_count(buffer) == 1) && (!end.refused.get() || end.is_over())).filter_map(|(address, end)| links.get(&end.other).map(|other| (address, end.other, ::std::rc::Rc::clone(&end.state), ::std::rc::Rc::clone(&other.pull)))).collect::<Vec<_>>()) });
    for (address, other, state, pull) in orphans {
        match pull() {
            SmeltListStep::Done => { state.set(0); smelt_list_hold(address, false); }
            SmeltListStep::Gone => smelt_list_unlink(address, other),
            SmeltListStep::Busy => {}
            // The other side throws when it next uses the list, or is gone by then.
            SmeltListStep::Foreign(_) => SMELT_LIST_LINKS.with(|links| if let Some(end) = links.borrow().get(&address) { end.refused.set(true); }),
        }
    }
}

/// The `TypeError` of a typed list that holds a value of another kind.
fn smelt_list_foreign(expected: &str, actual: &str) -> SmeltPanic { SmeltPanic { class: "TypeError".to_owned(), message: format!("Smelt list cast: expected {expected}, got {actual}") } }

/// Throw the `TypeError` of a typed list that holds a value of another kind.
#[cold]
#[inline(never)]
fn smelt_list_throw(error: SmeltPanic) -> ! { smelt_panic_raise(error) }

/// Run `step`, which converts erased elements to the typed element. A value
/// whose own conversion throws (`undefined` at a record) is one the element
/// cannot hold like any other, so the throw is answered: the code that runs a
/// step may be the erased side writing, or a use of an unrelated list.
fn smelt_list_typed_step(step: impl FnOnce() -> SmeltListStep) -> SmeltListStep {
    smelt_panic_catch_enter();
    let stepped = ::std::panic::catch_unwind(::std::panic::AssertUnwindSafe(step));
    smelt_panic_catch_leave();
    stepped.unwrap_or_else(|thrown| { SMELT_PANIC_VALUE.with(|slot| slot.borrow_mut().take()); match thrown.downcast::<SmeltPanic>() { Ok(error) => SmeltListStep::Foreign(*error), Err(other) => ::std::panic::resume_unwind(other) } })
}

impl SmeltUnknown {
    /// The JavaScript kind of this value, as a `TypeError` names it.
    const fn list_item_kind(&self) -> &'static str { match self { Self::Undefined => "undefined", Self::Null => "null", Self::Bool(_) => "boolean", Self::Number(_) => "number", /*@if bigint*/Self::BigInt(_) => "bigint", /*@end*/Self::String(_) => "string", Self::Symbol(_) => "symbol", Self::Function(_) => "function", Self::Array(_) => "array", _ => "object" } }
}

/// Bring `target` to `source`'s length and copy `source[index]` across, each
/// element converted by `convert`.
fn smelt_list_mirror_into<S: Clone, D>(source: &[S], target: &mut Vec<D>, index: usize, convert: &dyn Fn(S) -> Result<D, SmeltPanic>) -> SmeltListStep {
    if source.len() < target.len() { target.truncate(source.len()); }
    let start = target.len();
    for value in source.iter().skip(start) { match convert(value.clone()) { Ok(converted) => target.push(converted), Err(error) => return SmeltListStep::Foreign(error) } }
    if index < start && let (Some(value), Some(slot)) = (source.get(index), target.get_mut(index)) { match convert(value.clone()) { Ok(converted) => *slot = converted, Err(error) => return SmeltListStep::Foreign(error) } }
    SmeltListStep::Done
}

impl<T: SmeltFromUnknown + Clone + 'static> SmeltList<T> {
    //~ This list at an erased-element slot: an erased-element list with this
    //~ list's identity, linked to it (see `smelt_list_sync`). `expected` is the
    //~ element's JavaScript kind; `erase` erases one element.
    fn into_linked_unknown_list(self, expected: &'static str, erase: impl Fn(T) -> SmeltUnknown + 'static) -> SmeltList<SmeltUnknown> {
        let typed = self.storage();
        let typed_address = ::std::rc::Rc::as_ptr(&typed).cast::<()>() as usize;
        if let Some(existing) = SMELT_LIST_LINKS.with(|links| links.borrow().get(&typed_address).and_then(|end| end.erased.upgrade())) { return SmeltList::with_storage(self.id(), existing); }
        let erase = ::std::rc::Rc::new(erase);
        let erased = ::std::rc::Rc::new(::std::cell::RefCell::new(typed.borrow().iter().cloned().map(|value| smelt_list_slot_unknown(value, &*erase)).collect::<Vec<_>>()));
        let erased_address = ::std::rc::Rc::as_ptr(&erased).cast::<()>() as usize;
        let (typed_weak, erased_weak) = (::std::rc::Rc::downgrade(&typed), ::std::rc::Rc::downgrade(&erased));
        //~ Only a `number` has a value for a hole (`smelt_list_hole`).
        let holds_holes = ::std::any::TypeId::of::<T>() == ::std::any::TypeId::of::<f64>();
        //~ One erased element at the typed element type, or the error when it does not round-trip.
        let narrow: ::std::rc::Rc<dyn Fn(SmeltUnknown) -> Result<T, SmeltPanic>> = { let erase = ::std::rc::Rc::clone(&erase); ::std::rc::Rc::new(move |value: SmeltUnknown| { if matches!(value, SmeltUnknown::Undefined) && holds_holes { return Ok(smelt_list_hole::<T>()); } let held = T::smelt_from_unknown(value.clone()); if smelt_live_same_content(&erase(held.clone()), &value, 0) { Ok(held) } else { Err(smelt_list_foreign(expected, value.list_item_kind())) } }) };
        let pull_typed: ::std::rc::Rc<dyn Fn() -> SmeltListStep> = { let (typed_weak, erased_weak, narrow, erase) = (typed_weak.clone(), erased_weak.clone(), ::std::rc::Rc::clone(&narrow), ::std::rc::Rc::clone(&erase)); ::std::rc::Rc::new(move || {
            let (Some(typed), Some(erased)) = (typed_weak.upgrade(), erased_weak.upgrade()) else { return SmeltListStep::Gone };
            let Ok(source) = erased.try_borrow() else { return SmeltListStep::Busy };
            smelt_list_typed_step(|| {
                let mut values = Vec::with_capacity(source.len());
                for value in source.iter() { match narrow(value.clone()) { Ok(held) => values.push(held), Err(error) => return SmeltListStep::Foreign(error) } }
                drop(source);
                typed.try_borrow_mut().map_or(SmeltListStep::Busy, |mut target| { smelt_list_adopt_slots(&values, &erased, 0, 0, &*erase); *target = values; SmeltListStep::Done })
            })
        }) };
        let pull_erased: ::std::rc::Rc<dyn Fn() -> SmeltListStep> = { let (typed_weak, erased_weak, erase) = (typed_weak.clone(), erased_weak.clone(), ::std::rc::Rc::clone(&erase)); ::std::rc::Rc::new(move || {
            let (Some(typed), Some(erased)) = (typed_weak.upgrade(), erased_weak.upgrade()) else { return SmeltListStep::Gone };
            let Ok(source) = typed.try_borrow() else { return SmeltListStep::Busy };
            let values = source.iter().cloned().map(|value| smelt_list_slot_unknown(value, &*erase)).collect::<Vec<_>>();
            drop(source);
            erased.try_borrow_mut().map_or(SmeltListStep::Busy, |mut target| { *target = values; SmeltListStep::Done })
        }) };
        let mirror_typed: ::std::rc::Rc<dyn Fn(usize) -> SmeltListStep> = { let (typed_weak, erased_weak, erase) = (typed_weak.clone(), erased_weak.clone(), ::std::rc::Rc::clone(&erase)); ::std::rc::Rc::new(move |index| {
            let (Some(typed), Some(erased)) = (typed_weak.upgrade(), erased_weak.upgrade()) else { return SmeltListStep::Gone };
            let (Ok(source), Ok(mut target)) = (typed.try_borrow(), erased.try_borrow_mut()) else { return SmeltListStep::Busy };
            smelt_list_mirror_into(&source, &mut target, index, &|value| Ok(smelt_list_slot_unknown(value, &*erase)))
        }) };
        let mirror_erased: ::std::rc::Rc<dyn Fn(usize) -> SmeltListStep> = { let (typed_weak, erased_weak, erase) = (typed_weak.clone(), erased_weak.clone(), ::std::rc::Rc::clone(&erase)); ::std::rc::Rc::new(move |index| {
            let (Some(typed), Some(erased)) = (typed_weak.upgrade(), erased_weak.upgrade()) else { return SmeltListStep::Gone };
            let (Ok(source), Ok(mut target)) = (erased.try_borrow(), typed.try_borrow_mut()) else { return SmeltListStep::Busy };
            let held = target.len();
            let step = smelt_list_typed_step(|| smelt_list_mirror_into(&source, &mut target, index, &*narrow));
            drop(source);
            if matches!(step, SmeltListStep::Done) { smelt_list_adopt_slots(&target, &erased, held, index, &*erase); }
            step
        }) };
        let typed_any: ::std::rc::Weak<dyn ::std::any::Any> = typed_weak;
        let erased_any: ::std::rc::Weak<dyn ::std::any::Any> = erased_weak;
        let state = ::std::rc::Rc::new(::std::cell::Cell::new(0));
        smelt_list_sweep_links();
        SMELT_LIST_LINKS.with(|links| {
            let mut links = links.borrow_mut();
            links.insert(typed_address, SmeltListLinkEnd { state: ::std::rc::Rc::clone(&state), side: 1, other: erased_address, erased: ::std::rc::Rc::downgrade(&erased), typed: typed_any.clone(), own: typed_any.clone(), held: None, refused: ::std::cell::Cell::new(false), mirror: mirror_typed, pull: pull_typed });
            links.insert(erased_address, SmeltListLinkEnd { state, side: 2, other: typed_address, erased: ::std::rc::Rc::downgrade(&erased), typed: typed_any, own: erased_any, held: None, refused: ::std::cell::Cell::new(false), mirror: mirror_erased, pull: pull_erased });
        });
        SmeltList::with_storage(self.id(), erased)
    }
}

/// `array` as a `SmeltList<T>`, when `T` is the erased value itself: the two
/// hold the same elements, so the list shares the array's buffer.
fn smelt_shared_list<T: 'static>(array: &SmeltArray) -> Option<SmeltList<T>> {
    if ::std::any::TypeId::of::<T>() != ::std::any::TypeId::of::<SmeltUnknown>() { return None; }
    (&SmeltList::<SmeltUnknown>::with_storage(array.id(), array.storage()) as &dyn ::std::any::Any).downcast_ref::<SmeltList<T>>().cloned()
}

/// Whether `array` is a view of a typed list, so a write through either is one write.
fn smelt_array_is_view(array: &SmeltArray) -> bool {
    /*@if live_arrays*/if array.live_view().is_some() { return true; } /*@end*/SMELT_LIST_LINKS.with(|links| links.borrow().contains_key(&(::std::rc::Rc::as_ptr(&array.values).cast::<()>() as usize)))
}

/// Make each array in `erased[from..]` and at `index` the view of the typed list
/// `typed` now holds for it: converting an array code outside put there
/// (`(rows as unknown[]).push([3, 4])`) made a list with a buffer of its own.
/// A step is asked for by any use of either list, so `erased` may be under a read:
/// then its arrays stay as they are, and hold what they held.
fn smelt_list_adopt_slots<T: Clone + 'static>(typed: &[T], erased: &::std::cell::RefCell<Vec<SmeltUnknown>>, from: usize, index: usize, erase: &impl Fn(T) -> SmeltUnknown) {
    let Ok(mut slots) = erased.try_borrow_mut() else { return };
    for at in (from..typed.len()).chain((index < from).then_some(index)) {
        if let (Some(value), Some(slot)) = (typed.get(at), slots.get_mut(at)) && matches!(slot, SmeltUnknown::Array(_)) && let view @ SmeltUnknown::Array(_) = erase(value.clone()) && matches!(&view, SmeltUnknown::Array(array) if smelt_array_is_view(array)) { *slot = view; }
    }
}

impl SmeltList<SmeltUnknown> {
    //~ This list as an element of an erased list: the same array, never a copy.
    fn into_shared_unknown(self) -> SmeltUnknown { SmeltUnknown::Array(self.into()) }
}

/// The erased list `list` at a typed element: the typed list it is linked
/// to (one array, one buffer per element type) when that list's element is
/// `T`, else a list of its elements converted by `convert` with its identity,
/// as an unlinked conversion always was.
fn smelt_narrow_linked_list<T: 'static>(list: impl Into<SmeltList<SmeltUnknown>>, convert: impl Fn(SmeltUnknown) -> T) -> SmeltList<T> {
    let list: SmeltList<SmeltUnknown> = list.into();
    let address = ::std::rc::Rc::as_ptr(&list.values).cast::<()>() as usize;
    let linked = SMELT_LIST_LINKS.with(|links| links.borrow().get(&address).filter(|end| end.side == 2).and_then(|end| end.typed.upgrade()));
    if let Some(Ok(typed)) = linked.map(::std::rc::Rc::downcast::<::std::cell::RefCell<Vec<T>>>) { return SmeltList::with_storage(list.id(), typed); }
    SmeltList::with_id(list.id(), list.into_iter().map(convert).collect())
}
// @smelt:item-end

// @smelt:item smelt_list_check when unknown & list_links & list_check
/// The `TypeError` the next use of `list` would throw, answered instead, so the
/// `try` that use stands in catches it.
fn smelt_list_check<T>(list: &SmeltList<T>) -> Result<(), Box<dyn ::std::error::Error>> { if ::std::rc::Rc::weak_count(&list.values) == 0 { return Ok(()); } smelt_list_settle(::std::rc::Rc::as_ptr(&list.values).cast::<()>() as usize, false).map_err(|error| { SMELT_PANIC_VALUE.with(|slot| slot.borrow_mut().take()); smelt_throw(smelt_panic_error_value(&error)) }) }
// @smelt:item-end
