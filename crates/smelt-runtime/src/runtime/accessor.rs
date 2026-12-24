// Record fields stored as accessors (object-literal `get`ters).
//
// JavaScript evaluates a getter on every read:
//
// ```ts
// function makeCounter(): Counter {
//   let value: number | undefined;
//   return { bump: () => { value = (value ?? 0) + 1; }, get cachedValue() { return value; } };
// }
// ```
//
// `counter.cachedValue` answers `undefined` before `bump()` and `1` after it.
// A struct field holding the getter's value at construction froze it at the
// first value. A hand port stores the getter and calls it on each read, so a
// record field that some construction site supplies through a getter
// (`smelt_hir::Crate::accessor_fields`, decided by the frontend) is stored as
// a `SmeltAccessor<T>` ([`ACCESSOR_TYPE`]) instead of a `T`:
//
// * construction from the literal hands the getter closure to
//   `SmeltAccessor::new`; any other construction (an adapter rebuilding the
//   record, a `Default`) supplies a plain value through
//   `SmeltAccessor::constant`;
// * every read of the field is `.get()`, which runs the getter now —
//   a direct read, a destructuring, a spread (which copies the current value,
//   as JavaScript's spread does) and the erasure into `SmeltUnknown` (the
//   getter is evaluated at erase time);
// * a write of the field is `.put(value)`: a plain value is replaced, and a
//   class's `set` accessor is handed back for the caller to run, which it does
//   after its borrow of the record ends.
//
// Records no literal supplies through a getter keep plain fields.

// Emits the accessor storage type.
//
// With the erased runtime present (the `unknown` gate), an accessor also
// crosses the `SmeltUnknown` boundary: erasing it reads the getter at that
// point, and recovering one from an erased value answers that value on every
// read (the erased object carries no live getter for a record field).
// @smelt:item impl_IntoSmeltUnknown_for_SmeltAccessor_T when accessors & unknown
impl<T: IntoSmeltUnknown + 'static> IntoSmeltUnknown for SmeltAccessor<T> { fn into_smelt_unknown(self) -> SmeltUnknown { match self { Self::Value(value) | Self::Absent(value) => value.into_smelt_unknown(), Self::Getter(getter) | Self::Property(getter, _) => getter().into_smelt_unknown() } } }
impl<T: SmeltFromUnknown + Clone + 'static> SmeltFromUnknown for SmeltAccessor<T> { /*@if list_links*/const LIST_ITEM_KIND: &'static str = T::LIST_ITEM_KIND; /*@end*/fn smelt_from_unknown(value: SmeltUnknown) -> Self { Self::constant(T::smelt_from_unknown(value)) } }
// @smelt:item-end

// @smelt:item SmeltAccessor when accessors
/// A record field some object computes: a plain value, a missing key (with what it reads as), a getter every read runs, or a getter and a setter.
#[allow(dead_code)]
enum SmeltAccessor<T> { Value(T), Absent(T), Getter(::std::rc::Rc<dyn Fn() -> T>), Property(::std::rc::Rc<dyn Fn() -> T>, ::std::rc::Rc<dyn Fn(T)>) }
/// What is left to do for a write an accessor field did not store: its setter to run, if it has one.
#[allow(dead_code)]
type SmeltPut<T> = Option<(Option<::std::rc::Rc<dyn Fn(T)>>, T)>;
#[allow(dead_code)]
impl<T> SmeltAccessor<T> {
    fn property(getter: ::std::rc::Rc<dyn Fn() -> T>, setter: ::std::rc::Rc<dyn Fn(T)>) -> Self { Self::Property(getter, setter) }
    fn put(&mut self, value: T) -> SmeltPut<T> { match self { Self::Value(_) | Self::Absent(_) => { *self = Self::Value(value); None }, Self::Getter(_) => Some((None, value)), Self::Property(_, setter) => Some((Some(setter.clone()), value)) } }
}
/// The accessors of an object literal that read the object they belong to are stored once it exists.
#[allow(dead_code)]
impl<T: Clone + 'static> SmeltAccessor<T> {
    fn define_getter(&mut self, getter: ::std::rc::Rc<dyn Fn() -> T>) { *self = match self { Self::Property(_, setter) => Self::Property(getter, setter.clone()), Self::Value(_) | Self::Absent(_) | Self::Getter(_) => Self::Getter(getter) }; }
    fn define_setter(&mut self, setter: ::std::rc::Rc<dyn Fn(T)>) { let getter: ::std::rc::Rc<dyn Fn() -> T> = match self { Self::Value(value) | Self::Absent(value) => { let value = value.clone(); ::std::rc::Rc::new(move || value.clone()) }, Self::Getter(getter) | Self::Property(getter, _) => getter.clone() }; *self = Self::Property(getter, setter); }
}
impl<T> SmeltAccessor<T> { fn new(getter: ::std::rc::Rc<dyn Fn() -> T>) -> Self { Self::Getter(getter) } fn constant(value: T) -> Self { Self::Value(value) } }
#[allow(dead_code)]
impl<T> SmeltAccessor<Option<T>> { const fn from_option(value: Option<T>) -> Self { if value.is_some() { Self::Value(value) } else { Self::Absent(value) } } const fn is_present(&self) -> bool { !matches!(self, Self::Absent(_)) } }
impl<T: Clone> SmeltAccessor<T> { fn get(&self) -> T { match self { Self::Value(value) | Self::Absent(value) => value.clone(), Self::Getter(getter) | Self::Property(getter, _) => getter() } } }
impl<T: Clone> Clone for SmeltAccessor<T> { fn clone(&self) -> Self { match self { Self::Value(value) => Self::Value(value.clone()), Self::Absent(value) => Self::Absent(value.clone()), Self::Getter(getter) => Self::Getter(getter.clone()), Self::Property(getter, setter) => Self::Property(getter.clone(), setter.clone()) } } }
impl<T: Default> Default for SmeltAccessor<T> { fn default() -> Self { Self::Value(T::default()) } }
impl<T: ::std::fmt::Debug> ::std::fmt::Debug for SmeltAccessor<T> { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { match self { Self::Value(value) | Self::Absent(value) => value.fmt(formatter), Self::Getter(getter) | Self::Property(getter, _) => getter().fmt(formatter) } } }
impl<T: PartialEq + Clone> PartialEq for SmeltAccessor<T> { fn eq(&self, other: &Self) -> bool { self.get() == other.get() } }
// @smelt:item-end
