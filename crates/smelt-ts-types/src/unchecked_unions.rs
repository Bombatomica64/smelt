//! Which unions an absent value reaches although they have no arm for it.
//!
//! `{ v: null as any }` in a slot `{ v: string | number[] }` stores the `null`,
//! and `held.v === null` then tells.
//! A parameter such a value reaches gets a type of its own
//! ([`crate::unchecked_values`]). A property, a list element or a result has
//! none: its value moves on through every other place of its union, and two
//! types for one union would have to be converted into each other, which copies
//! the lists and records that hold it. So the union itself admits the absent
//! value, wherever the program writes it or the checker infers it.
//!
//! A union is known by its arms other than `null` and `undefined`: an alias of
//! it, or an optional property of it, holds the same values.
//!
//! # What does not count
//!
//! - A value that is `any` from the start (`JSON.parse(text)`): it may be
//!   anything, and counting it as absent would give nearly every union of a
//!   program that uses `any` an absent case nobody wrote. A value counts when
//!   some type names the absence: `null as any`, or `const loose: any = null`.
//! - An argument of a function without a body here ([`is_handed_over`]).
//! - A union whose arms are one kind of primitive (`"a" | "b"`): its values are
//!   stored as that primitive, and it is no union.
//! - A union with an arm that is a type parameter: it is stored without a type
//!   and holds an absent value as it is.

#![expect(
    clippy::redundant_pub_crate,
    reason = "pub(crate) makes the crate-internal visibility explicit; plain pub would trip rustc's unreachable_pub instead"
)]

use std::collections::{BTreeSet, HashMap, HashSet};

use smelt_ts_model::{Absences, ParameterAbsences};
use tsrs_ast::{Kind, Node, NodeFlags, SourceFile};
use tsrs_checker::{ContextFlags, Type, TypeFlags, TypeId};
use tsrs_core::P;

use crate::convert::Converter;
use crate::missing_members::for_each_node;
use crate::unchecked_values::{Binding, Brought, absences_of};

/// The arms of a union other than `null` and `undefined`.
pub(crate) type Arms = BTreeSet<TypeId>;

/// The primitive kinds a union of literals can be one of.
const PRIMITIVES: [TypeFlags; 5] = [
    TypeFlags::StringLike,
    TypeFlags::NumberLike,
    TypeFlags::BooleanLike,
    TypeFlags::BigIntLike,
    TypeFlags::ESSymbolLike,
];

/// A place that holds a union.
struct Place {
    /// The arms of the union.
    arms: Arms,
    /// The absent values the union has an arm for there.
    own: Absences,
}

/// The unchecked values that enter a union.
#[derive(Default)]
pub(crate) struct UncheckedUnions {
    /// The absent values each union is given.
    given: HashMap<Arms, Absences>,
    /// The parameters and variables whose value a union is given, and where.
    holders: Vec<(Binding, Place)>,
    /// For each union, the places of others its values are used in.
    used_as: HashMap<Arms, Vec<Place>>,
}

impl UncheckedUnions {
    /// Records the values of `file` a union takes, other than `arguments`, whose
    /// parameters are looked at on their own.
    pub(crate) fn collect(
        &mut self,
        converter: &mut Converter<'_>,
        file: P<SourceFile>,
        arguments: &HashSet<P<Node>>,
    ) {
        for_each_node(file.as_node(), &mut |node| {
            if arguments.contains(&node) || !is_whole_value(node) || is_handed_over(converter, node)
            {
                return;
            }
            let Some(expected) = converter
                .checker()
                .get_contextual_type_exported(node, ContextFlags::None)
            else {
                return;
            };
            let Some(arms) = present_arms(expected) else {
                return;
            };
            let brought = Brought::by(converter, node, false);
            let own = absences_of(expected);
            let named = brought.named.without(own);
            if !named.is_empty() {
                let held = self.given.entry(arms.clone()).or_default();
                *held = held.union(named);
            }
            for from in brought.types.into_iter().filter_map(present_arms) {
                if from != arms {
                    let uses = self.used_as.entry(from).or_default();
                    let arms = arms.clone();
                    uses.push(Place { arms, own });
                }
            }
            for holder in brought.holders {
                if holds_what_it_was_given(converter, holder.read) {
                    let arms = arms.clone();
                    self.holders.push((holder.binding, Place { arms, own }));
                }
            }
        });
    }

