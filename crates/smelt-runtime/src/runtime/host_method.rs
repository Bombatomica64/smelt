// Dispatch of members read off erased host values.

// The one place that decides "own member, else synthesized host
// method". A host object such as an `AbortSignal` is a marker-bearing
// record with no stored `addEventListener` field, so the member read has
// to synthesize the method -- but only when the key is genuinely absent,
// because source code (and `vi.spyOn`) may install a real member of that
// name and JavaScript's own-property lookup wins over the prototype.
// Both the member-read emitter and `smelt_vitest_spy_on` ask this, so a
// spy resolves the same member the program would have called.
// @smelt:item smelt_body_host_method when unknown
/// The synthesized host method a member read resolves to, if the object
/// carries a host marker and has no OWN member of that name.
// @smelt:if body_host_method
//~ Emits `smelt_body_host_method`: the body readers of an erased
//~ `Request`/`Response`, resolved at run time.
//~
//~ **Dynamic boundary.** A member read whose KEY is a run-time value
//~ (`raw[key]()` with `key: keyof Body`, Hono's request body cache) has no
//~ static member to dispatch to, so it reads the member off the value's
//~ erased view, and that view is a marker-bearing record with no stored
//~ `text`/`json` field. The member has to be synthesized from the marker and
//~ the key, exactly as `smelt_headers_host_method` does for `Headers`;
//~ answering `undefined` instead made every such read call nothing and
//~ resolve `null`.
//~
//~ The live value is recovered through the origin registry, so the body read
//~ is the SAME body the program holds: it is disturbed (`bodyUsed`) and a
//~ second read fails with the spec's `TypeError`, as in Node. `text` and
//~ `json` are the readers with an erased result representation; the others
//~ keep the plain read's `undefined`.
/// The `text`/`json` body readers of an erased `Request`/`Response` record, and whether one
/// has read its body.
fn smelt_body_host_method(object: &SmeltObject, name: &str) -> Option<SmeltUnknown> { if !matches!(name, "text" | "json" | "bodyUsed") { return None; } let body = /*@if request*/if object.contains_key("__smelt_request") { <SmeltRequest as SmeltFromUnknown>::smelt_from_unknown(SmeltUnknown::Object(object.clone())).body } else /*@end*//*@if response*/if object.contains_key("__smelt_response") { <SmeltResponse as SmeltFromUnknown>::smelt_from_unknown(SmeltUnknown::Object(object.clone())).body } else /*@end*/{ return None; }; if name == "bodyUsed" { return Some(SmeltUnknown::Bool(body.body_used())); } let parse_json = name == "json"; Some(SmeltUnknown::Function(::std::rc::Rc::new(move |_args: Vec<SmeltUnknown>| { let result = body.take_bytes().and_then(|bytes| { let text = String::from_utf8_lossy(&bytes).into_owned(); if parse_json { smelt_json_parse(&text) } else { Ok(SmeltUnknown::String(text.into())) } }); Ok(SmeltUnknown::Promise(SmeltPromise::from_future(Box::pin(async move { result })))) }))) }

// @smelt:end
fn smelt_host_method(object: &SmeltObject, name: &str) -> Option<SmeltUnknown> { if !object.store.borrow().has_internal_keys() || object.contains_key(name) && !(name == "entries" && smelt_holds_pairs(object)) { return None; } /*@if timers*/if object.contains_key("__smelt_global_object") && matches!(name, "clearTimeout" | "clearInterval") { return Some(SmeltUnknown::Function(::std::rc::Rc::new(|args: Vec<SmeltUnknown>| { smelt_clear_timer_id(args.first().unwrap_or(&SmeltUnknown::Undefined)); Ok(SmeltUnknown::Undefined) }))); } /*@end*//*@if date_timezone_context*/if let Some(method) = smelt_zoned_date_method(object, name) { return Some(method); } /*@end*//*@if signals*/if (object.contains_key("__smelt_abortcontroller") || object.contains_key("__smelt_abortsignal")) && matches!(name, "abort" | "addEventListener" | "removeEventListener" | "dispatchEvent" | "throwIfAborted") { return Some(smelt_abort_method(object.clone(), name)); } /*@end*//*@if dep_regress*/if object.contains_key("__smelt_regexp") && matches!(name, "test" | "exec" | "toString") { return Some(smelt_erased_regexp_method(object.clone(), name)); } /*@end*/if smelt_holds_pairs(object) && let Some(walk) = smelt_pairs_walk(object, name) { return Some(walk); } /*@if headers*/if let Some(found) = smelt_headers_host_method(object, name) { return Some(found); } /*@end*//*@if url_search_params*/if let Some(found) = smelt_url_search_params_host_method(object, name) { return Some(found); } /*@end*//*@if form_data*/if let Some(found) = smelt_form_data_host_method(object, name) { return Some(found); } /*@end*//*@if text_encoder*/if let Some(found) = smelt_text_encoder_host_method(object, name) { return Some(found); } /*@end*//*@if text_decoder*/if let Some(found) = smelt_text_decoder_host_method(object, name) { return Some(found); } /*@end*//*@if body_host_method*/if let Some(found) = smelt_body_host_method(object, name) { return Some(found); } /*@end*/None }

