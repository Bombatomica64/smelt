// Python's immutable containers of any length: `tuple[T, ...]` and
// `frozenset[T]`, each a concrete generic Rust type.
//
// A fixed tuple (`tuple[int, str]`) is a Rust tuple. A tuple whose length the
// type does not say is `SmeltPyTuple<T>`, a shared slice; a frozen set is
// `SmeltPyFrozenSet<T>`, a shared insertion-ordered hash set. Neither can
// change, so a clone shares the contents and nothing needs a `RefCell`.
//
// Both are values: they compare and hash by their items, so each is a set
// member, a dict key and an item of the other. A frozen set's hash does not
// depend on the order its members were added in.
//
// A frozen set iterates and prints in insertion order, as `set` does here.
// `CPython` uses the order of its hash table, which for `str` members changes
// from one run to the next.

// @smelt:item SmeltPyTuple when py_tuple
/// Python's `tuple[T, ...]`: an immutable sequence of any length.
#[allow(dead_code)]
struct SmeltPyTuple<T> {
    items: ::std::rc::Rc<[T]>,
}

impl<T> Clone for SmeltPyTuple<T> { fn clone(&self) -> Self { Self { items: ::std::rc::Rc::clone(&self.items) } } }
impl<T: ::std::fmt::Debug> ::std::fmt::Debug for SmeltPyTuple<T> { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { self.items.fmt(formatter) } }
impl<T> Default for SmeltPyTuple<T> { fn default() -> Self { Self { items: ::std::rc::Rc::from(Vec::new()) } } }
impl<T> ::std::iter::FromIterator<T> for SmeltPyTuple<T> { fn from_iter<I: IntoIterator<Item = T>>(items: I) -> Self { Self { items: items.into_iter().collect() } } }
impl<T: PartialEq> PartialEq for SmeltPyTuple<T> { fn eq(&self, other: &Self) -> bool { self.items == other.items } }
impl<T: Eq> Eq for SmeltPyTuple<T> {}
impl<T: ::std::hash::Hash> ::std::hash::Hash for SmeltPyTuple<T> { fn hash<H: ::std::hash::Hasher>(&self, state: &mut H) { self.items.hash(state); } }
//~ `t < u`: the first two items that differ decide, then the lengths.
impl<T: PartialOrd> PartialOrd for SmeltPyTuple<T> { fn partial_cmp(&self, other: &Self) -> Option<::std::cmp::Ordering> { self.items.partial_cmp(&other.items) } }
impl<T: Ord> Ord for SmeltPyTuple<T> { fn cmp(&self, other: &Self) -> ::std::cmp::Ordering { self.items.cmp(&other.items) } }

#[allow(dead_code)]
impl<T: Clone> SmeltPyTuple<T> {
    //~ `tuple(iterable)`.
    fn new(items: SmeltList<T>) -> Self { items.into_vec().into_iter().collect() }
    //~ `len(t)`.
    fn len(&self) -> i64 { i64::try_from(self.items.len()).unwrap_or(i64::MAX) }
    //~ `t[i]`, a negative `i` counting from the end.
    fn get(&self, index: i64) -> Result<T, Box<dyn ::std::error::Error>> {
        let at = if index < 0 { index.saturating_add(self.len()) } else { index };
        usize::try_from(at).ok().and_then(|at| self.items.get(at)).cloned().ok_or_else(|| smelt_py_index_error("tuple index out of range"))
    }
    //~ `t[start:end:step]`; a zero step raises `ValueError`.
    fn slice(&self, start: Option<i64>, end: Option<i64>, step: Option<i64>) -> Result<Self, Box<dyn ::std::error::Error>> {
        let positions = smelt_py_slice_positions(self.items.len(), start, end, step.unwrap_or(1))?;
        Ok(positions.into_iter().filter_map(|at| self.items.get(at).cloned()).collect())
    }
    //~ Item `index` of `t` in `a, b = t`, where `t` must have as many items as targets.
    fn unpacked(&self, index: i64, targets: i64) -> Result<T, Box<dyn ::std::error::Error>> {
        let problem = match self.len().cmp(&targets) {
            ::std::cmp::Ordering::Equal => return self.get(index),
            ::std::cmp::Ordering::Less => "not enough",
            ::std::cmp::Ordering::Greater => "too many",
        };
        Err(smelt_py_value_error(&format!("{problem} values to unpack (expected {targets}, got {})", self.len())))
    }
    //~ `t + u`.
    fn plus(&self, other: &Self) -> Self { self.items.iter().chain(other.items.iter()).cloned().collect() }
    //~ `t * n`: empty for a count below one.
    fn repeat(&self, times: i64) -> Self { ::std::iter::repeat_n(&self.items, usize::try_from(times).unwrap_or(0)).flat_map(|items| items.iter().cloned()).collect() }
    //~ The items as a new list, which a `for` loop walks.
    fn items(&self) -> SmeltList<T> { SmeltList::new(self.items.to_vec()) }
}

