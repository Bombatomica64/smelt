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
    fn only(&self, type_name: &str) -> Result<&'a SmeltPyValue, Box<dyn ::std::error::Error>> {
        self.takes(1, 1, type_name)?;
        self.values.first().ok_or_else(|| smelt_py_type_error(&format!("{type_name}.{}() takes exactly one argument (0 given)", self.method)))
    }
    //~ The argument at `index` or called `name`, at the type a method of the
    //~ program declares.
    fn required<T: SmeltPyTyped>(&self, index: usize, name: &str) -> Result<T, Box<dyn ::std::error::Error>> {
        let value = self.at(index, name).ok_or_else(|| smelt_py_type_error(&format!("{}() missing 1 required positional argument: '{name}'", self.method)))?;
        smelt_py_value_read(value)
    }
    //~ The same of a parameter with a default, `None` when it is not given.
    fn optional<T: SmeltPyTyped>(&self, index: usize, name: &str) -> Result<Option<T>, Box<dyn ::std::error::Error>> { self.at(index, name).map_or(Ok(None), smelt_py_value_read) }
    //~ Raises when a method of `class` that takes `count` arguments gets more.
    fn counted(&self, count: usize, class: &str) -> Result<(), Box<dyn ::std::error::Error>> {
        if self.values.len() <= count { return Ok(()); }
        let plural = if count == 0 { "" } else { "s" };
        Err(smelt_py_type_error(&format!("{class}.{}() takes {} positional argument{plural} but {} were given", self.method, count + 1, self.values.len() + 1)))
    }
    //~ Raises unless between `least` and `most` arguments are given.
    fn takes(&self, least: usize, most: usize, type_name: &str) -> Result<(), Box<dyn ::std::error::Error>> {
        let count = self.values.len();
        if (least..=most).contains(&count) { return Ok(()); }
        let (method, plural) = (self.method, if (if count < least { least } else { most }) == 1 { "" } else { "s" });
        Err(smelt_py_type_error(&match (least, most) {
            (_, 0) => format!("{type_name}.{method}() takes no arguments ({count} given)"),
            (1, 1) => format!("{type_name}.{method}() takes exactly one argument ({count} given)"),
            _ if count < least => format!("{method} expected at least {least} argument{plural}, got {count}"),
            _ => format!("{method} expected at most {most} argument{plural}, got {count}"),
        }))
    }
}

/// `value.method(..)` of a dynamic value.
#[allow(dead_code)]
fn smelt_py_call_method(value: &SmeltPyValue, method: &str, values: &[SmeltPyValue], names: &[&str]) -> Result<SmeltPyValue, Box<dyn ::std::error::Error>> {
    let call = SmeltPyArguments { method, values, names };
    let answer = match value {
        SmeltPyValue::Str(text) => smelt_py_text_method(text, &call)?,
        SmeltPyValue::Object(object) => match object.object_method(&call)? {
            None if value.type_name() == "tuple" => smelt_py_tuple_method(value, &call)?,
            answer => answer,
        },
        _ => None,
    };
    answer.map_or_else(|| Err(smelt_py_no_method(value, method)), Ok)
}

/// The error of a value without `method`.
fn smelt_py_no_method(value: &SmeltPyValue, method: &str) -> Box<dyn ::std::error::Error> {
    let name = smelt_py_operand_name(value);
    match method {
        "__getitem__" => smelt_py_type_error(&format!("'{name}' object is not subscriptable")),
        "__setitem__" => smelt_py_type_error(&format!("'{name}' object does not support item assignment")),
        "__delitem__" => smelt_py_type_error(&if matches!(value, SmeltPyValue::Str(_)) || name == "tuple" { format!("'{name}' object doesn't support item deletion") } else { format!("'{name}' object does not support item deletion") }),
        "__contains__" => smelt_py_type_error(&format!("argument of type '{name}' is not a container or iterable")),
        _ => SmeltPyException::new(&["AttributeError", "Exception", "BaseException"], vec![SmeltPyException::arg(&format!("'{name}' object has no attribute '{method}'"))]).into_error(),
    }
}

