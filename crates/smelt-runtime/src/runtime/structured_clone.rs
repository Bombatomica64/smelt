// `structuredClone` of a TYPED value: the HTML structured clone algorithm
// (`StructuredSerializeInternal` + `StructuredDeserialize`), as one trait
// with an impl per Rust storage type a TypeScript value can have.
//
// The copy keeps the value's Rust type, so a `SmeltList<Item>` clones to a
// `SmeltList<Item>`, never through the erased carrier. Every container gets
// a fresh identity, and the memo makes a reference that occurs twice in the
// graph (or a cycle) occur twice in the copy as ONE new object, as the
// spec's memory map does. The emitter adds an impl for each generated record
// struct and concrete union enum (`emitter::structured_clone`).
//
// Known differences from the platform, documented where they are decided:
// a class instance clones to an instance of its class (the platform answers a
// plain object without the prototype, whose methods are then gone), and a
// `DataCloneError` message names the value as `function`, where Node prints
// the function's source text.
// @smelt:item SmeltCloneMemo when clone_memo
/// The clones made so far by one `structuredClone` call, by the identity of
/// the source object (the address of its shared storage).
#[derive(Default)]
struct SmeltCloneMemo { done: ::std::collections::HashMap<usize, Box<dyn ::std::any::Any>> }
impl SmeltCloneMemo {
    //~ The copy already made of the object at `key`, when there is one.
    fn get<T: Clone + 'static>(&self, key: usize) -> Option<T> { self.done.get(&key).and_then(|copy| copy.downcast_ref::<T>()).cloned() }
    //~ Record `copy` as the clone of the object at `key`, before its contents
    //~ are copied, so a cycle back to it finds the copy.
    fn insert<T: Clone + 'static>(&mut self, key: usize, copy: &T) { self.done.insert(key, Box::new(copy.clone())); }
}
/// A value the structured clone algorithm cannot copy (a function), named
/// for the `DataCloneError` it throws.
struct SmeltDataCloneError(String);
// @smelt:item-end

// @smelt:item SmeltStructuredClone when structured_clone_typed
/// A deep copy of `self` per the structured clone algorithm.
trait SmeltStructuredClone: Sized {
    fn smelt_clone_in(&self, memo: &mut SmeltCloneMemo) -> Result<Self, SmeltDataCloneError>;
}
/// `structuredClone(value)` for a typed value.
fn smelt_structured_clone_value<T: SmeltStructuredClone>(value: &T) -> Result<T, SmeltDataCloneError> { value.smelt_clone_in(&mut SmeltCloneMemo::default()) }
macro_rules! smelt_clone_by_value { ($($ty:ty),*) => { $(impl SmeltStructuredClone for $ty { fn smelt_clone_in(&self, _memo: &mut SmeltCloneMemo) -> Result<Self, SmeltDataCloneError> { Ok(self.clone()) } })* }; }
smelt_clone_by_value!(f64, bool, i64, (), /*@if js_string*/JsString, /*@end*/String);
// @smelt:if int32_values
smelt_clone_by_value!(i32);
// @smelt:end
// @smelt:if js_null
smelt_clone_by_value!(JsNull);
// @smelt:end
// @smelt:if accessors
//~ The platform copies what a getter answers, as a plain property.
impl<T: SmeltStructuredClone + Clone> SmeltStructuredClone for SmeltAccessor<T> {
    fn smelt_clone_in(&self, memo: &mut SmeltCloneMemo) -> Result<Self, SmeltDataCloneError> { Ok(if let Self::Absent(value) = self { Self::Absent(value.clone()) } else { Self::constant(self.get().smelt_clone_in(memo)?) }) }
}
// @smelt:end
impl<T: SmeltStructuredClone> SmeltStructuredClone for Option<T> {
    fn smelt_clone_in(&self, memo: &mut SmeltCloneMemo) -> Result<Self, SmeltDataCloneError> { self.as_ref().map(|value| value.smelt_clone_in(memo)).transpose() }
}
//~ A function is not serializable: `DataCloneError`.
impl<F: ?Sized> SmeltStructuredClone for ::std::rc::Rc<F> {
    fn smelt_clone_in(&self, _memo: &mut SmeltCloneMemo) -> Result<Self, SmeltDataCloneError> { Err(SmeltDataCloneError("function could not be cloned.".to_owned())) }
}
macro_rules! smelt_clone_tuple { ($($name:ident : $index:tt),+) => { impl<$($name: SmeltStructuredClone),+> SmeltStructuredClone for ($($name,)+) { fn smelt_clone_in(&self, memo: &mut SmeltCloneMemo) -> Result<Self, SmeltDataCloneError> { Ok(($(self.$index.smelt_clone_in(memo)?,)+)) } } }; }
smelt_clone_tuple!(A: 0);
smelt_clone_tuple!(A: 0, B: 1);
smelt_clone_tuple!(A: 0, B: 1, C: 2);
smelt_clone_tuple!(A: 0, B: 1, C: 2, D: 3);
smelt_clone_tuple!(A: 0, B: 1, C: 2, D: 3, E: 4);
smelt_clone_tuple!(A: 0, B: 1, C: 2, D: 3, E: 4, F: 5);
smelt_clone_tuple!(A: 0, B: 1, C: 2, D: 3, E: 4, F: 5, G: 6);
smelt_clone_tuple!(A: 0, B: 1, C: 2, D: 3, E: 4, F: 5, G: 6, H: 7);
// @smelt:item-end