#[allow(dead_code)]
impl<T: PartialEq> SmeltPyTuple<T> {
    //~ `x in t`.
    fn contains(&self, item: &T) -> bool { self.items.contains(item) }
    //~ `t.count(x)`.
    fn count(&self, item: &T) -> SmeltPyInt { SmeltPyInt::from(self.items.iter().filter(|candidate| *candidate == item).count()) }
    //~ `t.index(x)`: the first position holding `x`.
    fn index(&self, item: &T) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> {
        self.items.iter().position(|candidate| candidate == item).map(SmeltPyInt::from).ok_or_else(|| smelt_py_value_error("tuple.index(x): x not in tuple"))
    }
    //~ `t == u`.
    fn equals(&self, other: &Self) -> bool { self == other }
}

impl<T: SmeltPyRepr> SmeltPyRepr for SmeltPyTuple<T> {
    fn py_repr(&self) -> String {
        let items = smelt_py_repr_items(self.items.iter());
        if self.items.len() == 1 { format!("({items},)") } else { format!("({items})") }
    }
}
impl<T: SmeltPyJson> SmeltPyJson for SmeltPyTuple<T> { fn py_json(&self, out: &mut String) { smelt_py_json_items(self.items.iter(), out); } }

// @smelt:if unknown
//~ JavaScript reads it as an array. As a set member or a dict key it is its
//~ items, each by its own rule, as a fixed tuple is.
impl<T: IntoSmeltUnknown + Clone> IntoSmeltUnknown for SmeltPyTuple<T> {
    fn into_smelt_unknown(self) -> SmeltUnknown { self.items().into_smelt_unknown() }
    fn smelt_same_member(&self, other: &Self) -> bool {
        self.items.len() == other.items.len() && self.items.iter().zip(other.items.iter()).all(|(left, right)| left.smelt_same_member(right))
    }
    fn smelt_member_hash_key(&self) -> Option<u64> {
        self.items.iter().map(T::smelt_member_hash_key).collect::<Option<Vec<u64>>>().map(|keys| smelt_js_hash_one(&keys))
    }
}
// @smelt:end
// @smelt:if unknown & js_keyed
//~ A tuple that is no `SmeltRecord` key keys a `SmeltJsMap` as a fixed one does.
impl<T: IntoSmeltUnknown + Clone> SmeltJsKeyEq for SmeltPyTuple<T> {
    fn same_js_key(&self, other: &Self) -> bool { self.smelt_same_member(other) }
    fn js_key_hash(&self) -> Option<u64> { self.smelt_member_hash_key() }
}
// @smelt:end
// @smelt:if record
//~ A dict's key: its items' own key hashes, in order.
impl<T: SmeltPropertyKey> SmeltPropertyKey for SmeltPyTuple<T> {
    fn smelt_array_index(&self) -> Option<u32> { None }
    fn smelt_key_hash(&self) -> u64 {
        let bytes = self.items.iter().flat_map(|item| item.smelt_key_hash().to_le_bytes()).collect::<Vec<u8>>();
        smelt_field_hash_bytes(&bytes)
    }
    fn smelt_key_fingerprint(&self) -> u32 { self.items.iter().fold(0, |print, item| print.rotate_left(7) ^ item.smelt_key_fingerprint()) }
    fn smelt_is_internal_key(&self) -> bool { false }
}
// @smelt:end

