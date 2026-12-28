//! `console` calls whose first argument is a format string (`util.format`).
//!
//! The frontend applies a format written in the call: every directive becomes a
//! conversion of its argument, and what is left here is the text of one argument
//! under one directive ([`FunctionEmitter::console_directive`]). A format only the
//! running program knows is applied by the runtime (`smelt_console_format`), which
//! gets each argument as a `SmeltFormatArg`: a primitive as itself, anything else
//! by reference.
//!
//! No value is erased for it. A record, list or class is drawn and converted
//! (`%j`, `%d`) by the walk `console.log` draws it with, `SmeltInspect`, in a
//! style of its own (`SmeltInspectStyle`), so a program without erased values
//! stays one. Only what `console.log` itself prints erased is erased here, when
//! it is drawn (`SmeltInspectErased`): a text or a number beside it in a union
//! is read as itself.

use super::console_inspect::is_printed_scalar;
use super::{EmitError, FunctionEmitter};
use crate::runtime_demand::Need;
use crate::rust::RustExpr;
use smelt_hir::{Absence, ConsoleDirective, Type, TypeId, TypeInterner};
use smelt_mir::{AbsentSpelling, HirOrigin, Mir, MirClass, MirFunction, Operand, Place};

/// Whether the runtime formats every value of `ty` as a primitive: one, or an
/// optional or a union of them.
pub(crate) fn is_format_scalar(types: &TypeInterner, ty: TypeId) -> bool {
    match types.get(ty) {
        Some(Type::Optional(inner, _)) => is_format_scalar(types, *inner),
        Some(Type::Union(arms)) => arms.iter().all(|arm| is_format_scalar(types, *arm)),
        Some(found) => is_printed_scalar(found) || matches!(found, Type::BigInt),
        None => false,
    }
}

/// Whether a `ty` is one object under every directive: `%s`, `%j`, `%O` and
/// `%o` draw it by one call, without a `SmeltFormatArg`.
pub(crate) fn is_format_object(types: &TypeInterner, ty: TypeId) -> bool {
    matches!(
        types.get(ty),
        Some(
            Type::List(_)
                | Type::Tuple(_)
                | Type::Set(_)
                | Type::Dict(..)
                | Type::JsMap(..)
                | Type::Class { .. }
        )
    )
}

/// Whether a type parameter is among the values of `ty`: only the running
/// program knows whether one is a primitive.
fn is_format_generic(types: &TypeInterner, ty: TypeId) -> bool {
    match types.get(ty) {
        Some(Type::Optional(inner, _)) => is_format_generic(types, *inner),
        Some(Type::Union(arms)) => arms.iter().any(|arm| is_format_generic(types, *arm)),
        Some(Type::TypeParam { .. }) => true,
        _ => false,
    }
}

/// Whether `directive` draws an [object](is_format_object) by one call.
pub(crate) const fn is_drawn_directive(directive: ConsoleDirective) -> bool {
    matches!(
        directive,
        ConsoleDirective::Text
            | ConsoleDirective::Object
            | ConsoleDirective::Hidden
            | ConsoleDirective::Json
    )
}

/// The name of a `[Symbol.toPrimitive]` method.
const TO_PRIMITIVE: &str = smelt_stdlib::runtime_symbols::markers::SMELT_SYMBOL_TO_PRIMITIVE;

/// A method by which an instance of a class converts itself under a directive.
pub(crate) struct OwnConversion<'mir> {
    /// Its source name.
    name: &'static str,
    /// The method.
    pub(crate) function: &'mir MirFunction,
    /// The call is not one the inspect walk can make: it goes through the
    /// instance's erased form.
    pub(crate) erased: bool,
}

