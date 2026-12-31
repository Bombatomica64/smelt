// A Python list that holds an item its static type does not have.
//
// `a.append("s")` through an `Any` reaches a list every typed name of which is
// a `list[int]`. Python keeps the item: whoever takes any value (`print`,
// `len`, `==`, a name typed `Any`) sees it, and only typed code that needs the
// item as an `int` has nothing to answer it with.
//
// The list then has a second buffer, of dynamic values, linked to the typed one
// as an erased view of a TypeScript array is (`list_link.rs`). While the wide
// buffer holds such an item, a stray, the typed one is out of date and stays
// so: what needs no typed item is answered by the wide view, one item is
// carried across alone, and any other typed use raises a `TypeError`.

// @smelt:item smelt_py_ahead when py_wide
/// How one item crosses between a typed list and its wide view while the two
/// are out of step.
//~ The list's own methods know no more of `T` than that it is `Clone`, so the
//~ item crosses through the first slot of the typed buffer, which holds
//~ nothing anyone reads while it is out of date.
struct SmeltPyCarry {
    //~ Puts the wide view's item at an index there.
    take: Box<dyn Fn(usize) -> SmeltListStep>,
    //~ The same of the typed item that equals it, or nothing.
    equal: Box<dyn Fn(usize)>,
    //~ Puts the item there at an index of the wide view, or at its end.
    give: Box<dyn Fn(usize)>,
}

/// The buffer a list shares with every name of it.
type SmeltPyBuffer<T> = ::std::rc::Rc<::std::cell::RefCell<Vec<T>>>;

impl SmeltPyCarry {
    fn new<T: SmeltPyTyped>(typed: &SmeltPyBuffer<T>, wide: &SmeltPyBuffer<SmeltPyValue>) -> Self {
        let (typed, wide) = (::std::rc::Rc::downgrade(typed), ::std::rc::Rc::downgrade(wide));
        let held = { let wide = wide.clone(); move |index: usize| wide.upgrade()?.borrow().get(index).cloned() };
        let put = { let typed = typed.clone(); move |item: Option<T>| drop(typed.upgrade().map(|typed| typed.replace(item.into_iter().collect()))) };
        let (seen, show) = (held.clone(), put.clone());
        Self {
            take: Box::new(move |index| match held(index).map(|item| smelt_py_list_item(&item)).transpose() {
                Ok(item) => { put(item); SmeltListStep::Done }
                Err(error) => SmeltListStep::Foreign(error),
            }),
            equal: Box::new(move |index| show(seen(index).and_then(|item| T::from_py_key(&item).filter(|typed| typed.clone().into_py_value() == item)))),
            give: Box::new(move |index| {
                let (Some(typed), Some(wide)) = (typed.upgrade(), wide.upgrade()) else { return };
                let Some(item) = typed.borrow().first().cloned() else { return };
                let (item, mut wide) = (item.into_py_value(), wide.borrow_mut());
                let stale = match wide.get_mut(index) { Some(slot) => Some(::std::mem::replace(slot, item)), None => { wide.push(item); None } };
                drop(wide);
                drop(stale);
            }),
        }
    }
}

/// `value` as an item of a typed list, or the error of the typed use of a list
/// that holds it.
fn smelt_py_list_item<T: SmeltPyTyped>(value: &SmeltPyValue) -> Result<T, SmeltPanic> {
    T::from_py_value(value).ok_or_else(|| SmeltPanic { class: SMELT_PY_STRAY.to_owned(), message: format!("expected {}, got {}: the list was given an item of another type", T::py_type_name(), value.type_name()) })
}

/// The class of the error for an item a Python list cannot hold. A list of
/// TypeScript code throws a JavaScript `TypeError` for one.
const SMELT_PY_STRAY: &str = "a stray in a Python list";

/// The wide view of the list `values` while it holds writes the list has not
/// taken.
fn smelt_py_ahead<T>(values: &SmeltPyBuffer<T>) -> Option<SmeltList<SmeltPyValue>> {
    if ::std::rc::Rc::weak_count(values) == 0 { return None; }
    let address = smelt_list_address(values);
    let wide = SMELT_LIST_LINKS.with(|links| { let links = links.borrow(); if smelt_list_is_current(&links, address, None) { None } else { smelt_list_view(&links, address, None) } })?;
    Some(SmeltList::with_storage(address, wide))
}

/// The list `value` holds, or a list of the entries of a dictionary's view, at
/// the item type `T`, whatever the items are.
fn smelt_py_list_with<T: SmeltPyTyped>(value: &SmeltPyValue) -> SmeltList<T> {
    if value.type_name() == "list" && let Some(list) = SmeltList::from_py_value(value) { return list; }
    smelt_py_iterated(value).map_or_else(|error| smelt_panic_throw(error), |items| {
        let list = SmeltList::new(Vec::new());
        list.clone().into_wide_list().borrow_mut().extend(items);
        list
    })
}

/// The end of the link between the buffers at `address` and `other`.
fn smelt_py_link_end(address: usize, other: usize) -> Option<::std::rc::Rc<SmeltListLinkEnd>> {
    SMELT_LIST_LINKS.with(|links| links.borrow().get(&address)?.ends.iter().find(|end| end.other == other).cloned())
}

/// Record that the buffer at `address` cannot take what the one at `other`
/// holds, so that no use of it converts the whole list again to find out.
fn smelt_py_refuse(address: usize, other: usize) {
    if let Some(end) = smelt_py_link_end(other, address) { end.refused.set(true); }
}

