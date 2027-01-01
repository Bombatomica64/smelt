//! Object literals: keys, accessors, spreads and the record type a literal takes from
//! its context.

use crate::context::ObjectUse;
use crate::lowering::body_arena::BodyArena;
use crate::lowering::erasure::NotNewErasure;
use crate::lowering::js_text::{js_str_literal, js_str_text, number_text};
use crate::lowering::peel::{Wrappers, peel};
use crate::lowering::{
    Body, Expr, ExprKind, Expression, Field, FunctionType, HashSet, Literal, LogicalOperator,
    ModuleBuilder, ObjectPropertyKind, PropertyKey, PropertyKind, SmeltError, Type,
};
use oxc::span::GetSpan;
use smelt_hir::{AccessorHalf, ErasureReason, RecordMerge};
use std::collections::HashMap;

/// The key under which an accessor marker (`{ __smelt_get: getter }`, the
/// erased form of an object literal's `get`) stores its getter; the runtime's
/// property reads call it (`smelt_resolve_accessor`).
const ACCESSOR_GET: &str = smelt_stdlib::runtime_symbols::markers::SMELT_GET;

/// The key under which an accessor marker stores its setter; the runtime's
/// property writes call it (`smelt_object_put`).
const ACCESSOR_SET: &str = smelt_stdlib::runtime_symbols::markers::SMELT_SETTER;

/// Whether two literal values are the same JavaScript value (`1` and `1.0`
/// are one number).
pub(in crate::lowering) fn literal_values_equal(left: &Literal, right: &Literal) -> bool {
    #[expect(
        clippy::cast_precision_loss,
        clippy::as_conversions,
        reason = "a JavaScript number literal is an f64"
    )]
    let number = |literal: &Literal| match literal {
        Literal::Int(value) => Some(*value as f64),
        Literal::Float(value) => Some(*value),
        _ => None,
    };
    match (number(left), number(right)) {
        // JavaScript `===` on numbers: exact IEEE equality is the semantics.
        (Some(left), Some(right)) => {
            left.total_cmp(&right).is_eq() || (left == 0.0 && right == 0.0)
        }
        _ => left == right,
    }
}

