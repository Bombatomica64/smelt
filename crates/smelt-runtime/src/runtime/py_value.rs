// A Python value of no static type: what an `Any` or an `object` slot holds.
//
// It is Python's own value model, not JavaScript's (`SmeltUnknown`): an `int`
// is not a `float`, `True` prints as `True`, there is one `None`, and `==`
// compares numbers by value and everything else by its own type. Only the named
// crossings at the end of this file move a value between the two.
//
// A scalar is stored by value. Everything else is stored AS ITSELF, the same
// handle its typed slot holds: a list put in an `Any` and appended to
// afterwards is one list, as it is in Python, and reading it back at its own
// type answers that list.

// @smelt:item SmeltPyValue when py_value
/// A Python value whose type is only known at run time.
#[derive(Clone, Default)]
#[allow(dead_code)]
pub enum SmeltPyValue {
    #[default]
    None,
    Bool(bool),
    Int(SmeltPyInt),
    Float(f64),
    Str(String),
    //~ Any other value, held as the typed value it is.
    Object(::std::rc::Rc<dyn SmeltPyObject>),
    Callable(SmeltPyCallable),
}

/// A typed value held behind a [`SmeltPyValue`].
#[allow(dead_code)]
pub trait SmeltPyObject {
    // @smelt:if unknown
    //~ The object as JavaScript sees it, for a TypeScript reader.
    fn js_value(&self) -> SmeltUnknown;
    // @smelt:end
    //~ The typed value, for the checked read of a slot of its type.
    fn stored(&self) -> &dyn ::std::any::Any;
    fn type_name(&self) -> &'static str;
    //~ The names of a program class and of the classes above it.
    fn class_names(&self) -> &'static [&'static str] { &[] }
    fn object_repr(&self) -> String;
    fn object_str(&self) -> String { self.object_repr() }
    fn object_truthy(&self) -> bool { true }
    //~ The items of a builtin container; `None` for any other object.
    fn parts(&self) -> Option<SmeltPyParts> { None }
    //~ What `is` compares: the address or id of a mutable object, `None` for
    //~ an immutable one, whose `is` answers what its contents do.
    fn identity(&self) -> Option<usize>;
    // @smelt:if py_value_ops
    //~ `self <op>= right` done on the object itself: whether its typed store
    //~ could hold the new items, or `None` when it has no such operator.
    fn change_in_place(&self, _op: SmeltPyArithmetic, _right: &SmeltPyValue) -> Option<Result<bool, Box<dyn ::std::error::Error>>> { None }
    // @smelt:end
    // @smelt:if py_value_ops
    //~ The object's own `__add__`; `None` when it has none for this operand.
    fn object_operate(&self, _op: SmeltPyArithmetic, _side: SmeltPySide, _other: &SmeltPyValue) -> Option<Result<SmeltPyValue, Box<dyn ::std::error::Error>>> { None }
    //~ The object's own `__lt__` or another order; `None` when it has none for
    //~ this operand.
    fn object_order(&self, _order: SmeltPyOrder, _other: &SmeltPyValue) -> Option<Result<bool, Box<dyn ::std::error::Error>>> { None }
    //~ The object's own `__len__` or `__abs__`; `None` when it has none.
    fn object_measure(&self, _measure: SmeltPyMeasure) -> Option<Result<SmeltPyValue, Box<dyn ::std::error::Error>>> { None }
    // @smelt:end
    // @smelt:if py_value_methods
    //~ What the object's own method answers; `None` when it has none so called.
    fn object_method(&self, _call: &SmeltPyArguments<'_>) -> SmeltPyAnswer { Ok(None) }
    //~ The item of a `list` or a `dict` under `key`; `None` when it has none, and
    //~ for any other object, whose methods say.
    fn object_item(&self, _key: &SmeltPyValue) -> Option<SmeltPyValue> { None }
    // @smelt:end
    // @smelt:if py_wide
    //~ The container of dynamic values that holds this one's content, made when
    //~ there is none and `how` asks for it.
    fn widened(&self, _how: SmeltPyWiden) -> Option<SmeltPyValue> { None }
    // @smelt:end
    // @smelt:if py_int_enum
    //~ The `int` an `IntEnum` member also is, or the `str` a `StrEnum` one is.
    fn member_value(&self) -> Option<SmeltPyValue> { None }
    // @smelt:end
    // @smelt:if py_typed_params
    //~ What `==` compares of a generic dataclass, whose instances at two type
    //~ arguments (`Box[int]` and `Box[float]`) are of two Rust types.
    fn compared_fields(&self) -> Option<Vec<SmeltPyValue>> { None }
    // @smelt:end
    // @smelt:if py_object_eq
    //~ What the object's own `__eq__` says of another value.
    fn object_asks(&self, _other: &SmeltPyValue) -> SmeltPyAsked { SmeltPyAsked::Unwritten }
    // @smelt:end
    // @smelt:if py_object_hash
    //~ What its hash is made of. Raises when it cannot be hashed.
    fn hashed_as(&self) -> SmeltPyHashed { SmeltPyHashed::Identity }
    // @smelt:end
    //~ `==` with an object of the same Rust type; containers never ask.
    fn object_eq(&self, other: &dyn SmeltPyObject) -> bool;
}

/// A builtin type `isinstance` tests a dynamic value for.
#[derive(Clone, Copy)]
#[allow(dead_code)]
pub enum SmeltPyBuiltin { Int, Float, Str, Bool, List, Dict, Set, Tuple/*@if py_frozen_set*/, FrozenSet/*@end*//*@if py_range_object*/, Range/*@end*/ }

/// The contents of a builtin container, each at its dynamic value.
#[allow(dead_code)]
pub enum SmeltPyParts {
    List(Vec<SmeltPyValue>),
    Tuple(Vec<SmeltPyValue>),
    Set(Vec<SmeltPyValue>),
    Dict(Vec<(SmeltPyValue, SmeltPyValue)>),
    // @smelt:if py_collections
    //~ A `collections.deque` and its `maxlen`, which equals no list.
    Deque(Vec<SmeltPyValue>, Option<usize>),
    // @smelt:end
    // @smelt:if py_value_methods
    //~ What a view of a dictionary shows of it now.
    View(SmeltPyViewed, Vec<SmeltPyValue>),
    // @smelt:end
    // @smelt:if py_range_object
    Range(SmeltPyRangeObject),
    // @smelt:end
}

#[allow(dead_code)]
impl SmeltPyParts {
    fn repr(&self) -> String {
        let join = |items: &[SmeltPyValue]| items.iter().map(SmeltPyRepr::py_repr).collect::<Vec<_>>().join(", ");
        match self {
            Self::List(items) /*@if py_value_methods*/| Self::View(_, items) /*@end*/=> format!("[{}]", join(items)),
            Self::Tuple(items) if items.len() == 1 => format!("({},)", join(items)),
            Self::Tuple(items) => format!("({})", join(items)),
            Self::Set(items) if items.is_empty() => "set()".to_owned(),
            Self::Set(items) => format!("{{{}}}", join(items)),
            // @smelt:if py_collections
            Self::Deque(items, _) => format!("deque([{}])", join(items)),
            // @smelt:end
            // @smelt:if py_range_object
            Self::Range(range) => range.py_repr(),
            // @smelt:end
            Self::Dict(entries) => format!("{{{}}}", entries.iter().map(|(key, value)| format!("{}: {}", key.py_repr(), value.py_repr())).collect::<Vec<_>>().join(", ")),
        }
    }
    // @smelt:if unknown
    //~ The array or the record JavaScript reads it as.
    fn into_js(self) -> SmeltUnknown {
        match self {
            Self::List(items) | Self::Tuple(items) | Self::Set(items) /*@if py_value_methods*/| Self::View(_, items) /*@end*/=> items.into_iter().map(SmeltPyValue::into_js).collect::<Vec<SmeltUnknown>>().into_smelt_unknown(),
            // @smelt:if py_collections
            Self::Deque(items, _) => Self::List(items).into_js(),
            // @smelt:end
            // @smelt:if py_range_object
            Self::Range(range) => range.into_smelt_unknown(),
            // @smelt:end
            Self::Dict(entries) => SmeltUnknown::Object(SmeltObject::new(entries.into_iter().map(|(key, value)| (smelt_property_key(&key.into_js()), value.into_js())).collect())),
        }
    }
    // @smelt:end
    // @smelt:if py_range_object
    fn len(&self) -> usize {
    // @smelt:else
//=     const fn len(&self) -> usize {
    // @smelt:end
        match self {
            Self::List(items) | Self::Tuple(items) | Self::Set(items) /*@if py_collections*/| Self::Deque(items, _) /*@end*//*@if py_value_methods*/| Self::View(_, items) /*@end*/=> items.len(),
            Self::Dict(entries) => entries.len(),
            // @smelt:if py_range_object
            Self::Range(range) => range.len().ok().and_then(|len| usize::try_from(len).ok()).unwrap_or(usize::MAX),
            // @smelt:end
        }
    }
    //~ What a loop over it gives.
    fn into_items(self) -> Vec<SmeltPyValue> {
        match self {
            Self::List(items) | Self::Tuple(items) | Self::Set(items) /*@if py_collections*/| Self::Deque(items, _) /*@end*//*@if py_value_methods*/| Self::View(_, items) /*@end*/=> items,
            Self::Dict(entries) => entries.into_iter().map(|(key, _)| key).collect(),
            // @smelt:if py_range_object
            Self::Range(range) => range.items().to_vec().into_iter().map(SmeltPyValue::Int).collect(),
            // @smelt:end
        }
    }
    //~ The members of a set, and of a view that compares as one: that of a
    //~ dictionary's keys or of its items.
    fn members(&self) -> Option<&[SmeltPyValue]> {
        match self {
            Self::Set(items) /*@if py_value_methods*/| Self::View(SmeltPyViewed::Keys | SmeltPyViewed::Items, items) /*@end*/=> Some(items),
            _ => None,
        }
    }
}

//~ A list equals a list and a tuple a tuple, item by item; a set and a dict
//~ compare without order.
impl PartialEq for SmeltPyParts {
    fn eq(&self, other: &Self) -> bool {
        if let (Some(left), Some(right)) = (self.members(), other.members()) { return left.len() == right.len() && left.iter().all(|item| right.contains(item)); }
        match (self, other) {
            (Self::List(left), Self::List(right)) | (Self::Tuple(left), Self::Tuple(right)) /*@if py_collections*/| (Self::Deque(left, _), Self::Deque(right, _)) /*@end*/=> left == right,
            (Self::Dict(left), Self::Dict(right)) => left.len() == right.len() && left.iter().all(|entry| right.iter().any(|other| entry == other)),
            // @smelt:if py_range_object
            (Self::Range(left), Self::Range(right)) => left == right,
            // @smelt:end
            _ => false,
        }
    }
}

/// A builtin container held as itself.
struct SmeltPyContainer<T> {
    value: T,
    name: &'static str,
    parts: fn(&T) -> SmeltPyParts,
    //~ Its `repr`, when that is not what the kind of its parts writes.
    shown: Option<fn(&T) -> String>,
    identity: fn(&T) -> Option<usize>,
    // @smelt:if py_value_ops
    //~ Its in-place operators; `None` for a container without any.
    change: Option<SmeltPyChange<T>>,
    // @smelt:end
    // @smelt:if py_value_methods
    //~ Its methods; `None` for a container without any of its own.
    methods: Option<SmeltPyMethods<T>>,
    //~ The item a key names, without a call by name; `None` for a container that
    //~ leaves every read to its methods.
    item: Option<fn(&T, &SmeltPyValue) -> Option<SmeltPyValue>>,
    // @smelt:end
    // @smelt:if py_wide
    //~ The container of dynamic values that holds its content (`py_wide.rs`),
    //~ made when there is none and the question asks for it. `None` for a container
    //~ that cannot be changed.
    wide: Option<fn(&T, SmeltPyWiden) -> Option<SmeltPyValue>>,
    // @smelt:end
}

impl<T: 'static> SmeltPyObject for SmeltPyContainer<T> {
    // @smelt:if unknown
    fn js_value(&self) -> SmeltUnknown { self.content().into_js() }
    // @smelt:end
    fn stored(&self) -> &dyn ::std::any::Any { &self.value }
    fn type_name(&self) -> &'static str { self.name }
    fn object_repr(&self) -> String { /*@if py_wide*/if let Some(wide) = self.widened(SmeltPyWiden::Held) { return wide.py_repr(); } /*@end*/self.shown.map_or_else(|| (self.parts)(&self.value).repr(), |shown| shown(&self.value)) }
    fn object_truthy(&self) -> bool { self.content().len() != 0 }
    fn parts(&self) -> Option<SmeltPyParts> { Some(self.content()) }
    fn identity(&self) -> Option<usize> { /*@if py_typed_dict & py_wide*/if let Some(SmeltPyValue::Object(wide)) = self.widened(SmeltPyWiden::Held) { return wide.identity(); } /*@end*/(self.identity)(&self.value) }
    // @smelt:if py_value_ops
    fn change_in_place(&self, op: SmeltPyArithmetic, right: &SmeltPyValue) -> Option<Result<bool, Box<dyn ::std::error::Error>>> {
        // @smelt:if py_wide
        if let Some(wide) = self.widened(SmeltPyWiden::Held) { return wide.changed_in_place(op, right); }
        // @smelt:end
        let changed = self.change.and_then(|change| change(&self.value, op, right));
        // @smelt:if py_wide
        if matches!(changed, Some(Ok(false))) && let Some(wide) = self.widened(SmeltPyWiden::Moved) { return wide.changed_in_place(op, right); }
        // @smelt:end
        changed
    }
    // @smelt:end
    // @smelt:if py_value_methods
    fn object_method(&self, call: &SmeltPyArguments<'_>) -> SmeltPyAnswer {
        // @smelt:if py_wide
        if let Some(wide) = self.widened(SmeltPyWiden::Held) { return wide.answered(call); }
        // @smelt:end
        let answer = self.methods.map_or(Ok(None), |methods| methods(&self.value, call));
        // @smelt:if py_wide
        if matches!(&answer, Err(error) if error.is::<SmeltPyMisfit>()) && let Some(wide) = self.widened(SmeltPyWiden::Moved) { return wide.answered(call); }
        // @smelt:end
        answer
    }
    fn object_item(&self, key: &SmeltPyValue) -> Option<SmeltPyValue> {
        // @smelt:if py_wide
        if let Some(SmeltPyValue::Object(wide)) = self.widened(SmeltPyWiden::Held) { return wide.object_item(key); }
        // @smelt:end
        self.item.and_then(|item| item(&self.value, key))
    }
    // @smelt:end
    // @smelt:if py_wide
    fn widened(&self, how: SmeltPyWiden) -> Option<SmeltPyValue> { self.wide.and_then(|wide| wide(&self.value, how)) }
    // @smelt:end
    fn object_eq(&self, _other: &dyn SmeltPyObject) -> bool { false }
}

