// Property attributes: what `Object.defineProperty` says about a property besides its
// value, and `Object.getOwnPropertyDescriptor`, which reads it back.
//
// A property written the ordinary way is writable, enumerable and configurable, and
// almost every property is. So an object stores none of the three: the properties that
// lack one are in a table keyed by the object's identity, which every view of the
// object shares. Only a crate that defines properties has the table.
//
// `Object.seal` and `Object.freeze` say the same of every property of an object at
// once; that level is in `SMELT_INTEGRITY`, and the attributes of a property are both.

// @smelt:item SMELT_PROPERTY_ATTRIBUTES when define_properties
/// The attributes of the properties of one object that lack one.
struct SmeltObjectAttributes {
    /// Each such property, and which attributes it lacks (`SMELT_HIDDEN`, ...).
    lacking: Vec<(JsString, u8)>,
    /// What the object lives in: the entry goes when all of it is gone.
    owners: Vec<::std::rc::Weak<dyn ::std::any::Any>>,
    /// It was said through a copy of a typed list, which the list outlives unseen.
    is_pinned: bool,
}

/// The attributes of every object that has such a property.
#[derive(Default)]
struct SmeltAttributeTable {
    entries: SmeltAddressMap<SmeltObjectAttributes>,
    /// The size at which the next new entry first drops those of dead objects.
    sweep_at: usize,
}

impl SmeltAttributeTable {
    /// The entry of the object `id`, made if it has none.
    fn entry(&mut self, id: usize) -> &mut SmeltObjectAttributes {
        if self.entries.len() >= self.sweep_at.max(SMELT_ADDRESS_TABLE_MIN_SWEEP) && !self.entries.contains_key(&id) {
            self.entries.retain(|_, entry| entry.is_pinned || entry.owners.iter().any(|owner| owner.strong_count() > 0));
            self.sweep_at = SMELT_ADDRESS_TABLE_GROWTH * self.entries.len();
        }
        self.entries.entry(id).or_insert_with(|| SmeltObjectAttributes { lacking: Vec::new(), owners: Vec::new(), is_pinned: false })
    }
}

thread_local! {
    static SMELT_PROPERTY_ATTRIBUTES: ::std::cell::RefCell<SmeltAttributeTable> = ::std::cell::RefCell::default();
}

/// Whether the object `id` has a property that lacks an attribute.
fn smelt_has_attributes(id: usize) -> bool { SMELT_PROPERTY_ATTRIBUTES.with(|table| table.borrow().entries.contains_key(&id)) }

/// [`smelt_has_attributes`] of the record whose fields `cell` holds.
#[allow(dead_code)]
fn smelt_cell_has_attributes<T: ?Sized>(cell: &::std::rc::Rc<T>) -> bool {
    let address = ::std::rc::Rc::as_ptr(cell).cast::<()>() as usize;
    SMELT_REFERENCE_OBJECT_IDENTITIES.with(|identities| identities.borrow().get(address).is_some_and(|id| smelt_has_attributes(*id)))
}

/// Which attributes the property `key` of the object `id` was defined to lack; `None`
/// where nothing was said of it.
fn smelt_defined_lack(id: usize, key: &(impl SmeltObjectKey + ?Sized)) -> Option<u8> {
    SMELT_PROPERTY_ATTRIBUTES.with(|table| {
        let table = table.borrow();
        let entry = table.entries.get(&id)?;
        key.with_js_key(|key| entry.lacking.iter().find(|(name, _)| name.as_js_str() == key).map(|(_, lacks)| *lacks))
    })
}

/// Whether the object `id` has a property that no enumeration lists.
fn smelt_hides(id: usize) -> bool { SMELT_PROPERTY_ATTRIBUTES.with(|table| table.borrow().entries.get(&id).is_some_and(|entry| entry.lacking.iter().any(|(_, lacks)| lacks & SMELT_HIDDEN != 0))) }

/// The properties of `object` that no enumeration lists.
fn smelt_hidden_entries(object: &SmeltObject) -> Vec<(JsString, SmeltUnknown)> {
    if !smelt_hides(object.id) { return Vec::new(); }
    object.all_entries().into_iter().filter(|(key, _)| !smelt_lists(object.id, key)).collect()
}

