//! The one view of a destructuring pattern, whether it declares names
//! (`const { a, b: [c] } = value`) or writes places that exist
//! (`({ a, b: [box.c] } = value)`).
//!
//! JavaScript takes a value apart by the same steps in both: the keys, the
//! defaults, the rest and the iterator protocol are the pattern's, and only what
//! happens at a leaf differs. [`ModuleBuilder::destructure`] walks a
//! [`DestructuringPattern`] for both.
//!
//! [`ModuleBuilder::destructure`]: crate::lowering::ModuleBuilder

use oxc::ast::ast::{
    AssignmentTarget, AssignmentTargetMaybeDefault, AssignmentTargetProperty,
    AssignmentTargetWithDefault, BindingIdentifier, BindingPattern, Expression, PropertyKey,
};
use oxc::span::{GetSpan, Span};

/// A pattern a value is taken apart by.
#[derive(Clone, Copy)]
pub(in crate::lowering) enum DestructuringPattern<'p, 'a> {
    /// A pattern that declares its names.
    Declared(&'p BindingPattern<'a>),
    /// A pattern that writes places that exist.
    Assigned(&'p AssignmentTarget<'a>),
    /// A place or pattern of an assignment, with a default.
    AssignedOr(&'p AssignmentTargetWithDefault<'a>),
}

/// One property an object pattern reads.
pub(in crate::lowering) struct PatternProperty<'p, 'a> {
    /// The property's key.
    pub(in crate::lowering) key: &'p PropertyKey<'a>,
    /// Whether the key is computed (`[key]`).
    pub(in crate::lowering) computed: bool,
    /// What takes the property's value.
    pub(in crate::lowering) value: DestructuringPattern<'p, 'a>,
    /// The property's source.
    pub(in crate::lowering) span: Span,
}

/// The rest element of a pattern.
pub(in crate::lowering) struct PatternRest<'p, 'a> {
    /// What takes the remaining values.
    pub(in crate::lowering) argument: DestructuringPattern<'p, 'a>,
    /// The element's source.
    pub(in crate::lowering) span: Span,
}

/// What a pattern does with its value.
pub(in crate::lowering) enum PatternShape<'p, 'a> {
    /// Declares a name.
    Name(&'p BindingIdentifier<'a>),
    /// Writes a place.
    Place(&'p AssignmentTarget<'a>),
    /// Reads properties.
    Object {
        /// The properties, in order.
        properties: Vec<PatternProperty<'p, 'a>>,
        /// What takes the other properties.
        rest: Option<PatternRest<'p, 'a>>,
    },
    /// Iterates.
    Array {
        /// The elements, in order; `None` skips one.
        elements: Vec<Option<DestructuringPattern<'p, 'a>>>,
        /// What takes the other elements.
        rest: Option<PatternRest<'p, 'a>>,
    },
    /// Takes a default for `undefined`.
    Default {
        /// What takes the value.
        left: DestructuringPattern<'p, 'a>,
        /// The default.
        right: &'p Expression<'a>,
    },
}

impl<'p, 'a> DestructuringPattern<'p, 'a> {
    /// The pattern of `target`, when it takes its value apart rather than
    /// storing it.
    pub(in crate::lowering) fn assigned(target: &'p AssignmentTarget<'a>) -> Option<Self> {
        matches!(
            target,
            AssignmentTarget::ArrayAssignmentTarget(_)
                | AssignmentTarget::ObjectAssignmentTarget(_)
        )
        .then_some(Self::Assigned(target))
    }

    /// The pattern of an assignment's element or property.
    fn assigned_element(target: &'p AssignmentTargetMaybeDefault<'a>) -> Self {
        match target {
            AssignmentTargetMaybeDefault::AssignmentTargetWithDefault(default) => {
                Self::AssignedOr(default)
            }
            _ => Self::Assigned(target.to_assignment_target()),
        }
    }

    /// What the pattern does with its value.
    pub(in crate::lowering) fn shape(self) -> PatternShape<'p, 'a> {
        match self {
            Self::Declared(BindingPattern::BindingIdentifier(name)) => PatternShape::Name(name),
            Self::Declared(BindingPattern::ObjectPattern(object)) => PatternShape::Object {
                properties: object
                    .properties
                    .iter()
                    .map(|property| PatternProperty {
                        key: &property.key,
                        computed: property.computed,
                        value: Self::Declared(&property.value),
                        span: property.span,
                    })
                    .collect(),
                rest: object.rest.as_ref().map(|rest| PatternRest {
                    argument: Self::Declared(&rest.argument),
                    span: rest.span,
                }),
            },
            Self::Declared(BindingPattern::ArrayPattern(array)) => PatternShape::Array {
                elements: array
                    .elements
                    .iter()
                    .map(|element| element.as_ref().map(Self::Declared))
                    .collect(),
                rest: array.rest.as_ref().map(|rest| PatternRest {
                    argument: Self::Declared(&rest.argument),
                    span: rest.span,
                }),
            },
            Self::Declared(BindingPattern::AssignmentPattern(default)) => PatternShape::Default {
                left: Self::Declared(&default.left),
                right: &default.right,
            },
            Self::Assigned(AssignmentTarget::ObjectAssignmentTarget(object)) => {
                PatternShape::Object {
                    properties: object
                        .properties
                        .iter()
                        .filter_map(|property| match property {
                            AssignmentTargetProperty::AssignmentTargetPropertyProperty(
                                property,
                            ) => Some(PatternProperty {
                                key: &property.name,
                                computed: property.computed,
                                value: Self::assigned_element(&property.binding),
                                span: property.span,
                            }),
                            // Written out as a property when the module was
                            // parsed (`module_shapes::PlainTargets`).
                            AssignmentTargetProperty::AssignmentTargetPropertyIdentifier(_) => None,
                        })
                        .collect(),
                    rest: object.rest.as_ref().map(|rest| PatternRest {
                        argument: Self::Assigned(&rest.target),
                        span: rest.span,
                    }),
                }
            }
            Self::Assigned(AssignmentTarget::ArrayAssignmentTarget(array)) => PatternShape::Array {
                elements: array
                    .elements
                    .iter()
                    .map(|element| element.as_ref().map(Self::assigned_element))
                    .collect(),
                rest: array.rest.as_ref().map(|rest| PatternRest {
                    argument: Self::Assigned(&rest.target),
                    span: rest.span,
                }),
            },
            Self::Assigned(place) => PatternShape::Place(place),
            Self::AssignedOr(default) => PatternShape::Default {
                left: Self::Assigned(&default.binding),
                right: &default.init,
            },
        }
    }
}

impl GetSpan for DestructuringPattern<'_, '_> {
    fn span(&self) -> Span {
        match self {
            Self::Declared(pattern) => pattern.span(),
            Self::Assigned(target) => target.span(),
            Self::AssignedOr(default) => default.span,
        }
    }
}
