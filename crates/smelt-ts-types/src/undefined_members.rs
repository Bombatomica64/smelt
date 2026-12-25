//! Which required members holding `undefined` a value can lack.
//!
//! `{ tag: string | undefined }` says that every value has a `tag`, so a value
//! whose `tag` is `undefined` lists the key, and codegen counts on it. Only a
//! value the checker did not check against the type can be without the key.
//! This module finds the members such a value reaches, by the property
//! signature that declares them:
//!
//! - an `any` or `unknown` value used, asserted or guarded (`value is T`) as an
//!   object type, which can hold anything at any depth: every such member the
//!   type reaches;
//! - the same filling a type parameter (`JSON.parse(text) as T`): every such
//!   member of what the program's generic calls answer;
//! - an assertion from an object type that does not have the member, or has it
//!   optional: that member;
//! - `delete value.tag`: every member named `tag`, since the same object can be
//!   in use at any other type, and for a key that is not known every member;
//! - types nested deeper than [`MAX_DEPTH`], as those of a generic type that holds
//!   ever larger instances of itself are: every member.
//!
//! Only members whose type admits `undefined` are looked at. The field of any
//! other one changes its type when a value can lack it, which
//! [`crate::missing_members`] decides for the literals that leave it out.
//! Here a member found without need costs nothing but the storage of its key,
//! and that only where the program looks at keys. A field that is stored without
//! a type (`ReturnType<F> | undefined`) becomes an `Option` of one, as that of an
//! optional member is.

#![expect(
    clippy::redundant_pub_crate,
    reason = "pub(crate) makes the crate-internal visibility explicit; plain pub would trip rustc's unreachable_pub instead"
)]

use std::collections::{HashSet, VecDeque};

use tsrs_ast::{Kind, Node, SourceFile, Symbol, SymbolFlags};
use tsrs_checker::{ContextFlags, LiteralValue, Signature, SignatureKind, Type, TypeFlags};
use tsrs_core::P;

use crate::convert::{Converter, location_of};
use crate::missing_members::{
    MAX_DEPTH, Member, arms, declared_members, for_each_node, holds_a_value, is_assertion,
    is_object, type_arguments,
};

/// The members found so far.
pub(crate) struct UndefinedMembers<'files> {
    /// The program paths of the files whose members count.
    files: &'files HashSet<String>,
    /// The members a value can lack.
    missing: HashSet<Member>,
    /// The types an unchecked value was already used as.
    unchecked: HashSet<P<Type>>,
    /// The assertions already compared.
    compared: HashSet<(P<Type>, P<Type>)>,
    /// Whether an unchecked value fills a type parameter.
    fills_type_parameter: bool,
    /// The names of the properties the program deletes.
    deleted: Deleted,
    /// Whether an unchecked value reaches types too deep to follow, so that it can
    /// lack any member.
    unfollowed: bool,
}

/// Which properties a program deletes.
#[derive(Default)]
struct Deleted {
    /// Whether one under a key that is not known.
    any: bool,
    /// The names it writes, or a key's type lists.
    names: HashSet<String>,
}

impl<'files> UndefinedMembers<'files> {
    /// Nothing found yet in `files`.
    pub(crate) fn new(files: &'files HashSet<String>) -> Self {
        Self {
            files,
            missing: HashSet::new(),
            unchecked: HashSet::new(),
            compared: HashSet::new(),
            fills_type_parameter: false,
            deleted: Deleted::default(),
            unfollowed: false,
        }
    }

