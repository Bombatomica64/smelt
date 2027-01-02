//! `Object.keys`, `values` and `entries` of an object whose type says what it owns.
//!
//! ```ts
//! type Totals = { food: number; rent: number; other?: number };
//! Object.values(totals);   // number[]
//! ```
//!
//! A hand port writes the list: `vec![totals.food, totals.rent]`, and `other` behind them
//! where the object has it. So does this, and each value keeps its type.
//!
//! # When
//!
//! The list is right for an object that owns the declared properties and no others. TypeScript
//! does not promise that: an object of a wider type is a `Totals` too, and `Object.values`
//! gives all it has. Which records have only objects of their own is known of the lowered
//! program alone (`smelt_codegen_rust::OpenRecords`), so each list is noted
//! ([`Body::note_listing`]). Where the record turns out to be open, a list of names asks the
//! object in its place. Values have another type then, so for them the source is lowered
//! again with the call as the untyped one (`HirCtx::asked_records`).
//!
//! The values are listed only where the checker types them too: it calls those of an
//! interface `any`, and what the source does with an `any` is not checked against a type.

use oxc::span::Span as SourceSpan;
use smelt_hir::key_order::array_index_key;
use smelt_hir::{
    Body, DictProjectionOp, Expr, ExprId, ExprKind, Field, LocalDecl, Pattern, PropertyLookup,
    RecordListing, Span, Stmt, Symbol, Type, TypeId,
};
use smelt_ts_model::TsTypeKind;

use crate::SmeltError;
use crate::lowering::ModuleBuilder;
use crate::lowering::support::source_spelling;

/// What of each property a call lists.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Listed {
    /// Its name.
    Key,
    /// Its value.
    Value,
    /// Both, as a pair.
    Entry,
}

