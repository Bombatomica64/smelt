// Behaviour tests for the runtime families.
//
// Each test states a JavaScript fact and runs the real runtime against it, in
// the configuration with every gate on. Included into the flat runtime module, so
// private items are in scope as they are for each other.

/// Builds an erased string.
fn text(value: &str) -> SmeltUnknown {
    SmeltUnknown::String(value.into())
}

/// Builds an erased object from its entries.
fn object(entries: &[(&str, SmeltUnknown)]) -> SmeltObject {
    SmeltObject::new(
        entries
            .iter()
            .map(|(key, value)| ((*key).to_owned(), value.clone()))
            .collect(),
    )
}

/// Compares structurally, as `isEqual`-style code does.
fn structurally_equal(left: &SmeltUnknown, right: &SmeltUnknown) -> bool {
    smelt_unknown_structural_eq(left, right, &mut ::std::collections::HashSet::new())
}

mod list_family {
    use super::*;

    /// JS arrays are references: a mutation through one binding is seen by all.
    #[test]
    fn a_cloned_list_aliases_the_same_array() {
        let list = SmeltList::new(vec![1.0, 2.0]);
        let alias = list.clone();
        alias.borrow_mut().push(3.0);
        assert_eq!(list.to_vec(), vec![1.0, 2.0, 3.0], "the alias wrote to the shared array");
        assert_eq!(list.id(), alias.id(), "an alias is the same object");
    }

    /// `[...a]` is a new array: same contents, its own storage and identity.
    #[test]
    fn a_fresh_copy_is_a_new_array() {
        let list = SmeltList::new(vec![1.0]);
        let copy = list.fresh_copy();
        copy.borrow_mut().push(2.0);
        assert_eq!(list.len(), 1, "writing the copy must not reach the original");
        assert_ne!(list.id(), copy.id(), "a copy is a different object");
    }

    /// A list keeps its storage across the erased boundary: JS has one array.
    #[test]
    fn an_erased_list_aliases_its_array() {
        let list: SmeltList<SmeltUnknown> = SmeltList::new(vec![SmeltUnknown::Number(1.0)]);
        let array = SmeltArray::from(&list);
        array.push(SmeltUnknown::Number(2.0));
        assert_eq!(list.len(), 2, "a write through the erased view reaches the list");
    }

    /// `SmeltPrimSet` iterates in insertion order and a re-add does not move.
    #[test]
    fn a_primitive_set_keeps_insertion_order() {
        let mut set = SmeltPrimSet::new();
        for value in ["b", "a", "b", "c"] {
            set.insert(value.to_owned());
        }
        let members: Vec<_> = set.iter().collect();
        assert_eq!(members, ["b", "a", "c"], "JS `Set` order is insertion order");
        assert!(set.remove(&"a".to_owned()), "a member can be removed");
        assert!(!set.contains(&"a".to_owned()), "and is gone");
    }

    /// A `Set` is a reference value: a handle's clone is the same set (same id,
    /// writes seen through either), and only `fresh_copy`/`collect` make a new
    /// one. The store used to be copy-on-write, so a write through a clone —
    /// how a captured or module-level set is reached — was lost.
    #[test]
    fn a_primitive_set_is_shared_by_its_handles() {
        let mut set: SmeltPrimSet<i64> = [1, 2].into_iter().collect();
        let mut alias = set.clone();
        alias.insert(3);
        assert!(set.contains(&3), "a write through an alias reaches the set");
        assert_eq!(alias.id, set.id, "an alias is the same object");
        let mut copy = set.fresh_copy();
        copy.insert(4);
        set.remove(&1);
        assert!(!set.contains(&4) && copy.contains(&1), "a copy is independent");
        assert_ne!(copy.id, set.id, "a copy is a new object");
        alias.clear();
        assert!(set.is_empty(), "clear empties every handle");
        assert_eq!(copy.iter().collect::<Vec<_>>(), [1, 2, 3, 4]);
    }
}

mod array_family {
    use super::*;

    /// Writing past the end extends the array, as `a[5] = x` does.
    #[test]
    fn set_index_extends_the_array() {
        let array = SmeltArray::new(vec![SmeltUnknown::Number(1.0)]);
        array.set_index(2, SmeltUnknown::Number(3.0));
        assert_eq!(array.len(), 3, "the length follows the highest index");
        assert!(matches!(array.get(1), Some(SmeltUnknown::Undefined)), "a hole reads undefined");
    }

    /// Clones share storage, and a named property is visible through the clone.
    #[test]
    fn a_cloned_array_shares_storage_and_named_properties() {
        let array = SmeltArray::new(Vec::new());
        let alias = array.clone();
        alias.push(SmeltUnknown::Bool(true));
        array.set_named_property("tag".to_owned(), text("x"));
        assert_eq!(array.len(), 1, "the clone pushed to the same array");
        assert!(
            matches!(alias.named_property("tag"), Some(SmeltUnknown::String(tag)) if tag == "x"),
            "named properties live with the array's identity"
        );
    }

    /// `Object.keys(array)` lists indices first, then named keys.
    #[test]
    fn own_keys_lists_indices_then_names() {
        let array = SmeltArray::new(vec![SmeltUnknown::Null, SmeltUnknown::Null]);
        array.set_named_property("extra".to_owned(), SmeltUnknown::Null);
        assert_eq!(array.own_keys(), ["0", "1", "extra"], "indices come before names");
    }
}

mod record_family {
    use super::*;

    /// A store answers a `__smelt` key from its internal-key count: absent
    /// while it holds none, found once inserted (a user key spelled in that
    /// namespace included), absent again after its removal.
    #[test]
    fn internal_key_lookups_follow_the_internal_count() {
        let mut store: SmeltFieldStore<JsString, f64> = SmeltFieldStore::default();
        store.insert(JsString::from("visible"), 1.0);
        assert!(!store.contains_key(JsString::from("__smelt_map").units()), "no internal key stored");
        store.insert(JsString::from("__smeltUser"), 2.0);
        assert_eq!(store.get(JsString::from("__smeltUser").units()), Some(&2.0), "a key in the namespace is found once stored");
        assert_eq!(store.get(JsString::from("visible").units()), Some(&1.0));
        assert_eq!(store.remove(JsString::from("__smeltUser").units()), Some(2.0));
        assert!(!store.contains_key(JsString::from("__smeltUser").units()), "removed again");
    }

    /// An object holding a marker answers marker reads spelled as runtime
    /// text from its fingerprint mask: the held marker is found, an absent
    /// one of the same length is not, a removed one is gone, and ordinary
    /// keys read as before.
    #[test]
    fn object_marker_reads_follow_the_held_markers() {
        let object = SmeltObject::new(vec![("__smelt_call", SmeltUnknown::Number(1.0)), ("index", SmeltUnknown::Number(2.0))]);
        assert!(object.contains_key("__smelt_call"), "the held marker is found");
        assert_eq!(object.get("__smelt_call"), Some(SmeltUnknown::Number(1.0)));
        assert!(!object.contains_key("__smelt_cell"), "a same-length marker is absent");
        assert_eq!(object.get("__smelt_map"), None);
        assert_eq!(object.get("index"), Some(SmeltUnknown::Number(2.0)), "an ordinary key reads as before");
        object.insert("__smelt_map".to_owned(), SmeltUnknown::Bool(true));
        assert_eq!(object.get("__smelt_map"), Some(SmeltUnknown::Bool(true)), "an inserted marker is found");
        object.remove("__smelt_call");
        assert!(!object.contains_key("__smelt_call"), "a removed marker is gone");
        assert!(object.contains_key("__smelt_map"), "the other marker stays");
    }

    /// With internal keys stored, every one of them is still found, a marker
    /// of another fingerprint is absent, and a removal keeps the others found
    /// (its stale mask bit may cost a scan, never a wrong answer). The
    /// markers are the real ones the erased read probes, of one length and
    /// one first character, so only the last unit tells many of them apart.
    #[test]
    fn internal_keys_are_found_through_the_fingerprint_mask() {
        let markers = ["__smelt_map", "__smelt_set", "__smelt_call", "__smelt_class", "__smelt_error", "__smelt_buffer", "__smelt_method:get", "__smelt_proto:get", "__smelt_weakmap", "__smelt_global_object"];
        for (count, stored) in (1..=markers.len()).map(|count| (count, &markers[..count])) {
            let mut store: SmeltFieldStore<JsString, f64> = SmeltFieldStore::default();
            store.insert(JsString::from("index"), 0.0);
            for (value, marker) in (0u8..).zip(stored) { store.insert(JsString::from(*marker), f64::from(value)); }
            for (value, marker) in (0u8..).zip(&markers) {
                let expected = (usize::from(value) < count).then_some(f64::from(value));
                assert_eq!(store.get(JsString::from(*marker).units()).copied(), expected, "{marker} with the first {count} markers stored");
            }
            store.remove(JsString::from(stored[0]).units());
            assert!(!store.contains_key(JsString::from(stored[0]).units()), "{} removed", stored[0]);
            for marker in &stored[1..] { assert!(store.contains_key(JsString::from(*marker).units()), "{marker} survives a removal"); }
        }
        // The mask keys on the marker print, not the entry fingerprint: since
        // #650 a code-unit key's entry fingerprint is its byte view's, which
        // ends in the zero high byte of an ASCII last unit.
        let print = |text: &str| JsString::from(text).smelt_marker_print();
        assert_ne!(print("__smelt_map"), print("__smelt_set"), "same-length markers print apart");
        assert_eq!(print("__smelt_map"), "__smelt_map".smelt_marker_print(), "a JsString and a &str marker print alike");
    }

    /// A record conversion's member read answers what the erased property
    /// read does, on a marker-free object (whose absent keys take the
    /// shortcut) and on a marker-bearing one (which still takes the full read).
    #[test]
    fn erased_member_reads_agree_with_the_erased_property_read() {
        let plain = object(&[("a", SmeltUnknown::Number(1.0))]);
        let map = object(&[("__smelt_map", SmeltUnknown::Array(SmeltList::new(Vec::new()).into())), ("a", SmeltUnknown::Number(1.0))]);
        let shape = |value: &Option<SmeltUnknown>| match value { None => "absent".to_owned(), Some(SmeltUnknown::Number(number)) => format!("number {number}"), Some(SmeltUnknown::Function(_)) => "function".to_owned(), Some(SmeltUnknown::Object(_)) => "object".to_owned(), Some(_) => "other".to_owned() };
        for (name, target) in [("plain", &plain), ("map", &map)] {
            for key in ["a", "missing", "toString", "hasOwnProperty", "constructor", "size"] {
                let erased = match smelt_get_unknown_field(&SmeltUnknown::Object(target.clone()), key) { SmeltUnknown::Undefined => None, value => Some(value) };
                assert_eq!(shape(&smelt_erased_member(target, key)), shape(&erased), "{name}.{key}");
            }
        }
        assert_eq!(shape(&smelt_erased_member(&plain, "toString")), "function", "an absent key finds the Object.prototype member");
        assert_eq!(shape(&smelt_erased_member(&plain, "missing")), "absent");
        assert_eq!(shape(&smelt_erased_member(&map, "size")), "number 0", "a marker-bearing object keeps its modelled members");
    }

    /// JS objects are references: a clone of a record is the same object.
    #[test]
    fn a_cloned_record_shares_its_fields() {
        let record: SmeltRecord<String, f64> = SmeltRecord::new();
        let alias = record.clone();
        alias.insert("a".to_owned(), 1.0);
        assert!(record.contains_key("a"), "the alias wrote to the shared fields");
        assert_eq!(record.len(), 1, "one field exists");
    }

    /// An object view of a record shares the record's store.
    #[test]
    fn an_object_built_from_a_record_shares_its_store() {
        let record: SmeltRecord<JsString, SmeltUnknown> = SmeltRecord::new();
        let object = SmeltObject::from_unknown_record(record.clone());
        object.insert("a".to_owned(), SmeltUnknown::Number(1.0));
        assert!(record.has_text_key("a"), "the view and the record are one object");
    }

    /// Integer-like keys enumerate in ascending order, before string keys.
    #[test]
    fn keys_follow_ecma_order() {
        let object = object(&[("b", SmeltUnknown::Null), ("2", SmeltUnknown::Null), ("1", SmeltUnknown::Null)]);
        assert_eq!(smelt_for_in_object_keys(&object), ["1", "2", "b"], "array indices sort first");
    }

    /// Removing a field really removes it, and overwriting keeps one entry.
    #[test]
    fn the_field_store_updates_in_place() {
        let object = object(&[("a", SmeltUnknown::Number(1.0))]);
        object.insert("a".to_owned(), SmeltUnknown::Number(2.0));
        assert_eq!(object.len(), 1, "an overwrite does not add a field");
        assert!(matches!(object.get("a"), Some(SmeltUnknown::Number(value)) if value == 2.0), "the new value reads back");
        object.remove("a");
        assert!(!object.contains_key("a"), "the field is gone");
    }

    /// Callability alone does not override an ordinary data property.
    /// Adding a second marker can change the lookup, including on a hit.
    #[test]
    fn callable_property_reads_follow_marker_changes() {
        let object = SmeltObject::new(vec![
            ("__smelt_call", SmeltUnknown::Function(::std::rc::Rc::new(|_| Ok(SmeltUnknown::Null)))),
            ("size", SmeltUnknown::Number(7.0)),
        ]);
        assert_eq!(smelt_get_object_field(&object, "size"), SmeltUnknown::Number(7.0));
        object.insert("__smelt_set", SmeltUnknown::Array(SmeltArray::new(Vec::new())));
        assert_eq!(smelt_get_object_field(&object, "size"), SmeltUnknown::Number(0.0));
        object.remove("__smelt_set");
        assert_eq!(smelt_get_object_field(&object, "size"), SmeltUnknown::Number(7.0));
        object.remove("size");
        assert_eq!(smelt_get_object_field(&object, "size"), SmeltUnknown::Undefined);
    }

    /// Short names are exact, even with embedded NULs, equal ends and
    /// non-ASCII lookalikes. Both sides of the scan limit must agree.
    #[test]
    fn short_names_are_distinct_across_reindex_and_delete() {
        let keys = ["", "\0", "a", "a\0", "a\0b", "axb", "abcdefg", "abcdefgh", "aé", "aš", "__smelt"];
        let obj = SmeltObject::new(Vec::<(JsString, SmeltUnknown)>::new());
        for (i, key) in (0_u32..).zip(&keys) {
            obj.insert(*key, SmeltUnknown::Number(f64::from(i)));
        }
        let check = || {
            for (i, key) in (0_u32..).zip(&keys) {
                let expected = Some(SmeltUnknown::Number(f64::from(i)));
                assert_eq!(obj.get(*key), expected, "host key {key:?}");
                assert_eq!(obj.get(&JsString::from(*key)), expected, "JS key {key:?}");
            }
            assert!(obj.get("ayb").is_none(), "equal ends are insufficient");
        };
        check();
        for n in 0..20 { obj.insert(format!("key{n}"), SmeltUnknown::Null); }
        check();
        for n in 0..20 { obj.remove(&format!("key{n}")); }
        check();
        obj.remove("a");
        assert!(obj.get("a").is_none(), "removed tag is absent");
        assert_eq!(obj.get("a\0"), Some(SmeltUnknown::Number(3.0)), "NUL-padded key remains");
        obj.insert("a", SmeltUnknown::Bool(true));
        assert_eq!(obj.get("a"), Some(SmeltUnknown::Bool(true)), "reinserted value");
    }

    /// The tag must fit in the entry's old alignment padding. A live
    /// dictionary view cannot answer a short key from its cached entries.
    #[test]
    fn short_read_uses_the_live_record_and_keeps_entry_size() {
        type Entry = SmeltFieldEntry<JsString, SmeltUnknown>;
        assert_eq!(std::mem::size_of::<Entry>(), std::mem::size_of::<(u32, JsString, SmeltUnknown)>(), "the entry did not grow");
        let record = SmeltRecord::from([(JsString::from("a"), 1.0)]);
        let view = record.clone().smelt_live_object(|n| SmeltUnknown::Number(*n));
        assert_eq!(view.get("a"), Some(SmeltUnknown::Number(1.0)), "read through view");
        record.insert(JsString::from("a"), 9.0);
        assert_eq!(view.get("a"), Some(SmeltUnknown::Number(9.0)), "read after typed write");
    }

    /// Past the linear scan limit, the store still finds every key.
    #[test]
    fn a_large_object_keeps_every_field() {
        let object = SmeltObject::new(Vec::<(JsString, SmeltUnknown)>::new());
        for index in 0..200 {
            object.insert(format!("key{index}"), SmeltUnknown::Number(f64::from(index)));
        }
        assert_eq!(object.len(), 200, "every field was stored");
        assert!(
            matches!(object.get("key137"), Some(SmeltUnknown::Number(value)) if value == 137.0),
            "the hashed index finds a late field"
        );
    }
}

mod map_and_set_family {
    use super::*;

    /// A dense range needs at most one bit per input element, rounded to
    /// words. Negative offsets, boundary bits and out-of-range misses matter.
    #[test]
    fn dense_set_matches_ordered_hash_membership_across_words() {
        let mut items: Vec<f64> = (-65..=65).rev().map(f64::from).collect();
        items.extend([-0.0, -65.0, 64.0]);
        let mut set = SmeltJsSet::from_slice(&items);
        assert!(matches!(&set.store.borrow().index, SmeltSetIndex::Dense { words, .. } if words.len() == 3), "131 integer keys occupy three words");
        let mut reference: SmeltJsSet<_> = items.iter().copied().collect();
        for n in -70..=70 {
            let key = f64::from(n);
            assert_eq!(set.contains(&key), reference.contains(&key), "membership of {n}");
        }
        assert!(!set.contains(&-66.0) && !set.contains(&0.5), "no rounding or mirrored offsets");
        assert_eq!(set.iter().collect::<Vec<_>>(), reference.iter().collect::<Vec<_>>(), "first appearances");
        let alias = set.clone();
        let copy = set.fresh_copy();
        for key in [0.0, 0.25, 1000.0] {
            assert_eq!(set.insert(key), reference.insert(key), "insert {key}");
            assert!(alias.contains(&key), "aliases see the new index");
        }
        assert!(!copy.contains(&0.25), "copies keep their own index");
        assert_eq!(set.remove(&-64.0), reference.remove(&-64.0), "shift later slots");
        assert_eq!(set.iter().collect::<Vec<_>>(), reference.iter().collect::<Vec<_>>(), "order survives promotion");
    }

    /// The numeric probe never coerces a different JS type and an extreme
    /// span never determines the amount of storage reserved.
    #[test]
    fn dense_set_falls_back_without_losing_same_value_zero() {
        let empty = SmeltJsSet::<f64>::from_slice(&[]);
        assert!(empty.is_empty(), "empty input");
        for items in [
            [f64::from(i32::MIN), f64::from(i32::MAX)],
            [0.0, f64::INFINITY], [0.0, f64::NAN], [1.0, 1.5],
            [smelt_number_hole(), f64::NAN], [1e20, 1e20],
        ] {
            let set = SmeltJsSet::from_slice(&items);
            assert!(matches!(set.store.borrow().index, SmeltSetIndex::Scanned), "no bitmap for {items:?}");
            assert!(items.iter().all(|v| set.contains(v)), "both members found in {items:?}");
        }
        let number = SmeltUnknown::Number(1.0);
        let text = SmeltUnknown::String("1".into());
        let mut erased = SmeltJsSet::from_slice(&[number.clone(), number.clone()]);
        assert!(matches!(erased.store.borrow().index, SmeltSetIndex::Dense { .. }), "numeric erased inputs use a bitmap");
        assert!(!erased.contains(&text), "no string coercion");
        assert!(erased.insert(text.clone()) && erased.contains(&number), "promote before inserting text");
        assert_eq!(erased.len(), 2, "distinct types");
        let mixed = SmeltJsSet::from_slice(&[number, text]);
        assert_eq!(mixed.len(), 2, "fallback from the constructor");
    }

    /// Missing IDs do not force a hash table, but an extreme gap must never
    /// size the bitmap. Deletes and writes through aliases keep insertion order.
    #[test]
    fn incremental_set_bounds_gaps_and_promotes_on_delete() {
        let mut set = SmeltJsSet::new();
        let mut alias = set.clone();
        for n in -65..=65 {
            assert!(set.insert(f64::from(n * 2)), "new even key");
        }
        assert!(matches!(&set.store.borrow().index, SmeltSetIndex::Dense { words, .. } if words.len() == 5), "261 positions need only five words");
        assert!(!alias.insert(-0.0), "negative zero is already present");
        assert!(!alias.contains(&1.0) && alias.insert(1.0), "fill a gap");
        assert!(alias.remove(&-128.0) && !set.contains(&-128.0), "delete across aliases");
        assert!(set.contains(&130.0) && set.iter().last() == Some(1.0), "slots shifted in order");
        set.clear();
        assert!(set.insert(f64::from(i32::MIN)) && set.insert(f64::from(i32::MAX)), "extreme keys");
        assert!(matches!(set.store.borrow().index, SmeltSetIndex::Scanned), "bounded allocation");
    }

    /// A container gets its table with the first entry past the limit, keeps it
    /// afterwards, and answers as one that always had it. Every step is compared with
    /// a plain list of entries.
    #[test]
    fn few_entries_have_no_table() {
        let keys = (0..40).map(|n| JsString::from(format!("a long common beginning {}", n * 7))).collect::<Vec<_>>();
        let (map, set) = (SmeltJsMap::<JsString, usize>::new(), SmeltJsSet::<JsString>::new());
        let mut model: Vec<(JsString, usize)> = Vec::new();
        let mut most = 0;
        for step in 0..600_usize {
            //~ Grows to 3, 11 and 40 entries in turn, and shrinks between.
            let range = [3, 11, 40][step / 200];
            let key = &keys[(step * 17 + step / 7) % range];
            if step % 3 == 2 {
                let at = model.iter().position(|(held, _)| held == key);
                assert_eq!(map.remove(key), at.map(|at| model[at].1), "delete at step {step}");
                assert_eq!(set.remove(key), at.is_some(), "delete of a member at step {step}");
                if let Some(at) = at { model.remove(at); }
            } else {
                let at = model.iter().position(|(held, _)| held == key);
                assert_eq!(map.insert(key.clone(), step), at.map(|at| model[at].1), "set at step {step}");
                assert_eq!(set.insert(key.clone()), at.is_none(), "add at step {step}");
                if let Some(at) = at { model[at].1 = step; } else { model.push((key.clone(), step)); }
            }
            most = most.max(model.len());
            assert_eq!(map.iter().collect::<Vec<_>>(), model, "order at step {step}");
            assert_eq!(set.iter().collect::<Vec<_>>(), model.iter().map(|(held, _)| held.clone()).collect::<Vec<_>>(), "order of members at step {step}");
            assert!(keys.iter().all(|key| map.get(key) == model.iter().find(|(held, _)| held == key).map(|(_, value)| *value) && set.contains(key) == map.contains_key(key)), "look-ups at step {step}");
            assert_eq!(matches!(map.store.borrow().index, SmeltMapIndex::Scanned), most <= SMELT_SLOT_SCAN_LIMIT, "table of the map at step {step}");
            assert_eq!(matches!(set.store.borrow().index, SmeltSetIndex::Scanned), most <= SMELT_SLOT_SCAN_LIMIT, "table of the set at step {step}");
        }
        map.clear();
        assert!(matches!(map.store.borrow().index, SmeltMapIndex::Scanned), "cleared");
    }

    /// A key that is not searched for is hashed before the map is borrowed: its hash
    /// may run code that reads the same map. It has a table from the first entry on.
    #[test]
    fn a_key_with_a_hash_of_its_own_keeps_its_table() {
        #[derive(Clone)]
        struct Key(i64, SmeltJsMap<i64, usize>);
        impl SmeltKey for Key {
            fn same_key(&self, other: &Self) -> bool { assert_eq!(self.0 % 4, other.0 % 4, "compared only where the hashes are equal"); self.0 == other.0 }
            fn key_hash(&self) -> Option<u64> { self.1.insert(self.0, 1); Some((self.0 % 4).unsigned_abs()) }
        }
        let hashed = SmeltJsMap::new();
        let map = SmeltJsMap::new();
        for n in 0..6 { map.insert(Key(n, hashed.clone()), n); }
        assert!(matches!(map.store.borrow().index, SmeltMapIndex::General(_)), "a table");
        assert_eq!((map.get(&Key(5, hashed.clone())), map.remove(&Key(1, hashed.clone())), map.len(), hashed.len()), (Some(5), Some(1), 5, 6), "found");
    }

    /// The ordered vector can answer a consecutive run without a hash table.
    /// Both insertion APIs and the constructor share the same transition.
    #[test]
    fn consecutive_map_preserves_positions_across_mutations() {
        let mut map = SmeltJsMap::from([(-1.0, 1), (-0.0, 2), (0.0, 3)]);
        let mut alias = map.clone();
        *alias.entry_or_insert(1.0, || 4) += 1;
        assert!(matches!(map.store.borrow().index, SmeltMapIndex::Consecutive(-1)), "three positions");
        assert_eq!(map.get(&0.0), Some(3), "last value wins");
        assert_eq!(map.get(&-2.0), None, "no mirrored offsets");
        assert_eq!(map.get(&0.5), None, "no rounding");
        assert_eq!(map.remove(&0.0), Some(3), "middle deletion");
        assert_eq!(alias.get(&1.0), Some(5), "shifted slot");
        assert_eq!(alias.insert(0.0, 6), None, "append after deletion");
        assert_eq!(map.values().collect::<Vec<_>>(), vec![1, 5, 6], "preserve order");
        alias.clear();
        map.insert(f64::from(i32::MIN), 7);
        map.insert(f64::from(i32::MAX), 8);
        assert!(matches!(alias.store.borrow().index, SmeltMapIndex::Scanned), "sparse keys");
        assert_eq!(map.get(&f64::from(i32::MIN)), Some(7), "no overflow");
        assert_eq!(alias.insert(f64::NAN, 9), None, "first NaN");
        assert_eq!(map.insert(f64::NAN, 10), Some(9), "SameValueZero after promotion");
    }

