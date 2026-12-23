//! Which reads of a folded module constant reach an object inside it.
//!
//! `const de = { options: { week: 1 }, name: "de" }` declares one outer object
//! AND one `options` object. A folded constant is replayed at each read from a
//! separately lowered body, which is the source's value only while no reader
//! can tell two reads apart: `de.name` can be replayed, `de.options` cannot (a
//! write through it, `===`, a `Set` key all see WHICH object it is). The reads
//! are collected as paths into the constant ([`InnerRead`]) and followed
//! through its folded value ([`reaches_inner_object`]); a constant one of them
//! reaches an object of takes the module slot instead
//! (`ModuleBuilder::collect_class_value_globals`).
//!
//! A path the walk cannot follow to one member (`table[k]`, `for (.. of
//! rows)`, `{ ...conf }`, a method call on a container) reads any of them.

use crate::{ObjectConst, ObjectConstValue};
use oxc::ast::ast::{BindingPattern, Expression, PropertyKey};

use crate::lowering::js_text::js_str_text;

/// One step of a read into a constant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ReadStep {
    /// The member of this name.
    Member(String),
    /// Some member, not known statically.
    AnyMember,
}

/// A read into the module binding `name`, by the steps it takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct InnerRead {
    /// The binding read.
    pub(super) name: String,
    /// The members it goes through. The value the last one names is what the
    /// reader receives.
    pub(super) steps: Vec<ReadStep>,
}

impl InnerRead {
    /// The read `expression` makes when it is a chain of member accesses on a
    /// name (`conf.a[k].b`), or the bare name.
    pub(super) fn of(expression: &Expression<'_>) -> Option<Self> {
        match expression {
            Expression::Identifier(identifier) => Some(Self {
                name: identifier.name.to_string(),
                steps: Vec::new(),
            }),
            Expression::StaticMemberExpression(member) => Some(
                Self::of(&member.object)?.then(ReadStep::Member(member.property.name.to_string())),
            ),
            Expression::ComputedMemberExpression(member) => {
                let step = match &member.expression {
                    Expression::StringLiteral(key) => {
                        ReadStep::Member(js_str_text(key.value).into_owned())
                    }
                    _ => ReadStep::AnyMember,
                };
                Some(Self::of(&member.object)?.then(step))
            }
            _ => None,
        }
    }

    /// This read continued by `step`.
    pub(super) fn then(mut self, step: ReadStep) -> Self {
        self.steps.push(step);
        self
    }

    /// The reads that binding `pattern` to this read's value makes: one per
    /// name bound, `const { options: { week } } = de` reading
    /// `de.options.week`.
    pub(super) fn bound_by(self, pattern: &BindingPattern<'_>, reads: &mut Vec<Self>) {
        match pattern {
            BindingPattern::BindingIdentifier(_) => reads.push(self),
            BindingPattern::AssignmentPattern(assignment) => {
                self.bound_by(&assignment.left, reads);
            }
            BindingPattern::ObjectPattern(object) => {
                for property in &object.properties {
                    let step = match &property.key {
                        PropertyKey::StaticIdentifier(key) => {
                            ReadStep::Member(key.name.to_string())
                        }
                        PropertyKey::StringLiteral(key) => {
                            ReadStep::Member(js_str_text(key.value).into_owned())
                        }
                        _ => ReadStep::AnyMember,
                    };
                    self.clone().then(step).bound_by(&property.value, reads);
                }
                // `...rest` is a new object sharing the members it copies.
                if object.rest.is_some() {
                    reads.push(self.then(ReadStep::AnyMember));
                }
            }
            BindingPattern::ArrayPattern(array) => {
                for element in array.elements.iter().flatten() {
                    self.clone()
                        .then(ReadStep::AnyMember)
                        .bound_by(element, reads);
                }
                if array.rest.is_some() {
                    reads.push(self.then(ReadStep::AnyMember));
                }
            }
        }
    }
}

/// Whether following `steps` into `object` can hand the reader an object held
/// inside it. A read of `object` itself (no steps) is not one.
pub(super) fn reaches_inner_object(object: &ObjectConst, steps: &[ReadStep]) -> bool {
    let Some((step, rest)) = steps.split_first() else {
        return false;
    };
    let named = match step {
        ReadStep::Member(key) => object
            .entries
            .iter()
            .find(|entry| entry.key_units.is_none() && entry.key == *key),
        ReadStep::AnyMember => None,
    };
    // An unknown member, or one the literal does not spell: a method of the
    // container (`map.get(k)`), which can hand out any member.
    named.map_or_else(
        || {
            object
                .entries
                .iter()
                .any(|entry| value_hands_out_object(&entry.value, rest))
        },
        |entry| value_hands_out_object(&entry.value, rest),
    )
}

/// Whether following `steps` from `value` hands out an object: `value`
/// itself when none is left.
fn value_hands_out_object(value: &ObjectConstValue, steps: &[ReadStep]) -> bool {
    match value {
        // A function value's identity is its item's, whoever replays it.
        ObjectConstValue::Literal(_) | ObjectConstValue::Expr(_) => false,
        // A pattern carries its `lastIndex` through every use.
        ObjectConstValue::RegExp { .. } => true,
        ObjectConstValue::Object(object) => steps.is_empty() || reaches_inner_object(object, steps),
        ObjectConstValue::List(items) => match steps.split_first() {
            None => true,
            Some((ReadStep::Member(key), _)) if key == "length" => false,
            Some((_, rest)) => items
                .iter()
                .any(|item| value_hands_out_object(&item.value, rest)),
        },
    }
}