#[allow(dead_code)]
impl<T: 'static> SmeltPyContainer<T> {
    fn content(&self) -> SmeltPyParts { /*@if py_wide*/if let Some(content) = self.widened(SmeltPyWiden::Held).and_then(|wide| wide.parts()) { return content; } /*@end*/(self.parts)(&self.value) }
}

/// A function held as itself, with the dynamic call a slot of another callable
/// type reaches it through.
#[derive(Clone)]
#[allow(dead_code)]
pub struct SmeltPyCallable {
    //~ The typed handle, `Rc<dyn Fn(..)>` behind `Any`.
    typed: ::std::rc::Rc<dyn ::std::any::Any>,
    //~ The address of the function, which is its identity.
    address: usize,
    // @smelt:if function_identity
    //~ What the program notes about the function.
    identity: SmeltFunctionIdentity,
    // @smelt:end
    call: ::std::rc::Rc<dyn Fn(Vec<SmeltPyValue>) -> Result<SmeltPyValue, Box<dyn ::std::error::Error>>>,
}

#[allow(dead_code)]
impl SmeltPyValue {
    fn type_name(&self) -> &'static str {
        match self {
            Self::None => "NoneType",
            Self::Bool(_) => "bool",
            Self::Int(_) => "int",
            Self::Float(_) => "float",
            Self::Str(_) => "str",
            Self::Object(object) => object.type_name(),
            Self::Callable(_) => "function",
        }
    }
    //~ `isinstance` with a builtin type: a `bool` is an `int`, an `int` is no
    //~ `float`, and a `Counter` is a `dict`.
    fn is_builtin(&self, builtin: SmeltPyBuiltin) -> bool {
        match (self, builtin) {
            (Self::Bool(_), SmeltPyBuiltin::Bool | SmeltPyBuiltin::Int)
            | (Self::Int(_), SmeltPyBuiltin::Int)
            | (Self::Float(_), SmeltPyBuiltin::Float)
            | (Self::Str(_), SmeltPyBuiltin::Str) => true,
            // @smelt:if py_int_enum
            (Self::Object(object), SmeltPyBuiltin::Int) => matches!(object.member_value(), Some(Self::Int(_))),
            (Self::Object(object), SmeltPyBuiltin::Str) => matches!(object.member_value(), Some(Self::Str(_))),
            // @smelt:end
            // @smelt:if py_frozen_set
            (Self::Object(_), SmeltPyBuiltin::FrozenSet) => self.is_frozen_set(),
            (Self::Object(_), SmeltPyBuiltin::Set) if self.is_frozen_set() => false,
            // @smelt:end
            (Self::Object(object), _) => matches!(
                (object.parts(), builtin),
                (Some(SmeltPyParts::List(_)), SmeltPyBuiltin::List)
                    | (Some(SmeltPyParts::Tuple(_)), SmeltPyBuiltin::Tuple)
                    | (Some(SmeltPyParts::Set(_)), SmeltPyBuiltin::Set)
                    | (Some(SmeltPyParts::Dict(_)), SmeltPyBuiltin::Dict)/*@if py_range_object*/ | (Some(SmeltPyParts::Range(_)), SmeltPyBuiltin::Range)/*@end*/
            ),
            _ => false,
        }
    }
    //~ `isinstance` with a class of the program.
    fn is_instance(&self, classes: &[&str]) -> bool {
        match self { Self::Object(object) => object.class_names().iter().any(|name| classes.contains(name)), _ => false }
    }
    fn truthy(&self) -> bool {
        match self {
            Self::None => false,
            Self::Bool(value) => *value,
            Self::Int(value) => value.truthy(),
            Self::Float(value) => *value != 0.0,
            Self::Str(value) => !value.is_empty(),
            // @smelt:if py_int_enum
            Self::Object(object) => object.member_value().map_or_else(|| object.object_truthy(), |value| value.truthy()),
            // @smelt:else
//=             Self::Object(object) => object.object_truthy(),
            // @smelt:end
            Self::Callable(_) => true,
        }
    }
    // @smelt:if py_int_enum
    //~ The value a member of an `IntEnum` or a `StrEnum` is, as an operand reads it.
    fn member_value(&self) -> Option<Self> {
        match self { Self::Object(object) => object.member_value(), _ => None }
    }
    //~ The value such a member hashes as: what its own `__hash__` answers, or the
    //~ value it is. `None` also for one that cannot be hashed.
    #[allow(dead_code)]
    fn member_hashed(&self) -> Option<Self> {
        let value = self.member_value()?;
        // @smelt:if py_object_hash
        if let Self::Object(object) = self {
            match object.hashed_as() {
                SmeltPyHashed::Answer(own) => return Some(own),
                SmeltPyHashed::Unhashable => return None,
                SmeltPyHashed::Identity | SmeltPyHashed::Fields(_) => {}
            }
        }
        // @smelt:end
        Some(value)
    }
    // @smelt:end
    fn container<T: 'static>(container: SmeltPyContainer<T>) -> Self {
        Self::Object(::std::rc::Rc::new(container))
    }
    //~ Python's `is`. Two equal immutable values of one type are the same
    //~ object as far as this port can tell.
    fn is_same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Object(left), Self::Object(right)) => match (left.identity(), right.identity()) {
                (Some(left), Some(right)) => left == right,
                (None, None) => self.py_eq(other),
                _ => false,
            },
            _ => self.type_name() == other.type_name() && self == other,
        }
    }
    //~ Python's `==`: `True == 1 == 1.0`, and no other scalar equals one of
    //~ another type.
    fn py_eq(&self, other: &Self) -> bool {
        // @smelt:if py_object_eq
        let asked = |one: &Self, another: &Self| if let Self::Object(object) = one { object.object_asks(another) } else { SmeltPyAsked::Unwritten };
        //~ An instance of a class below the left one's is asked first.
        let is_below = self.class_names().first().is_some_and(|class| other.class_names().iter().skip(1).any(|above| above == class));
        let (first, second) = if is_below { (other, self) } else { (self, other) };
        let said = asked(first, second);
        if let SmeltPyAsked::Answer(answer) = said {
            return answer;
        }
        match (said, asked(second, first)) {
            (_, SmeltPyAsked::Answer(answer)) => return answer,
            //~ Neither has anything else to compare by, and one object is of one
            //~ class, which answers for its own.
            (SmeltPyAsked::Declined, SmeltPyAsked::Declined) => return false,
            _ => {}
        }
        // @smelt:end
        // @smelt:if py_int_enum
        if let Some(value) = self.member_value() {
            return value.py_eq(other);
        }
        if let Some(value) = other.member_value() {
            return self.py_eq(&value);
        }
        // @smelt:end
        match (self, other) {
            (Self::None, Self::None) => true,
            (Self::Str(left), Self::Str(right)) => left == right,
            (Self::Float(left), Self::Float(right)) => left == right,
            (Self::Bool(left), Self::Bool(right)) => left == right,
            (Self::Int(left), Self::Int(right)) => left == right,
            (Self::Bool(flag), Self::Int(value)) | (Self::Int(value), Self::Bool(flag)) => *value == SmeltPyInt::from(*flag),
            (Self::Float(value), Self::Int(int)) | (Self::Int(int), Self::Float(value)) => int.eq_f64(*value),
            (Self::Float(value), Self::Bool(flag)) | (Self::Bool(flag), Self::Float(value)) => *value == f64::from(u8::from(*flag)),
            (Self::Object(left), Self::Object(right)) => match (left.parts(), right.parts()) {
                // @smelt:if py_value_methods
                //~ A view of the values has no `==` of its own.
                (Some(SmeltPyParts::View(SmeltPyViewed::Values, _)), Some(_)) => left.identity() == right.identity(),
                // @smelt:end
                (Some(left), Some(right)) => left == right,
                (None, None) => left.object_eq(&**right),
                _ => false,
            },
            (Self::Callable(left), Self::Callable(right)) => left.address == right.address,
            _ => false,
        }
    }
    // @smelt:if py_builtin_unequal
    //~ Python's `!=`. That of a builtin type compares the contents, and does not
    //~ ask the `__eq__` that a class below it writes.
    fn py_ne(&self, other: &Self) -> bool {
        // @smelt:if py_int_enum
        if let Some(value) = self.member_value() {
            return value.py_ne(other);
        }
        if let Some(value) = other.member_value() {
            return self.py_ne(&value);
        }
        // @smelt:end
        match (self.parts(), other.parts()) {
            (Some(left @ SmeltPyParts::Tuple(_)), Some(right @ SmeltPyParts::Tuple(_))) => left != right,
            (Some(SmeltPyParts::Tuple(_)), _) => !matches!(other, Self::Object(object) if object.object_asks(self) == SmeltPyAsked::Answer(true)),
            (_, Some(SmeltPyParts::Tuple(_))) => !matches!(self, Self::Object(object) if object.object_asks(other) == SmeltPyAsked::Answer(true)),
            _ => !self.py_eq(other),
        }
    }
    // @smelt:end
    // @smelt:if py_hash_value
    //~ Python's `hash(value)`; raises for a value that cannot be hashed.
    fn py_hash(&self) -> SmeltPyInt {
        // @smelt:if py_int_enum
        if let Some(value) = self.member_hashed() {
            return value.py_hash();
        }
        // @smelt:end
        match self {
            Self::None => SmeltPyInt::Small(0xFCA8_6420),
            Self::Bool(value) => SmeltPyInt::from(*value),
            Self::Int(value) => value.py_hash(),
            Self::Float(value) => smelt_py_hash_float(*value),
            Self::Str(value) => smelt_py_hash_text(value),
            Self::Object(object) => match object.parts() {
                // @smelt:if py_named_tuple
                Some(SmeltPyParts::Tuple(_)) if let SmeltPyHashed::Answer(value) = object.hashed_as() => value.py_hash(),
                Some(SmeltPyParts::Tuple(_)) if matches!(object.hashed_as(), SmeltPyHashed::Unhashable) => smelt_panic_throw(smelt_py_unhashable(object.type_name())),
                // @smelt:end
                Some(SmeltPyParts::Tuple(items)) => smelt_py_hash_tuple(&items.iter().map(Self::py_hash).collect::<Vec<_>>()),
                // @smelt:if py_range_object
                Some(SmeltPyParts::Range(range)) => {
                    let (count, first, step) = range.told();
                    smelt_py_hash_tuple(&[Some(count), first, step].map(|part| part.map_or(Self::None, Self::Int).py_hash()))
                }
                // @smelt:end
                // @smelt:if py_frozen_set
                Some(SmeltPyParts::Set(items)) if self.is_frozen_set() => smelt_py_hash_frozen(&items.iter().map(Self::py_hash).collect::<Vec<_>>()),
                // @smelt:end
                Some(_) => smelt_panic_throw(smelt_py_unhashable(object.type_name())),
                None => match object.hashed_as() {
                    SmeltPyHashed::Answer(value) => value.py_hash(),
                    SmeltPyHashed::Fields(values) => smelt_py_hash_tuple(&values.iter().map(Self::py_hash).collect::<Vec<_>>()),
                    //~ `CPython` answers the object's address over 16.
                    SmeltPyHashed::Identity => SmeltPyInt::from(object.identity().unwrap_or_default() >> 4),
                    SmeltPyHashed::Unhashable => smelt_panic_throw(smelt_py_unhashable(object.type_name())),
                },
            },
            Self::Callable(function) => SmeltPyInt::from(function.address >> 4),
        }
    }
    // @smelt:end
    //~ This value as a member of a set of `T`, when some `T` equals it. A set
    //~ hashes what it looks up, so a value with no hash raises: `used` says as
    //~ what it cannot be used.
    #[allow(unused_variables)]
    fn as_key<T: SmeltPyTyped>(&self, used: &str) -> Option<T> {
        // @smelt:if py_object_hash
        self.check_hash(used);
        // @smelt:end
        T::from_py_key(self).filter(|key| key.clone().into_py_value() == *self)
    }
    //~ [`Self::as_key`] of what is looked up in a set. A set has no hash and is looked up
    //~ as the `frozenset` with its items.
    fn as_member<T: SmeltPyTyped>(&self) -> Option<T> {
        // @smelt:if py_frozen_set
        if self.is_set() { return smelt_py_frozen(self.clone()).as_key("a set element"); }
        // @smelt:end
        if self.is_set() { None } else { self.as_key("a set element") }
    }
    fn is_set(&self) -> bool { matches!(self, Self::Object(_)) && self.type_name() == "set" }
    // @smelt:if py_frozen_set
    fn is_frozen_set(&self) -> bool { matches!(self, Self::Object(_)) && self.type_name() == "frozenset" }
    // @smelt:end
    // @smelt:if py_object_hash
    //~ Raises where this value cannot be `used` as a key or a member.
    fn check_hash(&self, used: &str) {
        if matches!(self, Self::Object(_)) && let Err(part) = self.hash_into(&mut ::std::hash::DefaultHasher::new()) {
            smelt_panic_throw(smelt_py_unusable(self.type_name(), used, part))
        }
    }
    // @smelt:end
    //~ The value of type `T` held here as itself, when it is one.
    fn stored_as<T: Clone + 'static>(&self) -> Option<T> {
        match self { Self::Object(object) => object.stored().downcast_ref::<T>().cloned(), _ => None }
    }
    fn parts(&self) -> Option<SmeltPyParts> {
        match self { Self::Object(object) => object.parts(), _ => None }
    }
    // @smelt:if unknown
    //~ JavaScript's number for it: `NaN` for what is no number.
    fn to_js_number(&self) -> f64 { f64::from_py_value(self).unwrap_or(f64::NAN) }
    //~ The JavaScript value of its kind, for a TypeScript reader. An `int`
    //~ and a `float` are both its `number`.
    fn into_js(self) -> SmeltUnknown {
        match self {
            Self::None => SmeltUnknown::Undefined,
            Self::Bool(value) => SmeltUnknown::Bool(value),
            Self::Int(value) => SmeltUnknown::Number(value.to_f64_lossy()),
            Self::Float(value) => SmeltUnknown::Number(value),
            Self::Str(value) => SmeltUnknown::String(value.into()),
            Self::Object(object) => object.js_value(),
            Self::Callable(function) => {
                let call = function.call.clone();
                SmeltUnknown::Function(::std::rc::Rc::new(move |items: Vec<SmeltUnknown>| call(items.into_iter().map(smelt_py_value_from_erased).collect()).map(Self::into_js)))
            }
        }
    }
    // @smelt:end
}

