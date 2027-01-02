// The equality of keys (SameValueZero, Python's) and strict equality, as traits.

// How a `Map`, a `Set`, a `dict` and a `set` find their entries.
//
// One trait answers for every container, in both languages. A type has a rule
// of its own (its value, its parts, or which object it is), or it is compared
// by its erasure and says so in one line (`smelt_key_by_erasure!`). A type with
// neither does not compile where it is a key.
//
// The languages differ in three places, and each says there which rule it is:
// a tuple (`py_tuple_keys`: Python's by its items, JavaScript's is an array), a
// union (the emitter writes its impl by the program's language), and an erased
// value, where a Python one has a tag of its own.
//
// All methods but `same_key` have defaults rather than traits of their own: a
// second trait would have to be threaded through every `+ SmeltKey` bound the
// emitter appends (`classes::class_impl_generics_text`).

// @smelt:item smelt_key_by_erasure when unknown
/// Makes a type a key by its erasure.
#[allow(unused_macros)]
macro_rules! smelt_key_by_erasure {
    ({ $($generics:tt)* } $name:ty { $($more:tt)* }) => {
        impl<$($generics)*> SmeltKey for $name {
            fn same_key(&self, other: &Self) -> bool { self.clone().into_smelt_unknown().same_key(&other.clone().into_smelt_unknown()) }
            fn key_hash(&self) -> Option<u64> { self.clone().into_smelt_unknown().key_hash() }
            $($more)*
        }
    };
    ({ $($generics:tt)* } $name:ty) => { smelt_key_by_erasure!({ $($generics)* } $name {}); };
    ($name:ty) => { smelt_key_by_erasure!({} $name {}); };
}
//~ The exception to the law: a JavaScript object of which the program keeps no
//~ identity (an array stored as a tuple, a generator) is a new object each time
//~ it is looked at, so it is not even the same key as itself.
/// Makes a type a key that is never found again.
#[allow(unused_macros)]
macro_rules! smelt_key_of_no_identity {
    ({ $($generics:tt)* } $name:ty) => {
        impl<$($generics)*> SmeltKey for $name {
            fn same_key(&self, _other: &Self) -> bool { false }
            fn key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(&smelt_next_object_id())) }
        }
    };
}
// @smelt:item-end

