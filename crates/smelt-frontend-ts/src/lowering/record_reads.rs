//! Reads of a record by a key nothing proves present.
//!
//! Without `noUncheckedIndexedAccess`, TypeScript types `record[key]` as the
//! record's value type, although a missing key reads `undefined`. A hand port
//! looks the key up and holds an `Option<V>`. This module is the one place that
//! decides which reads those are, and what becomes of the absent case:
//!
//! - the read is typed `V | undefined`, whether the record is typed in Rust (a
//!   lookup) or erased (a conversion that keeps `undefined`);
//! - a local bound to it keeps that type, and is remembered
//!   ([`crate::context::RecordReadFacts::absent_locals`]), so each later use sees the absent case
//!   through the ordinary optional rules;
//! - where JavaScript needs an object (`x.name`, `x()`, `[...x]`,
//!   `const { name } = x`), an absent value throws JavaScript's `TypeError`
//!   (`ExprKind::PresentValue`). It is never a default value.
//!
//! What is not such a read: a property the receiver's type declares as required
//! (`Record<"a" | "b", V>` read at `"a"`), and an element of an array, a tuple
//! or a string.

use oxc::ast::ast::{
    Argument, ArrayExpression, ArrayExpressionElement, AssignmentExpression, AssignmentOperator,
    AssignmentTarget, BinaryExpression, BinaryOperator, CallExpression, ComputedMemberExpression,
    Expression, ForOfStatement, Program, StaticMemberExpression, UnaryExpression, UnaryOperator,
};
use oxc::ast_visit::{Visit, walk};
use oxc::span::GetSpan;
use smelt_hir::{
    Absence, AbsentMessage, Body, Expr, ExprKind, FileId, Literal, Span, Type, TypeId,
};
use smelt_ts_model::model::TsObjectType;
use smelt_ts_model::{TsTypeFacts, TsTypeId, TsTypeKind};

use super::ModuleBuilder;
use super::body_arena::BodyArena;
use super::js_text::{js_str_text, number_text};
use super::presence_tested_locals::PresenceTest;
use super::stdlib::present_callee::not_a_function_message;
use super::support::source_spelling;
use crate::context::{ObjectPosition, ObjectUse};

/// What a receiver's source type says about one key.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum KeyPresence {
    /// The type declares the property as required.
    Declared,
    /// The type admits the key without promising its presence.
    MayMiss,
    /// The receiver is not a record, or its type does not say.
    Undetermined,
}

/// Map-key form of `span`.
pub(in crate::lowering) const fn source_span(span: Span) -> (FileId, u32, u32) {
    (span.file, span.start, span.end)
}

