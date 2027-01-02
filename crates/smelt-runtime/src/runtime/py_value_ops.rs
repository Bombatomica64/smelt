// Python's operators on values of no static type (`SmeltPyValue`): the
// arithmetic and the ordering an `Any` operand decides at run time.
//
// The rules are CPython's own, by the type each operand holds. A pair with no
// rule raises the `TypeError` CPython raises, with its message.

// @smelt:item SmeltPyArithmetic when py_value_ops
/// A binary operator of a dynamic value.
#[derive(Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum SmeltPyArithmetic { Add, Sub, Mul, Div, FloorDiv, Mod, Pow, Shl, Shr, And, Or, Xor, MatMul }

/// Which operand of an operator a class answers it for: the left one
/// (`__sub__`), the right one (`__rsub__`), the left one of the augmented
/// assignment (`__isub__`), or the right one whose class is below the left
/// one's and has another `__rsub__`: that one is asked first.
#[derive(Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum SmeltPySide { Left, Right, InPlace, Below }

/// An ordering comparison of a dynamic value.
#[derive(Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum SmeltPyOrder { Lt, Lte, Gt, Gte }

/// What is asked of one dynamic value: `len(x)`, `abs(x)`, `-x`, `+x`, `~x`,
/// `int(x)`, `float(x)`, `x.__index__()`, `x.__bool__()`.
#[derive(Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum SmeltPyMeasure { Len, Abs, Neg, Pos, Invert, Int, Float, Index, Truth }

/// The number an operand is; a `bool` is the `int` it counts as.
enum SmeltPyNumber { Int(SmeltPyInt), Float(f64) }

impl SmeltPyNumber {
    fn of(value: &SmeltPyValue) -> Option<Self> {
        match value {
            SmeltPyValue::Bool(flag) => Some(Self::Int(SmeltPyInt::from(*flag))),
            SmeltPyValue::Int(int) => Some(Self::Int(int.clone())),
            SmeltPyValue::Float(float) => Some(Self::Float(*float)),
            _ => smelt_py_member_number(value).map(Self::Int),
        }
    }
    fn to_float(&self) -> Result<f64, Box<dyn ::std::error::Error>> {
        match self { Self::Int(int) => int.to_f64(), Self::Float(float) => Ok(*float) }
    }
}

fn smelt_py_type_error(message: &str) -> Box<dyn ::std::error::Error> {
    SmeltPyException::new(&["TypeError", "Exception", "BaseException"], vec![SmeltPyException::arg(&message.to_owned())]).into_error()
}

/// The name an operator's `TypeError` gives an operand's type.
//~ `collections`' types written in C say their module; `Counter`, a Python
//~ class, does not.
fn smelt_py_operand_name(value: &SmeltPyValue) -> String {
    let name = value.type_name();
    if matches!(name, "deque" | "defaultdict" | "OrderedDict") { format!("collections.{name}") } else { name.to_owned() }
}

impl SmeltPyArithmetic {
    const fn text(self) -> &'static str {
        match self {
            Self::Add => "+", Self::Sub => "-", Self::Mul => "*", Self::Div => "/", Self::FloorDiv => "//", Self::Mod => "%",
            Self::Pow => "**", Self::Shl => "<<", Self::Shr => ">>", Self::And => "&", Self::Or => "|", Self::Xor => "^", Self::MatMul => "@",
        }
    }
    //~ The operator as a message names it: `**` is `pow()` too.
    fn named(self, suffix: &str) -> String {
        if self == Self::Pow && suffix.is_empty() { "** or pow()".to_owned() } else { format!("{}{suffix}", self.text()) }
    }
    //~ `None` where the operator is not one of two numbers of these types.
    fn numbers(self, left: &SmeltPyNumber, right: &SmeltPyNumber) -> Result<Option<SmeltPyValue>, Box<dyn ::std::error::Error>> {
        if let (SmeltPyNumber::Int(left), SmeltPyNumber::Int(right)) = (left, right) {
            return Ok(Some(match self {
                Self::Add => SmeltPyValue::Int(left + right),
                Self::Sub => SmeltPyValue::Int(left - right),
                Self::Mul => SmeltPyValue::Int(left * right),
                Self::Div => SmeltPyValue::Float(left.true_div(right)?),
                Self::FloorDiv => SmeltPyValue::Int(left.floor_div(right)?),
                Self::Mod => SmeltPyValue::Int(left.modulo(right)?),
                Self::Pow if right.is_negative() => SmeltPyValue::Float(left.pow_float(right)?),
                Self::Pow => SmeltPyValue::Int(left.pow(right)?),
                Self::Shl => SmeltPyValue::Int(left.shl(right)?),
                Self::Shr => SmeltPyValue::Int(left.shr(right)?),
                Self::And => SmeltPyValue::Int(left & right),
                Self::Or => SmeltPyValue::Int(left | right),
                Self::Xor => SmeltPyValue::Int(left ^ right),
                Self::MatMul => return Ok(None),
            }));
        }
        if matches!(self, Self::Shl | Self::Shr | Self::And | Self::Or | Self::Xor | Self::MatMul) { return Ok(None); }
        let (left, right) = (left.to_float()?, right.to_float()?);
        Ok(Some(SmeltPyValue::Float(match self {
            Self::Add => left + right,
            Self::Sub => left - right,
            Self::Mul => left * right,
            Self::Pow => smelt_py_float_pow(left, right)?,
            _ if right == 0.0 => return Err(smelt_py_zero_division("division by zero")),
            Self::FloorDiv => smelt_py_floor_div_float(left, right),
            Self::Mod => smelt_py_mod_float(left, right),
            _ => left / right,
        })))
    }
}

