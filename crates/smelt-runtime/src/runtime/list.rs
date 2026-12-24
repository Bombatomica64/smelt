// The identity-bearing statically-typed list — what `Type::List` lowers to.
//
// `SmeltList<T>` is a JavaScript array: a reference identity (`id`) plus a
// *shared* backing buffer (`Rc<RefCell<Vec<T>>>`). `Clone` bumps the refcount
// and keeps the id, so a cloned handle names the same array as the original —
// identity and storage agree. That is what makes `const b = a; b.push(x)`
// observable through `a`, an array passed to a function mutable by the callee,
// and an array read back out of an object, a `Map`, or an outer array the same
// array rather than a copy.
//
// This is the same treatment `SmeltArray` (the erased array) and `SmeltJsMap`
// already have, and for the same reason: JS arrays and Maps are reference
// values. It is deliberately stronger than `SmeltJsSet`'s copy-on-write store —
// copy-on-write is not enough here, because in the motivating case two handles
// are alive at the moment of the write (the container's stored handle and the
// local alias), so `Rc::make_mut` would copy and the write would be lost.
//
// A genuine JS array copy — `[...a]`, `slice()` — goes through
// [`SmeltList::fresh_copy`], which mints a new id *and* a new buffer. Keeping
// those operations copying is what stops shared storage from becoming
// over-sharing.
//
// # No `Deref`
//
// The elements live behind a `RefCell`, so there is no `&Vec<T>` to hand out
// that could outlive the borrow — the same argument the erased `SmeltArray`
// makes. Instead the type exposes [`SmeltList::borrow`] and
// [`SmeltList::borrow_mut`], and the emitter renders a list receiver as
// `list.borrow()` / `list.borrow_mut()`. Guards live to the end of the enclosing
// statement, which is safe because emitted code is three-address: see the
// invariant documented on `FunctionEmitter::local_value`. An element whose
// value is only looked at (`f(xs[i])`, `xs[i] === y`) is read in place through
// `element_ref`, under the same statement-long borrow the copying read takes;
// where code that may write the list runs in that statement, the emitter reads
// a copy in a block instead, so the borrow ends before the code runs (see
// `smelt_mir::list_borrow`). A read receiver
// must never be rendered with `borrow_mut`, because an index expression such as
// `arr.get({ .. arr.len() .. })` takes two simultaneous borrows of one cell —
// two shared borrows are fine, a second mutable one panics "already borrowed".
//
// `Debug` is hand-written rather than derived so that it forwards to the
// backing `Vec`: `console.log([1, 2, 3])` must print `[1.0, 2.0, 3.0]`, not the
// `SmeltList { .. }` wrapper, and the shared cell must not surface as
// `RefCell { value: [..] }`. `PartialEq`/`Hash` are structural for the same
// reason — JS `===` on arrays is emitted as an id comparison by the emitter, so
// these impls serve Rust-side containers and assertions.
//
// The `#[allow(dead_code)]` attributes inside the marked region are part of the
// emitted text: a generated crate uses only the constructors its program needs.
//
// The type is emitted whenever a list is used, independently of `SmeltUnknown`;
// the `SmeltUnknown`-dependent impls (erasure, `From<SmeltArray>`, serde) are
// still emitted by `smelt-codegen-rust`'s `needs_unknown` block and have not
// moved here yet.

