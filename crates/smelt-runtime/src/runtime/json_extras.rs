// The properties of a typed JSON decode that the declared type does not name.
//
// TypeScript is structural: `const p: Point = JSON.parse('{"x":1,"y":2,"z":3}')`
// is a `Point` that still owns `z`, and `JSON.stringify(p)`, a spread, a key
// enumeration, deep equality and an erased view all see it. A record a typed
// decode builds (`smelt_mir::json_extras`, a whole-program fact) keeps those
// properties beside its typed fields:
//
// * a by-value record has one more field, a `SmeltJsonExtras`: empty (`None`,
//   one word, no allocation) unless the decoded object had such keys;
// * a reference record keeps them in its open shape (`live_view.rs`), the
//   side table that already holds what its erased views add, so its views
//   enumerate them in the object's own-key order.
//
// The typed fields stay the source of truth for every declared key: an extra
// entry never names one (every constructor here filters them out).

// @smelt:item SmeltJsonExtras when json_extras
/// A record's own properties its type does not declare, in insertion order.
#[derive(Clone, Debug, Default)]
struct SmeltJsonExtras(Option<Box<Vec<(JsString, SmeltUnknown)>>>);
impl SmeltJsonExtras {
    /// Build from `entries`, keeping the ones `declared` does not name and
    /// that are no runtime bookkeeping key.
    fn from_entries(entries: impl IntoIterator<Item = (JsString, SmeltUnknown)>, declared: &[&str]) -> Self {
        let kept = entries.into_iter().filter(|(key, _)| !key.starts_with("__smelt") && !declared.iter().any(|name| *key == **name)).collect::<Vec<_>>();
        Self((!kept.is_empty()).then(|| Box::new(kept)))
    }
    /// The properties of the erased `object` that `declared` does not name.
    fn undeclared(object: &SmeltObject, declared: &[&str]) -> Self { Self::from_entries(object.iter(), declared) }
    /// The properties of the spread sources `sources`, the later source
    /// winning a key, that the target type (`declared`) does not name.
    fn spread(sources: impl IntoIterator<Item = Self>, declared: &[&str]) -> Self {
        let mut merged: Vec<(JsString, SmeltUnknown)> = Vec::new();
        for (key, value) in sources.into_iter().flat_map(Self::into_entries) {
            match merged.iter_mut().find(|(name, _)| *name == key) { Some(slot) => slot.1 = value, None => merged.push((key, value)) }
        }
        Self::from_entries(merged, declared)
    }
    /// The properties, in insertion order.
    fn entries(&self) -> &[(JsString, SmeltUnknown)] { self.0.as_deref().map_or(&[], Vec::as_slice) }
    /// The properties, moved out.
    fn into_entries(self) -> Vec<(JsString, SmeltUnknown)> { self.0.map_or_else(Vec::new, |entries| *entries) }
    /// The properties as `console.log` lists them after the declared ones.
    #[allow(dead_code)]
    fn inspect_entries(&self) -> Vec<(String, &SmeltUnknown)> { self.entries().iter().map(|(key, value)| (key.to_string_lossy(), value)).collect() }
}
// Deep equality: the same keys holding deeply equal values, in any order
// (own-key order is not part of `toEqual` or a structural `==`).
impl PartialEq for SmeltJsonExtras {
    fn eq(&self, other: &Self) -> bool {
        self.entries().len() == other.entries().len() && self.entries().iter().all(|(key, value)| other.entries().iter().any(|(name, held)| name == key && held == value))
    }
}
// @smelt:item-end

// A structured clone copies each property as its erased value is copied.
// @smelt:item impl_SmeltStructuredClone_for_SmeltJsonExtras when json_extras & structured_clone_typed & structured_clone
impl SmeltStructuredClone for SmeltJsonExtras {
    fn smelt_clone_in(&self, memo: &mut SmeltCloneMemo) -> Result<Self, SmeltDataCloneError> {
        let entries = self.entries().iter().map(|(key, value)| value.smelt_clone_in(memo).map(|value| (key.clone(), value))).collect::<Result<Vec<_>, _>>()?;
        Ok(Self((!entries.is_empty()).then(|| Box::new(entries))))
    }
}
// @smelt:item-end