/// The link of the list `values` to its wide view, when that holds a stray.
fn smelt_py_stray_link<T>(values: &SmeltPyBuffer<T>) -> Option<::std::rc::Rc<SmeltListLinkEnd>> {
    if ::std::rc::Rc::weak_count(values) == 0 { return None; }
    let address = smelt_list_address(values);
    let refused = || SMELT_LIST_LINKS.with(|links| {
        let links = links.borrow();
        let is_refused = |other: usize| links.get(&other).is_some_and(|node| node.ends.iter().any(|end| end.other == address && end.refused.get()));
        links.get(&address)?.ends.iter().find(|end| end.carry.get().is_some() && end.is_behind() && is_refused(end.other)).cloned()
    });
    if let Some(link) = refused() { return Some(link); }
    if smelt_list_settle(address, false).is_ok() { None } else { refused() }
}

/// The item at `index` of a list that holds a stray: `None` for any other list.
#[allow(clippy::option_option)]
fn smelt_py_stray_item<T: Clone>(values: &SmeltPyBuffer<T>, index: usize) -> Option<Option<T>> {
    let link = smelt_py_stray_link(values)?;
    if let SmeltListStep::Foreign(error) = (link.carry.get()?.take)(index) { smelt_list_throw(error); }
    Some(values.borrow().first().cloned())
}

/// Store `value` at `index`, or at the end (`usize::MAX`), of a list that holds
/// a stray, which it still does. Answers the value for any other list.
fn smelt_py_stray_put<T>(values: &SmeltPyBuffer<T>, index: usize, value: T) -> Option<T> {
    let Some(link) = smelt_py_stray_link(values) else { return Some(value) };
    let carry = link.carry.get()?;
    drop(values.replace(::std::vec![value]));
    (carry.give)(index);
    let address = smelt_list_address(values);
    smelt_list_wrote(link.other, Some(address));
    //~ The value may have replaced the only stray.
    if index != usize::MAX && let Some(end) = smelt_py_link_end(link.other, address) { end.refused.set(false); }
    None
}

/// Whether two lists of one type are equal when one of them holds a stray.
fn smelt_py_stray_eq<T: PartialEq>(left: &SmeltPyBuffer<T>, right: &SmeltPyBuffer<T>) -> Option<bool> {
    let (values, other, link) = match (smelt_py_stray_link(left), smelt_py_stray_link(right)) {
        (Some(_), Some(_)) => return Some(::std::rc::Rc::ptr_eq(left, right) || smelt_py_ahead(left) == smelt_py_ahead(right)),
        (Some(link), None) => (left, right, link),
        (None, Some(link)) => (right, left, link),
        (None, None) => return None,
    };
    let (carry, other) = (link.carry.get()?, other.borrow());
    let is_equal = |(index, item): (usize, &T)| { (carry.equal)(index); values.borrow().first() == Some(item) };
    Some(smelt_py_ahead(values)?.len() == other.len() && other.iter().enumerate().all(is_equal))
}

/// The items of a list as `==` compares them to one of its own type.
#[allow(dead_code)]
enum SmeltPyItems<'list, T> { All(::std::cell::Ref<'list, Vec<T>>), Typed(Vec<T>) }
impl<T> ::std::ops::Deref for SmeltPyItems<'_, T> { type Target = Vec<T>; fn deref(&self) -> &Vec<T> { match self { Self::All(items) => items, Self::Typed(items) => items } } }

#[allow(dead_code)]
impl<T: Clone> SmeltList<T> {
    //~ Its items without the strays, none of which equals a value of `T`.
    fn comparable(&self) -> SmeltPyItems<'_, T> {
        let Some(link) = smelt_py_stray_link(&self.values) else { return SmeltPyItems::All(self.borrow()) };
        let typed = |index| { if let Some(carry) = link.carry.get() { (carry.equal)(index); } self.values.borrow().first().cloned() };
        SmeltPyItems::Typed((0..self.len()).filter_map(typed).collect())
    }
}

impl<T: SmeltPyTyped> SmeltList<T> {
    //~ Whether it holds an item of another type.
    fn is_strayed(&self) -> bool { smelt_py_ahead(&self.values).is_some() }
    //~ The item at `index`, whatever its type is.
    fn dynamic_item(&self, index: usize) -> SmeltPyValue {
        smelt_py_ahead(&self.values).map_or_else(|| self.get_index(index).map(SmeltPyTyped::into_py_value), |wide| wide.get_index(index)).expect("a loop reads a position that holds an item")
    }
    //~ This list at `list[Any]`: the same list, linked to it.
    fn into_wide_list(self) -> SmeltList<SmeltPyValue> {
        let own: ::std::rc::Rc<dyn ::std::any::Any> = self.values.clone();
        if let Ok(same) = own.downcast() { return SmeltList::with_storage(self.id, same); }
        //~ One that holds a stray is out of date itself.
        if let Some(wide) = smelt_py_ahead(&self.values) { return SmeltList::with_storage(self.id, wide.values); }
        let typed = ::std::rc::Rc::clone(&self.values);
        let wide = self.linked_view(|item| Ok(item.into_py_value()), |value| smelt_py_list_item(&value), ::std::rc::Rc::new(|_, _, _, _, _| {}), |step| step());
        smelt_py_carry_across(&typed, &wide.values);
        wide
    }
}

/// Let single items cross the link of `typed` and its wide view.
fn smelt_py_carry_across<T: SmeltPyTyped>(typed: &SmeltPyBuffer<T>, wide: &SmeltPyBuffer<SmeltPyValue>) {
    let end = smelt_py_link_end(smelt_list_address(typed), smelt_list_address(wide));
    if let Some(end) = end && end.carry.get().is_none() { drop(end.carry.set(SmeltPyCarry::new(typed, wide))); }
}

