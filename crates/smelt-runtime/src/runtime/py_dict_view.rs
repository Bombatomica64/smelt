// `d.keys()`, `d.values()` and `d.items()` that a program keeps: the dictionary,
// read when the view is asked.

// @smelt:item SmeltPyViewed when dict_views
/// Which part of a dictionary a view shows.
#[allow(dead_code)]
#[derive(Clone, Copy)]
pub enum SmeltPyViewed { Keys, Values, Items }

#[allow(dead_code)]
impl SmeltPyViewed {
    /// The class of the view, of an `OrderedDict` when `ordered`.
    const fn class_name(self, ordered: bool) -> &'static str {
        match (self, ordered) {
            (Self::Keys, false) => "dict_keys",
            (Self::Values, false) => "dict_values",
            (Self::Items, false) => "dict_items",
            (Self::Keys, true) => "odict_keys",
            (Self::Values, true) => "odict_values",
            (Self::Items, true) => "odict_items",
        }
    }
}

// @smelt:item-end
// @smelt:item SmeltPyView when py_dict_view
/// A view of a dictionary that shows it as items of type `T`.
//~ Its type is what it shows, for `KeysView[str]` does not say what the keys lead
//~ to; which dictionary it is of, only the view knows.
#[allow(dead_code)]
struct SmeltPyView<T> {
    shown: ::std::rc::Rc<dyn SmeltPyShown<T>>,
    //~ Two views are one when this is.
    id: ::std::rc::Rc<()>,
}

/// What a view reads.
#[allow(dead_code)]
trait SmeltPyShown<T> {
    fn class_name(&self) -> &'static str { "dict_values" }
    fn len(&self) -> usize;
    //~ The first position at or after `from` that shows an item, `usize::MAX` after
    //~ the last.
    fn next(&self, from: usize) -> usize;
    fn at(&self, position: usize) -> Option<T>;
    //~ What a loop notes at its start, and where it goes from a position.
    fn mark(&self) -> usize { self.len() }
    fn walk_on(&self, from: usize, mark: usize, seen: usize) -> Result<usize, Box<dyn ::std::error::Error>> { smelt_py_next_position(false, self.next(from), self.len(), mark, seen) }
    //~ Whether the dictionary has the key `item`, asked of the view of its keys.
    fn has_key(&self, _item: &T) -> bool { false }
    // @smelt:if py_value
    //~ The view as a value of no static type, `id` its identity.
    fn as_value(&self, _id: &::std::rc::Rc<()>) -> Option<SmeltPyValue> { None }
    // @smelt:end
}

/// A dictionary a view is made of.
#[allow(dead_code)]
trait SmeltPyViewedDict: Clone + 'static {
    type Key: 'static;
    type Value: 'static;
    const ORDERED: bool = false;
    fn count(&self) -> usize;
    fn next(&self, from: usize) -> usize;
    fn key(&self, position: usize) -> Option<Self::Key>;
    fn value(&self, position: usize) -> Option<Self::Value>;
    fn has(&self, key: &Self::Key) -> bool;
    fn mark(&self) -> usize { self.count() }
    fn walk_on(&self, from: usize, mark: usize, seen: usize) -> Result<usize, Box<dyn ::std::error::Error>> { smelt_py_next_position(false, self.next(from), self.count(), mark, seen) }
}
// @smelt:if record
impl<K: Eq + ::std::hash::Hash + Clone + SmeltPropertyKey + 'static, V: Clone + 'static> SmeltPyViewedDict for SmeltRecord<K, V> {
    type Key = K;
    type Value = V;
    fn count(&self) -> usize { self.len() }
    fn next(&self, from: usize) -> usize { self.smelt_next_position(from) }
    fn key(&self, position: usize) -> Option<K> { self.smelt_key_at(position) }
    fn value(&self, position: usize) -> Option<V> { self.smelt_value_at(position) }
    fn has(&self, key: &K) -> bool { self.contains_key(key) }
}
// @smelt:end
// @smelt:if js_keyed
impl<K: SmeltKey + Clone + 'static, V: Clone + 'static> SmeltPyViewedDict for SmeltJsMap<K, V> {
    type Key = K;
    type Value = V;
    fn count(&self) -> usize { self.len() }
    fn next(&self, from: usize) -> usize { self.smelt_next_position(from) }
    fn key(&self, position: usize) -> Option<K> { self.smelt_key_at(position) }
    fn value(&self, position: usize) -> Option<V> { self.smelt_value_at(position) }
    fn has(&self, key: &K) -> bool { self.contains_key(key) }
}
// @smelt:end
// @smelt:if dep_indexmap
//~ A dictionary with no keys but `None`, as `{}` alone is.
impl<K: Clone + Eq + ::std::hash::Hash + 'static, V: Clone + 'static> SmeltPyViewedDict for ::indexmap::IndexMap<K, V> {
    type Key = K;
    type Value = V;
    fn count(&self) -> usize { self.len() }
    fn next(&self, from: usize) -> usize { if from < self.len() { from } else { usize::MAX } }
    fn key(&self, position: usize) -> Option<K> { self.get_index(position).map(|(key, _)| key.clone()) }
    fn value(&self, position: usize) -> Option<V> { self.get_index(position).map(|(_, value)| value.clone()) }
    fn has(&self, key: &K) -> bool { self.contains_key(key) }
}
// @smelt:end
// @smelt:if py_collections
//~ The three mappings of `collections`, one `IndexMap` each.
macro_rules! smelt_py_viewed_mapping {
    ($($mapping:ident<K $(, $value:ident)?> of $held:ty, $ordered:literal;)*) => { $(
        impl<K: Clone + Eq + ::std::hash::Hash + 'static $(, $value: Clone + 'static)?> SmeltPyViewedDict for $mapping<K $(, $value)?> {
            type Key = K;
            type Value = $held;
            const ORDERED: bool = $ordered;
            fn count(&self) -> usize { self.smelt_size() }
            fn next(&self, from: usize) -> usize { self.smelt_next_position(from) }
            fn key(&self, position: usize) -> Option<K> { self.smelt_key_at(position) }
            fn value(&self, position: usize) -> Option<$held> { self.smelt_value_at(position) }
            fn mark(&self) -> usize { self.smelt_walk_mark() }
            fn walk_on(&self, from: usize, mark: usize, seen: usize) -> Result<usize, Box<dyn ::std::error::Error>> { self.smelt_walk_on(from, mark, seen) }
            fn has(&self, key: &K) -> bool { self.store.borrow().contains_key(key) }
        }
    )* };
}
smelt_py_viewed_mapping! {
    SmeltPyCounter<K> of SmeltPyInt, false;
    SmeltPyDefaultDict<K, V> of V, false;
    SmeltPyOrderedDict<K, V> of V, true;
}
// @smelt:end

