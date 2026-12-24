//! Object literals stored where a record with an int32 is declared.
//!
//! A literal takes its record's type where it is written, if each value fits
//! its field. Whether a `number` fits an int32 is only known here, so such a
//! literal is still a dictionary, an erased one when its values have several
//! types. Once every value is proven it is the record itself:
//! `const p: Labelled = { column: 7, label: "a" }` builds a `Labelled`.

use std::collections::HashMap;

use smelt_hir::type_normalize::peel_optional;
use smelt_hir::{Body, ExprId, ExprKind, LocalId, Type, TypeId};

use super::records::Records;
use super::{Slot, expr_at, int32_slot};
use crate::SmeltError;
use crate::lowering::ModuleBuilder;

impl ModuleBuilder<'_> {
    /// Types `value` as the record of `slot`, when that reaches an int32 and
    /// `value` is a literal it can be built from. The caller has proven every
    /// int32 in it.
    pub(super) fn type_int32_literal(
        &mut self,
        body: &mut Body,
        value: ExprId,
        slot: TypeId,
        records: &Records,
        refined: &HashMap<LocalId, (i128, i128)>,
    ) -> Result<(), SmeltError> {
        let types = &self.ctx.krate.types;
        let dictionary = matches!(types.get(expr_at(body, value).ty), Some(Type::Dict(..)));
        let mut literals = Vec::new();
        if !dictionary
            || !records.holds(types, slot)
            || !self.int32_literal_records(body, value, slot, &mut literals)
        {
            return Ok(());
        }
        for (literal, record) in literals {
            let index = literal.0 as usize;
            let ExprKind::DictLit(mut entries) = body.exprs[index].kind.clone() else {
                continue;
            };
            let Some(&Type::Class { name, .. }) = self.ctx.krate.types.get(record) else {
                continue;
            };
            for (key, part) in &mut entries {
                if let Some(text) = Self::int32_key_text(body, *key)
                    && let Some(Slot::Of(ty, place)) = self.int32_field_slot(records, name, &text)
                    && int32_slot(&self.ctx.krate.types, ty).is_some()
                {
                    *part = self.int32_store(body, *part, &place, refined)?;
                }
            }
            let expr = &mut body.exprs[index];
            expr.kind = ExprKind::DictLit(entries);
            expr.ty = record;
        }
        Ok(())
    }

    /// Whether the literal `value` writes exactly a value of the record of
    /// `slot`. Collects it, and the literals inside it that become records too.
    fn int32_literal_records(
        &mut self,
        body: &Body,
        value: ExprId,
        slot: TypeId,
        found: &mut Vec<(ExprId, TypeId)>,
    ) -> bool {
        let types = &self.ctx.krate.types;
        let record = peel_optional(types, slot).0;
        let ExprKind::DictLit(entries) = &expr_at(body, value).kind else {
            return false;
        };
        if self.alias_body_erased(record) {
            return false;
        }
        let Some(fields) = self.contextual_record_literal_fields(record) else {
            return false;
        };
        let mut written = Vec::new();
        for (key, part) in entries {
            let Some(text) = Self::int32_key_text(body, *key) else {
                return false;
            };
            let Some(field) = fields
                .iter()
                .find(|field| self.source_symbol(field.name) == text)
            else {
                return false;
            };
            // At this record's type arguments: `v` of a `Tag<string>` is a `string`.
            let Ok(ty) = self.class_field_type(record, field.name) else {
                return false;
            };
            // The literal inside first: a dictionary may also be converted to
            // the record, and would then stay one.
            let known = found.len();
            let fits = int32_slot(&self.ctx.krate.types, ty).is_some()
                || self.int32_literal_records(body, *part, ty, found)
                || {
                    found.truncate(known);
                    Self::accessor_marker_pairs(body, *part).is_none()
                        && self.contextual_record_field_assignable(expr_at(body, *part).ty, ty)
                };
            if !fits {
                return false;
            }
            written.push(field.name);
        }
        let complete = fields
            .iter()
            .all(|field| field.optional || written.contains(&field.name));
        if complete {
            found.push((value, record));
        }
        complete
    }
}