/// The list `value` holds, at the item type `T` it has another of: a typed view
/// of the same list, when every item is a `T` now.
fn smelt_py_list_at<T: SmeltPyTyped>(value: &SmeltPyValue) -> Option<SmeltList<T>> {
    let SmeltPyValue::Object(object) = value else { return None };
    let wide = object.widened(SmeltPyWiden::Moved)?.stored_as::<SmeltList<SmeltPyValue>>()?;
    let own: ::std::rc::Rc<dyn ::std::any::Any> = wide.values.clone();
    if let Ok(same) = own.downcast() { return Some(SmeltList::with_storage(wide.id, same)); }
    let buffer = ::std::rc::Rc::clone(&wide.values);
    let forward = (|_, item: SmeltPyValue| smelt_py_list_item(&item), ::std::rc::Rc::new(|_: &mut [T], _: &[T], _: &::std::cell::RefCell<Vec<SmeltPyValue>>, _, _| {}) as _, (|step| step()) as SmeltListRun);
    let back = (|_, item: T| Ok(item.into_py_value()), ::std::rc::Rc::new(|_: &mut [SmeltPyValue], _: &[SmeltPyValue], _: &::std::cell::RefCell<Vec<T>>, _, _| {}) as _, (|step| step()) as SmeltListRun);
    let typed = wide.try_linked_view(forward, back).ok()?;
    smelt_py_carry_across(&typed.values, &buffer);
    Some(typed)
}
// @smelt:item-end

// @smelt:item SmeltPyCell when py_wide
// A dictionary and a set follow the same rule. Their entries are not linked one
// by one: the whole content moves to a dictionary, or a set, of dynamic values.
// It comes back once every entry has its type again, unless a name of another
// type reads the same container (`d: dict[str, Any] = anything`, which holds a
// `dict[str, int]`): both names then work on the dynamic one for good.

/// The conversions of the entries of a typed store.
#[allow(dead_code)]
trait SmeltPyStore: Sized { type Crossing: Copy; /*@if py_typed_dict*/type Key; type Value; /*@end*/}

/// The two ways across of one type.
struct SmeltPyCrossing<T> { widen: fn(&T) -> SmeltPyValue, narrow: fn(&SmeltPyValue) -> Option<T> }
impl<T> Clone for SmeltPyCrossing<T> { fn clone(&self) -> Self { *self } }
impl<T> Copy for SmeltPyCrossing<T> {}
#[allow(dead_code)]
impl<T: SmeltPyTyped> SmeltPyCrossing<T> { fn new() -> Self { Self { widen: |value| value.clone().into_py_value(), narrow: T::from_py_value } } }
#[allow(dead_code)]
impl<T> SmeltPyCrossing<T> {
    //~ `value` for a typed use, which raises for a stray.
    fn read(self, value: &SmeltPyValue) -> T { (self.narrow)(value).unwrap_or_else(|| smelt_py_stray_raise(value)) }
}

/// Raise for the typed use of a container that was given `value`.
#[cold]
fn smelt_py_stray_raise(value: &SmeltPyValue) -> ! {
    smelt_panic_throw(smelt_py_type_error(&format!("a value of another type than declared was put here: got {}", value.type_name())))
}

/// What stands in for a store that holds a stray.
struct SmeltPyWide<S: SmeltPyStore> {
    //~ The container of dynamic values.
    value: SmeltPyValue,
    crossing: S::Crossing,
    //~ The store of the same content, once every entry has its type again.
    narrow: fn(&SmeltPyValue) -> Option<S>,
    //~ Whether a name of another type works on the wide container too, so the
    //~ content stays there.
    shared: bool,
    // @smelt:if py_typed_dict
    //~ How the content goes back, where `value` is a struct (`SmeltPyTypedDict`).
    row: Option<SmeltPyRow<S>>,
    // @smelt:end
}

/// What is asked of a container about its content in a container of dynamic
/// values.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SmeltPyWiden {
    //~ That container, when the content is there.
    Held,
    //~ That container, where the content moves to when it is not there.
    Moved,
    //~ The same, for a name of another type.
    Shared,
}

/// The cell of a store that a name of another type can change.
struct SmeltPyCell<S: SmeltPyStore> {
    store: ::std::cell::RefCell<S>,
    wide: ::std::cell::RefCell<Option<SmeltPyWide<S>>>,
    //~ Whether the content is in the wide container: all that a use of one that
    //~ never was looks at.
    is_wide: ::std::cell::Cell<bool>,
}

impl<S: SmeltPyStore + ::std::fmt::Debug> ::std::fmt::Debug for SmeltPyCell<S> { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { self.borrow().fmt(formatter) } }

impl<S: SmeltPyStore> From<::std::cell::RefCell<S>> for SmeltPyCell<S> { fn from(store: ::std::cell::RefCell<S>) -> Self { Self { store, wide: ::std::cell::RefCell::new(None), is_wide: ::std::cell::Cell::new(false) } } }

