//! Strings Io emission helpers.

use super::*;
use crate::rust::RustExpr;

impl FunctionEmitter<'_> {
    /// Whether `ty` is the concrete `Date` class (`SmeltDate`, see
    /// `smelt-runtime`'s `date.rs`), as opposed to an erased or user-declared class.
    pub(super) fn is_concrete_date_type(&self, ty: TypeId) -> bool {
        matches!(self.mir.types.get(ty), Some(Type::Class { name, .. })
            if !self.is_erased_class_type(ty)
                && self.stdlib_class_of_symbol(*name).ok().flatten()
                    == Some(smelt_stdlib::StdlibClass::Date))
    }

    /// The `SmeltDate` handle behind a value of type `ty`, as Rust text: the
    /// value itself for a concrete `Date`, and the `DateLike` view for a type
    /// parameter bounded by `Date` that is a real generic here
    /// (`D: DateLike`, see `smelt-runtime`'s `date.rs`). `None` for any other type, which
    /// keeps the erased date paths.
    pub(super) fn date_handle_expr(&self, value_text: &RustExpr, ty: TypeId) -> Option<RustExpr> {
        if self.is_concrete_date_type(ty) {
            return Some(RustExpr::atom(format!(
                "({value_text})",
                value_text = value_text.delimited()
            )));
        }
        self.is_date_param(ty)
            .then(|| {
                format!(
                    "({value_text}).smelt_date()",
                    value_text = value_text.delimited()
                )
            })
            .map(RustExpr::from)
    }

    /// Whether `ty` is a type parameter bounded by `Date` that is a real
    /// generic here (`D: DateLike`).
    fn is_date_param(&self, ty: TypeId) -> bool {
        matches!(self.mir.types.get(ty), Some(Type::TypeParam { name })
            if self.current_function_type_params().contains(name)
                && crate::bound_traits::type_param_is_date_bounded(self.mir, self.function, *name))
    }

    /// Coerce an `i64` JavaScript timestamp expression into the destination type.
    pub(super) fn date_timestamp_result_expr(
        &self,
        text: &RustExpr,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        // A fresh `Date`: a new handle on the time value (`TimeClip` folds the
        // `i64::MIN` invalid sentinel and every non-finite value to `NaN`).
        if self.is_concrete_date_type(dest_ty) {
            return Ok(RustExpr::atom(format!(
                "SmeltDate::new(({text}) as f64)",
                text = text.delimited()
            )));
        }
        match self.mir.types.get(dest_ty) {
            Some(Type::Float) => Ok(RustExpr::atom(format!(
                "{{ let smelt_timestamp_ms = ({text}) as f64; if !smelt_timestamp_ms.is_finite() || smelt_timestamp_ms == i64::MIN as f64 {{ f64::NAN }} else {{ smelt_timestamp_ms }} }}", text = text.delimited()
            ))),
            // An erased destination holds the Date as its marker record.
            _ if self.has_dynamic_shape(dest_ty) => Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                "{{ let smelt_timestamp_ms = ({text}) as f64; let smelt_timestamp_ms = if !smelt_timestamp_ms.is_finite() || smelt_timestamp_ms == i64::MIN as f64 {{ f64::NAN }} else {{ smelt_timestamp_ms }}; SmeltUnknown::Object(SmeltObject::new(Vec::from([(\"{SMELT_DATE}\".to_owned(), SmeltUnknown::Number(smelt_timestamp_ms))]))) }}", text = text.delimited()
            )))),
            Some(Type::Optional(inner, _)) => {
                let inner_text = self.date_timestamp_result_expr(text, *inner)?;
                Ok(RustExpr::chain(format!("Some({inner_text})", inner_text = inner_text.delimited())))
            }
            _ => Ok(text.to_owned()),
        }
    }

    /// A setter's replacement time value `text`, stored into its receiver in
    /// place; the setter answers the stored time value (a number), as every
    /// JavaScript `Date` setter does.
    ///
    /// A `Date` is a mutable reference object, so `d.setDate(1)`,
    /// `obj.at.setTime(t)` and `dates[i].setUTCHours(0)` all change the date
    /// every alias of it sees, whatever place the receiver was read from:
    ///
    /// - a concrete `Date` is a shared handle, and the new time value goes into
    ///   its cell (`SmeltDate::set_time`, which applies `TimeClip`); a
    ///   `D: DateLike` stores it as the type it is given does;
    /// - an erased `Date` (a `Date` subclass, an erased union) is its marker
    ///   record on a shared field store, and the new time value replaces the
    ///   record's `__smelt_date` field, keeping its other fields
    ///   (`__smelt_timezone`, subclass fields);
    /// - a timestamp number has no object to write; the frontend re-binds a
    ///   local receiver to the answered time value instead.
    pub(super) fn date_setter_result_expr(
        &self,
        text: &RustExpr,
        dest_ty: TypeId,
        receiver: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let receiver_ty = self.operand_ty(receiver)?;
        let receiver_text = self.operand_expr(receiver)?;
        let float_ty = self.type_id(Type::Float)?;
        let time_value = self.date_timestamp_result_expr(text, float_ty)?;
        let stored = if self.is_date_param(receiver_ty) {
            // The type the parameter is given says where its time value is kept.
            RustExpr::chain(format!(
                "({receiver_text}).set_smelt_time({time_value})",
                receiver_text = receiver_text.delimited(),
                time_value = time_value.delimited()
            ))
        } else if let Some(handle) =
            self.date_handle_expr(&receiver_text.read_in_place(), receiver_ty)
        {
            RustExpr::chain(format!(
                "{handle}.set_time({time_value}).get_time()",
                handle = handle.tight(),
                time_value = time_value.delimited()
            ))
        } else if self.has_dynamic_shape(receiver_ty)
            && self.concrete_union_members(receiver_ty).is_none()
        {
            RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                "{{ let smelt_time_ms = {time_value}; if let SmeltUnknown::Object(smelt_receiver) = &{receiver_text} {{ smelt_receiver.insert(\"{SMELT_DATE}\", SmeltUnknown::Number(smelt_time_ms)); }} smelt_time_ms }}",
                time_value = time_value.delimited(),
                receiver_text = receiver_text.tight()
            )))
        } else {
            time_value
        };
        self.date_time_value_result_expr(stored, dest_ty)
    }

    /// The `f64` time value `stored` at a setter's destination type: the
    /// number itself, or that number erased for a dynamic destination.
    fn date_time_value_result_expr(
        &self,
        stored: RustExpr,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        match self.mir.types.get(dest_ty) {
            Some(Type::Float) => Ok(stored),
            Some(Type::Optional(inner, _)) => {
                let present = self.date_time_value_result_expr(stored, *inner)?;
                Ok(RustExpr::chain(format!(
                    "Some({present})",
                    present = present.delimited()
                )))
            }
            _ if self.has_dynamic_shape(dest_ty) => Ok(RustExpr::atom(self.carrier_format(
                self.carrier()?,
                format_args!(
                    "SmeltUnknown::Number({stored})",
                    stored = stored.delimited()
                ),
            ))),
            _ => Err(EmitError::new(
                "a Date setter answers its time value, a number",
            )),
        }
    }

    /// Store a replacement timestamp into an erased Date receiver and answer it.
    ///
    /// A JavaScript setter mutates its receiver: `d.setDate(n)` changes the
    /// date every alias of `d` sees, and answers the new time value (MIR
    /// re-binds the receiver to the setter's result). An erased Date is a
    /// marker object on a shared field store, so the new timestamp is written
    /// into that store and the result is a second handle on the SAME object.
    /// Its other fields (`__smelt_timezone`, subclass fields) are untouched,
    /// which is also why they survive. A receiver that is not an object (no
    /// Date to mutate) answers the freshly built marker.
    ///
    /// The receiver is borrowed, and the timestamp read inside `text` borrows
    /// it too (`date_timestamp_value`), so the one MIR operand is rendered
    /// twice without being moved twice.
    pub(super) fn date_timestamp_result_preserving_receiver_expr(
        &self,
        text: &RustExpr,
        dest_ty: TypeId,
        receiver: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let result_text = self.date_timestamp_result_expr(text, dest_ty)?;
        let receiver_ty = self.operand_ty(receiver)?;
        let receiver_is_erased = self.is_erased_class_type(receiver_ty)
            || matches!(
                self.mir.types.get(receiver_ty),
                Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
            );
        if !receiver_is_erased
            || !(self.is_erased_class_type(dest_ty)
                || matches!(
                    self.mir.types.get(dest_ty),
                    Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
                ))
        {
            return Ok(result_text);
        }
        let receiver_text = self.operand_expr(receiver)?;
        Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
            "{{ let smelt_date_result = {result_text}; match (&smelt_date_result, &{receiver_text}) {{ (SmeltUnknown::Object(smelt_result), SmeltUnknown::Object(smelt_receiver)) => {{ smelt_receiver.insert(\"{SMELT_DATE}\", smelt_result.get(\"{SMELT_DATE}\").unwrap_or(SmeltUnknown::Number(f64::NAN))); SmeltUnknown::Object(smelt_receiver.clone()) }} _ => smelt_date_result }} }}", result_text = result_text.delimited(), receiver_text = receiver_text.tight()
        ))))
    }

    /// Build a context that creates a fresh zoned Date at the input's instant.
    pub(super) fn date_timezone_context_expr(
        &self,
        timezone: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let zone = self.host_utf8_text(self.operand_expr(timezone)?);
        let value = self.date_timestamp_value(
            &RustExpr::bound("smelt_value"),
            self.type_id(Type::Unknown)?,
        )?;
        Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
            "{{ let smelt_timezone: chrono_tz::Tz = {zone}.parse().expect(\"invalid IANA time zone\"); ::std::rc::Rc::new(move |smelt_value: &SmeltUnknown| -> SmeltUnknown {{ SmeltDate::with_zone(({value}) as f64, smelt_timezone).into_smelt_unknown() }}) }}",
            zone = zone.delimited(),
            value = value.delimited()
        ))))
    }

    /// Render the explicit time zone of a date receiver where zoned dates exist.
    fn date_context_zone_expr(&self, date: &Operand) -> Result<Option<RustExpr>, EmitError> {
        if !self.context.demand().has(Need::DateTimezoneContext) {
            return Ok(None);
        }
        let ty = self.operand_ty(date)?;
        let value = self.operand_expr(date)?.read_in_place();
        if let Some(handle) = self.date_handle_expr(&value, ty) {
            return Ok(Some(handle.postfix(".zone()")));
        }
        let erased = if self.concrete_union_members(ty).is_some() {
            self.erase_rendered(&value, ty)?
        } else if self.has_dynamic_shape(ty) {
            value
        } else {
            return Ok(None);
        };
        Ok(Some(RustExpr::chain(format!(
            "smelt_unknown_date_zone(&{erased})",
            erased = erased.tight()
        ))))
    }

    /// Format the offset of the receiver in minutes from local time to UTC.
    /// A test spy's configured offset takes precedence.
    pub(super) fn date_timezone_offset_expr(&self, date: &Operand) -> Result<RustExpr, EmitError> {
        let timestamp = self.date_timestamp_expr(date)?;
        let offset = self.date_context_zone_expr(date)?.map_or_else(
            || "smelt_date_local_offset(smelt_timestamp_ms as i64)".to_owned(),
            |zone| {
                format!(
                    "smelt_date_context_offset(smelt_timestamp_ms as i64, {zone})",
                    zone = zone.delimited()
                )
            },
        );
        Ok(RustExpr::chain(format!(
            "SMELT_DATE_TIMEZONE_OFFSET.with(::std::cell::Cell::get).unwrap_or_else(|| {{ let smelt_timestamp_ms = ({timestamp}) as f64; if smelt_timestamp_ms.is_finite() {{ {offset}.map_or(f64::NAN, |smelt_offset| 0.0 - (smelt_offset / 60) as f64) }} else {{ f64::NAN }} }})",
            timestamp = timestamp.delimited()
        )))
    }

    /// Converts a timestamp in milliseconds to an RFC 3339 timestamp string.
    pub(super) fn date_to_iso_string_expr(
        &self,
        timestamp_ms: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let ty = self.operand_ty(timestamp_ms)?;
        let value_text = self.operand_expr(timestamp_ms)?.read_in_place();
        if let Some(handle) = self.date_handle_expr(&value_text, ty) {
            return Ok(handle.postfix(".to_iso_string()"));
        }
        if self.is_erased_class_type(ty)
            || matches!(
                self.mir.types.get(ty),
                Some(Type::Unknown | Type::TypeParam { .. } | Type::Never | Type::Union(_))
            )
        {
            return Ok(RustExpr::atom(format!(
                "({value_text}).to_iso_string()",
                value_text = value_text.delimited()
            )));
        }
        let timestamp_text = self.date_timestamp_expr(timestamp_ms)?;
        Ok(RustExpr::atom(format!(
            "{{ let smelt_timestamp_ms = ({timestamp_text}) as f64; if smelt_timestamp_ms.is_finite() {{ chrono::DateTime::<chrono::Utc>::from_timestamp_millis(smelt_timestamp_ms as i64).map(|smelt_date| smelt_date.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)).unwrap_or_else(|| \"Invalid Date\".to_owned()) }} else {{ \"Invalid Date\".to_owned() }} }}",
            timestamp_text = timestamp_text.delimited()
        )))
    }

    /// The text of a local-time `Date` string method (`toString`,
    /// `toDateString`, `toTimeString`, `toLocale*String` in `en-US`), read
    /// in the process time zone by the runtime's `smelt_date_local_string`;
    /// `"Invalid Date"` for an invalid date, as JavaScript's.
    pub(super) fn date_to_string_expr(
        &self,
        style: smelt_hir::DateStringStyle,
        timestamp_ms: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let timestamp_text = self.date_timestamp_expr(timestamp_ms)?;
        let style_key = match style {
            smelt_hir::DateStringStyle::Full => "full",
            smelt_hir::DateStringStyle::Date => "date",
            smelt_hir::DateStringStyle::Time => "time",
            smelt_hir::DateStringStyle::LocaleFull => "locale",
            smelt_hir::DateStringStyle::LocaleDate => "locale_date",
            smelt_hir::DateStringStyle::LocaleTime => "locale_time",
        };
        let format_date = self.date_context_zone_expr(timestamp_ms)?.map_or_else(
            || format!("smelt_date_local_string(smelt_timestamp_ms as i64, {style_key:?})"),
            |zone| {
                format!(
                    "smelt_date_context_string(smelt_timestamp_ms as i64, {style_key:?}, {zone})",
                    zone = zone.delimited()
                )
            },
        );
        Ok(RustExpr::atom(format!(
            "{{ let smelt_timestamp_ms = ({timestamp_text}) as f64; if smelt_timestamp_ms.is_finite() {{ {format_date} }} else {{ \"Invalid Date\".to_owned() }} }}",
            timestamp_text = timestamp_text.delimited()
        )))
    }

    /// Converts a Date timestamp to `Date.prototype.toUTCString()` text: the
    /// RFC 7231 IMF-fixdate (`Sun, 24 Dec 2000 10:30:59 GMT`), which is what
    /// HTTP `Expires`/`Date` headers carry. An invalid date reads
    /// `"Invalid Date"`, as JavaScript's does.
    pub(super) fn date_to_utc_string_expr(
        &self,
        timestamp_ms: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let timestamp_text = self.date_timestamp_expr(timestamp_ms)?;
        Ok(RustExpr::atom(format!(
            "{{ let smelt_timestamp_ms = ({timestamp_text}) as f64; if smelt_timestamp_ms.is_finite() {{ chrono::DateTime::<chrono::Utc>::from_timestamp_millis(smelt_timestamp_ms as i64).map(|smelt_date| smelt_date.format(\"%a, %d %b %Y %H:%M:%S GMT\").to_string()).unwrap_or_else(|| \"Invalid Date\".to_owned()) }} else {{ \"Invalid Date\".to_owned() }} }}",
            timestamp_text = timestamp_text.delimited()
        )))
    }

    /// `JSON.stringify(value, replacer, space)`'s indentation: the compact text
    /// re-laid out by `smelt_json_indent` with the indent `space` names.
    ///
    /// The indent string is computed here from the operand's type: a number is
    /// that many spaces (clamped to 10, below 1 is none), a string its first
    /// 10 characters, anything else (`null`, `undefined`, an erased value that
    /// is neither) no indentation, which is the compact text unchanged.
    pub(super) fn json_indent_expr(
        &self,
        text: &Operand,
        space: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let text_text = self.operand_expr(text)?;
        let space_ty = self.operand_ty(space)?;
        let space_text = self.operand_expr(space)?;
        let indent = match self.mir.types.get(space_ty) {
            Some(Type::Float | Type::Int) => format!(
                "{{ let smelt_width = ({space_text}) as f64; if smelt_width >= 1.0 {{ \" \".repeat(smelt_width.min(10.0) as usize) }} else {{ String::new() }} }}", space_text = space_text.delimited()
            ),
            Some(Type::String) => format!("({space_text}).slice(0, 10).to_string_lossy()", space_text = space_text.delimited()),
            Some(Type::PyStr) => format!("({space_text}).chars().take(10).collect::<String>()", space_text = space_text.delimited()),
            Some(Type::Optional(inner, _)) if matches!(self.mir.types.get(*inner), Some(Type::Float | Type::Int)) => format!(
                "({space_text}).map_or(String::new(), |smelt_width| {{ let smelt_width = smelt_width as f64; if smelt_width >= 1.0 {{ \" \".repeat(smelt_width.min(10.0) as usize) }} else {{ String::new() }} }})", space_text = space_text.delimited()
            ),
            Some(Type::Optional(inner, _)) if matches!(self.mir.types.get(*inner), Some(Type::String)) => {
                format!("({space_text}).map_or(String::new(), |smelt_space| smelt_space.slice(0, 10).to_string_lossy())", space_text = space_text.delimited())
            }
            Some(Type::Optional(inner, _)) if matches!(self.mir.types.get(*inner), Some(Type::PyStr)) => {
                format!("({space_text}).map_or(String::new(), |smelt_space| smelt_space.chars().take(10).collect::<String>())", space_text = space_text.delimited())
            }
            Some(Type::Unknown | Type::Union(_)) => self.carrier_format(self.carrier()?, format_args!(
                "match ({}) {{ SmeltUnknown::Number(smelt_width) if smelt_width >= 1.0 => \" \".repeat(smelt_width.min(10.0) as usize), SmeltUnknown::String(smelt_space) => smelt_space.slice(0, 10).to_string_lossy(), _ => String::new() }}",
                self.erase(space)?.delimited()
            )),
            _ => "String::new()".to_owned(),
        };
        // A text that may be `undefined` (`JSON.stringify(undefined, null, 2)`)
        // stays `undefined`; only a present text is laid out.
        if matches!(
            self.mir.types.get(self.operand_ty(text)?),
            Some(Type::Optional(..))
        ) {
            let laid_out = self.text_from_string("smelt_json_indent(&smelt_text, &smelt_indent)");
            return Ok(RustExpr::chain(format!(
                "{{ let smelt_indent = {indent}; ({text_text}).map(|smelt_text| {laid_out}) }}",
                text_text = text_text.delimited()
            )));
        }
        Ok(RustExpr::chain(self.text_from_string(&format!(
            "smelt_json_indent(&{text_text}, &{indent})",
            text_text = text_text.tight()
        ))))
    }

    /// Converts a DateArg-compatible operand to a numeric timestamp expression.
    ///
    /// Frontends model JavaScript `Date` values as timestamps where possible,
    /// but real libraries pass Date-compatible erased values through generic
    /// option bags and formatter APIs. Rust emission accepts those surfaces here
    /// and maps values that cannot produce a timestamp to `NaN`, matching the
    /// existing invalid-date sentinel path.
    pub(super) fn date_timestamp_expr(
        &self,
        timestamp_ms: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let ty = self.operand_ty(timestamp_ms)?;
        let text = self.operand_expr(timestamp_ms)?;
        self.date_timestamp_value(&text, ty)
    }

    /// Converts rendered DateArg-compatible Rust value text to timestamp text.
    fn date_timestamp_value(
        &self,
        value_text: &RustExpr,
        ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        if let Some(handle) = self.date_handle_expr(&value_text.read_in_place(), ty) {
            return Ok(handle.postfix(".get_time()"));
        }
        // A concrete union (`Date | number | string` once `Date` is concrete)
        // is a generated enum; the erased arm below reads its erased value.
        if self.concrete_union_members(ty).is_some() {
            let erased = self.erase_rendered(value_text, ty)?;
            let unknown_ty = self.type_id(Type::Unknown)?;
            return self.date_timestamp_value(&erased, unknown_ty);
        }
        match self.mir.types.get(ty) {
            Some(Type::Int | Type::Float) => Ok(value_text.to_owned()),
            Some(Type::Bool) => Ok(RustExpr::loose(format!("if {value_text} {{ 1.0 }} else {{ 0.0 }}", value_text = value_text.delimited()))),
            // A date-time string, read by the one date-string rule
            // (`date_string_parse_text`).
            Some(Type::String | Type::PyStr) => Ok(RustExpr::atom(format!(
                "{{ let smelt_date_text = {date_text}; {parse} }}",
                date_text = self.host_utf8_text(value_text.clone()).delimited(),
                parse = date_string_parse_text("smelt_date_text")
            ))),
            Some(Type::Optional(inner, _)) => {
                let inner_text = self.date_timestamp_value(&RustExpr::bound("smelt_value"), *inner)?;
                Ok(RustExpr::atom(format!(
                    "match {value_text} {{ Some(smelt_value) => {inner_text}, None => f64::NAN }}", value_text = value_text.delimited(), inner_text = inner_text.delimited()
                )))
            }
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Never | Type::Union(_))
            | Some(Type::Class { .. })
                if self.is_erased_class_type(ty)
                    || matches!(
                        self.mir.types.get(ty),
                        Some(Type::Unknown | Type::TypeParam { .. } | Type::Never | Type::Union(_))
                    ) =>
            {
                Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                    "match {value_text} {{ SmeltUnknown::Number(smelt_value) => *smelt_value, SmeltUnknown::Object(smelt_value) => match smelt_value.get(\"{SMELT_DATE}\") {{ Some(SmeltUnknown::Number(smelt_value)) => smelt_value, _ => f64::NAN }}, SmeltUnknown::String(smelt_value) => {{ let smelt_value = smelt_value.to_string_lossy(); {erased_parse} }}, SmeltUnknown::Bool(smelt_value) => if *smelt_value {{ 1.0 }} else {{ 0.0 }}, {smelt_bigint_arm}SmeltUnknown::Null => 0.0, SmeltUnknown::Undefined | SmeltUnknown::Symbol(_) | SmeltUnknown::Array(_) | SmeltUnknown::Function(_) | SmeltUnknown::Promise(_) => f64::NAN }}", erased_parse = date_string_parse_text("smelt_value"), smelt_bigint_arm = self.bigint_unknown_arm("SmeltUnknown::BigInt(value) => smelt_bigint_to_number(value),"), value_text = value_text.looked_at().delimited()
                ))))
            }
            _ => Ok(RustExpr::atom("f64::NAN")),
        }
    }

    /// Converts JavaScript Date constructor parts to a timestamp in milliseconds.
    ///
    /// Local-time parts (`new Date(y, m, ..)`) build the local time value with
    /// the same arithmetic and store its `UTC` conversion
    /// ([`utc_from_local_ms`]); `Date.UTC` parts store it as is.
    pub(super) fn date_from_parts_expr(
        &self,
        zone: smelt_hir::DateZone,
        parts: &[Operand],
    ) -> Result<RustExpr, EmitError> {
        if parts.is_empty() || parts.len() > 7 {
            return Err(EmitError::new(
                "Date constructor expects one to seven arguments",
            ));
        }
        for part in parts {
            if !matches!(
                self.mir.types.get(self.operand_ty(part)?),
                Some(Type::Int | Type::Float)
            ) {
                return Err(EmitError::new("Date constructor parts must be numeric"));
            }
        }
        let mut values = Vec::with_capacity(7);
        for part in parts {
            values.push(self.operand_expr(part)?);
        }
        while values.len() < 7 {
            values.push(if values.len() == 2 {
                RustExpr::path("1.0")
            } else {
                RustExpr::path("0.0")
            });
        }
        let [year, month, day, hour, minute, second, milli] = values.as_slice() else {
            return Err(EmitError::new(
                "Date constructor internal part count mismatch",
            ));
        };
        // ECMA-262 MakeDay/MakeTime/MakeDate/TimeClip: every component is
        // truncated and may lie outside its calendar range, carrying into the
        // next unit (`new Date(2014, 6, 2, 12, 20, 60)` is 12:21:00, month 14 is
        // March of the next year); a year in 0..=99 means 19xx. Only the
        // year/month pair goes through the calendar; the rest is arithmetic on
        // milliseconds, as the spec states it. A non-finite part or a result
        // past TimeClip's range is `NaN` (`i64::MIN` here).
        let utc_parts = RustExpr::atom(format!(
            "{{ let smelt_parts: [f64; 7] = [({year}) as f64, ({month}) as f64, ({day}) as f64, ({hour}) as f64, ({minute}) as f64, ({second}) as f64, ({milli}) as f64]; if smelt_parts.iter().all(|smelt_part| smelt_part.is_finite()) {{ let [smelt_year, smelt_month, smelt_day, smelt_hour, smelt_minute, smelt_second, smelt_milli] = smelt_parts.map(f64::trunc); let smelt_year = if (0.0..=99.0).contains(&smelt_year) {{ 1900.0 + smelt_year }} else {{ smelt_year }}; let smelt_month_year = smelt_year + (smelt_month / 12.0).floor(); let smelt_month0 = smelt_month.rem_euclid(12.0); i32::try_from(smelt_month_year as i64).ok().and_then(|smelt_month_year| chrono::NaiveDate::from_ymd_opt(smelt_month_year, smelt_month0 as u32 + 1, 1)).and_then(|smelt_first| smelt_first.and_hms_opt(0, 0, 0)).map(|smelt_first| smelt_first.and_utc().timestamp_millis() as f64 + (smelt_day - 1.0) * 86_400_000.0 + smelt_hour * 3_600_000.0 + smelt_minute * 60_000.0 + smelt_second * 1_000.0 + smelt_milli).filter(|smelt_time| smelt_time.abs() <= 8.64e15).map_or(i64::MIN, |smelt_time| smelt_time as i64) }} else {{ i64::MIN }} }}",
            year = year.delimited(),
            month = month.delimited(),
            day = day.delimited(),
            hour = hour.delimited(),
            minute = minute.delimited(),
            second = second.delimited(),
            milli = milli.delimited(),
        ));
        Ok(match zone {
            smelt_hir::DateZone::Utc => utc_parts,
            smelt_hir::DateZone::Local => utc_from_local_ms(&utc_parts, None),
        })
    }

    /// Converts a JavaScript date getter to Rust text: the component of the
    /// time value's UTC fields, read from `LocalTime(t)` for a local-time
    /// getter ([`local_time`]).
    pub(super) fn date_get_part_expr(
        &self,
        part: smelt_hir::DatePart,
        zone: smelt_hir::DateZone,
        timestamp_ms: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let timestamp = self.date_timestamp_expr(timestamp_ms)?;
        let context = match zone {
            smelt_hir::DateZone::Utc => None,
            smelt_hir::DateZone::Local => self.date_context_zone_expr(timestamp_ms)?,
        };
        let timestamp_text = match zone {
            smelt_hir::DateZone::Utc => timestamp,
            smelt_hir::DateZone::Local => local_time(&timestamp, context.as_ref()),
        };
        let (trait_use, accessor) = match part {
            smelt_hir::DatePart::FullYear => ("chrono::Datelike as _", "smelt_date.year() as f64"),
            smelt_hir::DatePart::Month => ("chrono::Datelike as _", "smelt_date.month0() as f64"),
            smelt_hir::DatePart::Date => ("chrono::Datelike as _", "smelt_date.day() as f64"),
            smelt_hir::DatePart::Day => (
                "chrono::Datelike as _",
                "smelt_date.weekday().num_days_from_sunday() as f64",
            ),
            smelt_hir::DatePart::Hour => ("chrono::Timelike as _", "smelt_date.hour() as f64"),
            smelt_hir::DatePart::Minute => ("chrono::Timelike as _", "smelt_date.minute() as f64"),
            smelt_hir::DatePart::Second => ("chrono::Timelike as _", "smelt_date.second() as f64"),
            smelt_hir::DatePart::Millisecond => (
                "chrono::Timelike as _",
                "(smelt_date.nanosecond() / 1_000_000) as f64",
            ),
        };
        Ok(RustExpr::atom(format!(
            "{{ use {trait_use}; let smelt_timestamp_ms = ({timestamp_text}) as f64; if smelt_timestamp_ms.is_finite() {{ chrono::DateTime::<chrono::Utc>::from_timestamp_millis(smelt_timestamp_ms as i64).map_or(f64::NAN, |smelt_date| {accessor}) }} else {{ f64::NAN }} }}",
            timestamp_text = timestamp_text.delimited()
        )))
    }

    /// Converts a JavaScript date setter to a replacement timestamp: the UTC
    /// field update, between `LocalTime(t)` and `UTC(..)` for a local-time
    /// setter ([`local_time`], [`utc_from_local_ms`]).
    pub(super) fn date_set_part_expr(
        &self,
        part: smelt_hir::DatePart,
        zone: smelt_hir::DateZone,
        timestamp_ms: &Operand,
        values: &[Operand],
    ) -> Result<RustExpr, EmitError> {
        if values.is_empty() {
            return Err(EmitError::new("Date setter requires at least one value"));
        }
        let timestamp = self.date_timestamp_expr(timestamp_ms)?;
        let context = match zone {
            smelt_hir::DateZone::Utc => None,
            smelt_hir::DateZone::Local => self.date_context_zone_expr(timestamp_ms)?,
        };
        let zone_local = context.as_ref().map(|_| RustExpr::path("smelt_zone"));
        let timestamp_text = match zone {
            smelt_hir::DateZone::Utc => timestamp,
            smelt_hir::DateZone::Local => local_time(&timestamp, zone_local.as_ref()),
        };
        let value_texts = values
            .iter()
            .map(|value| self.date_timestamp_expr(value))
            .collect::<Result<Vec<_>, _>>()?;
        let values_are_finite = value_texts
            .iter()
            .map(|value| format!("(({value}) as f64).is_finite()", value = value.delimited()))
            .collect::<Vec<_>>()
            .join(" && ");
        let update = match part {
            smelt_hir::DatePart::FullYear => {
                let Some(year) = value_texts.first() else {
                    return Err(EmitError::new("Date.setFullYear requires a year value"));
                };
                let month = value_texts
                    .get(1)
                    .map_or("smelt_date.month0()", RustExpr::as_str);
                let day = value_texts
                    .get(2)
                    .map_or("smelt_date.day()", RustExpr::as_str);
                format!(
                    "{{ let smelt_month_index = {month} as i32; let smelt_normalized_year = ({year} as i32) + smelt_month_index.div_euclid(12); let smelt_normalized_month0 = smelt_month_index.rem_euclid(12) as u32; chrono::NaiveDate::from_ymd_opt(smelt_normalized_year, smelt_normalized_month0 + 1, 1).and_then(|smelt_base| smelt_base.and_hms_nano_opt(smelt_date.hour(), smelt_date.minute(), smelt_date.second(), smelt_date.nanosecond())).map(|smelt_base| smelt_base + chrono::Duration::days(({day} as i64) - 1)).map(|smelt_date| smelt_date.and_utc()) }}",
                    year = year.as_cast_operand()
                )
            }
            smelt_hir::DatePart::Month => {
                let Some(month) = value_texts.first() else {
                    return Err(EmitError::new("Date.setMonth requires a month value"));
                };
                let day = value_texts
                    .get(1)
                    .map_or("smelt_date.day()", RustExpr::as_str);
                format!(
                    "{{ let smelt_month_index = {month} as i32; let smelt_normalized_year = smelt_date.year() + smelt_month_index.div_euclid(12); let smelt_normalized_month0 = smelt_month_index.rem_euclid(12) as u32; chrono::NaiveDate::from_ymd_opt(smelt_normalized_year, smelt_normalized_month0 + 1, 1).and_then(|smelt_base| smelt_base.and_hms_nano_opt(smelt_date.hour(), smelt_date.minute(), smelt_date.second(), smelt_date.nanosecond())).map(|smelt_base| smelt_base + chrono::Duration::days(({day} as i64) - 1)).map(|smelt_date| smelt_date.and_utc()) }}",
                    month = month.as_cast_operand()
                )
            }
            smelt_hir::DatePart::Date => {
                let Some(day) = value_texts.first() else {
                    return Err(EmitError::new("Date.setDate requires a day value"));
                };
                format!(
                    "chrono::NaiveDate::from_ymd_opt(smelt_date.year(), smelt_date.month(), 1).and_then(|smelt_base| smelt_base.and_hms_nano_opt(smelt_date.hour(), smelt_date.minute(), smelt_date.second(), smelt_date.nanosecond())).map(|smelt_base| smelt_base + chrono::Duration::days(({day} as i64) - 1)).map(|smelt_date| smelt_date.and_utc())",
                    day = day.as_cast_operand()
                )
            }
            smelt_hir::DatePart::Day => {
                return Err(EmitError::new("Date.setDay is not a JavaScript API"));
            }
            smelt_hir::DatePart::Hour => {
                let Some(hour) = value_texts.first() else {
                    return Err(EmitError::new("Date.setHours requires an hour value"));
                };
                let minute = value_texts
                    .get(1)
                    .map_or("smelt_date.minute()", RustExpr::as_str);
                let second = value_texts
                    .get(2)
                    .map_or("smelt_date.second()", RustExpr::as_str);
                let milli = value_texts.get(3).map_or(
                    "smelt_date.timestamp_subsec_millis() as f64",
                    RustExpr::as_str,
                );
                format!(
                    "chrono::NaiveDate::from_ymd_opt(smelt_date.year(), smelt_date.month(), smelt_date.day()).and_then(|smelt_base| smelt_base.and_hms_milli_opt(0, 0, 0, 0)).map(|smelt_base| smelt_base + chrono::Duration::milliseconds((({hour} as i64) * 3_600_000) + (({minute} as i64) * 60_000) + (({second} as i64) * 1_000) + ({milli} as i64))).map(|smelt_date| smelt_date.and_utc())",
                    hour = hour.as_cast_operand()
                )
            }
            smelt_hir::DatePart::Minute => {
                let Some(minute) = value_texts.first() else {
                    return Err(EmitError::new("Date.setMinutes requires a minute value"));
                };
                let second = value_texts
                    .get(1)
                    .map_or("smelt_date.second()", RustExpr::as_str);
                let milli = value_texts.get(2).map_or(
                    "smelt_date.timestamp_subsec_millis() as f64",
                    RustExpr::as_str,
                );
                format!(
                    "chrono::NaiveDate::from_ymd_opt(smelt_date.year(), smelt_date.month(), smelt_date.day()).and_then(|smelt_base| smelt_base.and_hms_milli_opt(smelt_date.hour(), 0, 0, 0)).map(|smelt_base| smelt_base + chrono::Duration::milliseconds((({minute} as i64) * 60_000) + (({second} as i64) * 1_000) + ({milli} as i64))).map(|smelt_date| smelt_date.and_utc())",
                    minute = minute.as_cast_operand()
                )
            }
            smelt_hir::DatePart::Second => {
                let Some(second) = value_texts.first() else {
                    return Err(EmitError::new("Date.setSeconds requires a second value"));
                };
                let milli = value_texts.get(1).map_or(
                    "smelt_date.timestamp_subsec_millis() as f64",
                    RustExpr::as_str,
                );
                format!(
                    "chrono::NaiveDate::from_ymd_opt(smelt_date.year(), smelt_date.month(), smelt_date.day()).and_then(|smelt_base| smelt_base.and_hms_milli_opt(smelt_date.hour(), smelt_date.minute(), 0, 0)).map(|smelt_base| smelt_base + chrono::Duration::milliseconds((({second} as i64) * 1_000) + ({milli} as i64))).map(|smelt_date| smelt_date.and_utc())",
                    second = second.as_cast_operand()
                )
            }
            smelt_hir::DatePart::Millisecond => {
                let Some(milli) = value_texts.first() else {
                    return Err(EmitError::new(
                        "Date.setMilliseconds requires a millisecond value",
                    ));
                };
                format!(
                    "chrono::NaiveDate::from_ymd_opt(smelt_date.year(), smelt_date.month(), smelt_date.day()).and_then(|smelt_base| smelt_base.and_hms_milli_opt(smelt_date.hour(), smelt_date.minute(), smelt_date.second(), 0)).map(|smelt_base| smelt_base + chrono::Duration::milliseconds({milli} as i64)).map(|smelt_date| smelt_date.and_utc())",
                    milli = milli.as_cast_operand()
                )
            }
        };
        let updated = RustExpr::atom(format!(
            "{{ use chrono::{{Datelike as _, Timelike as _}}; let smelt_timestamp_ms = ({timestamp_text}) as f64; if smelt_timestamp_ms.is_finite() && {values_are_finite} {{ chrono::DateTime::<chrono::Utc>::from_timestamp_millis(smelt_timestamp_ms as i64).and_then(|smelt_date| {update}).map(|smelt_date| smelt_date.timestamp_millis()).unwrap_or(i64::MIN) }} else {{ i64::MIN }} }}",
            timestamp_text = timestamp_text.delimited()
        ));
        let new_instant = match zone {
            smelt_hir::DateZone::Utc => updated,
            smelt_hir::DateZone::Local => utc_from_local_ms(&updated, zone_local.as_ref()),
        };
        Ok(match context {
            Some(zone_expr) => RustExpr::atom(format!(
                "{{ let smelt_zone = {context}; {updated} }}",
                context = zone_expr.delimited(),
                updated = new_instant.delimited()
            )),
            None => new_instant,
        })
    }

    /// Converts a parsed URL field access to Rust text using the `url` crate.
    pub(super) fn url_field_expr(
        &self,
        field: smelt_hir::UrlField,
        url: &Operand,
    ) -> Result<RustExpr, EmitError> {
        self.require_string_operands(&[url], "URL field access")?;
        let url_text = self.operand_expr(url)?;
        let parsed = format!(
            "url::Url::parse(&{url_text}).expect(\"URL parse failed\")",
            url_text = url_text.tight()
        );
        // `url::quirks` is the WHATWG accessor set, so a string-held URL reads
        // each component exactly as a `URL` value's getter does.
        let getter = match field {
            smelt_hir::UrlField::Href => "href",
            smelt_hir::UrlField::Protocol => "protocol",
            smelt_hir::UrlField::Username => "username",
            smelt_hir::UrlField::Password => "password",
            smelt_hir::UrlField::Host => "host",
            smelt_hir::UrlField::Hostname => "hostname",
            smelt_hir::UrlField::Port => "port",
            smelt_hir::UrlField::Pathname => "pathname",
            smelt_hir::UrlField::Search => "search",
            smelt_hir::UrlField::Hash => "hash",
            smelt_hir::UrlField::Origin => {
                return Ok(RustExpr::atom(format!("url::quirks::origin(&{parsed})")));
            }
        };
        Ok(RustExpr::opaque(format!(
            "url::quirks::{getter}(&{parsed}).to_owned()"
        )))
    }

    /// Converts a text-file read to Rust text.
    pub(super) fn file_read_expr(&self, path: &Operand) -> Result<RustExpr, EmitError> {
        self.require_string_operands(&[path], "file read")?;
        Ok(RustExpr::atom(format!(
            "std::fs::read_to_string(&{}).expect(\"file read failed\")",
            self.operand_expr(path)?.tight()
        )))
    }

    /// Converts a text-file write to Rust text, returning bytes written.
    pub(super) fn file_write_expr(
        &self,
        path: &Operand,
        text: &Operand,
    ) -> Result<RustExpr, EmitError> {
        self.require_string_operands(&[path, text], "file write")?;
        let path_text = self.operand_expr(path)?;
        let text_text = self.operand_expr(text)?;
        Ok(RustExpr::atom(format!(
            "{{ let smelt_contents = {text_text}; std::fs::write(&{path_text}, &smelt_contents).expect(\"file write failed\"); smelt_contents.len() as i64 }}",
            text_text = text_text.delimited(),
            path_text = path_text.tight()
        )))
    }
}