// A reference record keeps its undeclared properties in its open shape: read
// them from there, and give a freshly built record the ones it was built with.
// @smelt:item impl_SmeltJsonExtras_live when json_extras & live_views
impl SmeltJsonExtras {
    /// The undeclared properties of the reference record `record`.
    ///
    /// The open shape also lists a declared key a view overwrote with a value
    /// of another type; that one is the record's field, not an extra.
    #[allow(dead_code)]
    fn of_live(record: &dyn SmeltLiveObject) -> Self {
        let names = record.smelt_field_names();
        let extras = smelt_open_shape_read(record.smelt_live_address(), |shape| shape.extras.clone()).unwrap_or_default();
        Self::from_entries(extras, names)
    }
    /// Make these the undeclared properties of `record`, a record just built
    /// (its open shape, if any, is its declared keys): they follow its
    /// declared keys, in their own order.
    #[allow(dead_code)]
    fn adopt_into_live(self, record: &dyn SmeltLiveObject) {
        let entries = self.into_entries();
        if entries.is_empty() { return; }
        smelt_open_shape_write(record, |shape| {
            for (key, value) in entries {
                if !shape.order.contains(&key) { shape.order.push(key.clone()); }
                shape.extras.push((key, value));
            }
        });
    }
}

/// What one property of a record literal with spreads writes: the keys, and the
/// values of those its source does not declare.
struct SmeltSpreadPart {
    keys: Vec<JsString>,
    extras: SmeltJsonExtras,
}
#[allow(dead_code)]
impl SmeltSpreadPart {
    /// An explicit property.
    fn key(name: &str) -> Self { Self { keys: vec![JsString::from(name)], extras: SmeltJsonExtras::default() } }
    /// A spread of the reference record `record`.
    fn of_live(record: &dyn SmeltLiveObject) -> Self { Self { keys: smelt_live_own_keys(record), extras: SmeltJsonExtras::of_live(record) } }
    /// A spread of a record that has those of its `declared` properties that are
    /// present, and `extras` after them.
    fn of(declared: &[(&str, bool)], extras: SmeltJsonExtras) -> Self {
        let keys = declared.iter().filter(|(_, present)| *present).map(|(name, _)| JsString::from(*name)).chain(extras.entries().iter().map(|(key, _)| key.clone())).collect();
        Self { keys, extras }
    }
}

/// The properties of a record literal with spreads, in source order.
struct SmeltSpreadParts(Vec<SmeltSpreadPart>);
impl SmeltSpreadParts {
    /// Give `record`, just built from the typed values of these parts, the own
    /// keys they write: each where it was first written, with the value of the
    /// last part that writes it.
    //~
    //~ A key a source does not declare may be one the record does: its value goes
    //~ into the field, or beside it when the field cannot hold it. A declared key
    //~ that no part writes was deleted from its source.
    fn adopt_into_live(self, record: &dyn SmeltLiveObject) {
        let mut order: Vec<JsString> = Vec::new();
        let mut extras: Vec<(JsString, SmeltUnknown)> = Vec::new();
        for SmeltSpreadPart { keys, extras: written } in self.0 {
            extras.retain(|(name, _)| !keys.contains(name));
            extras.extend(written.into_entries());
            for key in keys { if !order.contains(&key) { order.push(key); } }
        }
        extras.retain(|(key, _)| !key.starts_with("__smelt"));
        let names = record.smelt_field_names();
        let extras = extras.into_iter().filter_map(|(key, value)| {
            if !names.iter().any(|name| key == **name) { return Some((key, value)); }
            record.smelt_field_set(key.as_js_str(), value).err().map(|value| (key, value))
        }).collect::<Vec<_>>();
        let present = record.smelt_field_entries().into_iter().map(|(key, _)| smelt_live_field_name(key)).collect::<Vec<_>>();
        order.retain(|key| present.contains(key) || extras.iter().any(|(name, _)| name == key));
        let deleted = present.iter().filter(|key| !order.contains(key)).cloned().collect::<Vec<_>>();
        if extras.is_empty() && order == present { return; }
        smelt_open_shape_write(record, |shape| { shape.order = order; shape.extras = extras; shape.deleted = deleted; });
    }
}

/// The own keys of `record`, in order.
fn smelt_live_own_keys(record: &dyn SmeltLiveObject) -> Vec<JsString> {
    let present = record.smelt_field_entries().into_iter().map(|(key, _)| smelt_live_field_name(key));
    let Some((mut order, deleted)) = smelt_open_shape_read(record.smelt_live_address(), |shape| (shape.order.clone(), shape.deleted.clone())) else { return present.collect() };
    let present = present.filter(|key| !deleted.contains(key)).collect::<Vec<_>>();
    let undeclared = |key: &JsString| !record.smelt_field_names().iter().any(|name| *key == **name);
    order.retain(|key| undeclared(key) || present.contains(key));
    for key in present { if !order.contains(&key) { order.push(key); } }
    order
}
// @smelt:item-end
