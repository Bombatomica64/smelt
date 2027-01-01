//! The order of the keys of a value of an object type.
//!
//! JavaScript gives an object its keys in the order they are first written, so
//! `{ ...a, t: 1 }` has those of `a` and then `t`. The checker lists the properties of
//! such a literal from the last part to the first, an order no value has.
//!
//! [`Keys`] follows the writes of a literal. `proofs/src/KeyOrder.antt` proves that where
//! it does not say that the order varies, every object the literal can make lists its keys
//! in that order, whichever of the keys that may be absent are there. A source is taken to
//! have the keys its type declares, in the order of the declaration, as a value of a
//! written type is everywhere.

#![expect(
    clippy::redundant_pub_crate,
    reason = "the converter asks for the order; `pub` here would be an unreachable_pub"
)]

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use tsrs_ast::{self as ast, Kind, Node, Symbol, SymbolFlags};
use tsrs_checker::{Checker, LiteralValue, ObjectFlags, Type, TypeFlags};
use tsrs_core::P;

/// The types whose values have no own key a spread copies.
const KEYLESS: TypeFlags = TypeFlags::Nullable
    .union(TypeFlags::Void)
    .union(TypeFlags::BooleanLike)
    .union(TypeFlags::NumberLike)
    .union(TypeFlags::BigIntLike)
    .union(TypeFlags::ESSymbolLike);

/// Properties in the order a value has them.
pub(crate) struct WrittenOrder {
    /// The properties.
    pub(crate) properties: Vec<P<Symbol>>,
    /// Whether a value may have them in another order.
    pub(crate) vary: bool,
}

/// The order of the `properties` of the object type `ty`: that of a literal with a spread
/// follows its parts, and that of any other type is the one it declares.
pub(crate) fn written_order(
    checker: &mut Checker,
    ty: P<Type>,
    properties: &[P<Symbol>],
) -> WrittenOrder {
    let mut ordered = properties.to_vec();
    let mut vary = properties.iter().any(|property| is_index(property.name()));
    if let Some(literal) = spread_literal(ty) {
        let mut keys = Keys::default();
        for &part in literal.properties() {
            keys.part(checker, part);
        }
        // A key that no part is known to write may be anywhere.
        vary |= keys.vary
            || properties
                .iter()
                .any(|property| !keys.places.contains_key(property.name()));
        ordered.sort_by_key(|property| keys.places.get(property.name()).map(|place| place.index));
    }
    WrittenOrder {
        properties: ordered,
        vary,
    }
}

/// The object literal with a spread that `ty` is the type of.
fn spread_literal(ty: P<Type>) -> Option<P<Node>> {
    let literal = ty.symbol()?.declarations().first().copied()?;
    (literal.kind() == Kind::ObjectLiteralExpression
        && literal
            .properties()
            .iter()
            .any(|part| part.kind() == Kind::SpreadAssignment))
    .then_some(literal)
}

/// Whether JavaScript lists the key `name` before those that are no number, whenever it
/// is written.
fn is_index(name: &str) -> bool {
    name.bytes().all(|byte| byte.is_ascii_digit())
}

/// The names of the properties of the object type `object` in the order a value has them:
/// those of what it extends, or is made of, come first.
fn declared_keys(checker: &mut Checker, object: P<Type>, names: &mut Vec<String>) {
    let is = |flags| object.object_flags().intersects(flags);
    let parts = if object.flags().intersects(TypeFlags::Intersection) {
        object.types()
    } else if is(ObjectFlags::ClassOrInterface) {
        checker.get_base_types_exported(object)
    } else if is(ObjectFlags::Reference) {
        object
            .target()
            .map_or(&[][..], |generic| checker.get_base_types_exported(generic))
    } else {
        &[]
    };
    for &part in parts {
        declared_keys(checker, part, names);
    }
    for property in checker.get_properties_of_type_exported(object) {
        if !names.iter().any(|name| name == property.name()) {
            names.push(property.name().to_owned());
        }
    }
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

    /// Writes what `part` of an object literal writes.
    fn part(&mut self, checker: &mut Checker, part: P<Node>) {
        if part.kind() == Kind::SpreadAssignment {
            match part.expression() {
                Some(source) => {
                    let source_type = checker.get_type_at_location(source);
                    self.spread(checker, source_type);
                }
                None => self.vary = true,
            }
        } else if let Some(name) = part.name().and_then(ast::try_get_text_of_property_name) {
            self.write(name, false);
        } else {
            self.vary = true;
        }
    }

    /// Writes the keys of a value of the type `source`.
    fn spread(&mut self, checker: &mut Checker, source: P<Type>) {
        let arms: Vec<P<Type>> = if source.flags().intersects(TypeFlags::Union) {
            source.types().to_vec()
        } else {
            vec![source]
        };
        let keyed: Vec<_> = arms.iter().filter(|arm| !is_keyless(**arm)).collect();
        match *keyed.as_slice() {
            [] => {}
            [object] if declares_its_keys(checker, *object) => {
                let mut names = Vec::new();
                declared_keys(checker, *object, &mut names);
                for name in names {
                    let Some(property) = checker.get_property_of_type_exported(*object, &name)
                    else {
                        continue;
                    };
                    // What a prototype holds is not copied.
                    if Checker::is_spreadable_property(property) {
                        let absent =
                            arms.len() > 1 || property.flags().intersects(SymbolFlags::Optional);
                        self.write(name, absent);
                    }
                }
            }
            // One of several objects, or a value whose keys its type does not say.
            _ => self.vary = true,
        }
    }
}

/// Whether a spread of a value of the type `arm` copies nothing.
fn is_keyless(arm: P<Type>) -> bool {
    arm.flags().intersects(KEYLESS)
        || arm.flags().intersects(TypeFlags::StringLiteral)
            && matches!(arm.as_literal_type().value(), Some(LiteralValue::String(text)) if text.is_empty())
}

/// Whether the type `arm` says which keys its values have: an object type without an index
/// signature, or an intersection of them.
fn declares_its_keys(checker: &mut Checker, arm: P<Type>) -> bool {
    if arm.flags().intersects(TypeFlags::Intersection) {
        let parts = arm.types();
        return parts.iter().all(|part| declares_its_keys(checker, *part));
    }
    arm.flags().intersects(TypeFlags::Object)
        && checker.get_index_infos_of_type_exported(arm).is_empty()
}