/// Whether `object` is an erased `Headers`, `URLSearchParams` or `FormData`, which keeps its
/// pairs in a field `entries` that is no member of it.
fn smelt_holds_pairs(object: &SmeltObject) -> bool {
    ["__smelt_headers", "__smelt_urlsearchparams", "__smelt_formdata"].into_iter().any(|marker| object.contains_key(marker)) && matches!(object.get("entries"), Some(SmeltUnknown::Array(_)))
}

/// What gives the name and the value of the pair at a position of the `Headers`,
/// `URLSearchParams` or `FormData` that `object` is.
//~ A walk reads one pair at a time: it sees what is added and deleted on the way.
fn smelt_pair_reader(object: &SmeltObject) -> Option<::std::rc::Rc<dyn Fn(usize) -> Option<[SmeltUnknown; 2]>>> {
// @smelt:if headers
    if object.contains_key("__smelt_headers") {
        let headers = <SmeltHeaders as SmeltFromUnknown>::smelt_from_unknown(SmeltUnknown::Object(object.clone()));
        return Some(::std::rc::Rc::new(move |at| headers.pair_at(at).map(|(name, value)| [SmeltUnknown::String(name.into()), SmeltUnknown::String(value.into())])));
    }
// @smelt:end
// @smelt:if url_search_params
    if object.contains_key("__smelt_urlsearchparams") {
        let params = <SmeltUrlSearchParams as SmeltFromUnknown>::smelt_from_unknown(SmeltUnknown::Object(object.clone()));
        return Some(::std::rc::Rc::new(move |at| params.pair_at(at).map(|(name, value)| [SmeltUnknown::String(name.into()), SmeltUnknown::String(value.into())])));
    }
// @smelt:end
// @smelt:if form_data
    if object.contains_key("__smelt_formdata") {
        let form = <SmeltFormData as SmeltFromUnknown>::smelt_from_unknown(SmeltUnknown::Object(object.clone()));
        return Some(::std::rc::Rc::new(move |at| form.pair_at(at).map(|(name, value)| [SmeltUnknown::String(name.into()), value.into_smelt_unknown()])));
    }
// @smelt:end
    None
}
/// The member `name` that walks the pairs of `object`, which [`smelt_holds_pairs`].
fn smelt_pairs_walk(object: &SmeltObject, name: &str) -> Option<SmeltUnknown> {
    let part = match name { "keys" => Some(0), "values" => Some(1), "entries" | "__smelt_symbol_iterator" | "forEach" => None, _ => return None };
    let pair_at = smelt_pair_reader(object)?;
    if name == "forEach" {
        let object = object.clone();
        return Some(SmeltUnknown::Function(::std::rc::Rc::new(move |args: Vec<SmeltUnknown>| {
            let callback = smelt_erased_callback(args.first());
            let mut at = 0;
            while let Some([name, value]) = pair_at(at) {
                callback(vec![value, name, SmeltUnknown::Object(object.clone())])?;
                at += 1;
            }
            Ok(SmeltUnknown::Undefined)
        })));
    }
    Some(SmeltUnknown::Function(::std::rc::Rc::new(move |_args: Vec<SmeltUnknown>| {
        let pair_at = pair_at.clone();
        let mut next = 0..;
        Ok(smelt_erased_live_iterator(move || {
            let pair = pair_at(next.next()?)?;
            Some(match part { Some(index) => pair[index].clone(), None => SmeltUnknown::Array(Vec::from(pair).into()) })
        }))
    })))
}

