//! `console` calls whose first argument is a format string (`util.format`).
//!
//! The frontend applies a format written in the call: every directive becomes a
//! conversion of its argument, and what is left here is the text of one argument
//! under one directive ([`FunctionEmitter::console_directive`]). A format only the
//! running program knows is applied by the runtime (`smelt_console_format`), which
//! gets each argument by reference as a `SmeltFormatArg` and asks it for a text
//! only where the format has a directive for it.

use super::console_inspect::is_printed_scalar;
use super::{EmitError, FunctionEmitter};
use crate::runtime_demand::Need;
use crate::rust::RustExpr;
use smelt_hir::{Absence, ConsoleDirective, Type, TypeId, TypeInterner};
use smelt_mir::{AbsentSpelling, Operand, Place};

/// Whether the runtime writes a `ty` under every directive without erasing it
/// (`impl SmeltFormatArg`): a primitive, or an optional of one.
pub(crate) fn is_format_scalar(types: &TypeInterner, ty: TypeId) -> bool {
    let scalar = |found: &Type| is_printed_scalar(found) || matches!(found, Type::BigInt);
    match types.get(ty) {
        Some(Type::Optional(inner, _)) => types.get(*inner).is_some_and(scalar),
        Some(found) => scalar(found),
        None => false,
    }
}

