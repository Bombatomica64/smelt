//! The type of an expression that answers one of two operands: `a || b`,
//! `a ?? b`, `a && b` and `c ? a : b`.
//!
//! The type holds every value either operand can answer, unchanged: a number
//! read off an `any` stays that number beside a string. So two operands join to
//! `string` only when each holds nothing but strings, and an operand held
//! erased keeps the join erased, unless the checker knows better: TypeScript
//! types `a || b` over operands Smelt had to erase as what they really are, and
//! a value of that type needs no conversion.

use crate::lowering::js_text::static_name_text;
use crate::lowering::peel::{Wrappers, peel};
use crate::lowering::{Expression, ModuleBuilder, Type};
use oxc::ast::ast::{LogicalExpression, ObjectPropertyKind};
use oxc::span::{GetSpan, Span};
use smelt_hir::type_normalize::{peel_optional, rebuild_optional};
use smelt_hir::{Absence, Field, FunctionOwner, Item, Symbol, TypeId};
use smelt_ts_model::{TsTypeFacts, TsTypeId, TsTypeKind};

impl ModuleBuilder<'_> {
    /// Whether every present value of `ty` is a string.
    pub(in crate::lowering) fn holds_only_strings(&self, ty: TypeId) -> bool {
        let types = &self.ctx.krate.types;
        match types.get(self.type_param_constraint_or_self(ty)) {
            Some(Type::String) => true,
            Some(Type::Optional(item, _)) => self.holds_only_strings(*item),
            Some(Type::Union(items)) => {
                let mut present = items
                    .iter()
                    .filter(|item| !types.get(**item).is_some_and(Type::is_bare_absent))
                    .peekable();
                present.peek().is_some() && present.all(|item| self.holds_only_strings(*item))
            }
            _ => false,
        }
    }

    /// The type the checker gives the expression at `span`, when its present
    /// values are of type `present`. `None` without facts.
    pub(in crate::lowering) fn checker_type_of(
        &mut self,
        span: Span,
        present: TypeId,
    ) -> Option<TypeId> {
        let facts = self.ts_facts?;
        let id = facts.type_id_at(&self.path, span.start, span.end)?;
        // Spelling a type declares the records in it, so one that cannot be a
        // string is not spelled just to be compared with `string`.
        if self.ctx.krate.types.get(present) == Some(&Type::String) && !may_be_string(facts, id) {
            return None;
        }
        let ty = self.checker_type_spelled(id)?;
        (peel_optional(&self.ctx.krate.types, ty).0 == present).then_some(ty)
    }

    /// The `string` type of the join at `span` of two operands of types `left`
    /// and `right`, `right` being the one whose absence the join can answer.
    /// `None` when it can be anything but a string.
    pub(in crate::lowering) fn string_join(
        &mut self,
        left: TypeId,
        right: TypeId,
        span: Span,
    ) -> Option<TypeId> {
        if !self.is_string_compatible_type(left) || !self.is_string_compatible_type(right) {
            return None;
        }
        self.only_strings_join(left, right).or_else(|| {
            let string = self.ctx.krate.types.intern(Type::String);
            self.checker_type_of(span, string)
        })
    }

    /// [`Self::string_join`] of two operands that hold nothing but strings.
    fn only_strings_join(&mut self, left: TypeId, right: TypeId) -> Option<TypeId> {
        (self.holds_only_strings(left) && self.holds_only_strings(right)).then(|| {
            let string = self.ctx.krate.types.intern(Type::String);
            self.admitting_absences_of(string, right)
        })
    }

    /// [`Self::string_join`] of two operands one of which Smelt holds erased
    /// while the checker knows the join is a string (`c.req.header("origin") ||
    /// ""`, an overloaded method). `None` where the context asks for an erased
    /// value anyway.
    pub(in crate::lowering) fn erased_string_join(
        &mut self,
        left: TypeId,
        right: TypeId,
        type_hint: Option<TypeId>,
        span: Span,
    ) -> Option<TypeId> {
        let erased = |ty| self.ctx.krate.types.get(ty) == Some(&Type::Unknown);
        if type_hint.is_some_and(erased) || !(erased(left) || erased(right)) {
            return None;
        }
        self.string_join(left, right, span)
    }

    /// The type of `value ?? fallback` where `value`, once present, is a
    /// `present` and the fallback can be another kind of value: an erased one
    /// (`name ?? o.n`), or one with a type of its own (`p?.name ?? part` over
    /// `string` and `Part | null` is `string | Part | null`).
    ///
    /// `None` where the two are one kind of value, which the fallback then
    /// takes the type of.
    ///
    /// TypeScript leaves the fallback out of the type of a `??` whose left side
    /// it takes to be always present (`texts[at] ?? o.n` is a `string` to it),
    /// so it is asked only about the others.
    pub(in crate::lowering) fn nullish_join(
        &mut self,
        present: TypeId,
        fallback: TypeId,
        logical: &LogicalExpression<'_>,
    ) -> Option<TypeId> {
        let base = peel_optional(&self.ctx.krate.types, fallback).0;
        if base == present || !self.is_other_kind(present, base) {
            return None;
        }
        // The checker reduces `Point ?? Named` to one of the two by their
        // members, which does not make them one Rust type.
        let two_records = self.declared_class_type(present) && self.declared_class_type(base);
        if !two_records && self.checker_admits_absence(logical.left.span()) {
            if self.checker_type_of(logical.span, present).is_some() {
                return None;
            }
            if let Some(strings) = self.string_join(present, fallback, logical.span) {
                return Some(strings);
            }
        }
        self.only_strings_join(present, fallback)
            .or_else(|| Some(self.either_type(present, fallback)))
    }

    /// Whether the checker gives the expression at `span` a type that names
    /// `null` or `undefined`. `false` without facts.
    fn checker_admits_absence(&self, span: Span) -> bool {
        self.ts_facts.is_some_and(|facts| {
            facts
                .type_id_at(&self.path, span.start, span.end)
                .is_some_and(|id| admits_absence(facts, id))
        })
    }

    /// The type of `left || right` where `left`, once truthy, is a `present`
    /// and both are objects: `present` where it holds the fallback as it is,
    /// else the union. `None` when one of them has no Rust type of its own.
    pub(in crate::lowering) fn object_join(
        &mut self,
        present: TypeId,
        fallback: TypeId,
    ) -> Option<TypeId> {
        let base = peel_optional(&self.ctx.krate.types, fallback).0;
        if !self.are_records(present, base) {
            return None;
        }
        Some(if self.is_other_kind(present, base) {
            self.either_type(present, fallback)
        } else {
            self.admitting_absences_of(present, fallback)
        })
    }

    /// Whether every value of `left` and `right` is an object of a declared
    /// type, or of one and a record literal's.
    fn are_records(&self, left: TypeId, right: TypeId) -> bool {
        let is_map = |ty| matches!(self.ctx.krate.types.get(ty), Some(Type::Dict(..)));
        self.is_record(left) && self.is_record(right) && !(is_map(left) && is_map(right))
    }

    /// Whether every value of `ty` is an object of a declared type, or a
    /// record literal typed by its own properties.
    fn is_record(&self, ty: TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::Union(arms)) => arms.iter().all(|arm| self.is_record(*arm)),
            Some(Type::Dict(..)) => !self.type_contains_unknown(ty),
            _ => self.declared_class_type(ty),
        }
    }

    /// Whether a value of type `other`, not an absent one, can be something
    /// that `ty` does not hold.
    fn is_other_kind(&mut self, ty: TypeId, other: TypeId) -> bool {
        if self.are_records(ty, other) {
            return !self.holds_record(ty, other);
        }
        if self.type_contains_unknown(other)
            || self.erased_or_union_surface(other) && !self.is_structural_object_surface(ty)
        {
            return true;
        }
        if !self.union_arm_has_concrete_storage(ty) || !self.union_arm_has_concrete_storage(other) {
            return false;
        }
        let wider = matches!(self.ctx.krate.types.get(other), Some(Type::Union(arms)) if arms.contains(&ty));
        wider
            || !self.nullish_fallback_types_are_structurally_compatible(ty, other)
                && !self.type_assignable_to(other, ty)
                && !self.numeric_type_compatible(ty, other)
    }

    /// Whether every object of type `value` is a `slot` as it is, two types
    /// [`Self::are_records`] accepts: nothing is converted, added or dropped.
    ///
    /// An interface holds what has each of its members at the member's own
    /// type; one it declares optional may be missing. A class holds its own
    /// instances and those of the classes that extend it.
    fn holds_record(&self, slot: TypeId, value: TypeId) -> bool {
        if slot == value {
            return true;
        }
        let types = &self.ctx.krate.types;
        match (types.get(slot), types.get(value)) {
            (_, Some(Type::Union(arms))) => arms.iter().all(|arm| self.holds_record(slot, *arm)),
            (Some(Type::Union(arms)), _) => arms.iter().any(|arm| self.holds_record(*arm, value)),
            (
                Some(Type::Class { name, args }),
                Some(Type::Class {
                    name: held,
                    args: held_args,
                }),
            ) => {
                if name == held {
                    return args == held_args;
                }
                if self.record_ancestors(*held).contains(name) {
                    return true;
                }
                let wanted = self.record_members(*name);
                if self.class_by_symbol(*name).is_some() || wanted.is_empty() {
                    return false;
                }
                let own = self.record_members(*held);
                args == held_args
                    && wanted.iter().all(|member| {
                        own.iter()
                            .find(|candidate| candidate.name == member.name)
                            .map_or(member.optional, |found| self.holds_member(member, found))
                    })
            }
            _ => false,
        }
    }

    /// Whether the member `wanted` of a record holds what `found` stores.
    fn holds_member(&self, wanted: &RecordMember, found: &RecordMember) -> bool {
        let (Some(slot), Some(value)) = (wanted.ty, found.ty) else {
            // A method takes a method, or a field holding a function.
            return true;
        };
        let types = &self.ctx.krate.types;
        slot == value
            || types.get(slot) == Some(&Type::Unknown)
            || matches!(types.get(slot), Some(Type::Optional(item, _)) if *item == value)
            || matches!(types.get(slot), Some(Type::Union(arms)) if arms.contains(&value))
    }

    /// The declared type named `name` and every one it extends or implements.
    fn record_ancestors(&self, name: Symbol) -> Vec<Symbol> {
        let mut found = vec![name];
        let mut next = 0;
        while let Some(current) = found.get(next).copied() {
            next += 1;
            let mut parents = Vec::new();
            if let Some(class) = self.class_by_symbol(current) {
                parents.extend(class.base);
                parents.extend(class.implements.iter().map(|parent| parent.parent));
            }
            if let Some(interface) = self.find_interface(current) {
                parents.extend(interface.extends.iter().map(|parent| parent.parent));
            }
            parents.retain(|parent| !found.contains(parent));
            found.extend(parents);
        }
        found
    }

    /// The members of the declared type named `name`, inherited ones included,
    /// an own one before the one it overrides.
    fn record_members(&self, name: Symbol) -> Vec<RecordMember> {
        let mut members = Vec::new();
        let field = |field: &Field| RecordMember {
            name: field.name,
            ty: Some(field.ty),
            optional: field.optional
                || matches!(
                    self.ctx.krate.types.get(field.ty),
                    Some(Type::Optional(_, Absence::Undefined))
                ),
        };
        let method = |name| RecordMember {
            name,
            ty: None,
            optional: false,
        };
        for record in self.record_ancestors(name) {
            if let Some(class) = self.class_by_symbol(record) {
                members.extend(class.fields.iter().map(field));
                members.extend(class.descriptors.iter().map(|accessor| RecordMember {
                    name: accessor.name,
                    ty: Some(accessor.read_ty),
                    optional: false,
                }));
                members.extend(class.abstract_methods.iter().map(|sig| method(sig.name)));
                members.extend(class.methods.iter().filter_map(|id| {
                    match self.ctx.krate.items.get(id.0 as usize) {
                        Some(Item::Function(function)) => match function.owner {
                            FunctionOwner::ClassMethod { method: name, .. } => Some(method(name)),
                            _ => None,
                        },
                        _ => None,
                    }
                }));
            }
            if let Some(interface) = self.find_interface(record) {
                members.extend(interface.methods.iter().map(|sig| method(sig.name)));
                members.extend(interface.fields.iter().map(field));
            }
        }
        members
    }

    /// The type an operand is asked for beside one of type `other`: `other`,
    /// except for an object literal with a property no `other` declares
    /// (`point ?? { x: 1, label: "a" }`), which would lose it.
    pub(in crate::lowering) fn operand_hint(
        &self,
        operand: &Expression<'_>,
        other: TypeId,
    ) -> Option<TypeId> {
        let Expression::ObjectExpression(object) = peel(operand, Wrappers::Parens) else {
            return Some(other);
        };
        let types = &self.ctx.krate.types;
        let arms = match types.get(peel_optional(types, other).0) {
            Some(Type::Union(arms)) => arms.clone(),
            _ => vec![peel_optional(types, other).0],
        };
        let declares_all = |arm: &TypeId| {
            let Some(Type::Class { name, .. }) = types.get(*arm) else {
                return true;
            };
            if !self.declared_class_type(*arm) || self.interfaces.index_value(*name).is_some() {
                return true;
            }
            let members = self.record_members(*name);
            object.properties.iter().all(|property| {
                let ObjectPropertyKind::ObjectProperty(property) = property else {
                    return true;
                };
                property.key.static_name().is_none_or(|key| {
                    let key = static_name_text(key);
                    members
                        .iter()
                        .any(|member| self.ctx.krate.symbols.get(member.name) == Some(key.as_ref()))
                })
            })
        };
        arms.iter().any(declares_all).then_some(other)
    }

    /// The type holding every value of `left` and of `right`: their union, or
    /// the erased type when one of them is held erased.
    pub(in crate::lowering) fn either_type(&mut self, left: TypeId, right: TypeId) -> TypeId {
        let (left_base, left_undefined, left_null) = peel_optional(&self.ctx.krate.types, left);
        let (right_base, right_undefined, right_null) = peel_optional(&self.ctx.krate.types, right);
        let mut arms = self.flatten_union_member_types(left_base);
        for arm in self.flatten_union_member_types(right_base) {
            if !arms.contains(&arm) {
                arms.push(arm);
            }
        }
        if arms.iter().any(|arm| self.is_held_erased(*arm)) {
            return self.erased_join(&[left, right]);
        }
        let base = match arms.as_slice() {
            [only] => *only,
            _ => self.ctx.krate.types.intern(Type::Union(arms)),
        };
        rebuild_optional(
            &mut self.ctx.krate.types,
            base,
            left_undefined || right_undefined,
            left_null || right_null,
        )
    }

    /// Whether a value of `ty` has no Rust type of its own: `unknown`, or an
    /// object type that names neither a declaration nor a modelled host class.
    fn is_held_erased(&self, ty: TypeId) -> bool {
        self.type_contains_unknown(ty)
            || matches!(self.ctx.krate.types.get(ty), Some(Type::Class { .. }))
                && !self.declared_class_type(ty)
                && !self.concrete_stdlib_class_type(ty)
    }
}

