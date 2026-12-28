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
    static SMELT_INTEGRITY: ::std::cell::RefCell<SmeltAddressMap<u8>> = ::std::cell::RefCell::default();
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

/// Check that the object `id` admits a change of its properties. `refusal` answers, for
/// the object's level, the message of the `TypeError` strict code throws; it runs only
/// for an object that has a level.
#[allow(dead_code)]
// @smelt:if define_properties
fn smelt_integrity_guard(id: Option<usize>, refusal: impl FnOnce(SmeltLevel) -> Option<String>) -> Result<(), Box<dyn ::std::error::Error>> {
    let Some(object) = id else { return Ok(()) };
    let level = SmeltLevel { object, level: smelt_integrity_level(id) };
    if level.level == 0 && !smelt_has_attributes(object) { return Ok(()); }
// @smelt:else
//= fn smelt_integrity_guard(id: Option<usize>, refusal: impl FnOnce(u8) -> Option<String>) -> Result<(), Box<dyn ::std::error::Error>> {
//=     let level = id.map_or(0, |id| smelt_integrity_level(Some(id)));
//=     if level == 0 { return Ok(()); }
// @smelt:end
    let Some(message) = refusal(level) else { return Ok(()) };
    Err(smelt_throw(SmeltUnknown::Object(SmeltObject::new(Vec::from([("__smelt_error".to_owned(), SmeltUnknown::String("TypeError".into())), ("message".to_owned(), SmeltUnknown::String(message.into())), ("stack".to_owned(), SmeltUnknown::Undefined), ("cause".to_owned(), SmeltUnknown::Undefined)])))))
}

/// Node's message when an object of `level` refuses a change of its property `key`:
/// `change` 0 writes an existing property, 1 adds one, 2 deletes one. A frozen object
/// refuses every change, a sealed one adding and deleting, a non-extensible one adding.
/// 4 is a field its class declares, and 5 one that a class it extends declares too.
/// `holder` is what the message calls the object (`#<Cat>`, `[object Array]`). Any other
/// `change` changes no property of the object.
#[allow(dead_code)]
// @smelt:if define_properties
fn smelt_refused_change(level: impl Into<SmeltLevel>, change: u8, key: &str, holder: &str) -> Option<String> {
    let level = level.into().of(change, key);
// @smelt:else
//= fn smelt_refused_change(level: u8, change: u8, key: &str, holder: &str) -> Option<String> {
// @smelt:end
    match change {
        0 if level >= 3 => Some(format!("Cannot assign to read only property '{key}' of object '{holder}'")),
        1 if level >= 1 => Some(format!("Cannot add property {key}, object is not extensible")),
        2 if level >= 2 => Some(format!("Cannot delete property '{key}' of {holder}")),
        4 if level >= 1 => Some(format!("Cannot define property {key}, object is not extensible")),
        5 if level >= 2 => Some(format!("Cannot redefine property: {key}")),
        _ => None,
    }
}

/// [`smelt_refused_change`] of an erased value, which says itself whether it has the
/// property: a write of one it lacks adds it, and deleting one it lacks changes
/// nothing. An accessor's write stores nothing in the object.
#[allow(dead_code)]
// @smelt:if define_properties
fn smelt_unknown_refused_change(level: SmeltLevel, target: &SmeltUnknown, change: u8, key: &str) -> Option<String> {
// @smelt:else
//= fn smelt_unknown_refused_change(level: u8, target: &SmeltUnknown, change: u8, key: &str) -> Option<String> {
// @smelt:end
    let lacking = if change == 0 { 1 } else { 3 };
    let change = if smelt_has_own_property(target, key) { change } else { lacking };
// @smelt:if define_properties
    //~ An object that inherits a read-only property cannot get one of its own by a write.
    let inherits_read_only = change == 1 && smelt_defined_lack(level.object, &*format!("__smelt_proto:{key}")).is_some_and(|lacks| lacks & SMELT_READ_ONLY != 0);
    let (level, change) = if inherits_read_only { (3, 0) } else { (level.of(change, key), change) };
// @smelt:end
    // `__proto__` is no property of the object: a write of it asks for another prototype.
    if key == "__proto__" && change == 1 && level >= 1 {
        let holder = if let SmeltUnknown::Object(object) = target { smelt_object_holder(object) } else { "[object Array]".to_owned() };
        return Some(format!("{holder} is not extensible"));
    }
    // Node quotes the source of a function or a class, which a compiled one has not.
    let text = "function () { [native code] }";
    let refused_function = || if change == 0 && level >= 3 { Some(format!("Cannot assign to read only property '{key}' of function '{text}'")) } else { smelt_refused_change(level, change, key, text) };
    match target {
        //~ A typed array ignores a write past its end, and its elements stay writable.
        SmeltUnknown::Object(object) if smelt_canonical_array_index(key).is_some() && smelt_host_buffer_is_view(target) && !object.contains_key("__smelt_dataview") => None,
        SmeltUnknown::Object(object) => {
            if change <= 1 && smelt_written_accessor(object, &key.into()).is_some() { return None; }
            if object.contains_key("__smelt_class_value") { return refused_function(); }
            smelt_refused_change(level, change, key, &smelt_object_holder(object))
        }
        SmeltUnknown::Array(_) => smelt_refused_change(level, change, key, "[object Array]"),
        SmeltUnknown::Function(_) => refused_function(),
        _ => None,
    }
}

