// Python's operators on values of no static type (`SmeltPyValue`): the
// arithmetic and the ordering an `Any` operand decides at run time.
//
// The rules are CPython's own, by the type each operand holds. A pair with no
// rule raises the `TypeError` CPython raises, with its message.

// @smelt:item SmeltPyArithmetic when py_value_ops
/// A binary operator of a dynamic value.
#[derive(Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
enum SmeltPyArithmetic { Add, Sub, Mul, Div }

/// An ordering comparison of a dynamic value.
#[derive(Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
enum SmeltPyOrder { Lt, Lte, Gt, Gte }

/// The number an operand is; a `bool` is the `int` it counts as.
enum SmeltPyNumber { Int(SmeltPyInt), Float(f64) }

impl SmeltPyNumber {
    fn of(value: &SmeltPyValue) -> Option<Self> {
        match value {
            SmeltPyValue::Bool(flag) => Some(Self::Int(SmeltPyInt::from(*flag))),
            SmeltPyValue::Int(int) => Some(Self::Int(int.clone())),
            SmeltPyValue::Float(float) => Some(Self::Float(*float)),
            _ => None,
        }
    }
    fn to_float(&self) -> Result<f64, Box<dyn ::std::error::Error>> {
        match self { Self::Int(int) => int.to_f64(), Self::Float(float) => Ok(*float) }
    }
}

fn smelt_py_type_error(message: &str) -> Box<dyn ::std::error::Error> {
    SmeltPyException::new(&["TypeError", "Exception", "BaseException"], vec![SmeltPyException::arg(&message.to_owned())]).into_error()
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
                (Some(SmeltPyParts::Tuple(mut items)), Some(SmeltPyParts::Tuple(more))) => { items.extend(more); return Ok(smelt_py_tuple_value(items)); }
                _ => {}
            }
            if matches!(left.type_name(), "str" | "list" | "tuple") && suffix.is_empty() {
                return Err(smelt_py_type_error(&format!("can only concatenate {0} (not \"{1}\") to {0}", left.type_name(), right.type_name())));
            }
        }
        SmeltPyArithmetic::Mul => {
            let (sequence, count) = if SmeltPyNumber::of(left).is_some() { (right, left) } else { (left, right) };
            let is_sequence = matches!(sequence, SmeltPyValue::Str(_)) || matches!(sequence.parts(), Some(SmeltPyParts::List(_) | SmeltPyParts::Tuple(_)));
            if is_sequence {
                let Some(SmeltPyNumber::Int(count)) = SmeltPyNumber::of(count) else {
                    return Err(smelt_py_type_error(&format!("can't multiply sequence by non-int of type '{}'", count.type_name())));
                };
                let times = usize::try_from(count.to_size()?.max(0)).unwrap_or(0);
                let repeat = |items: Vec<SmeltPyValue>| ::std::iter::repeat_n(items, times).flatten().collect::<Vec<_>>();
                match (sequence, sequence.parts()) {
                    (SmeltPyValue::Str(text), _) => return Ok(SmeltPyValue::Str(text.repeat(times))),
                    // @smelt:if smelt_list
                    (_, Some(SmeltPyParts::List(items))) => return Ok(SmeltList::from(repeat(items)).into_py_value()),
                    // @smelt:end
                    (_, Some(SmeltPyParts::Tuple(items))) => return Ok(smelt_py_tuple_value(repeat(items))),
                    _ => {}
                }
            }
        }
        SmeltPyArithmetic::Sub => {
            // @smelt:if prim_set
            if let (Some(SmeltPyParts::Set(members)), Some(SmeltPyParts::Set(taken))) = (left.parts(), right.parts()) {
                return Ok(members.into_iter().filter(|member| !taken.contains(member)).collect::<SmeltPrimSet<SmeltPyValue>>().into_py_value());
            }
            // @smelt:end
        }
        SmeltPyArithmetic::Div => {}
    }
    Err(smelt_py_type_error(&format!("unsupported operand type(s) for {}{suffix}: '{}' and '{}'", op.text(), left.type_name(), right.type_name())))
}