impl ModuleBuilder<'_> {
    /// The list `op` gives of `object`, written out from the properties its record type
    /// declares; `None` where it has to ask the object (see the module docs).
    pub(in crate::lowering) fn record_listing(
        &mut self,
        op: DictProjectionOp,
        object: ExprId,
        call: SourceSpan,
        body: &mut Body,
    ) -> Result<Option<ExprId>, SmeltError> {
        let listed = match op {
            DictProjectionOp::Keys | DictProjectionOp::OwnNames => Listed::Key,
            DictProjectionOp::Values => Listed::Value,
            DictProjectionOp::Entries => Listed::Entry,
            DictProjectionOp::ForInKeys
            | DictProjectionOp::OwnKeys
            | DictProjectionOp::Symbols
            | DictProjectionOp::FromEntries => return Ok(None),
        };
        let span = self.span(call.start, call.end);
        let Some((record, fields)) = self.listable_fields(Self::expr_ty(body, object), span)?
        else {
            return Ok(None);
        };
        let Some(item_ty) = self.listed_type(listed, &fields, call) else {
            return Ok(None);
        };
        let mut statements = Vec::new();
        let receiver = self.held_once(object, call, &mut statements, body);
        let taken = (listed, item_ty);
        let list = self.listed_properties(receiver, taken, &fields, call, (&mut statements, body));
        let list = if statements.is_empty() {
            list
        } else {
            self.evaluated_in_place(body, span, statements, list)
        };
        let listing = RecordListing { record, object, op };
        body.note_listing(list, listing);
        Ok(Some(list))
    }

    /// The record `ty` names and its properties, in the order JavaScript lists them, where
    /// an object of it is known to own those alone.
    fn listable_fields(
        &mut self,
        ty: TypeId,
        span: Span,
    ) -> Result<Option<(Symbol, Vec<Field>)>, SmeltError> {
        let Some(Type::Class { name, .. }) = self.ctx.krate.types.get(ty) else {
            return Ok(None);
        };
        let record = *name;
        if self.find_interface(record).is_none()
            || self.match_stdlib_class(record).is_some()
            || self.record_declares_methods(record)
            || self.type_is_callable_interface(ty)
            || self.is_open_record(ty)
            || (self.ctx.krate.symbols.get(record))
                .is_some_and(|own| self.ctx.asked_records.contains(own))
        {
            return Ok(None);
        }
        let Some(mut source) = self.record_source(ty, span)? else {
            return Ok(None);
        };
        source.fields.sort_by_key(|field| {
            let key = source_spelling(&self.ctx.krate, field.name);
            key.and_then(array_index_key).unwrap_or(u32::MAX)
        });
        Ok(Some((record, source.fields)))
    }

    /// The type of the items `listed` takes from `fields`, in the call at `call`. `None`
    /// where the checker or a declaration has no type for the values.
    fn listed_type(
        &mut self,
        listed: Listed,
        fields: &[Field],
        call: SourceSpan,
    ) -> Option<TypeId> {
        let key_ty = self.ctx.krate.types.intern(Type::String);
        if listed == Listed::Key {
            return Some(key_ty);
        }
        if fields.is_empty() || self.checker_lists_untyped_values(call) {
            return None;
        }
        let members: Vec<TypeId> = fields
            .iter()
            .map(|field| self.field_read_type(field))
            .collect();
        let value_ty = self.union_of_member_types(&members);
        self.says_something(value_ty).then(|| {
            if listed == Listed::Value {
                value_ty
            } else {
                let entry = Type::Tuple(vec![key_ty, value_ty]);
                self.ctx.krate.types.intern(entry)
            }
        })
    }

    /// Whether the checker leaves the values the call at `call` lists without a type.
    fn checker_lists_untyped_values(&self, call: SourceSpan) -> bool {
        let Some(facts) = self.ts_facts else {
            return true;
        };
        let kind = |id| facts.types.get(id).map(|ty| &ty.kind);
        let listed = facts.type_at(&self.path, call.start, call.end);
        let Some(TsTypeKind::Array { element, .. }) = listed.map(|ty| &ty.kind) else {
            return true;
        };
        let value = match kind(*element) {
            Some(TsTypeKind::Tuple { elements, .. }) => {
                elements.last().and_then(|own| kind(own.ty))
            }
            other => other,
        };
        matches!(value, None | Some(TsTypeKind::Any | TsTypeKind::Unknown))
    }

    /// The list of what `listed` takes from each of `fields` of `receiver`. A property that
    /// may be absent is pushed by `statements`, where `receiver` has it, and so is what comes
    /// after one.
    fn listed_properties(
        &mut self,
        receiver: ExprId,
        (listed, item_ty): (Listed, TypeId),
        fields: &[Field],
        call: SourceSpan,
        (statements, body): (&mut Vec<Stmt>, &mut Body),
    ) -> ExprId {
        let span = self.span(call.start, call.end);
        let list_ty = self.ctx.krate.types.intern(Type::List(item_ty));
        let truth = self.ctx.krate.types.intern(Type::Bool);
        let length = self.ctx.krate.types.intern(Type::Float);
        let certain = fields.iter().take_while(|field| !field.optional).count();
        let mut items = Vec::new();
        for field in fields {
            let name = source_spelling(&self.ctx.krate, field.name);
            let name = name.unwrap_or_default().to_owned();
            let key = self.string_literal_expr(&name, call, body);
            let value_ty = self.field_read_type(field);
            let mut push = |kind, ty| body.push_expr(Expr { kind, ty, span });
            let read = ExprKind::Field {
                receiver,
                field: field.name,
            };
            let item = match listed {
                Listed::Key => key,
                Listed::Value => push(read, value_ty),
                Listed::Entry => {
                    let value = push(read, value_ty);
                    push(ExprKind::TupleLit(vec![key, value]), item_ty)
                }
            };
            items.push((key, item));
        }
        let later = items.split_off(certain);
        let first = items.into_iter().map(|(_, item)| item).collect();
        let push = |into: &mut Body, kind, ty| into.push_expr(Expr { kind, ty, span });
        let first = push(body, ExprKind::ListLit(first), list_ty);
        if later.is_empty() {
            return first;
        }
        let list = self.held_mutable(first, span, statements, body);
        for (field, (key, item)) in fields.iter().skip(certain).zip(later) {
            let added = Stmt::Expr(push(body, ExprKind::ListPush { list, item }, length));
            if !field.optional {
                statements.push(added);
                continue;
            }
            let has = ExprKind::DictContainsKey {
                dict: receiver,
                key,
                lookup: PropertyLookup::Enumerable,
            };
            let cond = push(body, has, truth);
            let then_block = body.push_block(span);
            body.push_stmt_to_block(then_block, added);
            statements.push(Stmt::If {
                cond,
                then_block,
                else_block: None,
            });
        }
        list
    }

    /// A new local that `statements` give `value`, which they go on to change.
    fn held_mutable(
        &mut self,
        value: ExprId,
        span: Span,
        statements: &mut Vec<Stmt>,
        body: &mut Body,
    ) -> ExprId {
        let ty = Self::expr_ty(body, value);
        let name = self.intern_synthesized_name("__smelt_listed");
        let local = body.push_local(LocalDecl {
            name: Some(name),
            ty,
            mutable: true,
            span,
        });
        let pat = body.push_pattern(Pattern::Binding(local));
        let value = Some(value);
        statements.push(Stmt::Let { pat, ty, value });
        body.push_expr(Expr {
            kind: ExprKind::Local(local),
            ty,
            span,
        })
    }
}