/// `item in value` of a dynamic value.
#[allow(dead_code)]
fn smelt_py_contains(value: &SmeltPyValue, item: &SmeltPyValue) -> Result<bool, Box<dyn ::std::error::Error>> {
    if let SmeltPyValue::Str(text) = value {
        return match item {
            SmeltPyValue::Str(part) => Ok(text.contains(part.as_str())),
            _ => Err(smelt_py_type_error(&format!("'in <string>' requires string as left operand, not {}", item.type_name()))),
        };
    }
    let call = SmeltPyArguments { method: "__contains__", values: ::std::slice::from_ref(item), names: &[] };
    let answer = match value { SmeltPyValue::Object(object) => object.object_method(&call)?, _ => None };
    if let Some(answer) = answer {
        return Ok(answer.truthy());
    }
    match value.parts() {
        Some(SmeltPyParts::Dict(entries)) => Ok(entries.iter().any(|(key, _)| key == item)),
        Some(_) => Ok(smelt_py_iterated(value)?.contains(item)),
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

/// The bounds of a slice (`[start, stop, step]`, `None` for one left out).
fn smelt_py_bounds(bounds: &[SmeltPyValue]) -> Result<[Option<i64>; 3], Box<dyn ::std::error::Error>> {
    let bound = |index: usize| match bounds.get(index) {
        None | Some(SmeltPyValue::None) => Ok(None),
        Some(value) => match SmeltPyNumber::of(value) {
            Some(SmeltPyNumber::Int(int)) => int.to_size().map(Some),
            _ => Err(smelt_py_type_error("slice indices must be integers or None or have an __index__ method")),
        },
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
    call.takes(1, 3, "")?;
    let len = i64::try_from(items.len()).unwrap_or(i64::MAX);
    let bound = |index: usize, default: i64| call.values.get(index).map_or(Ok(default), |value| smelt_py_position(value, "slice")).map(|at| usize::try_from(if at < 0 { at.saturating_add(len).max(0) } else { at.min(len) }).unwrap_or(0));
    let (start, stop) = (bound(1, 0)?, bound(2, len)?);
    let item = call.values.first().unwrap_or(&SmeltPyValue::None);
    items.iter().enumerate().skip(start).take(stop.saturating_sub(start)).find(|(_, held)| *held == item).map(|(place, _)| place).ok_or_else(|| smelt_py_value_error(missing))
}

// @smelt:if smelt_list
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
        "append" => { let item = smelt_py_stored_item(call.only("list")?, "list")?; list.clone().borrow_mut().push(item); SmeltPyValue::None }
        "extend" => {
            let items = smelt_py_iterated(call.only("list")?)?.iter().map(|item| smelt_py_stored_item(item, "list")).collect::<Result<Vec<T>, _>>()?;
            list.clone().borrow_mut().extend(items);
            SmeltPyValue::None
        }
        "insert" => {
            call.takes(2, 2, "list")?;
            let (index, len) = (smelt_py_position(&call.values[0], "list")?, list.borrow().len());
            let item = smelt_py_stored_item(&call.values[1], "list")?;
            let place = if index < 0 { index.saturating_add(i64::try_from(len).unwrap_or(i64::MAX)).max(0) } else { index };
            list.clone().borrow_mut().insert(usize::try_from(place).unwrap_or(len).min(len), item);
            SmeltPyValue::None
        }
        "remove" => {
            let place = find(call.only("list")?).ok_or_else(|| smelt_py_value_error("list.remove(x): x not in list"))?;
            list.clone().borrow_mut().remove(place);
            SmeltPyValue::None
        }
        "pop" => {
            call.takes(0, 1, "list")?;
            let index = call.values.first().map_or(Ok(-1), |index| smelt_py_position(index, "list"))?;
            let len = list.borrow().len();
            if len == 0 { return Err(smelt_py_index_error("pop from empty list")); }
            let place = smelt_py_place(index, len).ok_or_else(|| smelt_py_index_error("pop index out of range"))?;
            let item = list.clone().borrow_mut().remove(place);
            item.into_py_value()
        }
        "clear" => { call.takes(0, 0, "list")?; list.clone().borrow_mut().clear(); SmeltPyValue::None }
        "reverse" => { call.takes(0, 0, "list")?; list.clone().borrow_mut().reverse(); SmeltPyValue::None }
        "copy" => { call.takes(0, 0, "list")?; let items = list.borrow().clone(); SmeltList::from(items).into_py_value() }
        "index" => SmeltPyValue::Int(SmeltPyInt::from(smelt_py_first_place(&shown(), call, "list.index(x): x not in list")?)),
        "count" => { let item = call.only("list")?; SmeltPyValue::Int(SmeltPyInt::from(shown().iter().filter(|held| *held == item).count())) }
        "sort" => {
            let keys = call.given(usize::MAX, "key");
            let reverse = call.at(usize::MAX, "reverse").is_some_and(SmeltPyValue::truthy);
            //~ The list is empty while its keys and orders are asked.
            let items = ::std::mem::take(&mut *list.clone().borrow_mut());
            let sorted = smelt_py_sorted_items(items.clone(), keys, reverse);
            *list.clone().borrow_mut() = sorted.as_ref().map_or(items, Clone::clone);
            sorted.map(|_| SmeltPyValue::None)?
        }
        _ => return Ok(None),
    }))
}

