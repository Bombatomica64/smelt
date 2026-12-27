// Object integrity levels: `Object.preventExtensions`, `Object.seal`,
// `Object.freeze`, and the `isExtensible`/`isSealed`/`isFrozen` queries.
//
// An object's integrity level is a property of the object, not of a
// binding: every alias of a frozen object is frozen. Smelt's objects already
// carry a reference identity shared by every handle and by every erased view
// (a list's `id`, a reference record's `smelt_reference_object_identity`, an
// erased object's `id`), so the level lives in one table keyed by that
// identity. Ids are never reused (`smelt_next_object_id`), so an entry can
// never describe a later object.
//
// The table only exists in a crate that calls one of the three operations,
// and the emitter only guards writes in such a crate (`object_integrity`):
// a program that never freezes pays nothing.
//
// Levels, each including the ones before it (ECMA-262 `SetIntegrityLevel`):
//   1 non-extensible: no property can be added;
//   2 sealed: nor deleted;
//   3 frozen: nor written.
// A failed change throws a `TypeError`, as every ES module (strict code) does.

// @smelt:item SMELT_INTEGRITY when object_integrity
thread_local! {
    /// The integrity level of each object that has one, by object identity.
    static SMELT_INTEGRITY: ::std::cell::RefCell<::std::collections::HashMap<usize, u8>> = ::std::cell::RefCell::new(::std::collections::HashMap::new());
}

/// Raise the integrity level of the object `id` to at least `level`
/// (1 non-extensible, 2 sealed, 3 frozen); a level never falls.
#[allow(dead_code)]
fn smelt_integrity_raise(id: Option<usize>, level: u8) {
    let Some(id) = id else { return };
    SMELT_INTEGRITY.with(|table| {
        let mut table = table.borrow_mut();
        let current = table.entry(id).or_insert(0);
        *current = (*current).max(level);
    });
}

/// The integrity level of the object `id` (0 when it has none; a primitive,
/// `None`, has no properties to change and counts as frozen).
#[allow(dead_code)]
fn smelt_integrity_level(id: Option<usize>) -> u8 {
    id.map_or(3, |id| SMELT_INTEGRITY.with(|table| table.borrow().get(&id).copied().unwrap_or(0)))
}

/// `Object.isExtensible` (`test` 0), `Object.isSealed` (1) or
/// `Object.isFrozen` (2) of the object `id`.
///
/// `has_properties` says whether the object has an own property, and
/// `has_writable` whether one of them is a writable data property that
/// freezing would make read-only (an array's `length` always is). A
/// non-extensible object with no property is also sealed, and frozen too
/// unless it keeps a writable property (`TestIntegrityLevel`).
#[allow(dead_code)]
fn smelt_integrity_test(id: Option<usize>, test: u8, has_properties: bool, has_writable: bool) -> bool {
    let level = smelt_integrity_level(id);
    match test {
        0 => id.is_some() && level == 0,
        1 => level >= 2 || (level >= 1 && !has_properties),
        _ => level >= 3 || (level >= 1 && !has_properties && !has_writable),
    }
}

/// Check that the object `id` admits a change of its property `key`:
/// `change` 0 writes an existing property, 1 adds one, 2 deletes one.
/// A frozen object refuses every change, a sealed one adding and deleting,
/// a non-extensible one adding; the refusal is the `TypeError` strict code
/// throws, with Node's message, which calls the object `holder` (`#<Cat>`,
/// `[object Array]`). Any other `change` changes no property of the object.
#[allow(dead_code)]
fn smelt_integrity_guard(id: Option<usize>, change: u8, key: &str, holder: &str) -> Result<(), Box<dyn ::std::error::Error>> {
    let Some(id) = id else { return Ok(()) };
    let level = smelt_integrity_level(Some(id));
    let message = match change {
        0 if level >= 3 => format!("Cannot assign to read only property '{key}' of object '{holder}'"),
        1 if level >= 1 => format!("Cannot add property {key}, object is not extensible"),
        2 if level >= 2 => format!("Cannot delete property '{key}' of {holder}"),
        _ => return Ok(()),
    };
    Err(smelt_throw(SmeltUnknown::Object(SmeltObject::new(Vec::from([("__smelt_error".to_owned(), SmeltUnknown::String("TypeError".into())), ("message".to_owned(), SmeltUnknown::String(message.into())), ("stack".to_owned(), SmeltUnknown::Undefined), ("cause".to_owned(), SmeltUnknown::Undefined)])))))
}

/// [`smelt_integrity_guard`] for an erased value, which says itself whether it has
/// the property: a write of one it lacks adds it, and deleting one it lacks changes
/// nothing. An accessor's write stores nothing in the object.
#[allow(dead_code)]
fn smelt_unknown_integrity_guard(target: &SmeltUnknown, change: u8, key: &str) -> Result<(), Box<dyn ::std::error::Error>> {
    let id = smelt_unknown_integrity_id(target);
    if smelt_integrity_level(id) == 0 { return Ok(()); }
    let (change, holder) = match target {
        SmeltUnknown::Object(object) => {
            if change == 0 && smelt_written_accessor(object, &key.into()).is_some() { return Ok(()); }
            let class = match object.get("__smelt_class") { Some(SmeltUnknown::String(name)) => name.to_string_lossy(), _ => "Object".to_owned() };
            (match change { 0 if !object.contains_key(key) => 1, 2 if !object.contains_key(key) => 3, change => change }, format!("#<{class}>"))
        }
        // A method that rewrites an array names its first element, which an empty one lacks.
        SmeltUnknown::Array(array) => {
            let adds = change == 0 && key != "length" && !array.is_empty() && !key.parse::<usize>().is_ok_and(|index| index < array.len());
            (if adds { 1 } else { change }, "[object Array]".to_owned())
        }
        _ => return Ok(()),
    };
    smelt_integrity_guard(id, change, key, &holder)
}

/// The identity of an erased value, for the integrity table: an object's or
/// an array's `id`; a primitive has none.
#[allow(dead_code)]
const fn smelt_unknown_integrity_id(value: &SmeltUnknown) -> Option<usize> {
    match value { SmeltUnknown::Object(object) => Some(object.id), SmeltUnknown::Array(array) => Some(array.id()), _ => None }
}

/// Whether an erased value has an own property, for the integrity tests.
#[allow(dead_code)]
fn smelt_unknown_has_own_property(value: &SmeltUnknown) -> bool {
    match value { SmeltUnknown::Object(object) => object.iter().any(|(key, _)| !key.starts_with("__smelt")), SmeltUnknown::Array(_) => true, _ => false }
}
// @smelt:item-end