impl SmeltPyRepr for SmeltPyValue {
    fn py_repr(&self) -> String {
        match self {
            Self::None => "None".to_owned(),
            Self::Bool(value) => value.py_repr(),
            Self::Int(value) => value.py_repr(),
            Self::Float(value) => value.py_repr(),
            Self::Str(value) => value.py_repr(),
            Self::Object(object) => object.object_repr(),
            Self::Callable(function) => format!("<function at {:#x}>", function.address),
        }
    }
    fn py_str(&self) -> String {
        match self { Self::Str(value) => value.clone(), Self::Object(object) => object.object_str(), _ => self.py_repr() }
    }
}

impl ::std::fmt::Display for SmeltPyValue {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { formatter.write_str(&self.py_str()) }
}
impl ::std::fmt::Debug for SmeltPyValue {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { formatter.write_str(&self.py_repr()) }
}

//~ How a container compares its items, and finds one: the same object, or
//~ `==`. A `float` has no identity here, so two NaN are taken for one object.
impl PartialEq for SmeltPyValue {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Float(left), Self::Float(right)) if left.is_nan() => right.is_nan(),
            (Self::Object(_), Self::Object(_)) if self.is_same(other) => true,
            _ => self.py_eq(other),
        }
    }
}

//~ A dict key or a set item: `1`, `1.0` and `True` are one key, so the numbers
//~ hash alike. A tuple hashes its items, an instance what its class says, and a
//~ list, a dict and a set raise.
impl Eq for SmeltPyValue {}
// @smelt:if py_object_eq
/// What the `__eq__` that an object's class writes says of another value.
#[derive(PartialEq, Eq)]
#[allow(dead_code)]
pub enum SmeltPyAsked {
    /// Nothing: the class writes none.
    Unwritten,
    /// `NotImplemented`.
    Declined,
    /// Whether the two are equal.
    Answer(bool),
}
// @smelt:end
// @smelt:if py_object_hash
/// What the hash of an object is made of.
#[allow(dead_code)]
pub enum SmeltPyHashed {
    /// Which object it is.
    Identity,
    /// The answer of its class's `__hash__`.
    Answer(SmeltPyValue),
    /// The fields it is compared by, as their tuple hashes.
    Fields(Vec<SmeltPyValue>),
    /// Nothing: its class cannot be hashed.
    Unhashable,
}
// @smelt:end
// @smelt:if js_keyed
impl SmeltKey for SmeltPyValue {
    fn same_key(&self, other: &Self) -> bool { self == other }
    fn key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(self)) }
    // @smelt:if py_object_hash
    fn checked_hash(&self) -> Result<Option<u64>, [&'static str; 2]> { self.hash_key::<SmeltFieldHasher>().map(Some).map_err(|part| [self.type_name(), part]) }
    // @smelt:end
}
// @smelt:end
impl ::std::hash::Hash for SmeltPyValue {
    fn hash<H: ::std::hash::Hasher>(&self, state: &mut H) {
        // @smelt:if py_object_hash
        if let Err(part) = self.hash_into(state) { smelt_panic_throw(smelt_py_unhashable(part)) }
        // @smelt:else
//=         let Ok(()) = self.hash_into(state);
        // @smelt:end
    }
}
/// The name of the type that keeps a value from being hashed.
// @smelt:if py_object_hash
type SmeltPyUnhashed = &'static str;
// @smelt:else
//= type SmeltPyUnhashed = ::std::convert::Infallible;
// @smelt:end
impl SmeltPyValue {
    // @smelt:if py_object_hash
    //~ The hash of this value as a key.
    #[allow(dead_code)]
    fn hash_key<H: ::std::hash::Hasher + Default>(&self) -> Result<u64, SmeltPyUnhashed> {
        let mut hasher = H::default();
        self.hash_into(&mut hasher)?;
        Ok(::std::hash::Hasher::finish(&hasher))
    }
    //~ The hash of a tuple of `values`.
    fn hash_all<H: ::std::hash::Hasher>(values: &[Self], state: &mut H) -> Result<(), SmeltPyUnhashed> {
        ::std::hash::Hash::hash(&values.len(), state);
        values.iter().try_for_each(|value| value.hash_into(state))
    }
    // @smelt:end
    //~ Hashes this value, unless its type or that of a value it holds has no
    //~ hash.
    fn hash_into<H: ::std::hash::Hasher>(&self, state: &mut H) -> Result<(), SmeltPyUnhashed> {
        use ::std::hash::Hash;
        // @smelt:if py_int_enum
        if let Some(value) = self.member_hashed() {
            return value.hash_into(state);
        }
        // @smelt:end
        match self {
            Self::None => 0_u8.hash(state),
            Self::Bool(value) => SmeltPyInt::from(*value).hash(state),
            Self::Int(value) => value.hash(state),
            Self::Float(value) => match SmeltPyInt::from_f64(*value) {
                Ok(int) if int.eq_f64(*value) => int.hash(state),
                _ if value.is_nan() => f64::NAN.to_bits().hash(state),
                _ => value.to_bits().hash(state),
            },
            Self::Str(value) => value.hash(state),
            Self::Object(object) => match object.parts() {
                // @smelt:if py_object_hash
                // @smelt:if py_named_tuple
                Some(SmeltPyParts::Tuple(_)) if let SmeltPyHashed::Answer(value) = object.hashed_as() => return value.hash_into(state),
                Some(SmeltPyParts::Tuple(_)) if matches!(object.hashed_as(), SmeltPyHashed::Unhashable) => return Err(object.type_name()),
                // @smelt:end
                Some(SmeltPyParts::Tuple(items)) => return Self::hash_all(&items, state),
                // @smelt:if py_range_object
                Some(SmeltPyParts::Range(range)) => range.hash(state),
                // @smelt:end
                // @smelt:if py_frozen_set
                //~ The members in any order.
                Some(SmeltPyParts::Set(items)) if self.is_frozen_set() => {
                    let mut all = 0_u64;
                    for item in &items {
                        let mut own = ::std::hash::DefaultHasher::new();
                        item.hash_into(&mut own)?;
                        all = all.wrapping_add(::std::hash::Hasher::finish(&own));
                    }
                    all.hash(state);
                }
                // @smelt:end
                Some(_) => return Err(object.type_name()),
                None => match object.hashed_as() {
                    SmeltPyHashed::Answer(value) => value.hash(state),
                    SmeltPyHashed::Fields(values) => return Self::hash_all(&values, state),
                    SmeltPyHashed::Identity => object.identity().hash(state),
                    SmeltPyHashed::Unhashable => return Err(object.type_name()),
                },
                // @smelt:else
//=                 Some(SmeltPyParts::Tuple(items)) => items.hash(state),
//=                 _ => 1_u8.hash(state),
                // @smelt:end
            },
            Self::Callable(function) => function.address.hash(state),
        }
        Ok(())
    }
}

/// A typed value that can go into a dynamic slot and be read back from one.
#[allow(dead_code)]
pub trait SmeltPyTyped: Clone + 'static {
    //~ The type's Python name, for the `TypeError` of a read that fails.
    fn py_type_name() -> &'static str;
    fn into_py_value(self) -> SmeltPyValue;
    //~ The value at this type, or `None` when the slot holds none.
    fn from_py_value(value: &SmeltPyValue) -> Option<Self>;
    // @smelt:if py_typed_dict
    //~ Why [`Self::from_py_value`] answers `None`: a dictionary that lacks a
    //~ required key raises `KeyError`, at any depth.
    fn misread(value: &SmeltPyValue) -> Box<dyn ::std::error::Error> { smelt_py_misfit::<Self>(value) }
    // @smelt:end
    //~ The value of this type a set or dict lookup by `value` could find:
    //~ `1.0` looks up the `int` 1. [`SmeltPyValue::as_key`] checks they are equal.
    fn from_py_key(value: &SmeltPyValue) -> Option<Self> { Self::from_py_value(value) }
    //~ `isinstance` with a builtin type, answered by the type itself.
    fn is_builtin(&self, _builtin: SmeltPyBuiltin) -> bool { false }
    //~ The names of the value's program class and of the classes above it.
    fn class_names(&self) -> &'static [&'static str] { &[] }
    //~ `isinstance` with a class of the program.
    fn is_instance(&self, classes: &[&str]) -> bool { self.class_names().iter().any(|name| classes.contains(name)) }
    //~ `str(self)` and `repr(self)`, for a body that knows the value only as
    //~ one of a type parameter. A type whose text needs no look at the value's
    //~ own class writes it from the value in place.
    fn smelt_str(&self) -> String { self.clone().into_py_value().py_str() }
    fn smelt_repr(&self) -> String { self.clone().into_py_value().py_repr() }
    // @smelt:if py_typed_params
    //~ `self == other`, for a body that knows the two only as values of a type
    //~ parameter.
    fn smelt_eq(&self, other: &Self) -> bool { self.clone().into_py_value().py_eq(&other.clone().into_py_value()) }
    //~ `self is other or self == other`, which `in` and the list searches ask.
    fn smelt_is_or_eq(&self, other: &Self) -> bool { self.clone().into_py_value() == other.clone().into_py_value() }
    // @smelt:end
    // @smelt:if py_value_ops
    //~ `self < other`, or another order, for a body that knows the two only as
    //~ values of a type parameter.
    fn smelt_order(&self, order: SmeltPyOrder, other: &Self) -> Result<bool, Box<dyn ::std::error::Error>> { smelt_py_order(order, &self.clone().into_py_value(), &other.clone().into_py_value()) }
    //~ `self + other`, or another operator, where the bound says it answers a
    //~ value of the parameter's own type; and `self += other`.
    fn smelt_arithmetic(&self, op: SmeltPyArithmetic, other: &Self) -> Result<Self, Box<dyn ::std::error::Error>> { smelt_py_value_read(&smelt_py_arithmetic(op, &self.clone().into_py_value(), &other.clone().into_py_value())?) }
    fn smelt_arithmetic_in_place(&self, op: SmeltPyArithmetic, other: &Self) -> Result<Self, Box<dyn ::std::error::Error>> { smelt_py_value_read(&smelt_py_arithmetic_in_place(op, &self.clone().into_py_value(), &other.clone().into_py_value())?) }
    //~ `len(self)` and `abs(self)`, likewise.
    fn smelt_len(&self) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> { smelt_py_len(&self.clone().into_py_value()) }
    fn smelt_abs(&self) -> Result<SmeltPyValue, Box<dyn ::std::error::Error>> { smelt_py_abs(&self.clone().into_py_value()) }
    // @smelt:end
    //~ The value as a constructor argument an exception keeps.
    fn smelt_exception_arg(&self) -> SmeltPyExceptionArg { SmeltPyExceptionArg { text: self.smelt_str(), repr: self.smelt_repr()/*@if py_exception_values*/, value: Some(self.clone().into_py_value())/*@end*/ } }
}

// @smelt:if py_typed_dict
/// The `TypeError` of a value that is none of type `T`.
#[allow(dead_code)]
fn smelt_py_misfit<T: SmeltPyTyped>(value: &SmeltPyValue) -> Box<dyn ::std::error::Error> { smelt_py_type_error(&format!("expected {}, got {}", T::py_type_name(), value.type_name())) }

/// Why `value` is not the member of a union that `_make` makes one of.
#[allow(dead_code)]
fn smelt_py_misread_as<T: SmeltPyTyped, U>(_make: fn(T) -> U, value: &SmeltPyValue) -> Box<dyn ::std::error::Error> { T::misread(value) }

/// Why one of `items` is no `T`.
#[allow(dead_code)]
fn smelt_py_misread_item<'item, T: SmeltPyTyped>(mut items: impl Iterator<Item = &'item SmeltPyValue>) -> Option<Box<dyn ::std::error::Error>> { items.find(|item| T::from_py_value(item).is_none()).map(T::misread) }
// @smelt:end

/// The value of a dynamic slot at a declared type, or a raised `TypeError`.
//~ CPython checks nothing where a dynamic value meets a declared type, and
//~ fails later where the value is used. A typed slot cannot hold another
//~ type's value, so it fails here.
#[allow(dead_code)]
fn smelt_py_value_read<T: SmeltPyTyped>(value: &SmeltPyValue) -> Result<T, Box<dyn ::std::error::Error>> {
    // The one `int` that a `float` cannot hold is past its range.
    if T::py_type_name() == "float" && let SmeltPyValue::Int(number) = value {
        number.to_f64()?;
    }
    // @smelt:if py_typed_dict
    T::from_py_value(value).ok_or_else(|| T::misread(value))
    // @smelt:else
//=    T::from_py_value(value).ok_or_else(|| SmeltPyException::new(&["TypeError", "Exception", "BaseException"], vec![SmeltPyException::arg(&format!("expected {}, got {}", T::py_type_name(), value.type_name()))]).into_error())
    // @smelt:end
}

/// A value of a type parameter at the type `isinstance` found in it.
//~ The type argument is most often that very type. Otherwise the value is
//~ inside it: a union's member, an `Any`, or a `bool` read as an `int`.
#[allow(dead_code)]
fn smelt_py_tested_read<T: SmeltPyTyped, U: SmeltPyTyped>(value: &T) -> Result<U, Box<dyn ::std::error::Error>> {
    let found = (value as &dyn ::std::any::Any).downcast_ref::<U>().cloned();
    found.map_or_else(|| smelt_py_value_read(&value.clone().into_py_value()), Ok)
}

/// A value of a type parameter at the type that bounds it, which it is one of.
#[allow(dead_code)]
fn smelt_py_bound_read<T: SmeltPyTyped, U: SmeltPyTyped>(value: &T) -> U {
    smelt_py_tested_read(value).unwrap_or_else(|error| smelt_panic_throw(error))
}

