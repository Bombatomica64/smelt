// A list of records stored as one array per field — what `Type::List` lowers to
// where `smelt_mir::columns` answers so.
//
// `for (const one of readings) sum += one.rain` needs one field of each record. A
// `SmeltList<Reading>` loads all of them; here the loop loads the rain alone. The
// arrays are `soa-rs`'s: one allocation, one length, and an element is a value of
// references, one to each field.
//
// The type has only what the rule allows a program to do with such a list: append a
// new record, read a field of one, and walk them. It has no identity number: a
// program that compares such lists keeps them as rows.

// @smelt:item use_soars when columns & smelt_list
use ::soa_rs::Soars;

// @smelt:item-end
// @smelt:item SmeltColumns when columns & smelt_list
/// A JavaScript array of records, stored as one array for each of their fields.
pub struct SmeltColumns<T: ::soa_rs::Soars> { values: ::std::rc::Rc<::std::cell::RefCell<::soa_rs::Soa<T>>> }
/// One record of a `SmeltColumns`: its fields can be read while the list is borrowed.
pub struct SmeltRow<'a, T: ::soa_rs::Soars> { values: ::std::cell::Ref<'a, ::soa_rs::Soa<T>>, index: usize }
impl<T: ::soa_rs::Soars> SmeltRow<'_, T> {
    #[inline]
    fn get(&self) -> T::Ref<'_> { self.values.idx(self.index) }
}
#[allow(dead_code)]
impl<T: ::soa_rs::Soars> SmeltColumns<T> {
    fn new(values: Vec<T>) -> Self { values.into_iter().collect() }
    fn borrow(&self) -> ::std::cell::Ref<'_, ::soa_rs::Soa<T>> { self.values.borrow() }
    fn borrow_mut(&self) -> ::std::cell::RefMut<'_, ::soa_rs::Soa<T>> { self.values.borrow_mut() }
    fn len(&self) -> usize { self.values.borrow().len() }
    fn is_empty(&self) -> bool { self.len() == 0 }
    //~ The record at `index`, which is one of the list. The list stays borrowed while it lives.
    #[inline]
    fn row_at(&self, index: usize) -> SmeltRow<'_, T> { SmeltRow { values: self.values.borrow(), index } }
    //~ The record at `index`, if there is one.
    #[inline]
    fn row(&self, index: usize) -> Option<SmeltRow<'_, T>> { let values = self.values.borrow(); (index < values.len()).then_some(SmeltRow { values, index }) }
}
#[allow(dead_code)]
impl<T: ::soa_rs::SoaClone> SmeltColumns<T> {
    //~ A copy of the record at `index`.
    fn copy_at(&self, index: usize) -> Option<T> { self.values.borrow().get(index).map(T::soa_clone) }
    //~ The records a walk that may append to the list reaches, each copied when its
    //~ turn comes. None is ever removed.
    fn visit_entries(&self) -> impl DoubleEndedIterator<Item = (usize, T)> + '_ { (0..self.len()).filter_map(|index| self.copy_at(index).map(|item| (index, item))) }
    //~ The same records as rows, for a use that a record takes part in whole.
    fn rows(&self) -> SmeltList<T> { SmeltList::new(self.values.borrow().iter().map(T::soa_clone).collect()) }
    fn visit_slots(&self) -> impl DoubleEndedIterator<Item = (usize, Option<T>)> + '_ { (0..self.len()).map(|index| (index, self.copy_at(index))) }
}
impl<T: ::soa_rs::Soars> Clone for SmeltColumns<T> { fn clone(&self) -> Self { Self { values: ::std::rc::Rc::clone(&self.values) } } }
impl<T: ::soa_rs::Soars> Default for SmeltColumns<T> { fn default() -> Self { Self { values: ::std::rc::Rc::default() } } }
impl<T: ::soa_rs::Soars> From<Vec<T>> for SmeltColumns<T> { fn from(values: Vec<T>) -> Self { Self::new(values) } }
impl<T: ::soa_rs::Soars> ::std::iter::FromIterator<T> for SmeltColumns<T> { fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self { Self { values: ::std::rc::Rc::new(::std::cell::RefCell::new(iter.into_iter().collect())) } } }
impl<T: ::soa_rs::SoaClone + ::std::fmt::Debug> ::std::fmt::Debug for SmeltColumns<T> { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { formatter.debug_list().entries(self.values.borrow().iter().map(T::soa_clone)).finish() } }
impl<T: ::soa_rs::SoaClone + PartialEq> PartialEq for SmeltColumns<T> { fn eq(&self, other: &Self) -> bool { self.values.borrow().iter().map(T::soa_clone).eq(other.values.borrow().iter().map(T::soa_clone)) } }

