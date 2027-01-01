//~ A union of string literals that is a Rust enum. The generated crate declares the
//~ enum, and this macro gives it what every value of the program can do. As a value it
//~ is its text: that is what `typeof`, `JSON.stringify`, `console.log` and an erased
//~ slot see of it.

// @smelt:item smelt_variants when variants
/// Makes an enum the text of each of its arms.
macro_rules! smelt_variants {
    ($name:ident { $first:ident = $first_text:tt $(, $arm:ident = $text:tt)* }) => {
        #[allow(dead_code)]
        impl $name {
            /// Its text.
            pub const fn as_str(self) -> &'static str {
                match self { Self::$first => $first_text, $(Self::$arm => $text),* }
            }
            /// Whether that is the empty text.
            pub const fn is_empty(self) -> bool { self.as_str().is_empty() }
            // @smelt:if js_string
            /// Its text, as the program holds one.
            fn text(self) -> JsString {
                match self { Self::$first => smelt_text!($first_text).clone(), $(Self::$arm => smelt_text!($text).clone()),* }
            }
            // @smelt:end
            /// The one with this text. A test of the program found it to be one of them.
            fn of_text<T: PartialEq<str> + ?Sized>(text: &T) -> Self {
                if *text == *$first_text { return Self::$first; }
                $(if *text == *$text { return Self::$arm; })*
                unreachable!("a text outside the union")
            }
        }
        impl Default for $name { fn default() -> Self { Self::$first } }
        impl ::std::fmt::Display for $name { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { formatter.write_str(self.as_str()) } }
        // @smelt:if unknown
        impl IntoSmeltUnknown for $name {
            // @smelt:if object_integrity
            fn smelt_integrity_id(&self) -> Option<usize> { None }
            // @smelt:end
            fn into_smelt_unknown(self) -> SmeltUnknown { SmeltUnknown::String(self.text()) }
        }
        impl SmeltFromUnknown for $name {
            // @smelt:if list_links
            const LIST_ITEM_KIND: &'static str = "string";
            // @smelt:end
            fn smelt_from_unknown(value: SmeltUnknown) -> Self { Self::of_text(&<JsString as SmeltFromUnknown>::smelt_from_unknown(value)) }
        }
        impl SmeltJsStrictEq for $name { fn js_strict_eq(&self, other: &Self) -> bool { self == other } }
        // @smelt:end
        // @smelt:if py_repr
        impl SmeltPyRepr for $name {
            fn py_repr(&self) -> String { smelt_py_str_repr(self.as_str()) }
            fn py_str(&self) -> String { self.as_str().to_owned() }
        }
        // @smelt:end
        // @smelt:if py_json_dumps
        impl SmeltPyJson for $name { fn py_json(&self, out: &mut SmeltPyJsonText) { smelt_py_json_string(self.as_str(), out); } }
        // @smelt:end
        // @smelt:if py_value
        impl SmeltPyTyped for $name {
            fn smelt_str(&self) -> String { SmeltPyRepr::py_str(self) }
            fn smelt_repr(&self) -> String { SmeltPyRepr::py_repr(self) }
            fn is_builtin(&self, builtin: SmeltPyBuiltin) -> bool { matches!(builtin, SmeltPyBuiltin::Str) }
            fn py_type_name() -> &'static str { "str" }
            fn into_py_value(self) -> SmeltPyValue { SmeltPyValue::Str(self.as_str().to_owned()) }
            fn from_py_value(value: &SmeltPyValue) -> Option<Self> {
                match <String as SmeltPyTyped>::from_py_value(value)?.as_str() { $first_text => Some(Self::$first), $($text => Some(Self::$arm),)* _ => None }
            }
        }
        // @smelt:end
        // @smelt:if js_keyed
        //~ Its place in the union is no other's, so a set of them is a bitmap.
        impl SmeltKey for $name { const SCANNED: bool = true; fn same_key(&self, other: &Self) -> bool { self == other } fn key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(self)) } fn integer_key(&self) -> Option<i32> { Some(*self as i32) } }
        // @smelt:end
        // @smelt:if symbol
        impl SmeltToPropKey for $name { fn smelt_to_prop_key(&self) -> SmeltPropKey { self.text().smelt_to_prop_key() } }
        // @smelt:end
        // @smelt:if deep_eq
        impl SmeltDeepEq for $name { fn smelt_deep_eq(&self, other: &Self, _seen: &mut SmeltDeepSeen) -> bool { self == other } }
        // @smelt:end
        // @smelt:if cycle_collection
        impl SmeltCcTrace for $name { fn smelt_cc_edges(&self, _edges: &mut SmeltCcEdges) {} fn smelt_cc_has_edges(&self) -> bool { false } }
        // @smelt:end
        // @smelt:if structured_clone_typed
        smelt_clone_by_value!($name);
        // @smelt:end
        // @smelt:if dep_serde_json
        impl serde::Serialize for $name {
            fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error> where S: serde::Serializer { serializer.serialize_str(self.as_str()) }
        }
        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D>(deserializer: D) -> Result<Self, D::Error> where D: serde::Deserializer<'de> {
                match <String as serde::Deserialize>::deserialize(deserializer)?.as_str() {
                    $first_text => Ok(Self::$first),
                    $($text => Ok(Self::$arm),)*
                    other => Err(serde::de::Error::unknown_variant(other, &[$first_text $(, $text)*])),
                }
            }
        }
        // @smelt:end
    };
}
// @smelt:item-end

// @smelt:item smelt_inspect_variants when variants & js_string
/// Prints a union of string literals as its text.
macro_rules! smelt_inspect_variants {
    ($name:ident) => {
        impl SmeltInspect for $name {
            fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, depth: usize) -> String { self.text().smelt_inspect(ctx, depth) }
            fn smelt_console_text(&self) -> String { self.as_str().to_owned() }
        }
    };
}
// @smelt:item-end
