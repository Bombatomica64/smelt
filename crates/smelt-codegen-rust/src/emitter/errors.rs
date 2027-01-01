//! Values of the type `Error` and of the other error classes of the language: how
//! one is made and how its properties are read. The runtime type is `SmeltError`
//! (`smelt-runtime`'s `error.rs`).

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::{Operand, Place};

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
        options: Option<&Operand>,
    ) -> Result<RustExpr, EmitError> {
        let text = self.value_at_type(message, self.type_id(Type::String)?)?;
        if class_name == "DOMException"
            && let [given] = values
        {
            let given_name = self.value_at_type(given, self.type_id(Type::String)?)?;
            return Ok(RustExpr::chain(format!(
                "smelt_dom_exception({}, {})",
                given_name.delimited(),
                text.delimited()
            ))
            .owned());
        }
        let made = RustExpr::chain(format!(
            "SmeltError::new({class_name:?}, {})",
            text.delimited()
        ));
        let erased_options = options.map(|given| self.erase(given)).transpose()?;
        names
            .iter()
            .zip(values)
            .try_fold(made, |error, (name, value)| {
                let held = self.erase(value)?;
                Ok(error.postfix(format!(".with({name:?}, {})", held.delimited())))
            })
            .map(|error| match erased_options {
                Some(given) => error.postfix(format!(".with_options({})", given.delimited())),
                None => error,
            })
            .map(RustExpr::owned)
    }

    /// Writes the `stack` of an error of the program's own class, `made`, where it is
    /// still the empty text its built-in base gave it.
    ///
    /// Only the constructor `new` ran does it, last: the text begins with the name the
    /// instance was given, which a base constructor does not know yet.
    pub(super) fn fill_error_stack(
        &self,
        made: &Operand,
        out: &mut String,
    ) -> Result<(), EmitError> {
        let (Operand::Copy(Place::Local(base)) | Operand::Move(Place::Local(base))) = made else {
            return Ok(());
        };
        let Some(Type::Class { name: of, .. }) = self.mir.types.get(self.operand_ty(made)?) else {
            return Ok(());
        };
        let Some(class) = crate::classes::find_class(self.mir, *of) else {
            return Ok(());
        };
        if self.is_base_initializer_receiver(*base)
            || !smelt_mir::presence::has_built_in_base(self.mir, class)
        {
            return Ok(());
        }
        let fields = crate::classes::effective_class_fields(self.mir, class);
        let slot = |wanted: &str| {
            let named = |field: &&smelt_mir::MirField| {
                self.symbol_source_name(field.name)
                    .is_ok_and(|own| own == wanted)
            };
            fields.iter().find(named).map(|field| field.name)
        };
        let place = |field| Place::Field { base: *base, field };
        // An accessor may answer the name, which has no slot then.
        let answers_name =
            slot("name").or_else(|| self.mir.symbols.lookup_rendered("name", "name"));
        let (Some(stack_slot), Some(name_slot), Some(message_slot)) =
            (slot("stack"), answers_name, slot("message"))
        else {
            return Ok(());
        };
        let stack = place(stack_slot);
        let held = self.place_expr(&stack)?;
        let text = |field| match self.descriptor_getter_expr(*base, field)? {
            Some(read) => Ok(read),
            None => self.place_expr(&place(field)),
        };
        let (name, message) = (text(name_slot)?, text(message_slot)?);
        let is_optional = matches!(
            self.mir.types.get(self.place_ty(&stack)?),
            Some(Type::Optional(..))
        );
        let (unwritten, wrap) = if is_optional {
            ("as_ref().is_some_and(JsString::is_empty)", "Some")
        } else {
            ("is_empty()", "")
        };
        out.push_str(&format!(
            "    if {}.{unwritten} {{ let smelt_stack = smelt_error_stack(&{}, &{}); {} = {wrap}(smelt_stack); }}\n",
            held.tight(),
            name.tight(),
            message.tight(),
            self.assignment_place_expr(&stack)?.delimited(),
        ));
        Ok(())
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
