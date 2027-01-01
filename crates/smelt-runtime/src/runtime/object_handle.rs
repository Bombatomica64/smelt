// What the typed handles on a shared object have in common (`SmeltError`,
// `SmeltAbortSignal`, `SmeltAbortController`).
//
// The type of such a handle says what the declaration promises; the object is the one
// the value is wherever its type is not known, so `===`, `instanceof` and a property
// written on either side agree.

// @smelt:item smelt_object_handle when unknown
/// Makes a struct with one field, `value`, a handle on the object it holds.
#[allow(unused_macros)]
macro_rules! smelt_object_handle {
    ($name:ident) => {
        #[allow(dead_code)]
        impl $name {
            /// The object it is wherever its type is not known.
            pub fn value(&self) -> &SmeltUnknown { &self.value }
            /// The value `?.` reads on: none where the program asserted an absent value to have this type.
            pub fn present(&self) -> Option<&Self> { (!matches!(self.value, SmeltUnknown::Undefined | SmeltUnknown::Null)).then_some(self) }
            /// A property as it is, whatever was written there.
            pub fn property(&self, name: &str) -> SmeltUnknown { smelt_get_unknown_field(&self.value, name) }
            /// `object[name] = value`.
            pub fn set_property(&self, name: &str, value: impl IntoSmeltUnknown) { smelt_index_assign(&mut self.value.clone(), name, value.into_smelt_unknown()); }
            /// What `===` compares: which object it is, and for a value that is none, which value.
            pub fn id(&self) -> usize { match &self.value { SmeltUnknown::Object(object) => object.id, other => other.key_hash().map_or(0, |hash| hash as usize) } }
        }
        //~ What a place of this type holds before its first value is stored. No
        //~ program reads it.
        impl Default for $name { fn default() -> Self { Self { value: SmeltUnknown::Undefined } } }
        //~ What `expect(a).toEqual(b)` asks; `===` compares the objects.
        impl PartialEq for $name { fn eq(&self, other: &Self) -> bool { self.value == other.value } }
        impl ::std::fmt::Debug for $name { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { ::std::fmt::Debug::fmt(&self.value, formatter) } }
        /// `String(object)`.
        impl ::std::fmt::Display for $name { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { formatter.write_str(&smelt_erased_to_js_string(&self.value).to_string()) } }
        smelt_key_by_erasure!($name);
        impl IntoSmeltUnknown for $name { fn into_smelt_unknown(self) -> SmeltUnknown { self.value } }
        impl SmeltFromUnknown for $name { fn smelt_from_unknown(value: SmeltUnknown) -> Self { Self { value } } }
    };
}
// @smelt:item-end