impl SmeltPyTyped for SmeltPyValue {
    fn smelt_str(&self) -> String { SmeltPyRepr::py_str(self) }
    fn smelt_repr(&self) -> String { SmeltPyRepr::py_repr(self) }
    fn is_builtin(&self, builtin: SmeltPyBuiltin) -> bool { Self::is_builtin(self, builtin) }
    fn class_names(&self) -> &'static [&'static str] { match self { Self::Object(object) => object.class_names(), _ => &[] } }
    fn py_type_name() -> &'static str { "object" }
    fn into_py_value(self) -> SmeltPyValue { self }
    fn from_py_value(value: &SmeltPyValue) -> Option<Self> { Some(value.clone()) }
}
impl SmeltPyTyped for () {
    fn smelt_str(&self) -> String { SmeltPyRepr::py_str(self) }
    fn smelt_repr(&self) -> String { SmeltPyRepr::py_repr(self) }
    fn py_type_name() -> &'static str { "None" }
    fn into_py_value(self) -> SmeltPyValue { SmeltPyValue::None }
    fn from_py_value(value: &SmeltPyValue) -> Option<Self> { matches!(value, SmeltPyValue::None).then_some(()) }
}
impl SmeltPyTyped for bool {
    fn smelt_str(&self) -> String { SmeltPyRepr::py_str(self) }
    fn smelt_repr(&self) -> String { SmeltPyRepr::py_repr(self) }
    fn is_builtin(&self, builtin: SmeltPyBuiltin) -> bool { matches!(builtin, SmeltPyBuiltin::Bool | SmeltPyBuiltin::Int) }
    fn py_type_name() -> &'static str { "bool" }
    fn into_py_value(self) -> SmeltPyValue { SmeltPyValue::Bool(self) }
    fn from_py_value(value: &SmeltPyValue) -> Option<Self> { match value { SmeltPyValue::Bool(flag) => Some(*flag), _ => None } }
    fn from_py_key(value: &SmeltPyValue) -> Option<Self> { SmeltPyInt::from_py_key(value).map(|int| int.truthy()) }
}
//~ The `int` that `value` is by being an `IntEnum` member.
// @smelt:if py_int_enum
fn smelt_py_member_number(value: &SmeltPyValue) -> Option<SmeltPyInt> { match value.member_value() { Some(SmeltPyValue::Int(number)) => Some(number), _ => None } }
//~ The `str` that `value` is by being a `StrEnum` member.
fn smelt_py_member_text(value: &SmeltPyValue) -> Option<String> { match value.member_value() { Some(SmeltPyValue::Str(text)) => Some(text), _ => None } }
// @smelt:else
//= const fn smelt_py_member_number(_value: &SmeltPyValue) -> Option<SmeltPyInt> { None }
//= const fn smelt_py_member_text(_value: &SmeltPyValue) -> Option<String> { None }
// @smelt:end
//~ A `bool` is an `int`, and an `int` stands where a `float` is declared.
impl SmeltPyTyped for SmeltPyInt {
    // @smelt:if py_value_ops
    fn smelt_arithmetic(&self, op: SmeltPyArithmetic, other: &Self) -> Result<Self, Box<dyn ::std::error::Error>> { match op { SmeltPyArithmetic::Add => Ok(self + other), SmeltPyArithmetic::Sub => Ok(self - other), SmeltPyArithmetic::Mul => Ok(self * other), _ => smelt_py_value_read(&smelt_py_arithmetic(op, &self.clone().into_py_value(), &other.clone().into_py_value())?) } }
    fn smelt_order(&self, order: SmeltPyOrder, other: &Self) -> Result<bool, Box<dyn ::std::error::Error>> { Ok(order.holds(Some(self.cmp(other)))) }
    // @smelt:end
    fn smelt_str(&self) -> String { SmeltPyRepr::py_str(self) }
    fn smelt_repr(&self) -> String { SmeltPyRepr::py_repr(self) }
    // @smelt:if int_bools
    fn is_builtin(&self, builtin: SmeltPyBuiltin) -> bool { matches!(builtin, SmeltPyBuiltin::Int) || matches!((self, builtin), (Self::Bool(_), SmeltPyBuiltin::Bool)) }
    // @smelt:else
//=     fn is_builtin(&self, builtin: SmeltPyBuiltin) -> bool { matches!(builtin, SmeltPyBuiltin::Int) }
    // @smelt:end
    // @smelt:if int_members
    fn is_instance(&self, classes: &[&str]) -> bool { matches!(self, Self::Member(member) if member.object.is_instance(classes)) }
    // @smelt:end
    fn py_type_name() -> &'static str { "int" }
    // @smelt:if int_bools
    // @smelt:if int_members
    fn into_py_value(self) -> SmeltPyValue { match self { Self::Bool(flag) => SmeltPyValue::Bool(flag), Self::Member(member) => member.object.clone(), number => SmeltPyValue::Int(number) } }
    // @smelt:else
//=     fn into_py_value(self) -> SmeltPyValue { if let Self::Bool(flag) = self { SmeltPyValue::Bool(flag) } else { SmeltPyValue::Int(self) } }
    // @smelt:end
    fn from_py_value(value: &SmeltPyValue) -> Option<Self> { match value { SmeltPyValue::Int(int) => Some(int.clone()), SmeltPyValue::Bool(flag) => Some(Self::Bool(*flag)), _ => smelt_py_member_number(value)/*@if int_members*/.map(|number| Self::member(&number, value.clone()))/*@end*/ } }
    // @smelt:else
//=     fn into_py_value(self) -> SmeltPyValue { SmeltPyValue::Int(self) }
//=     fn from_py_value(value: &SmeltPyValue) -> Option<Self> { match value { SmeltPyValue::Int(int) => Some(int.clone()), SmeltPyValue::Bool(flag) => Some(Self::from(*flag)), _ => smelt_py_member_number(value) } }
    // @smelt:end
    fn from_py_key(value: &SmeltPyValue) -> Option<Self> { match value { SmeltPyValue::Float(number) => Self::from_f64(*number).ok(), _ => Self::from_py_value(value) } }
}
impl SmeltPyTyped for i64 {
    fn smelt_str(&self) -> String { SmeltPyRepr::py_str(self) }
    fn smelt_repr(&self) -> String { SmeltPyRepr::py_repr(self) }
    fn is_builtin(&self, builtin: SmeltPyBuiltin) -> bool { matches!(builtin, SmeltPyBuiltin::Int) }
    fn py_type_name() -> &'static str { "int" }
    fn into_py_value(self) -> SmeltPyValue { SmeltPyValue::Int(SmeltPyInt::from(self)) }
    fn from_py_value(value: &SmeltPyValue) -> Option<Self> { SmeltPyInt::from_py_value(value).and_then(|int| int.as_small()) }
    fn from_py_key(value: &SmeltPyValue) -> Option<Self> { SmeltPyInt::from_py_key(value).and_then(|int| int.as_small()) }
}
impl SmeltPyTyped for f64 {
    // @smelt:if py_value_ops
    fn smelt_arithmetic(&self, op: SmeltPyArithmetic, other: &Self) -> Result<Self, Box<dyn ::std::error::Error>> { match op { SmeltPyArithmetic::Add => Ok(self + other), SmeltPyArithmetic::Sub => Ok(self - other), SmeltPyArithmetic::Mul => Ok(self * other), _ => smelt_py_value_read(&smelt_py_arithmetic(op, &(*self).into_py_value(), &(*other).into_py_value())?) } }
    fn smelt_order(&self, order: SmeltPyOrder, other: &Self) -> Result<bool, Box<dyn ::std::error::Error>> { Ok(order.holds(self.partial_cmp(other))) }
    // @smelt:end
    fn smelt_str(&self) -> String { SmeltPyRepr::py_str(self) }
    fn smelt_repr(&self) -> String { SmeltPyRepr::py_repr(self) }
    fn is_builtin(&self, builtin: SmeltPyBuiltin) -> bool { matches!(builtin, SmeltPyBuiltin::Float) }
    fn py_type_name() -> &'static str { "float" }
    fn into_py_value(self) -> SmeltPyValue { SmeltPyValue::Float(self) }
    fn from_py_value(value: &SmeltPyValue) -> Option<Self> { match value { SmeltPyValue::Float(number) => Some(*number), _ => SmeltPyInt::from_py_value(value).and_then(|int| int.to_f64().ok()) } }
}
impl SmeltPyTyped for String {
    // @smelt:if py_value_ops
    fn smelt_arithmetic(&self, op: SmeltPyArithmetic, other: &Self) -> Result<Self, Box<dyn ::std::error::Error>> { match op { SmeltPyArithmetic::Add => Ok(format!("{self}{other}")), _ => smelt_py_value_read(&smelt_py_arithmetic(op, &self.clone().into_py_value(), &other.clone().into_py_value())?) } }
    fn smelt_order(&self, order: SmeltPyOrder, other: &Self) -> Result<bool, Box<dyn ::std::error::Error>> { Ok(order.holds(Some(self.cmp(other)))) }
    fn smelt_len(&self) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> { Ok(SmeltPyInt::from(self.chars().count())) }
    // @smelt:end
    fn smelt_str(&self) -> String { SmeltPyRepr::py_str(self) }
    fn smelt_repr(&self) -> String { SmeltPyRepr::py_repr(self) }
    fn is_builtin(&self, builtin: SmeltPyBuiltin) -> bool { matches!(builtin, SmeltPyBuiltin::Str) }
    fn py_type_name() -> &'static str { "str" }
    fn into_py_value(self) -> SmeltPyValue { SmeltPyValue::Str(self) }
    fn from_py_value(value: &SmeltPyValue) -> Option<Self> { match value { SmeltPyValue::Str(text) => Some(text.clone()), _ => smelt_py_member_text(value) } }
}
impl<T: SmeltPyTyped> SmeltPyTyped for Option<T> {
    fn smelt_str(&self) -> String { self.as_ref().map_or_else(|| "None".to_owned(), SmeltPyTyped::smelt_str) }
    fn smelt_repr(&self) -> String { self.as_ref().map_or_else(|| "None".to_owned(), SmeltPyTyped::smelt_repr) }
    fn is_builtin(&self, builtin: SmeltPyBuiltin) -> bool { self.as_ref().is_some_and(|value| value.is_builtin(builtin)) }
    fn class_names(&self) -> &'static [&'static str] { self.as_ref().map_or(&[], SmeltPyTyped::class_names) }
    fn py_type_name() -> &'static str { T::py_type_name() }
    fn into_py_value(self) -> SmeltPyValue { self.map_or(SmeltPyValue::None, SmeltPyTyped::into_py_value) }
    // @smelt:if py_typed_dict
    fn misread(value: &SmeltPyValue) -> Box<dyn ::std::error::Error> { T::misread(value) }
    // @smelt:end
    fn from_py_value(value: &SmeltPyValue) -> Option<Self> { if matches!(value, SmeltPyValue::None) { Some(None) } else { T::from_py_value(value).map(Some) } }
}

//~ A container is read back as itself. One stored at other item types (a
//~ `list[int]` read as a `list[float]`) is converted item by item into a new
//~ container, which no longer shares the first one's contents.
// @smelt:if smelt_list
impl<T: SmeltPyTyped> SmeltPyTyped for SmeltList<T> {
    // @smelt:if py_value_ops
    fn smelt_len(&self) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> { Ok(SmeltPyInt::from(self.borrow().len())) }
    // @smelt:end
    fn is_builtin(&self, builtin: SmeltPyBuiltin) -> bool { matches!(builtin, SmeltPyBuiltin::List) }
    fn py_type_name() -> &'static str { "list" }
    fn into_py_value(self) -> SmeltPyValue { SmeltPyValue::container(SmeltPyContainer {
            value: self,
            name: "list",
            parts: |list| SmeltPyParts::List(list.borrow().iter().cloned().map(SmeltPyTyped::into_py_value).collect()),
            shown: None,
            identity: |list| Some(list.id()),
            // @smelt:if py_value_ops
            change: Some(smelt_py_change_list),
            // @smelt:end
            // @smelt:if py_value_methods
            methods: Some(smelt_py_list_method),
            item: Some(smelt_py_list_entry),
            // @smelt:end
            // @smelt:if py_wide
            wide: Some(|list: &Self, how| if how == SmeltPyWiden::Held { smelt_py_ahead(&list.values).map(SmeltPyTyped::into_py_value) } else { Some(list.clone().into_wide_list().into_py_value()) }),
            // @smelt:end
        })
    }
    // @smelt:if py_typed_dict
    fn misread(value: &SmeltPyValue) -> Box<dyn ::std::error::Error> { let found = match value.parts() { Some(SmeltPyParts::List(items)) => smelt_py_misread_item::<T>(items.iter()), _ => None }; found.unwrap_or_else(|| smelt_py_misfit::<Self>(value)) }
    // @smelt:end
    fn from_py_value(value: &SmeltPyValue) -> Option<Self> {
        // @smelt:if py_wide
        if value.type_name() == "list" { return value.stored_as().or_else(|| smelt_py_list_at(value)); }
        // @smelt:end
        value.stored_as().or_else(|| match value.parts()? { SmeltPyParts::List(items) => items.iter().map(T::from_py_value).collect::<Option<Vec<T>>>().map(Self::from), _ => None })
    }
}
// @smelt:end
// @smelt:if prim_set
impl<T: SmeltPyTyped + Eq + ::std::hash::Hash> SmeltPyTyped for SmeltPrimSet<T> {
    // @smelt:if py_value_ops
    fn smelt_len(&self) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> { Ok(SmeltPyInt::from(self.store.borrow().entries.len())) }
    // @smelt:end
    fn is_builtin(&self, builtin: SmeltPyBuiltin) -> bool { matches!(builtin, SmeltPyBuiltin::Set) }
    fn py_type_name() -> &'static str { "set" }
    fn into_py_value(self) -> SmeltPyValue { SmeltPyValue::container(SmeltPyContainer {
            value: self,
            name: "set",
            parts: |set| SmeltPyParts::Set(set.store.borrow().entries.iter().cloned().map(SmeltPyTyped::into_py_value).collect()),
            shown: None,
            identity: |set| Some(set.id),
            // @smelt:if py_value_ops
            change: Some(smelt_py_change_set),
            // @smelt:end
            // @smelt:if py_value_methods
            methods: Some(smelt_py_set_method),
            item: None,
            // @smelt:end
            // @smelt:if py_wide
            wide: Some(|set: &Self, how| set.widen_set(how)),
            // @smelt:end
        })
    }
    fn from_py_value(value: &SmeltPyValue) -> Option<Self> {
        value.stored_as()/*@if py_wide*/.or_else(|| smelt_py_shared_at(value))/*@end*/.or_else(|| match value.parts()? { SmeltPyParts::Set(items) /*@if py_frozen_set*/if !value.is_frozen_set() /*@end*/=> items.iter().map(T::from_py_value).collect::<Option<Vec<T>>>().map(|items| items.into_iter().collect()), _ => None })
    }
}
// @smelt:end
// @smelt:if record
impl<K: SmeltPyTyped + Eq + ::std::hash::Hash + SmeltPropertyKey, V: SmeltPyTyped> SmeltPyTyped for SmeltRecord<K, V> {
    fn is_builtin(&self, builtin: SmeltPyBuiltin) -> bool { matches!(builtin, SmeltPyBuiltin::Dict) }
    fn py_type_name() -> &'static str { "dict" }
    fn into_py_value(self) -> SmeltPyValue { SmeltPyValue::container(SmeltPyContainer {
            value: self,
            name: "dict",
            parts: |dict| SmeltPyParts::Dict(dict.iter().map(|(key, value)| (key.into_py_value(), value.into_py_value())).collect()),
            shown: None,
            identity: |dict| Some(dict.id),
            // @smelt:if py_value_ops
            change: None,
            // @smelt:end
            // @smelt:if py_value_methods
            methods: Some(|dict, call| smelt_py_dict_method(dict, call, |_| None, || dict.iter().collect::<Self>().into_py_value())),
            item: Some(smelt_py_dict_entry),
            // @smelt:end
            // @smelt:if py_wide
            wide: Some(|dict: &Self, how| dict.widen_dict(how)),
            // @smelt:end
        })
    }
    // @smelt:if py_typed_dict
    fn misread(value: &SmeltPyValue) -> Box<dyn ::std::error::Error> { let found = match value.parts() { Some(SmeltPyParts::Dict(entries)) => smelt_py_misread_item::<V>(entries.iter().map(|(_, item)| item)), _ => None }; found.unwrap_or_else(|| smelt_py_misfit::<Self>(value)) }
    // @smelt:end
    fn from_py_value(value: &SmeltPyValue) -> Option<Self> {
        value.stored_as()/*@if py_wide*/.or_else(|| smelt_py_shared_at(value))/*@end*/.or_else(|| match value.parts()? { SmeltPyParts::Dict(entries) => entries.iter().map(|(key, value)| Some((K::from_py_value(key)?, V::from_py_value(value)?))).collect::<Option<Vec<_>>>().map(|entries| entries.into_iter().collect()), _ => None })
    }
}
// @smelt:end
// @smelt:if py_typed_dict
/// A dictionary that the program holds as a struct with a field for each key.
#[allow(dead_code)]
trait SmeltPyTypedDict: SmeltPyTyped + Default {
    //~ A plain dictionary with the same entries.
    fn entries(&self) -> SmeltRecord<String, SmeltPyValue>;
    //~ Takes the entries of the plain dictionary `given` in place of its own.
    //~ Raises where that lacks one or has one of another type.
    fn take_entries(&self, given: SmeltRecord<String, SmeltPyValue>) -> Result<(), Box<dyn ::std::error::Error>>;
    //~ The entries, each read alone.
    fn count(&self) -> usize;
    fn key_at(&self, position: usize) -> Option<String>;
    fn item_at(&self, key: &str) -> Option<SmeltPyValue>;
    //~ The instance `value` holds, as this class.
    fn stored_row(value: &SmeltPyValue) -> Option<Self>;
    //~ How many handles there are of this instance, and which one it is.
    fn names(&self) -> usize;
    fn place(&self) -> Option<usize>;
    //~ [`Self::take_entries`] of what a write left: one that took a required
    //~ key away stores a dictionary the class does not have.
    fn take_changed(&self, given: SmeltRecord<String, SmeltPyValue>) -> Result<(), Box<dyn ::std::error::Error>> {
        self.take_entries(given).map_err(|error| if smelt_py_is_key_error(&*error) { smelt_py_type_error(&format!("a required key was removed from a `{}`", Self::py_type_name())) } else { error })
    }
}