/// `left <op> right`; `suffix` is `=` for the in-place operator's messages.
#[allow(dead_code)]
fn smelt_py_operate(op: SmeltPyArithmetic, left: &SmeltPyValue, right: &SmeltPyValue, suffix: &str) -> Result<SmeltPyValue, Box<dyn ::std::error::Error>> {
    if let (SmeltPyValue::Bool(one), SmeltPyValue::Bool(other)) = (left, right) && matches!(op, SmeltPyArithmetic::And | SmeltPyArithmetic::Or | SmeltPyArithmetic::Xor) {
        return Ok(SmeltPyValue::Bool(match op { SmeltPyArithmetic::And => *one && *other, SmeltPyArithmetic::Or => *one || *other, _ => one != other }));
    }
    if let (Some(left), Some(right)) = (SmeltPyNumber::of(left), SmeltPyNumber::of(right)) && let Some(result) = op.numbers(&left, &right)? {
        return Ok(result);
    }
    if let (SmeltPyValue::Object(_), SmeltPyValue::Object(object)) = (left, right) && let Some(result) = object.object_operate(op, SmeltPySide::Below, left) {
        return result;
    }
    if let SmeltPyValue::Object(object) = left && let Some(result) = object.object_operate(op, SmeltPySide::Left, right) {
        return result;
    }
    if let SmeltPyValue::Object(object) = right && let Some(result) = object.object_operate(op, SmeltPySide::Right, left) {
        return result;
    }
    // @smelt:if py_int_enum
    //~ A member whose class does not answer is the number or the text it stands for.
    if let (Some(_), _) | (_, Some(_)) = (left.member_value(), right.member_value()) {
        return smelt_py_operate(op, &left.member_value().unwrap_or_else(|| left.clone()), &right.member_value().unwrap_or_else(|| right.clone()), suffix);
    }
    // @smelt:end
    // @smelt:if prim_set & py_value_methods
    //~ The keys or the items of a dictionary are a set to these, beside any iterable.
    if matches!(op, SmeltPyArithmetic::Sub | SmeltPyArithmetic::And | SmeltPyArithmetic::Or | SmeltPyArithmetic::Xor) && [left, right].into_iter().any(smelt_py_is_set_view) {
        return smelt_py_operate(op, &smelt_py_members_of(left)?, &smelt_py_members_of(right)?, suffix);
    }
    // @smelt:end
    match op {
        SmeltPyArithmetic::Add => {
            if let Some(result) = smelt_py_added(left, right)? { return Ok(result); }
        }
        SmeltPyArithmetic::Mul => {
            if let Some(result) = smelt_py_multiplied(left, right)? { return Ok(result); }
        }
        SmeltPyArithmetic::Sub => {
            // @smelt:if py_collections
            if let (Some(left), Some(right)) = (smelt_py_counts(left), smelt_py_counts(right)) { return Ok(left.minus(&right).into_py_value()); }
            // @smelt:end
            // @smelt:if prim_set
            let (minuend, subtrahend) = (left.parts(), right.parts());
            if let (Some(members), Some(taken)) = (minuend.as_ref().and_then(SmeltPyParts::members), subtrahend.as_ref().and_then(SmeltPyParts::members)) {
                let kept = members.iter().filter(|member| !taken.contains(member)).cloned().collect::<SmeltPrimSet<SmeltPyValue>>().into_py_value();
                return Ok(/*@if py_frozen_set*/if left.is_frozen_set() { smelt_py_frozen(kept) } else { /*@end*/kept/*@if py_frozen_set*/ }/*@end*/);
            }
            // @smelt:end
        }
        SmeltPyArithmetic::And | SmeltPyArithmetic::Or | SmeltPyArithmetic::Xor => {
            if let Some(result) = smelt_py_combined(op, left, right) { return Ok(result); }
        }
        SmeltPyArithmetic::Mod => {
            // @smelt:if py_percent
            if let SmeltPyValue::Str(template) = left { return smelt_py_percent(template, right).map(SmeltPyValue::Str); }
            // @smelt:end
        }
        SmeltPyArithmetic::Div | SmeltPyArithmetic::FloorDiv | SmeltPyArithmetic::Pow | SmeltPyArithmetic::Shl | SmeltPyArithmetic::Shr | SmeltPyArithmetic::MatMul => {}
    }
    Err(smelt_py_type_error(&format!("unsupported operand type(s) for {}: '{}' and '{}'", op.named(suffix), smelt_py_operand_name(left), smelt_py_operand_name(right))))
}