    /// The absent values each union can hold, where `parameters` says what the
    /// parameters and variables do.
    pub(crate) fn reached(mut self, parameters: &ParameterAbsences) -> HashMap<Arms, Absences> {
        for (holder, Place { arms, own }) in self.holders {
            let absences = parameters.get(&holder).copied().unwrap_or_default();
            let absences = absences.without(own);
            if !absences.is_empty() {
                let held = self.given.entry(arms).or_default();
                *held = held.union(absences);
            }
        }
        let mut work: Vec<Arms> = self.given.keys().cloned().collect();
        while let Some(from) = work.pop() {
            let absences = self.given.get(&from).copied().unwrap_or_default();
            for Place { arms: to, own } in self.used_as.get(&from).into_iter().flatten() {
                let known = self.given.get(to).copied().unwrap_or_default();
                let held = known.union(absences.without(*own));
                if held != known {
                    self.given.insert(to.clone(), held);
                    work.push(to.clone());
                }
            }
        }
        self.given
    }
}

/// Whether `node` is an expression, and not a part of one whose value it is:
/// [`Brought::by`] looks at the parts.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other parent takes the value"
)]
fn is_whole_value(node: P<Node>) -> bool {
    if !tsrs_ast::is_expression(node) {
        return false;
    }
    node.parent().is_some_and(|parent| match parent.kind() {
        Kind::ParenthesizedExpression
        | Kind::NonNullExpression
        | Kind::SatisfiesExpression
        | Kind::ConditionalExpression => false,
        Kind::BinaryExpression => {
            parent.as_binary_expression().operator_token().kind() == Kind::EqualsToken
        }
        _ => true,
    })
}

/// Whether `node` is an argument that a function without a body here takes at
/// the type it declares (`new Date(value)`): what becomes of the value is not
/// the program's. A parameter that depends on a type argument is a place of the
/// program: `list.push(value)` stores it.
fn is_handed_over(converter: &mut Converter<'_>, node: P<Node>) -> bool {
    let Some(call) = node
        .parent()
        .filter(|parent| matches!(parent.kind(), Kind::CallExpression | Kind::NewExpression))
    else {
        return false;
    };
    let Some(place) = call
        .arguments()
        .iter()
        .position(|&argument| argument == node)
    else {
        return false;
    };
    let signature = converter.checker().get_resolved_signature_exported(call);
    let Some(generic) = signature.target() else {
        return true;
    };
    let [taken, declared] = [signature, generic].map(|of| {
        // Every argument past the last parameter is one of its rest.
        let parameters = of.parameters();
        let parameter = parameters.get(place).or_else(|| parameters.last()).copied();
        parameter.map(|symbol| converter.checker().get_type_of_symbol_exported(symbol))
    });
    // One union written in two places can be two types with the same arms.
    let arms = |ty: Option<P<Type>>| ty.and_then(present_arms);
    taken == declared || arms(taken).is_some_and(|of| Some(of) == arms(declared))
}

/// The arms of `ty` other than `null` and `undefined`, when it is a union with
/// more than one kind of value, each stored as its own type.
pub(crate) fn present_arms(ty: P<Type>) -> Option<Arms> {
    if !ty.flags().intersects(TypeFlags::Union) {
        return None;
    }
    let arms: Vec<P<Type>> = ty
        .types()
        .iter()
        .copied()
        .filter(|arm| !arm.flags().intersects(TypeFlags::Nullable))
        .collect();
    let one_primitive = PRIMITIVES
        .iter()
        .any(|kind| arms.iter().all(|arm| arm.flags().intersects(*kind)));
    let typed = arms
        .iter()
        .all(|arm| !arm.flags().intersects(TypeFlags::Instantiable));
    (arms.len() > 1 && !one_primitive && typed)
        .then(|| arms.into_iter().map(|arm| arm.id()).collect())
}

/// Whether the parameter or variable read at `read` can still be any value it
/// was given: no test before the read narrowed its type. A test does not narrow
/// one that is `any`, so of those only a constant counts.
fn holds_what_it_was_given(converter: &mut Converter<'_>, read: P<Node>) -> bool {
    let Some(symbol) = converter.checker().get_symbol_at_location_exported(read) else {
        return false;
    };
    let declared = converter.checker().get_type_of_symbol_exported(symbol);
    if declared.flags().intersects(TypeFlags::Any) {
        return symbol.value_declaration().is_some_and(is_constant);
    }
    converter.checker().get_type_at_location(read) == declared
}

/// Whether `declaration` declares a `const`.
fn is_constant(declaration: P<Node>) -> bool {
    declaration.kind() == Kind::VariableDeclaration
        && declaration
            .parent()
            .is_some_and(|list| list.flags().intersects(NodeFlags::Const))
}
