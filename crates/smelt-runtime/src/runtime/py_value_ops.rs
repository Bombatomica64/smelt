// Python's operators on values of no static type (`SmeltPyValue`): the
// arithmetic and the ordering an `Any` operand decides at run time.
//
// The rules are CPython's own, by the type each operand holds. A pair with no
// rule raises the `TypeError` CPython raises, with its message.

// @smelt:item SmeltPyArithmetic when py_value_ops
/// A binary operator of a dynamic value.
#[derive(Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum SmeltPyArithmetic { Add, Sub, Mul, Div }

/// An ordering comparison of a dynamic value.
#[derive(Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum SmeltPyOrder { Lt, Lte, Gt, Gte }

/// What a builtin asks of one dynamic value: `len(x)` or `abs(x)`.
#[derive(Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum SmeltPyMeasure { Len, Abs }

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
        match self { Self::Add => "+", Self::Sub => "-", Self::Mul => "*", Self::Div => "/" }
    }
    fn numbers(self, left: &SmeltPyNumber, right: &SmeltPyNumber) -> Result<SmeltPyValue, Box<dyn ::std::error::Error>> {
        if let (SmeltPyNumber::Int(left), SmeltPyNumber::Int(right)) = (left, right) {
            return Ok(match self {
                Self::Add => SmeltPyValue::Int(left + right),
                Self::Sub => SmeltPyValue::Int(left - right),
                Self::Mul => SmeltPyValue::Int(left * right),
                Self::Div => SmeltPyValue::Float(left.true_div(right)?),
            });
        }
        let (left, right) = (left.to_float()?, right.to_float()?);
        Ok(SmeltPyValue::Float(match self {
            Self::Add => left + right,
            Self::Sub => left - right,
            Self::Mul => left * right,
            Self::Div if right == 0.0 => return Err(smelt_py_zero_division("division by zero")),
            Self::Div => left / right,
        }))
    }
}

/// `left <op> right`; `suffix` is `=` for the in-place operator's messages.
#[allow(dead_code)]
fn smelt_py_operate(op: SmeltPyArithmetic, left: &SmeltPyValue, right: &SmeltPyValue, suffix: &str) -> Result<SmeltPyValue, Box<dyn ::std::error::Error>> {
    if let (Some(left), Some(right)) = (SmeltPyNumber::of(left), SmeltPyNumber::of(right)) {
        return op.numbers(&left, &right);
    }
    match op {
        SmeltPyArithmetic::Add => {
            if let (SmeltPyValue::Str(left), SmeltPyValue::Str(right)) = (left, right) {
                return Ok(SmeltPyValue::Str(format!("{left}{right}")));
            }
            if let SmeltPyValue::Object(object) = left && let Some(result) = object.object_add(right) {
                return result;
            }
            match (left.parts(), right.parts()) {
                // @smelt:if smelt_list
                (Some(SmeltPyParts::List(mut items)), Some(SmeltPyParts::List(more))) => { items.extend(more); return Ok(SmeltList::from(items).into_py_value()); }
                // @smelt:end
                // @smelt:if py_collections
                (Some(SmeltPyParts::Deque(mut items, maxlen)), Some(SmeltPyParts::Deque(more, _))) => { items.extend(more); return Ok(SmeltPyDeque::bounded(items.into(), maxlen).into_py_value()); }
                // @smelt:end
                (Some(SmeltPyParts::Tuple(mut items)), Some(SmeltPyParts::Tuple(more))) => { items.extend(more); return Ok(smelt_py_tuple_value(items)); }
                _ => {}
            }
            // @smelt:if py_collections
            if let (Some(left), Some(right)) = (smelt_py_counts(left), smelt_py_counts(right)) { return Ok(left.plus(&right).into_py_value()); }
            // @smelt:end
            if matches!(left.type_name(), "str" | "list" | "tuple" | "deque") {
                return Err(smelt_py_type_error(&format!("can only concatenate {0} (not \"{1}\") to {0}", left.type_name(), smelt_py_operand_name(right))));
            }
        }
        SmeltPyArithmetic::Mul => {
            let (sequence, count) = if SmeltPyNumber::of(left).is_some() { (right, left) } else { (left, right) };
            let is_sequence = matches!(sequence, SmeltPyValue::Str(_)) || matches!(sequence.parts(), Some(SmeltPyParts::List(_) | SmeltPyParts::Tuple(_) /*@if py_collections*/| SmeltPyParts::Deque(..)/*@end*/));
            if is_sequence {
                let Some(SmeltPyNumber::Int(count)) = SmeltPyNumber::of(count) else {
                    return Err(smelt_py_type_error(&format!("can't multiply sequence by non-int of type '{}'", count.type_name())));
                };
                let times = usize::try_from(count.to_size()?.max(0)).unwrap_or(0);
                match (sequence, sequence.parts()) {
                    (SmeltPyValue::Str(text), _) => return Ok(SmeltPyValue::Str(text.repeat(times))),
                    // @smelt:if smelt_list
                    (_, Some(SmeltPyParts::List(items))) => return Ok(SmeltList::from(smelt_py_repeated(&items, times)).into_py_value()),
                    // @smelt:end
                    // @smelt:if py_collections
                    (_, Some(SmeltPyParts::Deque(items, maxlen))) => return Ok(SmeltPyDeque::bounded(smelt_py_repeated(&items, times).into(), maxlen).into_py_value()),
                    // @smelt:end
                    (_, Some(SmeltPyParts::Tuple(items))) => return Ok(smelt_py_tuple_value(smelt_py_repeated(&items, times))),
                    _ => {}
                }
            }
        }
        SmeltPyArithmetic::Sub => {
            // @smelt:if py_collections
            if let (Some(left), Some(right)) = (smelt_py_counts(left), smelt_py_counts(right)) { return Ok(left.minus(&right).into_py_value()); }
            // @smelt:end
            // @smelt:if prim_set
            let (minuend, subtrahend) = (left.parts(), right.parts());
            if let (Some(members), Some(taken)) = (minuend.as_ref().and_then(SmeltPyParts::members), subtrahend.as_ref().and_then(SmeltPyParts::members)) {
                return Ok(members.iter().filter(|member| !taken.contains(member)).cloned().collect::<SmeltPrimSet<SmeltPyValue>>().into_py_value());
            }
            // @smelt:end
        }
        SmeltPyArithmetic::Div => {}
    }
    Err(smelt_py_type_error(&format!("unsupported operand type(s) for {}{suffix}: '{}' and '{}'", op.text(), smelt_py_operand_name(left), smelt_py_operand_name(right))))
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
        SmeltPyArithmetic::Sub | SmeltPyArithmetic::Div => None,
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
fn smelt_py_change_js_set<T: SmeltPyTyped + SmeltJsMember>(set: &SmeltJsSet<T>, op: SmeltPyArithmetic, right: &SmeltPyValue) -> Option<Result<bool, Box<dyn ::std::error::Error>>> {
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
        SmeltPyArithmetic::Sub | SmeltPyArithmetic::Div => None,
    }
}