/// `left + right` of two values that are not numbers; `None` where Python has no such sum.
#[allow(dead_code)]
fn smelt_py_added(left: &SmeltPyValue, right: &SmeltPyValue) -> Result<Option<SmeltPyValue>, Box<dyn ::std::error::Error>> {
    if let (SmeltPyValue::Str(left), SmeltPyValue::Str(right)) = (left, right) {
        return Ok(Some(SmeltPyValue::Str(format!("{left}{right}"))));
    }
    match (left.parts(), right.parts()) {
        // @smelt:if smelt_list
        (Some(SmeltPyParts::List(mut items)), Some(SmeltPyParts::List(more))) => { items.extend(more); return Ok(Some(SmeltList::from(items).into_py_value())); }
        // @smelt:end
        // @smelt:if py_collections
        (Some(SmeltPyParts::Deque(mut items, maxlen)), Some(SmeltPyParts::Deque(more, _))) => { items.extend(more); return Ok(Some(SmeltPyDeque::bounded(items.into(), maxlen).into_py_value())); }
        // @smelt:end
        (Some(SmeltPyParts::Tuple(mut items)), Some(SmeltPyParts::Tuple(more))) => { items.extend(more); return Ok(Some(smelt_py_tuple_value(items))); }
        _ => {}
    }
    // @smelt:if py_collections
    if let (Some(left), Some(right)) = (smelt_py_counts(left), smelt_py_counts(right)) { return Ok(Some(left.plus(&right).into_py_value())); }
    // @smelt:end
    if matches!(left.type_name(), "str" | "list" | "tuple" | "deque") {
        return Err(smelt_py_type_error(&format!("can only concatenate {0} (not \"{1}\") to {0}", left.type_name(), smelt_py_operand_name(right))));
    }
    Ok(None)
}

/// `left * right` of a sequence and a count; `None` where neither is a sequence.
#[allow(dead_code)]
fn smelt_py_multiplied(left: &SmeltPyValue, right: &SmeltPyValue) -> Result<Option<SmeltPyValue>, Box<dyn ::std::error::Error>> {
    let (sequence, count) = if SmeltPyNumber::of(left).is_some() { (right, left) } else { (left, right) };
    let is_sequence = matches!(sequence, SmeltPyValue::Str(_)) || matches!(sequence.parts(), Some(SmeltPyParts::List(_) | SmeltPyParts::Tuple(_) /*@if py_collections*/| SmeltPyParts::Deque(..)/*@end*/));
    if is_sequence {
        let Some(SmeltPyNumber::Int(count)) = SmeltPyNumber::of(count) else {
            return Err(smelt_py_type_error(&format!("can't multiply sequence by non-int of type '{}'", count.type_name())));
        };
        let times = usize::try_from(count.to_size()?.max(0)).unwrap_or(0);
        match (sequence, sequence.parts()) {
            (SmeltPyValue::Str(text), _) => return Ok(Some(SmeltPyValue::Str(text.repeat(times)))),
            // @smelt:if smelt_list
            (_, Some(SmeltPyParts::List(items))) => return Ok(Some(SmeltList::from(smelt_py_repeated(&items, times)).into_py_value())),
            // @smelt:end
            // @smelt:if py_collections
            (_, Some(SmeltPyParts::Deque(items, maxlen))) => return Ok(Some(SmeltPyDeque::bounded(smelt_py_repeated(&items, times).into(), maxlen).into_py_value())),
            // @smelt:end
            (_, Some(SmeltPyParts::Tuple(items))) => return Ok(Some(smelt_py_tuple_value(smelt_py_repeated(&items, times)))),
            _ => {}
        }
    }
    Ok(None)
}

// @smelt:if prim_set & py_value_methods
/// Whether `value` is the `keys()` or the `items()` of a dictionary.
fn smelt_py_is_set_view(value: &SmeltPyValue) -> bool {
    matches!(value.parts(), Some(SmeltPyParts::View(SmeltPyViewed::Keys | SmeltPyViewed::Items, _)))
}

/// The set of the items of `value`.
fn smelt_py_members_of(value: &SmeltPyValue) -> Result<SmeltPyValue, Box<dyn ::std::error::Error>> {
    if value.is_set() { return Ok(value.clone()); }
    let items = smelt_py_iterated(value)?;
    for item in &items { item.check_hash("a set element"); }
    Ok(items.into_iter().collect::<SmeltPrimSet<SmeltPyValue>>().into_py_value())
}

