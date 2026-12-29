// A Python `frozenset`: a set nothing writes to, and so one that has a hash.
//
// It holds the set a display or a call builds, so that an operation the two share
// (a loop, `len`, `in`, `<=`) reads that set and copies nothing. What gives a
// frozen set, as `f | s`, builds a new one.

// @smelt:item SmeltPyFrozenSet when py_frozen_set
/// A Python `frozenset`, whose members the set `S` holds.
#[allow(dead_code)]
struct SmeltPyFrozenSet<S> {
    members: S,
}

/// The sets a frozen one can hold.
trait SmeltPyFrozenMembers: Clone {
    fn same_members(&self, other: &Self) -> bool;
    //~ The hash of the members, whatever their order.
    fn members_hash(&self) -> u64;
}
// @smelt:if prim_set
impl<T: Clone + Eq + ::std::hash::Hash> SmeltPyFrozenMembers for SmeltPrimSet<T> {
    fn same_members(&self, other: &Self) -> bool { self == other }
    fn members_hash(&self) -> u64 {
        self.iter().map(|member| ::std::hash::BuildHasher::hash_one(&::std::hash::BuildHasherDefault::<::std::hash::DefaultHasher>::default(), member)).fold(0, u64::wrapping_add)
    }
}
// @smelt:end
// @smelt:if js_keyed
//~ A member with no hash of its own counts as none does: `==` tells the two apart.
impl<T: SmeltJsMember> SmeltPyFrozenMembers for SmeltJsSet<T> {
    fn same_members(&self, other: &Self) -> bool { self.len() == other.len() && self.is_subset(other) }
    fn members_hash(&self) -> u64 { self.iter().filter_map(|member| member.js_member_hash_key()).fold(0, u64::wrapping_add) }
}
// @smelt:end

impl<S: Clone> Clone for SmeltPyFrozenSet<S> { fn clone(&self) -> Self { Self { members: self.members.clone() } } }
impl<S: ::std::fmt::Debug> ::std::fmt::Debug for SmeltPyFrozenSet<S> { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { self.members.fmt(formatter) } }
impl<S: Default> Default for SmeltPyFrozenSet<S> { fn default() -> Self { Self { members: S::default() } } }
impl<S: SmeltPyFrozenMembers> PartialEq for SmeltPyFrozenSet<S> { fn eq(&self, other: &Self) -> bool { self.members.same_members(&other.members) } }
impl<S: SmeltPyFrozenMembers> Eq for SmeltPyFrozenSet<S> {}
impl<S: SmeltPyFrozenMembers> ::std::hash::Hash for SmeltPyFrozenSet<S> { fn hash<H: ::std::hash::Hasher>(&self, state: &mut H) { state.write_u64(self.members.members_hash()); } }

#[allow(dead_code)]
impl<S: Clone> SmeltPyFrozenSet<S> {
    //~ The frozen set of `members`, a set only this one holds.
    const fn new(members: S) -> Self { Self { members } }
    //~ The members as the set an operation reads.
    fn items(&self) -> S { self.members.clone() }
}

// @smelt:if js_keyed
//~ A key of `dict[frozenset[str], V]`: the same members.
impl<S: SmeltPyFrozenMembers> SmeltJsKeyEq for SmeltPyFrozenSet<S> {
    fn same_js_key(&self, other: &Self) -> bool { self == other }
    fn js_key_hash(&self) -> Option<u64> { Some(self.members.members_hash()) }
}
// @smelt:end

// @smelt:if unknown
//~ Erased as a set is. A member of `set[frozenset[str]]` is the same when its
//~ members are.
impl<S: IntoSmeltUnknown + SmeltPyFrozenMembers> IntoSmeltUnknown for SmeltPyFrozenSet<S> {
    fn into_smelt_unknown(self) -> SmeltUnknown { self.members.into_smelt_unknown() }
    fn smelt_same_member(&self, other: &Self) -> bool { self == other }
    fn smelt_member_hash_key(&self) -> Option<u64> { Some(self.members.members_hash()) }
}
impl<S: SmeltFromUnknown + Clone + 'static> SmeltFromUnknown for SmeltPyFrozenSet<S> {
    fn smelt_from_unknown(value: SmeltUnknown) -> Self {
        /*@if py_value*/let value = match smelt_py_carried::<Self>(value) { Ok(carried) => return carried, Err(other) => other }; /*@end*/Self::new(S::smelt_from_unknown(value))
    }
}
// @smelt:else
// @smelt:if js_keyed
//= impl<S: SmeltPyFrozenMembers> SmeltJsMember for SmeltPyFrozenSet<S> {
//=     fn js_same_member(&self, other: &Self) -> bool { self == other }
//=     fn js_member_hash_key(&self) -> Option<u64> { Some(self.members.members_hash()) }
//= }
// @smelt:end
// @smelt:end