// @smelt:item SmeltKey when js_keyed
/// A value by which a `Map` or a `Set` finds an entry.
///
/// `same_key` is an equivalence. Equal keys have equal `key_hash`es and equal
/// `integer_key`s, and two different keys never share an `integer_key`.
pub trait SmeltKey {
    /// Whether the two are one key.
    fn same_key(&self, other: &Self) -> bool;
    //~ A collision only costs a `same_key`. `None` is a key whose hash could
    //~ change while it is held: it is found by a scan of all such keys.
    /// Its hash, or `None` where it has none that lasts.
    fn key_hash(&self) -> Option<u64> { None }
    //~ The bitmap of a set and the consecutive slots of a map compare nothing
    //~ else, so a union never answers with that of its arm: another arm can
    //~ give the same integer.
    /// The integer that is this key and no other.
    fn integer_key(&self) -> Option<i32> { None }
    //~ A few such keys are searched from the front, without a hash table. Not for a
    //~ key of a Python class: `same_key` runs its `__eq__`, which Python asks only
    //~ where the hashes are equal. Nor for one compared by a copy of it (its
    //~ erasure), or one that may have no hash, which the program must be told.
    /// Whether `same_key` costs no more than a hash, and runs no code of the program.
    const SCANNED: bool = false;
    // @smelt:if py_unhashable
    /// `key_hash`, or the names of its type and of the one that cannot be hashed.
    fn checked_hash(&self) -> Result<Option<u64>, [&'static str; 2]> { Ok(self.key_hash()) }
    // @smelt:end
    // @smelt:if nested_absence
    //~ `T | undefined` around a `T` that holds `undefined` has two spellings of
    //~ it, which are one key.
    /// Whether it is `undefined`, the `None` of an `Option` around it.
    fn smelt_is_undefined(&self) -> bool { false }
    // @smelt:end
}

// @smelt:if unknown
impl SmeltKey for SmeltUnknown {
    fn key_hash(&self) -> Option<u64> { smelt_js_member_hash_key(self) }
    fn same_key(&self, other: &Self) -> bool { match (self, other) { (Self::Number(left), Self::Number(right)) => left.same_key(right), /*@if py_value*/(Self::Python(left), Self::Python(right)) => left == right, (Self::Python(_), _) | (_, Self::Python(_)) => false, /*@end*/(Self::Array(left), Self::Array(right)) => left.id() == right.id(), (Self::Object(left), Self::Object(right)) => left.id == right.id, (Self::Function(left), Self::Function(right)) => smelt_same_erased_function(left, right), (Self::Promise(left), Self::Promise(right)) => left.id == right.id, (Self::String(left), Self::String(right)) => left == right, _ => self == other } }
    fn integer_key(&self) -> Option<i32> { if let Self::Number(number) = self { number.integer_key() } else { None } }
    // @smelt:if py_value
    // @smelt:else
//=     const SCANNED: bool = true;
    // @smelt:end
    // @smelt:if nested_absence
    fn smelt_is_undefined(&self) -> bool { matches!(self, Self::Undefined) }
    // @smelt:end
}
smelt_key_by_erasure!(&SmeltUnknown);

// @smelt:end
//~ `None` of a Python program, and a value typed exactly `undefined`.
impl SmeltKey for () {
    fn same_key(&self, _other: &Self) -> bool { true }
    fn key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(self)) }
    // @smelt:if nested_absence
    fn smelt_is_undefined(&self) -> bool { true }
    // @smelt:end
}
impl SmeltKey for String { const SCANNED: bool = true; fn same_key(&self, other: &Self) -> bool { self == other } fn key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(self)) } }
// @smelt:if js_string
impl SmeltKey for JsString { const SCANNED: bool = true; fn same_key(&self, other: &Self) -> bool { self == other } fn key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(self)) } }
// @smelt:end
impl SmeltKey for bool { const SCANNED: Self = true; fn same_key(&self, other: &Self) -> bool { self == other } fn key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(self)) } }
// @smelt:if int32_values
impl SmeltKey for i32 { const SCANNED: bool = true; fn same_key(&self, other: &Self) -> bool { self == other } fn key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(self)) } }
// @smelt:end
impl SmeltKey for i64 { const SCANNED: bool = true; fn same_key(&self, other: &Self) -> bool { self == other } fn key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(self)) } }
impl SmeltKey for f64 {
    const SCANNED: bool = true;
    // @smelt:if unknown
    //~ SameValueZero, and a hole (`smelt_number_hole`) is `undefined`: the same
    //~ as another hole and as no number, `NaN` included.
    fn same_key(&self, other: &Self) -> bool { self == other || (self.is_nan() && other.is_nan() && smelt_is_number_hole(*self) == smelt_is_number_hole(*other)) }
    // @smelt:else
//=     fn same_key(&self, other: &Self) -> bool { self == other || (self.is_nan() && other.is_nan()) }
    // @smelt:end
    fn key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(&(if self.is_nan() { Self::NAN.to_bits() } else if *self == 0.0 { 0_f64.to_bits() } else { self.to_bits() }))) }
    //~ The round trip rejects a fraction, an infinity, a NaN and what is out of
    //~ range. The two zeros are one key.
    #[expect(clippy::cast_possible_truncation, clippy::float_cmp, reason = "the exact round trip rejects every lossy cast and accepts both zeros")]
    fn integer_key(&self) -> Option<i32> {
        let key = *self as i32;
        (Self::from(key) == *self).then_some(key)
    }
}
//~ A record/object used as a collection key compares by JavaScript
//~ reference identity (its stable object `id`), matching `same_key`'s
//~ object arm on the erased value. This lets a `Set`/`Map`/cache keyed by
//~ a concrete `SmeltRecord` resolve `SmeltKey` without erasing to
//~ `SmeltUnknown`.
impl<K, V> SmeltKey for SmeltRecord<K, V> {
    // @smelt:if py_unhashable_containers
    // @smelt:else
//=     const SCANNED: bool = true;
    // @smelt:end
    fn same_key(&self, other: &Self) -> bool { self.id == other.id } fn key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(&self.id)) } /*@if py_unhashable_containers*/fn checked_hash(&self) -> Result<Option<u64>, [&'static str; 2]> { Err(["dict", "dict"]) } /*@end*/
}
// @smelt:if function_identity
//~ A typed function (`Rc<dyn Fn(..)>`) used as a collection key is the
//~ JavaScript function it denotes: an adapter of it (a throwing closure
//~ stored at a non-throwing key type) is the same key. The hash is the
//~ canonical identity, minted on first use so it never changes after.
impl<F: ?Sized + 'static> SmeltKey for ::std::rc::Rc<F> { fn same_key(&self, other: &Self) -> bool { smelt_same_function_identity(self, other) } fn key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(&smelt_canonical_function_identity(self).key())) } }