impl ModuleBuilder<'_> {
    /// Record every expression of `program` used where JavaScript needs an
    /// object, before any body is lowered.
    pub(in crate::lowering) fn collect_object_positions(&mut self, program: &Program<'_>) {
        let mut collector = ObjectPositions {
            source: &self.source,
            positions: Vec::new(),
        };
        collector.visit_program(program);
        let positions = collector.positions;
        let file = self.file_id;
        self.ctx.record_reads.object_positions.extend(
            positions
                .into_iter()
                .map(|(span, position)| ((file, span.start, span.end), position)),
        );
    }

    /// Whether `local` is bound to a read of a record by a key nothing proves
    /// present.
    pub(in crate::lowering) fn holds_record_lookup(
        &self,
        body: &Body,
        local: smelt_hir::LocalId,
    ) -> bool {
        usize::try_from(local.0)
            .ok()
            .and_then(|index| body.locals.get(index))
            .is_some_and(|decl| {
                self.ctx
                    .record_reads
                    .absent_locals
                    .contains(&source_span(decl.span))
            })
    }

    /// Whether `value` reads a record by a key nothing proves present, or a
    /// local bound to such a read.
    pub(in crate::lowering) fn record_read_may_miss(
        &self,
        body: &Body,
        value: smelt_hir::ExprId,
    ) -> bool {
        let Some(expr) = body.expr_at(value) else {
            return false;
        };
        if self
            .ctx
            .record_reads
            .asserted_present
            .contains(&source_span(expr.span))
            && matches!(self.ctx.krate.types.get(expr.ty), Some(Type::Optional(..)))
        {
            return true;
        }
        match &expr.kind {
            ExprKind::Local(local) => self.holds_record_lookup(body, *local),
            ExprKind::Index { receiver, index }
            | ExprKind::OptionalIndex {
                receiver, index, ..
            } => {
                let key = match body.expr_at(*index).map(|index| &index.kind) {
                    Some(ExprKind::Literal(Literal::String(text))) => Some(text.as_str()),
                    _ => None,
                };
                let key_span = body.expr_at(*index).map(|index| index.span);
                self.record_lookup_may_miss(body, *receiver, key, key_span)
            }
            ExprKind::Field { receiver, field } | ExprKind::OptionalField { receiver, field } => {
                let key = source_spelling(&self.ctx.krate, *field);
                key.is_some() && self.record_lookup_may_miss(body, *receiver, key, None)
            }
            // A conversion that keeps the absent case.
            ExprKind::UnknownCast { value: inner, .. } | ExprKind::TypeAssert { value: inner }
                if matches!(self.ctx.krate.types.get(expr.ty), Some(Type::Optional(..))) =>
            {
                self.record_read_may_miss(body, *inner)
            }
            // `a ?? b` is absent when its last operand is.
            ExprKind::OptionalCoalesce { optional, fallback }
                if matches!(self.ctx.krate.types.get(expr.ty), Some(Type::Optional(..))) =>
            {
                if matches!(
                    body.expr_at(*fallback).map(|fallback| &fallback.kind),
                    Some(ExprKind::Literal(Literal::None | Literal::Undefined))
                ) {
                    self.record_read_may_miss(body, *optional)
                } else {
                    self.record_read_may_miss(body, *fallback)
                }
            }
            // `c ? a : b`, and `a || b` selected by the truthiness of `a`.
            ExprKind::Conditional {
                then_expr,
                else_expr,
                ..
            } if matches!(self.ctx.krate.types.get(expr.ty), Some(Type::Optional(..))) => {
                self.record_read_may_miss(body, *then_expr)
                    || self.record_read_may_miss(body, *else_expr)
            }
            // An operand bound where it is evaluated, in front of the choice.
            ExprKind::Block(block) => body
                .block_at(*block)
                .and_then(|block| block.tail)
                .is_some_and(|tail| self.record_read_may_miss(body, tail)),
            _ => false,
        }
    }

    /// Whether a lookup of `key` (`None` when computed; its expression spans
    /// `key_span`) in `receiver` may find nothing although the source's type
    /// does not say so.
    fn record_lookup_may_miss(
        &self,
        body: &Body,
        receiver: smelt_hir::ExprId,
        key: Option<&str>,
        key_span: Option<Span>,
    ) -> bool {
        let Some(receiver) = body.expr_at(receiver) else {
            return false;
        };
        let present = match self.ctx.krate.types.get(receiver.ty) {
            Some(Type::Optional(inner, _)) => self.ctx.krate.types.get(*inner),
            other => other,
        };
        let presence = || self.source_key_presence(receiver.span, key, key_span);
        match present {
            // A typed record is a lookup. An erased value type already holds
            // `undefined` itself.
            Some(Type::Dict(_, value)) => {
                !matches!(self.ctx.krate.types.get(*value), Some(Type::Unknown))
                    && match presence() {
                        KeyPresence::Declared => false,
                        KeyPresence::MayMiss => true,
                        KeyPresence::Undetermined => {
                            key_span.is_some() || self.sees_an_open_record(body, receiver)
                        }
                    }
            }
            // Only the checker can tell a record from an array here.
            Some(Type::Unknown) => presence() == KeyPresence::MayMiss,
            _ => false,
        }
    }

    /// Whether `receiver` is a class instance or an interface's object seen as the
    /// dictionary of what its index signature describes
    /// ([`Self::keyed_receiver`]): a name read of that is none it declares.
    fn sees_an_open_record(&self, body: &Body, receiver: &Expr) -> bool {
        let ExprKind::TypeAssert { value } = receiver.kind else {
            return false;
        };
        let held = self.optional_receiver_inner_type(Self::expr_ty(body, value));
        matches!(self.ctx.krate.types.get(held), Some(Type::Class { .. }))
    }

    /// What the checker's type of the receiver at `receiver` says about `key`.
    fn source_key_presence(
        &self,
        receiver: Span,
        key: Option<&str>,
        key_span: Option<Span>,
    ) -> KeyPresence {
        let Some(facts) = self.ts_facts else {
            return KeyPresence::Undetermined;
        };
        let Some(receiver) = facts.type_id_at(&self.path, receiver.start, receiver.end) else {
            return KeyPresence::Undetermined;
        };
        let keys = key.map(|name| vec![name.to_owned()]).or_else(|| {
            key_span
                .and_then(|span| facts.type_id_at(&self.path, span.start, span.end))
                .and_then(|id| self.literal_keys(id))
        });
        self.type_key_presence(receiver, keys.as_deref())
    }

    /// The texts the expression at `start..end` can be, when the checker types it as
    /// literals.
    pub(in crate::lowering) fn literal_texts_at(
        &self,
        start: u32,
        end: u32,
    ) -> Option<Vec<String>> {
        self.literal_keys(self.ts_facts?.type_id_at(&self.path, start, end)?)
    }

    /// The keys a key expression of type `id` can be, when they are literals.
    fn literal_keys(&self, id: TsTypeId) -> Option<Vec<String>> {
        let types = &self.ts_facts?.types;
        match &types.get(id)?.kind {
            TsTypeKind::StringLiteral(text) => Some(vec![text.clone()]),
            TsTypeKind::NumberLiteral(number) => Some(vec![number.to_string()]),
            TsTypeKind::EnumMember { value, .. } => self.literal_keys(*value),
            TsTypeKind::Union { members, .. } => {
                let mut keys = Vec::new();
                for member in members {
                    keys.extend(self.literal_keys(*member)?);
                }
                Some(keys)
            }
            _ => None,
        }
    }

    /// What the checker type `id` says about `keys` (`None` when not literal).
    fn type_key_presence(&self, id: TsTypeId, keys: Option<&[String]>) -> KeyPresence {
        let Some(facts) = self.ts_facts else {
            return KeyPresence::Undetermined;
        };
        match facts.types.get(id).map(|ty| &ty.kind) {
            Some(TsTypeKind::Object(object)) => self.object_key_presence(object, keys),
            Some(TsTypeKind::Intersection(members)) => {
                let parts = || {
                    members
                        .iter()
                        .map(|member| self.type_key_presence(*member, keys))
                };
                if parts().any(|part| part == KeyPresence::Declared) {
                    KeyPresence::Declared
                } else if parts().any(|part| part == KeyPresence::MayMiss) {
                    KeyPresence::MayMiss
                } else {
                    KeyPresence::Undetermined
                }
            }
            Some(TsTypeKind::Union { members, .. }) => {
                // Every arm that holds a value must agree it is a record.
                let mut presence = KeyPresence::Undetermined;
                for member in members {
                    if matches!(
                        facts.types.get(*member).map(|ty| &ty.kind),
                        Some(TsTypeKind::Undefined | TsTypeKind::Null | TsTypeKind::Void)
                    ) {
                        continue;
                    }
                    match self.type_key_presence(*member, keys) {
                        KeyPresence::Undetermined => return KeyPresence::Undetermined,
                        KeyPresence::MayMiss => presence = KeyPresence::MayMiss,
                        KeyPresence::Declared if presence == KeyPresence::Undetermined => {
                            presence = KeyPresence::Declared;
                        }
                        KeyPresence::Declared => {}
                    }
                }
                presence
            }
            _ => KeyPresence::Undetermined,
        }
    }

    /// What the expanded object type `object` says about `keys`.
    fn object_key_presence(&self, object: &TsObjectType, keys: Option<&[String]>) -> KeyPresence {
        let types = self.ts_facts.map(|facts| &facts.types);
        // `any` and `unknown` values already hold `undefined`.
        let indexed = object.index_signatures.iter().any(|signature| {
            !matches!(
                types
                    .and_then(|types| types.get(signature.value))
                    .map(|ty| &ty.kind),
                Some(TsTypeKind::Any | TsTypeKind::Unknown)
            )
        });
        let Some(keys) = keys else {
            return if indexed {
                KeyPresence::MayMiss
            } else {
                KeyPresence::Undetermined
            };
        };
        let required = |key: &String| {
            object
                .properties
                .iter()
                .any(|property| property.name == *key && !property.can_be_absent())
        };
        if !keys.is_empty() && keys.iter().all(required) {
            KeyPresence::Declared
        } else if indexed {
            KeyPresence::MayMiss
        } else {
            KeyPresence::Undetermined
        }
    }

    /// Whether `test` of a value of type `ty` that may be absent gives another
    /// answer for the type's Rust default than for `undefined`.
    ///
    /// A type with falsy inhabitants answers a truthiness test through its
    /// default, but not `=== undefined`. A type parameter `T` may be any type, so
    /// its default answers no test. An erased type (`unknown`) already represents
    /// `undefined` itself, and wrapping it in `Option` would only add a second
    /// encoding of absence.
    pub(in crate::lowering) fn test_needs_absence(&self, ty: TypeId, test: PresenceTest) -> bool {
        !self.is_nullishable_type(ty)
            && (self.type_is_always_truthy_object_surface(ty)
                || !matches!(test, PresenceTest::Object | PresenceTest::HandedOver)
                    && matches!(self.ctx.krate.types.get(ty), Some(Type::TypeParam { .. }))
                || matches!(
                    test,
                    PresenceTest::HandedOver | PresenceTest::TestedAndHandedOver
                ) && matches!(
                    self.ctx.krate.types.get(ty),
                    Some(Type::String | Type::Bool)
                )
                || test >= PresenceTest::NullishComparison
                    && matches!(
                        self.ctx.krate.types.get(ty),
                        Some(Type::String | Type::Float | Type::Int | Type::Bool)
                    ))
    }

    /// The test the source puts the value of the expression at `span` to, when
    /// that value may be absent although its type says it is present.
    pub(in crate::lowering) fn presence_test_at(&self, span: Span) -> Option<PresenceTest> {
        self.presence_tests
            .observed
            .get(&(span.start, span.end))
            .copied()
    }

    /// Whether the source tests the optional value it asserts at `span` to be a
    /// `present`, so that the assertion keeps it optional. A test that reads the
    /// value directly takes it as it is; through a local, the local's type
    /// decides ([`Self::test_needs_absence`]).
    pub(in crate::lowering) fn keeps_tested_absence(&self, span: Span, present: TypeId) -> bool {
        self.presence_tests
            .in_place
            .contains(&(span.start, span.end))
            || self
                .presence_test_at(span)
                .is_some_and(|test| self.test_needs_absence(present, test))
    }

    /// `read`, a read of an element of a list, typed `T | undefined` where the
    /// source tests whether there is one. Any other read is returned unchanged.
    pub(in crate::lowering) fn tested_element_read(
        &mut self,
        read: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let Some(expr) = body.expr_at(read) else {
            return read;
        };
        let (span, ty) = (expr.span, expr.ty);
        let ExprKind::Index { receiver, .. } = expr.kind else {
            return read;
        };
        let receiver_ty = Self::expr_ty(body, receiver);
        if !matches!(self.ctx.krate.types.get(receiver_ty), Some(Type::List(_))) {
            return read;
        }
        let Some(test) = self.presence_test_at(span) else {
            return read;
        };
        // A comparison with `undefined` reads the element itself as one that
        // may be missing, where its type is known.
        let compared = test == PresenceTest::NullishComparison
            && !matches!(self.ctx.krate.types.get(ty), Some(Type::TypeParam { .. }));
        if !compared && self.test_needs_absence(ty, test) {
            let widened = smelt_hir::type_normalize::admit_undefined(&mut self.ctx.krate.types, ty);
            if let Some(slot) = body.expr_at_mut(read) {
                slot.ty = widened;
            }
            self.note_asserted_present(read, body);
        }
        read
    }

    /// `read`, a read of a typed record, typed as the lookup it is: `V |
    /// undefined` for a key that may be missing. A key spelled as a property
    /// name (`record.key`) is looked up like a computed one, since a record has
    /// no field to read. Any other read is returned unchanged.
    pub(in crate::lowering) fn record_lookup(
        &mut self,
        read: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let Some(expr) = body.expr_at(read).cloned() else {
            return read;
        };
        let (ExprKind::Index { receiver, .. }
        | ExprKind::Field { receiver, .. }
        | ExprKind::OptionalField { receiver, .. }) = expr.kind
        else {
            return read;
        };
        let receiver_ty = Self::expr_ty(body, receiver);
        let types = &self.ctx.krate.types;
        // `record?.key` looks the key up in the record there is.
        let record_ty = if matches!(expr.kind, ExprKind::OptionalField { .. }) {
            smelt_hir::type_normalize::peel_optional(types, receiver_ty).0
        } else {
            receiver_ty
        };
        let Some(&Type::Dict(key_ty, _)) = types.get(record_ty) else {
            return read;
        };
        if !self.record_read_may_miss(body, read) {
            return read;
        }
        let kind = match expr.kind {
            ExprKind::Field { field, .. } | ExprKind::OptionalField { field, .. } => {
                // The key is the name as the source spells it, not the Rust
                // name it renders as (`fooBar`, never `foo_bar`).
                let Some(key) = source_spelling(&self.ctx.krate, field).map(str::to_owned) else {
                    return read;
                };
                if self.ctx.krate.types.get(key_ty) != Some(&Type::String) {
                    return read;
                }
                let index = body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::String(key)),
                    ty: key_ty,
                    span: expr.span,
                });
                if matches!(expr.kind, ExprKind::OptionalField { .. }) {
                    ExprKind::OptionalIndex {
                        receiver,
                        index,
                        from_end: false,
                    }
                } else {
                    ExprKind::Index { receiver, index }
                }
            }
            kind => kind,
        };
        let ty = smelt_hir::type_normalize::admit_undefined(&mut self.ctx.krate.types, expr.ty);
        if let Some(slot) = body.expr_at_mut(read) {
            slot.kind = kind;
            slot.ty = ty;
        }
        read
    }

    /// The declared value type of the record `read` looks a key up in, when it
    /// is such a read.
    pub(in crate::lowering) fn record_value_type(
        &self,
        read: smelt_hir::ExprId,
        body: &Body,
    ) -> Option<TypeId> {
        let ExprKind::Index { receiver, .. } = body.expr_at(read)?.kind else {
            return None;
        };
        match self.ctx.krate.types.get(Self::expr_ty(body, receiver)) {
            Some(&Type::Dict(_, value_ty)) => Some(value_ty),
            _ => None,
        }
    }

    /// The entry `read` names, as the target of a write: a record stores its
    /// value type, whatever a read of a missing key answers.
    pub(in crate::lowering) fn record_entry_place(
        &self,
        read: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        if let Some(value_ty) = self.record_value_type(read, body)
            && let Some(place) = body.expr_at_mut(read)
        {
            place.ty = value_ty;
        }
        read
    }

    /// `read` as the operand of `read ?? default`: a lookup whose missing key
    /// takes the default is the record's entry, seeded with it (the backend
    /// renders it as one probe, `get(key).unwrap_or(default)`).
    pub(in crate::lowering) fn record_entry_with_default(
        &self,
        read: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let defaulted = self.record_value_type(read, body).is_some_and(|value_ty| {
            !self.is_nullishable_type(value_ty)
                && !matches!(
                    self.ctx.krate.types.get(value_ty),
                    Some(Type::Class { .. } | Type::Tuple(_))
                )
        });
        if defaulted {
            self.record_entry_place(read, body)
        } else {
            read
        }
    }

    /// The current value of the assignment target `target`, which an operator
    /// combines with its other operand: for a record entry, the lookup of it
    /// ([`Self::record_lookup`]); otherwise `target` itself.
    pub(in crate::lowering) fn record_current_value(
        &mut self,
        target: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        if matches!(
            body.expr_at(target).map(|expr| &expr.kind),
            Some(ExprKind::Local(_))
        ) || !self.record_read_may_miss(body, target)
        {
            return target;
        }
        let Some(read) = body.expr_at(target).cloned() else {
            return target;
        };
        let read = body.push_expr(read);
        self.record_lookup(read, body)
    }

    /// Remember that the local declared at `declaration` holds `value`, when
    /// `value` may be absent.
    pub(in crate::lowering) fn record_absent_local(
        &mut self,
        declaration: Span,
        value: smelt_hir::ExprId,
        body: &Body,
    ) {
        if self.record_read_may_miss(body, value) {
            self.note_absent_local(declaration);
        }
    }

    /// Remember that a type assertion gave `value`, which may be absent, a type
    /// that says it is present.
    pub(in crate::lowering) fn note_asserted_present(
        &mut self,
        value: smelt_hir::ExprId,
        body: &Body,
    ) {
        let span = Self::body_expr_span(body, value);
        self.ctx
            .record_reads
            .asserted_present
            .insert(source_span(span));
    }

    /// Remember that the `number` local declared at `declaration` may hold the
    /// number hole.
    pub(in crate::lowering) fn note_hole_local(&mut self, declaration: Span) {
        self.ctx
            .record_reads
            .hole_locals
            .insert(source_span(declaration));
    }

    /// Remember that the local declared at `declaration` takes an item of a list
    /// by a pattern, which may not be there.
    pub(in crate::lowering) fn note_item_local(&mut self, declaration: Span) {
        self.ctx
            .record_reads
            .item_locals
            .insert(source_span(declaration));
    }

    /// `item` for a slot of type `slot` that has no room for an absent one, where
    /// it is a local that takes an item of a list by a pattern: what `xs[i]` is
    /// there, the value its type gives a missing element. A `null` stays one, and
    /// an erased item holds its own absence.
    pub(in crate::lowering) fn item_at_slot(
        &mut self,
        item: smelt_hir::ExprId,
        slot: Option<TypeId>,
        body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        slot.filter(|slot| !self.admits_absent(*slot))?;
        let ExprKind::Local(local) = body.expr_at(item)?.kind else {
            return None;
        };
        let declared = source_span(body.local_at(local)?.span);
        if !self.ctx.record_reads.item_locals.contains(&declared) {
            return None;
        }
        let types = &self.ctx.krate.types;
        let Some(&Type::Optional(ty, _)) = types.get(Self::expr_ty(body, item)) else {
            return None;
        };
        if matches!(types.get(ty), Some(Type::Unknown)) {
            return None;
        }
        let absent = self.ctx.krate.types.intern(Type::UNDEFINED);
        let span = Self::body_expr_span(body, item);
        let fallback = body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::Undefined),
            ty: absent,
            span,
        });
        Some(body.push_expr(Expr {
            kind: ExprKind::OptionalDefault {
                optional: item,
                fallback,
            },
            ty,
            span,
        }))
    }

    /// Remember that the source asserts the type of `value`, where that reads a
    /// list element or a record entry.
    pub(in crate::lowering) fn note_asserted_read(
        &mut self,
        value: smelt_hir::ExprId,
        body: &Body,
    ) {
        let read = Self::under_assertions(value, body);
        if Self::reads_element(read, body) || self.record_read_may_miss(body, read) {
            let span = source_span(Self::body_expr_span(body, read));
            self.ctx.record_reads.asserted_reads.insert(span);
        }
    }

    /// `value` for a slot of type `slot`, the declared type of a parameter, a
    /// result, a field, a property or a list's element.
    ///
    /// JavaScript hands an absent value on. A slot whose type has no room for one
    /// cannot take it, so handing it over is what throws: the `TypeError` names
    /// what the source asserted present. A read nothing asserts keeps the value
    /// its type gives a missing element, and one asserted to be `any` says
    /// nothing about being present.
    pub(in crate::lowering) fn present_at_slot(
        &mut self,
        value: smelt_hir::ExprId,
        slot: Option<TypeId>,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let value = slot
            .filter(|_| self.record_read_may_miss(body, value))
            .and_then(|slot| self.unnarrowed_at_slot(value, slot, body))
            .unwrap_or(value);
        let Some(slot) = slot.filter(|slot| !self.admits_absent(*slot)) else {
            return value;
        };
        if matches!(
            self.ctx.krate.types.get(Self::expr_ty(body, value)),
            Some(Type::Unknown)
        ) {
            return value;
        }
        let read = Self::under_assertions(value, body);
        let span = Self::body_expr_span(body, read);
        let hand_over = ObjectUse::HandOver(self.source_at(span));
        self.check_asserted_present(value, &hand_over, body);
        let asserted_read = self
            .ctx
            .record_reads
            .asserted_reads
            .contains(&source_span(span));
        if asserted_read && Self::reads_element(read, body) {
            self.require_element(value, &hand_over, body);
        }
        if asserted_read && read == value && self.record_read_may_miss(body, value) {
            let lookup = self.record_lookup(value, body);
            return self.checked_present(lookup, &hand_over, body);
        }
        if let Some(item) = self.item_at_slot(value, Some(slot), body) {
            return item;
        }
        let types = &self.ctx.krate.types;
        if let Some(ExprKind::Local(local)) = body.expr_at(value).map(|expr| &expr.kind) {
            let ty = Self::expr_ty(body, value);
            let declaration = usize::try_from(local.0)
                .ok()
                .and_then(|index| body.locals.get(index))
                .map(|decl| source_span(decl.span));
            if matches!(types.get(ty), Some(Type::Float))
                && declaration
                    .is_some_and(|declared| self.ctx.record_reads.hole_locals.contains(&declared))
            {
                return body.push_expr(Expr {
                    kind: ExprKind::PresentValue {
                        value,
                        message: hand_over.message(Absence::Undefined).into(),
                    },
                    ty,
                    span,
                });
            }
            if matches!(types.get(ty), Some(Type::Optional(..))) {
                return self.present_value(value, &hand_over, body);
            }
        }
        if matches!(types.get(slot), Some(Type::Class { .. } | Type::Dict(..))) {
            self.present_value(value, &hand_over, body)
        } else {
            value
        }
    }

    /// The source text at `span`, of this module.
    pub(in crate::lowering) fn source_at(&self, span: Span) -> String {
        let bounds = usize::try_from(span.start)
            .ok()
            .zip(usize::try_from(span.end).ok());
        bounds
            .filter(|_| span.file == self.file_id)
            .and_then(|(start, end)| self.source.get(start..end))
            .unwrap_or("the value")
            .to_owned()
    }

    /// Record that the local declared at `declaration` may hold an absent value
    /// its source type does not admit.
    pub(in crate::lowering) fn note_absent_local(&mut self, declaration: Span) {
        self.ctx
            .record_reads
            .absent_locals
            .insert(source_span(declaration));
    }

    /// `value`, the lowering of the expression at `span`: where the source uses
    /// that expression as an object, a value that may be absent is asserted
    /// present, throwing JavaScript's `TypeError` otherwise.
    pub(in crate::lowering) fn present_at_object_position(
        &self,
        value: smelt_hir::ExprId,
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let Some(object_use) = self.object_position(span) else {
            return value;
        };
        self.check_asserted_present(value, object_use, body);
        self.require_element(value, object_use, body);
        let present = self.present_value(value, object_use, body);
        self.arm_of_present_union(present, object_use, body)
    }

    /// `value` with the absence an assertion (`m.get(k)!`, `xs[i] as T`) or the
    /// type of a list's elements hides, for a use that gives an absent value an
    /// answer of its own. A `number` element carries its absence itself (the
    /// number hole), and one nothing asserts keeps the value its type gives a
    /// missing element, except where the type is a union: that value is one of
    /// the first member, which no test may take it for.
    ///
    /// A read that flow analysis alone narrowed stays marked as such
    /// ([`Body::push_flow_narrowing`]): the check of the narrowed type belongs to
    /// a use that needs the type, and this one may not.
    pub(in crate::lowering) fn absence_kept(
        &mut self,
        value: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let ty = Self::expr_ty(body, value);
        if self.admits_absent(ty) {
            return value;
        }
        let mut read = value;
        let optional = loop {
            let Some(expr) = body.expr_at(read) else {
                return value;
            };
            match expr.kind {
                ExprKind::TypeAssert { value: inner }
                    if self
                        .ctx
                        .record_reads
                        .asserted_present
                        .contains(&source_span(expr.span)) =>
                {
                    if matches!(
                        self.ctx.krate.types.get(Self::expr_ty(body, inner)),
                        Some(Type::Optional(..))
                    ) {
                        break inner;
                    }
                    read = inner;
                }
                ExprKind::TypeAssert { value: inner } => read = inner,
                ExprKind::Index { receiver, .. } => {
                    let asserted = self
                        .ctx
                        .record_reads
                        .asserted_reads
                        .contains(&source_span(expr.span));
                    let types = &self.ctx.krate.types;
                    let hides = match types.get(expr.ty) {
                        // An erased union's missing element is `undefined`.
                        Some(Type::Union(_)) => self.union_arm_has_concrete_storage(expr.ty),
                        Some(Type::Float) => false,
                        _ => asserted,
                    };
                    let of_list = matches!(
                        types.get(Self::expr_ty(body, receiver)),
                        Some(Type::List(_))
                    );
                    if !hides || !of_list || self.admits_absent(expr.ty) {
                        return value;
                    }
                    break self.optionalize_index_receiver(read, body);
                }
                _ => return value,
            }
        };
        let optional_ty = Self::expr_ty(body, optional);
        let (present, undefined, null) =
            smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, optional_ty);
        if self.type_contains_unknown(present) {
            return value;
        }
        if present == ty {
            return optional;
        }
        let by_flow = self.narrowed_by_flow_alone(value, optional, body);
        let ty = smelt_hir::type_normalize::rebuild_optional(
            &mut self.ctx.krate.types,
            ty,
            undefined,
            null,
        );
        let span = Self::body_expr_span(body, value);
        if by_flow {
            return body.push_flow_narrowing(optional, ty, span);
        }
        body.push_expr(Expr {
            kind: ExprKind::TypeAssert { value: optional },
            ty,
            span,
        })
    }

    /// Whether flow analysis alone gives `value` another type than the read it
    /// asserts a type of, ending at `read` or at the read `read` was made from. A
    /// written assertion that only says the value is there (`xs[0]!`) asks for no
    /// type.
    fn narrowed_by_flow_alone(
        &self,
        value: smelt_hir::ExprId,
        read: smelt_hir::ExprId,
        body: &Body,
    ) -> bool {
        let present = |of| {
            smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, Self::expr_ty(body, of))
                .0
        };
        let mut asserted = value;
        let mut by_flow = false;
        while asserted != read
            && let Some(&ExprKind::TypeAssert { value: inner }) =
                body.expr_at(asserted).map(|expr| &expr.kind)
        {
            if body.flow_narrowed(asserted).is_some() {
                by_flow = true;
            } else if present(asserted) != present(inner) {
                return false;
            }
            asserted = inner;
        }
        by_flow
    }

    /// Make `asserted`, an assertion that unwraps an optional, the check of a
    /// value the program goes on to use at its asserted type. A place with a check
    /// or an answer of its own for an absent value does not read it through the
    /// assertion ([`Self::absence_kept`], [`Self::present_at_slot`]).
    pub(in crate::lowering) fn require_asserted(
        &self,
        asserted: smelt_hir::ExprId,
        body: &mut Body,
    ) {
        let Some(expr) = body.expr_at(asserted) else {
            return;
        };
        let ExprKind::TypeAssert { value } = expr.kind else {
            return;
        };
        let types = &self.ctx.krate.types;
        let (present, undefined, _) =
            smelt_hir::type_normalize::peel_optional(types, Self::expr_ty(body, value));
        if present == Self::expr_ty(body, value)
            // A type parameter's own values may be absent ones.
            || self.admits_absent(present)
            || self.admits_absent(expr.ty)
        {
            return;
        }
        let read = Self::under_assertions(value, body);
        let message = ObjectUse::HandOver(self.source_at(Self::body_expr_span(body, read)))
            .message(if undefined {
                Absence::Undefined
            } else {
                Absence::Null
            });
        body.required_elements.insert(asserted.0, message);
    }

    /// What `value` asserts a type of, or `value` itself.
    fn under_assertions(value: smelt_hir::ExprId, body: &Body) -> smelt_hir::ExprId {
        let mut read = value;
        while let Some(ExprKind::TypeAssert { value: inner }) =
            body.expr_at(read).map(|expr| &expr.kind)
        {
            read = *inner;
        }
        read
    }

    /// Whether `value` reads an element, under any assertion.
    pub(in crate::lowering) fn reads_element(value: smelt_hir::ExprId, body: &Body) -> bool {
        body.expr_at(Self::under_assertions(value, body))
            .is_some_and(|expr| matches!(expr.kind, ExprKind::Index { .. }))
    }

    /// Where `value` reads an element of a list, under any assertion, make the
    /// read the check of `object_use`: a list says nothing about which elements
    /// it has. An element type that can hold `undefined` is checked as the
    /// optional or erased value it is.
    fn require_element(&self, value: smelt_hir::ExprId, object_use: &ObjectUse, body: &mut Body) {
        let mut read = Self::under_assertions(value, body);
        // The check of its own `null` is around the read already.
        if let Some(&ExprKind::PresentValue { value: checked, .. }) =
            body.expr_at(read).map(|expr| &expr.kind)
        {
            read = Self::under_assertions(checked, body);
        }
        let Some(expr) = body.expr_at(read) else {
            return;
        };
        let ExprKind::Index { receiver, .. } = expr.kind else {
            return;
        };
        let types = &self.ctx.krate.types;
        // A `(T | null)[]` says which of its elements are `null`, never which
        // ones are missing.
        let (present, undefined, _) = smelt_hir::type_normalize::peel_optional(types, expr.ty);
        if matches!(
            types.get(Self::expr_ty(body, receiver)),
            Some(Type::List(_))
        ) && !undefined
            && !self.admits_absent(present)
        {
            body.required_elements
                .insert(read.0, object_use.message(Absence::Undefined));
        }
    }

    /// Where `value` is an optional a source assertion unwrapped (`x!`, `x as
    /// T`, one inside another), make that unwrapping the check of `object_use`.
    fn check_asserted_present(
        &self,
        value: smelt_hir::ExprId,
        object_use: &ObjectUse,
        body: &mut Body,
    ) {
        let mut asserted = value;
        while let Some(expr) = body.expr_at(asserted) {
            let ExprKind::TypeAssert { value: inner } = expr.kind else {
                return;
            };
            let inner_ty = Self::expr_ty(body, inner);
            let marked = self
                .ctx
                .record_reads
                .asserted_present
                .contains(&source_span(expr.span));
            if !matches!(self.ctx.krate.types.get(inner_ty), Some(Type::Optional(..))) {
                asserted = inner;
                continue;
            }
            if marked && !matches!(self.ctx.krate.types.get(expr.ty), Some(Type::Optional(..))) {
                let asserted_ty = expr.ty;
                let present = self.checked_present(inner, object_use, body);
                let kind = match body.expr_at(present) {
                    Some(check) if check.ty == asserted_ty => check.kind.clone(),
                    _ => ExprKind::TypeAssert { value: present },
                };
                if let Some(assertion) = body.expr_at_mut(asserted) {
                    assertion.kind = kind;
                }
            }
            return;
        }
    }

    /// What the source does with the expression at `span`, when it needs an
    /// object there.
    pub(in crate::lowering) fn object_position(&self, span: Span) -> Option<&ObjectUse> {
        let position = self
            .ctx
            .record_reads
            .object_positions
            .get(&source_span(span))?;
        if position
            .host
            .as_deref()
            .is_some_and(|host| !self.names_host(host, "Object"))
        {
            return None;
        }
        Some(&position.object_use)
    }

    /// `value`, asserted present when it may be absent: the `TypeError` of
    /// `object_use` is thrown otherwise.
    pub(in crate::lowering) fn present_value(
        &self,
        value: smelt_hir::ExprId,
        object_use: &ObjectUse,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        // A cast says nothing about the value: what may be missing is under it.
        // Handed on, it stays unlooked at, as in the source.
        if let Some(held) = body.written_cast(value) {
            let (ty, span) = (
                Self::expr_ty(body, value),
                Self::body_expr_span(body, value),
            );
            if self.admits_absent(ty) || matches!(object_use, ObjectUse::HandOver(_)) {
                return value;
            }
            let present = self.checked_present(held, object_use, body);
            return body.push_written_cast(present, ty, span);
        }
        if self.record_read_may_miss(body, value)
            || self.is_nullish_record(body, value)
            || self.lacks_a_declared_property(body, value)
            || self.holds_an_unchecked_absence(body, value)
            || self.is_untyped_iterable(body, value, object_use)
        {
            self.checked_present(value, object_use, body)
        } else {
            value
        }
    }

    /// Whether `value` is untyped and iterated: read as a list, an `undefined`
    /// would be one of no items.
    fn is_untyped_iterable(
        &self,
        body: &Body,
        value: smelt_hir::ExprId,
        object_use: &ObjectUse,
    ) -> bool {
        matches!(object_use, ObjectUse::Iterate)
            && matches!(
                self.ctx.krate.types.get(Self::expr_ty(body, value)),
                Some(Type::Unknown)
            )
    }

    /// Whether `value` is a record its type tells `null` from `undefined` for.
    /// The source uses one as an object only where no `null` is in sight: a
    /// parameter an unchecked one reaches, or what a generic function or a
    /// callback made of it.
    fn is_nullish_record(&self, body: &Body, value: smelt_hir::ExprId) -> bool {
        let types = &self.ctx.krate.types;
        let (record, undefined, null) =
            smelt_hir::type_normalize::peel_optional(types, Self::expr_ty(body, value));
        undefined && null && matches!(types.get(record), Some(Type::Class { .. } | Type::Dict(..)))
    }

    /// Whether `value` is of a union that can be absent although the program does
    /// not say so (`TsTypeTable::unchecked_absences`).
    pub(in crate::lowering) fn holds_an_unchecked_absence(
        &self,
        body: &Body,
        value: smelt_hir::ExprId,
    ) -> bool {
        self.ctx
            .record_reads
            .unchecked_unions
            .contains(&Self::expr_ty(body, value))
    }

    /// `value`, where it is an arm of a union that can be absent although the
    /// program does not say so, with the union asserted present first: a test
    /// that rules the other arms out (`typeof v === "string"` was false) leaves
    /// the absent value too.
    fn arm_of_present_union(
        &self,
        value: smelt_hir::ExprId,
        object_use: &ObjectUse,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let Some(Expr {
            kind: ExprKind::TypeAssert { value: union },
            ty,
            span,
        }) = body.expr_at(value).cloned()
        else {
            return value;
        };
        if !self.holds_an_unchecked_absence(body, union) || self.admits_absent(ty) {
            return value;
        }
        let present = self.checked_present(union, object_use, body);
        body.push_expr(Expr {
            kind: ExprKind::TypeAssert { value: present },
            ty,
            span,
        })
    }

    /// Whether `value` reads a property the source's type says is there, out of
    /// a record that may lack it: the result of `pick(user, keys)`, whose keys
    /// only the run knows, has the property as an optional one, and so has a
    /// type a value was asserted to that lacks it (`{} as Options`).
    pub(in crate::lowering) fn lacks_a_declared_property(
        &self,
        body: &Body,
        value: smelt_hir::ExprId,
    ) -> bool {
        let Some(expr) = body.expr_at(value) else {
            return false;
        };
        let ExprKind::Field { receiver, field } = &expr.kind else {
            return false;
        };
        if !matches!(self.ctx.krate.types.get(expr.ty), Some(Type::Optional(..))) {
            return false;
        }
        let (Some(facts), Some(name)) = (self.ts_facts, source_spelling(&self.ctx.krate, *field))
        else {
            return false;
        };
        let holder = Self::body_expr_span(body, *receiver);
        let object = facts
            .type_id_at(&self.path, holder.start, holder.end)
            .and_then(|id| facts.types.get(id));
        let object = match object.map(|ty| &ty.kind) {
            Some(TsTypeKind::Object(object)) => object,
            // The members of a declared type are not listed; what the read
            // itself holds says whether the source counts on it.
            Some(TsTypeKind::Named { .. }) => {
                return facts
                    .type_id_at(&self.path, expr.span.start, expr.span.end)
                    .is_some_and(|read| always_present(facts, read));
            }
            _ => return false,
        };
        object.properties.iter().any(|property| {
            property.name == name && !property.optional && always_present(facts, property.ty)
        })
    }

    /// `value` without its absent cases, which throw the `TypeError` of
    /// `object_use` naming the one found. An erased value keeps its type.
    pub(in crate::lowering) fn checked_present(
        &self,
        value: smelt_hir::ExprId,
        object_use: &ObjectUse,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let value_ty = Self::expr_ty(body, value);
        let (ty, undefined, null) =
            smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, value_ty);
        let erased = matches!(self.ctx.krate.types.get(value_ty), Some(Type::Unknown));
        if !undefined && !null && !erased {
            return value;
        }
        let message = match (undefined, null) {
            (true, true) => AbsentMessage {
                message: object_use.message(Absence::Undefined),
                null: Some(object_use.message(Absence::Null)),
                searched: None,
            },
            (false, true) => object_use.message(Absence::Null).into(),
            _ => object_use.message(Absence::Undefined).into(),
        };
        let span = Self::body_expr_span(body, value);
        body.push_expr(Expr {
            kind: ExprKind::PresentValue { value, message },
            ty,
            span,
        })
    }
}