/// What `__len__` answered.
#[allow(dead_code)]
fn smelt_py_counted(count: &SmeltPyInt) -> usize { count.to_index().ok().and_then(|count| usize::try_from(count).ok()).unwrap_or(0) }

/// Whether `error` is a `KeyError`.
#[allow(dead_code)]
fn smelt_py_is_key_error(error: &(dyn ::std::error::Error + 'static)) -> bool { error.downcast_ref::<SmeltPyException>().is_some_and(|raised| raised.caught_by(&["KeyError"], false)) }

/// A dictionary held as a struct, in a slot of no static type.
#[allow(dead_code)]
fn smelt_py_typed_dict_value<T: SmeltPyTypedDict>(dict: T) -> SmeltPyValue {
    SmeltPyValue::container(SmeltPyContainer {
        value: dict,
        name: "dict",
        parts: |dict: &T| SmeltPyParts::Dict(dict.entries().iter().map(|(key, value)| (SmeltPyValue::Str(key), value)).collect()),
        shown: None,
        identity: T::place,
        change: None,
        methods: Some(smelt_py_typed_dict_method),
        item: None,
        // @smelt:if py_wide
        //~ A name of a dictionary's type works on the struct.
        wide: Some(|dict: &T, how| if how == SmeltPyWiden::Held { None } else { Some(smelt_py_dict_over(dict.clone(), dict.place().unwrap_or_else(smelt_next_object_id)).into_py_value()) }),
        // @smelt:end
    })
}

/// The dictionary `value` as a struct, which has its content from then on; or
/// why it cannot be one.
#[allow(dead_code)]
fn smelt_py_typed_dict_read<T: SmeltPyTypedDict>(value: &SmeltPyValue) -> Result<T, Box<dyn ::std::error::Error>> {
    // @smelt:if py_wide
    let SmeltPyValue::Object(object) = value else { return Err(smelt_py_misfit::<T>(value)) };
    let Some(dict) = object.widened(SmeltPyWiden::Moved).and_then(|wide| wide.stored_as::<SmeltPyDynamicDict>()) else { return Err(smelt_py_misfit::<T>(value)) };
    if let Some(row) = dict.store.row_at() { return row; }
    let made = T::default();
    let given = smelt_py_text_dict(&dict.store.borrow()).ok_or_else(|| smelt_py_misfit::<T>(value))?;
    made.take_entries(given)?;
    drop(object.widened(SmeltPyWiden::Shared));
    dict.store.move_to_row(made.clone());
    // @smelt:else
    //~ The program reads no dictionary that has another name.
//=     let Some(SmeltPyParts::Dict(entries)) = value.parts() else { return Err(smelt_py_misfit::<T>(value)) };
//=     let given = entries.into_iter().map(|(key, value)| if let SmeltPyValue::Str(key) = key { Some((key, value)) } else { None }).collect::<Option<_>>().ok_or_else(|| smelt_py_misfit::<T>(value))?;
//=     let made = T::default();
//=     made.take_entries(given)?;
    // @smelt:end
    Ok(made)
}

/// The method of a dictionary held as a struct: a plain one with its entries
/// answers, and what that changed is stored.
#[allow(dead_code)]
fn smelt_py_typed_dict_method<T: SmeltPyTypedDict>(dict: &T, call: &SmeltPyArguments<'_>) -> SmeltPyAnswer {
    let entries = dict.entries();
    let answer = if let SmeltPyValue::Object(plain) = entries.clone().into_py_value() { plain.object_method(call)? } else { None };
    if matches!(call.method, "__setitem__" | "__delitem__" | "clear" | "pop" | "popitem" | "setdefault" | "update") {
        // @smelt:if py_wide
        if entries.is_strayed() { return Err(smelt_py_type_error("the keys of a `TypedDict` are texts")); }
        // @smelt:end
        dict.take_changed(entries)?;
    }
    Ok(answer)
}
// @smelt:end
// @smelt:if dep_indexmap
impl<K: SmeltPyTyped + Eq + ::std::hash::Hash, V: SmeltPyTyped> SmeltPyTyped for ::indexmap::IndexMap<K, V> {
    fn is_builtin(&self, builtin: SmeltPyBuiltin) -> bool { matches!(builtin, SmeltPyBuiltin::Dict) }
    fn py_type_name() -> &'static str { "dict" }
    fn into_py_value(self) -> SmeltPyValue { SmeltPyValue::container(SmeltPyContainer {
            value: self,
            name: "dict",
            parts: |dict| SmeltPyParts::Dict(dict.iter().map(|(key, value)| (key.clone().into_py_value(), value.clone().into_py_value())).collect()),
            shown: None,
            identity: |_| None,
            // @smelt:if py_value_ops
            change: None,
            // @smelt:end
            // @smelt:if py_value_methods
            methods: None,
            item: None,
            // @smelt:end
            // @smelt:if py_wide
            wide: None,
            // @smelt:end
        })
    }
    fn from_py_value(value: &SmeltPyValue) -> Option<Self> {
        value.stored_as().or_else(|| match value.parts()? { SmeltPyParts::Dict(entries) => entries.iter().map(|(key, value)| Some((K::from_py_value(key)?, V::from_py_value(value)?))).collect(), _ => None })
    }
}
// @smelt:end

//~ The set and the dict of members a Rust hash set cannot hold: a `float`.
// @smelt:if js_keyed
impl<T: SmeltPyTyped + SmeltKey> SmeltPyTyped for SmeltJsSet<T> {
    fn is_builtin(&self, builtin: SmeltPyBuiltin) -> bool { matches!(builtin, SmeltPyBuiltin::Set) }
    fn py_type_name() -> &'static str { "set" }
    fn into_py_value(self) -> SmeltPyValue { SmeltPyValue::container(SmeltPyContainer {
            value: self,
            name: "set",
            parts: |set| SmeltPyParts::Set(set.iter().map(SmeltPyTyped::into_py_value).collect()),
            shown: None,
            identity: |set| Some(set.id),
            // @smelt:if py_value_ops
            change: Some(smelt_py_change_js_set),
            // @smelt:end
            // @smelt:if py_value_methods
            methods: Some(smelt_py_set_method),
            item: None,
            // @smelt:end
            // @smelt:if py_wide
            wide: Some(|set: &Self, how| set.widen_set(how)),
            // @smelt:end
        })
    }
    fn from_py_value(value: &SmeltPyValue) -> Option<Self> {
        value.stored_as()/*@if py_wide*/.or_else(|| smelt_py_shared_at(value))/*@end*/.or_else(|| match value.parts()? { SmeltPyParts::Set(items) /*@if py_frozen_set*/if !value.is_frozen_set() /*@end*/=> items.iter().map(T::from_py_value).collect(), _ => None })
    }
}
impl<K: SmeltPyTyped + SmeltKey, V: SmeltPyTyped> SmeltPyTyped for SmeltJsMap<K, V> {
    fn is_builtin(&self, builtin: SmeltPyBuiltin) -> bool { matches!(builtin, SmeltPyBuiltin::Dict) }
    fn py_type_name() -> &'static str { "dict" }
    fn into_py_value(self) -> SmeltPyValue { SmeltPyValue::container(SmeltPyContainer {
            value: self,
            name: "dict",
            parts: |dict| SmeltPyParts::Dict(dict.iter().map(|(key, value)| (key.into_py_value(), value.into_py_value())).collect()),
            shown: None,
            identity: |dict| Some(dict.id),
            // @smelt:if py_value_ops
            change: None,
            // @smelt:end
            // @smelt:if py_value_methods
            methods: Some(|dict, call| smelt_py_dict_method(dict, call, |_| None, || dict.iter().collect::<Self>().into_py_value())),
            item: Some(smelt_py_dict_entry),
            // @smelt:end
            // @smelt:if py_wide
            wide: Some(|dict: &Self, how| dict.widen_dict(how)),
            // @smelt:end
        })
    }
    fn from_py_value(value: &SmeltPyValue) -> Option<Self> {
        value.stored_as()/*@if py_wide*/.or_else(|| smelt_py_shared_at(value))/*@end*/.or_else(|| match value.parts()? { SmeltPyParts::Dict(entries) => entries.iter().map(|(key, value)| Some((K::from_py_value(key)?, V::from_py_value(value)?))).collect(), _ => None })
    }
}
// @smelt:end

// @smelt:if py_tuple
impl<T: SmeltPyTyped> SmeltPyTyped for SmeltPyTuple<T> {
    // @smelt:if py_value_ops
    fn smelt_len(&self) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> { Ok(SmeltPyInt::from(self.items.borrow().len())) }
    // @smelt:end
    fn is_builtin(&self, builtin: SmeltPyBuiltin) -> bool { matches!(builtin, SmeltPyBuiltin::Tuple) }
    fn py_type_name() -> &'static str { "tuple" }
    fn into_py_value(self) -> SmeltPyValue { SmeltPyValue::container(SmeltPyContainer {
            value: self,
            name: "tuple",
            parts: |tuple| SmeltPyParts::Tuple(tuple.items.borrow().iter().cloned().map(SmeltPyTyped::into_py_value).collect()),
            shown: None,
            identity: |_| None,
            // @smelt:if py_value_ops
            change: None,
            // @smelt:end
            // @smelt:if py_value_methods
            methods: None,
            item: None,
            // @smelt:end
            // @smelt:if py_wide
            wide: None,
            // @smelt:end
        })
    }
    fn from_py_value(value: &SmeltPyValue) -> Option<Self> {
        value.stored_as().or_else(|| match value.parts()? { SmeltPyParts::Tuple(items) => items.iter().map(T::from_py_value).collect::<Option<Vec<T>>>().map(|items| Self::new(items.into())), _ => None })
    }
    fn from_py_key(value: &SmeltPyValue) -> Option<Self> {
        value.stored_as().or_else(|| match value.parts()? { SmeltPyParts::Tuple(items) => items.iter().map(T::from_py_key).collect::<Option<Vec<T>>>().map(|items| Self::new(items.into())), _ => None })
    }
}
// @smelt:end
// @smelt:if py_range_object

impl SmeltPyTyped for SmeltPyRangeObject {
    // @smelt:if py_value_ops
    fn smelt_len(&self) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> { self.len().map(SmeltPyInt::from) }
    // @smelt:end
    fn is_builtin(&self, builtin: SmeltPyBuiltin) -> bool { matches!(builtin, SmeltPyBuiltin::Range) }
    fn py_type_name() -> &'static str { "range" }
    fn into_py_value(self) -> SmeltPyValue { SmeltPyValue::container(SmeltPyContainer {
            value: self,
            name: "range",
            parts: |range| SmeltPyParts::Range(range.clone()),
            shown: None,
            identity: |range| Some(::std::rc::Rc::as_ptr(&range.0).addr()),
            // @smelt:if py_value_ops
            change: None,
            // @smelt:end
            // @smelt:if py_value_methods
            methods: Some(smelt_py_range_method),
            item: None,
            // @smelt:end
            // @smelt:if py_wide
            wide: None,
            // @smelt:end
        })
    }
    fn from_py_value(value: &SmeltPyValue) -> Option<Self> { value.stored_as() }
}
// @smelt:end

//~ `collections`' types keep their own `repr` and are read back as themselves.
//~ The three mappings are dicts: they equal one with the same entries, and a
//~ `dict` slot reads one as a new dict.
// @smelt:if py_collections
impl<T: SmeltPyTyped + PartialEq> SmeltPyTyped for SmeltPyDeque<T> {
    fn py_type_name() -> &'static str { "deque" }
    fn into_py_value(self) -> SmeltPyValue { SmeltPyValue::container(SmeltPyContainer {
            value: self,
            name: "deque",
            parts: |deque| { let store = deque.store.borrow(); SmeltPyParts::Deque(store.items.iter().cloned().map(SmeltPyTyped::into_py_value).collect(), store.maxlen) },
            shown: Some(|deque| { let store = deque.store.borrow(); let items = smelt_py_dynamic_repr(store.items.iter()); store.maxlen.map_or_else(|| format!("deque([{items}])"), |bound| format!("deque([{items}], maxlen={bound})")) }),
            identity: |deque| Some(::std::rc::Rc::as_ptr(&deque.store).addr()),
            // @smelt:if py_value_ops
            change: Some(smelt_py_change_deque),
            // @smelt:end
            // @smelt:if py_value_methods
            methods: Some(smelt_py_deque_method),
            item: None,
            // @smelt:end
            // @smelt:if py_wide
            wide: None,
            // @smelt:end
        })
    }
    fn from_py_value(value: &SmeltPyValue) -> Option<Self> {
        value.stored_as().or_else(|| match value.parts()? { SmeltPyParts::Deque(items, maxlen) => Some(Self::bounded(items.iter().map(T::from_py_value).collect::<Option<_>>()?, maxlen)), _ => None })
    }
}

/// The `repr`s of the items of a container, joined.
#[allow(dead_code)]
fn smelt_py_dynamic_repr<'a, T: SmeltPyTyped>(items: impl Iterator<Item = &'a T>) -> String {
    items.map(|item| item.clone().into_py_value().py_repr()).collect::<Vec<_>>().join(", ")
}

/// The entries of a mapping in a dynamic slot, as a dict writes them.
#[allow(dead_code)]
fn smelt_py_dynamic_entries<'a, K: SmeltPyTyped, V: SmeltPyTyped>(entries: impl Iterator<Item = (&'a K, &'a V)>) -> SmeltPyParts {
    SmeltPyParts::Dict(entries.map(|(key, value)| (key.clone().into_py_value(), value.clone().into_py_value())).collect())
}

