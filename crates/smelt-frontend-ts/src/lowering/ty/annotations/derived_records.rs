//! Records derived from another record by TypeScript's homomorphic utility
//! types: `Pick`, `Omit`, `Partial`, `Required`.
//!
//! A hand-written port gives `Pick<User, "id">` its own struct holding only
//! `id`. Lowering the utility to its base type instead makes the value claim
//! fields it does not have, so `Object.keys`, `JSON.stringify` and spread all
//! report them. Every derivation here is one rule: take the base's own
//! properties, keep some, and fix each kept one's optionality. The shape, not
//! the utility's name, identifies the generated struct, so `Pick<X, "a">` and
//! `Omit<X, "b">` of a two-field `X` are one type.
//!
//! A mapped type has exactly the named properties of its base: call and
//! construct signatures do not survive it, so Smelt's `__smelt*` slots are
//! never carried over. A base with an index signature, or one Smelt holds no
//! member table for (a type parameter, a host type), derives nothing and the
//! caller keeps its fallback.

use crate::SmeltError;
use crate::lowering::ModuleBuilder;
use crate::lowering::decls::types_iface::StructuralMembers;
use crate::lowering::js_text::{has_lone_surrogate, js_str_text};
use crate::lowering::support::source_spelling;
use oxc::ast::ast::{Argument, CallExpression, Expression, TSType};
use smelt_hir::{
    Field, FieldDecodeFacts, Item, Step, Symbol, Type, TypeId, TypeParamDef, Visibility,
};
use smelt_ts_model::model::TsTupleElementKind;
use smelt_ts_model::{TsTypeId, TsTypeKind};
use std::collections::HashMap;

/// One property of a derived record: its name and whether it may be absent.
type ShapeEntry = (Symbol, bool);

/// The own properties a record can be derived from.
pub(in crate::lowering) struct RecordSource {
    /// Source spelling of the base type, used to name the generated struct.
    name: String,
    /// Own and inherited properties with type arguments applied, base-most last
    /// overridden by nearer declarations.
    pub(in crate::lowering) fields: Vec<Field>,
    /// What the base's declaration records per property beyond its storage.
    decode_facts: Vec<FieldDecodeFacts>,
}