/// Whether an enumeration of the object `id` lists its property `key`.
fn smelt_lists<K: SmeltPropertyKey>(id: usize, key: &K) -> bool { key.smelt_live_key().is_none_or(|key| smelt_defined_lack(id, &key).is_none_or(|lacks| lacks & SMELT_HIDDEN == 0)) }

/// Record that the property `key` of `target` lacks the attributes `lacks`.
fn smelt_set_lack(target: &SmeltUnknown, key: &JsString, lacks: u8) {
    let Some(id) = smelt_unknown_integrity_id(target) else { return };
    if lacks == 0 && !smelt_has_attributes(id) { return; }
    let owner = smelt_attribute_owner(target);
    SMELT_PROPERTY_ATTRIBUTES.with(|table| {
        let mut table = table.borrow_mut();
        let entry = table.entry(id);
        entry.lacking.retain(|(name, _)| name != key);
        entry.lacking.push((key.clone(), lacks));
        entry.owners.retain(|held| held.strong_count() > 0);
        entry.owners.extend(owner);
        entry.is_pinned |= matches!(target, SmeltUnknown::Array(items) if items.identity.is_detached());
    });
}

/// Keep what was said of the object `id` for as long as `owner` lives too: another store
/// that holds the same object.
fn smelt_adopt_attributes(id: usize, owner: ::std::rc::Weak<dyn ::std::any::Any>) {
    SMELT_PROPERTY_ATTRIBUTES.with(|table| if let Some(entry) = table.borrow_mut().entries.get_mut(&id) {
        entry.owners.retain(|held| held.strong_count() > 0);
        entry.owners.push(owner);
    });
}

/// Say of the properties that `object` inherits from the object `prototype` what is said
/// of them there.
fn smelt_inherit_attributes(prototype: usize, object: &SmeltObject) {
    let said = SMELT_PROPERTY_ATTRIBUTES.with(|table| table.borrow().entries.get(&prototype).map(|entry| entry.lacking.clone())).unwrap_or_default();
    let target = SmeltUnknown::Object(object.clone());
    for (key, lacks) in said {
        let inherited = if key.eq_str_prefix("__smelt_proto:") { key } else { JsString::from(format!("__smelt_proto:{key}")) };
        if object.contains_key(&inherited) { smelt_set_lack(&target, &inherited, lacks); }
    }
}

/// Forget what was said of the property `key` of the object `id`, which is deleted.
fn smelt_forget_attributes(id: usize, key: JsStr<'_>) {
    SMELT_PROPERTY_ATTRIBUTES.with(|table| {
        let mut table = table.borrow_mut();
        let Some(entry) = table.entries.get_mut(&id) else { return };
        entry.lacking.retain(|(name, _)| name.as_js_str() != key);
        if entry.lacking.is_empty() { table.entries.remove(&id); }
    });
}

/// What lives exactly as long as the object `target`.
fn smelt_attribute_owner(target: &SmeltUnknown) -> Option<::std::rc::Weak<dyn ::std::any::Any>> {
    Some(match target {
// @smelt:if live_views
        SmeltUnknown::Object(object) if let Some(link) = object.store.live.borrow().as_ref() => ::std::rc::Rc::downgrade(&link.object.smelt_live_cell()),
// @smelt:end
        SmeltUnknown::Object(object) => object.store.borrow_mut().smelt_liveness(),
// @smelt:if live_arrays
        SmeltUnknown::Array(items) if let Some(live) = items.live_view() => live.smelt_owner(),
// @smelt:end
        SmeltUnknown::Array(items) => { let held: ::std::rc::Rc<dyn ::std::any::Any> = items.values.clone(); ::std::rc::Rc::downgrade(&held) }
        SmeltUnknown::Function(function) => { let held: ::std::rc::Rc<dyn ::std::any::Any> = smelt_canonical_function_identity(function).0; ::std::rc::Rc::downgrade(&held) }
        _ => return None,
    })
}

/// What an object says of a change of one of its properties: its integrity level, and
/// what was defined of the property.
#[derive(Clone, Copy)]
struct SmeltLevel { object: usize, level: u8 }

impl From<u8> for SmeltLevel { fn from(level: u8) -> Self { Self { object: 0, level } } }