impl<K: SmeltPyTyped + SmeltKey> SmeltPyTyped for SmeltPyCounter<K> {
    fn is_builtin(&self, builtin: SmeltPyBuiltin) -> bool { matches!(builtin, SmeltPyBuiltin::Dict) }
    fn py_type_name() -> &'static str { "Counter" }
    fn into_py_value(self) -> SmeltPyValue { SmeltPyValue::container(SmeltPyContainer {
            value: self,
            name: "Counter",
            parts: |counter| smelt_py_dynamic_entries(counter.store.borrow().iter()),
            shown: Some(|counter| { let ranked = counter.ranked(); if ranked.is_empty() { "Counter()".to_owned() } else { format!("Counter({})", smelt_py_dynamic_entries(ranked.iter().map(|(key, count)| (key, count))).repr()) } }),
            identity: |counter| Some(::std::rc::Rc::as_ptr(&counter.store).addr()),
            // @smelt:if py_value_ops
            change: Some(smelt_py_change_counter),
            // @smelt:end
            // @smelt:if py_value_methods
            methods: Some(smelt_py_counter_method),
            item: None,
            // @smelt:end
            // @smelt:if py_wide
            wide: None,
            // @smelt:end
        })
    }
    fn from_py_value(value: &SmeltPyValue) -> Option<Self> {
        value.stored_as().or_else(|| match value.parts()? { SmeltPyParts::Dict(entries) if value.type_name() == "Counter" => entries.iter().map(|(key, count)| Some((K::from_py_value(key)?, SmeltPyInt::from_py_value(count)?))).collect::<Option<_>>().map(Self::from_map), _ => None })
    }
}
impl<K: SmeltPyTyped + SmeltKey, V: SmeltPyTyped> SmeltPyTyped for SmeltPyDefaultDict<K, V> {
    fn is_builtin(&self, builtin: SmeltPyBuiltin) -> bool { matches!(builtin, SmeltPyBuiltin::Dict) }
    fn py_type_name() -> &'static str { "defaultdict" }
    fn into_py_value(self) -> SmeltPyValue { SmeltPyValue::container(SmeltPyContainer {
            value: self,
            name: "defaultdict",
            parts: |dict| smelt_py_dynamic_entries(dict.store.borrow().iter()),
            shown: Some(|dict| format!("defaultdict({}, {})", dict.factory_repr, smelt_py_dynamic_entries(dict.store.borrow().iter()).repr())),
            identity: |dict| Some(::std::rc::Rc::as_ptr(&dict.store).addr()),
            // @smelt:if py_value_ops
            change: None,
            // @smelt:end
            // @smelt:if py_value_methods
            methods: Some(|dict, call| smelt_py_dict_method(&dict.store, call, |key| Some(smelt_py_stored_item(key, "defaultdict").map(|key| dict.get_or_insert(key).into_py_value())), || dict.copy().into_py_value())),
            item: None,
            // @smelt:end
            // @smelt:if py_wide
            wide: None,
            // @smelt:end
        })
    }
    fn from_py_value(value: &SmeltPyValue) -> Option<Self> { value.stored_as() }
}
impl<K: SmeltPyTyped + SmeltKey, V: SmeltPyTyped> SmeltPyTyped for SmeltPyOrderedDict<K, V> {
    fn is_builtin(&self, builtin: SmeltPyBuiltin) -> bool { matches!(builtin, SmeltPyBuiltin::Dict) }
    fn py_type_name() -> &'static str { "OrderedDict" }
    fn into_py_value(self) -> SmeltPyValue { SmeltPyValue::container(SmeltPyContainer {
            value: self,
            name: "OrderedDict",
            parts: |dict| smelt_py_dynamic_entries(dict.store.borrow().iter()),
            shown: Some(|dict| { let store = dict.store.borrow(); if store.is_empty() { "OrderedDict()".to_owned() } else { format!("OrderedDict({})", smelt_py_dynamic_entries(store.iter()).repr()) } }),
            identity: |dict| Some(::std::rc::Rc::as_ptr(&dict.store).addr()),
            // @smelt:if py_value_ops
            change: None,
            // @smelt:end
            // @smelt:if py_value_methods
            methods: Some(smelt_py_ordered_method),
            item: None,
            // @smelt:end
            // @smelt:if py_wide
            wide: None,
            // @smelt:end
        })
    }
    fn from_py_value(value: &SmeltPyValue) -> Option<Self> { value.stored_as() }
}
// @smelt:end

//~ An exception is one object under every name bound to it.
impl SmeltPyObject for SmeltPyException {
    // @smelt:if unknown
    fn js_value(&self) -> SmeltUnknown { SmeltUnknown::String(self.to_string().into()) }
    // @smelt:end
    fn stored(&self) -> &dyn ::std::any::Any { self }
    fn type_name(&self) -> &'static str { Self::type_name(self) }
    fn class_names(&self) -> &'static [&'static str] {
        let classes = self.instance.as_ref().map_or(self.classes, |instance| instance.py_classes());
        if classes.is_empty() { &["Exception", "BaseException"] } else { classes }
    }
    fn object_repr(&self) -> String { self.py_repr() }
    fn object_str(&self) -> String { self.to_string() }
    fn identity(&self) -> Option<usize> { Some(self.object_id()) }
    fn object_eq(&self, other: &dyn SmeltPyObject) -> bool { self.identity() == other.identity() }
}
impl SmeltPyTyped for SmeltPyException {
    fn class_names(&self) -> &'static [&'static str] { SmeltPyObject::class_names(self) }
    fn py_type_name() -> &'static str { "BaseException" }
    fn into_py_value(self) -> SmeltPyValue { SmeltPyValue::Object(::std::rc::Rc::new(self)) }
    fn from_py_value(value: &SmeltPyValue) -> Option<Self> { value.stored_as() }
}
// @smelt:if py_exception_class
impl SmeltPyObject for SmeltPyExceptionClass {
    // @smelt:if unknown
    fn js_value(&self) -> SmeltUnknown { SmeltUnknown::String(self.py_repr().into()) }
    // @smelt:end
    fn stored(&self) -> &dyn ::std::any::Any { self }
    fn type_name(&self) -> &'static str { "type" }
    fn object_repr(&self) -> String { self.py_repr() }
    fn identity(&self) -> Option<usize> { None }
    fn object_eq(&self, other: &dyn SmeltPyObject) -> bool { other.stored().downcast_ref::<Self>() == Some(self) }
}
impl SmeltPyTyped for SmeltPyExceptionClass {
    fn py_type_name() -> &'static str { "type" }
    fn into_py_value(self) -> SmeltPyValue { SmeltPyValue::Object(::std::rc::Rc::new(self)) }
    fn from_py_value(value: &SmeltPyValue) -> Option<Self> { value.stored_as() }
}
impl SmeltPyObject for SmeltPyTraceback {
    // @smelt:if unknown
    fn js_value(&self) -> SmeltUnknown { SmeltUnknown::String(self.py_repr().into()) }
    // @smelt:end
    fn stored(&self) -> &dyn ::std::any::Any { self }
    fn type_name(&self) -> &'static str { "traceback" }
    fn object_repr(&self) -> String { self.py_repr() }
    fn identity(&self) -> Option<usize> { None }
    fn object_eq(&self, other: &dyn SmeltPyObject) -> bool { other.stored().downcast_ref::<Self>() == Some(self) }
}
impl SmeltPyTyped for SmeltPyTraceback {
    fn py_type_name() -> &'static str { "traceback" }
    fn into_py_value(self) -> SmeltPyValue { SmeltPyValue::Object(::std::rc::Rc::new(self)) }
    fn from_py_value(value: &SmeltPyValue) -> Option<Self> { value.stored_as() }
}
// @smelt:end
#[allow(unused_macros)]
macro_rules! smelt_py_library_value {
    ($class:ty, $name:expr, $identity:expr, { $($answers:item)* }) => {
        impl SmeltPyObject for $class {
            // @smelt:if unknown
            fn js_value(&self) -> SmeltUnknown { SmeltUnknown::String(self.py_str().into()) }
            // @smelt:end
            fn stored(&self) -> &dyn ::std::any::Any { self }
            fn type_name(&self) -> &'static str { ($name)(self) }
            fn object_repr(&self) -> String { self.py_repr() }
            fn object_str(&self) -> String { self.py_str() }
            fn class_names(&self) -> &'static [&'static str] { &[concat!("__", stringify!($class))] }
            fn identity(&self) -> Option<usize> { ($identity)(self) }
            fn object_eq(&self, other: &dyn SmeltPyObject) -> bool { other.stored().downcast_ref::<Self>() == Some(self) }
            $($answers)*
        }
        impl SmeltPyTyped for $class {
            fn py_type_name() -> &'static str { stringify!($class).trim_start_matches("SmeltPy") }
            fn into_py_value(self) -> SmeltPyValue { SmeltPyValue::Object(::std::rc::Rc::new(self)) }
            fn from_py_value(value: &SmeltPyValue) -> Option<Self> { value.stored_as() }
        }
    };
}
// @smelt:if py_path
smelt_py_library_value!(SmeltPyPath, |_: &SmeltPyPath| "PosixPath", |_: &SmeltPyPath| None, {
    // @smelt:if py_value_ops
    fn object_order(&self, order: SmeltPyOrder, other: &SmeltPyValue) -> Option<Result<bool, Box<dyn ::std::error::Error>>> { Self::from_py_value(other).map(|right| Ok(order.holds(self.partial_cmp(&right)))) }
    // @smelt:end
    // @smelt:if py_object_hash
    fn hashed_as(&self) -> SmeltPyHashed { SmeltPyHashed::Answer(self.py_str().into_py_value()) }
    // @smelt:end
});
smelt_py_library_value!(SmeltPyStat, |_: &SmeltPyStat| "os.stat_result", |_: &SmeltPyStat| None, {});
// @smelt:end
// @smelt:if py_bytes
smelt_py_library_value!(SmeltPyBytes, |_: &SmeltPyBytes| "bytes", |_: &SmeltPyBytes| None, {
    fn object_truthy(&self) -> bool { !self.0.is_empty() }
    // @smelt:if py_value_ops
    fn object_order(&self, order: SmeltPyOrder, other: &SmeltPyValue) -> Option<Result<bool, Box<dyn ::std::error::Error>>> { Self::from_py_value(other).map(|right| Ok(order.holds(self.partial_cmp(&right)))) }
    fn object_measure(&self, measure: SmeltPyMeasure) -> Option<Result<SmeltPyValue, Box<dyn ::std::error::Error>>> { (measure == SmeltPyMeasure::Len).then(|| Ok(self.len().into_py_value())) }
    // @smelt:end
    // @smelt:if py_object_hash
    fn hashed_as(&self) -> SmeltPyHashed { SmeltPyHashed::Answer(self.py_repr().into_py_value()) }
    // @smelt:end
});
// @smelt:end
// @smelt:if py_file
smelt_py_library_value!(SmeltPyTextFile, |_: &SmeltPyTextFile| "TextIOWrapper", |file: &SmeltPyTextFile| Some(::std::rc::Rc::as_ptr(&file.0).addr()), {});
smelt_py_library_value!(SmeltPyBinaryFile, |file: &SmeltPyBinaryFile| file.0.class_name, |file: &SmeltPyBinaryFile| Some(::std::rc::Rc::as_ptr(&file.0).addr()), {});
// @smelt:end
// @smelt:if py_temporary
smelt_py_library_value!(SmeltPyTemporaryDirectory, |_: &SmeltPyTemporaryDirectory| "TemporaryDirectory", |folder: &SmeltPyTemporaryDirectory| Some(::std::rc::Rc::as_ptr(&folder.0).addr()), {});
// @smelt:end
// @smelt:if py_re
smelt_py_library_value!(SmeltPyPattern, |_: &SmeltPyPattern| "Pattern", |pattern: &SmeltPyPattern| Some(::std::rc::Rc::as_ptr(&pattern.0).addr()), {});
smelt_py_library_value!(SmeltPyMatch, |_: &SmeltPyMatch| "Match", |found: &SmeltPyMatch| Some(::std::rc::Rc::as_ptr(&found.0).addr()), {});
// @smelt:end
// @smelt:if iterator_result
// @smelt:if py_value_methods
impl<Y: SmeltPyTyped, R: Clone + Default + 'static, N: 'static> SmeltPyObject for SmeltGenerator<Y, R, N> {
    fn object_method(&self, call: &SmeltPyArguments<'_>) -> SmeltPyAnswer {
        match call.method {
            "__iter__" => Ok(Some(self.clone().into_py_value())),
            "__next__" => match self.try_resume(SmeltGeneratorCommand::Next(None))? {
                SmeltGeneratorResult::Yielded(value) => Ok(Some(value.into_py_value())),
                SmeltGeneratorResult::Complete(_) => Err(SmeltPyException::new(&["StopIteration", "Exception", "BaseException"], vec![]).into_error()),
            },
            _ => Ok(None),
        }
    }
// @smelt:else
//= impl<Y: 'static, R: 'static, N: 'static> SmeltPyObject for SmeltGenerator<Y, R, N> {
// @smelt:end
    // @smelt:if unknown
    fn js_value(&self) -> SmeltUnknown { SmeltUnknown::Undefined }
    // @smelt:end
    fn stored(&self) -> &dyn ::std::any::Any { self }
    fn type_name(&self) -> &'static str { "generator" }
    fn object_repr(&self) -> String { "<generator object>".to_owned() }
    fn identity(&self) -> Option<usize> { Some(Self::identity(self)) }
    fn object_eq(&self, other: &dyn SmeltPyObject) -> bool { SmeltPyObject::identity(self) == other.identity() }
}
// @smelt:if py_value_methods
impl<Y: SmeltPyTyped, R: Clone + Default + 'static, N: 'static> SmeltPyTyped for SmeltGenerator<Y, R, N> {
// @smelt:else
//= impl<Y: 'static, R: 'static, N: 'static> SmeltPyTyped for SmeltGenerator<Y, R, N> {
// @smelt:end
    fn py_type_name() -> &'static str { "generator" }
    fn into_py_value(self) -> SmeltPyValue { SmeltPyValue::Object(::std::rc::Rc::new(self)) }
    fn from_py_value(value: &SmeltPyValue) -> Option<Self> { value.stored_as() }
}
// @smelt:end