/// The conversions of the instances of `class`, in the order they are asked.
pub(crate) fn own_conversions<'mir>(mir: &'mir Mir, class: &MirClass) -> Vec<OwnConversion<'mir>> {
    let methods = crate::classes::effective_class_methods(mir, class)
        .into_iter()
        .filter_map(|id| mir.functions.get(usize::try_from(id.0).ok()?))
        .collect::<Vec<_>>();
    [TO_PRIMITIVE, "toJSON", "valueOf", "toString"]
        .into_iter()
        .filter_map(|name| {
            let function = methods
                .iter()
                .copied()
                .find(|function| method_source_name(mir, function) == Some(name))?;
            let types = &mir.types;
            let arguments = function
                .params
                .iter()
                .skip(1)
                .map(|param| crate::classify::declared_local_type(&function.locals, *param))
                .collect::<Vec<_>>();
            let takes = if name == "toJSON" {
                matches!(arguments.as_slice(), [] | [Some(_)])
                    && arguments
                        .iter()
                        .flatten()
                        .all(|ty| types.get(*ty) == Some(&Type::String))
            } else {
                arguments.is_empty()
            };
            let answers = if name == "toJSON" {
                !crate::classes::type_holds_function(
                    mir,
                    function.return_ty,
                    crate::classes::NominalStorage::Followed,
                )
            } else {
                is_format_scalar(types, function.return_ty)
            };
            let plain = function.type_params.is_empty()
                && !function.is_async
                && !function.is_generator
                && function.rest.is_none();
            Some(OwnConversion {
                name,
                function,
                erased: name == TO_PRIMITIVE || !(takes && answers && plain),
            })
        })
        .collect()
}

/// The source name of a class method.
fn method_source_name<'mir>(mir: &'mir Mir, function: &MirFunction) -> Option<&'mir str> {
    let HirOrigin::ClassMethod { method, .. } = function.origin else {
        return None;
    };
    mir.names.get(method).or_else(|| mir.symbols.get(method))
}

/// One argument of a formatted call.
struct FormatArg {
    /// What the argument borrows, when that has to be made for it.
    made: Option<String>,
    /// The `SmeltFormatArg`.
    value: String,
}

impl FormatArg {
    /// `value`, which borrows the argument itself.
    const fn of(value: String) -> Self {
        Self { made: None, value }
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
        let mut setup = String::new();
        let mut values = Vec::with_capacity(args.len());
        for (place, arg) in args.iter().enumerate() {
            let held = self.operand_reference(arg)?;
            let formatted =
                self.format_arg(&held, self.operand_ty(arg)?, &format!("&smelt_arg_{place}"))?;
            if let Some(made) = formatted.made {
                setup.push_str(&format!("let smelt_arg_{place} = {made}; "));
            }
            values.push(formatted.value);
        }
        Ok(RustExpr::atom(format!(
            "{{ {setup}smelt_console_format({stderr}, &[{}]); }}",
            values.join(", ")
        ))
        .into())
    }

    /// `console.log(...args)`: [`Self::console_format_call`] of the elements of
    /// one list.
    pub(super) fn console_spread_call(
        &self,
        stderr: bool,
        args: &[Operand],
    ) -> Result<super::call::RenderedCall, EmitError> {
        let [list] = args else {
            return Err(EmitError::new("a spread console call takes one list"));
        };
        let Some(&Type::List(item)) = self.mir.types.get(self.operand_ty(list)?) else {
            return Err(EmitError::new("a spread console call takes a list"));
        };
        let arg = self.format_arg("smelt_value", item, "smelt_arg")?;
        let (made, each) = match arg.made {
            Some(made) => (
                format!(
                    "let smelt_made = smelt_args.iter().map(|smelt_value| {made}).collect::<Vec<_>>(); "
                ),
                "zip(&smelt_made).map(|(smelt_value, smelt_arg)|",
            ),
            None => (String::new(), "map(|smelt_value|"),
        };
        Ok(RustExpr::atom(format!(
            "{{ let smelt_list = {}; let smelt_args = smelt_list.borrow(); {made}smelt_console_format({stderr}, &smelt_args.iter().{each} {}).collect::<Vec<_>>()); }}",
            self.operand_expr(list)?.into_string(),
            arg.value
        ))
        .into())
    }

