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
}

//~ The Rust type's own reading: a `None` in it is `undefined`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SmeltOwnAbsence;

impl<T: IntoSmeltUnknown + SmeltFromUnknown> SmeltAbsence<T> for SmeltOwnAbsence {
    fn erase(value: T) -> SmeltUnknown { value.smelt_into_shared_unknown() }
}

//~ `None` is `null`; `A` reads what is there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SmeltNullAbsence<A>(::std::marker::PhantomData<A>);

impl<T, A: SmeltAbsence<T>> SmeltAbsence<Option<T>> for SmeltNullAbsence<A> {
    fn erase(value: Option<T>) -> SmeltUnknown { value.map_or(SmeltUnknown::Null, A::erase) }
}

//~ `None` is `undefined`; `A` reads what is there (the `null` of a
//~ `T | null | undefined`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SmeltUndefinedAbsence<A>(::std::marker::PhantomData<A>);

impl<T, A: SmeltAbsence<T>> SmeltAbsence<Option<T>> for SmeltUndefinedAbsence<A> {
    fn erase(value: Option<T>) -> SmeltUnknown { value.map_or(SmeltUnknown::Undefined, A::erase) }
}

// @smelt:item-end