    /// `get_ref` answers what `get` does, without a copy: the value where it is, under
    /// the same rule for keys, and nothing for a key that is not there.
    #[test]
    fn map_value_is_found_where_it_is() {
        let map = SmeltJsMap::from([(0.0, vec![1]), (f64::NAN, vec![2, 3])]);
        let mut alias = map.clone();
        for key in [0.0, -0.0, f64::NAN, 1.0] {
            assert_eq!(map.get_ref(&key).as_deref(), map.get(&key).as_ref(), "key {key}");
        }
        let held = map.get_ref(&0.0);
        assert!(alias.store.try_borrow_mut().is_err(), "the map is borrowed by either name");
        assert_eq!(held.as_deref(), Some(&vec![1]), "the value");
        drop(held);
        let missing = map.get_ref(&1.0);
        assert!(alias.store.try_borrow_mut().is_ok(), "nothing found borrows nothing");
        assert!(missing.is_none(), "no value");
        alias.clear();
        assert!(map.get_ref(&0.0).is_none(), "written by the other name");
    }

    /// `Map` compares keys with SameValueZero: `NaN` equals itself and `0` is `-0`.
    #[test]
    fn map_keys_use_same_value_zero() {
        let mut map: SmeltJsMap<SmeltUnknown, f64> = SmeltJsMap::new();
        map.insert(SmeltUnknown::Number(f64::NAN), 1.0);
        map.insert(SmeltUnknown::Number(f64::NAN), 2.0);
        map.insert(SmeltUnknown::Number(0.0), 3.0);
        map.insert(SmeltUnknown::Number(-0.0), 4.0);
        assert_eq!(map.len(), 2, "NaN and the zeros each collapse to one key");
        assert_eq!(map.get(&SmeltUnknown::Number(f64::NAN)), Some(2.0), "NaN finds its entry");
        assert_eq!(map.get(&SmeltUnknown::Number(0.0)), Some(4.0), "-0 updated 0's entry");
    }

    /// Objects are `Map` keys by identity, not by contents.
    #[test]
    fn object_keys_compare_by_identity() {
        let first = SmeltUnknown::Object(object(&[("a", SmeltUnknown::Number(1.0))]));
        let second = SmeltUnknown::Object(object(&[("a", SmeltUnknown::Number(1.0))]));
        let mut map: SmeltJsMap<SmeltUnknown, f64> = SmeltJsMap::new();
        map.insert(first.clone(), 1.0);
        assert_eq!(map.get(&first), Some(1.0), "the same object is the same key");
        assert_eq!(map.get(&second), None, "an equal object is a different key");
    }

    /// `Set` keeps insertion order and de-duplicates by SameValueZero.
    #[test]
    fn a_js_set_keeps_order_and_dedupes() {
        let mut set: SmeltJsSet<SmeltUnknown> = SmeltJsSet::new();
        set.insert(text("b"));
        set.insert(text("a"));
        set.insert(text("b"));
        assert_eq!(set.len(), 2, "a repeat is not a new member");
        let members: Vec<String> = set.iter().map(|member| member.to_string()).collect();
        assert_eq!(members, ["b", "a"], "members stay in insertion order");
    }

    /// A `SmeltJsSet` is shared by its handles and copied only by
    /// `fresh_copy`, like `SmeltPrimSet` (see its test).
    #[test]
    fn a_js_set_is_shared_by_its_handles() {
        let mut set: SmeltJsSet<SmeltUnknown> = SmeltJsSet::new();
        set.insert(text("a"));
        let mut alias = set.clone();
        alias.insert(text("b"));
        assert_eq!(set.len(), 2, "a write through an alias reaches the set");
        let mut copy = set.fresh_copy();
        copy.insert(text("c"));
        assert_eq!((set.len(), copy.len()), (2, 3), "a copy is independent");
        assert_ne!(copy.id, set.id, "a copy is a new object");
        alias.clear();
        assert!(set.is_empty(), "clear empties every handle");
    }

    /// An erased live `Map` is the typed map: a `set` through the erased
    /// value lands in the typed store, a typed write is seen through the
    /// erased value (`size`, `get`, the refreshed entries), a key of another
    /// type misses rather than converting, and narrowing back hands out the
    /// same map.
    #[test]
    fn a_live_map_view_shares_the_typed_store() {
        let mut map: SmeltJsMap<JsString, f64> = SmeltJsMap::new();
        map.insert(JsString::from("a"), 1.0);
        let erased = map.clone().into_live_smelt_unknown();
        let call = |field: &str, args: Vec<SmeltUnknown>| match smelt_get_unknown_field(&erased, field) {
            SmeltUnknown::Function(method) => method(args).unwrap_or(SmeltUnknown::Undefined),
            other => other,
        };
        call("set", vec![text("b"), SmeltUnknown::Number(2.0)]);
        assert_eq!(map.get(&JsString::from("b")), Some(2.0), "an erased write reaches the typed map");
        map.insert(JsString::from("c"), 3.0);
        assert_eq!(smelt_get_unknown_field(&erased, "size"), SmeltUnknown::Number(3.0), "a typed write is seen erased");
        assert_eq!(call("get", vec![text("c")]), SmeltUnknown::Number(3.0), "the erased read sees it");
        assert_eq!(call("has", vec![SmeltUnknown::Number(1.0)]), SmeltUnknown::Bool(false), "a number is not a string key");
        let SmeltUnknown::Object(view) = &erased else { panic!("an erased map is an object") };
        smelt_live_container_refresh(view);
        let Some(SmeltUnknown::Array(entries)) = view.get("__smelt_map") else { panic!("the marker stays") };
        assert_eq!(entries.len(), 3, "the marker entries are refreshed from the typed map");
        let mut back = <SmeltJsMap<JsString, f64> as SmeltFromUnknown>::smelt_from_unknown(erased.clone());
        back.insert(JsString::from("d"), 4.0);
        assert_eq!(map.get(&JsString::from("d")), Some(4.0), "narrowing back is the same map");
    }

    /// A copy of a live view's marker object (an erased `new Map(view)`
    /// copies its entries, the hook among them) is an independent Map: its
    /// writes do not reach the typed map, and narrowing it gives a new map.
    #[test]
    fn a_copied_live_view_is_not_the_typed_map() {
        let map: SmeltJsMap<JsString, f64> = SmeltJsMap::new();
        let SmeltUnknown::Object(view) = map.clone().into_live_smelt_unknown() else { panic!("an erased map is an object") };
        let copy = SmeltUnknown::Object(SmeltObject::new(view.iter().map(|(key, value)| (key.to_string(), value)).collect()));
        if let SmeltUnknown::Function(set) = smelt_get_unknown_field(&copy, "set") {
            let _ = set(vec![text("x"), SmeltUnknown::Number(1.0)]);
        }
        assert_eq!(map.len(), 0, "a write through the copy stays in the copy");
        let narrowed = <SmeltJsMap<JsString, f64> as SmeltFromUnknown>::smelt_from_unknown(copy);
        assert_ne!(narrowed.id, map.id, "the copy narrows to a different map");
    }

    /// An erased live `Set` answers `add`/`delete`/`clear` from the typed
    /// set, and an erased set that is not a view mutates its own members.
    #[test]
    fn erased_sets_have_mutators() {
        let set: SmeltJsSet<f64> = SmeltJsSet::new();
        let erased = set.clone().into_live_smelt_unknown();
        let call = |value: &SmeltUnknown, field: &str, args: Vec<SmeltUnknown>| match smelt_get_unknown_field(value, field) {
            SmeltUnknown::Function(method) => method(args).unwrap_or(SmeltUnknown::Undefined),
            other => other,
        };
        call(&erased, "add", vec![SmeltUnknown::Number(4.0)]);
        call(&erased, "add", vec![SmeltUnknown::Number(4.0)]);
        assert_eq!(set.len(), 1, "an erased add reaches the typed set once");
        assert_eq!(call(&erased, "delete", vec![SmeltUnknown::Number(4.0)]), SmeltUnknown::Bool(true), "delete answers true");
        assert_eq!(set.len(), 0, "and empties the typed set");
        let plain = SmeltUnknown::Object(object(&[("__smelt_set", SmeltUnknown::Array(Vec::new().into()))]));
        call(&plain, "add", vec![text("x")]);
        assert_eq!(smelt_get_unknown_field(&plain, "size"), SmeltUnknown::Number(1.0), "a plain erased set grows");
        call(&plain, "clear", Vec::new());
        assert_eq!(smelt_get_unknown_field(&plain, "size"), SmeltUnknown::Number(0.0), "and clears");
    }
}

mod unknown_family {
    use super::*;

    /// JavaScript truthiness: the falsy values, and nothing else.
    #[test]
    fn truthiness_matches_ecma() {
        for falsy in [
            SmeltUnknown::Null,
            SmeltUnknown::Undefined,
            SmeltUnknown::Bool(false),
            SmeltUnknown::Number(0.0),
            SmeltUnknown::Number(-0.0),
            SmeltUnknown::Number(f64::NAN),
            SmeltUnknown::BigInt(::num_bigint::BigInt::ZERO),
            text(""),
        ] {
            assert!(!smelt_erased_truthy(&falsy), "{falsy:?} is falsy");
        }
        for truthy in [
            SmeltUnknown::Bool(true),
            SmeltUnknown::Number(1.0),
            text("0"),
            SmeltUnknown::Array(SmeltArray::new(Vec::new())),
            SmeltUnknown::Object(SmeltObject::new(Vec::<(JsString, SmeltUnknown)>::new())),
        ] {
            assert!(smelt_erased_truthy(&truthy), "{truthy:?} is truthy");
        }
    }

    /// A read at a declared type: a number object and a date are their number, an
    /// absent value is no text, and a `bigint` is no number.
    #[test]
    fn untyped_values_read_at_a_type() {
        let boxed = smelt_box_value(SmeltUnknown::Number(4.0));
        let date = SmeltUnknown::Object(SmeltObject::new(Vec::from([(
            JsString::from("__smelt_date"),
            SmeltUnknown::Number(5.0),
        )])));
        for (value, number, read) in [
            (boxed, 4.0, "4"),
            (date, 5.0, "[object Object]"),
            (text(" 7 "), 7.0, " 7 "),
            (SmeltUnknown::Bool(true), 1.0, "true"),
        ] {
            assert_eq!(smelt_untyped_number(&value).to_bits(), f64::to_bits(number), "{value:?} as a number");
            assert_eq!(smelt_untyped_text(value.clone()).to_string(), read, "{value:?} as a text");
        }
        assert!(smelt_untyped_number(&SmeltUnknown::Null).is_nan(), "null has no number");
        assert_eq!(smelt_untyped_utf8_text(&SmeltUnknown::Undefined), "", "undefined has no text");
        let big = SmeltUnknown::BigInt(::num_bigint::BigInt::from(1));
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| smelt_untyped_number(&big))).is_err(), "1n is no number");
    }

    /// `typeof` spells the eight answers, including the `null` wart.
    #[test]
    fn typeof_answers_the_spec_table() {
        assert_eq!(smelt_typeof(&SmeltUnknown::Undefined), "undefined", "undefined");
        assert_eq!(smelt_typeof(&SmeltUnknown::Null), "object", "typeof null is object");
        assert_eq!(smelt_typeof(&SmeltUnknown::Bool(true)), "boolean", "boolean");
        assert_eq!(smelt_typeof(&SmeltUnknown::Number(1.0)), "number", "number");
        assert_eq!(smelt_typeof(&text("x")), "string", "string");
        assert_eq!(smelt_typeof(&SmeltUnknown::Array(SmeltArray::new(Vec::new()))), "object", "arrays are objects");
    }

    /// `Object.prototype.toString.call(v)` tags.
    #[test]
    fn to_string_tags_name_the_builtin() {
        assert_eq!(smelt_object_to_string_tag(&SmeltUnknown::Null), "[object Null]", "null");
        assert_eq!(smelt_object_to_string_tag(&SmeltUnknown::Undefined), "[object Undefined]", "undefined");
        assert_eq!(smelt_object_to_string_tag(&SmeltUnknown::Number(1.0)), "[object Number]", "number");
        assert_eq!(smelt_object_to_string_tag(&text("x")), "[object String]", "string");
        assert_eq!(smelt_object_to_string_tag(&SmeltUnknown::Array(SmeltArray::new(Vec::new()))), "[object Array]", "array");
        assert_eq!(smelt_object_to_string_tag(&SmeltUnknown::Object(SmeltObject::new(Vec::<(JsString, SmeltUnknown)>::new()))), "[object Object]", "object");
    }

    /// Structural equality compares contents and survives a cycle.
    #[test]
    fn structural_equality_compares_contents() {
        let left = SmeltUnknown::Object(object(&[("a", SmeltUnknown::Number(1.0))]));
        let same = SmeltUnknown::Object(object(&[("a", SmeltUnknown::Number(1.0))]));
        let other = SmeltUnknown::Object(object(&[("a", SmeltUnknown::Number(2.0))]));
        assert!(structurally_equal(&left, &same), "equal contents compare equal");
        assert!(!structurally_equal(&left, &other), "different contents do not");
        let cycle = object(&[]);
        cycle.insert("self".to_owned(), SmeltUnknown::Object(cycle.clone()));
        let value = SmeltUnknown::Object(cycle);
        assert!(structurally_equal(&value, &value.clone()), "a cycle must terminate");
    }

    /// Property reads on erased values follow JavaScript.
    #[test]
    fn property_reads_follow_javascript() {
        let value = SmeltUnknown::Object(object(&[("a", SmeltUnknown::Number(1.0))]));
        assert!(matches!(smelt_get_unknown_field(&value, "a"), SmeltUnknown::Number(number) if number == 1.0), "an own field");
        assert!(matches!(smelt_get_unknown_field(&value, "missing"), SmeltUnknown::Undefined), "a missing field is undefined");
        assert!(matches!(smelt_get_unknown_field(&text("abc"), "length"), SmeltUnknown::Number(number) if number == 3.0), "a string's length");
        assert!(smelt_has_property(&value, "a"), "`in` sees an own field");
        assert!(!smelt_has_property(&value, "missing"), "`in` does not invent one");
    }

    /// Typed values round trip through the erasure traits.
    #[test]
    fn scalars_round_trip_through_the_carrier() {
        assert!(bool::smelt_from_unknown(true.into_smelt_unknown()), "bool");
        assert_eq!(f64::smelt_from_unknown(2.5_f64.into_smelt_unknown()), 2.5, "f64");
        assert_eq!(String::smelt_from_unknown("x".to_owned().into_smelt_unknown()), "x", "String");
        assert!(matches!(Option::<f64>::None.into_smelt_unknown(), SmeltUnknown::Undefined | SmeltUnknown::Null), "an absent optional");
    }

    /// Only a whole number in range, and not `-0`, is an `int32`: anything else
    /// is refused, where a cast would cut it.
    #[test]
    fn an_int32_takes_only_its_own_numbers() {
        for (number, whole) in [(0.0, 0), (-7.0, -7), (2_147_483_647.0, i32::MAX), (-2_147_483_648.0, i32::MIN)] {
            assert_eq!(i32::smelt_from_unknown(SmeltUnknown::Number(number)), whole, "{number}");
            assert!(Option::<i32>::smelt_admits(&SmeltUnknown::Number(number)), "{number}");
        }
        for number in [-0.0, 1.5, f64::NAN, f64::INFINITY, 2_147_483_648.0, -2_147_483_649.0] {
            assert_eq!(smelt_int32_of(&SmeltUnknown::Number(number)), None, "{number}");
            assert!(!smelt_stray_fits::<i32>(&SmeltUnknown::Number(number)), "{number}");
        }
        assert!(!i32::smelt_admits(&SmeltUnknown::Undefined), "no value is no `int32`");
        assert!(Option::<i32>::smelt_admits(&SmeltUnknown::Undefined), "an optional one may be absent");
    }

    /// `JSON.parse` reads every width of UTF-8 character in a string, and
    /// reading a string is linear in its length: each character is decoded
    /// from its own bytes. The reader used to validate the whole rest of the
    /// text per character, so a 400 KB request body took 20 s to parse.
    #[test]
    fn json_parse_reads_strings_in_linear_time() {
        let text = "{\"t\":\"a\u{e9}\u{2615}\u{1f600}\\n\\u0041\"}";
        let SmeltUnknown::Object(parsed) = smelt_json_parse(text).expect("valid JSON") else { panic!("an object") };
        let Some(SmeltUnknown::String(title)) = parsed.get("t") else { panic!("a string member") };
        assert_eq!(title.to_string(), "a\u{e9}\u{2615}\u{1f600}\nA", "each width decodes to its character");
        assert_eq!(title.units().len(), 7, "the astral character is two code units");
        for filler in ["a", "\u{e9}", "\u{1f600}"] {
            let long = format!("\"{}\"", filler.repeat(300_000));
            let started = ::std::time::Instant::now();
            let SmeltUnknown::String(read) = smelt_json_parse(&long).expect("valid JSON") else { panic!("a string") };
            assert_eq!(read.to_string(), filler.repeat(300_000), "the long string reads back");
            // Quadratic reading of 300 k characters scans ~45 GB; linear is milliseconds.
            assert!(started.elapsed() < ::std::time::Duration::from_secs(5), "reading {filler:?} x 300k took {:?}", started.elapsed());
        }
    }

    /// Node 24's `SyntaxError` message for each malformed `JSON.parse` input.
    // JSON inputs such as `{1:2}` are braces, not format arguments.
    #[allow(clippy::literal_string_with_formatting_args)]
    const V8_JSON_PARSE_ERRORS: &[(&str, &str)] = &[
        ("", "Unexpected end of JSON input"),
        (" ", "Unexpected end of JSON input"),
        ("{bad json", "Expected property name or '}' in JSON at position 1 (line 1 column 2)"),
        ("{", "Expected property name or '}' in JSON at position 1 (line 1 column 2)"),
        ("{\"a\"", "Expected ':' after property name in JSON at position 4 (line 1 column 5)"),
        ("{\"a\":", "Unexpected end of JSON input"),
        ("{\"a\":1", "Expected ',' or '}' after property value in JSON at position 6 (line 1 column 7)"),
        ("{\"a\":1,", "Expected double-quoted property name in JSON at position 7 (line 1 column 8)"),
        ("{\"a\":1,}", "Expected double-quoted property name in JSON at position 7 (line 1 column 8)"),
        ("{\"a\" 1}", "Expected ':' after property name in JSON at position 5 (line 1 column 6)"),
        ("{\"a\":1 \"b\":2}", "Expected ',' or '}' after property value in JSON at position 7 (line 1 column 8)"),
        ("[", "Unexpected end of JSON input"),
        ("[1", "Expected ',' or ']' after array element in JSON at position 2 (line 1 column 3)"),
        ("[1,", "Unexpected end of JSON input"),
        ("[1,]", "Unexpected token ']', \"[1,]\" is not valid JSON"),
        ("[1 2]", "Expected ',' or ']' after array element in JSON at position 3 (line 1 column 4)"),
        ("\"abc", "Unterminated string in JSON at position 4 (line 1 column 5)"),
        ("\"a\\x\"", "Bad escaped character in JSON at position 3 (line 1 column 4)"),
        ("\"a\\u12\"", "Bad Unicode escape in JSON at position 6 (line 1 column 7)"),
        ("\"\u{0001}\"", "Bad control character in string literal in JSON at position 1 (line 1 column 2)"),
        ("tru", "Unexpected end of JSON input"),
        ("nul", "Unexpected end of JSON input"),
        ("true x", "Unexpected non-whitespace character after JSON at position 5 (line 1 column 6)"),
        ("1 2", "Unexpected non-whitespace character after JSON at position 2 (line 1 column 3)"),
        ("01", "Unexpected number in JSON at position 1 (line 1 column 2)"),
        ("-", "No number after minus sign in JSON at position 1 (line 1 column 2)"),
        ("1.", "Unterminated fractional number in JSON at position 2 (line 1 column 3)"),
        ("1e", "Exponent part is missing a number in JSON at position 2 (line 1 column 3)"),
        ("1e+", "Exponent part is missing a number in JSON at position 3 (line 1 column 4)"),
        ("+1", "Unexpected token '+', \"+1\" is not valid JSON"),
        ("undefined", "\"undefined\" is not valid JSON"),
        ("{\"a\":tru}", "Unexpected token '}', \"{\"a\":tru}\" is not valid JSON"),
        ("[1]]", "Unexpected non-whitespace character after JSON at position 3 (line 1 column 4)"),
        ("{}}", "Unexpected non-whitespace character after JSON at position 2 (line 1 column 3)"),
        ("'a'", "Unexpected token ''', \"'a'\" is not valid JSON"),
        ("NaN", "\"NaN\" is not valid JSON"),
        ("\"a\"b", "Unexpected non-whitespace character after JSON at position 3 (line 1 column 4)"),
        ("{1:2}", "Expected property name or '}' in JSON at position 1 (line 1 column 2)"),
        ("xxxxxxxxxxxxxxxxxxxxxxxxxxxxxx", "Unexpected token 'x', \"xxxxxxxxxx\"... is not valid JSON"),
        ("{\"long\":\"yyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyy\" bad}", "Expected ',' or '}' after property value in JSON at position 51 (line 1 column 52)"),
        ("{\n  \"a\": 1\n  \"b\": 2\n}", "Expected ',' or '}' after property value in JSON at position 13 (line 3 column 3)"),
        ("\"é😀\" x", "Unexpected non-whitespace character after JSON at position 6 (line 1 column 7)"),
        ("[\r\n1\r\n2]", "Expected ',' or ']' after array element in JSON at position 6 (line 3 column 1)"),
        ("{\"a\":1}garbage-and-more-text-here", "Unexpected non-whitespace character after JSON at position 7 (line 1 column 8)"),
        ("abcdefghijklmnopqrstuvwxyz0123456789", "Unexpected token 'a', \"abcdefghij\"... is not valid JSON"),
        ("0123456789abcdefghijk[", "Unexpected number in JSON at position 1 (line 1 column 2)"),
        ("{\"key\": \"value\", \"other\": tru, \"more\": 12345678901234567890}", "Unexpected token ',', ...\"ther\": tru, \"more\": \"... is not valid JSON"),
        ("Infinity", "\"Infinity\" is not valid JSON"),
        ("[object Object]", "\"[object Object]\" is not valid JSON"),
        ("{\"a\":\"\\uZZZZ\"}", "Bad Unicode escape in JSON at position 8 (line 1 column 9)"),
        ("-x", "No number after minus sign in JSON at position 1 (line 1 column 2)"),
        ("1.e5", "Unterminated fractional number in JSON at position 2 (line 1 column 3)"),
        ("[1,2", "Expected ',' or ']' after array element in JSON at position 4 (line 1 column 5)"),
        ("{\"a\":[1,{\"b\":", "Unexpected end of JSON input"),
        ("\"\\", "Unexpected end of JSON input"),
        ("\"\\u", "Bad Unicode escape in JSON at position 3 (line 1 column 4)"),
        ("  1", "Unexpected token ' ', \"  1\" is not valid JSON"),
        ("[-]", "No number after minus sign in JSON at position 2 (line 1 column 3)"),
        ("{\"a\":1}}", "Unexpected non-whitespace character after JSON at position 7 (line 1 column 8)"),
        ("[1,\r2 3]", "Expected ',' or ']' after array element in JSON at position 6 (line 2 column 3)"),
        ("[1,\r\n\r\n2 3]", "Expected ',' or ']' after array element in JSON at position 9 (line 3 column 3)"),
        ("{\"a\":1,\"b\"}", "Expected ':' after property name in JSON at position 10 (line 1 column 11)"),
        ("[\"a\" \"b\"]", "Expected ',' or ']' after array element in JSON at position 5 (line 1 column 6)"),
        ("{\"a\":1} ", "Unexpected non-whitespace character after JSON at position 7 (line 1 column 8)"),
        ("é", "Unexpected token 'é', \"é\" is not valid JSON"),
        ("[1, 2, 3, 4, 5, 6, 7, 8, x]", "Unexpected token 'x', ...\" 6, 7, 8, x]\" is not valid JSON"),
    ];

    /// `JSON.parse` throws V8's `SyntaxError` message for malformed text. The
    /// table is Node 24's output for each input (`JSON.parse(text)` in a
    /// `try`, `error.message`), not hand-written: the messages used to be
    /// `serde_json`'s (`key must be a string at line 1 column 2` for `{bad`).
    #[test]
    fn json_parse_errors_carry_v8_messages() {
        for (text, expected) in V8_JSON_PARSE_ERRORS {
            let Err(error) = smelt_json_parse(*text) else { panic!("{text:?} parsed") };
            let thrown = smelt_thrown_value(&*error);
            let SmeltUnknown::Object(object) = &thrown else { panic!("{text:?}: a SyntaxError object") };
            assert!(matches!(object.get("__smelt_error"), Some(SmeltUnknown::String(class)) if class == "SyntaxError"), "{text:?}: a SyntaxError");
            let Some(SmeltUnknown::String(message)) = object.get("message") else { panic!("{text:?}: a message") };
            assert_eq!(message.to_string(), *expected, "JSON.parse({text:?})");
        }
    }

    /// `JSON.stringify` follows ECMA-262 through the carrier's `Serialize`.
    #[test]
    fn json_serialization_follows_ecma() {
        let value = SmeltUnknown::Object(object(&[
            ("a", SmeltUnknown::Number(1.0)),
            ("b", SmeltUnknown::Undefined),
            ("c", SmeltUnknown::Number(f64::NAN)),
        ]));
        let json = serde_json::to_string(&value).expect("the value serializes");
        assert_eq!(json, "{\"a\":1,\"c\":null}", "undefined drops and NaN is null");
    }

    /// A number's JSON text is `Number::toString`'s, `null` when non-finite.
    /// Every expected text is what `node -e 'JSON.stringify(v)'` prints; the
    /// integers between 2^63 and 1e21 used to saturate through an `i64` cast,
    /// and `1.5e300` lost its exponent sign.
    #[test]
    fn json_numbers_follow_number_to_string() {
        let cases: &[(f64, &str)] = &[
            (0.0, "0"), (-0.0, "0"), (1.0, "1"), (-1.5, "-1.5"), (0.1 + 0.2, "0.30000000000000004"),
            (1e21, "1e+21"), (1e-7, "1e-7"), (-1e-7, "-1e-7"), (0.000_001, "0.000001"),
            (123_456_789_012_345_680_000.0, "123456789012345680000"), (9_007_199_254_740_992.0, "9007199254740992"),
            (9_007_199_254_740_994.0, "9007199254740994"), (9_223_372_036_854_775_807.0, "9223372036854776000"),
            (1e20, "100000000000000000000"), (1.5e300, "1.5e+300"), (5e-324, "5e-324"), (123.456, "123.456"),
            (f64::NAN, "null"), (f64::NEG_INFINITY, "null"), (f64::INFINITY, "null"),
        ];
        for (value, expected) in cases {
            let mut typed = String::new();
            smelt_json_number(*value, &mut typed);
            assert_eq!(typed, *expected, "JSON.stringify({value:e})");
            let erased = smelt_json_stringify(&SmeltUnknown::Number(*value)).expect("a number serializes");
            assert_eq!(erased, *expected, "erased JSON.stringify({value:e})");
        }
    }

    /// A string is quoted from its UTF-16 code units: a lone surrogate is its
    /// lowercase `\uXXXX`, a pair is its character, control characters are
    /// escaped and DEL and U+2028 are not (Node's output, as above).
    #[test]
    fn json_quotes_code_units() {
        let units = |text: &[u16]| JsString::from(text.to_vec());
        let cases: Vec<(JsString, &str)> = vec![
            (units(&[0xd800]), "\"\\ud800\""),
            (units(&[0x61, 0xdc00, 0x62]), "\"a\\udc00b\""),
            (units(&[0xd83d, 0xde00]), "\"\u{1f600}\""),
            (units(&[0x0, 0x1f, 0x7f, 0x2028]), "\"\\u0000\\u001f\u{7f}\u{2028}\""),
            (JsString::from("\"\\\u{8}\u{c}\n\r\t"), "\"\\\"\\\\\\b\\f\\n\\r\\t\""),
            (JsString::from("é"), "\"é\""),
        ];
        for (text, expected) in cases {
            let mut out = String::new();
            smelt_json_quote(&text, &mut out);
            assert_eq!(out, expected, "{text:?}");
            let mut typed = String::new();
            assert!(text.smelt_json_write(SmeltJsonKey::Top, &mut typed).expect("a string serializes"));
            assert_eq!(typed, expected, "the typed writer of {text:?}");
        }
    }

    /// A typed list writes each element through its own writer; a hole and
    /// an absent element are `null`, as the erased array writes them.
    #[test]
    fn json_typed_list_matches_its_erasure() {
        let numbers = SmeltList::new(vec![1.0, smelt_number_hole(), -0.0, 2.5]);
        let typed = smelt_json_text(&numbers).expect("a list serializes");
        assert_eq!(typed, "[1,null,0,2.5]");
        assert_eq!(smelt_json_stringify(&numbers.into_smelt_unknown()).expect("erased"), typed);
        let optional = SmeltList::new(vec![Some(JsString::from("a")), None]);
        assert_eq!(smelt_json_text(&optional).expect("a list serializes"), "[\"a\",null]");
        assert_eq!(smelt_json_text_value(&Option::<f64>::None).expect("absent"), None, "a top-level undefined has no text");
    }
}