// @smelt:item smelt_data_clone_error when structured_clone_throws & unknown
/// The `DataCloneError` `DOMException` a failed clone throws.
fn smelt_data_clone_error(error: SmeltDataCloneError) -> Box<dyn ::std::error::Error> { smelt_throw(smelt_dom_exception("DataCloneError", error.0)) }
// @smelt:item-end

// An erased value says at run time what it is. A plain object or an instance of a
// class of the program answers a plain object: the class, its methods and
// getters, and the prototype stay behind, and so do the symbol keys. A map, a
// set, a date and a regular expression keep what they hold and lose any other
// property. A host object (a Blob, a typed array) is copied with its markers.
// @smelt:item smelt_structured_clone when structured_clone
/// `structuredClone(value)` of an erased value, which throws a
/// `DataCloneError` where it reaches one it cannot copy.
fn smelt_structured_clone(value: &SmeltUnknown) -> SmeltUnknown { smelt_clone_erased(value, &mut SmeltCloneMemo::default()).unwrap_or_else(|error| smelt_panic_throw(smelt_data_clone_error(error))) }
/// The clone of an erased value, one new object for each it reaches.
fn smelt_clone_erased(value: &SmeltUnknown, memo: &mut SmeltCloneMemo) -> Result<SmeltUnknown, SmeltDataCloneError> {
    let refused = |what: &str| Err(SmeltDataCloneError(format!("{what} could not be cloned.")));
    match value {
        SmeltUnknown::Function(_) => refused("function"),
        SmeltUnknown::Promise(_) => refused("#<Promise>"),
        SmeltUnknown::Symbol(symbol) => refused(&smelt_symbol_to_string(symbol)),
        SmeltUnknown::Object(object) if object.contains_key("__smelt_call") => refused("function"),
        SmeltUnknown::Object(object) if object.contains_key("__smelt_method:__smelt_generator") => refused("[object Generator]"),
        SmeltUnknown::Object(object) => {
            if let Some(copy) = memo.get(object.id) { return Ok(copy); }
            let copy = SmeltObject::with_id(smelt_next_object_id(), Vec::<(JsString, SmeltUnknown)>::new());
            memo.insert(object.id, &SmeltUnknown::Object(copy.clone()));
            for (key, field) in smelt_cloned_entries(object) { copy.insert(key, smelt_clone_erased(&field, memo)?); }
            Ok(SmeltUnknown::Object(copy))
        }
        SmeltUnknown::Array(array) => {
            if let Some(copy) = memo.get(array.id()) { return Ok(copy); }
            let copy = SmeltArray::new(Vec::new());
            memo.insert(array.id(), &SmeltUnknown::Array(copy.clone()));
            for item in array.iter() { let item = smelt_clone_erased(&item, memo)?; copy.values.borrow_mut().push(item); }
            for (key, property) in smelt_array_named_properties(array.id()) { let property = smelt_clone_erased(&property, memo)?; smelt_array_store_named_property(&copy, key, property, false); }
            Ok(SmeltUnknown::Array(copy))
        }
        other => Ok(other.clone()),
    }
}
/// The entries of `object` its clone has, each read as a property read reads it.
fn smelt_cloned_entries(object: &SmeltObject) -> Vec<(JsString, SmeltUnknown)> {
    if object.contains_key("__smelt_error") && !object.contains_key("__smelt_domexception") { return smelt_cloned_error(object); }
    let host = smelt_object_has_host_marker(object);
    let regexp = object.contains_key("__smelt_regexp");
    let slots_only = regexp || ["__smelt_date", "__smelt_map", "__smelt_set"].iter().any(|marker| object.contains_key(*marker));
    let kept = |key: &str| {
        if host { return key != "__smelt_method:__smelt_set_field"; }
        if key.starts_with("__smelt") { return key != "__smelt_class" && !["__smelt_method:", "__smelt_proto:", "__smelt_symbol"].iter().any(|prefix| key.starts_with(prefix)); }
        !slots_only || regexp && matches!(key, "source" | "flags" | "lastIndex")
    };
    object.iter().filter(|(key, _)| kept(&key.to_string_lossy())/*@if define_properties*/ && !smelt_is_hidden_property(object.id, key.as_js_str())/*@end*/).map(|(key, field)| {
        //~ A regular expression's clone starts its search anew.
        let field = if regexp && key.eq_str("lastIndex") { SmeltUnknown::Number(0.0) } else { smelt_resolve_accessor(field, || SmeltUnknown::Object(object.clone())) };
        (key, field)
    }).collect()
}
/// The entries the clone of an error has: its message, stack and cause, and its
/// name where that is one of the language's own errors, else `Error`.
fn smelt_cloned_error(object: &SmeltObject) -> Vec<(JsString, SmeltUnknown)> {
    let name = match smelt_get_object_field(object, "name") {
        SmeltUnknown::String(name) if ["EvalError", "RangeError", "ReferenceError", "SyntaxError", "TypeError", "URIError"].iter().any(|own| name.eq_str(own)) => name,
        _ => "Error".into(),
    };
    let _ = smelt_first_stack(object);
    let held = object.iter().filter(|(key, _)| ["message", "stack", "cause"].iter().any(|slot| key.eq_str(slot)));
    ::std::iter::once(("__smelt_error".into(), SmeltUnknown::String(name))).chain(held).collect()
}
// @smelt:item-end

