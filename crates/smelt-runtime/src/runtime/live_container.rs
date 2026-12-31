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
// | `next`    | position     | `[position, item]` at or after it, if any |
// | `handoff` |              | parks a typed clone for `..._take`      |
// | `id`      |              | the typed container's identity          |
// | `sole`    |              | `true` when only the view holds it      |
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
fn smelt_live_key<K: SmeltFromUnknown + Clone>(key: &SmeltUnknown, erase: impl Fn(K) -> SmeltUnknown) -> Option<K> { let typed = K::smelt_from_unknown(key.clone()); erase(typed.clone()).same_key(key).then_some(typed) }

/// The operation name and the first two operands of one live-hook call.
fn smelt_live_args(args: Vec<SmeltUnknown>) -> (String, SmeltUnknown, SmeltUnknown) { let mut args = args.into_iter(); let op = match args.next() { Some(SmeltUnknown::String(op)) => op.to_string(), _ => String::new() }; let first = args.next().unwrap_or(SmeltUnknown::Undefined); let second = args.next().unwrap_or(SmeltUnknown::Undefined); (op, first, second) }

/// The position and the item that a walk of a live container reaches from the position `from`.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn smelt_live_step(from: &SmeltUnknown, next: impl Fn(usize) -> usize, item: impl Fn(usize) -> Option<SmeltUnknown>) -> SmeltUnknown {
    let SmeltUnknown::Number(from) = from else { return SmeltUnknown::Undefined };
    let at = next(*from as usize);
    let Some(item) = (at != usize::MAX).then(|| item(at)).flatten() else { return SmeltUnknown::Undefined };
    SmeltUnknown::Array(vec![SmeltUnknown::Number(f64::from(u32::try_from(at).unwrap_or(u32::MAX))), item].into())
}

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
fn smelt_live_container_take<T: 'static>(object: &SmeltObject) -> Option<T> { smelt_live_container_parked(object, "handoff") }

/// What the live hook of `object` parks for the operation `op`, when it is a `T`.
fn smelt_live_container_parked<T: 'static>(object: &SmeltObject, op: &str) -> Option<T> { smelt_live_container_call(object, op, Vec::new())?; SMELT_LIVE_HANDOFF.with(|slot| slot.borrow_mut().take()).and_then(|parked| parked.downcast::<T>().ok()).map(|parked| *parked) }