/// `items` in the order of the values, or of what `key` answers for each.
fn smelt_py_sorted_items<T: SmeltPyTyped>(items: Vec<T>, key: Option<&SmeltPyValue>, reverse: bool) -> Result<Vec<T>, Box<dyn ::std::error::Error>> {
    let mut keyed = items.into_iter().map(|item| {
        let value = item.clone().into_py_value();
        Ok((match key { None => value, Some(key) => smelt_py_call_value(key, vec![value])? }, item))
    }).collect::<Result<Vec<_>, Box<dyn ::std::error::Error>>>()?;
    let mut raised = None;
    smelt_py_sort(&mut keyed, reverse, |left, right| smelt_py_less(&mut raised, &left.0, &right.0));
    raised.map_or_else(|| Ok(keyed.into_iter().map(|(_, item)| item).collect()), Err)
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
        "count" => { let item = call.only("tuple")?; SmeltPyValue::Int(SmeltPyInt::from(items.iter().filter(|held| *held == item).count())) }
        _ => return Ok(None),
    }))
}

/// The dictionaries a dynamic value can hold, by the operations of one.
trait SmeltPyMapping<K, V> {
    fn read(&self, key: &K) -> Option<V>;
    fn put(&self, key: K, value: V);
    fn take(&self, key: &K) -> Option<V>;
    fn entries(&self) -> Vec<(K, V)>;
    fn remove_all(&self);
}
// @smelt:if record
impl<K: SmeltPyTyped + Eq + ::std::hash::Hash + SmeltPropertyKey, V: SmeltPyTyped> SmeltPyMapping<K, V> for SmeltRecord<K, V> {
    fn read(&self, key: &K) -> Option<V> { self.get(key) }
    fn put(&self, key: K, value: V) { self.insert(key, value); }
    fn take(&self, key: &K) -> Option<V> { self.remove(key) }
    fn entries(&self) -> Vec<(K, V)> { self.iter().collect() }
    fn remove_all(&self) { self.clear(); }
}
// @smelt:end
// @smelt:if js_keyed
impl<K: SmeltPyTyped + SmeltJsKeyEq, V: SmeltPyTyped> SmeltPyMapping<K, V> for SmeltJsMap<K, V> {
    fn read(&self, key: &K) -> Option<V> { self.get(key) }
    fn put(&self, key: K, value: V) { self.clone().insert(key, value); }
    fn take(&self, key: &K) -> Option<V> { self.clone().remove(key) }
    fn entries(&self) -> Vec<(K, V)> { self.iter().collect() }
    fn remove_all(&self) { self.clone().clear(); }
}
// @smelt:end
// @smelt:if py_collections
//~ The three mappings of `collections` are one shared `IndexMap` each.
type SmeltPyShared<K, V> = ::std::rc::Rc<::std::cell::RefCell<::indexmap::IndexMap<K, V>>>;
impl<K: SmeltPyTyped + Eq + ::std::hash::Hash, V: SmeltPyTyped> SmeltPyMapping<K, V> for SmeltPyShared<K, V> {
    fn read(&self, key: &K) -> Option<V> { self.borrow().get(key).cloned() }
    fn put(&self, key: K, value: V) { self.borrow_mut().insert(key, value); }
    fn take(&self, key: &K) -> Option<V> { self.borrow_mut().shift_remove(key) }
    fn entries(&self) -> Vec<(K, V)> { self.borrow().iter().map(|(key, value)| (key.clone(), value.clone())).collect() }
    fn remove_all(&self) { self.borrow_mut().clear(); }
}
// @smelt:end

