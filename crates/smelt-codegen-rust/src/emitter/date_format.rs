//! Rust emission for `Intl.DateTimeFormat` and the date methods that make one.
//!
//! A format is a `SmeltDateFormat` (`smelt-runtime`'s `locale_format.rs`). What the
//! program writes out of it is settled by [`crate::date_formats`] and emitted as it
//! came out: `SmeltDateFormat::listed(0, SmeltFormatLocale { .. }, None)`.

use smelt_hir::{DateFormatCall, DateFormatOp, DateFormatOption, DateFormatOptionKind};
use smelt_runtime::locale::{DateHalf, KnownLocale, KnownZone};

use super::*;
use crate::date_formats::{self, GivenOption, Settled, Zone};
use crate::rust::{FieldInit, RustExpr};

/// The argument of a `SmeltDateFormat` constructor for a format without a time zone of its own.
const MACHINE_ZONE: &str = "None";

impl FunctionEmitter<'_> {
    /// Emit a new format, or for a `toLocale*String` method the one it uses again.
    pub(super) fn date_format_new_expr(
        &self,
        call: DateFormatCall,
        locales: Option<&Operand>,
        options: &[GivenOption],
    ) -> Result<RustExpr, EmitError> {
        let body = date_formats::Body {
            locals: &self.function.locals,
            blocks: &self.function.blocks,
        };
        let settled = date_formats::settle(body, call, locales, options);
        let mut before = Vec::new();
        let made = self.date_format_text(call, &settled, locales, options, &mut before)?;
        let before = before.join(" ");
        if call == DateFormatCall::Constructor {
            return Ok(RustExpr::atom(if before.is_empty() {
                made
            } else {
                format!("{{ {before} {made} }}")
            }));
        }
        // Each date such a method writes would make the same format again.
        if date_formats::is_settled(&settled) {
            return Ok(RustExpr::atom(format!(
                "{{ thread_local! {{ static SMELT_FORMAT: SmeltDateFormat = {made}; }} SMELT_FORMAT.with(Clone::clone) }}"
            )));
        }
        let mut key = vec![format!("{call:?}")];
        key.extend(
            [
                "smelt_tags",
                "smelt_calendar",
                "smelt_digits",
                "smelt_options",
                "smelt_zone",
            ]
            .into_iter()
            .filter(|name| before.contains(&format!("let {name} ")))
            .map(|name| format!("{{{name}:?}}")),
        );
        Ok(RustExpr::atom(format!(
            "{{ {before} smelt_kept_format(format!({key:?}), || {made}) }}",
            key = key.join(" ")
        )))
    }

    /// The call that makes a format; `before` takes the bindings of the values it reads.
    fn date_format_text(
        &self,
        call: DateFormatCall,
        settled: &Settled,
        locales: Option<&Operand>,
        options: &[GivenOption],
        before: &mut Vec<String>,
    ) -> Result<String, EmitError> {
        let given = |wanted: DateFormatOption| {
            options
                .iter()
                .find(|(option, _)| *option == wanted)
                .map(|(_, operand)| operand)
        };
        let locale = if let Some(locale) = &settled.locale {
            known_locale_text(locale)
        } else {
            before.push(format!(
                "let smelt_tags = {};",
                self.locale_tags_text(locales)?
            ));
            let mut of_locale = |option, name: &str| -> Result<String, EmitError> {
                let Some(operand) = given(option) else {
                    return Ok("None".to_owned());
                };
                let value = self.date_option_text(option, operand)?;
                before.push(format!("let {name} = {value};"));
                Ok(format!("{name}.as_deref()"))
            };
            let calendar = of_locale(DateFormatOption::Calendar, "smelt_calendar")?;
            let digits = of_locale(DateFormatOption::NumberingSystem, "smelt_digits")?;
            let clocks: Vec<String> = [DateFormatOption::Hour12, DateFormatOption::HourCycle]
                .into_iter()
                .filter_map(|option| Some((option, given(option)?)))
                .map(|(option, operand)| {
                    Ok(format!(
                        "({}).is_some()",
                        self.date_option_text(option, operand)?
                    ))
                })
                .collect::<Result<_, EmitError>>()?;
            let own_clock = if clocks.is_empty() {
                "false".to_owned()
            } else {
                before.push(format!("let smelt_own_clock = {};", clocks.join(" || ")));
                "smelt_own_clock".to_owned()
            };
            format!("smelt_format_locale(&smelt_tags, {calendar}, {digits}, {own_clock})")
        };
        let zone = match &settled.zone {
            Zone::Machine => MACHINE_ZONE.to_owned(),
            Zone::Known(zone) => format!("Some({})", known_zone_text(zone)?),
            Zone::Asked => {
                let Some(operand) = given(DateFormatOption::TimeZone) else {
                    return Err(EmitError::new(
                        "a date format asks for a time zone it was not given",
                    ));
                };
                let value = self.date_option_text(DateFormatOption::TimeZone, operand)?;
                before.push(format!("let smelt_zone = {value};"));
                "smelt_zone.as_deref().map(SmeltFormatZone::asked)".to_owned()
            }
        };
        if let Some(known) = &settled.options {
            let place = self
                .context
                .date_formats()
                .place(known)
                .ok_or_else(|| EmitError::new("a date format is not in the program's table"))?;
            return Ok(format!(
                "SmeltDateFormat::listed({place}, {locale}, {zone})"
            ));
        }
        let mut fields = Vec::new();
        for (option, operand) in options {
            if !date_formats::is_of_pattern(*option) {
                continue;
            }
            let name = format!("smelt_{}", option.field());
            let value = self.date_option_text(*option, operand)?;
            before.push(format!("let {name} = {value};"));
            fields.push(FieldInit::new(
                option.field(),
                match option.kind() {
                    DateFormatOptionKind::Text => format!("{name}.as_deref()"),
                    DateFormatOptionKind::Bool => name,
                    DateFormatOptionKind::Number => format!("{name}.map(smelt_fraction_digits)"),
                },
            ));
        }
        before.push(format!(
            "let smelt_options = SmeltDateOptions {{ {}{}..Default::default() }};",
            FieldInit::list(&fields),
            if fields.is_empty() { "" } else { ", " }
        ));
        let (required, defaults) = date_formats::halves(call);
        Ok(format!(
            "SmeltDateFormat::asked({:?}, [{}, {}], {locale}, smelt_options, {zone})",
            call.js_name(),
            half_text(required),
            half_text(defaults)
        ))
    }

    /// An option as an `Option` of a Rust value.
    fn date_option_text(
        &self,
        option: DateFormatOption,
        operand: &Operand,
    ) -> Result<String, EmitError> {
        let kind = match option.kind() {
            DateFormatOptionKind::Text => Type::String,
            DateFormatOptionKind::Bool => Type::Bool,
            DateFormatOptionKind::Number => Type::Float,
        };
        if let (DateFormatOptionKind::Text, Operand::Const(Constant::String(text))) =
            (option.kind(), operand)
        {
            return Ok(format!("Some({text:?})"));
        }
        let present = self.type_id(kind)?;
        let held = self.operand_ty(operand)?;
        let optional = match self.mir.types.get(held) {
            Some(Type::Optional(..)) => true,
            Some(Type::Unknown | Type::Union(_)) => {
                let value = self.erase_rendered(&self.operand_expr(operand)?, held)?;
                let unknown = self.type_id(Type::Unknown)?;
                let read = self.rendered_at_type(
                    &RustExpr::path("smelt_value"),
                    unknown,
                    present,
                    &self.render_scope(),
                )?;
                let read = self.host_option_text(option, read);
                return Ok(self.carrier_format(
                    self.carrier()?,
                    format_args!(
                        "match {value} {{ SmeltUnknown::Undefined => None, smelt_value => Some({read}) }}",
                        value = value.delimited()
                    ),
                ));
            }
            _ => false,
        };
        if !optional {
            let value = self.value_at_type(operand, present)?;
            return Ok(format!("Some({})", self.host_option_text(option, value)));
        }
        let value = self.operand_expr(operand)?;
        let Some(Type::Optional(inner, _)) = self.mir.types.get(held) else {
            return Err(EmitError::new("an optional value has an optional type"));
        };
        let read = self.rendered_at_type(
            &RustExpr::path("smelt_value"),
            *inner,
            present,
            &self.render_scope(),
        )?;
        Ok(format!(
            "({value}).map(|smelt_value| {read})",
            value = value.delimited(),
            read = self.host_option_text(option, read)
        ))
    }

    /// The text of an option's value as the runtime takes it: a Rust `String`.
    fn host_option_text(&self, option: DateFormatOption, value: RustExpr) -> String {
        if option.kind() == DateFormatOptionKind::Text {
            self.host_utf8_text(value).into_string()
        } else {
            value.into_string()
        }
    }

    /// The tags of the locales that `locales` gives, as a `Vec<String>`.
    fn locale_tags_text(&self, locales: Option<&Operand>) -> Result<String, EmitError> {
        let Some(locales) = locales else {
            return Ok("Vec::<String>::new()".to_owned());
        };
        let ty = self.operand_ty(locales)?;
        let value = self.operand_expr(locales)?;
        self.locale_tags_of(&value, ty)
    }

    fn locale_tags_of(&self, value: &RustExpr, ty: TypeId) -> Result<String, EmitError> {
        let string = self.type_id(Type::String)?;
        match self.mir.types.get(ty) {
            Some(Type::String | Type::Variants(_)) => {
                let text = self.rendered_at_type(value, ty, string, &self.render_scope())?;
                Ok(format!("vec![{}]", self.host_utf8_text(text).as_str()))
            }
            Some(&Type::List(item))
                if matches!(
                    self.mir.types.get(item),
                    Some(Type::String | Type::Variants(_))
                ) =>
            {
                let text = self.rendered_at_type(
                    &RustExpr::path("smelt_tag"),
                    item,
                    string,
                    &self.render_scope(),
                )?;
                Ok(format!(
                    "{value}.iter().cloned().map(|smelt_tag| {text}).collect::<Vec<String>>()",
                    value = list_read_expr(value).tight(),
                    text = self.host_utf8_text(text).as_str()
                ))
            }
            Some(&Type::Optional(inner, smelt_hir::Absence::Undefined)) => {
                let tags = self.locale_tags_of(&RustExpr::path("smelt_locales"), inner)?;
                Ok(format!(
                    "match {value} {{ Some(smelt_locales) => {tags}, None => Vec::new() }}",
                    value = value.delimited()
                ))
            }
            _ => {
                let erased = self.erase_rendered(value, ty)?;
                Ok(format!("smelt_asked_locales(&{})", erased.tight()))
            }
        }
    }

    /// Emit `Intl.DateTimeFormat.supportedLocalesOf(locales)`.
    pub(super) fn date_format_locales_expr(
        &self,
        locales: Option<&Operand>,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let tags = self.locale_tags_text(locales)?;
        let item = match self.mir.types.get(dest_ty) {
            Some(Type::List(item)) => *item,
            _ => {
                return Err(EmitError::new(
                    "`supportedLocalesOf` answers a list of texts",
                ));
            }
        };
        let text = self.host_text_at_type(RustExpr::path("smelt_tag"), item);
        Ok(RustExpr::chain(format!(
            "smelt_supported_locales(&{tags}).into_iter().map(|smelt_tag| {text}).collect::<Vec<_>>()",
            text = text.as_str()
        )))
    }

    /// Emit a member of a format.
    pub(super) fn date_format_op_expr(
        &self,
        op: DateFormatOp,
        format: &Operand,
        dates: &[Operand],
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let receiver = self.operand_expr(format)?.read_in_place();
        let times = dates
            .iter()
            .map(|date| self.format_time_text(op, date))
            .collect::<Result<Vec<_>, _>>()?;
        if op == DateFormatOp::DateText
            && let [date] = dates
            && let Some(zone) = self.date_context_zone_expr(date)?
        {
            return Ok(receiver.postfix(format!(
                ".date_text_in({}, {})",
                times.join(", "),
                zone.delimited()
            )));
        }
        let call = receiver.postfix(match op {
            DateFormatOp::Resolved(_) => match op.resolved_property() {
                // Whether the clock has twelve hours is told by its name.
                Some(("hour12", _)) => ".resolved(\"hourCycle\")".to_owned(),
                Some((property, _)) => format!(".resolved({property:?})"),
                None => return Err(EmitError::new("a date format has no such property")),
            },
            _ => format!(".{op}({})", times.join(", ")),
        });
        match op {
            DateFormatOp::Format | DateFormatOp::DateText | DateFormatOp::Range => Ok(call),
            DateFormatOp::Parts => self.format_parts_expr(&call, &["type", "value"], dest_ty),
            DateFormatOp::RangeParts => {
                self.format_parts_expr(&call, &["type", "value", "source"], dest_ty)
            }
            DateFormatOp::Resolved(_) => Ok(self.resolved_option_expr(op, &call, dest_ty)),
        }
    }

    /// The time value of a date a format writes: now for one that is not given.
    fn format_time_text(&self, op: DateFormatOp, date: &Operand) -> Result<String, EmitError> {
        let ty = self.operand_ty(date)?;
        if matches!(op, DateFormatOp::Format | DateFormatOp::Parts)
            && let Some(&Type::Optional(inner, absence)) = self.mir.types.get(ty)
        {
            let value = self.operand_expr(date)?;
            let time = self.date_timestamp_value(&RustExpr::path("smelt_date"), inner)?;
            let absent = match absence {
                smelt_hir::Absence::Undefined => "smelt_date_now() as f64",
                // `ToNumber(null)`.
                _ => "0.0",
            };
            return Ok(format!(
                "match {value} {{ Some(smelt_date) => ({time}) as f64, None => {absent} }}",
                value = value.delimited(),
                time = time.delimited()
            ));
        }
        let time = self.date_timestamp_expr(date)?;
        Ok(format!("({time}) as f64", time = time.delimited()))
    }

    /// The parts of a text, each a record of texts by the names `properties`.
    fn format_parts_expr(
        &self,
        parts: &RustExpr,
        properties: &[&str],
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let Some(&Type::List(part_ty)) = self.mir.types.get(dest_ty) else {
            return Err(EmitError::new("the parts of a date's text are a list"));
        };
        let names: Vec<String> = properties
            .iter()
            .map(|name| format!("smelt_{name}"))
            .collect();
        let values: Vec<(&str, RustExpr)> = properties
            .iter()
            .zip(&names)
            .map(|(property, name)| (*property, RustExpr::path(name)))
            .collect();
        let record = self.text_record_expr(part_ty, &values)?;
        Ok(RustExpr::chain(format!(
            "{parts}.into_iter().map(|[{names}]| {record}).collect::<Vec<_>>()",
            parts = parts.tight(),
            names = names.join(", "),
            record = record.as_str()
        )))
    }

    /// A property of `resolvedOptions()`, which the runtime answers as an `Option<String>`.
    fn resolved_option_expr(
        &self,
        op: DateFormatOp,
        value: &RustExpr,
        dest_ty: TypeId,
    ) -> RustExpr {
        if !matches!(self.mir.types.get(dest_ty), Some(Type::Optional(..))) {
            return value.postfix(".unwrap_or_default()");
        }
        match op.resolved_property().map(|(_, kind)| kind) {
            Some(DateFormatOptionKind::Number) => {
                value.postfix(".and_then(|smelt_text| smelt_text.parse::<f64>().ok())")
            }
            Some(DateFormatOptionKind::Bool) => value
                .postfix(".map(|smelt_clock| matches!(smelt_clock.as_str(), \"h11\" | \"h12\"))"),
            Some(DateFormatOptionKind::Text) | None => value.to_owned(),
        }
    }
}