/// What `read` finds at each position of a dictionary.
struct SmeltPyViewOf<D, T> {
    dict: D,
    viewed: SmeltPyViewed,
    read: fn(&D, usize) -> Option<T>,
    has: fn(&D, &T) -> bool,
}
impl<D: SmeltPyViewedDict/*@if py_value*/ + SmeltPyTyped/*@end*/, T> SmeltPyShown<T> for SmeltPyViewOf<D, T> {
    fn class_name(&self) -> &'static str { self.viewed.class_name(D::ORDERED) }
    fn len(&self) -> usize { self.dict.count() }
    fn next(&self, from: usize) -> usize { self.dict.next(from) }
    fn at(&self, position: usize) -> Option<T> { (self.read)(&self.dict, position) }
    fn mark(&self) -> usize { self.dict.mark() }
    fn walk_on(&self, from: usize, mark: usize, seen: usize) -> Result<usize, Box<dyn ::std::error::Error>> { self.dict.walk_on(from, mark, seen) }
    fn has_key(&self, item: &T) -> bool { (self.has)(&self.dict, item) }
    // @smelt:if py_value
    fn as_value(&self, id: &::std::rc::Rc<()>) -> Option<SmeltPyValue> {
        Some(SmeltPyDictView::of(self.dict.clone().into_py_value(), self.viewed, ::std::rc::Rc::clone(id)))
    }
    // @smelt:end
}

//~ The items of a list that stands for a view: what JavaScript handed over.
impl<T: Clone> SmeltPyShown<T> for Vec<T> {
    fn len(&self) -> usize { self.len() }
    fn next(&self, from: usize) -> usize { if from < self.len() { from } else { usize::MAX } }
    fn at(&self, position: usize) -> Option<T> { self.get(position).cloned() }
}

#[allow(dead_code)]
impl<T: 'static> SmeltPyView<T> {
    fn of(shown: impl SmeltPyShown<T> + 'static) -> Self { Self { shown: ::std::rc::Rc::new(shown), id: ::std::rc::Rc::new(()) } }
    fn values<D: SmeltPyViewedDict<Value = T>/*@if py_value*/ + SmeltPyTyped/*@end*/>(dict: D) -> Self {
        Self::of(SmeltPyViewOf { dict, viewed: SmeltPyViewed::Values, read: D::value, has: |_, _| false })
    }
    fn keys<D: SmeltPyViewedDict<Key = T>/*@if py_value*/ + SmeltPyTyped/*@end*/>(dict: D) -> Self {
        Self::of(SmeltPyViewOf { dict, viewed: SmeltPyViewed::Keys, read: D::key, has: D::has })
    }
    fn len(&self) -> usize { self.shown.len() }
    fn count(&self) -> i64 { i64::try_from(self.len()).unwrap_or(i64::MAX) }
    fn contains(&self, item: &T) -> bool { self.shown.has_key(item) }
    //~ The items it shows now, as a new list.
    fn items(&self) -> SmeltList<T> { SmeltList::from(self.now()) }
    fn now(&self) -> Vec<T> {
        let mut from = 0_usize;
        ::std::iter::from_fn(|| { let position = self.shown.next(from); from = position.saturating_add(1); self.shown.at(position) }).collect()
    }
    //~ The steps of a loop, as those over the dictionary.
    fn smelt_walk_mark(&self) -> usize { self.shown.mark() }
    fn smelt_next_position(&self, from: usize) -> usize { self.shown.next(from) }
    fn smelt_walk_on(&self, from: usize, mark: usize, seen: usize) -> Result<usize, Box<dyn ::std::error::Error>> { self.shown.walk_on(from, mark, seen) }
    fn smelt_key_at(&self, position: usize) -> Option<T> { self.shown.at(position) }
}
#[allow(dead_code)]
impl<K: 'static, V: 'static> SmeltPyView<(K, V)> {
    fn entries<D: SmeltPyViewedDict<Key = K, Value = V>/*@if py_value*/ + SmeltPyTyped/*@end*/>(dict: D) -> Self {
        Self::of(SmeltPyViewOf { dict, viewed: SmeltPyViewed::Items, read: |dict: &D, position| Some((dict.key(position)?, dict.value(position)?)), has: |_, _| false })
    }
}