// @smelt:item impl_SmeltStructuredClone_for_SmeltUnknown when structured_clone_typed & structured_clone
impl SmeltStructuredClone for SmeltUnknown {
    fn smelt_clone_in(&self, memo: &mut SmeltCloneMemo) -> Result<Self, SmeltDataCloneError> { smelt_clone_erased(self, memo) }
}
// @smelt:item-end

// @smelt:item impl_SmeltStructuredClone_for_SmeltList when structured_clone_typed & smelt_list
impl<T: SmeltStructuredClone + Clone + 'static> SmeltStructuredClone for SmeltList<T> {
    fn smelt_clone_in(&self, memo: &mut SmeltCloneMemo) -> Result<Self, SmeltDataCloneError> {
        let key = ::std::rc::Rc::as_ptr(&self.values).cast::<()>() as usize;
        if let Some(copy) = memo.get::<Self>(key) { return Ok(copy); }
        let copy = Self::new(Vec::new());
        memo.insert(key, &copy);
        /*@if linked_lists*/smelt_list_sync(&self.values, false);/*@end*/let items = self.values.borrow().clone();
        for item in &items { let item = item.smelt_clone_in(memo)?; copy.values.borrow_mut().push(item); }
        Ok(copy)
    }
}
// @smelt:item-end