    /// The `SmeltFormatArg` of the value of type `ty` that `held` refers to;
    /// `name` refers to what has to be made for it.
    fn format_arg(&self, held: &str, ty: TypeId, name: &str) -> Result<FormatArg, EmitError> {
        if self.renders_erased(ty).unwrap_or(false) {
            return Ok(FormatArg::of(format!("SmeltFormatArg::of({held})")));
        }
        if is_format_scalar(&self.mir.types, ty) {
            return Ok(FormatArg::of(self.format_value(held, ty, None)));
        }
        self.context.mark_console_inspect_used();
        // An object of untyped values may hold a getter, which runs with the
        // object as its `this`.
        let holds_untyped = matches!(self.mir.types.get(ty), Some(Type::Dict(_, value))
            if self.renders_erased(*value).unwrap_or(false));
        let undrawn = holds_untyped || !self.type_is_console_inspectable(ty);
        if undrawn && is_format_generic(&self.mir.types, ty) {
            let own = RustExpr::path(held.trim_start_matches('&')).cloned_value();
            return Ok(FormatArg {
                made: Some(self.erase_rendered(&own, ty)?.into_string()),
                value: format!("SmeltFormatArg::of({name})"),
            });
        }
        let drawer = if undrawn {
            let own = RustExpr::path("smelt_value").cloned_value();
            let erased = self.erase_rendered(&own, ty)?;
            Some(format!(
                "SmeltInspectErased {{ value: {held}, erase: |smelt_value| {} }}",
                erased.tight()
            ))
        } else {
            // An absent value is no value to draw.
            let mut present = ty;
            while let Some(&Type::Optional(inner, _)) = self.mir.types.get(present) {
                present = inner;
            }
            self.console_inspector(present)?
                .and(self.console_inspector(ty)?)
                .map(|inspector| {
                    format!("SmeltInspectWith {{ value: {held}, inspect: &{inspector} }}")
                })
        };
        let value = self.format_value(held, ty, drawer.as_ref().map(|_| name));
        Ok(FormatArg {
            made: drawer.filter(|_| value.contains(name)),
            value,
        })
    }

    /// `held` of type `ty` as a `SmeltFormatArg`: the primitive it holds, or the
    /// value itself, drawn by `drawer` where its own impl would draw it wrong.
    fn format_value(&self, held: &str, ty: TypeId, drawer: Option<&str>) -> String {
        let own = held
            .strip_prefix('&')
            .map_or_else(|| format!("*{held}"), str::to_owned);
        if self.renders_erased(ty).unwrap_or(false) {
            return format!("SmeltFormatArg::of({held})");
        }
        let whole = || format!("SmeltFormatArg::Value({})", drawer.unwrap_or(held));
        match self.mir.types.get(ty) {
            Some(Type::None(absence)) => absent_arg(*absence).to_owned(),
            Some(Type::Bool) => format!("SmeltFormatArg::Bool({own})"),
            Some(Type::Float) => format!("SmeltFormatArg::Number({own})"),
            Some(Type::Int) => format!("SmeltFormatArg::Number({own} as f64)"),
            Some(Type::FixedInt(_)) => format!("SmeltFormatArg::Number(f64::from({own}))"),
            Some(Type::String) => format!("SmeltFormatArg::Text({held})"),
            Some(Type::BigInt) => format!("SmeltFormatArg::BigInt({held})"),
            Some(&Type::Optional(inner, absence)) => format!(
                "match {held} {{ Some(smelt_value) => {}, None => {} }}",
                self.format_value("smelt_value", inner, drawer),
                absent_arg(absence)
            ),
            Some(Type::Union(_)) => {
                let Some(members) = self.concrete_union_members(ty) else {
                    return whole();
                };
                let name = self.context.union_name(self.mir, ty);
                let mut arms = members
                    .iter()
                    .enumerate()
                    .filter(|(_, member)| {
                        is_format_scalar(&self.mir.types, **member)
                            || self.renders_erased(**member).unwrap_or(false)
                    })
                    .map(|(index, member)| {
                        format!(
                            "{name}::M{index}(smelt_value) => {}",
                            self.format_value("smelt_value", *member, None)
                        )
                    })
                    .collect::<Vec<_>>();
                if arms.is_empty() {
                    return whole();
                }
                if arms.len() < members.len() {
                    arms.push(drawer.map_or_else(
                        || "smelt_value => SmeltFormatArg::Value(smelt_value)".to_owned(),
                        |_| format!("_ => {}", whole()),
                    ));
                }
                format!("match {held} {{ {} }}", arms.join(", "))
            }
            _ => whole(),
        }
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
        Ok(self.operand_expr(operand)?.looked_at().into_string())
    }