/// `LocalTime(t)` of the time value `timestamp_text` (any numeric Rust type):
/// `t` plus the process zone's offset at `t` (`smelt_date_local_offset`), an
/// `f64` that is `NaN` for a non-finite or out-of-range `t`.
fn local_time(timestamp_text: &RustExpr, explicit_zone: Option<&RustExpr>) -> RustExpr {
    let offset = explicit_zone.map_or_else(
        || "smelt_date_local_offset(smelt_local_t as i64)".to_owned(),
        |zone| {
            format!(
                "smelt_date_context_offset(smelt_local_t as i64, {zone})",
                zone = zone.delimited()
            )
        },
    );
    RustExpr::atom(format!(
        "{{ let smelt_local_t = ({timestamp_text}) as f64; if smelt_local_t.is_finite() {{ {offset}.map_or(f64::NAN, |smelt_offset| smelt_local_t + f64::from(smelt_offset) * 1000.0) }} else {{ f64::NAN }} }}",
        timestamp_text = timestamp_text.delimited()
    ))
}

/// `UTC(t)` of the local time value `local_text`, an `i64` whose `i64::MIN`
/// stands for `NaN` (the date templates' result form): `t` minus the offset
/// the process zone gives that wall-clock time
/// (`smelt_date_utc_offset_for_local`).
fn utc_from_local_ms(local_text: &RustExpr, explicit_zone: Option<&RustExpr>) -> RustExpr {
    let offset = explicit_zone.map_or_else(
        || "smelt_date_utc_offset_for_local(smelt_local_ms)".to_owned(),
        |zone| {
            format!(
                "smelt_date_context_wall_offset(smelt_local_ms, {zone})",
                zone = zone.delimited()
            )
        },
    );
    RustExpr::atom(format!(
        "{{ let smelt_local_ms: i64 = {local_text}; if smelt_local_ms == i64::MIN {{ i64::MIN }} else {{ {offset}.map_or(i64::MIN, |smelt_offset| smelt_local_ms - i64::from(smelt_offset) * 1000) }} }}",
        local_text = local_text.delimited()
    ))
}