/// Whether no value of checker type `id` is `null` or `undefined`, whatever a
/// type parameter in it stands for.
fn always_present(facts: &TsTypeFacts, id: TsTypeId) -> bool {
    match facts.types.get(id).map(|ty| &ty.kind) {
        Some(TsTypeKind::Union { members, .. }) => {
            members.iter().all(|member| always_present(facts, *member))
        }
        // `T & {}`: one member that is never absent settles it.
        Some(TsTypeKind::Intersection(members)) => {
            members.iter().any(|member| always_present(facts, *member))
        }
        Some(
            TsTypeKind::Any
            | TsTypeKind::Unknown
            | TsTypeKind::Undefined
            | TsTypeKind::Void
            | TsTypeKind::Null
            | TsTypeKind::TypeParameter { .. }
            | TsTypeKind::Deferred(_)
            | TsTypeKind::Truncated,
        )
        | None => false,
        Some(_) => true,
    }
}

/// The `TypeError` of JavaScript's `ToObject` for an absent value.
const TO_OBJECT_ERROR: &str = "Cannot convert undefined or null to object";

/// AST visitor collecting the expressions used where JavaScript needs an object.
struct ObjectPositions<'source> {
    /// The text of the module, as a call's error spells its callee.
    source: &'source str,
    /// Each such expression's span, with what needs it.
    positions: Vec<(oxc::span::Span, ObjectPosition)>,
}