impl ModuleBuilder<'_> {
    /// The record `Partial<base>` names: every property may be absent.
    ///
    /// `None` keeps the caller's fallback (see the module docs); a base whose
    /// properties are all optional already is its own `Partial`.
    pub(in crate::lowering) fn partial_record_type(
        &mut self,
        base: TypeId,
        span: smelt_hir::Span,
    ) -> Result<Option<TypeId>, SmeltError> {
        self.with_every_property_optional(base, "Partial", true, span)
    }

    /// The record `Required<base>` names: no property may be absent.
    pub(in crate::lowering) fn required_record_type(
        &mut self,
        base: TypeId,
        span: smelt_hir::Span,
    ) -> Result<Option<TypeId>, SmeltError> {
        self.with_every_property_optional(base, "Required", false, span)
    }

    /// The record `base` with the optionality of every property set.
    ///
    /// TypeScript maps `{ [K in keyof T]?: T[K] }` over each arm of a union `T`:
    /// `Partial<A | B>` is `Partial<A> | Partial<B>`. `None` when `base`, or an
    /// arm of it, is no record.
    fn with_every_property_optional(
        &mut self,
        base: TypeId,
        label: &str,
        optional: bool,
        span: smelt_hir::Span,
    ) -> Result<Option<TypeId>, SmeltError> {
        let Some(Type::Union(arms)) = self.ctx.krate.types.get(base).cloned() else {
            return self.derived_record(base, label, span, None, |_, _| Some(optional));
        };
        let mut mapped = Vec::with_capacity(arms.len());
        for arm in arms {
            let Some(record) =
                self.derived_record(arm, label, span, None, |_, _| Some(optional))?
            else {
                return Ok(None);
            };
            if !mapped.contains(&record) {
                mapped.push(record);
            }
        }
        Ok(Some(self.union_of_types_or_unknown(mapped)))
    }

    /// The record `Pick<base, keys>` names: only the listed properties.
    pub(in crate::lowering) fn picked_record_type(
        &mut self,
        base: TypeId,
        keys: &[String],
        span: smelt_hir::Span,
    ) -> Result<Option<TypeId>, SmeltError> {
        self.derived_record(base, "Pick", span, None, |name, field| {
            keys.iter().any(|key| key == name).then_some(field.optional)
        })
    }

    /// The record `Omit<base, keys>` names: all but the listed properties.
    pub(in crate::lowering) fn omitted_record_type(
        &mut self,
        base: TypeId,
        keys: &[String],
        span: smelt_hir::Span,
    ) -> Result<Option<TypeId>, SmeltError> {
        self.derived_record(base, "Omit", span, None, |name, field| {
            (!keys.iter().any(|key| key == name)).then_some(field.optional)
        })
    }

    /// The property names a `K` type argument fixes, when it fixes them.
    ///
    /// A literal or a union of literals is read from the syntax; anything else
    /// that resolves to one (an alias, `keyof X`) is read from the checker. A
    /// `K` still free at this position answers `None`: the call site resolves
    /// it instead ([`Self::call_result_shaped_by_checker`]).
    pub(in crate::lowering) fn literal_record_keys(
        &self,
        keys: &TSType<'_>,
    ) -> Option<Vec<String>> {
        if let Some(found) = Self::static_pick_keys(keys) {
            return Some(found);
        }
        let facts = self.ts_facts?;
        let span = oxc::span::GetSpan::span(keys);
        let id = facts.type_node_id_at(&self.path, span.start, span.end)?;
        let mut found = Vec::new();
        self.collect_literal_keys(id, &mut found).then_some(found)
    }

    /// Append the property names checker type `id` denotes; `false` when it
    /// denotes something other than a fixed set of keys.
    pub(in crate::lowering) fn collect_literal_keys(
        &self,
        id: TsTypeId,
        found: &mut Vec<String>,
    ) -> bool {
        let Some(facts) = self.ts_facts else {
            return false;
        };
        match facts.types.get(id).map(|ty| &ty.kind) {
            Some(TsTypeKind::StringLiteral(key)) => {
                found.push(key.clone());
                true
            }
            Some(TsTypeKind::NumberLiteral(key)) => {
                found.push(key.to_string());
                true
            }
            Some(TsTypeKind::Never) => true,
            Some(TsTypeKind::Union { members, .. }) => members
                .iter()
                .all(|member| self.collect_literal_keys(*member, found)),
            _ => false,
        }
    }

    /// `result` reshaped to the properties the checker says the call produced.
    ///
    /// Where a call fixes `K` the checker has already evaluated
    /// `Pick<T, K>`/`Omit<T, K>`/`Partial<T>` for that call and expanded it to
    /// an object type. The definition stays generic or erased; the call site
    /// converts its result to this record. The rule reads only the checker's
    /// property set, so it covers every mapped return type, however spelled,
    /// and leaves a result whose properties are the record's own untouched.
    pub(in crate::lowering) fn call_result_shaped_by_checker(
        &mut self,
        result: TypeId,
        call: &CallExpression<'_>,
        span: smelt_hir::Span,
    ) -> Result<TypeId, SmeltError> {
        let id = self
            .ts_facts
            .and_then(|facts| facts.type_id_at(&self.path, call.span.start, call.span.end));
        let named = self.literal_key_arguments(call);
        let mut open = self.keys_left_to_run_time(call, &named);
        if matches!(self.ctx.krate.types.get(result), Some(Type::Dict(..)))
            && !id.is_some_and(|id| self.call_keeps_properties_given(call, id))
        {
            open.clear();
        }
        self.shaped_by_checker_type(result, id, &named, &open, span)
    }

    /// The property names each argument of `call` fixes: an array literal made
    /// only of string literals, a value the checker types as a tuple of them,
    /// or as one of them.
    ///
    /// The checker's property list follows its union ordering, while the object
    /// such a call builds has its keys in the order the array names them, so an
    /// argument naming exactly the result's properties fixes that order.
    fn literal_key_arguments(&self, call: &CallExpression<'_>) -> Vec<Vec<String>> {
        call.arguments
            .iter()
            .filter_map(|argument| {
                let Argument::ArrayExpression(array) = argument else {
                    let span = oxc::span::GetSpan::span(argument);
                    let facts = self.ts_facts?;
                    let ty = facts.type_id_at(&self.path, span.start, span.end)?;
                    return self.names_fixed_by(ty);
                };
                array
                    .elements
                    .iter()
                    .map(|element| match element.as_expression() {
                        Some(Expression::StringLiteral(key)) if !has_lone_surrogate(key.value) => {
                            Some(js_str_text(key.value).into_owned())
                        }
                        _ => None,
                    })
                    .collect()
            })
            .collect()
    }

    /// The property names a value of checker type `id` holds: a string literal,
    /// or a tuple of them.
    fn names_fixed_by(&self, id: TsTypeId) -> Option<Vec<String>> {
        let facts = self.ts_facts?;
        let name = |named: TsTypeId| match &facts.types.get(named)?.kind {
            TsTypeKind::StringLiteral(name) => Some(name.clone()),
            _ => None,
        };
        match &facts.types.get(id)?.kind {
            TsTypeKind::Tuple { elements, .. } => elements
                .iter()
                .map(|element| match element.kind {
                    TsTupleElementKind::Required => name(element.ty),
                    _ => None,
                })
                .collect(),
            _ => Some(vec![name(id)?]),
        }
    }

    /// `alias_ty`, the body of a generic alias instantiated at a reference
    /// spanning `start..end`, reshaped to what the checker made of that
    /// reference: `type P<K extends keyof X> = Pick<X, K>` is fixed only by the
    /// `P<"a">` that names it.
    pub(in crate::lowering) fn alias_reference_shaped_by_checker(
        &mut self,
        alias_ty: TypeId,
        start: u32,
        end: u32,
        span: smelt_hir::Span,
    ) -> Result<TypeId, SmeltError> {
        let id = self
            .ts_facts
            .and_then(|facts| facts.type_node_id_at(&self.path, start, end));
        self.shaped_by_checker_type(alias_ty, id, &[], &[], span)
    }

    /// The record the checker makes of the alias reference at `span`, when every
    /// property of it is of a known type; `None` when it is no record or leaves
    /// a type parameter open.
    pub(in crate::lowering) fn alias_reference_record(
        &mut self,
        span: oxc::span::Span,
    ) -> Option<TypeId> {
        let id = self
            .ts_facts
            .and_then(|facts| facts.type_node_id_at(&self.path, span.start, span.end))?;
        let record = self.checker_type_spelled(id)?;
        let is_record = matches!(self.ctx.krate.types.get(record), Some(Type::Class { name, .. })
            if self.find_interface(*name).is_some());
        (is_record && !self.type_holds_erased_part(record)).then_some(record)
    }

    /// The record that the type at `span` maps one of `args` to, where its own declaration
    /// lowers to `mapped`, a dictionary or nothing: `{ -readonly [K in keyof T]: T[K] }` has
    /// no keys of its own, and at `Point` the checker knows them all.
    ///
    /// A mapping that changes no property's type or presence names its argument's record.
    pub(in crate::lowering) fn mapped_record(
        &mut self,
        mapped: TypeId,
        args: &[TypeId],
        span: oxc::span::Span,
    ) -> Option<TypeId> {
        if !matches!(
            self.ctx.krate.types.get(mapped),
            Some(Type::Dict(..) | Type::Unknown)
        ) {
            return None;
        }
        let record = self.alias_reference_record(span)?;
        let at = self.span(span.start, span.end);
        let own = self.record_shape(record, at)?;
        let same = args
            .iter()
            .find(|arg| self.record_shape(**arg, at).as_ref() == Some(&own));
        Some(same.copied().unwrap_or(record))
    }

    /// Whether `ty` is a record with the properties `fields` and no other: `Pick<User, "id">`
    /// is one, and an alias of it names that record.
    pub(in crate::lowering) fn is_record_of(
        &mut self,
        ty: TypeId,
        fields: &[Field],
        span: smelt_hir::Span,
    ) -> bool {
        let Ok(Some(source)) = self.record_source(ty, span) else {
            return false;
        };
        source.fields.len() == fields.len()
            && fields
                .iter()
                .all(|field| source.fields.iter().any(|own| own.name == field.name))
    }

    /// The properties of the record `ty` by name, with their types and whether each may be
    /// absent; `None` for what is no record.
    fn record_shape(
        &mut self,
        ty: TypeId,
        span: smelt_hir::Span,
    ) -> Option<Vec<(Symbol, TypeId, bool)>> {
        let source = self.record_source(ty, span).ok()??;
        let mut shape: Vec<_> = source
            .fields
            .iter()
            .map(|field| (field.name, field.ty, field.optional))
            .collect();
        shape.sort_unstable_by_key(|(name, ..)| name.0);
        Some(shape)
    }

    /// `result` reshaped to checker type `id`, when that is an object type
    /// whose properties are all properties of the record `result` names.
    ///
    /// The value may hold or lack each property in `open`
    /// ([`Self::keys_left_to_run_time`]), whether the checker counts it in
    /// (`Pick`) or out (`Omit`).
    fn shaped_by_checker_type(
        &mut self,
        result: TypeId,
        id: Option<TsTypeId>,
        key_lists: &[Vec<String>],
        open: &[String],
        span: smelt_hir::Span,
    ) -> Result<TypeId, SmeltError> {
        let Some(facts) = self.ts_facts else {
            return Ok(result);
        };
        let Some(TsTypeKind::Object(object)) =
            id.and_then(|id| facts.types.get(id)).map(|ty| &ty.kind)
        else {
            return Ok(result);
        };
        let properties: HashMap<&str, bool> = object
            .properties
            .iter()
            .map(|property| (property.name.as_str(), property.can_be_absent()))
            .collect();
        let count = properties.len();
        // `Omit<T, K>` has no base-typed lowering while `T` is free, so its
        // instantiation still names the utility: the record is its first argument.
        let base = match self.ctx.krate.types.get(result) {
            Some(Type::Class { name, args })
                if self.ctx.krate.symbols.get(*name) == Some("Omit")
                    && self.resolve_type_name("Omit")
                        == crate::lowering::resolve::TypeBinding::Lib =>
            {
                args.first().copied().unwrap_or(result)
            }
            _ => result,
        };
        // A dictionary's keys are exactly the ones the definition left: no
        // property set to narrow. Where the call left out some of those it was
        // given, a read of one may find none, which the dictionary's value type
        // does not say and the record of the checker's properties does.
        let base = if matches!(self.ctx.krate.types.get(base), Some(Type::Dict(..))) {
            let record = id
                .filter(|_| open.iter().any(|key| properties.contains_key(key.as_str())))
                .and_then(|named| self.checker_type_spelled(named))
                .filter(|spelled| {
                    matches!(self.ctx.krate.types.get(*spelled), Some(Type::Class { .. }))
                });
            match record {
                Some(record) => record,
                None => return Ok(base),
            }
        } else {
            base
        };
        let Some(source) = self.record_source(base, span)? else {
            return Ok(result);
        };
        let known = source
            .fields
            .iter()
            .filter(|field| {
                source_spelling(&self.ctx.krate, field.name)
                    .is_some_and(|name| properties.contains_key(name))
            })
            .count();
        if known != count {
            return Ok(result);
        }
        let order = key_lists.iter().find(|keys| {
            keys.len() == count && keys.iter().all(|key| properties.contains_key(key.as_str()))
        });
        let derived =
            self.derived_record(base, "Pick", span, order.map(Vec::as_slice), |name, _| {
                if open.iter().any(|key| key == name) {
                    return Some(true);
                }
                properties.get(name).copied()
            })?;
        Ok(derived.unwrap_or(result))
    }

    /// The record derived from `base` by `select`, which answers each property's
    /// optionality or `None` to drop it; cached crate-wide per shape so every
    /// module spelling the same derivation names the same struct. `order`, when
    /// given, lists the kept properties in the order the value holds them.
    fn derived_record(
        &mut self,
        base: TypeId,
        label: &str,
        span: smelt_hir::Span,
        order: Option<&[String]>,
        select: impl Fn(&str, &Field) -> Option<bool>,
    ) -> Result<Option<TypeId>, SmeltError> {
        let Some(source) = self.record_source(base, span)? else {
            return Ok(None);
        };
        let mut shape: Vec<ShapeEntry> = Vec::with_capacity(source.fields.len());
        let mut selected = Vec::with_capacity(source.fields.len());
        let mut base_is_mapped_shape = true;
        for field in &source.fields {
            let name = source_spelling(&self.ctx.krate, field.name).unwrap_or_default();
            if name.starts_with("__smelt") {
                base_is_mapped_shape = false;
                continue;
            }
            let Some(optional) = select(name, field) else {
                base_is_mapped_shape = false;
                continue;
            };
            base_is_mapped_shape &= optional == field.optional;
            shape.push((field.name, optional));
            selected.push((field.clone(), optional));
        }
        if let Some(order) = order {
            let position = |symbol: Symbol| {
                let name = source_spelling(&self.ctx.krate, symbol).unwrap_or_default();
                order
                    .iter()
                    .position(|key| key == name)
                    .unwrap_or(usize::MAX)
            };
            let before: Vec<Symbol> = shape.iter().map(|entry| entry.0).collect();
            shape.sort_by_key(|entry| position(entry.0));
            selected.sort_by_key(|entry| position(entry.0.name));
            base_is_mapped_shape &= before.iter().copied().eq(shape.iter().map(|entry| entry.0));
        }
        if base_is_mapped_shape {
            return Ok(Some(base));
        }
        let key = (base, shape);
        if let Some(cached) = self.ctx.derived_records.get(&key) {
            return Ok(Some(*cached));
        }
        let fields: Vec<Field> = selected
            .into_iter()
            .map(|(field, optional)| self.with_optionality(&field, optional))
            .collect();
        let decode_facts = fields
            .iter()
            .map(|field| {
                let declared = source
                    .decode_facts
                    .iter()
                    .find(|facts| facts.name == field.name)
                    .cloned();
                FieldDecodeFacts {
                    may_be_absent: field.optional,
                    ..declared.unwrap_or(FieldDecodeFacts {
                        name: field.name,
                        may_be_absent: field.optional,
                        admits_null: false,
                        literals: Vec::new(),
                    })
                }
            })
            .collect();
        let type_params = self.type_params_mentioned(&fields, span);
        let args = type_params
            .iter()
            .map(|param| {
                self.ctx
                    .krate
                    .types
                    .intern(Type::TypeParam { name: param.name })
            })
            .collect();
        let mut name_text = format!("{label}{}", source.name);
        let mut ordinal = 1_usize;
        while self.declared_type_name_exists(&name_text) {
            name_text = format!("{label}{}_{ordinal}", source.name);
            ordinal = ordinal.saturating_add(1);
        }
        let symbol = self.intern_type_name(&name_text);
        let members = StructuralMembers {
            fields,
            decode_facts,
            ..Default::default()
        };
        self.push_synthesized_interface(symbol, name_text, type_params, members, span);
        let derived = self
            .ctx
            .krate
            .types
            .intern(Type::Class { name: symbol, args });
        self.ctx.derived_records.insert(key, derived);
        Ok(Some(derived))
    }

    /// `field` with its optionality set, adjusting the storage type to match.
    ///
    /// An optional property admits `undefined` beside whatever it holds, a
    /// `null` included (`docs/null-and-undefined.md`), and one made required
    /// stops admitting it: `a?: T | null` under `Required` is `T | null`, and
    /// `a: T | null` under `Partial` can be absent or `null`.
    fn with_optionality(&mut self, field: &Field, optional: bool) -> Field {
        use smelt_hir::type_normalize::{admit_undefined, peel_optional, rebuild_optional};
        let types = &mut self.ctx.krate.types;
        let ty = if optional {
            admit_undefined(types, field.ty)
        } else if field.optional {
            let (base, _, null) = peel_optional(types, field.ty);
            rebuild_optional(types, base, false, null)
        } else {
            field.ty
        };
        Field {
            ty,
            optional,
            ..field.clone()
        }
    }

    /// The property table of `base`, when it is a class or interface record.
    pub(in crate::lowering) fn record_source(
        &mut self,
        base: TypeId,
        span: smelt_hir::Span,
    ) -> Result<Option<RecordSource>, SmeltError> {
        let Some(Type::Class { name, args }) = self.ctx.krate.types.get(base).cloned() else {
            return Ok(None);
        };
        let text = self
            .ctx
            .krate
            .symbols
            .get(name)
            .unwrap_or("Record")
            .to_owned();
        if self.find_interface(name).is_some() {
            if self.interfaces.index_value(name).is_some() {
                return Ok(None);
            }
            let mut fields = Vec::new();
            let mut decode_facts = Vec::new();
            self.collect_interface_properties(name, &args, span, &mut fields, &mut decode_facts)?;
            return Ok(Some(RecordSource {
                name: text,
                fields,
                decode_facts,
            }));
        }
        if self.class_by_symbol(name).is_none() {
            return Ok(None);
        }
        let fields = self.class_properties(base, name)?;
        Ok(Some(RecordSource {
            name: text,
            fields,
            decode_facts: Vec::new(),
        }))
    }

    /// Append `name`'s properties, then those it inherits that it does not
    /// redeclare, with each interface's type arguments applied.
    fn collect_interface_properties(
        &mut self,
        name: Symbol,
        args: &[TypeId],
        span: smelt_hir::Span,
        fields: &mut Vec<Field>,
        decode_facts: &mut Vec<FieldDecodeFacts>,
    ) -> Result<(), SmeltError> {
        let Some(interface) = self.find_interface(name).cloned() else {
            return Ok(());
        };
        let substitutions = self.type_argument_substitution(&interface.type_params, args, span)?;
        for field in self.substituted_fields(&interface.fields, &substitutions) {
            if !fields.iter().any(|known| known.name == field.name) {
                fields.push(field);
            }
        }
        decode_facts.extend(interface.decode_facts.iter().cloned());
        for parent in &interface.extends {
            let parent_args: Vec<TypeId> = parent
                .args
                .iter()
                .map(|arg| self.substitute_type_params(*arg, &substitutions))
                .collect();
            self.collect_interface_properties(
                parent.parent,
                &parent_args,
                span,
                fields,
                decode_facts,
            )?;
        }
        Ok(())
    }

    /// The public properties of class type `base`: fields and methods alike,
    /// its own and inherited, each with the type a read of it has.
    fn class_properties(&mut self, base: TypeId, name: Symbol) -> Result<Vec<Field>, SmeltError> {
        let mut members: Vec<(Symbol, bool, smelt_hir::Span)> = Vec::new();
        let mut next = Some(name);
        while let Some(current) = next {
            let Some(class) = self.class_by_symbol(current) else {
                break;
            };
            for field in &class.fields {
                if field.visibility == Visibility::Public
                    && !members.iter().any(|member| member.0 == field.name)
                {
                    members.push((field.name, field.optional, field.span));
                }
            }
            for item in &class.methods {
                if let Item::Function(function) = self.item_ref(*item)
                    && !members.iter().any(|member| member.0 == function.name)
                {
                    members.push((function.name, false, function.span));
                }
            }
            next = class.base;
        }
        members
            .into_iter()
            .map(|(member, optional, span)| {
                let ty = self.class_field_type(base, member)?;
                Ok(Field {
                    name: member,
                    ty,
                    visibility: Visibility::Public,
                    optional,
                    span,
                })
            })
            .collect()
    }

    /// The type parameters `fields` mention, in first-mention order, declared
    /// on the derived record so it stays a real Rust generic.
    pub(in crate::lowering) fn type_params_mentioned(
        &self,
        fields: &[Field],
        span: smelt_hir::Span,
    ) -> Vec<TypeParamDef> {
        let mut names = Vec::new();
        for field in fields {
            self.collect_type_params(field.ty, &mut names);
        }
        names
            .into_iter()
            .map(|name| TypeParamDef {
                name,
                constraint: None,
                default: None,
                span,
                implicit_param: None,
                callable_view: None,
            })
            .collect()
    }

    /// Append the type parameter names occurring in `ty`, without those a
    /// signature inside it lists as its own.
    pub(in crate::lowering) fn collect_type_params(&self, ty: TypeId, names: &mut Vec<Symbol>) {
        self.ctx.krate.types.search(ty, |_, kind| match kind {
            Type::TypeParam { name } => {
                if !names.contains(name) {
                    names.push(*name);
                }
                Step::Past
            }
            Type::Function(signature) if !signature.type_params.is_empty() => {
                let mut inside = Vec::new();
                for part in signature.params.iter().chain([&signature.return_ty]) {
                    self.collect_type_params(*part, &mut inside);
                }
                for name in inside {
                    if !signature.type_params.contains(&name) && !names.contains(&name) {
                        names.push(name);
                    }
                }
                Step::Past
            }
            _ => Step::Into,
        });
    }
}