// @smelt:if cycle_collection
//~ The content in a wide container is reached through a dynamic value, which
//~ the collector does not trace.
impl<S: SmeltPyStore + SmeltCcTrace> SmeltCcCell for SmeltPyCell<S> {
    fn smelt_cc_cell_edges(&self, edges: &mut SmeltCcEdges) -> bool { self.store.smelt_cc_cell_edges(edges) }
    fn smelt_cc_cell_clear(&self, sink: &mut SmeltCcSink) { self.store.smelt_cc_cell_clear(sink); }
    fn smelt_cc_cell_may_have_edges(&self) -> bool { self.store.smelt_cc_cell_may_have_edges() }
}
// @smelt:end
#[allow(dead_code)]
impl<S: SmeltPyStore> SmeltPyCell<S> {
    const fn new(store: S) -> Self { Self { store: ::std::cell::RefCell::new(store), wide: ::std::cell::RefCell::new(None), is_wide: ::std::cell::Cell::new(false) } }
    fn borrow(&self) -> ::std::cell::Ref<'_, S> { self.settle(); self.store.borrow() }
    fn borrow_mut(&self) -> ::std::cell::RefMut<'_, S> { self.settle(); self.store.borrow_mut() }
    fn try_borrow(&self) -> Result<::std::cell::Ref<'_, S>, ::std::cell::BorrowError> { self.settle(); self.store.try_borrow() }
    fn try_borrow_mut(&self) -> Result<::std::cell::RefMut<'_, S>, ::std::cell::BorrowMutError> { self.settle(); self.store.try_borrow_mut() }
    fn into_inner(self) -> S { self.settle(); self.store.into_inner() }
    //~ Take the content back from the wide container, or raise when it holds
    //~ a stray. A shared container keeps it, and the typed store is a copy for
    //~ one reader, unless a reader still holds the last.
    #[inline]
    fn settle(&self) { if self.is_wide.get() { self.take_back(); } }
    #[cold]
    fn take_back(&self) {
        let Some((value, narrow, shared)) = self.wide.borrow().as_ref().map(|wide| (wide.value.clone(), wide.narrow, wide.shared)) else { return };
        if self.store.try_borrow_mut().is_err() { return; }
        let Some(store) = narrow(&value) else { smelt_py_stray_raise(&value) };
        drop(self.store.replace(store));
        if !shared { self.is_wide.set(false); drop(self.wide.take()); }
    }
    //~ The wide container, when the content is in one.
    fn widened(&self) -> Option<SmeltPyValue> { if !self.is_wide.get() { return None; } self.wide.borrow().as_ref().map(|wide| wide.value.clone()) }
    //~ The wide container and what carries one entry across.
    fn wide_as<W: Clone + 'static>(&self) -> Option<(W, S::Crossing)> { if !self.is_wide.get() { return None; } self.wide.borrow().as_ref().and_then(|wide| Some((wide.value.stored_as()?, wide.crossing))) }
    //~ The wide container as `how` asks for it; `make` makes one of the content.
    fn widen(&self, how: SmeltPyWiden, make: impl FnOnce() -> SmeltPyValue, crossing: S::Crossing, narrow: fn(&SmeltPyValue) -> Option<S>) -> Option<SmeltPyValue> {
        let held = self.widened();
        if how == SmeltPyWiden::Held { return held; }
        let value = held.unwrap_or_else(make);
        let mut wide = self.wide.borrow_mut();
        let shared = how == SmeltPyWiden::Shared || wide.as_ref().is_some_and(|wide| wide.shared);
        let stale = wide.replace(SmeltPyWide { value: value.clone(), crossing, narrow, shared/*@if py_typed_dict*/, row: None/*@end*/ });
        drop(wide);
        self.is_wide.set(true);
        drop(stale);
        Some(value)
    }
}

// @smelt:if py_typed_dict
// A dictionary that is read as a `TypedDict` becomes a struct, and the names it
// had keep reading and writing it: its content, in a dictionary of dynamic
// values as above, moves on into the struct. A read of that dictionary copies
// the entries of the struct to it, and a write gives them back.

/// How a dictionary reaches the struct that has its content.
struct SmeltPyRow<S: SmeltPyStore> {
    //~ Stores the entries in the struct, or raises where it has no place for them.
    give: fn(&S, &SmeltPyValue) -> Result<(), Box<dyn ::std::error::Error>>,
    //~ The struct's class.
    class: &'static str,
    //~ Whether no other name of the struct is left.
    is_lone: fn(&SmeltPyValue) -> bool,
    //~ Its entries, each read alone: their number, the key at a position, and
    //~ the value of a key.
    count: fn(&SmeltPyValue) -> usize,
    key_at: fn(&SmeltPyValue, usize) -> Option<S::Key>,
    item_at: fn(&SmeltPyValue, &S::Key) -> Option<S::Value>,
}

/// Gives a dictionary's entries to the struct behind it once a write is done.
struct SmeltPyGiveBack<'cell, S: SmeltPyStore>(&'cell SmeltPyCell<S>);
impl<S: SmeltPyStore> Drop for SmeltPyGiveBack<'_, S> {
    fn drop(&mut self) {
        let Some((give, row)) = self.0.wide.borrow().as_ref().and_then(|wide| Some((wide.row.as_ref()?.give, wide.value.clone()))) else { return };
        let given = give(&self.0.store.borrow(), &row);
        if let Err(error) = given && !::std::thread::panicking() { smelt_panic_throw(error); }
    }
}