macro_rules! smelt_py_typed_tuple {
    ($count:literal: $($name:ident $value:ident),+) => {
        impl<$($name: SmeltPyTyped),+> SmeltPyTyped for ($($name,)+) {
            fn is_builtin(&self, builtin: SmeltPyBuiltin) -> bool { matches!(builtin, SmeltPyBuiltin::Tuple) }
            fn py_type_name() -> &'static str { "tuple" }
            fn into_py_value(self) -> SmeltPyValue {
                SmeltPyValue::container(SmeltPyContainer {
                    value: self,
                    name: "tuple",
                    parts: |tuple| { let ($($value,)+) = tuple.clone(); SmeltPyParts::Tuple(vec![$($value.into_py_value()),+]) },
                    shown: None,
                    identity: |_| None,
                    // @smelt:if py_value_ops
                    change: None,
                    // @smelt:end
                    // @smelt:if py_value_methods
                    methods: None,
                    item: None,
                    // @smelt:end
                    // @smelt:if py_wide
                    wide: None,
                    // @smelt:end
                })
            }
            fn from_py_value(value: &SmeltPyValue) -> Option<Self> {
                value.stored_as().or_else(|| match value.parts()? {
                    SmeltPyParts::Tuple(items) if items.len() == $count => { let mut items = items.iter(); Some(($($name::from_py_value(items.next()?)?,)+)) }
                    _ => None,
                })
            }
            // @smelt:if py_typed_dict
            fn misread(value: &SmeltPyValue) -> Box<dyn ::std::error::Error> {
                if let Some(SmeltPyParts::Tuple(items)) = value.parts() && items.len() == $count {
                    let mut items = items.iter();
                    $(if let Some(item) = items.next() && $name::from_py_value(item).is_none() { return $name::misread(item); })+
                }
                smelt_py_misfit::<Self>(value)
            }
            // @smelt:end
            fn from_py_key(value: &SmeltPyValue) -> Option<Self> {
                value.stored_as().or_else(|| match value.parts()? {
                    SmeltPyParts::Tuple(items) if items.len() == $count => { let mut items = items.iter(); Some(($($name::from_py_key(items.next()?)?,)+)) }
                    _ => None,
                })
            }
        }
    };
}
smelt_py_typed_tuple!(1: A smelt_a);
impl SmeltPyTyped for [(); 0] {
    fn is_builtin(&self, builtin: SmeltPyBuiltin) -> bool { matches!(builtin, SmeltPyBuiltin::Tuple) }
    fn py_type_name() -> &'static str { "tuple" }
    fn into_py_value(self) -> SmeltPyValue {
        SmeltPyValue::container(SmeltPyContainer {
            value: self,
            name: "tuple",
            parts: |_| SmeltPyParts::Tuple(Vec::new()),
            shown: None,
            identity: |_| None,
            // @smelt:if py_value_ops
            change: None,
            // @smelt:end
            // @smelt:if py_value_methods
            methods: None,
            item: None,
            // @smelt:end
            // @smelt:if py_wide
            wide: None,
            // @smelt:end
        })
    }
    fn from_py_value(value: &SmeltPyValue) -> Option<Self> {
        value.stored_as().or_else(|| matches!(value.parts()?, SmeltPyParts::Tuple(items) if items.is_empty()).then_some([]))
    }
}
smelt_py_typed_tuple!(2: A smelt_a, B smelt_b);
smelt_py_typed_tuple!(3: A smelt_a, B smelt_b, C smelt_c);
smelt_py_typed_tuple!(4: A smelt_a, B smelt_b, C smelt_c, D smelt_d);
smelt_py_typed_tuple!(5: A smelt_a, B smelt_b, C smelt_c, D smelt_d, E smelt_e);
smelt_py_typed_tuple!(6: A smelt_a, B smelt_b, C smelt_c, D smelt_d, E smelt_e, F smelt_f);
// @smelt:if long_tuple
smelt_py_typed_tuple!(7: A smelt_a, B smelt_b, C smelt_c, D smelt_d, E smelt_e, F smelt_f, G smelt_g);
smelt_py_typed_tuple!(8: A smelt_a, B smelt_b, C smelt_c, D smelt_d, E smelt_e, F smelt_f, G smelt_g, H smelt_h);
smelt_py_typed_tuple!(9: A smelt_a, B smelt_b, C smelt_c, D smelt_d, E smelt_e, F smelt_f, G smelt_g, H smelt_h, I smelt_i);
smelt_py_typed_tuple!(10: A smelt_a, B smelt_b, C smelt_c, D smelt_d, E smelt_e, F smelt_f, G smelt_g, H smelt_h, I smelt_i, J smelt_j);
smelt_py_typed_tuple!(11: A smelt_a, B smelt_b, C smelt_c, D smelt_d, E smelt_e, F smelt_f, G smelt_g, H smelt_h, I smelt_i, J smelt_j, K smelt_k);
smelt_py_typed_tuple!(12: A smelt_a, B smelt_b, C smelt_c, D smelt_d, E smelt_e, F smelt_f, G smelt_g, H smelt_h, I smelt_i, J smelt_j, K smelt_k, L smelt_l);
// @smelt:end

//~ A function read back at its own callable type is itself. At another one
//~ (`Callable` does not say that a function raises) it is called through its
//~ dynamic call, each argument and the result checked at the declared type.
macro_rules! smelt_py_typed_function {
    ($count:literal: $($name:ident $value:ident),*) => {
        impl<R: SmeltPyTyped, $($name: SmeltPyTyped),*> SmeltPyTyped for ::std::rc::Rc<dyn Fn($($name),*) -> R> {
            fn py_type_name() -> &'static str { "function" }
            fn into_py_value(self) -> SmeltPyValue {
                let function = self.clone();
                smelt_py_callable(self, $count, move |items| { let mut items = items.iter(); $(let $value = smelt_py_argument(&mut items)?;)* let _ = items; Ok(function($($value),*).into_py_value()) })
            }
            fn from_py_value(value: &SmeltPyValue) -> Option<Self> {
                let SmeltPyValue::Callable(function) = value else { return None; };
                Some(function.typed.downcast_ref::<Self>().cloned().unwrap_or_else(|| { let call = function.call.clone(); let read: Self = ::std::rc::Rc::new(move |$($value: $name),*| call(vec![$($value.into_py_value()),*]).and_then(|result| smelt_py_value_read(&result)).unwrap_or_else(|error| smelt_panic_throw(error))); smelt_py_read_callable(function, &read); read }))
            }
        }
        impl<R: SmeltPyTyped, $($name: SmeltPyTyped),*> SmeltPyTyped for ::std::rc::Rc<dyn Fn($($name),*) -> Result<R, Box<dyn ::std::error::Error>>> {
            fn py_type_name() -> &'static str { "function" }
            fn into_py_value(self) -> SmeltPyValue {
                let function = self.clone();
                smelt_py_callable(self, $count, move |items| { let mut items = items.iter(); $(let $value = smelt_py_argument(&mut items)?;)* let _ = items; function($($value),*).map(SmeltPyTyped::into_py_value) })
            }
            fn from_py_value(value: &SmeltPyValue) -> Option<Self> {
                let SmeltPyValue::Callable(function) = value else { return None; };
                Some(function.typed.downcast_ref::<Self>().cloned().unwrap_or_else(|| { let call = function.call.clone(); let read: Self = ::std::rc::Rc::new(move |$($value: $name),*| call(vec![$($value.into_py_value()),*]).and_then(|result| smelt_py_value_read(&result))); smelt_py_read_callable(function, &read); read }))
            }
        }
    };
}
smelt_py_typed_function!(0:);
smelt_py_typed_function!(1: A smelt_a);
smelt_py_typed_function!(2: A smelt_a, B smelt_b);
smelt_py_typed_function!(3: A smelt_a, B smelt_b, C smelt_c);
smelt_py_typed_function!(4: A smelt_a, B smelt_b, C smelt_c, D smelt_d);

/// The `TypeError` of a call that passes `given` arguments to a function of
/// `count`.
#[allow(dead_code)]
fn smelt_py_count_error(count: usize, given: usize) -> Box<dyn ::std::error::Error> {
    SmeltPyException::new(&["TypeError", "Exception", "BaseException"], vec![SmeltPyException::arg(&format!("function takes {count} positional arguments but {given} were given"))]).into_error()
}

/// A function held in a dynamic slot, of `count` parameters.
#[allow(dead_code)]
fn smelt_py_callable<F: ?Sized + 'static>(function: ::std::rc::Rc<F>, count: usize, call: impl Fn(Vec<SmeltPyValue>) -> Result<SmeltPyValue, Box<dyn ::std::error::Error>> + 'static) -> SmeltPyValue {
    // @smelt:if function_identity
    //~ An adapter between two callable types is the function it was made from.
    let identity = smelt_canonical_function_identity(&function);
    let address = identity.key();
    // @smelt:else
    let address = ::std::rc::Rc::as_ptr(&function).cast::<()>().addr();
    // @smelt:end
    // @smelt:if py_held_call
    let described = smelt_py_described_call::<SmeltPyValue>(&identity);
    let call = move |items: Vec<SmeltPyValue>| match &described {
        Some(whole) => whole(SmeltList::new(items), SmeltRecord::new()),
        None if items.len() == count => call(items),
        None => Err(smelt_py_count_error(count, items.len())),
    };
    // @smelt:else
    let call = move |items: Vec<SmeltPyValue>| if items.len() == count { call(items) } else { Err(smelt_py_count_error(count, items.len())) };
    // @smelt:end
    SmeltPyValue::Callable(SmeltPyCallable {
        typed: ::std::rc::Rc::new(function),
        address,
        // @smelt:if function_identity
        identity,
        // @smelt:end
        call: ::std::rc::Rc::new(call),
    })
}

/// Make `read`, the function `held` at another callable type, that function.
#[allow(dead_code)]
fn smelt_py_read_callable<F: ?Sized + 'static>(held: &SmeltPyCallable, read: &::std::rc::Rc<F>) {
    // @smelt:if function_identity
    smelt_link_function_identity_key(read, held.identity.clone());
    // @smelt:else
    let _ = (held, read);
    // @smelt:end
}

/// The next argument of a dynamic call, at its declared type.
#[allow(dead_code)]
fn smelt_py_argument<T: SmeltPyTyped>(items: &mut ::std::slice::Iter<'_, SmeltPyValue>) -> Result<T, Box<dyn ::std::error::Error>> {
    smelt_py_value_read(items.next().unwrap_or(&SmeltPyValue::None))
}

/// An instance of a class, held as itself, with the class's own text and `==`.
#[allow(dead_code)]
struct SmeltPyInstance<T> {
    value: T,
    name: &'static str,
    //~ Its class and the program classes above it.
    classes: &'static [&'static str],
    repr: fn(&T) -> String,
    text: fn(&T) -> String,
    same: fn(&T, &T) -> bool,
    identity: fn(&T) -> Option<usize>,
    // @smelt:if py_object_eq
    asks: fn(&T, &SmeltPyValue) -> SmeltPyAsked,
    // @smelt:end
    // @smelt:if py_object_hash
    hashed: fn(&T) -> SmeltPyHashed,
    // @smelt:end
    // @smelt:if py_typed_params
    fields: Option<fn(&T) -> Vec<SmeltPyValue>>,
    // @smelt:end
    // @smelt:if py_value_ops
    operate: fn(&T, SmeltPyArithmetic, SmeltPySide, &SmeltPyValue) -> Option<Result<SmeltPyValue, Box<dyn ::std::error::Error>>>,
    order: fn(&T, SmeltPyOrder, &SmeltPyValue) -> Option<Result<bool, Box<dyn ::std::error::Error>>>,
    measure: fn(&T, SmeltPyMeasure) -> Option<Result<SmeltPyValue, Box<dyn ::std::error::Error>>>,
    // @smelt:end
    // @smelt:if py_value_methods
    methods: SmeltPyMethods<T>,
    // @smelt:end
    // @smelt:if py_int_enum
    also: fn(&T) -> Option<SmeltPyValue>,
    // @smelt:end
    // @smelt:if py_named_tuple
    //~ What it holds as the tuple that it also is.
    items: fn(&T) -> Option<Vec<SmeltPyValue>>,
    // @smelt:end
    // @smelt:if unknown
    js: fn(&T) -> SmeltUnknown,
    // @smelt:end
}