mod reflection_family {
    use super::*;

    /// `for...in` skips the runtime's own markers.
    #[test]
    fn for_in_hides_internal_keys() {
        let value = object(&[("visible", SmeltUnknown::Null), ("__smelt_symbol:hidden", SmeltUnknown::Null)]);
        assert_eq!(smelt_for_in_object_keys(&value), ["visible"], "a symbol key does not enumerate");
    }

    /// One constructor object per class name: `a.constructor === b.constructor`.
    #[test]
    fn a_class_constructor_is_interned() {
        let first = smelt_class_constructor("Widget".to_owned());
        let second = smelt_class_constructor("Widget".to_owned());
        let other = smelt_class_constructor("Gadget".to_owned());
        assert!(first.js_strict_eq(&second), "the same class has one constructor");
        assert!(!first.js_strict_eq(&other), "another class has its own");
    }

    /// `structuredClone` copies deeply and gives the copy new identities.
    #[test]
    fn structured_clone_is_deep_and_keeps_contents() {
        let inner = object(&[("n", SmeltUnknown::Number(1.0))]);
        let value = SmeltUnknown::Object(object(&[("inner", SmeltUnknown::Object(inner.clone()))]));
        let clone = smelt_structured_clone(&value);
        assert!(structurally_equal(&value, &clone), "the clone has the same contents");
        assert!(!value.js_strict_eq(&clone), "the clone is another object");
        inner.insert("n".to_owned(), SmeltUnknown::Number(2.0));
        assert!(!structurally_equal(&value, &clone), "writing the source must not reach the clone");
    }

    /// Function identity is the shared allocation, not the signature.
    #[test]
    fn function_identity_follows_the_allocation() {
        let first: ::std::rc::Rc<dyn Fn(f64) -> f64> = ::std::rc::Rc::new(|value| value);
        let alias = ::std::rc::Rc::clone(&first);
        let second: ::std::rc::Rc<dyn Fn(f64) -> f64> = ::std::rc::Rc::new(|value| value + 1.0);
        assert!(smelt_same_function_identity(&first, &alias), "a clone is the same function");
        assert!(!smelt_same_function_identity(&first, &second), "another closure is not");
    }
}

mod generator_family {
    use super::*;

    /// A generator yields, completes, and stays complete.
    #[test]
    fn a_generator_stays_complete() {
        let mut step = 0;
        let generator: SmeltGenerator<f64, f64, f64> = SmeltGenerator::new(move |_| {
            step += 1;
            if step == 1 { Ok(SmeltGeneratorResult::Yielded(10.0)) } else { Ok(SmeltGeneratorResult::Complete(20.0)) }
        });
        assert!(matches!(generator.resume(SmeltGeneratorCommand::Next(None)), SmeltGeneratorResult::Yielded(value) if value == 10.0), "first step yields");
        assert!(matches!(generator.resume(SmeltGeneratorCommand::Next(None)), SmeltGeneratorResult::Complete(value) if value == 20.0), "second step returns");
        assert!(matches!(generator.resume(SmeltGeneratorCommand::Next(None)), SmeltGeneratorResult::Complete(_)), "a finished generator stays finished");
    }

    /// A throw from the body is `try_resume`'s `Err`, and the generator is
    /// done afterwards, as JavaScript leaves a generator that threw.
    #[test]
    fn a_throwing_generator_returns_the_throw_then_stays_complete() {
        let mut step = 0;
        let generator: SmeltGenerator<f64, f64, f64> = SmeltGenerator::new(move |_| {
            step += 1;
            if step == 1 { Ok(SmeltGeneratorResult::Yielded(1.0)) } else { Err(smelt_throw(SmeltUnknown::String("boom".into()))) }
        });
        assert!(matches!(generator.try_resume(SmeltGeneratorCommand::Next(None)), Ok(SmeltGeneratorResult::Yielded(value)) if value.to_bits() == 1.0_f64.to_bits()), "first step yields");
        assert!(generator.try_resume(SmeltGeneratorCommand::Next(None)).is_err(), "the throw is returned");
        assert!(matches!(generator.try_resume(SmeltGeneratorCommand::Next(None)), Ok(SmeltGeneratorResult::Complete(_))), "a generator that threw is done");
    }

    /// A step says whose value it completed with: a default the body returned
    /// is its own, not the one handed to `return(v)`.
    #[test]
    fn a_completed_step_says_whose_value_it_holds() {
        let own = ::std::rc::Rc::new(::std::cell::Cell::new(SmeltCompletion::Own));
        let body = own.clone();
        let generator: SmeltGenerator<f64, f64, f64> = SmeltGenerator::new(move |command| Ok(match command {
            SmeltGeneratorCommand::Return(_) => { body.set(SmeltCompletion::Own); SmeltGeneratorResult::Complete(0.0) }
            _ => SmeltGeneratorResult::Yielded(1.0),
        })).completing(own);
        generator.resume(SmeltGeneratorCommand::Next(None));
        generator.resume(SmeltGeneratorCommand::Return(Some(5.0)));
        assert_eq!(generator.completion.get(), SmeltCompletion::Own, "the body returned its own 0");
        generator.resume(SmeltGeneratorCommand::Return(Some(5.0)));
        assert_eq!(generator.completion.get(), SmeltCompletion::Finished, "it had finished before");
        let fresh: SmeltGenerator<f64, f64, f64> = SmeltGenerator::new(|_| Ok(SmeltGeneratorResult::Yielded(1.0)));
        fresh.resume(SmeltGeneratorCommand::Return(Some(5.0)));
        assert_eq!(fresh.completion.get(), SmeltCompletion::Returned, "one not entered yet ends with the value");
    }
}

mod vitest_family {
    use super::*;

    /// A mock counts its calls and records their arguments.
    #[test]
    fn a_mock_records_calls() {
        let mock = smelt_vitest_mock_new(None);
        assert!(smelt_vitest_mock_called_times(&mock, 0.0), "a new mock has no calls");
        let call = smelt_vitest_mock_callable(&mock).expect("a mock is callable");
        let _ = call(vec![SmeltUnknown::Number(1.0)]);
        assert!(smelt_vitest_mock_called_times(&mock, 1.0), "the call is counted");
        assert!(smelt_vitest_mock_called_with(&mock, vec![SmeltUnknown::Number(1.0)], true), "its arguments are recorded");
        assert!(!smelt_vitest_mock_called_with(&mock, vec![SmeltUnknown::Number(2.0)], true), "other arguments do not match");
    }
}

mod timer_family {
    use super::*;

    /// A cleared timer never fires, and a due one does.
    #[test]
    fn timers_fire_unless_cleared() {
        smelt_reset_timers();
        let fired = ::std::rc::Rc::new(::std::cell::Cell::new(0));
        let counter = ::std::rc::Rc::clone(&fired);
        let live: ::std::rc::Rc<::std::cell::RefCell<dyn FnMut() -> Result<(), Box<dyn std::error::Error>>>> =
            ::std::rc::Rc::new(::std::cell::RefCell::new(move || { counter.set(counter.get() + 1); Ok(()) }));
        let counter = ::std::rc::Rc::clone(&fired);
        let cancelled: ::std::rc::Rc<::std::cell::RefCell<dyn FnMut() -> Result<(), Box<dyn std::error::Error>>>> =
            ::std::rc::Rc::new(::std::cell::RefCell::new(move || { counter.set(counter.get() + 100); Ok(()) }));
        smelt_set_timeout(live, 0.0);
        let handle = smelt_set_timeout(cancelled, 0.0);
        smelt_clear_timeout(handle);
        assert!(smelt_fire_next_timers(), "a live timer was pending");
        assert_eq!(fired.get(), 1, "only the live timer fired");
        assert!(!smelt_fire_next_timers(), "nothing is left to fire");
    }

    /// Timers fire in due order, ties in scheduling order, and one a
    /// callback schedules waits for a later timer phase.
    #[test]
    fn timers_fire_in_due_then_scheduling_order() {
        smelt_reset_timers();
        let order = ::std::rc::Rc::new(::std::cell::RefCell::new(Vec::new()));
        let timer = |label: &'static str| -> ::std::rc::Rc<::std::cell::RefCell<dyn FnMut() -> Result<(), Box<dyn std::error::Error>>>> {
            let order = ::std::rc::Rc::clone(&order);
            ::std::rc::Rc::new(::std::cell::RefCell::new(move || { order.borrow_mut().push(label); Ok(()) }))
        };
        smelt_set_timeout(timer("late"), 20.0);
        smelt_set_timeout(timer("first"), 5.0);
        smelt_set_timeout(timer("second"), 5.0);
        while smelt_fire_next_timers() {}
        assert_eq!(*order.borrow(), ["first", "second", "late"]);
    }

    /// Clearing many timers costs nothing per remaining timer: 20 000 timers
    /// scheduled and 19 999 cleared leave one to fire, and the heap entries of
    /// the cleared ones are dropped as they surface.
    #[test]
    fn cleared_timers_are_skipped() {
        smelt_reset_timers();
        let fired = ::std::rc::Rc::new(::std::cell::Cell::new(0));
        let mut handles = Vec::new();
        for _ in 0..20_000 {
            let counter = ::std::rc::Rc::clone(&fired);
            let callback: ::std::rc::Rc<::std::cell::RefCell<dyn FnMut() -> Result<(), Box<dyn std::error::Error>>>> = ::std::rc::Rc::new(::std::cell::RefCell::new(move || { counter.set(counter.get() + 1); Ok(()) }));
            handles.push(smelt_set_timeout(callback, 1.0));
        }
        let kept = handles.pop();
        for handle in handles { smelt_clear_timeout(handle); }
        assert!(kept.is_some());
        while smelt_fire_next_timers() {}
        assert_eq!(fired.get(), 1, "only the timer left uncleared fired");
        assert!(SMELT_TIMER_HEAP.with(|heap| heap.borrow().is_empty()), "no stale entry is left behind");
    }
}

mod job_family {
    use super::*;

    /// Settled-promise reactions run in registration order on one FIFO queue,
    /// and a chain of 10 000 `then` links runs to its end (there is no pass
    /// cap) while each link is polled only once it is ready.
    #[test]
    fn a_long_reaction_chain_runs_to_its_end() {
        smelt_reset_jobs();
        let polls = ::std::rc::Rc::new(::std::cell::Cell::new(0_usize));
        let mut link: SmeltFuture<f64> = SmeltFuture::resolved(0.0);
        for _ in 0..10_000 {
            let source = link.clone();
            let polls = ::std::rc::Rc::clone(&polls);
            link = link.reaction(Box::pin(async move { polls.set(polls.get() + 1); Ok(source.smelt_reaction_read().await? + 1.0) }));
        }
        smelt_run_jobs();
        assert_eq!(link.smelt_settled().and_then(Result::ok), Some(10_000.0));
        assert_eq!(polls.get(), 10_000, "each link ran exactly once");
    }

    /// A job parked on a pending promise is not polled again until the
    /// promise settles: waiting costs nothing.
    #[test]
    fn a_parked_job_is_woken_by_its_promise() {
        smelt_reset_jobs();
        let (promise, settle) = SmeltFuture::<f64>::with_resolvers();
        let polls = ::std::rc::Rc::new(::std::cell::Cell::new(0_usize));
        let counter = ::std::rc::Rc::clone(&polls);
        let result = SmeltFuture::from_future_primed(Box::pin(async move { counter.set(counter.get() + 1); let value = promise.smelt_await().await?; counter.set(counter.get() + 1); Ok(value * 2.0) }));
        smelt_run_jobs();
        smelt_run_jobs();
        assert_eq!(polls.get(), 1, "the parked job ran only its first step");
        settle.smelt_settle(Ok(21.0));
        smelt_run_jobs();
        assert_eq!(result.smelt_settled().and_then(Result::ok), Some(42.0));
        assert_eq!(polls.get(), 2);
    }
}

mod byte_family {
    use super::*;

    /// Two views over one buffer see each other's writes.
    #[test]
    fn views_share_their_buffer() {
        let view = SmeltTypedArray::with_length(SmeltTypedArrayKind::Uint8, 4);
        let sub = view.subarray(1, Some(3));
        sub.set_index(0.0, 7.0);
        assert_eq!(view.get(1.0), Some(7.0), "a subarray writes through to its buffer");
        assert_eq!(sub.length(), 2.0, "a subarray has its own length");
    }

    /// An element width reinterprets the same bytes, little-endian.
    #[test]
    fn a_kind_decodes_its_width() {
        let view = SmeltTypedArray::with_bytes(SmeltTypedArrayKind::Uint16, vec![0x34, 0x12]);
        assert_eq!(view.get(0.0), Some(f64::from(0x1234_u16)), "two bytes make one element");
    }

    /// `Uint8Array` truncates and `Uint8ClampedArray` clamps.
    #[test]
    fn stores_follow_the_element_type() {
        let wrapped = SmeltTypedArray::with_elements(SmeltTypedArrayKind::Uint8, &[257.0]);
        let clamped = SmeltTypedArray::with_elements(SmeltTypedArrayKind::Uint8Clamped, &[257.0]);
        assert_eq!(wrapped.get(0.0), Some(1.0), "a store wraps modulo 256");
        assert_eq!(clamped.get(0.0), Some(255.0), "a clamped store saturates");
    }

    /// `DataView` reads either byte order from the same buffer.
    #[test]
    fn a_data_view_honours_endianness() {
        let buffer = SmeltArrayBuffer::from_bytes(vec![0x12, 0x34]);
        let view = SmeltDataView::over_buffer(&buffer, 0, None);
        assert_eq!(view.get(SmeltTypedArrayKind::Uint16, 0, false), f64::from(0x1234_u16), "big-endian");
        assert_eq!(view.get(SmeltTypedArrayKind::Uint16, 0, true), f64::from(0x3412_u16), "little-endian");
    }

    /// A `SharedArrayBuffer` reports its species.
    #[test]
    fn shared_storage_reports_its_species() {
        assert_eq!(SmeltArrayBuffer::new_shared(1).class_name(), "SharedArrayBuffer", "shared");
        assert_eq!(SmeltArrayBuffer::new(1).class_name(), "ArrayBuffer", "plain");
    }

    /// `TextEncoder` writes UTF-8 and `TextDecoder` reads it back.
    #[test]
    fn text_codecs_round_trip_utf8() {
        let bytes = SmeltTextEncoder::new().encode("é");
        assert_eq!(bytes.length(), 2.0, "é is two UTF-8 bytes");
    }
}

mod number_family {
    use super::*;

    /// `Number::toString`, at the spec's notation boundaries.
    #[test]
    fn numbers_format_like_javascript() {
        for (value, expected) in [
            (0.0, "0"),
            (-0.0, "0"),
            (1.0, "1"),
            (1.5, "1.5"),
            (1e21, "1e+21"),
            (1e20, "100000000000000000000"),
            (1e-7, "1e-7"),
            (0.000001, "0.000001"),
            (f64::NAN, "NaN"),
            (f64::INFINITY, "Infinity"),
            (f64::NEG_INFINITY, "-Infinity"),
        ] {
            assert_eq!(smelt_number_to_string(value), expected, "{value:?}");
        }
    }

    /// `console.log(-0)` is the one place `-0` shows.
    #[test]
    fn console_keeps_negative_zero() {
        assert_eq!(smelt_console_number(-0.0), "-0", "console prints the sign");
    }

    /// `StringToNumber`: whitespace, hex, and what is not a number.
    #[test]
    fn strings_parse_like_javascript() {
        assert_eq!(smelt_string_to_number("  12 "), 12.0, "whitespace trims");
        assert_eq!(smelt_string_to_number(""), 0.0, "the empty string is 0");
        assert_eq!(smelt_string_to_number("0x10"), 16.0, "hex literals parse");
        assert!(smelt_string_to_number("12px").is_nan(), "trailing text is NaN");
    }

    /// `parseInt` reads the longest digit prefix, detects `0x` only for radix
    /// 0 or 16, and keeps the sign of a zero.
    #[test]
    fn parse_int_reads_a_prefix_like_javascript() {
        assert_eq!(smelt_parse_int("12px", 0.0), 12.0, "trailing text is ignored");
        assert_eq!(smelt_parse_int(" 3.7", 0.0), 3.0, "the fraction is not a digit");
        assert_eq!(smelt_parse_int("0x10", 0.0), 16.0, "an absent radix detects hex");
        assert_eq!(smelt_parse_int("0x10", 10.0), 0.0, "radix 10 stops at the x");
        assert_eq!(smelt_parse_int("-0x1F", 16.0), -31.0, "radix 16 strips the prefix");
        assert!(smelt_parse_int("-0", 10.0).is_sign_negative(), "-0 keeps its sign");
        assert!(smelt_parse_int("10", 1.0).is_nan(), "radix 1 is out of range");
        assert_eq!(smelt_parse_int("10", 4_294_967_298.0), 2.0, "the radix wraps through ToInt32");
        assert_eq!(smelt_parse_int("99999999999999999999", 0.0), 1e20, "beyond i64 it still rounds");
        assert!(smelt_parse_int("Infinity", 0.0).is_nan(), "Infinity is not a digit");
    }

    /// `parseFloat` reads the longest decimal-literal prefix.
    #[test]
    fn parse_float_reads_a_prefix_like_javascript() {
        assert_eq!(smelt_parse_float("12px"), 12.0, "trailing text is ignored");
        assert_eq!(smelt_parse_float(".5e1x"), 5.0, "a bare fraction and exponent");
        assert_eq!(smelt_parse_float("1e"), 1.0, "an exponent with no digits is dropped");
        assert_eq!(smelt_parse_float("0x10"), 0.0, "no hex");
        assert_eq!(smelt_parse_float("-Infinityx"), f64::NEG_INFINITY, "signed Infinity");
        assert!(smelt_parse_float(".").is_nan(), "a lone dot has no digits");
        assert!(smelt_parse_float("-").is_nan(), "a lone sign has no digits");
    }

    /// `Math.round` rounds a tie toward +∞ and keeps `-0`.
    #[test]
    fn math_round_ties_toward_positive_infinity() {
        assert_eq!(smelt_math_round(-1.5), -1.0, "the tie goes up");
        assert_eq!(smelt_math_round(2.5), 3.0, "and up here too");
        assert!(smelt_math_round(-0.4).is_sign_negative(), "-0 keeps its sign");
    }

    /// The integer path of `%` answers what `fmod` does, sign of zero included.
    #[test]
    fn number_remainder_is_fmod() {
        let whole = [0.0, 1.0, 2.0, 3.0, 7.0, 700.0, 2_147_483_647.0, 9_007_199_254_740_993.0];
        let wide = [9_223_372_036_854_774_784.0, 9_223_372_036_854_775_808.0, 1e300, f64::MAX];
        let other = [0.5, 1.5, 5e-324, 0.1, f64::INFINITY, f64::NAN];
        let positive = whole.iter().chain(&wide).chain(&other).copied();
        let values: Vec<f64> = positive.flat_map(|value| [value, -value]).collect();
        for dividend in &values {
            for divisor in &values {
                let (ours, fmod) = (smelt_number_remainder(*dividend, *divisor), dividend % divisor);
                let same = ours.to_bits() == fmod.to_bits() || (ours.is_nan() && fmod.is_nan());
                assert!(same, "{dividend} % {divisor}: {ours}, not {fmod}");
            }
        }
    }

    /// `Math.max`/`Math.min` answer `NaN` when either operand is `NaN`, and
    /// order `-0` below `+0`.
    #[test]
    fn math_extrema_propagate_nan_and_order_signed_zero() {
        assert!(smelt_math_max(1.0, f64::NAN).is_nan(), "NaN on the right");
        assert!(smelt_math_max(f64::NAN, 1.0).is_nan(), "NaN on the left");
        assert!(smelt_math_min(3.0, f64::NAN).is_nan(), "min propagates too");
        assert!(smelt_math_max(-0.0, 0.0).is_sign_positive(), "+0 is the larger zero");
        assert!(smelt_math_max(0.0, -0.0).is_sign_positive(), "in either order");
        assert!(smelt_math_min(0.0, -0.0).is_sign_negative(), "-0 is the smaller zero");
        assert!(smelt_math_min(-0.0, 0.0).is_sign_negative(), "in either order");
        assert_eq!(smelt_math_max(2.0, 5.0), 5.0);
        assert_eq!(smelt_math_min(2.0, f64::NEG_INFINITY), f64::NEG_INFINITY);
    }

    /// `bigint` division by zero is a `RangeError`, not a panic.
    #[test]
    fn bigint_division_reports_range_error() {
        let one = ::num_bigint::BigInt::from(1);
        let zero = ::num_bigint::BigInt::from(0);
        assert!(smelt_bigint_div(&one, &zero).is_err(), "1n / 0n throws");
        let seven = ::num_bigint::BigInt::from(7);
        let two = ::num_bigint::BigInt::from(2);
        assert_eq!(smelt_bigint_div(&seven, &two).expect("a real division"), ::num_bigint::BigInt::from(3), "division truncates");
    }
}

mod regexp_family {
    use super::*;

    /// A match, and a replacement that finds nothing, share the searched text:
    /// a copy for each match would make a scan of a long text quadratic.
    #[test]
    fn a_search_does_not_copy_its_text() {
        let text = JsString::from("a1 b2");
        let same = |other: &JsString| std::ptr::eq(text.units(), other.units());
        let digits = SmeltRegExp::new("\\d", "g");
        assert!(digits.exec(&text).is_some_and(|found| same(&found.input_owned())));
        assert!(digits.match_string(&text).is_some_and(|found| same(&found.input_owned())));
        assert!(digits.match_all_indices(&text).iter().all(|found| same(&found.input_owned())));
        digits.replace_with(&text, |found| { assert!(same(&found.input_owned())); JsString::new() });
        assert!(same(&SmeltRegExp::new("x", "g").replace_string(&text, JsString::from("-"))));
    }

    /// `lastIndex` advances on a global regexp, which is what makes `exec` loop.
    #[test]
    fn a_global_regexp_matches_every_occurrence() {
        let regexp = SmeltRegExp::new("a".to_owned(), "g".to_owned());
        assert_eq!(regexp.replace_string(JsString::from("banana"), JsString::from("o")), "bonono", "`g` replaces all");
        let once = SmeltRegExp::new("a".to_owned(), String::new());
        assert_eq!(once.replace_string(JsString::from("banana"), JsString::from("o")), "bonana", "without `g` only the first");
    }

    /// Case folding is the `i` flag's job.
    #[test]
    fn flags_change_matching() {
        assert!(SmeltRegExp::new("ABC".to_owned(), "i".to_owned()).test(JsString::from("abc")), "`i` folds case");
        assert!(!SmeltRegExp::new("ABC".to_owned(), String::new()).test(JsString::from("abc")), "without it, case counts");
    }

    /// Each evaluation of a literal is an object of its own over one compiled pattern.
    #[test]
    fn a_literal_shares_its_pattern_and_nothing_else() {
        let literal = || smelt_regex!("a", "g");
        let (one, two) = (literal(), literal());
        assert!(one.test(JsString::from("aa")) && one.test(JsString::from("aa")), "the first finds both");
        assert_ne!(one.id, two.id, "two objects");
        assert_eq!((*one.last_index.borrow(), *two.last_index.borrow(), *literal().last_index.borrow()), (2, 0, 0), "each with its own place");
        assert!(::std::rc::Rc::ptr_eq(&one.compiled(), &two.compiled()), "one compiled pattern");
    }