// @smelt:item-end

// Every class and record of a crate gets these, for its own fields too, whether or not
// the program converts that one: a type that it does convert keeps its lists as rows.
// So each goes through the rows.
// @smelt:item impl_values_of_SmeltColumns when columns & smelt_list
// @smelt:if unknown
impl<T: ::soa_rs::SoaClone + IntoSmeltUnknown + Clone> IntoSmeltUnknown for SmeltColumns<T> {
    fn into_smelt_unknown(self) -> SmeltUnknown { self.rows().into_smelt_unknown() }
}
impl<T: ::soa_rs::Soars + Clone> SmeltFromUnknown for SmeltColumns<T> where SmeltList<T>: SmeltFromUnknown {
    const HOLDS_RECORD: bool = <SmeltList<T> as SmeltFromUnknown>::HOLDS_RECORD;
    fn smelt_from_unknown(value: SmeltUnknown) -> Self { Self::new(SmeltList::<T>::smelt_from_unknown(value).into_vec()) }
}
// @smelt:if dep_serde_json
impl<T: ::soa_rs::SoaClone + serde::Serialize> serde::Serialize for SmeltColumns<T> { fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> { serde::Serialize::serialize(&self.rows(), serializer) } }
impl<'de, T: ::soa_rs::Soars + serde::Deserialize<'de>> serde::Deserialize<'de> for SmeltColumns<T> { fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> { <Vec<T> as serde::Deserialize>::deserialize(deserializer).map(Self::new) } }
// @smelt:end
// @smelt:end
// @smelt:if deep_eq
impl<T: ::soa_rs::SoaClone + SmeltDeepEq> SmeltDeepEq for SmeltColumns<T> {
    fn smelt_deep_eq(&self, other: &Self, seen: &mut SmeltDeepSeen) -> bool { self.rows().smelt_deep_eq(&other.rows(), seen) }
}
// @smelt:end
// @smelt:if structured_clone_typed
impl<T: ::soa_rs::SoaClone + SmeltStructuredClone + Clone + 'static> SmeltStructuredClone for SmeltColumns<T> {
    fn smelt_clone_in(&self, memo: &mut SmeltCloneMemo) -> Result<Self, SmeltDataCloneError> { Ok(Self::new(self.rows().smelt_clone_in(memo)?.into_vec())) }
}
// @smelt:end

// @smelt:item-end
// @smelt:item impl_SmeltInspect_for_SmeltColumns when columns & smelt_list
impl<T: ::soa_rs::SoaClone + SmeltInspect> SmeltInspect for SmeltColumns<T> {
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, depth: usize) -> String { self.rows().smelt_inspect(ctx, depth) }
}
// @smelt:item-end

// @smelt:item smelt_py_columns_read when columns & smelt_list & python_list_read
/// [`smelt_py_list_read`] of a list stored by field: a copy of the record.
fn smelt_py_columns_read<T: ::soa_rs::SoaClone>(list: &SmeltColumns<T>, index: i64) -> Result<T, Box<dyn ::std::error::Error>> {
    let at = if index < 0 { index.saturating_add(i64::try_from(list.len()).unwrap_or(i64::MAX)) } else { index };
    usize::try_from(at).ok().and_then(|at| list.copy_at(at)).ok_or_else(|| smelt_py_index_error("list index out of range"))
}
// @smelt:item-end

// @smelt:item impl_SmeltKey_for_SmeltColumns when columns & smelt_list & js_keyed
impl<T: ::soa_rs::Soars> SmeltKey for SmeltColumns<T> { fn same_key(&self, other: &Self) -> bool { ::std::rc::Rc::ptr_eq(&self.values, &other.values) } fn key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(&::std::rc::Rc::as_ptr(&self.values).addr())) } /*@if py_unhashable_containers*/fn checked_hash(&self) -> Result<Option<u64>, [&'static str; 2]> { Err(["list", "list"]) } /*@end*/}
// @smelt:item-end
