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
//   as JavaScript's spread does);
// * an erasure into `SmeltUnknown` runs nothing: the erased object stores the
//   getter and the setter (`into_property`);
// * a write of the field is `.put(value)`: a plain value is replaced, and a
//   class's `set` accessor is handed back for the caller to run
//   (`SmeltPut::finish`), which it does after its borrow of the record ends. A
//   property with only a getter refuses the write with a `TypeError`;
// * a value the program changed through a copy goes back with `.store_back(..)`,
//   which is no write: it reaches a plain value and leaves an accessor alone.
//
// Records no literal supplies through a getter keep plain fields.

// Emits the accessor storage type.
//
// With the erased runtime present (the `unknown` gate), an accessor also
// crosses the `SmeltUnknown` boundary, and stays an accessor: the erased object
// stores its getter (and setter), which every read of the property runs, and a
// record converted from an object that has a getter reads through that object.
// @smelt:item impl_IntoSmeltUnknown_for_SmeltAccessor_T when accessors & unknown
#[allow(dead_code)]
impl<T: 'static> SmeltAccessor<T> {
    /// The property an erased object stores for this accessor: a getter stays one, `erase` converting each answer.
    fn into_property(self, erase: impl Fn(T) -> SmeltUnknown + 'static) -> SmeltUnknown {
        match self { Self::Value(value) | Self::Absent(value) => erase(value), Self::Getter(getter, _) | Self::Property(getter, _) => SmeltUnknown::Object(SmeltObject::new(Vec::from([("__smelt_get".to_owned(), SmeltUnknown::Function(::std::rc::Rc::new(move |_: Vec<SmeltUnknown>| Ok(erase(getter())))))]))) }
    }
    /// [`Self::into_property`] of an accessor that may have a setter, which gets the written value converted by `recover`.
    fn into_property_with(self, erase: impl Fn(T) -> SmeltUnknown + 'static, recover: impl Fn(SmeltUnknown) -> T + 'static) -> SmeltUnknown {
        let setter = if let Self::Property(_, setter) = &self { Some(setter.clone()) } else { None };
        let property = self.into_property(erase);
        if let (Some(setter), SmeltUnknown::Object(accessor)) = (setter, &property) { accessor.insert("__smelt_setter", SmeltUnknown::Function(::std::rc::Rc::new(move |written: Vec<SmeltUnknown>| { setter(recover(written.into_iter().next().unwrap_or(SmeltUnknown::Undefined))); Ok(SmeltUnknown::Undefined) }))); }
        property
    }
    /// The accessor of a record converted from `object`, whose property `key` is a getter; `None` when it holds a value or nothing.
    fn of_object(object: &SmeltObject, key: &'static str, recover: impl Fn(SmeltUnknown) -> T + 'static, erase: impl Fn(T) -> SmeltUnknown + 'static) -> Option<Self> {
        let Some(SmeltUnknown::Object(accessor)) = object.get(key).or_else(|| object.get(&format!("__smelt_method:{key}"))) else { return None };
        if !smelt_is_accessor(&accessor) || !accessor.contains_key("__smelt_get") { return None; }
        let (read, written) = (object.clone(), object.clone());
        let getter = ::std::rc::Rc::new(move || recover(smelt_erased_member(&read, key).unwrap_or(SmeltUnknown::Undefined)));
        if !accessor.contains_key("__smelt_setter") { return Some(Self::Getter(getter, "Object")); }
        Some(Self::Property(getter, ::std::rc::Rc::new(move |value| smelt_index_assign(&mut SmeltUnknown::Object(written.clone()), key, erase(value)))))
    }
    /// The accessor of a record that became the object `accessor` was a property of; both halves run on `this`, that object now.
    fn of_adopted(accessor: SmeltObject, this: impl Fn() -> SmeltUnknown + 'static, recover: impl Fn(SmeltUnknown) -> T + 'static, erase: impl Fn(T) -> SmeltUnknown + 'static) -> Self {
        let this = ::std::rc::Rc::new(this);
        let setter = accessor.get("__smelt_setter").map(|setter| {
            let this = ::std::rc::Rc::clone(&this);
            move |value| {
                /*@if this_channel*/let _smelt_this_guard = smelt_push_this(this());/*@end*/
                smelt_call_erased(setter.clone(), Vec::from([erase(value)]), "set");
            }
        });
        let getter = ::std::rc::Rc::new(move || recover(smelt_resolve_accessor(SmeltUnknown::Object(accessor.clone()), || this())));
        match setter { Some(setter) => Self::Property(getter, ::std::rc::Rc::new(setter)), None => Self::Getter(getter, "Object") }
    }
}
/// The accessor of the property `key` of `object`, when that has a getter.
#[allow(dead_code)]
fn smelt_getter_of(object: &SmeltObject, key: &str) -> Option<SmeltObject> {
    smelt_written_accessor(object, &JsString::from(key)).filter(|accessor| accessor.contains_key("__smelt_get"))
}
smelt_key_of_no_identity!({ T } SmeltAccessor<T>);
impl<T: IntoSmeltUnknown + 'static> IntoSmeltUnknown for SmeltAccessor<T> { fn into_smelt_unknown(self) -> SmeltUnknown { self.into_property(T::into_smelt_unknown) } }
impl<T: SmeltFromUnknown + Clone + 'static> SmeltFromUnknown for SmeltAccessor<T> { /*@if list_links*/const LIST_ITEM_KIND: &'static str = T::LIST_ITEM_KIND; /*@end*//*@if strays*/const TAKES_NULL: bool = T::TAKES_NULL; const REFUSES_UNDEFINED: bool = T::REFUSES_UNDEFINED; /*@end*/fn smelt_from_unknown(value: SmeltUnknown) -> Self { Self::constant(T::smelt_from_unknown(value)) } }
// @smelt:item-end