    /// The enum of a union of string literals is its text wherever it is looked at.
    #[test]
    fn a_variant_is_its_text() {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        enum Mode { Fast, VerySlow }
        smelt_variants!(Mode { Fast = "fast", VerySlow = "very slow" });
        smelt_inspect_variants!(Mode);
        for (mode, text) in [(Mode::Fast, "fast"), (Mode::VerySlow, "very slow")] {
            assert_eq!(mode.text(), *text);
            assert_eq!(Mode::of_text(&mode.text()), mode);
            assert_eq!(<Mode as SmeltFromUnknown>::smelt_from_unknown(mode.into_smelt_unknown()), mode);
            assert_eq!(serde_json::to_string(&mode).unwrap(), format!("\"{text}\""));
            assert_eq!(mode.smelt_console_text(), text);
        }
        assert!(serde_json::from_str::<Mode>("\"other\"").is_err(), "no text of the union");
        assert!(serde_json::from_str::<Mode>("\"very slow\"").is_ok_and(|mode| mode == Mode::VerySlow));
    }

    /// Evaluations of a string literal share one text, which no holder can change.
    #[test]
    fn a_string_literal_is_built_once() {
        let literal = || smelt_text!("row");
        assert!(::std::ptr::eq(literal(), literal()), "one text");
        let mut grown = literal().clone();
        grown += &JsString::from("s");
        assert_eq!((grown.to_string(), literal().to_string()), ("rows".to_owned(), "row".to_owned()));
        assert_eq!(smelt_text!([0xD83D]).len(), 1, "a lone surrogate");
    }

    /// A destructor that runs while its thread ends can still evaluate a literal,
    /// its first evaluation included.
    #[test]
    fn a_string_literal_outlives_thread_locals() {
        struct Last(::std::sync::mpsc::Sender<String>);
        impl Drop for Last {
            fn drop(&mut self) { let _sent = self.0.send(smelt_text!("bye").to_string()); }
        }
        thread_local! { static LAST: ::std::cell::RefCell<Option<Last>> = const { ::std::cell::RefCell::new(None) }; }
        let (sender, receiver) = ::std::sync::mpsc::channel();
        ::std::thread::spawn(move || LAST.with(|last| *last.borrow_mut() = Some(Last(sender)))).join().expect("the thread ends");
        assert_eq!(receiver.recv().as_deref(), Ok("bye"));
    }

    /// A chain of any length is freed with the stack of one link, also while its thread ends; a
    /// link something else holds stays, and a taken one is moved.
    #[test]
    fn a_nested_value_of_any_depth_is_freed() {
        #[derive(Clone)]
        struct Link(usize, Option<SmeltNested<Self>>, ::std::rc::Rc<()>);
        thread_local! { static LAST: ::std::cell::RefCell<Option<Link>> = const { ::std::cell::RefCell::new(None) }; }
        let links = || {
            let mark = ::std::rc::Rc::new(());
            let chain = (1..200_000).fold(Link(0, None, mark.clone()), |link, at| Link(at, Some(SmeltNested::new(link)), mark.clone()));
            (chain, mark)
        };
        let (Link(at, next, own), mark) = links();
        let second = next.map(SmeltNested::take);
        let third = second.as_ref().and_then(|link| link.1.clone());
        drop((own, second));
        assert_eq!((at, third.as_ref().map(|link| link.0)), (199_999, Some(199_997)));
        assert_eq!(::std::rc::Rc::strong_count(&mark), 199_999, "the links behind a held one stay");
        drop(third);
        assert_eq!(::std::rc::Rc::strong_count(&mark), 1, "every link is freed");
        ::std::thread::spawn(move || LAST.set(Some(links().0))).join().expect("the thread ends");
    }

    /// A chain of wide tuples, each holding the next one in a list, is freed in a thread with a
    /// stack of 256 KB.
    #[test]
    fn wide_nested_values_are_freed_on_a_small_stack() {
        struct Row(Option<SmeltNested<(::std::rc::Rc<()>, [Option<String>; 8], [u64; 32], SmeltList<Self>)>>);
        let free = || {
            let mark = ::std::rc::Rc::new(());
            let text = || ::std::array::from_fn(|at| Some(at.to_string()));
            let rows = (0..20_000).fold(Row(None), |row, _| Row(Some(SmeltNested::new((mark.clone(), text(), [0; 32], SmeltList::from(vec![row]))))));
            drop(rows);
            ::std::rc::Rc::strong_count(&mark)
        };
        let worker = ::std::thread::Builder::new().stack_size(256 << 10).spawn(free).expect("a thread starts");
        assert_eq!(worker.join().expect("the stack is enough"), 1, "every row is freed");
    }

    /// `source` and `flags` read back as JavaScript spells them.
    #[test]
    fn a_pattern_reads_back_as_a_literal_spells_it() {
        let source = |pattern: &str| SmeltRegExp::new(pattern, "").source.to_string();
        assert_eq!([source(""), source("a/b[/]"), source("\n"), source("\\\n[\u{2028}]")], ["(?:)", "a\\/b[/]", "\\n", "\\n[\\u2028]"]);
        assert_eq!(&*SmeltRegExp::new("a", "yig").flags, "giy", "the getter's order");
    }

    /// Without `u` a pattern and its subject are code units, so `.` matches one
    /// surrogate half and an astral literal is its two halves; with `u` both
    /// are code points. Every index is a code unit index.
    #[test]
    fn matching_counts_code_units_like_javascript() {
        let emoji = JsString::from("😀x");
        let dot = SmeltRegExp::new("^.$", "");
        assert!(!dot.test(JsString::from("😀")), "without `u`, `.` is one code unit");
        assert!(SmeltRegExp::new("^.$", "u").test(JsString::from("😀")), "with `u`, `.` is a code point");
        assert_eq!(SmeltRegExp::new("😀", "g").replace_string(JsString::from("a😀b😀"), JsString::from("[$&]")), "a[😀]b[😀]", "an astral literal matches its halves");
        let cut = SmeltRegExp::new(".", "").replace_string(&emoji, JsString::from("#"));
        assert_eq!(cut.units(), &[u16::from(b'#'), 0xDE00, u16::from(b'x')], "replacing one unit leaves the lone low half");
        assert_eq!(SmeltRegExp::new("x", "").search_index(&emoji), Some(2), "a search answers a code unit index");
        let lone = JsString::from_units(&[0xD83D, u16::from(b'a')]);
        assert_eq!(SmeltRegExp::new("a", "").search_index(&lone), Some(1), "a lone half in the subject is an ordinary unit");
    }

    /// `@@split`: captures join the pieces, an empty match at a piece's start is
    /// skipped, and an empty subject is `[""]` unless the regexp matches it.
    #[test]
    fn split_follows_the_specification() {
        let pieces = |pattern: &str, text: &str| SmeltRegExp::new(pattern, "").split_string(JsString::from(text)).iter().map(SmeltJsText::to_string_lossy).collect::<Vec<_>>();
        assert_eq!(pieces("(\\d)", "a1b2c"), ["a", "1", "b", "2", "c"], "a capture joins the pieces");
        assert_eq!(pieces("(?:)", "ab"), ["a", "b"], "an empty match splits between units");
        assert_eq!(pieces("x", ""), [""], "an empty subject is one empty piece");
        assert!(pieces("(?:)", "").is_empty(), "unless the regexp matches it");
    }

    /// A sticky regexp matches only at `lastIndex` and moves it past the match;
    /// a failed stateful search rewinds it to 0.
    #[test]
    fn sticky_matches_only_at_last_index() {
        let sticky = SmeltRegExp::new("b", "y");
        *sticky.last_index.borrow_mut() = 1;
        assert!(sticky.test(JsString::from("abc")), "`b` is at index 1");
        assert_eq!(*sticky.last_index.borrow(), 2, "lastIndex moves past it");
        assert!(!sticky.test(JsString::from("abc")), "`c` is not `b`");
        assert_eq!(*sticky.last_index.borrow(), 0, "a failed search rewinds");
    }
}

mod host_family {
    use super::*;

    /// `Headers` names are case-insensitive, and `append` joins with a comma.
    #[test]
    fn headers_fold_case_and_join() {
        let headers = SmeltHeaders::new();
        headers.append("X-Test", "a");
        headers.append("x-test", "b");
        assert_eq!(headers.get("X-TEST").as_deref(), Some("a, b"), "repeated names combine");
        assert!(headers.has("x-TEST"), "`has` folds case");
        headers.delete("X-test");
        assert!(!headers.has("x-test"), "`delete` folds case");
    }

    /// A `URL` parses, resolves against a base, and rejects garbage.
    #[test]
    fn urls_parse_and_resolve() {
        let url = SmeltUrl::parse("/b?x=1", Some("https://example.test/a")).expect("a relative URL resolves");
        assert_eq!(url.href(), "https://example.test/b?x=1", "the base supplies the rest");
        assert_eq!(url.origin(), "https://example.test", "the origin is scheme and host");
        assert!(SmeltUrl::parse("not a url", None).is_none(), "garbage does not parse");
    }

    /// `Date` is a time value; an invalid date reads NaN and survives.
    #[test]
    fn dates_clip_and_format() {
        assert_eq!(SmeltDate::new(0.0).to_iso_string(), "1970-01-01T00:00:00.000Z", "the epoch");
        assert!(SmeltDate::new(f64::NAN).get_time().is_nan(), "an invalid date holds NaN");
        assert!(SmeltDate::new(9e15).get_time().is_nan(), "past the range clips to NaN");
    }

    /// The texts of a date whose answer depends on no time zone, as V8 reads them.
    #[test]
    fn date_texts_are_read_as_v8_reads_them() {
        for (text, time) in [
            ("2026", 1_767_225_600_000.0),
            ("2026-05", 1_777_593_600_000.0),
            ("2026-02-30", 1_772_409_600_000.0),
            ("20 May 2026 10:00:00 GMT", 1_779_271_200_000.0),
            ("2026-05-20T24:00Z", 1_779_321_600_000.0),
            ("2026-05-20T10:00:00.1239+02:00", 1_779_264_000_123.0),
            ("+275760-09-13", 8.64e15),
            ("-271821-04-20", -8.64e15),
            ("2026-05-20\0 and more", 1_779_235_200_000.0),
        ] {
            assert_eq!(smelt_date_from_text(JsString::from(text)), time, "{text:?}");
        }
        for text in ["", "abc", "-000000", "2026-05-20T10", "2026-05-20T24:01Z", "+275760-09-13T00:00:00.001Z", "20 May 2026 10:00 CEST"] {
            assert!(smelt_date_from_text(JsString::from(text)).is_nan(), "{text:?} is no date");
        }
    }

    /// A setter through `DateLike` writes the date an erased value holds: the
    /// `Date` it was made from, or the marker record of a `Date` subclass.
    #[test]
    fn an_erased_date_is_written_where_it_keeps_its_time() {
        let date = SmeltDate::new(1.0);
        let erased = date.clone().into_smelt_unknown();
        assert_eq!(erased.set_smelt_time(5.0), 5.0, "the setter answers the time value");
        assert_eq!(date.get_time(), 5.0, "the date sees it");
        let record = SmeltUnknown::Object(SmeltObject::new(Vec::from([
            ("__smelt_date".to_owned(), SmeltUnknown::Number(1.0)),
            ("crop".to_owned(), SmeltUnknown::Number(2.0)),
        ])));
        let same = record.clone();
        assert!(same.set_smelt_time(9e15).is_nan(), "past the range clips to NaN");
        record.set_smelt_time(7.0);
        assert_eq!(same.smelt_date().get_time(), 7.0, "a clone of the record is the same date");
    }

    /// `node:path` normalizes like POSIX `path`.
    #[test]
    fn paths_normalize_like_node() {
        assert_eq!(smelt_path_normalize("/a/b/../c/./d"), "/a/c/d", "dot segments fold");
        assert_eq!(smelt_path_join(&["a".to_owned(), "..".to_owned(), "b".to_owned()]), "b", "join normalizes");
        assert_eq!(smelt_path_dirname("/a/b.txt"), "/a", "dirname");
        assert_eq!(smelt_path_basename("/a/b.txt", Some(".txt")), "b", "basename drops the suffix");
        assert_eq!(smelt_path_relative("/a/b", "/a/c"), "../c", "relative walks up");
    }

    /// The hashes answer their published test vectors.
    #[test]
    fn hashes_answer_their_vectors() {
        let hash = smelt_hash_create("sha256").expect("sha256 is supported");
        let hash = smelt_hash_update_text(&hash, "abc", "utf8").expect("the update runs");
        assert_eq!(
            smelt_hash_digest_text(&hash, "hex").expect("the digest runs"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            "SHA-256 of abc"
        );
        assert!(smelt_hash_create("no-such-hash").is_err(), "an unknown algorithm throws");
    }

    /// `crypto.subtle.digest` answers its vector, in an `ArrayBuffer`.
    #[test]
    fn digest_answers_its_vector() {
        let digest = smelt_crypto_digest("SHA-1", b"abc").expect("SHA-1 is supported");
        assert_eq!(digest.to_bytes().first().copied(), Some(0xa9), "SHA-1 of abc starts a9");
        assert_eq!(digest.byte_length(), 20.0, "a SHA-1 digest is 20 bytes");
    }

    /// An `EventEmitter` calls listeners in order and drops a `once` after firing.
    #[test]
    fn an_emitter_fires_and_forgets_once_listeners() {
        let emitter = SmeltEventEmitter::new();
        let calls = ::std::rc::Rc::new(::std::cell::Cell::new(0));
        let counter = ::std::rc::Rc::clone(&calls);
        emitter.add("e", ::std::rc::Rc::new(move |_| { counter.set(counter.get() + 1); Ok(SmeltUnknown::Undefined) }), true);
        assert!(emitter.emit("e", Vec::new()).expect("the emit runs"), "a listener answered");
        assert!(!emitter.emit("e", Vec::new()).expect("the emit runs"), "a `once` listener is gone");
        assert_eq!(calls.get(), 1, "it ran once");
    }

    /// `node:sqlite` stores and reads a row back through the carrier.
    #[test]
    fn sqlite_round_trips_a_row() {
        let db = SmeltSqliteDatabase::open(":memory:").expect("an in-memory database opens");
        db.exec("CREATE TABLE t (a INTEGER); INSERT INTO t VALUES (7);").expect("the script runs");
        let statement = db.prepare("SELECT a FROM t").expect("the query prepares");
        let row = statement.smelt_sqlite_get(&[]).expect("the query runs");
        assert!(matches!(smelt_get_unknown_field(&row, "a"), SmeltUnknown::Number(value) if value == 7.0), "the column reads back");
    }

    /// A blob holds its bytes and a form holds its entries in order.
    #[test]
    fn blobs_and_forms_hold_their_contents() {
        let blob = SmeltBlob::from_string_parts(vec!["ab".to_owned(), "c".to_owned()], "text/plain".to_owned(), None::<String>, None);
        assert_eq!(blob.size(), 3.0, "parts concatenate");
        let form = SmeltFormData::new();
        form.append("k", SmeltFormDataValue::Text("v".to_owned()));
        assert_eq!(form.get("k").map(|value| value.to_text()).as_deref(), Some("v"), "a field reads back");
    }
}

mod thrown_family {
    use super::*;

    /// A thrown value keeps its identity through the `Box<dyn Error>` channel.
    #[test]
    fn a_thrown_value_survives_the_error_channel() {
        let error = object(&[("message", text("boom"))]);
        let value = SmeltUnknown::Object(error);
        let boxed = smelt_throw(value.clone());
        assert!(smelt_thrown_value(&*boxed).js_strict_eq(&value), "the catch sees the same object");
        assert_eq!(smelt_thrown_message(&value), "boom", "its message reads back");
    }
}

mod js_string_family {
    use super::*;

    /// Builds a string from its code units.
    fn units(code_units: &[u16]) -> JsString {
        JsString::from_units(code_units)
    }

    /// Widening ASCII and comparing with a host literal must agree with
    /// exact UTF-16 equality, including embedded NULs and surrogate halves.
    #[test]
    fn host_string_fast_paths_preserve_units() {
        let ascii: String = (0..=127_u8).map(char::from).collect();
        let samples = ["", "a", "a\0", "é", "e\u{301}", "😀", ascii.as_str()];
        for left in samples {
            let text = JsString::from(left);
            assert_eq!(text.units(), left.encode_utf16().collect::<Vec<_>>(), "units of {left:?}");
            for right in samples {
                assert_eq!(text.eq_str(right), left == right, "{left:?} vs {right:?}");
            }
        }
        assert!(!units(&[0x0141]).eq_str("A"), "high byte matters");
        assert!(!units(&[0xd800]).eq_str("�"), "a lone surrogate stays distinct");
    }

    /// `"😀".slice(0, 1)` is the lone leading half, and the halves join back.
    #[test]
    fn a_cut_pair_leaves_lone_halves() {
        let emoji = JsString::from("😀");
        assert_eq!(emoji.len(), 2, "a pair is two code units");
        let (lead, trail) = (emoji.slice(0, 1), emoji.slice(1, 2));
        assert_eq!(lead.units(), [0xD83D], "the leading half alone");
        assert_eq!(trail.units(), [0xDE00], "the trailing half alone");
        assert_eq!(lead.clone() + &trail, emoji, "the halves join back to the pair");
        assert_eq!(emoji.char_at(1), Some(units(&[0xDE00])), "s[1] is the trailing half");
        assert!(!lead.is_well_formed(), "a lone half is not well formed");
        assert_eq!(lead.to_well_formed(), "\u{FFFD}", "toWellFormed replaces a lone half");
    }

    /// `length`, `charCodeAt` and `codePointAt` count code units.
    #[test]
    fn indices_count_code_units() {
        let text = JsString::from("aé😀b");
        assert_eq!(text.len(), 5, "length");
        assert_eq!(text.unit_at(2), Some(0xD83D), "charCodeAt at a leading half");
        assert_eq!(text.code_point_at(2), Some(0x1F600), "codePointAt at a leading half is the pair");
        assert_eq!(text.code_point_at(3), Some(0xDE00), "codePointAt at a trailing half is the unit");
        assert_eq!(text.unit_at(5), None, "past the end");
        assert_eq!(text.slice(1, 99), "é😀b", "an end past the length clamps");
        assert_eq!(text.slice(3, 1), "", "an end before the start is empty");
        assert_eq!(text.code_point_strings(), vec![JsString::from("a"), JsString::from("é"), JsString::from("😀"), JsString::from("b")], "[...s] keeps pairs whole");
    }

    /// `indexOf`/`lastIndexOf`, including JavaScript's empty-needle answers.
    #[test]
    fn searches_answer_like_javascript() {
        let text = JsString::from("a😀ba😀b");
        let needle = JsString::from("😀b");
        assert_eq!(text.index_of(&needle, 0), Some(1), "first occurrence");
        assert_eq!(text.index_of(&needle, 2), Some(5), "from skips the first");
        assert_eq!(text.index_of(&needle, 99), None, "from past the end");
        assert_eq!(text.index_of("", 3), Some(3), "an empty needle is found at from");
        assert_eq!(text.index_of("", 99), Some(8), "...clamped to the length");
        assert_eq!(text.last_index_of(&needle, usize::MAX), Some(5), "last occurrence");
        assert_eq!(text.last_index_of(&needle, 4), Some(1), "at or before from");
        assert_eq!(text.index_of(units(&[0xDE00]), 0), Some(2), "a lone half matches inside a pair");
        assert!(text.contains("ba"), "includes");
        assert!(text.starts_with("a😀") && text.ends_with("😀b"), "prefix and suffix");
    }

    /// Order is by code unit: U+1F600 (`D83D DE00`) sorts before U+FFFF, the
    /// reverse of code-point order.
    #[test]
    fn order_is_by_code_unit() {
        let mut words: Vec<JsString> = ["\u{FFFF}", "😀", "a", "é"].into_iter().map(JsString::from).collect();
        words.sort();
        let sorted: Vec<String> = words.iter().map(SmeltJsText::to_string_lossy).collect();
        assert_eq!(sorted, ["a", "é", "😀", "\u{FFFF}"], "JavaScript's sort order");
        let (emoji, last_bmp) = (JsString::from("😀"), JsString::from("\u{FFFF}"));
        assert!(emoji < last_bmp, "\"😀\" < \"\\uFFFF\"");
    }

    /// A JavaScript string key's property-store hash and fingerprint are the
    /// byte functions' over its code units' little-endian bytes, at every
    /// tail length a word can leave and across a surrogate pair.
    #[test]
    fn property_key_hash_is_the_hash_of_its_le_bytes() {
        for text in ["", "a", "ab", "abc", "abcd", "abcde", "abcdefgh", "abcdefghi", "😀x", "\u{FFFF}z0123456789"] {
            let key = JsString::from(text);
            let bytes: Vec<u8> = key.units().iter().flat_map(|unit| unit.to_le_bytes()).collect();
            assert_eq!(key.smelt_key_hash(), smelt_field_hash_bytes(&bytes), "hash of {text:?}");
            assert_eq!(key.smelt_key_fingerprint(), smelt_field_fingerprint(&bytes), "fingerprint of {text:?}");
        }
    }

    /// A map keyed by `JsString` finds a key by its borrowed code units, and a lone
    /// half from `slice` is the same key as a literal one.
    #[test]
    fn keys_hash_by_code_unit() {
        use ::std::hash::{BuildHasher as _, Hash as _};
        let mut map = ::std::collections::HashMap::new();
        map.insert(units(&[0xD83D]), 1);
        let half = JsString::from("😀").slice(0, 1);
        assert_eq!(map.get(half.units()), Some(&1), "lookup by code units");
        assert_eq!(map.get(&half), Some(&1), "lookup by &JsString");
        let state = ::std::collections::hash_map::RandomState::new();
        let hash_of = |value: &dyn Fn(&mut ::std::collections::hash_map::DefaultHasher)| {
            let mut hasher = state.build_hasher();
            value(&mut hasher);
            ::std::hash::Hasher::finish(&hasher)
        };
        let owned = JsString::from("key");
        assert_eq!(hash_of(&|hasher| owned.hash(hasher)), hash_of(&|hasher| owned.units().hash(hasher)), "Borrow<[u16]> requires equal hashes");
    }

    /// A clone shares the buffer; appending to a shared handle copies it and
    /// leaves the other handle unchanged.
    #[test]
    fn clones_share_and_appends_copy_on_write() {
        let original = JsString::from("abc");
        let alias = original.clone();
        assert_eq!(original.units().as_ptr(), alias.units().as_ptr(), "a clone shares the buffer");
        let extended = alias + &JsString::from("d");
        assert_eq!(original, "abc", "the shared handle is unchanged");
        assert_eq!(extended, "abcd", "the appended copy");
        assert_ne!(original.units().as_ptr(), extended.units().as_ptr(), "a shared buffer was copied");
    }

    /// `text = text + &piece` with the only handle appends in place: over many
    /// appends the buffer moves only when it grows, a logarithmic number of
    /// times. A copy per append would move it every time and make the loop
    /// quadratic.
    #[test]
    fn an_owned_string_shares_its_buffer_and_a_view_copies() {
        let text = JsString::from("shared");
        let shared = text.to_js_string();
        assert_eq!(shared.units().as_ptr(), text.units().as_ptr(), "a JsString's to_js_string is a clone of the handle");
        assert_eq!((&text).to_js_string().units().as_ptr(), text.units().as_ptr(), "a reference forwards to the JsString");
        let copied = text.as_js_str().to_js_string();
        assert_ne!(copied.units().as_ptr(), text.units().as_ptr(), "a view's to_js_string owns a copy");
        assert_eq!(copied, text);
    }

    #[test]
    #[expect(clippy::assign_op_pattern, reason = "the emitter's spelling of `text += piece`")]
    fn a_unique_builder_appends_in_place() {
        let piece = JsString::from("xy");
        let mut text = JsString::new();
        let (mut moves, mut last) = (0, text.units().as_ptr());
        for _ in 0..10_000 {
            text = text + &piece;
            if text.units().as_ptr() != last {
                moves += 1;
                last = text.units().as_ptr();
            }
        }
        assert_eq!(text.len(), 20_000, "every append landed");
        assert!(moves <= 20, "the buffer moved {moves} times: appends are copying");
    }

    /// stdout is UTF-8: a lone half prints as U+FFFD. `Debug` shows it escaped.
    #[test]
    fn display_is_lossy_and_debug_escapes() {
        let text = units(&[0x61, 0xD83D, 0x62]);
        assert_eq!(text.to_string(), "a\u{FFFD}b", "Display");
        assert_eq!(format!("{text:?}"), "\"a\\u{d83d}b\"", "Debug");
        let long = JsString::from("é".repeat(300).as_str());
        assert_eq!(long.to_string(), "é".repeat(300), "Display across its chunk buffer");
        assert_eq!(text.to_str_exact(), None, "no exact UTF-8 for a lone half");
        assert_eq!(JsString::from("ok").to_str_exact().as_deref(), Some("ok"), "exact UTF-8");
    }

    /// Case mapping follows Unicode's default rules and passes a lone half
    /// through.
    #[test]
    fn case_mapping_passes_lone_halves_through() {
        assert_eq!(JsString::from("straße").to_upper_case(), "STRASSE", "special casing");
        assert_eq!(JsString::from("ΣΑΣ").to_lower_case(), "σας", "final sigma");
        let mixed = units(&[0x61, 0xD83D, 0x62]);
        assert_eq!(mixed.to_upper_case().units(), [0x41, 0xD83D, 0x42], "a lone half is unchanged");
    }

    /// `split`, `replaceAll`, `trim` and `repeat` over code units.
    #[test]
    fn transforms_work_on_code_units() {
        let text = JsString::from("a,b,,c");
        assert_eq!(text.split(",", usize::MAX), ["a", "b", "", "c"].map(JsString::from), "split");
        assert_eq!(text.split(",", 2), ["a", "b"].map(JsString::from), "split with a limit");
        assert_eq!(JsString::from("😀").split("", usize::MAX), vec![units(&[0xD83D]), units(&[0xDE00])], "split(\"\") gives code units");
        assert_eq!(JsString::from("ab").replace_all("", JsString::from("-")), "-a-b-", "an empty pattern");
        assert_eq!(text.replace_all(",", JsString::from(";")), "a;b;;c", "replaceAll");
        assert_eq!(text.replace_first(",", JsString::from(";")), "a;b,,c", "replace");
        assert_eq!(JsString::from("\u{FEFF}\u{a0} x \n").trim(), "x", "ZWNBSP and NBSP are white space");
        assert_eq!(JsString::from("\u{85}x").trim(), "\u{85}x", "NEL is not JavaScript white space");
        assert_eq!(JsString::from("ab").repeat(3), "ababab", "repeat");
        assert_eq!(JsString::join([JsString::from("a"), JsString::from("b")], JsString::from(", ")), "a, b", "join");
    }
}

mod symbol_family {
    use super::*;