/// A member of a declared type.
struct RecordMember {
    /// Its name.
    name: Symbol,
    /// The type of a field or an accessor; `None` for a method.
    ty: Option<TypeId>,
    /// Whether an object of the type may lack it.
    optional: bool,
}

/// Whether checker type `id` names `null` or `undefined`.
fn admits_absence(facts: &TsTypeFacts, id: TsTypeId) -> bool {
    match facts.types.get(id).map(|ty| &ty.kind) {
        Some(TsTypeKind::Undefined | TsTypeKind::Null | TsTypeKind::Void) => true,
        Some(TsTypeKind::Union { members, .. }) => {
            members.iter().any(|member| admits_absence(facts, *member))
        }
        _ => false,
    }
}

/// Whether checker type `id` can come out as `string`, absences aside, when
/// spelled in Smelt's terms: `false` for any type with another kind of value.
fn may_be_string(facts: &TsTypeFacts, id: TsTypeId) -> bool {
    let Some(ty) = facts.types.get(id) else {
        return false;
    };
    if let TsTypeKind::Union { members, .. } = &ty.kind {
        return members.iter().all(|member| may_be_string(facts, *member));
    }
    // A branded string: `string & { __brand: "id" }`.
    if let TsTypeKind::Intersection(members) = &ty.kind {
        return members.iter().any(|member| may_be_string(facts, *member));
    }
    if let TsTypeKind::EnumMember { value, .. } = &ty.kind {
        return may_be_string(facts, *value);
    }
    matches!(
        ty.kind,
        TsTypeKind::String
            | TsTypeKind::StringLiteral(_)
            | TsTypeKind::Undefined
            | TsTypeKind::Null
            | TsTypeKind::Void
            | TsTypeKind::Deferred(_)
    )
}