impl<K: SmeltFromUnknown + SmeltKey + Clone + 'static, V: SmeltFromUnknown + Clone + 'static> SmeltJsMap<K, V> {
    //~ Erase this map to a LIVE view: the `__smelt_map` marker object, plus the
    //~ hook through which erased reads and writes reach this very store.
    // @smelt:if nested_containers
    fn into_live_smelt_unknown(self) -> SmeltUnknown where K: IntoSmeltUnknown, V: IntoSmeltUnknown { self.into_live_smelt_unknown_with(K::smelt_into_shared_unknown, V::smelt_into_shared_unknown) }
    // @smelt:else
//=     fn into_live_smelt_unknown(self) -> SmeltUnknown where K: IntoSmeltUnknown, V: IntoSmeltUnknown { self.into_live_smelt_unknown_with(K::into_smelt_unknown, V::into_smelt_unknown) }
    // @smelt:end
    //~ The live view, its keys and values erased by `erase_key`/`erase_value`
    //~ (see `SmeltJsMap::into_smelt_unknown_with`). A lookup compares keys as
    //~ `erase_key` erases them, so a key type with no impl of its own (a
    //~ function) is found too.
    fn into_live_smelt_unknown_with(self, erase_key: impl Fn(K) -> SmeltUnknown + 'static, erase_value: impl Fn(V) -> SmeltUnknown + 'static) -> SmeltUnknown {
        let live = self.clone();
        let snapshot = self.into_smelt_unknown_with(&erase_key, &erase_value);
        smelt_live_stamp(snapshot, move |args: Vec<SmeltUnknown>| {
            let mut map = live.clone();
            let (op, first, second) = smelt_live_args(args);
            Ok(match op.as_str() {
                "get" => smelt_live_key::<K>(&first, &erase_key).and_then(|key| map.get(&key)).map_or(SmeltUnknown::Undefined, &erase_value),
                "has" => SmeltUnknown::Bool(smelt_live_key::<K>(&first, &erase_key).is_some_and(|key| map.contains_key(&key))),
                "set" => { /*@if argument_aliases*/let _smelt_adopts = smelt_adopt_containers("", 0, true); /*@end*/map.insert(K::smelt_from_unknown(first), V::smelt_from_unknown(second)); SmeltUnknown::Undefined }
                "delete" => SmeltUnknown::Bool(smelt_live_key::<K>(&first, &erase_key).is_some_and(|key| map.remove(&key).is_some())),
                "clear" => { map.clear(); SmeltUnknown::Undefined }
                "size" => SmeltUnknown::Number(f64::from(u32::try_from(map.len()).unwrap_or(u32::MAX))),
                "entries" => SmeltUnknown::Array(map.iter().map(|(key, value)| SmeltUnknown::Array(SmeltArray::with_id(smelt_next_object_id(), vec![erase_key(key), erase_value(value)]))).collect::<Vec<_>>().into()),
                "next" => smelt_live_step(&first, |from| map.smelt_next_position(from), |at| map.smelt_entry_at(at).map(|(key, value)| SmeltUnknown::Array(SmeltArray::with_id(smelt_next_object_id(), vec![erase_key(key), erase_value(value)])))),
                "handoff" => smelt_live_park(map),
                /*@if argument_aliases*/"sole" => smelt_live_park(::std::rc::Rc::strong_count(&map.store) == 2),/*@end*/
                "id" => SmeltUnknown::Number(f64::from(u32::try_from(map.id).unwrap_or(u32::MAX))),
                _ => SmeltUnknown::Undefined,
            })
        })
    }
}

impl<T: SmeltKey + SmeltFromUnknown + Clone + 'static> SmeltJsSet<T> {
    //~ Erase this set to a LIVE view (see `SmeltJsMap::into_live_smelt_unknown`).
    // @smelt:if nested_containers
    fn into_live_smelt_unknown(self) -> SmeltUnknown where T: IntoSmeltUnknown { self.into_live_smelt_unknown_with(T::smelt_into_shared_unknown) }
    // @smelt:else
//=     fn into_live_smelt_unknown(self) -> SmeltUnknown where T: IntoSmeltUnknown { self.into_live_smelt_unknown_with(T::into_smelt_unknown) }
    // @smelt:end
    //~ The live view, its members erased by `erase` (see `SmeltJsMap::into_live_smelt_unknown_with`).
    fn into_live_smelt_unknown_with(self, erase: impl Fn(T) -> SmeltUnknown + 'static) -> SmeltUnknown {
        let live = self.clone();
        let snapshot = self.into_smelt_unknown_with(&erase);
        smelt_live_stamp(snapshot, move |args: Vec<SmeltUnknown>| {
            let mut set = live.clone();
            let (op, first, _) = smelt_live_args(args);
            Ok(match op.as_str() {
                "has" => SmeltUnknown::Bool(smelt_live_key::<T>(&first, &erase).is_some_and(|member| set.contains(&member))),
                "add" => { /*@if argument_aliases*/let _smelt_adopts = smelt_adopt_containers("", 0, true); /*@end*/set.insert(T::smelt_from_unknown(first)); SmeltUnknown::Undefined }
                "delete" => SmeltUnknown::Bool(smelt_live_key::<T>(&first, &erase).is_some_and(|member| set.remove(&member))),
                "clear" => { set.clear(); SmeltUnknown::Undefined }
                "size" => SmeltUnknown::Number(f64::from(u32::try_from(set.len()).unwrap_or(u32::MAX))),
                "entries" => SmeltUnknown::Array(set.iter().map(&erase).collect::<Vec<_>>().into()),
                "next" => smelt_live_step(&first, |from| set.smelt_next_position(from), |at| set.smelt_member_at(at).map(&erase)),
                "handoff" => smelt_live_park(set),
                /*@if argument_aliases*/"sole" => smelt_live_park(::std::rc::Rc::strong_count(&set.store) == 2),/*@end*/
                "id" => SmeltUnknown::Number(f64::from(u32::try_from(set.id).unwrap_or(u32::MAX))),
                _ => SmeltUnknown::Undefined,
            })
        })
    }
}
// @smelt:if prim_set