    /// `ToPropertyKey`: a number is its canonical string, a symbol stays a symbol.
    #[test]
    fn a_number_key_is_its_canonical_string() {
        assert_eq!(1.0_f64.smelt_to_prop_key(), "1".smelt_to_prop_key(), "r[1] is r['1']");
        assert_eq!((-0.0_f64).smelt_to_prop_key(), "0".smelt_to_prop_key(), "-0 is the key '0'");
        assert_eq!(1e21_f64.smelt_to_prop_key(), "1e+21".smelt_to_prop_key(), "exponent form");
        assert_eq!(text("1").smelt_to_prop_key(), 1.0_f64.smelt_to_prop_key(), "an erased string key");
        assert_eq!(SmeltUnknown::Null.smelt_to_prop_key(), "null".smelt_to_prop_key(), "null is 'null'");
        assert_eq!(Option::<f64>::None.smelt_to_prop_key(), "undefined".smelt_to_prop_key(), "undefined is 'undefined'");
        let symbol = SmeltSymbol::from_spelling("Symbol(k)@7");
        assert_ne!(symbol.smelt_to_prop_key(), "k".smelt_to_prop_key(), "a symbol is not its description");
        assert_ne!(symbol.smelt_to_prop_key(), "Symbol(k)".smelt_to_prop_key(), "nor its display text");
        assert_eq!(
            SmeltUnknown::Symbol(symbol.spelling().into()).smelt_to_prop_key(),
            symbol.smelt_to_prop_key(),
            "an erased symbol is the same key"
        );
    }

    /// The reserved storage spelling of a symbol key decodes to that symbol.
    #[test]
    fn the_storage_spelling_round_trips() {
        let symbol = SmeltSymbol::from_spelling("Symbol.for(reg)");
        let key = symbol.smelt_to_prop_key();
        assert_eq!(SmeltPropKey::from_storage_key(&key.storage_key()), key, "storage key round trip");
        assert_eq!(key.storage_key().smelt_to_prop_key(), key, "a string slot holding the spelling");
        assert_eq!(key.as_symbol(), Some(&symbol));
    }

    /// Own-key order: integer-like keys ascending, then strings, then symbols.
    #[test]
    fn enumeration_follows_own_key_order() {
        let symbol = SmeltSymbol::from_spelling("Symbol(s)@1");
        let map: SmeltPropKeyRecord<f64> = [
            ("b".smelt_to_prop_key(), 1.0),
            (symbol.smelt_to_prop_key(), 2.0),
            (10.0_f64.smelt_to_prop_key(), 3.0),
            ("a".smelt_to_prop_key(), 4.0),
            (2.0_f64.smelt_to_prop_key(), 5.0),
            ("01".smelt_to_prop_key(), 6.0),
        ]
        .into_iter()
        .collect();
        let keys: Vec<String> = map.string_entries().into_iter().map(|(key, _)| key.to_string()).collect();
        assert_eq!(keys, ["2", "10", "b", "a", "01"], "symbols are not string keys; '01' is not an index");
        assert_eq!(map.symbols(), vec![symbol.clone()], "the symbol key");
        let all: Vec<SmeltPropKey> = map.keys().collect();
        assert_eq!(all.last(), Some(&symbol.smelt_to_prop_key()), "symbols enumerate after every string");
    }

    /// `description`, `String(sym)` and per-evaluation identity.
    #[test]
    fn a_symbol_describes_itself_and_each_evaluation_is_new() {
        assert_eq!(SmeltSymbol::from_spelling("Symbol(d)@3").description(), Some(JsString::from("d")));
        assert_eq!(SmeltSymbol::from_spelling("Symbol()@3").description(), None, "Symbol() has none");
        assert_eq!(SmeltSymbol::from_spelling("Symbol.for(r)").description(), Some(JsString::from("r")));
        assert_eq!(SmeltSymbol::from_spelling("Symbol.iterator").description(), Some(JsString::from("Symbol.iterator")));
        assert_eq!(SmeltSymbol::from_spelling("Symbol(d)@3").to_js_string(), "Symbol(d)");
        let site = SmeltSymbol::from_spelling("Symbol(fresh)@99");
        let first = SmeltSymbol::unique(site.clone());
        let second = SmeltSymbol::unique(site.clone());
        assert_eq!(first, site, "the first evaluation is the site's symbol");
        assert_ne!(first, second, "a later evaluation is a new symbol");
        assert_eq!(second.description(), Some(JsString::from("fresh")), "with the same description");
    }

    /// A property-key record erases to an object that keeps its id, and back.
    #[test]
    fn a_record_crosses_the_erased_boundary() {
        let symbol = SmeltSymbol::from_spelling("Symbol(s)@1");
        let map: SmeltPropKeyRecord<f64> =
            [("a".smelt_to_prop_key(), 1.0), (symbol.smelt_to_prop_key(), 2.0)].into_iter().collect();
        let erased = map.clone().into_smelt_unknown();
        let SmeltUnknown::Object(object) = &erased else { panic!("a record erases to an object") };
        assert_eq!(object.id, map.id, "erasure keeps the record's identity");
        let back = <SmeltPropKeyRecord<f64> as SmeltFromUnknown>::smelt_from_unknown(erased);
        assert_eq!(back.get(&symbol.smelt_to_prop_key()), Some(2.0), "the symbol key survives");
        assert_eq!(back.get(&"a".smelt_to_prop_key()), Some(1.0), "the string key survives");
    }

    /// An `unknown`-valued record and its erased form are one object: a write
    /// through either handle is read through the other.
    #[test]
    fn an_unknown_valued_record_shares_its_store_with_its_erased_form() {
        let mut record: SmeltPropKeyRecord<SmeltUnknown> = SmeltPropKeyRecord::new();
        let erased = record.share_unknown();
        record.insert("k".smelt_to_prop_key(), SmeltUnknown::Number(1.0));
        let SmeltUnknown::Object(object) = &erased else { panic!("a record erases to an object") };
        assert_eq!(object.id, record.id, "one identity");
        assert_eq!(object.get("k"), Some(SmeltUnknown::Number(1.0)), "the write is seen through the erased handle");
        let mut back = SmeltPropKeyRecord::from_shared_unknown(erased);
        back.insert("m".smelt_to_prop_key(), SmeltUnknown::Number(2.0));
        assert_eq!(record.get(&"m".smelt_to_prop_key()), Some(SmeltUnknown::Number(2.0)), "and back");
    }
}

mod live_view_family {
    use super::*;

    /// `type Point = { x: number; label: string; tags?: string[] }` as the
    /// code generator emits a live record: a handle on one shared cell.
    #[derive(Clone)]
    struct Point(::std::rc::Rc<::std::cell::RefCell<PointInner>>);

    struct PointInner {
        x: f64,
        label: JsString,
        tags: Option<SmeltList<JsString>>,
    }

    impl SmeltLiveObject for Point {
        fn smelt_field_names(&self) -> &'static [&'static str] { &["x", "label", "tags"] }
        fn smelt_field_get(&self, key: JsStr<'_>) -> Option<SmeltUnknown> {
            let inner = self.0.borrow();
            if key == "x" { return Some(SmeltUnknown::Number(inner.x)); }
            if key == "label" { return Some(SmeltUnknown::String(inner.label.clone())); }
            if key == "tags" { return inner.tags.clone().map(IntoSmeltUnknown::into_smelt_unknown); }
            None
        }
        fn smelt_field_set(&self, key: JsStr<'_>, value: SmeltUnknown) -> Result<(), SmeltUnknown> {
            if key == "x" { if !matches!(value, SmeltUnknown::Number(_)) { return Err(value); } self.0.borrow_mut().x = SmeltFromUnknown::smelt_from_unknown(value); return Ok(()); }
            if key == "label" { if !matches!(value, SmeltUnknown::String(_)) { return Err(value); } self.0.borrow_mut().label = SmeltFromUnknown::smelt_from_unknown(value); return Ok(()); }
            Err(value)
        }
        fn smelt_field_entries(&self) -> Vec<(&'static str, SmeltUnknown)> {
            ["x", "label", "tags"].into_iter().filter_map(|key| self.smelt_field_get(JsString::from(key).as_js_str()).map(|value| (key, value))).collect()
        }
        fn smelt_live_cell(&self) -> ::std::rc::Rc<dyn ::std::any::Any> { self.0.clone() }
        fn smelt_live_address(&self) -> usize { ::std::rc::Rc::as_ptr(&self.0).cast::<()>() as usize }
        fn smelt_live_handle(&self) -> &dyn ::std::any::Any { self }
    }

    fn point(x: f64, label: &str) -> Point {
        Point(::std::rc::Rc::new(::std::cell::RefCell::new(PointInner { x, label: label.into(), tags: None })))
    }

    /// The erased view of `record`, as its `IntoSmeltUnknown` builds it.
    fn view(record: &Point) -> SmeltObject {
        SmeltObject::smelt_live_view(smelt_reference_object_identity(&record.0), record.clone())
    }

    fn keys(object: &SmeltObject) -> Vec<String> {
        object.keys().iter().map(SmeltJsText::to_string_lossy).collect()
    }

    smelt_key_by_erasure!(Point);
    impl IntoSmeltUnknown for Point {
        fn into_smelt_unknown(self) -> SmeltUnknown { SmeltUnknown::Object(view(&self)) }
    }

    /// `type Pin = { x: number; label: string }`: no property is optional, so
    /// the generated impl answers `smelt_fields_always_present`. `reads`
    /// counts the whole-record erasures (`smelt_field_entries`).
    #[derive(Clone)]
    struct Pin(::std::rc::Rc<::std::cell::RefCell<(f64, JsString)>>, ::std::rc::Rc<::std::cell::Cell<usize>>);

