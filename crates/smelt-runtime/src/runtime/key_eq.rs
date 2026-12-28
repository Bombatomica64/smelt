// SameValueZero and strict equality as traits over typed and erased values.

// The hash side of the key-equality trait is a DEFAULTED method rather than a
// separate `SmeltJsKeyHash` trait: a second trait would have to be threaded
// through every `+ SmeltJsKeyEq` bound codegen appends (see
// `classes::class_impl_generics_text`), and any bound it was missed on would
// fail to type-check. As one defaulted method, every existing bound already
// carries it and an impl that only defines equality stays correct — just
// unindexed, falling back to the linear scan.
// @smelt:item SmeltJsKeyEq when js_keyed
pub trait SmeltJsKeyEq {
    fn same_js_key(&self, other: &Self) -> bool;
    //~ A hash consistent with `same_js_key`: whenever two keys compare equal
    //~ they MUST hash the same, so a hash index can narrow a lookup without
    //~ changing its answer. The converse is not required — a collision only
    //~ costs a `same_js_key` comparison. `None` means the key has no stable
    //~ hashable identity and must keep the linear scan.
    fn js_key_hash(&self) -> Option<u64> { None }
    //~ Opt in only when the integer uniquely identifies a SameValueZero
    //~ class, and extracting it cannot run user code.
    fn js_integer_key(&self) -> Option<i32> { None }
}

// @smelt:if unknown
impl SmeltJsKeyEq for SmeltUnknown {
    fn js_key_hash(&self) -> Option<u64> { smelt_js_member_hash_key(self) }
    fn same_js_key(&self, other: &Self) -> bool { match (self, other) { (SmeltUnknown::Number(left), SmeltUnknown::Number(right)) if left.is_nan() && right.is_nan() => true, (SmeltUnknown::Array(left), SmeltUnknown::Array(right)) => left.id() == right.id(), (SmeltUnknown::Object(left), SmeltUnknown::Object(right)) => left.id == right.id, (SmeltUnknown::Function(left), SmeltUnknown::Function(right)) => smelt_same_erased_function(left, right), (SmeltUnknown::Promise(left), SmeltUnknown::Promise(right)) => left.id == right.id, (SmeltUnknown::String(left), SmeltUnknown::String(right)) => left == right, _ => self == other } }
}

// @smelt:end
impl SmeltJsKeyEq for String { fn same_js_key(&self, other: &Self) -> bool { self == other } fn js_key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(self)) } }
// @smelt:if js_string
impl SmeltJsKeyEq for JsString { fn same_js_key(&self, other: &Self) -> bool { self == other } fn js_key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(self)) } }
// @smelt:end
impl SmeltJsKeyEq for bool { fn same_js_key(&self, other: &Self) -> bool { self == other } fn js_key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(self)) } }
// @smelt:if int32_values
impl SmeltJsKeyEq for i32 { fn same_js_key(&self, other: &Self) -> bool { self == other } fn js_key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(self)) } }
// @smelt:end
impl SmeltJsKeyEq for i64 { fn same_js_key(&self, other: &Self) -> bool { self == other } fn js_key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(self)) } }
impl SmeltJsKeyEq for f64 { /*@if unknown*/fn js_integer_key(&self) -> Option<i32> { self.smelt_integer_key() } /*@end*/fn same_js_key(&self, other: &Self) -> bool { (self.is_nan() && other.is_nan()) || self == other } fn js_key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(&(if self.is_nan() { f64::NAN.to_bits() } else if *self == 0.0 { 0_f64.to_bits() } else { self.to_bits() }))) } }
//~ A record/object used as a collection key compares by JavaScript
//~ reference identity (its stable object `id`), matching `same_js_key`'s
//~ object arm on the erased value. This lets a `Set`/`Map`/cache keyed by
//~ a concrete `SmeltRecord` resolve `SmeltJsKeyEq` without erasing to
//~ `SmeltUnknown`.
impl<K, V> SmeltJsKeyEq for SmeltRecord<K, V> { fn same_js_key(&self, other: &Self) -> bool { self.id == other.id } fn js_key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(&self.id)) } }
// @smelt:if function_identity
//~ A typed function (`Rc<dyn Fn(..)>`) used as a collection key is the
//~ JavaScript function it denotes: an adapter of it (a throwing closure
//~ stored at a non-throwing key type) is the same key. The hash is the
//~ canonical identity, minted on first use so it never changes after.
impl<F: ?Sized + 'static> SmeltJsKeyEq for ::std::rc::Rc<F> { fn same_js_key(&self, other: &Self) -> bool { smelt_same_function_identity(self, other) } fn js_key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(&smelt_canonical_function_identity(self).key())) } }

