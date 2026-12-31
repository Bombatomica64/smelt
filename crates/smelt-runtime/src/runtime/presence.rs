// Optional record fields stored with their key presence.
//
// JavaScript tells `{}` from `{ type: undefined }` through the constructs that
// look at keys (`in`, `Object.keys`, a spread, `Object.hasOwn`, `for…in`); a
// plain read answers `undefined` for both. An optional field is an
// `Option<T>`, which keeps the value and not the key. A field whose presence
// the program observes (`smelt_mir::Mir::presence_fields`, a whole-program
// fact; `docs/design/optional-field-presence.md`) is stored as a
// `SmeltPresence<T>` instead:
//
// * `Absent`: the record has no such key;
// * `Present(None)`: the key holds `undefined`;
// * `Present(Some(value))`: the key holds a value.
//
// A read sees the value (`value()`, an `&Option<T>`: absent and `undefined`
// read alike); a write makes the key present (`value_mut()`); a key test asks
// `is_present()`; erasure omits an absent key and keeps a present `undefined`.

// @smelt:item SmeltPresence when presence
/// An optional record field and whether its record carries the key.
#[derive(Clone, Debug, Default, PartialEq)]
enum SmeltPresence<T> {
    /// The record has no such key.
    #[default]
    Absent,
    /// The key is present; `None` is a present `undefined`.
    Present(Option<T>),
}
impl<T> SmeltPresence<T> {
    /// A key built from a plain optional, which cannot tell an absent key
    /// from `undefined`: an empty one is absent.
    fn from_option(value: Option<T>) -> Self { value.map_or(Self::Absent, |value| Self::Present(Some(value))) }
    /// The field's value: `None` when the key is absent or holds `undefined`.
    const fn value(&self) -> &Option<T> { match self { Self::Absent => const { &None }, Self::Present(value) => value } }
    /// The field's value for a write, which makes the key present.
    fn value_mut(&mut self) -> &mut Option<T> {
        if matches!(self, Self::Absent) { *self = Self::Present(None); }
        match self { Self::Present(value) => value, Self::Absent => unreachable!("a written key is present") }
    }
    /// The field's value, moved out.
    fn into_value(self) -> Option<T> { match self { Self::Absent => None, Self::Present(value) => value } }
    /// The same presence with its value converted: how a view at other type
    /// arguments sees the field.
    fn map<U>(self, convert: impl FnOnce(Option<T>) -> Option<U>) -> SmeltPresence<U> { match self { Self::Absent => SmeltPresence::Absent, Self::Present(value) => SmeltPresence::Present(convert(value)) } }
    /// Whether the record carries the key (`'f' in record`).
    const fn is_present(&self) -> bool { matches!(self, Self::Present(_)) }
    /// This key when present, else `earlier`: a spread source over what an
    /// earlier property wrote.
    fn or(self, earlier: Self) -> Self { if self.is_present() { self } else { earlier } }
}
// @smelt:item-end

// A structured clone keeps the key's presence and clones its value.
// @smelt:item impl_SmeltStructuredClone_for_SmeltPresence_T when presence & structured_clone_typed
impl<T: SmeltStructuredClone> SmeltStructuredClone for SmeltPresence<T> {
    fn smelt_clone_in(&self, memo: &mut SmeltCloneMemo) -> Result<Self, SmeltDataCloneError> {
        match self { Self::Absent => Ok(Self::Absent), Self::Present(value) => value.smelt_clone_in(memo).map(Self::Present) }
    }
}
// @smelt:item-end

// Crossing the erased boundary: a key recovered from an erased object is
// present (the caller only converts a key the object carries), and erasing
// the storage erases its value.
// @smelt:item impl_SmeltFromUnknown_for_SmeltPresence_T when presence & unknown
impl<T: 'static> SmeltFromUnknown for SmeltPresence<T> where Option<T>: SmeltFromUnknown { /*@if list_links*/const LIST_ITEM_KIND: &'static str = <Option<T> as SmeltFromUnknown>::LIST_ITEM_KIND; /*@end*//*@if strays*/const TAKES_NULL: bool = true; /*@end*/fn smelt_from_unknown(value: SmeltUnknown) -> Self { Self::Present(<Option<T> as SmeltFromUnknown>::smelt_from_unknown(value)) } }
impl<T> SmeltKey for SmeltPresence<T> where Option<T>: SmeltKey { fn same_key(&self, other: &Self) -> bool { self.value().same_key(other.value()) } fn key_hash(&self) -> Option<u64> { self.value().key_hash() } }
impl<T: 'static> IntoSmeltUnknown for SmeltPresence<T> where Option<T>: IntoSmeltUnknown { fn into_smelt_unknown(self) -> SmeltUnknown { self.into_value().into_smelt_unknown() } }
// @smelt:item-end