// @smelt:item SmeltList when smelt_list
/// One element of a list read in place: a `&T` view that keeps the list
/// borrowed while it lives, or the missing value of an out-of-range read.
#[allow(dead_code)]
pub enum SmeltElementRef<'a, T> {
    Slot(::std::cell::Ref<'a, T>),
    Missing(T),
}
impl<T> ::std::ops::Deref for SmeltElementRef<'_, T> { type Target = T; #[inline] fn deref(&self) -> &T { match self { Self::Slot(value) => value, Self::Missing(value) => value } } }
/// A JavaScript array: a reference identity plus a shared backing buffer.
pub struct SmeltList<T> {
    id: usize,
    values: ::std::rc::Rc<::std::cell::RefCell<Vec<T>>>,
}
impl<T: ::std::fmt::Debug> ::std::fmt::Debug for SmeltList<T> { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { /*@if list_groups*/smelt_list_sync(&self.values, false);/*@end*/self.values.borrow().fmt(formatter) } }
impl<T> Clone for SmeltList<T> { fn clone(&self) -> Self { Self { id: self.id, values: ::std::rc::Rc::clone(&self.values) } } }
#[allow(dead_code)]
impl<T> SmeltList<T> {
    //~ Create an identity-bearing typed list with a fresh JS reference identity.
    fn new(values: Vec<T>) -> Self { Self { id: smelt_next_object_id(), values: ::std::rc::Rc::new(::std::cell::RefCell::new(values)) } }
    //~ Reuse a caller-supplied identity so an erase/extract round-trip stays `===` equal.
    fn with_id(id: usize, values: Vec<T>) -> Self { Self { id, values: ::std::rc::Rc::new(::std::cell::RefCell::new(values)) } }
    //~ Reuse an existing shared buffer, so a re-wrap keeps aliasing the same array.
    fn with_storage(id: usize, values: ::std::rc::Rc<::std::cell::RefCell<Vec<T>>>) -> Self { Self { id, values } }
    //~ Another handle on this array's shared buffer.
    fn storage(&self) -> ::std::rc::Rc<::std::cell::RefCell<Vec<T>>> { /*@if list_groups*/smelt_list_sync(&self.values, false);/*@end*/::std::rc::Rc::clone(&self.values) }
    //~ JS reference identity of this list.
    fn id(&self) -> usize { self.id }
    //~ Borrow the backing storage for reading. The guard lives to the end of the
    //~ enclosing statement; never pair it with `borrow_mut` in one expression.
    fn borrow(&self) -> ::std::cell::Ref<'_, Vec<T>> /*@if list_groups*/where T: 'static /*@end*/{ /*@if list_groups*/if smelt_list_may_link::<T>() { smelt_list_sync(&self.values, false); } /*@end*/self.values.borrow() }
    //~ Borrow the backing storage for writing, through the shared cell — so this
    //~ takes `&self`, and every other handle on the array observes the write.
    fn borrow_mut(&self) -> ::std::cell::RefMut<'_, Vec<T>> /*@if list_groups*/where T: 'static /*@end*/{ /*@if list_groups*/if smelt_list_may_link::<T>() { smelt_list_sync(&self.values, true); } /*@end*/self.values.borrow_mut() }
    //~ The element at `index` looked at in place, or `missing()` past the end.
    //~ The list stays borrowed while the reference lives, exactly as long as the
    //~ copying read `borrow().get(index).cloned()` keeps it borrowed.
    fn element_ref(&self, index: usize, missing: impl FnOnce() -> T) -> SmeltElementRef<'_, T> /*@if list_groups*/where T: 'static /*@end*/{ ::std::cell::Ref::filter_map(self.borrow(), |values| values.get(index)).map_or_else(|_| SmeltElementRef::Missing(missing()), SmeltElementRef::Slot) }
    //~ Element count, taking its own short-lived borrow.
    fn len(&self) -> usize /*@if list_groups*/where T: 'static /*@end*/{ /*@if list_groups*/if let Some(count) = smelt_list_count(&self.values) { return count; } /*@end*/self.values.borrow().len() }
    //~ Whether the array holds no elements.
    fn is_empty(&self) -> bool /*@if list_groups*/where T: 'static /*@end*/{ /*@if list_groups*/if let Some(count) = smelt_list_count(&self.values) { return count == 0; } /*@end*/self.values.borrow().is_empty() }
    // @smelt:if list_walks
    //~ Store the elements a JavaScript sort took out and ordered: they go back
    //~ to the first positions, and what the comparator appended stays after them.
    fn store_sorted(&self, mut sorted: Vec<T>) /*@if list_groups*/where T: 'static /*@end*/{ let mut values = self.borrow_mut(); if values.len() > sorted.len() { sorted.extend(values.drain(sorted.len()..)); } *values = sorted; }
    // @smelt:end
    //~ Replace every element in place, so aliases observe the new contents.
    fn replace_all(&self, values: Vec<T>) { /*@if list_groups*/smelt_list_sync(&self.values, true);/*@end*/*self.values.borrow_mut() = values; }
}
#[allow(dead_code)]
impl<T: Clone> SmeltList<T> {
    //~ A JS array copy (`[...a]`, `slice`): same contents, a NEW identity AND a
    //~ new buffer. This is the operation that keeps sharing from over-sharing.
    fn fresh_copy(&self) -> Self { /*@if list_groups*/smelt_list_sync(&self.values, false);/*@end*/Self::new(self.values.borrow().clone()) }
    //~ Snapshot the elements. This COPIES unless this is the last handle, so
    //~ mutating the result does not write back.
    fn into_vec(self) -> Vec<T> { /*@if list_groups*/smelt_list_sync(&self.values, false);/*@end*/match ::std::rc::Rc::try_unwrap(self.values) { Ok(cell) => cell.into_inner(), Err(shared) => shared.borrow().clone() } }
    //~ The elements of a NEW array built from this one at its last use
    //~ (`[...a]`, `a.concat(b)`, `a.slice(i)`). They MOVE out when this is the
    //~ only handle on the buffer: no other list, erased view or `unknown[]` link
    //~ (whose table holds a `Weak`) can read the old array again, so reusing its
    //~ buffer is unobservable. With any other holder they are copied, exactly as
    //~ `to_vec` would.
    fn into_owned_vec(mut self) -> Vec<T> { if let Some(cell) = ::std::rc::Rc::get_mut(&mut self.values) { return ::std::mem::take(cell.get_mut()); } self.to_vec() }
    //~ `into_owned_vec` with room for `additional` more elements (`[...a, ...b]`
    //~ appends `b`), so neither the reused nor the copied buffer regrows.
    fn into_owned_vec_reserving(mut self, additional: usize) -> Vec<T> { if let Some(cell) = ::std::rc::Rc::get_mut(&mut self.values) { let mut values = ::std::mem::take(cell.get_mut()); values.reserve(additional); return values; } /*@if list_groups*/smelt_list_sync(&self.values, false);/*@end*/let source = self.values.borrow(); let mut values = Vec::with_capacity(source.len().saturating_add(additional)); values.extend(source.iter().cloned()); values }
    //~ `into_owned_vec` of the `count` elements from `start` (`a.slice(i, j)`):
    //~ the reused buffer keeps just that range, and a shared one copies just it.
    fn into_owned_range(mut self, start: usize, count: usize) -> Vec<T> /*@if list_groups*/where T: 'static /*@end*/{ if let Some(cell) = ::std::rc::Rc::get_mut(&mut self.values) { let values = cell.get_mut(); values.truncate(start.saturating_add(count)); values.drain(..start.min(values.len())); return ::std::mem::take(values); } /*@if list_groups*/if smelt_list_refusing(&self.values).is_some() { return self.slice_items(start, count); } /*@end*/self.values.borrow().iter().skip(start).take(count).cloned().collect() }
    //~ Snapshot the elements without consuming the handle.
    fn to_vec(&self) -> Vec<T> { /*@if list_groups*/smelt_list_sync(&self.values, false);/*@end*/self.values.borrow().clone() }
    //~ Read one element by index, cloned out of the shared buffer (JS `arr[i]`).
    fn get_index(&self, index: usize) -> Option<T> { /*@if list_groups*/smelt_list_sync(&self.values, false);/*@end*/self.values.borrow().get(index).cloned() }
    //~ Set the element at a numeric index, as JS `arr[i] = v`: overwrite, append at
    //~ the end, or extend with holes built by `fill`, which runs only in that case.
    fn set_index(&self, index: usize, value: T, /*@if list_groups*/mut /*@end*/fill: impl FnMut() -> T) /*@if list_groups*/where T: 'static /*@end*/{ /*@if list_groups*/if let Some(behind) = smelt_list_refusing(&self.values) { let held = self.len(); if index < held { smelt_list_splice_behind(&behind, index, 1, vec![value]); } else { smelt_list_splice_behind(&behind, held, 0, (held..index).map(|_| fill()).chain(::std::iter::once(value)).collect()); } return; } /*@end*/let mut values = self.values.borrow_mut(); if index < values.len() { values[index] = value; } else { if index > values.len() { values.resize_with(index, fill); } values.push(value); } /*@if list_groups*/drop(values); smelt_list_mirror(&self.values, index);/*@end*/}
    // @smelt:if list_groups
    //~ Append one element (JS `arr.push(v)`), keeping the views at
    //~ other element types in step by that one element (`smelt_list_sync`).
    fn push_item(&self, value: T) where T: 'static { if let Some(behind) = smelt_list_refusing(&self.values) { smelt_list_splice_behind(&behind, usize::MAX, 0, vec![value]); return; } self.values.borrow_mut().push(value); smelt_list_mirror(&self.values, usize::MAX); }
    //~ The element at `index`, asking the views at other element types for that
    //~ one element: a view may hold another the list cannot.
    fn item(&self, index: usize) -> Option<T> where T: Clone + 'static { smelt_list_item(&self.values, index) }
    //~ Take out the last element (JS `arr.pop()`), or the first (`arr.shift()`).
    //~ One the list cannot hold is taken out too, and then throws.
    fn take_item(&self, last: bool) -> Option<T> where T: Clone + 'static { let count = self.len(); let index = if last { count.checked_sub(1)? } else if count == 0 { return None } else { 0 }; let item = smelt_list_try_item(&self.values, index); self.drop_item(last); item.unwrap_or_else(|error| smelt_list_throw(error)) }
    //~ `take_item` whose answer nobody reads, so no element is looked at.
    fn drop_item(&self, last: bool) where T: 'static { let count = self.len(); if count == 0 { return; } let index = if last { count - 1 } else { 0 }; if let Some(behind) = smelt_list_refusing(&self.values) { smelt_list_splice_behind(&behind, index, 1, Vec::<T>::new()); return; } if last { self.values.borrow_mut().pop(); smelt_list_mirror(&self.values, usize::MAX); } else { self.borrow_mut().remove(0); } }
    //~ Put `items` at `index` (JS `arr.unshift(v)`), which reads no element.
    fn insert_items(&self, index: usize, items: Vec<T>) where T: 'static { self.replace_items(index, 0, items); }
    //~ Put `items` in place of the `delete` elements from `start`, which nobody reads (`arr.fill(v)`, an `arr.splice(..)` whose answer is dropped).
    fn replace_items(&self, start: usize, delete: usize, items: Vec<T>) where T: 'static { if let Some(behind) = smelt_list_refusing(&self.values) { smelt_list_splice_behind(&behind, start, delete, items); return; } self.borrow_mut().splice(start..start + delete, items).for_each(drop); }
    //~ `replace_items` answering the elements taken out (JS `arr.splice(..)`).
    //~ One the list cannot hold is taken out too, and then throws.
    fn splice_items(&self, start: usize, delete: usize, items: Vec<T>) -> Vec<T> where T: Clone + 'static { if smelt_list_refusing(&self.values).is_none() { return self.borrow_mut().splice(start..start + delete, items).collect(); } let taken = (start..start + delete).map(|index| smelt_list_try_item(&self.values, index)).collect::<Vec<_>>(); self.replace_items(start, delete, items); taken.into_iter().filter_map(|item| item.unwrap_or_else(|error| smelt_list_throw(error))).collect() }
    //~ Copies of the `count` elements from `start` (JS `arr.slice(i, j)`), asking for no other.
    fn slice_items(&self, start: usize, count: usize) -> Vec<T> where T: Clone + 'static { if smelt_list_refusing(&self.values).is_some() { return (start..start + count).filter_map(|index| self.item(index)).collect(); } self.values.borrow().iter().skip(start).take(count).cloned().collect() }
    //~ Reverse the elements in place, reading none.
    fn reverse_items(&self) where T: 'static { if let Some(behind) = smelt_list_refusing(&self.values) { smelt_list_rearrange_behind(&behind, |count| (0..count).rev().collect()); return; } self.borrow_mut().reverse(); }
    //~ Copy the `count` elements from `start` over those from `target`, as far as the list goes (JS `arr.copyWithin(..)`), reading none.
    fn copy_items(&self, target: usize, start: usize, count: usize) where T: Clone + 'static {
        if let Some(behind) = smelt_list_refusing(&self.values) { smelt_list_rearrange_behind(&behind, |len| (0..len).map(|index| if index >= target && index - target < count { start + (index - target) } else { index }).collect()); return; }
        let copied = self.slice_items(start, count);
        for (slot, item) in self.borrow_mut().iter_mut().skip(target).zip(copied) { *slot = item; }
    }
    //~ The elements read one at a time (`arr.find(..)`), so one the list cannot hold matters only where it is reached.
    fn elements(&self) -> SmeltListElements<'_, T> where T: Clone + 'static { if smelt_list_refusing(&self.values).is_some() { SmeltListElements::Each(self, (0..self.len()).map(|_| ::std::cell::OnceCell::new()).collect()) } else { SmeltListElements::Whole(self.values.borrow()) } }
    //~ Set the length (JS `arr.length = n`): cut, or grown with holes built by `fill`.
    fn set_len(&self, len: usize, mut fill: impl FnMut() -> T) where T: 'static { let count = self.len(); if let Some(behind) = smelt_list_refusing(&self.values) { smelt_list_splice_behind(&behind, len.min(count), count.saturating_sub(len), (count..len).map(|_| fill()).collect()); return; } self.values.borrow_mut().resize_with(len, fill); smelt_list_mirror(&self.values, usize::MAX); }
    // @smelt:end
    // @smelt:if list_walks
    //~ Each index below the length the walk starts with and the element there
    //~ when its turn comes, `None` once it was removed. Nothing is borrowed
    //~ between two steps, so a callback run for one may write the list.
    fn visit_slots(&self) -> impl DoubleEndedIterator<Item = (usize, Option<T>)> + '_ /*@if list_groups*/where T: 'static /*@end*/{ (0..self.len()).map(|index| (index, /*@if list_groups*/self.item(index)/*@end*//*@if !list_groups*/self.get_index(index)/*@end*/)) }
    //~ `visit_slots` without the removed elements: what a JavaScript array method
    //~ (`xs.filter(f)`) calls its callback for.
    fn visit_entries(&self) -> impl DoubleEndedIterator<Item = (usize, T)> + '_ /*@if list_groups*/where T: 'static /*@end*/{ self.visit_slots().filter_map(|(index, slot)| slot.map(|item| (index, item))) }
    //~ The elements as an iterator over the list reads them (`Array.from(xs, f)`,
    //~ Python's `map`): it ends at the first index with no element, so it reaches
    //~ one added meanwhile.
    fn iterate_entries(&self) -> impl Iterator<Item = (usize, T)> + '_ /*@if list_groups*/where T: 'static /*@end*/{ (0..).map_while(|index| /*@if list_groups*/self.item(index)/*@end*//*@if !list_groups*/self.get_index(index)/*@end*/.map(|item| (index, item))) }
    // @smelt:end
    //~ Iterate a snapshot of the elements, so the buffer is not borrowed across the loop body.
    fn iter(&self) -> ::std::vec::IntoIter<T> { /*@if list_groups*/smelt_list_sync(&self.values, false);/*@end*/self.values.borrow().clone().into_iter() }
}
impl<T> From<Vec<T>> for SmeltList<T> { fn from(values: Vec<T>) -> Self { Self::new(values) } }
impl<T> ::std::iter::FromIterator<T> for SmeltList<T> { fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self { Self::new(iter.into_iter().collect()) } }
impl<T: Clone> IntoIterator for SmeltList<T> { type Item = T; type IntoIter = ::std::vec::IntoIter<T>; fn into_iter(self) -> Self::IntoIter { self.into_vec().into_iter() } }
impl<T: Clone> IntoIterator for &SmeltList<T> { type Item = T; type IntoIter = ::std::vec::IntoIter<T>; fn into_iter(self) -> Self::IntoIter { /*@if list_groups*/smelt_list_sync(&self.values, false);/*@end*/self.values.borrow().clone().into_iter() } }
impl<T: PartialEq> PartialEq for SmeltList<T> { fn eq(&self, other: &Self) -> bool { /*@if list_groups*/smelt_list_sync(&self.values, false); smelt_list_sync(&other.values, false);/*@end*/*self.values.borrow() == *other.values.borrow() } }
impl<T: PartialEq> Eq for SmeltList<T> {}
impl<T: ::std::hash::Hash> ::std::hash::Hash for SmeltList<T> { fn hash<H: ::std::hash::Hasher>(&self, state: &mut H) { /*@if list_groups*/smelt_list_sync(&self.values, false);/*@end*/self.values.borrow().hash(state); } }
impl<T> Default for SmeltList<T> { fn default() -> Self { Self::new(Vec::new()) } }
impl<T: Clone> From<SmeltList<T>> for Vec<T> { fn from(list: SmeltList<T>) -> Self { list.into_vec() } }

