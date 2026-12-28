//! The emitted clock: `Date.now()` and the timezone offset, their mock overrides
//! and the timezone context.

use super::*;
use crate::rust::RustExpr;

impl FunctionEmitter<'_> {
    /// `Date.now()`.
    pub(super) fn date_now_expr(&self, dest_ty: TypeId) -> Result<RustExpr, EmitError> {
        // One timeline with the timers, and a `vi.setSystemTime(...)` override
        // wins (the runtime's `clock.rs`).
        let text = RustExpr::chain(format!(
            "{}()",
            smelt_stdlib::runtime_symbols::timers::DATE_NOW
        ));
        if self.mir.types.get(dest_ty) == Some(&Type::Float) {
            // The clock always has a time, so there is no `NaN` to look for.
            return Ok(RustExpr::cast(format!("{} as f64", text.tight())));
        }
        self.date_timestamp_result_expr(&text, dest_ty)
    }

    /// Pin `Date.now()` to a timestamp.
    pub(super) fn date_set_now_expr(
        &self,
        timestamp: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        Ok(RustExpr::atom(format!(
            "{{ SMELT_DATE_NOW.with(|smelt_value| smelt_value.set(Some(({}) as i64))); {} }}",
            self.date_timestamp_expr(timestamp)?.delimited(),
            self.default_value(dest_ty)?.delimited()
        )))
    }

    /// Remove a pinned `Date.now()`.
    pub(super) fn date_reset_now_expr(&self, dest_ty: TypeId) -> Result<RustExpr, EmitError> {
        Ok(RustExpr::atom(format!(
            "{{ SMELT_DATE_NOW.with(|smelt_value| smelt_value.set(None)); {} }}",
            self.default_value(dest_ty)?.delimited()
        )))
    }

    /// Pin the timezone offset.
    pub(super) fn date_set_timezone_offset_expr(
        &self,
        offset: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        Ok(RustExpr::atom(format!(
            "{{ SMELT_DATE_TIMEZONE_OFFSET.with(|smelt_value| smelt_value.set(Some({}))); {} }}",
            self.value_at_type(offset, self.type_id(Type::Float)?)?
                .delimited(),
            self.default_value(dest_ty)?.delimited()
        )))
    }

    /// Remove a pinned timezone offset.
    pub(super) fn date_reset_timezone_offset_expr(
        &self,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        Ok(RustExpr::atom(format!(
            "{{ SMELT_DATE_TIMEZONE_OFFSET.with(|smelt_value| smelt_value.set(None)); {} }}",
            self.default_value(dest_ty)?.delimited()
        )))
    }
}