// @smelt:item-end

// @smelt:item SmeltPyFrozenSet when py_frozenset
/// Python's `frozenset[T]`: an immutable set, in insertion order.
#[allow(dead_code)]
struct SmeltPyFrozenSet<T> {
    members: ::std::rc::Rc<::indexmap::IndexSet<SmeltPyMember<T>>>,
}

/// A value with Python's hash, which is what a frozen set may hold.
//~ Rust's own `Eq + Hash` is missing for a `float`, and so for a tuple of them.
trait SmeltPyHashable {
    //~ Whether both are one member: `==`, except that a NaN is itself.
    fn py_same(&self, other: &Self) -> bool;
    //~ Two values that are one member write the same.
    fn py_hash<H: ::std::hash::Hasher>(&self, state: &mut H);
}

/// A member under Python's equality and hash.
#[derive(Clone)]
struct SmeltPyMember<T>(T);
impl<T: SmeltPyHashable> PartialEq for SmeltPyMember<T> { fn eq(&self, other: &Self) -> bool { self.0.py_same(&other.0) } }
impl<T: SmeltPyHashable> Eq for SmeltPyMember<T> {}
impl<T: SmeltPyHashable> ::std::hash::Hash for SmeltPyMember<T> { fn hash<H: ::std::hash::Hasher>(&self, state: &mut H) { self.0.py_hash(state); } }

// @smelt:if unknown
//~ Every type of a program with erased values says itself when two of its values
//~ are one set member: a class, a union and a type parameter too.
impl<T: IntoSmeltUnknown + Clone> SmeltPyHashable for T {
    fn py_same(&self, other: &Self) -> bool { self.smelt_same_member(other) }
    fn py_hash<H: ::std::hash::Hasher>(&self, state: &mut H) {
        if let Some(key) = self.smelt_member_hash_key() { state.write_u64(key); }
    }
}
// @smelt:else
//= macro_rules! smelt_py_hashable_by_value {
//=     ($($name:ty),+) => {
//=         $(impl SmeltPyHashable for $name {
//=             fn py_same(&self, other: &Self) -> bool { self == other }
//=             fn py_hash<H: ::std::hash::Hasher>(&self, state: &mut H) { ::std::hash::Hash::hash(self, state); }
//=         })+
//=     };
//= }
//= smelt_py_hashable_by_value!(bool, i64, SmeltPyInt, String, ());
//= impl SmeltPyHashable for f64 {
//=     fn py_same(&self, other: &Self) -> bool { self == other || (self.is_nan() && other.is_nan()) }
    //~ `-0.0` equals `0.0`, and every NaN is one member.