impl SmeltLevel {
    /// The level that answers `change` of the property `key` (`smelt_refused_change`): a
    /// read-only property refuses a write as every property of a frozen object does, and one
    /// that is not configurable a deletion as those of a sealed one do.
    fn of(self, change: u8, key: &str) -> u8 {
        let lacks = smelt_defined_lack(self.object, key).unwrap_or(0);
        match change {
            0 if lacks & SMELT_READ_ONLY != 0 => 3,
            2 | 5 if lacks & SMELT_LOCKED != 0 => self.level.max(2),
            _ => self.level,
        }
    }
}

/// A property descriptor: the fields it has.
struct SmeltDescriptor {
    enumerable: Option<bool>,
    configurable: Option<bool>,
    writable: Option<bool>,
    value: Option<SmeltUnknown>,
    get: Option<SmeltUnknown>,
    set: Option<SmeltUnknown>,
}

impl SmeltDescriptor {
    /// The descriptor `described` spells (`ToPropertyDescriptor`), its fields read in
    /// the order JavaScript reads them.
    fn read(described: &SmeltUnknown) -> Self {
        if smelt_unknown_integrity_id(described).is_none() { smelt_throw_builtin_error("TypeError", format!("Property description must be an object: {}", smelt_erased_to_js_string(described))); }
        let field = |name: &str| smelt_has_property(described, name).then(|| smelt_get_unknown_field(described, name));
        let flag = |name: &str| field(name).map(|value| smelt_erased_truthy(&value));
        let function = |name: &str, kind: &str| {
            let given = field(name)?;
            let is_callable = match &given { SmeltUnknown::Undefined | SmeltUnknown::Function(_) => true, SmeltUnknown::Object(object) => object.contains_key("__smelt_call"), _ => false };
            if !is_callable { smelt_throw_builtin_error("TypeError", format!("{kind} must be a function: {}", smelt_erased_to_js_string(&given))); }
            Some(given)
        };
        let (enumerable, configurable, value, writable) = (flag("enumerable"), flag("configurable"), field("value"), flag("writable"));
        let (get, set) = (function("get", "Getter"), function("set", "Setter"));
        if (get.is_some() || set.is_some()) && (value.is_some() || writable.is_some()) { smelt_throw_builtin_error("TypeError", "Invalid property descriptor. Cannot both specify accessors and a value or writable attribute, #<Object>".to_owned()); }
        Self { enumerable, configurable, writable, value, get, set }
    }

    /// Whether it describes a getter or a setter.
    fn is_accessor(&self) -> bool { self.get.is_some() || self.set.is_some() }

    /// Whether the property of `held` that lacks `lacks` may become this one
    /// (`ValidateAndApplyPropertyDescriptor`): one that is configurable may become any.
    fn is_admitted(&self, held: &SmeltUnknown, lacks: u8) -> bool {
        if lacks & SMELT_LOCKED == 0 { return true; }
        let keeps = |asked: &Option<SmeltUnknown>, held: SmeltUnknown| asked.as_ref().is_none_or(|asked| smelt_js_same_value(asked, &held));
        if self.configurable == Some(true) || self.enumerable.is_some_and(|asked| asked == (lacks & SMELT_HIDDEN != 0)) { return false; }
        if let Some(accessor) = smelt_accessor_of(held) {
            return self.value.is_none() && self.writable.is_none() && keeps(&self.get, smelt_accessor_half(&accessor, "__smelt_get")) && keeps(&self.set, smelt_accessor_half(&accessor, "__smelt_setter"));
        }
        !self.is_accessor() && (lacks & SMELT_READ_ONLY == 0 || (self.writable != Some(true) && keeps(&self.value, held.clone())))
    }

    /// What the property holds once this describes it: `held` is what it held.
    fn stored(&self, held: Option<&SmeltUnknown>) -> Option<SmeltUnknown> {
        let accessor = held.and_then(smelt_accessor_of);
        if !self.is_accessor() {
            let is_kept = held.is_some() && (accessor.is_none() || self.writable.is_none());
            return self.value.clone().or_else(|| (!is_kept).then_some(SmeltUnknown::Undefined));
        }
        let half = |asked: &Option<SmeltUnknown>, slot: &str| (slot.to_owned(), asked.clone().unwrap_or_else(|| accessor.as_ref().map_or(SmeltUnknown::Undefined, |accessor| smelt_accessor_half(accessor, slot))));
        let halves = [half(&self.get, "__smelt_get"), half(&self.set, "__smelt_setter")];
        let mut given: Vec<_> = halves.into_iter().filter(|(_, half)| !matches!(half, SmeltUnknown::Undefined)).collect();
        if given.is_empty() { given.push(("__smelt_get".to_owned(), SmeltUnknown::Undefined)); }
        Some(SmeltUnknown::Object(SmeltObject::new(given)))
    }