/// A locale that the program writes out, as the runtime holds it.
fn known_locale_text(locale: &KnownLocale) -> String {
    format!(
        "SmeltFormatLocale {{ tag: {:?}, calendar: {:?}, numbering: {:?}.into(), clock: {:?}, own_clock: {:?}, name: {:?}.into() }}",
        locale.tag, locale.calendar, locale.numbering, locale.clock, locale.own_clock, locale.name
    )
}

/// A time zone that the program writes out, as the runtime holds it.
fn known_zone_text(zone: &KnownZone) -> Result<String, EmitError> {
    match zone {
        KnownZone::Fixed { name, seconds } => Ok(format!(
            "SmeltFormatZone {{ name: {name:?}.into(), clock: SmeltZoneClock::Fixed({seconds}) }}"
        )),
        KnownZone::Changing { name, zone, .. } => {
            Ok(format!("SmeltFormatZone::written({name:?}, {zone:?})"))
        }
        _ => Err(EmitError::new(
            "a time zone of a kind the emitter does not know",
        )),
    }
}

const fn half_text(half: DateHalf) -> &'static str {
    match half {
        DateHalf::Date => "SmeltDateHalf::Date",
        DateHalf::Time => "SmeltDateHalf::Time",
        _ => "SmeltDateHalf::Both",
    }
}