impl FunctionEmitter<'_> {
    /// `console.log(first, ..)`, or with `stderr` `console.error`, where `first`
    /// may be a format.
    pub(super) fn console_format_call(
        &self,
        stderr: bool,
        args: &[Operand],
    ) -> Result<super::call::RenderedCall, EmitError> {
        self.context.mark_console_inspect_used();
        let rendered = args
            .iter()
            .enumerate()
            .map(|(place, arg)| self.format_arg(arg, place == 0))
            .collect::<Result<Vec<_>, _>>()?
            .join(", ");
        Ok(RustExpr::atom(format!(
            "{{ smelt_console_format({stderr}, &[{rendered}]); }}"
        ))
        .into())
    }

    /// `operand` as a `&dyn SmeltFormatArg`; the `first` one may be the format.
    fn format_arg(&self, operand: &Operand, first: bool) -> Result<String, EmitError> {
        let ty = self.operand_ty(operand)?;
        match self.mir.types.get(ty) {
            Some(Type::None(Absence::Null)) => {
                return Ok("&SmeltFormatNullable::<()>(&None)".to_owned());
            }
            Some(Type::None(_)) => return Ok("&()".to_owned()),
            _ => {}
        }
        if is_format_scalar(&self.mir.types, ty) {
            return self.scalar_format_arg(operand, ty);
        }
        let held = self.operand_reference(operand)?;
        if matches!(self.mir.types.get(ty), Some(Type::Unknown)) {
            return Ok(held);
        }
        let inspectable = self.type_is_console_inspectable(ty);
        if let Some(shown) = self.typed_format_arg(ty, &held) {
            return Ok(match self.format_text_of(ty, &held).filter(|_| first) {
                Some(text) => format!("&SmeltFormatFirst({shown}, {text})"),
                None => shown,
            });
        }
        let erased = self
            .erase_rendered(&RustExpr::path("smelt_value"), ty)?
            .into_string();
        let plain = if inspectable {
            self.console_text_of(ty, "smelt_value")?
        } else {
            let own = self.erase_rendered(&RustExpr::path("smelt_value").cloned_value(), ty)?;
            if self.console_draws_erased(ty) {
                format!("SmeltInspect::smelt_console_text(&{})", own.tight())
            } else {
                format!("{}.to_string()", own.tight())
            }
        };
        let rust_type = self.rendered_type(ty)?;
        Ok(format!(
            "&SmeltFormatObject {{ value: {held}, plain: |smelt_value: &{rust_type}| {plain}, erased: |smelt_value: {rust_type}| {erased} }}"
        ))
    }

    /// `operand` of the scalar type `ty` (`is_format_scalar`) as an argument. The
    /// runtime formats a JavaScript number, whatever integer holds it.
    fn scalar_format_arg(&self, operand: &Operand, ty: TypeId) -> Result<String, EmitError> {
        let int = |found: TypeId| matches!(self.mir.types.get(found), Some(Type::Int));
        if int(ty) {
            let value = self.operand_expr(operand)?;
            return Ok(format!("&({} as f64)", value.delimited()));
        }
        let held = self.operand_reference(operand)?;
        Ok(match self.mir.types.get(ty) {
            Some(&Type::Optional(inner, absence)) => {
                let value = if int(inner) {
                    format!(
                        "&{}.map(|smelt_value| smelt_value as f64)",
                        held.trim_start_matches('&')
                    )
                } else {
                    held
                };
                match absence {
                    Absence::Null => format!("&SmeltFormatNullable({value})"),
                    Absence::Undefined => value,
                }
            }
            _ => held,
        })
    }

    /// `held` of type `ty` as an argument drawn by the impls of its own type;
    /// `None` where they do not say its text (`emitter::absent_value`).
    fn typed_format_arg(&self, ty: TypeId, held: &str) -> Option<String> {
        let own = |found: TypeId| {
            self.type_is_console_inspectable(found) && !self.needs_inspector(found, &[])
        };
        if own(ty) {
            return Some(format!("&SmeltFormatValue({held})"));
        }
        match self.mir.types.get(ty) {
            Some(&Type::Optional(inner, Absence::Null)) if own(inner) => Some(format!(
                "&SmeltFormatNullable(&{}.as_ref().map(SmeltFormatValue))",
                held.trim_start_matches('&')
            )),
            _ => None,
        }
    }

    /// The string `held` holds where its type `ty` is a union with a string arm.
    fn format_text_of(&self, ty: TypeId, held: &str) -> Option<String> {
        let mut union = ty;
        let mut layers = 0_usize;
        while let Some(&Type::Optional(inner, _)) = self.mir.types.get(union) {
            union = inner;
            layers = layers.saturating_add(1);
        }
        let arm = self
            .concrete_union_members(union)?
            .iter()
            .position(|member| self.mir.types.get(*member) == Some(&Type::String))?;
        Some(format!(
            "if let {}{}::M{arm}(smelt_text){} = {held} {{ Some(smelt_text) }} else {{ None }}",
            "Some(".repeat(layers),
            self.context.union_name(self.mir, union),
            ")".repeat(layers)
        ))
    }

    /// A reference to `operand`: a local by its name, without the clone a value
    /// of its own takes, and as it is where its binding is a reference already.
    fn operand_reference(&self, operand: &Operand) -> Result<String, EmitError> {
        if let Some(place @ Place::Local(_)) = operand.place() {
            let name = self.place_expr(place)?.into_string();
            if name.chars().all(|ch| ch.is_alphanumeric() || ch == '_') {
                return Ok(if self.local_binding_is_borrowed(place)? {
                    name
                } else {
                    format!("&{name}")
                });
            }
        }
        Ok(format!("&{}", self.operand_expr(operand)?.tight()))
    }

    /// The text of `operand` under `directive`.
    pub(super) fn console_directive(
        &self,
        directive: ConsoleDirective,
        operand: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let ty = self.operand_ty(operand)?;
        let text = if is_format_scalar(&self.mir.types, ty) && directive == ConsoleDirective::Text {
            let (format, value) = self.console_arg(operand, AbsentSpelling::Undefined)?;
            format!("format!(\"{format}\", {value})")
        } else if let Some(drawn) = self.drawn_directive(directive, operand, ty)? {
            drawn
        } else {
            self.context.mark_console_inspect_used();
            format!(
                "SmeltFormatArg::smelt_directive({}, {:?})",
                self.format_arg(operand, false)?,
                directive.letter()
            )
        };
        Ok(RustExpr::chain(self.text_from_string(&text)))
    }

    /// `operand` drawn by `util.inspect` at its own type; `None` where the
    /// directive converts it, or where only its erased value can say what it is.
    fn drawn_directive(
        &self,
        directive: ConsoleDirective,
        operand: &Operand,
        ty: TypeId,
    ) -> Result<Option<String>, EmitError> {
        let style = match directive {
            ConsoleDirective::Text => "Shallow",
            ConsoleDirective::Object => "Console",
            ConsoleDirective::Hidden => "Hidden",
            ConsoleDirective::Number
            | ConsoleDirective::Integer
            | ConsoleDirective::Float
            | ConsoleDirective::Json => return Ok(None),
        };
        let erased_text = directive == ConsoleDirective::Text
            && self.context.demand().has(Need::ConsoleFormatObject)
            && matches!(
                self.mir.types.get(ty),
                Some(Type::Unknown | Type::Union(_) | Type::Optional(..) | Type::TypeParam { .. })
            );
        if erased_text || !self.type_is_console_inspectable(ty) {
            return Ok(None);
        }
        self.context.mark_console_inspect_used();
        let value = self.operand_reference(operand)?;
        if is_format_scalar(&self.mir.types, ty) {
            return Ok(Some(match self.console_inspector(ty)? {
                Some(inspector) => {
                    format!("({inspector})({value}, &mut SmeltInspectContext::default(), 0)")
                }
                None => format!(
                    "SmeltInspect::smelt_inspect({value}, &mut SmeltInspectContext::default(), 0)"
                ),
            }));
        }
        Ok(Some(match self.console_inspector(ty)? {
            Some(inspector) => format!(
                "smelt_inspect_styled(&SmeltInspectWith {{ value: {value}, inspect: &{inspector} }}, SmeltInspectStyle::{style})"
            ),
            None => format!("smelt_inspect_styled({value}, SmeltInspectStyle::{style})"),
        }))
    }
}