/// The entries that `dict.update(source)` puts in.
fn smelt_py_update_entries(source: &SmeltPyValue) -> Result<Vec<(SmeltPyValue, SmeltPyValue)>, Box<dyn ::std::error::Error>> {
    if let Some(SmeltPyParts::Dict(entries)) = source.parts() { return Ok(entries); }
    smelt_py_iterated(source)?.iter().enumerate().map(|(place, pair)| {
        let items = smelt_py_iterated(pair).map_err(|_error| smelt_py_type_error(&format!("cannot convert dictionary update sequence element #{place} to a sequence")))?;
        <[SmeltPyValue; 2]>::try_from(items).map(Into::into).map_err(|items| smelt_py_value_error(&format!("dictionary update sequence element #{place} has length {}; 2 is required", items.len())))
    }).collect()
}

/// The keys, the values or the entries of a dictionary, which `kind` names.
#[derive(Clone)]
struct SmeltPyDictView(::std::rc::Rc<Vec<SmeltPyValue>>);

fn smelt_py_dict_view(kind: &'static str, items: Vec<SmeltPyValue>) -> SmeltPyValue {
    SmeltPyValue::container(SmeltPyContainer {
        value: SmeltPyDictView(::std::rc::Rc::new(items)),
        name: kind,
        parts: |view| SmeltPyParts::Set(view.0.to_vec()),
        shown: Some(match kind {
            "dict_keys" => |view| format!("dict_keys([{}])", smelt_py_joined_reprs(&view.0)),
            "dict_values" => |view| format!("dict_values([{}])", smelt_py_joined_reprs(&view.0)),
            _ => |view| format!("dict_items([{}])", smelt_py_joined_reprs(&view.0)),
        }),
        identity: |view| Some(::std::rc::Rc::as_ptr(&view.0).addr()),
        change: None,
        methods: None,
        // @smelt:if py_wide
        wide: None,
        // @smelt:end
    })
}

fn smelt_py_joined_reprs(items: &[SmeltPyValue]) -> String { items.iter().map(SmeltPyRepr::py_repr).collect::<Vec<_>>().join(", ") }

/// The method of a dictionary, which reads a missing key with `missing` and is
/// copied by `copy`.
fn smelt_py_dict_method<K: SmeltPyTyped, V: SmeltPyTyped, D: SmeltPyMapping<K, V>>(dict: &D, call: &SmeltPyArguments<'_>, missing: impl FnOnce(&SmeltPyValue) -> Option<Result<SmeltPyValue, Box<dyn ::std::error::Error>>>, copy: impl FnOnce() -> SmeltPyValue) -> SmeltPyAnswer {
    let read = |key: &SmeltPyValue| key.as_key::<K>().and_then(|key| dict.read(&key)).map(SmeltPyTyped::into_py_value);
    let take = |key: &SmeltPyValue| key.as_key::<K>().and_then(|key| dict.take(&key)).map(SmeltPyTyped::into_py_value);
    let put = |key: &SmeltPyValue, value: &SmeltPyValue| -> Result<(), Box<dyn ::std::error::Error>> {
        //~ A key that is there keeps its place and its own value.
        let key = key.as_key::<K>().map_or_else(|| smelt_py_stored_item(key, "dict"), Ok)?;
        dict.put(key, smelt_py_stored_item(value, "dict")?);
        Ok(())
    };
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
        "get" => { call.takes(1, 2, "dict")?; read(&call.values[0]).or_else(|| call.values.get(1).cloned()).unwrap_or(SmeltPyValue::None) }
        "keys" => { call.takes(0, 0, "dict")?; smelt_py_dict_view("dict_keys", dict.entries().into_iter().map(|(key, _)| key.into_py_value()).collect()) }
        "values" => { call.takes(0, 0, "dict")?; smelt_py_dict_view("dict_values", dict.entries().into_iter().map(|(_, value)| value.into_py_value()).collect()) }
        "items" => { call.takes(0, 0, "dict")?; smelt_py_dict_view("dict_items", dict.entries().into_iter().map(|(key, value)| smelt_py_tuple_value(vec![key.into_py_value(), value.into_py_value()])).collect()) }
        "pop" => {
            call.takes(1, 2, "dict")?;
            take(&call.values[0]).or_else(|| call.values.get(1).cloned()).ok_or_else(|| smelt_py_key_error(&call.values[0]))?
        }
        "popitem" => {
            call.takes(0, 0, "dict")?;
            let Some((key, value)) = dict.entries().pop() else {
                return Err(smelt_py_key_error(&"popitem(): dictionary is empty".to_owned()));
            };
            dict.take(&key);
            smelt_py_tuple_value(vec![key.into_py_value(), value.into_py_value()])
        }
        "setdefault" => {
            call.takes(1, 2, "dict")?;
            if let Some(value) = read(&call.values[0]) { return Ok(Some(value)); }
            let value = call.values.get(1).cloned().unwrap_or(SmeltPyValue::None);
            put(&call.values[0], &value)?;
            value
        }
        "update" => {
            if let Some(source) = call.values.first().filter(|_| call.positional() > 0) {
                for (key, value) in smelt_py_update_entries(source)? { put(&key, &value)?; }
            }
            for (name, value) in call.names.iter().zip(call.values.iter().skip(call.positional())) { put(&SmeltPyValue::Str((*name).to_owned()), value)?; }
            SmeltPyValue::None
        }
        "clear" => { call.takes(0, 0, "dict")?; dict.remove_all(); SmeltPyValue::None }
        "copy" => { call.takes(0, 0, "dict")?; copy() }
        _ => return Ok(None),
    }))
}