// @smelt:end
// @smelt:if unknown
//~ The fourth equality kind: JavaScript strict equality (`===`/`!==`).
//~ Distinct from the other three — objects/arrays/functions compare by
//~ REFERENCE identity (id/ptr), primitives by value, and `NaN !== NaN`
//~ (unlike `same_js_key`'s SameValueZero and `Object.is`'s SameValue, which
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
//~ (`same_js_key`) except that `+0` and `-0` differ. Reference values compare
//~ by identity, `NaN` equals `NaN`.
/// `Object.is(left, right)` in JavaScript.
#[allow(dead_code)]
fn smelt_js_same_value(left: &SmeltUnknown, right: &SmeltUnknown) -> bool {
    match (left, right) {
        (SmeltUnknown::Number(left), SmeltUnknown::Number(right)) if *left == 0.0 && *right == 0.0 => left.is_sign_negative() == right.is_sign_negative(),
        _ => left.same_js_key(right),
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
// @smelt:item impl_SmeltJsKeyEq_for_SmeltList when unknown & smelt_list
impl<T> SmeltJsKeyEq for SmeltList<T> { fn same_js_key(&self, other: &Self) -> bool { self.id() == other.id() } fn js_key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(&self.id())) } }
// @smelt:item-end

// A key that may be absent (`Map<Row | undefined, V>`, `dict[float | None, V]`):
// an absence is one key, and a present value is a key by its own rule.
// @smelt:item impl_SmeltJsKeyEq_for_Option when js_keyed & optional_keys
impl<T: SmeltJsKeyEq> SmeltJsKeyEq for Option<T> {
    fn same_js_key(&self, other: &Self) -> bool { match (self, other) { (Some(left), Some(right)) => left.same_js_key(right), (None, None) => true, _ => false } }
    fn js_key_hash(&self) -> Option<u64> { self.as_ref().map_or_else(|| Some(smelt_js_hash_one(&0_u8)), SmeltJsKeyEq::js_key_hash) }
}
// @smelt:item-end

// @smelt:item smelt_py_tuple_member_hash when py_unhashable & js_keyed & unknown
/// The hash of a typed tuple whose items have `hashes`, by the rule of
/// `smelt_member_hash_key`.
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

// A Python tuple that is no `SmeltRecord` key (it holds a `float`, a union or an
// `Any`) keys a `SmeltJsMap` by the rule it is a set member by.
// @smelt:item impl_SmeltJsKeyEq_for_tuples when unknown & js_keyed & py_tuple_keys
macro_rules! smelt_tuple_js_key {
    ($($name:ident),+) => {
        impl<$($name: IntoSmeltUnknown + Clone),+> SmeltJsKeyEq for ($($name,)+) {
            fn same_js_key(&self, other: &Self) -> bool { self.smelt_same_member(other) }
            // @smelt:if py_unhashable
            fn js_key_hash(&self) -> Option<u64> { self.py_key_hash() }
            // @smelt:else
//=             fn js_key_hash(&self) -> Option<u64> { self.smelt_member_hash_key() }
            // @smelt:end
        }
    };
}
impl SmeltJsKeyEq for [(); 0] {
    fn same_js_key(&self, _other: &Self) -> bool { true }
    fn js_key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(&0_u8)) }
}
smelt_tuple_js_key!(A);
smelt_tuple_js_key!(A, B);
// @smelt:if wide_tuple
smelt_tuple_js_key!(A, B, C);
smelt_tuple_js_key!(A, B, C, D);
smelt_tuple_js_key!(A, B, C, D, E);
smelt_tuple_js_key!(A, B, C, D, E, F);
smelt_tuple_js_key!(A, B, C, D, E, F, G);
smelt_tuple_js_key!(A, B, C, D, E, F, G, H);
smelt_tuple_js_key!(A, B, C, D, E, F, G, H, I);
smelt_tuple_js_key!(A, B, C, D, E, F, G, H, I, J);
smelt_tuple_js_key!(A, B, C, D, E, F, G, H, I, J, K);
smelt_tuple_js_key!(A, B, C, D, E, F, G, H, I, J, K, L);
// @smelt:end
// @smelt:item-end