#[allow(dead_code)]
impl<S: SmeltPyStore> SmeltPyCell<S> {
    //~ For a write: what a struct behind this store then takes back.
    #[inline]
    fn giving_back(&self) -> Option<SmeltPyGiveBack<'_, S>> { self.is_wide.get().then(|| SmeltPyGiveBack(self)) }
    //~ What `read` reads of the struct behind this store, if there is one.
    #[inline]
    fn in_row<R>(&self, read: impl FnOnce(&SmeltPyRow<S>, &SmeltPyValue) -> R) -> Option<R> {
        if !self.is_wide.get() { return None; }
        let wide = self.wide.borrow();
        wide.as_ref().and_then(|wide| Some(read(wide.row.as_ref()?, &wide.value)))
    }
    #[allow(clippy::option_option, reason = "whether there is a struct, and what it has there")]
    fn row_key(&self, position: usize) -> Option<Option<S::Key>> { self.in_row(|row, held| (row.key_at)(held, position)) }
    #[allow(clippy::option_option, reason = "as `row_key`")]
    fn row_value(&self, position: usize) -> Option<Option<S::Value>> { self.in_row(|row, held| (row.item_at)(held, &(row.key_at)(held, position)?)) }
    #[allow(clippy::option_option, reason = "as `row_key`")]
    fn row_entry(&self, position: usize) -> Option<Option<(S::Key, S::Value)>> { self.in_row(|row, held| { let key = (row.key_at)(held, position)?; let value = (row.item_at)(held, &key)?; Some((key, value)) }) }
    //~ The position at or after `from`, `usize::MAX` past the last.
    fn row_position(&self, from: usize) -> Option<usize> { self.in_row(|row, held| if from < (row.count)(held) { from } else { usize::MAX }) }
}

type SmeltPyDynamicStore = SmeltJsMapStore<SmeltPyValue, SmeltPyValue>;

#[allow(dead_code)]
impl SmeltPyCell<SmeltPyDynamicStore> {
    //~ Leave the content to `row`, which has it.
    fn move_to_row<T: SmeltPyTypedDict>(&self, row: T) {
        let row = SmeltPyWide {
            value: row.into_py_value(),
            crossing: (SmeltPyCrossing::new(), SmeltPyCrossing::new()),
            narrow: |row| if let SmeltPyParts::Dict(entries) = row.parts()? { Some(SmeltJsMapStore::from_entries(entries)) } else { None },
            shared: true,
            row: Some(SmeltPyRow {
                class: T::py_type_name(),
                give: |store, row| row.stored_as::<T>().map_or(Ok(()), |row| row.take_changed(smelt_py_text_dict(store).ok_or_else(|| smelt_py_type_error("the keys of a `TypedDict` are texts"))?)),
                is_lone: |row| row.stored_as::<T>().is_none_or(|row| row.names() == 2),
                count: |row| smelt_py_row::<T>(row).map_or(0, T::count),
                key_at: |row, position| smelt_py_row::<T>(row)?.key_at(position).map(SmeltPyValue::Str),
                item_at: |row, key| if let SmeltPyValue::Str(key) = key { smelt_py_row::<T>(row)?.item_at(key) } else { None },
            }),
        };
        drop(self.wide.replace(Some(row)));
        self.is_wide.set(true);
        drop(self.store.replace(SmeltJsMapStore::from_entries(Vec::new())));
    }
    //~ The struct that has the content. One that nothing else names gives it
    //~ back when it is not a `T`.
    fn row_at<T: SmeltPyTypedDict>(&self) -> Option<Result<T, Box<dyn ::std::error::Error>>> {
        let held = self.widened()?;
        if let Some(row) = T::stored_row(&held) { return Some(Ok(row)); }
        let (class, is_lone) = self.wide.borrow().as_ref()?.row.as_ref().map(|row| (row.class, row.is_lone))?;
        if !is_lone(&held) { return Some(Err(smelt_py_type_error(&format!("a dictionary that is a `{class}` by another name cannot be a `{}` too", T::py_type_name())))); }
        self.settle();
        self.is_wide.set(false);
        drop(self.wide.take());
        None
    }
}

/// The struct that `value` holds.
fn smelt_py_row<T: 'static>(value: &SmeltPyValue) -> Option<&T> { if let SmeltPyValue::Object(object) = value { object.stored().downcast_ref() } else { None } }

/// The entries of a dictionary whose keys are all texts.
fn smelt_py_text_dict(store: &SmeltPyDynamicStore) -> Option<SmeltRecord<String, SmeltPyValue>> {
    store.entries.iter().map(|(key, value)| if let SmeltPyValue::Str(key) = key { Some((key.clone(), value.clone())) } else { None }).collect()
}

/// The dictionary of dynamic values whose content is in `row`.
fn smelt_py_dict_over<T: SmeltPyTypedDict>(row: T, id: usize) -> SmeltPyDynamicDict {
    let dict = SmeltJsMap { id, ..SmeltJsMap::new() };
    dict.store.move_to_row(row);
    dict
}
// @smelt:end

/// A container whose content a name of another type can work on.
trait SmeltPyShare: SmeltPyTyped {
    //~ The container of dynamic values.
    type Wide: SmeltPyTyped;
    //~ Whether every entry has this container's types.
    fn fits(wide: &Self::Wide) -> bool;
    //~ This container with its content in `wide`.
    fn over(wide: Self::Wide) -> Self;
}

/// The container `value` holds, at the type `C` it is not of: the same content,
/// when every entry has the types of `C` now.
fn smelt_py_shared_at<C: SmeltPyShare>(value: &SmeltPyValue) -> Option<C> {
    let SmeltPyValue::Object(object) = value else { return None };
    let wide = object.widened(SmeltPyWiden::Moved)?.stored_as::<C::Wide>()?;
    let own = (&wide as &dyn ::std::any::Any).downcast_ref::<C>().cloned();
    // @smelt:if py_typed_dict
    //~ A struct as a dictionary of texts and any value: every entry fits, and the
    //~ struct keeps them.
    if own.is_none() && ::std::any::TypeId::of::<C>() == ::std::any::TypeId::of::<SmeltRecord<String, SmeltPyValue>>() && (&wide as &dyn ::std::any::Any).downcast_ref::<SmeltPyDynamicDict>().is_some_and(|dict| dict.store.in_row(|_, _| ()).is_some()) { return Some(C::over(wide)); }
    // @smelt:end
    if own.is_none() && !C::fits(&wide) { return None; }
    drop(object.widened(SmeltPyWiden::Shared));
    Some(own.unwrap_or_else(|| C::over(wide)))
}