// @smelt:item SmeltAccessor when accessors
/// A record field some object computes: a plain value, a missing key (with what it reads as), a getter every read runs (with the name of its object's class), or a getter and a setter.
#[allow(dead_code)]
enum SmeltAccessor<T> { Value(T), Absent(T), Getter(::std::rc::Rc<dyn Fn() -> T>, &'static str), Property(::std::rc::Rc<dyn Fn() -> T>, ::std::rc::Rc<dyn Fn(T)>) }
/// What a write of an accessor field came to: stored, a setter still to run, or refused by a property with only a getter.
#[allow(dead_code)]
enum SmeltPut<T> { Stored, Set(::std::rc::Rc<dyn Fn(T)>, T), Refused(&'static str) }
#[allow(dead_code)]
impl<T> SmeltPut<T> { fn finish(self, property: &str) { match self { Self::Stored => {}, Self::Set(setter, value) => setter(value), Self::Refused(owner) => smelt_panic_raise(SmeltPanic { class: "TypeError".to_owned(), message: format!("Cannot set property {property} of #<{owner}> which has only a getter") }) } } }
#[allow(dead_code)]
impl<T> SmeltAccessor<T> {
    fn property(getter: ::std::rc::Rc<dyn Fn() -> T>, setter: ::std::rc::Rc<dyn Fn(T)>) -> Self { Self::Property(getter, setter) }
    fn put(&mut self, value: T) -> SmeltPut<T> { match self { Self::Value(_) | Self::Absent(_) => { *self = Self::Value(value); SmeltPut::Stored }, Self::Getter(_, owner) => SmeltPut::Refused(owner), Self::Property(_, setter) => SmeltPut::Set(setter.clone(), value) } }
    fn set(self, property: &str, value: T) -> bool { let done = match self { Self::Value(_) | Self::Absent(_) => return true, Self::Getter(_, owner) => SmeltPut::Refused(owner), Self::Property(_, setter) => SmeltPut::Set(setter, value) }; done.finish(property); false }
    fn store_back(&mut self, value: T) { if matches!(self, Self::Value(_) | Self::Absent(_)) { *self = Self::Value(value); } }
    fn into_read(self) -> T { match self { Self::Value(value) | Self::Absent(value) => value, Self::Getter(getter, _) | Self::Property(getter, _) => getter() } }
    fn of_class(getter: ::std::rc::Rc<dyn Fn() -> T>, class: &'static str) -> Self { Self::Getter(getter, class) }
}
/// The accessors of an object literal that read the object they belong to are stored once it exists.
#[allow(dead_code)]
impl<T: Clone + 'static> SmeltAccessor<T> {
    fn define_getter(&mut self, getter: ::std::rc::Rc<dyn Fn() -> T>) { *self = match self { Self::Property(_, setter) => Self::Property(getter, setter.clone()), Self::Value(_) | Self::Absent(_) | Self::Getter(..) => Self::Getter(getter, "Object") }; }
    fn define_setter(&mut self, setter: ::std::rc::Rc<dyn Fn(T)>) { let getter: ::std::rc::Rc<dyn Fn() -> T> = match self { Self::Value(value) | Self::Absent(value) => { let value = value.clone(); ::std::rc::Rc::new(move || value.clone()) }, Self::Getter(getter, _) | Self::Property(getter, _) => getter.clone() }; *self = Self::Property(getter, setter); }
}
impl<T> SmeltAccessor<T> { fn new(getter: ::std::rc::Rc<dyn Fn() -> T>) -> Self { Self::Getter(getter, "Object") } fn constant(value: T) -> Self { Self::Value(value) } }
#[allow(dead_code)]
impl<T> SmeltAccessor<Option<T>> { const fn from_option(value: Option<T>) -> Self { if value.is_some() { Self::Value(value) } else { Self::Absent(value) } } const fn is_present(&self) -> bool { !matches!(self, Self::Absent(_)) } }
impl<T: Clone> SmeltAccessor<T> { fn get(&self) -> T { match self { Self::Value(value) | Self::Absent(value) => value.clone(), Self::Getter(getter, _) | Self::Property(getter, _) => getter() } } }
impl<T: Clone> Clone for SmeltAccessor<T> { fn clone(&self) -> Self { match self { Self::Value(value) => Self::Value(value.clone()), Self::Absent(value) => Self::Absent(value.clone()), Self::Getter(getter, class) => Self::Getter(getter.clone(), class), Self::Property(getter, setter) => Self::Property(getter.clone(), setter.clone()) } } }
impl<T: Default> Default for SmeltAccessor<T> { fn default() -> Self { Self::Value(T::default()) } }
impl<T: ::std::fmt::Debug> ::std::fmt::Debug for SmeltAccessor<T> { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { match self { Self::Value(value) | Self::Absent(value) => value.fmt(formatter), Self::Getter(getter, _) | Self::Property(getter, _) => getter().fmt(formatter) } } }
impl<T: PartialEq + Clone> PartialEq for SmeltAccessor<T> { fn eq(&self, other: &Self) -> bool { self.get() == other.get() } }
// @smelt:item-end