// @smelt:end
// @smelt:if unknown
//~ The fourth equality kind: JavaScript strict equality (`===`/`!==`).
//~ Distinct from the other three — objects/arrays/functions compare by
//~ REFERENCE identity (id/ptr), primitives by value, and `NaN !== NaN`
//~ (unlike `same_key`'s SameValueZero and `Object.is`'s SameValue, which
//~ both treat NaN as equal). `+0 === -0` holds because `f64 ==` is true for
//~ them. Unlike `PartialEq` (`smelt_unknown_structural_eq`, intentionally
//~ deep for `isDeepEqual`), this never recurses into object/array contents.
//~ A trait (not an inherent method) with primitive impls so erased operands
//~ that lower to a concrete `String`/`bool`/number still resolve the method.
pub trait SmeltJsStrictEq {
    fn js_strict_eq(&self, other: &Self) -> bool;
}
impl SmeltJsStrictEq for SmeltUnknown {
    fn js_strict_eq(&self, other: &Self) -> bool { match (self, other) { (SmeltUnknown::Null, SmeltUnknown::Null) => true, (SmeltUnknown::Undefined, SmeltUnknown::Undefined) => true, (SmeltUnknown::Bool(left), SmeltUnknown::Bool(right)) => left == right, (SmeltUnknown::Number(left), SmeltUnknown::Number(right)) => left == right, /*@if bigint*/(SmeltUnknown::BigInt(left), SmeltUnknown::BigInt(right)) => left == right, /*@end*//*@if py_value*/(Self::Python(value), other) | (other, Self::Python(value)) => **value == smelt_py_value_from_erased(other.clone()), /*@end*/(SmeltUnknown::String(left), SmeltUnknown::String(right)) => left == right, (SmeltUnknown::Symbol(left), SmeltUnknown::Symbol(right)) => left == right, (SmeltUnknown::Array(left), SmeltUnknown::Array(right)) => left.id() == right.id(), (SmeltUnknown::Object(left), SmeltUnknown::Object(right)) => left.id == right.id, (SmeltUnknown::Function(left), SmeltUnknown::Function(right)) => smelt_same_erased_function(left, right), (SmeltUnknown::Promise(left), SmeltUnknown::Promise(right)) => left.id == right.id, _ => false } }
}
impl SmeltJsStrictEq for String { fn js_strict_eq(&self, other: &Self) -> bool { self == other } }
impl SmeltJsStrictEq for JsString { fn js_strict_eq(&self, other: &Self) -> bool { self == other } }
impl SmeltJsStrictEq for bool { fn js_strict_eq(&self, other: &Self) -> bool { self == other } }
// @smelt:if int32_values
impl SmeltJsStrictEq for i32 { fn js_strict_eq(&self, other: &Self) -> bool { self == other } }
// @smelt:end
impl SmeltJsStrictEq for i64 { fn js_strict_eq(&self, other: &Self) -> bool { self == other } }
impl SmeltJsStrictEq for f64 { fn js_strict_eq(&self, other: &Self) -> bool { self == other } }