/// The container `value` holds at the type `C`, whatever its entries are.
fn smelt_py_shared_with<C: SmeltPyShare>(value: &SmeltPyValue) -> C {
    C::from_py_value(value).unwrap_or_else(|| {
        let SmeltPyValue::Object(object) = value else { unreachable!("a container answers a container") };
        let wide = object.widened(SmeltPyWiden::Shared).and_then(|wide| wide.stored_as());
        C::over(wide.expect("a container answers one of its kind"))
    })
}

// @smelt:if py_typed_dict
/// What acts when it is let go.
trait SmeltPyLetGo {}
impl<S: SmeltPyStore> SmeltPyLetGo for SmeltPyGiveBack<'_, S> {}
// @smelt:end

/// The entry an update in place works on: the store's own slot, or a copy of
/// the wide container's value that goes back there.
enum SmeltPyEntry<'a, V> {
    Own(::std::cell::RefMut<'a, V>),
    // @smelt:if py_typed_dict
    //~ The same, and what takes the store's entries once the slot is let go.
    Given(::std::cell::RefMut<'a, V>, #[allow(dead_code)] Box<dyn SmeltPyLetGo + 'a>),
    // @smelt:end
    Wide { value: V, key: SmeltPyValue, entries: SmeltPyDynamicDict, widen: fn(&V) -> SmeltPyValue },
}
impl<V> ::std::ops::Deref for SmeltPyEntry<'_, V> {
    type Target = V;
    fn deref(&self) -> &V { match self { Self::Own(value)/*@if py_typed_dict*/ | Self::Given(value, _)/*@end*/ => value, Self::Wide { value, .. } => value } }
}
impl<V> ::std::ops::DerefMut for SmeltPyEntry<'_, V> {
    fn deref_mut(&mut self) -> &mut V { match self { Self::Own(value)/*@if py_typed_dict*/ | Self::Given(value, _)/*@end*/ => value, Self::Wide { value, .. } => value } }
}
impl<V> Drop for SmeltPyEntry<'_, V> {
    fn drop(&mut self) { if let Self::Wide { value, key, entries, widen } = self { drop(entries.insert(key.clone(), widen(value))); } }
}

/// A dictionary of dynamic values that stands in for one of `K` and `V`.
#[allow(dead_code)]
struct SmeltPyWideDict<K, V> { entries: SmeltJsMap<SmeltPyValue, SmeltPyValue>, key: SmeltPyCrossing<K>, value: SmeltPyCrossing<V> }
#[allow(dead_code)]
impl<K, V> SmeltPyWideDict<K, V> {
    fn of<S: SmeltPyStore<Crossing = (SmeltPyCrossing<K>, SmeltPyCrossing<V>)>>(cell: &SmeltPyCell<S>) -> Option<Self> {
        cell.wide_as().map(|(entries, (key, value))| Self { entries, key, value })
    }
    fn get_held(&self, key: &SmeltPyValue) -> Option<V> { self.entries.get(key).map(|value| self.value.read(&value)) }
    fn remove_held(&self, key: &SmeltPyValue) -> Option<V> { self.entries.clone().remove(key).map(|value| self.value.read(&value)) }
    //~ The key that equals `key`, as it is held: of most kinds a dynamic one can
    //~ be made and looked up, for the others this looks at each.
    fn held<Q: Eq + SmeltPropertyKey + ?Sized>(&self, key: &Q) -> Option<SmeltPyValue> where K: ::std::borrow::Borrow<Q> {
        if let Some(key) = key.smelt_py_key() { return self.entries.contains_key(&key).then_some(key); }
        self.entries.keys().find(|held| (self.key.narrow)(held).is_some_and(|held| held.borrow() == key))
    }
    fn get<Q: Eq + SmeltPropertyKey + ?Sized>(&self, key: &Q) -> Option<V> where K: ::std::borrow::Borrow<Q> { let key = if let Some(key) = key.smelt_py_key() { key } else { self.held(key)? }; self.get_held(&key) }
    fn remove<Q: Eq + SmeltPropertyKey + ?Sized>(&self, key: &Q) -> Option<V> where K: ::std::borrow::Borrow<Q> { self.remove_held(&self.held(key)?) }
    //~ Store an entry. What it replaces is given to nobody, so it may be a
    //~ stray.
    #[allow(clippy::needless_pass_by_value, reason = "the signature of the typed store it stands in for")]
    fn insert(&self, key: K, value: V) { drop(self.entries.clone().insert((self.key.widen)(&key), (self.value.widen)(&value))); }
    //~ The value under `key` for an update in place, which `default` makes when
    //~ there is none.
    fn update<'a>(&self, key: &K, default: impl FnOnce() -> V) -> SmeltPyEntry<'a, V> {
        let key = (self.key.widen)(key);
        SmeltPyEntry::Wide { value: self.get_held(&key).unwrap_or_else(default), key, entries: self.entries.clone(), widen: self.value.widen }
    }
    fn entry(&self, (key, value): &(SmeltPyValue, SmeltPyValue)) -> (K, V) { (self.key.read(key), self.value.read(value)) }
}

/// The crossings of the entries of two dictionaries, when either is wide.
#[allow(dead_code)]
fn smelt_py_dict_crossing<K, V>(left: Option<SmeltPyWideDict<K, V>>, right: Option<SmeltPyWideDict<K, V>>) -> Option<SmeltPyDictCrossing<K, V>> { left.or(right).map(|wide| (wide.key, wide.value)) }

