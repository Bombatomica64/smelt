// A record whose type has an index signature, reached by a key.
//
// `bag[key]` may name a property the type declares or one of the others, so in
// general it is a read of the whole object seen as a dictionary
// (`SmeltKeyedRecord::smelt_dictionary`, a view like those of `live_view.rs`).
// The others are in a dictionary of their own, which holds no declared name:
// what it has under the key is the property. Only a key it does not have, and
// an object that keeps values no property of its type can hold, need the view.

// @smelt:item SmeltKeyed when keyed_records
/// A record whose type has an index signature.
pub trait SmeltKeyedRecord: SmeltLiveObject {
    //~ What the signature's keys are stored as.
    type Key;
    //~ What the signature says each property holds.
    type Held;
    //~ The dictionary of the properties the type does not declare, as the object
    //~ holds it.
    fn smelt_open_part(&self) -> SmeltRecord<Self::Key, Self::Held>;
    //~ The whole object as a dictionary: the same object, read and written.
    fn smelt_dictionary(&self) -> SmeltRecord<Self::Key, Self::Held>;
}

/// A record that one operation reaches by a key: the dictionary of its properties,
/// made only when the key is not in the open part.
#[derive(Clone)]
pub struct SmeltKeyed<R>(R);

impl<R: SmeltKeyedRecord> SmeltKeyed<R> where R::Key: ::std::cmp::Eq + ::std::hash::Hash + Clone + SmeltPropertyKey + 'static, R::Held: Clone + 'static {
    //~ What the open part answers for `key`, unless the object keeps values
    //~ beside it.
    fn held(&self, key: &R::Key) -> Option<R::Held> {
        let beside = smelt_open_shape_read(self.0.smelt_live_address(), |shape| !shape.extras.is_empty() || !shape.deleted.is_empty());
        if beside == Some(true) { return None; }
        self.0.smelt_open_part().get(key)
    }
    #[allow(dead_code)]
    fn get(&self, key: &R::Key) -> Option<R::Held> { self.held(key).or_else(|| self.0.smelt_dictionary().get(key)) }
    //~ A property that is there keeps its place among the keys.
    #[allow(dead_code)]
    fn insert(&self, key: R::Key, value: R::Held) {
        if self.held(&key).is_some() { self.0.smelt_open_part().insert(key, value); } else { self.0.smelt_dictionary().insert(key, value); }
    }
}
// @smelt:item-end
