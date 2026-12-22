//! Emission of [`Rvalue::PresentValue`]: a value that may be absent, used where
//! JavaScript needs an object.

use super::*;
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
        message: &str,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let mut present_ty = self.operand_ty(value)?;
        // A record's entry: the lookup answers whether there is one.
        if let Some(entry) = self.optional_element_read_expr(value, present_ty)? {
            let mut present = present_or_throw(&entry, message);
            while let Some(Type::Optional(inner, _)) = self.mir.types.get(present_ty)
                && present_ty != dest_ty
            {
                present_ty = *inner;
                present = present_or_throw(&present, message);
            }
            if present_ty == dest_ty {
                return Ok(present);
            }
            return self.rendered_at_type(&present, present_ty, dest_ty, &self.render_scope());
        }
        if self.mir.types.get(present_ty) == Some(&Type::Unknown) {
            let present = self.carrier_expr(
                self.carrier()?,
                &RustExpr::chain(format!(
                    "smelt_present_erased({}, {message:?})",
                    self.operand_expr(value)?.cloned_value().delimited()
                )),
            );
            return self.rendered_at_type(&present, present_ty, dest_ty, &self.render_scope());
        }
        let mut present = self.operand_expr(value)?;
        while let Some(Type::Optional(inner, _)) = self.mir.types.get(present_ty)
            && present_ty != dest_ty
        {
            present_ty = *inner;
            present = present_or_throw(&present, message);
        }
        if present_ty == dest_ty {
            return Ok(present);
        }
        self.rendered_at_type(&present, present_ty, dest_ty, &self.render_scope())
    }
}

/// The value of the optional `value`, or a throw of the `TypeError` `message`.
fn present_or_throw(value: &RustExpr, message: &str) -> RustExpr {
    value.postfix(format!(
        ".unwrap_or_else(|| smelt_throw_absent({message:?}))"
    ))
}