type SmeltPyDictCrossing<K, V> = (SmeltPyCrossing<K>, SmeltPyCrossing<V>);
type SmeltPyDynamicDict = SmeltJsMap<SmeltPyValue, SmeltPyValue>;

/// The dictionary of dynamic values with `entries`, each in its own slot.
#[allow(dead_code)]
fn smelt_py_dynamic_dict(id: usize, entries: SmeltSlots<(SmeltPyValue, SmeltPyValue)>) -> SmeltPyDynamicDict {
    let mut index = SmeltJsSlotIndex::new();
    for slot in 0..entries.slot_count() { if let Some((key, _)) = entries.get(slot) { index.remember(slot, key.js_key_hash()); } }
    let dict = SmeltJsMap { id, ..SmeltJsMap::new() };
    drop(dict.store.store.replace(SmeltJsMapStore { entries, index: SmeltMapIndex::General(index)/*@if live_containers*/, seen: None/*@end*/ }));
    dict
}

// @smelt:if record
impl<K, V> SmeltPyStore for SmeltFieldStore<K, V> { type Crossing = SmeltPyDictCrossing<K, V>; /*@if py_typed_dict*/type Key = K; type Value = V; /*@end*/}
#[allow(dead_code)]
impl<K, V> SmeltRecord<K, V> {
    // @smelt:if reference_origins
    fn wide_cell(&self) -> &SmeltPyCell<SmeltFieldStore<K, V>> { &self.store.cell }
    // @smelt:else
//=     fn wide_cell(&self) -> &SmeltPyCell<SmeltFieldStore<K, V>> { &self.store }
    // @smelt:end
    fn wide_dict(&self) -> Option<SmeltPyWideDict<K, V>> { SmeltPyWideDict::of(self.wide_cell()) }
    fn is_strayed(&self) -> bool { self.wide_cell().is_wide.get() }
    fn wide_entries(&self, (key, value): SmeltPyDictCrossing<K, V>) -> SmeltPyDynamicDict {
        self.wide_dict().map_or_else(|| smelt_py_dynamic_dict(self.id, self.store.borrow().entries.same_places(|entry| ((key.widen)(&entry.key), (value.widen)(&entry.value)))), |wide| wide.entries)
    }
}
#[allow(dead_code)]
impl<K: SmeltPyTyped + Eq + ::std::hash::Hash + SmeltPropertyKey, V: SmeltPyTyped> SmeltRecord<K, V> {
    fn widen_dict(&self, how: SmeltPyWiden) -> Option<SmeltPyValue> {
        if how == SmeltPyWiden::Held { return self.wide_cell().widened(); }
        //~ A dictionary of dynamic values is its own.
        if let Some(own) = (self as &dyn ::std::any::Any).downcast_ref::<SmeltPyDynamicDict>() { return Some(own.clone().into_py_value()); }
        self.widen_to(how, || self.wide_entries((SmeltPyCrossing::new(), SmeltPyCrossing::new())).into_py_value())
    }
    fn widen_to(&self, how: SmeltPyWiden, make: impl FnOnce() -> SmeltPyValue) -> Option<SmeltPyValue> {
        self.wide_cell().widen(how, make, (SmeltPyCrossing::new(), SmeltPyCrossing::new()), |wide| {
            let SmeltPyParts::Dict(entries) = wide.parts()? else { return None };
            let mut store = SmeltFieldStore::default();
            for (key, value) in entries { drop(store.insert(K::from_py_value(&key)?, V::from_py_value(&value)?)); }
            Some(store)
        })
    }
}
impl<K: SmeltPyTyped + Eq + ::std::hash::Hash + SmeltPropertyKey, V: SmeltPyTyped> SmeltPyShare for SmeltRecord<K, V> {
    type Wide = SmeltPyDynamicDict;
    fn fits(wide: &Self::Wide) -> bool { wide.iter().all(|(key, value)| K::from_py_value(&key).is_some() && V::from_py_value(&value).is_some()) }
    fn over(wide: Self::Wide) -> Self {
        let dict = Self::with_id_from_entries(wide.id, []);
        drop(dict.widen_to(SmeltPyWiden::Shared, || wide.into_py_value()));
        dict
    }
}
// @smelt:end
impl<K, V> SmeltPyStore for SmeltJsMapStore<K, V> { type Crossing = SmeltPyDictCrossing<K, V>; /*@if py_typed_dict*/type Key = K; type Value = V; /*@end*/}
#[allow(dead_code)]
impl<K, V> SmeltJsMap<K, V> {
    fn wide_dict(&self) -> Option<SmeltPyWideDict<K, V>> { SmeltPyWideDict::of(&self.store) }
    fn is_strayed(&self) -> bool { self.store.is_wide.get() }
    fn wide_entries(&self, (key, value): SmeltPyDictCrossing<K, V>) -> SmeltPyDynamicDict {
        self.wide_dict().map_or_else(|| smelt_py_dynamic_dict(self.id, self.store.borrow().entries.same_places(|entry| ((key.widen)(&entry.0), (value.widen)(&entry.1)))), |wide| wide.entries)
    }
}
#[allow(dead_code)]
impl<K: SmeltPyTyped + SmeltJsKeyEq, V: SmeltPyTyped> SmeltJsMap<K, V> {
    fn widen_dict(&self, how: SmeltPyWiden) -> Option<SmeltPyValue> {
        if how == SmeltPyWiden::Held { return self.store.widened(); }
        //~ A dictionary of dynamic values is its own.
        if let Some(own) = (self as &dyn ::std::any::Any).downcast_ref::<SmeltPyDynamicDict>() { return Some(own.clone().into_py_value()); }
        self.widen_to(how, || self.wide_entries((SmeltPyCrossing::new(), SmeltPyCrossing::new())).into_py_value())
    }
    fn widen_to(&self, how: SmeltPyWiden, make: impl FnOnce() -> SmeltPyValue) -> Option<SmeltPyValue> {
        self.store.widen(how, make, (SmeltPyCrossing::new(), SmeltPyCrossing::new()), |wide| {
            let SmeltPyParts::Dict(entries) = wide.parts()? else { return None };
            entries.iter().map(|(key, value)| Some((K::from_py_value(key)?, V::from_py_value(value)?))).collect::<Option<Vec<_>>>().map(SmeltJsMapStore::from_entries)
        })
    }
}
impl<K: SmeltPyTyped + SmeltJsKeyEq, V: SmeltPyTyped> SmeltPyShare for SmeltJsMap<K, V> {
    type Wide = SmeltPyDynamicDict;
    fn fits(wide: &Self::Wide) -> bool { wide.iter().all(|(key, value)| K::from_py_value(&key).is_some() && V::from_py_value(&value).is_some()) }
    fn over(wide: Self::Wide) -> Self {
        let dict = Self { id: wide.id, ..Self::new() };
        drop(dict.widen_to(SmeltPyWiden::Shared, || wide.into_py_value()));
        dict
    }
}

