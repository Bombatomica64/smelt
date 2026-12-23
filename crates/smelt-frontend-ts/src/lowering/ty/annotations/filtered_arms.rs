//! `Extract<A, B>` and `Exclude<A, B>` over a union of object types.
//!
//! TypeScript distributes both over the arms of `A`: each arm is kept or
//! dropped whole, by whether it is assignable to `B`. So the result is made of
//! `A`'s own arms, and `Extract<Shape, { kind: "circle" }>` is the very `Circle`
//! the union holds, never the filter `{ kind: "circle" }` itself, which declares
//! only the property it asks for.
//!
//! An arm passes an object type written in place when it declares each property
//! the filter requires at a type the filter admits. A literal the filter names
//! is compared with the arm's own literals, which the lowered type of a property
//! (`string`) no longer tells.

use oxc::ast::ast::{TSSignature, TSType, TSTypeLiteral};
use smelt_hir::{FieldDecodeFacts, Literal, Type, TypeId};

use crate::SmeltError;
use crate::lowering::ModuleBuilder;

/// The arms of a union a filter tells apart.
struct FilteredArms {
    /// The arms assignable to the filter.
    assignable: Vec<TypeId>,
    /// The other arms.
    others: Vec<TypeId>,
}

/// One property of a filter.
struct FilterProperty {
    /// What the filter says of its value.
    facts: FieldDecodeFacts,
    /// Its type.
    ty: TypeId,
}

