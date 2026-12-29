//! How a function of one type is called through another, decided before
//! anything is written.
//!
//! JavaScript calls every function the same way: it binds the arguments it is
//! given to the parameters the function has, fills the rest with `undefined`
//! and drops what is left over. Rust fixes all of that in the type. So a
//! function at another function type is a closure of the wanted type that calls
//! it, and [`AdapterPlan`] says how: where each argument comes from, how it is
//! passed, what happens to an error, what the call answers.
//!
//! [`FunctionEmitter::adapter_plan`] decides it for every such closure, whether
//! the function is a local, a parameter or a value inside a container. The plan
//! holds no Rust text; [`super::function_adapter`] writes it. A part (one
//! argument, the result) is given as the two types it is between, and
//! converting it is [`FunctionEmitter::convert`]'s question. A type may name
//! itself through its functions, so a plan never holds another one.
//!
//! # Requirements
//!
//! Behavior: the wrapped function is called once per call of the adapter, with
//! the arguments JavaScript would bind; it is the same function to `===`, to
//! its own properties and to `length`.
//!
//! Type preservation: only a pair of types that differ is converted. An
//! argument both sides take by reference is lent on untouched.

use crate::generic_bindings::CalleeTypeParamBindings;
use smelt_hir::{Absence, FunctionType, Type, TypeId};

use super::super::FunctionEmitter;
use crate::EmitError;
use crate::runtime_demand::Need;
use crate::type_substitution::TypeSubstitution;

/// How a function is called through another function type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::emitter) struct AdapterPlan {
    /// The arguments of the call, one for each parameter of the wrapped function.
    pub(in crate::emitter) arguments: Vec<Argument>,
    /// What becomes of an error the call answers.
    pub(in crate::emitter) errors: CallErrors,
    /// What the adapter answers.
    pub(in crate::emitter) answer: Answer,
    /// Whether the adapter's own answer is a `Result`.
    pub(in crate::emitter) is_fallible: bool,
    /// What ties the adapter to the function it wraps.
    pub(in crate::emitter) tie: Tie,
}

/// One argument of the wrapped function.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) struct Argument {
    /// Where it comes from.
    pub(in crate::emitter) from: ArgumentSource,
    /// How the wrapped function takes it.
    pub(in crate::emitter) passing: Passing,
    /// The type of the parameter.
    pub(in crate::emitter) param: TypeId,
    /// Whether a call may leave it out.
    pub(in crate::emitter) may_be_omitted: bool,
    /// Whether the parameter is of a type parameter with no name here that the
    /// function, a value, has fixed: Rust knows its type and this code does not.
    /// One that is written into the call has fixed none, and takes it erased.
    pub(in crate::emitter) is_inferred: bool,
}

/// Where an argument of the wrapped function comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum ArgumentSource {
    /// The adapter's own parameter, lent on as it came.
    Lent {
        /// The adapter's parameter.
        index: usize,
    },
    /// The adapter's own parameter, converted.
    Own {
        /// The adapter's parameter.
        index: usize,
        /// The type it is declared with.
        declared: TypeId,
        /// Whether the converted list is kept as long as the adapter
        /// ([`FunctionEmitter::adapter_keeps_view`]).
        is_kept: bool,
    },
    /// One element of the adapter's rest list: `(a, b) => ..` at
    /// `(...args: number[]) => ..`.
    Element {
        /// The adapter's rest parameter.
        list: usize,
        /// The position in it.
        offset: usize,
        /// The type of its elements.
        item: TypeId,
    },
    /// The adapter's rest list without its first elements: `(a, ...more) => ..`
    /// at `(...args: number[]) => ..`.
    Tail {
        /// The adapter's rest parameter.
        list: usize,
        /// How many elements the parameters before took.
        offset: usize,
        /// The type of its elements.
        item: TypeId,
        /// The type of the elements the wrapped function takes.
        wanted: TypeId,
    },
    /// A list of the adapter's parameters from one on, its rest list spread:
    /// `(...args) => ..` at `(a: number, b: number) => ..`.
    Collected {
        /// The first parameter in the list.
        from: usize,
        /// The type of the elements the wrapped function takes.
        wanted: TypeId,
    },
    /// Nothing: the caller passes no such argument.
    Missing,
}