impl ModuleBuilder<'_> {
    /// Lower an object expression.
    pub(in crate::lowering) fn object_expression(
        &mut self,
        object: &oxc::ast::ast::ObjectExpression<'_>,
        body: &mut Body,
        type_hint: Option<smelt_hir::TypeId>,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        // A literal is no absent value: a slot that tells `null` from
        // `undefined` types it as one that admits either.
        let type_hint = type_hint.map(|hint| {
            match smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, hint) {
                (record, true, true) => self
                    .ctx
                    .krate
                    .types
                    .intern(Type::Optional(record, smelt_hir::Absence::Undefined)),
                _ => hint,
            }
        });
        // A literal in a slot of the iterator protocol is that protocol's
        // value: a step `{ value, done }`, or an iterator `{ next, return }`.
        if let Some(value) = self.iterator_protocol_literal(object, type_hint, body)? {
            return Ok(value);
        }
        // An iterable for an array slot (`Iterable<T> | ArrayLike<T>`) is no
        // list: it is built as what it is, then drained into the slot
        // (`iterator_value_at_slot`).
        let type_hint = type_hint.filter(|hint| {
            !matches!(self.ctx.krate.types.get(*hint), Some(Type::List(_)))
                || !self.declares_well_known_symbol_member(object)
        });
        // An array-like in such a slot is the list of its elements.
        let slot = type_hint
            .map(|hint| smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, hint).0);
        if let Some(&Type::List(item)) = slot.and_then(|ty| self.ctx.krate.types.get(ty))
            && Self::writes_a_length(object)
        {
            return self.array_like_literal(object, Some(item), body);
        }
        // A member keyed by a well-known symbol (`[Symbol.iterator]() {..}`)
        // is no entry of a string-keyed map: a `Dict` would store it under a
        // string, and a `for...of` would iterate the map's entries instead of
        // calling it. Without a record type from its context, the literal
        // takes the record the checker types it as (its own struct, the
        // member a field); `None` there leaves the ordinary lowering.
        if type_hint
            .is_none_or(|hint| matches!(self.ctx.krate.types.get(hint), Some(Type::Dict(..))))
            && self.declares_well_known_symbol_member(object)
            && let Some(record) = self.checker_own_record_type(object.span.start, object.span.end)
        {
            return self.object_expression(object, body, Some(record));
        }
        if object
            .properties
            .iter()
            .any(|property| matches!(property, ObjectPropertyKind::SpreadProperty(_)))
        {
            return self.object_expression_with_spread(object, body, type_hint);
        }

        let mut entries = Vec::new();
        // Methods reading their own `this`, bound to the record once it is
        // built (`expr::bound_methods`); their fields hold a placeholder
        // until then.
        let mut bound_methods = Vec::new();
        for property in &object.properties {
            let ObjectPropertyKind::ObjectProperty(object_property) = property else {
                return Err(SmeltError::unsupported(
                    self.span(property.span().start, property.span().end),
                    "object spread properties are not lowered yet",
                ));
            };
            if object_property.kind == PropertyKind::Init
                && let Some((function, field, field_ty)) =
                    self.bound_method_field(object_property, type_hint)
            {
                let key = self.object_property_key_expr(object_property, body)?;
                let placeholder = self.method_placeholder(field_ty, object_property.span, body);
                bound_methods.push(super::bound_methods::DeferredMethod {
                    placeholder,
                    function,
                    span: object_property.span,
                    field,
                    field_ty,
                    half: None,
                    unbound_ty: Some(field_ty),
                });
                entries.push((key, placeholder));
                continue;
            }
            if object_property.kind != PropertyKind::Init
                && let Some((function, field, field_ty)) = self.bound_accessor_field(
                    object_property,
                    type_hint,
                    has_both_accessors(object, object_property),
                )
            {
                let key = self.object_property_key_expr(object_property, body)?;
                let placeholder = self.method_placeholder(field_ty, object_property.span, body);
                let is_getter = object_property.kind == PropertyKind::Get;
                bound_methods.push(super::bound_methods::DeferredMethod {
                    placeholder,
                    function,
                    span: object_property.span,
                    field,
                    field_ty,
                    half: Some(if is_getter {
                        AccessorHalf::Get
                    } else {
                        AccessorHalf::Set
                    }),
                    unbound_ty: is_getter.then_some(field_ty),
                });
                let kind = if is_getter {
                    ACCESSOR_GET
                } else {
                    ACCESSOR_SET
                };
                let marker = self.accessor_marker(body, kind, placeholder, object_property);
                entries.push((key, marker));
                continue;
            }
            entries.extend(self.object_property_entry(object_property, type_hint, body)?);
        }
        let entries = Self::merge_accessor_pairs(entries, body);
        let own_record = self.symbol_member_own_record(object, type_hint, &entries, body);
        let ty = own_record.unwrap_or_else(|| self.object_literal_type(&entries, type_hint, body));
        // A literal for a record type that declares a member under a
        // well-known symbol, built as a map because a value does not have its
        // field's type, would reach the record through a conversion that
        // cannot read that member back (its key is no string) and would hold
        // a placeholder there: refused. A function returning another generator
        // type is no such value: it is assignable through the adapter
        // (`function_value_adapts_generator_to`).
        if let Some(hint) = type_hint
            && hint != ty
            && matches!(self.ctx.krate.types.get(hint), Some(Type::Class { .. }))
            && self.declares_well_known_symbol_member(object)
        {
            return Err(SmeltError::unsupported(
                self.span(object.span.start, object.span.end),
                "an object literal whose `[Symbol.*]` member's value does not have the type its record declares, and no adapter reaches it, is not lowered yet; annotate the value with the member's type",
            ));
        }
        let stored_ty = self.accessor_literal_map_type(ty, &entries, body);
        let mut entries = self.record_literal_accessor_entries(stored_ty, entries, body);
        let bound_to_record = matches!(self.ctx.krate.types.get(stored_ty), Some(Type::Class { .. }))
            && type_hint.is_some_and(|hint| {
                hint == stored_ty
                    || matches!(self.ctx.krate.types.get(hint), Some(Type::Union(arms)) if arms.contains(&stored_ty))
            });
        let bound_methods = if bound_to_record {
            bound_methods
        } else {
            // Built as something other than the hinted record: each method
            // takes the value it would have had, with the receiver its call
            // supplies.
            for method in bound_methods {
                let value = self.function_expression_value(
                    method.function,
                    method.unbound_ty,
                    method.span,
                    body,
                )?;
                for entry in &mut entries {
                    if entry.1 == method.placeholder {
                        entry.1 = value;
                    } else if let Some(ExprKind::AccessorFunction { function, .. }) =
                        body.expr_at_mut(entry.1).map(|expr| &mut expr.kind)
                    {
                        if *function == method.placeholder {
                            *function = value;
                        }
                    } else if Self::is_accessor_marker(body, entry.1)
                        && let Some(ExprKind::DictLit(pairs)) =
                            body.expr_at_mut(entry.1).map(|expr| &mut expr.kind)
                    {
                        for (_, function) in pairs {
                            if *function == method.placeholder {
                                *function = value;
                            }
                        }
                    }
                }
            }
            Vec::new()
        };
        let record = body.push_expr(Expr {
            kind: ExprKind::DictLit(entries),
            ty: stored_ty,
            span: self.span(object.span.start, object.span.end),
        });
        if bound_methods.is_empty() {
            return Ok(self.accessor_literal_at(record, ty, type_hint, body));
        }
        self.self_bound_record(record, stored_ty, bound_methods, object.span, body)
    }

    /// `literal`, an object literal with a getter stored as a map of erased
    /// values, at the map type `declared` its slot has (`Record<string,
    /// number>`), which the emitter reads as a view of it. A literal no slot
    /// types stays the map it is stored as.
    fn accessor_literal_at(
        &self,
        literal: smelt_hir::ExprId,
        declared: smelt_hir::TypeId,
        type_hint: Option<smelt_hir::TypeId>,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let Some((stored, span)) = body.expr_at(literal).map(|expr| (expr.ty, expr.span)) else {
            return literal;
        };
        if stored == declared || self.dict_type_from_hint(type_hint) != Some(declared) {
            return literal;
        }
        body.push_expr(Expr {
            kind: ExprKind::TypeAssert { value: literal },
            ty: declared,
            span,
        })
    }

    /// The entry of one property an object literal writes itself: a value, a
    /// method, or an accessor as its marker. `None` for an accessor whose key
    /// is a computed symbol, which nothing stores.
    fn object_property_entry(
        &mut self,
        object_property: &oxc::ast::ast::ObjectProperty<'_>,
        type_hint: Option<smelt_hir::TypeId>,
        body: &mut Body,
    ) -> Result<Option<(smelt_hir::ExprId, smelt_hir::ExprId)>, SmeltError> {
        if object_property.kind == PropertyKind::Set {
            if self.is_computed_symbol_key(object_property) {
                return Ok(None);
            }
            let key = self.object_property_key_expr(object_property, body)?;
            let Expression::FunctionExpression(function) = &object_property.value else {
                return Err(SmeltError::unsupported(
                    self.span(object_property.span.start, object_property.span.end),
                    "object literal setter without a function body",
                ));
            };
            let setter =
                self.function_expression_value(function, None, object_property.span, body)?;
            let marker = self.accessor_marker(body, ACCESSOR_SET, setter, object_property);
            return Ok(Some((key, marker)));
        }
        if object_property.kind == PropertyKind::Get {
            if self.is_computed_symbol_key(object_property) {
                return Ok(None);
            }
            let key = self.object_property_key_expr(object_property, body)?;
            // Under a contextual record type the getter returns the
            // field's type (`get cachedValue(): T` of `readonly
            // cachedValue: T`), which is what lets the record store it as
            // an accessor of that type; see `Crate::accessor_fields`.
            let unknown_ty = self
                .object_property_value_hint(object_property, type_hint)
                .unwrap_or_else(|| {
                    self.erase_with(ErasureReason::UnmodeledType, "object literal getter")
                });
            let getter = if let Expression::FunctionExpression(function) = &object_property.value {
                let getter_ty = self
                    .ctx
                    .krate
                    .types
                    .intern(Type::Function(FunctionType::new(Vec::new(), unknown_ty)));
                self.function_expression_value(
                    function,
                    Some(getter_ty),
                    object_property.span,
                    body,
                )?
            } else {
                self.object_property_value_expr(object_property, body, Some(unknown_ty))?
            };
            let marker_key_ty = self.ctx.krate.types.intern(Type::String);
            let marker_key = body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::String(ACCESSOR_GET.to_owned())),
                ty: marker_key_ty,
                span: self.span(
                    object_property.key.span().start,
                    object_property.key.span().end,
                ),
            });
            let marker_ty = self
                .ctx
                .krate
                .types
                .intern(Type::Dict(marker_key_ty, unknown_ty));
            let value = body.push_expr(Expr {
                kind: ExprKind::DictLit(vec![(marker_key, getter)]),
                ty: marker_ty,
                span: self.span(object_property.span.start, object_property.span.end),
            });
            return Ok(Some((key, value)));
        }
        // A METHOD SHORTHAND is a function-valued property, and nothing
        // else: `{ f() { .. } }` and `{ f: function () { .. } }` build the
        // same object. Only the iterable-marker spelling was lowered as a
        // real function; every other method became `null`, so a descriptor
        // table's `get() { return 2 }`, an object of callbacks written in
        // shorthand, and `{ toString() { .. } }` all silently lost their
        // body with no diagnostic. Lowering every method through the same
        // function-expression path removes the special case rather than
        // adding one.
        if object_property.method {
            if let Expression::FunctionExpression(function) = &object_property.value {
                let key = self.object_property_key_expr(object_property, body)?;
                // The property's contextual type types the method as it
                // types any other property value: `swap() { .. }` under
                // `Pair<T>` returns `Pair<T>`, not an inferred `unknown`.
                let value_hint = self.object_property_value_hint(object_property, type_hint);
                let value = self.function_expression_value(
                    function,
                    value_hint,
                    object_property.span,
                    body,
                )?;
                return Ok(Some((key, value)));
            }
            let key = self.object_property_key_expr(object_property, body)?;
            let ty = self.erase_with(ErasureReason::UnmodeledType, "object method");
            let value = body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::None),
                ty,
                span: self.span(object_property.span.start, object_property.span.end),
            });
            return Ok(Some((key, value)));
        }
        let key = self.object_property_key_expr(object_property, body)?;
        let value_hint = self.object_property_value_hint(object_property, type_hint);
        let value = self.object_property_value_expr(object_property, body, value_hint)?;
        let value = self.present_in_record(value, value_hint, type_hint, body);
        Ok(Some((key, value)))
    }

    /// `value`, of a property that the record `record` declares of type `slot`, which has
    /// no room for an absent value.
    ///
    /// What the program says is there can still be missing: `JSON.stringify(undefined)`
    /// is no text, and another call may have emptied a field since it was tested. As an
    /// argument does, handing that over throws, and the record is built as itself: its
    /// other fields need no untyped object to travel in.
    fn present_in_record(
        &self,
        value: smelt_hir::ExprId,
        slot: Option<smelt_hir::TypeId>,
        record: Option<smelt_hir::TypeId>,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let Some(slot) = slot.filter(|slot| !self.admits_absent(*slot)) else {
            return value;
        };
        let types = &self.ctx.krate.types;
        let (held, undefined, null) =
            smelt_hir::type_normalize::peel_optional(types, Self::expr_ty(body, value));
        let is_map = record.is_some_and(|hint| {
            let object = smelt_hir::type_normalize::peel_optional(types, hint).0;
            matches!(types.get(object), Some(Type::Dict(..)))
        });
        if is_map || !(undefined || null) || !self.contextual_record_field_assignable(held, slot) {
            return value;
        }
        let source = self.source_at(Self::body_expr_span(body, value));
        self.checked_present(value, &ObjectUse::HandOver(source), body)
    }

    /// Store each getter of an object literal built as record `ty` as the
    /// accessor of its field.
    ///
    /// The getter entry was lowered as the `{ __smelt_get: fn }` marker an
    /// erased object carries. A literal that became a record struct instead
    /// hands the getter closure itself to the field and records the field as
    /// an accessor (`Crate::accessor_fields`), so every read of it calls the
    /// getter, as JavaScript does. Literals that stayed erased objects keep
    /// the marker.
    fn record_literal_accessor_entries(
        &mut self,
        ty: smelt_hir::TypeId,
        entries: Vec<(smelt_hir::ExprId, smelt_hir::ExprId)>,
        body: &mut Body,
    ) -> Vec<(smelt_hir::ExprId, smelt_hir::ExprId)> {
        let Some(Type::Class { name: owner, .. }) = self.ctx.krate.types.get(ty).cloned() else {
            return entries;
        };
        entries
            .into_iter()
            .map(|(key, value)| {
                let Some(getter) = Self::accessor_marker_function(body, value, ACCESSOR_GET) else {
                    return (key, value);
                };
                if let Some(ExprKind::Literal(Literal::String(field_key))) =
                    body.expr_at(key).map(|expr| &expr.kind)
                {
                    let field = self.intern_source_name(&field_key.clone());
                    if !self.ctx.krate.accessor_fields.contains(&(owner, field)) {
                        self.ctx.krate.accessor_fields.push((owner, field));
                    }
                }
                let slot = Self::expr_ty(body, getter);
                (
                    key,
                    self.accessor_function(AccessorHalf::Get, getter, slot, body),
                )
            })
            .collect()
    }

    /// The type of an object literal with a getter that is built as a map,
    /// not a record struct: a map of erased values.
    ///
    /// A getter is stored as the accessor marker `{ __smelt_get: fn }`, which
    /// a property read of an erased object calls (`smelt_record_property`,
    /// with the object as the getter's `this`). That only happens when the
    /// map's values are erased: [`Self::object_literal_type`] joins the value
    /// types, so a literal whose only values are getters became a map of
    /// marker maps, `Dict<String, Dict<String, T>>`, and `a.x` read the
    /// marker itself (`{}`) instead of running the getter. A literal that
    /// takes a record struct stores its getters as accessor fields instead
    /// ([`Self::record_literal_accessor_entries`]). One whose slot declares a
    /// map type is read at that type ([`Self::accessor_literal_at`]).
    fn accessor_literal_map_type(
        &mut self,
        ty: smelt_hir::TypeId,
        entries: &[(smelt_hir::ExprId, smelt_hir::ExprId)],
        body: &mut Body,
    ) -> smelt_hir::TypeId {
        let Some(Type::Dict(key_ty, _)) = self.ctx.krate.types.get(ty).cloned() else {
            return ty;
        };
        let markers: Vec<_> = entries
            .iter()
            .map(|(_, value)| *value)
            .filter(|value| Self::is_accessor_marker(body, *value))
            .collect();
        if markers.is_empty() {
            return ty;
        }
        let value_ty = self.erase_with(ErasureReason::UnmodeledType, "object literal getter");
        // A marker holds a function, whatever the property's type.
        let text = self.ctx.krate.types.intern(Type::String);
        let marker_ty = self.ctx.krate.types.intern(Type::Dict(text, value_ty));
        for marker in markers {
            if let Some(expr) = body.expr_at_mut(marker) {
                expr.ty = marker_ty;
            }
        }
        self.ctx.krate.types.intern(Type::Dict(key_ty, value_ty))
    }

    /// The accessor key of `key`, when it is one of the accessor marker's keys
    /// (`__smelt_get`, `__smelt_setter`).
    fn accessor_key(body: &Body, key: smelt_hir::ExprId) -> Option<&str> {
        match body.expr_at(key).map(|expr| &expr.kind) {
            Some(ExprKind::Literal(Literal::String(text)))
                if text == ACCESSOR_GET || text == ACCESSOR_SET =>
            {
                Some(text.as_str())
            }
            _ => None,
        }
    }

    /// The pairs of `value` when it is an accessor marker: a map literal of
    /// one getter (`__smelt_get`), one setter (`__smelt_setter`) or both.
    pub(in crate::lowering) fn accessor_marker_pairs(
        body: &Body,
        value: smelt_hir::ExprId,
    ) -> Option<&[(smelt_hir::ExprId, smelt_hir::ExprId)]> {
        let Some(ExprKind::DictLit(pairs)) = body.expr_at(value).map(|expr| &expr.kind) else {
            return None;
        };
        (matches!(pairs.len(), 1 | 2)
            && pairs
                .iter()
                .all(|(key, _)| Self::accessor_key(body, *key).is_some()))
        .then_some(pairs.as_slice())
    }

    /// Whether `value` is an accessor marker.
    fn is_accessor_marker(body: &Body, value: smelt_hir::ExprId) -> bool {
        Self::accessor_marker_pairs(body, value).is_some()
    }

    /// The function an accessor marker wraps under `marker`
    /// (`__smelt_get` or `__smelt_setter`).
    fn accessor_marker_function(
        body: &Body,
        value: smelt_hir::ExprId,
        marker: &str,
    ) -> Option<smelt_hir::ExprId> {
        Self::accessor_marker_pairs(body, value)?
            .iter()
            .find(|(key, _)| Self::accessor_key(body, *key) == Some(marker))
            .map(|(_, function)| *function)
    }

    /// Whether `function` is the placeholder of a function bound to its record
    /// (`expr::bound_methods`).
    fn is_method_placeholder(body: &Body, function: smelt_hir::ExprId) -> bool {
        matches!(
            body.expr_at(function).map(|expr| &expr.kind),
            Some(ExprKind::MethodPlaceholder)
        )
    }

    /// The accessor marker `{ <marker>: function }` of one `get` or `set`
    /// property, typed as an erased map: the marker only ever lives in an
    /// erased object, or is unwrapped into a record's accessor field.
    fn accessor_marker(
        &mut self,
        body: &mut Body,
        marker: &str,
        function: smelt_hir::ExprId,
        object_property: &oxc::ast::ast::ObjectProperty<'_>,
    ) -> smelt_hir::ExprId {
        let key_ty = self.ctx.krate.types.intern(Type::String);
        let marker_key = body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::String(marker.to_owned())),
            ty: key_ty,
            span: self.span(
                object_property.key.span().start,
                object_property.key.span().end,
            ),
        });
        let value_ty = self.erase_with(ErasureReason::UnmodeledType, "object literal accessor");
        let ty = self.ctx.krate.types.intern(Type::Dict(key_ty, value_ty));
        body.push_expr(Expr {
            kind: ExprKind::DictLit(vec![(marker_key, function)]),
            ty,
            span: self.span(object_property.span.start, object_property.span.end),
        })
    }

    /// Merge a `get` and a `set` of the same key into one accessor marker, as
    /// JavaScript defines one accessor property with both functions.
    ///
    /// A later definition of a key replaces an earlier one, so only an
    /// accessor that directly pairs with the previous accessor of its key
    /// (a getter with a setter) merges; any other repeat keeps both entries,
    /// and the map literal's later entry wins as before.
    fn merge_accessor_pairs(
        entries: Vec<(smelt_hir::ExprId, smelt_hir::ExprId)>,
        body: &mut Body,
    ) -> Vec<(smelt_hir::ExprId, smelt_hir::ExprId)> {
        let key_text = |exprs: &Body, key: smelt_hir::ExprId| match exprs
            .expr_at(key)
            .map(|expr| &expr.kind)
        {
            Some(ExprKind::Literal(Literal::String(text))) => Some(text.clone()),
            _ => None,
        };
        let mut merged: Vec<(smelt_hir::ExprId, smelt_hir::ExprId)> = Vec::new();
        // The last entry of `merged` with each literal key: a scan of `merged`
        // per property made a literal of n properties quadratic (#571).
        // Entries are only ever appended, so the latest index is the last one.
        let mut latest: HashMap<String, usize> = HashMap::new();
        for (key, value) in entries {
            let Some(text) = key_text(body, key) else {
                merged.push((key, value));
                continue;
            };
            let previous = latest.get(&text).copied();
            let pair = previous.and_then(|index| {
                let earlier = merged.get(index)?.1;
                let earlier_pairs = Self::accessor_marker_pairs(body, earlier)?;
                let later_pairs = Self::accessor_marker_pairs(body, value)?;
                let ([(earlier_key, _)], [later]) = (earlier_pairs, later_pairs) else {
                    return None;
                };
                (Self::accessor_key(body, *earlier_key) != Self::accessor_key(body, later.0))
                    .then_some((index, *later))
            });
            if let Some((earlier, later)) =
                pair.and_then(|(index, later)| Some((merged.get(index)?.1, later)))
            {
                if let Some(ExprKind::DictLit(pairs)) =
                    body.expr_at_mut(earlier).map(|expr| &mut expr.kind)
                {
                    pairs.push(later);
                }
            } else {
                latest.insert(text, merged.len());
                merged.push((key, value));
            }
        }
        merged
    }

    /// Lower an object expression that uses JavaScript spread properties.
    ///
    /// The spread order is preserved by lowering each contiguous explicit
    /// property run into a dictionary literal and combining those chunks with
    /// spread sources through the ordered `DictAssign` operation.
    pub(in crate::lowering) fn object_expression_with_spread(
        &mut self,
        object: &oxc::ast::ast::ObjectExpression<'_>,
        body: &mut Body,
        type_hint: Option<smelt_hir::TypeId>,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        // At a record type the spread builds the struct itself; see
        // `lowering::typed_spread`.
        if let Some(record) = self.typed_record_spread(object, body, type_hint)? {
            return Ok(record);
        }
        // A map type has no place for a getter: the literal is built as the
        // map of erased values that has, and read at the declared type.
        if let Some(declared) = self.dict_type_from_hint(type_hint)
            && let Some(Type::Dict(key_ty, value_ty)) = self.ctx.krate.types.get(declared).cloned()
            && !matches!(self.ctx.krate.types.get(value_ty), Some(Type::Unknown))
            && object.properties.iter().any(|property| {
                matches!(property, ObjectPropertyKind::ObjectProperty(own)
                    if own.kind != PropertyKind::Init)
            })
        {
            let erased = self.erase_with(ErasureReason::UnmodeledType, "object literal getter");
            let stored = self.ctx.krate.types.intern(Type::Dict(key_ty, erased));
            let literal = self.object_expression_with_spread(object, body, Some(stored))?;
            return Ok(self.accessor_literal_at(literal, declared, type_hint, body));
        }
        let mut record_ty = self.dict_type_from_hint(type_hint).or_else(|| {
            let slot = self.optional_receiver_inner_type(type_hint?);
            self.whole_dictionary(slot)
        });
        // Without a contextual record type the result's type is the join of
        // ALL its pieces, not the first piece's: `{ path: '/', ...opt, secure:
        // true }` has string AND boolean values. Pieces that disagree make the
        // literal the erased record, exactly as a plain heterogeneous literal
        // is (`object_literal_type`). `chunks` are the explicit-property runs
        // that then need re-typing.
        let hinted = record_ty.is_some();
        let mut heterogeneous = false;
        // Whether a source's values are of no known type (`{ z: 1, ...given }`
        // of an `any`): the literal holds them as they are.
        let mut holds_untyped = false;
        let mut chunks: Vec<smelt_hir::ExprId> = Vec::new();
        let mut sources = Vec::new();
        // Which of `sources` are the literal's own properties.
        let mut own = Vec::new();
        // The type of each spread source, with the properties written after it.
        let mut spread_types: Vec<(smelt_hir::TypeId, &[ObjectPropertyKind<'_>])> = Vec::new();
        let mut pending_entries = Vec::new();
        let mut erased_spread_requires_unknown_record = false;

        for (position, property) in object.properties.iter().enumerate() {
            match property {
                ObjectPropertyKind::ObjectProperty(object_property) => {
                    // An accessor is stored in a record of erased values, as
                    // in a literal without a spread; the pieces before it say
                    // nothing about its type.
                    let erases = !hinted && object_property.kind != PropertyKind::Init;
                    heterogeneous |= erases;
                    let hint = record_ty.filter(|_| !erases);
                    pending_entries.extend(self.object_property_entry(
                        object_property,
                        hint,
                        body,
                    )?);
                }
                ObjectPropertyKind::SpreadProperty(spread) => {
                    self.flush_object_spread_entries(
                        &mut pending_entries,
                        &mut sources,
                        &mut own,
                        &mut record_ty,
                        &mut erased_spread_requires_unknown_record,
                        body,
                        object.span,
                    );
                    if !hinted {
                        self.note_spread_chunk_join(
                            &sources,
                            &mut chunks,
                            record_ty,
                            &mut heterogeneous,
                            body,
                        );
                    }
                    if let Some(source) = self.conditional_object_spread_source(
                        &spread.argument,
                        record_ty,
                        body,
                        spread.span,
                    )? {
                        let source_ty = Self::expr_ty(body, source);
                        if record_ty.is_none()
                            && !erased_spread_requires_unknown_record
                            && matches!(self.ctx.krate.types.get(source_ty), Some(Type::Dict(_, _)))
                        {
                            record_ty = Some(source_ty);
                        }
                        sources.push(source);
                        continue;
                    }
                    let mut source = self.expression_with_hint(
                        &spread.argument,
                        body,
                        if hinted { record_ty } else { None },
                    )?;
                    if let Some(items) = self.list_as_record(source, body) {
                        source = items;
                    }
                    // Which arm a union holds, and so what it has to copy, its value says.
                    let held = smelt_hir::type_normalize::peel_optional(
                        &self.ctx.krate.types,
                        Self::expr_ty(body, source),
                    )
                    .0;
                    if matches!(self.ctx.krate.types.get(held), Some(Type::Union(_))) {
                        let ty = self.erase_with(ErasureReason::DynamicOperator, "object spread");
                        source = body.push_expr(Expr {
                            kind: ExprKind::TypeAssert { value: source },
                            ty,
                            span: self.span(spread.span.start, spread.span.end),
                        });
                    }
                    let source_ty = Self::expr_ty(body, source);
                    spread_types.push((
                        source_ty,
                        object.properties.get(position..).unwrap_or_default(),
                    ));
                    // Unhinted: a record source whose value type differs from
                    // the pieces so far joins them into the erased record
                    // rather than being judged against the first piece.
                    let source_record = match self.ctx.krate.types.get(source_ty) {
                        Some(Type::Optional(inner, _)) => *inner,
                        _ => source_ty,
                    };
                    let joins_erased = !hinted
                        && record_ty.is_some_and(|record| record != source_record)
                        && matches!(
                            self.ctx.krate.types.get(source_record),
                            Some(Type::Dict(_, _))
                        );
                    if joins_erased {
                        heterogeneous = true;
                    }
                    // A source that erases to `{}`, or one the record cannot
                    // accept, contributes an empty record of the result type.
                    if self.object_spread_source_erases_to_empty(source_ty)
                        || (!joins_erased
                            && self
                                .accept_object_spread_source(source_ty, spread.span)
                                .is_err())
                    {
                        let ty = record_ty.unwrap_or_else(|| {
                            let key_ty = self.ctx.krate.types.intern(Type::String);
                            let value_ty =
                                self.erase_with(ErasureReason::DynamicOperator, "object spread");
                            self.ctx.krate.types.intern(Type::Dict(key_ty, value_ty))
                        });
                        source = body.push_expr(Expr {
                            kind: ExprKind::DictLit(Vec::new()),
                            ty,
                            span: self.span(spread.span.start, spread.span.end),
                        });
                    }
                    let final_source_ty = Self::expr_ty(body, source);
                    // An EARLIER erased source (`...route` of an erased
                    // object) already carries heterogeneous values; adopting a
                    // later homogeneous source's `Dict<String, f64>` would
                    // coerce the earlier `path: string` to `NaN`.
                    if record_ty.is_none()
                        && !erased_spread_requires_unknown_record
                        && matches!(
                            self.ctx.krate.types.get(final_source_ty),
                            Some(Type::Dict(_, _))
                        )
                    {
                        record_ty = Some(final_source_ty);
                    } else if self.object_spread_source_needs_unknown_record(final_source_ty) {
                        holds_untyped |= !hinted && self.is_untyped_object(final_source_ty);
                        erased_spread_requires_unknown_record = true;
                        source = self.inspected_value(body, source);
                    }
                    sources.push(source);
                }
            }
        }
        self.flush_object_spread_entries(
            &mut pending_entries,
            &mut sources,
            &mut own,
            &mut record_ty,
            &mut erased_spread_requires_unknown_record,
            body,
            object.span,
        );
        if !hinted {
            self.note_spread_chunk_join(&sources, &mut chunks, record_ty, &mut heterogeneous, body);
        }
        // An object of a declared type joins with each property it stores.
        if !hinted
            && !heterogeneous
            && let Some(&Type::Dict(_, value_ty)) =
                record_ty.and_then(|record| self.ctx.krate.types.get(record))
        {
            heterogeneous = spread_types.iter().any(|(source_ty, later)| {
                let replaced = later
                    .iter()
                    .filter_map(|property| match property {
                        ObjectPropertyKind::ObjectProperty(written) => {
                            Some(written.key.static_name()?.into_cow_str()?.into_owned())
                        }
                        ObjectPropertyKind::SpreadProperty(_) => None,
                    })
                    .collect::<Vec<_>>();
                self.stores_other_than(*source_ty, value_ty, &replaced)
            });
        }
        let key_ty = self.ctx.krate.types.intern(Type::String);
        if heterogeneous || holds_untyped {
            let fallback_value_ty = if heterogeneous {
                self.erase_with(
                    ErasureReason::DynamicOperator,
                    "heterogeneous object spread",
                )
            } else {
                // not a new erasure: the spread source is already erased
                self.unknown_type(NotNewErasure::ErasedUpstream)
            };
            let erased = self
                .ctx
                .krate
                .types
                .intern(Type::Dict(key_ty, fallback_value_ty));
            for chunk in &chunks {
                if let Some(expr) = body.expr_at_mut(*chunk) {
                    expr.ty = erased;
                }
            }
            record_ty = Some(erased);
        }
        let record_ty = record_ty.unwrap_or_else(|| {
            let fallback_value_ty =
                self.erase_with(ErasureReason::DynamicOperator, "object spread");
            self.ctx
                .krate
                .types
                .intern(Type::Dict(key_ty, fallback_value_ty))
        });
        let target = body.push_expr(Expr {
            kind: ExprKind::DictLit(Vec::new()),
            ty: record_ty,
            span: self.span(object.span.start, object.span.start),
        });
        Ok(body.push_expr(Expr {
            kind: ExprKind::DictAssign {
                target,
                sources,
                merge: RecordMerge::Literal { own },
            },
            ty: record_ty,
            span: self.span(object.span.start, object.span.end),
        }))
    }

    /// The own properties of the list or tuple `source`, a record of its items
    /// by their indexes (`{ ...items }`, `const { ...copy } = items`), or `None`
    /// for a value of another type.
    pub(in crate::lowering) fn list_as_record(
        &mut self,
        source: smelt_hir::ExprId,
        body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        let span = Self::body_expr_span(body, source);
        let (items, value_ty) = match self.ctx.krate.types.get(Self::expr_ty(body, source))? {
            Type::List(item) => (source, *item),
            Type::Tuple(positions) => {
                let positions = positions.clone();
                let item = self.union_with_lists_kept(&positions);
                let list = body.push_expr(Expr {
                    kind: ExprKind::TypeAssert { value: source },
                    ty: self.ctx.krate.types.intern(Type::List(item)),
                    span,
                });
                (list, item)
            }
            _ => return None,
        };
        let key_ty = self.ctx.krate.types.intern(Type::String);
        let ty = self.ctx.krate.types.intern(Type::Dict(key_ty, value_ty));
        let target = body.push_expr(Expr {
            kind: ExprKind::DictLit(Vec::new()),
            ty,
            span,
        });
        Some(body.push_expr(Expr {
            kind: ExprKind::DictAssign {
                target,
                sources: vec![items],
                merge: RecordMerge::Literal { own: Vec::new() },
            },
            ty,
            span,
        }))
    }

    /// Lower `...(condition && { ... })` object spread sources to conditional records.
    ///
    /// JavaScript object spread treats falsey primitives as empty sources. The
    /// HIR spread operation expects object-like sources, so this helper keeps the
    /// object branch typed as a record and supplies an empty record for the
    /// false branch instead of exposing the boolean result of `&&`.
    pub(in crate::lowering) fn conditional_object_spread_source(
        &mut self,
        argument: &Expression<'_>,
        record_ty: Option<smelt_hir::TypeId>,
        body: &mut Body,
        span: oxc::span::Span,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let argument = peel(argument, Wrappers::Transparent);
        let Expression::LogicalExpression(logical) = argument else {
            return Ok(None);
        };
        if logical.operator != LogicalOperator::And
            || !matches!(&logical.right, Expression::ObjectExpression(_))
        {
            return Ok(None);
        }
        let cond = self.expression(&logical.left, body)?;
        let rhs_narrowing = self.guard_narrowing(&logical.left, body);
        let then_expr = self.with_narrowing(rhs_narrowing, |this| {
            this.expression_with_hint(&logical.right, body, record_ty)
        })?;
        let source_ty = Self::expr_ty(body, then_expr);
        self.accept_object_spread_source(source_ty, span)?;
        let else_expr = body.push_expr(Expr {
            kind: ExprKind::DictLit(Vec::new()),
            ty: source_ty,
            span: self.span(span.start, span.start),
        });
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::Conditional {
                cond,
                then_expr,
                else_expr,
            },
            ty: source_ty,
            span: self.span(span.start, span.end),
        })))
    }

    /// Resolve a contextual field type for an object-literal property value.
    pub(in crate::lowering) fn object_property_value_hint(
        &mut self,
        property: &oxc::ast::ast::ObjectProperty<'_>,
        object_hint: Option<smelt_hir::TypeId>,
    ) -> Option<smelt_hir::TypeId> {
        // A literal is never the absent value of an optional slot: a getter
        // hinted `number | undefined` for a `number` field fits no record.
        let hint = self.optional_receiver_inner_type(object_hint?);
        if let Some(Type::Dict(_, value_ty)) = self.ctx.krate.types.get(hint) {
            return self.unambiguous_property_hint(*value_ty);
        }
        // A computed key that names one fixed member (`[Symbol.iterator]`, a
        // foldable const) is that member's, resolved as the key itself is
        // (`object_property_key_expr`), so a declaration and a literal name the
        // same member and the value takes its contextual type.
        let field = match &property.key {
            PropertyKey::StaticIdentifier(identifier) if !property.computed => {
                self.intern_source_name(identifier.name.as_str())
            }
            PropertyKey::StringLiteral(literal) => {
                self.intern_source_name(&js_str_text(literal.value))
            }
            key if property.computed => match self.resolve_static_computed_key_name(key)? {
                (symbol_key, true) => self.intern_symbol_key(&symbol_key),
                (name, false) => self.intern_source_name(&name),
            },
            _ => return None,
        };
        // A miss records an erasure for the absent member (and may still
        // answer the erased type). For a computed key the lookup is only a
        // probe (a symbol the hint does not declare): a miss gives no hint,
        // and nothing it recorded stays.
        let records_before = self.ctx.krate.erasures.len();
        let field_ty = self.class_field_type(hint, field);
        if property.computed && self.ctx.krate.erasures.len() > records_before {
            self.ctx.krate.erasures.truncate(records_before);
            return None;
        }
        let field_ty = field_ty.ok()?;
        // A union with an arm that is erased, or that lacks the property, says
        // nothing of it: the property has its own type.
        let types = &self.ctx.krate.types;
        let erased = |ty: smelt_hir::TypeId| types.get(ty) == Some(&Type::Unknown);
        let answers_erased = erased(field_ty)
            || matches!(types.get(field_ty), Some(Type::Union(arms)) if arms.iter().any(|arm| erased(*arm)));
        if answers_erased && matches!(types.get(hint), Some(Type::Union(_))) {
            self.ctx.krate.erasures.truncate(records_before);
            return None;
        }
        // A nested object literal gets the field's type as its own hint, class
        // and optional-class fields included, so
        // `Outer { inner: Some(Config { count: Some(7.0) }) }` is built directly
        // rather than through the erased `SmeltRecord` reconstruction.
        // `contextual_record_literal_type` already unwraps `Optional` and declines
        // any literal it cannot construct, so the decision stays where it belongs.
        self.unambiguous_property_hint(field_ty)
    }

    /// `hint` as a property value's contextual type, or `None` when it names
    /// more than one function signature.
    ///
    /// A record type lowered to a `Dict` joins every field's type into one
    /// value union, so `{ handler?: (c: Ctx) => unknown; rewrite?: (r: Req) =>
    /// Req }` hints each value with BOTH signatures. Such a union cannot say
    /// which one a function-valued property has: the first function arm used
    /// to win, typing `rewrite: (req) => req` as `(Ctx) => Ctx` (Hono's
    /// `mount(app, { replaceRequest: (req) => req })` then rewrote every
    /// request to `about:blank`). Without the hint the value types itself, its
    /// arrow parameters through the checker, as with no record hint at all.
    fn unambiguous_property_hint(&self, hint: smelt_hir::TypeId) -> Option<smelt_hir::TypeId> {
        (self.function_arm_count(hint) <= 1).then_some(hint)
    }

    /// How many function types `ty` admits, through nested unions and
    /// optionals (see `unambiguous_property_hint`).
    fn function_arm_count(&self, ty: smelt_hir::TypeId) -> usize {
        match self.ctx.krate.types.get(ty) {
            Some(Type::Function(_)) => 1,
            Some(Type::Optional(inner, _)) => self.function_arm_count(*inner),
            Some(Type::Union(members)) => members
                .iter()
                .map(|member| self.function_arm_count(*member))
                .sum(),
            _ => 0,
        }
    }

    /// Lower an object property value.
    ///
    /// A `function` value is always a function the property holds:
    /// `{ k: function () { return v; } }` makes `o.k` a function and `o.k()`
    /// the call, exactly like the method shorthand `{ k() { return v; } }`.
    /// Only a `get` accessor runs on the read, and that is a separate property
    /// kind lowered by the object-literal caller.
    pub(in crate::lowering) fn object_property_value_expr(
        &mut self,
        property: &oxc::ast::ast::ObjectProperty<'_>,
        body: &mut Body,
        type_hint: Option<smelt_hir::TypeId>,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        if let Expression::FunctionExpression(function) = &property.value {
            return self.function_expression_value(function, type_hint, property.span, body);
        }
        self.property_at_slot(&property.value, body, type_hint)
    }

    /// Lower an object property key to a dictionary key expression.
    pub(in crate::lowering) fn object_property_key_expr(
        &mut self,
        object_property: &oxc::ast::ast::ObjectProperty<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        if object_property.computed {
            if let PropertyKey::StringLiteral(literal) = &object_property.key {
                let ty = self.ctx.krate.types.intern(Type::String);
                return Ok(body.push_expr(Expr {
                    kind: ExprKind::Literal(js_str_literal(literal.value)),
                    ty,
                    span: self.span(
                        object_property.key.span().start,
                        object_property.key.span().end,
                    ),
                }));
            }
            // A computed key that names a STABLE SYMBOL (`[Symbol.toStringTag]`,
            // `[Symbol.for('k')]`, a const aliasing either) names one fixed
            // member, so the literal declares that member's storage key instead
            // of taking the dynamic-key path — the same resolution the interface
            // and class declaration sides use, so a declaration and a literal
            // cannot disagree about which member a symbol key names. The symbol's
            // VALUE spelling is a separate thing (see `symbol_static_member`); the
            // shared well-known table relates the two.
            if let Some((key_text, true)) =
                self.resolve_static_computed_key_name(&object_property.key)
            {
                let ty = self.ctx.krate.types.intern(Type::String);
                return Ok(body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::String(key_text)),
                    ty,
                    span: self.span(
                        object_property.key.span().start,
                        object_property.key.span().end,
                    ),
                }));
            }
            return self.property_key_index_expression(&object_property.key, body);
        }

        // A string key keeps a lone surrogate's code units, as a string literal does.
        if let PropertyKey::StringLiteral(lit) = &object_property.key {
            let key_ty = self.ctx.krate.types.intern(Type::String);
            return Ok(body.push_expr(Expr {
                kind: ExprKind::Literal(js_str_literal(lit.value)),
                ty: key_ty,
                span: self.span(
                    object_property.key.span().start,
                    object_property.key.span().end,
                ),
            }));
        }
        let key_text = match &object_property.key {
            PropertyKey::StaticIdentifier(ident) => ident.name.as_str().to_owned(),
            PropertyKey::NumericLiteral(lit) => number_text(lit.value),
            _ => {
                return Err(SmeltError::unsupported(
                    self.span(
                        object_property.key.span().start,
                        object_property.key.span().end,
                    ),
                    "object literal keys must be static string keys or computed expressions",
                ));
            }
        };
        let key_ty = self.ctx.krate.types.intern(Type::String);
        Ok(body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::String(key_text)),
            ty: key_ty,
            span: self.span(
                object_property.key.span().start,
                object_property.key.span().end,
            ),
        }))
    }

    /// Whether `object` declares a member under a well-known symbol key
    /// (`[Symbol.iterator]`), a constant of the language naming one fixed
    /// member (`ty::computed_key_symbols`).
    pub(in crate::lowering) fn declares_well_known_symbol_member(
        &self,
        object: &oxc::ast::ast::ObjectExpression<'_>,
    ) -> bool {
        object.properties.iter().any(|property| {
            matches!(property, ObjectPropertyKind::ObjectProperty(property)
                if property.computed
                    && matches!(&property.key, PropertyKey::StaticMemberExpression(member)
                        if matches!(&member.object, Expression::Identifier(receiver) if self.names_host(receiver.name.as_str(), "Symbol"))
                            && smelt_stdlib::well_known_symbols::storage_key(member.property.name.as_str()).is_some()))
        })
    }

    /// The record an unhinted literal declaring a well-known-symbol member is
    /// built as when the checker's own record type for it is not
    /// representable (`checker_own_record_type` declined): one field per
    /// member, each of the type its value lowered to.
    ///
    /// The checker spells a member returning a `function* g():
    /// Generator<number>` as `() => Generator<number, any, any>`: the lib's
    /// defaulted channels are `any`, which re-spelled is an erasure, so the
    /// whole record is refused. The member's own value is typed already (the
    /// annotation lowers `Generator<number>` itself), so its lowered type is
    /// the field's, exactly as a hand port declares the struct field at the
    /// type of what it stores. The `Dict` it replaces stored the member under
    /// a string, and `for...of` iterated the map's entries instead of calling
    /// it (or found no default for a generator read off the map).
    ///
    /// `None`, leaving the ordinary lowering in charge, for a literal with
    /// any contextual type: under a map type its members were lowered at the
    /// map's value type, so a record would only re-spell that type field by
    /// field (remeda's `length({ *[Symbol.iterator]() {..} })` would hold an
    /// erased member either way). Also `None` for an accessor, a key that is
    /// not one fixed name, a repeated key, or a method reading its own `this` (bound to a record
    /// only through a contextual type, `expr::bound_methods`).
    fn symbol_member_own_record(
        &mut self,
        object: &oxc::ast::ast::ObjectExpression<'_>,
        type_hint: Option<smelt_hir::TypeId>,
        entries: &[(smelt_hir::ExprId, smelt_hir::ExprId)],
        body: &Body,
    ) -> Option<smelt_hir::TypeId> {
        if type_hint.is_some()
            || !self.declares_well_known_symbol_member(object)
            || entries.len() != object.properties.len()
        {
            return None;
        }
        let plain = object.properties.iter().all(|property| {
            matches!(property, ObjectPropertyKind::ObjectProperty(property)
                if property.kind == PropertyKind::Init
                    && !matches!(&property.value, Expression::FunctionExpression(function)
                        if crate::lowering::own_this::function_reads_own_this(function)))
        });
        if !plain {
            return None;
        }
        let mut fields: Vec<Field> = Vec::with_capacity(entries.len());
        for (key, value) in entries {
            let key_expr = body.expr_at(*key)?;
            let ExprKind::Literal(Literal::String(name)) = &key_expr.kind else {
                return None;
            };
            let span = key_expr.span;
            let name = self.intern_source_name(name);
            if fields.iter().any(|field| field.name == name) {
                return None;
            }
            fields.push(Field {
                name,
                ty: Self::expr_ty(body, *value),
                visibility: smelt_hir::Visibility::Public,
                optional: false,
                span,
            });
        }
        let record = self.mint_anonymous_record(fields, Vec::new());
        matches!(self.ctx.krate.types.get(record), Some(Type::Class { .. })).then_some(record)
    }

    /// Return true for a computed key that is a fresh `Symbol(...)` call, whose
    /// getter no code can name again, so the literal may leave it out. Any
    /// other computed key (a constant holding a string or a symbol) lowers
    /// like a data property's key.
    pub(in crate::lowering) fn is_computed_symbol_key(
        &self,
        object_property: &oxc::ast::ast::ObjectProperty<'_>,
    ) -> bool {
        self.is_direct_computed_symbol_call_key(object_property)
    }

    /// Return true when a computed key is a direct `Symbol(...)` expression.
    pub(in crate::lowering) fn is_direct_computed_symbol_call_key(
        &self,
        object_property: &oxc::ast::ast::ObjectProperty<'_>,
    ) -> bool {
        object_property.computed
            && matches!(
                &object_property.key,
                PropertyKey::CallExpression(call)
                    if matches!(&call.callee, Expression::Identifier(callee) if self.names_host(callee.name.as_str(), "Symbol"))
            )
    }

    /// Flush pending explicit properties into an ordered object-spread source.
    pub(in crate::lowering) fn flush_object_spread_entries(
        &mut self,
        pending_entries: &mut Vec<(smelt_hir::ExprId, smelt_hir::ExprId)>,
        sources: &mut Vec<smelt_hir::ExprId>,
        own: &mut Vec<usize>,
        record_ty: &mut Option<smelt_hir::TypeId>,
        erased_spread_requires_unknown_record: &mut bool,
        body: &mut Body,
        span: oxc::span::Span,
    ) {
        if pending_entries.is_empty() {
            return;
        }
        let entries = Self::merge_accessor_pairs(std::mem::take(pending_entries), body);
        let force_unknown_record = record_ty.is_none()
            && *erased_spread_requires_unknown_record
            && !self.object_spread_entries_are_callable(&entries, body);
        let chunk_ty = if force_unknown_record {
            let key_ty = self.ctx.krate.types.intern(Type::String);
            // not a new erasure: an earlier erased spread source forces the erased record
            let value_ty = self.unknown_type(NotNewErasure::ErasedUpstream);
            self.ctx.krate.types.intern(Type::Dict(key_ty, value_ty))
        } else {
            self.object_literal_type(&entries, *record_ty, body)
        };
        if record_ty.is_none() {
            *record_ty = Some(chunk_ty);
        }
        *erased_spread_requires_unknown_record = false;
        own.push(sources.len());
        sources.push(body.push_expr(Expr {
            kind: ExprKind::DictLit(entries),
            ty: record_ty.unwrap_or(chunk_ty),
            span: self.span(span.start, span.end),
        }));
    }

    /// Record the explicit-property chunk `flush_object_spread_entries` just
    /// pushed (the last of `sources`, if it is a new `DictLit`) and whether its
    /// own type disagrees with the record type so far — the unhinted join rule
    /// of [`Self::object_expression_with_spread`].
    pub(in crate::lowering) fn note_spread_chunk_join(
        &mut self,
        sources: &[smelt_hir::ExprId],
        chunks: &mut Vec<smelt_hir::ExprId>,
        record_ty: Option<smelt_hir::TypeId>,
        heterogeneous: &mut bool,
        body: &Body,
    ) {
        let Some(&last) = sources.last() else { return };
        if chunks.contains(&last) {
            return;
        }
        let Some(ExprKind::DictLit(entries)) = body.expr_at(last).map(|expr| &expr.kind) else {
            return;
        };
        let entries = entries.clone();
        chunks.push(last);
        let own = self.object_literal_type(&entries, None, body);
        if record_ty.is_some_and(|record| record != own) {
            *heterogeneous = true;
        }
    }

    /// Return whether every explicit property in a spread chunk is callable.
    pub(in crate::lowering) fn object_spread_entries_are_callable(
        &self,
        entries: &[(smelt_hir::ExprId, smelt_hir::ExprId)],
        body: &Body,
    ) -> bool {
        !entries.is_empty()
            && entries.iter().all(|(_, value)| {
                matches!(
                    self.ctx.krate.types.get(Self::expr_ty(body, *value)),
                    Some(Type::Function(_))
                )
            })
    }

    /// Validate a source expression used by an object spread property.
    pub(in crate::lowering) fn accept_object_spread_source(
        &mut self,
        source_ty: smelt_hir::TypeId,
        span: oxc::span::Span,
    ) -> Result<(), SmeltError> {
        match self.ctx.krate.types.get(source_ty) {
            // A record's properties are copied whatever type the result holds
            // them at: the checker has made sure each value is one of it, and
            // the copy converts it (`{ ...counts }` of a `Record<string, number>`
            // at `Record<string, number | string>`).
            Some(Type::Dict(_, _)) => Ok(()),
            Some(Type::Optional(inner, _)) => self.accept_object_spread_source(*inner, span),
            Some(Type::Class { .. } | Type::TypeParam { .. } | Type::Mapped(_) | Type::Unknown) => {
                Ok(())
            }
            _ => Err(SmeltError::unsupported(
                self.span(span.start, span.end),
                "object spread sources must be record, generic object, or unknown values",
            )),
        }
    }

    /// Return whether JavaScript object spread treats a source as an empty object.
    pub(in crate::lowering) fn object_spread_source_erases_to_empty(
        &self,
        source_ty: smelt_hir::TypeId,
    ) -> bool {
        matches!(
            self.ctx.krate.types.get(source_ty),
            Some(Type::Bool | Type::Int | Type::Float | Type::String | Type::None(_))
        )
    }

    /// Whether the properties of an object of type `ty` are of no known type:
    /// an erased value or a type parameter's, optional or not.
    fn is_untyped_object(&self, ty: smelt_hir::TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Mapped(_)) => true,
            Some(Type::Optional(inner, _)) => self.is_untyped_object(*inner),
            _ => false,
        }
    }

    /// Return whether a spread source must keep later literal chunks erased.
    ///
    /// An unknown, generic, class, or optional object spread can carry
    /// heterogeneous property values. Without a contextual record type, later
    /// explicit properties must not force those copied fields into their own
    /// value type.
    pub(in crate::lowering) fn object_spread_source_needs_unknown_record(
        &self,
        source_ty: smelt_hir::TypeId,
    ) -> bool {
        match self.ctx.krate.types.get(source_ty) {
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Mapped(_) | Type::Class { .. }) => {
                true
            }
            Some(Type::Optional(inner, _)) => {
                self.object_spread_source_needs_unknown_record(*inner)
            }
            _ => false,
        }
    }

    /// Extract a dictionary type from a contextual object-literal type hint.
    pub(in crate::lowering) fn dict_type_from_hint(
        &self,
        type_hint: Option<smelt_hir::TypeId>,
    ) -> Option<smelt_hir::TypeId> {
        let ty = type_hint?;
        match self.ctx.krate.types.get(ty) {
            Some(Type::Dict(_, _)) => Some(ty),
            Some(Type::Union(members)) => members
                .iter()
                .copied()
                .find(|member| matches!(self.ctx.krate.types.get(*member), Some(Type::Dict(_, _)))),
            _ => None,
        }
    }

    /// Infer the storage type used for a lowered object literal.
    ///
    /// A fully compatible contextual record keeps nested typed fields, such as
    /// a locale option bag, from first erasing through `Record<string, unknown>`.
    /// Incomplete or incompatible contextual records remain dictionaries so
    /// ordinary structural adaptation can still occur at their use site.
    pub(in crate::lowering) fn object_literal_type(
        &mut self,
        entries: &[(smelt_hir::ExprId, smelt_hir::ExprId)],
        type_hint: Option<smelt_hir::TypeId>,
        body: &Body,
    ) -> smelt_hir::TypeId {
        if let Some(ty) = type_hint
            && matches!(self.ctx.krate.types.get(ty), Some(Type::Dict(_, _)))
        {
            return ty;
        }
        if let Some(ty) = type_hint.and_then(|ty| self.open_literal_type(ty, entries, body)) {
            return ty;
        }
        if let Some(ty) =
            type_hint.and_then(|ty| self.contextual_record_literal_type(ty, entries, body))
        {
            return ty;
        }
        let string_ty = self.ctx.krate.types.intern(Type::String);
        let key_ty = if entries
            .iter()
            .all(|(key, _)| Self::expr_ty(body, *key) == string_ty)
        {
            string_ty
        } else if entries.iter().all(|(key, _)| {
            matches!(
                self.ctx.krate.types.get(Self::expr_ty(body, *key)),
                Some(
                    Type::String
                        | Type::Float
                        | Type::Int
                        | Type::FixedInt(_)
                        | Type::Symbol
                        | Type::PropKey
                        | Type::Unknown
                )
            )
        }) {
            // Computed keys that are strings, numbers and symbols are all
            // property keys, and a key only known at run time goes through the
            // same `ToPropertyKey`: the literal is a property-key record.
            self.ctx.krate.types.intern(Type::PropKey)
        } else {
            self.erase_with(ErasureReason::DynamicOperator, "object literal key")
        };
        let first_value_ty = entries
            .first()
            .map(|(_, value)| Self::expr_ty(body, *value));
        let value_ty = first_value_ty
            .filter(|first_ty| {
                entries.iter().all(|(_, value)| {
                    self.alpha_equivalent_types(Self::expr_ty(body, *value), *first_ty)
                })
            })
            .unwrap_or_else(|| {
                if entries.is_empty() {
                    self.erase_with(ErasureReason::MissingAnnotation, "empty object literal")
                } else {
                    self.erase_with(
                        ErasureReason::DynamicOperator,
                        "heterogeneous object literal",
                    )
                }
            });
        self.ctx.krate.types.intern(Type::Dict(key_ty, value_ty))
    }

    /// Preserve a contextual interface type only when the literal can be
    /// constructed directly without inventing values for required fields.
    pub(in crate::lowering) fn contextual_record_literal_type(
        &mut self,
        type_hint: smelt_hir::TypeId,
        entries: &[(smelt_hir::ExprId, smelt_hir::ExprId)],
        body: &Body,
    ) -> Option<smelt_hir::TypeId> {
        let hint = match self.ctx.krate.types.get(type_hint) {
            Some(Type::Optional(inner, _)) => *inner,
            _ => type_hint,
        };
        match self.ctx.krate.types.get(hint).cloned() {
            Some(Type::Class { .. }) => self.contextual_record_literal_member(hint, entries, body),
            Some(Type::Union(members)) => {
                self.contextual_union_record_literal_member(&members, entries, body)
            }
            _ => None,
        }
    }

    /// The one object-shaped arm of an expected union that an object literal
    /// is a value of, chosen as TypeScript's discriminated-union check
    /// chooses it.
    ///
    /// `return { done: false, hasNext: true, next: value }` against
    /// `LazyEmpty | LazyMany<T> | LazyNext<T>` is a `LazyNext<T>`: it supplies
    /// every required field of that arm, every key it writes is declared
    /// there, and its literal-typed field `hasNext: true` admits the literal
    /// written (`LazyEmpty` declares `hasNext: false`, `LazyMany` requires
    /// `hasMany`). HIR stores literal-typed fields as their primitive, so the
    /// literal values come from the interface's recorded
    /// [`smelt_hir::FieldDecodeFacts`]. A hand port builds the matching
    /// variant directly. A literal that is a value of several arms (`{}` for
    /// `{ width?: W } | { height?: H }`) is built as the arm declaring the most
    /// properties, the first of them on a tie: every arm describes it. A
    /// literal is no instance of a class whose members it has too: beside `A`,
    /// `{ n: 1, v: 2 }` is the `HasNext` of `A | HasNext`. No fitting arm
    /// declines and keeps the record path.
    fn contextual_union_record_literal_member(
        &mut self,
        members: &[smelt_hir::TypeId],
        entries: &[(smelt_hir::ExprId, smelt_hir::ExprId)],
        body: &Body,
    ) -> Option<smelt_hir::TypeId> {
        // A field read over a union of records types as the union of each
        // arm's field type, which nests (`(Img | User) | number` for `value`
        // of `{ k: 'a'; value: Img | User } | { k: 'b'; value: number }`):
        // the candidate arms are the records anywhere inside it.
        let mut flat = Vec::new();
        let mut pending = members.to_vec();
        while let Some(member) = pending.pop() {
            match self.ctx.krate.types.get(member) {
                Some(Type::Union(inner)) => pending.extend(inner.iter().rev().copied()),
                Some(Type::Optional(inner, _)) => pending.push(*inner),
                _ if !flat.contains(&member) => flat.push(member),
                _ => {}
            }
        }
        let mut fitting: Option<(usize, smelt_hir::TypeId)> = None;
        let mut classes = Vec::new();
        for member in &flat {
            if !matches!(self.ctx.krate.types.get(*member), Some(Type::Class { .. })) {
                continue;
            }
            if self.record_literal_discriminants_match(*member, entries, body)
                && self.record_literal_keys_declared(*member, entries, body)
                && let Some(fit) = self.contextual_record_literal_member(*member, entries, body)
            {
                if matches!(self.ctx.krate.types.get(fit), Some(Type::Class { name, .. })
                    if self.is_program_class(*name))
                {
                    classes.push(fit);
                    continue;
                }
                let declared = self.record_property_count(*member);
                if fitting.is_none_or(|(most, _)| declared > most) {
                    fitting = Some((declared, fit));
                }
            }
        }
        fitting.map(|(_, fit)| fit).or(match classes.as_slice() {
            [class] => Some(*class),
            _ => None,
        })
    }

    /// How many properties the interface `member` declares itself.
    fn record_property_count(&self, member: smelt_hir::TypeId) -> usize {
        match self.ctx.krate.types.get(member) {
            Some(Type::Class { name, .. }) => self
                .find_interface(*name)
                .map_or(0, |interface| interface.fields.len()),
            _ => 0,
        }
    }

    /// Whether arm `member` declares every key the object literal writes.
    ///
    /// TypeScript's excess-property check rules an arm out of a fresh object
    /// literal that writes a key the arm does not have:
    /// `{ __typename: 'V', fields: [] }` against `{ __typename: 'V'; fields:
    /// string[] } | { __typename: 'V' }` is only the first arm. An arm whose
    /// members are not all known here (heritage, a non-interface) is not ruled
    /// out by this check.
    fn record_literal_keys_declared(
        &self,
        member: smelt_hir::TypeId,
        entries: &[(smelt_hir::ExprId, smelt_hir::ExprId)],
        body: &Body,
    ) -> bool {
        let Some(Type::Class { name, .. }) = self.ctx.krate.types.get(member) else {
            return true;
        };
        let Some(interface) = self.find_interface(*name) else {
            return true;
        };
        if !interface.extends.is_empty() {
            return true;
        }
        entries.iter().all(|(key, _)| {
            let Some(ExprKind::Literal(Literal::String(key))) =
                body.expr_at(*key).map(|key| &key.kind)
            else {
                return true;
            };
            let declares = |symbol: smelt_hir::Symbol| {
                self.ctx.krate.symbols.source(symbol) == Some(key.as_str())
            };
            interface.fields.iter().any(|field| declares(field.name))
                || interface.methods.iter().any(|method| declares(method.name))
        })
    }

    /// Whether every literal-valued entry of an object literal is admitted by
    /// the literal type of the field it writes on interface arm `member`.
    ///
    /// A field without recorded literals (or an arm that is not an interface)
    /// constrains nothing here; the field-type check does the rest.
    fn record_literal_discriminants_match(
        &self,
        member: smelt_hir::TypeId,
        entries: &[(smelt_hir::ExprId, smelt_hir::ExprId)],
        body: &Body,
    ) -> bool {
        let Some(Type::Class { name, .. }) = self.ctx.krate.types.get(member) else {
            return true;
        };
        let Some(interface) = self.find_interface(*name) else {
            return true;
        };
        entries.iter().all(|(key, value)| {
            let expr = |id: smelt_hir::ExprId| body.expr_at(id);
            let Some(ExprKind::Literal(Literal::String(field_key))) =
                expr(*key).map(|key| &key.kind)
            else {
                return true;
            };
            let Some(ExprKind::Literal(written)) = expr(*value).map(|value| &value.kind) else {
                return true;
            };
            let Some(facts) = interface.decode_facts.iter().find(|facts| {
                self.ctx.krate.symbols.source(facts.name) == Some(field_key.as_str())
                    && !facts.literals.is_empty()
            }) else {
                return true;
            };
            facts
                .literals
                .iter()
                .any(|admitted| literal_values_equal(admitted, written))
        })
    }

    /// Whether the literal object literal `entries` is exactly a value of the
    /// single record type `candidate`.
    fn contextual_record_literal_member(
        &mut self,
        candidate: smelt_hir::TypeId,
        entries: &[(smelt_hir::ExprId, smelt_hir::ExprId)],
        body: &Body,
    ) -> Option<smelt_hir::TypeId> {
        if self.alias_body_erased(candidate) {
            return None;
        }
        let fields = self.contextual_record_literal_fields(candidate)?;
        if fields.is_empty() {
            // A record with no member at all (the empty record an empty
            // literal binding takes, or `interface Empty {}`) is built by the
            // empty literal itself, with nothing to invent. One with methods
            // or parents still needs values the literal does not write.
            let Some(Type::Class { name, .. }) = self.ctx.krate.types.get(candidate) else {
                return None;
            };
            let empty_record = self.find_interface(*name).is_some_and(|interface| {
                interface.methods.is_empty() && interface.extends.is_empty()
            });
            return (empty_record && entries.is_empty()).then_some(candidate);
        }
        // A REQUIRED field is fine as long as the literal supplies it
        // (`const h: Entry = { handler: 'x', score: 1 }` is `Entry { .. }`);
        // only a missing required field would force inventing a value.
        let supplied_keys = entries
            .iter()
            .map(|(key, _)| {
                let key_expr = body.expr_at(*key)?;
                match &key_expr.kind {
                    ExprKind::Literal(Literal::String(field_key)) => Some(field_key.clone()),
                    _ => None,
                }
            })
            .collect::<Option<HashSet<_>>>()?;
        // Compared by SOURCE spelling: a literal writes `hasNext`, the field
        // symbol renders `has_next`.
        if fields.iter().any(|field| {
            !field.optional
                && !self
                    .ctx
                    .krate
                    .symbols
                    .source(field.name)
                    .is_some_and(|name| supplied_keys.contains(name))
        }) {
            return None;
        }
        for (key, value) in entries {
            let key_expr = body.expr_at(*key)?;
            let ExprKind::Literal(Literal::String(field_key)) = &key_expr.kind else {
                return None;
            };
            let field = self.intern_source_name(field_key);
            let expected = self.class_field_type(candidate, field).ok()?;
            // The record has no place for a getter or setter it does not declare:
            // the literal is an object of its own, which the record is read from.
            if Self::is_accessor_marker(body, *value)
                && !fields
                    .iter()
                    .any(|declared| self.ctx.krate.symbols.source(declared.name) == Some(field_key))
            {
                return None;
            }
            // A getter is stored as the field's accessor, so it fits when it
            // returns exactly the field's type.
            // A setter beside it is stored into the same accessor once the
            // record exists (`expr::bound_methods`), which has to have
            // deferred it. A setter alone reads as `undefined`, which the
            // field's type does not have.
            let getter = Self::accessor_marker_function(body, *value, ACCESSOR_GET);
            if let Some(setter) = Self::accessor_marker_function(body, *value, ACCESSOR_SET)
                && (getter.is_none() || !Self::is_method_placeholder(body, setter))
            {
                return None;
            }
            if let Some(getter) = getter {
                let returns_field = matches!(
                    self.ctx.krate.types.get(Self::expr_ty(body, getter)),
                    Some(Type::Function(function)) if function.params.is_empty() && function.return_ty == expected
                );
                if !returns_field {
                    return None;
                }
                continue;
            }
            let actual = Self::expr_ty(body, *value);
            if !self.contextual_record_field_assignable(actual, expected) {
                return None;
            }
        }
        // Every entry is assignable, so the literal IS the struct and takes the
        // struct's type.
        //
        // Not gated on a field needing the backend's structural adapter: a literal
        // needing no adaptation is the easiest one to build directly. `const c:
        // Config = {}` for `interface Config { label?: string }` is
        // `Config { label: None }`, what a hand-writing Rust team would spell, where
        // the erased path reads three keys per field and funnels every `SmeltUnknown`
        // tag through `to_string()`, turning a `count?: number` into its decimal text.
        Some(candidate)
    }

    /// Whether `candidate` names a type alias whose body erased to the tagged
    /// runtime value: no record a literal could be built as.
    ///
    /// Rule: an object literal takes a contextual alias's type only when that
    /// alias is a record. `type FunnelOptions<A, R> = { reducer?: .. } &
    /// FunnelTimingOptions` keeps the fields its object arm declares
    /// (`alias_fields`), but the intersection with a union lowers to
    /// `Unknown`, so "building the literal as `FunnelOptions`" builds a
    /// `SmeltUnknown` object and drops the literal's own record type
    /// (`SmeltRecord<JsString, _>`, or its struct). Behaviour: the literal
    /// keeps every key it writes either way, and is converted to the erased
    /// parameter at the call, as any other value reaching an erased slot is.
    /// Type preservation: a literal at such a slot is never typed more
    /// erased than its own type.
    pub(in crate::lowering) fn alias_body_erased(&self, candidate: smelt_hir::TypeId) -> bool {
        let Some(Type::Class { name, .. }) = self.ctx.krate.types.get(candidate) else {
            return false;
        };
        self.find_interface(*name).is_none()
            && self.find_type_alias(*name).is_some_and(|alias| {
                matches!(self.ctx.krate.types.get(alias.ty), Some(Type::Unknown))
            })
    }

    /// Return whether a contextual field can be assigned without record adaptation.
    pub(in crate::lowering) fn contextual_record_field_directly_assignable(
        &self,
        actual: smelt_hir::TypeId,
        expected: smelt_hir::TypeId,
    ) -> bool {
        if self.type_assignable_to(actual, expected) {
            return true;
        }
        matches!(self.ctx.krate.types.get(expected), Some(Type::Optional(inner, _)) if self.contextual_record_field_directly_assignable(actual, *inner))
    }

    /// Return whether direct record emission can initialize one contextual field.
    ///
    /// Typed interface values may require the backend's established structural
    /// record adapter even when their nominal HIR names differ.
    pub(in crate::lowering) fn contextual_record_field_assignable(
        &self,
        actual: smelt_hir::TypeId,
        expected: smelt_hir::TypeId,
    ) -> bool {
        if self.contextual_record_field_directly_assignable(actual, expected) {
            return true;
        }
        if let Some(Type::Optional(inner, _)) = self.ctx.krate.types.get(expected) {
            return self.contextual_record_field_assignable(actual, *inner);
        }
        // A function returning a generator at another generator type (`g:
        // () => Generator<number>` for `[Symbol.iterator]: () =>
        // Iterator<number>`) is adapted by the backend, which views the
        // generator at the field's type (`function_value_adapts_generator_to`).
        if self.function_value_adapts_generator_to(actual, expected) {
            return true;
        }
        self.is_record_beside_dictionary(actual, expected)
            || self.contextual_record_literal_fields(actual).is_some()
                && self.contextual_record_literal_fields(expected).is_some()
    }

    /// Whether a value of one of the two types is the same object at the
    /// other: a record and a dictionary that holds each of its fields
    /// (`{ a: number }` and `Record<string, number>`), or lists of them, which
    /// the backend views as one list (`list_links::shares_elements`).
    fn is_record_beside_dictionary(
        &self,
        actual: smelt_hir::TypeId,
        expected: smelt_hir::TypeId,
    ) -> bool {
        let types = &self.ctx.krate.types;
        let (record, key, value) = match (types.get(actual), types.get(expected)) {
            (Some(Type::List(actual)), Some(Type::List(expected))) => {
                return self.is_record_beside_dictionary(*actual, *expected);
            }
            (Some(Type::Class { .. }), Some(Type::Dict(key, value))) => (actual, key, value),
            (Some(Type::Dict(key, value)), Some(Type::Class { .. })) => (expected, key, value),
            _ => return false,
        };
        matches!(types.get(*key), Some(Type::String))
            && self
                .contextual_record_literal_fields(record)
                .is_some_and(|fields| {
                    fields.iter().all(|field| {
                        field.ty == *value || matches!(types.get(*value), Some(Type::Unknown))
                    })
                })
    }

    /// Collect fields that direct record-literal emission must initialize.
    ///
    /// Plain classes are deliberately excluded: constructor semantics are not
    /// equivalent to constructing a TypeScript options/interface literal.
    pub(in crate::lowering) fn contextual_record_literal_fields(
        &self,
        candidate: smelt_hir::TypeId,
    ) -> Option<Vec<Field>> {
        let Some(Type::Class { name, .. }) = self.ctx.krate.types.get(candidate) else {
            return None;
        };
        if let Some(interface) = self.find_interface(*name) {
            return self.contextual_interface_fields(interface.name, &mut HashSet::new());
        }
        self.types.alias_fields(*name).cloned()
    }

    /// Collect inherited interface fields while rejecting recursive surfaces.
    pub(in crate::lowering) fn contextual_interface_fields(
        &self,
        name: smelt_hir::Symbol,
        visited: &mut HashSet<smelt_hir::Symbol>,
    ) -> Option<Vec<Field>> {
        if !visited.insert(name) {
            return None;
        }
        let interface = self.find_interface(name)?;
        let mut fields = interface.fields.clone();
        for parent in &interface.extends {
            for field in self.contextual_interface_fields(parent.parent, visited)? {
                if !fields.iter().any(|existing| existing.name == field.name) {
                    fields.push(field);
                }
            }
        }
        Some(fields)
    }
}

/// Whether `object` defines `property`, an accessor, with both a getter and a
/// setter.
fn has_both_accessors(
    object: &oxc::ast::ast::ObjectExpression<'_>,
    property: &oxc::ast::ast::ObjectProperty<'_>,
) -> bool {
    let name = property.key.static_name();
    name.is_some()
        && object.properties.iter().any(|other| {
            matches!(other, ObjectPropertyKind::ObjectProperty(other)
                if other.kind != PropertyKind::Init
                    && other.kind != property.kind
                    && !other.computed
                    && other.key.static_name() == name)
        })
}