    /// Records the members the unchecked values and the `delete`s of `file`
    /// reach.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "only the listed nodes bring a value past the checker"
    )]
    pub(crate) fn collect(&mut self, converter: &mut Converter<'_>, file: P<SourceFile>) {
        for_each_node(file.as_node(), &mut |node| {
            match node.kind() {
                Kind::AsExpression | Kind::TypeAssertionExpression => {
                    self.collect_assertion(converter, node);
                }
                Kind::TypePredicate => {
                    if let Some(named) = node.type_node() {
                        let guarded = converter.checker().get_type_from_type_node_exported(named);
                        self.reach(converter, guarded);
                    }
                }
                Kind::DeleteExpression => self.collect_delete(converter, node),
                Kind::ArrowFunction | Kind::FunctionExpression => {
                    self.collect_parameters(converter, node);
                }
                _ => {}
            }
            if holds_a_value(node)
                && !is_assertion(node)
                && is_unchecked(converter.checker().get_type_at_location(node))
                && let Some(expected) = converter
                    .checker()
                    .get_contextual_type_exported(node, ContextFlags::None)
            {
                self.reach(converter, expected);
            }
        });
    }

    /// Records the members of what the generic calls of `file` answer, when an
    /// unchecked value fills a type parameter.
    pub(crate) fn collect_instances(&mut self, converter: &mut Converter<'_>, file: P<SourceFile>) {
        if !self.fills_type_parameter {
            return;
        }
        for_each_node(file.as_node(), &mut |node| {
            if !matches!(node.kind(), Kind::CallExpression | Kind::NewExpression) {
                return;
            }
            let signature = converter.checker().get_resolved_signature_exported(node);
            let declared_here = signature
                .declaration()
                .and_then(location_of)
                .is_none_or(|location| self.files.contains(&location.file));
            if signature.target().is_some() && declared_here {
                let answered = converter.checker().get_type_at_location(node);
                self.reach(converter, answered);
            }
        });
    }

    /// Records that a value can lack any member.
    pub(crate) const fn lack_any(&mut self) {
        self.unfollowed = true;
    }

    /// The members found so far, which are given away.
    pub(crate) fn found(&mut self) -> HashSet<Member> {
        std::mem::take(&mut self.missing)
    }

    /// Records what the assertion `node` lets a value lack.
    fn collect_assertion(&mut self, converter: &mut Converter<'_>, node: P<Node>) {
        let (Some(value), Some(asserted)) = (node.expression(), node.type_node()) else {
            return;
        };
        let own = converter.checker().get_type_at_location(value);
        let target = converter
            .checker()
            .get_type_from_type_node_exported(asserted);
        self.compare(converter, own, target);
    }

    /// Records the members that parameters the function `node` annotates take
    /// from a place that passes unchecked values.
    fn collect_parameters(&mut self, converter: &mut Converter<'_>, node: P<Node>) {
        let Some(expected) = converter
            .checker()
            .get_contextual_type_exported(node, ContextFlags::None)
        else {
            return;
        };
        let own = converter.checker().get_type_at_location(node);
        let (Some(taken), Some(passed)) = (
            call_signature(converter, own),
            call_signature(converter, expected),
        ) else {
            return;
        };
        for position in 0..node.parameters().len() {
            let value = converter
                .checker()
                .get_type_at_position_exported(passed, position);
            if is_unchecked(value) {
                let parameter = converter
                    .checker()
                    .get_type_at_position_exported(taken, position);
                self.reach(converter, parameter);
            }
        }
    }

    /// Records the name of the property the `delete` expression `node` removes.
    fn collect_delete(&mut self, converter: &mut Converter<'_>, node: P<Node>) {
        let Some(place) = node.expression().map(tsrs_ast::skip_parentheses) else {
            return;
        };
        if place.kind() == Kind::PropertyAccessExpression {
            self.deleted
                .names
                .extend(place.name().map(|name| name.text().to_owned()));
            return;
        }
        if place.kind() != Kind::ElementAccessExpression {
            return;
        }
        let key = place.as_element_access_expression().argument_expression();
        for arm in arms(converter.checker().get_type_at_location(key)) {
            match literal_text(arm) {
                Some(name) => {
                    self.deleted.names.insert(name);
                }
                // A number is the index of an element.
                None => self.deleted.any |= !arm.flags().intersects(TypeFlags::NumberLike),
            }
        }
    }

    /// Records the members of `file` the program deletes from some object, and each
    /// one when a value can lack members that are not known.
    pub(crate) fn collect_deleted(&mut self, converter: &mut Converter<'_>, file: P<SourceFile>) {
        let every = self.unfollowed || self.deleted.any;
        if !every && self.deleted.names.is_empty() {
            return;
        }
        for_each_node(file.as_node(), &mut |node| {
            if node.kind() == Kind::PropertySignature
                && let Some(property) = node.symbol()
                && (every || self.deleted.names.contains(property.name()))
            {
                self.lack(converter, property);
            }
        });
    }

    /// Records that a value of a type with `property` can be without it, when
    /// the type requires it and it admits `undefined`.
    fn lack(&mut self, converter: &mut Converter<'_>, property: P<Symbol>) {
        if !property.flags().intersects(SymbolFlags::Optional)
            && admits_undefined(converter, property)
        {
            self.missing.extend(declared_members(property));
        }
    }

    /// Records what a value of type `own` asserted to `target` can lack.
    ///
    /// The nearest members come first, so that a pair is met at its least depth.
    fn compare(&mut self, converter: &mut Converter<'_>, own: P<Type>, target: P<Type>) {
        let mut work = VecDeque::from([((own, target), 0_usize)]);
        while let Some(((held, wanted), depth)) = work.pop_front() {
            if held == wanted || !self.compared.insert((held, wanted)) {
                continue;
            }
            if is_unchecked(held) || depth > MAX_DEPTH {
                self.reach(converter, wanted);
                continue;
            }
            for from in arms(held) {
                for to in arms(wanted) {
                    if from != to && is_object(from) && is_object(to) {
                        let inner = self.compare_objects(converter, from, to);
                        work.extend(
                            inner
                                .into_iter()
                                .map(|pair| (pair, depth.saturating_add(1))),
                        );
                    }
                }
            }
        }
    }

    /// [`Self::compare`] for two different object types. Answers the pairs inside
    /// them.
    fn compare_objects(
        &mut self,
        converter: &mut Converter<'_>,
        own: P<Type>,
        target: P<Type>,
    ) -> Vec<(P<Type>, P<Type>)> {
        let held_arguments = type_arguments(converter, own);
        let wanted_arguments = type_arguments(converter, target);
        let mut inner: Vec<_> = held_arguments.into_iter().zip(wanted_arguments).collect();
        for &wanted in converter.checker().get_properties_of_type_exported(target) {
            if !self.is_declared_here(wanted) {
                continue;
            }
            let held = converter
                .checker()
                .get_property_of_type_exported(own, wanted.name());
            match held {
                Some(present) if !present.flags().intersects(SymbolFlags::Optional) => {
                    let has = converter.checker().get_type_of_symbol_exported(present);
                    let wants = converter.checker().get_type_of_symbol_exported(wanted);
                    inner.push((has, wants));
                }
                _ => self.lack(converter, wanted),
            }
        }
        inner
    }

    /// Records that an unchecked value is used as a `ty`: it can lack every
    /// member the type reaches.
    fn reach(&mut self, converter: &mut Converter<'_>, ty: P<Type>) {
        let mut work = VecDeque::from([(ty, 0_usize)]);
        while let Some((next, depth)) = work.pop_front() {
            if !self.unchecked.insert(next) {
                continue;
            }
            if depth > MAX_DEPTH {
                self.unfollowed = true;
                continue;
            }
            for arm in arms(next) {
                self.fills_type_parameter |= arm.flags().intersects(TypeFlags::Instantiable);
                if !is_object(arm) {
                    continue;
                }
                work.extend(
                    type_arguments(converter, arm)
                        .into_iter()
                        .map(|argument| (argument, depth.saturating_add(1))),
                );
                for info in converter.checker().get_index_infos_of_type_exported(arm) {
                    work.push_back((info.value_type(), depth.saturating_add(1)));
                }
                for &property in converter.checker().get_properties_of_type_exported(arm) {
                    // The members of a library type are functions and the
                    // platform's own data.
                    if self.is_declared_here(property) {
                        self.lack(converter, property);
                        let held = converter.checker().get_type_of_symbol_exported(property);
                        work.push_back((held, depth.saturating_add(1)));
                    }
                }
            }
        }
    }

    /// Whether one of the program's own files declares `property` as a member.
    fn is_declared_here(&self, property: P<Symbol>) -> bool {
        declared_members(property).any(|(file, _)| self.files.contains(&file))
    }
}

