//! Emission of property attributes: `Object.defineProperty` and its kin, and the
//! descriptors that read them back.
//!
//! The attributes live in the runtime's identity-keyed table (`property_attributes.rs`
//! there), so each value is handed over erased: its erased form is a view of the same
//! object.

use smelt_hir::Type;
use smelt_mir::Operand;

use super::{EmitError, FunctionEmitter};
use crate::rust::RustExpr;

impl FunctionEmitter<'_> {
    /// `operand` erased, as a text a call takes.
    fn erased_argument(&self, operand: &Operand) -> Result<RustExpr, EmitError> {
        let unknown_ty = self.type_id(Type::Unknown)?;
        self.value_at_type(operand, unknown_ty)
    }

    /// The text of the property key `key`.
    fn property_key_argument(&self, key: &Operand) -> Result<RustExpr, EmitError> {
        self.property_key_to_string_expr(&self.operand_expr(key)?, self.operand_ty(key)?)
    }

    /// `Object.defineProperty(target, key, descriptor)`, or with `reflects` the function
    /// of `Reflect`.
    pub(super) fn define_property_expr(
        &self,
        target: &Operand,
        key: &Operand,
        descriptor: &Operand,
        reflects: bool,
    ) -> Result<RustExpr, EmitError> {
        let (helper, borrow) = if reflects {
            ("smelt_reflect_define_property", "&")
        } else {
            ("smelt_define_property", "")
        };
        let target = self.erased_argument(target)?;
        let descriptor = self.erased_argument(descriptor)?;
        Ok(RustExpr::chain(format!(
            "{helper}({borrow}{}, {}, &{})",
            target.delimited(),
            self.property_key_argument(key)?.delimited(),
            descriptor.tight()
        )))
    }

    /// `Object.defineProperties(target, descriptors)`.
    pub(super) fn define_properties_expr(
        &self,
        target: &Operand,
        descriptors: &Operand,
    ) -> Result<RustExpr, EmitError> {
        Ok(RustExpr::chain(format!(
            "smelt_define_properties({}, &{})",
            self.erased_argument(target)?.delimited(),
            self.erased_argument(descriptors)?.tight()
        )))
    }

    /// The descriptor of the property `key` of `object`, or of every one it owns.
    pub(super) fn property_descriptor_expr(
        &self,
        object: &Operand,
        key: Option<&Operand>,
        reflects: bool,
    ) -> Result<RustExpr, EmitError> {
        let object = self.erased_argument(object)?;
        let Some(key) = key else {
            return Ok(RustExpr::chain(format!(
                "smelt_own_property_descriptors(&{})",
                object.tight()
            )));
        };
        let helper = if reflects {
            "smelt_reflect_own_property_descriptor"
        } else {
            "smelt_own_property_descriptor"
        };
        Ok(RustExpr::chain(format!(
            "{helper}(&{}, {})",
            object.tight(),
            self.property_key_argument(key)?.delimited()
        )))
    }

    /// Whether `object` has the own property `key`, and that one lacks the attribute the
    /// runtime names `attribute`, or where it does not ask what it `lacks`, has it.
    pub(super) fn property_attribute_expr(
        &self,
        object: &Operand,
        key: &Operand,
        attribute: &str,
        lacks: bool,
    ) -> Result<RustExpr, EmitError> {
        Ok(RustExpr::loose(format!(
            "smelt_own_property_lacks(&{}, {}, {attribute}) == Some({lacks})",
            self.erased_argument(object)?.tight(),
            self.property_key_argument(key)?.delimited()
        )))
    }
}