// @smelt:end
/// `left & right`, `left | right` or `left ^ right` of two sets, and
/// `left | right` of two dictionaries.
fn smelt_py_combined(op: SmeltPyArithmetic, left: &SmeltPyValue, right: &SmeltPyValue) -> Option<SmeltPyValue> {
    // @smelt:if py_collections
    //~ The larger of two counts, or the smaller; only the positive ones stay.
    if let (Some(left), Some(right)) = (smelt_py_counts(left), smelt_py_counts(right)) && op != SmeltPyArithmetic::Xor {
        return Some(if op == SmeltPyArithmetic::Or { left.plus(&right.minus(&left)) } else { left.minus(&left.minus(&right)) }.into_py_value());
    }
    // @smelt:end
    match (left.parts()?, right.parts()?) {
        // @smelt:if prim_set
        (SmeltPyParts::Set(own), SmeltPyParts::Set(other)) => {
            let (mine, theirs) = (own.iter().collect::<::std::collections::HashSet<_>>(), other.iter().collect::<::std::collections::HashSet<_>>());
            let kept = own.iter().filter(|member| op == SmeltPyArithmetic::Or || theirs.contains(member) == (op == SmeltPyArithmetic::And));
            let added = other.iter().filter(|member| op != SmeltPyArithmetic::And && !mine.contains(member));
            let made = kept.chain(added).cloned().collect::<SmeltPrimSet<SmeltPyValue>>().into_py_value();
            // @smelt:if py_frozen_set
            if left.is_frozen_set() { return Some(smelt_py_frozen(made)); }
            // @smelt:end
            Some(made)
        }
        // @smelt:end
        // @smelt:if js_keyed
        (SmeltPyParts::Dict(entries), SmeltPyParts::Dict(more)) if op == SmeltPyArithmetic::Or => Some(entries.into_iter().chain(more).collect::<SmeltJsMap<SmeltPyValue, SmeltPyValue>>().into_py_value()),
        // @smelt:end
        _ => None,
    }
}

/// `left <op> right` of two dynamic values.
#[allow(dead_code)]
fn smelt_py_arithmetic(op: SmeltPyArithmetic, left: &SmeltPyValue, right: &SmeltPyValue) -> Result<SmeltPyValue, Box<dyn ::std::error::Error>> { smelt_py_operate(op, left, right, "") }

/// `left <op>= right`: the value the name is bound to afterwards. A mutable
/// container is changed in place, so every other name of it sees the change.
#[allow(dead_code)]
fn smelt_py_arithmetic_in_place(op: SmeltPyArithmetic, left: &SmeltPyValue, right: &SmeltPyValue) -> Result<SmeltPyValue, Box<dyn ::std::error::Error>> {
    if let SmeltPyValue::Object(object) = left && let Some(changed) = object.change_in_place(op, right) {
        return if changed? { Ok(left.clone()) } else { Err(smelt_py_type_error(&format!("this {} is typed and cannot hold the new items", left.type_name()))) };
    }
    if let SmeltPyValue::Object(object) = left && let Some(changed) = object.object_operate(op, SmeltPySide::InPlace, right) {
        return changed;
    }
    // @smelt:if py_value_methods
    //~ `s |= t`, `s &= t`, `s ^= t` and `d |= e` are the methods that change it.
    let method = match (op, left.parts(), right.parts()) {
        // @smelt:if py_frozen_set
        _ if left.is_frozen_set() => None,
        // @smelt:end
        (SmeltPyArithmetic::Or, Some(SmeltPyParts::Dict(_)), _) if left.type_name() != "Counter" => Some("update"),
        (SmeltPyArithmetic::Or, Some(SmeltPyParts::Set(_)), Some(SmeltPyParts::Set(_))) => Some("update"),
        (SmeltPyArithmetic::And, Some(SmeltPyParts::Set(_)), Some(SmeltPyParts::Set(_))) => Some("intersection_update"),
        (SmeltPyArithmetic::Xor, Some(SmeltPyParts::Set(_)), Some(SmeltPyParts::Set(_))) => Some("symmetric_difference_update"),
        _ => None,
    };
    if let Some(method) = method {
        smelt_py_call_method(left, method, ::std::slice::from_ref(right), &[])?;
        return Ok(left.clone());
    }
    // @smelt:end
    smelt_py_operate(op, left, right, "=")
}

/// A container's in-place operators: whether its typed store could hold the
/// new items, or `None` for an operator that does not change it in place.
//~ The items are all converted before the first is stored, so a container a
//~ failed operator leaves behind is as it was, and `xs += xs` ends.
type SmeltPyChange<T> = fn(&T, SmeltPyArithmetic, &SmeltPyValue) -> Option<Result<bool, Box<dyn ::std::error::Error>>>;

/// The items iterating `value` gives.
#[allow(dead_code)]
fn smelt_py_iterated(value: &SmeltPyValue) -> Result<Vec<SmeltPyValue>, Box<dyn ::std::error::Error>> {
    if let SmeltPyValue::Str(text) = value {
        return Ok(text.chars().map(|character| SmeltPyValue::Str(character.to_string())).collect());
    }
    // @smelt:if py_int_enum
    if let Some(text) = smelt_py_member_text(value) { return smelt_py_iterated(&SmeltPyValue::Str(text)); }
    // @smelt:end
    value.parts().map_or_else(|| Err(smelt_py_type_error(&format!("'{}' object is not iterable", smelt_py_operand_name(value)))), |parts| Ok(parts.into_items()))
}