/// The sets a dynamic value can hold, by the operations of one.
trait SmeltPyMembers<T>: Clone {
    fn holds(&self, member: &T) -> bool;
    fn put(&self, member: T);
    fn take(&self, member: &T) -> bool;
    fn members(&self) -> Vec<T>;
    fn of(members: Vec<T>) -> Self;
}
// @smelt:if prim_set
impl<T: SmeltPyTyped + Eq + ::std::hash::Hash> SmeltPyMembers<T> for SmeltPrimSet<T> {
    fn holds(&self, member: &T) -> bool { self.contains(member) }
    fn put(&self, member: T) { self.clone().insert(member); }
    fn take(&self, member: &T) -> bool { self.clone().remove(member) }
    fn members(&self) -> Vec<T> { self.iter().collect() }
    fn of(members: Vec<T>) -> Self { members.into_iter().collect() }
}
// @smelt:end
// @smelt:if js_keyed
impl<T: SmeltPyTyped + SmeltJsMember> SmeltPyMembers<T> for SmeltJsSet<T> {
    fn holds(&self, member: &T) -> bool { self.contains(member) }
    fn put(&self, member: T) { self.clone().insert(member); }
    fn take(&self, member: &T) -> bool { self.clone().remove(member) }
    fn members(&self) -> Vec<T> { self.iter().collect() }
    fn of(members: Vec<T>) -> Self { members.into_iter().collect() }
}
// @smelt:end