/// The Rust text that reads the date string held in the `&str`-like local
/// `text` as a time value in milliseconds: the one date-string rule both the
/// typed (`string`) and the erased (`unknown`) `new Date(text)` arms emit.
///
/// In order: RFC 3339 with an offset; `Date.prototype.toString`'s form, its
/// parenthesized zone name ignored as `Date.parse` ignores it; an ISO
/// date-time WITHOUT an offset, or a slashed date, which ECMAScript (and V8)
/// read as LOCAL time (`smelt_date_utc_offset_for_local`); an ISO date alone, which
/// is UTC midnight; else a number's text, else `NaN`.
fn date_string_parse_text(text: &str) -> String {
    format!(
        "chrono::DateTime::parse_from_rfc3339(&{text}).or_else(|_| chrono::DateTime::parse_from_str({text}.rsplit_once(\" (\").map_or(&{text}[..], |(smelt_head, _)| smelt_head), \"%a %b %d %Y %H:%M:%S GMT%z\")).map(|smelt_date| smelt_date.timestamp_millis() as f64).or_else(|_| chrono::NaiveDateTime::parse_from_str(&{text}, \"%Y-%m-%dT%H:%M:%S%.f\").or_else(|_| chrono::NaiveDateTime::parse_from_str(&{text}, \"%Y-%m-%dT%H:%M\")).or_else(|_| chrono::NaiveDate::parse_from_str(&{text}, \"%Y/%m/%d\").map(|smelt_date| smelt_date.and_hms_opt(0, 0, 0).unwrap_or_default())).map(|smelt_date| {{ let smelt_local_ms = smelt_date.and_utc().timestamp_millis(); smelt_date_utc_offset_for_local(smelt_local_ms).map_or(f64::NAN, |smelt_offset| (smelt_local_ms - i64::from(smelt_offset) * 1000) as f64) }})).or_else(|_| chrono::NaiveDate::parse_from_str(&{text}, \"%Y-%m-%d\").map(|smelt_date| smelt_date.and_hms_opt(0, 0, 0).unwrap_or_default().and_utc().timestamp_millis() as f64)).unwrap_or_else(|_| {text}.parse::<f64>().unwrap_or(f64::NAN))"
    )
}