    /// The text of `operand` under `directive`.
    pub(super) fn console_directive(
        &self,
        directive: ConsoleDirective,
        operand: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let ty = self.operand_ty(operand)?;
        if is_format_scalar(&self.mir.types, ty) && directive == ConsoleDirective::Text {
            let (format, value) = self.console_arg(operand, AbsentSpelling::Undefined)?;
            return Ok(RustExpr::chain(
                self.text_from_string(&format!("format!(\"{format}\", {value})")),
            ));
        }
        let arg = self.format_arg(&self.operand_reference(operand)?, ty, "&smelt_arg")?;
        let drawn = arg
            .value
            .strip_prefix("SmeltFormatArg::Value(")
            .and_then(|rest| rest.strip_suffix(')'))
            .filter(|_| is_format_object(&self.mir.types, ty));
        let converted = match (directive, drawn) {
            (ConsoleDirective::Text, Some(value)) => {
                format!("smelt_inspect_styled({value}, SmeltInspectStyle::Shallow)")
            }
            (ConsoleDirective::Object, Some(value)) => {
                format!("smelt_inspect_styled({value}, SmeltInspectStyle::Console)")
            }
            (ConsoleDirective::Hidden, Some(value)) => {
                format!("smelt_inspect_styled({value}, SmeltInspectStyle::Hidden)")
            }
            (ConsoleDirective::Json, Some(value)) => format!("smelt_inspect_json({value})"),
            _ => format!("({}).directive({:?})", arg.value, directive.letter()),
        };
        let text = match arg.made {
            Some(made) => format!("{{ let smelt_arg = {made}; {converted} }}"),
            None => converted,
        };
        Ok(RustExpr::chain(self.text_from_string(&text)))
    }

    /// The statements by which an instance of `class` converts itself in the
    /// inspect walk: one per `toJSON`, `valueOf` and `toString` it has.
    pub(super) fn own_conversion_text(&self, class: &MirClass) -> Result<String, EmitError> {
        if !self.context.demand().has(Need::InspectStyles) {
            return Ok(String::new());
        }
        let conversions = own_conversions(self.mir, class);
        if conversions.iter().any(|conversion| conversion.erased) {
            return Ok("        if ctx.style.converts() || depth == 0 && ctx.style == SmeltInspectStyle::Shallow { return SmeltInspect::smelt_inspect(&IntoSmeltUnknown::into_smelt_unknown(self.clone()), ctx, depth); }\n".to_owned());
        }
        conversions
            .iter()
            .map(|conversion| self.own_conversion_line(class, conversion))
            .collect()
    }

    /// One statement of [`Self::own_conversion_text`].
    fn own_conversion_line(
        &self,
        class: &MirClass,
        conversion: &OwnConversion<'_>,
    ) -> Result<String, EmitError> {
        let OwnConversion { name, function, .. } = conversion;
        let HirOrigin::ClassMethod { method: own, .. } = function.origin else {
            return Err(EmitError::new("a conversion is a method of its class"));
        };
        let method = self
            .context
            .names()
            .method(own)
            .ok_or_else(|| EmitError::new("a class method has no planned name"))?;
        let key = if function.params.len() > 1 {
            "JsString::from(ctx.key.as_str())"
        } else {
            ""
        };
        let instance = if super::literals::method_mutates_this(function)
            && !self.context.is_reference_class(class.name)
        {
            "self.clone()"
        } else {
            "self"
        };
        let raised = if function.can_throw {
            ".unwrap_or_else(|smelt_error| smelt_panic_throw(smelt_error))"
        } else {
            ""
        };
        let answer = format!("&{instance}.{}({key}){raised}", method.as_str());
        let drawn = match self.console_inspector(function.return_ty)? {
            Some(inspector) => format!("({inspector})({answer}, ctx, depth)"),
            None => format!("SmeltInspect::smelt_inspect({answer}, ctx, depth)"),
        };
        Ok(format!(
            "        if ctx.calls({name:?}, depth) {{ return {drawn}; }}\n"
        ))
    }
}

/// The `SmeltFormatArg` of an absent value.
const fn absent_arg(absence: Absence) -> &'static str {
    match absence {
        Absence::Undefined => "SmeltFormatArg::Undefined",
        Absence::Null | Absence::Declined => "SmeltFormatArg::Null",
    }
}

/// What the conversions of the program's classes need of the runtime when a
/// directive may ask for them: whether one goes through the erased form, and
/// whether one can throw.
pub(crate) fn conversion_needs(mir: &Mir) -> (bool, bool) {
    let mut needs = (false, false);
    for conversion in mir
        .classes
        .iter()
        .flat_map(|class| own_conversions(mir, class))
    {
        needs.0 |= conversion.erased;
        needs.1 |= conversion.function.can_throw;
    }
    needs
}
