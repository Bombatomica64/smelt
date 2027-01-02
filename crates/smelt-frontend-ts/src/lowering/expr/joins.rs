//! The type of an expression that answers one of two operands: `a || b`,
//! `a ?? b`, `a && b` and `c ? a : b`.
//!
//! The type holds every value either operand can answer, unchanged: a number
//! read off an `any` stays that number beside a string. So two operands join to
//! `string` only when each holds nothing but strings, and an operand held
//! erased keeps the join erased, unless the checker knows better: TypeScript
//! types `a || b` over operands Smelt had to erase as what they really are, and
//! a value of that type needs no conversion.

use crate::lowering::decls::super_call::ERROR_MARKER_FIELDS;
use crate::lowering::js_text::static_name_text;
use crate::lowering::peel::{Wrappers, peel};
use crate::lowering::support::source_spelling;
use crate::lowering::ty::primitive_params::checker_primitive;
use crate::lowering::{Body, Expr, ExprKind, Expression, ModuleBuilder, Type};
use oxc::ast::ast::{LogicalExpression, ObjectExpression, ObjectPropertyKind};
use oxc::span::{GetSpan, Span};
use smelt_hir::record_views::{Slot, holds_callable, seen_as, slot_of};
use smelt_hir::type_normalize::{peel_optional, rebuild_optional};
use smelt_hir::{
    Absence, CLASS_INDEX_STORE_FIELD, ExprId, Field, FunctionOwner, InterfaceHeritage, Item,
    Symbol, TypeId, TypeParamDef,
};
use smelt_stdlib::runtime_symbols::markers::SMELT_CALL;
use smelt_ts_model::{TsTypeFacts, TsTypeId, TsTypeKind};
use std::collections::HashMap;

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
        // An erased value may be any number where `present` says int32, which
        // the checker calls a number too.
        let any_number = self.type_contains_unknown(base) && self.reaches_int32(present);
        if !two_records && !any_number && self.checker_admits_absence(logical.left.span()) {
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

    /// The type of `value ?? fallback` where `value`, once present, is a
    /// `present` and the fallback is one too but may itself be absent: `present`
    /// with the absences of the fallback, as TypeScript types it (`a ?? b` over
    /// `T` and `T | null | undefined` is `T | null | undefined`).
    ///
    /// `None` where the fallback is never absent, where a `present` does not
    /// hold it, or where `present` has no concrete type of its own.
    pub(in crate::lowering) fn absent_fallback_join(
        &mut self,
        present: TypeId,
        fallback: TypeId,
    ) -> Option<TypeId> {
        let (base, undefined, null) = peel_optional(&self.ctx.krate.types, fallback);
        if !(undefined || null)
            || !self.has_type_of_its_own(present)
            || !self.has_type_of_its_own(base)
        {
            return None;
        }
        let held = base == present
            || self.numeric_type_compatible(present, base)
            || self.are_records(present, base)
                && (self.holds_record(present, base) || self.adapts(present, base));
        held.then(|| rebuild_optional(&mut self.ctx.krate.types, present, undefined, null))
    }

    /// Whether every value of `ty` is of a type the program declares or a
    /// primitive or container one, rather than an erased one.
    fn has_type_of_its_own(&self, ty: TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::Union(arms)) => arms.iter().all(|arm| self.has_type_of_its_own(*arm)),
            _ => self.declared_class_type(ty) || !self.erased_or_union_surface(ty),
        }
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
    /// else the union. `None` when one of them has no Rust type of its own, or
    /// the two have no union ([`Self::adapts`]).
    pub(in crate::lowering) fn object_join(
        &mut self,
        present: TypeId,
        fallback: TypeId,
    ) -> Option<TypeId> {
        let base = peel_optional(&self.ctx.krate.types, fallback).0;
        if !self.are_records(present, base) || self.adapts(present, base) {
            return None;
        }
        Some(if self.is_other_kind(present, base) {
            self.either_type(present, fallback)
        } else {
            self.admitting_absences_of(present, fallback)
        })
    }

    /// The record `operand` seen as a `present`, with its own absences, where a
    /// `present` holds it as it is: the same object at the other type.
    /// `None` where the two are no such pair.
    pub(in crate::lowering) fn record_seen_as(
        &mut self,
        operand: ExprId,
        present: TypeId,
        span: Span,
        body: &mut Body,
    ) -> Option<ExprId> {
        let ty = Self::expr_ty(body, operand);
        let base = peel_optional(&self.ctx.krate.types, ty).0;
        let seen =
            base != present && self.are_records(present, base) && self.holds_record(present, base);
        seen.then(|| self.converted_to(operand, present, span, body))
    }

    /// The instance `operand` entered into the interface `present` through its
    /// adapter ([`Self::adapts`]), with its own absences. `None` where the two
    /// are no such pair.
    pub(in crate::lowering) fn instance_adapted_to(
        &mut self,
        operand: ExprId,
        present: TypeId,
        span: Span,
        body: &mut Body,
    ) -> Option<ExprId> {
        let ty = Self::expr_ty(body, operand);
        let base = peel_optional(&self.ctx.krate.types, ty).0;
        self.adapts(present, base)
            .then(|| self.converted_to(operand, present, span, body))
    }

    /// `operand` asserted to be a `present`, with its own absences.
    fn converted_to(
        &mut self,
        operand: ExprId,
        present: TypeId,
        span: Span,
        body: &mut Body,
    ) -> ExprId {
        let ty = Self::expr_ty(body, operand);
        body.push_expr(Expr {
            kind: ExprKind::TypeAssert { value: operand },
            ty: self.admitting_absences_of(present, ty),
            span: self.span(span.start, span.end),
        })
    }

    /// Whether every value of `left` and `right` is an object of a declared
    /// type, or of one and a record literal's.
    fn are_records(&self, left: TypeId, right: TypeId) -> bool {
        let is_map = |ty| matches!(self.ctx.krate.types.get(ty), Some(Type::Dict(..)));
        self.joins_as_record(left)
            && self.joins_as_record(right)
            && !(is_map(left) && is_map(right))
    }

    /// Whether every value of `ty` is an object of a declared type, or a
    /// record literal typed by its own properties.
    fn joins_as_record(&self, ty: TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::Union(arms)) => arms.iter().all(|arm| self.joins_as_record(*arm)),
            // Without the checker nothing says which properties a map has.
            Some(Type::Dict(..)) => self.ts_facts.is_some() && !self.type_contains_unknown(ty),
            _ => self.declared_class_type(ty),
        }
    }

    /// Whether a value of type `other`, not an absent one, can be something
    /// that `ty` does not hold.
    fn is_other_kind(&mut self, ty: TypeId, other: TypeId) -> bool {
        if self.are_records(ty, other) {
            return !self.holds_record(ty, other);
        }
        // A type parameter holds what its caller chose, and nothing else is
        // known to be that: `value ?? "none"` is a `T | string`, and with a
        // fallback of another parameter it is a `T | D`.
        match (
            self.ctx.krate.types.get(ty),
            self.ctx.krate.types.get(other),
        ) {
            (Some(Type::TypeParam { name }), Some(Type::TypeParam { name: held })) => {
                return name != held;
            }
            (
                Some(Type::TypeParam { .. } | Type::Mapped(_)),
                Some(Type::TypeParam { .. } | Type::Mapped(_)),
            ) => {}
            (Some(Type::TypeParam { .. } | Type::Mapped(_)), _) => return true,
            _ => {}
        }
        if self.type_contains_unknown(other)
            || self.erased_or_union_surface(other) && !self.is_structural_object_surface(ty)
        {
            return true;
        }
        if !self.union_arm_has_concrete_storage(ty) || !self.union_arm_has_concrete_storage(other) {
            return false;
        }
        let arms = self.flatten_union_member_types(ty);
        let others = self.flatten_union_member_types(other);
        if arms.len() > 1 || others.len() > 1 {
            // Each kind of value `other` can be is one of the kinds `ty` is.
            return others.into_iter().any(|one| {
                !arms.contains(&one) && arms.iter().all(|arm| self.is_other_kind(*arm, one))
            });
        }
        !self.nullish_fallback_types_are_structurally_compatible(ty, other)
            && !self.type_assignable_to(other, ty)
            && !self.numeric_type_compatible(ty, other)
    }

    /// Whether every object of type `value` is a `slot` as it is, two types
    /// [`Self::are_records`] accepts: the generated code shows the one object at
    /// the other type, where elsewhere it would build a new one.
    ///
    /// A class holds its own instances and those of the classes that extend it.
    /// An interface holds what [`seen_as`] says, the test codegen plans
    /// its views by.
    fn holds_record(&mut self, slot: TypeId, value: TypeId) -> bool {
        if slot == value {
            return true;
        }
        let types = &self.ctx.krate.types;
        match (types.get(slot).cloned(), types.get(value).cloned()) {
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
                if self.find_class(name).is_some() {
                    return self
                        .record_ancestors(held, held_args, Heritage::Stored)
                        .contains(&(name, args));
                }
                seen_as((value, slot), |pair| self.record_slots(pair)).is_some()
            }
            _ => false,
        }
    }

    /// How an object of the declared type `value` answers the properties of the
    /// interface `slot`, `None` where it is not seen in place as one.
    fn record_slots(&mut self, (value_ty, slot_ty): (TypeId, TypeId)) -> Option<Vec<Slot>> {
        let types = &self.ctx.krate.types;
        let (
            Some(Type::Class {
                name: value,
                args: value_args,
            }),
            Some(Type::Class {
                name: slot,
                args: slot_args,
            }),
        ) = (types.get(value_ty).cloned(), types.get(slot_ty).cloned())
        else {
            return None;
        };
        let generic = !slot_args.is_empty();
        let wanted = self.declared_fields(slot, slot_args)?;
        // A callable of a generic record keeps the parameter passing its
        // declaration gave it, which is another Rust type at the arguments.
        if wanted.iter().any(|field| field.respelled) {
            return None;
        }
        let own = self.stored_fields(value, value_args)?;
        // A method or a getter of that name is on the object, and answers there.
        let members = if self.find_class(value).is_some() {
            let levels = self.record_ancestors(value, Vec::new(), Heritage::Stored);
            self.members_of(levels)
        } else {
            Vec::new()
        };
        let computed: Vec<&DeclaredField> = wanted
            .iter()
            .filter(|field| {
                !own.iter().any(|stored| stored.name == field.name)
                    && members.iter().any(|member| member.name == field.name)
            })
            .collect();
        if generic && !computed.is_empty() {
            return None;
        }
        // Methods alone are bound functions, and share nothing.
        let runs_getter = computed.iter().any(|field| {
            let present = peel_optional(&self.ctx.krate.types, field.ty).0;
            !matches!(self.ctx.krate.types.get(present), Some(Type::Function(_)))
        });
        let stored_at = |fields: &[DeclaredField], name: Symbol| {
            fields
                .iter()
                .find(|field| field.name == name)
                .map(|field| field.ty)
        };
        // An instance of the class may be one of a class that extends it.
        for class in self.classes_extending(value) {
            let as_stored = self.stored_fields(class, Vec::new()).is_some_and(|fields| {
                wanted
                    .iter()
                    .all(|field| stored_at(&fields, field.name) == stored_at(&own, field.name))
            });
            if !as_stored {
                return None;
            }
        }
        let shared = runs_getter
            || wanted
                .iter()
                .any(|field| stored_at(&own, field.name).is_some());
        shared.then(|| {
            wanted
                .iter()
                .map(|field| {
                    if computed.iter().any(|by_code| by_code.name == field.name) {
                        return Slot::Stored;
                    }
                    stored_at(&own, field.name).map_or(Slot::Apart, |held| {
                        slot_of(&self.ctx.krate.types, held, field.ty)
                    })
                })
                .collect()
        })
    }

    /// The classes lowered so far that extend the class `base`, however far.
    fn classes_extending(&mut self, base: Symbol) -> Vec<Symbol> {
        let mut classes: Vec<Symbol> = self
            .ctx
            .krate
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Class(class) if class.base.is_some() && class.name != base => {
                    Some(class.name)
                }
                _ => None,
            })
            .collect();
        classes.retain(|class| {
            self.record_ancestors(*class, Vec::new(), Heritage::Stored)
                .iter()
                .any(|(ancestor, _)| *ancestor == base)
        });
        classes
    }

    /// The properties the interface `name` declares at type arguments `args`, a
    /// method among them. `None` for one that is called or indexed, which no
    /// object of another type is in place.
    fn declared_fields(&mut self, name: Symbol, args: Vec<TypeId>) -> Option<Vec<DeclaredField>> {
        let mut found: Vec<DeclaredField> = Vec::new();
        for (record, record_args) in self.record_ancestors(name, args, Heritage::Declared) {
            let interface = self.find_interface(record)?;
            let declared: Vec<(Symbol, TypeId)> = interface
                .fields
                .iter()
                .map(|field| (field.name, field.ty))
                .collect();
            let arguments = type_arguments(&interface.type_params, &record_args);
            for (field, declared_ty) in declared {
                let spelling = self.ctx.krate.symbols.get(field);
                if spelling
                    .is_some_and(|text| [SMELT_CALL, CLASS_INDEX_STORE_FIELD].contains(&text))
                {
                    return None;
                }
                if found.iter().any(|known| known.name == field) {
                    continue;
                }
                let ty = self.substitute_type_params(declared_ty, &arguments);
                found.push(DeclaredField {
                    name: field,
                    ty,
                    respelled: ty != declared_ty && holds_callable(&self.ctx.krate.types, ty),
                });
            }
        }
        Some(found)
    }

    /// The names of the properties the interface `name` declares
    /// ([`Self::declared_fields`]).
    pub(in crate::lowering) fn declared_property_names(
        &mut self,
        name: Symbol,
        args: Vec<TypeId>,
    ) -> Option<Vec<String>> {
        self.declared_fields(name, args)?
            .into_iter()
            .map(|field| self.ctx.krate.symbols.source(field.name).map(str::to_owned))
            .collect()
    }

    /// Each property the interface `name` declares, with its type at `args`
    /// ([`Self::declared_fields`]).
    pub(in crate::lowering) fn declared_property_types(
        &mut self,
        name: Symbol,
        args: Vec<TypeId>,
    ) -> Option<Vec<(Symbol, TypeId)>> {
        let fields = self.declared_fields(name, args)?;
        Some(
            fields
                .into_iter()
                .map(|field| (field.name, field.ty))
                .collect(),
        )
    }

    /// The properties an object of the declared type `name` stores: what an
    /// interface declares, and the data fields of a class, not its methods and
    /// accessors. `None` for an object whose storage cannot be shown at another
    /// type: an instance of a generic class, or one called or indexed.
    fn stored_fields(&mut self, name: Symbol, args: Vec<TypeId>) -> Option<Vec<DeclaredField>> {
        if self.find_class(name).is_none() {
            return self.declared_fields(name, args);
        }
        let chain = self.record_ancestors(name, args, Heritage::Stored);
        let behavior: Vec<Symbol> = self
            .members_of(chain.clone())
            .iter()
            .filter(|member| member.ty.is_none())
            .map(|member| member.name)
            .collect();
        let mut found: Vec<DeclaredField> = Vec::new();
        for (level, _) in chain {
            let class = self.find_class(level)?;
            if !class.type_params.is_empty() {
                return None;
            }
            for field in &class.fields {
                if self.ctx.krate.symbols.get(field.name) == Some(CLASS_INDEX_STORE_FIELD) {
                    return None;
                }
                let accessor = class
                    .descriptors
                    .iter()
                    .any(|accessor| accessor.name == field.name && !accessor.data_descriptor);
                if field.visibility.is_own_property()
                    && !accessor
                    && !behavior.contains(&field.name)
                    && !found.iter().any(|known| known.name == field.name)
                {
                    found.push(DeclaredField {
                        name: field.name,
                        ty: field.ty,
                        respelled: false,
                    });
                }
            }
        }
        Some(found)
    }

    /// Whether an object of the declared type `source` stores a property of a
    /// type other than `value`, one named in `replaced` aside.
    ///
    /// Such an object spread into a dictionary of `value`s makes it a dictionary
    /// of more than those.
    pub(in crate::lowering) fn stores_other_than(
        &mut self,
        source: TypeId,
        value: TypeId,
        replaced: &[String],
    ) -> bool {
        let types = &self.ctx.krate.types;
        let source = match types.get(source) {
            Some(Type::Optional(present, _)) => *present,
            _ => source,
        };
        let Some(Type::Class { name, args }) = types.get(source).cloned() else {
            return false;
        };
        let stored = self.stored_fields(name, args.clone()).map_or_else(
            || self.enumerable_fields(name, args),
            |fields| fields.iter().map(|field| (field.name, field.ty)).collect(),
        );
        stored.iter().any(|(field, ty)| {
            *ty != value
                && !self
                    .ctx
                    .krate
                    .symbols
                    .source(*field)
                    .is_some_and(|spelling| replaced.iter().any(|written| written == spelling))
        })
    }

    /// The enumerable data fields the program's own classes give an instance of
    /// the class `name`, one that extends a class of the host or has type
    /// parameters among them. What `Error` stores is not enumerable.
    fn enumerable_fields(&mut self, name: Symbol, args: Vec<TypeId>) -> Vec<(Symbol, TypeId)> {
        let levels = self.record_ancestors(name, args, Heritage::Stored);
        let is_error = levels.iter().any(|(level, _)| {
            self.find_class(*level).is_none()
                && self
                    .ctx
                    .krate
                    .symbols
                    .get(*level)
                    .is_some_and(smelt_stdlib::is_error_class_name)
        });
        let mut found = Vec::new();
        for (level, _) in levels {
            let Some(class) = self.find_class(level) else {
                continue;
            };
            for field in &class.fields {
                let hidden = self.ctx.krate.symbols.get(field.name).is_some_and(|text| {
                    text == CLASS_INDEX_STORE_FIELD
                        || is_error
                            && ERROR_MARKER_FIELDS
                                .iter()
                                .any(|marker| marker.name != "name" && marker.name == text)
                });
                if field.visibility.is_own_property() && !hidden {
                    found.push((field.name, field.ty));
                }
            }
        }
        found
    }

    /// Whether an instance of the class `value` enters the interface `slot`
    /// through an adapter: a method or a getter of the class answers a member
    /// the interface declares, on the instance itself. A plain property beside
    /// it is copied, so this is not [`Self::holds_record`].
    ///
    /// These pairs have no union: codegen reads neither a getter nor a method
    /// through one, and a union does not enter a slot of the interface.
    fn adapts(&mut self, slot: TypeId, value: TypeId) -> bool {
        let types = &self.ctx.krate.types;
        let (Some(Type::Class { name, args }), Some(held)) =
            (types.get(slot).cloned(), types.get(value).cloned())
        else {
            return false;
        };
        let (class, class_args) = match held {
            Type::Union(arms) => {
                return arms
                    .iter()
                    .all(|arm| self.holds_record(slot, *arm) || self.adapts(slot, *arm));
            }
            Type::Class {
                name: class_name,
                args: given,
            } => (class_name, given),
            _ => return false,
        };
        if self.find_class(name).is_some() || self.find_class(class).is_none() {
            return false;
        }
        let slot_ancestors = self.record_ancestors(name, args, Heritage::Declared);
        let wanted = self.members_of(slot_ancestors);
        let ancestors = self.record_ancestors(class, class_args, Heritage::Declared);
        let extends_slot = ancestors.iter().any(|(ancestor, _)| *ancestor == name);
        let own = self.members_of(ancestors);
        let answered = |member: &RecordMember| {
            member.behavior
                || own
                    .iter()
                    .any(|found| found.behavior && found.name == member.name)
        };
        if !wanted.iter().any(answered) {
            return false;
        }
        if extends_slot {
            return true;
        }
        wanted.iter().all(|member| {
            own.iter()
                .find(|candidate| candidate.name == member.name)
                .map_or(member.optional, |found| self.holds_member(member, found))
        })
    }

    /// Whether the member `wanted` of an interface takes `found` of a class.
    fn holds_member(&self, wanted: &RecordMember, found: &RecordMember) -> bool {
        let (Some(slot), Some(value)) = (wanted.ty, found.ty) else {
            // A method takes a method, or a field holding a function.
            return true;
        };
        let types = &self.ctx.krate.types;
        match (types.get(slot), types.get(value)) {
            _ if slot == value => true,
            (Some(Type::Unknown), _) => true,
            (Some(Type::Optional(item, _)), _) => *item == value,
            (Some(Type::Union(arms)), _) => arms.contains(&value),
            // A function is called through the slot's signature, not copied.
            (Some(Type::Function(_)), Some(Type::Function(_))) => {
                self.type_assignable_to(value, slot)
            }
            _ => false,
        }
    }

    /// The declared type named `name` at type arguments `args`, and every one
    /// it takes its members from as `heritage` says, each at its own arguments.
    fn record_ancestors(
        &mut self,
        name: Symbol,
        args: Vec<TypeId>,
        heritage: Heritage,
    ) -> Vec<(Symbol, Vec<TypeId>)> {
        let mut found = vec![(name, args)];
        let mut next = 0;
        while let Some((current, given)) = found.get(next).cloned() {
            next += 1;
            let mut params = Vec::new();
            let mut parents = Vec::new();
            if let Some(class) = self.find_class(current) {
                params.clone_from(&class.type_params);
                parents.extend(class.base.map(|base| (base, class.base_args.clone())));
                if heritage == Heritage::Declared {
                    parents.extend(class.implements.iter().map(parent_type));
                }
            } else if let Some(interface) = self.find_interface(current) {
                params.clone_from(&interface.type_params);
                parents.extend(interface.extends.iter().map(parent_type));
            }
            let arguments = type_arguments(&params, &given);
            for (parent, parent_args) in parents {
                if found.iter().any(|(known, _)| *known == parent) {
                    continue;
                }
                let parent_args = parent_args
                    .into_iter()
                    .map(|arg| self.substitute_type_params(arg, &arguments))
                    .collect();
                found.push((parent, parent_args));
            }
        }
        found
    }

    /// The members the declared types `records` have together, each at its
    /// record's type arguments; an earlier record's come first.
    fn members_of(&mut self, records: Vec<(Symbol, Vec<TypeId>)>) -> Vec<RecordMember> {
        let mut members = Vec::new();
        for (record, args) in records {
            let mut own = Vec::new();
            let mut params = Vec::new();
            if let Some(class) = self.find_class(record) {
                params.clone_from(&class.type_params);
                own.extend(class.fields.iter().map(RecordMember::field));
                own.extend(class.descriptors.iter().map(|accessor| RecordMember {
                    name: accessor.name,
                    ty: Some(accessor.read_ty),
                    optional: false,
                    behavior: true,
                }));
                own.extend(
                    class
                        .abstract_methods
                        .iter()
                        .map(|sig| RecordMember::method(sig.name)),
                );
                own.extend(class.methods.iter().filter_map(|id| {
                    let Item::Function(function) = self.item_ref(*id) else {
                        return None;
                    };
                    match function.owner {
                        FunctionOwner::ClassMethod { method, .. } => {
                            Some(RecordMember::method(method))
                        }
                        _ => None,
                    }
                }));
            } else if let Some(interface) = self.find_interface(record) {
                params.clone_from(&interface.type_params);
                own.extend(
                    interface
                        .methods
                        .iter()
                        .map(|sig| RecordMember::method(sig.name)),
                );
                own.extend(interface.fields.iter().map(RecordMember::field));
            }
            let arguments = type_arguments(&params, &args);
            for member in &mut own {
                member.ty = member
                    .ty
                    .map(|ty| self.substitute_type_params(ty, &arguments));
                member.optional |= member.ty.is_some_and(|ty| {
                    matches!(
                        self.ctx.krate.types.get(ty),
                        Some(Type::Optional(_, Absence::Undefined))
                    )
                });
            }
            members.extend(own);
        }
        members
    }

    /// The type an operand is asked for beside one of type `other`: `other`,
    /// except for a literal that is no `other`, which takes the type it is asked
    /// for on trust. An object literal with a property no `other` declares
    /// (`point ?? { x: 1, label: "a" }`) would lose it, and an array literal
    /// (`texts ?? [1]`) would convert its elements. Beside an `Iterable<T>`, an
    /// array literal is a `T[]`, and an empty one beside a `Set` or a `Map` is
    /// the array of what that gives (`set ?? []`).
    pub(in crate::lowering) fn operand_hint(
        &mut self,
        operand: &Expression<'_>,
        other: TypeId,
    ) -> Option<TypeId> {
        let hint = match peel(operand, Wrappers::Parens) {
            Expression::ArrayExpression(array) => {
                let collection = array
                    .elements
                    .is_empty()
                    .then(|| self.collection_as_array(other))
                    .flatten();
                collection.unwrap_or_else(|| self.iterable_shape_hint(other))
            }
            _ => other,
        };
        self.literal_can_be(operand, hint).then_some(hint)
    }

    /// [`Self::operand_hint`] where `other` is the type of the operand beside,
    /// not of a place the value goes to. An iterable going to a place that
    /// takes an array is drained into one, which a generator or an iterable
    /// instance beside an array is not: `c ? [1] : steps()` is either.
    pub(in crate::lowering) fn hint_beside(
        &mut self,
        operand: &Expression<'_>,
        other: TypeId,
    ) -> Option<TypeId> {
        let base = peel_optional(&self.ctx.krate.types, other).0;
        let iterates = matches!(self.ctx.krate.types.get(base), Some(Type::List(_)))
            && self.checker_gives_generator_or_instance(operand.span());
        if iterates {
            return None;
        }
        self.operand_hint(operand, other)
    }

    /// The array of what iterating the `Set` or `Map` of type `ty` gives.
    fn collection_as_array(&mut self, ty: TypeId) -> Option<TypeId> {
        let base = peel_optional(&self.ctx.krate.types, ty).0;
        let item = match self.ctx.krate.types.get(base).cloned()? {
            Type::Set(item) => item,
            Type::JsMap(key, value) => self.ctx.krate.types.intern(Type::Tuple(vec![key, value])),
            _ => return None,
        };
        Some(self.ctx.krate.types.intern(Type::List(item)))
    }

    /// Whether the literal `operand` can be a value of `ty`. `true` for any
    /// other expression, which has a type of its own; a conditional asks each
    /// of its arms.
    fn literal_can_be(&mut self, operand: &Expression<'_>, ty: TypeId) -> bool {
        let base = peel_optional(&self.ctx.krate.types, ty).0;
        match peel(operand, Wrappers::Parens) {
            Expression::ObjectExpression(object) => self
                .flatten_union_member_types(base)
                .into_iter()
                .any(|arm| self.declares_all(arm, object)),
            Expression::ArrayExpression(array) => {
                let mut arms = self.flatten_union_member_types(base);
                // `cache.get(key) || []` over a `Record<number, string>`: an empty
                // literal has no element the record would convert.
                let empty = array.elements.is_empty();
                arms.retain(|arm| {
                    !self.is_plain_other_than(*arm, |kind| {
                        matches!(kind, Type::List(_) | Type::Tuple(_))
                    }) || empty && matches!(self.ctx.krate.types.get(*arm), Some(Type::Dict(..)))
                });
                arms.into_iter().any(|arm| {
                    array.elements.iter().enumerate().all(|(at, element)| {
                        element
                            .as_expression()
                            .is_none_or(|value| self.element_can_be(value, at, arm))
                    })
                })
            }
            _ => true,
        }
    }

    /// Whether `element`, at the index `at` of an array literal, can be in a
    /// value of the array type `array`.
    fn element_can_be(&mut self, element: &Expression<'_>, at: usize, array: TypeId) -> bool {
        let slot = match self.ctx.krate.types.get(array) {
            Some(Type::List(item)) => *item,
            Some(Type::Tuple(items)) => match items.get(at) {
                Some(item) => *item,
                None => return true,
            },
            _ => return true,
        };
        let kind = match peel(element, Wrappers::Parens) {
            Expression::NumericLiteral(_) => Some(Type::Float),
            Expression::StringLiteral(_) | Expression::TemplateLiteral(_) => Some(Type::String),
            Expression::BooleanLiteral(_) => Some(Type::Bool),
            other => self.checked_primitive(other.span()),
        };
        match kind {
            Some(kind) => {
                let primitive = self.ctx.krate.types.intern(kind);
                !self.cannot_hold(slot, primitive)
            }
            None => self.literal_can_be(element, slot),
        }
    }

    /// The primitive type the checker gives the expression at `span`, if that is
    /// one. `None` without facts.
    fn checked_primitive(&self, span: Span) -> Option<Type> {
        let facts = self.ts_facts?;
        let id = facts.type_id_at(&self.path, span.start, span.end)?;
        checker_primitive(&facts.types, id)
    }

    /// Whether some value of `value` is of a kind no `slot` is: a number where
    /// only strings or records are held, a list where only a number is. Kinds
    /// alone decide, so `false` says nothing about two records or two lists of
    /// records.
    pub(in crate::lowering) fn cannot_hold(&mut self, slot: TypeId, value: TypeId) -> bool {
        self.cannot_hold_within(slot, value, &mut Vec::new())
    }

    /// [`Self::cannot_hold`] inside the pairs `met`, where a slot and a value are both part
    /// of themselves: what told nothing about a pair tells nothing inside it.
    fn cannot_hold_within(
        &mut self,
        slot: TypeId,
        value: TypeId,
        met: &mut Vec<(TypeId, TypeId)>,
    ) -> bool {
        let slot_base = peel_optional(&self.ctx.krate.types, slot).0;
        let value_base = peel_optional(&self.ctx.krate.types, value).0;
        let types = &self.ctx.krate.types;
        if types.is_part_of_itself(slot_base) && types.is_part_of_itself(value_base) {
            if met.contains(&(slot_base, value_base)) {
                return false;
            }
            met.push((slot_base, value_base));
        }
        let slots = self.flatten_union_member_types(slot_base);
        self.flatten_union_member_types(value_base)
            .into_iter()
            .any(|arm| slots.iter().all(|own| self.is_another_kind(*own, arm, met)))
    }

    /// Whether the single type `value` is a kind of value the single type `slot`
    /// is not ([`Self::cannot_hold`]).
    fn is_another_kind(
        &mut self,
        slot: TypeId,
        value: TypeId,
        met: &mut Vec<(TypeId, TypeId)>,
    ) -> bool {
        let types = &self.ctx.krate.types;
        match (types.get(slot).cloned(), types.get(value).cloned()) {
            (Some(Type::List(held)), Some(Type::List(item))) => {
                self.cannot_hold_within(held, item, met)
            }
            (_, Some(Type::Bool)) => self.is_plain_other_than(slot, |kind| *kind == Type::Bool),
            (_, Some(Type::String)) => self.is_plain_other_than(slot, |kind| *kind == Type::String),
            (_, Some(Type::Int | Type::Float | Type::FixedInt(_))) => self
                .is_plain_other_than(slot, |kind| {
                    matches!(kind, Type::Int | Type::Float | Type::FixedInt(_))
                }),
            (_, Some(Type::List(_))) => self
                .is_plain_other_than(slot, |kind| matches!(kind, Type::List(_) | Type::Tuple(_))),
            _ => false,
        }
    }

    /// Whether every value of `ty` is of one known kind, which `same` does not
    /// answer for. An erased type, a type parameter and a name the program does
    /// not declare may be any kind.
    fn is_plain_other_than(&self, ty: TypeId, same: fn(&Type) -> bool) -> bool {
        let plain = matches!(
            self.ctx.krate.types.get(ty),
            Some(
                Type::Bool
                    | Type::Int
                    | Type::Float
                    | Type::FixedInt(_)
                    | Type::String
                    | Type::List(_)
                    | Type::Tuple(_)
                    | Type::Set(_)
                    | Type::Dict(..)
                    | Type::JsMap(..)
                    | Type::Function(_)
            )
        ) || self.declared_class_type(ty);
        plain && !self.ctx.krate.types.get(ty).is_some_and(same)
    }

    /// Whether `ty` has a member for every property the literal `object`
    /// names. Only a declared type without an index signature can lack one.
    fn declares_all(&mut self, ty: TypeId, object: &ObjectExpression<'_>) -> bool {
        let Some(Type::Class { name, args }) = self.ctx.krate.types.get(ty).cloned() else {
            return true;
        };
        if !self.declared_class_type(ty) || self.interfaces.index_value(name).is_some() {
            return true;
        }
        let records = self.record_ancestors(name, args, Heritage::Declared);
        let members = self.members_of(records);
        object.properties.iter().all(|property| {
            let ObjectPropertyKind::ObjectProperty(property) = property else {
                return true;
            };
            property.key.static_name().is_none_or(|key| {
                let key = static_name_text(key);
                members.iter().any(|member| {
                    source_spelling(&self.ctx.krate, member.name) == Some(key.as_ref())
                })
            })
        })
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

/// Which declared types a type takes its members from.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Heritage {
    /// Those it extends or implements.
    Declared,
    /// Those whose storage its objects have: the classes a class extends.
    Stored,
}

