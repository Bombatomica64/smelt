//! Values of the type `Error` and of the other error classes of the language: how
//! one is made and how its properties are read. The runtime type is `SmeltError`
//! (`smelt-runtime`'s `error.rs`).

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::Operand;

use super::FunctionEmitter;
use crate::EmitError;
use crate::rust::RustExpr;

impl FunctionEmitter<'_> {
    /// Whether `ty` is a host class whose values are handles on the one object they
    /// are (`StdlibClass::is_object_handle`): an error, an abort signal.
    pub(super) fn is_object_handle_type(&self, ty: TypeId) -> bool {
        matches!(
            self.mir.types.get(ty),
            Some(Type::Class { name, .. })
                if crate::stdlib::stdlib_class_of_class_symbol(self.mir, *name)
                    .is_some_and(smelt_stdlib::StdlibClass::is_object_handle)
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
        let text = self.value_at_type(message, self.type_id(Type::String)?)?;
        let made = RustExpr::chain(format!(
            "SmeltError::new({class_name:?}, {})",
            text.delimited()
        ));
        names
            .iter()
            .zip(values)
            .try_fold(made, |error, (name, value)| {
                let held = self.erase(value)?;
                Ok(error.postfix(format!(".with({name:?}, {})", held.delimited())))
            })
            .map(RustExpr::owned)
    }

    /// The type of a property `field` of such a class that no table types.
    pub(super) fn handle_field_type(&self, field: Symbol) -> Result<TypeId, EmitError> {
        if self.symbol_source_name(field)? == "stack" {
            let text = self.type_id(Type::String)?;
            return self.type_id(Type::Optional(text, smelt_hir::Absence::Undefined));
        }
        self.type_id(Type::Unknown)
    }

    /// The property `field` of `receiver`, at [`Self::handle_field_type`].
    pub(super) fn handle_field_expr(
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