// @smelt:item impl_SmeltStructuredClone_for_SmeltJsMap when structured_clone_typed & unknown
impl<K: SmeltStructuredClone + SmeltKey + Clone + 'static, V: SmeltStructuredClone + Clone + 'static> SmeltStructuredClone for SmeltJsMap<K, V> {
    fn smelt_clone_in(&self, memo: &mut SmeltCloneMemo) -> Result<Self, SmeltDataCloneError> {
        let key = ::std::rc::Rc::as_ptr(&self.store).cast::<()>() as usize;
        if let Some(copy) = memo.get::<Self>(key) { return Ok(copy); }
        // @smelt:if live_containers & structured_clone
        if let Some(seen) = self.seen_dict() {
            let entries = ::std::rc::Rc::clone(&seen.entries);
            let copy = Self::smelt_copied_over(seen, ::std::iter::empty());
            memo.insert(key, &copy);
            if let Some(own) = copy.seen_dict() { for (entry_key, value) in entries.iter() { own.entries.insert(smelt_clone_erased(&entry_key, memo)?, smelt_clone_erased(&value, memo)?); } }
            return Ok(copy);
        }
        // @smelt:end
        let mut copy = Self::new();
        memo.insert(key, &copy);
        for (entry_key, value) in self.iter() { let entry_key = entry_key.smelt_clone_in(memo)?; let value = value.smelt_clone_in(memo)?; copy.insert(entry_key, value); }
        Ok(copy)
    }
}
impl<T: SmeltStructuredClone + Clone + IntoSmeltUnknown + 'static> SmeltStructuredClone for SmeltJsSet<T> {
    fn smelt_clone_in(&self, memo: &mut SmeltCloneMemo) -> Result<Self, SmeltDataCloneError> {
        let key = ::std::rc::Rc::as_ptr(&self.store).cast::<()>() as usize;
        if let Some(copy) = memo.get::<Self>(key) { return Ok(copy); }
        // @smelt:if live_containers & structured_clone
        if let Some(seen) = self.seen_set() {
            let members = ::std::rc::Rc::clone(&seen.members);
            let copy = Self::smelt_copied_over(seen, ::std::iter::empty());
            memo.insert(key, &copy);
            if let Some(own) = copy.seen_set() { for member in members.iter() { own.members.insert(smelt_clone_erased(&member, memo)?); } }
            return Ok(copy);
        }
        // @smelt:end
        let mut copy = Self::new();
        memo.insert(key, &copy);
        self.iter().try_for_each(|member| { let member = member.smelt_clone_in(memo)?; copy.insert(member); Ok(()) })?;
        Ok(copy)
    }
}
// @smelt:item-end

// @smelt:item impl_SmeltStructuredClone_for_SmeltPrimSet when structured_clone_typed & prim_set
impl<T: SmeltStructuredClone + Clone + ::std::cmp::Eq + ::std::hash::Hash + 'static> SmeltStructuredClone for SmeltPrimSet<T> {
    fn smelt_clone_in(&self, memo: &mut SmeltCloneMemo) -> Result<Self, SmeltDataCloneError> {
        let key = ::std::rc::Rc::as_ptr(&self.store).cast::<()>() as usize;
        if let Some(copy) = memo.get::<Self>(key) { return Ok(copy); }
        // @smelt:if live_containers & structured_clone
        if let Some(seen) = self.seen_set() {
            let members = ::std::rc::Rc::clone(&seen.members);
            let copy = Self::smelt_copied_over(seen, ::std::iter::empty());
            memo.insert(key, &copy);
            if let Some(own) = copy.seen_set() { for member in members.iter() { own.members.insert(smelt_clone_erased(&member, memo)?); } }
            return Ok(copy);
        }
        // @smelt:end
        let mut copy = Self::new();
        memo.insert(key, &copy);
        self.iter().try_for_each(|member| { let member = member.smelt_clone_in(memo)?; copy.insert(member); Ok(()) })?;
        Ok(copy)
    }
}
// @smelt:item-end