/// What Node's messages call an object: `#<Cat>`, `#<Object>`.
#[allow(dead_code)]
fn smelt_object_holder(object: &SmeltObject) -> String {
    match object.get("__smelt_class") { Some(SmeltUnknown::String(name)) => format!("#<{}>", name.to_string_lossy()), _ => "#<Object>".to_owned() }
}

/// What an operation changes of an array.
#[allow(dead_code)]
#[derive(Clone, Copy)]
enum SmeltListChange {
    /// `xs[at] = v`.
    Write(f64),
    /// `delete xs[at]`.
    Delete(f64),
    /// `push` of this many items.
    Push(usize),
    /// `unshift` of this many items.
    Unshift(usize),
    Pop,
    Shift,
    /// `splice(start, count, ..)` with this many items.
    Splice(f64, f64, usize),
    /// `sort` and `reverse`.
    Reorder,
    /// `fill(v, start, end)`.
    Fill(f64, f64),
    /// `copyWithin(target, start, end)`.
    CopyWithin(f64, f64, f64),
    /// `xs.length = n`.
    Resize(f64),
}

/// Node's message when an array of `level` and `len` elements refuses `change`: it names
/// the element at which JavaScript's algorithm for the method first fails.
//~
//~ Each algorithm is a sequence of element writes, additions and deletions, and ends by
//~ writing `length`. No change both adds and deletes, so its first write and its first
//~ addition or deletion say where any level stops it; a frozen array stops at whichever
//~ comes first, `length` last.
#[allow(dead_code)]
// @smelt:if define_properties
fn smelt_refused_list_change(level: SmeltLevel, len: usize, change: SmeltListChange) -> Option<String> {
// @smelt:else
//= fn smelt_refused_list_change(level: u8, len: usize, change: SmeltListChange) -> Option<String> {
// @smelt:end
    let within = |at: f64, len: usize| smelt_erased_relative_position(Some(&SmeltUnknown::Number(at)), len, len);
    let position = |at: f64| within(at, len);
    // Adding zero makes `-0` the element `0`.
    let element = |at: f64| (at + 0.0).to_string();
    let exists = |key: &str| smelt_canonical_array_index(key).is_some_and(|index| (index as usize) < len);
    let last = len.saturating_sub(1);
    // (change, element) in the order they are made, and whether `length` is written.
    let (steps, resizes): (Vec<(u8, String)>, bool) = match change {
        SmeltListChange::Write(at) => { let key = element(at); (vec![(u8::from(!exists(&key)), key)], false) },
        SmeltListChange::Delete(at) => { let key = element(at); (if exists(&key) { vec![(2, key)] } else { Vec::new() }, false) },
        SmeltListChange::Push(0) | SmeltListChange::Unshift(0) => (Vec::new(), true),
        SmeltListChange::Push(_) => (vec![(1, len.to_string())], true),
        SmeltListChange::Unshift(count) => (vec![(1, if len == 0 { 0 } else { last + count }.to_string())], true),
        SmeltListChange::Pop => (if len == 0 { Vec::new() } else { vec![(2, last.to_string())] }, true),
        SmeltListChange::Shift => (match len { 0 => Vec::new(), 1 => vec![(2, "0".to_owned())], _ => vec![(0, "0".to_owned()), (2, last.to_string())] }, true),
        SmeltListChange::Splice(start, count, added) => {
            let start = position(start);
            let removed = within(count.max(0.0), len - start);
            let tail = len - start - removed;
            let mut steps = Vec::new();
            if added < removed {
                if tail > 0 { steps.push((0, (start + added).to_string())); }
                steps.push((2, last.to_string()));
            } else if added > removed && tail > 0 {
                steps.push((1, (last + added - removed).to_string()));
            } else if added > 0 {
                if removed > 0 { steps.push((0, start.to_string())); }
                if added > removed { steps.push((1, len.to_string())); }
            }
            (steps, true)
        }
        SmeltListChange::Reorder => (if len < 2 { Vec::new() } else { vec![(0, "0".to_owned())] }, false),
        SmeltListChange::Fill(start, end) => { let start = position(start); (if start < position(end) { vec![(0, start.to_string())] } else { Vec::new() }, false) }
        SmeltListChange::CopyWithin(target, start, end) => {
            let (to, from) = (position(target), position(start));
            let count = position(end).saturating_sub(from).min(len - to);
            // An overlap is copied from its end.
            let first = if from < to && to < from + count { to + count.saturating_sub(1) } else { to };
            (if count == 0 { Vec::new() } else { vec![(0, first.to_string())] }, false)
        }
        SmeltListChange::Resize(_) if level/*@if define_properties*/.of(0, "length")/*@end*/ >= 3 => (Vec::new(), true),
        SmeltListChange::Resize(length) => (if position(length) < len { vec![(2, last.to_string())] } else { Vec::new() }, true),
    };
    let resize = resizes.then(|| (0, "length".to_owned()));
    steps.into_iter().chain(resize).find_map(|(change, key)| smelt_refused_change(level, change, &key, "[object Array]"))
}

