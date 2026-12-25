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
        let held = self.borrowed_operand(operand)?;
        if matches!(self.mir.types.get(ty), Some(Type::Int)) {
            return Ok(format!("&({} as f64)", held.delimited()));
        }
        if is_format_scalar(&self.mir.types, ty) {
            // The runtime formats a JavaScript number, whatever integer holds it.
            let value = match self.mir.types.get(ty) {
                Some(Type::Optional(inner, _))
                    if matches!(self.mir.types.get(*inner), Some(Type::Int)) =>
                {
                    format!("&{}.map(|smelt_value| smelt_value as f64)", held.tight())
                }
                _ => format!("&{}", held.tight()),
            };
            return Ok(match self.mir.types.get(ty) {
                Some(Type::Optional(_, Absence::Null)) => format!("&SmeltFormatNullable({value})"),
                _ => value,
            });
        }
        if matches!(self.mir.types.get(ty), Some(Type::Unknown)) {
            return Ok(format!("&{}", held.tight()));
        }
        let inspectable = self.type_is_console_inspectable(ty);
        // A union behind an optional layer says its string through its erasure.
        let layered = first && matches!(self.mir.types.get(ty), Some(Type::Optional(..)));
        if inspectable && !layered && !self.needs_inspector(ty, &[]) {
            let text = self
                .concrete_union_members(ty)
                .filter(|_| first)
                .and_then(|members| {
                    let is_text =
                        |member: &TypeId| self.mir.types.get(*member) == Some(&Type::String);
                    members.iter().position(is_text)
                });
            return Ok(text.map_or_else(
                || format!("&SmeltFormatValue(&{})", held.tight()),
                |arm| {
                    format!(
                        "&SmeltFormatUnion {{ value: &{}, text: |smelt_value| if let {}::M{arm}(smelt_text) = smelt_value {{ Some(smelt_text) }} else {{ None }} }}",
                        held.tight(),
                        self.context.union_name(self.mir, ty)
                    )
                },
            ));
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
            "&SmeltFormatObject {{ value: &{}, plain: |smelt_value: &{rust_type}| {plain}, erased: |smelt_value: {rust_type}| {erased} }}",
            held.tight()
        ))
    }

    /// `operand` where it is only borrowed: a local by its name, without the
    /// clone a value of its own takes.
    fn borrowed_operand(&self, operand: &Operand) -> Result<RustExpr, EmitError> {
        if let Some(place @ Place::Local(_)) = operand.place() {
            let name = self.place_expr(place)?;
            let text = name.clone().into_string();
            if text.chars().all(|ch| ch.is_alphanumeric() || ch == '_') {
                return Ok(name);
            }
        }
        self.operand_expr(operand)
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
        let value = format!("&{}", self.borrowed_operand(operand)?.tight());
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