/// How a parameter is passed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum Passing {
    /// Owned.
    Value,
    /// By shared reference.
    Shared,
    /// By mutable reference.
    Mutable,
    /// As the arguments of an erased call, which takes a vector of them.
    Arguments,
}

impl Passing {
    /// The Rust type of a list built for an argument passed this way.
    pub(super) fn list_type(self) -> &'static str {
        if matches!(self, Self::Arguments) {
            "Vec"
        } else {
            "SmeltList"
        }
    }
}

/// What becomes of an error the wrapped function answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum CallErrors {
    /// It answers none, or its promise carries it.
    None,
    /// The adapter answers it too.
    Propagated,
    /// The adapter cannot answer one, and throws it.
    Thrown,
    /// The adapter answers a promise, which is rejected with it.
    Rejected,
}

/// What an adapter answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum Answer {
    /// Nothing, once the function was called.
    Nothing {
        /// The absent type wanted.
        wanted: TypeId,
        /// Whether the function answers a promise, which nobody will await.
        is_promise: bool,
    },
    /// The absent value the function answers, or none at all when it never
    /// returns, in a slot of another type.
    Absent {
        /// Which absent value.
        absence: Absence,
        /// The type of the slot.
        wanted: TypeId,
    },
    /// The value, converted.
    Value {
        /// Its type.
        from: TypeId,
        /// The type wanted.
        wanted: TypeId,
    },
}

/// What ties an adapter to the function it wraps, which it is to JavaScript.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum Tie {
    /// Nothing: it is lent to one call, or no program could tell.
    None,
    /// The two share one identity.
    SameFunction,
    /// The function takes more arguments than the slot passes. An erased call of
    /// the adapter reaches it with all of them.
    Narrowed,
    /// The function is an erased one, whose handle keeps its length.
    Erased,
    /// Such a one, which a call of the adapter that omits an argument reaches
    /// whole (`emitter::counted_calls`).
    Counting,
}

/// The function an adapter wraps.
#[derive(Clone, Copy)]
pub(in crate::emitter) struct Wrapped<'a> {
    /// The type it is held with, which says how it takes its parameters.
    pub(in crate::emitter) abi: &'a FunctionType,
    /// The types of its parameters where it is used.
    pub(in crate::emitter) params: &'a [TypeId],
    /// How it is held.
    pub(in crate::emitter) held: Held,
}

/// How a function that is wrapped is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum Held {
    /// A parameter of the enclosing function, which only borrows it.
    Borrowed,
    /// A shared handle.
    Shared,
    /// An erased function, called with one vector of erased arguments.
    Erased,
    /// A closure or a method written with parameters it owns, whatever a
    /// function type with the same parameters would say.
    Written,
}

/// The function type an adapter has.
pub(in crate::emitter) struct Wanted<'a> {
    /// The type as declared, which says how it takes its parameters.
    pub(in crate::emitter) abi: &'a FunctionType,
    /// The types of its parameters at this call.
    pub(in crate::emitter) params: Vec<TypeId>,
    /// The type of its result at this call.
    pub(in crate::emitter) result: TypeId,
    /// What the callee's type parameters are where `result` is a generic union
    /// of the callee ([`FunctionEmitter::callback_union_bindings`]).
    pub(in crate::emitter) answered_union: Option<CalleeTypeParamBindings>,
    /// Whether the adapter is lent to one call, and dropped when that returns.
    pub(in crate::emitter) lasts_one_call: bool,
    /// Whether its arguments arrive as the one vector of an erased call,
    /// `smelt_args`, and not as parameters.
    pub(in crate::emitter) takes_vector: bool,
}

impl AdapterPlan {
    /// How many arguments an adapter that is given a vector of them
    /// ([`Wanted::takes_vector`]) reads one by one.
    pub(super) fn read_singly(&self) -> usize {
        let single = |argument: &&Argument| matches!(argument.from, ArgumentSource::Element { .. });
        self.arguments.iter().filter(single).count()
    }
}