fn smelt_py_set_method<T: SmeltPyTyped, S: SmeltPyMembers<T> + SmeltPyTyped>(set: &S, call: &SmeltPyArguments<'_>) -> SmeltPyAnswer {
    let shown = || set.members().into_iter().map(SmeltPyTyped::into_py_value).collect::<Vec<_>>();
    let held = |item: &SmeltPyValue| item.as_key::<T>().filter(|member| set.holds(member));
    //~ What the arguments hold, one after the other.
    let others = || call.values.iter().map(smelt_py_iterated).collect::<Result<Vec<_>, _>>();
    let made = |members: Vec<SmeltPyValue>| members.into_iter().collect::<SmeltPrimSet<SmeltPyValue>>().into_py_value();
    //~ A set of this one's own members keeps its type.
    let kept = |keep: &dyn Fn(&SmeltPyValue) -> bool| S::of(set.members().into_iter().filter(|member| keep(&member.clone().into_py_value())).collect()).into_py_value();
    Ok(Some(match call.method {
        "__contains__" => SmeltPyValue::Bool(held(&call.values[0]).is_some()),
        "add" => {
            let item = call.only("set")?;
            if held(item).is_none() { set.put(smelt_py_stored_item(item, "set")?); }
            SmeltPyValue::None
        }
        "discard" => { if let Some(member) = held(call.only("set")?) { set.take(&member); } SmeltPyValue::None }
        "remove" => {
            let item = call.only("set")?;
            let member = held(item).ok_or_else(|| smelt_py_key_error(item))?;
            set.take(&member);
            SmeltPyValue::None
        }
        "pop" => {
            call.takes(0, 0, "set")?;
            let Some(member) = set.members().into_iter().next() else { return Err(smelt_py_key_error(&"pop from an empty set".to_owned())) };
            set.take(&member);
            member.into_py_value()
        }
        "clear" => { call.takes(0, 0, "set")?; for member in set.members() { set.take(&member); } SmeltPyValue::None }
        "copy" => { call.takes(0, 0, "set")?; S::of(set.members()).into_py_value() }
        "update" => {
            let members = others()?.into_iter().flatten().filter(|item| held(item).is_none()).map(|item| smelt_py_stored_item(&item, "set")).collect::<Result<Vec<T>, _>>()?;
            for member in members { set.put(member); }
            SmeltPyValue::None
        }
        "union" => { let more = others()?; made(shown().into_iter().chain(more.into_iter().flatten()).collect()) }
        "intersection" => { let others = others()?; kept(&|member| others.iter().all(|other| other.contains(member))) }
        "difference" => { let others = others()?; kept(&|member| !others.iter().any(|other| other.contains(member))) }
        "symmetric_difference" => {
            let (own, other) = (shown(), smelt_py_iterated(call.only("set")?)?);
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
        "issubset" => { let other = smelt_py_iterated(call.only("set")?)?; SmeltPyValue::Bool(shown().iter().all(|member| other.contains(member))) }
        "issuperset" => { let other = smelt_py_iterated(call.only("set")?)?; SmeltPyValue::Bool(other.iter().all(|item| held(item).is_some())) }
        "isdisjoint" => { let other = smelt_py_iterated(call.only("set")?)?; SmeltPyValue::Bool(!other.iter().any(|item| held(item).is_some())) }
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
        "__delitem__" => { let place = place(&call.values[0])?; deque.store.borrow_mut().items.remove(place); SmeltPyValue::None }
        "append" => { deque.append(smelt_py_stored_item(call.only("deque")?, "deque")?); SmeltPyValue::None }
        "appendleft" => { deque.appendleft(smelt_py_stored_item(call.only("deque")?, "deque")?); SmeltPyValue::None }
        "extend" => { for item in new_items(call.only("deque")?)? { deque.append(item); } SmeltPyValue::None }
        "extendleft" => { for item in new_items(call.only("deque")?)? { deque.appendleft(item); } SmeltPyValue::None }
        "pop" => { call.takes(0, 0, "deque")?; deque.pop()?.into_py_value() }
        "popleft" => { call.takes(0, 0, "deque")?; deque.popleft()?.into_py_value() }
        "clear" => { call.takes(0, 0, "deque")?; deque.clear(); SmeltPyValue::None }
        "reverse" => { call.takes(0, 0, "deque")?; deque.reverse(); SmeltPyValue::None }
        "copy" => { call.takes(0, 0, "deque")?; deque.copy().into_py_value() }
        "rotate" => { call.takes(0, 1, "deque")?; deque.rotate(call.values.first().map_or(Ok(1), |steps| smelt_py_position(steps, "deque"))?); SmeltPyValue::None }
        "count" => { let item = call.only("deque")?; SmeltPyValue::Int(SmeltPyInt::from(shown().iter().filter(|held| *held == item).count())) }
        "index" => SmeltPyValue::Int(SmeltPyInt::from(smelt_py_first_place(&shown(), call, "deque.index(x): x not in deque")?)),
        "remove" => {
            let place = smelt_py_first_place(&shown(), call, "deque.remove(x): x not in deque")?;
            deque.store.borrow_mut().items.remove(place);
            SmeltPyValue::None
        }
        _ => return Ok(None),
    }))
}
// @smelt:end

/// The text an argument is, or a `TypeError`.
fn smelt_py_text<'a>(value: &'a SmeltPyValue, message: &dyn Fn(&str) -> String) -> Result<&'a str, Box<dyn ::std::error::Error>> {
    match value { SmeltPyValue::Str(text) => Ok(text), _ => Err(smelt_py_type_error(&message(value.type_name()))) }
}

