// A Python tuple whose length only the run tells: `*args`, `tuple[T, ...]`. A
// tuple of a written length is a Rust tuple.
//
// The items are kept as the list a call or a display builds them in, so that
// an operation a tuple and a list share (a loop, `len`, `in`) reads that list
// and copies nothing. Nothing writes to it: a `list(t)` is a new list.

// @smelt:item SmeltPyTuple when py_tuple
/// A Python tuple of any length, whose items have one type.
#[allow(dead_code)]
struct SmeltPyTuple<T> {
    items: SmeltList<T>,
}

impl<T> Clone for SmeltPyTuple<T> { fn clone(&self) -> Self { Self { items: self.items.clone() } } }
impl<T: ::std::fmt::Debug> ::std::fmt::Debug for SmeltPyTuple<T> { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { self.items.fmt(formatter) } }
impl<T> Default for SmeltPyTuple<T> { fn default() -> Self { Self { items: SmeltList::default() } } }
impl<T: PartialEq> PartialEq for SmeltPyTuple<T> { fn eq(&self, other: &Self) -> bool { self.items == other.items } }
impl<T: Eq> Eq for SmeltPyTuple<T> {}
impl<T: PartialOrd> PartialOrd for SmeltPyTuple<T> { fn partial_cmp(&self, other: &Self) -> Option<::std::cmp::Ordering> { self.items.borrow().partial_cmp(&*other.items.borrow()) } }
impl<T: Ord> Ord for SmeltPyTuple<T> { fn cmp(&self, other: &Self) -> ::std::cmp::Ordering { self.items.borrow().cmp(&*other.items.borrow()) } }
impl<T: ::std::hash::Hash> ::std::hash::Hash for SmeltPyTuple<T> { fn hash<H: ::std::hash::Hasher>(&self, state: &mut H) { self.items.hash(state); } }

// @smelt:if js_keyed
//~ A key of `dict[tuple[int, ...], V]`: as many items, each the same key.
impl<T: SmeltJsKeyEq> SmeltJsKeyEq for SmeltPyTuple<T> {
    fn same_js_key(&self, other: &Self) -> bool {
        let (left, right) = (self.items.borrow(), other.items.borrow());
        left.len() == right.len() && left.iter().zip(right.iter()).all(|(left, right)| left.same_js_key(right))
    }
    fn js_key_hash(&self) -> Option<u64> { self.items.borrow().iter().map(SmeltJsKeyEq::js_key_hash).collect::<Option<Vec<_>>>().map(|hashes| smelt_js_hash_one(&hashes)) }
}
// @smelt:end

// @smelt:if unknown
//~ Erased as a tuple of a written length is. A member of
//~ `set[tuple[int, ...]]` is the same when each pair of items is.
impl<T: IntoSmeltUnknown + Clone> IntoSmeltUnknown for SmeltPyTuple<T> {
    fn into_smelt_unknown(self) -> SmeltUnknown { SmeltUnknown::Array(self.items.to_vec().into_iter().map(IntoSmeltUnknown::into_smelt_unknown).collect::<Vec<_>>().into()) }
    fn smelt_same_member(&self, other: &Self) -> bool {
        let (left, right) = (self.items.borrow(), other.items.borrow());
        left.len() == right.len() && left.iter().zip(right.iter()).all(|(left, right)| left.smelt_same_member(right))
    }
    fn smelt_member_hash_key(&self) -> Option<u64> { self.items.borrow().iter().map(T::smelt_member_hash_key).collect::<Option<Vec<_>>>().map(|hashes| smelt_js_hash_one(&hashes)) }
}
impl<T: SmeltFromUnknown + Clone + 'static> SmeltFromUnknown for SmeltPyTuple<T> {
    fn smelt_from_unknown(value: SmeltUnknown) -> Self {
        /*@if py_value*/let value = match smelt_py_carried::<Self>(value) { Ok(carried) => return carried, Err(other) => other }; /*@end*/let items = match value { SmeltUnknown::Array(values) => values.into_vec(), _ => Vec::new() };
        Self::new(SmeltList::new(items.into_iter().map(T::smelt_from_unknown).collect()))
    }
}
// @smelt:else
// @smelt:if js_keyed
//= impl<T: SmeltJsMember> SmeltJsMember for SmeltPyTuple<T> {
//=     fn js_same_member(&self, other: &Self) -> bool {
//=         let (left, right) = (self.items.borrow(), other.items.borrow());
//=         left.len() == right.len() && left.iter().zip(right.iter()).all(|(left, right)| left.js_same_member(right))
//=     }
//=     fn js_member_hash_key(&self) -> Option<u64> { self.items.borrow().iter().map(SmeltJsMember::js_member_hash_key).collect::<Option<Vec<_>>>().map(|hashes| smelt_js_hash_one(&hashes)) }
//= }
// @smelt:end
// @smelt:end