    /// The attributes the property lacks once this describes it: a new property
    /// (`None`) lacks each one this does not give, one that is there keeps its own.
    fn lacks(&self, held: Option<(&SmeltUnknown, u8)>) -> u8 {
        let was = held.map_or(SMELT_HIDDEN | SMELT_READ_ONLY | SMELT_LOCKED, |(_, lacks)| lacks);
        let becomes_data = held.is_some_and(|(held, _)| smelt_accessor_of(held).is_some()) && (self.value.is_some() || self.writable.is_some());
        let bit = |asked: Option<bool>, bit: u8| match asked { Some(true) => 0, Some(false) => bit, None => was & bit };
        let read_only = if self.is_accessor() { 0 } else if becomes_data && self.writable.is_none() { SMELT_READ_ONLY } else { bit(self.writable, SMELT_READ_ONLY) };
        bit(self.enumerable, SMELT_HIDDEN) | bit(self.configurable, SMELT_LOCKED) | read_only
    }
}

/// Define the property `key` of `target` as `descriptor` says; answers the message of
/// the `TypeError` when the object does not admit it.
fn smelt_apply_descriptor(target: &SmeltUnknown, key: &JsString, descriptor: &SmeltDescriptor) -> Option<String> {
    let name = key.to_string_lossy();
    let held = smelt_has_own_property(target, &*name).then(|| (smelt_held_property(target, key), smelt_lacked_attributes(target, key)));
    match &held {
        None if smelt_integrity_level(smelt_unknown_integrity_id(target)) > 0 => return Some(format!("Cannot define property {name}, object is not extensible")),
        Some((value, lacks)) if !descriptor.is_admitted(value, *lacks) => return Some(format!("Cannot redefine property: {name}")),
        _ => {}
    }
    let lacks = descriptor.lacks(held.as_ref().map(|(value, lacks)| (value, *lacks)));
    if let Some(value) = descriptor.stored(held.as_ref().map(|(value, _)| value)) { smelt_store_property(target, key, value); }
    smelt_set_lack(target, key, lacks);
    None
}

/// Store `value`, which may be an accessor, as the property `key` of `target`, whatever
/// the property was.
fn smelt_store_property(target: &SmeltUnknown, key: &JsString, value: SmeltUnknown) {
    let name = key.to_string_lossy();
    match target {
        SmeltUnknown::Object(object) => {
            object.insert(key.clone(), value.clone());
            //~ A field of a typed record holds a value of its type, so no getter:
            //~ it takes what the getter answers now.
            if let Some(accessor) = smelt_accessor_of(&value) && object.get(key).as_ref().and_then(smelt_accessor_of).is_none_or(|held| held.id != accessor.id) {
                object.insert(key.clone(), smelt_resolve_accessor(value, || target.clone()));
            }
        }
        SmeltUnknown::Array(items) => match smelt_canonical_array_index(&name) {
            Some(index) => items.set_index(index as usize, value),
            None => items.set_named_property(name.to_string(), value),
        },
        SmeltUnknown::Function(function) => {
            //~ A typed read of the name asks the function's identity.
            if let SmeltUnknown::String(given) = &value && key == "name" { *smelt_canonical_function_identity(function).0.name.borrow_mut() = Some(given.to_string()); }
            smelt_set_function_property(function, &name, value);
        }
        _ => {}
    }
}

/// Throw unless `target`, given to the function `called`, is an object.
fn smelt_require_object(target: &SmeltUnknown, called: &str) {
    if !matches!(target, SmeltUnknown::Object(_) | SmeltUnknown::Array(_) | SmeltUnknown::Function(_) | SmeltUnknown::Promise(_)) { smelt_throw_builtin_error("TypeError", format!("{called} called on non-object")); }
}

/// `Object.defineProperty(target, key, descriptor)`.
#[allow(dead_code)]
fn smelt_define_property(target: SmeltUnknown, key: impl Into<JsString>, descriptor: &SmeltUnknown) -> SmeltUnknown {
    smelt_require_object(&target, "Object.defineProperty");
    if let Some(refused) = smelt_apply_descriptor(&target, &key.into(), &SmeltDescriptor::read(descriptor)) { smelt_throw_builtin_error("TypeError", refused); }
    target
}

