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

// @smelt:item use_soars when columns
use ::soa_rs::Soars;

// @smelt:item-end
// @smelt:item SmeltColumns when columns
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
    //~ The record at `index`, if there is one. The list stays borrowed while it lives.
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
    fn visit_slots(&self) -> impl DoubleEndedIterator<Item = (usize, Option<T>)> + '_ { (0..self.len()).map(|index| (index, self.copy_at(index))) }
}
impl<T: ::soa_rs::Soars> Clone for SmeltColumns<T> { fn clone(&self) -> Self { Self { values: ::std::rc::Rc::clone(&self.values) } } }
impl<T: ::soa_rs::Soars> Default for SmeltColumns<T> { fn default() -> Self { Self { values: ::std::rc::Rc::default() } } }
impl<T: ::soa_rs::Soars> From<Vec<T>> for SmeltColumns<T> { fn from(values: Vec<T>) -> Self { Self::new(values) } }
impl<T: ::soa_rs::Soars> ::std::iter::FromIterator<T> for SmeltColumns<T> { fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self { Self { values: ::std::rc::Rc::new(::std::cell::RefCell::new(iter.into_iter().collect())) } } }
impl<T: ::soa_rs::SoaClone + ::std::fmt::Debug> ::std::fmt::Debug for SmeltColumns<T> { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { formatter.debug_list().entries(self.values.borrow().iter().map(T::soa_clone)).finish() } }
impl<T: ::soa_rs::SoaClone + PartialEq> PartialEq for SmeltColumns<T> { fn eq(&self, other: &Self) -> bool { self.values.borrow().iter().map(T::soa_clone).eq(other.values.borrow().iter().map(T::soa_clone)) } }

// @smelt:item-end
