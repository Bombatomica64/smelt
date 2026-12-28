// The members a program gives to the prototypes of built-ins
// (`Array.prototype.last = ..`), for what reads them without knowing the type of
// the receiver. Each prototype object holds its own
// (`smelt_builtin_prototype_object`). `Object.prototype` is a text wherever it is
// a value (`__smelt_proto:object`), so its members are in an object nothing else
// has.
// @smelt:item smelt_prototype_own_member when prototype_members
// The members `for..in` lists, by built-in, in the order they were added.
thread_local! { static SMELT_LISTED_PROTOTYPE_MEMBERS: ::std::cell::RefCell<Vec<(&'static str, &'static str)>> = const { ::std::cell::RefCell::new(Vec::new()) }; }

/// Give the prototype of the built-in `host` the member `name`, which `for..in`
/// lists when `listed` says so. A member that is there keeps what it was.
fn smelt_add_prototype_member(host: &'static str, name: &'static str, value: SmeltUnknown, listed: bool) -> SmeltUnknown {
    let is_new = smelt_prototype_own_member(host, name).is_none();
    if let SmeltUnknown::Object(prototype) = smelt_builtin_prototype_object(host) { prototype.insert(name.to_owned(), value.clone()); }
    if is_new && listed { SMELT_LISTED_PROTOTYPE_MEMBERS.with(|members| members.borrow_mut().push((host, name))); }
    value
}

/// Take the member `name` away from the prototype of the built-in `host`.
fn smelt_remove_prototype_member(host: &str, name: &str) -> bool {
    if let SmeltUnknown::Object(prototype) = smelt_builtin_prototype_object(host) { prototype.remove(name); }
    SMELT_LISTED_PROTOTYPE_MEMBERS.with(|members| members.borrow_mut().retain(|member| *member != (host, name)));
    true
}

/// The member the program gave the prototype of the built-in `host`.
fn smelt_prototype_own_member(host: &str, name: &str) -> Option<SmeltUnknown> {
    if name.starts_with("__smelt") { return None; }
    match smelt_builtin_prototype_object(host) { SmeltUnknown::Object(prototype) => prototype.get(name), _ => None }
}

/// The built-in whose prototype `value` has; `None` for a plain object and for
/// an instance of a class of the program.
fn smelt_prototype_host(value: &SmeltUnknown) -> Option<String> {
    Some(match value {
        SmeltUnknown::Array(_) => "Array",
        SmeltUnknown::String(text) if !text.starts_with("__smelt_proto:") => "String",
        SmeltUnknown::Number(_) => "Number",
        SmeltUnknown::Bool(_) => "Boolean",
        /*@if bigint*/SmeltUnknown::BigInt(_) => "BigInt",/*@end*/
        SmeltUnknown::Symbol(_) => "Symbol",
        SmeltUnknown::Function(_) => "Function",
        SmeltUnknown::Promise(_) => "Promise",
        SmeltUnknown::Object(object) => return smelt_reflected_marker_class(object),
        _ => return None,
    }.to_owned())
}

/// The built-ins whose prototypes a value of `host` has, `Object` left out.
fn smelt_prototype_chain(host: Option<&str>) -> Vec<String> {
    let mut chain: Vec<String> = host.filter(|host| *host != "Object").map(str::to_owned).into_iter().collect();
    match host {
        Some("EvalError" | "RangeError" | "ReferenceError" | "SyntaxError" | "TypeError" | "URIError" | "AggregateError" | "DOMException") => chain.push("Error".to_owned()),
        Some("File") => chain.push("Blob".to_owned()),
        _ => {}
    }
    chain
}

/// What `value` has by the name `field` from a member the program gave to its
/// built-in's prototype, or to `Object.prototype` when `value` is no object and
/// its built-in has no such member; `None` when it has its own, or there is none.
///
/// The read of an object asks `Object.prototype` itself, last.
fn smelt_added_member(value: &SmeltUnknown, field: &str) -> Option<SmeltUnknown> {
    let host = smelt_prototype_host(value)?;
    let own = smelt_prototype_chain(Some(&host)).iter().find_map(|host| smelt_prototype_own_member(host, field));
    let member = own.or_else(|| {
        let is_object = matches!(value, SmeltUnknown::Object(_) | SmeltUnknown::Function(_));
        let has_own = is_object || smelt_built_in_method(&host, field).is_some() || smelt_builtin_member_entry(&host, "prototype", field).is_some();
        if has_own { None } else { smelt_prototype_own_member("Object", field) }
    })?;
    if smelt_has_own_property(value, field) { return None; }
    Some(smelt_resolve_accessor(member, || value.clone()))
}

/// `keys`, what a `for..in` visits of an object, and then what the prototypes of
/// the built-ins `chain`, and that of `Object`, list.
fn smelt_listed_prototype_members<K: SmeltFromUnknown + PartialEq, L: Into<Vec<K>>, R: From<Vec<K>>>(keys: L, chain: &[String]) -> R {
    let mut keys = keys.into();
    SMELT_LISTED_PROTOTYPE_MEMBERS.with(|members| {
        let members = members.borrow();
        for of in chain.iter().map(String::as_str).chain(["Object"]) {
            for (_, name) in members.iter().filter(|(host, _)| *host == of) {
                let key = K::smelt_from_unknown(SmeltUnknown::String((*name).into()));
                if !keys.contains(&key) { keys.push(key); }
            }
        }
    });
    keys.into()
}

/// What the prototype object of the built-in `class` has by the name `field`
/// before the program gives it one: a method that takes its receiver from the
/// call.
fn smelt_built_in_method(class: &str, field: &str) -> Option<SmeltUnknown> {
    let family = match class {
        "Array" => SmeltPrototypeFamily::Array,
        "String" => SmeltPrototypeFamily::String,
        "Number" => SmeltPrototypeFamily::Number,
        _ => return None,
    };
    smelt_unbound_prototype_method(family, &SmeltUnknown::Undefined, field)
}
// @smelt:item-end