/// The counts of a `Counter`; `None` for any other value.
fn smelt_py_counts(value: &SmeltPyValue) -> Option<SmeltPyCounter<SmeltPyValue>> { SmeltPyCounter::from_py_value(value) }

//~ `c += d` and `c -= d` count `d` in or out, then drop every count that is
//~ not positive, `c`'s own included. `d` may be any mapping of counts.
fn smelt_py_change_counter<K: SmeltPyTyped + Eq + ::std::hash::Hash>(counter: &SmeltPyCounter<K>, op: SmeltPyArithmetic, right: &SmeltPyValue) -> Option<Result<bool, Box<dyn ::std::error::Error>>> {
    if !matches!(op, SmeltPyArithmetic::Add | SmeltPyArithmetic::Sub) { return None; }
    let Some(SmeltPyParts::Dict(entries)) = right.parts() else {
        let message = format!("'{}' object has no attribute 'items'", smelt_py_operand_name(right));
        return Some(Err(SmeltPyException::new(&["AttributeError", "Exception", "BaseException"], vec![SmeltPyException::arg(&message)]).into_error()));
    };
    let counts = entries.iter().map(|(key, count)| Some((K::from_py_value(key)?, SmeltPyInt::from_py_value(count)?))).collect::<Option<Vec<_>>>();
    let Some(counts) = counts else { return Some(Ok(false)) };
    let mut store = counter.store.borrow_mut();
    for (key, count) in counts {
        let total = store.entry(key).or_default();
        *total = if op == SmeltPyArithmetic::Add { &*total + &count } else { &*total - &count };
    }
    store.retain(|_, count| *count > SmeltPyInt::Small(0));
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
    Err(smelt_py_type_error(&format!("'{}' not supported between instances of '{}' and '{}'", order.text(), smelt_py_operand_name(left), smelt_py_operand_name(right))))
}

/// `left < right` in a sort, where the values answer it. What it raises is kept
/// in `raised`, after which nothing more is compared.
#[allow(dead_code)]
fn smelt_py_less<T: SmeltPyTyped>(raised: &mut Option<Box<dyn ::std::error::Error>>, left: &T, right: &T) -> bool {
    raised.is_none() && left.smelt_order(SmeltPyOrder::Lt, right).unwrap_or_else(|error| { *raised = Some(error); false })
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
    match value {
        SmeltPyValue::Object(object) => object.object_measure(SmeltPyMeasure::Len),
        _ => None,
    }
    .map_or_else(
        || Err(smelt_py_type_error(&format!("object of type '{}' has no len()", smelt_py_operand_name(value)))),
        |answer| smelt_py_value_read(&answer?),
    )
}

/// `abs(value)` of a dynamic value.
#[allow(dead_code)]
fn smelt_py_abs(value: &SmeltPyValue) -> Result<SmeltPyValue, Box<dyn ::std::error::Error>> {
    match SmeltPyNumber::of(value) {
        Some(SmeltPyNumber::Int(int)) => return Ok(SmeltPyValue::Int(int.abs())),
        Some(SmeltPyNumber::Float(float)) => return Ok(SmeltPyValue::Float(float.abs())),
        None => {}
    }
    match value {
        SmeltPyValue::Object(object) => object.object_measure(SmeltPyMeasure::Abs),
        _ => None,
    }
    .unwrap_or_else(|| Err(smelt_py_type_error(&format!("bad operand type for abs(): '{}'", smelt_py_operand_name(value)))))
}
// @smelt:item-end
