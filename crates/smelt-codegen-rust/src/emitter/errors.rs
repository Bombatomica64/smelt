//! Values of the type `Error` and of the other error classes of the language: how
//! one is made and how its properties are read. The runtime type is `SmeltError`
//! (`smelt-runtime`'s `error.rs`).

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::Operand;

use super::FunctionEmitter;
use crate::EmitError;
use crate::rust::RustExpr;

impl FunctionEmitter<'_> {
    /// Whether `ty` is `Error` or another error class of the language.
    pub(super) fn is_error_type(&self, ty: TypeId) -> bool {
        matches!(
            self.mir.types.get(ty),
            Some(Type::Class { name, .. })
                if crate::stdlib::stdlib_class_of_class_symbol(self.mir, *name)
                    == Some(smelt_stdlib::StdlibClass::Error)
        )
    }

    /// `new TypeError(message, { cause })`.
    pub(super) fn error_new_expr(
        &self,
        class_name: &str,
        message: &Operand,
        names: &[String],
        values: &[Operand],
    ) -> Result<RustExpr, EmitError> {
        let message = self.value_at_type(message, self.type_id(Type::String)?)?;
        let made = RustExpr::chain(format!(
            "SmeltError::new({class_name:?}, {})",
            message.delimited()
        ));
        names
            .iter()
            .zip(values)
            .try_fold(made, |error, (name, value)| {
                let value = self.erase(value)?;
                Ok(error.postfix(format!(".with({name:?}, {})", value.delimited())))
            })
            .map(RustExpr::owned)
    }

    /// The type of the property `field` of an error that is no text.
    pub(super) fn error_field_type(&self, field: Symbol) -> Result<TypeId, EmitError> {
        if self.symbol_source_name(field)? == "stack" {
            let text = self.type_id(Type::String)?;
            return self.type_id(Type::Optional(text, smelt_hir::Absence::Undefined));
        }
        self.type_id(Type::Unknown)
    }

    /// The property `field` of the error `receiver`, at [`Self::error_field_type`].
    pub(super) fn error_field_expr(
        &self,
        receiver: &RustExpr,
        field: Symbol,
    ) -> Result<RustExpr, EmitError> {
        Ok(match self.symbol_source_name(field)? {
            "stack" => receiver.postfix(".stack()"),
            name => receiver.postfix(format!(".property({name:?})")),
        })
    }
}