impl ObjectPositions<'_> {
    /// Record `expression` as needing an object, unless it is part of an
    /// optional chain: there an absent link short-circuits the whole chain.
    fn record(&mut self, expression: &Expression<'_>, object_use: ObjectUse) {
        if !continues_optional_chain(expression) {
            let position = ObjectPosition {
                object_use,
                host: None,
            };
            self.positions.push((expression.span(), position));
        }
    }

    /// Record `expression` as iterated.
    fn record_iterated(&mut self, expression: &Expression<'_>) {
        self.record(expression, ObjectUse::Iterate);
    }
}

/// Whether `expression` is a link of a chain with a `?.` before it.
fn continues_optional_chain(expression: &Expression<'_>) -> bool {
    match expression {
        Expression::StaticMemberExpression(member) => {
            member.optional || continues_optional_chain(&member.object)
        }
        Expression::ComputedMemberExpression(member) => {
            member.optional || continues_optional_chain(&member.object)
        }
        Expression::CallExpression(call) => call.optional || continues_optional_chain(&call.callee),
        Expression::TSNonNullExpression(non_null) => continues_optional_chain(&non_null.expression),
        _ => false,
    }
}

/// The key a computed member spells, as Node names it.
fn spelled_key(key: &Expression<'_>) -> Option<String> {
    match key {
        Expression::StringLiteral(key) => Some(js_str_text(key.value).into_owned()),
        Expression::NumericLiteral(key) => Some(number_text(key.value)),
        _ => None,
    }
}