//~ ECMA-262 SameValue (`Object.is`) over two erased values: SameValueZero
//~ (`same_key`) except that `+0` and `-0` differ. Reference values compare
//~ by identity, `NaN` equals `NaN`.
/// `Object.is(left, right)` in JavaScript.
#[allow(dead_code)]
fn smelt_js_same_value(left: &SmeltUnknown, right: &SmeltUnknown) -> bool {
    match (left, right) {
        (SmeltUnknown::Number(left), SmeltUnknown::Number(right)) if *left == 0.0 && *right == 0.0 => left.is_sign_negative() == right.is_sign_negative(),
        _ => left.same_key(right),
    }
}

//~ The fifth: JavaScript loose equality (`==`/`!=`), ECMA-262
//~ IsLooselyEqual. Two values of one kind compare strictly; `null` and
//~ `undefined` equal each other and nothing else; a boolean becomes a number;
//~ a number and a string compare as numbers; a bigint compares with a number
//~ by mathematical value and with a string through `StringToBigInt`; an
//~ object against a primitive compares through its primitive (its string).
/// `left == right` in JavaScript.
#[allow(dead_code)]
fn smelt_js_loose_eq(left: &SmeltUnknown, right: &SmeltUnknown) -> bool {
    use SmeltUnknown as U;
    // @smelt:if py_value
    if matches!((left, right), (U::Python(_), _) | (_, U::Python(_))) {
        return left.js_strict_eq(right);
    }
    // @smelt:end
    match (left, right) {
        (U::Null | U::Undefined, U::Null | U::Undefined) => true,
        (U::Null | U::Undefined, _) | (_, U::Null | U::Undefined) => false,
        (U::Number(_), U::Number(_)) | (U::String(_), U::String(_)) | (U::Bool(_), U::Bool(_)) | (U::Symbol(_), U::Symbol(_)) | (U::Array(_) | U::Object(_) | U::Function(_) | U::Promise(_), U::Array(_) | U::Object(_) | U::Function(_) | U::Promise(_)) /*@if bigint*/| (U::BigInt(_), U::BigInt(_))/*@end*/ => left.js_strict_eq(right),
        (U::Bool(value), other) | (other, U::Bool(value)) => smelt_js_loose_eq(&U::Number(if *value { 1.0 } else { 0.0 }), other),
        (U::Number(_), U::String(_)) | (U::String(_), U::Number(_)) => smelt_unknown_to_number(left) == smelt_unknown_to_number(right),
        /*@if bigint*/(U::BigInt(value), U::Number(number)) | (U::Number(number), U::BigInt(value)) => smelt_bigint_compare_number(value, *number) == Some(::std::cmp::Ordering::Equal),/*@end*/
        /*@if bigint*/(U::BigInt(value), U::String(text)) | (U::String(text), U::BigInt(value)) => smelt_bigint_from_string(text).is_ok_and(|parsed| parsed == *value),/*@end*/
        (U::Array(_) | U::Object(_) | U::Function(_) | U::Promise(_), primitive) => smelt_js_loose_eq(&U::String(smelt_erased_to_js_string(left)), primitive),
        (primitive, U::Array(_) | U::Object(_) | U::Function(_) | U::Promise(_)) => smelt_js_loose_eq(primitive, &U::String(smelt_erased_to_js_string(right))),
        _ => false,
    }
}

// @smelt:end
// @smelt:item-end

// A typed list used as a `Map`/`WeakMap` key compares by the array's reference
// identity, the same `id` its erased `SmeltArray` view carries, so an alias or a
// value round-tripped through `unknown` finds the entry and an equal-content
// copy does not. Separate from the trait's region because a crate can erase
// without ever building a typed list.
// @smelt:item impl_SmeltKey_for_SmeltList when js_keyed & smelt_list
impl<T> SmeltKey for SmeltList<T> {
    // @smelt:if py_unhashable_containers
    // @smelt:else
//=     const SCANNED: bool = true;
    // @smelt:end
    fn same_key(&self, other: &Self) -> bool { self.id() == other.id() } fn key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(&self.id())) } /*@if py_unhashable_containers*/fn checked_hash(&self) -> Result<Option<u64>, [&'static str; 2]> { Err(["list", "list"]) } /*@end*/
}
// @smelt:if unknown
smelt_key_by_erasure!({ T: IntoSmeltUnknown + Clone } &SmeltList<T>);
// @smelt:end
// @smelt:item-end

