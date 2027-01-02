// `for...in`, `arguments` and own-key enumeration.

// The `arguments` exotic object. Its indexed elements are enumerable own
// properties but its `length` is not, which is what makes
// `isEqual(toArgs([1, 2, 3]), { 0: 1, 1: 2, 2: 3 })` hold: both sides
// enumerate exactly `["0", "1", "2"]`. The enumeration filters below carry
// the `length` exception, in the same shape as the `__smelt_regexp` and
// `__smelt_error` field exceptions.
// @smelt:item smelt_arguments_object when unknown
/// Build the array-like `arguments` object from a function's parameters.
//~
//~ Positional parameters lead; the rest parameter's list is flattened onto
//~ the end, recovering the original call's argument vector. Elements are
//~ stored under index keys and `length` is stored but hidden from own-key
//~ enumeration, matching the exotic object's property attributes.
fn smelt_arguments_object(fixed: Vec<SmeltUnknown>, rest: Option<SmeltUnknown>) -> SmeltUnknown { let mut smelt_elements = fixed; if let Some(SmeltUnknown::Array(items)) = rest { smelt_elements.extend(items.into_vec()); } let mut fields = Vec::from([("__smelt_arguments".to_owned(), SmeltUnknown::Bool(true))]); for (index, value) in smelt_elements.iter().enumerate() { fields.push((index.to_string(), value.clone())); } fields.push(("length".to_owned(), SmeltUnknown::Number(smelt_elements.len() as f64))); SmeltUnknown::Object(SmeltObject::new(fields)) }
//~ An `arguments` object is iterable in JavaScript (its `Symbol.iterator`
//~ is `Array.prototype.values`), but the marker record above stores no
//~ `__smelt_symbol_iterator` slot, so the erased iterable-to-list coercion
//~ could not walk it: `Array.from(arguments)` and `[...arguments]` both
//~ panicked with "unknown is not iterable". This helper is the iteration
//~ door. It reads `length` and the index keys rather than the record's raw
//~ key order, so a caller that assigned an extra named property to the
//~ record cannot perturb the element sequence.
/// Extract an `arguments` object's elements, or `None` for any other value.
fn smelt_arguments_elements(object: &SmeltObject) -> Option<Vec<SmeltUnknown>> { if !object.contains_key("__smelt_arguments") { return None; } let length = match object.get("length") { Some(SmeltUnknown::Number(length)) if length >= 0.0 => length as usize, _ => 0 }; Some((0..length).map(|index| object.get(&index.to_string()).unwrap_or(SmeltUnknown::Undefined)).collect()) }
//~ `__smelt_proto:`-prefixed entries hold members INHERITED from a
//~ prototype (`Object.create(proto)`), so they are never own keys — JS
//~ `Object.keys` / `for...in` own-key enumeration must skip them.
//~
//~ A symbol-keyed property is skipped for a stronger reason: in
//~ JavaScript a symbol key NEVER appears in string-key enumeration
//~ (`Object.keys`, `Object.values`, `Object.entries`, `for...in`,
//~ `JSON.stringify`), only in `Object.getOwnPropertySymbols` and
//~ `Reflect.ownKeys`. Every storage spelling of a symbol key shares the
//~ `__smelt_symbol` stem (`smelt_stdlib::symbol_keys::SYMBOL_KEY_STEM`) —
//~ the opaque `__smelt_symbol:<description>` form, the folded registry and
//~ unique member names, and the well-known keys — so one prefix test
//~ covers all of them.
//~ The object-dependent half of the predicate (host marker, the
//~ regexp/error/arguments markers) is a property of the OBJECT, not of
//~ the key, so a walk over every key reads it once
//~ (`smelt_for_in_object_shape`) instead of re-probing ~30 marker keys per
//~ key: the serializer and the own-key walks below do exactly that. The
//~ per-key form keeps its signature for single-key callers, and both read
//~ the one key predicate, so they cannot drift apart.
/// The parts of an object's shape own-key enumeration depends on, read once per object.
#[derive(Clone, Copy)]
struct SmeltForInShape { host: bool, regexp: bool, error: bool, arguments: bool/*@if define_properties*/, hides: Option<usize>/*@end*/ }
/// Read an object's `for...in`-relevant markers once.
fn smelt_for_in_object_shape(object: &SmeltObject) -> SmeltForInShape { if !object.store.borrow().has_internal_keys() { return SmeltForInShape { host: false, regexp: false, error: false, arguments: false/*@if define_properties*/, hides: smelt_hides_properties(object.id)/*@end*/ }; } SmeltForInShape { host: smelt_object_has_host_marker(object), regexp: object.contains_key("__smelt_regexp"), error: object.contains_key("__smelt_error"), arguments: object.contains_key("__smelt_arguments")/*@if define_properties*/, hides: smelt_hides_properties(object.id)/*@end*/ } }
/// Return whether `key` is visible to `for...in` on an object of this shape.
fn smelt_is_for_in_shape_key(shape: SmeltForInShape, key: impl SmeltJsText) -> bool { let key = key.as_js_str(); /*@if define_properties*/if shape.hides.is_some_and(|id| smelt_is_hidden_property(id, key)) { return false; } /*@end*/if !shape.host && !shape.regexp && !shape.error && !shape.arguments && !key.eq_str_prefix("__smelt") { return true; } smelt_is_for_in_shape_key_text(shape, &key.to_string_lossy()) }
/// [`smelt_is_for_in_shape_key`] over a key's UTF-8 text.
fn smelt_is_for_in_shape_key_text(shape: SmeltForInShape, key: &str) -> bool { !(shape.host || key.starts_with("__smelt") || (shape.regexp && matches!(key, "source" | "flags" | "lastIndex")) || (shape.error && matches!(key, "message" | "cause" | "errors" | "stack")) || (shape.arguments && key == "length")) }
/// Return whether an object key is visible to JavaScript `for...in` iteration.
fn smelt_is_for_in_object_key(object: &SmeltObject, key: &str) -> bool { /*@if define_properties*/if smelt_is_hidden_property(object.id, JsString::from(key).as_js_str()) { return false; } /*@end*/smelt_is_for_in_shape_key_text(smelt_for_in_object_shape(object), key) }
/// Return whether a record key is visible to JavaScript `for...in` iteration.
fn smelt_is_for_in_record_key<V>(record: &SmeltRecord<JsString, V>, key: impl SmeltJsText) -> bool { let key = key.as_js_str(); /*@if define_properties*/if smelt_is_hidden_property(record.id, key) { return false; } /*@end*/smelt_is_own_record_key(record, key) }
/// Return whether a record key names a property of the record, enumerable or not.
fn smelt_is_own_record_key<V>(record: &SmeltRecord<JsString, V>, key: JsStr<'_>) -> bool { if smelt_record_has_host_marker(record) { return false; } if !key.eq_str_prefix("__smelt") && !record.store.borrow().has_internal_keys() { return true; } let key = &*key.to_string_lossy(); !(key.starts_with("__smelt") || (record.has_text_key("__smelt_regexp") && matches!(key, "source" | "flags" | "lastIndex")) || (record.has_text_key("__smelt_error") && matches!(key, "message" | "cause" | "errors" | "stack")) || (record.has_text_key("__smelt_arguments") && key == "length")) }
//~ `for...in` walks the PROTOTYPE CHAIN; `Object.keys` does not. The two
//~ therefore cannot share one key list. Inherited members live behind the
//~ `__smelt_proto:` prefix, which the own-key filters above exclude — right
//~ for `Object.keys`, wrong for `for...in`. remeda's `isEmptyish` reads
//~ exactly that difference: it uses `for (const _ in data) return false`, so
//~ `Object.create(Object.create({ a: 123 }))` must report a key even though
//~ it has no OWN key.
//~
//~ Own keys come first and shadow an inherited member of the same name,
//~ matching JavaScript's enumeration order and its shadowing rule.
//~
//~ Every `__smelt_proto:` entry here is an inherited member: the prototype
//~ itself is recorded by reference in `SMELT_OBJECT_PROTOTYPES`, keyed by
//~ object identity, so no hidden entry has to be filtered out of this walk.
/// Every key JavaScript `for...in` yields for an erased object, prototype chain included.
fn smelt_for_in_object_keys(map: &SmeltObject) -> Vec<JsString> {/*@if class_value*/ if let Some(view) = smelt_class_value_view(map) { return smelt_for_in_record_keys(&view); }/*@end*/ let mut keys = Vec::new(); let mut seen = ::std::collections::HashSet::new(); let shape = smelt_for_in_object_shape(map); for key in map.keys() { if key.eq_str_prefix("__smelt_proto:") { continue; } if smelt_is_for_in_shape_key(shape, &key) && seen.insert(key.clone()) { keys.push(key); } } for key in map.keys() { if let Some(inherited) = key.strip_str_prefix("__smelt_proto:") { let inherited = inherited.to_js_string(); if seen.insert(inherited.clone()) { keys.push(inherited); } } } keys }

/// Every key JavaScript `for...in` yields for a typed record, prototype chain included.
//~ A record's own keys are already unique (its field store replaces on
//~ insert), so only an inherited `__smelt_proto:` key can repeat one;
//~ those are rare, so they are checked against the list instead of
//~ hashing every key of every record walked (this runs per response in
//~ Hono's `#newResponse`; `hono-crud-perf-round2.md` (never committed)).
fn smelt_for_in_record_keys<V>(record: &SmeltRecord<JsString, V>) -> Vec<JsString> { let mut keys = Vec::new(); let mut has_inherited = false; for key in record.keys() { if key.eq_str_prefix("__smelt_proto:") { has_inherited = true; continue; } if smelt_is_for_in_record_key(record, &key) { keys.push(key); } } if has_inherited { for key in record.keys() { if let Some(inherited) = key.strip_str_prefix("__smelt_proto:") { if !keys.iter().any(|existing| existing.as_js_str() == inherited) { keys.push(inherited.to_js_string()); } } } } keys }

//~ Own-property enumeration over a `SmeltJsMap` backing.
//~
//~ Smelt's marker convention (`__smelt_proto:` for an `Object.create`
//~ prototype member, `__smelt_method:` for a class's prototype methods,
//~ `__smelt_class` for provenance, `__smelt_symbol:` for a symbol key)
//~ is a property of the *representation*, not of the source object, so
//~ every own-key view has to honour it. `SmeltRecord` did, through
//~ `smelt_is_for_in_record_key`; the `SmeltUnknown`-keyed `SmeltJsMap`
//~ backing did not, even though the erased-object -> `SmeltJsMap`
//~ coercion copies those keys in verbatim. `Object.keys` of an
//~ `Object.create({a: 1})` therefore reported the inherited `a`.
//~
//~ This is the `SmeltJsMap` twin of that filter: it drops the markers
//~ and turns a stored `__smelt_symbol:x` key back into the
//~ `SmeltUnknown::Symbol` value it denotes, so the callers' own
//~ string-versus-symbol split (`Object.keys` excludes symbol keys,
//~ `Object.getOwnPropertySymbols` keeps only those) works on real tags.
/// Own entries of a `SmeltJsMap` backing, with representation markers removed.
//~
//~ Drops `__smelt_proto:` / `__smelt_method:` / `__smelt_class` keys (inherited
//~ members, prototype methods and class provenance are not own properties) and
//~ restores any symbol key to its `SmeltUnknown::Symbol` tag.
fn smelt_own_js_map_entries<V: Clone>(map: &SmeltJsMap<SmeltUnknown, V>) -> Vec<(SmeltUnknown, V)> { map.iter().filter_map(|(key, value)| { let SmeltUnknown::String(text) = &key else { return Some((key, value)); }; if !text.smelt_is_internal_key() { return Some((key, value)); } let text = text.to_string(); if text.starts_with("__smelt_proto:") || text.starts_with("__smelt_method:") || text == "__smelt_class" { return None; } if let Some(symbol) = smelt_own_symbol_key_value(&text) { return Some((symbol, value)); } Some((key, value)) }).collect() }

/// Every key JavaScript `for...in` yields for a `SmeltJsMap` backing.
//~
//~ Own string keys first, then the enumerable `__smelt_proto:` members with
//~ their prefix stripped -- the same order and the same prototype-chain rule as
//~ `smelt_for_in_record_keys`. Symbol keys are never enumerated by `for...in`.
fn smelt_for_in_js_map_keys<V: Clone>(map: &SmeltJsMap<SmeltUnknown, V>) -> Vec<SmeltUnknown> { let mut keys = Vec::new(); let mut seen = ::std::collections::HashSet::new(); for (key, _) in smelt_own_js_map_entries(map) { if matches!(key, SmeltUnknown::Symbol(_)) { continue; } if let SmeltUnknown::String(text) = &key { if !seen.insert(text.to_string()) { continue; } } keys.push(key); } for key in map.keys() { let SmeltUnknown::String(text) = &key else { continue; }; if let Some(inherited) = text.to_string_lossy().strip_prefix("__smelt_proto:") { let inherited = inherited.to_owned(); if seen.insert(inherited.clone()) { keys.push(SmeltUnknown::String(inherited.as_str().into())); } } } keys }

//~ Emits the `Reflect.ownKeys` projection and the storage-key → symbol inverse.
//~
//~ `Reflect.ownKeys(o)` answers *every* own key: the string keys in JavaScript's
//~ own-key order, then the symbol keys. `Object.keys` answers only the string
//~ half, which is why the two need separate projections rather than one.
//~
//~ DYNAMIC BOUNDARY (`CLAUDE.md`): the element type is `SmeltUnknown` because
//~ `Reflect.ownKeys` is declared `(target: object) => (string | symbol)[]` in
//~ TypeScript's own lib. The list genuinely mixes two disjoint runtime kinds and
//~ consumers discriminate them at run time (`typeof key === 'string'`), so no
//~ concrete element type, generated union arm, or scoped generic can stand in:
//~ choosing `String` is what made the caller's `typeof` guard const-fold to
//~ `false` and lose the symbol keys entirely. The regression test
//~ `stdlib_boundary_tests::reflect_own_keys_keeps_symbol_keys_and_a_dynamic_key_type`
//~ pins that reasoning.
/// The symbol value a stored property key denotes, if it is a symbol key.
fn smelt_key_symbol_value(key: impl SmeltJsText) -> Option<SmeltUnknown> { let key = key.as_js_str(); if !key.eq_str_prefix("__smelt") { return None; } smelt_key_symbol_value_text(&key.to_string_lossy()) }
/// [`smelt_key_symbol_value`] over a key's UTF-8 text.
fn smelt_key_symbol_value_text(key: &str) -> Option<SmeltUnknown> { if let Some(description) = key.strip_prefix("__smelt_symbol:") { return Some(SmeltUnknown::Symbol(description.into())); } if let Some(spelling) = smelt_folded_symbol_key_spelling(key) { return Some(SmeltUnknown::Symbol(spelling.into())); } match key { "__smelt_symbol_iterator" => Some(SmeltUnknown::Symbol("Symbol.iterator".into())), "__smelt_symbol_async_iterator" => Some(SmeltUnknown::Symbol("Symbol.asyncIterator".into())), "__smelt_symbol_has_instance" => Some(SmeltUnknown::Symbol("Symbol.hasInstance".into())), "__smelt_symbol_is_concat_spreadable" => Some(SmeltUnknown::Symbol("Symbol.isConcatSpreadable".into())), "__smelt_symbol_match" => Some(SmeltUnknown::Symbol("Symbol.match".into())), "__smelt_symbol_match_all" => Some(SmeltUnknown::Symbol("Symbol.matchAll".into())), "__smelt_symbol_replace" => Some(SmeltUnknown::Symbol("Symbol.replace".into())), "__smelt_symbol_search" => Some(SmeltUnknown::Symbol("Symbol.search".into())), "__smelt_symbol_species" => Some(SmeltUnknown::Symbol("Symbol.species".into())), "__smelt_symbol_split" => Some(SmeltUnknown::Symbol("Symbol.split".into())), "__smelt_symbol_to_primitive" => Some(SmeltUnknown::Symbol("Symbol.toPrimitive".into())), "__smelt_symbol_to_string_tag" => Some(SmeltUnknown::Symbol("Symbol.toStringTag".into())), "__smelt_symbol_unscopables" => Some(SmeltUnknown::Symbol("Symbol.unscopables".into())), _ => None } }

/// `Reflect.ownKeys` over a string-keyed record: string keys, then symbol keys.
//~
//~ DYNAMIC BOUNDARY: a key is `string | symbol` in the source type of
//~ `Reflect.ownKeys`, and callers discriminate with `typeof`.
fn smelt_own_keys<V>(record: &SmeltRecord<JsString, V>) -> Vec<SmeltUnknown> { let mut strings = Vec::new(); let mut symbols = Vec::new(); for key in record.keys() { if let Some(symbol) = smelt_key_symbol_value(&key) { symbols.push(symbol); } else if smelt_is_own_record_key(record, key.as_js_str()) && !key.eq_str_prefix("__smelt_proto:") { strings.push(SmeltUnknown::String(key)); } } strings.extend(symbols); strings }

/// `Reflect.ownKeys` over an erased object: string keys, then symbol keys.
fn smelt_own_object_keys(map: &SmeltObject) -> Vec<SmeltUnknown> { /*@if construct*/if let Some(keys) = smelt_proxy_own_keys(map) { return keys; } smelt_proxy_sync(map);/*@end*//*@if class_value*/ if let Some(view) = smelt_class_value_view(map) { return smelt_own_keys(&view); }/*@end*/ let mut strings = Vec::new(); let mut symbols = Vec::new(); let shape = smelt_for_in_object_shape(map); /*@if define_properties*/let shape = SmeltForInShape { hides: None, ..shape };/*@end*/ for key in map.keys() { if let Some(symbol) = smelt_key_symbol_value(&key) { symbols.push(symbol); } else if smelt_is_for_in_shape_key(shape, &key) && !key.eq_str_prefix("__smelt_proto:") { strings.push(SmeltUnknown::String(key)); } } strings.extend(symbols); strings }

/// `Reflect.ownKeys` over a `SmeltJsMap` backing: string keys, then symbol keys.
fn smelt_own_js_map_keys<V: Clone>(map: &SmeltJsMap<SmeltUnknown, V>) -> Vec<SmeltUnknown> { let mut strings = Vec::new(); let mut symbols = Vec::new(); for (key, _) in smelt_own_js_map_entries(map) { if matches!(key, SmeltUnknown::Symbol(_)) { symbols.push(key); } else { strings.push(key); } } strings.extend(symbols); strings }

// @smelt:item-end

// @smelt:item smelt_own_property_keys when own_names & unknown
// @smelt:if class_own_names
/// The names each program class owns, in the order JavaScript lists them: as a value,
/// and as its prototype.
const SMELT_CLASS_OWN_NAMES: &[(&str, &[&str], &[&str])] = &[
// @smelt:slot class_own_names
];
/// The names the class value or class prototype `map` owns by its declaration; `None`
/// for any other object.
fn smelt_class_own_names(map: &SmeltObject) -> Option<&'static [&'static str]> {
    let row = |tag: &str| SMELT_CLASS_OWN_NAMES.iter().find(|(name, _, _)| *name == tag);
    if let Some(SmeltUnknown::String(covered)) = map.get("__smelt_class_value") { return row(covered.to_string_lossy().split(',').next()?).map(|(_, own, _)| *own); }
    row(&smelt_class_prototype_tag(map)?.to_string_lossy()).map(|(_, _, own)| *own)
}
/// Whether a class that the class value `value` extends owns the static `key`.
fn smelt_class_inherits_name(value: &SmeltUnknown, key: &str) -> bool {
    let SmeltUnknown::Object(map) = value else { return false };
    let Some(SmeltUnknown::String(covered)) = map.get("__smelt_class_value") else { return false };
    let covered = covered.to_string_lossy();
    let mut tag = covered.split(',').next().and_then(smelt_program_class);
    for _ in SMELT_CLASS_OWN_NAMES {
        let Some((_, own, _)) = tag.and_then(|tag| SMELT_CLASS_OWN_NAMES.iter().find(|(name, _, _)| *name == tag)) else { return false };
        if own.contains(&key) { return true; }
        tag = tag.and_then(smelt_program_class);
    }
    false
}
// @smelt:end
/// Every key `value` owns, enumerable or not: strings, then symbols.
//~ What an enumeration lists is known already; this adds the names the kind of the value
//~ has without listing them.
fn smelt_own_property_keys(value: &SmeltUnknown) -> Vec<SmeltUnknown> {
    let text = |key: &str| SmeltUnknown::String(key.into());
    let (hidden, listed) = match value {
        SmeltUnknown::Null | SmeltUnknown::Undefined => smelt_throw_builtin_error("TypeError", "Cannot convert undefined or null to object".to_owned()),
        SmeltUnknown::String(held) => return (0..held.len()).map(|index| text(&index.to_string())).chain([text("length")]).collect(),
        SmeltUnknown::Array(items) => {
            let mut keys = (0..items.len()).map(|index| index.to_string()).chain(items.named_keys()).collect::<Vec<_>>();
            let named = keys.iter().position(|key| smelt_canonical_array_index(key).is_none()).unwrap_or(keys.len());
            keys.insert(named, "length".to_owned());
            return keys.iter().map(|key| text(key)).collect();
        }
        SmeltUnknown::Function(function) => {
            let constructs = !matches!(smelt_function_value_property(function, "prototype"), SmeltUnknown::Undefined);
            let hidden = if constructs { vec!["length", "name", "prototype"] } else { vec!["length", "name"] };
            (hidden, smelt_function_members(function).into_iter().map(|(key, _)| smelt_key_symbol_value(&key).unwrap_or(SmeltUnknown::String(key))).collect())
        }
        SmeltUnknown::Object(map) => {
            if let Some(keys) = smelt_host_buffer_index_keys(value) { return keys.into_iter().map(SmeltUnknown::String).collect(); }
            if let Some(SmeltUnknown::String(held)) = map.get("__smelt_string").and_then(|_| map.get("value")) { return smelt_own_property_keys(&SmeltUnknown::String(held)); }
            (smelt_hidden_own_names(map), smelt_own_object_keys(map))
        }
        _ => (Vec::new(), Vec::new()),
    };
    let owns = |key: &SmeltUnknown| hidden.contains(&smelt_property_key(key).as_str());
    let (mut keys, mut symbols): (Vec<_>, Vec<_>) = (Vec::new(), Vec::new());
    for key in hidden.iter().map(|name| smelt_key_symbol_value_text(name).unwrap_or_else(|| text(name))).chain(listed.into_iter().filter(|key| !owns(key))) {
        if matches!(key, SmeltUnknown::Symbol(_)) { symbols.push(key); } else { keys.push(key); }
    }
    keys.extend(symbols);
    keys
}
/// `Reflect.ownKeys(value)`, which takes objects only.
fn smelt_reflect_own_keys(value: &SmeltUnknown) -> Vec<SmeltUnknown> {
    if !matches!(value, SmeltUnknown::Object(_) | SmeltUnknown::Array(_) | SmeltUnknown::Function(_) | SmeltUnknown::Promise(_)) { smelt_throw_builtin_error("TypeError", "Reflect.ownKeys called on non-object".to_owned()) }
    smelt_own_property_keys(value)
}
/// The names the object `map` owns that no enumeration lists, or that come before those.
fn smelt_hidden_own_names(map: &SmeltObject) -> Vec<&'static str> {
// @smelt:if class_own_names
    if let Some(names) = smelt_class_own_names(map) { return names.to_vec(); }
// @smelt:end
    if map.contains_key("__smelt_regexp") { return vec!["lastIndex"]; }
    if !map.contains_key("__smelt_error") { return Vec::new(); }
    let written = |key: &str| map.get(key).is_some_and(|held| !matches!(&held, SmeltUnknown::Undefined) && !matches!(&held, SmeltUnknown::String(said) if said.is_empty()));
    ["stack", "message", "cause"].into_iter().filter(|key| *key == "stack" || written(key)).collect()
}
/// The string keys among [`smelt_own_property_keys`].
fn smelt_own_property_names(value: &SmeltUnknown) -> Vec<JsString> { smelt_own_property_keys(value).into_iter().filter_map(|key| match key { SmeltUnknown::String(key) => Some(key), _ => None }).collect() }

// @smelt:item-end