//=     fn py_hash<H: ::std::hash::Hasher>(&self, state: &mut H) {
//=         let bits = if self.is_nan() { Self::NAN.to_bits() } else { (self + 0.0).to_bits() };
//=         state.write_u64(bits);
//=     }
//= }
//= impl<T: SmeltPyHashable> SmeltPyHashable for Option<T> {
//=     fn py_same(&self, other: &Self) -> bool {
//=         match (self, other) { (Some(left), Some(right)) => left.py_same(right), (None, None) => true, _ => false }
//=     }
//=     fn py_hash<H: ::std::hash::Hasher>(&self, state: &mut H) {
//=         state.write_u8(u8::from(self.is_some()));
//=         if let Some(value) = self { value.py_hash(state); }
//=     }
//= }
//= macro_rules! smelt_py_hashable_tuple {
//=     ($($name:ident $index:tt),+) => {
//=         impl<$($name: SmeltPyHashable),+> SmeltPyHashable for ($($name,)+) {
//=             fn py_same(&self, other: &Self) -> bool { $(self.$index.py_same(&other.$index))&&+ }
//=             fn py_hash<H: ::std::hash::Hasher>(&self, state: &mut H) { $(self.$index.py_hash(state);)+ }
//=         }
//=     };
//= }
//= smelt_py_hashable_tuple!(A 0);
//= smelt_py_hashable_tuple!(A 0, B 1);
// @smelt:if wide_tuple
//= smelt_py_hashable_tuple!(A 0, B 1, C 2);
//= smelt_py_hashable_tuple!(A 0, B 1, C 2, D 3);
//= smelt_py_hashable_tuple!(A 0, B 1, C 2, D 3, E 4);
//= smelt_py_hashable_tuple!(A 0, B 1, C 2, D 3, E 4, F 5);
//= smelt_py_hashable_tuple!(A 0, B 1, C 2, D 3, E 4, F 5, G 6);
//= smelt_py_hashable_tuple!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, I 7);
//= smelt_py_hashable_tuple!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, I 7, J 8);
//= smelt_py_hashable_tuple!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, I 7, J 8, K 9);
//= smelt_py_hashable_tuple!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, I 7, J 8, K 9, L 10);
//= smelt_py_hashable_tuple!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, I 7, J 8, K 9, L 10, M 11);
// @smelt:end
// @smelt:if py_tuple
//= impl<T: SmeltPyHashable> SmeltPyHashable for SmeltPyTuple<T> {
//=     fn py_same(&self, other: &Self) -> bool { self.items.len() == other.items.len() && self.items.iter().zip(other.items.iter()).all(|(left, right)| left.py_same(right)) }
//=     fn py_hash<H: ::std::hash::Hasher>(&self, state: &mut H) {
//=         state.write_usize(self.items.len());
//=         for item in self.items.iter() { item.py_hash(state); }
//=     }
//= }
// @smelt:end
// @smelt:if py_value
//= impl SmeltPyHashable for SmeltPyValue {
//=     fn py_same(&self, other: &Self) -> bool { self.is_same_key(other) }
//=     fn py_hash<H: ::std::hash::Hasher>(&self, state: &mut H) { ::std::hash::Hash::hash(self, state); }
//= }
// @smelt:end
//= impl<T: SmeltPyHashable> SmeltPyHashable for SmeltPyFrozenSet<T> {
//=     fn py_same(&self, other: &Self) -> bool { self == other }
//=     fn py_hash<H: ::std::hash::Hasher>(&self, state: &mut H) { ::std::hash::Hash::hash(self, state); }
//= }
// @smelt:end

impl<T> Clone for SmeltPyFrozenSet<T> { fn clone(&self) -> Self { Self { members: ::std::rc::Rc::clone(&self.members) } } }
impl<T: ::std::fmt::Debug> ::std::fmt::Debug for SmeltPyFrozenSet<T> { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { formatter.debug_set().entries(self.members.iter().map(|member| &member.0)).finish() } }
impl<T> Default for SmeltPyFrozenSet<T> { fn default() -> Self { Self { members: ::std::rc::Rc::new(::indexmap::IndexSet::new()) } } }
impl<T: SmeltPyHashable> ::std::iter::FromIterator<T> for SmeltPyFrozenSet<T> { fn from_iter<I: IntoIterator<Item = T>>(items: I) -> Self { Self { members: ::std::rc::Rc::new(items.into_iter().map(SmeltPyMember).collect()) } } }
impl<T: SmeltPyHashable> PartialEq for SmeltPyFrozenSet<T> { fn eq(&self, other: &Self) -> bool { ::std::rc::Rc::ptr_eq(&self.members, &other.members) || self.members == other.members } }
impl<T: SmeltPyHashable> Eq for SmeltPyFrozenSet<T> {}
//~ `s < t` is a proper subset; of two sets neither inside the other, none is.
impl<T: SmeltPyHashable> PartialOrd for SmeltPyFrozenSet<T> {
    fn partial_cmp(&self, other: &Self) -> Option<::std::cmp::Ordering> {
        let order = self.members.len().cmp(&other.members.len());
        let holds = match order {
            ::std::cmp::Ordering::Less => self.members.is_subset(&other.members),
            ::std::cmp::Ordering::Equal => self == other,
            ::std::cmp::Ordering::Greater => other.members.is_subset(&self.members),
        };
        holds.then_some(order)
    }
}
impl<T: SmeltPyHashable> ::std::hash::Hash for SmeltPyFrozenSet<T> {
    //~ The sum of the members' hashes: equal sets in any order hash alike.
    fn hash<H: ::std::hash::Hasher>(&self, state: &mut H) {
        let sum = self.members.iter().fold(0_u64, |sum, member| {
            let mut hasher = ::std::collections::hash_map::DefaultHasher::new();
            member.0.py_hash(&mut hasher);
            sum.wrapping_add(::std::hash::Hasher::finish(&hasher))
        });
        state.write_u64(sum);
    }
}

