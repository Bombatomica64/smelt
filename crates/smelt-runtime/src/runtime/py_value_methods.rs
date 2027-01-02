// The methods of a Python value of no static type (`SmeltPyValue`): `a.append(x)`,
// and what `a[k]`, `a[k] = v`, `del a[k]` and `x in a` stand for, by the name
// Python gives each (`__getitem__`).
//
// A container answers on the typed store it is, so an item put in through an
// `Any` is in the list every other name of it reads. One that the store cannot
// hold raises a `TypeError`; so does what CPython refuses, with its message.

// @smelt:item SmeltPyArguments when py_value_methods
/// The arguments of a method called on a dynamic value: the positional ones,
/// then one for each of `names`.
#[derive(Clone, Copy)]
#[allow(dead_code)]
pub struct SmeltPyArguments<'a> {
    //~ The type the method belongs to, as an error names it.
    owner: &'static str,
    method: &'a str,
    values: &'a [SmeltPyValue],
    names: &'a [&'a str],
}

/// What a method answers: `None` when the value has no such method.
type SmeltPyAnswer = Result<Option<SmeltPyValue>, Box<dyn ::std::error::Error>>;

/// The methods of a typed value held in a dynamic slot.
type SmeltPyMethods<T> = fn(&T, &SmeltPyArguments<'_>) -> SmeltPyAnswer;

#[allow(dead_code)]
impl<'a> SmeltPyArguments<'a> {
    //~ `value.method()`.
    fn bare(value: &SmeltPyValue, method: &'a str) -> Self { Self { owner: value.type_name(), method, values: &[], names: &[] } }
    //~ How many arguments are positional.
    const fn positional(&self) -> usize { self.values.len() - self.names.len() }
    //~ The argument at `index`, or the one called `name`.
    fn at(&self, index: usize, name: &str) -> Option<&'a SmeltPyValue> {
        let named = || self.names.iter().position(|given| *given == name).and_then(|found| self.values.get(self.positional() + found));
        if index < self.positional() { self.values.get(index) } else { named() }
    }
    //~ The argument at `index`; `None` for one not given, and for a `None`.
    fn given(&self, index: usize, name: &str) -> Option<&'a SmeltPyValue> { self.at(index, name).filter(|value| !matches!(value, SmeltPyValue::None)) }
    //~ The one argument of a method that takes one.
    fn only(&self) -> Result<&'a SmeltPyValue, Box<dyn ::std::error::Error>> {
        self.takes(1, 1)?;
        Ok(&self.values[0])
    }
    //~ Checks the arguments of a method that the program writes.
    fn bound(&self, shape: &SmeltPyCallShape) -> Result<(), Box<dyn ::std::error::Error>> {
        //~ The instance is the first.
        smelt_py_bind_arguments(shape, &SmeltPyInt::from(self.positional() + 1), &self.names.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>().into())
    }
    //~ The argument at `index` or called `name`, at the type a method of the
    //~ program declares, or what stands for one not given: `None`, where that is
    //~ the parameter's default.
    fn read<T: SmeltPyTyped>(&self, index: usize, name: &str) -> Result<T, Box<dyn ::std::error::Error>> { smelt_py_value_read(self.at(index, name).unwrap_or(&SmeltPyValue::None)) }
    //~ The same of a parameter with another default, which the method puts in the
    //~ place of one not given.
    fn defaulted<T: SmeltPyTyped>(&self, index: usize, name: &str) -> Result<Option<T>, Box<dyn ::std::error::Error>> { self.at(index, name).map_or(Ok(None), |value| smelt_py_value_read(value).map(Some)) }
    //~ The arguments from the one at `first` that are given by position, for a `*args`.
    fn rest<T: SmeltPyTyped>(&self, first: usize) -> Result<T, Box<dyn ::std::error::Error>> { smelt_py_value_read(&smelt_py_tuple_value(self.values[..self.positional()].get(first..).unwrap_or_default().to_vec())) }
    // @smelt:if record
    //~ The arguments whose names `shape` does not have, for a `**kwargs`.
    fn others<T: SmeltPyTyped>(&self, shape: &SmeltPyCallShape) -> Result<T, Box<dyn ::std::error::Error>> {
        let others: SmeltRecord<String, SmeltPyValue> = SmeltRecord::new();
        let has = |name: &str| shape.parameters.iter().skip(shape.positional_only).any(|(parameter, _)| *parameter == name);
        for (name, value) in self.names.iter().zip(&self.values[self.positional()..]).filter(|(name, _)| !has(name)) { others.insert((*name).to_owned(), value.clone()); }
        smelt_py_value_read(&others.into_py_value())
    }
    // @smelt:end
    //~ Raises unless between `least` and `most` arguments are given, all by
    //~ position: a method of a builtin type names no parameter, but for those
    //~ that [`Self::takes_named`] checks.
    fn takes(&self, least: usize, most: usize) -> Result<(), Box<dyn ::std::error::Error>> {
        let (owner, method, count) = (self.owner, self.method, self.values.len());
        if !self.names.is_empty() { return Err(smelt_py_type_error(&format!("{owner}.{method}() takes no keyword arguments"))); }
        if (least..=most).contains(&count) { return Ok(()); }
        let bound = if count < least { least } else { most };
        let plural = if bound == 1 { "" } else { "s" };
        Err(smelt_py_type_error(&match (least, most) {
            (_, 0) => format!("{owner}.{method}() takes no arguments ({count} given)"),
            (1, 1) => format!("{owner}.{method}() takes exactly one argument ({count} given)"),
            _ if least == most => format!("{method} expected {least} argument{plural}, got {count}"),
            _ if count < least => format!("{method} expected at least {least} argument{plural}, got {count}"),
            _ => format!("{method} expected at most {most} argument{plural}, got {count}"),
        }))
    }
    //~ The same of a method whose `parameters` have names, each with whether it
    //~ may be left out. A call passes the first `unnamed` by position only, and
    //~ none after the first `by_position` so.
    fn takes_named(&self, parameters: &[(&'static str, bool)], unnamed: usize, by_position: usize) -> Result<(), Box<dyn ::std::error::Error>> {
        let (method, count, positional) = (self.method, self.values.len(), self.positional());
        let plural = |count: usize| if count == 1 { "" } else { "s" };
        if count > parameters.len() {
            let kind = if positional == 0 { "keyword " } else { "" };
            return Err(smelt_py_type_error(&format!("{method}() takes at most {} {kind}argument{} ({count} given)", parameters.len(), plural(parameters.len()))));
        }
        if positional > by_position { return Err(smelt_py_type_error(&format!("{method}() takes no positional arguments"))); }
        if positional < unnamed { return Err(smelt_py_type_error(&format!("{method}() takes at least {unnamed} positional argument{} ({positional} given)", plural(unnamed)))); }
        for (place, (name, _)) in parameters.iter().enumerate().filter(|(_, (_, optional))| !optional) {
            if self.at(place, name).is_none() { return Err(smelt_py_type_error(&format!("{method}() missing required argument '{name}' (pos {})", place + 1))); }
        }
        for name in self.names {
            match parameters.iter().skip(unnamed).position(|(parameter, _)| parameter == name).map(|found| found + unnamed) {
                Some(place) if place < positional => return Err(smelt_py_type_error(&format!("argument for {method}() given by name ('{name}') and position ({})", place + 1))),
                Some(_) => {}
                None => {
                    let suggestion = smelt_py_suggested_name(name, &parameters[unnamed..]).map(|parameter| format!(". Did you mean '{parameter}'?")).unwrap_or_default();
                    return Err(smelt_py_type_error(&format!("{method}() got an unexpected keyword argument '{name}'{suggestion}")));
                }
            }
        }
        Ok(())
    }
}

/// The type that has the method `method` of a `type_name`: a mapping of
/// `collections` takes most of its own from `dict`.
fn smelt_py_method_owner(type_name: &'static str, method: &str) -> &'static str {
    match (type_name, method) {
        ("Counter", "copy" | "update") | ("defaultdict", "copy") => type_name,
        ("Counter" | "defaultdict", _) | ("OrderedDict", "get") => "dict",
        _ => type_name,
    }
}

/// `value.method(..)` of a dynamic value.
#[allow(dead_code)]
#[inline]
fn smelt_py_call_method(value: &SmeltPyValue, method: &str, values: &[SmeltPyValue], names: &[&str]) -> Result<SmeltPyValue, Box<dyn ::std::error::Error>> {
    //~ The reads of an item that is there ask for nothing else.
    if let (SmeltPyValue::Object(object), [key], []) = (value, values, names)
        && (method == "__getitem__" || method == "get" && object.type_name() == "dict")
        && let Some(item) = object.object_item(key)
    {
        return Ok(item);
    }
    smelt_py_call_named(value, method, values, names)
}

/// The call of `method`, found by its name.
fn smelt_py_call_named(value: &SmeltPyValue, method: &str, values: &[SmeltPyValue], names: &[&str]) -> Result<SmeltPyValue, Box<dyn ::std::error::Error>> {
    let call = SmeltPyArguments { owner: smelt_py_method_owner(value.type_name(), method), method, values, names };
    // @smelt:if py_format
    if let ("__format__", [SmeltPyValue::Str(spec)]) = (method, values) {
        let written = match value { SmeltPyValue::Object(object) => object.object_method(&call)?, _ => None };
        return written.map_or_else(|| smelt_py_value_format(value, spec).map(SmeltPyTyped::into_py_value), Ok);
    }
    // @smelt:end
    // @smelt:if py_int_enum
    //~ A `str` takes the text of a member, and a member answers the methods of its text.
    if matches!(value, SmeltPyValue::Str(_)) && values.iter().any(|given| given.member_value().is_some()) {
        let texts = values.iter().map(|given| given.member_value().unwrap_or_else(|| given.clone())).collect::<Vec<_>>();
        return smelt_py_call_method(value, method, &texts, names);
    }
    if let SmeltPyValue::Object(object) = value && let Some(text) = value.member_value() && object.object_method(&call)?.is_none() {
        return smelt_py_call_method(&text, method, values, names);
    }
    // @smelt:end
    let answer = match value {
        SmeltPyValue::Str(text) => smelt_py_text_method(text, &call)?,
        SmeltPyValue::Object(object) => match object.object_method(&call)? {
            None if value.is_builtin(SmeltPyBuiltin::Tuple) => smelt_py_tuple_method(value, &call)?,
            None if value.is_builtin(SmeltPyBuiltin::Dict) => smelt_py_dict_view(value, &call)?,
            answer => answer,
        },
        // @smelt:if py_held_call
        SmeltPyValue::Callable(function) if method == "__call__" => Some(function.called(values, names)?),
        // @smelt:else
//=         SmeltPyValue::Callable(function) if method == "__call__" => Some((function.call)(values.to_vec())?),
        // @smelt:end
        _ if method == "__round__" => smelt_py_rounded(value, &call)?,
        _ => None,
    };
    if answer.is_none() && method == "__reversed__" && !matches!(value.parts(), Some(SmeltPyParts::Set(_))) && let Ok(items) = smelt_py_iterated(value) {
        return Ok(SmeltList::from(items.into_iter().rev().collect::<Vec<_>>()).into_py_value());
    }
    answer.map_or_else(|| Err(smelt_py_no_method(value, method)), Ok)
}

/// `round(value)` or `round(value, digits)` of a number.
fn smelt_py_rounded(value: &SmeltPyValue, call: &SmeltPyArguments<'_>) -> SmeltPyAnswer {
    //~ `CPython` clamps the digits that no number has.
    let digits = match call.values.first() {
        None | Some(SmeltPyValue::None) => None,
        Some(digits) => Some(if let Some(SmeltPyNumber::Int(digits)) = SmeltPyNumber::of(digits) { digits.to_i64_saturating() } else { smelt_py_count(digits)? }),
    };
    Ok(match (SmeltPyNumber::of(value), digits) {
        (Some(SmeltPyNumber::Int(int)), digits) => Some(SmeltPyValue::Int(smelt_py_round_int(&int, digits.unwrap_or(0)))),
        (Some(SmeltPyNumber::Float(float)), Some(digits)) => Some(SmeltPyValue::Float(smelt_py_round_float(float, digits))),
        (Some(SmeltPyNumber::Float(float)), None) => Some(SmeltPyValue::Int(smelt_py_round_float_to_int(float)?)),
        (None, _) => None,
    })
}

/// The error of a value without `method`.
fn smelt_py_no_method(value: &SmeltPyValue, method: &str) -> Box<dyn ::std::error::Error> {
    let name = smelt_py_operand_name(value);
    let no_attribute = |attribute: &str, why: &str| SmeltPyException::new(&["AttributeError", "Exception", "BaseException"], vec![SmeltPyException::arg(&format!("'{name}' object has no attribute '{attribute}'{why}"))]).into_error();
    if let Some(attribute) = method.strip_prefix("__smelt_store_") {
        return no_attribute(attribute, " and no __dict__ for setting new attributes");
    }
    match method {
        "__getitem__" => smelt_py_type_error(&format!("'{name}' object is not subscriptable")),
        "__setitem__" => smelt_py_type_error(&format!("'{name}' object does not support item assignment")),
        "__delitem__" => smelt_py_type_error(&if matches!(value, SmeltPyValue::Str(_)) || name == "tuple" { format!("'{name}' object doesn't support item deletion") } else { format!("'{name}' object does not support item deletion") }),
        "__reversed__" => smelt_py_type_error(&format!("'{name}' object is not reversible")),
        "__round__" => smelt_py_type_error(&format!("type {name} doesn't define __round__ method")),
        "__call__" => smelt_py_type_error(&format!("'{name}' object is not callable")),
        "__contains__" => smelt_py_type_error(&format!("argument of type '{name}' is not a container or iterable")),
        _ => no_attribute(method.strip_prefix("__smelt_read_").unwrap_or(method), ""),
    }
}

/// `item in value` of an object that says what is in it by its `__iter__` alone: its
/// items up to the first one that is `item`.
fn smelt_py_walk_contains(value: &SmeltPyValue, item: &SmeltPyValue) -> Result<bool, Box<dyn ::std::error::Error>> {
    let SmeltPyValue::Object(object) = value else { return Ok(false) };
    let Some(iterator) = object.object_method(&SmeltPyArguments::bare(value, "__iter__"))? else { return Err(smelt_py_no_method(value, "__contains__")) };
    loop {
        match smelt_py_call_method(&iterator, "__next__", &[], &[]) {
            Ok(found) if found == *item => return Ok(true),
            Ok(_) => {}
            Err(error) if SmeltPyException::from_error(&*error).caught_by(&["StopIteration"], false) => return Ok(false),
            Err(error) => return Err(error),
        }
    }
}

/// `item in value` of a dynamic value.
#[allow(dead_code)]
fn smelt_py_contains(value: &SmeltPyValue, item: &SmeltPyValue) -> Result<bool, Box<dyn ::std::error::Error>> {
    // @smelt:if py_int_enum
    if let Some(text) = smelt_py_member_text(value) { return smelt_py_contains(&SmeltPyValue::Str(text), item); }
    // @smelt:end
    if let SmeltPyValue::Str(text) = value {
        // @smelt:if py_int_enum
        if let Some(part) = smelt_py_member_text(item) { return Ok(text.contains(part.as_str())); }
        // @smelt:end
        return match item {
            SmeltPyValue::Str(part) => Ok(text.contains(part.as_str())),
            _ => Err(smelt_py_type_error(&format!("'in <string>' requires string as left operand, not {}", item.type_name()))),
        };
    }
    let call = SmeltPyArguments { owner: value.type_name(), method: "__contains__", values: ::std::slice::from_ref(item), names: &[] };
    let answer = match value { SmeltPyValue::Object(object) => object.object_method(&call)?, _ => None };
    if let Some(answer) = answer {
        return smelt_py_truth(&answer);
    }
    match value.parts() {
        Some(SmeltPyParts::Dict(entries)) => Ok(entries.iter().any(|(key, _)| key == item)),
        Some(_) => Ok(smelt_py_iterated(value)?.contains(item)),
        None if matches!(value, SmeltPyValue::Object(_)) => smelt_py_walk_contains(value, item),
        None => Err(smelt_py_no_method(value, "__contains__")),
    }
}

/// The machine integer that indexes a sequence.
fn smelt_py_position(key: &SmeltPyValue, sequence: &str) -> Result<i64, Box<dyn ::std::error::Error>> {
    match SmeltPyNumber::of(key) {
        Some(SmeltPyNumber::Int(int)) => int.to_size(),
        _ => Err(smelt_py_type_error(&if sequence == "string" {
            format!("string indices must be integers, not '{}'", key.type_name())
        } else {
            format!("{sequence} indices must be integers or slices, not {}", key.type_name())
        })),
    }
}

/// The place of `index` in a sequence of `len` items, from its end when
/// negative.
fn smelt_py_place(index: i64, len: usize) -> Option<usize> {
    let from_end = if index < 0 { index.saturating_add(i64::try_from(len).unwrap_or(i64::MAX)) } else { index };
    usize::try_from(from_end).ok().filter(|place| *place < len)
}

/// A bound of a part of a sequence. `CPython` clamps one past a machine word.
fn smelt_py_clamped(bound: &SmeltPyValue, taken: &str) -> Result<i64, Box<dyn ::std::error::Error>> {
    let index = smelt_py_converted(bound, [SmeltPyMeasure::Index; 2]).transpose()?;
    match SmeltPyNumber::of(index.as_ref().unwrap_or(bound)) {
        Some(SmeltPyNumber::Int(int)) => Ok(int.to_i64_saturating()),
        _ => Err(smelt_py_type_error(&format!("slice indices must be {taken} or have an __index__ method"))),
    }
}

/// A bound of a slice of a typed sequence, which is not `None`.
#[allow(dead_code)]
fn smelt_py_slice_bound(bound: &SmeltPyValue) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> { smelt_py_clamped(bound, "integers or None").map(SmeltPyInt::from) }

/// A width or a number of times.
fn smelt_py_count(value: &SmeltPyValue) -> Result<i64, Box<dyn ::std::error::Error>> {
    match SmeltPyNumber::of(value) {
        Some(SmeltPyNumber::Int(int)) => int.to_size().map_err(|_error| smelt_py_overflow_error("Python int too large to convert to C ssize_t")),
        _ => Err(smelt_py_type_error(&format!("'{}' object cannot be interpreted as an integer", smelt_py_operand_name(value)))),
    }
}

/// The bounds of a slice (`[start, stop, step]`, `None` for one left out).
fn smelt_py_bounds(bounds: &[SmeltPyValue]) -> Result<[Option<i64>; 3], Box<dyn ::std::error::Error>> {
    let bound = |index: usize| match bounds.get(index) {
        None | Some(SmeltPyValue::None) => Ok(None),
        Some(value) => smelt_py_clamped(value, "integers or None").map(Some),
    };
    Ok([bound(0)?, bound(1)?, bound(2)?])
}

/// The places a slice takes from a sequence of `len` items.
fn smelt_py_places(bounds: &[SmeltPyValue], len: usize) -> Result<Vec<usize>, Box<dyn ::std::error::Error>> {
    let [from, to, step] = smelt_py_bounds(bounds)?;
    smelt_py_slice_positions(len, from, to, step.unwrap_or(1))
}

/// `items[key]`, or the items a slice of three bounds takes, made into a
/// sequence by `made`.
fn smelt_py_sequence_item(items: &[SmeltPyValue], call: &SmeltPyArguments<'_>, sequence: &str, made: impl FnOnce(Vec<SmeltPyValue>) -> SmeltPyValue) -> Result<SmeltPyValue, Box<dyn ::std::error::Error>> {
    if let [key] = call.values {
        let place = smelt_py_place(smelt_py_position(key, sequence)?, items.len());
        return place.and_then(|place| items.get(place).cloned()).ok_or_else(|| smelt_py_index_error(&format!("{sequence} index out of range")));
    }
    Ok(made(smelt_py_places(call.values, items.len())?.into_iter().filter_map(|place| items.get(place).cloned()).collect()))
}

/// `value` as an item of the typed container `name`.
fn smelt_py_stored_item<T: SmeltPyTyped>(value: &SmeltPyValue, name: &str) -> Result<T, Box<dyn ::std::error::Error>> {
    T::from_py_value(value).ok_or_else(|| /*@if py_wide*/if matches!(name, "list" | "dict" | "set") { SmeltPyMisfit.into() } else { /*@end*/smelt_py_type_error(&format!("this {name} is typed and cannot hold the new item, a '{}'", value.type_name()))/*@if py_wide*/ }/*@end*/)
}
// @smelt:if py_wide

/// The refusal of a typed store: the container goes on with dynamic values.
//~ Raised before anything is stored that storing it again would change.
#[derive(Debug)]
struct SmeltPyMisfit;
impl ::std::fmt::Display for SmeltPyMisfit { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { formatter.write_str("the value is not of the declared type") } }
impl ::std::error::Error for SmeltPyMisfit {}
#[allow(dead_code)]
impl SmeltPyValue {
    fn answered(&self, call: &SmeltPyArguments<'_>) -> SmeltPyAnswer { match self { Self::Object(object) => object.object_method(call), _ => Ok(None) } }
    fn changed_in_place(&self, op: SmeltPyArithmetic, right: &Self) -> Option<Result<bool, Box<dyn ::std::error::Error>>> { match self { Self::Object(object) => object.change_in_place(op, right), _ => None } }
}
// @smelt:end

/// The number of items of `items` equal to `item`, or the place of the first
/// from `start` to `stop`.
fn smelt_py_first_place(items: &[SmeltPyValue], call: &SmeltPyArguments<'_>, missing: &str) -> Result<usize, Box<dyn ::std::error::Error>> {
    call.takes(1, 3)?;
    let len = i64::try_from(items.len()).unwrap_or(i64::MAX);
    let bound = |index: usize, default: i64| call.values.get(index).map_or(Ok(default), |value| smelt_py_clamped(value, "integers")).map(|at| usize::try_from(if at < 0 { at.saturating_add(len).max(0) } else { at.min(len) }).unwrap_or(0));
    let (start, stop) = (bound(1, 0)?, bound(2, len)?);
    let item = call.values.first().unwrap_or(&SmeltPyValue::None);
    items.iter().enumerate().skip(start).take(stop.saturating_sub(start)).find(|(_, held)| *held == item).map(|(place, _)| place).ok_or_else(|| smelt_py_value_error(missing))
}

// @smelt:if smelt_list
/// The item of a list at the place `key`, if that is one.
fn smelt_py_list_entry<T: SmeltPyTyped>(list: &SmeltList<T>, key: &SmeltPyValue) -> Option<SmeltPyValue> {
    let SmeltPyValue::Int(SmeltPyInt::Small(index)) = key else { return None };
    let items = list.borrow();
    items.get(smelt_py_place(*index, items.len())?).cloned().map(SmeltPyTyped::into_py_value)
}

#[allow(clippy::too_many_lines, reason = "one arm per method of `list`")]
fn smelt_py_list_method<T: SmeltPyTyped>(list: &SmeltList<T>, call: &SmeltPyArguments<'_>) -> SmeltPyAnswer {
    let shown = || list.borrow().iter().cloned().map(SmeltPyTyped::into_py_value).collect::<Vec<_>>();
    let find = |item: &SmeltPyValue| { let items = shown(); items.iter().position(|held| held == item) };
    Ok(Some(match call.method {
        "__getitem__" if call.values.len() == 1 => {
            let index = smelt_py_position(&call.values[0], "list")?;
            let items = list.borrow();
            let held = smelt_py_place(index, items.len()).and_then(|place| items.get(place).cloned());
            held.ok_or_else(|| smelt_py_index_error("list index out of range"))?.into_py_value()
        }
        "__getitem__" => {
            let places = smelt_py_places(call.values, list.borrow().len())?;
            let items = list.borrow();
            let taken = places.into_iter().filter_map(|place| items.get(place).cloned()).collect::<Vec<T>>();
            SmeltList::from(taken).into_py_value()
        }
        "__setitem__" if call.values.len() == 4 => {
            let [from, to, step] = smelt_py_bounds(call.values)?;
            let items = smelt_py_iterated(&call.values[3])?.iter().map(|item| smelt_py_stored_item(item, "list")).collect::<Result<Vec<T>, _>>()?;
            smelt_py_slice_assign(&mut list.clone().borrow_mut(), from, to, step, items)?;
            SmeltPyValue::None
        }
        "__delitem__" if call.values.len() == 3 => {
            let places = smelt_py_places(call.values, list.borrow().len())?;
            let mut place = 0;
            list.clone().borrow_mut().retain(|_| { place += 1; !places.contains(&(place - 1)) });
            SmeltPyValue::None
        }
        "__setitem__" => {
            let index = smelt_py_position(&call.values[0], "list")?;
            let place = smelt_py_place(index, list.borrow().len()).ok_or_else(|| smelt_py_index_error("list assignment index out of range"))?;
            let item = smelt_py_stored_item(&call.values[1], "list")?;
            if let Some(slot) = list.clone().borrow_mut().get_mut(place) { *slot = item; }
            SmeltPyValue::None
        }
        "__delitem__" => {
            let index = smelt_py_position(&call.values[0], "list")?;
            let place = smelt_py_place(index, list.borrow().len()).ok_or_else(|| smelt_py_index_error("list assignment index out of range"))?;
            list.clone().borrow_mut().remove(place);
            SmeltPyValue::None
        }
        "__contains__" => SmeltPyValue::Bool(find(&call.values[0]).is_some()),
        "__len__" => SmeltPyValue::Int(SmeltPyInt::from(list.borrow().len())),
        "append" => { let item = smelt_py_stored_item(call.only()?, "list")?; list.clone().borrow_mut().push(item); SmeltPyValue::None }
        "extend" => {
            let items = smelt_py_iterated(call.only()?)?.iter().map(|item| smelt_py_stored_item(item, "list")).collect::<Result<Vec<T>, _>>()?;
            list.clone().borrow_mut().extend(items);
            SmeltPyValue::None
        }
        "insert" => {
            call.takes(2, 2)?;
            let (index, len) = (smelt_py_position(&call.values[0], "list")?, list.borrow().len());
            let item = smelt_py_stored_item(&call.values[1], "list")?;
            let place = if index < 0 { index.saturating_add(i64::try_from(len).unwrap_or(i64::MAX)).max(0) } else { index };
            list.clone().borrow_mut().insert(usize::try_from(place).unwrap_or(len).min(len), item);
            SmeltPyValue::None
        }
        "remove" => {
            let place = find(call.only()?).ok_or_else(|| smelt_py_value_error("list.remove(x): x not in list"))?;
            list.clone().borrow_mut().remove(place);
            SmeltPyValue::None
        }
        "pop" => {
            call.takes(0, 1)?;
            let index = call.values.first().map_or(Ok(-1), |index| smelt_py_position(index, "list"))?;
            let len = list.borrow().len();
            if len == 0 { return Err(smelt_py_index_error("pop from empty list")); }
            let place = smelt_py_place(index, len).ok_or_else(|| smelt_py_index_error("pop index out of range"))?;
            let item = list.clone().borrow_mut().remove(place);
            item.into_py_value()
        }
        "clear" => { call.takes(0, 0)?; list.clone().borrow_mut().clear(); SmeltPyValue::None }
        "reverse" => { call.takes(0, 0)?; list.clone().borrow_mut().reverse(); SmeltPyValue::None }
        "copy" => { call.takes(0, 0)?; let items = list.borrow().clone(); SmeltList::from(items).into_py_value() }
        "index" => SmeltPyValue::Int(SmeltPyInt::from(smelt_py_first_place(&shown(), call, "list.index(x): x not in list")?)),
        "count" => { let item = call.only()?; SmeltPyValue::Int(SmeltPyInt::from(shown().iter().filter(|held| *held == item).count())) }
        "sort" => {
            call.takes_named(&[("key", true), ("reverse", true)], 0, 0)?;
            let keys = call.given(0, "key");
            let reverse = call.at(1, "reverse").is_some_and(SmeltPyValue::truthy);
            smelt_py_sort_held(&list.clone(), |items| smelt_py_sort_items(items, keys, reverse))?;
            SmeltPyValue::None
        }
        _ => return Ok(None),
    }))
}

/// Puts `items` in the order of the values, or of what `key` answers for each.
fn smelt_py_sort_items<T: SmeltPyTyped>(items: &mut Vec<T>, key: Option<&SmeltPyValue>, reverse: bool) -> Result<(), Box<dyn ::std::error::Error>> {
    let mut keys = items.iter().map(|item| {
        let value = item.clone().into_py_value();
        match key { None => Ok(value), Some(key) => smelt_py_call_value(key, vec![value]) }
    }).collect::<Result<Vec<_>, _>>()?.into_iter();
    smelt_py_try_sort_by_key(items, reverse, |_| keys.next().unwrap_or(SmeltPyValue::None), |left, right| left.smelt_order(SmeltPyOrder::Lt, right))
}
// @smelt:end

// @smelt:if py_wide
/// `sorted(value, reverse=reverse)`.
fn smelt_py_sorted(value: &SmeltPyValue, reverse: bool) -> Result<SmeltPyValue, Box<dyn ::std::error::Error>> {
    let mut items = smelt_py_iterated(value)?;
    smelt_py_sort_items(&mut items, None, reverse)?;
    Ok(SmeltList::from(items).into_py_value())
}
// @smelt:end

/// `function(..)` of a dynamic value.
#[allow(dead_code)]
fn smelt_py_call_value(function: &SmeltPyValue, values: Vec<SmeltPyValue>) -> Result<SmeltPyValue, Box<dyn ::std::error::Error>> {
    match function {
        SmeltPyValue::Callable(function) => (function.call)(values),
        _ => Err(smelt_py_type_error(&format!("'{}' object is not callable", smelt_py_operand_name(function)))),
    }
}

fn smelt_py_tuple_method(tuple: &SmeltPyValue, call: &SmeltPyArguments<'_>) -> SmeltPyAnswer {
    let Some(SmeltPyParts::Tuple(items)) = tuple.parts() else { return Ok(None) };
    Ok(Some(match call.method {
        "__getitem__" => smelt_py_sequence_item(&items, call, "tuple", smelt_py_tuple_value)?,
        "index" => SmeltPyValue::Int(SmeltPyInt::from(smelt_py_first_place(&items, call, "tuple.index(x): x not in tuple")?)),
        "count" => { let item = call.only()?; SmeltPyValue::Int(SmeltPyInt::from(items.iter().filter(|held| *held == item).count())) }
        _ => return Ok(None),
    }))
}

/// The dictionaries a dynamic value can hold, by the operations of one.
trait SmeltPyMapping<K, V> {
    fn read(&self, key: &K) -> Option<V>;
    fn put(&self, key: K, value: V);
    fn take(&self, key: &K) -> Option<V>;
    fn entries(&self) -> Vec<(K, V)>;
    fn entry_count(&self) -> usize;
    fn remove_all(&self);
}
// @smelt:if record
impl<K: SmeltPyTyped + Eq + ::std::hash::Hash + SmeltPropertyKey, V: SmeltPyTyped> SmeltPyMapping<K, V> for SmeltRecord<K, V> {
    fn read(&self, key: &K) -> Option<V> { self.get(key) }
    fn put(&self, key: K, value: V) { self.insert(key, value); }
    fn take(&self, key: &K) -> Option<V> { self.remove(key) }
    fn entries(&self) -> Vec<(K, V)> { self.iter().collect() }
    fn entry_count(&self) -> usize { self.len() }
    fn remove_all(&self) { self.clear(); }
}
// @smelt:end
// @smelt:if js_keyed
impl<K: SmeltPyTyped + SmeltKey, V: SmeltPyTyped> SmeltPyMapping<K, V> for SmeltJsMap<K, V> {
    fn read(&self, key: &K) -> Option<V> { self.get(key) }
    fn put(&self, key: K, value: V) { self.clone().insert(key, value); }
    fn take(&self, key: &K) -> Option<V> { self.clone().remove(key) }
    fn entries(&self) -> Vec<(K, V)> { self.iter().collect() }
    fn entry_count(&self) -> usize { self.len() }
    fn remove_all(&self) { self.clone().clear(); }
}
// @smelt:end
// @smelt:if py_collections
//~ The three mappings of `collections` are one shared `SmeltPyKeyed` each.
type SmeltPyShared<K, V> = ::std::rc::Rc<::std::cell::RefCell<SmeltPyKeyed<K, V>>>;
impl<K: SmeltPyTyped + SmeltKey, V: SmeltPyTyped> SmeltPyMapping<K, V> for SmeltPyShared<K, V> {
    fn read(&self, key: &K) -> Option<V> { self.borrow().get(key).cloned() }
    fn put(&self, key: K, value: V) { self.borrow_mut().insert(key, value); }
    fn take(&self, key: &K) -> Option<V> { self.borrow_mut().shift_remove(key) }
    fn entries(&self) -> Vec<(K, V)> { self.borrow().iter().map(|(key, value)| (key.clone(), value.clone())).collect() }
    fn entry_count(&self) -> usize { self.borrow().len() }
    fn remove_all(&self) { self.borrow_mut().clear(); }
}
//~ Through its own operations, which count the changes a loop asks for.
impl<K: SmeltPyTyped + SmeltKey, V: SmeltPyTyped> SmeltPyMapping<K, V> for SmeltPyOrderedDict<K, V> {
    fn read(&self, key: &K) -> Option<V> { self.get(key) }
    fn put(&self, key: K, value: V) { self.set(key, value); }
    fn take(&self, key: &K) -> Option<V> { self.change(|store| store.shift_remove(key)) }
    fn entries(&self) -> Vec<(K, V)> { self.items().into_vec() }
    fn entry_count(&self) -> usize { self.store.borrow().len() }
    fn remove_all(&self) { self.clear(); }
}
// @smelt:end

/// The entries that `dict.update(source)` puts in.
fn smelt_py_update_entries(source: &SmeltPyValue) -> Result<Vec<(SmeltPyValue, SmeltPyValue)>, Box<dyn ::std::error::Error>> {
    if let Some(SmeltPyParts::Dict(entries)) = source.parts() { return Ok(entries); }
    smelt_py_iterated(source)?.iter().enumerate().map(|(place, pair)| {
        let items = smelt_py_iterated(pair).map_err(|_error| smelt_py_type_error("object is not iterable"))?;
        <[SmeltPyValue; 2]>::try_from(items).map(Into::into).map_err(|items| smelt_py_value_error(&format!("dictionary update sequence element #{place} has length {}; 2 is required", items.len())))
    }).collect()
}

/// `d.keys()`, `d.values()` or `d.items()`: the dictionary, read when the view
/// is asked.
#[derive(Clone)]
struct SmeltPyDictView(::std::rc::Rc<SmeltPyViewedValue>);

struct SmeltPyViewedValue {
    dict: SmeltPyValue,
    viewed: SmeltPyViewed,
    //~ The view it is, which may be held at its own type as well.
    id: ::std::rc::Rc<()>,
}

impl SmeltPyDictView {
    fn of(dict: SmeltPyValue, viewed: SmeltPyViewed, id: ::std::rc::Rc<()>) -> SmeltPyValue { Self(::std::rc::Rc::new(SmeltPyViewedValue { dict, viewed, id })).into_value() }
    fn name(&self) -> &'static str { self.0.viewed.class_name(self.0.dict.type_name() == "OrderedDict") }
    fn items(&self) -> Vec<SmeltPyValue> {
        let Some(SmeltPyParts::Dict(entries)) = self.0.dict.parts() else { return Vec::new() };
        entries.into_iter().map(|(key, value)| self.shown(key, || value)).collect()
    }
    //~ What the view shows of the entry of `key`.
    fn shown(&self, key: SmeltPyValue, value: impl FnOnce() -> SmeltPyValue) -> SmeltPyValue {
        match self.0.viewed { SmeltPyViewed::Keys => key, SmeltPyViewed::Values => value(), SmeltPyViewed::Items => smelt_py_tuple_value(vec![key, value()]) }
    }
    fn into_value(self) -> SmeltPyValue {
        SmeltPyValue::container(SmeltPyContainer {
            name: self.name(),
            value: self,
            parts: |view| SmeltPyParts::View(view.0.viewed, view.items()),
            shown: Some(|view| format!("{}({})", view.name(), SmeltPyParts::View(view.0.viewed, view.items()).repr())),
            identity: |view| Some(::std::rc::Rc::as_ptr(&view.0.id).addr()),
            change: None,
            methods: Some(smelt_py_view_method),
            item: None,
            // @smelt:if py_wide
            wide: None,
            // @smelt:end
        })
    }
}

/// The view that the method `call` of the dictionary `dict` makes.
fn smelt_py_dict_view(dict: &SmeltPyValue, call: &SmeltPyArguments<'_>) -> SmeltPyAnswer {
    let viewed = match call.method {
        "keys" => SmeltPyViewed::Keys,
        "values" => SmeltPyViewed::Values,
        "items" => SmeltPyViewed::Items,
        _ => return Ok(None),
    };
    call.takes(0, 0)?;
    Ok(Some(SmeltPyDictView::of(dict.clone(), viewed, ::std::rc::Rc::new(()))))
}

/// The methods of a view: the keys and the items are asked as a set is.
fn smelt_py_view_method(view: &SmeltPyDictView, call: &SmeltPyArguments<'_>) -> SmeltPyAnswer {
    let SmeltPyViewedValue { dict, viewed, .. } = &*view.0;
    Ok(match (call.method, viewed) {
        ("__len__", _) => Some(SmeltPyValue::Int(smelt_py_len(dict)?)),
        ("__contains__", SmeltPyViewed::Keys) => Some(SmeltPyValue::Bool(smelt_py_contains(dict, &call.values[0])?)),
        ("isdisjoint", SmeltPyViewed::Keys | SmeltPyViewed::Items) => {
            let (own, other) = (view.items(), smelt_py_iterated(call.only()?)?);
            Some(SmeltPyValue::Bool(!other.iter().any(|item| own.contains(item))))
        }
        _ => None,
    })
}
// @smelt:if py_range_object

/// The methods of a `range`, which looks for a number without a walk.
fn smelt_py_range_method(range: &SmeltPyRangeObject, call: &SmeltPyArguments<'_>) -> SmeltPyAnswer {
    //~ A whole `float` is the `int` it equals.
    let sought = |value: &SmeltPyValue| <SmeltPyInt as SmeltPyTyped>::from_py_key(value);
    Ok(Some(match call.method {
        "__len__" => SmeltPyValue::Int(range.smelt_len()?),
        "__getitem__" => if let [key] = call.values {
            SmeltPyValue::Int(range.get(smelt_py_position(key, "range")?)?)
        } else {
            let [from, to, step] = smelt_py_bounds(call.values)?;
            range.slice(from, to, step)?.into_py_value()
        },
        "__contains__" => SmeltPyValue::Bool(sought(&call.values[0]).is_some_and(|number| range.contains(&number))),
        "count" => SmeltPyValue::Int(sought(call.only()?).map_or(SmeltPyInt::Small(0), |number| range.count(&number))),
        "index" => {
            let given = call.only()?;
            let number = sought(given).ok_or_else(|| smelt_py_value_error("sequence.index(x): x not in sequence"))?;
            SmeltPyValue::Int(range.index(&number)?)
        }
        _ => return Ok(None),
    }))
}
// @smelt:end

/// The value of a dictionary under `key`.
fn smelt_py_dict_entry<K: SmeltPyTyped, V: SmeltPyTyped, D: SmeltPyMapping<K, V>>(dict: &D, key: &SmeltPyValue) -> Option<SmeltPyValue> {
    key.as_key::<K>("a dict key").and_then(|key| dict.read(&key)).map(SmeltPyTyped::into_py_value)
}

/// The method of a dictionary, which reads a missing key with `missing` and is
/// copied by `copy`.
fn smelt_py_dict_method<K: SmeltPyTyped, V: SmeltPyTyped, D: SmeltPyMapping<K, V>>(dict: &D, call: &SmeltPyArguments<'_>, missing: impl FnOnce(&SmeltPyValue) -> Option<Result<SmeltPyValue, Box<dyn ::std::error::Error>>>, copy: impl FnOnce() -> SmeltPyValue) -> SmeltPyAnswer {
    let read = |key: &SmeltPyValue| smelt_py_dict_entry(dict, key);
    let take = |key: &SmeltPyValue| key.as_key::<K>("a dict key").and_then(|key| dict.take(&key)).map(SmeltPyTyped::into_py_value);
    let put = |key: &SmeltPyValue, value: &SmeltPyValue| -> Result<(), Box<dyn ::std::error::Error>> {
        //~ A key that is there keeps its place and its own value.
        let key = key.as_key::<K>("a dict key").map_or_else(|| smelt_py_stored_item(key, "dict"), Ok)?;
        dict.put(key, smelt_py_stored_item(value, "dict")?);
        Ok(())
    };
    //~ An `OrderedDict` names the parameters that a `dict` does not.
    let optional_second = || if call.owner == "OrderedDict" { call.takes_named(&[("key", false), ("default", true)], 0, 2) } else { call.takes(1, 2) };
    Ok(Some(match call.method {
        "__getitem__" => {
            let key = &call.values[0];
            match read(key) {
                Some(value) => value,
                None => missing(key).unwrap_or_else(|| Err(smelt_py_key_error(key)))?,
            }
        }
        "__setitem__" => { put(&call.values[0], &call.values[1])?; SmeltPyValue::None }
        "__delitem__" => { take(&call.values[0]).ok_or_else(|| smelt_py_key_error(&call.values[0]))?; SmeltPyValue::None }
        "__contains__" => SmeltPyValue::Bool(read(&call.values[0]).is_some()),
        "__len__" => SmeltPyValue::Int(SmeltPyInt::from(dict.entry_count())),
        "get" => { call.takes(1, 2)?; read(&call.values[0]).or_else(|| call.values.get(1).cloned()).unwrap_or(SmeltPyValue::None) }
        "pop" => {
            optional_second()?;
            take(&call.values[0]).or_else(|| call.at(1, "default").cloned()).ok_or_else(|| smelt_py_key_error(&call.values[0]))?
        }
        "popitem" => {
            call.takes(0, 0)?;
            let Some((key, value)) = dict.entries().pop() else {
                return Err(smelt_py_key_error(&"popitem(): dictionary is empty".to_owned()));
            };
            dict.take(&key);
            smelt_py_tuple_value(vec![key.into_py_value(), value.into_py_value()])
        }
        "setdefault" => {
            optional_second()?;
            if let Some(value) = read(&call.values[0]) { return Ok(Some(value)); }
            let value = call.at(1, "default").cloned().unwrap_or(SmeltPyValue::None);
            put(&call.values[0], &value)?;
            value
        }
        "update" => {
            let positional = call.positional();
            if positional > 1 {
                return Err(smelt_py_type_error(&if call.owner == "OrderedDict" { format!("update() takes at most 1 positional argument ({positional} given)") } else { format!("update expected at most 1 argument, got {positional}") }));
            }
            if let Some(source) = call.values.first().filter(|_| call.positional() > 0) {
                for (key, value) in smelt_py_update_entries(source)? { put(&key, &value)?; }
            }
            for (name, value) in call.names.iter().zip(call.values.iter().skip(call.positional())) { put(&SmeltPyValue::Str((*name).to_owned()), value)?; }
            SmeltPyValue::None
        }
        "clear" => { call.takes(0, 0)?; dict.remove_all(); SmeltPyValue::None }
        "copy" => { call.takes(0, 0)?; copy() }
        _ => return Ok(None),
    }))
}

// @smelt:if py_collections
/// The methods of a `Counter`: `update` counts, and a missing key is read as 0.
fn smelt_py_counter_method<K: SmeltPyTyped + SmeltKey>(counter: &SmeltPyCounter<K>, call: &SmeltPyArguments<'_>) -> SmeltPyAnswer {
    //~ `Counter` writes these two in Python.
    match call.method {
        "update" => call.bound(&SmeltPyCallShape { callee: "Counter.update", parameters: &[("self", false), ("iterable", true)], positional_only: 2, positional: 2, takes_items: false, takes_names: true, is_plain_class: false })?,
        "copy" => call.bound(&SmeltPyCallShape { callee: "Counter.copy", parameters: &[("self", false)], positional_only: 0, positional: 1, takes_items: false, takes_names: false, is_plain_class: false })?,
        _ => {}
    }
    if call.method != "update" { return smelt_py_dict_method(&counter.store, call, |_| Some(Ok(SmeltPyValue::Int(SmeltPyInt::Small(0)))), || counter.copy().into_py_value()); }
    let (items, named) = call.values.split_at(call.positional());
    let mut counts = match items.first() {
        None | Some(SmeltPyValue::None) => Vec::new(),
        Some(source) => match source.parts() {
            Some(SmeltPyParts::Dict(entries)) => entries,
            _ => smelt_py_iterated(source)?.into_iter().map(|item| (item, SmeltPyValue::Int(SmeltPyInt::Small(1)))).collect(),
        },
    };
    counts.extend(call.names.iter().map(|name| SmeltPyValue::Str((*name).to_owned())).zip(named.iter().cloned()));
    for (key, count) in counts {
        let key: K = key.as_key("a dict key").map_or_else(|| smelt_py_stored_item(&key, "Counter"), Ok)?;
        let held = counter.store.borrow().get(&key).cloned().unwrap_or(SmeltPyInt::Small(0));
        let total = smelt_py_arithmetic(SmeltPyArithmetic::Add, &count, &SmeltPyValue::Int(held))?;
        counter.store.borrow_mut().insert(key, smelt_py_stored_item(&total, "Counter")?);
    }
    Ok(Some(SmeltPyValue::None))
}
// @smelt:end

/// The sets a dynamic value can hold, by the operations of one.
trait SmeltPyMembers<T>: Clone {
    fn holds(&self, member: &T) -> bool;
    fn put(&self, member: T);
    fn take(&self, member: &T) -> bool;
    fn members(&self) -> Vec<T>;
    fn member_count(&self) -> usize;
    fn of(members: Vec<T>) -> Self;
}
// @smelt:if prim_set
impl<T: SmeltPyTyped + Eq + ::std::hash::Hash> SmeltPyMembers<T> for SmeltPrimSet<T> {
    fn holds(&self, member: &T) -> bool { self.contains(member) }
    fn put(&self, member: T) { self.clone().insert(member); }
    fn take(&self, member: &T) -> bool { self.clone().remove(member) }
    fn members(&self) -> Vec<T> { self.iter().collect() }
    fn member_count(&self) -> usize { self.len() }
    fn of(members: Vec<T>) -> Self { members.into_iter().collect() }
}
// @smelt:end
// @smelt:if js_keyed
impl<T: SmeltPyTyped + SmeltKey> SmeltPyMembers<T> for SmeltJsSet<T> {
    fn holds(&self, member: &T) -> bool { self.contains(member) }
    fn put(&self, member: T) { self.clone().insert(member); }
    fn take(&self, member: &T) -> bool { self.clone().remove(member) }
    fn members(&self) -> Vec<T> { self.iter().collect() }
    fn member_count(&self) -> usize { self.len() }
    fn of(members: Vec<T>) -> Self { members.into_iter().collect() }
}
// @smelt:end

fn smelt_py_set_method<T: SmeltPyTyped, S: SmeltPyMembers<T> + SmeltPyTyped>(set: &S, call: &SmeltPyArguments<'_>) -> SmeltPyAnswer {
    let shown = || set.members().into_iter().map(SmeltPyTyped::into_py_value).collect::<Vec<_>>();
    let held = |item: &SmeltPyValue| item.as_member::<T>().filter(|member| set.holds(member));
    //~ What the arguments hold, one after the other.
    let others = || call.takes(0, usize::MAX).and_then(|()| call.values.iter().map(smelt_py_iterated).collect::<Result<Vec<_>, _>>());
    let made = |members: Vec<SmeltPyValue>| members.into_iter().inspect(|member| member.check_hash("a set element")).collect::<SmeltPrimSet<SmeltPyValue>>().into_py_value();
    //~ A set of this one's own members keeps its type.
    let kept = |keep: &dyn Fn(&SmeltPyValue) -> bool| S::of(set.members().into_iter().filter(|member| keep(&member.clone().into_py_value())).collect()).into_py_value();
    Ok(Some(match call.method {
        "__contains__" => SmeltPyValue::Bool(held(&call.values[0]).is_some()),
        "__len__" => SmeltPyValue::Int(SmeltPyInt::from(set.member_count())),
        "add" => {
            let item = call.only()?;
            item.check_hash("a set element");
            if held(item).is_none() { set.put(smelt_py_stored_item(item, "set")?); }
            SmeltPyValue::None
        }
        "discard" => { if let Some(member) = held(call.only()?) { set.take(&member); } SmeltPyValue::None }
        "remove" => {
            let item = call.only()?;
            let member = held(item).ok_or_else(|| smelt_py_key_error(item))?;
            set.take(&member);
            SmeltPyValue::None
        }
        "pop" => {
            call.takes(0, 0)?;
            let Some(member) = set.members().into_iter().next() else { return Err(smelt_py_key_error(&"pop from an empty set".to_owned())) };
            set.take(&member);
            member.into_py_value()
        }
        "clear" => { call.takes(0, 0)?; for member in set.members() { set.take(&member); } SmeltPyValue::None }
        "copy" => { call.takes(0, 0)?; S::of(set.members()).into_py_value() }
        "update" => {
            let members = others()?.into_iter().flatten().filter(|item| held(item).is_none()).map(|item| smelt_py_stored_item(&item, "set")).collect::<Result<Vec<T>, _>>()?;
            for member in members { set.put(member); }
            SmeltPyValue::None
        }
        "union" => { let more = others()?; made(shown().into_iter().chain(more.into_iter().flatten()).collect()) }
        "intersection" => { let others = others()?; kept(&|member| others.iter().all(|other| other.contains(member))) }
        "difference" => { let others = others()?; kept(&|member| !others.iter().any(|other| other.contains(member))) }
        "symmetric_difference" => {
            let (own, other) = (shown(), smelt_py_iterated(call.only()?)?);
            made(own.iter().filter(|member| !other.contains(member)).chain(other.iter().filter(|member| !own.contains(member))).cloned().collect())
        }
        "intersection_update" | "difference_update" | "symmetric_difference_update" => {
            let method = call.method.trim_end_matches("_update");
            let left = smelt_py_set_method(set, &SmeltPyArguments { method, ..*call })?.map_or_else(|| Ok(Vec::new()), |left| smelt_py_iterated(&left))?;
            let more = left.iter().filter(|item| held(item).is_none()).map(|item| smelt_py_stored_item(item, "set")).collect::<Result<Vec<T>, _>>()?;
            for member in set.members() { if !left.contains(&member.clone().into_py_value()) { set.take(&member); } }
            for member in more { set.put(member); }
            SmeltPyValue::None
        }
        "issubset" => { let other = smelt_py_iterated(call.only()?)?; SmeltPyValue::Bool(shown().iter().all(|member| other.contains(member))) }
        "issuperset" => { let other = smelt_py_iterated(call.only()?)?; SmeltPyValue::Bool(other.iter().all(|item| held(item).is_some())) }
        "isdisjoint" => { let other = smelt_py_iterated(call.only()?)?; SmeltPyValue::Bool(!other.iter().any(|item| held(item).is_some())) }
        _ => return Ok(None),
    }))
}

// @smelt:if py_collections
fn smelt_py_deque_method<T: SmeltPyTyped + PartialEq>(deque: &SmeltPyDeque<T>, call: &SmeltPyArguments<'_>) -> SmeltPyAnswer {
    let shown = || deque.store.borrow().items.iter().cloned().map(SmeltPyTyped::into_py_value).collect::<Vec<_>>();
    let place = |key: &SmeltPyValue| -> Result<usize, Box<dyn ::std::error::Error>> {
        let Some(SmeltPyNumber::Int(index)) = SmeltPyNumber::of(key) else {
            return Err(smelt_py_type_error(&format!("sequence index must be integer, not '{}'", key.type_name())));
        };
        smelt_py_place(index.to_size()?, deque.store.borrow().items.len()).ok_or_else(|| smelt_py_index_error("deque index out of range"))
    };
    let new_items = |value: &SmeltPyValue| smelt_py_iterated(value)?.iter().map(|item| smelt_py_stored_item(item, "deque")).collect::<Result<Vec<T>, _>>();
    Ok(Some(match call.method {
        "__getitem__" => { let place = place(&call.values[0])?; shown().swap_remove(place) }
        "__setitem__" => {
            let (place, item) = (place(&call.values[0])?, smelt_py_stored_item(&call.values[1], "deque")?);
            if let Some(slot) = deque.store.borrow_mut().items.get_mut(place) { *slot = item; }
            SmeltPyValue::None
        }
        "__delitem__" => { let place = place(&call.values[0])?; deque.delete(place); SmeltPyValue::None }
        "__len__" => SmeltPyValue::Int(SmeltPyInt::from(deque.store.borrow().items.len())),
        // @smelt:if iterator_result
        "__iter__" => smelt_py_deque_steps(deque).into_py_value(),
        // @smelt:end
        "insert" => {
            call.takes(2, 2)?;
            deque.insert(smelt_py_position(&call.values[0], "deque")?, smelt_py_stored_item(&call.values[1], "deque")?)?;
            SmeltPyValue::None
        }
        "append" => { deque.append(smelt_py_stored_item(call.only()?, "deque")?); SmeltPyValue::None }
        "appendleft" => { deque.appendleft(smelt_py_stored_item(call.only()?, "deque")?); SmeltPyValue::None }
        "extend" => { for item in new_items(call.only()?)? { deque.append(item); } SmeltPyValue::None }
        "extendleft" => { for item in new_items(call.only()?)? { deque.appendleft(item); } SmeltPyValue::None }
        "pop" => { call.takes(0, 0)?; deque.pop()?.into_py_value() }
        "popleft" => { call.takes(0, 0)?; deque.popleft()?.into_py_value() }
        "clear" => { call.takes(0, 0)?; deque.clear(); SmeltPyValue::None }
        "reverse" => { call.takes(0, 0)?; deque.reverse(); SmeltPyValue::None }
        "copy" => { call.takes(0, 0)?; deque.copy().into_py_value() }
        "rotate" => { call.takes(0, 1)?; deque.rotate(call.values.first().map_or(Ok(1), |steps| smelt_py_position(steps, "deque"))?); SmeltPyValue::None }
        "count" => { let item = call.only()?; SmeltPyValue::Int(SmeltPyInt::from(shown().iter().filter(|held| *held == item).count())) }
        "index" => SmeltPyValue::Int(SmeltPyInt::from(smelt_py_first_place(&shown(), call, "deque.index(x): x not in deque")?)),
        "remove" => {
            let place = smelt_py_first_place(&shown(), call, "deque.remove(x): x not in deque")?;
            deque.delete(place);
            SmeltPyValue::None
        }
        _ => return Ok(None),
    }))
}
// @smelt:end

// @smelt:if py_collections
fn smelt_py_ordered_method<K: SmeltPyTyped + SmeltKey, V: SmeltPyTyped>(dict: &SmeltPyOrderedDict<K, V>, call: &SmeltPyArguments<'_>) -> SmeltPyAnswer {
    match call.method {
        // @smelt:if iterator_result
        "__iter__" => Ok(Some(smelt_py_ordered_steps(dict).into_py_value())),
        // @smelt:end
        "popitem" => {
            call.takes_named(&[("last", true)], 0, 1)?;
            let (key, value) = dict.popitem(call.at(0, "last").is_none_or(SmeltPyValue::truthy))?;
            Ok(Some(smelt_py_tuple_value(vec![key.into_py_value(), value.into_py_value()])))
        }
        "move_to_end" => {
            call.takes_named(&[("key", false), ("last", true)], 0, 2)?;
            let Some(key) = call.at(0, "key") else { return Ok(None) };
            let last = call.at(1, "last").is_none_or(SmeltPyValue::truthy);
            if key.as_key::<K>("a dict key").is_some_and(|key| dict.move_present(&key, last)) { Ok(Some(SmeltPyValue::None)) } else { Err(smelt_py_key_error(key)) }
        }
        _ => smelt_py_dict_method(dict, call, |_| None, || dict.copy().into_py_value()),
    }
}
// @smelt:end

// @smelt:if py_collections & iterator_result
/// The keys of an `OrderedDict`, one after the other, which raises once the dict
/// was changed. A loop that was given the last key is over, whatever changed since.
fn smelt_py_ordered_steps<K: SmeltPyTyped, V: SmeltPyTyped>(dict: &SmeltPyOrderedDict<K, V>) -> SmeltGenerator<K, (), ()> {
    let (dict, start, mut next, mut is_over) = (dict.clone(), dict.store.borrow().changes, 0_usize, false);
    SmeltGenerator::new(move |_command| {
        let store = dict.store.borrow();
        if is_over { return Ok(SmeltGeneratorResult::Complete(())); }
        if store.changes != start { return Err(smelt_py_runtime_error("OrderedDict mutated during iteration")); }
        next += 1;
        is_over = next >= store.len();
        Ok(store.get_index(next - 1).map_or(SmeltGeneratorResult::Complete(()), |(key, _)| SmeltGeneratorResult::Yielded(key.clone())))
    })
}

/// The items of a deque, one after the other, which raises once the deque was
/// changed.
fn smelt_py_deque_steps<T: SmeltPyTyped>(deque: &SmeltPyDeque<T>) -> SmeltGenerator<T, (), ()> {
    let (deque, start, mut next) = (deque.clone(), deque.store.borrow().changes, 0_usize);
    SmeltGenerator::new(move |_command| {
        let store = deque.store.borrow();
        if store.changes != start { return Err(smelt_py_runtime_error("deque mutated during iteration")); }
        next += 1;
        Ok(store.items.get(next - 1).cloned().map_or(SmeltGeneratorResult::Complete(()), SmeltGeneratorResult::Yielded))
    })
}
// @smelt:end

fn smelt_py_runtime_error(message: &str) -> Box<dyn ::std::error::Error> {
    SmeltPyException::new(&["RuntimeError", "Exception", "BaseException"], vec![SmeltPyException::arg(&message.to_owned())]).into_error()
}

/// The text an argument is, or a `TypeError`.
fn smelt_py_text<'a>(value: &'a SmeltPyValue, message: &dyn Fn(&str) -> String) -> Result<&'a str, Box<dyn ::std::error::Error>> {
    match value { SmeltPyValue::Str(text) => Ok(text), _ => Err(smelt_py_type_error(&message(value.type_name()))) }
}

#[allow(clippy::too_many_lines, reason = "one arm per method of `str`")]
fn smelt_py_text_method(text: &str, call: &SmeltPyArguments<'_>) -> SmeltPyAnswer {
    let method = call.method;
    let must_be_str = |found: &str| format!("must be str, not {found}");
    let bound = |index: usize, default: i64| call.values.get(index).filter(|value| !matches!(value, SmeltPyValue::None)).map_or(Ok(default), |value| smelt_py_clamped(value, "integers or None"));
    let string = |text: String| SmeltPyValue::Str(text);
    let part = |most: usize| call.takes(1, most).and_then(|()| smelt_py_text(&call.values[0], &must_be_str));
    //~ `startswith` and `endswith` take one text or a tuple of them, and look
    //~ at the part of the text between two places.
    let affix = |has: &dyn Fn(&str, &str) -> bool| -> Result<SmeltPyValue, Box<dyn ::std::error::Error>> {
        call.takes(1, 3)?;
        let part = smelt_py_str_part(text, bound(1, 0)?, bound(2, i64::MAX)?);
        let has = |affix: &str| part.is_some_and(|part| has(part, affix));
        let wrong = |found: &str| format!("{method} first arg must be str or a tuple of str, not {found}");
        let first = call.values.first().unwrap_or(&SmeltPyValue::None);
        let Some(SmeltPyParts::Tuple(affixes)) = first.parts() else { return Ok(SmeltPyValue::Bool(has(smelt_py_text(first, &wrong)?))) };
        for affix in &affixes { if has(smelt_py_text(affix, &|found| format!("tuple for {method} must only contain str, not {found}"))?) { return Ok(SmeltPyValue::Bool(true)); } }
        Ok(SmeltPyValue::Bool(false))
    };
    let every = |is: fn(char) -> bool| call.takes(0, 0).map(|()| SmeltPyValue::Bool(!text.is_empty() && text.chars().all(is)));
    Ok(Some(match method {
        "__getitem__" if call.values.len() == 1 => string(smelt_py_str_item(text, smelt_py_position(&call.values[0], "string")?)?),
        "__getitem__" => {
            let chars = text.chars().collect::<Vec<_>>();
            string(smelt_py_places(call.values, chars.len())?.into_iter().filter_map(|place| chars.get(place)).collect())
        }
        "upper" => { call.takes(0, 0)?; string(text.to_uppercase()) }
        "lower" => { call.takes(0, 0)?; string(text.to_lowercase()) }
        // @smelt:if py_case_fold
        "casefold" => { call.takes(0, 0)?; string(::caseless::default_case_fold_str(text)) }
        // @smelt:end
        "title" => { call.takes(0, 0)?; string(smelt_py_str_title(text)) }
        "capitalize" => { call.takes(0, 0)?; string(smelt_py_str_capitalize(text)) }
        "swapcase" => { call.takes(0, 0)?; string(smelt_py_str_swapcase(text)) }
        "strip" | "lstrip" | "rstrip" => {
            call.takes(0, 1)?;
            let side = match method { "lstrip" => 'l', "rstrip" => 'r', _ => 'b' };
            string(match call.given(0, "") {
                Some(chars) => smelt_py_str_strip_chars(text, smelt_py_text(chars, &|_| format!("{method} arg must be None or str"))?, side),
                None => { let start = if side == 'r' { text } else { text.trim_start_matches(smelt_py_is_space) }; (if side == 'l' { start } else { start.trim_end_matches(smelt_py_is_space) }).to_owned() }
            })
        }
        "split" | "rsplit" => {
            call.takes_named(&[("sep", true), ("maxsplit", true)], 0, 2)?;
            let limit = call.at(1, "maxsplit").map_or(Ok(-1), smelt_py_count)?;
            let pieces = match call.given(0, "sep") {
                Some(sep) => smelt_py_str_split(text, smelt_py_text(sep, &must_be_str)?, limit, method == "rsplit")?,
                None => smelt_py_str_split_whitespace(text, limit, method == "rsplit"),
            };
            SmeltList::from(pieces).into_py_value()
        }
        "splitlines" => {
            call.takes_named(&[("keepends", true)], 0, 1)?;
            SmeltList::from(smelt_py_str_splitlines(text, call.at(0, "keepends").is_some_and(SmeltPyValue::truthy))).into_py_value()
        }
        "partition" | "rpartition" => { let (before, sep, after) = smelt_py_str_partition(text, part(1)?, method == "rpartition")?; smelt_py_tuple_value(vec![string(before), string(sep), string(after)]) }
        "join" => {
            let items = smelt_py_iterated(call.only()?).map_err(|_error| smelt_py_type_error("can only join an iterable"))?;
            let texts = items.iter().enumerate().map(|(place, item)| smelt_py_text(item, &|found| format!("sequence item {place}: expected str instance, {found} found"))).collect::<Result<Vec<_>, _>>()?;
            string(texts.join(text))
        }
        "replace" => {
            call.takes_named(&[("old", true), ("new", true), ("count", true)], 2, 3)?;
            let given = |index: usize| smelt_py_text(&call.values[index], &|found| format!("replace() argument {} must be str, not {}", index + 1, if found == "NoneType" { "None" } else { found }));
            string(smelt_py_str_replace(text, given(0)?, given(1)?, call.at(2, "count").map_or(Ok(-1), smelt_py_count)?))
        }
        "startswith" => affix(&|part, affix| part.starts_with(affix))?,
        "endswith" => affix(&|part, affix| part.ends_with(affix))?,
        "find" | "rfind" => SmeltPyValue::Int(SmeltPyInt::from(smelt_py_str_find(text, part(3)?, bound(1, 0)?, bound(2, i64::MAX)?, method == "rfind"))),
        "index" | "rindex" => SmeltPyValue::Int(SmeltPyInt::from(smelt_py_str_index(text, part(3)?, bound(1, 0)?, bound(2, i64::MAX)?, method == "rindex")?)),
        "count" => SmeltPyValue::Int(SmeltPyInt::from(smelt_py_str_count(text, part(3)?, bound(1, 0)?, bound(2, i64::MAX)?))),
        "removeprefix" => string(text.strip_prefix(part(1)?).unwrap_or(text).to_owned()),
        "removesuffix" => string(text.strip_suffix(part(1)?).unwrap_or(text).to_owned()),
        "center" | "ljust" | "rjust" => {
            call.takes(1, 2)?;
            let fill = call.values.get(1).map_or(Ok(" "), |fill| smelt_py_text(fill, &|found| format!("The fill character must be a unicode character, not {found}")))?;
            string(smelt_py_str_pad(text, smelt_py_count(&call.values[0])?, fill, match method { "ljust" => 'l', "rjust" => 'r', _ => 'c' })?)
        }
        "expandtabs" => { call.takes_named(&[("tabsize", true)], 0, 1)?; string(smelt_py_str_expandtabs(text, call.at(0, "tabsize").map_or(Ok(8), smelt_py_count)?)) }
        "zfill" => string(smelt_py_str_zfill(text, smelt_py_count(call.only()?)?)),
        "isdigit" | "isdecimal" => every(|ch| ch.is_ascii_digit())?,
        "isalpha" => every(char::is_alphabetic)?,
        "isalnum" => every(char::is_alphanumeric)?,
        "isspace" => every(smelt_py_is_space)?,
        _ => return Ok(None),
    }))
}

// @smelt:if python_unpack & iterator_result
/// Whether Python can loop over `value`.
#[allow(dead_code)]
fn smelt_py_is_iterable(value: &SmeltPyValue) -> bool {
    let asked = SmeltPyArguments::bare(value, "__iter__");
    matches!(value, SmeltPyValue::Str(_)) || smelt_py_member_text(value).is_some() || value.parts().is_some() || matches!(value, SmeltPyValue::Object(object) if !matches!(object.object_method(&asked), Ok(None)))
}

/// The `N` items of `a, b = value` of a dynamic value.
#[allow(dead_code)]
fn smelt_py_unpack_value<const N: usize>(value: &SmeltPyValue) -> Result<[SmeltPyValue; N], Box<dyn ::std::error::Error>> {
    match value.type_name() {
        "list" | "tuple" | "dict" => <[SmeltPyValue; N]>::try_from(smelt_py_iterated(value)?).or_else(|items| smelt_py_unpack(&items, true)),
        _ => smelt_py_unpack_steps(&smelt_py_iterate(value).map_err(|error| if smelt_py_is_iterable(value) { error } else { smelt_py_type_error(&format!("cannot unpack non-iterable {} object", smelt_py_operand_name(value))) })?),
    }
}
// @smelt:end

/// The iterator a loop over a dynamic value takes.
//~ A list is read as it is at each step, as `CPython` reads it; a loop that
//~ changes a deque, or the size of a dict or a set, raises.
// @smelt:if iterator_result
#[allow(dead_code)]
fn smelt_py_iterate(value: &SmeltPyValue) -> Result<SmeltGenerator<SmeltPyValue, (), ()>, Box<dyn ::std::error::Error>> {
    let held = value.clone();
    let mut next = 0_usize;
    if let SmeltPyValue::Object(list) = value && list.type_name() == "list" {
        let list = ::std::rc::Rc::clone(list);
        return Ok(SmeltGenerator::new(move |_command| {
            let item = list.object_item(&SmeltPyValue::Int(SmeltPyInt::from(next)));
            next += 1;
            Ok(item.map_or(SmeltGeneratorResult::Complete(()), SmeltGeneratorResult::Yielded))
        }));
    }
    let view = value.stored_as::<SmeltPyDictView>();
    let walked = view.as_ref().map_or(value, |view| &view.0.dict).clone();
    //~ What a view shows of a key: the value is the one the key has at this step.
    let shown = move |item: SmeltPyValue| {
        let Some(view) = view.as_ref().filter(|view| !matches!(view.0.viewed, SmeltPyViewed::Keys)) else { return Ok(SmeltGeneratorResult::Yielded(item)) };
        let value = smelt_py_call_method(&view.0.dict, "__getitem__", ::std::slice::from_ref(&item), &[]).map_err(|_error| smelt_py_runtime_error("dictionary keys changed during iteration"))?;
        Ok(SmeltGeneratorResult::Yielded(view.shown(item, || value)))
    };
    if let SmeltPyValue::Object(object) = &walked && let Some(iterator) = object.object_method(&SmeltPyArguments::bare(&walked, "__iter__"))? {
        return Ok(SmeltGenerator::new(move |_command| match smelt_py_call_method(&iterator, "__next__", &[], &[]) {
            Ok(item) => shown(item),
            Err(error) if SmeltPyException::from_error(&*error).caught_by(&["StopIteration"], false) => Ok(SmeltGeneratorResult::Complete(())),
            Err(error) => Err(error),
        }));
    }
    let items = smelt_py_iterated(&walked)?;
    let changing = match walked.parts() { Some(SmeltPyParts::Set(_)) => Some("Set"), Some(SmeltPyParts::Dict(_)) => Some("dictionary"), _ => None };
    Ok(SmeltGenerator::new(move |_command| {
        if let Some(kind) = changing && smelt_py_len(&held)? != SmeltPyInt::from(items.len()) { return Err(smelt_py_runtime_error(&format!("{kind} changed size during iteration"))); }
        next += 1;
        items.get(next - 1).cloned().map_or(Ok(SmeltGeneratorResult::Complete(())), &shown)
    }))
}
// @smelt:end
// @smelt:item-end