/// Refuse the call of the array method `name` that a frozen, sealed or non-extensible
/// erased array does not admit.
#[allow(dead_code)]
fn smelt_guard_array_method(array: &SmeltArray, name: &str, args: &[SmeltUnknown]) {
    let number = |at: usize, missing: f64| match args.get(at) { None | Some(SmeltUnknown::Undefined) => missing, Some(value) => smelt_erased_integer(value) };
    let change = match name {
        "push" => SmeltListChange::Push(args.len()),
        "unshift" => SmeltListChange::Unshift(args.len()),
        "pop" => SmeltListChange::Pop,
        "shift" => SmeltListChange::Shift,
        "splice" => SmeltListChange::Splice(number(0, 0.0), match args.len() { 0 => 0.0, 1 => f64::INFINITY, _ => number(1, 0.0) }, args.len().saturating_sub(2)),
        "sort" | "reverse" => SmeltListChange::Reorder,
        "fill" => SmeltListChange::Fill(number(1, 0.0), number(2, f64::INFINITY)),
        "copyWithin" => SmeltListChange::CopyWithin(number(0, 0.0), number(1, 0.0), number(2, f64::INFINITY)),
        _ => return,
    };
    if let Err(refused) = smelt_integrity_guard(Some(array.id()), |level| smelt_refused_list_change(level, array.len(), change)) { smelt_panic_throw(refused); }
}

/// The identity of an erased value, for the integrity table: the id of its object; a
/// primitive has none.
#[allow(dead_code)]
fn smelt_unknown_integrity_id(value: &SmeltUnknown) -> Option<usize> {
    match value { SmeltUnknown::Object(object) => Some(object.id), SmeltUnknown::Array(array) => Some(array.id()), SmeltUnknown::Function(function) => Some(smelt_canonical_function_identity(function).object_id()), _ => None }
}

/// [`smelt_integrity_raise`] of an erased value. The elements of a typed array cannot be
/// made read-only.
#[allow(dead_code)]
fn smelt_unknown_integrity_raise(value: &SmeltUnknown, level: u8) {
    let has_elements = smelt_host_buffer_own_elements(value).is_some_and(|elements| !elements.is_empty());
    smelt_integrity_raise(smelt_unknown_integrity_id(value), if has_elements { 1 } else { level });
    if has_elements && level > 1 { smelt_throw_builtin_error("TypeError", format!("Cannot {} array buffer views with elements", if level == 2 { "seal" } else { "freeze" })); }
}

/// [`smelt_integrity_test`] of an erased value.
#[allow(dead_code)]
fn smelt_unknown_integrity_test(value: &SmeltUnknown, test: u8) -> bool {
    let elements = smelt_host_buffer_own_elements(value);
    let (has_properties, has_writable) = match (value, &elements) {
        (_, Some(elements)) => (false, !elements.is_empty()),
        (SmeltUnknown::Object(object), None) => { let has = object.iter().any(|(key, _)| !key.starts_with("__smelt")); (has, has) }
        (SmeltUnknown::Array(array), None) => (!array.is_empty(), !array.is_empty()),
        (SmeltUnknown::Function(_), None) => (true, true),
        _ => (false, false),
    };
// @smelt:if define_properties
    //~ A property that is not configurable is sealed by itself, and frozen where it is
    //~ read-only too.
    let (has_properties, has_writable) = if elements.is_none() && smelt_unknown_integrity_id(value).is_some_and(|id| smelt_integrity_level(Some(id)) > 0) {
        let lacks: Vec<u8> = smelt_own_property_keys(value).into_iter().map(|key| smelt_lacked_attributes(value, &smelt_property_key(key).into())).collect();
        //~ The `length` of an array counts for none: Node answers so too.
        let is_read_only = |lacks: &u8| lacks & SMELT_READ_ONLY != 0 || (matches!(value, SmeltUnknown::Array(_)) && *lacks == SMELT_HIDDEN | SMELT_LOCKED);
        (lacks.iter().any(|lacks| lacks & SMELT_LOCKED == 0), !lacks.iter().all(is_read_only))
    } else { (has_properties, has_writable) };
// @smelt:end
    smelt_integrity_test(smelt_unknown_integrity_id(value), test, has_properties, has_writable)
}
// @smelt:item-end
