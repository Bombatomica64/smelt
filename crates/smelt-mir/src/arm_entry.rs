//! Which object of a union can never be taken as another one.
//!
//! ```text
//! type Event = { kind: "paid"; pace: Pace } | { kind: "sent"; to: string };
//! if (event.kind === "paid") log(event.pace);
//! ```
//!
//! Generated Rust stores the two as different structs, and taking `event` at the
//! first throws a `TypeError` where it holds the second. So nothing of the second
//! gets into `pace`. The emitter asks this before it converts one object type to
//! another, and [`crate::places`] before it says that a value goes between them:
//! what one leaves out, the other does too.

use smelt_hir::{Symbol, Type};

use crate::{HirOrigin, Mir, MirInterface};

impl Mir {
    /// Whether no object of the record `from`, held in a union, is taken as one of the
    /// record `to` that it is not already:
    ///
    /// * `to` is a class, and `from` does not derive from it. One that `to` made is one
    ///   of `to` wherever it is held;
    /// * a property has literal types in both, with none in common;
    /// * or `from` does not have a property that `to` requires.
    #[must_use]
    pub fn never_enters(&self, from: Symbol, to: Symbol) -> bool {
        if from == to || !self.is_stored_as_itself(from) {
            return false;
        }
        if self.has_class(to) {
            return !self.class_derives_from(from, to);
        }
        let Some(wanted) = self.interface_named(to) else {
            return false;
        };
        let held = self.interface_named(from);
        held.is_some_and(|own| are_told_apart(own, wanted))
            || (held.is_some() || self.has_class(from))
                && wanted.fields.iter().any(|field| {
                    !matches!(self.types.get(field.ty), Some(Type::Optional(..)))
                        && !self.has_property(from, field.name)
                })
    }

    /// Whether an object of `record` has a Rust type of its own, so that its arm of a
    /// union says what it is.
    fn is_stored_as_itself(&self, record: Symbol) -> bool {
        self.has_class(record)
            || self.has_interface(record)
            || self.symbols.get(record).is_some_and(|name| {
                smelt_stdlib::typescript_stdlib_class(name)
                    .is_some_and(smelt_stdlib::StdlibClass::has_concrete_runtime_type)
            })
    }

    /// Whether objects of `record` answer `property`: with a field, a method or an
    /// accessor, inherited ones included.
    fn has_property(&self, record: Symbol, property: Symbol) -> bool {
        let interface = self.interface_named(record);
        interface.is_some_and(|own| own.fields.iter().any(|field| field.name == property))
            || self.class_mro(record).into_iter().any(|level| {
                self.class_named(level).is_some_and(|class| {
                    class.fields.iter().any(|field| field.name == property)
                        || class.descriptors.iter().any(|own| own.name == property)
                        || class.abstract_methods.iter().any(|own| own.name == property)
                        || class.methods.iter().any(|method| {
                            self.function(*method).is_some_and(|own| {
                                matches!(own.origin, HirOrigin::ClassMethod { method: own_name, .. } if own_name == property)
                            })
                        })
                })
            })
    }
}

/// Whether a property with literal types in both holds nothing in `from` that `to`
/// admits.
fn are_told_apart(from: &MirInterface, to: &MirInterface) -> bool {
    to.decode_facts.iter().any(|wanted| {
        let own = from.decode_facts.iter().find(|own| own.name == wanted.name);
        !wanted.literals.is_empty()
            && own.is_some_and(|held| {
                !held.literals.is_empty()
                    && !held
                        .literals
                        .iter()
                        .any(|value| wanted.literals.contains(value))
            })
    })
}