#[allow(clippy::too_many_lines, reason = "one arm per method of `str`")]
fn smelt_py_text_method(text: &str, call: &SmeltPyArguments<'_>) -> SmeltPyAnswer {
    let method = call.method;
    let must_be_str = |found: &str| format!("must be str, not {found}");
    let bound = |index: usize, default: i64| call.values.get(index).filter(|value| !matches!(value, SmeltPyValue::None)).map_or(Ok(default), |value| smelt_py_position(value, "slice"));
    let string = |text: String| SmeltPyValue::Str(text);
    let part = || call.values.first().map_or_else(|| Err(smelt_py_type_error(&format!("{method} expected at least 1 argument, got 0"))), |part| smelt_py_text(part, &must_be_str));
    //~ `startswith` and `endswith` take one text or a tuple of them.
    let affix = |has: &dyn Fn(&str) -> bool| -> Result<SmeltPyValue, Box<dyn ::std::error::Error>> {
        let wrong = |found: &str| format!("{method} first arg must be str or a tuple of str, not {found}");
        let first = call.values.first().unwrap_or(&SmeltPyValue::None);
        let Some(SmeltPyParts::Tuple(affixes)) = first.parts() else { return Ok(SmeltPyValue::Bool(has(smelt_py_text(first, &wrong)?))) };
        for affix in &affixes { if has(smelt_py_text(affix, &|found| format!("tuple for {method} must only contain str, not {found}"))?) { return Ok(SmeltPyValue::Bool(true)); } }
        Ok(SmeltPyValue::Bool(false))
    };
    let every = |is: fn(char) -> bool| SmeltPyValue::Bool(!text.is_empty() && text.chars().all(is));
    Ok(Some(match method {
        "__getitem__" if call.values.len() == 1 => string(smelt_py_str_item(text, smelt_py_position(&call.values[0], "string")?)?),
        "__getitem__" => {
            let chars = text.chars().collect::<Vec<_>>();
            string(smelt_py_places(call.values, chars.len())?.into_iter().filter_map(|place| chars.get(place)).collect())
        }
        "upper" => string(text.to_uppercase()),
        "lower" => string(text.to_lowercase()),
        "title" => string(smelt_py_str_title(text)),
        "capitalize" => string(smelt_py_str_capitalize(text)),
        "swapcase" => string(smelt_py_str_swapcase(text)),
        "strip" | "lstrip" | "rstrip" => {
            let side = match method { "lstrip" => 'l', "rstrip" => 'r', _ => 'b' };
            string(match call.given(0, "") {
                Some(chars) => smelt_py_str_strip_chars(text, smelt_py_text(chars, &|_| format!("{method} arg must be None or str"))?, side),
                None => { let start = if side == 'r' { text } else { text.trim_start_matches(smelt_py_is_space) }; (if side == 'l' { start } else { start.trim_end_matches(smelt_py_is_space) }).to_owned() }
            })
        }
        "split" | "rsplit" => {
            let limit = call.at(1, "maxsplit").map_or(Ok(-1), |limit| smelt_py_position(limit, "slice"))?;
            let pieces = match call.given(0, "sep") {
                Some(sep) => smelt_py_str_split(text, smelt_py_text(sep, &must_be_str)?, limit, method == "rsplit")?,
                None => smelt_py_str_split_whitespace(text, limit, method == "rsplit"),
            };
            SmeltList::from(pieces).into_py_value()
        }
        "splitlines" => SmeltList::from(smelt_py_str_splitlines(text, call.at(0, "keepends").is_some_and(SmeltPyValue::truthy))).into_py_value(),
        "partition" | "rpartition" => { let (before, sep, after) = smelt_py_str_partition(text, part()?, method == "rpartition")?; smelt_py_tuple_value(vec![string(before), string(sep), string(after)]) }
        "join" => {
            let items = smelt_py_iterated(call.only("str")?).map_err(|_error| smelt_py_type_error("can only join an iterable"))?;
            let texts = items.iter().enumerate().map(|(place, item)| smelt_py_text(item, &|found| format!("sequence item {place}: expected str instance, {found} found"))).collect::<Result<Vec<_>, _>>()?;
            string(texts.join(text))
        }
        "replace" => {
            call.takes(2, 3, "str")?;
            let given = |index: usize| smelt_py_text(&call.values[index], &|found| format!("replace() argument {} must be str, not {found}", index + 1));
            string(smelt_py_str_replace(text, given(0)?, given(1)?, call.at(2, "count").map_or(Ok(-1), |count| smelt_py_position(count, "slice"))?))
        }
        "startswith" => affix(&|affix| text.starts_with(affix))?,
        "endswith" => affix(&|affix| text.ends_with(affix))?,
        "find" | "rfind" => SmeltPyValue::Int(SmeltPyInt::from(smelt_py_str_find(text, part()?, bound(1, 0)?, bound(2, i64::MAX)?, method == "rfind"))),
        "index" | "rindex" => SmeltPyValue::Int(SmeltPyInt::from(smelt_py_str_index(text, part()?, bound(1, 0)?, bound(2, i64::MAX)?, method == "rindex")?)),
        "count" => SmeltPyValue::Int(SmeltPyInt::from(smelt_py_str_count(text, part()?, bound(1, 0)?, bound(2, i64::MAX)?))),
        "removeprefix" => string(text.strip_prefix(part()?).unwrap_or(text).to_owned()),
        "removesuffix" => string(text.strip_suffix(part()?).unwrap_or(text).to_owned()),
        "zfill" => string(smelt_py_str_zfill(text, bound(0, 0)?)),
        "isdigit" | "isdecimal" => every(|ch| ch.is_ascii_digit()),
        "isalpha" => every(char::is_alphabetic),
        "isalnum" => every(char::is_alphanumeric),
        "isspace" => every(smelt_py_is_space),
        _ => return Ok(None),
    }))
}