// @smelt:if nested_containers
impl<T: SmeltFromUnknown + Clone + ::std::cmp::Eq + ::std::hash::Hash + 'static> SmeltPrimSet<T> {
// @smelt:else
//= impl<T: IntoSmeltUnknown + SmeltFromUnknown + Clone + ::std::cmp::Eq + ::std::hash::Hash + 'static> SmeltPrimSet<T> {
// @smelt:end
    //~ Erase this set to a LIVE view (see `SmeltJsMap::into_live_smelt_unknown`).
    fn into_live_smelt_unknown(self) -> SmeltUnknown /*@if nested_containers*/where T: IntoSmeltUnknown /*@end*/{ self.into_live_smelt_unknown_with(T::into_smelt_unknown) }
    //~ The live view, its members erased by `erase` (see `SmeltJsMap::into_live_smelt_unknown_with`).
    fn into_live_smelt_unknown_with(self, erase: impl Fn(T) -> SmeltUnknown + 'static) -> SmeltUnknown {
        let live = self.clone();
        let snapshot = self.into_smelt_unknown_with(&erase);
        smelt_live_stamp(snapshot, move |args: Vec<SmeltUnknown>| {
            let mut set = live.clone();
            let (op, first, _) = smelt_live_args(args);
            Ok(match op.as_str() {
                "has" => SmeltUnknown::Bool(smelt_live_key::<T>(&first, &erase).is_some_and(|member| set.contains(&member))),
                "add" => { /*@if argument_aliases*/let _smelt_adopts = smelt_adopt_containers("", 0, true); /*@end*/set.insert(T::smelt_from_unknown(first)); SmeltUnknown::Undefined }
                "delete" => SmeltUnknown::Bool(smelt_live_key::<T>(&first, &erase).is_some_and(|member| set.remove(&member))),
                "clear" => { set.clear(); SmeltUnknown::Undefined }
                "size" => SmeltUnknown::Number(f64::from(u32::try_from(set.len()).unwrap_or(u32::MAX))),
                "entries" => SmeltUnknown::Array(set.iter().map(&erase).collect::<Vec<_>>().into()),
                "next" => smelt_live_step(&first, |from| set.smelt_next_position(from), |at| set.smelt_member_at(at).map(&erase)),
                "handoff" => smelt_live_park(set),
                /*@if argument_aliases*/"sole" => smelt_live_park(::std::rc::Rc::strong_count(&set.store) == 2),/*@end*/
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
    //~ Whether the element type has a value that reads as `undefined`, for a hole.
    fn holds_holes(&self) -> bool;
    //~ Grow to `len` elements, the new slots holes (JS `arr.length = n`).
    fn grow_with_holes(&self, len: usize);
    //~ Leave a hole in the slot at `index` (JS `delete arr[index]`).
    fn vacate(&self, index: usize);
    //~ Whether the slot at `index` is a hole.
    fn is_hole(&self, index: usize) -> bool;
    // @smelt:if list_links
    //~ The erased buffer linked to the typed list (`smelt_list_sync`), for
    //~ narrowing the view to an erased-element list. Linking asks nothing of
    //~ the elements, and builds none: a record type has no empty value.
    fn linked_storage(&self) -> ::std::rc::Rc<::std::cell::RefCell<Vec<SmeltUnknown>>>;
    //~ The erased list linked to the typed one, which may hold values the typed element cannot.
    fn widened(&self) -> SmeltList<SmeltUnknown>;
    // @smelt:end
}

//~ A typed list seen through a live erased array, with the conversion that erases each element.
//~
//~ `erase` is the element type's `IntoSmeltUnknown` for most lists. Where the
//~ element type erases differently from its Rust storage type's impl, the
//~ emitter hands its own typed erasure of that element type: a `(number |
//~ null)[]` stores `Option<f64>`, whose impl answers `undefined` for `None`,
//~ but the source's absent value is `null`.
struct SmeltLiveListWith<T, E, R> {
    //~ The typed list: the view's storage, handed back by `typed_list`.
    list: SmeltList<T>,
    //~ The erasure of one element.
    erase: E,
    //~ The element an erased value is.
    restore: R,
    // @smelt:if list_links
    //~ The erased list linked to the typed one, which refuses what the element
    //~ type cannot hold. `None` where only `restore` reads an element.
    link: Option<fn(SmeltList<T>, E) -> SmeltList<SmeltUnknown>>,
    // @smelt:end
}

impl<T: Clone + 'static, E: Fn(T) -> SmeltUnknown /*@if list_links*/+ Clone /*@end*/+ 'static, R: Fn(SmeltUnknown) -> T /*@if list_links*/+ Clone /*@end*/+ 'static> SmeltLiveList for SmeltLiveListWith<T, E, R> {
    fn element_count(&self) -> usize { self.list.borrow().len() }
    fn element(&self, index: usize) -> Option<SmeltUnknown> { self.list.borrow().get(index).cloned().map(|value| smelt_list_slot_unknown(value, &self.erase)) }
    //~ The value converts before the write borrow, here and in `splice_elements`: it may be, or hold, this very list.
    fn set_element(&self, index: usize, value: SmeltUnknown) { /*@if argument_aliases*/let _smelt_adopts = smelt_adopt_containers("", 0, true); /*@end*/let value = (self.restore)(value); let mut values = self.list.borrow_mut(); if index < values.len() { values[index] = value; return; } if index > values.len() { values.resize_with(index, || smelt_list_hole_from(&self.restore)); } values.push(value); }
    fn elements(&self) -> Vec<SmeltUnknown> { self.list.borrow().iter().cloned().map(|value| smelt_list_slot_unknown(value, &self.erase)).collect() }
    fn splice_elements(&self, start: usize, delete: usize, items: Vec<SmeltUnknown>) -> Vec<SmeltUnknown> { /*@if argument_aliases*/let _smelt_adopts = smelt_adopt_containers("", 0, true); /*@end*/let items = items.into_iter().map(&self.restore).collect::<Vec<_>>(); let removed = { let mut values = self.list.borrow_mut(); let start = start.min(values.len()); let end = start.saturating_add(delete).min(values.len()); values.splice(start..end, items).collect::<Vec<_>>() }; removed.into_iter().map(&self.erase).collect() }
    fn replace_elements(&self, values: Vec<SmeltUnknown>) { /*@if argument_aliases*/let _smelt_adopts = smelt_adopt_containers("", 0, true); /*@end*/*self.list.borrow_mut() = values.into_iter().map(&self.restore).collect(); }
    fn typed_list(&self) -> &dyn ::std::any::Any { &self.list }
    fn holds(&self, value: &SmeltUnknown) -> bool { smelt_converted(|| (self.restore)(value.clone())).is_ok_and(|held| smelt_live_same_content(&(self.erase)(held), value, 0)) }
    fn holds_holes(&self) -> bool { smelt_converted(|| smelt_list_hole_from(&self.restore)).is_ok_and(|hole| matches!(smelt_list_slot_unknown(hole, &self.erase), SmeltUnknown::Undefined)) }
    fn grow_with_holes(&self, len: usize) { let mut values = self.list.borrow_mut(); if len > values.len() { values.resize_with(len, || smelt_list_hole_from(&self.restore)); } }
    fn vacate(&self, index: usize) { let hole = smelt_list_hole_from(&self.restore); if let Some(slot) = self.list.borrow_mut().get_mut(index) { *slot = hole; } }
    fn is_hole(&self, index: usize) -> bool { self.list.borrow().get(index).is_some_and(smelt_list_value_is_hole) }
    // @smelt:if list_links
    fn linked_storage(&self) -> ::std::rc::Rc<::std::cell::RefCell<Vec<SmeltUnknown>>> { if let Ok(erased) = (self.list.storage() as ::std::rc::Rc<dyn ::std::any::Any>).downcast() { return erased; } self.link.map_or_else(|| self.widened(), |link| link(self.list.clone(), self.erase.clone())).storage() }
    fn widened(&self) -> SmeltList<SmeltUnknown> { let restore = self.restore.clone(); let (typed, erased) = smelt_erased_link(move |_, value| restore(value), self.erase.clone()); match self.list.clone().try_linked_view(erased, typed) { Ok(list) => list, Err(error) => smelt_list_throw(error) } }
    // @smelt:end
}

//~ `list` seen through a live erased array, where its element type is read back
//~ from an erased value.
fn smelt_live_list<T: SmeltFromUnknown + Clone + 'static>(list: SmeltList<T>, erase: impl Fn(T) -> SmeltUnknown /*@if list_links*/+ Clone /*@end*/+ 'static) -> ::std::rc::Rc<dyn SmeltLiveList> {
    ::std::rc::Rc::new(SmeltLiveListWith { list, erase, restore: T::smelt_from_unknown/*@if list_links*/, link: Some(|list, erase| list.into_linked_unknown_list(T::LIST_ITEM_KIND, erase))/*@end*/ })
}

//~ The value a hole of a `SmeltList<T>` is stored as.
//~
//~ JavaScript leaves a hole where a write past the end, or a `length` grown
//~ through an erased handle, skips slots. A `number` element has an
//~ out-of-band value to spare (`smelt_number_hole`, a reserved NaN payload that
//~ any arithmetic turns into an ordinary NaN, as `undefined` becomes in JS), so
//~ a `number[]` keeps its holes. Any other element type has no such value and
//~ takes the conversion of `undefined`, as before.
fn smelt_list_hole_from<T: 'static>(restore: &impl Fn(SmeltUnknown) -> T) -> T {
    let hole: Box<dyn ::std::any::Any> = Box::new(smelt_number_hole());
    hole.downcast::<T>().map_or_else(|_| restore(SmeltUnknown::Undefined), |hole| *hole)
}

//~ Whether a typed list's slot holds a hole (`smelt_list_hole_from`).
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

// @smelt:if list_links
/// A hash two values of the same content share (`smelt_live_same_content`).
fn smelt_live_content_hash(value: &SmeltUnknown, depth: usize) -> u64 {
    use ::std::hash::{Hash, Hasher};
    let mut hasher = ::std::collections::hash_map::DefaultHasher::new();
    match value {
        SmeltUnknown::Number(number) => if number.is_nan() { 0_u8.hash(&mut hasher) } else { number.to_bits().hash(&mut hasher) },
        SmeltUnknown::Bool(value) => value.hash(&mut hasher),
        SmeltUnknown::String(text) => text.hash(&mut hasher),
        SmeltUnknown::Array(array) => array.len().hash(&mut hasher),
        //~ Own keys have no order there, so their hashes are summed. Two levels tell rows apart.
        SmeltUnknown::Object(object) if depth < 2 => object.iter().filter(|(key, _)| !smelt_live_member_key(key)).map(|(key, value)| { let mut entry = ::std::collections::hash_map::DefaultHasher::new(); key.to_string_lossy().hash(&mut entry); smelt_live_content_hash(&value, depth + 1).hash(&mut entry); entry.finish() }).fold(0_u64, u64::wrapping_add).hash(&mut hasher),
        _ => {}
    }
    hasher.finish()
}

// @smelt:end
impl<T: SmeltFromUnknown + Clone + 'static> SmeltList<T> {
    //~ Erase this list to a LIVE view: the erased array whose elements are this list's.
    //~ A container among them is shown as a live view of itself in the same way.
    // @smelt:if nested_containers
    fn into_live_smelt_unknown(self) -> SmeltUnknown where T: IntoSmeltUnknown { self.into_live_smelt_unknown_with(T::smelt_into_shared_unknown) }
    // @smelt:else
//=     fn into_live_smelt_unknown(self) -> SmeltUnknown where T: IntoSmeltUnknown { self.into_live_smelt_unknown_with(IntoSmeltUnknown::into_smelt_unknown) }
    // @smelt:end
    //~ The live view, its elements erased by `erase` (see `SmeltLiveListWith`).
    fn into_live_smelt_unknown_with(self, erase: impl Fn(T) -> SmeltUnknown /*@if list_links*/+ Clone /*@end*/+ 'static) -> SmeltUnknown { /*@if list_links*/if let Some(erased) = self.erased_view() { return SmeltUnknown::Array(erased.into()); } /*@end*/SmeltUnknown::Array(SmeltArray { identity: SmeltArrayIdentity::owned(self.id()), values: ::std::rc::Rc::new(::std::cell::RefCell::new(Vec::new())), live: Some(::std::rc::Rc::new(::std::cell::RefCell::new(Some(smelt_live_list(self, erase))))) }) }
}

// @smelt:if callback_list_views
impl<T: Clone + 'static> SmeltList<T> {
    //~ The live view of a list whose elements `restore` reads back: a function has no
    //~ `SmeltFromUnknown`.
    fn into_live_smelt_unknown_through(self, erase: impl Fn(T) -> SmeltUnknown /*@if list_links*/+ Clone /*@end*/+ 'static, restore: impl Fn(SmeltUnknown) -> T /*@if list_links*/+ Clone /*@end*/+ 'static) -> SmeltUnknown {
        /*@if list_links*/if let Some(erased) = self.erased_view() { return SmeltUnknown::Array(erased.into()); }/*@end*/
        let identity = SmeltArrayIdentity::owned(self.id());
        let live = SmeltLiveListWith { list: self, erase, restore/*@if list_links*/, link: None/*@end*/ };
        SmeltUnknown::Array(SmeltArray { identity, values: ::std::rc::Rc::default(), live: Some(::std::rc::Rc::new(::std::cell::RefCell::new(Some(::std::rc::Rc::new(live))))) })
    }
}
// @smelt:end