#[allow(dead_code)]
impl<T: Clone> SmeltPyTuple<T> {
    //~ The tuple of `items`, a list only this tuple holds.
    const fn new(items: SmeltList<T>) -> Self { Self { items } }
    //~ The items as the list a loop walks.
    fn items(&self) -> SmeltList<T> { self.items.clone() }
    //~ `len(t)`.
    fn len(&self) -> i64 { i64::try_from(self.items.borrow().len()).unwrap_or(i64::MAX) }
    //~ `t[i]`, a negative `i` counting from the end.
    fn get(&self, index: i64) -> Result<T, Box<dyn ::std::error::Error>> {
        let items = self.items.borrow();
        let at = if index < 0 { index.saturating_add(i64::try_from(items.len()).unwrap_or(i64::MAX)) } else { index };
        usize::try_from(at).ok().and_then(|at| items.get(at).cloned()).ok_or_else(|| smelt_py_index_error("tuple index out of range"))
    }
}

//~ What compares the items.
#[allow(dead_code)]
impl<T: PartialEq> SmeltPyTuple<T> {
    //~ `x in t`.
    fn contains(&self, item: &T) -> bool { self.items.borrow().contains(item) }
    //~ `t.count(x)`.
    fn count(&self, item: &T) -> SmeltPyInt { SmeltPyInt::from(self.items.borrow().iter().filter(|candidate| *candidate == item).count()) }
    //~ `t.index(x)`: the first position holding `x`.
    fn index(&self, item: &T) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> {
        self.items.borrow().iter().position(|candidate| candidate == item).map(SmeltPyInt::from).ok_or_else(|| smelt_py_value_error("tuple.index(x): x not in tuple"))
    }
    //~ `t == u`.
    fn equals(&self, other: &Self) -> bool { self.items == other.items }
}

// @smelt:if py_typed_params
//~ The same, where the items are values of a type parameter: its type argument
//~ compares them.
#[allow(dead_code)]
impl<T: SmeltPyTyped> SmeltPyTuple<T> {
    fn typed_position(&self, item: &T) -> Option<usize> { self.items.borrow().iter().position(|candidate| candidate.smelt_is_or_eq(item)) }
    fn typed_contains(&self, item: &T) -> bool { self.typed_position(item).is_some() }
    fn typed_count(&self, item: &T) -> SmeltPyInt { SmeltPyInt::from(self.items.borrow().iter().filter(|candidate| candidate.smelt_is_or_eq(item)).count()) }
    fn typed_index(&self, item: &T) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> {
        self.typed_position(item).map(SmeltPyInt::from).ok_or_else(|| smelt_py_value_error("tuple.index(x): x not in tuple"))
    }
    fn typed_equals(&self, other: &Self) -> bool {
        let (left, right) = (self.items.borrow(), other.items.borrow());
        left.len() == right.len() && left.iter().zip(right.iter()).all(|(left, right)| left.smelt_is_or_eq(right))
    }
}
// @smelt:end

impl<T: SmeltPyRepr> SmeltPyRepr for SmeltPyTuple<T> {
    fn py_repr(&self) -> String {
        let items = self.items.borrow();
        if items.len() == 1 { format!("({},)", smelt_py_repr_items(items.iter())) } else { format!("({})", smelt_py_repr_items(items.iter())) }
    }
}

impl<T: SmeltPyJson> SmeltPyJson for SmeltPyTuple<T> { fn py_json(&self, out: &mut SmeltPyJsonText) { self.items.py_json(out); } }

// @smelt:item-end