// @smelt:item-end

#[cfg(test)]
mod list_tests {
    use super::SmeltList;

    /// A fresh list mints a fresh identity; `Clone` shares it *and* the buffer.
    ///
    /// Codegen inserts `.clone()` freely when a list flows through expressions
    /// and recursive calls. If those clones minted new ids, `a === a` would read
    /// `false` after any such copy, which is why `Clone` is *not* a JS array
    /// copy; and because a JS array is a reference value, the clone must also
    /// share the storage, or a write through one handle would be invisible to
    /// the other while both still claimed to be the same array.
    #[test]
    fn clone_shares_identity_and_storage_while_new_mints_one() {
        let list = SmeltList::new(vec![1, 2, 3]);
        let aliased = list.clone();
        assert_eq!(
            list.id(),
            aliased.id(),
            "Clone models another handle on the same JS array, so the id is shared"
        );
        aliased.borrow_mut().push(4);
        assert_eq!(
            list.len(),
            4,
            "a push through one handle is visible through the other"
        );
        let other = SmeltList::new(vec![1, 2, 3]);
        assert_ne!(
            list.id(),
            other.id(),
            "two separately constructed arrays are never `===` in JS"
        );
    }

    /// `fresh_copy` is the JS array copy: equal contents, a NEW identity, and an
    /// independent buffer.
    ///
    /// This is the assertion that catches over-sharing. `[...a]` and `a.slice()`
    /// are fresh arrays in JavaScript: writing to either side must not cross.
    #[test]
    fn fresh_copy_mints_a_new_identity_and_buffer() {
        let list = SmeltList::new(vec![1, 2, 3]);
        let copy = list.fresh_copy();
        assert_eq!(list.to_vec(), copy.to_vec(), "`[...a]` copies the contents");
        assert_ne!(
            list.id(),
            copy.id(),
            "`[...a] === a` is `false` in JavaScript"
        );
        copy.borrow_mut().push(4);
        assert_eq!(list.len(), 3, "a write to the copy does not reach the source");
    }