impl<'a> Wanted<'a> {
    /// A function of type `declared` that is a value of its own.
    pub(in crate::emitter) fn stored(declared: &'a FunctionType) -> Self {
        Self {
            abi: declared,
            params: declared.params.clone(),
            result: declared.return_ty,
            answered_union: None,
            lasts_one_call: false,
            takes_vector: false,
        }
    }

    /// The erased callable of type `erased`, called with one vector.
    pub(in crate::emitter) fn erased(erased: &'a FunctionType) -> Self {
        Self {
            abi: erased,
            params: erased.params.clone(),
            result: erased.return_ty,
            answered_union: None,
            lasts_one_call: false,
            takes_vector: true,
        }
    }
}

impl FunctionEmitter<'_> {
    /// How the function `wrapped` is called through `wanted`.
    ///
    /// # Errors
    /// A type the program does not have.
    pub(in crate::emitter) fn adapter_plan(
        &self,
        wrapped: Wrapped<'_>,
        wanted: &Wanted<'_>,
    ) -> Result<AdapterPlan, EmitError> {
        let types = &self.mir.types;
        let is_promise = |ty: TypeId| matches!(types.get(ty), Some(Type::Future(_)));
        let answers_promise = wrapped.held != Held::Erased && is_promise(wrapped.abi.return_ty);
        let arguments = wrapped
            .params
            .iter()
            .enumerate()
            .map(|(index, param)| self.adapter_argument(wrapped, wanted, index, *param))
            .collect::<Result<Vec<_>, _>>()?;
        let errors = if !wrapped.abi.may_throw || answers_promise || wrapped.held == Held::Erased {
            CallErrors::None
        } else if is_promise(wanted.result) {
            CallErrors::Rejected
        } else if wanted.abi.may_throw {
            CallErrors::Propagated
        } else {
            CallErrors::Thrown
        };
        // An erased function answers an erased value, whatever its type says.
        let from = if wrapped.held == Held::Erased {
            self.type_id(Type::Unknown)?
        } else {
            wrapped.abi.return_ty
        };
        let never_answers = match types.get(from) {
            Some(Type::None(absence)) => Some(*absence),
            Some(Type::Never) => Some(Absence::Undefined),
            _ => None,
        };
        let answer = if from == wanted.result {
            Answer::Value { from, wanted: from }
        } else if types.get(wanted.result).is_some_and(Type::is_bare_absent) {
            Answer::Nothing {
                wanted: wanted.result,
                is_promise: answers_promise,
            }
        } else if let Some(absence) = never_answers {
            Answer::Absent {
                absence,
                wanted: wanted.result,
            }
        } else {
            Answer::Value {
                from,
                wanted: wanted.result,
            }
        };
        Ok(AdapterPlan {
            arguments,
            errors,
            answer,
            is_fallible: wanted.abi.may_throw && !is_promise(wanted.result),
            tie: self.adapter_tie(wrapped, wanted),
        })
    }

    /// What ties the adapter of `wrapped` to it.
    fn adapter_tie(&self, wrapped: Wrapped<'_>, wanted: &Wanted<'_>) -> Tie {
        let demand = self.context.demand();
        if wanted.lasts_one_call {
            return Tie::None;
        }
        match wrapped.held {
            Held::Borrowed | Held::Written => Tie::None,
            Held::Erased if wanted.abi.rest.is_none() && self.counts_calls_of(wanted) => {
                Tie::Counting
            }
            Held::Erased if demand.has(Need::Unknown) => Tie::Erased,
            Held::Shared
                if demand.has(Need::Unknown)
                    && wanted.abi.rest.is_none()
                    && (wrapped.abi.params.len() > wanted.abi.params.len()
                        || self.may_count(wrapped, wanted)) =>
            {
                Tie::Narrowed
            }
            Held::Shared if demand.has(Need::FunctionIdentity) => Tie::SameFunction,
            Held::Shared | Held::Erased => Tie::None,
        }
    }

    /// Whether a function that counts its arguments can be called at `wanted`.
    fn counts_calls_of(&self, wanted: &Wanted<'_>) -> bool {
        self.context.demand().has(Need::CountedCalls)
            && self.context.counted_calls().reach(
                self.mir,
                &wanted.abi.params,
                wanted.abi.return_ty,
            )
    }

    /// Whether `wrapped` can tell a call of its adapter that omits an argument
    /// from one that passes `undefined` (`emitter::counted_calls`): the adapter
    /// then has to be a value of its own, by which the call finds the function.
    pub(in crate::emitter) fn may_count(&self, wrapped: Wrapped<'_>, wanted: &Wanted<'_>) -> bool {
        self.counts_calls_of(wanted)
            && matches!(wrapped.held, Held::Shared | Held::Erased)
            && wrapped.abi.rest.is_some()
            && wanted.abi.rest.is_none()
            && !wanted.takes_vector
            && !wanted.params.is_empty()
    }

    /// The argument for the parameter `index` of `wrapped`, of type `param`.
    pub(in crate::emitter) fn adapter_argument(
        &self,
        wrapped: Wrapped<'_>,
        wanted: &Wanted<'_>,
        index: usize,
        param: TypeId,
    ) -> Result<Argument, EmitError> {
        let passing = match wrapped.held {
            Held::Written => Passing::Value,
            Held::Erased => Passing::Arguments,
            Held::Borrowed | Held::Shared => self.parameter_passed(wrapped.abi, index, param),
        };
        let from = self.argument_source(wrapped, wanted, (index, param))?;
        Ok(Argument {
            from,
            passing,
            param,
            may_be_omitted: wrapped.abi.may_omit(index),
            is_inferred: wrapped.held != Held::Written && self.is_unspelled(param),
        })
    }

    /// How a function of type `abi` takes its parameter `index`, whose type is
    /// `param` where the declaration has none.
    pub(in crate::emitter) fn parameter_passed(
        &self,
        abi: &FunctionType,
        index: usize,
        param: TypeId,
    ) -> Passing {
        let declared = abi.params.get(index).copied().unwrap_or(param);
        if self.param_passed_by_mut_ref(abi, index) {
            Passing::Mutable
        } else if self.callback_param_is_shared_reference(abi, index, declared) {
            Passing::Shared
        } else {
            Passing::Value
        }
    }

    /// Whether `param`, the rest of `abi`, is a type parameter that stands for
    /// the whole argument list: the function takes the arguments as one tuple.
    pub(super) fn is_argument_list_of(&self, abi: &FunctionType, param: TypeId) -> bool {
        crate::generic_bindings::argument_list_slot(self.mir, abi).is_some()
            && matches!(self.mir.types.get(param), Some(Type::TypeParam { .. }))
    }

    /// The type of the elements of the adapter's rest parameter `list`. Where
    /// this call fills the type parameter of a whole argument list with no type
    /// it can name, the adapter is given the arguments as one erased list.
    fn rest_item(&self, wanted: &Wanted<'_>, list: usize) -> Option<TypeId> {
        let rest = *wanted.params.get(list)?;
        if let Type::List(item) = self.mir.types.get(rest)? {
            return Some(*item);
        }
        let stands_for_list = self.is_erased_here(rest)
            && crate::generic_bindings::argument_list_slot(self.mir, wanted.abi).is_some();
        stands_for_list.then(|| self.mir.types.intern_late(Type::Unknown))
    }

    /// Where the argument for the parameter `index` of `wrapped`, of type
    /// `param`, comes from.
    fn argument_source(
        &self,
        wrapped: Wrapped<'_>,
        wanted: &Wanted<'_>,
        (index, param): (usize, TypeId),
    ) -> Result<ArgumentSource, EmitError> {
        let item_of = |ty: TypeId| match self.mir.types.get(ty) {
            Some(Type::List(item)) => Some(*item),
            _ => None,
        };
        // A rest list the adapter has too, with the type of its elements.
        let own_list = wanted
            .abi
            .rest
            .and_then(|list| Some((list, self.rest_item(wanted, list)?)));
        let collected = if wrapped.abi.rest != Some(index) {
            None
        } else if self.is_erased_unknown_rest_function(wrapped.abi)
            || self.is_argument_list_of(wrapped.abi, param)
        {
            Some(self.type_id(Type::Unknown)?)
        } else {
            item_of(param)
        };
        match (collected, own_list) {
            (Some(taken), Some((list, item))) if list < index || wanted.takes_vector => {
                return Ok(ArgumentSource::Tail {
                    list,
                    offset: index.saturating_sub(list),
                    item,
                    wanted: taken,
                });
            }
            // The two lists start together: one is the other.
            (Some(_), _) if wanted.abi.rest == Some(index) => {}
            (Some(taken), _) => {
                return Ok(ArgumentSource::Collected {
                    from: index,
                    wanted: taken,
                });
            }
            (None, Some((list, item))) if list <= index => {
                return Ok(ArgumentSource::Element {
                    list,
                    offset: index.saturating_sub(list),
                    item,
                });
            }
            (None, _) => {}
        }
        let Some(&declared) = wanted.params.get(index) else {
            return Ok(ArgumentSource::Missing);
        };
        let given = self.parameter_passed(wanted.abi, index, declared);
        let taken = if wrapped.held == Held::Written {
            Passing::Value
        } else {
            self.parameter_passed(wrapped.abi, index, param)
        };
        let is_lent = given == taken
            && match given {
                Passing::Value | Passing::Arguments => false,
                Passing::Shared => declared == param,
                Passing::Mutable => self.rendered_type(declared)? == self.rendered_type(param)?,
            };
        Ok(if is_lent {
            ArgumentSource::Lent { index }
        } else {
            ArgumentSource::Own {
                index,
                declared,
                is_kept: wanted.lasts_one_call && self.adapter_keeps_view(declared, param)?,
            }
        })
    }

    /// Whether an adapter keeps the list it converts an argument of type
    /// `declared` to, `param`, until it is dropped.
    ///
    /// A list converted to another element type is linked to its source
    /// (`crate::list_links`), and converting the source again answers the same
    /// view while the view lives. `callback(xs[i], i, xs)` hands the whole list
    /// over for every element: a view that ends with the callback would be
    /// built, all elements of it, each time. Only an adapter lent to one call
    /// keeps it: one that is stored would hold the list for as long, and could
    /// be held by an element of it.
    fn adapter_keeps_view(&self, declared: TypeId, param: TypeId) -> Result<bool, EmitError> {
        let is_list = match self.mir.types.get(param) {
            Some(Type::Optional(inner, _)) => {
                matches!(self.mir.types.get(*inner), Some(Type::List(_)))
            }
            other => matches!(other, Some(Type::List(_))),
        };
        Ok(is_list
            && self.context.demand().has(Need::LinkedLists)
            && self.rendered_type(declared)? != self.rendered_type(param)?)
    }

    /// Whether the function `wrapped` is itself one of the type `wanted`,
    /// spelled under `substitution`: two TypeScript types can differ and still
    /// be one Rust type (a callee's `(value: T) => boolean` where this call
    /// fills `T` with `unknown`).
    pub(in crate::emitter) fn is_already_wanted(
        &self,
        wrapped: Wrapped<'_>,
        wanted: &Wanted<'_>,
        substitution: &TypeSubstitution<'_>,
    ) -> Result<bool, EmitError> {
        let is_erased = self.is_erased_unknown_rest_function(wanted.abi) && !wanted.abi.may_throw;
        // An erased function that a parameter borrows is a plain function there.
        if is_erased && wrapped.held == Held::Erased {
            return Ok(!wanted.lasts_one_call);
        }
        if wrapped.held == Held::Erased
            || is_erased && !wanted.lasts_one_call
            || wrapped.abi.may_throw != wanted.abi.may_throw
            || wrapped.abi.rest != wanted.abi.rest
            || wrapped.params.len() != wanted.params.len()
        {
            return Ok(false);
        }
        let own = self.current_function_type_params();
        let lexical = TypeSubstitution::lexical(&own);
        for (index, (param, declared)) in wrapped.params.iter().zip(&wanted.abi.params).enumerate()
        {
            if self.parameter_passed(wrapped.abi, index, *param)
                != self.parameter_passed(wanted.abi, index, *declared)
                || self.rust_type(*param, false, &lexical)?
                    != self.rust_type(*declared, false, substitution)?
            {
                return Ok(false);
            }
        }
        Ok(self.function_value_return_type(wrapped.abi, &lexical)?
            == self.function_value_return_type(wanted.abi, substitution)?)
    }
}