#[allow(dead_code)]
impl<T: SmeltPyHashable + Clone> SmeltPyFrozenSet<T> {
    //~ `frozenset(iterable)`.
    fn new(items: SmeltList<T>) -> Self { items.into_vec().into_iter().collect() }
    //~ `len(s)`.
    fn len(&self) -> i64 { i64::try_from(self.members.len()).unwrap_or(i64::MAX) }
    //~ `x in s`.
    fn contains(&self, item: &T) -> bool { self.members.contains(&SmeltPyMember(item.clone())) }
    //~ The members as a new list, which a `for` loop walks.
    fn items(&self) -> SmeltList<T> { SmeltList::new(self.members.iter().map(|member| member.0.clone()).collect()) }
    //~ `s == t`; a `set` operand is frozen first.
    fn equals(&self, other: &Self) -> bool { self == other }
    //~ `s.isdisjoint(t)`.
    fn is_disjoint(&self, other: &Self) -> bool { self.members.is_disjoint(&other.members) }
    //~ `s | t`, `s & t`, `s - t`, `s ^ t`.
    fn union(&self, other: &Self) -> Self { Self::of(self.members.union(&other.members)) }
    fn intersection(&self, other: &Self) -> Self { Self::of(self.members.intersection(&other.members)) }
    fn difference(&self, other: &Self) -> Self { Self::of(self.members.difference(&other.members)) }
    fn symmetric_difference(&self, other: &Self) -> Self { Self::of(self.members.symmetric_difference(&other.members)) }
    //~ A frozen set of the members an operator picked.
    fn of<'a>(members: impl Iterator<Item = &'a SmeltPyMember<T>>) -> Self where T: 'a { Self { members: ::std::rc::Rc::new(members.cloned().collect()) } }
}

// @smelt:if record
//~ A dict's key: the hash that no order of its members changes.
impl<T: SmeltPyHashable> SmeltPropertyKey for SmeltPyFrozenSet<T> {
    fn smelt_array_index(&self) -> Option<u32> { None }
    fn smelt_key_hash(&self) -> u64 {
        let mut hasher = ::std::collections::hash_map::DefaultHasher::new();
        ::std::hash::Hash::hash(self, &mut hasher);
        ::std::hash::Hasher::finish(&hasher)
    }
    fn smelt_key_fingerprint(&self) -> u32 { smelt_field_fingerprint(&self.smelt_key_hash().to_le_bytes()) }
    fn smelt_is_internal_key(&self) -> bool { false }
}
// @smelt:end

impl<T: SmeltPyRepr> SmeltPyRepr for SmeltPyFrozenSet<T> {
    fn py_repr(&self) -> String {
        if self.members.is_empty() { "frozenset()".to_owned() } else { format!("frozenset({{{}}})", smelt_py_repr_items(self.members.iter().map(|member| &member.0))) }
    }
}

// @smelt:if unknown
//~ JavaScript reads it as the `Set` it is there; as a member it is its members.
impl<T: IntoSmeltUnknown + Clone> IntoSmeltUnknown for SmeltPyFrozenSet<T> {
    fn into_smelt_unknown(self) -> SmeltUnknown {
        let members = self.members.iter().map(|member| member.0.clone().into_smelt_unknown()).collect::<Vec<_>>();
        let object = Vec::from([("__smelt_set".to_owned(), SmeltUnknown::Array(SmeltArray::with_id(smelt_next_object_id(), members)))]);
        SmeltUnknown::Object(SmeltObject::with_id(smelt_next_object_id(), object))
    }
    fn smelt_same_member(&self, other: &Self) -> bool { self == other }
    fn smelt_member_hash_key(&self) -> Option<u64> { Some(smelt_js_hash_one(self)) }
}
// @smelt:end

// @smelt:item-end
