// `IntoSmeltUnknown`, `SmeltFromUnknown` and the extension traits over them.

// @smelt:item IntoSmeltUnknown when unknown
pub trait IntoSmeltUnknown {
    fn into_smelt_unknown(self) -> SmeltUnknown;
    //~ SameValueZero between two values of this type: the equality a `Set`
    //~ tests membership with. The default compares the erasures, ALWAYS
    //~ correct; a type that can compare itself in place overrides it, so a
    //~ member test neither clones nor erases either side.
    fn smelt_same_member(&self, other: &Self) -> bool where Self: Clone + Sized {
        self.clone().into_smelt_unknown().same_js_key(&other.clone().into_smelt_unknown())
    }
    //~ The `Set` hash-index key of this value: `smelt_js_member_hash_key` of
    //~ its erasure, overridden on the same terms as `smelt_same_member`.
    fn smelt_member_hash_key(&self) -> Option<u64> where Self: Clone + Sized {
        smelt_js_member_hash_key(&self.clone().into_smelt_unknown())
    }
// @smelt:if py_unhashable
    //~ The same of a Python value, or the names of its type and of the one that
    //~ keeps it from being hashed.
    fn py_member_hash(&self) -> Result<Option<u64>, [&'static str; 2]> where Self: Clone + Sized { Ok(self.smelt_member_hash_key()) }
    //~ The hash of this value as a dictionary's key, or its `TypeError`.
    fn py_key_hash(&self) -> Option<u64> where Self: Clone + Sized { self.py_member_hash().unwrap_or_else(|[name, part]| smelt_panic_throw(smelt_py_unusable(name, "a dict key", part))) }
// @smelt:end
    //~ A lossless integer key for Set membership, only for representations
    //~ where equal keys imply SameValueZero and no other value equals one.
    //~ Opt out by default: discovering keys must never invoke user code.
    fn smelt_integer_key(&self) -> Option<i32> { None }
// @smelt:if object_integrity
    //~ The identity of the object this value is, for the integrity table: the id it
    //~ has once erased. The types that hold one answer without erasing it.
    fn smelt_integrity_id(&self) -> Option<usize> where Self: Clone + Sized {
        smelt_unknown_integrity_id(&self.clone().into_smelt_unknown())
    }
// @smelt:end
    //~ Puts the erasure of this container's elements in `slot`, an `Option` of
    //~ the functions that do it; a type that is no container leaves it. The
    //~ live view of a container needs its elements to convert BACK, and asks
    //~ here how they erase (`SmeltFromUnknown::smelt_into_shared_unknown`): a
    //~ list of functions converts back too, and functions have no such erasure.
    #[allow(dead_code)]
    fn smelt_element_erasure(_slot: &mut dyn ::std::any::Any) where Self: Sized + 'static {}
// @smelt:if nullish_test
    //~ Whether this value is `null` or `undefined`, as `??` asks: the value of
    //~ a type parameter, whose type argument decides it. No value of most types
    //~ is, so nothing is read to say so; the types that hold an absent value
    //~ override it: `Option`, `()`, `JsNull`, `SmeltUnknown`, `SmeltPyValue`, and
    //~ a generated union with such an arm. The two storage forms of a record
    //~ field, `SmeltPresence` and `SmeltAccessor`, do not: neither is ever a
    //~ type argument.
    fn smelt_is_nullish(&self) -> bool { false }
// @smelt:end
// @smelt:if null_test
    //~ Whether this value erases to `null`, as `=== null` asks, on the same
    //~ terms; the other absent value is `undefined`.
    fn smelt_is_null(&self) -> bool { false }
    fn smelt_is_undefined_tag(&self) -> bool { self.smelt_is_nullish() && !self.smelt_is_null() }
// @smelt:end
// @smelt:if nested_absence
    //~ Whether this value is `undefined`, the `None` of an `Option` around it,
    //~ on the same terms.
    fn smelt_is_undefined(&self) -> bool { false }
// @smelt:end
// @smelt:if json_typed
    //~ `SerializeJSONProperty` for this value (the `JSON.stringify` text it
    //~ contributes as the property `key`), appended to `out`: `Ok(false)`, with
    //~ nothing written, when the value has no JSON text (`undefined`, a function,
    //~ a symbol), which an object omits and an array writes as `null`.
    //~
    //~ The default is the erased path, ALWAYS correct: the value is erased and
    //~ written by `smelt_json_write`, exactly as an erased `JSON.stringify` does.
    //~ A type whose JSON text follows from its static shape (a scalar, a string,
    //~ a list, a generated record) overrides it to write itself without building
    //~ the erased object first; a generic `T` reaches the override through this
    //~ trait, which every generated type parameter is already bounded by.
    fn smelt_json_write(&self, key: SmeltJsonKey<'_>, out: &mut String) -> Result<bool, &'static str> where Self: Clone + Sized {
        smelt_json_write_erased(key, self.clone().into_smelt_unknown(), out)
    }
// @smelt:end
}

//~ A callback parameter passed by shared reference (see
//~ `callback_param_is_shared_reference`) is still erased back into a JS array
//~ by the erased-callback adapters, and that walk yields `&SmeltUnknown`
//~ rather than an owned value. Erasing a borrowed value clones it, which the
//~ erasure would have done anyway when it built the `SmeltArray`; the saving
//~ is on the ARGUMENT, which does not deep-copy the list per element.
impl IntoSmeltUnknown for &SmeltUnknown { fn into_smelt_unknown(self) -> SmeltUnknown { self.clone() }/*@if nullish_test*/ fn smelt_is_nullish(&self) -> bool { SmeltUnknown::smelt_is_nullish(self) }/*@end*//*@if null_test*/ fn smelt_is_null(&self) -> bool { SmeltUnknown::smelt_is_null(self) }/*@end*//*@if nested_absence*/ fn smelt_is_undefined(&self) -> bool { SmeltUnknown::smelt_is_undefined(self) }/*@end*/ }

impl IntoSmeltUnknown for SmeltUnknown {
// @smelt:if object_integrity
    fn smelt_integrity_id(&self) -> Option<usize> { smelt_unknown_integrity_id(self) }
// @smelt:end
    fn into_smelt_unknown(self) -> SmeltUnknown {
        self
    }
// @smelt:if nullish_test
    fn smelt_is_nullish(&self) -> bool { matches!(self, Self::Null | Self::Undefined) }
// @smelt:end
// @smelt:if null_test
    fn smelt_is_null(&self) -> bool { matches!(self, Self::Null) }
// @smelt:end
// @smelt:if nested_absence
    fn smelt_is_undefined(&self) -> bool { matches!(self, Self::Undefined) }
// @smelt:end
    fn smelt_same_member(&self, other: &Self) -> bool { self.same_js_key(other) }
    fn smelt_member_hash_key(&self) -> Option<u64> { smelt_js_member_hash_key(self) }
    fn smelt_integer_key(&self) -> Option<i32> {
        if let Self::Number(number) = self { number.smelt_integer_key() } else { None }
    }
// @smelt:if json_typed
    fn smelt_json_write(&self, key: SmeltJsonKey<'_>, out: &mut String) -> Result<bool, &'static str> {
        smelt_json_write_erased(key, self.clone(), out)
    }
// @smelt:end
}

impl IntoSmeltUnknown for bool {
// @smelt:if object_integrity
    fn smelt_integrity_id(&self) -> Option<usize> { None }
// @smelt:end
    fn into_smelt_unknown(self) -> SmeltUnknown {
        SmeltUnknown::Bool(self)
    }
// @smelt:if json_typed
    fn smelt_json_write(&self, _key: SmeltJsonKey<'_>, out: &mut String) -> Result<bool, &'static str> {
        out.push_str(if *self { "true" } else { "false" });
        Ok(true)
    }
// @smelt:end
}

//~ A number hole (`smelt_number_hole`, the `undefined` a missing element of a
//~ `number[]` holds) erases as the `undefined` it stands for; every other
//~ number, a computed `NaN` included, is a Number.
impl IntoSmeltUnknown for f64 {
// @smelt:if object_integrity
    fn smelt_integrity_id(&self) -> Option<usize> { None }
// @smelt:end
    fn into_smelt_unknown(self) -> SmeltUnknown {
        if smelt_is_number_hole(self) { SmeltUnknown::Undefined } else { SmeltUnknown::Number(self) }
    }
// @smelt:if nullish_test
    fn smelt_is_nullish(&self) -> bool { smelt_is_number_hole(*self) }
// @smelt:end
    //~ A hole is `undefined`, equal only to another hole; any other number
    //~ compares as SameValueZero (`NaN` equals `NaN`, `+0` equals `-0`).
    fn smelt_same_member(&self, other: &Self) -> bool {
        match (smelt_is_number_hole(*self), smelt_is_number_hole(*other)) { (false, false) => self.same_js_key(other), (left, right) => left == right }
    }
    fn smelt_member_hash_key(&self) -> Option<u64> { smelt_js_member_hash_key(&self.into_smelt_unknown()) }
    #[expect(clippy::cast_possible_truncation, clippy::float_cmp, reason = "the exact round trip rejects every lossy cast and accepts both zeros")]
    fn smelt_integer_key(&self) -> Option<i32> {
        //~ Round-tripping rejects fractions, infinities, NaNs (including a
        //~ hole) and out-of-range values. The two zeros share one key.
        let key = *self as i32;
        (Self::from(key) == *self).then_some(key)
    }
// @smelt:if json_typed
    //~ A hole is the `undefined` it erases to: no JSON text.
    fn smelt_json_write(&self, _key: SmeltJsonKey<'_>, out: &mut String) -> Result<bool, &'static str> {
        if smelt_is_number_hole(*self) { return Ok(false); }
        smelt_json_number(*self, out);
        Ok(true)
    }
// @smelt:end
}

impl IntoSmeltUnknown for i64 {
// @smelt:if object_integrity
    fn smelt_integrity_id(&self) -> Option<usize> { None }
// @smelt:end
    fn into_smelt_unknown(self) -> SmeltUnknown {
        SmeltUnknown::Number(self as f64)
    }
// @smelt:if json_typed
    fn smelt_json_write(&self, _key: SmeltJsonKey<'_>, out: &mut String) -> Result<bool, &'static str> {
        //~ The JavaScript number this integer stands for is its erasure's.
        if let SmeltUnknown::Number(value) = (*self).into_smelt_unknown() { smelt_json_number(value, out); }
        Ok(true)
    }
// @smelt:end
}
// @smelt:if int32_values

impl IntoSmeltUnknown for i32 {
// @smelt:if object_integrity
    fn smelt_integrity_id(&self) -> Option<usize> { None }
// @smelt:end
    fn into_smelt_unknown(self) -> SmeltUnknown {
        SmeltUnknown::Number(f64::from(self))
    }
// @smelt:if json_typed
    fn smelt_json_write(&self, _key: SmeltJsonKey<'_>, out: &mut String) -> Result<bool, &'static str> {
        smelt_json_number(f64::from(*self), out);
        Ok(true)
    }
// @smelt:end
}
// @smelt:end

impl IntoSmeltUnknown for String {
// @smelt:if object_integrity
    fn smelt_integrity_id(&self) -> Option<usize> { None }
// @smelt:end
    fn into_smelt_unknown(self) -> SmeltUnknown {
        SmeltUnknown::String(self.into())
    }
// @smelt:if py_tuple_keys
    fn smelt_same_member(&self, other: &Self) -> bool { self == other }
    fn smelt_member_hash_key(&self) -> Option<u64> { Some(smelt_js_hash_one(self)) }
// @smelt:end
// @smelt:if json_typed
    fn smelt_json_write(&self, _key: SmeltJsonKey<'_>, out: &mut String) -> Result<bool, &'static str> {
        smelt_json_quote_str(self, out);
        Ok(true)
    }
// @smelt:end
}

impl IntoSmeltUnknown for JsString {
// @smelt:if object_integrity
    fn smelt_integrity_id(&self) -> Option<usize> { None }
// @smelt:end
    fn into_smelt_unknown(self) -> SmeltUnknown {
        SmeltUnknown::String(self)
    }
// @smelt:if json_typed
    //~ Quoted straight from its UTF-16 code units: no UTF-8 copy first.
    fn smelt_json_write(&self, _key: SmeltJsonKey<'_>, out: &mut String) -> Result<bool, &'static str> {
        smelt_json_quote(self, out);
        Ok(true)
    }
// @smelt:end
}

//~ Rust `()` is a value typed exactly `undefined` (or `void`); a bare `null`
//~ is `JsNull`. So `()` erases to `undefined`, and like any `undefined` it has
//~ no JSON text: an object omits it, an array writes `null`.
impl IntoSmeltUnknown for () {
// @smelt:if object_integrity
    fn smelt_integrity_id(&self) -> Option<usize> { None }
// @smelt:end
    fn into_smelt_unknown(self) -> SmeltUnknown {
        SmeltUnknown::Undefined
    }
// @smelt:if nullish_test
    fn smelt_is_nullish(&self) -> bool { true }
// @smelt:end
// @smelt:if nested_absence
    fn smelt_is_undefined(&self) -> bool { true }
// @smelt:end
// @smelt:if json_typed
    fn smelt_json_write(&self, _key: SmeltJsonKey<'_>, _out: &mut String) -> Result<bool, &'static str> {
        Ok(false)
    }
// @smelt:end
}

// @smelt:if py_tuple_keys
//~ Python's empty tuple; Rust's `()` is its `None`.
impl IntoSmeltUnknown for [(); 0] {
    fn into_smelt_unknown(self) -> SmeltUnknown { SmeltUnknown::Array(Vec::new().into()) }
}

// @smelt:end
//~ Erasing a typed list yields an identity-bearing `SmeltUnknown::Array`,
//~ carrying the list's reference id and erasing each element in turn.
//~ A list reachable from itself (`p.friends = [p]`) erases to one cyclic array,
//~ as JavaScript holds it: the list being erased is registered by id first, so a
//~ nested visit answers with that array instead of expanding again.
impl<T: IntoSmeltUnknown + Clone> IntoSmeltUnknown for SmeltList<T> {
// @smelt:if object_integrity
    fn smelt_integrity_id(&self) -> Option<usize> { Some(self.id()) }
// @smelt:end
    // @smelt:if live_arrays
    // @smelt:if nested_containers
    fn smelt_element_erasure(slot: &mut dyn ::std::any::Any) where Self: Sized + 'static { if let Some(slot) = slot.downcast_mut::<Option<SmeltErasure<T>>>() { *slot = Some(SmeltErasure::of()); } }
    // @smelt:else
//=     fn smelt_element_erasure(slot: &mut dyn ::std::any::Any) where Self: Sized + 'static { if let Some(slot) = slot.downcast_mut::<Option<fn(T) -> SmeltUnknown>>() { *slot = Some(T::into_smelt_unknown); } }
    // @smelt:end
    // @smelt:end
    fn into_smelt_unknown(self) -> SmeltUnknown {
    thread_local! { static SMELT_LISTS_BEING_ERASED: ::std::cell::RefCell<::std::collections::HashMap<usize, SmeltArray>> = ::std::cell::RefCell::new(::std::collections::HashMap::new()); }
    let id = self.id();
    if let Some(array) = SMELT_LISTS_BEING_ERASED.with(|lists| lists.borrow().get(&id).cloned()) { return SmeltUnknown::Array(array); }
    let array = SmeltArray::with_id(id, Vec::new());
    SMELT_LISTS_BEING_ERASED.with(|lists| lists.borrow_mut().insert(id, array.clone()));
    for item in self.into_vec() { let value = item.into_smelt_unknown(); array.push(value); }
    SMELT_LISTS_BEING_ERASED.with(|lists| lists.borrow_mut().remove(&id));
    SmeltUnknown::Array(array)
}
// @smelt:if json_typed
    //~ `SerializeJSONArray`: the length is read once, and each element is
    //~ read when it is written (cloned out, so no borrow of the buffer is held
    //~ while an element's own `toJSON` runs); one with no JSON text is `null`.
    fn smelt_json_write(&self, _key: SmeltJsonKey<'_>, out: &mut String) -> Result<bool, &'static str> {
        out.push('[');
        for index in 0..self.len() {
            if index > 0 { out.push(','); }
            let written = match self.get_index(index) { Some(item) => item.smelt_json_write(SmeltJsonKey::Index(index), out)?, None => false };
            if !written { out.push_str("null"); }
        }
        out.push(']');
        Ok(true)
    }
// @smelt:end
}

//~ A list a callback holds by shared reference (`callback_param_is_shared_reference`)
//~ erases as the list it borrows: the same identity-bearing array, each element
//~ cloned, which building the owned `SmeltArray` does anyway. The twin of the
//~ `&SmeltUnknown` impl above.
impl<T: IntoSmeltUnknown + Clone> IntoSmeltUnknown for &SmeltList<T> { fn into_smelt_unknown(self) -> SmeltUnknown { SmeltList::clone(self).into_smelt_unknown() } }

//~ The explicit boundary adapter for a typed container whose elements the
//~ emitter erases itself, because an element's erasure is not its storage
//~ type's own `IntoSmeltUnknown` (a `null`-absent optional, a class record, a
//~ type parameter, an erased callable). The container keeps its JavaScript
//~ identity: the erased array or object carries the list's or record's id,
//~ exactly as `IntoSmeltUnknown` does; only the per-element step is supplied.
//~ An owned list moves its storage out when it holds the only handle; a
//~ borrowed one clones it, which the owned erased array needs anyway.
pub trait SmeltIntoUnknownWith<T> {
    fn into_smelt_unknown_with(self, erase: impl FnMut(T) -> SmeltUnknown) -> SmeltUnknown;
}

impl<T: Clone> SmeltIntoUnknownWith<T> for SmeltList<T> {
    fn into_smelt_unknown_with(self, erase: impl FnMut(T) -> SmeltUnknown) -> SmeltUnknown { let id = self.id(); let values: Vec<T> = self.into(); SmeltUnknown::Array(SmeltArray::with_id(id, values.into_iter().map(erase).collect::<Vec<_>>())) }
}

impl<T: Clone> SmeltIntoUnknownWith<T> for &SmeltList<T> {
    fn into_smelt_unknown_with(self, erase: impl FnMut(T) -> SmeltUnknown) -> SmeltUnknown { let id = self.id(); let values: Vec<T> = self.into(); SmeltUnknown::Array(SmeltArray::with_id(id, values.into_iter().map(erase).collect::<Vec<_>>())) }
}

impl<K: Eq + ::std::hash::Hash + Clone + SmeltPropertyKey + Into<JsString>, V: Clone> SmeltIntoUnknownWith<V> for SmeltRecord<K, V> {
    fn into_smelt_unknown_with(self, mut erase: impl FnMut(V) -> SmeltUnknown) -> SmeltUnknown { /*@if record_views*/if let Some(object) = self.store.seen.get().and_then(|seen| seen.seen_shown()) { return SmeltUnknown::Object(object); } /*@end*//*@if viewed_objects*/if let Some(object) = self.smelt_viewed() { return object; } /*@end*/SmeltUnknown::Object(SmeltObject::with_id(self.id, self.iter().map(|(key, value)| (key, erase(value))).collect::<Vec<_>>())) }
}

pub trait SmeltFromUnknown {
    //~ Whether converting a value of this type may convert a generated record,
    //~ so a container tracks its element index for the error path.
    const HOLDS_RECORD: bool = false;
    // @smelt:if list_links
    //~ What a value of this type is in JavaScript, as the `TypeError` of a list
    //~ linked to an erased view names its element (`smelt_list_sync`). A fact
    //~ of the type: a record has no empty value to ask.
    const LIST_ITEM_KIND: &'static str = "object";
    // @smelt:end
    // @smelt:if strays
    //~ A fact of the type, as converting `null` to any other type throws.
    /// Whether `null` is a value of this type.
    const TAKES_NULL: bool = false;
    //~ A generated record's own conversion throws, so it cannot be asked by one.
    /// Whether converting `undefined` to this type throws.
    const REFUSES_UNDEFINED: bool = false;
    // @smelt:end
    fn smelt_from_unknown(value: SmeltUnknown) -> Self;
    // @smelt:if int32_values
    //~ An `int32` has no value for a fraction, so its conversion throws, and
    //~ the error of a record's property names the property.
    /// The property `key`, read as this type.
    fn smelt_from_property(value: SmeltUnknown, _key: &str) -> Self where Self: Sized { Self::smelt_from_unknown(value) }
    /// Whether the conversion takes `value` rather than throwing for a number
    /// that is no `int32`.
    fn smelt_admits(_value: &SmeltUnknown) -> bool { true }
    // @smelt:end
    //~ This value at an erased slot of a generic body (a lifted `T` handed to
    //~ `unknown`), for a type that also converts back. A value whose erasure
    //~ is a copy that cannot be told apart from it keeps `into_smelt_unknown`.
    //~ A mutable object overrides it with a live view, so the erased handle and
    //~ the typed value stay ONE object (see `SmeltRecord`'s impl below). The
    //~ `where` keeps a type with no way back (a generator, a hash) out: it
    //~ never reaches here and erases by its `IntoSmeltUnknown`, as before.
    fn smelt_into_shared_unknown(self) -> SmeltUnknown where Self: IntoSmeltUnknown + Sized {
        self.into_smelt_unknown()
    }
    // @smelt:if nested_containers
    //~ The same for a value inside a container, whose impl cannot name the
    //~ erasure of what is inside: `erasure` brings it. A container overrides it
    //~ with its live view, and a type that holds values with theirs, so that a
    //~ container is the same object through `any` at every depth.
    fn smelt_share(self, erasure: SmeltErasure<Self>) -> SmeltUnknown where Self: Sized + 'static {
        (erasure.value)(self)
    }
    // @smelt:end
}
// @smelt:if nested_containers

//~ How a value of `T` erases, and how what it holds does
//~ (`IntoSmeltUnknown::smelt_element_erasure`): a container of `T` hands it on
//~ to its live view, which converts `T` both ways and cannot ask for both traits.
pub struct SmeltErasure<T> { value: fn(T) -> SmeltUnknown, parts: fn(&mut dyn ::std::any::Any) }
impl<T> Clone for SmeltErasure<T> { fn clone(&self) -> Self { *self } }
impl<T> Copy for SmeltErasure<T> {}
impl<T: IntoSmeltUnknown + 'static> SmeltErasure<T> { fn of() -> Self { Self { value: T::into_smelt_unknown, parts: T::smelt_element_erasure } } }
impl<T> SmeltErasure<T> {
    //~ The erasures of what `T` holds, for a `T` that says them.
    fn held<Parts: 'static>(self) -> Option<Parts> { let mut parts = None; (self.parts)(&mut parts); parts }
}
// @smelt:end

impl SmeltFromUnknown for SmeltUnknown {
    // @smelt:if list_links
    const LIST_ITEM_KIND: &'static str = "value";
    // @smelt:end
    // @smelt:if strays
    const TAKES_NULL: bool = true;
    // @smelt:end
    fn smelt_from_unknown(value: SmeltUnknown) -> Self {
        value
    }
}

/// `value`, taken where the program declares `expected`, which `null` is not:
/// one that no check stopped on its way here throws.
//~ `JSON.parse(text)` or an `as any` may hold `null` at any type
//~ (`docs/null-and-undefined.md`). Python's `None` keeps the conversion it has.
fn smelt_not_null(value: impl IntoSmeltUnknown, expected: &str) -> SmeltUnknown {
    let value = value.into_smelt_unknown();
    // @smelt:if !python
    smelt_refuse_null(&value, expected);
    // @smelt:end
    value
}

/// [`smelt_not_null`] of a value that is only looked at.
fn smelt_seen_not_null<'a>(value: &'a SmeltUnknown, expected: &str) -> &'a SmeltUnknown {
    // @smelt:if !python
    smelt_refuse_null(value, expected);
    // @smelt:end
    value
}

// @smelt:if !python
/// Throws when `value`, taken where the program declares `expected`, is `null`.
fn smelt_refuse_null(value: &SmeltUnknown, expected: &str) {
    if matches!(value, SmeltUnknown::Null) { smelt_throw_builtin_error("TypeError", format!("expected {expected}, got null")) }
}
// @smelt:end

impl SmeltFromUnknown for bool {
    // @smelt:if list_links
    const LIST_ITEM_KIND: &'static str = "boolean";
    // @smelt:end
    fn smelt_from_unknown(value: SmeltUnknown) -> Self {
        match value { SmeltUnknown::Null | SmeltUnknown::Undefined => false, SmeltUnknown::Bool(value) => value, SmeltUnknown::Number(value) => value != 0.0 && !value.is_nan(), /*@if bigint*/SmeltUnknown::BigInt(value) => !::num_traits::Zero::is_zero(&value), /*@end*//*@if py_value*/SmeltUnknown::Python(value) => value.truthy(), /*@end*/SmeltUnknown::String(value) => !value.is_empty(), SmeltUnknown::Symbol(_) | SmeltUnknown::Array(_) | SmeltUnknown::Object(_) | SmeltUnknown::Function(_) | SmeltUnknown::Promise(_) => true }
    }
}

impl SmeltFromUnknown for f64 {
    // @smelt:if list_links
    const LIST_ITEM_KIND: &'static str = "number";
    // @smelt:end
    fn smelt_from_unknown(value: SmeltUnknown) -> Self {
        match smelt_not_null(value, "number") { SmeltUnknown::Number(value) => value, SmeltUnknown::Object(value) => match value.get("__smelt_date") { Some(SmeltUnknown::Number(value)) => value, _ => f64::NAN }, /*@if bigint*/SmeltUnknown::BigInt(value) => smelt_bigint_to_number(&value), /*@end*//*@if py_value*/SmeltUnknown::Python(value) => value.to_js_number(), /*@end*/SmeltUnknown::String(value) => smelt_js_string_to_number(&value), SmeltUnknown::Bool(value) => if value { 1.0 } else { 0.0 }, SmeltUnknown::Null | SmeltUnknown::Undefined | SmeltUnknown::Symbol(_) | SmeltUnknown::Array(_) | SmeltUnknown::Function(_) | SmeltUnknown::Promise(_) => f64::NAN }
    }
}

// @smelt:if int32_values
impl SmeltFromUnknown for i32 {
    // @smelt:if list_links
    const LIST_ITEM_KIND: &'static str = "number";
    // @smelt:end
    fn smelt_from_unknown(value: SmeltUnknown) -> Self { smelt_int32_of(&value).unwrap_or_else(|| smelt_throw_not_an_int32(&value)) }
    fn smelt_from_property(value: SmeltUnknown, key: &str) -> Self { smelt_int32_of(&value).unwrap_or_else(|| smelt_stray_refuse(key, Some(&value))) }
    fn smelt_admits(value: &SmeltUnknown) -> bool { smelt_int32_of(value).is_some() }
}
/// The `int32` that `value` is: a whole number in range, and not `-0`.
fn smelt_int32_of(value: &SmeltUnknown) -> Option<i32> {
    let SmeltUnknown::Number(number) = value else { return None };
    let whole = *number as i32;
    (f64::from(whole).to_bits() == number.to_bits()).then_some(whole)
}
/// Throw for `value`, read where the program says `int32`.
fn smelt_throw_not_an_int32(value: &SmeltUnknown) -> ! { smelt_throw_builtin_error("TypeError", format!("expected int32, got {}", smelt_held_text(Some(value)))) }

// @smelt:end
impl SmeltFromUnknown for i64 {
    // @smelt:if list_links
    const LIST_ITEM_KIND: &'static str = "number";
    // @smelt:end
    fn smelt_from_unknown(value: SmeltUnknown) -> Self {
        match smelt_not_null(value, "number") { SmeltUnknown::Number(value) => value as i64, SmeltUnknown::Object(value) => match value.get("__smelt_date") { Some(SmeltUnknown::Number(value)) => value as i64, _ => 0_i64 }, /*@if bigint*/SmeltUnknown::BigInt(value) => smelt_bigint_to_number(&value) as i64, /*@end*//*@if py_value*/SmeltUnknown::Python(value) => value.to_js_number() as Self, /*@end*/SmeltUnknown::String(value) => smelt_js_string_to_number(&value) as i64, SmeltUnknown::Bool(value) => if value { 1_i64 } else { 0_i64 }, SmeltUnknown::Null | SmeltUnknown::Undefined | SmeltUnknown::Symbol(_) | SmeltUnknown::Array(_) | SmeltUnknown::Function(_) | SmeltUnknown::Promise(_) => 0_i64 }
    }
}

impl SmeltFromUnknown for String {
    // @smelt:if list_links
    const LIST_ITEM_KIND: &'static str = "string";
    // @smelt:end
    fn smelt_from_unknown(value: SmeltUnknown) -> Self {
        match value { SmeltUnknown::String(value) => value.to_string_lossy(), SmeltUnknown::Symbol(value) => smelt_symbol_to_string(&value), /*@if bigint*/SmeltUnknown::BigInt(value) => value.to_string(), /*@end*//*@if py_value*/SmeltUnknown::Python(value) => value.to_string(), /*@end*/SmeltUnknown::Number(value) => smelt_number_to_string(value), SmeltUnknown::Bool(value) => value.to_string(), SmeltUnknown::Null => String::new(), SmeltUnknown::Undefined => "undefined".to_owned(), SmeltUnknown::Array(_) | SmeltUnknown::Object(_) => "[object Object]".to_owned(), SmeltUnknown::Function(_) => "function () { [native code] }".to_owned(), SmeltUnknown::Promise(_) => "[object Promise]".to_owned() }
    }
}

impl SmeltFromUnknown for JsString {
    // @smelt:if list_links
    const LIST_ITEM_KIND: &'static str = "string";
    // @smelt:end
    fn smelt_from_unknown(value: SmeltUnknown) -> Self {
        match smelt_not_null(value, "string") { SmeltUnknown::String(value) => value, other => Self::from(<String as SmeltFromUnknown>::smelt_from_unknown(other)) }
    }
}

//~ The mirror of `IntoSmeltUnknown for ()`: a value un-erased at the bare
//~ `undefined` type was `undefined`, so any erased value un-erases to it.
//~ Needed when a generic is instantiated at that type
//~ (`constant(undefined)` binds `T = ()`).
impl SmeltFromUnknown for () {
    // @smelt:if list_links
    const LIST_ITEM_KIND: &'static str = "undefined";
    // @smelt:end
    fn smelt_from_unknown(_value: SmeltUnknown) -> Self {
        
    }
}

// @smelt:if py_tuple_keys
impl SmeltFromUnknown for [(); 0] {
    // @smelt:if list_links
    const LIST_ITEM_KIND: &'static str = "array";
    // @smelt:end
    fn smelt_from_unknown(_value: SmeltUnknown) -> Self { [] }
}

// @smelt:end
//~ Un-erasing a `SmeltUnknown` back into statically typed collections is the
//~ mirror of the `IntoSmeltUnknown` impls above: a returned generic value
//~ (e.g. `identity<T>(x): T` inferred at `SmeltRecord<String, String>`) is
//~ erased to `SmeltUnknown` inside the generic body and must be converted
//~ back element-wise at the typed binding site. Each impl reuses the source
//~ container's reference id so round-tripping preserves JS identity, and
//~ converts each element/entry through the element type's own
//~ `SmeltFromUnknown`. A non-matching `SmeltUnknown` variant yields an empty
//~ container (the JS-coercion fallback, matching the scalar impls above).
//~ A list takes the elements of whatever iterates (`smelt_unknown_elements`),
//~ as the conversion written out at a known element type does.
//~
//~ A list a generic body erases stays the caller's list, through its live view
//~ (`SmeltLiveListWith`), as a typed list handed to `unknown` at a concrete site
//~ already does. A `Map` and a `Set` below do the same. Without the live views
//~ each is a copy.
impl<T: SmeltFromUnknown /*@if argument_aliases*/+ SmeltSharedErasure /*@end*/+ Clone + 'static> SmeltFromUnknown for SmeltList<T> {
    // @smelt:if live_arrays
    //~ While arguments are adopted, what the elements hold is live too.
    // @smelt:if nested_containers
    fn smelt_into_shared_unknown(self) -> SmeltUnknown where Self: IntoSmeltUnknown + Sized { self.smelt_share(SmeltErasure::of()) }
    fn smelt_share(self, erasure: SmeltErasure<Self>) -> SmeltUnknown {
        match erasure.held::<SmeltErasure<T>>() { Some(held) => self.into_live_smelt_unknown_with(move |value: T| value.smelt_share(held)), None => (erasure.value)(self) }
    }
    // @smelt:else
//=     fn smelt_into_shared_unknown(self) -> SmeltUnknown where Self: IntoSmeltUnknown + Sized {
//=         let mut erasure: Option<fn(T) -> SmeltUnknown> = None;
//=         Self::smelt_element_erasure(&mut erasure);/*@if argument_aliases*/ let erasure = erasure.map(|_| T::smelt_shared_erasure as fn(T) -> SmeltUnknown);/*@end*/
//=         match erasure { Some(erase) => self.into_live_smelt_unknown_with(erase), None => self.into_smelt_unknown() }
//=     }
    // @smelt:end
    // @smelt:end
    /*@if list_links*/const LIST_ITEM_KIND: &'static str = "array"; /*@end*/const HOLDS_RECORD: bool = T::HOLDS_RECORD; fn smelt_from_unknown(value: SmeltUnknown) -> Self { /*@if py_value*/let value = match smelt_py_carried::<Self>(value) { Ok(carried) => return carried, Err(other) => other }; /*@end*/match smelt_not_null(value, "array") { SmeltUnknown::Array(array) => { /*@if live_arrays*/if let Some(list) = array.live_typed::<T>() { return list; } /*@end*//*@if list_links*/if let Some(list) = smelt_shared_list::<T>(&array) { return list; } /*@end*/let id = array.id(); /*@if argument_aliases*/let source = array.clone(); /*@end*/let list = if T::HOLDS_RECORD { let _smelt_conv_list = smelt_conv_enter_list(); Self::with_id(id, array.into_vec().into_iter().map(|item| { smelt_conv_next_item(); T::smelt_from_unknown(item) }).collect()) } else { SmeltList::with_id(id, array.into_vec().into_iter().map(T::smelt_from_unknown).collect()) }; smelt_array_props_adopt(id, &list.storage()); /*@if argument_aliases*/let list = source.smelt_adopt_list(list); /*@end*/list }, other => SmeltList::new(smelt_unknown_elements(other).into_iter().map(T::smelt_from_unknown).collect()) } } }

//~ A string-keyed record that a generic body erases is a live view of itself
//~ (`SmeltLiveDict`, `into_live_smelt_unknown_with`), as a typed dictionary
//~ handed to `unknown` at a concrete site already is: a write made through
//~ either handle is read through the other, and the two are `===`. Without
//~ the live views (`live_views`), or under another key type, it is a copy.
//~ Read back from its erased form it is that same dictionary, so `list[0].b = 1`
//~ through `any`, which stores the element again, keeps the one `list[0]` holds.
impl<K: SmeltFromUnknown + Eq + ::std::hash::Hash + Clone + SmeltPropertyKey + 'static, V: SmeltFromUnknown /*@if argument_aliases*/+ SmeltSharedErasure /*@end*/+ Clone + 'static> SmeltFromUnknown for SmeltRecord<K, V> {
    // @smelt:if nested_containers
    fn smelt_into_shared_unknown(self) -> SmeltUnknown where Self: IntoSmeltUnknown + Sized { self.smelt_share(SmeltErasure::of()) }
    fn smelt_share(self, erasure: SmeltErasure<Self>) -> SmeltUnknown {
        /*@if live_views & argument_aliases*/if let Some(dictionary) = (&self as &dyn ::std::any::Any).downcast_ref::<SmeltRecord<JsString, V>>() { return dictionary.clone().into_live_smelt_unknown_with(|value: &V| value.clone().smelt_shared_erasure()); }/*@end*//*@if live_views & !argument_aliases*/if let (Some(held), Some(dictionary)) = (erasure.held::<SmeltErasure<V>>(), (&self as &dyn ::std::any::Any).downcast_ref::<SmeltRecord<JsString, V>>()) { return dictionary.clone().into_live_smelt_unknown_with(move |value: &V| value.clone().smelt_share(held)); }/*@end*/
        (erasure.value)(self)
    }
    // @smelt:else
//=     fn smelt_into_shared_unknown(self) -> SmeltUnknown where Self: IntoSmeltUnknown + Sized {
//=         /*@if live_views & argument_aliases*/if let Some(dictionary) = (&self as &dyn ::std::any::Any).downcast_ref::<SmeltRecord<JsString, V>>() { return dictionary.clone().into_live_smelt_unknown_with(|value: &V| value.clone().smelt_shared_erasure()); }/*@end*//*@if live_views & !argument_aliases*/let mut erasure: Option<fn(V) -> SmeltUnknown> = None; Self::smelt_element_erasure(&mut erasure); if let (Some(erase), Some(dictionary)) = (erasure, (&self as &dyn ::std::any::Any).downcast_ref::<SmeltRecord<JsString, V>>()) { return dictionary.clone().into_live_smelt_unknown_with(move |value: &V| erase(value.clone())); }/*@end*/
//=         self.into_smelt_unknown()
//=     }
    // @smelt:end
    fn smelt_from_unknown(value: SmeltUnknown) -> Self { /*@if py_value*/let value = match smelt_py_carried::<Self>(value) { Ok(carried) => return carried, Err(other) => other }; /*@end*/match smelt_not_null(value, "object") { /*@if argument_aliases*/SmeltUnknown::Object(object) if SMELT_ADOPTS.with(::std::cell::Cell::get).is_some() || object.store.is_live() => { if let Some(view) = object.smelt_typed_view(V::smelt_from_unknown, |value: &V| value.clone().smelt_shared_erasure()) && let Some(view) = (&view as &dyn ::std::any::Any).downcast_ref::<Self>() { return view.clone(); } let dictionary = SmeltRecord::with_id_from_entries(object.id, object.iter().map(|(key, value)| (K::smelt_from_unknown(SmeltUnknown::String(key.into())), V::smelt_from_unknown(value)))); if let Some(typed) = (&dictionary as &dyn ::std::any::Any).downcast_ref::<SmeltRecord<JsString, V>>() { let adopted = object.smelt_adopt_dictionary(typed.clone()); if let Some(adopted) = (&adopted as &dyn ::std::any::Any).downcast_ref::<Self>() { return adopted.clone(); } } dictionary } /*@end*/SmeltUnknown::Object(object) => { /*@if live_views*/if let Some(dictionary) = object.store.live.borrow().as_ref().and_then(|link| smelt_live_origin::<Self>(&*link.object)) { return dictionary; } /*@end*/if let Some(dictionary) = (&object.smelt_shared_record() as &dyn ::std::any::Any).downcast_ref::<Self>() { return dictionary.clone(); } SmeltRecord::with_id_from_entries(object.id, object.iter().map(|(key, value)| (K::smelt_from_unknown(SmeltUnknown::String(key.into())), V::smelt_from_unknown(value)))) }, _ => SmeltRecord::with_id_from_entries(smelt_next_object_id(), ::std::iter::empty()) } } }

//~ Un-erase a `Map`. A `__smelt_map` marker object restores the original
//~ entries (from the `[[k, v], ...]` pair array) and the source `id`, so the
//~ erasure round-trip preserves JS identity. A plain object (no marker) still
//~ decodes as string-keyed entries — the "Map and Record share Dict
//~ internally" tolerance — and any other value yields an empty map. A live
//~ view of a map of exactly this type (`smelt_live_container`) is that map:
//~ the same handle comes back, so writes through it reach every alias.
impl<K: SmeltFromUnknown /*@if argument_aliases*/+ SmeltSharedErasure /*@end*/+ SmeltJsKeyEq + Clone + 'static, V: SmeltFromUnknown /*@if argument_aliases*/+ SmeltSharedErasure /*@end*/+ Clone + 'static> SmeltFromUnknown for SmeltJsMap<K, V> {
    // @smelt:if live_containers
    // @smelt:if nested_containers
    fn smelt_into_shared_unknown(self) -> SmeltUnknown where Self: IntoSmeltUnknown + Sized { self.smelt_share(SmeltErasure::of()) }
    fn smelt_share(self, erasure: SmeltErasure<Self>) -> SmeltUnknown {
        match erasure.held::<(SmeltErasure<K>, SmeltErasure<V>)>() { Some((keys, values)) => self.into_live_smelt_unknown_with(move |key: K| key.smelt_share(keys), move |value: V| value.smelt_share(values)), None => (erasure.value)(self) }
    }
    // @smelt:else
//=     fn smelt_into_shared_unknown(self) -> SmeltUnknown where Self: IntoSmeltUnknown + Sized {
//=         let mut erasure: Option<(fn(K) -> SmeltUnknown, fn(V) -> SmeltUnknown)> = None;
//=         Self::smelt_element_erasure(&mut erasure);/*@if argument_aliases*/ let erasure = erasure.map(|_| (K::smelt_shared_erasure as fn(K) -> SmeltUnknown, V::smelt_shared_erasure as fn(V) -> SmeltUnknown));/*@end*/
//=         match erasure { Some((key, value)) => self.into_live_smelt_unknown_with(key, value), None => self.into_smelt_unknown() }
//=     }
    // @smelt:end
    // @smelt:end
    fn smelt_from_unknown(value: SmeltUnknown) -> Self { /*@if py_value*/let value = match smelt_py_carried::<Self>(value) { Ok(carried) => return carried, Err(other) => other }; /*@end*/match smelt_not_null(value, "Map") { SmeltUnknown::Object(object) => { /*@if live_containers*/if let Some(map) = smelt_live_container_take::<Self>(&object) { return map; } smelt_live_container_refresh(&object); /*@end*/let weak = object.contains_key("__smelt_weakmap"); if let Some(SmeltUnknown::Array(pairs)) = object.get(if weak { "__smelt_weakmap" } else { "__smelt_map" }) { let mut map = SmeltJsMap { id: object.id, weak, store: ::std::rc::Rc::new(::std::cell::RefCell::new(SmeltJsMapStore::new())/*@if py_wide*/.into()/*@end*/) }; for pair in pairs.into_vec() { if let SmeltUnknown::Array(entry) = pair { let mut entry = entry.into_vec().into_iter(); if let (Some(key), Some(value)) = (entry.next(), entry.next()) { map.insert(K::smelt_from_unknown(key), V::smelt_from_unknown(value)); } } } /*@if argument_aliases*/object.smelt_adopt_container(|| map.clone().into_live_smelt_unknown_with(K::smelt_shared_erasure, V::smelt_shared_erasure)); /*@end*/map } else { object.iter().map(|(key, value)| (K::smelt_from_unknown(SmeltUnknown::String(key.into())), V::smelt_from_unknown(value))).collect() } }, _ => SmeltJsMap::default() } } }

//~ Un-erase a `Set`. A `__smelt_set` marker object restores the original
//~ members (from the members array) and the source `id`, so the erasure
//~ round-trip preserves JS identity — mirrors the `SmeltJsMap` decode. The
//~ bare-`Array` arm is the tolerant back-compat boundary: an erased value
//~ that is a plain array (e.g. produced outside this stage's marker path,
//~ or a genuine dynamic-interop array coerced to a `Set`) still decodes as
//~ set members via SameValueZero insert. Any other value yields an empty set.
impl<T: SmeltFromUnknown/*@if nested_containers*/ + 'static/*@end*/> SmeltFromUnknown for Option<T> { /*@if nested_containers*/fn smelt_into_shared_unknown(self) -> SmeltUnknown where Self: IntoSmeltUnknown + Sized { self.smelt_share(SmeltErasure::of()) } fn smelt_share(self, erasure: SmeltErasure<Self>) -> SmeltUnknown { match (self, erasure.held::<SmeltErasure<T>>()) { (Some(value), Some(held)) => value.smelt_share(held), (value, _) => (erasure.value)(value) } } /*@end*//*@if list_links*/const LIST_ITEM_KIND: &'static str = T::LIST_ITEM_KIND; /*@end*//*@if strays*/const TAKES_NULL: bool = true; /*@end*/const HOLDS_RECORD: bool = T::HOLDS_RECORD; /*@if int32_values*/fn smelt_from_property(value: SmeltUnknown, key: &str) -> Self { match value { SmeltUnknown::Null | SmeltUnknown::Undefined => None, other => Some(T::smelt_from_property(other, key)) } } fn smelt_admits(value: &SmeltUnknown) -> bool { matches!(value, SmeltUnknown::Null | SmeltUnknown::Undefined) || T::smelt_admits(value) } /*@end*/fn smelt_from_unknown(value: SmeltUnknown) -> Self { match value { SmeltUnknown::Null | SmeltUnknown::Undefined => None, other => Some(T::smelt_from_unknown(other)) } } }
impl<T: SmeltFromUnknown /*@if argument_aliases*/+ SmeltSharedErasure /*@end*/+ SmeltJsMember + 'static> SmeltFromUnknown for SmeltJsSet<T> {
    // @smelt:if live_containers
    // @smelt:if nested_containers
    fn smelt_into_shared_unknown(self) -> SmeltUnknown where Self: IntoSmeltUnknown + Sized { self.smelt_share(SmeltErasure::of()) }
    fn smelt_share(self, erasure: SmeltErasure<Self>) -> SmeltUnknown {
        match erasure.held::<SmeltErasure<T>>() { Some(held) => self.into_live_smelt_unknown_with(move |value: T| value.smelt_share(held)), None => (erasure.value)(self) }
    }
    // @smelt:else
//=     fn smelt_into_shared_unknown(self) -> SmeltUnknown where Self: IntoSmeltUnknown + Sized {
//=         let mut erasure: Option<fn(T) -> SmeltUnknown> = None;
//=         Self::smelt_element_erasure(&mut erasure);/*@if argument_aliases*/ let erasure = erasure.map(|_| T::smelt_shared_erasure as fn(T) -> SmeltUnknown);/*@end*/
//=         match erasure { Some(erase) => self.into_live_smelt_unknown_with(erase), None => self.into_smelt_unknown() }
//=     }
    // @smelt:end
    // @smelt:end
    fn smelt_from_unknown(value: SmeltUnknown) -> Self { /*@if py_value*/let value = match smelt_py_carried::<Self>(value) { Ok(carried) => return carried, Err(other) => other }; /*@end*/match smelt_not_null(value, "Set") { SmeltUnknown::Object(object) => { /*@if live_containers*/if let Some(set) = smelt_live_container_take::<Self>(&object) { return set; } smelt_live_container_refresh(&object); /*@end*/let weak = object.contains_key("__smelt_weakset"); if let Some(SmeltUnknown::Array(members)) = object.get(if weak { "__smelt_weakset" } else { "__smelt_set" }) { let mut set = SmeltJsSet::with_id(object.id); set.weak = weak; for member in members.into_vec() { set.insert(T::smelt_from_unknown(member)); } /*@if argument_aliases*/object.smelt_adopt_container(|| set.clone().into_live_smelt_unknown_with(T::smelt_shared_erasure)); /*@end*/set } else { SmeltJsSet::default() } }, SmeltUnknown::Array(members) => { let mut set = SmeltJsSet::new(); for member in members.into_vec() { set.insert(T::smelt_from_unknown(member)); } set }, _ => SmeltJsSet::default() } } }

//~ Un-erase a TUPLE: the exact inverse of `IntoSmeltUnknown for (A, B)`
//~ below, which encodes a pair as a two-element `SmeltUnknown::Array`.
//~
//~ Without this, a generic whose argument is a tuple had no way back from
//~ the runtime carrier: a `T` recovered as `<T as
//~ SmeltFromUnknown>::smelt_from_unknown(..)` (the recovery arm the
//~ render scope selects when the position CAN spell the parameter — see
//~ `hono-h42-erasure-substitution.md` (in git history)) failed to compile the
//~ moment `T` was instantiated at a tuple, which is what Hono's
//~ `Router<[unknown, RouterRoute]>` is. The recovery rule was general;
//~ the trait's coverage of the type it recovers INTO was not, and a
//~ missing impl is not a reason to erase the value instead.
//~
//~ Arity mirrors `IntoSmeltUnknown` exactly: adding an arity to one side
//~ without the other would make the round trip asymmetric, which is the
//~ defect this closes.
//~
//~ A non-array value, or an array shorter than the tuple, fills the
//~ missing slots from `Undefined` and lets each element type apply its
//~ own JS coercion — the same tolerant fallback every container impl
//~ above takes, rather than a panic on a shape the source already
//~ declared.
impl<A: SmeltFromUnknown/*@if py_value*/ + Clone + 'static/*@end*//*@if nested_containers*/ + 'static/*@end*/, B: SmeltFromUnknown/*@if py_value*/ + Clone + 'static/*@end*//*@if nested_containers*/ + 'static/*@end*/> SmeltFromUnknown for (A, B) { /*@if nested_containers*/fn smelt_into_shared_unknown(self) -> SmeltUnknown where Self: IntoSmeltUnknown + Sized { self.smelt_share(SmeltErasure::of()) } fn smelt_share(self, erasure: SmeltErasure<Self>) -> SmeltUnknown { match erasure.held::<(SmeltErasure<A>, SmeltErasure<B>)>() { Some((first, second)) => SmeltUnknown::Array(vec![self.0.smelt_share(first), self.1.smelt_share(second)].into()), None => (erasure.value)(self) } } /*@end*//*@if list_links*/const LIST_ITEM_KIND: &'static str = "array"; /*@end*/fn smelt_from_unknown(value: SmeltUnknown) -> Self { /*@if py_value*/let value = match smelt_py_carried::<Self>(value) { Ok(carried) => return carried, Err(other) => other }; /*@end*/let mut items = match smelt_not_null(value, "array") { SmeltUnknown::Array(values) => values.into_vec().into_iter(), _ => Vec::new().into_iter() }; (A::smelt_from_unknown(items.next().unwrap_or(SmeltUnknown::Undefined)), B::smelt_from_unknown(items.next().unwrap_or(SmeltUnknown::Undefined))) } }
//~ The one-element tuple (`[string]`, an object-shaped alias's
//~ `buffer: [string]` field) is the same rule at arity one.
impl<A: SmeltFromUnknown/*@if py_value*/ + Clone + 'static/*@end*//*@if nested_containers*/ + 'static/*@end*/> SmeltFromUnknown for (A,) { /*@if nested_containers*/fn smelt_into_shared_unknown(self) -> SmeltUnknown where Self: IntoSmeltUnknown + Sized { self.smelt_share(SmeltErasure::of()) } fn smelt_share(self, erasure: SmeltErasure<Self>) -> SmeltUnknown { match erasure.held::<(SmeltErasure<A>,)>() { Some((a,)) => SmeltUnknown::Array(vec![self.0.smelt_share(a)].into()), None => (erasure.value)(self) } } /*@end*//*@if list_links*/const LIST_ITEM_KIND: &'static str = "array"; /*@end*/fn smelt_from_unknown(value: SmeltUnknown) -> Self { /*@if py_value*/let value = match smelt_py_carried::<Self>(value) { Ok(carried) => return carried, Err(other) => other }; /*@end*/let mut items = match smelt_not_null(value, "array") { SmeltUnknown::Array(values) => values.into_vec().into_iter(), _ => Vec::new().into_iter() }; (A::smelt_from_unknown(items.next().unwrap_or(SmeltUnknown::Undefined)),) } }

trait SmeltIntoF64 {
    fn smelt_into_f64(self) -> f64;
}

impl SmeltIntoF64 for f64 {
    fn smelt_into_f64(self) -> f64 {
        self
    }
}

impl SmeltIntoF64 for SmeltUnknown {
    fn smelt_into_f64(self) -> f64 {
        match self {
            SmeltUnknown::Number(value) => value,
            _ => 0.0,
        }
    }
}

impl<T: IntoSmeltUnknown/*@if optional_clones*/ + Clone/*@end*/> IntoSmeltUnknown for Option<T> {
    fn into_smelt_unknown(self) -> SmeltUnknown {
        self.map_or(SmeltUnknown::Undefined, IntoSmeltUnknown::into_smelt_unknown)
    }
// @smelt:if nested_containers
    fn smelt_element_erasure(slot: &mut dyn ::std::any::Any) where Self: Sized + 'static { if let Some(slot) = slot.downcast_mut::<Option<SmeltErasure<T>>>() { *slot = Some(SmeltErasure::of()); } }
// @smelt:end
// @smelt:if nullish_test
    fn smelt_is_nullish(&self) -> bool { self.as_ref().is_none_or(T::smelt_is_nullish) }
// @smelt:end
// @smelt:if null_test
    fn smelt_is_null(&self) -> bool { self.as_ref().is_some_and(T::smelt_is_null) }
// @smelt:end
// @smelt:if optional_members
    //~ `T | null | undefined` is `Option<Option<T>>`: the outer `None` is
    //~ `undefined`, the inner one `null`, and a `Set` holds both. Both erase to
    //~ `undefined` here, so the layers are compared and not the erasures. The
    //~ hash key stays the erasure's: the two share a bucket, never a slot.
    fn smelt_same_member(&self, other: &Self) -> bool {
        match (self, other) {
            (Some(left), Some(right)) => left.smelt_same_member(right),
            (None, None) => true,
// @smelt:if nested_absence
            (Some(value), None) | (None, Some(value)) => value.smelt_is_undefined(),
// @smelt:else
//=             _ => false,
// @smelt:end
        }
    }
// @smelt:end
// @smelt:if py_tuple_keys
    //~ The erasure's key for `None`, the value's own for a present one: a tuple
    //~ in an `Optional` is still a member by value.
    fn smelt_member_hash_key(&self) -> Option<u64> {
        self.as_ref().map_or_else(|| smelt_js_member_hash_key(&SmeltUnknown::Undefined), T::smelt_member_hash_key)
    }
// @smelt:if py_unhashable
    fn py_member_hash(&self) -> Result<Option<u64>, [&'static str; 2]> { self.as_ref().map_or_else(|| Ok(self.smelt_member_hash_key()), T::py_member_hash) }
// @smelt:end
// @smelt:end
// @smelt:if nested_absence
    fn smelt_is_undefined(&self) -> bool {
        self.as_ref().is_some_and(T::smelt_is_undefined)
    }
// @smelt:end
// @smelt:if json_typed
    //~ `None` is the `undefined` it erases to. A `T | null` position that
    //~ writes `null` instead says so where it knows its type (a record field,
    //~ the `JSON.stringify` call), not here.
    fn smelt_json_write(&self, key: SmeltJsonKey<'_>, out: &mut String) -> Result<bool, &'static str> {
        self.as_ref().map_or(Ok(false), |value| value.smelt_json_write(key, out))
    }
// @smelt:end
}

impl<T: IntoSmeltUnknown> IntoSmeltUnknown for Vec<T> {
    fn into_smelt_unknown(self) -> SmeltUnknown {
        SmeltUnknown::Array(self.into_iter().map(IntoSmeltUnknown::into_smelt_unknown).collect())
    }
}

impl<T: IntoSmeltUnknown + Eq + ::std::hash::Hash> IntoSmeltUnknown for ::std::collections::HashSet<T> {
    //~ Erase JavaScript Set values as iterable array-like values.
    fn into_smelt_unknown(self) -> SmeltUnknown {
        let mut values = self.into_iter().map(IntoSmeltUnknown::into_smelt_unknown).collect::<Vec<_>>();
        values.sort_by_key(smelt_unknown_stable_hash_key);
        SmeltUnknown::Array(values.into())
    }
}

trait SmeltArrayExt<T> {
    //~ Return the first JavaScript-style index of a value, or -1 when absent.
    fn index_of(&self, needle: T) -> SmeltUnknown where T: PartialEq;
}

impl<T> SmeltArrayExt<T> for Vec<T> {
    //~ Implement `Array.prototype.indexOf` for generated Rust vectors.
    fn index_of(&self, needle: T) -> SmeltUnknown where T: PartialEq {
        self.iter().position(|value| value == &needle).map_or(SmeltUnknown::Number(-1.0), |index| SmeltUnknown::Number(index as f64))
    }
}

trait SmeltUnknownArrayExt {
    //~ Concatenate erased array values with JavaScript-style spreading.
    fn concat(self, other: Vec<SmeltUnknown>) -> Vec<SmeltUnknown>;
}

impl SmeltUnknownArrayExt for Vec<SmeltUnknown> {
    //~ Implement the generated rest-argument concat helper for erased arrays.
    fn concat(mut self, other: Vec<SmeltUnknown>) -> Vec<SmeltUnknown> {
        self.extend(other);
        self
    }
}

trait SmeltUnitExt {
    //~ Return false for generated calls against unreachable unit placeholders.
    fn includes<T>(&self, _needle: T) -> bool;
}

impl SmeltUnitExt for () {
    //~ Keep unreachable JavaScript membership calls type-checkable.
    fn includes<T>(&self, _needle: T) -> bool {
        false
    }
}

//~ A Python tuple is a set member and a dict key by value: two are one member
//~ when each pair of their items is, at the items' own types. A JavaScript
//~ tuple is an array, a member by identity, and keeps the erased comparison.
impl<A: IntoSmeltUnknown/*@if cloned_tuple_items*/ + Clone/*@end*/> IntoSmeltUnknown for (A,) {
    fn into_smelt_unknown(self) -> SmeltUnknown {
        SmeltUnknown::Array(vec![self.0.into_smelt_unknown()].into())
    }
// @smelt:if nested_containers
    fn smelt_element_erasure(slot: &mut dyn ::std::any::Any) where Self: Sized + 'static { if let Some(slot) = slot.downcast_mut::<Option<(SmeltErasure<A>,)>>() { *slot = Some((SmeltErasure::of(),)); } }
// @smelt:end
// @smelt:if py_tuple_keys
    fn smelt_same_member(&self, other: &Self) -> bool { self.0.smelt_same_member(&other.0) }
    fn smelt_member_hash_key(&self) -> Option<u64> { Some(smelt_js_hash_one(&[self.0.smelt_member_hash_key()?])) }
// @smelt:if py_unhashable
    fn py_member_hash(&self) -> Result<Option<u64>, [&'static str; 2]> { smelt_py_tuple_member_hash([self.0.py_member_hash()]) }
// @smelt:end
// @smelt:end
// @smelt:if json_typed
    fn smelt_json_write(&self, _key: SmeltJsonKey<'_>, out: &mut String) -> Result<bool, &'static str> {
        out.push('[');
        smelt_json_element(&self.0, 0, out)?;
        out.push(']');
        Ok(true)
    }
// @smelt:end
}

impl<A: IntoSmeltUnknown/*@if cloned_tuple_items*/ + Clone/*@end*/, B: IntoSmeltUnknown/*@if cloned_tuple_items*/ + Clone/*@end*/> IntoSmeltUnknown for (A, B) {
    fn into_smelt_unknown(self) -> SmeltUnknown {
        SmeltUnknown::Array(vec![self.0.into_smelt_unknown(), self.1.into_smelt_unknown()].into())
    }
// @smelt:if nested_containers
    fn smelt_element_erasure(slot: &mut dyn ::std::any::Any) where Self: Sized + 'static { if let Some(slot) = slot.downcast_mut::<Option<(SmeltErasure<A>, SmeltErasure<B>)>>() { *slot = Some((SmeltErasure::of(), SmeltErasure::of())); } }
// @smelt:end
// @smelt:if py_tuple_keys
    fn smelt_same_member(&self, other: &Self) -> bool { self.0.smelt_same_member(&other.0) && self.1.smelt_same_member(&other.1) }
    fn smelt_member_hash_key(&self) -> Option<u64> { Some(smelt_js_hash_one(&[self.0.smelt_member_hash_key()?, self.1.smelt_member_hash_key()?])) }
// @smelt:if py_unhashable
    fn py_member_hash(&self) -> Result<Option<u64>, [&'static str; 2]> { smelt_py_tuple_member_hash([self.0.py_member_hash(), self.1.py_member_hash()]) }
// @smelt:end
// @smelt:end
// @smelt:if json_typed
    fn smelt_json_write(&self, _key: SmeltJsonKey<'_>, out: &mut String) -> Result<bool, &'static str> {
        out.push('[');
        smelt_json_element(&self.0, 0, out)?;
        out.push(',');
        smelt_json_element(&self.1, 1, out)?;
        out.push(']');
        Ok(true)
    }
// @smelt:end
}

impl<K, T> IntoSmeltUnknown for ::std::collections::HashMap<K, T> where K: IntoSmeltUnknown + Eq + ::std::hash::Hash, T: IntoSmeltUnknown {
    fn into_smelt_unknown(self) -> SmeltUnknown {
        SmeltUnknown::Object(SmeltObject::new(self.into_iter().map(|(key, value)| { let key = match key.into_smelt_unknown() { SmeltUnknown::String(value) => value.to_string(), SmeltUnknown::Symbol(value) => smelt_symbol_property_key(&value), /*@if bigint*/SmeltUnknown::BigInt(value) => value.to_string(), /*@end*//*@if py_value*/SmeltUnknown::Python(value) => value.to_string(), /*@end*/SmeltUnknown::Number(value) => smelt_number_to_string(value), SmeltUnknown::Bool(value) => value.to_string(), SmeltUnknown::Null => "null".to_owned(), SmeltUnknown::Undefined => "undefined".to_owned(), SmeltUnknown::Array(_) | SmeltUnknown::Object(_) => "[object Object]".to_owned(), SmeltUnknown::Function(_) => "function () { [native code] }".to_owned(), SmeltUnknown::Promise(_) => "[object Promise]".to_owned() }; (key, value.into_smelt_unknown()) }).collect()))
    }
}

// @smelt:if dep_indexmap
impl<K, T> IntoSmeltUnknown for ::indexmap::IndexMap<K, T> where K: IntoSmeltUnknown + Eq + ::std::hash::Hash, T: IntoSmeltUnknown {
    fn into_smelt_unknown(self) -> SmeltUnknown {
        SmeltUnknown::Object(SmeltObject::new(self.into_iter().map(|(key, value)| { let key = match key.into_smelt_unknown() { SmeltUnknown::String(value) => value.to_string(), SmeltUnknown::Symbol(value) => smelt_symbol_property_key(&value), /*@if bigint*/SmeltUnknown::BigInt(value) => value.to_string(), /*@end*//*@if py_value*/SmeltUnknown::Python(value) => value.to_string(), /*@end*/SmeltUnknown::Number(value) => smelt_number_to_string(value), SmeltUnknown::Bool(value) => value.to_string(), SmeltUnknown::Null => "null".to_owned(), SmeltUnknown::Undefined => "undefined".to_owned(), SmeltUnknown::Array(_) | SmeltUnknown::Object(_) => "[object Object]".to_owned(), SmeltUnknown::Function(_) => "function () { [native code] }".to_owned(), SmeltUnknown::Promise(_) => "[object Promise]".to_owned() }; (key, value.into_smelt_unknown()) }).collect()))
    }
}
// @smelt:end
//~ A string key stays the `JsString` it is: a lone surrogate (`"\ud83d"`) is
//~ a key of its own, which a round trip through Rust `String` would replace
//~ with U+FFFD and merge with its neighbour (`lone_surrogate_static_keys`).
impl<K, T> IntoSmeltUnknown for SmeltRecord<K, T> where K: IntoSmeltUnknown + Eq + ::std::hash::Hash + Clone + SmeltPropertyKey, T: IntoSmeltUnknown + Clone {
// @smelt:if object_integrity
    fn smelt_integrity_id(&self) -> Option<usize> { Some(self.id) }
// @smelt:end
    // @smelt:if nested_containers
    /*@if live_views & !argument_aliases*/fn smelt_element_erasure(slot: &mut dyn ::std::any::Any) where Self: Sized + 'static { if let Some(slot) = slot.downcast_mut::<Option<SmeltErasure<T>>>() { *slot = Some(SmeltErasure::of()); } }/*@end*/
    // @smelt:else
//=     /*@if live_views & !argument_aliases*/fn smelt_element_erasure(slot: &mut dyn ::std::any::Any) where Self: Sized + 'static { if let Some(slot) = slot.downcast_mut::<Option<fn(T) -> SmeltUnknown>>() { *slot = Some(T::into_smelt_unknown); } }/*@end*/
    // @smelt:end
    fn into_smelt_unknown(self) -> SmeltUnknown {
// @smelt:if record_views
        if let Some(object) = self.store.seen.get().and_then(|seen| seen.seen_shown()) { return SmeltUnknown::Object(object); }
// @smelt:end
        /*@if viewed_objects*/if let Some(object) = self.smelt_viewed() { return object; }/*@end*/
// @smelt:if strays
        SmeltUnknown::Object(SmeltObject::with_id(self.id, self.smelt_carried().map(|(key, value)| { let key = match key.into_smelt_unknown() { SmeltUnknown::String(value) => value, other => JsString::from(match other { SmeltUnknown::String(value) => value.to_string(), SmeltUnknown::Symbol(value) => smelt_symbol_property_key(&value), /*@if bigint*/SmeltUnknown::BigInt(value) => value.to_string(), /*@end*//*@if py_value*/SmeltUnknown::Python(value) => value.to_string(), /*@end*/SmeltUnknown::Number(value) => smelt_number_to_string(value), SmeltUnknown::Bool(value) => value.to_string(), SmeltUnknown::Null => "null".to_owned(), SmeltUnknown::Undefined => "undefined".to_owned(), SmeltUnknown::Array(_) | SmeltUnknown::Object(_) => "[object Object]".to_owned(), SmeltUnknown::Function(_) => "function () { [native code] }".to_owned(), SmeltUnknown::Promise(_) => "[object Promise]".to_owned() }) }; (key, value.map_or_else(|kept| kept, IntoSmeltUnknown::into_smelt_unknown)) }).collect()))
// @smelt:else
//=         SmeltUnknown::Object(SmeltObject::with_id(self.id, self.iter().into_iter().map(|(key, value)| { let key = match key.into_smelt_unknown() { SmeltUnknown::String(value) => value, other => JsString::from(match other { SmeltUnknown::String(value) => value.to_string(), SmeltUnknown::Symbol(value) => smelt_symbol_property_key(&value), /*@if bigint*/SmeltUnknown::BigInt(value) => value.to_string(), /*@end*//*@if py_value*/SmeltUnknown::Python(value) => value.to_string(), /*@end*/SmeltUnknown::Number(value) => smelt_number_to_string(value), SmeltUnknown::Bool(value) => value.to_string(), SmeltUnknown::Null => "null".to_owned(), SmeltUnknown::Undefined => "undefined".to_owned(), SmeltUnknown::Array(_) | SmeltUnknown::Object(_) => "[object Object]".to_owned(), SmeltUnknown::Function(_) => "function () { [native code] }".to_owned(), SmeltUnknown::Promise(_) => "[object Promise]".to_owned() }) }; (key, value.into_smelt_unknown()) }).collect()))
// @smelt:end
    }
}

// @smelt:item-end

// @smelt:item impl_SmeltUnknown_for_wide_tuples when wide_tuple & unknown
//~ Tuples of three to twelve elements erase and un-erase by the same rule as
//~ the pair: a JS array in position order, missing slots filled from
//~ `Undefined`. A record field typed `[string, string, string]` (ts-pattern's
//~ `path`) is decoded through `SmeltFromUnknown`, which stopped at arity two
//~ (E0277). Both directions are generated together so the round trip stays
//~ symmetric, as the arity-two comment above requires.
//~ Each element is bound under its own `smelt_*` name: a `let` binding may
//~ not shadow a tuple struct, and the program may declare one named like a
//~ type parameter (`class A` in es-toolkit, E0530).
macro_rules! smelt_unknown_tuple {
    ($($name:ident $value:ident/*@if tuple_positions*/ $index:tt/*@end*/),+) => {
        impl<$($name: IntoSmeltUnknown/*@if py_tuple_keys*/ + Clone/*@end*/),+> IntoSmeltUnknown for ($($name,)+) {
            fn into_smelt_unknown(self) -> SmeltUnknown {
                let ($($value,)+) = self;
                SmeltUnknown::Array(vec![$($value.into_smelt_unknown()),+].into())
            }
            // @smelt:if nested_containers
            fn smelt_element_erasure(slot: &mut dyn ::std::any::Any) where Self: Sized + 'static { if let Some(slot) = slot.downcast_mut::<Option<($(SmeltErasure<$name>,)+)>>() { *slot = Some(($(SmeltErasure::<$name>::of(),)+)); } }
            // @smelt:end
            // @smelt:if py_tuple_keys
            fn smelt_same_member(&self, other: &Self) -> bool {
                $(self.$index.smelt_same_member(&other.$index))&&+
            }
            fn smelt_member_hash_key(&self) -> Option<u64> {
                Some(smelt_js_hash_one(&[$(self.$index.smelt_member_hash_key()?),+]))
            }
            // @smelt:if py_unhashable
            fn py_member_hash(&self) -> Result<Option<u64>, [&'static str; 2]> { smelt_py_tuple_member_hash([$(self.$index.py_member_hash()),+]) }
            // @smelt:end
            // @smelt:end
        }
        impl<$($name: SmeltFromUnknown/*@if py_value*/ + Clone + 'static/*@end*//*@if nested_containers*/ + 'static/*@end*/),+> SmeltFromUnknown for ($($name,)+) {
            // @smelt:if nested_containers
            fn smelt_into_shared_unknown(self) -> SmeltUnknown where Self: IntoSmeltUnknown + Sized { self.smelt_share(SmeltErasure::of()) }
            fn smelt_share(self, erasure: SmeltErasure<Self>) -> SmeltUnknown {
                let Some(held) = erasure.held::<($(SmeltErasure<$name>,)+)>() else { return (erasure.value)(self) };
                SmeltUnknown::Array(vec![$(self.$index.smelt_share(held.$index)),+].into())
            }
            // @smelt:end
            // @smelt:if list_links
            const LIST_ITEM_KIND: &'static str = "array";
            // @smelt:end
            fn smelt_from_unknown(value: SmeltUnknown) -> Self {
                // @smelt:if py_value
                let value = match smelt_py_carried::<Self>(value) { Ok(carried) => return carried, Err(other) => other };
                // @smelt:end
                let mut items = match smelt_not_null(value, "array") { SmeltUnknown::Array(values) => values.into_vec().into_iter(), _ => Vec::new().into_iter() };
                ($($name::smelt_from_unknown(items.next().unwrap_or(SmeltUnknown::Undefined)),)+)
            }
        }
    };
}
smelt_unknown_tuple!(A smelt_a/*@if tuple_positions*/ 0/*@end*/, B smelt_b/*@if tuple_positions*/ 1/*@end*/, C smelt_c/*@if tuple_positions*/ 2/*@end*/);
smelt_unknown_tuple!(A smelt_a/*@if tuple_positions*/ 0/*@end*/, B smelt_b/*@if tuple_positions*/ 1/*@end*/, C smelt_c/*@if tuple_positions*/ 2/*@end*/, D smelt_d/*@if tuple_positions*/ 3/*@end*/);
smelt_unknown_tuple!(A smelt_a/*@if tuple_positions*/ 0/*@end*/, B smelt_b/*@if tuple_positions*/ 1/*@end*/, C smelt_c/*@if tuple_positions*/ 2/*@end*/, D smelt_d/*@if tuple_positions*/ 3/*@end*/, E smelt_e/*@if tuple_positions*/ 4/*@end*/);
smelt_unknown_tuple!(A smelt_a/*@if tuple_positions*/ 0/*@end*/, B smelt_b/*@if tuple_positions*/ 1/*@end*/, C smelt_c/*@if tuple_positions*/ 2/*@end*/, D smelt_d/*@if tuple_positions*/ 3/*@end*/, E smelt_e/*@if tuple_positions*/ 4/*@end*/, F smelt_f/*@if tuple_positions*/ 5/*@end*/);
smelt_unknown_tuple!(A smelt_a/*@if tuple_positions*/ 0/*@end*/, B smelt_b/*@if tuple_positions*/ 1/*@end*/, C smelt_c/*@if tuple_positions*/ 2/*@end*/, D smelt_d/*@if tuple_positions*/ 3/*@end*/, E smelt_e/*@if tuple_positions*/ 4/*@end*/, F smelt_f/*@if tuple_positions*/ 5/*@end*/, G smelt_g/*@if tuple_positions*/ 6/*@end*/);
smelt_unknown_tuple!(A smelt_a/*@if tuple_positions*/ 0/*@end*/, B smelt_b/*@if tuple_positions*/ 1/*@end*/, C smelt_c/*@if tuple_positions*/ 2/*@end*/, D smelt_d/*@if tuple_positions*/ 3/*@end*/, E smelt_e/*@if tuple_positions*/ 4/*@end*/, F smelt_f/*@if tuple_positions*/ 5/*@end*/, G smelt_g/*@if tuple_positions*/ 6/*@end*/, H smelt_h/*@if tuple_positions*/ 7/*@end*/);
smelt_unknown_tuple!(A smelt_a/*@if tuple_positions*/ 0/*@end*/, B smelt_b/*@if tuple_positions*/ 1/*@end*/, C smelt_c/*@if tuple_positions*/ 2/*@end*/, D smelt_d/*@if tuple_positions*/ 3/*@end*/, E smelt_e/*@if tuple_positions*/ 4/*@end*/, F smelt_f/*@if tuple_positions*/ 5/*@end*/, G smelt_g/*@if tuple_positions*/ 6/*@end*/, H smelt_h/*@if tuple_positions*/ 7/*@end*/, I smelt_i/*@if tuple_positions*/ 8/*@end*/);
smelt_unknown_tuple!(A smelt_a/*@if tuple_positions*/ 0/*@end*/, B smelt_b/*@if tuple_positions*/ 1/*@end*/, C smelt_c/*@if tuple_positions*/ 2/*@end*/, D smelt_d/*@if tuple_positions*/ 3/*@end*/, E smelt_e/*@if tuple_positions*/ 4/*@end*/, F smelt_f/*@if tuple_positions*/ 5/*@end*/, G smelt_g/*@if tuple_positions*/ 6/*@end*/, H smelt_h/*@if tuple_positions*/ 7/*@end*/, I smelt_i/*@if tuple_positions*/ 8/*@end*/, J smelt_j/*@if tuple_positions*/ 9/*@end*/);
smelt_unknown_tuple!(A smelt_a/*@if tuple_positions*/ 0/*@end*/, B smelt_b/*@if tuple_positions*/ 1/*@end*/, C smelt_c/*@if tuple_positions*/ 2/*@end*/, D smelt_d/*@if tuple_positions*/ 3/*@end*/, E smelt_e/*@if tuple_positions*/ 4/*@end*/, F smelt_f/*@if tuple_positions*/ 5/*@end*/, G smelt_g/*@if tuple_positions*/ 6/*@end*/, H smelt_h/*@if tuple_positions*/ 7/*@end*/, I smelt_i/*@if tuple_positions*/ 8/*@end*/, J smelt_j/*@if tuple_positions*/ 9/*@end*/, K smelt_k/*@if tuple_positions*/ 10/*@end*/);
smelt_unknown_tuple!(A smelt_a/*@if tuple_positions*/ 0/*@end*/, B smelt_b/*@if tuple_positions*/ 1/*@end*/, C smelt_c/*@if tuple_positions*/ 2/*@end*/, D smelt_d/*@if tuple_positions*/ 3/*@end*/, E smelt_e/*@if tuple_positions*/ 4/*@end*/, F smelt_f/*@if tuple_positions*/ 5/*@end*/, G smelt_g/*@if tuple_positions*/ 6/*@end*/, H smelt_h/*@if tuple_positions*/ 7/*@end*/, I smelt_i/*@if tuple_positions*/ 8/*@end*/, J smelt_j/*@if tuple_positions*/ 9/*@end*/, K smelt_k/*@if tuple_positions*/ 10/*@end*/, L smelt_l/*@if tuple_positions*/ 11/*@end*/);

//~ Its own item, so only a program with such a tuple AND the erased carrier
//~ emits it: a wholly typed program has neither trait to implement.
// @smelt:item-end
