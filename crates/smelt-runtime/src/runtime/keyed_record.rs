// A record whose type has an index signature, reached by a key.
//
// `bag[key]` may name a property the type declares or one of the others, so in
// general it is a read of the whole object seen as a dictionary
// (`SmeltKeyedRecord::smelt_dictionary`, a view like those of `live_view.rs`).
// The others are in a dictionary of their own, which holds no declared name:
// what it has under the key is the property, and a key that is no declared name
// is there or nowhere. Only a declared name, an object that keeps values no
// property of its type can hold, and the first property added need the view.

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
    //~ Whether the object keeps a value beside its properties, or hides one.
    #[inline]
    fn keeps(&self) -> bool { SMELT_SHAPES_KEEP.with(::std::cell::Cell::get) && smelt_open_shape_read(self.0.smelt_live_address(), SmeltOpenShape::keeps) == Some(true) }
    #[inline]
    fn declares(&self, key: &R::Key) -> bool { key.smelt_live_key().is_none_or(|key| self.0.smelt_field_names().iter().any(|name| key == **name)) }
    #[allow(dead_code)]
    #[inline]
    fn get(&self, key: &R::Key) -> Option<R::Held> {
        if !self.keeps() {
            let found = self.0.smelt_open_part().get(key);
            if found.is_some() || !self.declares(key) { return found; }
        }
        self.0.smelt_dictionary().get(key)
    }
    //~ A property that is there keeps its place among the keys; a new one is the
    //~ last, which the shape of the object says once it has one.
    #[allow(dead_code)]
    #[inline]
    fn insert(&self, key: R::Key, value: R::Held) {
        if self.keeps() || self.declares(&key) { self.0.smelt_dictionary().insert(key, value); return; }
        let open = self.0.smelt_open_part();
        let Err(value) = open.smelt_replace(&key, value) else { return };
        if smelt_open_shape_added(self.0.smelt_live_address(), &key) { open.insert(key, value); } else { self.0.smelt_dictionary().insert(key, value); }
    }
}

/// Put `key`, a new property of the object at `address`, last in its own-key
/// order. `false` when the object has no shape yet.
fn smelt_open_shape_added(address: usize, key: &impl SmeltPropertyKey) -> bool {
    let Some(key) = key.smelt_live_key() else { return false };
    SMELT_OPEN_SHAPES.with(|shapes| {
        let mut shapes = shapes.borrow_mut();
        if shapes.len() == 0 { return false; }
        shapes.get_mut(address).map(|shape| shape.order.push(key.to_js_string())).is_some()
    })
}

impl<K: ::std::cmp::Eq + ::std::hash::Hash + Clone + SmeltPropertyKey, V> SmeltRecord<K, V> {
    //~ Give the entry `key` the value `value`; the value back when there is none.
    #[inline]
    fn smelt_replace(&self, key: &K, value: V) -> Result<(), V> {
        //~ What it held is dropped after the borrow: dropping it can run code
        //~ that reads the dictionary.
        let replaced = match self.store.borrow_mut().get_mut(key) { Some(slot) => ::std::mem::replace(slot, value), None => return Err(value) };
        drop(replaced);
        Ok(())
    }
}
// @smelt:item-end