/// How often `sequence *= count` repeats it; `None` for a count that is no
/// `int`, which the plain operator refuses.
#[allow(dead_code)]
fn smelt_py_repetitions(count: &SmeltPyValue) -> Option<Result<usize, Box<dyn ::std::error::Error>>> {
    let Some(SmeltPyNumber::Int(count)) = SmeltPyNumber::of(count) else { return None };
    Some(count.to_size().map(|times| usize::try_from(times.max(0)).unwrap_or(0)))
}

/// `items`, `times` times over.
fn smelt_py_repeated<T: Clone>(items: &[T], times: usize) -> Vec<T> { ::std::iter::repeat_n(items, times).flatten().cloned().collect() }

/// The items of `value` at the item type of the container they go into.
#[allow(dead_code)]
fn smelt_py_typed_items<T: SmeltPyTyped>(value: &SmeltPyValue) -> Result<Option<Vec<T>>, Box<dyn ::std::error::Error>> {
    Ok(smelt_py_iterated(value)?.iter().map(T::from_py_value).collect())
}

// @smelt:if smelt_list
fn smelt_py_change_list<T: SmeltPyTyped>(list: &SmeltList<T>, op: SmeltPyArithmetic, right: &SmeltPyValue) -> Option<Result<bool, Box<dyn ::std::error::Error>>> {
    match op {
        //~ `xs += ys` takes any iterable, where `xs + ys` takes a list.
        SmeltPyArithmetic::Add => Some(smelt_py_typed_items(right).map(|items| items.map(|items| list.clone().borrow_mut().extend(items)).is_some())),
        SmeltPyArithmetic::Mul => smelt_py_repetitions(right).map(|times| times.map(|times| {
            let items = smelt_py_repeated(&list.borrow(), times);
            *list.clone().borrow_mut() = items;
            true
        })),
        _ => None,
    }
}
// @smelt:end
/// `members` without those `op right` takes out; `None` when `right` is no set
/// or `op` is not `-`.
//~ Compared as Python values: `{1.0}` takes the `1` out of a `set[int]`.
//~ What is mutable in a function has no part in its hash, which is its address.
#[allow(dead_code, clippy::mutable_key_type)]
fn smelt_py_members_kept<T: SmeltPyTyped>(members: impl Iterator<Item = T>, op: SmeltPyArithmetic, right: &SmeltPyValue) -> Option<Vec<T>> {
    let (SmeltPyArithmetic::Sub, Some(SmeltPyParts::Set(taken))) = (op, right.parts()) else { return None };
    let taken = taken.into_iter().collect::<::std::collections::HashSet<SmeltPyValue>>();
    Some(members.filter(|member| !taken.contains(&member.clone().into_py_value())).collect())
}
// @smelt:if prim_set
fn smelt_py_change_set<T: SmeltPyTyped + Eq + ::std::hash::Hash>(set: &SmeltPrimSet<T>, op: SmeltPyArithmetic, right: &SmeltPyValue) -> Option<Result<bool, Box<dyn ::std::error::Error>>> {
    let members = set.store.borrow().entries.to_vec();
    let kept = smelt_py_members_kept(members.into_iter(), op, right)?;
    let mut set = set.clone();
    set.clear();
    set.extend(kept);
    Some(Ok(true))
}
// @smelt:end
// @smelt:if js_keyed
fn smelt_py_change_js_set<T: SmeltPyTyped + SmeltKey>(set: &SmeltJsSet<T>, op: SmeltPyArithmetic, right: &SmeltPyValue) -> Option<Result<bool, Box<dyn ::std::error::Error>>> {
    let kept = smelt_py_members_kept(set.iter(), op, right)?;
    let mut set = set.clone();
    set.clear();
    set.extend(kept);
    Some(Ok(true))
}
// @smelt:end
// @smelt:if py_collections
fn smelt_py_change_deque<T: SmeltPyTyped + PartialEq>(deque: &SmeltPyDeque<T>, op: SmeltPyArithmetic, right: &SmeltPyValue) -> Option<Result<bool, Box<dyn ::std::error::Error>>> {
    match op {
        SmeltPyArithmetic::Add => Some(smelt_py_typed_items(right).map(|items| {
            let Some(items) = items else { return false };
            for item in items { deque.append(item); }
            true
        })),
        SmeltPyArithmetic::Mul => smelt_py_repetitions(right).map(|times| times.map(|times| {
            let items = deque.store.borrow().items.iter().cloned().collect::<Vec<T>>();
            deque.clear();
            for item in smelt_py_repeated(&items, times) { deque.append(item); }
            true
        })),
        _ => None,
    }
}