    /// `into_owned_vec` reuses the buffer of the last handle and copies a
    /// shared one.
    ///
    /// Reusing a buffer another handle can still read would let the new array
    /// and the old one share storage: a write to the new array (or the old one
    /// being emptied by the move) would show through the alias. Planted defect
    /// (Dec 11): taking the elements unconditionally (`mem::take` through
    /// `borrow_mut`) fails the alias assertions below.
    #[test]
    fn into_owned_vec_reuses_only_an_unshared_buffer() {
        let sole = SmeltList::new(vec!["a".to_owned(), "b".to_owned()]);
        let buffer = sole.borrow().as_ptr();
        let reused = sole.into_owned_vec();
        assert_eq!(reused, vec!["a".to_owned(), "b".to_owned()]);
        assert_eq!(
            reused.as_ptr(),
            buffer,
            "the last handle's elements move into the new array, uncopied"
        );

        let source = SmeltList::new(vec!["a".to_owned()]);
        let alias = source.clone();
        let mut copied = source.into_owned_vec();
        copied.push("b".to_owned());
        assert_eq!(
            alias.to_vec(),
            vec!["a".to_owned()],
            "a buffer another handle holds is copied, and the alias keeps its elements"
        );
        assert_ne!(copied.as_ptr(), alias.borrow().as_ptr());

        let mut spare = Vec::with_capacity(16);
        spare.extend([1, 2, 3, 4]);
        let sole = SmeltList::new(spare);
        let buffer = sole.borrow().as_ptr();
        let reserved = sole.into_owned_vec_reserving(8);
        assert_eq!((reserved.as_ptr(), reserved.len()), (buffer, 4));
        assert!(reserved.capacity() >= 12, "room for the appended elements");
        let source = SmeltList::new(vec![1, 2]);
        let alias = source.clone();
        let mut copied = source.into_owned_vec_reserving(1);
        copied.push(3);
        assert_eq!(copied, vec![1, 2, 3]);
        assert_eq!(alias.to_vec(), vec![1, 2], "a shared buffer is copied");

        let sole = SmeltList::new(vec![1, 2, 3, 4, 5]);
        let buffer = sole.borrow().as_ptr();
        let range = sole.into_owned_range(1, 3);
        assert_eq!(range.as_ptr(), buffer);
        assert_eq!(range, vec![2, 3, 4]);
        assert_eq!(SmeltList::new(vec![1, 2]).into_owned_range(5, 2), Vec::<i32>::new());
        let source = SmeltList::new(vec![1, 2, 3]);
        let alias = source.clone();
        assert_eq!(source.into_owned_range(1, 9), vec![2, 3]);
        assert_eq!(alias.to_vec(), vec![1, 2, 3], "a shared buffer is copied");
    }