/// A set of dynamic values that stands in for one of `T`.
#[allow(dead_code)]
struct SmeltPyWideSet<T> { members: SmeltPrimSet<SmeltPyValue>, member: SmeltPyCrossing<T> }
#[allow(dead_code)]
impl<T> SmeltPyWideSet<T> {
    fn of<S: SmeltPyStore<Crossing = SmeltPyCrossing<T>>>(cell: &SmeltPyCell<S>) -> Option<Self> { cell.wide_as().map(|(members, member)| Self { members, member }) }
    fn contains(&self, value: &T) -> bool { self.members.contains(&(self.member.widen)(value)) }
    fn insert(&self, value: &T) -> bool { self.members.clone().insert((self.member.widen)(value)) }
    fn remove(&self, value: &T) -> bool { self.members.clone().remove(&(self.member.widen)(value)) }
}

/// The set of dynamic values with `entries`, each in its own slot.
#[allow(dead_code, clippy::mutable_key_type)]
fn smelt_py_dynamic_set(id: usize, entries: SmeltSlots<SmeltPyValue>) -> SmeltPrimSet<SmeltPyValue> {
    let index = (0..entries.slot_count()).filter_map(|slot| Some((entries.get(slot)?.clone(), slot))).collect();
    let set = SmeltPrimSet::with_id(id);
    drop(set.store.store.replace(SmeltPrimSetStore { entries, index/*@if live_containers*/, seen: None/*@end*/ }));
    set
}

macro_rules! smelt_py_wide_set {
    ($set:ident, $store:ident, $($bound:tt)+) => {
        impl<T> SmeltPyStore for $store<T> { type Crossing = SmeltPyCrossing<T>; /*@if py_typed_dict*/type Key = T; type Value = (); /*@end*/}
        #[allow(dead_code)]
        impl<T> $set<T> {
            fn wide_set(&self) -> Option<SmeltPyWideSet<T>> { SmeltPyWideSet::of(&self.store) }
            fn is_strayed(&self) -> bool { self.store.is_wide.get() }
            fn wide_members(&self, member: SmeltPyCrossing<T>) -> SmeltPrimSet<SmeltPyValue> { self.wide_set().map_or_else(|| smelt_py_dynamic_set(self.id, self.store.borrow().entries.same_places(member.widen)), |wide| wide.members) }
        }
        #[allow(dead_code)]
        impl<T: SmeltPyTyped + $($bound)+> $set<T> {
            fn widen_set(&self, how: SmeltPyWiden) -> Option<SmeltPyValue> {
                if how == SmeltPyWiden::Held { return self.store.widened(); }
                //~ A set of dynamic values is its own.
                if let Some(own) = (self as &dyn ::std::any::Any).downcast_ref::<SmeltPrimSet<SmeltPyValue>>() { return Some(own.clone().into_py_value()); }
                self.widen_to(how, || self.wide_members(SmeltPyCrossing::new()).into_py_value())
            }
            fn widen_to(&self, how: SmeltPyWiden, make: impl FnOnce() -> SmeltPyValue) -> Option<SmeltPyValue> {
                self.store.widen(how, make, SmeltPyCrossing::new(), |wide| {
                    let SmeltPyParts::Set(members) = wide.parts()? else { return None };
                    let set = members.iter().map(T::from_py_value).collect::<Option<Self>>()?;
                    ::std::rc::Rc::try_unwrap(set.store).ok().map(SmeltPyCell::into_inner)
                })
            }
        }
        impl<T: SmeltPyTyped + $($bound)+> SmeltPyShare for $set<T> {
            type Wide = SmeltPrimSet<SmeltPyValue>;
            fn fits(wide: &Self::Wide) -> bool { wide.iter().all(|member| T::from_py_value(&member).is_some()) }
            fn over(wide: Self::Wide) -> Self {
                let set = Self::with_id(wide.id);
                drop(set.widen_to(SmeltPyWiden::Shared, || wide.into_py_value()));
                set
            }
        }
    };
}
smelt_py_wide_set!(SmeltPrimSet, SmeltPrimSetStore, Eq + ::std::hash::Hash);
smelt_py_wide_set!(SmeltJsSet, SmeltJsSetStore, SmeltJsMember);
// @smelt:item-end