impl<T: 'static> SmeltPyObject for SmeltPyInstance<T> {
    // @smelt:if unknown
    fn js_value(&self) -> SmeltUnknown { (self.js)(&self.value) }
    // @smelt:end
    fn stored(&self) -> &dyn ::std::any::Any { &self.value }
    fn type_name(&self) -> &'static str { self.name }
    fn class_names(&self) -> &'static [&'static str] { self.classes }
    fn object_repr(&self) -> String { (self.repr)(&self.value) }
    fn object_str(&self) -> String { (self.text)(&self.value) }
    fn identity(&self) -> Option<usize> { (self.identity)(&self.value) }
    // @smelt:if py_object_eq
    fn object_asks(&self, other: &SmeltPyValue) -> SmeltPyAsked { (self.asks)(&self.value, other) }
    // @smelt:end
    // @smelt:if py_object_hash
    fn hashed_as(&self) -> SmeltPyHashed { (self.hashed)(&self.value) }
    // @smelt:end
    // @smelt:if py_value_ops
    fn object_operate(&self, op: SmeltPyArithmetic, side: SmeltPySide, other: &SmeltPyValue) -> Option<Result<SmeltPyValue, Box<dyn ::std::error::Error>>> { (self.operate)(&self.value, op, side, other) }
    fn object_order(&self, order: SmeltPyOrder, other: &SmeltPyValue) -> Option<Result<bool, Box<dyn ::std::error::Error>>> { (self.order)(&self.value, order, other) }
    fn object_measure(&self, measure: SmeltPyMeasure) -> Option<Result<SmeltPyValue, Box<dyn ::std::error::Error>>> { (self.measure)(&self.value, measure) }
    // @smelt:end
    // @smelt:if py_value_methods
    fn object_method(&self, call: &SmeltPyArguments<'_>) -> SmeltPyAnswer { (self.methods)(&self.value, call) }
    // @smelt:end
    // @smelt:if py_int_enum
    fn member_value(&self) -> Option<SmeltPyValue> { (self.also)(&self.value) }
    // @smelt:end
    // @smelt:if py_named_tuple
    fn parts(&self) -> Option<SmeltPyParts> { (self.items)(&self.value).map(SmeltPyParts::Tuple) }
    // @smelt:end
    // @smelt:if py_typed_params
    fn compared_fields(&self) -> Option<Vec<SmeltPyValue>> { self.fields.map(|fields| fields(&self.value)) }
    fn object_eq(&self, other: &dyn SmeltPyObject) -> bool {
        match other.stored().downcast_ref::<T>() {
            Some(other) => (self.same)(&self.value, other),
            None => self.name == other.type_name() && self.compared_fields().is_some_and(|fields| other.compared_fields() == Some(fields)),
        }
    }
    // @smelt:else
//=     fn object_eq(&self, other: &dyn SmeltPyObject) -> bool { other.stored().downcast_ref::<T>().is_some_and(|other| (self.same)(&self.value, other)) }
    // @smelt:end
}

// @smelt:if unknown
//~ The crossings to and from the erased carrier. A generic body lifted to Rust
//~ generics bounds its `T` by the two conversion traits below even where it
//~ only carries the value, so `T = SmeltPyValue` needs them. They keep the
//~ value whole: it travels in a tag of its own and comes back as itself.
//~ Once a type parameter carries only the bounds its body uses, both impls
//~ and that tag go.
/// A Python value carried by the erased runtime, as itself.
#[allow(dead_code)]
fn smelt_py_value_into_erased(value: SmeltPyValue) -> SmeltUnknown { SmeltUnknown::Python(::std::rc::Rc::new(value)) }

/// A Python value handed to TypeScript, as the JavaScript value of its kind.
#[allow(dead_code)]
fn smelt_py_value_into_js(value: SmeltPyValue) -> SmeltUnknown { value.into_js() }

/// The Python value an erased one is. A value that was no Python value (one
/// TypeScript made) becomes the Python value of its kind.
#[allow(dead_code)]
fn smelt_py_value_from_erased(value: SmeltUnknown) -> SmeltPyValue {
    match value {
        SmeltUnknown::Python(value) => ::std::rc::Rc::unwrap_or_clone(value),
        SmeltUnknown::Null | SmeltUnknown::Undefined => SmeltPyValue::None,
        SmeltUnknown::Bool(value) => SmeltPyValue::Bool(value),
        SmeltUnknown::Number(value) => SmeltPyValue::Float(value),
        SmeltUnknown::String(value) => SmeltPyValue::Str(value.to_string()),
        other => other.into_py_value(),
    }
}

/// A value a generic body carried as a Python one, as the very value stored,
/// or the JavaScript value another type is converted from.
#[allow(dead_code)]
fn smelt_py_carried<T: Clone + 'static>(value: SmeltUnknown) -> Result<T, SmeltUnknown> {
    match value {
        SmeltUnknown::Python(carried) => carried.stored_as().ok_or_else(|| SmeltPyValue::clone(&carried).into_js()),
        other => Err(other),
    }
}

impl IntoSmeltUnknown for SmeltPyValue {
    fn into_smelt_unknown(self) -> SmeltUnknown { smelt_py_value_into_erased(self) }
// @smelt:if nullish_test
    fn smelt_is_nullish(&self) -> bool { matches!(self, Self::None) }
// @smelt:end
}
impl SmeltFromUnknown for SmeltPyValue {
    fn smelt_from_unknown(value: SmeltUnknown) -> Self { smelt_py_value_from_erased(value) }
}

//~ A JavaScript object in a Python slot is itself.
/// The Python text of a value no Python type has: that of a function names it one.
#[allow(dead_code)]
fn smelt_py_erased_text(value: &SmeltUnknown) -> String {
    match value {
        SmeltUnknown::Function(function) => format!("<function at {:#x}>", ::std::rc::Rc::as_ptr(function).cast::<()>().addr()),
        other => other.to_string(),
    }
}

impl SmeltPyTyped for SmeltUnknown {
    fn is_builtin(&self, builtin: SmeltPyBuiltin) -> bool { smelt_py_value_from_erased(self.clone()).is_builtin(builtin) }
    fn class_names(&self) -> &'static [&'static str] { smelt_py_value_from_erased(self.clone()).class_names() }
    fn py_type_name() -> &'static str { "object" }
    fn into_py_value(self) -> SmeltPyValue {
        if matches!(self, Self::Python(_) | Self::Null | Self::Undefined | Self::Bool(_) | Self::Number(_) | Self::String(_)) {
            return smelt_py_value_from_erased(self);
        }
        SmeltPyValue::Object(::std::rc::Rc::new(SmeltPyInstance { value: self, name: "object", classes: &[], repr: smelt_py_erased_text, text: smelt_py_erased_text, same: |left, right| left.js_strict_eq(right), identity: |_| None, /*@if py_object_eq*/asks: |_, _| SmeltPyAsked::Unwritten, /*@end*//*@if py_object_hash*/hashed: |_| SmeltPyHashed::Identity, /*@end*//*@if py_typed_params*/fields: None, /*@end*//*@if py_value_ops*/operate: |_, _, _, _| None, order: |_, _, _| None, measure: |_, _| None, /*@end*//*@if py_value_methods*/methods: |_, _| Ok(None), /*@end*//*@if py_int_enum*/also: |_| None, /*@end*//*@if py_named_tuple*/items: |_| None, /*@end*/js: Self::clone }))
    }
    fn from_py_value(value: &SmeltPyValue) -> Option<Self> { Some(value.stored_as().unwrap_or_else(|| value.clone().into_js())) }
}
// @smelt:end
// @smelt:item-end

#[cfg(test)]
mod py_value_tests {
    use super::*;

    /// The value after a trip through the erased runtime, as a generic body
    /// that only carries its `T` makes it.
    fn carried<T: IntoSmeltUnknown + SmeltFromUnknown>(value: T) -> T {
        T::smelt_from_unknown(value.into_smelt_unknown())
    }

    /// A scalar comes back at its own type: an `int` is not a `float` and a
    /// `bool` is not an `int`, though all three compare equal.
    #[test]
    fn scalars_survive_the_erased_runtime() {
        for (value, name, text) in [
            (SmeltPyValue::None, "NoneType", "None"),
            (true.into_py_value(), "bool", "True"),
            (SmeltPyInt::from(3_i64).into_py_value(), "int", "3"),
            (3.0_f64.into_py_value(), "float", "3.0"),
            ("a'b".to_owned().into_py_value(), "str", "\"a'b\""),
        ] {
            let back = carried(value.clone());
            assert_eq!(back.type_name(), name);
            assert_eq!(back.py_repr(), text);
            assert_eq!(back, value);
        }
        let big = SmeltPyInt::from_literal_digits("123456789012345678901234567890").into_py_value();
        assert_eq!(carried(big).py_repr(), "123456789012345678901234567890");
    }

    /// An item that counts how often it is made a dynamic value.
    #[derive(Clone)]
    struct Counted(::std::rc::Rc<::std::cell::Cell<usize>>);

    impl SmeltPyTyped for Counted {
        fn py_type_name() -> &'static str { "Counted" }
        fn into_py_value(self) -> SmeltPyValue {
            self.0.set(self.0.get() + 1);
            SmeltPyValue::None
        }
        fn from_py_value(_value: &SmeltPyValue) -> Option<Self> { Some(Self(::std::rc::Rc::default())) }
    }

    /// `xs += [x]` costs what it adds: the items already in the list are
    /// neither read nor copied, so appending in a loop is linear.
    #[test]
    fn an_in_place_append_leaves_the_items_there_alone() {
        let conversions = ::std::rc::Rc::new(::std::cell::Cell::new(0));
        let list = SmeltList::from(vec![Counted(::std::rc::Rc::clone(&conversions)); 3]);
        let added = SmeltList::from(vec![SmeltPyInt::from(1_i64)]).into_py_value();
        let changed = smelt_py_arithmetic_in_place(SmeltPyArithmetic::Add, &list.clone().into_py_value(), &added);
        assert!(changed.is_ok(), "a list takes the items of a list");
        assert_eq!(list.borrow().len(), 4);
        assert_eq!(conversions.get(), 0);
    }

    /// A list comes back as the same list: an append through the typed handle
    /// shows in the dynamic value, and the other way round.
    #[test]
    fn a_list_survives_as_the_same_object() {
        let list = SmeltList::from(vec![SmeltPyInt::from(1_i64)]);
        let back = carried(list.clone().into_py_value());
        list.borrow_mut().push(SmeltPyInt::from(2_i64));
        assert_eq!(back.py_repr(), "[1, 2]");
        let read = SmeltList::<SmeltPyInt>::from_py_value(&back).expect("a list of int");
        read.borrow_mut().push(SmeltPyInt::from(3_i64));
        assert_eq!(list.borrow().len(), 3);
        assert!(back.is_same(&list.into_py_value()));
    }

    /// A function comes back as the same function, and still runs.
    #[test]
    fn a_function_survives_as_the_same_object() {
        type Step = ::std::rc::Rc<dyn Fn(SmeltPyInt) -> SmeltPyInt>;
        let step: Step = ::std::rc::Rc::new(|value| value + SmeltPyInt::from(1_i64));
        let back = carried(step.clone().into_py_value());
        assert!(back.is_same(&step.clone().into_py_value()));
        let read = Step::from_py_value(&back).expect("a function");
        assert!(::std::rc::Rc::ptr_eq(&read, &step));
        assert_eq!(read(SmeltPyInt::from(1_i64)).py_repr(), "2");
    }

    /// An instance comes back as the same instance.
    #[test]
    fn an_instance_survives_as_the_same_object() {
        #[derive(Clone)]
        struct Point(::std::rc::Rc<::std::cell::Cell<i64>>);
        let point = Point(::std::rc::Rc::new(::std::cell::Cell::new(1)));
        let value = SmeltPyValue::Object(::std::rc::Rc::new(SmeltPyInstance {
            value: point.clone(),
            name: "Point",
            classes: &["Point"],
            repr: |point| format!("Point({})", point.0.get()),
            text: |point| format!("at {}", point.0.get()),
            same: |left, right| ::std::rc::Rc::ptr_eq(&left.0, &right.0),
            identity: |point| Some(::std::rc::Rc::as_ptr(&point.0).addr()),
            asks: |_, _| SmeltPyAsked::Unwritten,
            hashed: |_| SmeltPyHashed::Identity,
            fields: None,
            operate: |_, _, _, _| None,
            order: |_, _, _| None,
            measure: |_, _| None,
            also: |_| None,
            items: |_| None,
            methods: |_, _| Ok(None),
            js: |_| SmeltUnknown::Undefined,
        }));
        let back = carried(value.clone());
        point.0.set(7);
        assert_eq!(back.py_repr(), "Point(7)");
        assert_eq!(back.py_str(), "at 7");
        assert!(back == value && back.is_same(&value));
    }

    /// An instance held behind a dynamic value is still of its own class and of
    /// every class above it, and of no other.
    #[test]
    fn an_instance_keeps_its_class_behind_a_dynamic_value() {
        let value = SmeltPyValue::Object(::std::rc::Rc::new(SmeltPyInstance {
            value: 5_i64,
            name: "B",
            classes: &["B", "A"],
            repr: |_| "B".to_owned(),
            text: |_| "B".to_owned(),
            same: |left, right| left == right,
            identity: |_| None,
            asks: |_, _| SmeltPyAsked::Unwritten,
            hashed: |_| SmeltPyHashed::Identity,
            fields: None,
            operate: |_, _, _, _| None,
            order: |_, _, _| None,
            measure: |_, _| None,
            also: |_| None,
            items: |_| None,
            methods: |_, _| Ok(None),
            js: |_| SmeltUnknown::Undefined,
        }));
        let back = carried(value);
        assert!(back.is_instance(&["B"]) && back.is_instance(&["A"]));
        assert!(!back.is_instance(&["C"]) && !back.is_builtin(SmeltPyBuiltin::Int));
        // An optional and a union ask the value they hold.
        let erased = Some(back.into_smelt_unknown());
        assert!(erased.is_instance(&["B"]) && erased.is_instance(&["A"]));
        assert!(!erased.is_instance(&["C"]));
    }

    /// A value a declared type cannot hold raises, naming both types.
    #[test]
    fn a_read_at_another_type_raises() {
        let error = smelt_py_value_read::<SmeltPyInt>(&"x".to_owned().into_py_value())
            .expect_err("a str is no int");
        assert!(error.to_string().contains("expected int, got str"), "{error}");
        assert!(smelt_py_value_read::<bool>(&SmeltPyInt::from(1_i64).into_py_value()).is_err());
        assert!(smelt_py_value_read::<Option<bool>>(&SmeltPyValue::None).is_ok_and(|value| value.is_none()));
    }
}