/// `left <op> right` of two dynamic values.
#[allow(dead_code)]
fn smelt_py_arithmetic(op: SmeltPyArithmetic, left: &SmeltPyValue, right: &SmeltPyValue) -> Result<SmeltPyValue, Box<dyn ::std::error::Error>> { smelt_py_operate(op, left, right, "") }

/// `left <op>= right`: the value the name is bound to afterwards. A mutable
/// container is changed in place, so every other name of it sees the change.
#[allow(dead_code)]
fn smelt_py_arithmetic_in_place(op: SmeltPyArithmetic, left: &SmeltPyValue, right: &SmeltPyValue) -> Result<SmeltPyValue, Box<dyn ::std::error::Error>> {
    // @smelt:if smelt_list
    //~ `xs += ys` takes any iterable, where `xs + ys` takes a list.
    let extended = match (op, left.parts(), right) {
        (SmeltPyArithmetic::Add, Some(SmeltPyParts::List(_)), SmeltPyValue::Str(text)) => Some(text.chars().map(|character| SmeltPyValue::Str(character.to_string())).collect()),
        (SmeltPyArithmetic::Add, Some(SmeltPyParts::List(_)), other) => match other.parts() {
            Some(SmeltPyParts::Tuple(items) | SmeltPyParts::Set(items) /*@if py_collections*/| SmeltPyParts::Deque(items)/*@end*/) => Some(items),
            Some(SmeltPyParts::Dict(entries)) => Some(entries.into_iter().map(|(key, _)| key).collect::<Vec<_>>()),
            Some(SmeltPyParts::List(_)) => None,
            None => return Err(smelt_py_type_error(&format!("'{}' object is not iterable", other.type_name()))),
        },
        _ => None,
    };
    let extended = extended.map(|items| SmeltList::from(items).into_py_value());
    let right = extended.as_ref().unwrap_or(right);
    // @smelt:end
    let result = smelt_py_operate(op, left, right, "=")?;
    let SmeltPyValue::Object(object) = left else { return Ok(result); };
    match object.replace_contents(&result) {
        None => Ok(result),
        Some(true) => Ok(left.clone()),
        Some(false) => Err(smelt_py_type_error(&format!("this {} is typed and cannot hold the new items", left.type_name()))),
    }
}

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
        replace: None,
    })
}

impl SmeltPyOrder {
    const fn text(self) -> &'static str {
        match self { Self::Lt => "<", Self::Lte => "<=", Self::Gt => ">", Self::Gte => ">=" }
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
    match (left.parts(), right.parts()) {
        (Some(SmeltPyParts::List(left)), Some(SmeltPyParts::List(right))) | (Some(SmeltPyParts::Tuple(left)), Some(SmeltPyParts::Tuple(right))) => {
            //~ The first items that differ decide; a prefix is the smaller.
            return match left.iter().zip(&right).find(|(left, right)| left != right) {
                Some((left, right)) => smelt_py_order(order, left, right),
                None => Ok(order.holds(Some(left.len().cmp(&right.len())))),
            };
        }
        (Some(SmeltPyParts::Set(left)), Some(SmeltPyParts::Set(right))) => {
            //~ A set is ordered by inclusion.
            let (small, large) = if matches!(order, SmeltPyOrder::Lt | SmeltPyOrder::Lte) { (&left, &right) } else { (&right, &left) };
            let strict = matches!(order, SmeltPyOrder::Lt | SmeltPyOrder::Gt);
            return Ok(small.iter().all(|member| large.contains(member)) && (!strict || small.len() < large.len()));
        }
        _ => {}
    }
    Err(smelt_py_type_error(&format!("'{}' not supported between instances of '{}' and '{}'", order.text(), left.type_name(), right.type_name())))
}
// @smelt:item-end