/// The counts of a `Counter`; `None` for any other value.
fn smelt_py_counts(value: &SmeltPyValue) -> Option<SmeltPyCounter<SmeltPyValue>> { SmeltPyCounter::from_py_value(value) }

//~ `c += d` and `c -= d` count `d` in or out, then drop every count that is
//~ not positive, `c`'s own included. `d` may be any mapping of counts.
fn smelt_py_change_counter<K: SmeltPyTyped + SmeltKey>(counter: &SmeltPyCounter<K>, op: SmeltPyArithmetic, right: &SmeltPyValue) -> Option<Result<bool, Box<dyn ::std::error::Error>>> {
    if !matches!(op, SmeltPyArithmetic::Add | SmeltPyArithmetic::Sub) { return None; }
    let Some(SmeltPyParts::Dict(entries)) = right.parts() else {
        let message = format!("'{}' object has no attribute 'items'", smelt_py_operand_name(right));
        return Some(Err(SmeltPyException::new(&["AttributeError", "Exception", "BaseException"], vec![SmeltPyException::arg(&message)]).into_error()));
    };
    let counts = entries.iter().map(|(key, count)| Some((K::from_py_value(key)?, SmeltPyInt::from_py_value(count)?))).collect::<Option<Vec<_>>>();
    let Some(counts) = counts else { return Some(Ok(false)) };
    let mut store = counter.store.borrow_mut();
    for (key, count) in counts {
        let total = store.held_or(key, SmeltPyInt::default());
        *total = if op == SmeltPyArithmetic::Add { &*total + &count } else { &*total - &count };
    }
    store.retain(|count| *count > SmeltPyInt::Small(0));
    Some(Ok(true))
}
// @smelt:end

/// A tuple whose length is only known at run time.
#[derive(Clone)]
struct SmeltPyDynamicTuple(::std::rc::Rc<Vec<SmeltPyValue>>);

fn smelt_py_tuple_value(items: Vec<SmeltPyValue>) -> SmeltPyValue {
    SmeltPyValue::container(SmeltPyContainer {
        value: SmeltPyDynamicTuple(::std::rc::Rc::new(items)),
        name: "tuple",
        parts: |tuple| SmeltPyParts::Tuple(tuple.0.to_vec()),
        shown: None,
        identity: |_| None,
        change: None,
        // @smelt:if py_value_methods
        methods: None,
        item: None,
        // @smelt:if py_wide
        wide: None,
        // @smelt:end
        // @smelt:end
    })
}

impl SmeltPyOrder {
    const fn text(self) -> &'static str {
        match self { Self::Lt => "<", Self::Lte => "<=", Self::Gt => ">", Self::Gte => ">=" }
    }
    /// The order `right <op> left` asks for `left <self> right`.
    const fn reflected(self) -> Self {
        match self { Self::Lt => Self::Gt, Self::Lte => Self::Gte, Self::Gt => Self::Lt, Self::Gte => Self::Lte }
    }
    fn holds(self, ordering: Option<::std::cmp::Ordering>) -> bool {
        ordering.is_some_and(|ordering| match self { Self::Lt => ordering.is_lt(), Self::Lte => ordering.is_le(), Self::Gt => ordering.is_gt(), Self::Gte => ordering.is_ge() })
    }
}

