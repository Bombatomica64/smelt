// Runtime support for reading a JavaScript builtin's members as values.
//
// `Array.prototype.slice` is a property read, not a call: JavaScript answers it
// with a function object, and code stores that object, probes it with `typeof`,
// reads its `length`, and eventually invokes it through `.call`/`.apply`. The
// generated runtime therefore needs three things, all emitted here:
//
// * a value for `<Builtin>.prototype` — an interned marker record, so the
//   member read has somewhere to land and `Array.prototype === Array.prototype`
//   holds;
// * one interned callable per modeled static function, carrying its JavaScript
//   `length` and a stable identity. A prototype method is the function an erased
//   value of the family answers (`smelt_unbound_prototype_method`);
// * a dispatcher that applies the static function to its arguments.
//
// A member Smelt cannot run is absent and reads as `undefined` rather than
// becoming a callable that lies.

// Emit the `(class, member, arity)` table and its lookup.
// @smelt:item SMELT_BUILTIN_MEMBERS when unknown
/// Every modeled static function of a builtin: `(class, member, length, key)`.
const SMELT_BUILTIN_MEMBERS: [(&str, &str, f64, &'static str); 11] = [("Array", "isArray", 1.0, "Array.isArray"), ("Math", "random", 0.0, "Math.random"), ("Math", "abs", 1.0, "Math.abs"), ("Math", "floor", 1.0, "Math.floor"), ("Math", "ceil", 1.0, "Math.ceil"), ("Math", "round", 1.0, "Math.round"), ("Math", "trunc", 1.0, "Math.trunc"), ("Math", "sign", 1.0, "Math.sign"), ("Math", "sqrt", 1.0, "Math.sqrt"), ("Math", "max", 2.0, "Math.max"), ("Math", "min", 2.0, "Math.min")];
/// Look one modeled static function up, returning its `length` and dispatch key.
fn smelt_builtin_member_entry(class: &str, member: &str) -> Option<(f64, &'static str)> { SMELT_BUILTIN_MEMBERS.into_iter().find(|(entry_class, entry_member, _, _)| *entry_class == class && *entry_member == member).map(|(_, _, length, key)| (length, key)) }

//~ Emit the interned `<Builtin>.prototype` marker record.
/// The interned value of `<Builtin>.prototype`.
//~
//~ JavaScript has exactly one prototype object per builtin, so the record is
//~ cached by class name: `Array.prototype === Array.prototype` holds, and a
//~ member read off it resolves through the modeled-member registry. The record
//~ carries only the marker, so it never enumerates as data.
thread_local! { static SMELT_BUILTIN_PROTOTYPES: ::std::cell::RefCell<::std::collections::HashMap<String, SmeltUnknown>> = ::std::cell::RefCell::new(::std::collections::HashMap::new()); }
//~ It is also the prototype `Object.getPrototypeOf` reflects for an instance of
//~ the class (`smelt_reflected_prototype`), so `Object.getPrototypeOf(new
//~ Date()) === Date.prototype`; its own prototype is its base class's
//~ (`TypeError.prototype` -> `Error.prototype`, `File.prototype` ->
//~ `Blob.prototype`) or `Object.prototype`, recorded in the one link table.
fn smelt_builtin_prototype_object(class: &str) -> SmeltUnknown {
    if let Some(found) = SMELT_BUILTIN_PROTOTYPES.with(|cache| cache.borrow().get(class).cloned()) { return found; }
    let prototype = SmeltObject::new(Vec::from([("__smelt_builtin_prototype".to_owned(), SmeltUnknown::String(class.into()))]));
    let value = SmeltUnknown::Object(prototype.clone());
    SMELT_BUILTIN_PROTOTYPES.with(|cache| { cache.borrow_mut().insert(class.to_owned(), value.clone()); });
    let base = match class { "EvalError" | "RangeError" | "ReferenceError" | "SyntaxError" | "TypeError" | "URIError" | "AggregateError" | "DOMException" => smelt_builtin_prototype_object("Error"), "File" => smelt_builtin_prototype_object("Blob"), _ => SmeltUnknown::String("__smelt_proto:object".into()) };
    smelt_register_object_prototype(&prototype, base);
    value
}

/// The method `field` of the prototype of `class`: the one its values answer.
fn smelt_builtin_prototype_method(class: &str, field: &str) -> Option<SmeltUnknown> {
    let family = match class { "Array" => SmeltPrototypeFamily::Array, "String" => SmeltPrototypeFamily::String, "Number" => SmeltPrototypeFamily::Number, _ => return None };
    smelt_unbound_prototype_method(family, &SmeltUnknown::Undefined, field)
}

/// Read a modeled static function off a builtin, or `None` when it is not modeled.
//~
//~ The callable is interned per member so two reads are the same function
//~ value, carries the member's JavaScript `length` and name (its property
//~ key, `Math.max` is `"max"`), and gets the member's key
//~ as its identity — the same treatment `Object.prototype`'s members get.
thread_local! { static SMELT_BUILTIN_MEMBER_VALUES: ::std::cell::RefCell<::std::collections::HashMap<&'static str, SmeltUnknown>> = ::std::cell::RefCell::new(::std::collections::HashMap::new()); }
fn smelt_builtin_member_value(class: &str, member: &str) -> Option<SmeltUnknown> {
    let (length, key) = smelt_builtin_member_entry(class, member)?;
    Some(SMELT_BUILTIN_MEMBER_VALUES.with(|values| values.borrow_mut().entry(key).or_insert_with(|| { let function: ::std::rc::Rc<dyn Fn(Vec<SmeltUnknown>) -> Result<SmeltUnknown, Box<dyn std::error::Error>>> = ::std::rc::Rc::new(move |args: Vec<SmeltUnknown>| smelt_builtin_member_apply(key, args)); smelt_link_function_identity_key(&function, smelt_method_identity(key).named(member)); smelt_register_function_length(&function, length); SmeltUnknown::Function(function) }).clone()))
}

//~ Emit the member dispatcher.
/// Apply one modeled static function to its arguments.
//~
//~ Every arm is keyed by the table's dispatch key, so adding a function is a table
//~ entry plus its arm and nothing else.
fn smelt_builtin_member_apply(key: &str, args: Vec<SmeltUnknown>) -> Result<SmeltUnknown, Box<dyn ::std::error::Error>> {
    let receiver = args.first().map_or(SmeltUnknown::Undefined, Clone::clone);
    Ok(match key {
        "Array.isArray" => SmeltUnknown::Bool(matches!(receiver, SmeltUnknown::Array(_))),
        //~ `Math` statics: no receiver, so `receiver` is the first argument. Each
        //~ argument goes through JS `ToNumber` (`smelt_unknown_to_number`).
        //~ `Math.random` draws from std's per-instance randomly keyed `RandomState`
        //~ rather than the `rand` crate, so the erased runtime (always emitted)
        //~ does not pull a dependency into every generated crate.
        "Math.random" => { use ::std::hash::BuildHasher; let bits = ::std::collections::hash_map::RandomState::new().hash_one(0_u64); SmeltUnknown::Number((bits >> 11) as f64 / (1_u64 << 53) as f64) }
        "Math.abs" => SmeltUnknown::Number(smelt_unknown_to_number(&receiver).abs()),
        "Math.floor" => SmeltUnknown::Number(smelt_unknown_to_number(&receiver).floor()),
        "Math.ceil" => SmeltUnknown::Number(smelt_unknown_to_number(&receiver).ceil()),
        "Math.round" => SmeltUnknown::Number((smelt_unknown_to_number(&receiver) + 0.5).floor()),
        "Math.trunc" => SmeltUnknown::Number(smelt_unknown_to_number(&receiver).trunc()),
        "Math.sign" => { let value = smelt_unknown_to_number(&receiver); SmeltUnknown::Number(if value.is_nan() || value == 0.0 { value } else { value.signum() }) }
        "Math.sqrt" => SmeltUnknown::Number(smelt_unknown_to_number(&receiver).sqrt()),
        "Math.max" | "Math.min" => { let is_max = key == "Math.max"; let mut result = if is_max { f64::NEG_INFINITY } else { f64::INFINITY }; for argument in &args { let value = smelt_unknown_to_number(argument); if value.is_nan() { result = f64::NAN; break; } if (is_max && value > result) || (!is_max && value < result) { result = value; } } SmeltUnknown::Number(result) }
        _ => SmeltUnknown::Undefined,
    })
}

// @smelt:item-end