//~ A `Map` or a `Set` is one object, so its walk sees what is added and removed on the
//~ way. A live view asks the typed container, whose positions outlive a deletion. The
//~ array of any other closes the gap a deletion leaves: the walk goes on after the last
//~ item it gave that is still there.
/// The walk of the `Map` or `Set` that `value` is: from a position, the next item and the
/// position it is at. A `Map` gives `[key, value]` pairs.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn smelt_collection_steps(value: &SmeltUnknown) -> Option<impl FnMut(usize) -> Option<(usize, SmeltUnknown)> + 'static + use<>> {
    let SmeltUnknown::Object(object) = value else { return None };
    let (map, store) = [("__smelt_map", true), ("__smelt_set", false)].into_iter().find_map(|(marker, map)| match object.get(marker) { Some(SmeltUnknown::Array(store)) => Some((map, store)), _ => None })?;
    /*@if live_containers*/let view = object.clone();/*@end*/
    let mut given: Vec<SmeltUnknown> = Vec::new();
    Some(move |from: usize| {
// @smelt:if live_containers
        if let Some(step) = smelt_live_container_call(&view, "next", vec![SmeltUnknown::Number(f64::from(u32::try_from(from).unwrap_or(u32::MAX)))]) {
            let SmeltUnknown::Array(step) = step else { return None };
            return match (step.get(0), step.get(1)) { (Some(SmeltUnknown::Number(at)), Some(item)) => Some((at as usize, item)), _ => None };
        }
// @smelt:end
        let key_of = |item: &SmeltUnknown| match item { SmeltUnknown::Array(entry) if map => entry.get(0).unwrap_or(SmeltUnknown::Undefined), item => item.clone() };
        let mut at = 0;
        while let Some(last) = given.last() {
            if let Some(held) = (0..from.min(store.len())).rev().find(|at| store.get(*at).is_some_and(|item| key_of(&item).same_key(last))) { at = held.saturating_add(1); break; }
            given.pop();
        }
        let item = store.get(at)?;
        given.push(key_of(&item));
        Some((at, item))
    })
}
/// The iterator of a `Map` or a `Set`, each item as `shown` gives it.
fn smelt_erased_collection_iterator(value: &SmeltUnknown, shown: impl Fn(SmeltUnknown) -> SmeltUnknown + 'static) -> SmeltUnknown {
    let mut steps = smelt_collection_steps(value);
    let mut from = 0_usize;
    smelt_erased_live_iterator(move || { let (at, item) = steps.as_mut()?(from)?; from = at.saturating_add(1); Some(shown(item)) })
}

//~ An erased iterator: `next()` steps `step` until it answers `None`, then
//~ stays done; `[Symbol.iterator]()` answers the iterator itself (through a
//~ weak handle, so the object is no reference cycle). `next` and the marker
//~ are hidden, as they live on the iterator prototype in JavaScript, so the
//~ iterator stringifies as `{}`. It is the erased twin of a typed collection
//~ iterator (`smelt_live_iterator`) erased through `IntoSmeltUnknown`.
/// A live, single-pass erased iterator over `step`.
fn smelt_erased_live_iterator(step: impl FnMut() -> Option<SmeltUnknown> + 'static) -> SmeltUnknown {
    let step = ::std::rc::Rc::new(::std::cell::RefCell::new(step));
    let done = ::std::rc::Rc::new(::std::cell::Cell::new(false));
    let object = SmeltObject::new(Vec::from([("__smelt_method:__smelt_generator".to_owned(), SmeltUnknown::Bool(false))]));
    object.insert("__smelt_method:next", SmeltUnknown::Function(::std::rc::Rc::new(move |_args: Vec<SmeltUnknown>| {
        let value = if done.get() { None } else { (step.borrow_mut())() };
        if value.is_none() { done.set(true); }
        Ok(SmeltUnknown::Object(SmeltObject::new(Vec::from([("value".to_owned(), value.clone().unwrap_or(SmeltUnknown::Undefined)), ("done".to_owned(), SmeltUnknown::Bool(value.is_none()))]))))
    })));
    let itself = object.downgrade();
    object.insert("__smelt_symbol_iterator", SmeltUnknown::Function(::std::rc::Rc::new(move |_args: Vec<SmeltUnknown>| Ok(itself.upgrade().map_or(SmeltUnknown::Undefined, SmeltUnknown::Object)))));
    SmeltUnknown::Object(object)
}
// @smelt:item-end