impl<S: SmeltPyRepr> SmeltPyRepr for SmeltPyFrozenSet<S> { fn py_repr(&self) -> String { smelt_py_frozen_repr(&self.members.py_repr()) } }

/// The `repr` of the frozen set whose members a set shows as `members`.
fn smelt_py_frozen_repr(members: &str) -> String { if members == "set()" { "frozenset()".to_owned() } else { format!("frozenset({members})") } }

// @smelt:if py_value
impl<S: SmeltPyTyped + SmeltPyFrozenMembers> SmeltPyTyped for SmeltPyFrozenSet<S> {
    // @smelt:if py_value_ops
    fn smelt_len(&self) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> { self.members.smelt_len() }
    // @smelt:end
    fn is_builtin(&self, builtin: SmeltPyBuiltin) -> bool { matches!(builtin, SmeltPyBuiltin::FrozenSet) }
    fn py_type_name() -> &'static str { "frozenset" }
    fn into_py_value(self) -> SmeltPyValue { SmeltPyValue::container(SmeltPyContainer {
            value: self,
            name: "frozenset",
            parts: |frozen| frozen.items().into_py_value().parts().unwrap_or(SmeltPyParts::Set(Vec::new())),
            shown: Some(|frozen| smelt_py_frozen_repr(&frozen.items().into_py_value().py_repr())),
            identity: |frozen| match frozen.items().into_py_value() { SmeltPyValue::Object(members) => members.identity(), _ => None },
            // @smelt:if py_value_ops
            change: None,
            // @smelt:end
            // @smelt:if py_value_methods
            methods: Some(smelt_py_frozen_method),
            // @smelt:end
            // @smelt:if py_wide
            wide: None,
            // @smelt:end
        })
    }
    fn from_py_value(value: &SmeltPyValue) -> Option<Self> {
        value.stored_as().or_else(|| match value.parts()? { SmeltPyParts::Set(items) if value.is_frozen_set() => S::from_py_value(&smelt_py_set_of(items)).map(Self::new), _ => None })
    }
    fn from_py_key(value: &SmeltPyValue) -> Option<Self> {
        value.stored_as().or_else(|| match value.parts()? { SmeltPyParts::Set(items) if value.is_frozen_set() => S::from_py_key(&smelt_py_set_of(items)).map(Self::new), _ => None })
    }
}

/// The set of `members`, values of no static type.
fn smelt_py_set_of(members: Vec<SmeltPyValue>) -> SmeltPyValue { members.into_iter().collect::<SmeltPrimSet<SmeltPyValue>>().into_py_value() }

/// The frozen set of the members of `value`, a set; any other value as it is.
fn smelt_py_frozen(value: SmeltPyValue) -> SmeltPyValue {
    match value.parts() {
        Some(SmeltPyParts::Set(items)) => SmeltPyFrozenSet::new(items.into_iter().collect::<SmeltPrimSet<SmeltPyValue>>()).into_py_value(),
        _ => value,
    }
}

// @smelt:if py_value_methods
/// The method `call` of a frozen set: that of the set of its members, where it
/// changes nothing.
fn smelt_py_frozen_method<S: SmeltPyTyped + SmeltPyFrozenMembers>(frozen: &SmeltPyFrozenSet<S>, call: &SmeltPyArguments<'_>) -> SmeltPyAnswer {
    let changes = matches!(call.method, "add" | "discard" | "remove" | "pop" | "clear" | "update") || call.method.ends_with("_update");
    match frozen.items().into_py_value() {
        SmeltPyValue::Object(members) if !changes => Ok(members.object_method(call)?.map(smelt_py_frozen)),
        _ => Ok(None),
    }
}
// @smelt:end
// @smelt:if py_hash_value
/// `hash(f)` of a frozen set whose members have `hashes`, as `CPython`'s
/// `frozenset_hash` mixes them.
fn smelt_py_hash_frozen(hashes: &[SmeltPyInt]) -> SmeltPyInt {
    let shuffled = |hash: u64| ((hash ^ 0x055B_4DB3) ^ (hash << 16)).wrapping_mul(3_644_798_167);
    let mixed = hashes.iter().fold(0, |state, hash| state ^ shuffled(hash.to_i64_saturating().cast_unsigned()));
    let counted = mixed ^ u64::try_from(hashes.len()).unwrap_or_default().wrapping_add(1).wrapping_mul(1_927_868_237);
    let spread = counted ^ (counted >> 11) ^ (counted >> 25);
    match spread.wrapping_mul(69_069).wrapping_add(907_133_923) {
        u64::MAX => SmeltPyInt::Small(590_923_713),
        hash => smelt_py_hash_value(hash.cast_signed()),
    }
}
// @smelt:end
// @smelt:end

// @smelt:item-end