    impl SmeltLiveObject for Pin {
        fn smelt_field_names(&self) -> &'static [&'static str] { &["x", "label"] }
        fn smelt_field_get(&self, key: JsStr<'_>) -> Option<SmeltUnknown> {
            let inner = self.0.borrow();
            if key == "x" { return Some(SmeltUnknown::Number(inner.0)); }
            if key == "label" { return Some(SmeltUnknown::String(inner.1.clone())); }
            None
        }
        fn smelt_field_set(&self, key: JsStr<'_>, value: SmeltUnknown) -> Result<(), SmeltUnknown> {
            if key == "x" { if !matches!(value, SmeltUnknown::Number(_)) { return Err(value); } self.0.borrow_mut().0 = SmeltFromUnknown::smelt_from_unknown(value); return Ok(()); }
            Err(value)
        }
        fn smelt_field_entries(&self) -> Vec<(&'static str, SmeltUnknown)> {
            self.1.set(self.1.get() + 1);
            ["x", "label"].into_iter().filter_map(|key| self.smelt_field_get(JsString::from(key).as_js_str()).map(|value| (key, value))).collect()
        }
        fn smelt_live_cell(&self) -> ::std::rc::Rc<dyn ::std::any::Any> { self.0.clone() }
        fn smelt_live_address(&self) -> usize { ::std::rc::Rc::as_ptr(&self.0).cast::<()>() as usize }
        fn smelt_live_handle(&self) -> &dyn ::std::any::Any { self }
        fn smelt_fields_always_present(&self) -> bool { true }
    }

    /// `Object.keys(view)` and its length on a record that cannot lack a
    /// property list the declared names without erasing a field; once a view
    /// gives the object an open shape, or for a record with an optional
    /// property, the keys are the entries' (which omit an absent one).
    #[test]
    fn keys_of_a_view_read_no_value_until_the_shape_is_open() {
        let reads = ::std::rc::Rc::new(::std::cell::Cell::new(0));
        let pin = Pin(::std::rc::Rc::new(::std::cell::RefCell::new((1.0, "a".into()))), ::std::rc::Rc::clone(&reads));
        let erased = SmeltObject::smelt_live_view(smelt_reference_object_identity(&pin.0), pin.clone());
        assert_eq!(keys(&erased), ["x", "label"]);
        assert_eq!(erased.len(), 2);
        assert_eq!(erased.smelt_shared_record().keys().count(), 2);
        assert_eq!(reads.get(), 0, "listing the keys erased no field");
        // A write through the view is still read back, key list or not.
        erased.insert("x", SmeltUnknown::Number(7.0));
        assert_eq!(pin.0.borrow().0, 7.0);
        assert_eq!(keys(&erased), ["x", "label"]);
        assert_eq!(reads.get(), 0);
        // An added property opens the shape: the keys are the object's own.
        erased.insert("extra", SmeltUnknown::Bool(true));
        assert_eq!(keys(&erased), ["x", "label", "extra"]);
        erased.remove("x");
        assert_eq!(keys(&erased), ["label", "extra"]);
        assert_eq!(erased.len(), 2);
        assert!(reads.get() > 0, "an open shape is answered from the entries");
        // A record with an optional property asks its values: `tags` is absent.
        let record = point(1.0, "a");
        assert_eq!(keys(&view(&record)), ["x", "label"]);
        record.0.borrow_mut().tags = Some(SmeltList::from(Vec::<JsString>::new()));
        assert_eq!(keys(&view(&record)), ["x", "label", "tags"]);
    }

    /// `expect([p]).toEqual([q])`: two records are deeply equal when their own
    /// properties are, whichever objects they are; one that a view gave a
    /// property the other lacks is not; and a record equals itself.
    #[test]
    fn deep_equality_compares_own_properties_not_identity() {
        let (left, right) = (point(1.0, "a"), point(1.0, "a"));
        assert!(smelt_live_deep_eq(left.clone(), right.clone()), "equal fields");
        assert!(smelt_live_deep_eq(left.clone(), left.clone()), "one object");
        assert!(!smelt_live_deep_eq(left.clone(), point(2.0, "a")), "a field differs");
        view(&right).insert("extra", SmeltUnknown::Number(1.0));
        assert!(!smelt_live_deep_eq(left.clone(), right.clone()), "an added property differs");
        view(&left).insert("extra", SmeltUnknown::Number(1.0));
        assert!(smelt_live_deep_eq(left, right), "the same property added to both");
    }

    /// `function f(p: any) { p.x = 200 }`: the caller's record has the value.
    #[test]
    fn a_write_through_a_view_reaches_the_record() {
        let record = point(1.0, "a");
        let erased = view(&record);
        erased.insert("x", SmeltUnknown::Number(200.0));
        assert_eq!(record.0.borrow().x, 200.0, "the view wrote the record's own field");
        assert_eq!(erased.get("x"), Some(SmeltUnknown::Number(200.0)));
    }

    /// `held = p; p.x = 5; held.x`: an alias kept before the write reads it.
    #[test]
    fn a_view_held_before_a_write_reads_it() {
        let record = point(1.0, "a");
        let erased = view(&record);
        assert_eq!(erased.get("x"), Some(SmeltUnknown::Number(1.0)));
        assert_eq!(keys(&erased), ["x", "label"], "the first whole read filled the view");
        record.0.borrow_mut().x = 5.0;
        record.0.borrow_mut().label = "b".into();
        assert_eq!(erased.get("x"), Some(SmeltUnknown::Number(5.0)), "a keyed read is the record's field");
        assert_eq!(erased.iter().map(|(_, value)| value).collect::<Vec<_>>(), [SmeltUnknown::Number(5.0), text("b")], "a whole read is refreshed");
    }

    /// Two erasures of one record are one object, and a view narrowed back is
    /// that record.
    #[test]
    fn views_of_one_record_share_its_identity() {
        let record = point(1.0, "a");
        let (first, second) = (view(&record), view(&record));
        assert!(SmeltUnknown::Object(first.clone()).js_strict_eq(&SmeltUnknown::Object(second)), "one record, one identity");
        assert!(!SmeltUnknown::Object(first.clone()).js_strict_eq(&SmeltUnknown::Object(view(&point(1.0, "a")))), "an equal record is another object");
        let back = first.smelt_origin::<Point>().expect("a view of a Point narrows back to it");
        assert!(::std::rc::Rc::ptr_eq(&back.0, &record.0), "the narrowed value is the record, not a copy");
        assert!(first.smelt_shared_record().smelt_origin::<Point>().is_some(), "the dictionary handle on the view narrows back too");
    }

    /// `p.extra = true` adds a property to the OBJECT: a later view has it.
    #[test]
    fn an_undeclared_property_belongs_to_the_object() {
        let record = point(1.0, "a");
        view(&record).insert("extra", SmeltUnknown::Bool(true));
        let later = view(&record);
        assert_eq!(later.get("extra"), Some(SmeltUnknown::Bool(true)), "a second erasure sees what the first added");
        assert_eq!(keys(&later), ["x", "label", "extra"]);
        assert!(smelt_live_is_open(&record.0), "the record's typed inspection must ask its view");
        assert!(!smelt_live_is_open(&point(1.0, "a").0), "an untouched record has no open shape");
    }

    /// `delete p.x; p.z = 1; p.x = 9`: own-key order is insertion order.
    #[test]
    fn deleting_and_setting_again_moves_the_key_last() {
        let record = point(1.0, "a");
        let erased = view(&record);
        assert_eq!(erased.remove("x"), Some(SmeltUnknown::Number(1.0)));
        assert_eq!(erased.get("x"), None, "a deleted declared property is gone from the view");
        assert!(!erased.contains_key("x"));
        assert_eq!(keys(&view(&record)), ["label"], "and from every other view");
        erased.insert("z", SmeltUnknown::Number(1.0));
        erased.insert("x", SmeltUnknown::Number(9.0));
        assert_eq!(keys(&view(&record)), ["label", "z", "x"]);
        assert_eq!(record.0.borrow().x, 9.0, "the re-added property is the record's field again");
    }

    /// `p.label = { x: 1 }` through an `any` view: the object holds what was
    /// written, in the property's place, until a string is written again.
    #[test]
    fn a_value_the_field_cannot_hold_stays_on_the_object() {
        let record = point(1.0, "a");
        let erased = view(&record);
        let written = SmeltUnknown::Object(object(&[("x", SmeltUnknown::Number(1.0))]));
        erased.insert("label", written.clone());
        assert!(erased.get("label").is_some_and(|read| read.js_strict_eq(&written)), "the view reads the object that was written");
        assert_eq!(record.0.borrow().label, "a", "the typed field was not given a coerced value");
        let later = view(&record);
        assert!(later.get("label").is_some_and(|read| read.js_strict_eq(&written)), "every view reads it");
        assert_eq!(keys(&later), ["x", "label"], "the property keeps its place");
        assert_eq!(later.iter().count(), 2, "and is listed once");
        later.insert("label", text("b"));
        assert_eq!(record.0.borrow().label, "b", "a string written later is the field's again");
        assert_eq!(erased.get("label"), Some(text("b")));
    }

    /// An optional property that is absent has no key, and one set later by
    /// the typed side appears.
    #[test]
    fn an_absent_optional_property_has_no_key_until_it_is_set() {
        let record = point(1.0, "a");
        let erased = view(&record);
        assert!(!erased.contains_key("tags"));
        assert_eq!(keys(&erased), ["x", "label"]);
        record.0.borrow_mut().tags = Some(SmeltList::new(vec![JsString::from("t")]));
        assert!(erased.contains_key("tags"));
        assert_eq!(keys(&erased), ["x", "label", "tags"]);
    }

    /// An array read twice through one view is one erased array, as it was
    /// while the view was a snapshot.
    #[test]
    fn a_reference_value_read_twice_is_one_value() {
        let record = point(1.0, "a");
        record.0.borrow_mut().tags = Some(SmeltList::new(vec![JsString::from("t")]));
        let erased = view(&record);
        assert_eq!(keys(&erased).len(), 3);
        let (Some(SmeltUnknown::Array(first)), Some(SmeltUnknown::Array(second))) = (erased.get("tags"), erased.get("tags")) else { panic!("tags is an array") };
        first.push(text("u"));
        assert_eq!(second.len(), 2, "both reads hold the view's one erased array");
        // The same holds for a view nothing has listed or iterated yet: the
        // first read is the one that keeps the handle.
        let untouched = view(&record);
        let (Some(SmeltUnknown::Array(first)), Some(SmeltUnknown::Array(second))) = (untouched.get("tags"), untouched.get("tags")) else { panic!("tags is an array") };
        first.push(text("v"));
        assert_eq!(second.len(), first.len(), "two reads of a fresh view are one array too");
        // A field replaced in the record is read as the new value, not the kept one.
        record.0.borrow_mut().tags = Some(SmeltList::new(Vec::new()));
        let Some(SmeltUnknown::Array(replaced)) = untouched.get("tags") else { panic!("tags is an array") };
        assert_eq!(replaced.len(), 0, "the record's new array, not the view's kept one");
    }

    /// `view.tags = other`: an array written through a view is the array a
    /// later read of that view answers with, so a change to it afterwards is
    /// seen through the view, while a number written through it is the
    /// record's alone. es-toolkit's `mergeWith` reads an array property,
    /// changes another erasure of it and writes that back; the read after
    /// must not answer with the handle kept from the first read.
    #[test]
    fn a_reference_value_written_through_a_view_is_the_one_it_hands_out() {
        let record = point(1.0, "a");
        record.0.borrow_mut().tags = Some(SmeltList::new(vec![JsString::from("t")]));
        let erased = view(&record);
        let Some(SmeltUnknown::Array(before)) = erased.get("tags") else { panic!("tags is an array") };
        // Another erased array of the same list (its identity, its own
        // storage), changed and written back.
        let written = SmeltArray::with_id(before.id(), vec![text("u")]);
        erased.insert("tags", SmeltUnknown::Array(written.clone()));
        assert_eq!(record.0.borrow().tags.as_ref().map(SmeltList::len), Some(1));
        let Some(SmeltUnknown::Array(after)) = erased.get("tags") else { panic!("tags is an array") };
        assert_eq!(after.get(0), Some(text("u")), "the read answers with the array that was written");
        written.push(text("v"));
        assert_eq!(after.len(), 2, "and it is that very array");
        // A number is the record's: written, read back, nothing kept.
        erased.insert("x", SmeltUnknown::Number(9.0));
        assert_eq!(record.0.borrow().x, 9.0);
        assert_eq!(erased.get("x"), Some(SmeltUnknown::Number(9.0)));
    }

    /// `JSON.stringify(view)` writes the record's properties as they are now,
    /// in the object's own-key order, with what a view added and without
    /// what one deleted. It reads the record directly (`live_data`), so it
    /// needs no refresh of the view's cache to have run first.
    #[test]
    fn serializing_a_view_writes_the_record_as_it_is_now() {
        let record = point(1.0, "a");
        let erased = view(&record);
        let json = |object: &SmeltObject| smelt_json_stringify(&SmeltUnknown::Object(object.clone()));
        assert_eq!(json(&erased), Ok(r#"{"x":1,"label":"a"}"#.to_owned()));
        record.0.borrow_mut().x = 2.0;
        assert_eq!(json(&erased), Ok(r#"{"x":2,"label":"a"}"#.to_owned()), "a later write to the record");
        erased.insert("extra", SmeltUnknown::Bool(true));
        erased.remove("x");
        assert_eq!(json(&erased), Ok(r#"{"label":"a","extra":true}"#.to_owned()), "the open shape");
        erased.insert("x", SmeltUnknown::Number(5.0));
        assert_eq!(json(&view(&record)), Ok(r#"{"label":"a","extra":true,"x":5}"#.to_owned()), "through another view");
    }

    /// `const typed = plain as Point`: the plain object becomes a view of the
    /// record built from it, keeping its identity, key order and extras.
    #[test]
    fn a_plain_object_adopted_by_a_record_is_that_record() {
        let plain = object(&[("label", text("p")), ("x", SmeltUnknown::Number(3.0)), ("more", SmeltUnknown::Bool(true))]);
        let record = point(3.0, "p");
        plain.smelt_adopt(&record);
        assert_eq!(smelt_reference_object_identity(&record.0), plain.id, "the record took the object's identity");
        record.0.borrow_mut().x = 4.0;
        assert_eq!(plain.get("x"), Some(SmeltUnknown::Number(4.0)), "the object reads the record's write");
        plain.insert("label", text("q"));
        assert_eq!(record.0.borrow().label, "q", "the record reads the object's write");
        assert_eq!(keys(&view(&record)), ["label", "x", "more"], "the record keeps the object's key order and extra property");
        assert!(plain.smelt_origin::<Point>().is_some_and(|back| ::std::rc::Rc::ptr_eq(&back.0, &record.0)));
    }

    /// An object that already stands for a typed value is not adopted again.
    #[test]
    fn a_view_is_not_adopted_by_another_record() {
        let record = point(1.0, "a");
        let erased = view(&record);
        let other = point(1.0, "a");
        erased.smelt_adopt(&other);
        erased.insert("x", SmeltUnknown::Number(2.0));
        assert_eq!(record.0.borrow().x, 2.0, "the view still stands for its own record");
        assert_eq!(other.0.borrow().x, 1.0);
    }

    /// `const cut: Cut = late` where `late` is already a record of another type:
    /// the copy lists what that object lists.
    #[test]
    fn a_copy_of_a_view_keeps_the_undeclared_properties() {
        let erased = view(&point(1.0, "a"));
        erased.insert("more", SmeltUnknown::Bool(true));
        erased.remove("x");
        erased.insert("x", SmeltUnknown::Number(1.0));
        let copy = point(1.0, "a");
        erased.smelt_adopt(&copy);
        assert_eq!(smelt_json_stringify(&SmeltUnknown::Object(view(&copy))), Ok(r#"{"label":"a","more":true,"x":1}"#.to_owned()));
    }

    /// `Record<string, number>` over a record: reads and writes convert at
    /// each access and reach the record.
    #[test]
    fn a_typed_dictionary_view_reads_and_writes_the_record() {
        let record = point(1.0, "a");
        let numbers: SmeltRecord<JsString, f64> = view(&record)
            .smelt_typed_view(|value| match value { SmeltUnknown::Number(number) => number, _ => f64::NAN }, |number| SmeltUnknown::Number(*number))
            .expect("a view of a record gives a typed view of it");
        assert_eq!(numbers.get(&JsString::from("x")), Some(1.0));
        numbers.insert(JsString::from("x"), 7.0);
        assert_eq!(record.0.borrow().x, 7.0);
        record.0.borrow_mut().x = 8.0;
        assert_eq!(numbers.get(&JsString::from("x")), Some(8.0));
        assert_eq!(numbers.len(), 2, "a whole read lists the record's properties");
        { let mut slot = numbers.entry_or_insert(JsString::from("x"), || 0.0); let current = *slot; *slot = current + 1.0; }
        assert_eq!(record.0.borrow().x, 9.0, "the fused read-modify-write reaches the record");
        assert!(object(&[("x", SmeltUnknown::Number(1.0))]).smelt_typed_view(|_| 0.0, |number: &f64| SmeltUnknown::Number(*number)).is_none(), "a plain object is its own store");
    }

    /// A typed dictionary view of an object that keeps another type's value:
    /// the value is no entry of the view's type, and a reader that carries the
    /// entries away gets it as it is.
    #[test]
    fn a_typed_dictionary_view_carries_another_types_value() {
        let record = point(1.0, "a");
        view(&record).insert("x", text("s"));
        let numbers = |fits: bool| {
            let seen: SmeltRecord<JsString, f64> = view(&record)
                .smelt_typed_view(|value| match value { SmeltUnknown::Number(number) => number, _ => 0.0 }, |number| SmeltUnknown::Number(*number))
                .expect("a view of a record gives a typed view of it");
            if fits { seen.smelt_admitting(|value| matches!(value, SmeltUnknown::Number(_))) } else { seen }
        };
        for dictionary in [numbers(true), numbers(false)] {
            let kept = dictionary.store.live_kept().expect("the object keeps a value");
            assert_eq!(kept.iter().find(|(key, _)| key.eq_str("x")).map(|(_, seen)| seen.clone()), Some(Err(text("s"))));
            let carried = dictionary.smelt_carried().collect::<Vec<_>>();
            assert_eq!(carried.len(), 2, "every entry is carried");
            assert!(carried.iter().any(|(_, seen)| *seen == Err(text("s"))));
            assert_eq!(dictionary.keys().len(), 2, "keys read no value");
        }
        view(&record).insert("x", SmeltUnknown::Number(4.0));
        assert_eq!(numbers(true).get(&JsString::from("x")), Some(4.0), "a number is the record's again");
        assert!(numbers(true).store.live_kept().is_none());
    }

    /// A dictionary given a value its type does not have is the same object at both
    /// names, and only a read of that value at the dictionary's type throws.
    #[test]
    fn a_typed_dictionary_given_another_types_value_views_an_untyped_object() {
        let dictionary = SmeltRecord::from([(JsString::from("a"), 1.0), (JsString::from("b"), 2.0)]);
        let erased = dictionary.clone().smelt_live_object(|value| SmeltUnknown::Number(*value));
        erased.insert("a", text("s"));
        assert_eq!(erased.get("a"), Some(text("s")));
        assert_eq!(dictionary.keys().map(|key| key.to_string()).collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(dictionary.get(&JsString::from("b")), Some(2.0));
        assert!(smelt_converted(|| dictionary.get(&JsString::from("a"))).is_err(), "a string is no number");
        dictionary.insert(JsString::from("c"), 3.0);
        assert_eq!(erased.get("c"), Some(SmeltUnknown::Number(3.0)));
        erased.insert("a", SmeltUnknown::Number(4.0));
        assert_eq!(dictionary.get(&JsString::from("a")), Some(4.0));
        erased.remove("b");
        assert_eq!(dictionary.len(), 2);
    }

    /// Property names that share storage (one literal is a slice of another)
    /// are still distinct keys: the interned key is the name's own text.
    #[test]
    fn declared_keys_that_share_storage_stay_distinct() {
        let text: &'static str = "tag-p";
        let (whole, tail, head) = (text, &text[4..], &text[..3]);
        assert_eq!(smelt_live_field_name(whole).to_string_lossy(), "tag-p");
        assert_eq!(smelt_live_field_name(tail).to_string_lossy(), "p");
        assert_eq!(smelt_live_field_name(head).to_string_lossy(), "tag");
        assert_eq!(smelt_live_field_name(tail).to_string_lossy(), "p", "the cached answer is the same");
    }

    /// A symbol-keyed property is stored under a key in the runtime's own
    /// namespace and is still the record's field: the view reads it live.
    #[test]
    fn a_declared_key_in_the_runtime_namespace_is_the_records() {
        #[derive(Clone)]
        struct Marked(::std::rc::Rc<::std::cell::RefCell<f64>>);
        impl SmeltLiveObject for Marked {
            fn smelt_field_names(&self) -> &'static [&'static str] { &["__smelt_symbol:mark"] }
            fn smelt_field_get(&self, key: JsStr<'_>) -> Option<SmeltUnknown> { (key == "__smelt_symbol:mark").then(|| SmeltUnknown::Number(*self.0.borrow())) }
            fn smelt_field_set(&self, key: JsStr<'_>, value: SmeltUnknown) -> Result<(), SmeltUnknown> { if key == "__smelt_symbol:mark" { *self.0.borrow_mut() = SmeltFromUnknown::smelt_from_unknown(value); Ok(()) } else { Err(value) } }
            fn smelt_field_entries(&self) -> Vec<(&'static str, SmeltUnknown)> { vec![("__smelt_symbol:mark", SmeltUnknown::Number(*self.0.borrow()))] }
            fn smelt_live_cell(&self) -> ::std::rc::Rc<dyn ::std::any::Any> { self.0.clone() }
            fn smelt_live_address(&self) -> usize { ::std::rc::Rc::as_ptr(&self.0).cast::<()>() as usize }
            fn smelt_live_handle(&self) -> &dyn ::std::any::Any { self }
        }
        let record = Marked(::std::rc::Rc::new(::std::cell::RefCell::new(1.0)));
        let erased = SmeltObject::smelt_live_view(smelt_reference_object_identity(&record.0), record.clone());
        assert_eq!(erased.get("__smelt_symbol:mark"), Some(SmeltUnknown::Number(1.0)), "read without a whole-store refresh");
        assert!(erased.contains_key("__smelt_symbol:mark"));
        *record.0.borrow_mut() = 2.0;
        assert_eq!(erased.get("__smelt_symbol:mark"), Some(SmeltUnknown::Number(2.0)));
        assert_eq!(erased.get("__smelt_class"), None, "a marker the record does not declare is the store's");
    }

    /// A store that is not a view behaves exactly as before.
    #[test]
    fn a_plain_object_is_untouched_by_the_view_machinery() {
        let plain = object(&[("b", SmeltUnknown::Number(1.0)), ("a", SmeltUnknown::Number(2.0))]);
        plain.insert("c", SmeltUnknown::Number(3.0));
        assert_eq!(plain.remove("b"), Some(SmeltUnknown::Number(1.0)));
        assert_eq!(keys(&plain), ["a", "c"]);
        assert_eq!(plain.len(), 2);
        assert!(plain.smelt_origin::<Point>().is_none());
    }
}

mod deep_eq_family {
    use super::*;

    /// `interface Ring<T> { value: T; next: Ring<T> | null }` as the code
    /// generator emits a generic reference record and its `SmeltDeepEq`:
    /// one object, then the pair of cells entered, then field with field.
    #[derive(Clone)]
    struct Ring<T>(::std::rc::Rc<::std::cell::RefCell<RingInner<T>>>);

    struct RingInner<T> {
        value: T,
        next: Option<Ring<T>>,
    }

    impl<T: SmeltDeepEq> SmeltDeepEq for Ring<T> {
        fn smelt_deep_eq(&self, other: &Self, smelt_seen: &mut SmeltDeepSeen) -> bool {
            if ::std::rc::Rc::ptr_eq(&self.0, &other.0) { return true; }
            if let Some(smelt_answer) = smelt_seen.enter(::std::rc::Rc::as_ptr(&self.0).cast::<()>() as usize, ::std::rc::Rc::as_ptr(&other.0).cast::<()>() as usize) { return smelt_answer; }
            let (smelt_left, smelt_right) = (self.0.borrow(), other.0.borrow());
            let smelt_equal = SmeltDeepEq::smelt_deep_eq(&smelt_left.value, &smelt_right.value, smelt_seen) && SmeltDeepEq::smelt_deep_eq(&smelt_left.next, &smelt_right.next, smelt_seen);
            smelt_seen.leave();
            smelt_equal
        }
    }

    fn ring<T>(value: T) -> Ring<T> {
        Ring(::std::rc::Rc::new(::std::cell::RefCell::new(RingInner { value, next: None })))
    }

    #[test]
    fn a_number_leaf_equals_itself_when_it_is_nan() {
        assert!(smelt_deep_eq(&f64::NAN, &f64::NAN));
        assert!(smelt_deep_eq(&1.0, &1.0));
        assert!(!smelt_deep_eq(&1.0, &2.0));
        assert!(smelt_deep_eq(&Some(f64::NAN), &Some(f64::NAN)));
        assert!(!smelt_deep_eq(&Some(1.0), &None));
    }

    #[test]
    fn a_list_argument_is_compared_item_by_item() {
        let list = |items: &[f64]| SmeltList::from(items.to_vec());
        assert!(smelt_deep_eq(&list(&[1.0, f64::NAN]), &list(&[1.0, f64::NAN])));
        assert!(!smelt_deep_eq(&list(&[1.0, 2.0]), &list(&[1.0, 3.0])));
        assert!(!smelt_deep_eq(&list(&[1.0]), &list(&[1.0, 1.0])));
        assert!(smelt_deep_eq(&JsString::from("a"), &JsString::from("a")));
        assert!(!smelt_deep_eq(&JsString::from("a"), &JsString::from("b")));
    }

    #[test]
    fn a_borrowed_value_compares_as_the_value() {
        let (left, right) = (ring(1.0), ring(1.0));
        assert!(smelt_deep_eq(&&left, &&right));
    }

    #[test]
    fn two_cells_with_equal_fields_are_deeply_equal_and_not_identical() {
        let (left, right) = (ring(JsString::from("a")), ring(JsString::from("a")));
        assert!(!::std::rc::Rc::ptr_eq(&left.0, &right.0));
        assert!(smelt_deep_eq(&left, &right));
        assert!(!smelt_deep_eq(&left, &ring(JsString::from("b"))));
        right.0.borrow_mut().next = Some(ring(JsString::from("a")));
        assert!(!smelt_deep_eq(&left, &right));
    }

    #[test]
    fn cycles_are_equal_when_they_close_at_the_same_depth() {
        let cycle = |value: f64| { let node = ring(value); node.0.borrow_mut().next = Some(node.clone()); node };
        let (left, right) = (cycle(1.0), cycle(1.0));
        assert!(smelt_deep_eq(&left, &right));
        assert!(!smelt_deep_eq(&left, &cycle(2.0)));
        // A one-cell cycle against a two-cell cycle of the same values:
        // vitest's `toEqual` answers unequal (fixture case
        // `F_generic_cycle_of_another_length`).
        let two = ring(1.0);
        let second = ring(1.0);
        second.0.borrow_mut().next = Some(two.clone());
        two.0.borrow_mut().next = Some(second);
        assert!(!smelt_deep_eq(&left, &two));
        assert!(!smelt_deep_eq(&two, &left));
        // A cycle against a chain that ends.
        let chain = ring(1.0);
        chain.0.borrow_mut().next = Some(ring(1.0));
        assert!(!smelt_deep_eq(&left, &chain));
        // Break the cycles so the cells are freed.
        for node in [&left, &right, &two] { node.0.borrow_mut().next = None; }
    }

    #[test]
    fn the_in_progress_set_answers_for_a_cell_met_again() {
        let mut seen = SmeltDeepSeen::default();
        assert_eq!(seen.enter(1, 2), None);
        assert_eq!(seen.enter(1, 2), Some(true));
        assert_eq!(seen.enter(1, 3), Some(false));
        assert_eq!(seen.enter(4, 2), Some(false));
        assert_eq!(seen.enter(5, 6), None);
        seen.leave();
        seen.leave();
        // A pair that was left can be compared again from the start.
        assert_eq!(seen.enter(1, 2), None);
    }
}

/// Python's `int`: exact at every magnitude, with `CPython`'s operators,
/// conversions and errors. Every expected value is what `python3` prints.
mod py_int_family {
    use super::*;

    fn int(text: &str) -> SmeltPyInt {
        SmeltPyInt::from_literal_digits(text)
    }

    fn raised(error: &(dyn ::std::error::Error + 'static)) -> (String, String) {
        let exception = SmeltPyException::from_error(error);
        (exception.classes.first().copied().unwrap_or("").to_owned(), exception.to_string())
    }

    #[test]
    fn small_values_stay_small_and_overflow_promotes() {
        let max = SmeltPyInt::from(i64::MAX);
        let one = SmeltPyInt::from(1_i64);
        let sum = &max + &one;
        assert!(matches!(sum, SmeltPyInt::Big(_)));
        assert_eq!(sum.to_string(), "9223372036854775808");
        assert_eq!(&sum - &one, max, "a result back in range is normalised to the small arm");
        assert!(matches!(&sum - &one, SmeltPyInt::Small(_)));
        assert_eq!((&SmeltPyInt::from(i64::MIN) * &SmeltPyInt::from(-1_i64)).to_string(), "9223372036854775808");
        assert_eq!((-&SmeltPyInt::from(i64::MIN)).to_string(), "9223372036854775808");
        let mut grow = SmeltPyInt::from(1_i64);
        for _ in 0..70 {
            grow = &grow * &SmeltPyInt::from(2_i64);
        }
        assert_eq!(grow.to_string(), "1180591620717411303424");
    }

    #[test]
    fn floor_division_and_modulo_follow_the_divisor() {
        let cases = [(7, 2, 3, 1), (-7, 2, -4, 1), (7, -2, -4, -1), (-7, -2, 3, -1), (6, -3, -2, 0)];
        for (lhs, rhs, quotient, remainder) in cases {
            let (lhs, rhs) = (SmeltPyInt::from(i64::from(lhs)), SmeltPyInt::from(i64::from(rhs)));
            assert_eq!(lhs.floor_div(&rhs).ok(), Some(SmeltPyInt::from(i64::from(quotient))), "{lhs} // {rhs}");
            assert_eq!(lhs.modulo(&rhs).ok(), Some(SmeltPyInt::from(i64::from(remainder))), "{lhs} % {rhs}");
        }
        assert_eq!(SmeltPyInt::from(i64::MIN).floor_div(&SmeltPyInt::from(-1_i64)).ok().map(|value| value.to_string()), Some("9223372036854775808".to_owned()));
        assert_eq!(int("100000000000000000000").floor_div(&SmeltPyInt::from(3_i64)).ok().map(|value| value.to_string()), Some("33333333333333333333".to_owned()));
        assert_eq!(int("100000000000000000000").modulo(&SmeltPyInt::from(7_i64)).ok(), Some(SmeltPyInt::from(2_i64)));
        let error = SmeltPyInt::from(1_i64).floor_div(&SmeltPyInt::from(0_i64)).err().as_deref().map(raised);
        assert_eq!(error, Some(("ZeroDivisionError".to_owned(), "division by zero".to_owned())));
        let error = SmeltPyInt::from(1_i64).modulo(&SmeltPyInt::from(0_i64)).err().as_deref().map(raised);
        assert_eq!(error, Some(("ZeroDivisionError".to_owned(), "division by zero".to_owned())));
    }

    #[test]
    fn true_division_is_correctly_rounded() {
        assert_eq!(SmeltPyInt::from(7_i64).true_div(&SmeltPyInt::from(2_i64)).ok(), Some(3.5));
        assert_eq!(int("100000000000000000000").true_div(&SmeltPyInt::from(3_i64)).ok().map(smelt_py_float_repr), Some("3.333333333333333e+19".to_owned()));
        let big = SmeltPyInt::from(2_i64).pow(&SmeltPyInt::from(1024_i64)).ok().unwrap_or_default();
        assert_eq!(big.true_div(&SmeltPyInt::from(3_i64)).ok().map(smelt_py_float_repr), Some("5.992310449541053e+307".to_owned()));
        assert_eq!(big.true_div(&SmeltPyInt::from(1_i64)).err().as_deref().map(raised), Some(("OverflowError".to_owned(), "integer division result too large for a float".to_owned())));
        //~ 2**53 + 1 is not a double; the quotient by 1 rounds once, to even.
        let odd = int("9007199254740993");
        assert_eq!(odd.true_div(&SmeltPyInt::from(1_i64)).ok(), Some(9_007_199_254_740_992.0));
        assert_eq!(int("-9007199254740995").true_div(&SmeltPyInt::from(1_i64)).ok(), Some(-9_007_199_254_740_996.0));
        assert_eq!(SmeltPyInt::from(1_i64).true_div(&SmeltPyInt::from(0_i64)).err().as_deref().map(raised), Some(("ZeroDivisionError".to_owned(), "division by zero".to_owned())));
    }

    #[test]
    fn power_shift_and_bitwise_are_exact() {
        assert_eq!(SmeltPyInt::from(2_i64).pow(&SmeltPyInt::from(100_i64)).ok().map(|value| value.to_string()), Some("1267650600228229401496703205376".to_owned()));
        assert_eq!(SmeltPyInt::from(0_i64).pow(&SmeltPyInt::from(0_i64)).ok(), Some(SmeltPyInt::from(1_i64)));
        assert_eq!(SmeltPyInt::from(-2_i64).pow(&SmeltPyInt::from(3_i64)).ok(), Some(SmeltPyInt::from(-8_i64)));
        assert_eq!(SmeltPyInt::from(2_i64).pow_float(&SmeltPyInt::from(-1_i64)).ok(), Some(0.5));
        assert_eq!(SmeltPyInt::from(3_i64).pow_mod(&SmeltPyInt::from(200_i64), &SmeltPyInt::from(7_i64)).ok(), Some(SmeltPyInt::from(2_i64)));
        assert_eq!(SmeltPyInt::from(2_i64).pow_mod(&SmeltPyInt::from(-1_i64), &SmeltPyInt::from(7_i64)).ok(), Some(SmeltPyInt::from(4_i64)));
        assert_eq!(SmeltPyInt::from(1_i64).shl(&SmeltPyInt::from(70_i64)).ok().map(|value| value.to_string()), Some("1180591620717411303424".to_owned()));
        assert_eq!(SmeltPyInt::from(-7_i64).shr(&SmeltPyInt::from(1_i64)).ok(), Some(SmeltPyInt::from(-4_i64)));
        assert_eq!(SmeltPyInt::from(-7_i64).shr(&int("100000000000000000000")).ok(), Some(SmeltPyInt::from(-1_i64)));
        assert_eq!(SmeltPyInt::from(1_i64).shl(&SmeltPyInt::from(-1_i64)).err().as_deref().map(raised), Some(("ValueError".to_owned(), "negative shift count".to_owned())));
        assert_eq!(&SmeltPyInt::from(-1_i64) & &SmeltPyInt::from(0xff_i64), SmeltPyInt::from(255_i64));
        assert_eq!(!&SmeltPyInt::from(5_i64), SmeltPyInt::from(-6_i64));
        assert_eq!((&int("-100000000000000000000") & &int("36893488147419103231")).to_string(), "10680464442257309696");
    }

    #[test]
    fn float_conversions_and_mixed_comparison_are_exact() {
        assert_eq!(SmeltPyInt::from_f64(1e20).ok().map(|value| value.to_string()), Some("100000000000000000000".to_owned()));
        assert_eq!(SmeltPyInt::from_f64(-2.7).ok(), Some(SmeltPyInt::from(-2_i64)));
        assert_eq!(SmeltPyInt::from_f64(f64::NAN).err().as_deref().map(raised), Some(("ValueError".to_owned(), "cannot convert float NaN to integer".to_owned())));
        assert_eq!(SmeltPyInt::from_f64(f64::INFINITY).err().as_deref().map(raised), Some(("OverflowError".to_owned(), "cannot convert float infinity to integer".to_owned())));
        let big = SmeltPyInt::from(2_i64).pow(&SmeltPyInt::from(1024_i64)).ok().unwrap_or_default();
        assert_eq!(big.to_f64().err().as_deref().map(raised), Some(("OverflowError".to_owned(), "int too large to convert to float".to_owned())));
        let odd = int("9007199254740993");
        assert!(!odd.eq_f64(9_007_199_254_740_992.0));
        assert_eq!(odd.cmp_f64(9_007_199_254_740_992.0), Some(::std::cmp::Ordering::Greater));
        assert_eq!(odd.exact_f64(), None);
        assert_eq!(int("9007199254740992").exact_f64(), Some(9_007_199_254_740_992.0));
        assert_eq!(big.exact_f64(), None);
        assert!(SmeltPyInt::from(1_i64).eq_f64(1.0));
        assert_eq!(SmeltPyInt::from(1_i64).cmp_f64(1.5), Some(::std::cmp::Ordering::Less));
        assert_eq!(SmeltPyInt::from(-1_i64).cmp_f64(-1.5), Some(::std::cmp::Ordering::Greater));
        assert_eq!(SmeltPyInt::from(1_i64).cmp_f64(f64::NAN), None);
    }

    #[test]
    fn parse_follows_cpython_grammar() {
        let ok = |text: &str, base: u32| SmeltPyInt::parse(text, base).ok().map(|value| value.to_string());
        assert_eq!(ok(" 12 ", 10), Some("12".to_owned()));
        assert_eq!(ok("1_000", 10), Some("1000".to_owned()));
        assert_eq!(ok("-0", 10), Some("0".to_owned()));
        assert_eq!(ok("+5", 10), Some("5".to_owned()));
        assert_eq!(ok("\u{661}\u{662}", 10), Some("12".to_owned()));
        assert_eq!(ok("0x_1f", 16), Some("31".to_owned()));
        assert_eq!(ok("0_0", 0), Some("0".to_owned()));
        assert_eq!(ok("0b101", 0), Some("5".to_owned()));
        assert_eq!(ok("zz", 36), Some("1295".to_owned()));
        assert_eq!(ok("-0X1F", 16), Some("-31".to_owned()));
        assert_eq!(ok("0b1", 16), Some("177".to_owned()));
        assert_eq!(ok("99999999999999999999", 10), Some("99999999999999999999".to_owned()));
        let bad = |text: &str, base: u32| SmeltPyInt::parse(text, base).err().as_deref().map(raised);
        let invalid = |shown: &str, base: u32| Some(("ValueError".to_owned(), format!("invalid literal for int() with base {base}: {shown}")));
        assert_eq!(bad("x", 10), invalid("'x'", 10));
        assert_eq!(bad("1__0", 10), invalid("'1__0'", 10));
        assert_eq!(bad("_1", 10), invalid("'_1'", 10));
        assert_eq!(bad("1_", 10), invalid("'1_'", 10));
        assert_eq!(bad("0x1f", 10), invalid("'0x1f'", 10));
        assert_eq!(bad("010", 0), invalid("'010'", 0));
        assert_eq!(bad("", 10), invalid("''", 10));
        assert_eq!(bad("\x1c7\x1f", 10), invalid("'\\x1c7\\x1f'", 10));
        //~ No digit cap: `CPython` with `-X int_max_str_digits=0`.
        let long = "12".repeat(2200);
        assert_eq!(ok(&long, 10).map(|digits| digits.len()), Some(4400));
        let shown = bad(&"x".repeat(300), 10).map(|(_, message)| message.len());
        assert_eq!(shown, Some(240), "the text's repr is cut at 200 characters");
    }

    #[test]
    fn indices_and_sizes_refuse_values_past_a_machine_word() {
        let big = int("1180591620717411303424");
        assert_eq!(big.to_index().err().as_deref().map(raised), Some(("IndexError".to_owned(), "cannot fit 'int' into an index-sized integer".to_owned())));
        assert_eq!(big.to_size().err().as_deref().map(raised), Some(("OverflowError".to_owned(), "cannot fit 'int' into an index-sized integer".to_owned())));
        assert_eq!(SmeltPyInt::from(-3_i64).to_index().ok(), Some(-3));
        let huge = SmeltPyInt::from(10_i64).pow(&SmeltPyInt::from(5000_i64)).ok().unwrap_or_default();
        assert_eq!(huge.to_string().len(), 5001);
        assert!(SmeltPyInt::range(&SmeltPyInt::from(0_i64), &SmeltPyInt::from(3_i64), &SmeltPyInt::from(0_i64)).is_err());
        assert_eq!(SmeltPyInt::range_values(&SmeltPyInt::from(5_i64), &SmeltPyInt::from(0_i64), &SmeltPyInt::from(-2_i64)), vec![SmeltPyInt::from(5_i64), SmeltPyInt::from(3_i64), SmeltPyInt::from(1_i64)]);
        let base = int("9223372036854775806");
        assert_eq!(SmeltPyInt::range_values(&base, &(&base + &SmeltPyInt::from(4_i64)), &SmeltPyInt::from(2_i64)).iter().map(ToString::to_string).collect::<Vec<_>>(), ["9223372036854775806", "9223372036854775808"]);
        assert_eq!(SmeltPyInt::from(255_i64).bit_length(), SmeltPyInt::from(8_i64));
        assert_eq!(SmeltPyInt::from(-2_i64).abs(), SmeltPyInt::from(2_i64));
    }

    #[test]
    fn a_walked_range_has_the_numbers_of_the_listed_one() {
        let near = |text: &str| (-3_i64..=3).map(|offset| &int(text) + &SmeltPyInt::from(offset)).collect::<Vec<_>>();
        let steps = ["-4", "-1", "1", "3", "9223372036854775807", "-9223372036854775808", "18446744073709551616"].map(int);
        for text in ["0", "9223372036854775807", "-9223372036854775808", "36893488147419103232"] {
            for (start, limit) in near(text).into_iter().flat_map(|start| near(text).into_iter().map(move |limit| (start.clone(), limit))) {
                for step in &steps {
                    let mut listed = SmeltPyInt::range_values(&start, &limit, step);
                    let walk = |range: &SmeltPyRange| std::iter::from_fn(|| range.has_next().then(|| range.next())).collect::<Vec<_>>();
                    let backwards = SmeltPyRange::new(&start, &limit, step).reversed();
                    assert_eq!(walk(&SmeltPyRange::new(&start, &limit, step)), listed, "range({start}, {limit}, {step})");
                    listed.reverse();
                    assert_eq!(walk(&backwards), listed, "reversed(range({start}, {limit}, {step}))");
                }
            }
        }
        let full = SmeltPyRange::new(&int("-9223372036854775808"), &int("9223372036854775807"), &int("1"));
        let backwards = full.reversed();
        assert_eq!([backwards.next(), backwards.next()], ["9223372036854775806", "9223372036854775805"].map(int));
        assert_eq!([full.next(), full.next()], ["-9223372036854775808", "-9223372036854775807"].map(int));
        let endless = SmeltPyRange::new(&int("0"), &int("1208925819614629174706176"), &int("1"));
        assert_eq!((endless.reversed().next(), endless.next()), (int("1208925819614629174706175"), int("0")));
        assert!(SmeltPyRange::checked(&int("0"), &int("3"), &int("0")).is_err());
    }
}

/// Python `round`, `str` methods and format specs: what `python3` answers.
mod py_text_family {
    use super::*;

    /// `repr(str)` escapes exactly what `str.isprintable()` rejects, each in
    /// `CPython`'s width (`\xhh`, `\uhhhh`, `\Uhhhhhhhh`); printable
    /// non-ASCII text stays as itself.
    #[test]
    fn str_repr_escapes_what_cpython_escapes() {
        assert_eq!(smelt_py_str_repr("tab\there\x01\x7f \u{e9} \u{200b}\u{a0}"), "'tab\\there\\x01\\x7f \u{e9} \\u200b\\xa0'");
        assert_eq!(smelt_py_str_repr("\u{2028}\u{e000}\u{10ffff}\u{1f600}"), "'\\u2028\\ue000\\U0010ffff\u{1f600}'");
        assert_eq!(smelt_py_str_repr("it's"), "\"it's\"");
        assert_eq!(smelt_py_str_repr("'\""), "'\\'\"'");
        assert!(smelt_py_is_printable(' ') && !smelt_py_is_printable('\u{3000}'));
    }

    #[test]
    fn round_is_correctly_rounded_half_to_even() {
        assert_eq!(smelt_py_round_float(2.675, 2), 2.67, "the double below 2.675 rounds down");
        assert_eq!(smelt_py_round_float(9.995, 2), 9.99);
        assert_eq!(smelt_py_round_float(0.125, 2), 0.12, "an exact tie goes to even");
        assert_eq!(smelt_py_round_float(0.375, 2), 0.38);
        assert_eq!(smelt_py_round_float(1234.5678, -2), 1200.0);
        assert_eq!(smelt_py_round_float(123_456_789.0, -10), 0.0);
        assert_eq!(smelt_py_round_float(-2.5, 0).to_bits(), (-2.0_f64).to_bits());
        assert_eq!(smelt_py_round_int(&SmeltPyInt::from(1250_i64), -2), SmeltPyInt::from(1200_i64));
        assert_eq!(smelt_py_round_int(&SmeltPyInt::from(1350_i64), -2), SmeltPyInt::from(1400_i64));
        assert_eq!(smelt_py_round_float_to_int(-0.5).ok(), Some(SmeltPyInt::from(0_i64)));
    }

    #[test]
    fn str_methods_follow_cpython() {
        assert_eq!(smelt_py_str_title("they're ßig"), "They'Re Ssig");
        assert_eq!(smelt_py_str_pad("ab", 7, "*", 'c').ok().as_deref(), Some("***ab**"));
        assert!(smelt_py_str_pad("ab", 7, "xy", 'c').is_err());
        assert_eq!(smelt_py_str_count("abc", "", 0, i64::MAX), 4);
        assert_eq!(smelt_py_str_find("abc", "", 5, i64::MAX, false), -1);
        assert_eq!(smelt_py_str_split_whitespace(" a b c ", 1, false), ["a", "b c "]);
        assert_eq!(smelt_py_str_split_whitespace(" a b c ", 1, true), [" a b", "c"]);
        assert_eq!(smelt_py_str_replace("abc", "", "-", 2), "-a-bc");
        assert_eq!(smelt_py_chr(0x1F600).ok().as_deref(), Some("\u{1F600}"));
        assert!(smelt_py_ord("ab").is_err());
    }

    #[test]
    fn format_specs_follow_the_mini_language() {
        let float = |value: f64, spec: &str| smelt_py_format_float(value, spec).ok();
        assert_eq!(float(1234.5678, "^12,.2f").as_deref(), Some("  1,234.57  "));
        assert_eq!(float(1234.5678, "=+12,.1f").as_deref(), Some("+    1,234.6"));
        assert_eq!(float(-0.0001, "z.1f").as_deref(), Some("0.0"));
        assert_eq!(float(1e16, ".3").as_deref(), Some("1e+16"));
        assert_eq!(float(1.0, ".3").as_deref(), Some("1.0"));
        let int = |value: i64, spec: &str| smelt_py_format_int(&SmeltPyInt::from(value), spec).ok();
        assert_eq!(int(-1_234_567, "#010b").as_deref(), Some("-0b100101101011010000111"));
        assert_eq!(int(1234, "010,d").as_deref(), Some("00,001,234"));
        assert_eq!(int(255, "_x").as_deref(), Some("ff"));
        assert!(smelt_py_format_int(&SmeltPyInt::from(1_i64), ".2d").is_err());
        assert!(smelt_py_format_str("a", ",").is_err());
        assert_eq!(smelt_py_format_str("hi", "*^7.1").ok().as_deref(), Some("***h***"));
    }

    /// On a total order `smelt_py_sort` is a stable ascending sort: for
    /// lists that merge and gallop (runs, duplicates, reversed stretches) it
    /// leaves what Rust's stable sort leaves, tags of equal keys included,
    /// in both directions.
    #[test]
    fn py_sort_is_a_stable_sort_on_a_total_order() {
        let mut state: u64 = 7;
        for len in [0_usize, 1, 2, 3, 63, 64, 65, 200, 1000, 4000] {
            for shape in 0..4_u64 {
                let items: Vec<(u64, usize)> = (0..len)
                    .map(|index| {
                        state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                        let noise = (state >> 33) % 100;
                        let key = match shape {
                            0 => noise % 10,
                            1 => index as u64 / 50 + noise % 2,
                            2 => (len - index) as u64 / 30,
                            _ => noise,
                        };
                        (key, index)
                    })
                    .collect();
                for reverse in [false, true] {
                    let mut ours = items.clone();
                    smelt_py_sort(&mut ours, reverse, |left, right| left.0 < right.0);
                    let mut expected = items.clone();
                    if reverse {
                        expected.sort_by_key(|item| ::std::cmp::Reverse(item.0));
                    } else {
                        expected.sort_by_key(|item| item.0);
                    }
                    assert_eq!(ours, expected, "len {len} shape {shape} reverse {reverse}");
                }
            }
        }
    }
}

/// Python's `collections` containers (`py_collections.rs`), against what
/// `CPython` 3.14 answers for the same calls.
mod py_collections_family {
    use super::*;

    /// A list of `int`s.
    fn ints(values: &[i64]) -> SmeltList<SmeltPyInt> {
        SmeltList::new(values.iter().copied().map(SmeltPyInt::from).collect())
    }

    /// A list of one-character `str`s.
    fn chars(text: &str) -> SmeltList<String> {
        SmeltList::new(text.chars().map(String::from).collect())
    }

    #[test]
    fn a_bounded_deque_drops_from_the_opposite_end() {
        let window = SmeltPyDeque::new(ints(&[1, 2, 3, 4]), Some(3)).expect("a non-negative bound");
        assert_eq!(window.py_repr(), "deque([2, 3, 4], maxlen=3)");
        window.appendleft(SmeltPyInt::from(0_i64));
        assert_eq!(window.py_repr(), "deque([0, 2, 3], maxlen=3)");
        window.rotate(-1);
        assert_eq!(window.py_repr(), "deque([2, 3, 0], maxlen=3)");
        assert!(SmeltPyDeque::new(ints(&[]), Some(-1)).is_err(), "a negative bound is a ValueError");
        let empty = SmeltPyDeque::new(ints(&[]), None).expect("no bound");
        assert!(empty.pop().is_err() && empty.popleft().is_err());
        assert_eq!(empty.py_repr(), "deque([])");
    }

    #[test]
    fn a_tuple_prints_compares_and_orders_by_its_items() {
        let tuple = |values: &[i64]| SmeltPyTuple::new(ints(values));
        assert_eq!(tuple(&[]).py_repr(), "()");
        assert_eq!(tuple(&[1]).py_repr(), "(1,)");
        assert_eq!(tuple(&[1, 2]).py_repr(), "(1, 2)");
        assert_eq!(tuple(&[1, 2]), tuple(&[1, 2]));
        assert!(tuple(&[1]) < tuple(&[1, 0]) && tuple(&[2]) > tuple(&[1, 9]));
        assert_eq!(tuple(&[1, 2]).get(-1).expect("in range"), SmeltPyInt::from(2_i64));
        assert!(tuple(&[1, 2]).get(2).is_err() && tuple(&[1, 2]).get(-3).is_err());
        let keys: SmeltJsSet<SmeltPyTuple<SmeltPyInt>> = [tuple(&[1]), tuple(&[1, 2]), tuple(&[1])].into_iter().collect();
        assert_eq!(keys.len(), 2, "a set holds equal tuples once");
        assert!(keys.contains(&tuple(&[1, 2])) && !keys.contains(&tuple(&[2, 1])));
    }

    /// `def f(a, /, b=.., *, c)`, called as `given` and `names` say.
    fn bound(given: i64, names: &str) -> String {
        const SHAPE: SmeltPyCallShape = SmeltPyCallShape { callee: "f", parameters: &[("a", false), ("b", true), ("c", false)], positional_only: 1, positional: 2, takes_items: false, takes_names: false, is_plain_class: false };
        smelt_py_bind_arguments(&SHAPE, &SmeltPyInt::from(given), &chars(names)).map_or_else(|error| error.to_string(), |()| "bound".to_owned())
    }

    /// The texts are what `CPython` 3.14 prints for the same calls.
    #[test]
    fn a_call_binds_as_cpython_binds_it_or_raises_its_error() {
        assert_eq!(bound(1, "c"), "bound");
        assert_eq!(bound(1, "bc"), "bound");
        for (given, names, error) in [
            (0, "c", "f() missing 1 required positional argument: 'a'"),
            (1, "", "f() missing 1 required keyword-only argument: 'c'"),
            (2, "bc", "f() got multiple values for argument 'b'"),
            (0, "ac", "f() got some positional-only arguments passed as keyword arguments: 'a'"),
            (3, "", "f() takes from 1 to 2 positional arguments but 3 were given"),
        ] {
            assert!(bound(given, names).contains(error), "f({given}, {names}): {}", bound(given, names));
        }
        let passed = chars("b");
        assert!(smelt_py_add_keywords("f", &passed, &chars("c")).is_ok());
        let repeated = smelt_py_add_keywords("f", &passed, &chars("b")).expect_err("passed twice");
        assert!(repeated.to_string().contains("f() got multiple values for keyword argument 'b'"));
    }

    #[test]
    fn a_counter_reads_zero_without_inserting_and_ranks_ties_in_insertion_order() {
        let letters = SmeltPyCounter::new(chars("abracadabra"));
        assert_eq!(letters.get(&"z".to_owned()), SmeltPyInt::from(0_i64));
        assert!(!letters.contains(&"z".to_owned()), "a missing read does not insert");
        assert_eq!(letters.py_repr(), "Counter({'a': 5, 'b': 2, 'r': 2, 'c': 1, 'd': 1})");
        assert_eq!(letters.most_common(Some(2)).to_vec(), vec![("a".to_owned(), SmeltPyInt::from(5_i64)), ("b".to_owned(), SmeltPyInt::from(2_i64))]);
        letters.subtract(chars("zz"));
        assert_eq!(letters.total(), SmeltPyInt::from(9_i64));
        let other = SmeltPyCounter::from_counts(SmeltList::new(vec![("a".to_owned(), SmeltPyInt::from(1_i64)), ("q".to_owned(), SmeltPyInt::from(4_i64))]));
        assert_eq!(letters.plus(&other).py_repr(), "Counter({'a': 6, 'q': 4, 'b': 2, 'r': 2, 'c': 1, 'd': 1})");
        assert_eq!(letters.minus(&other).py_repr(), "Counter({'a': 4, 'b': 2, 'r': 2, 'c': 1, 'd': 1})");
        assert_eq!(SmeltPyCounter::new(chars("")).py_repr(), "Counter()");
    }

    #[test]
    fn a_defaultdict_read_inserts_the_factorys_value_and_shares_it() {
        let groups: SmeltPyDefaultDict<i64, SmeltList<String>> = SmeltPyDefaultDict::new(SmeltList::default, "<class 'list'>", SmeltList::new(Vec::new()));
        groups.get_or_insert(3).push_item("abc".to_owned());
        assert_eq!(groups.py_repr(), "defaultdict(<class 'list'>, {3: ['abc']})");
        assert!(groups.get(&4).is_none() && !groups.contains(&4), "`get` does not insert");
        assert!(groups.delete(&4).is_err(), "`del` of a missing key is a KeyError");
    }

    #[test]
    fn an_ordered_dict_moves_and_pops_at_both_ends() {
        let ordered = SmeltPyOrderedDict::new(SmeltList::new(vec![("x".to_owned(), 1_i64), ("y".to_owned(), 2), ("z".to_owned(), 3)]));
        ordered.move_to_end(&"x".to_owned(), true).expect("present");
        ordered.move_to_end(&"z".to_owned(), false).expect("present");
        assert_eq!(ordered.py_repr(), "OrderedDict({'z': 3, 'y': 2, 'x': 1})");
        assert_eq!(ordered.popitem(false).expect("non-empty"), ("z".to_owned(), 3));
        assert_eq!(ordered.popitem(true).expect("non-empty"), ("x".to_owned(), 1));
        ordered.clear();
        assert!(ordered.popitem(true).is_err());
        assert_eq!(ordered.py_repr(), "OrderedDict()");
    }
}

/// The generated test runner (`test_runner.rs`): vitest's file model.
mod test_runner_family {
    use super::*;

    thread_local! {
        /// What the planned steps did, in order.
        static LOG: ::std::cell::RefCell<Vec<&'static str>> = const { ::std::cell::RefCell::new(Vec::new()) };
    }

    /// Records `entry` in the step log, answering as a passing step does.
    #[expect(clippy::unnecessary_wraps, reason = "a planned step answers a step result")]
    fn log(entry: &'static str) -> SmeltTestResult {
        LOG.with(|log| log.borrow_mut().push(entry));
        Ok(())
    }

    /// The outcomes as short words.
    fn words(outcomes: &[SmeltTestOutcome]) -> Vec<String> {
        outcomes.iter().map(|outcome| match outcome { SmeltTestOutcome::NotRun => "not run".to_owned(), SmeltTestOutcome::Passed => "passed".to_owned(), SmeltTestOutcome::Failed(message) => format!("failed: {message}") }).collect()
    }

    static NESTED: SmeltTestPlan = SmeltTestPlan {
        module_path: "fixture::__smelt_module_a_test",
        setup: &[SmeltTestStep::Blocking(|| log("module"))],
        scopes: &[
            SmeltTestScope { parent: 0, before_all: &[SmeltTestStep::Blocking(|| log("file beforeAll"))], after_all: &[SmeltTestStep::Blocking(|| log("file afterAll 1")), SmeltTestStep::Blocking(|| log("file afterAll 2"))], after_each: &[SmeltTestStep::Blocking(|| log("file afterEach"))] },
            SmeltTestScope { parent: 0, before_all: &[SmeltTestStep::Blocking(|| log("suite beforeAll"))], after_all: &[SmeltTestStep::Blocking(|| log("suite afterAll"))], after_each: &[SmeltTestStep::Blocking(|| log("suite afterEach 1")), SmeltTestStep::Blocking(|| log("suite afterEach 2"))] },
        ],
        tests: &[
            SmeltTestCase { name: "test_first", scope: 0, step: SmeltTestStep::Blocking(|| log("first")) },
            SmeltTestCase { name: "test_suite_a", scope: 1, step: SmeltTestStep::Blocking(|| log("suite a")) },
            SmeltTestCase { name: "test_suite_b", scope: 1, step: SmeltTestStep::Blocking(|| { log("suite b")?; Err("b failed".into()) }) },
            SmeltTestCase { name: "test_last", scope: 0, step: SmeltTestStep::Async(|| -> SmeltTestFuture { Box::pin(async { log("last") }) }) },
        ],
        outcomes: ::std::sync::OnceLock::new(),
    };

    #[test]
    fn a_file_runs_once_in_source_order_with_each_scope_hook_once() {
        // vitest: the module body first, then the tests in source order; a
        // scope's `beforeAll` before its first test and its `afterAll` after
        // its last, the file's last registered first; `afterEach` after every
        // test, failed ones too, innermost scope first and last registered
        // first; one test's failure is its own.
        LOG.with(|log| log.borrow_mut().clear());
        let outcomes = smelt_test_run_plan(&NESTED, &[true; 4]);
        assert_eq!(LOG.with(|log| log.borrow().clone()), ["module", "file beforeAll", "first", "file afterEach", "suite beforeAll", "suite a", "suite afterEach 2", "suite afterEach 1", "file afterEach", "suite b", "suite afterEach 2", "suite afterEach 1", "file afterEach", "suite afterAll", "last", "file afterEach", "file afterAll 2", "file afterAll 1"]);
        assert_eq!(words(&outcomes), ["passed", "passed", "failed: Error: \"b failed\"", "passed"]);
    }

    #[test]
    fn a_scope_with_no_selected_test_runs_no_hook() {
        // `vitest -t first`: the suite's hooks never run.
        LOG.with(|log| log.borrow_mut().clear());
        let outcomes = smelt_test_run_plan(&NESTED, &[true, false, false, false]);
        assert_eq!(LOG.with(|log| log.borrow().clone()), ["module", "file beforeAll", "first", "file afterEach", "file afterAll 2", "file afterAll 1"]);
        assert_eq!(words(&outcomes), ["passed", "not run", "not run", "not run"]);
    }

    static FAILING_HOOKS: SmeltTestPlan = SmeltTestPlan {
        module_path: "fixture",
        setup: &[],
        scopes: &[
            SmeltTestScope { parent: 0, before_all: &[], after_all: &[SmeltTestStep::Blocking(|| Err("cleanup".into()))], after_each: &[] },
            SmeltTestScope { parent: 0, before_all: &[SmeltTestStep::Blocking(|| panic!("no database"))], after_all: &[SmeltTestStep::Blocking(|| log("suite afterAll"))], after_each: &[SmeltTestStep::Blocking(|| log("never: the scope's tests did not run"))] },
        ],
        tests: &[
            SmeltTestCase { name: "test_suite", scope: 1, step: SmeltTestStep::Blocking(|| log("suite")) },
            SmeltTestCase { name: "test_last", scope: 0, step: SmeltTestStep::Blocking(|| log("last")) },
        ],
        outcomes: ::std::sync::OnceLock::new(),
    };

    #[test]
    fn a_failing_before_all_fails_its_scope_and_a_failing_after_all_its_last_test() {
        // A `beforeAll` that throws fails every test of its scope without
        // running them (its `afterAll` still runs); an `afterAll` that throws
        // has no suite result in libtest, so the scope's last test carries it.
        LOG.with(|log| log.borrow_mut().clear());
        let outcomes = smelt_test_run_plan(&FAILING_HOOKS, &[true, true]);
        assert_eq!(LOG.with(|log| log.borrow().clone()), ["suite afterAll", "last"]);
        assert_eq!(words(&outcomes), ["failed: beforeAll hook failed: no database", "failed: afterAll hook failed: Error: \"cleanup\""]);
    }

    #[test]
    fn the_command_line_selects_tests_as_libtest_does() {
        let parse = |args: &[&str]| SmeltTestFilter::parse(args.iter().map(|arg| (*arg).to_owned()));
        let name = smelt_test_full_name("fixture::__smelt_module_a_test", "test_suite_b");
        assert_eq!(name, "__smelt_module_a_test::test_suite_b");
        assert_eq!(smelt_test_full_name("fixture", "test_b"), "test_b");
        assert!(parse(&[]).selects(&name));
        assert!(parse(&["suite", "--test-threads", "4"]).selects(&name));
        // An option's value is not a filter.
        assert!(parse(&["--test-threads", "other"]).selects(&name));
        assert!(!parse(&["other"]).selects(&name));
        assert!(!parse(&["--skip", "suite"]).selects(&name));
        assert!(!parse(&["--skip=suite_b"]).selects(&name));
        assert!(parse(&["--exact", "__smelt_module_a_test::test_suite_b"]).selects(&name));
        assert!(!parse(&["--exact", "test_suite_b"]).selects(&name));
        assert!(!parse(&["--ignored"]).selects(&name));
        assert!(parse(&["--nocapture", "-q", "a_test"]).selects(&name));
    }
}

/// The erased carrier is moved, cloned and stored element by element in
/// every `Vec<SmeltUnknown>` (an erased array's buffer, a flattened list), so
/// its size is a per-element cost of every erased operation. A handle-sized
/// payload keeps it at four words, the size a hand-written dynamic value
/// (`serde_json::Value`) has: a variant that grows past three words of
/// payload, or a padded flag next to a handle, grows every erased value.
#[test]
fn erased_carrier_stays_four_words() {
    let word = ::std::mem::size_of::<usize>();
    assert_eq!(::std::mem::size_of::<SmeltArray>(), 3 * word, "SmeltArray: id + buffer + live-view cell");
    assert_eq!(::std::mem::size_of::<SmeltPromise>(), 2 * word, "SmeltPromise: id + shared future");
    assert_eq!(::std::mem::size_of::<SmeltUnknown>(), 4 * word, "SmeltUnknown grew past four words");
}

/// An `int` that may be a member of an `Enum` is as large as one that may only be a
/// big integer: the member is behind one handle.
#[test]
fn an_int_with_a_member_stays_two_words() {
    let word = ::std::mem::size_of::<usize>();
    assert_eq!(::std::mem::size_of::<SmeltPyInt>(), 2 * word, "SmeltPyInt: tag + number or handle");
}

/// The packed array identity keeps the id and the copy flag apart: a
/// detached copy compares and keys by the same id as the array it copies.
#[test]
fn array_identity_packs_the_copy_flag_beside_the_id() {
    let owned = SmeltArray::new(vec![SmeltUnknown::Number(1.0)]);
    let copy = SmeltArray::with_id(owned.id(), vec![SmeltUnknown::Number(1.0)]);
    assert_eq!(copy.id(), owned.id());
    assert!(copy.identity.is_detached());
    assert!(!owned.identity.is_detached());
    let rewrapped = SmeltArray::with_storage(copy.id(), copy.storage());
    assert_eq!(rewrapped.id(), owned.id());
    assert!(!rewrapped.identity.is_detached());
}

mod erased_method_family {
    use super::*;

    /// The erased array the caller holds and the list a method parameter
    /// `number[]` makes of it, where a copy may stand in.
    fn argument(items: Vec<SmeltUnknown>) -> (SmeltArray, SmeltList<f64>) {
        let caller = SmeltArray::new(items);
        let _adopts = smelt_adopt_containers("C.keep", 1, true);
        let list = SmeltList::<f64>::smelt_from_unknown(SmeltUnknown::Array(caller.clone()));
        (caller, list)
    }

    /// The caller's array becomes a view of the list: one array.
    #[test]
    fn a_numeric_array_is_the_list_the_method_gets() {
        let (caller, list) = argument(vec![SmeltUnknown::Number(1.0)]);
        list.borrow_mut().push(2.0);
        assert_eq!(caller.len(), 2, "the method's push is the caller's");
        assert_eq!(list.id(), caller.id(), "one identity");
    }

    /// An array holding a value the parameter's type does not declare is no view
    /// of a list that lost it.
    #[test]
    fn an_array_with_an_undeclared_value_keeps_it() {
        let (caller, list) = argument(vec![SmeltUnknown::Number(1.0), SmeltUnknown::String("x".into())]);
        assert_eq!(list.len(), 2, "the method gets as many elements");
        assert!(caller.live_view().is_none(), "the caller's array stays its own");
        let kept = caller.into_vec();
        assert!(matches!(kept.get(1), Some(SmeltUnknown::String(text)) if *text == "x"), "the text is still there");
    }

    /// An untyped object of these properties.
    fn object(entries: Vec<(&str, SmeltUnknown)>) -> SmeltObject {
        SmeltObject::new(entries.into_iter().map(|(key, value)| (JsString::from(key), value)).collect::<Vec<_>>())
    }

    /// An object whose values the dictionary's type has becomes a view of it.
    #[test]
    fn an_object_is_the_dictionary_read_from_it() {
        let held = object(vec![("a", SmeltUnknown::Number(1.0))]);
        let dictionary = held.clone().smelt_as_dictionary(f64::smelt_from_unknown);
        held.insert("b", SmeltUnknown::Number(2.0));
        assert_eq!(dictionary.get(&JsString::from("b")), Some(2.0), "the write is the dictionary's");
        assert!(held.store.is_live(), "the dictionary is the store");
    }

    /// An object with a value of another type stays the store.
    #[test]
    fn an_object_with_a_value_of_another_type_keeps_it() {
        let held = object(vec![("a", SmeltUnknown::Number(1.0)), ("t", SmeltUnknown::String("x".into()))]);
        let dictionary = held.clone().smelt_as_dictionary(f64::smelt_from_unknown);
        assert!(!held.store.is_live(), "the object is its own store");
        let _ = dictionary.insert(JsString::from("b"), 2.0);
        assert!(matches!(held.get("b"), Some(SmeltUnknown::Number(value)) if value.to_bits() == 2.0_f64.to_bits()), "the write is the object's");
        assert!(matches!(held.get("t"), Some(SmeltUnknown::String(_))), "the text is still there");
    }

    /// What a conversion that throws half way had converted takes any value still.
    #[test]
    fn an_object_takes_any_value_after_a_conversion_that_throws() {
        let (inner, list) = (object(vec![("a", SmeltUnknown::Number(1.0))]), SmeltArray::new(vec![SmeltUnknown::Number(3.0)]));
        let held = object(vec![("x", SmeltUnknown::Object(inner.clone())), ("y", SmeltUnknown::Null)]);
        let threw = ::std::panic::catch_unwind(::std::panic::AssertUnwindSafe(|| {
            held.clone().smelt_as_dictionary(|value| {
                assert!(!matches!(value, SmeltUnknown::Null), "the second entry throws");
                drop(SmeltList::<f64>::smelt_from_unknown(SmeltUnknown::Array(list.clone())));
                SmeltRecord::<JsString, f64>::smelt_from_unknown(value)
            })
        }));
        assert!(threw.is_err(), "the conversion throws");
        let _ = inner.insert("a", SmeltUnknown::String("x".into()));
        assert!(matches!(inner.get("a"), Some(SmeltUnknown::String(_))), "the text is there");
        assert_eq!(list.len(), 1, "the list has its item");
    }
}

mod list_link_family {
    use super::*;

    /// A `number[]` and its erased view: the array a generic that keeps `T`
    /// erased holds.
    fn linked(values: Vec<f64>) -> (SmeltList<f64>, SmeltList<SmeltUnknown>) {
        let typed = SmeltList::new(values);
        let erased = typed.clone().into_linked_unknown_list("number", SmeltUnknown::Number);
        (typed, erased)
    }

    /// The JavaScript numbers of an erased list.
    fn numbers(list: &SmeltList<SmeltUnknown>) -> Vec<f64> {
        list.to_vec()
            .into_iter()
            .map(|value| match value {
                SmeltUnknown::Number(number) => number,
                _ => f64::NAN,
            })
            .collect()
    }

    /// One array: writes through either handle, whole-buffer or element-wise,
    /// are read through the other, in any order.
    #[test]
    fn writes_from_both_sides_interleave() {
        let (typed, erased) = linked(vec![1.0, 2.0]);
        assert_eq!(erased.id(), typed.id(), "the erased view is the same array");
        erased.borrow_mut().push(SmeltUnknown::Number(3.0));
        typed.push_item(4.0);
        erased.set_index(0, SmeltUnknown::Number(10.0), || SmeltUnknown::Undefined);
        typed.borrow_mut().reverse();
        assert_eq!(typed.to_vec(), vec![4.0, 3.0, 2.0, 10.0]);
        assert_eq!(numbers(&erased), vec![4.0, 3.0, 2.0, 10.0]);
    }

    /// A `number[]` seen at a second typed element, and that view seen erased:
    /// the chain `{ a: number }[]`, `Record<string, number>[]`, `unknown[]`.
    fn chained(values: Vec<f64>) -> (SmeltList<f64>, SmeltList<JsString>, SmeltList<SmeltUnknown>) {
        let first = SmeltList::new(values);
        let middle = first.clone().into_linked_list(
            |value: f64| JsString::from(smelt_number_to_string(value)),
            |text: JsString| text.to_string().parse().unwrap_or(f64::NAN),
        );
        let last = middle.clone().into_linked_unknown_list("string", |text| SmeltUnknown::String(text.into()));
        (first, middle, last)
    }

    /// The JavaScript strings of an erased list.
    fn texts(list: &SmeltList<SmeltUnknown>) -> Vec<String> {
        list.to_vec().into_iter().map(|value| match value { SmeltUnknown::String(text) => text.to_string(), _ => "?".to_owned() }).collect()
    }

    /// Two typed views: whole-buffer and element writes through either one are
    /// read through the other, and each way back is the list it came from.
    #[test]
    fn two_typed_views_are_one_array() {
        let (first, middle, last) = chained(vec![1.0, 2.0]);
        drop(last);
        assert_eq!(middle.id(), first.id(), "the view is the same array");
        middle.push_item("3".into());
        middle.borrow_mut().reverse();
        assert_eq!(first.to_vec(), vec![3.0, 2.0, 1.0]);
        first.borrow_mut().truncate(1);
        first.set_index(0, 8.0, || 0.0);
        assert_eq!(middle.to_vec(), vec![JsString::from("8")]);
        let back = middle.into_linked_list(|_| f64::NAN, |_| JsString::from("?"));
        assert!(::std::rc::Rc::ptr_eq(&back.values, &first.values), "the way back is the first list");
    }

    /// Three views in a chain: a write through either end crosses the middle,
    /// one element or the whole buffer, and the last write wins.
    #[test]
    fn a_write_crosses_the_view_between() {
        let (first, middle, last) = chained(vec![1.0, 2.0]);
        last.push_item(SmeltUnknown::String("3".into()));
        assert_eq!(first.to_vec(), vec![1.0, 2.0, 3.0]);
        last.borrow_mut().reverse();
        assert_eq!(first.to_vec(), vec![3.0, 2.0, 1.0]);
        first.borrow_mut().remove(0);
        assert_eq!(texts(&last), vec!["2", "1"]);
        first.borrow_mut().push(5.0);
        last.set_index(0, SmeltUnknown::String("7".into()), || SmeltUnknown::Undefined);
        assert_eq!(first.to_vec(), vec![7.0, 1.0, 5.0]);
        assert_eq!(middle.to_vec(), ["7", "1", "5"].map(JsString::from));
    }

    /// The view between two others keeps them one array after its own last
    /// handle is gone, and is let go with them.
    #[test]
    fn the_view_between_outlives_its_handles() {
        let (first, middle, last) = chained(vec![1.0]);
        let between = ::std::rc::Rc::downgrade(&middle.values);
        drop(middle);
        last.borrow_mut().push(SmeltUnknown::String("2".into()));
        assert_eq!(first.to_vec(), vec![1.0, 2.0]);
        first.push_item(3.0);
        assert_eq!(texts(&last), vec!["1", "2", "3"]);
        last.borrow_mut().reverse();
        drop(last);
        assert_eq!(first.to_vec(), vec![3.0, 2.0, 1.0]);
        let _ = first.len();
        assert!(between.upgrade().is_none(), "the view between outlived one of its sides");
        assert_eq!(SMELT_LIST_HELD_COUNT.with(::std::cell::Cell::get), 0, "an end is still held");
    }

    /// A second conversion of the same array hands out the same erased
    /// buffer, and narrowing it back hands out the typed list itself.
    #[test]
    fn conversions_share_one_buffer_per_element_type() {
        let (typed, erased) = linked(vec![1.0]);
        let again = typed.clone().into_linked_unknown_list("number", SmeltUnknown::Number);
        assert!(::std::rc::Rc::ptr_eq(&erased.values, &again.values), "one array has one erased view");
        let back = smelt_typed_array_list(erased, |_, _| f64::NAN, SmeltUnknown::Number);
        assert!(::std::rc::Rc::ptr_eq(&back.values, &typed.values), "narrowing back is the typed list");
        back.push_item(2.0);
        assert_eq!(numbers(&again), vec![1.0, 2.0]);
    }

    /// A bulk write through the erased side outlives that side's last
    /// handle: the typed side still reads it.
    #[test]
    fn a_bulk_write_survives_its_last_handle() {
        let (typed, erased) = linked(vec![1.0, 2.0, 3.0]);
        erased.borrow_mut().reverse();
        drop(erased);
        assert_eq!(typed.to_vec(), vec![3.0, 2.0, 1.0]);
    }

    /// Dropping both sides frees both buffers, held writes included, once
    /// the program next touches a list; nothing stays held.
    #[test]
    fn dropping_both_sides_frees_the_buffers() {
        let (typed, erased) = linked(vec![1.0, 2.0]);
        let typed_buffer = ::std::rc::Rc::downgrade(&typed.values);
        let erased_buffer = ::std::rc::Rc::downgrade(&erased.values);
        erased.borrow_mut().push(SmeltUnknown::Number(3.0));
        drop(typed);
        drop(erased);
        let _ = SmeltList::new(vec![0.0]).len();
        assert!(typed_buffer.upgrade().is_none(), "the typed buffer leaked");
        assert!(erased_buffer.upgrade().is_none(), "the held erased buffer leaked");
        assert_eq!(SMELT_LIST_HELD_COUNT.with(::std::cell::Cell::get), 0, "an end is still held");
        let address = erased_buffer.as_ptr().cast::<()>() as usize;
        assert!(SMELT_LIST_LINKS.with(|links| !links.borrow().contains_key(&address)), "the link entry outlived its buffers");
    }

    /// Cost requirement: a list no link names has no table entry to look up,
    /// and a link ends with its first dead side, so a list that was once
    /// passed to an erased generic is a plain list again.
    #[test]
    fn a_link_ends_with_its_first_dead_side() {
        let (typed, erased) = linked(vec![1.0]);
        assert_ne!(::std::rc::Rc::weak_count(&typed.values), 0, "a linked buffer is marked by its weak handles");
        drop(erased);
        assert_eq!(typed.to_vec(), vec![1.0]);
        assert_eq!(::std::rc::Rc::weak_count(&typed.values), 0, "the link outlived its erased side");
    }

    /// Cost requirement: a value the typed side cannot hold, left by an erased
    /// side with no list any more, is converted once and not again by every
    /// later orphan check; the buffers still go with the typed list.
    #[test]
    fn a_refused_orphan_is_not_pulled_again() {
        const LEN: usize = 10_000;
        let conversions = ::std::rc::Rc::new(::std::cell::Cell::new(0_usize));
        let counter = ::std::rc::Rc::clone(&conversions);
        let typed = SmeltList::new(vec![1.0; LEN]);
        let erased = typed.clone().into_linked_unknown_list("number", move |value| {
            counter.set(counter.get() + 1);
            SmeltUnknown::Number(value)
        });
        let erased_buffer = ::std::rc::Rc::downgrade(&erased.values);
        erased.borrow_mut().push(SmeltUnknown::String("text".into()));
        drop(erased);
        let other = SmeltList::new(vec![0.0]);
        let _ = other.len();
        let after_first_check = conversions.get();
        for _ in 0..100 { let _ = other.len(); }
        assert_eq!(conversions.get(), after_first_check, "a later check converted the buffer again");
        ::std::panic::catch_unwind(::std::panic::AssertUnwindSafe(|| typed.len())).expect_err("the typed side still throws");
        drop(typed);
        let _ = other.len();
        assert!(erased_buffer.upgrade().is_none(), "the refused buffer outlived both lists");
    }

    /// Many links at once: each written side reaches its own typed list, and
    /// dead links do not pile up in the table.
    #[test]
    fn dead_links_do_not_accumulate() {
        for round in 0..1000 {
            let (typed, erased) = linked(vec![f64::from(round), 0.0]);
            erased.borrow_mut().reverse();
            drop(erased);
            assert_eq!(typed.to_vec(), vec![0.0, f64::from(round)]);
        }
        let rows = (0..100).map(|row| linked(vec![f64::from(row)])).collect::<Vec<_>>();
        for (_, erased) in &rows { erased.borrow_mut().push(SmeltUnknown::Number(9.0)); }
        for (row, (typed, _)) in (0..100).zip(&rows) { assert_eq!(typed.to_vec(), vec![f64::from(row), 9.0]); }
        drop(rows);
        let _live = (0..100).map(|row| linked(vec![f64::from(row)])).collect::<Vec<_>>();
        let entries = SMELT_LIST_LINKS.with(|links| links.borrow().len());
        assert!(entries <= 600, "{entries} table entries for 200 live ends");
    }

    /// A write to the other side while one side is borrowed (a callback run
    /// during iteration) does not borrow it twice; the borrowed side catches
    /// up once its borrow ends.
    #[test]
    fn a_write_during_a_borrow_does_not_borrow_twice() {
        let (typed, erased) = linked(vec![1.0, 2.0]);
        {
            let walking = erased.values.borrow();
            typed.push_item(3.0);
            assert_eq!(walking.len(), 2, "the borrowed buffer is left alone");
        }
        assert_eq!(numbers(&erased), vec![1.0, 2.0, 3.0]);
    }

    /// A value the typed element cannot hold stays on the erased side, and
    /// the typed side's next use throws a `TypeError` naming both kinds.
    #[test]
    fn a_foreign_value_throws_a_type_error_on_the_typed_side() {
        let (typed, erased) = linked(vec![1.0]);
        erased.push_item(SmeltUnknown::String("text".into()));
        assert_eq!(erased.len(), 2, "the erased side keeps the value");
        let thrown = ::std::panic::catch_unwind(::std::panic::AssertUnwindSafe(|| typed.len()))
            .expect_err("the typed side must throw");
        let payload = thrown.downcast_ref::<SmeltPanic>().expect("a JavaScript exception");
        assert_eq!(payload.class, "TypeError");
        assert_eq!(payload.message, "Smelt list cast: expected number, got string");
    }

    /// An element with no value for `undefined`, as a generated record has none.
    #[derive(Clone)]
    struct Named(f64);
    impl SmeltFromUnknown for Named {
        fn smelt_from_unknown(value: SmeltUnknown) -> Self {
            match value {
                SmeltUnknown::Number(value) => Self(value),
                _ => smelt_panic_throw(smelt_throw(SmeltUnknown::String("no name".into()))),
            }
        }
    }

    /// A value whose conversion itself throws is foreign like any other: the
    /// write that brings it goes through, a use of another list is not
    /// disturbed by it, and the typed side's next use throws that error.
    #[test]
    fn a_conversion_that_throws_throws_on_the_typed_side() {
        let typed = SmeltList::new(vec![Named(1.0)]);
        let erased = typed.clone().into_linked_unknown_list("object", |value| SmeltUnknown::Number(value.0));
        erased.push_item(SmeltUnknown::Undefined);
        assert_eq!(erased.len(), 2, "the erased side keeps the value");
        drop(erased);
        let other = SmeltList::new(vec![0.0]);
        for _ in 0..3 { assert_eq!(other.len(), 1); }
        let thrown = ::std::panic::catch_unwind(::std::panic::AssertUnwindSafe(|| typed.len()))
            .expect_err("the typed side must throw");
        assert_eq!(thrown.downcast_ref::<SmeltPanic>().expect("a JavaScript exception").message, "no name");
    }
}

/// Python's `print` may wait in a burst, but not once the buffer is full, on a
/// terminal at the end of a line, or with `PYTHONUNBUFFERED` set.
#[test]
fn printed_text_waits_only_where_it_may() {
    let buffer = |mode, held: usize| SmeltPrintBuffer { text: vec![b'x'; held], mode, last: None, burst: 0, flusher: false, failure: None };
    assert!(!buffer(SmeltPrintMode::Bursts, 5).must_write("line\n"));
    assert!(buffer(SmeltPrintMode::Bursts, SMELT_PRINT_FULL).must_write("line\n"));
    assert!(buffer(SmeltPrintMode::Lines, 5).must_write("line\n"));
    assert!(!buffer(SmeltPrintMode::Lines, 5).must_write("part"));
    assert!(buffer(SmeltPrintMode::Unbuffered, 5).must_write("part"));
}

/// What `SmeltKey` promises, for every type that has a rule of its own.
mod key_family {
    use super::*;

    /// Checks the law on `kinds`: the values of one kind are one key, and those
    /// of two kinds are two.
    fn keep_the_law<K: SmeltKey + ::std::fmt::Debug>(kinds: &[&[K]]) {
        for (kind, lefts) in kinds.iter().enumerate() {
            for (other_kind, rights) in kinds.iter().enumerate() {
                for (left, right) in lefts.iter().flat_map(|left| rights.iter().map(move |right| (left, right))) {
                    let is_one = kind == other_kind;
                    assert_eq!(left.same_key(right), is_one, "{left:?} and {right:?}");
                    if is_one {
                        assert_eq!(left.key_hash(), right.key_hash(), "the hashes of {left:?} and {right:?}");
                        assert_eq!(left.checked_hash(), right.checked_hash(), "the checked hashes of {left:?} and {right:?}");
                        assert_eq!(left.integer_key(), right.integer_key(), "the integers of {left:?} and {right:?}");
                    } else if let Some(integer) = left.integer_key() {
                        assert_ne!(Some(integer), right.integer_key(), "{left:?} and {right:?} share an integer");
                    }
                }
            }
        }
    }

    fn python(value: SmeltPyValue) -> SmeltUnknown {
        SmeltUnknown::Python(::std::rc::Rc::new(value))
    }

    /// The zeros are one number, every `NaN` is one, and a hole is neither.
    #[test]
    fn numbers_are_keys_by_same_value_zero() {
        keep_the_law(&[
            &[0.0, -0.0],
            &[f64::NAN, -f64::NAN],
            &[smelt_number_hole(), smelt_number_hole()],
            &[1.0],
            &[-1.0],
            &[0.5],
            &[f64::INFINITY],
            &[f64::from(i32::MAX)],
            &[f64::from(i32::MIN)],
            &[f64::from(i32::MAX) + 1.0],
            &[f64::from(i32::MIN) - 1.0],
        ]);
    }

    /// Python's `1`, `1.0` and `True` are one key, whatever holds them, and an
    /// `int` past 2^53 is not the `float` it rounds to.
    #[test]
    fn python_numbers_are_keys_by_value() {
        let past = SmeltPyInt::from(9_007_199_254_740_993_i64);
        keep_the_law(&[&[SmeltPyInt::from(1_i64), SmeltPyInt::Bool(true)], &[SmeltPyInt::from(0_i64), SmeltPyInt::Bool(false)], ::std::slice::from_ref(&past)]);
        let kinds = [
            vec![SmeltPyValue::Int(SmeltPyInt::from(1_i64)), SmeltPyValue::Float(1.0), SmeltPyValue::Bool(true)],
            vec![SmeltPyValue::Int(SmeltPyInt::from(0_i64)), SmeltPyValue::Float(-0.0), SmeltPyValue::Float(0.0), SmeltPyValue::Bool(false)],
            vec![SmeltPyValue::Float(f64::NAN), SmeltPyValue::Float(-f64::NAN)],
            vec![SmeltPyValue::Int(past)],
            vec![SmeltPyValue::Float(9_007_199_254_740_992.0)],
            vec![SmeltPyValue::Str("1".to_owned())],
            vec![SmeltPyValue::None],
        ];
        keep_the_law(&kinds.each_ref().map(Vec::as_slice));
        let erased = kinds.map(|kind| kind.into_iter().map(python).collect::<Vec<_>>());
        keep_the_law(&erased.each_ref().map(Vec::as_slice));
    }

    /// An erased value is a key by JavaScript's rule: a number is no boolean, and
    /// a Python value carried whole is none of JavaScript's.
    #[test]
    fn erased_values_are_keys_by_value_or_by_object() {
        let list = SmeltUnknown::Array(vec![SmeltUnknown::Number(1.0)].into());
        let twin = SmeltUnknown::Array(vec![SmeltUnknown::Number(1.0)].into());
        let record = SmeltUnknown::Object(object(&[]));
        keep_the_law(&[
            &[SmeltUnknown::Number(0.0), SmeltUnknown::Number(-0.0)],
            &[SmeltUnknown::Number(f64::NAN), SmeltUnknown::Number(-f64::NAN)],
            &[SmeltUnknown::Number(1.0)],
            &[SmeltUnknown::Bool(true)],
            &[text("1"), text("1")],
            &[SmeltUnknown::Null],
            &[SmeltUnknown::Undefined],
            &[list.clone(), list],
            &[twin],
            &[record.clone(), record],
            &[python(SmeltPyValue::Int(SmeltPyInt::from(1_i64))), python(SmeltPyValue::Bool(true))],
            &[python(SmeltPyValue::Str("1".to_owned()))],
        ]);
    }

    /// A Python tuple is its items, each by its own rule.
    #[test]
    fn python_tuples_are_keys_by_their_items() {
        let one = SmeltPyInt::from(1_i64);
        keep_the_law(&[
            &[(one.clone(), 0.0), (SmeltPyInt::Bool(true), -0.0)],
            &[(one.clone(), f64::NAN), (one.clone(), -f64::NAN)],
            &[(one, 1.0)],
            &[(SmeltPyInt::from(2_i64), 1.0)],
        ]);
        let sized = |items: &[f64]| SmeltPyTuple::new(SmeltList::new(items.to_vec()));
        keep_the_law(&[&[sized(&[0.0, 1.0]), sized(&[-0.0, 1.0])], &[sized(&[0.0])], &[sized(&[])]]);
        let frozen = |items: &[f64]| SmeltPyFrozenSet::new(items.iter().copied().collect::<SmeltJsSet<f64>>());
        keep_the_law(&[&[frozen(&[0.0, 1.0]), frozen(&[1.0, -0.0])], &[frozen(&[0.0])], &[frozen(&[])]]);
    }

    /// A Python `range` is the numbers it is: its stop is none of them, its step is
    /// told by two, and nothing of an empty one is. So is one inside a tuple.
    #[test]
    fn python_ranges_are_keys_by_their_numbers() {
        let past = &SmeltPyInt::from(i64::MAX) * &SmeltPyInt::from(4_i64);
        let of = |start: i64, stop: i64, step: i64| SmeltPyRangeObject::new(&SmeltPyInt::from(start), &SmeltPyInt::from(stop), &SmeltPyInt::from(step));
        let far = |more: i64, step: i64| SmeltPyRangeObject::new(&past, &(&past + &SmeltPyInt::from(more)), &SmeltPyInt::from(step));
        let kinds = [
            vec![of(0, 0, 1), of(5, 2, 1), of(9, 9, 4), of(2, 5, -1)],
            vec![of(0, 3, 2), of(0, 4, 2)],
            vec![of(0, 3, 1)],
            vec![of(7, 8, 3), of(7, 9, 5), of(7, 6, -1)],
            vec![of(5, 0, -2), of(5, -1, -2)],
            vec![of(1, 6, 2)],
            vec![far(5, 3), far(6, 3)],
            vec![far(1, 1), far(4, 9)],
        ];
        keep_the_law(&kinds.each_ref().map(Vec::as_slice));
        let held = kinds.map(|kind| kind.into_iter().map(|range| (1.0, range)).collect::<Vec<_>>());
        keep_the_law(&held.each_ref().map(Vec::as_slice));
    }

    /// An absence is one key, `undefined` held by a value included, and `null`
    /// another.
    #[test]
    fn absences_are_keys_of_their_own() {
        keep_the_law(&[&[None, None], &[Some(0.0), Some(-0.0)], &[Some(f64::NAN)]]);
        keep_the_law(&[&[None, Some(SmeltUnknown::Undefined)], &[Some(SmeltUnknown::Null)], &[Some(SmeltUnknown::Number(0.0))]]);
        keep_the_law(&[&[None, Some(Some(SmeltUnknown::Undefined))], &[Some(None)], &[Some(Some(SmeltUnknown::Null))]]);
        keep_the_law(&[&[None, Some(())]]);
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    enum Mode {
        Fast,
        Slow,
        Off,
    }
    smelt_variants!(Mode { Fast = "fast", Slow = "slow", Off = "off" });

    /// A union of texts is a key by its arm, which a set holds in a bitmap.
    #[test]
    fn texts_of_a_union_are_keys_by_their_arm() {
        keep_the_law(&[&[Mode::Fast, Mode::Fast], &[Mode::Slow], &[Mode::Off]]);
        let modes: SmeltJsSet<Mode> = SmeltJsSet::from_slice(&[Mode::Off, Mode::Fast, Mode::Off]);
        assert_eq!(modes.iter().collect::<Vec<_>>(), [Mode::Off, Mode::Fast], "in the order of insertion");
        assert!(!modes.contains(&Mode::Slow), "the arm between is no member");
        assert!(modes.insert(Mode::Slow), "it is a new one");
        assert!(modes.remove(&Mode::Off), "a member goes");
        assert!(!modes.contains(&Mode::Off) && modes.contains(&Mode::Fast), "and only that one");
        assert!(modes.insert(Mode::Off), "it comes back");
        assert_eq!(modes.iter().collect::<Vec<_>>(), [Mode::Fast, Mode::Slow, Mode::Off], "last");
    }

    /// A bitmap answers as the hashed index does, before and after it becomes one.
    #[test]
    fn a_set_answers_the_same_by_bitmap_and_by_hash() {
        let numbers = [3.0, 5.0, -0.0, 3.0, 1.0, 0.0, 130.0, f64::NAN, 2.5, 4.0];
        let dense: SmeltJsSet<f64> = SmeltJsSet::from_slice(&[3.0, 1.0, 2.0, -0.0, 0.0, 3.0]);
        let hashed: SmeltJsSet<Option<f64>> = [3.0, 1.0, 2.0, -0.0, 0.0, 3.0].into_iter().map(Some).collect();
        for number in numbers {
            assert_eq!(dense.contains(&number), hashed.contains(&Some(number)), "{number} at first");
            assert_eq!(dense.insert(number), hashed.insert(Some(number)), "{number} inserted");
            assert_eq!(dense.remove(&1.0), hashed.remove(&Some(1.0)), "1 removed");
        }
        assert!(dense.iter().map(Some).map(|member| member.key_hash()).eq(hashed.iter().map(|member| member.key_hash())), "the same members in one order");
    }

    /// A list, a record, a map and a set are the objects they are, whatever they
    /// hold. Where Python asks for the hash of one, it has none.
    #[test]
    fn containers_are_keys_by_the_object_they_are() {
        fn one_object<K: SmeltKey + Clone + ::std::fmt::Debug>(of: impl Fn() -> K, name: &'static str) {
            let (held, twin) = (of(), of());
            keep_the_law(&[&[held.clone(), held.clone()], &[twin]]);
            assert_eq!(held.checked_hash(), Err([name, name]));
        }
        one_object(|| SmeltList::new(vec![1.0]), "list");
        one_object(SmeltRecord::<String, f64>::new, "dict");
        one_object(|| SmeltJsMap::<f64, f64>::from([(1.0, 1.0)]), "dict");
        one_object(|| SmeltJsSet::from_slice(&[1.0]), "set");
        one_object(|| ::std::iter::once("a").collect::<SmeltPrimSet<&str>>(), "set");
    }

    /// A JavaScript object no value names is found by nothing, itself included.
    #[test]
    fn a_value_without_identity_is_never_found() {
        let key = vec![1.0];
        assert!(!key.same_key(&key), "each look at it is another array");
    }
}