// @smelt:item impl_SmeltStructuredClone_for_SmeltRecord when structured_clone_typed & record
impl<K: SmeltStructuredClone + Eq + ::std::hash::Hash + Clone + SmeltPropertyKey + 'static, V: SmeltStructuredClone + Clone + 'static> SmeltStructuredClone for SmeltRecord<K, V> {
    fn smelt_clone_in(&self, memo: &mut SmeltCloneMemo) -> Result<Self, SmeltDataCloneError> {
        let key = ::std::rc::Rc::as_ptr(&self.store).cast::<()>() as usize;
        if let Some(copy) = memo.get::<Self>(key) { return Ok(copy); }
// @smelt:if mixed_entries
        if let Some(copy) = self.smelt_clone_viewed(memo)? { memo.insert(key, &copy); return Ok(copy); }
// @smelt:end
// @smelt:if strays
        if let Some(copy) = self.smelt_stray_clone_view() { memo.insert(key, &copy); return Ok(copy); }
// @smelt:end
        let copy = Self::new();
        memo.insert(key, &copy);
        for (entry_key, value) in self.iter() { let entry_key = entry_key.smelt_clone_in(memo)?; let value = value.smelt_clone_in(memo)?; copy.insert(entry_key, value); }
        Ok(copy)
    }
}
// @smelt:item-end

// @smelt:item impl_SmeltStructuredClone_for_SmeltError when structured_clone_typed & error
impl SmeltStructuredClone for SmeltError {
    fn smelt_clone_in(&self, memo: &mut SmeltCloneMemo) -> Result<Self, SmeltDataCloneError> { smelt_clone_erased(self.value(), memo).map(Self::smelt_from_unknown) }
}
// @smelt:item-end

// @smelt:item impl_SmeltStructuredClone_for_SmeltDate when structured_clone_typed & date
//~ A `Date` clones to a new `Date` at the same time value.
impl SmeltStructuredClone for SmeltDate {
    fn smelt_clone_in(&self, memo: &mut SmeltCloneMemo) -> Result<Self, SmeltDataCloneError> {
        let key = ::std::rc::Rc::as_ptr(&self.time).cast::<()>() as usize;
        if let Some(copy) = memo.get::<Self>(key) { return Ok(copy); }
        let mut copy = self.clone();
        copy.id = smelt_next_object_id();
        copy.time = ::std::rc::Rc::new(::std::cell::Cell::new(self.get_time()));
        memo.insert(key, &copy);
        Ok(copy)
    }
}
// @smelt:item-end

// @smelt:item impl_SmeltStructuredClone_for_SmeltRegExp when structured_clone_typed & dep_regress
//~ A `RegExp` clones to a new one with the same source and flags; its
//~ `lastIndex` is not serialized, so the copy starts at 0.
impl SmeltStructuredClone for SmeltRegExp {
    fn smelt_clone_in(&self, memo: &mut SmeltCloneMemo) -> Result<Self, SmeltDataCloneError> {
        let key = ::std::rc::Rc::as_ptr(&self.last_index).cast::<()>() as usize;
        if let Some(copy) = memo.get::<Self>(key) { return Ok(copy); }
        let mut copy = self.clone();
        copy.id = smelt_next_object_id();
        copy.last_index = ::std::rc::Rc::new(::std::cell::RefCell::new(0));
        memo.insert(key, &copy);
        Ok(copy)
    }
}
// @smelt:item-end

// @smelt:item impl_SmeltStructuredClone_for_SmeltTypedArray when structured_clone_typed & byte_array
//~ A typed array clones to a view of its kind over a copy of the bytes it
//~ sees, in a fresh buffer.
impl SmeltStructuredClone for SmeltTypedArray {
    fn smelt_clone_in(&self, memo: &mut SmeltCloneMemo) -> Result<Self, SmeltDataCloneError> {
        let key = self.id;
        if let Some(copy) = memo.get::<Self>(key) { return Ok(copy); }
        let width = self.kind.byte_width();
        let bytes = self.bytes.borrow()[self.byte_offset..self.byte_offset + self.length * width].to_vec();
        let copy = Self::with_bytes(self.kind, bytes);
        memo.insert(key, &copy);
        Ok(copy)
    }
}
// @smelt:item-end