    /// `element_ref` answers the element in place, or the caller's missing
    /// value past the end, as the copying read `get(i).cloned().unwrap_or_else`
    /// does.
    #[test]
    fn element_ref_reads_the_slot_or_the_missing_value() {
        let list = SmeltList::new(vec![String::from("a"), String::from("b")]);
        assert_eq!(*list.element_ref(1, String::new), "b");
        assert_eq!(*list.element_ref(2, || String::from("missing")), "missing");
    }

    /// The view keeps the list borrowed exactly while it lives: a write is
    /// refused during it and lands once it is dropped. The emitter therefore
    /// never renders it in a statement that runs code which may write the list.
    #[test]
    fn element_ref_borrows_the_list_while_it_lives() {
        let list = SmeltList::new(vec![1.0_f64]);
        let alias = list.clone();
        let element = list.element_ref(0, || f64::NAN);
        assert!(alias.values.try_borrow_mut().is_err(), "the view holds the borrow");
        assert_eq!(*element, 1.0);
        drop(element);
        alias.borrow_mut().push(2.0);
        assert_eq!(list.to_vec(), [1.0, 2.0], "the write lands once the view is gone");
    }

    /// `with_storage` re-wraps an existing buffer, keeping the alias.
    #[test]
    fn with_storage_keeps_aliasing_the_same_array() {
        let list = SmeltList::new(vec![1]);
        let rewrapped = SmeltList::with_storage(list.id(), list.storage());
        rewrapped.borrow_mut().push(2);
        assert_eq!(list.len(), 2, "a re-wrap names the same array");
        assert_eq!(list.id(), rewrapped.id(), "and keeps its identity");
    }

