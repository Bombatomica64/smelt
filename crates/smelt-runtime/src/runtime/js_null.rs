// JavaScript's bare `null` as a Rust value.

// @smelt:item JsNull when js_null
//~ The one value of a TypeScript value typed exactly `null`.
//~
//~ Its sibling, a value typed exactly `undefined` (or `void`), is Rust `()`.
//~ The two need distinct Rust types because a value of either carries no
//~ information at runtime, yet a program observes which one it holds
//~ (`console.log`, `String(x)`, `===`, `typeof`, `JSON.stringify`). A
//~ monomorphic site reads the answer from the static type; a generic body
//~ instantiated at either one can only read it from the Rust type, through
//~ its trait impls (`SmeltInspect`'s lives with the inspect runtime) and
//~ `()`'s.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct JsNull;

// @smelt:item-end

// @smelt:item impl_IntoSmeltUnknown_for_JsNull when js_null & unknown
impl SmeltKey for JsNull {
    fn same_key(&self, _other: &Self) -> bool { true }
    fn key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(self)) }
}
impl IntoSmeltUnknown for JsNull {
    fn into_smelt_unknown(self) -> SmeltUnknown {
        SmeltUnknown::Null
    }
// @smelt:if nullish_test
    fn smelt_is_nullish(&self) -> bool { true }
// @smelt:end
// @smelt:if null_test
    fn smelt_is_null(&self) -> bool { true }
// @smelt:end
// @smelt:if json_typed
    fn smelt_json_write(&self, _key: SmeltJsonKey<'_>, out: &mut String) -> Result<bool, &'static str> {
        out.push_str("null");
        Ok(true)
    }
// @smelt:end
}

//~ A value un-erased at the bare `null` type was `null`: the static type is
//~ the proof, as it is for `()`.
impl SmeltFromUnknown for JsNull {
    // @smelt:if list_links
    const LIST_ITEM_KIND: &'static str = "null";
    // @smelt:end
    // @smelt:if strays
    const TAKES_NULL: bool = true;
    // @smelt:end
    fn smelt_from_unknown(_value: SmeltUnknown) -> Self {
        Self
    }
}

// @smelt:item-end

// @smelt:item impl_SmeltCcTrace_for_JsNull when cycle_collection & js_null
impl SmeltCcTrace for JsNull { fn smelt_cc_edges(&self, _edges: &mut SmeltCcEdges) {} fn smelt_cc_has_edges(&self) -> bool { false } }

// @smelt:item-end