/// `left <order> right` of two dynamic values.
#[allow(dead_code)]
fn smelt_py_order(order: SmeltPyOrder, left: &SmeltPyValue, right: &SmeltPyValue) -> Result<bool, Box<dyn ::std::error::Error>> {
    if let (Some(left), Some(right)) = (SmeltPyNumber::of(left), SmeltPyNumber::of(right)) {
        return Ok(order.holds(match (&left, &right) {
            (SmeltPyNumber::Int(left), SmeltPyNumber::Int(right)) => Some(left.cmp(right)),
            (SmeltPyNumber::Int(left), SmeltPyNumber::Float(right)) => left.cmp_f64(*right),
            (SmeltPyNumber::Float(left), SmeltPyNumber::Int(right)) => right.cmp_f64(*left).map(::std::cmp::Ordering::reverse),
            (SmeltPyNumber::Float(left), SmeltPyNumber::Float(right)) => left.partial_cmp(right),
        }));
    }
    if let (SmeltPyValue::Str(left), SmeltPyValue::Str(right)) = (left, right) {
        return Ok(order.holds(Some(left.cmp(right))));
    }
    let (left_parts, right_parts) = (left.parts(), right.parts());
    if let (Some(left), Some(right)) = (left_parts.as_ref().and_then(SmeltPyParts::members), right_parts.as_ref().and_then(SmeltPyParts::members)) {
        //~ A set is ordered by inclusion.
        let (small, large) = if matches!(order, SmeltPyOrder::Lt | SmeltPyOrder::Lte) { (left, right) } else { (right, left) };
        let strict = matches!(order, SmeltPyOrder::Lt | SmeltPyOrder::Gt);
        return Ok(small.iter().all(|member| large.contains(member)) && (!strict || small.len() < large.len()));
    }
    match (left_parts, right_parts) {
        (Some(SmeltPyParts::List(left)), Some(SmeltPyParts::List(right))) | (Some(SmeltPyParts::Tuple(left)), Some(SmeltPyParts::Tuple(right))) => {
            //~ The first items that differ decide; a prefix is the smaller.
            return match left.iter().zip(&right).find(|(left, right)| left != right) {
                Some((left, right)) => smelt_py_order(order, left, right),
                None => Ok(order.holds(Some(left.len().cmp(&right.len())))),
            };
        }
        _ => {}
    }
    //~ The left object's own method, then the right one's reflected method; the
    //~ right one first when its class is below that of the left one.
    let asked = |object: &SmeltPyValue, order: SmeltPyOrder, other: &SmeltPyValue| match object { SmeltPyValue::Object(object) => object.object_order(order, other), _ => None };
    let is_below = left.class_names().first().is_some_and(|class| right.class_names().iter().skip(1).any(|above| above == class));
    let reflected = || asked(right, order.reflected(), left);
    let answer = if is_below { reflected().or_else(|| asked(left, order, right)) } else { asked(left, order, right).or_else(reflected) };
    if let Some(answer) = answer {
        return answer;
    }
    // @smelt:if py_int_enum
    if let (Some(_), _) | (_, Some(_)) = (left.member_value(), right.member_value()) {
        return smelt_py_order(order, &left.member_value().unwrap_or_else(|| left.clone()), &right.member_value().unwrap_or_else(|| right.clone()));
    }
    // @smelt:end
    Err(smelt_py_type_error(&format!("'{}' not supported between instances of '{}' and '{}'", order.text(), smelt_py_operand_name(left), smelt_py_operand_name(right))))
}

/// `min(..)` or `max(..)`, which `name` says, of `candidates`, each with the value it is compared by:
/// the first one that no later one is less (greater) than.
#[allow(dead_code)]
fn smelt_py_extremum<K: SmeltPyTyped, T>(candidates: impl Iterator<Item = (K, T)>, order: SmeltPyOrder, name: &str) -> Result<T, Box<dyn ::std::error::Error>> {
    let mut best: Option<(K, T)> = None;
    for (key, item) in candidates {
        let is_better = best.as_ref().map_or(Ok(true), |(best_key, _)| key.smelt_order(order, best_key))?;
        if is_better {
            best = Some((key, item));
        }
    }
    best.map(|(_, item)| item).ok_or_else(|| smelt_py_value_error(&format!("{name}() iterable argument is empty")))
}

/// `len(value)` of a dynamic value.
#[allow(dead_code)]
fn smelt_py_len(value: &SmeltPyValue) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> {
    if let SmeltPyValue::Str(text) = value {
        return Ok(SmeltPyInt::from(text.chars().count()));
    }
    // @smelt:if py_value_methods
    //~ A container counts its items without a copy of them.
    if let SmeltPyValue::Object(object) = value && let Some(count) = object.object_method(&SmeltPyArguments::bare(value, "__len__"))? { return smelt_py_value_read(&count); }
    // @smelt:end
    if let Some(parts) = value.parts() { return Ok(SmeltPyInt::from(parts.len())); }
    // @smelt:if py_int_enum
    if let Some(text) = smelt_py_member_text(value) { return Ok(SmeltPyInt::from(text.chars().count())); }
    // @smelt:end
    match value {
        SmeltPyValue::Object(object) => object.object_measure(SmeltPyMeasure::Len),
        _ => None,
    }
    .map_or_else(
        || Err(smelt_py_type_error(&format!("object of type '{}' has no len()", smelt_py_operand_name(value)))),
        |answer| smelt_py_length_told(&answer?),
    )
}

/// The length that a `__len__` of the program answers.
fn smelt_py_length_told(answer: &SmeltPyValue) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> {
    match SmeltPyNumber::of(answer) {
        Some(SmeltPyNumber::Int(count)) if count.is_negative() => Err(smelt_py_value_error("__len__() should return >= 0")),
        Some(SmeltPyNumber::Int(count)) => Ok(count),
        _ => Err(smelt_py_type_error(&format!("'{}' object cannot be interpreted as an integer", smelt_py_operand_name(answer)))),
    }
}

/// The truth of a dynamic value, where a class of the program says its own: by its
/// `__bool__`, else its `__len__`.
#[allow(dead_code)]
fn smelt_py_truth(value: &SmeltPyValue) -> Result<bool, Box<dyn ::std::error::Error>> {
    let SmeltPyValue::Object(object) = value else { return Ok(value.truthy()) };
    match object.object_measure(SmeltPyMeasure::Truth).transpose()? {
        Some(SmeltPyValue::Bool(answer)) => return Ok(answer),
        Some(answer) => return Err(smelt_py_type_error(&format!("__bool__ should return bool, returned {}", answer.type_name()))),
        None => {}
    }
    object.object_measure(SmeltPyMeasure::Len).map_or_else(|| Ok(value.truthy()), |answer| Ok(smelt_py_length_told(&answer?)?.truthy()))
}