/// `Reflect.defineProperty(target, key, descriptor)`: whether the object admits it.
#[allow(dead_code)]
fn smelt_reflect_define_property(target: &SmeltUnknown, key: impl Into<JsString>, descriptor: &SmeltUnknown) -> bool {
    smelt_require_object(target, "Reflect.defineProperty");
    smelt_apply_descriptor(target, &key.into(), &SmeltDescriptor::read(descriptor)).is_none()
}

/// `Object.defineProperties(target, descriptors)`: every descriptor is read before the
/// first property is defined.
#[allow(dead_code)]
fn smelt_define_properties(target: SmeltUnknown, descriptors: &SmeltUnknown) -> SmeltUnknown {
    smelt_require_object(&target, "Object.defineProperties");
    if smelt_unknown_is_nullish(descriptors) { smelt_throw_builtin_error("TypeError", "Cannot convert undefined or null to object".to_owned()); }
    let read: Vec<_> = smelt_copied_properties(descriptors).into_iter().map(|(key, described)| (key, SmeltDescriptor::read(&described))).collect();
    for (key, descriptor) in read {
        if let Some(refused) = smelt_apply_descriptor(&target, &key, &descriptor) { smelt_throw_builtin_error("TypeError", refused); }
    }
    target
}

/// `listed`, the keys of `object` that an enumeration lists, and those it does not, in
/// the order of the object.
fn smelt_with_hidden_keys(object: &SmeltObject, listed: Vec<SmeltUnknown>) -> Vec<SmeltUnknown> {
    if !smelt_hides(object.id) { return listed; }
    let held: Vec<_> = object.all_keys().into_iter().filter(|key| !key.eq_str_prefix("__smelt_proto:")).map(|key| (smelt_lists(object.id, &key), smelt_key_symbol_value(&key).unwrap_or(SmeltUnknown::String(key)))).collect();
    let mut keys: Vec<_> = held.into_iter().filter(|(is_listed, key)| !is_listed || listed.contains(key)).map(|(_, key)| key).collect();
    for key in listed { if !keys.contains(&key) { keys.push(key); } }
    keys
}
// @smelt:item-end

// @smelt:item smelt_lacked_attributes when own_attributes
/// No enumeration lists the property.
const SMELT_HIDDEN: u8 = 1;
/// A write of it throws.
const SMELT_READ_ONLY: u8 = 2;
/// It is not configurable: neither deleted nor redefined.
const SMELT_LOCKED: u8 = 4;

/// The accessor `held` is, when a property holds one.
fn smelt_accessor_of(held: &SmeltUnknown) -> Option<SmeltObject> { match held { SmeltUnknown::Object(object) if smelt_is_accessor(object) => Some(object.clone()), _ => None } }

/// The getter or the setter of `accessor`, `undefined` where it has none.
fn smelt_accessor_half(accessor: &SmeltObject, slot: &str) -> SmeltUnknown { accessor.get(slot).unwrap_or(SmeltUnknown::Undefined) }

/// What the own property `key` of `value` holds: its value or its accessor.
fn smelt_held_property(value: &SmeltUnknown, key: &JsString) -> SmeltUnknown {
    match value {
        SmeltUnknown::Object(object) if let Some(held) = object.get(key).filter(|held| smelt_accessor_of(held).is_some()) => held,
        _ => smelt_get_unknown_field(value, &*key.to_string_lossy()),
    }
}

/// The attributes the own property `key` of `value` lacks.
fn smelt_lacked_attributes(value: &SmeltUnknown, key: &JsString) -> u8 {
    let by_kind = || smelt_lacked_by_kind(value, key);
    let id = smelt_unknown_integrity_id(value);
    let lacks = /*@if define_properties*/id.and_then(|id| smelt_defined_lack(id, key)).unwrap_or_else(/*@end*/by_kind/*@if define_properties*/)/*@end*/;
// @smelt:if object_integrity
    let level = smelt_integrity_level(id);
// @smelt:else
//=     let level = if id.is_some() { 0 } else { 3 };
// @smelt:end
    lacks | match level { 0 | 1 => 0, 2 => SMELT_LOCKED, _ if smelt_accessor_of(&smelt_held_property(value, key)).is_some() => SMELT_LOCKED, _ => SMELT_LOCKED | SMELT_READ_ONLY }
}