// @smelt:if python_unpack
/// Whether Python can loop over `value`.
#[allow(dead_code)]
fn smelt_py_is_iterable(value: &SmeltPyValue) -> bool {
    let asked = SmeltPyArguments { method: "__iter__", values: &[], names: &[] };
    matches!(value, SmeltPyValue::Str(_)) || value.parts().is_some() || matches!(value, SmeltPyValue::Object(object) if !matches!(object.object_method(&asked), Ok(None)))
}

/// The `N` items of `a, b = value` of a dynamic value.
#[allow(dead_code)]
fn smelt_py_unpack_value<const N: usize>(value: &SmeltPyValue) -> Result<[SmeltPyValue; N], Box<dyn ::std::error::Error>> {
    match value.type_name() {
        "list" | "tuple" | "dict" => smelt_py_unpack(&smelt_py_iterated(value)?, true),
        _ => smelt_py_unpack_steps(&smelt_py_iterate(value).map_err(|error| if smelt_py_is_iterable(value) { error } else { smelt_py_type_error(&format!("cannot unpack non-iterable {} object", smelt_py_operand_name(value))) })?),
    }
}
// @smelt:end

/// The iterator a loop over a dynamic value takes.
//~ A list and a deque are read as they are at each step, as `CPython` reads
//~ them; a loop that changes the size of a dict or a set raises.
// @smelt:if iterator_result
#[allow(dead_code)]
fn smelt_py_iterate(value: &SmeltPyValue) -> Result<SmeltGenerator<SmeltPyValue, (), ()>, Box<dyn ::std::error::Error>> {
    let held = value.clone();
    let mut next = 0_usize;
    if value.type_name() == "list" {
        return Ok(SmeltGenerator::new(move |_command| {
            let index = SmeltPyValue::Int(SmeltPyInt::from(next));
            if smelt_py_len(&held)? <= SmeltPyInt::from(next) { return Ok(SmeltGeneratorResult::Complete(())); }
            next += 1;
            smelt_py_call_method(&held, "__getitem__", &[index], &[]).map(SmeltGeneratorResult::Yielded)
        }));
    }
    if value.parts().is_none() && let SmeltPyValue::Object(object) = value {
        let asks = |method: &'static str| SmeltPyArguments { method, values: &[], names: &[] };
        let Some(iterator) = object.object_method(&asks("__iter__"))? else {
            return Err(smelt_py_type_error(&format!("'{}' object is not iterable", smelt_py_operand_name(value))));
        };
        return Ok(SmeltGenerator::new(move |_command| match smelt_py_call_method(&iterator, "__next__", &[], &[]) {
            Ok(item) => Ok(SmeltGeneratorResult::Yielded(item)),
            Err(error) if SmeltPyException::from_error(&*error).caught_by(&["StopIteration"], false) => Ok(SmeltGeneratorResult::Complete(())),
            Err(error) => Err(error),
        }));
    }
    let items = smelt_py_iterated(value)?;
    let changing = match value.parts() { Some(SmeltPyParts::Set(_)) => Some("Set"), Some(SmeltPyParts::Dict(_)) => Some("dictionary"), _ => None };
    Ok(SmeltGenerator::new(move |_command| {
        if let Some(kind) = changing && smelt_py_len(&held)? != SmeltPyInt::from(items.len()) {
            return Err(SmeltPyException::new(&["RuntimeError", "Exception", "BaseException"], vec![SmeltPyException::arg(&format!("{kind} changed size during iteration"))]).into_error());
        }
        next += 1;
        Ok(items.get(next - 1).cloned().map_or(SmeltGeneratorResult::Complete(()), SmeltGeneratorResult::Yielded))
    }))
}
// @smelt:end
// @smelt:item-end