impl<T> Clone for SmeltPyView<T> { fn clone(&self) -> Self { Self { shown: ::std::rc::Rc::clone(&self.shown), id: ::std::rc::Rc::clone(&self.id) } } }
impl<T: ::std::fmt::Debug + 'static> ::std::fmt::Debug for SmeltPyView<T> { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { self.now().fmt(formatter) } }
impl<T: Clone + 'static> Default for SmeltPyView<T> { fn default() -> Self { Self::of(Vec::new()) } }
//~ `is`, and `==` of `d.values()`. Views that compare as sets are compared as sets.
impl<T> PartialEq for SmeltPyView<T> { fn eq(&self, other: &Self) -> bool { ::std::rc::Rc::ptr_eq(&self.id, &other.id) } }
impl<T> Eq for SmeltPyView<T> {}
// @smelt:if js_keyed
//~ A view of values is a key by which view it is. One of keys or of items compares
//~ as a set does, so it has no hash.
impl<T> SmeltKey for SmeltPyView<T> {
    fn same_key(&self, other: &Self) -> bool { self == other }
    fn key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(&::std::rc::Rc::as_ptr(&self.id))) }
    // @smelt:if py_unhashable_containers
    fn checked_hash(&self) -> Result<Option<u64>, [&'static str; 2]> {
        let name = self.shown.class_name();
        if name.ends_with("_values") { Ok(self.key_hash()) } else { Err([name, name]) }
    }
    // @smelt:end
}
// @smelt:end
impl<T: SmeltPyRepr + 'static> SmeltPyRepr for SmeltPyView<T> {
    fn py_repr(&self) -> String { format!("{}([{}])", self.shown.class_name(), self.now().iter().map(SmeltPyRepr::py_repr).collect::<Vec<_>>().join(", ")) }
}

// @smelt:if unknown
//~ JavaScript has no such object: it is given the items.
impl<T: IntoSmeltUnknown + 'static> IntoSmeltUnknown for SmeltPyView<T> { fn into_smelt_unknown(self) -> SmeltUnknown { self.now().into_smelt_unknown() } }
impl<T: SmeltFromUnknown /*@if argument_aliases*/+ SmeltSharedErasure /*@end*/+ Clone + 'static> SmeltFromUnknown for SmeltPyView<T> {
    fn smelt_from_unknown(value: SmeltUnknown) -> Self {
        /*@if py_value*/let value = match smelt_py_carried::<Self>(value) { Ok(carried) => return carried, Err(other) => other }; /*@end*/Self::of(SmeltList::<T>::smelt_from_unknown(value).borrow().clone())
    }
}
// @smelt:end

// @smelt:if py_value
//~ A view held by a name of no static type, read as items of type `T`.
struct SmeltPyReadView { view: SmeltPyDictView }
impl<T: SmeltPyTyped> SmeltPyShown<T> for SmeltPyReadView {
    fn class_name(&self) -> &'static str { self.view.name() }
    fn len(&self) -> usize { self.view.items().len() }
    fn next(&self, from: usize) -> usize { if from < self.view.items().len() { from } else { usize::MAX } }
    fn at(&self, position: usize) -> Option<T> { self.view.items().get(position).and_then(T::from_py_value) }
    fn has_key(&self, item: &T) -> bool { self.view.items().contains(&item.clone().into_py_value()) }
    fn as_value(&self, _id: &::std::rc::Rc<()>) -> Option<SmeltPyValue> { Some(self.view.clone().into_value()) }
}
impl<T: SmeltPyTyped> SmeltPyTyped for SmeltPyView<T> {
    // @smelt:if py_value_ops
    fn smelt_len(&self) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> { Ok(SmeltPyInt::from(self.len())) }
    // @smelt:end
    fn py_type_name() -> &'static str { "dict_keys" }
    fn into_py_value(self) -> SmeltPyValue { self.shown.as_value(&self.id).unwrap_or_else(|| self.items().into_py_value()) }
    fn from_py_value(value: &SmeltPyValue) -> Option<Self> {
        let view = value.stored_as::<SmeltPyDictView>()?;
        view.items().iter().all(|item| T::from_py_value(item).is_some()).then(|| Self { id: ::std::rc::Rc::clone(&view.0.id), shown: ::std::rc::Rc::new(SmeltPyReadView { view }) })
    }
}
// @smelt:end
// @smelt:item-end