/// The attributes the own property `key` of `value` lacks from the start: an array's
/// `length` is no property anyone lists or deletes, and a function's `name` is read-only.
fn smelt_lacked_by_kind(value: &SmeltUnknown, key: &JsString) -> u8 {
    let is_class = matches!(value, SmeltUnknown::Object(object) if object.contains_key("__smelt_class_value"));
    match value {
        SmeltUnknown::Array(_) if key == "length" => SMELT_HIDDEN | SMELT_LOCKED,
        SmeltUnknown::String(_) if key == "length" => SMELT_HIDDEN,
        SmeltUnknown::Function(_) | SmeltUnknown::Object(_) if (is_class || matches!(value, SmeltUnknown::Function(_))) && (key == "name" || key == "length") => SMELT_HIDDEN | SMELT_READ_ONLY,
        SmeltUnknown::Function(_) if key == "prototype" => SMELT_HIDDEN | SMELT_LOCKED,
        SmeltUnknown::Object(_) if is_class && key == "prototype" => SMELT_HIDDEN | SMELT_READ_ONLY | SMELT_LOCKED,
        SmeltUnknown::Object(object) if key == "lastIndex" && object.contains_key("__smelt_regexp") => SMELT_HIDDEN | SMELT_LOCKED,
        SmeltUnknown::Object(object) => {
            let owned = smelt_key_symbol_value(key).unwrap_or_else(|| SmeltUnknown::String(key.clone()));
            if smelt_own_object_keys(object).contains(&owned) || smelt_host_buffer_marker(object).is_some() { 0 } else { SMELT_HIDDEN }
        }
        _ => 0,
    }
}

/// Whether the own property `key` of `value` lacks the `attribute`; `None` without one.
#[allow(dead_code)]
fn smelt_own_property_lacks(value: &SmeltUnknown, key: impl Into<JsString>, attribute: u8) -> Option<bool> {
    let key: JsString = key.into();
    smelt_has_own_property(value, &*key.to_string_lossy()).then(|| smelt_lacked_attributes(value, &key) & attribute != 0)
}
// @smelt:item-end

// @smelt:item smelt_own_property_descriptor when property_descriptors
/// `Object.getOwnPropertyDescriptor(value, key)`.
fn smelt_own_property_descriptor(value: &SmeltUnknown, key: impl Into<JsString>) -> SmeltUnknown {
    let key: JsString = key.into();
    if smelt_unknown_is_nullish(value) { smelt_throw_builtin_error("TypeError", "Cannot convert undefined or null to object".to_owned()); }
    if !smelt_has_own_property(value, &*key.to_string_lossy()) { return SmeltUnknown::Undefined; }
    let (held, lacks) = (smelt_held_property(value, &key), smelt_lacked_attributes(value, &key));
    let has = |attribute: u8| SmeltUnknown::Bool(lacks & attribute == 0);
    let mut fields = match smelt_accessor_of(&held) {
        Some(accessor) => vec![("get", smelt_accessor_half(&accessor, "__smelt_get")), ("set", smelt_accessor_half(&accessor, "__smelt_setter"))],
        None => vec![("value", held), ("writable", has(SMELT_READ_ONLY))],
    };
    fields.extend([("enumerable", has(SMELT_HIDDEN)), ("configurable", has(SMELT_LOCKED))]);
    SmeltUnknown::Object(SmeltObject::new(fields))
}

/// `Reflect.getOwnPropertyDescriptor(value, key)`, which takes objects only.
#[allow(dead_code)]
fn smelt_reflect_own_property_descriptor(value: &SmeltUnknown, key: impl Into<JsString>) -> SmeltUnknown {
    if smelt_unknown_integrity_id(value).is_none() { smelt_throw_builtin_error("TypeError", "Reflect.getOwnPropertyDescriptor called on non-object".to_owned()); }
    smelt_own_property_descriptor(value, key)
}

/// `Object.getOwnPropertyDescriptors(value)`.
#[allow(dead_code)]
fn smelt_own_property_descriptors(value: &SmeltUnknown) -> SmeltUnknown {
    let described = smelt_own_property_keys(value).into_iter().map(|key| JsString::from(smelt_property_key(key))).map(|key| (key.clone(), smelt_own_property_descriptor(value, key)));
    SmeltUnknown::Object(SmeltObject::new(described.collect::<Vec<_>>()))
}
// @smelt:item-end
