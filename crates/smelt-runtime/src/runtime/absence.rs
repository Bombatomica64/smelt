// Which absent value a generic function's `None` is.

// @smelt:item SmeltAbsence when absences & unknown
//~ How a generic function reads a `T` it hands to an erased slot (`x === null`,
//~ `typeof x`, `console.log(x)`).
//~
//~ `number | null` and `number | undefined` are both `Option<f64>`, so the Rust
//~ type alone cannot say which absent value its `None` is. The caller knows, and
//~ says it with a type: `kind::<_, SmeltNullAbsence<SmeltOwnAbsence>>(value)`,
//~ as a `HashMap<K, V, S>` is told its hasher. It has no value, so it costs
//~ nothing when the program runs.
pub trait SmeltAbsence<T>: Clone + ::std::fmt::Debug + Default + PartialEq + 'static {
    fn erase(value: T) -> SmeltUnknown;
// @smelt:if null_test
    //~ Whether `value` erases to `null`, asked where it is, with no copy of it.
    fn is_null(value: &T) -> bool;
// @smelt:end
}

//~ The Rust type's own reading: a `None` in it is `undefined`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SmeltOwnAbsence;

impl<T: IntoSmeltUnknown + SmeltFromUnknown> SmeltAbsence<T> for SmeltOwnAbsence {
    fn erase(value: T) -> SmeltUnknown { value.smelt_into_shared_unknown() }
// @smelt:if null_test
    fn is_null(value: &T) -> bool { value.smelt_is_null() }
// @smelt:end
}

//~ `None` is `null`; `A` reads what is there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SmeltNullAbsence<A>(::std::marker::PhantomData<A>);

impl<T, A: SmeltAbsence<T>> SmeltAbsence<Option<T>> for SmeltNullAbsence<A> {
    fn erase(value: Option<T>) -> SmeltUnknown { value.map_or(SmeltUnknown::Null, A::erase) }
// @smelt:if null_test
    fn is_null(value: &Option<T>) -> bool { value.as_ref().is_none_or(A::is_null) }
// @smelt:end
}

//~ `None` is `undefined`; `A` reads what is there (the `null` of a
//~ `T | null | undefined`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SmeltUndefinedAbsence<A>(::std::marker::PhantomData<A>);

impl<T, A: SmeltAbsence<T>> SmeltAbsence<Option<T>> for SmeltUndefinedAbsence<A> {
    fn erase(value: Option<T>) -> SmeltUnknown { value.map_or(SmeltUnknown::Undefined, A::erase) }
// @smelt:if null_test
    fn is_null(value: &Option<T>) -> bool { value.as_ref().is_some_and(A::is_null) }
// @smelt:end
}

// @smelt:item-end