/// The position of the first argument of `callee`, when `callee` is spelled like
/// one of the `Object` functions that convert it to an object, which throws for
/// `undefined`. Its host is the namespace the function must be read from, `None`
/// for a method of `Object.prototype` run through `call`, whatever it is read
/// from.
fn converted_argument(callee: &Expression<'_>) -> Option<ObjectPosition> {
    let Expression::StaticMemberExpression(member) = callee else {
        return None;
    };
    let host = match &member.object {
        Expression::Identifier(namespace) => matches!(
            member.property.name.as_str(),
            "assign"
                | "entries"
                | "getOwnPropertyNames"
                | "getPrototypeOf"
                | "hasOwn"
                | "keys"
                | "values"
        )
        .then(|| Some(namespace.name.to_string()))?,
        Expression::StaticMemberExpression(method) => (member.property.name == "call"
            && matches!(
                method.property.name.as_str(),
                "hasOwnProperty" | "propertyIsEnumerable"
            ))
        .then_some(None)?,
        _ => return None,
    };
    Some(ObjectPosition {
        object_use: ObjectUse::Other(TO_OBJECT_ERROR.to_owned()),
        host,
    })
}

impl<'a> Visit<'a> for ObjectPositions<'_> {
    /// The object of `object.name = value`: an absent one fails the write. (A
    /// compound assignment reads the member first.)
    fn visit_assignment_expression(&mut self, assignment: &AssignmentExpression<'a>) {
        walk::walk_assignment_expression(self, assignment);
        if assignment.operator != AssignmentOperator::Assign {
            return;
        }
        match &assignment.left {
            AssignmentTarget::StaticMemberExpression(member) => self.record(
                &member.object,
                ObjectUse::Write(Some(member.property.name.to_string())),
            ),
            AssignmentTarget::ComputedMemberExpression(member) => self.record(
                &member.object,
                ObjectUse::Write(spelled_key(&member.expression)),
            ),
            _ => {}
        }
    }

    /// The object of `delete object.name`, which converts it to one instead of
    /// reading the member.
    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
        walk::walk_unary_expression(self, unary);
        let object = match &unary.argument {
            _ if unary.operator != UnaryOperator::Delete => return,
            Expression::StaticMemberExpression(member) if !member.optional => &member.object,
            Expression::ComputedMemberExpression(member) if !member.optional => &member.object,
            _ => return,
        };
        self.record(object, ObjectUse::Other(TO_OBJECT_ERROR.to_owned()));
    }

    /// The object of `key in object`.
    fn visit_binary_expression(&mut self, binary: &BinaryExpression<'a>) {
        if binary.operator == BinaryOperator::In {
            self.record(
                &binary.right,
                ObjectUse::Contains(spelled_key(&binary.left)),
            );
        }
        walk::walk_binary_expression(self, binary);
    }

    /// The object of `object.name`.
    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        if !member.optional {
            self.record(
                &member.object,
                ObjectUse::Read(Some(member.property.name.to_string())),
            );
        }
        walk::walk_static_member_expression(self, member);
    }

    /// The object of `object[key]`.
    fn visit_computed_member_expression(&mut self, member: &ComputedMemberExpression<'a>) {
        if !member.optional {
            self.record(
                &member.object,
                ObjectUse::Read(spelled_key(&member.expression)),
            );
        }
        walk::walk_computed_member_expression(self, member);
    }

    /// The callee of `callee()`, and the source of `f(...source)`.
    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if !call.optional {
            self.record(
                &call.callee,
                ObjectUse::Other(not_a_function_message(&call.callee, self.source)),
            );
        }
        if let Some(position) = converted_argument(&call.callee)
            && let Some(source) = call.arguments.first().and_then(Argument::as_expression)
        {
            self.positions.push((source.span(), position));
        }
        for argument in &call.arguments {
            if let Argument::SpreadElement(spread) = argument {
                self.record_iterated(&spread.argument);
            }
        }
        walk::walk_call_expression(self, call);
    }

    /// The source of `[...source]`. (An object spread ignores an absent one.)
    fn visit_array_expression(&mut self, array: &ArrayExpression<'a>) {
        for element in &array.elements {
            if let ArrayExpressionElement::SpreadElement(spread) = element {
                self.record_iterated(&spread.argument);
            }
        }
        walk::walk_array_expression(self, array);
    }

    /// The source of `for (const item of source)`.
    fn visit_for_of_statement(&mut self, statement: &ForOfStatement<'a>) {
        self.record_iterated(&statement.right);
        walk::walk_for_of_statement(self, statement);
    }
}