/// A property of a declared type.
struct DeclaredField {
    /// Its name.
    name: Symbol,
    /// Its type, at the type arguments of the record.
    ty: TypeId,
    /// Whether it holds a callable that the type arguments change.
    respelled: bool,
}

/// A member of a declared type.
struct RecordMember {
    /// Its name.
    name: Symbol,
    /// The type of a field or an accessor; `None` for a method.
    ty: Option<TypeId>,
    /// Whether an object of the type may lack it.
    optional: bool,
    /// Whether code answers it: a method or an accessor, not a stored field.
    behavior: bool,
}

impl RecordMember {
    /// The declared field `field`.
    fn field(field: &Field) -> Self {
        Self {
            name: field.name,
            ty: Some(field.ty),
            optional: field.optional,
            behavior: false,
        }
    }

    /// A method named `name`.
    const fn method(name: Symbol) -> Self {
        Self {
            name,
            ty: None,
            optional: false,
            behavior: true,
        }
    }
}

/// The parent a declared type names, with the arguments it gives it.
fn parent_type(parent: &InterfaceHeritage) -> (Symbol, Vec<TypeId>) {
    (parent.parent, parent.args.clone())
}

/// The argument given to each type parameter; one left out stands for itself.
fn type_arguments(params: &[TypeParamDef], args: &[TypeId]) -> HashMap<Symbol, TypeId> {
    params
        .iter()
        .zip(args)
        .map(|(param, arg)| (param.name, *arg))
        .collect()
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