/// The text a value of type `ty` always is.
fn literal_text(ty: P<Type>) -> Option<String> {
    if !ty.flags().intersects(TypeFlags::StringLiteral) {
        return None;
    }
    match ty.as_literal_type().value()? {
        LiteralValue::String(text) => Some(text.to_owned()),
        LiteralValue::Number(_) | LiteralValue::Boolean(_) | LiteralValue::BigInt(_) => None,
    }
}

/// How a value of type `ty` is called first.
fn call_signature(converter: &mut Converter<'_>, ty: P<Type>) -> Option<P<Signature>> {
    converter
        .checker()
        .get_signatures_of_type_exported(ty, SignatureKind::Call)
        .first()
        .copied()
}

/// Whether `ty` says nothing about its values: `any` or `unknown`.
fn is_unchecked(ty: P<Type>) -> bool {
    ty.flags().intersects(TypeFlags::Any | TypeFlags::Unknown)
}

/// Whether the type `property` is declared with admits `undefined`. That of a
/// `value: T` does not, whatever `T` is at some use: its field is a `T`.
pub(crate) fn admits_undefined(converter: &mut Converter<'_>, property: P<Symbol>) -> bool {
    property
        .declarations()
        .iter()
        .filter(|declaration| declaration.kind() == Kind::PropertySignature)
        .filter_map(|declaration| declaration.type_node())
        .any(|written| {
            let declared = converter
                .checker()
                .get_type_from_type_node_exported(written);
            arms(declared)
                .into_iter()
                .any(|arm| arm.flags().intersects(TypeFlags::Undefined))
        })
}