/// `abs(value)` of a dynamic value.
#[allow(dead_code)]
fn smelt_py_abs(value: &SmeltPyValue) -> Result<SmeltPyValue, Box<dyn ::std::error::Error>> { smelt_py_unary(SmeltPyMeasure::Abs, value) }

/// What the class of `value` answers for a conversion, by one of `measures`.
fn smelt_py_converted(value: &SmeltPyValue, measures: [SmeltPyMeasure; 2]) -> Option<Result<SmeltPyValue, Box<dyn ::std::error::Error>>> {
    let SmeltPyValue::Object(object) = value else { return None };
    measures.into_iter().find_map(|measure| object.object_measure(measure))
}

/// `int(value)` of a dynamic value.
#[allow(dead_code)]
fn smelt_py_to_int(value: &SmeltPyValue) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> {
    match SmeltPyNumber::of(value) {
        Some(SmeltPyNumber::Int(int)) => return Ok(int/*@if int_bools*/.plain()/*@end*/),
        Some(SmeltPyNumber::Float(float)) => return SmeltPyInt::from_f64(float),
        None => {}
    }
    if let Some(text) = String::from_py_value(value) { return SmeltPyInt::parse(&text, 10); }
    smelt_py_converted(value, [SmeltPyMeasure::Int, SmeltPyMeasure::Index]).map_or_else(
        || Err(smelt_py_type_error(&format!("int() argument must be a string, a bytes-like object or a real number, not '{}'", smelt_py_operand_name(value)))),
        |answer| smelt_py_value_read(&answer?),
    )
}

/// `float(value)` of a dynamic value.
#[allow(dead_code)]
fn smelt_py_to_float(value: &SmeltPyValue) -> Result<f64, Box<dyn ::std::error::Error>> {
    if let Some(number) = SmeltPyNumber::of(value) { return number.to_float(); }
    if let Some(text) = String::from_py_value(value) { return smelt_py_float_parse(&text); }
    let answer = smelt_py_converted(value, [SmeltPyMeasure::Float, SmeltPyMeasure::Index])
        .ok_or_else(|| smelt_py_type_error(&format!("float() argument must be a string or a real number, not '{}'", smelt_py_operand_name(value))))??;
    SmeltPyNumber::of(&answer).map_or_else(|| smelt_py_value_read(&answer), |number| number.to_float())
}

/// `abs(value)`, `-value`, `+value` or `~value` of a dynamic value.
#[allow(dead_code)]
fn smelt_py_unary(measure: SmeltPyMeasure, value: &SmeltPyValue) -> Result<SmeltPyValue, Box<dyn ::std::error::Error>> {
    match (measure, SmeltPyNumber::of(value)) {
        (SmeltPyMeasure::Abs, Some(SmeltPyNumber::Int(int))) => return Ok(SmeltPyValue::Int(int.abs())),
        (SmeltPyMeasure::Neg, Some(SmeltPyNumber::Int(int))) => return Ok(SmeltPyValue::Int(-&int)),
        (SmeltPyMeasure::Pos, Some(SmeltPyNumber::Int(int))) => return Ok(SmeltPyValue::Int(&int + &SmeltPyInt::from(0_i64))),
        (SmeltPyMeasure::Invert, Some(SmeltPyNumber::Int(int))) => return Ok(SmeltPyValue::Int(!&int)),
        (SmeltPyMeasure::Abs, Some(SmeltPyNumber::Float(float))) => return Ok(SmeltPyValue::Float(float.abs())),
        (SmeltPyMeasure::Neg, Some(SmeltPyNumber::Float(float))) => return Ok(SmeltPyValue::Float(-float)),
        (SmeltPyMeasure::Pos, Some(SmeltPyNumber::Float(float))) => return Ok(SmeltPyValue::Float(float)),
        _ => {}
    }
    if let SmeltPyValue::Object(object) = value && let Some(answer) = object.object_measure(measure) { return answer; }
    // @smelt:if py_collections
    if let Some(counts) = smelt_py_counts(value) {
        let none = SmeltPyCounter::default();
        match measure {
            SmeltPyMeasure::Pos => return Ok(counts.plus(&none).into_py_value()),
            SmeltPyMeasure::Neg => return Ok(none.minus(&counts).into_py_value()),
            _ => {}
        }
    }
    // @smelt:end
    let operator = match measure { SmeltPyMeasure::Neg => "unary -", SmeltPyMeasure::Pos => "unary +", SmeltPyMeasure::Invert => "unary ~", _ => "abs()" };
    Err(smelt_py_type_error(&format!("bad operand type for {operator}: '{}'", smelt_py_operand_name(value))))
}
// @smelt:item-end
