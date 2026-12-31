//! Emission of [`Rvalue::PresentValue`]: a value that may be absent, used where
//! JavaScript needs an object.

use super::*;
use crate::runtime_demand::Need;
use crate::rust::RustExpr;

impl FunctionEmitter<'_> {
    /// `value` at `dest_ty`, or the `TypeError` (`message`) JavaScript throws
    /// for an absent one.
    ///
    /// An optional unwraps down to `dest_ty` (`unwrap_or_else`, which diverges on the absent
    /// path, so nothing is defaulted); an erased value carries its absence in
    /// its tag and is tested there. Any other operand cannot be absent.
    pub(super) fn present_value_expr(
        &self,
        value: &Operand,
        message: &smelt_hir::AbsentMessage,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        // `null` or `undefined` itself, whatever type the source asserts of it.
        if let Operand::Const(Constant::None | Constant::Undefined) = value {
            return Ok(RustExpr::atom(format!(
                "smelt_throw_absent({:?})",
                message.of(smelt_hir::Absence::Null)
            )));
        }
        let mut present_ty = self.operand_ty(value)?;
        // A record's entry: the lookup answers whether there is one.
        if let Some(entry) = self.optional_element_read_expr(value, present_ty)? {
            let mut present = present_or_throw(&entry, message.of(smelt_hir::Absence::Undefined));
            while let Some(Type::Optional(inner, absence)) = self.mir.types.get(present_ty)
                && present_ty != dest_ty
            {
                present_ty = *inner;
                present = present_or_throw(&present, message.of(*absence));
            }
            if present_ty == dest_ty {
                return Ok(present);
            }
            return self.rendered_at_type(&present, present_ty, dest_ty, &self.render_scope());
        }
        if self.mir.types.get(present_ty) == Some(&Type::Unknown)
            && let Some(key) = &message.searched
        {
            let present = RustExpr::atom(format!(
                "{{ let smelt_value = {}; smelt_check_in_operand(&smelt_value, {key:?}); smelt_value }}",
                self.operand_expr(value)?.cloned_value().delimited(),
            ));
            return self.rendered_at_type(&present, present_ty, dest_ty, &self.render_scope());
        }
        if self.mir.types.get(present_ty) == Some(&Type::Unknown)
            && let Some(null) = &message.null
        {
            let present = RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                "match {value} {{ SmeltUnknown::Null => smelt_throw_absent({null:?}), SmeltUnknown::Undefined => smelt_throw_absent({undefined:?}), smelt_value => smelt_value }}",
                value = self.operand_expr(value)?.cloned_value().delimited(),
                undefined = message.of(smelt_hir::Absence::Undefined),
            )));
            return self.rendered_at_type(&present, present_ty, dest_ty, &self.render_scope());
        }
        if self.mir.types.get(present_ty) == Some(&Type::Unknown) {
            let present = self.carrier_expr(
                self.carrier()?,
                &RustExpr::chain(format!(
                    "smelt_present_erased({}, {:?})",
                    self.operand_expr(value)?.cloned_value().delimited(),
                    message.of(smelt_hir::Absence::Undefined)
                )),
            );
            return self.rendered_at_type(&present, present_ty, dest_ty, &self.render_scope());
        }
        // A missing element read as a `number` is the number hole.
        if self.mir.types.get(present_ty) == Some(&Type::Float) && present_ty == dest_ty {
            return Ok(RustExpr::atom(format!(
                "{{ let smelt_value: f64 = {}; if smelt_is_number_hole(smelt_value) {{ smelt_throw_absent({:?}) }} smelt_value }}",
                self.operand_expr(value)?.delimited(),
                message.of(smelt_hir::Absence::Undefined)
            )));
        }
        let mut present = self.callable_at_substituted_abi(value)?;
        while let Some(Type::Optional(inner, absence)) = self.mir.types.get(present_ty)
            && present_ty != dest_ty
        {
            present_ty = *inner;
            present = present_or_throw(&present, message.of(*absence));
        }
        if present_ty == dest_ty {
            return Ok(present);
        }
        self.rendered_at_type(&present, present_ty, dest_ty, &self.render_scope())
    }

    /// A reference to what the optional at `place`, of type `ty`, holds, or the
    /// `TypeError` (`message`) of an absent one.
    pub(super) fn present_reference(
        &self,
        (place, ty): (&RustExpr, TypeId),
        message: &smelt_hir::AbsentMessage,
    ) -> RustExpr {
        let mut held = ty;
        let mut present = place.clone();
        while let Some(Type::Optional(inner, absence)) = self.mir.types.get(held)
            && *absence != smelt_hir::Absence::Declined
        {
            held = *inner;
            present = present_or_throw(&present.postfix(".as_ref()"), message.of(*absence));
        }
        present
    }

    /// The record in `value`, which tells `null` from `undefined`, or the
    /// `TypeError` of using the one it holds.
    pub(super) fn present_record(&self, value: &RustExpr) -> RustExpr {
        self.context.note_emitted_need(Need::AbsentRead);
        let message = |absence: smelt_hir::Absence| {
            format!("Cannot read properties of {}", absence.js_text())
        };
        let defined = present_or_throw(value, &message(smelt_hir::Absence::Undefined));
        present_or_throw(&defined, &message(smelt_hir::Absence::Null))
    }
}

/// The value of the optional `value`, or a throw of the `TypeError` `message`.
fn present_or_throw(value: &RustExpr, message: &str) -> RustExpr {
    value
        .postfix(format!(
            ".unwrap_or_else(|| smelt_throw_absent({message:?}))"
        ))
        .owned()
}
