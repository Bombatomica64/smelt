//! The order of the keys an object literal with a spread has.
//!
//! JavaScript gives an object its keys in the order they are first written, so
//! `{ ...a, t: 1 }` has those of `a` and then `t`. The checker lists the properties of
//! such a literal from the last part to the first, an order no value has.

#![expect(
    clippy::redundant_pub_crate,
    reason = "the converter asks for the order; `pub` here would be an unreachable_pub"
)]

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use tsrs_ast::{self as ast, Kind, Symbol, SymbolFlags};
use tsrs_checker::{Checker, Type, TypeFlags};
use tsrs_core::P;

/// Properties in the order a value has them.
pub(crate) struct WrittenOrder {
    /// The properties.
    pub(crate) properties: Vec<P<Symbol>>,
    /// Whether their order is known only when the program runs: a spread may lack a key
    /// that is written again after it, or be of one of several objects.
    pub(crate) vary: bool,
}

/// The order of the `properties` of `ty`, where `ty` is the type of an object literal
/// with a spread; `None` for any other type.
pub(crate) fn written_order(
    checker: &mut Checker,
    ty: P<Type>,
    properties: &[P<Symbol>],
) -> Option<WrittenOrder> {
    let literal = ty.symbol()?.declarations().first().copied()?;
    if literal.kind() != Kind::ObjectLiteralExpression
        || !literal
            .properties()
            .iter()
            .any(|part| part.kind() == Kind::SpreadAssignment)
    {
        return None;
    }
    let mut keys = Keys::default();
    for &part in literal.properties() {
        if part.kind() == Kind::SpreadAssignment {
            let source = checker.get_type_at_location(part.expression()?);
            keys.spread(checker, source);
        } else if let Some(name) = part.name().and_then(ast::try_get_text_of_property_name) {
            keys.write(name, false);
        } else {
            keys.vary = true;
        }
    }
    let mut ordered = properties.to_vec();
    ordered.sort_by_key(|property| {
        keys.places
            .get(property.name())
            .map_or(usize::MAX, |place| place.index)
    });
    Some(WrittenOrder {
        properties: ordered,
        vary: keys.vary,
    })
}

/// The place of a key among those written.
struct Place {
    /// How many keys are before it.
    index: usize,
    /// Whether the object may still lack it.
    absent: bool,
}

/// The keys written so far.
#[derive(Default)]
struct Keys {
    /// The place of each key.
    places: HashMap<String, Place>,
    /// Whether the order is known only when the program runs.
    vary: bool,
}

impl Keys {
    /// Writes the key `name`, which the object may still lack when `absent`.
    fn write(&mut self, name: String, absent: bool) {
        let index = self.places.len();
        match self.places.entry(name) {
            // A key written again keeps its place, if it has one.
            Entry::Occupied(known) => self.vary |= known.get().absent,
            Entry::Vacant(new) => {
                new.insert(Place { index, absent });
            }
        }
    }

    /// Writes the keys of an object of the type `source`.
    fn spread(&mut self, checker: &mut Checker, source: P<Type>) {
        let arms: Vec<P<Type>> = if source.flags().intersects(TypeFlags::Union) {
            source.types().to_vec()
        } else {
            vec![source]
        };
        let mut objects = arms
            .iter()
            .filter(|arm| arm.flags().intersects(TypeFlags::Object));
        let Some(&object) = objects.next() else {
            return;
        };
        if objects.next().is_some() {
            self.vary = true;
        }
        for property in checker.get_properties_of_type_exported(object) {
            let absent = arms.len() > 1 || property.flags().intersects(SymbolFlags::Optional);
            self.write(property.name().to_owned(), absent);
        }
    }
}
