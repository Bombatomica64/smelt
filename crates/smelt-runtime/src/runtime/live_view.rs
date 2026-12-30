// Live views: one typed record seen through its map-shaped handles.
//
// A generated record is one JavaScript object held by one cell
// (`Rc<RefCell<Inner>>`). A slot of another type that receives it -- `any`,
// `unknown`, an erased type parameter, `Record<string, V>` -- cannot hold that
// cell, so it holds a `SmeltObject`/`SmeltRecord` instead. That handle used to
// be a snapshot of the fields: a write through it never reached the record, a
// later write to the record never reached it, and a property added through it
// was lost with it.
//
// Here the handle is a VIEW. Its store carries a `SmeltLiveLink` to the record
// (`field_store.rs`), and:
//
// * reading or writing one data key goes to the record's field;
// * a whole-store read (keys, iteration, equality, JSON) first refreshes the
//   store from the record;
// * what a typed field cannot hold -- a property the record type does not
//   declare, a declared property that was deleted, an own-key order other than
//   the declaration's -- is kept beside the record's cell in
//   `SMELT_OPEN_SHAPES`, so it belongs to the object and not to any one view.
//
// The record stays the single source of truth and keeps its concrete type;
// nothing typed is routed through the erased carrier.

// @smelt:item SmeltLiveObject when live_views
/// A typed record as its map-shaped views read and write it.
//~
//~ Generated per reference record. Keys are JavaScript property names and
//~ values the erased carrier, because a view may be of any map type; the
//~ record converts at its own fields.
pub trait SmeltLiveObject {
    //~ The source spelling of every property the record type declares.
    fn smelt_field_names(&self) -> &'static [&'static str];
    //~ The current value of the declared property `key`, or `None` when the
    //~ record type declares no such property or an optional one is absent.
    fn smelt_field_get(&self, key: JsStr<'_>) -> Option<SmeltUnknown>;
    //~ Assign the declared property `key`. The value is handed back when the
    //~ record type does not declare `key`, and when it declares it at a type
    //~ this value is not of (JavaScript lets `p.name = {..}` through an `any`
    //~ view of a record whose `name` is a string; a typed field cannot hold
    //~ that, and coercing it would invent a value nobody wrote).
    fn smelt_field_set(&self, key: JsStr<'_>, value: SmeltUnknown) -> Result<(), SmeltUnknown>;
    //~ Every declared property that is present, in declaration order.
    fn smelt_field_entries(&self) -> Vec<(&'static str, SmeltUnknown)>;
    //~ The record's cell: the allocation its identity and open shape hang on.
    fn smelt_live_cell(&self) -> ::std::rc::Rc<dyn ::std::any::Any>;
    //~ The address of that cell, which is what the open-shape table is keyed by.
    fn smelt_live_address(&self) -> usize;
    //~ The typed handle itself, so a view narrowed back to the record type
    //~ hands out this record rather than a copy.
    fn smelt_live_handle(&self) -> &dyn ::std::any::Any;
    //~ Whether every declared property is present in every value of the
    //~ record type (none is optional). The own keys of such a record are
    //~ then `smelt_field_names` until a view gives it an open shape, so a
    //~ view can list them without reading a value (`smelt_live_keys`).
    //~ Generated `true` where it holds; the default asks the values.
    fn smelt_fields_always_present(&self) -> bool { false }
    //~ The present properties of an object whose keys are not declared by its
    //~ type (a typed dictionary, `SmeltLiveDict`), in own-key order. `None`
    //~ for a record, whose properties are `smelt_field_entries`.
    fn smelt_dynamic_entries(&self) -> Option<Vec<(JsString, SmeltUnknown)>> { None }
    //~ The properties an index signature of the object's type describes, in the
    //~ order they were added: what a record whose type has one holds beside its
    //~ declared properties, typed (`smelt_field_get` and `smelt_field_set`
    //~ answer for them too).
    fn smelt_open_entries(&self) -> Vec<(JsString, SmeltUnknown)> { Vec::new() }
    //~ Whether the object's type has an index signature.
    fn smelt_has_open_part(&self) -> bool { false }
    //~ Delete the property `key` from an object that can lose one (a typed
    //~ dictionary). `false` for a record: a typed field cannot be absent, so
    //~ a view hides a deleted one instead (`smelt_live_remove`).
    fn smelt_field_remove(&self, _key: JsStr<'_>) -> bool { false }
    //~ Whether `key`, spelled in the runtime's own `__smelt` namespace, is a
    //~ property of this object rather than a view's bookkeeping: a record
    //~ owns the keys it declares (a symbol-keyed member is declared under its
    //~ storage spelling), a dictionary its symbol keys.
    fn smelt_owns_internal_key(&self, key: JsStr<'_>) -> bool { self.smelt_field_names().iter().any(|declared| key == **declared) }
    //~ Make this object a view of `record`, the typed record just built from
    //~ its properties, so the two are one. `false` for an object whose fields
    //~ are its own storage (a record, an instance): it stays as it is.
    fn smelt_live_become(&self, _record: ::std::rc::Rc<dyn SmeltLiveObject>) -> bool { false }
    //~ The object this one is a view of, once it is one (`smelt_live_become`).
    fn smelt_live_source(&self) -> Option<::std::rc::Rc<dyn SmeltLiveObject>> { None }
// @smelt:if accessors
    //~ Take over the getters and setters of `object`, whose place this record is
    //~ about to take: they run on the record from then on.
    fn smelt_take_accessors(&self, _object: &SmeltObject) {}
// @smelt:end
// @smelt:if viewed_objects
    //~ This object, when a read of it can run a getter: what asks for a key
    //~ alone then reads no value.
    fn smelt_accessors(&self) -> Option<&SmeltAccessorObject> { None }
// @smelt:end
}

/// The typed value `object` is, or is a view of, when it is a `T`.
fn smelt_live_origin<T: Clone + 'static>(object: &dyn SmeltLiveObject) -> Option<T> {
    object.smelt_live_handle().downcast_ref::<T>().cloned().or_else(|| object.smelt_live_source().and_then(|source| smelt_live_origin(&*source)))
}

/// Where a live record's `smelt_field_get` leaves the one value it reads.
//~
//~ The statements that erase a record's fields push `(key, value)` entries
//~ (`record_view_field_statements` in the code generator); a single-key read
//~ runs one of them into this slot instead of a vector.
pub struct SmeltLiveSlot(Option<SmeltUnknown>);
impl SmeltLiveSlot {
    #[inline]
    fn push(&mut self, entry: (&'static str, SmeltUnknown)) { self.0 = Some(entry.1); }
}

/// What one record's views changed that its typed fields cannot hold.
//~
//~ `order` is the object's own-key order from the moment it stopped being the
//~ declaration's; a declared key missing from it (set again after the shape
//~ was made, or an optional one filled in later) follows the listed ones.
//~ `extras` holds the properties the record type does not declare, and the
//~ declared ones a view overwrote with a value of another type: such a value
//~ shadows the field for every view, until a view writes a value the field
//~ can hold.
struct SmeltOpenShape {
    order: Vec<JsString>,
    extras: Vec<(JsString, SmeltUnknown)>,
    deleted: Vec<JsString>,
}

thread_local! {
    //~ The JavaScript string of each declared property name, by the address
    //~ AND length of its literal (literals share storage: `"p"` may be the
    //~ tail of `"tag-p"`, so neither alone names one). A view refresh names
    //~ every field of its record, and a `JsString` built per field per
    //~ refresh was most of its cost. The key is two addresses-sized words,
    //~ so the table hashes them with the address hasher: listing the keys or
    //~ serializing a view looks every declared name up, and the default
    //~ (SipHash) lookup was a third of `Object.keys` of a four-property view.
    static SMELT_LIVE_KEYS: ::std::cell::RefCell<::std::collections::HashMap<(usize, usize), JsString, ::std::hash::BuildHasherDefault<SmeltAddressHasher>>> = ::std::cell::RefCell::new(::std::collections::HashMap::default());
}

/// The JavaScript string of the declared property name `name`.
fn smelt_live_field_name(name: &'static str) -> JsString {
    SMELT_LIVE_KEYS.with(|keys| keys.borrow_mut().entry((name.as_ptr() as usize, name.len())).or_insert_with(|| JsString::from(name)).clone())
}

thread_local! {
    //~ The open shape of each record cell that has one. An entry lives as
    //~ long as its cell (see `SmeltAddressTable`).
    static SMELT_OPEN_SHAPES: ::std::cell::RefCell<SmeltAddressTable<SmeltOpenShape>> = ::std::cell::RefCell::new(SmeltAddressTable::new());
    //~ Whether some shape has ever kept a value beside its record, or hidden a
    //~ property of it. Until then no shape has to be looked up to know that.
    static SMELT_SHAPES_KEEP: ::std::cell::Cell<bool> = const { ::std::cell::Cell::new(false) };
    //~ Whether some object has ever had a shape. Until then a write has none to change.
    static SMELT_SHAPES_EXIST: ::std::cell::Cell<bool> = const { ::std::cell::Cell::new(false) };
}

impl SmeltOpenShape {
    //~ Whether the object has a value no property of its type holds, or lost one.
    fn keeps(&self) -> bool { !self.extras.is_empty() || !self.deleted.is_empty() }
    //~ Run `write`, and note whether the shape keeps something after it.
    fn changed<R>(&mut self, write: impl FnOnce(&mut Self) -> R) -> R {
        SMELT_SHAPES_EXIST.with(|exist| exist.set(true));
        let answer = write(self);
        if self.keeps() { SMELT_SHAPES_KEEP.with(|keep| keep.set(true)); }
        answer
    }
}

//~ Read the open shape of the cell at `address`, if it has one. The common
//~ record has none, and an empty table answers without hashing.
#[inline]
fn smelt_open_shape_read<R>(address: usize, read: impl FnOnce(&SmeltOpenShape) -> R) -> Option<R> {
    SMELT_OPEN_SHAPES.with(|shapes| {
        let shapes = shapes.borrow();
        if shapes.len() == 0 { return None; }
        shapes.get(address).map(read)
    })
}

/// Whether the record cell `cell` has an open shape: its views added or
/// deleted a property, or its own-key order is not the declaration's. A typed
/// whole-object observer (`console.log` of the record) asks before trusting
/// the field list.
#[allow(dead_code)]
fn smelt_live_is_open<T: ?Sized>(cell: &::std::rc::Rc<T>) -> bool {
    SMELT_OPEN_SHAPES.with(|shapes| {
        let shapes = shapes.borrow();
        shapes.len() != 0 && shapes.get(::std::rc::Rc::as_ptr(cell).cast::<()>() as usize).is_some()
    })
}

/// Whether the record cell `cell` has the own property `key`, which its type
/// declares (`declared`) or not: `key in record` on a live record.
//~
//~ A typed field cannot be absent, so a declared property is present unless a
//~ view deleted it; an undeclared one is present when a view added it. A cell
//~ with no open shape is exactly its declaration.
#[allow(dead_code)]
fn smelt_live_has<T: ?Sized>(cell: &::std::rc::Rc<T>, key: &str, declared: bool) -> bool {
    smelt_open_shape_read(::std::rc::Rc::as_ptr(cell).cast::<()>() as usize, |shape| {
        if declared { !shape.deleted.iter().any(|name| name.as_js_str() == key) } else { shape.extras.iter().any(|(name, _)| name.as_js_str() == key) }
    })
    .unwrap_or(declared)
}

/// Deep equality of two records of one type: what `toEqual` and a
/// structural `==` ask of a record held inside a typed list, dictionary,
/// tuple or optional.
//~
//~ A record handle's own `PartialEq` is identity (`===`). Deep equality
//~ compares own properties instead, and a record's own properties are what
//~ its views enumerate: the declared fields that are present plus whatever a
//~ view added, less what one deleted. So the comparison is the views', which
//~ also follows a cycle once. One object equals itself without being read.
#[allow(dead_code)]
fn smelt_live_deep_eq<T: SmeltLiveObject + IntoSmeltUnknown>(left: T, right: T) -> bool {
    left.smelt_live_address() == right.smelt_live_address() || left.into_smelt_unknown() == right.into_smelt_unknown()
}

//~ The properties `object`'s typed storage holds, in its own order: the
//~ present declared fields of a record and then its open part, every entry of a
//~ dictionary.
fn smelt_live_present(object: &dyn SmeltLiveObject) -> Vec<(JsString, SmeltUnknown)> {
    if let Some(entries) = object.smelt_dynamic_entries() { return entries; }
    let mut entries: Vec<_> = object.smelt_field_entries().into_iter().map(|(key, value)| (smelt_live_field_name(key), value)).collect();
    let open = object.smelt_open_entries();
    if !open.is_empty() { entries.extend(open); smelt_integer_keys_first(&mut entries); }
    entries
}

//~ Put the integer keys of `entries` first, ascending, the others after them in
//~ the order they have: the order of an ordinary object's own keys
//~ (OrdinaryOwnPropertyKeys, ECMA-262).
fn smelt_integer_keys_first<V>(entries: &mut [(JsString, V)]) {
    entries.sort_by_key(|(key, _)| key.smelt_array_index().map_or((1_u8, 0), |index| (0, index)));
}

//~ Change the open shape of `object`'s cell, creating it on first use with
//~ the record's present declared keys as the order so far.
fn smelt_open_shape_write<R>(object: &dyn SmeltLiveObject, write: impl FnOnce(&mut SmeltOpenShape) -> R) -> R {
    let cell = object.smelt_live_cell();
    let exists = smelt_open_shape_read(object.smelt_live_address(), |_| ()).is_some();
    let order = if exists { Vec::new() } else { smelt_live_present(object).into_iter().map(|(key, _)| key).collect() };
    SMELT_OPEN_SHAPES.with(|shapes| {
        if shapes.borrow().wants_sweep(&cell) { smelt_sweep_address_table(shapes); }
        shapes.borrow_mut().slot(&cell, || SmeltOpenShape { order, extras: Vec::new(), deleted: Vec::new() }).changed(write)
    })
}

/// The value of the data key `key` of the record behind a view, if it has one.
//~
//~ A dictionary that became a view (`smelt_live_become`) is asked nothing, here and
//~ below: its value type may not have what the object behind it holds.
fn smelt_live_get(object: &::std::rc::Rc<dyn SmeltLiveObject>, key: impl SmeltJsText) -> Option<SmeltUnknown> {
    if let Some(source) = object.smelt_live_source() { return smelt_live_get(&source, key); }
    let key = key.as_js_str();
    let open = smelt_open_shape_read(object.smelt_live_address(), |shape| {
        if let Some((_, value)) = shape.extras.iter().find(|(name, _)| name.as_js_str() == key) { return Some(Some(value.clone())); }
        if shape.deleted.iter().any(|name| name.as_js_str() == key) { return Some(None); }
        None
    });
    match open { Some(Some(found)) => found, _ => object.smelt_field_get(key) }
}

/// Write the data key `key` of the record behind a view: into its field when
/// the record type declares it, else as an undeclared property of the object.
fn smelt_live_set(object: &::std::rc::Rc<dyn SmeltLiveObject>, key: impl SmeltJsText, value: SmeltUnknown) {
    if let Some(source) = object.smelt_live_source() { return smelt_live_set(&source, key, value); }
    let key = key.as_js_str();
    //~ An absent optional property written through a view is a NEW own
    //~ property, last in key order (`{ b }` typed `{ a?, b }` lists `b, a`
    //~ once `a` is set): the shape opens with the keys present before it.
    //~ So is a property of the open part, which follows what is there now, not a
    //~ declared property filled in later.
    let declared = object.smelt_field_names().iter().any(|name| key == **name);
    let filled = !object.smelt_fields_always_present() && (declared || object.smelt_has_open_part()) && smelt_live_get(object, key).is_none();
    if filled { smelt_open_shape_write(&**object, |_| ()); }
    //~ An untyped container stored in a typed field is that field's container.
    let taken = { /*@if argument_aliases*/let _smelt_adopts = smelt_adopt_containers("", 0, true); /*@end*/object.smelt_field_set(key, value) };
    match taken {
        Ok(()) => {
            if filled { smelt_open_shape_write(&**object, |shape| if !shape.order.iter().any(|name| name.as_js_str() == key) { shape.order.push(key.to_js_string()); }); }
            //~ A deleted property written again is a NEW property: last in key
            //~ order. A field that holds its value again is no longer shadowed.
            let (revived, shadowed) = smelt_open_shape_read(object.smelt_live_address(), |shape| (shape.deleted.iter().any(|name| name.as_js_str() == key), shape.extras.iter().any(|(name, _)| name.as_js_str() == key))).unwrap_or((false, false));
            if revived || shadowed {
                let shadow = smelt_open_shape_write(&**object, |shape| {
                    if revived { shape.deleted.retain(|name| name.as_js_str() != key); shape.order.retain(|name| name.as_js_str() != key); shape.order.push(key.to_js_string()); }
                    shape.extras.iter().position(|(name, _)| name.as_js_str() == key).map(|position| shape.extras.remove(position))
                });
                drop(shadow);
            }
        }
        Err(value) => {
            //~ The value this replaces is dropped after the table is released:
            //~ dropping it can run code that reads the table.
            let replaced = smelt_open_shape_write(&**object, |shape| {
                if let Some(slot) = shape.extras.iter_mut().find(|(name, _)| name.as_js_str() == key) { return Some(::std::mem::replace(&mut slot.1, value)); }
                shape.extras.push((key.to_js_string(), value));
                //~ A declared key keeps its place; a deleted one comes back last.
                shape.deleted.retain(|name| name.as_js_str() != key);
                if !shape.order.iter().any(|name| name.as_js_str() == key) { shape.order.push(key.to_js_string()); }
                None
            });
            drop(replaced);
        }
    }
}

/// Delete the data key `key` of the record behind a view.
//~
//~ A field stored with its key loses the key itself (`SmeltPresence`). Any
//~ other typed field cannot be absent, so the deleted property keeps its last
//~ value in the record and is hidden from every view instead.
fn smelt_live_remove(object: &::std::rc::Rc<dyn SmeltLiveObject>, key: impl SmeltJsText) {
    if let Some(source) = object.smelt_live_source() { return smelt_live_remove(&source, key); }
    let key = key.as_js_str();
// @smelt:if viewed_objects
    if object.smelt_accessors().is_some() { object.smelt_field_remove(key); return; }
// @smelt:end
    if smelt_live_get(object, key).is_none() { return; }
    //~ A dictionary loses the key itself; only an open shape (a value of
    //~ another type written through a view) has more to forget.
    let dictionary = object.smelt_dynamic_entries().is_some();
    if dictionary && object.smelt_field_remove(key) && smelt_open_shape_read(object.smelt_live_address(), |_| ()).is_none() { return; }
    //~ The shape keeps the order of the keys left, so the property is the last
    //~ one when typed code writes it again.
    let hidden = !dictionary && !object.smelt_field_remove(key) && object.smelt_field_names().iter().any(|name| key == **name);
    //~ As in `smelt_live_set`, the removed value outlives the table borrow.
    let removed = smelt_open_shape_write(&**object, |shape| {
        let removed = shape.extras.iter().position(|(name, _)| name.as_js_str() == key).map(|position| shape.extras.remove(position));
        shape.order.retain(|name| name.as_js_str() != key);
        if hidden && !shape.deleted.iter().any(|name| name.as_js_str() == key) { shape.deleted.push(key.to_js_string()); }
        removed
    });
    drop(removed);
}

/// Every data property of the record behind a view, in the object's own-key order.
fn smelt_live_entries(object: &::std::rc::Rc<dyn SmeltLiveObject>) -> Vec<(JsString, SmeltUnknown)> {
    if let Some(source) = object.smelt_live_source() { return smelt_live_entries(&source); }
    let fields = smelt_live_present(&**object);
    let Some((order, extras, deleted)) = smelt_open_shape_read(object.smelt_live_address(), |shape| (shape.order.clone(), shape.extras.clone(), shape.deleted.clone())) else { return fields };
    //~ A field shadowed by a value of another type is listed as that value.
    let mut fields = fields.into_iter().filter(|(key, _)| !deleted.contains(key) && !extras.iter().any(|(name, _)| name == key)).map(Some).collect::<Vec<_>>();
    let mut extras = extras.into_iter().map(Some).collect::<Vec<_>>();
    let mut entries = Vec::with_capacity(fields.len() + extras.len());
    for key in &order {
        if let Some(entry) = extras.iter_mut().chain(fields.iter_mut()).find(|slot| slot.as_ref().is_some_and(|(name, _)| name == key)).and_then(Option::take) { entries.push(entry); }
    }
    entries.extend(fields.into_iter().flatten());
    smelt_integer_keys_first(&mut entries);
    entries
}

/// The data keys of the record behind a view, in the object's own-key order.
//~
//~ What `Object.keys`, a `for..in` and a length ask. A record whose
//~ properties are all always present and that has no open shape answers
//~ from its declared names: no field is erased to be dropped again, which is
//~ what a refresh of the whole view (`SmeltStoreCell::sync`) would do. Any
//~ other record answers from its entries, as before.
fn smelt_live_keys(object: &::std::rc::Rc<dyn SmeltLiveObject>) -> Vec<JsString> {
    if let Some(source) = object.smelt_live_source() { return smelt_live_keys(&source); }
// @smelt:if viewed_objects
    if let Some(held) = object.smelt_accessors() { return held.own_keys(); }
// @smelt:end
    if object.smelt_fields_always_present() && smelt_open_shape_read(object.smelt_live_address(), |_| ()).is_none() {
        return object.smelt_field_names().iter().map(|name| smelt_live_field_name(name)).collect();
    }
    smelt_live_entries(object).into_iter().map(|(key, _)| key).collect()
}

/// Give `record` the identity of the erased object `id` it is built from.
fn smelt_live_identify<T: SmeltLiveObject + ?Sized>(record: &T, id: usize) {
    let cell = record.smelt_live_cell();
    SMELT_REFERENCE_OBJECT_IDENTITIES.with(|identities| {
        if identities.borrow().wants_sweep(&cell) { smelt_sweep_address_table(identities); }
        *identities.borrow_mut().slot(&cell, || id) = id;
    });
}

/// Give `record`, just built from the erased object `id` with `entries`, that
/// object's identity, own-key order and undeclared properties.
fn smelt_live_adopt(record: &dyn SmeltLiveObject, id: usize, entries: Vec<(JsString, SmeltUnknown)>) {
    smelt_live_identify(record, id);
    smelt_live_shape(record, entries);
}

/// Give `record`, just built from an erased object with `entries`, that object's
/// own-key order and undeclared properties.
fn smelt_live_shape(record: &dyn SmeltLiveObject, entries: Vec<(JsString, SmeltUnknown)>) {
    let names = record.smelt_field_names();
    let present = record.smelt_field_entries().into_iter().map(|(key, _)| smelt_live_field_name(key)).collect::<Vec<_>>();
    let order = entries.iter().map(|(key, _)| key.clone()).filter(|key| present.contains(key) || !names.iter().any(|name| *key == **name)).collect::<Vec<_>>();
// @smelt:if strays
    //~ What the fields could not hold is kept already (`smelt_stray_keep`): it
    //~ is one of the object's own properties too.
    let kept = smelt_open_shape_read(record.smelt_live_address(), |shape| shape.extras.iter().map(|(key, _)| key.clone()).collect::<Vec<_>>()).unwrap_or_default();
    let order = if kept.is_empty() { order } else { entries.iter().map(|(key, _)| key.clone()).filter(|key| kept.contains(key) || order.contains(key)).collect() };
    let names = names.iter().filter(|name| !kept.iter().any(|key| *key == ***name)).collect::<Vec<_>>();
// @smelt:end
    //~ The open part takes those of its type; the object keeps the others.
    let extras = entries.into_iter().filter(|(key, _)| !names.iter().any(|name| *key == **name)).filter_map(|(key, value)| {
        let taken = { /*@if argument_aliases*/let _smelt_adopts = smelt_adopt_containers("", 0, true); /*@end*/record.smelt_field_set(key.as_js_str(), value) };
        taken.err().map(|value| (key, value))
    }).collect::<Vec<_>>();
    if extras.is_empty() && order == present { return; }
    smelt_open_shape_write(record, |shape| { shape.order = order; shape.extras = extras; });
}

thread_local! {
    //~ The conversions of an erased view: its values ARE the record's vocabulary.
    static SMELT_LIVE_ERASED: (::std::rc::Rc<dyn Fn(SmeltUnknown) -> SmeltUnknown>, ::std::rc::Rc<dyn Fn(&SmeltUnknown) -> SmeltUnknown>) = (::std::rc::Rc::new(|value| value), ::std::rc::Rc::new(SmeltUnknown::clone));
}

impl SmeltLiveLink<JsString, SmeltUnknown> {
    //~ The link of an erased view of `object`.
    fn erased(object: ::std::rc::Rc<dyn SmeltLiveObject>) -> Self {
        let (wrap, unwrap) = SMELT_LIVE_ERASED.with(|(wrap, unwrap)| (::std::rc::Rc::clone(wrap), ::std::rc::Rc::clone(unwrap)));
        Self { object, key: |name| name, wrap, unwrap, same: |left, right| left.js_strict_eq(right), apply: |store, entries, same| store.resync(entries, same), keeps: |value| matches!(value, SmeltUnknown::Array(_) | SmeltUnknown::Object(_) | SmeltUnknown::Function(_))/*@if strays*/, fits: None/*@end*/ }
    }
}

impl SmeltObject {
    //~ A typed dictionary view of the record this erased object is a view of:
    //~ `Record<string, V>` over a record reads and writes the record's own
    //~ properties, converted by `wrap`/`unwrap` at each access. `None` when
    //~ this object is not a view of a typed record (it is then its own store,
    //~ and the caller builds the dictionary from its entries as before).
    #[allow(dead_code)]
    fn smelt_typed_view<V: 'static>(&self, wrap: impl Fn(SmeltUnknown) -> V + 'static, unwrap: impl Fn(&V) -> SmeltUnknown + 'static) -> Option<SmeltRecord<JsString, V>> {
        let object = self.store.live.borrow().as_ref().map(|link| ::std::rc::Rc::clone(&link.object))?;
        //~ A view of a dictionary of this value type narrows back to that
        //~ dictionary itself: the one object, not a second view of it.
        if let Some(dictionary) = object.smelt_live_handle().downcast_ref::<SmeltRecord<JsString, V>>() { return Some(dictionary.clone()); }
// @smelt:if mixed_entries
        let unwrap = ::std::rc::Rc::new(unwrap);
        let erase = ::std::rc::Rc::clone(&unwrap);
        //~ A record says itself which of its values a dictionary of `V`s has (`admits`).
        let checked = object.smelt_field_names().is_empty();
        let wrap = move |value| if checked { smelt_entry_as(&value, &wrap, &*erase) } else { wrap(value) };
        let unwrap = move |value: &V| unwrap(value);
// @smelt:end
        let record = SmeltRecord { id: self.id, store: ::std::rc::Rc::new(SmeltStoreCell::new(SmeltFieldStore::default())) };
        *record.store.live.borrow_mut() = Some(SmeltLiveLink { object, key: |name| name, wrap: ::std::rc::Rc::new(wrap), unwrap: ::std::rc::Rc::new(unwrap), same: |_, _| false, apply: |store, entries, same| store.resync(entries, same), keeps: |_| false/*@if strays*/, fits: None/*@end*/ });
        smelt_object_prototype_adopt(self.id, || record.store.borrow_mut().smelt_liveness());
        Some(record)
    }
}

/// A typed dictionary (`Record<string, V>`) as its views read and write it.
//~
//~ A JavaScript object used as a dictionary is ONE object: a function that
//~ takes it as `any`, `unknown` or `Record<PropertyKey, unknown>` writes the
//~ caller's object, and reads what the caller writes later. The dictionary
//~ keeps its value type and stays the single store; an erased view
//~ (`SmeltRecord::into_live_smelt_unknown_with`) converts at each access:
//~ `erase` turns a stored value into the erased carrier, `SmeltFromUnknown`
//~ the other way. A written value of another kind than the dictionary stores
//~ (a string through an `any` view of a `Record<string, number>`, which
//~ JavaScript does not check) is handed back, and kept on the object beside
//~ the dictionary as a record keeps one (`SmeltOpenShape::extras`).
//~ A symbol key, stored under its `__smelt_symbol` spelling, is the
//~ dictionary's like any other; the runtime's other `__smelt` keys (markers)
//~ stay each view's own (`live_target`).
struct SmeltLiveDict<V> {
    record: SmeltRecord<JsString, V>,
    erase: ::std::rc::Rc<dyn Fn(&V) -> SmeltUnknown>,
}

impl<V> Clone for SmeltLiveDict<V> { fn clone(&self) -> Self { Self { record: self.record.clone(), erase: ::std::rc::Rc::clone(&self.erase) } } }

// @smelt:if record_views
impl<V> SmeltLiveDict<V> {
    //~ The storage's object, once the dictionary is a view of a record of
    //~ another value type (`SmeltRecord::smelt_stored`).
    fn storage(&self) -> Option<::std::rc::Rc<dyn SmeltLiveObject>> { self.record.store.seen.get()?.seen_object()?.store.live.borrow().as_ref().map(|link| ::std::rc::Rc::clone(&link.object)) }
    //~ That object to look at, also when it cannot be written through.
    fn shown(&self) -> Option<SmeltObject> { self.record.store.seen.get()?.seen_shown() }
}
// @smelt:end

// @smelt:if mixed_entries
impl<V: SmeltFromUnknown + Clone + 'static> SmeltLiveDict<V> {
    //~ The untyped object behind the dictionary, once it is a view of one.
    fn untyped(&self) -> Option<::std::rc::Rc<dyn SmeltLiveObject>> { self.smelt_live_source().filter(|source| source.smelt_accessors().is_some()) }
    //~ Make an untyped object with the same entries the store, which can hold a value
    //~ `V` does not have, and the dictionary a view of it.
    fn become_untyped(&self) -> ::std::rc::Rc<dyn SmeltLiveObject> {
        let held = SmeltAccessorObject(SmeltObject::with_id(self.record.id, self.smelt_dynamic_entries().unwrap_or_default()));
        let object = ::std::rc::Rc::new(SmeltAccessorObject(held.0.clone()));
        let erase = ::std::rc::Rc::clone(&self.erase);
        *self.record.store.live.borrow_mut() = Some(held.link(V::smelt_from_unknown, move |value| erase(value)));
        object
    }
}

// @smelt:end
impl<V: SmeltFromUnknown + Clone + 'static> SmeltLiveObject for SmeltLiveDict<V> {
    fn smelt_field_names(&self) -> &'static [&'static str] { &[] }
    fn smelt_field_get(&self, key: JsStr<'_>) -> Option<SmeltUnknown> { /*@if record_views*/if let Some(object) = self.shown() { return object.get(&key.to_js_string()); } /*@end*//*@if mixed_entries*/if let Some(object) = self.untyped() { return object.smelt_field_get(key); } /*@end*/self.record.get(key.units()).map(|value| (self.erase)(&value)) }
    fn smelt_field_set(&self, key: JsStr<'_>, value: SmeltUnknown) -> Result<(), SmeltUnknown> {
// @smelt:if record_views
        if let Some(object) = self.storage() { return object.smelt_field_set(key, value); }
// @smelt:end
        //~ The value fits when the dictionary's own erasure of its
        //~ conversion is of the written value's kind: a number stays a
        //~ number, an absent value stays absent.
// @smelt:if mixed_entries
        if let Some(object) = self.untyped() { return object.smelt_field_set(key, value); }
        let typed = match smelt_converted(|| V::smelt_from_unknown(value.clone())) {
            Ok(typed) if smelt_entry_fits(&value, &(self.erase)(&typed), false) => typed,
            _ if self.smelt_live_source().is_some() => return Err(value),
            _ => return self.become_untyped().smelt_field_set(key, value),
        };
// @smelt:else
//=         let typed = V::smelt_from_unknown(value.clone());
//=         if ::std::mem::discriminant(&(self.erase)(&typed)) != ::std::mem::discriminant(&value) { return Err(value); }
// @smelt:end
        drop(self.record.insert(key.to_js_string(), typed));
        Ok(())
    }
    fn smelt_field_entries(&self) -> Vec<(&'static str, SmeltUnknown)> { Vec::new() }
    fn smelt_dynamic_entries(&self) -> Option<Vec<(JsString, SmeltUnknown)>> { /*@if record_views*/if let Some(object) = self.shown() { return Some(object.iter().filter(|(key, _)| !key.smelt_is_internal_key() || key.eq_str_prefix("__smelt_symbol")).collect()); } /*@end*//*@if mixed_entries*/if let Some(object) = self.untyped() { return object.smelt_dynamic_entries(); } /*@end*/Some(self.record.iter().filter(|(key, _)| !key.smelt_is_internal_key() || key.eq_str_prefix("__smelt_symbol")).map(|(key, value)| { let value = (self.erase)(&value); (key, value) }).collect()) }
    //~ A symbol key is stored under its `__smelt_symbol` spelling
    //~ (`smelt_symbol_property_key`); every other `__smelt` key is a marker.
    fn smelt_owns_internal_key(&self, key: JsStr<'_>) -> bool { key.eq_str_prefix("__smelt_symbol") }
    fn smelt_field_remove(&self, key: JsStr<'_>) -> bool { drop(self.record.remove(key.units())); true }
    fn smelt_live_cell(&self) -> ::std::rc::Rc<dyn ::std::any::Any> { /*@if record_views*/if let Some(object) = self.storage() { return object.smelt_live_cell(); } /*@end*/self.record.store.clone() }
    fn smelt_live_address(&self) -> usize { /*@if record_views*/if let Some(object) = self.storage() { return object.smelt_live_address(); } /*@end*/::std::rc::Rc::as_ptr(&self.record.store).cast::<()>() as usize }
    fn smelt_live_handle(&self) -> &dyn ::std::any::Any { &self.record }
    fn smelt_live_become(&self, record: ::std::rc::Rc<dyn SmeltLiveObject>) -> bool {
        if let Some(source) = self.smelt_live_source() { return source.smelt_live_become(record); }
        if !self.record.store.is_adoptable() { return false; }
        let erase = ::std::rc::Rc::clone(&self.erase);
        *self.record.store.live.borrow_mut() = Some(SmeltLiveLink { object: record, key: |name| name, wrap: ::std::rc::Rc::new(V::smelt_from_unknown), unwrap: ::std::rc::Rc::new(move |value| erase(value)), same: |_, _| false, apply: |store, entries, same| store.resync(entries, same), keeps: |_| false/*@if strays*/, fits: None/*@end*/ });
        true
    }
    fn smelt_live_source(&self) -> Option<::std::rc::Rc<dyn SmeltLiveObject>> { self.record.store.live.borrow().as_ref().map(|link| ::std::rc::Rc::clone(&link.object)) }
}

impl<V: SmeltFromUnknown + Clone + 'static> SmeltRecord<JsString, V> {
    //~ This dictionary as an erased object that IS it (see `SmeltLiveDict`),
    //~ with its identity. A dictionary that is itself a view of a typed
    //~ record erases to a view of that record.
    #[allow(dead_code)]
    fn smelt_live_object(self, erase: impl Fn(&V) -> SmeltUnknown + 'static) -> SmeltObject {
        let id = self.id;
// @smelt:if record_views
        if let Some(object) = self.store.seen.get().and_then(|seen| seen.seen_object()) { return object; }
// @smelt:end
// @smelt:if viewed_objects
        if let Some(object) = self.store.live.borrow().as_ref().and_then(|link| link.object.smelt_accessors().map(|held| held.0.clone())) { return object; }
// @smelt:end
        if let Some(object) = self.store.live.borrow().as_ref().map(|link| ::std::rc::Rc::clone(&link.object)) { return SmeltObject::smelt_live_view_of(id, object); }
        SmeltObject::smelt_live_view_of(id, ::std::rc::Rc::new(SmeltLiveDict { record: self, erase: ::std::rc::Rc::new(erase) }))
    }
    //~ The erased value of this dictionary: a live view, not a copy.
    #[allow(dead_code)]
    fn into_live_smelt_unknown_with(self, erase: impl Fn(&V) -> SmeltUnknown + 'static) -> SmeltUnknown { SmeltUnknown::Object(self.smelt_live_object(erase)) }
    //~ This dictionary at an `unknown`-valued dictionary slot
    //~ (`Record<PropertyKey, unknown>`): the store of its live erased view,
    //~ so the two dictionaries are one object.
    #[allow(dead_code)]
    fn smelt_live_unknown_record(self, erase: impl Fn(&V) -> SmeltUnknown + 'static) -> SmeltRecord<JsString, SmeltUnknown> { self.smelt_live_object(erase).smelt_shared_record() }
}

// @smelt:item-end

// @smelt:item SmeltAccessorObject when viewed_objects & live_views & unknown
//~ A `Record<string, number>` whose literal has a getter
//~ (`{ get x() { return ++n; } }`) holds a function where its type says a
//~ number, and JavaScript runs it on each read. The object therefore stays the
//~ erased one that stores the accessor, and the typed dictionary is a live view
//~ of it (`live_view.rs`): a read of a key runs its getter and converts the
//~ answer, a write runs the setter, an enumeration of the keys runs nothing,
//~ and one of the values runs each getter once.
//~ A `Proxy` seen as a typed dictionary is the same case: its traps answer. So is
//~ an object with a value the dictionary's type does not have.
/// An erased object that no typed dictionary can stand for (it has accessors, is a
/// proxy, or holds a value of another type), as the object behind its typed views.
pub struct SmeltAccessorObject(SmeltObject);

impl SmeltLiveObject for SmeltAccessorObject {
    fn smelt_field_names(&self) -> &'static [&'static str] { &[] }
    fn smelt_field_get(&self, key: JsStr<'_>) -> Option<SmeltUnknown> { self.read(key).filter(|value| !matches!(value, SmeltUnknown::Undefined) || self.owns(key)) }
    fn smelt_field_set(&self, key: JsStr<'_>, value: SmeltUnknown) -> Result<(), SmeltUnknown> { /*@if construct*/if smelt_proxy_set(&SmeltUnknown::Object(self.0.clone()), &key.to_js_string().to_string_lossy(), &value) { return Ok(()); } /*@end*/smelt_object_put(&self.0, key.to_js_string(), value); Ok(()) }
    fn smelt_field_entries(&self) -> Vec<(&'static str, SmeltUnknown)> { Vec::new() }
    fn smelt_dynamic_entries(&self) -> Option<Vec<(JsString, SmeltUnknown)>> { Some(self.own_keys().into_iter().filter_map(|key| self.read(key.as_js_str()).map(|value| (key, value))).collect()) }
    fn smelt_accessors(&self) -> Option<&SmeltAccessorObject> { Some(self) }
    fn smelt_owns_internal_key(&self, key: JsStr<'_>) -> bool { key.eq_str_prefix("__smelt_symbol") }
    fn smelt_field_remove(&self, key: JsStr<'_>) -> bool { /*@if construct*/if smelt_proxy_delete(&SmeltUnknown::Object(self.0.clone()), &key.to_js_string()).is_some() { return true; } /*@end*/drop(self.0.remove(&key)); true }
    fn smelt_live_cell(&self) -> ::std::rc::Rc<dyn ::std::any::Any> { self.0.store.clone() }
    fn smelt_live_address(&self) -> usize { ::std::rc::Rc::as_ptr(&self.0.store).cast::<()>() as usize }
    fn smelt_live_handle(&self) -> &dyn ::std::any::Any { self }
    //~ One that no read of runs code is an object like any other.
    fn smelt_live_become(&self, record: ::std::rc::Rc<dyn SmeltLiveObject>) -> bool {
        if !self.0.store.is_adoptable() || self.0.runs_code() { return false; }
        *self.0.store.live.borrow_mut() = Some(SmeltLiveLink::erased(record));
        true
    }
    fn smelt_live_source(&self) -> Option<::std::rc::Rc<dyn SmeltLiveObject>> { self.0.store.live.borrow().as_ref().map(|link| ::std::rc::Rc::clone(&link.object)) }
}

impl<K, V> SmeltRecord<K, V> {
    //~ The object this dictionary is a view of, without the dictionary's type, for what
    //~ prints, serializes or erases it: another value's type is no matter there.
    fn smelt_viewed(&self) -> Option<SmeltUnknown> {
        let object = self.store.live.borrow().as_ref().map(|link| ::std::rc::Rc::clone(&link.object))?;
        if let Some(held) = object.smelt_accessors() { return Some(SmeltUnknown::Object(held.0.clone())); }
        object.smelt_field_names().is_empty().then(|| SmeltUnknown::Object(SmeltObject::smelt_live_view_of(self.id, object)))
    }
}

// @smelt:if mixed_entries & structured_clone_typed
impl<K: 'static, V: 'static> SmeltRecord<K, V> {
    //~ The copy `structuredClone` makes of a dictionary that is a view of another object:
    //~ a view of a copy of that object. `None` for any other.
    fn smelt_clone_viewed(&self, memo: &mut SmeltCloneMemo) -> Result<Option<Self>, SmeltDataCloneError> {
        let Some(viewed) = self.smelt_viewed() else { return Ok(None) };
        let SmeltUnknown::Object(object) = viewed.smelt_clone_in(memo)? else { return Ok(None) };
        let live = self.store.live.borrow();
        let Some(link) = live.as_ref() else { return Ok(None) };
        let copy = Self { id: object.id, store: ::std::rc::Rc::new(SmeltStoreCell::new(SmeltFieldStore::default())) };
        *copy.store.live.borrow_mut() = Some(SmeltLiveLink { object: ::std::rc::Rc::new(SmeltAccessorObject(object)), key: link.key, wrap: ::std::rc::Rc::clone(&link.wrap), unwrap: ::std::rc::Rc::clone(&link.unwrap), same: link.same, apply: link.apply, keeps: link.keeps/*@if strays*/, fits: link.fits.clone()/*@end*/ });
        Ok(Some(copy))
    }
}

// @smelt:end
impl SmeltAccessorObject {
    //~ What makes a typed dictionary a view of this object.
    fn link<V: 'static>(self, wrap: impl Fn(SmeltUnknown) -> V + 'static, unwrap: impl Fn(&V) -> SmeltUnknown + 'static) -> SmeltLiveLink<JsString, V> {
// @smelt:if mixed_entries
        let unwrap = ::std::rc::Rc::new(unwrap);
        let erase = ::std::rc::Rc::clone(&unwrap);
        let wrap = move |value| smelt_entry_as(&value, &wrap, &*erase);
        let unwrap = move |value: &V| unwrap(value);
// @smelt:end
        SmeltLiveLink { object: ::std::rc::Rc::new(self), key: |name| name, wrap: ::std::rc::Rc::new(wrap), unwrap: ::std::rc::Rc::new(unwrap), same: |_, _| false, apply: |store, entries, same| store.resync(entries, same), keeps: |_| false/*@if strays*/, fits: None/*@end*/ }
    }
    //~ What a read of `key` answers: a proxy runs its `get` trap, another object
    //~ the getter it stores there.
    fn read(&self, key: JsStr<'_>) -> Option<SmeltUnknown> {
        /*@if construct*/if let Some(answer) = smelt_proxy_get(&SmeltUnknown::Object(self.0.clone()), &key.to_js_string().to_string_lossy()) { return Some(answer); }/*@end*/
        self.0.get(&key).map(|value| smelt_resolve_accessor(value, || SmeltUnknown::Object(self.0.clone())))
    }
    //~ Whether `key in object` holds, for a proxy as its `has` trap answers.
    fn owns(&self, key: JsStr<'_>) -> bool {
        /*@if construct*/if let Some(answer) = smelt_proxy_has(&SmeltUnknown::Object(self.0.clone()), &key.to_js_string().to_string_lossy()) { return answer; }/*@end*/
        self.0.contains_key(&key)
    }
    //~ Its own property keys, in own-key order.
    fn own_keys(&self) -> Vec<JsString> { /*@if construct*/if let Some(keys) = smelt_proxy_own_keys(&self.0) { return keys.into_iter().map(|key| JsString::from(smelt_property_key(&key))).collect(); } /*@end*/self.0.keys().into_iter().filter(|key| !key.smelt_is_internal_key() || key.eq_str_prefix("__smelt_symbol")).collect() }
}

impl SmeltObject {
    //~ A typed dictionary view of this object when it stores an accessor or is a
    //~ proxy (see `SmeltAccessorObject`), converting by `wrap`/`unwrap` at each access;
    //~ `None` for any other object.
    fn smelt_accessor_view<V: 'static>(&self, wrap: impl Fn(SmeltUnknown) -> V + 'static, unwrap: impl Fn(&V) -> SmeltUnknown + 'static) -> Option<SmeltRecord<JsString, V>> {
        if self.store.is_live() || !self.runs_code() { return None; }
        Some(self.smelt_dictionary_view(wrap, unwrap))
    }
    //~ Whether a read of a property can run code: it stores an accessor, or is a proxy.
    fn runs_code(&self) -> bool {
        let runs_code = |entry: &SmeltFieldEntry<JsString, SmeltUnknown>| matches!(&entry.value, SmeltUnknown::Object(value) if smelt_is_accessor(value))/*@if construct*/ || entry.key.eq_str_prefix("__smelt_method:__smelt_proxy_target")/*@end*/;
        self.store.borrow().entries().any(runs_code)
    }
    //~ A typed dictionary that reads and writes this object, which stays the store.
    fn smelt_dictionary_view<V: 'static>(&self, wrap: impl Fn(SmeltUnknown) -> V + 'static, unwrap: impl Fn(&V) -> SmeltUnknown + 'static) -> SmeltRecord<JsString, V> {
        let record = SmeltRecord { id: self.id, store: ::std::rc::Rc::new(SmeltStoreCell::new(SmeltFieldStore::default())) };
        *record.store.live.borrow_mut() = Some(SmeltAccessorObject(self.clone()).link(wrap, unwrap));
        record
    }
}
// @smelt:item-end