    /// `with_id` restores a caller-supplied identity for erase round-trips.
    #[test]
    fn with_id_preserves_a_round_tripped_identity() {
        let list = SmeltList::new(vec!["a"]);
        let restored = SmeltList::with_id(list.id(), vec!["a"]);
        assert_eq!(
            list.id(),
            restored.id(),
            "erasing then extracting a list must stay `===` equal"
        );
    }

    /// Equality and hashing ignore identity and compare contents.
    ///
    /// Rust-side `==` on `SmeltList` is *structural*: JS `===` on arrays is
    /// emitted as an id comparison by the emitter, so this impl is what
    /// `HashMap`/`assert_eq!` in generated code use.
    #[test]
    fn equality_and_hashing_are_structural() {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash as _, Hasher as _};

        let left = SmeltList::new(vec![1, 2]);
        let right = SmeltList::new(vec![1, 2]);
        assert_eq!(left, right, "distinct ids, equal contents compare equal");

        let mut left_hasher = DefaultHasher::new();
        let mut right_hasher = DefaultHasher::new();
        left.hash(&mut left_hasher);
        right.hash(&mut right_hasher);
        assert_eq!(
            left_hasher.finish(),
            right_hasher.finish(),
            "hashing must agree with structural equality"
        );
    }

    /// `borrow`/`borrow_mut` expose the backing `Vec`, and iteration is ordered.
    #[test]
    fn borrow_exposes_the_backing_vec() {
        let list = SmeltList::from(vec![1, 2]);
        list.borrow_mut().push(3);
        assert_eq!(list.len(), 3, "borrow_mut reaches Vec::push");
        assert_eq!(
            list.borrow().iter().copied().collect::<Vec<_>>(),
            vec![1, 2, 3],
            "iteration preserves array order"
        );
        assert_eq!(
            (&list).into_iter().collect::<Vec<_>>(),
            vec![1, 2, 3],
            "iterating a handle yields a snapshot in order"
        );
        assert_eq!(
            list.clone().into_vec(),
            vec![1, 2, 3],
            "into_vec yields the elements"
        );
        assert_eq!(
            Vec::from(list),
            vec![1, 2, 3],
            "From<SmeltList> yields the elements"
        );
    }

    /// `set_index` extends with holes, matching JS `arr[i] = v` past the end.
    #[test]
    fn set_index_extends_with_holes() {
        let list = SmeltList::new(vec![1]);
        list.set_index(3, 9, || 0);
        assert_eq!(list.to_vec(), vec![1, 0, 0, 9], "the gap is filled");
        assert_eq!(list.get_index(3), Some(9), "and the element landed");
        assert_eq!(list.get_index(9), None, "out of range reads as missing");
    }

    /// `set_index` builds a hole only when the store leaves a gap: an
    /// overwrite and an append at the end never call `fill`.
    #[test]
    fn set_index_builds_the_fill_only_for_a_gap() {
        let calls = ::std::cell::Cell::new(0_u32);
        let fill = || {
            calls.set(calls.get() + 1);
            0
        };
        let list = SmeltList::new(vec![1, 2]);
        list.set_index(0, 7, fill);
        assert_eq!((list.to_vec(), calls.get()), (vec![7, 2], 0), "overwrite");
        list.set_index(2, 8, fill);
        assert_eq!((list.to_vec(), calls.get()), (vec![7, 2, 8], 0), "append");
        list.set_index(5, 9, fill);
        assert_eq!(
            (list.to_vec(), calls.get()),
            (vec![7, 2, 8, 0, 0, 9], 2),
            "a gap of two holes builds one fill for each"
        );
    }

    /// `Default` and `FromIterator` both build identity-bearing lists.
    #[test]
    fn default_and_collect_mint_identities() {
        let empty: SmeltList<u8> = SmeltList::default();
        let collected: SmeltList<u8> = (1..=3).collect();
        assert!(empty.is_empty(), "Default is the empty array");
        assert_eq!(collected.len(), 3, "FromIterator collects every element");
        assert_ne!(
            empty.id(),
            collected.id(),
            "each construction is a distinct JS array"
        );
    }

    /// `Debug` forwards to the backing `Vec`, not the wrapper or the cell.
    ///
    /// `console.log([1, 2, 3])` prints `[1, 2, 3]`; a derived `Debug` would print
    /// `SmeltList { id: .., values: RefCell { value: [..] } }`.
    #[test]
    fn debug_prints_the_backing_vec() {
        let list = SmeltList::new(vec![1, 2, 3]);
        assert_eq!(
            format!("{list:?}"),
            "[1, 2, 3]",
            "Debug must not leak the wrapper"
        );
    }
}