impl ModuleBuilder<'_> {
    /// `Extract<base, extracted>` made of the arms of `base`; `None` when they
    /// cannot be told apart here ([`Self::arms_filtered_by`]).
    pub(super) fn extracted_arms(
        &mut self,
        base: &TSType<'_>,
        extracted: &TSType<'_>,
    ) -> Result<Option<TypeId>, SmeltError> {
        let Some(literals) = object_types(extracted) else {
            return Ok(None);
        };
        let records_before = self.ctx.krate.erasures.len();
        let base = self.ts_type_to_hir(base)?;
        let Some(arms) = self.arms_filtered_by(base, &literals)? else {
            // The answer is another type's, which never mentions `base`.
            self.ctx.krate.erasures.truncate(records_before);
            return Ok(None);
        };
        Ok(Some(self.union_of_arms(arms.assignable)))
    }

    /// `Exclude<base, excluded>` made of the arms of `base`; `None` when they
    /// cannot be told apart here ([`Self::arms_filtered_by`]).
    pub(super) fn arms_without(
        &mut self,
        base: TypeId,
        excluded: &TSType<'_>,
    ) -> Result<Option<TypeId>, SmeltError> {
        let Some(literals) = object_types(excluded) else {
            return Ok(None);
        };
        let records_before = self.ctx.krate.erasures.len();
        let Some(arms) = self.arms_filtered_by(base, &literals)? else {
            // The caller lowers the filter itself, and records its erasures.
            self.ctx.krate.erasures.truncate(records_before);
            return Ok(None);
        };
        Ok(Some(self.union_of_arms(arms.others)))
    }

    /// The arms of `base` that one of the object types `literals` accepts, and
    /// the others.
    ///
    /// `None` when an object type declares anything but annotated properties,
    /// or when an arm of `base` is an object whose properties are not declared
    /// one by one (a dictionary, a type parameter): it can be told only by the
    /// checker.
    fn arms_filtered_by(
        &mut self,
        base: TypeId,
        literals: &[&TSTypeLiteral<'_>],
    ) -> Result<Option<FilteredArms>, SmeltError> {
        let mut filters = Vec::new();
        for literal in literals {
            let Some(properties) = self.filter_properties(literal)? else {
                return Ok(None);
            };
            filters.push(properties);
        }
        let mut arms = FilteredArms {
            assignable: Vec::new(),
            others: Vec::new(),
        };
        for arm in self.flatten_union_member_types(base) {
            let mut accepted = false;
            for properties in &filters {
                let Some(passes) = self.arm_passes(arm, properties)? else {
                    return Ok(None);
                };
                accepted |= passes;
            }
            if accepted {
                arms.assignable.push(arm);
            } else {
                arms.others.push(arm);
            }
        }
        Ok(Some(arms))
    }

    /// The union of `arms`; `never` without any.
    fn union_of_arms(&mut self, arms: Vec<TypeId>) -> TypeId {
        if arms.is_empty() {
            return self.ctx.krate.types.intern(Type::Never);
        }
        self.union_of_types_or_unknown(arms)
    }

    /// The properties of the object type `literal`; `None` when it declares
    /// anything else.
    fn filter_properties(
        &mut self,
        literal: &TSTypeLiteral<'_>,
    ) -> Result<Option<Vec<FilterProperty>>, SmeltError> {
        let fields = self.type_literal_fields(literal)?;
        if literal.members.is_empty() || fields.len() != literal.members.len() {
            return Ok(None);
        }
        let mut properties = Vec::new();
        for (member, field) in literal.members.iter().zip(fields) {
            let TSSignature::TSPropertySignature(property) = member else {
                return Ok(None);
            };
            let Some(annotation) = &property.type_annotation else {
                return Ok(None);
            };
            properties.push(FilterProperty {
                facts: self.field_decode_facts(
                    field.name,
                    property.optional,
                    &annotation.type_annotation,
                ),
                ty: field.ty,
            });
        }
        Ok(Some(properties))
    }

    /// Whether the union arm `arm` has every one of `properties`; `None` when
    /// its own properties are not declared one by one.
    fn arm_passes(
        &mut self,
        arm: TypeId,
        properties: &[FilterProperty],
    ) -> Result<Option<bool>, SmeltError> {
        let name = match self.ctx.krate.types.get(arm) {
            Some(Type::Class { name, .. }) => *name,
            Some(
                Type::Bool
                | Type::Float
                | Type::String
                | Type::BigInt
                | Type::Symbol
                | Type::None(_)
                | Type::Never,
            ) => return Ok(Some(false)),
            _ => return Ok(None),
        };
        let Some(interface) = self.find_interface(name).cloned() else {
            return Ok(None);
        };
        for property in properties {
            let wanted = &property.facts;
            let Some(declared) = interface
                .fields
                .iter()
                .find(|field| field.name == wanted.name)
            else {
                if wanted.may_be_absent {
                    continue;
                }
                return Ok(Some(false));
            };
            if declared.optional && !wanted.may_be_absent {
                return Ok(Some(false));
            }
            let own = interface
                .decode_facts
                .iter()
                .find(|facts| facts.name == wanted.name)
                .map_or(&[][..], |facts| facts.literals.as_slice());
            if !wanted.literals.is_empty() {
                if own.is_empty() || !own.iter().all(|value| admits(&wanted.literals, value)) {
                    return Ok(Some(false));
                }
                continue;
            }
            let held = self.class_field_type(arm, wanted.name)?;
            if !self.type_assignable_to(held, property.ty) {
                return Ok(Some(false));
            }
        }
        Ok(Some(true))
    }
}

/// Whether `literals` holds `value`.
fn admits(literals: &[Literal], value: &Literal) -> bool {
    literals.iter().any(|literal| literal == value)
}

/// The object types written in place that `filter` is a union of; `None` when
/// it is anything else.
fn object_types<'ast, 'src>(filter: &'ast TSType<'src>) -> Option<Vec<&'ast TSTypeLiteral<'src>>> {
    match filter {
        TSType::TSTypeLiteral(literal) => Some(vec![literal]),
        TSType::TSParenthesizedType(inner) => object_types(&inner.type_annotation),
        TSType::TSUnionType(union) => {
            let parts: Option<Vec<_>> = union.types.iter().map(object_types).collect();
            parts.map(|parts| parts.concat())
        }
        _ => None,
    }
}