// A key that may be absent (`Map<Row | undefined, V>`, `dict[float | None, V]`):
// an absence is one key, and a present value is a key by its own rule.
// @smelt:item impl_SmeltKey_for_Option when js_keyed & optional_keys
impl<T: SmeltKey> SmeltKey for Option<T> {
    const SCANNED: bool = T::SCANNED;
    fn same_key(&self, other: &Self) -> bool {
        match (smelt_present_key(self), smelt_present_key(other)) { (Some(left), Some(right)) => left.same_key(right), (None, None) => true, _ => false }
    }
    fn key_hash(&self) -> Option<u64> { smelt_present_key(self).map_or_else(|| Some(smelt_js_hash_one(&0_u8)), T::key_hash) }
    // @smelt:if py_unhashable
    fn checked_hash(&self) -> Result<Option<u64>, [&'static str; 2]> { smelt_present_key(self).map_or_else(|| Ok(self.key_hash()), T::checked_hash) }
    // @smelt:end
    // @smelt:if nested_absence
    fn smelt_is_undefined(&self) -> bool { self.as_ref().is_some_and(T::smelt_is_undefined) }
    // @smelt:end
}
/// The value of an optional key, unless it is the absence itself.
fn smelt_present_key<T: SmeltKey>(key: &Option<T>) -> Option<&T> {
    // @smelt:if nested_absence
    //~ `T | null | undefined` is `Option<Option<T>>`: the outer `None` is
    //~ `undefined`, the inner one `null`, and a `Set` holds both.
    key.as_ref().filter(|value| !value.smelt_is_undefined())
    // @smelt:else
//=     key.as_ref()
    // @smelt:end
}
// @smelt:item-end

// @smelt:item smelt_py_tuple_member_hash when py_unhashable & js_keyed
/// The hash of a tuple whose items have `hashes`.
fn smelt_py_tuple_member_hash<const N: usize>(hashes: [Result<Option<u64>, [&'static str; 2]>; N]) -> Result<Option<u64>, [&'static str; 2]> {
    let mut held = [0_u64; N];
    for (slot, hash) in held.iter_mut().zip(hashes) {
        let Some(hash) = hash.map_err(|[_, part]| ["tuple", part])? else { return Ok(None) };
        *slot = hash;
    }
    Ok(Some(smelt_js_hash_one(&held)))
}
// @smelt:item-end

// @smelt:item smelt_py_store_at when py_list_store
/// The position that `xs[index] = value` stores at in a list of `len` items.
fn smelt_py_store_at(len: usize, index: i64) -> Result<usize, Box<dyn ::std::error::Error>> {
    let from_start = if index < 0 { index.saturating_add(i64::try_from(len).unwrap_or(i64::MAX)) } else { index };
    usize::try_from(from_start).ok().filter(|at| *at < len).ok_or_else(|| smelt_py_index_error("list assignment index out of range"))
}
// @smelt:item-end

// @smelt:item smelt_py_qualified_name when py_qualified_name
/// The `__qualname__` of the class whose name and those of the classes above
/// it are `classes`; `builtin` for a class of Python's own.
fn smelt_py_qualified_name(classes: &'static [&'static str], builtin: &'static str) -> &'static str {
    let name = classes.first().copied().unwrap_or(builtin);
    /*@if shared_class_names*/let name = smelt_class_display_name(name);/*@end*/
    name
}
// @smelt:item-end

// @smelt:item smelt_py_unhashable when py_unhashable
/// The `TypeError` of hashing a value of the type named `name`.
fn smelt_py_unhashable(name: &str) -> Box<dyn ::std::error::Error> {
    SmeltPyException::new(&["TypeError", "Exception", "BaseException"], vec![SmeltPyException::arg(&format!("unhashable type: '{name}'"))]).into_error()
}
// @smelt:item-end

// @smelt:item smelt_py_unusable when py_unhashable
/// The `TypeError` of a value of the type named `name` used as a dictionary's
/// key or a set's member, where the type named `part` cannot be hashed: its
/// own, or that of a value it holds.
fn smelt_py_unusable(name: &str, used: &str, part: &str) -> Box<dyn ::std::error::Error> {
    SmeltPyException::new(&["TypeError", "Exception", "BaseException"], vec![SmeltPyException::arg(&format!("cannot use '{name}' as {used} (unhashable type: '{part}')"))]).into_error()
}
// @smelt:item-end

// A Python tuple is a key by its items: two are one key when each pair of items
// is. A JavaScript tuple is an array, a key by which object it is, and that its
// Rust tuple does not say.
// @smelt:item impl_SmeltKey_for_tuples when js_keyed
// @smelt:if py_tuple_keys
macro_rules! smelt_tuple_key {
    ($($name:ident $index:tt),+) => {
        impl<$($name: SmeltKey),+> SmeltKey for ($($name,)+) {
            fn same_key(&self, other: &Self) -> bool { $(self.$index.same_key(&other.$index))&&+ }
            // @smelt:if py_unhashable
            fn key_hash(&self) -> Option<u64> { self.checked_hash().unwrap_or_else(|[_, part]| smelt_panic_throw(smelt_py_unhashable(part))) }
            fn checked_hash(&self) -> Result<Option<u64>, [&'static str; 2]> { smelt_py_tuple_member_hash([$(self.$index.checked_hash()),+]) }
            // @smelt:else
//=             fn key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(&[$(self.$index.key_hash()?),+])) }
            // @smelt:end
        }
    };
}
impl SmeltKey for [(); 0] {
    fn same_key(&self, _other: &Self) -> bool { true }
    fn key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(&0_u8)) }
}
smelt_tuple_key!(A 0);
smelt_tuple_key!(A 0, B 1);
// @smelt:if wide_tuple
smelt_tuple_key!(A 0, B 1, C 2);
smelt_tuple_key!(A 0, B 1, C 2, D 3);
smelt_tuple_key!(A 0, B 1, C 2, D 3, E 4);
smelt_tuple_key!(A 0, B 1, C 2, D 3, E 4, F 5);
smelt_tuple_key!(A 0, B 1, C 2, D 3, E 4, F 5, G 6);
smelt_tuple_key!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7);
smelt_tuple_key!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7, I 8);
smelt_tuple_key!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7, I 8, J 9);
smelt_tuple_key!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7, I 8, J 9, K 10);
smelt_tuple_key!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7, I 8, J 9, K 10, L 11);
// @smelt:end
// @smelt:else
// @smelt:if unknown
//= smelt_key_of_no_identity!({ A } (A,));
//= smelt_key_of_no_identity!({ A, B } (A, B));
// @smelt:if wide_tuple
//= smelt_key_of_no_identity!({ A, B, C } (A, B, C));
//= smelt_key_of_no_identity!({ A, B, C, D } (A, B, C, D));
//= smelt_key_of_no_identity!({ A, B, C, D, E } (A, B, C, D, E));
//= smelt_key_of_no_identity!({ A, B, C, D, E, F } (A, B, C, D, E, F));
//= smelt_key_of_no_identity!({ A, B, C, D, E, F, G } (A, B, C, D, E, F, G));
//= smelt_key_of_no_identity!({ A, B, C, D, E, F, G, H } (A, B, C, D, E, F, G, H));
//= smelt_key_of_no_identity!({ A, B, C, D, E, F, G, H, I } (A, B, C, D, E, F, G, H, I));
//= smelt_key_of_no_identity!({ A, B, C, D, E, F, G, H, I, J } (A, B, C, D, E, F, G, H, I, J));
//= smelt_key_of_no_identity!({ A, B, C, D, E, F, G, H, I, J, K } (A, B, C, D, E, F, G, H, I, J, K));
//= smelt_key_of_no_identity!({ A, B, C, D, E, F, G, H, I, J, K, L } (A, B, C, D, E, F, G, H, I, J, K, L));
// @smelt:end
// @smelt:end
// @smelt:end
// @smelt:item-end