impl SmeltArray {
    //~ The typed list this array is a live view of, when it is a `SmeltList<T>`: the same handle, not a copy.
    fn live_typed<T: 'static>(&self) -> Option<SmeltList<T>> { self.live_view()?.typed_list().downcast_ref::<SmeltList<T>>().cloned() }
    // @smelt:if list_links
    //~ Let this array hold what the element type of the list it views does not
    //~ (`const o: any = { xs: [1] }` read as a `(number | null)[]`): every
    //~ handle on it moves to the erased list linked to that typed list.
    fn widen_view(&self) {
        let (Some(live), Some(cell)) = (self.live_view(), &self.live) else { return };
        if live.typed_list().is::<SmeltList<SmeltUnknown>>() { return; }
        *cell.borrow_mut() = Some(smelt_live_list(live.widened(), |value: SmeltUnknown| value));
    }
    // @smelt:end
    //~ The typed list this array is still a live view of.
    fn live_view(&self) -> Option<::std::rc::Rc<dyn SmeltLiveList>> { self.live.as_ref()?.borrow().clone() }
    //~ The live view, for a write of `values`. A value the typed list cannot
    //~ hold faithfully (a `number` written into a `string[]` through `any`, an
    //~ object with more fields than the element type) DETACHES the view first:
    //~ its elements move into the array's own erased buffer and the shared
    //~ cell lets go of the typed list, so every handle on this array goes on
    //~ as an ordinary erased array, holding exactly what JavaScript wrote, and
    //~ the typed list keeps what it had (the copy semantics erasure had before
    //~ live views). So does one after which the array has `len` elements, when that
    //~ leaves holes the list cannot hold. `None` once detached, or when the write detaches.
    fn live_view_for(&self, len: usize, values: &[SmeltUnknown]) -> Option<::std::rc::Rc<dyn SmeltLiveList>> { let live = self.live_view()?; if values.iter().all(|value| live.holds(value)) && (len <= live.element_count().saturating_add(values.len()) || live.holds_holes()) { return Some(live); } *self.values.borrow_mut() = live.elements(); if let Some(cell) = &self.live { *cell.borrow_mut() = None; } None }
}
// @smelt:item-end
