// A record whose type has an index signature, reached by a key.
//
// `bag[key]` may name a property the type declares or one of the others, so in
// general it is a read of the whole object seen as a dictionary
// (`SmeltKeyedRecord::smelt_dictionary`, a view like those of `live_view.rs`).
// The others are in a dictionary of their own, which holds no declared name:
// a key that is no declared name is there or nowhere, so the names are asked first
// and the key is hashed once at most. A declared name whose field is of the
// signature's type is that field. Only the other declared names, an object that keeps values no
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
    //~ Whether this is a record of another type seen as this one, which may declare
    //~ other names.
    #[inline]
    fn smelt_is_seen(&self) -> bool { false }
    //~ What the property `key` holds, where it is a field. Asked, like the next,
    //~ only of an object that keeps nothing beside its fields.
    fn smelt_named_get(&self, key: JsStr<'_>) -> SmeltNamed<Self::Held, ()>;
    //~ Store `value` in that field; the value back for any other key.
    fn smelt_named_set(&self, key: JsStr<'_>, value: Self::Held) -> SmeltNamed<(), Self::Held>;
}

/// What a key names in a record whose type has an index signature.
pub enum SmeltNamed<Field, Other> {
    //~ A field that always holds a value of the signature's type.
    Field(Field),
    //~ Another name the type declares.
    Declared(Other),
    //~ No name it declares.
    Open(Other),
}

/// A record that one operation reaches by a key: the dictionary of its properties,
/// made only when the key is not in the open part.
#[derive(Clone)]
pub struct SmeltKeyed<R>(R);

impl<R: SmeltKeyedRecord> SmeltKeyed<R> where R::Key: ::std::cmp::Eq + ::std::hash::Hash + Clone + SmeltPropertyKey + 'static, R::Held: Clone + 'static {
    //~ Whether the object keeps a value beside its properties, hides one, or
    //~ declares others than the type.
    #[inline]
    fn keeps(&self) -> bool { self.0.smelt_is_seen() || SMELT_SHAPES_KEEP.with(::std::cell::Cell::get) && smelt_open_shape_read(self.0.smelt_live_address(), SmeltOpenShape::keeps) == Some(true) }
    /// Whether a property may hold a value that the type's signature does not have.
    #[allow(dead_code)]
    #[inline]
    fn holds_elsewhere(&self) -> bool { self.keeps() }
    /// What the object has for `key`, as it is, where [`Self::holds_elsewhere`].
    #[allow(dead_code)]
    fn held_elsewhere(&self, key: &R::Key) -> Option<SmeltUnknown> { if self.keeps() { self.0.smelt_dictionary().held_elsewhere(key) } else { None } }
    #[allow(dead_code)]
    #[inline]
    fn get(&self, key: &R::Key) -> Option<R::Held> {
        if !self.keeps() {
            match key.smelt_live_key().map(|name| self.0.smelt_named_get(name)) {
                Some(SmeltNamed::Field(held)) => return Some(held),
                Some(SmeltNamed::Open(())) => return self.0.smelt_open_part().get(key),
                Some(SmeltNamed::Declared(())) | None => {}
            }
        }
        self.0.smelt_dictionary().get(key)
    }
    //~ A property that is there keeps its place among the keys; a new one is the
    //~ last, which the shape of the object says once it has one.
    #[allow(dead_code)]
    #[inline]
    fn insert(&self, key: R::Key, value: R::Held) {
        if self.keeps() { self.0.smelt_dictionary().insert(key, value); return; }
        let named = match key.smelt_live_key() { Some(name) => self.0.smelt_named_set(name, value), None => SmeltNamed::Declared(value) };
        let value = match named {
            SmeltNamed::Field(()) => return,
            SmeltNamed::Declared(value) => { self.0.smelt_dictionary().insert(key, value); return; }
            SmeltNamed::Open(value) => value,
        };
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
        shapes.entries.get_mut(&address).map(|shape| shape.value_mut().order.push(key.to_js_string())).is_some()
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
