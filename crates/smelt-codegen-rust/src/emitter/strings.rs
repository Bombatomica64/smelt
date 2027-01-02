//! Strings emission helpers.

use super::*;
use crate::emitter::list_chain::ListChain;
use crate::runtime_demand::Need;
use crate::rust::RustExpr;

/// The local a string slice binds its receiver's length to, read by both bounds.
const SMELT_STRING_LEN: &str = "smelt_len_units";

impl FunctionEmitter<'_> {
    /// `isWellFormed()` (`repair == false`, a `bool`) or `toWellFormed()`
    /// (`repair == true`, a string) over a JavaScript string's code units.
    pub(super) fn string_well_formed_expr(
        &self,
        operand: &Operand,
        repair: bool,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let receiver_text = self.string_like_operand_expr(operand, "well-formed string")?;
        let (method_name, result_ty) = if repair {
            ("to_well_formed", self.type_id(Type::String)?)
        } else {
            ("is_well_formed", self.type_id(Type::Bool)?)
        };
        let result = receiver_text
            .read_in_place()
            .postfix(format!(".{method_name}()"));
        self.rendered_at_type(&result, result_ty, dest_ty, &self.render_scope())
    }

    /// Converts a string case operation to its Rust text representation.
    pub(super) fn string_case_expr(
        &self,
        op: smelt_hir::StringCaseOp,
        operand: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let receiver_text = self.string_like_operand_expr(operand, "string case")?;
        let method_name = match (op, self.indexes_utf16()) {
            (smelt_hir::StringCaseOp::Lower, true) => "to_lower_case",
            (smelt_hir::StringCaseOp::Upper, true) => "to_upper_case",
            (smelt_hir::StringCaseOp::Lower, false) => "to_lowercase",
            (smelt_hir::StringCaseOp::Upper, false) => "to_uppercase",
        };
        // The case operation always yields a `String`. A `.to_lowercase()` /
        // `.to_uppercase()` call is a postfix expression, so the rendered value
        // is an atom, and the coercion seam (not this caller) owns the
        // parenthesization decision.
        let result = receiver_text
            .read_in_place()
            .postfix(format!(".{method_name}()"));
        if matches!(
            self.mir.types.get(dest_ty),
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
        ) {
            let string_ty = self.type_id(self.text_type())?;
            self.erase_value(&RenderedValue::new(result, string_ty))
        } else {
            Ok(result)
        }
    }

    /// Converts Unicode normalization to Rust text through `unicode-normalization`.
    pub(super) fn string_normalize_expr(
        &self,
        form: smelt_hir::StringNormalizeForm,
        operand: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let receiver_text = self.string_like_operand_expr(operand, "string normalize")?;
        let method_name = match form {
            smelt_hir::StringNormalizeForm::Nfc => "nfc",
            smelt_hir::StringNormalizeForm::Nfd => "nfd",
            smelt_hir::StringNormalizeForm::Nfkc => "nfkc",
            smelt_hir::StringNormalizeForm::Nfkd => "nfkd",
        };
        let host_text = self.host_utf8_text(receiver_text.read_in_place());
        Ok(RustExpr::opaque(self.text_from_string(&format!(
            "unicode_normalization::UnicodeNormalization::{method_name}({host_text}.as_str()).collect::<String>()", host_text = host_text.tight()
        ))))
    }

    /// Converts a normalization to a form only known at run time to a call of
    /// the runtime's, which throws for a name that is none of the four.
    pub(super) fn string_normalize_to_expr(
        &self,
        operand: &Operand,
        form: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let text = self.host_utf8_text(self.string_like_operand_expr(operand, "string normalize")?);
        let form_ty = self.operand_ty(form)?;
        let form_text = if matches!(self.mir.types.get(form_ty), Some(Type::String)) {
            let name =
                self.host_utf8_text(self.string_like_operand_expr(form, "normalization form")?);
            format!("Some({}.as_str())", name.tight())
        } else {
            let optional = self.type_id(Type::Optional(
                self.type_id(Type::String)?,
                smelt_hir::Absence::Undefined,
            ))?;
            format!(
                "{}.map(|smelt_form| smelt_form.to_string()).as_deref()",
                self.value_at_type(form, optional)?.tight()
            )
        };
        Ok(RustExpr::opaque(self.text_from_string(&format!(
            "smelt_string_normalize({text}.as_str(), {form_text})",
            text = text.tight()
        ))))
    }

    /// Converts one of the four JavaScript URI transcoding globals to a call to
    /// its runtime helper.
    ///
    /// The encoders are total, and only that INFALLIBLE direction reaches this
    /// rvalue path. The decoders never do: ECMA-262 rejects malformed input
    /// with a `URIError`, so `decodeURI`/`decodeURIComponent` are fallible and
    /// lower to a call terminator (`Callee::Op`) whose unwind edge makes that
    /// `URIError` catchable. Encoding cannot fail for well-formed UTF-16 input,
    /// so it needs no such edge and keeps the cheaper form.
    pub(super) fn uri_transcode_expr(
        &self,
        op: smelt_hir::UriTranscodeOp,
        operand: &Operand,
    ) -> Result<RustExpr, EmitError> {
        use smelt_hir::UriTranscodeOp;
        use smelt_stdlib::runtime_symbols::strings;

        let name = match op {
            UriTranscodeOp::Encode => "encodeURI",
            UriTranscodeOp::EncodeComponent => "encodeURIComponent",
            UriTranscodeOp::Decode => "decodeURI",
            UriTranscodeOp::DecodeComponent => "decodeURIComponent",
        };
        let receiver_text = self.string_like_operand_expr(operand, name)?;
        let helper = match op {
            UriTranscodeOp::Encode => strings::ENCODE_URI,
            UriTranscodeOp::EncodeComponent => strings::ENCODE_URI_COMPONENT,
            UriTranscodeOp::Decode => strings::DECODE_URI,
            UriTranscodeOp::DecodeComponent => strings::DECODE_URI_COMPONENT,
        };
        if op.is_fallible() {
            // A fallible op is a call terminator's callee; an `.expect(..)` here
            // would abort where JavaScript lets a `catch` run.
            return Err(EmitError::new(format!(
                "internal: fallible `{name}` reached the infallible rvalue path"
            )));
        }
        // The encoders answer UTF-8 `String`; the value is this body's string.
        Ok(RustExpr::chain(self.text_from_string(&format!(
            "{helper}({receiver_text})",
            receiver_text = receiver_text.looked_at().delimited()
        ))))
    }

    /// Converts JavaScript `left.localeCompare(right)` to a call to the runtime
    /// collation helper (`smelt_locale_compare`).
    ///
    /// Both operands are string-like, so they reach the helper as `&str`; the
    /// helper answers the negative / zero / positive `f64` that a comparator
    /// contract expects. See the runtime item for which collation levels are
    /// modeled.
    pub(super) fn string_locale_compare_expr(
        &self,
        left: &Operand,
        right: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let left_text = self.string_like_operand_expr(left, "localeCompare")?;
        let right_text = self.string_like_operand_expr(right, "localeCompare")?;
        Ok(RustExpr::chain(format!(
            "{locale_compare}({left_text}, {right_text})",
            locale_compare = smelt_stdlib::runtime_symbols::strings::LOCALE_COMPARE,
            left_text = left_text.looked_at().delimited(),
            right_text = right_text.looked_at().delimited(),
        )))
    }

    /// Converts a string trim operation to Rust text.
    pub(super) fn string_trim_expr(
        &self,
        side: smelt_hir::StringTrimSide,
        operand: &Operand,
    ) -> Result<RustExpr, EmitError> {
        if !matches!(
            self.mir.types.get(self.operand_ty(operand)?),
            Some(Type::String | Type::PyStr)
        ) {
            return Err(EmitError::new("string trim operand must be a string"));
        }
        let method_name = match side {
            smelt_hir::StringTrimSide::Both => "trim",
            smelt_hir::StringTrimSide::Start => "trim_start",
            smelt_hir::StringTrimSide::End => "trim_end",
        };
        // The trimmed view, owned: a `JsStr` view's `to_js_string`, a `&str`'s
        // `to_owned`.
        let to_owned = if self.indexes_utf16() {
            "to_js_string"
        } else {
            "to_owned"
        };
        Ok({
            let receiver = self.operand_expr(operand)?.read_in_place();
            receiver.postfix(format!(".{method_name}().{to_owned}()"))
        })
    }

    /// Converts a string affix operation to Rust text.
    pub(super) fn string_affix_expr(
        &self,
        op: smelt_hir::StringAffixOp,
        haystack: &Operand,
        needle: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let haystack_text = self.string_like_operand_expr(haystack, "string affix")?;
        let needle_text = self.string_like_operand_expr(needle, "string affix")?;
        let method_name = match op {
            smelt_hir::StringAffixOp::StartsWith => "starts_with",
            smelt_hir::StringAffixOp::EndsWith => "ends_with",
        };
        Ok(haystack_text.read_in_place().postfix(format!(
            ".{method_name}({needle_text})",
            needle_text = needle_text.looked_at().delimited()
        )))
    }

    /// Converts a string search operation to Rust text.
    pub(super) fn string_search_expr(
        &self,
        op: smelt_hir::StringSearchOp,
        haystack: &Operand,
        needle: &Operand,
        from_index: Option<&Operand>,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let (missing, cast) = match self.mir.types.get(dest_ty) {
            Some(Type::Int) => ("-1", "i64"),
            Some(Type::Float) => ("-1.0", "f64"),
            _ => return Err(EmitError::new("string search destination must be numeric")),
        };
        let method_name = match op {
            smelt_hir::StringSearchOp::Find => "find",
            smelt_hir::StringSearchOp::RFind => "rfind",
            smelt_hir::StringSearchOp::Regex => {
                return self.string_regex_search_expr(haystack, needle, missing, cast);
            }
        };
        // A string haystack is read by borrow: searching only looks at it.
        let haystack_text = if self
            .mir
            .types
            .get(self.operand_ty(haystack)?)
            .is_some_and(Type::is_text)
        {
            RustExpr::atom(format!(
                "&{}",
                self.operand_borrow_expr(haystack)?
                    .parenthesized_if_needed()
            ))
        } else {
            self.string_like_operand_expr(haystack, "string search")?
        };
        let needle_text = self.string_like_operand_expr(needle, "string search")?;
        // A JavaScript string searches its code units directly; every index in
        // and out is a unit index.
        if self.indexes_utf16() {
            let from_text = match from_index {
                Some(from_index_operand) => format!(
                    "({} as i64).max(0) as usize",
                    self.value_at_type(from_index_operand, self.type_id(Type::Float)?)?
                        .as_cast_operand()
                ),
                None if op == smelt_hir::StringSearchOp::Find => "0".to_owned(),
                None => "usize::MAX".to_owned(),
            };
            let search_method = if op == smelt_hir::StringSearchOp::Find {
                "index_of"
            } else {
                "last_index_of"
            };
            let receiver = if self
                .mir
                .types
                .get(self.operand_ty(haystack)?)
                .is_some_and(Type::is_text)
            {
                self.operand_borrow_expr(haystack)?
            } else {
                haystack_text
            };
            return Ok(RustExpr::atom(format!(
                "{receiver}.{search_method}({needle_text}, {from_text}).map_or({missing}, |smelt_index| smelt_index as {cast})",
                receiver = receiver.parenthesized_if_needed(),
                needle_text = needle_text.looked_at().delimited(),
            )));
        }
        if let Some(from_index_operand) = from_index {
            let index_text = self.value_at_type(from_index_operand, self.type_id(Type::Float)?)?;
            return match op {
                smelt_hir::StringSearchOp::Find => Ok(RustExpr::atom(format!(
                    "{{ let smelt_haystack = {haystack_text}; let smelt_needle = {needle_text}; let smelt_from = ({index_text} as i64).max(0) as usize; let (smelt_prefix_bytes, smelt_prefix_index) = {seek}; smelt_haystack.get(smelt_prefix_bytes..).and_then(|smelt_suffix| smelt_suffix.find(&smelt_needle).map(|smelt_index| (smelt_prefix_index + {suffix_index}) as {cast})).unwrap_or({missing}) }}",
                    seek = self.string_seek_text("smelt_haystack", "smelt_from"),
                    suffix_index = self.string_index_of_byte_text("smelt_suffix", "smelt_index"),
                    haystack_text = haystack_text.named_for_a_look().delimited(),
                    needle_text = needle_text.delimited(),
                    index_text = index_text.as_cast_operand(),
                ))),
                smelt_hir::StringSearchOp::RFind => Ok(RustExpr::atom(format!(
                    "{{ let smelt_haystack = {haystack_text}; let smelt_needle = {needle_text}; let smelt_from = ({index_text} as i64).max(0) as usize; let smelt_end_index = smelt_from.saturating_add({needle_len}); let smelt_end_byte = {end_byte}; smelt_haystack[..smelt_end_byte].rfind(&smelt_needle).map_or({missing}, |smelt_idx| {found_index} as {cast}) }}",
                    needle_len = self.string_len_text("smelt_needle"),
                    end_byte = self.string_byte_of_text("smelt_haystack", "smelt_end_index"),
                    found_index = self.string_index_of_byte_text("smelt_haystack", "smelt_idx"),
                    haystack_text = haystack_text.named_for_a_look().delimited(),
                    needle_text = needle_text.delimited(),
                    index_text = index_text.as_cast_operand(),
                ))),
                // `search` takes no position argument; the frontend never
                // builds one.
                smelt_hir::StringSearchOp::Regex => {
                    Err(EmitError::new("String.search takes no fromIndex"))
                }
            };
        }
        Ok(RustExpr::atom(format!(
            "{{ let smelt_haystack = &{haystack_text}; smelt_haystack.{method_name}({needle_text}).map_or({missing}, |smelt_idx| {found_index} as {cast}) }}",
            haystack_text = haystack_text.parenthesized_if_needed(),
            found_index = self.string_index_of_byte_text("smelt_haystack", "smelt_idx"),
            needle_text = needle_text.looked_at().delimited(),
        )))
    }

    /// Render `haystack.search(pattern)`: the UTF-16 index of the first match
    /// (JavaScript string indices count UTF-16 code units), or `-1`. A string
    /// pattern is compiled as a `RegExp` with no flags, as `search` does.
    fn string_regex_search_expr(
        &self,
        haystack: &Operand,
        needle: &Operand,
        missing: &str,
        cast: &str,
    ) -> Result<RustExpr, EmitError> {
        let haystack_text = self.string_like_operand_expr(haystack, "string search")?;
        let regex_text = if self
            .mir
            .types
            .get(self.operand_ty(needle)?)
            .is_some_and(Type::is_text)
        {
            format!(
                "SmeltRegExp::new({}, String::new())",
                self.operand_expr(needle)?.delimited()
            )
        } else {
            self.operand_expr(needle)?.into_string()
        };
        Ok(RustExpr::atom(format!(
            "{{ let smelt_haystack = {haystack_text}; let smelt_regex = {regex_text}; smelt_regex.search_index(&smelt_haystack).map_or({missing}, |smelt_index| smelt_index as {cast}) }}",
            haystack_text = haystack_text.named_for_a_look().delimited()
        )))
    }

    /// Converts a string replacement operation to Rust text.
    pub(super) fn string_replace_expr(
        &self,
        op: smelt_hir::StringReplaceOp,
        haystack: &Operand,
        pattern: &Operand,
        replacement: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let haystack_text = self.string_like_operand_expr(haystack, "string replace")?;
        let replacement_text = self.string_like_operand_expr(replacement, "string replace")?;
        if matches!(
            self.mir.types.get(self.operand_ty(pattern)?),
            Some(Type::Class { name, .. }) if self.is_regexp_class_symbol(*name)?
        ) {
            let regex_text = self.regexp_operand_expr(pattern)?;
            return Ok(regex_text.postfix(format!(
                ".replace_string({haystack_text}, {replacement_text})",
                haystack_text = haystack_text.looked_at().delimited(),
                replacement_text = replacement_text.looked_at().delimited()
            )));
        }
        self.pattern_replace_expr(op, haystack, pattern, replacement)
    }

    /// `haystack.replace(text, replacement)`, or `replaceAll`, by a text.
    pub(super) fn text_replace_expr(
        &self,
        op: smelt_hir::StringReplaceOp,
        haystack_text: &RustExpr,
        pattern_text: &RustExpr,
        replacement_text: &RustExpr,
    ) -> RustExpr {
        if self.indexes_utf16() {
            let method_name = match op {
                smelt_hir::StringReplaceOp::First => "replace_first",
                smelt_hir::StringReplaceOp::All => "replace_all",
            };
            return haystack_text.read_in_place().postfix(format!(
                ".{method_name}({pattern_text}, {replacement_text})",
                pattern_text = pattern_text.looked_at().delimited(),
                replacement_text = replacement_text.looked_at().delimited()
            ));
        }
        match op {
            smelt_hir::StringReplaceOp::First => haystack_text.read_in_place().postfix(format!(
                ".replacen({pattern_text}, {replacement_text}, 1)",
                pattern_text = pattern_text.looked_at().delimited(),
                replacement_text = replacement_text.looked_at().delimited()
            )),
            smelt_hir::StringReplaceOp::All => haystack_text.read_in_place().postfix(format!(
                ".replace({pattern_text}, {replacement_text})",
                pattern_text = pattern_text.looked_at().delimited(),
                replacement_text = replacement_text.looked_at().delimited()
            )),
        }
    }

    /// Converts a string remove-prefix/remove-suffix operation to Rust text.
    pub(super) fn string_remove_affix_expr(
        &self,
        op: smelt_hir::StringAffixOp,
        haystack: &Operand,
        affix: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let haystack_text = self.string_like_operand_expr(haystack, "string remove-affix")?;
        let affix_text = self.string_like_operand_expr(affix, "string remove-affix")?;
        let method_name = match op {
            smelt_hir::StringAffixOp::StartsWith => "strip_prefix",
            smelt_hir::StringAffixOp::EndsWith => "strip_suffix",
        };
        if self.indexes_utf16() {
            let check = if method_name == "strip_prefix" {
                "starts_with"
            } else {
                "ends_with"
            };
            let cut = if method_name == "strip_prefix" {
                "smelt_text.slice(smelt_affix.len(), smelt_text.len())"
            } else {
                "smelt_text.slice(0, smelt_text.len() - smelt_affix.len())"
            };
            return Ok(RustExpr::atom(format!(
                "{{ let smelt_text = {haystack_text}; let smelt_affix = {affix_text}; if smelt_text.{check}(&smelt_affix) {{ {cut} }} else {{ smelt_text }} }}",
                haystack_text = haystack_text.delimited(),
                affix_text = affix_text.delimited()
            )));
        }
        Ok(haystack_text.postfix(format!(
            ".{method_name}({affix_text}).unwrap_or({haystack_text}).to_owned()",
            affix_text = affix_text.looked_at().delimited(),
            haystack_text = haystack_text.looked_at().delimited()
        )))
    }

    /// Converts a string repeat operation to Rust text.
    pub(super) fn string_repeat_expr(
        &self,
        operand: &Operand,
        count: &Operand,
    ) -> Result<RustExpr, EmitError> {
        if !matches!(
            self.mir.types.get(self.operand_ty(operand)?),
            Some(Type::String | Type::PyStr)
        ) || !matches!(
            self.mir.types.get(self.operand_ty(count)?),
            Some(Type::Int | Type::Float)
        ) {
            return Err(EmitError::new(
                "string repeat requires a string receiver and numeric count",
            ));
        }
        // An integer count is clamped at zero: `i64 as usize` would wrap a
        // negative count into a huge allocation, where Python's `"ab" * -1` is
        // `""`. A float count already saturates at zero through `as usize`.
        let count_expr = self.operand_expr(count)?;
        let count_text = if matches!(self.mir.types.get(self.operand_ty(count)?), Some(Type::Int)) {
            // `i64::max` pins the width: a bare negative literal count would
            // otherwise default to `i32` against the `usize` cast.
            format!(
                "i64::max({count_expr}, 0) as usize",
                count_expr = count_expr.delimited()
            )
        } else {
            format!(
                "{count_expr} as usize",
                count_expr = count_expr.as_cast_operand()
            )
        };
        let receiver = self.operand_expr(operand)?;
        Ok(receiver
            .read_in_place()
            .postfix(format!(".repeat({count_text})")))
    }

    /// Renders a string repeated a count of times JavaScript may reject: the
    /// checked runtime helper, which throws the `RangeError`.
    pub(super) fn checked_string_repeat_expr(
        &self,
        operand: &Operand,
        count: &Operand,
    ) -> Result<RustExpr, EmitError> {
        Ok(RustExpr::chain(format!(
            "smelt_string_repeat({}, {})",
            self.operand_expr(operand)?.looked_at().delimited(),
            self.float_operand_expr(count)?.delimited()
        )))
    }

    /// Converts a string padding operation to Rust text.
    ///
    /// The generated code counts Rust `char`s rather than JavaScript UTF-16 code units.
    /// Exact Unicode indexing parity is tracked separately with the other string APIs.
    pub(super) fn string_pad_expr(
        &self,
        op: smelt_hir::StringPadOp,
        operand: &Operand,
        target_len: &Operand,
        pad: &Operand,
    ) -> Result<RustExpr, EmitError> {
        if !matches!(
            self.mir.types.get(self.operand_ty(operand)?),
            Some(Type::String | Type::PyStr)
        ) || !matches!(
            self.mir.types.get(self.operand_ty(target_len)?),
            Some(Type::Int | Type::Float)
        ) || !matches!(
            self.mir.types.get(self.operand_ty(pad)?),
            Some(Type::String | Type::PyStr)
        ) {
            return Err(EmitError::new(
                "string padding requires string receiver, numeric target length, and string padding",
            ));
        }
        let operand_expr = self.operand_expr(operand)?;
        let target_len_text = self.operand_expr(target_len)?;
        let pad_text = self.operand_expr(pad)?;
        let result_text = match (op, self.indexes_utf16()) {
            (smelt_hir::StringPadOp::Start, true) => "smelt_padding + smelt_value",
            (smelt_hir::StringPadOp::End, true) => "smelt_value.to_owned() + &smelt_padding",
            (smelt_hir::StringPadOp::Start, false) => {
                "format!(\"{}{}\", smelt_padding, smelt_value)"
            }
            (smelt_hir::StringPadOp::End, false) => "format!(\"{}{}\", smelt_value, smelt_padding)",
        };
        let padding = self.string_padding_text("smelt_pad", "smelt_needed");
        Ok(RustExpr::atom(format!(
            "{{ let smelt_value = {operand_expr}; let smelt_target_len = {target_len_text} as usize; let smelt_pad = {pad_text}; let smelt_current_len = {current_len}; if smelt_current_len >= smelt_target_len || smelt_pad.is_empty() {{ smelt_value.to_owned() }} else {{ let smelt_needed = smelt_target_len - smelt_current_len; let smelt_padding: {text_type} = {padding}; {result_text} }} }}",
            text_type = self.text_type_name(),
            current_len = self.string_len_text("smelt_value"),
            operand_expr = operand_expr.looked_at().delimited(),
            target_len_text = target_len_text.as_cast_operand(),
            pad_text = pad_text.looked_at().delimited(),
        )))
    }

    /// Converts a string character predicate operation to Rust text.
    pub(super) fn string_predicate_expr(
        &self,
        op: smelt_hir::StringPredicateOp,
        operand: &Operand,
    ) -> Result<RustExpr, EmitError> {
        if !matches!(
            self.mir.types.get(self.operand_ty(operand)?),
            Some(Type::String | Type::PyStr)
        ) {
            return Err(EmitError::new("string predicate operand must be a string"));
        }
        let operand_expr = self.operand_expr(operand)?;
        // `isupper`/`islower`: some cased character, and none of the other
        // case (CPython's rule; a string without cased characters is neither).
        let cased = |present: &str, absent: &str| {
            RustExpr::loose(format!(
                "{operand_expr}.chars().any(|smelt_char| smelt_char.{present}()) && !{operand_expr}.chars().any(|smelt_char| smelt_char.{absent}())",
                operand_expr = operand_expr.tight()
            ))
        };
        let method_name = match op {
            smelt_hir::StringPredicateOp::IsDigit => "is_ascii_digit",
            smelt_hir::StringPredicateOp::IsAlpha => "is_alphabetic",
            smelt_hir::StringPredicateOp::IsAlnum => "is_alphanumeric",
            smelt_hir::StringPredicateOp::IsSpace => "is_whitespace",
            smelt_hir::StringPredicateOp::IsUpper => {
                return Ok(cased("is_uppercase", "is_lowercase"));
            }
            smelt_hir::StringPredicateOp::IsLower => {
                return Ok(cased("is_lowercase", "is_uppercase"));
            }
        };
        Ok(RustExpr::loose(format!(
            // A closure, not a `char::` path: `char::is_ascii_digit` takes `&self`
            // while `chars()` yields owned `char`s.
            "!{operand_expr}.is_empty() && {operand_expr}.chars().all(|smelt_char| smelt_char.{method_name}())",
            operand_expr = operand_expr.tight()
        )))
    }

    /// Whether `haystack` holds a match of `pattern`, a `RegExp` (`SmeltRegExp`):
    /// the TypeScript frontend lowers only a stateless `test` to this.
    pub(super) fn regex_is_match_expr(
        &self,
        pattern: &Operand,
        haystack: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let regexp_text = self.regexp_operand_expr(pattern)?;
        let haystack_text = self.string_like_operand_expr(haystack, "regex match")?;
        Ok(regexp_text.postfix(format!(
            ".is_match({haystack_text})",
            haystack_text = haystack_text.looked_at().delimited()
        )))
    }

    /// `haystack` with the matches of `pattern`, a `RegExp`, replaced by the text
    /// `replacement` expands to: ECMA-262 `@@replace`, all of them when the pattern
    /// has the `g` flag.
    pub(super) fn regex_replace_expr(
        &self,
        pattern: &Operand,
        haystack: &Operand,
        replacement: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let regex_text = self.regexp_operand_expr(pattern)?;
        let haystack_text = self.string_like_operand_expr(haystack, "regex replace")?;
        let replacement_text = self.string_like_operand_expr(replacement, "regex replace")?;
        Ok(regex_text.postfix(format!(
            ".replace_string({haystack_text}, {replacement_text})",
            haystack_text = haystack_text.looked_at().delimited(),
            replacement_text = replacement_text.looked_at().delimited()
        )))
    }

    /// Converts `String.prototype.replace(re, fn)` to Rust text.
    ///
    /// The pattern is a `SmeltRegExp` (ECMAScript syntax on `regress`), and
    /// `SmeltRegExp::replace_with` hands each match to the replacer as a typed
    /// `SmeltMatch`; or it is a text, whose occurrences `replace_by` numbers. `args` names the ECMA-262 replacer arguments the callback
    /// declared, in order, as resolved by the frontend; each is read off that
    /// match (see [`Self::regex_replacer_argument_texts`]). Only TypeScript
    /// lowers to this op.
    pub(super) fn regex_replace_callback_expr(
        &self,
        op: smelt_hir::StringReplaceOp,
        pattern: &Operand,
        haystack: &Operand,
        callback: &Operand,
        args: &[smelt_hir::RegexReplaceArg],
    ) -> Result<RustExpr, EmitError> {
        let by_text = self
            .mir
            .types
            .get(self.operand_ty(pattern)?)
            .is_some_and(Type::is_text);
        let haystack_text = self.string_like_operand_expr(haystack, "regex replace callback")?;
        let callback_text = self
            .closure_operand_expr(callback)
            .or_else(|_| self.operand_expr(callback))?;
        let arg_texts = self.regex_replacer_argument_texts(args, callback, by_text)?;
        // JavaScript converts the callback's answer to a string (ToString)
        // before substituting it.
        let call_expr = format!(
            "({callback_text})({})",
            arg_texts.join(", "),
            callback_text = callback_text.delimited()
        );
        // What the callback throws leaves the replacement.
        let fallible = matches!(
            self.mir.types.get(self.operand_ty(callback)?),
            Some(Type::Function(function)) if self.function_value_call_is_fallible(function)
        );
        let replaced = if fallible {
            format!("{call_expr}.unwrap_or_else(|smelt_error| smelt_panic_throw(smelt_error))")
        } else {
            call_expr
        };
        let replacement_expr = self.regex_replacement_as_js_string(replaced, callback)?;
        if by_text {
            let all = matches!(op, smelt_hir::StringReplaceOp::All);
            let pattern_text = self.string_like_operand_expr(pattern, "string replace callback")?;
            return Ok(RustExpr::atom(format!(
                "{{ let smelt_haystack = {haystack_text}; let smelt_pattern = {pattern_text}; smelt_haystack.replace_by(&smelt_pattern, {all}, |smelt_index: usize| {replacement_expr}) }}",
                haystack_text = haystack_text.cloned_value().named_for_a_look().delimited(),
                pattern_text = pattern_text.cloned_value().named_for_a_look().delimited()
            )));
        }
        let regex_text = self.regexp_operand_expr(pattern)?;
        Ok(regex_text.postfix(format!(
            ".replace_with({haystack_text}, |smelt_match: &SmeltMatch| {replacement_expr})",
            haystack_text = haystack_text.looked_at().delimited()
        )))
    }

    /// Renders each declared replacer argument as Rust text at the callback's
    /// own parameter type, read off the current match `smelt_match`.
    ///
    /// Every role has one natural Rust rendering and one natural Smelt type:
    ///
    /// | role | rendering | type |
    /// | --- | --- | --- |
    /// | `Matched` | group 0's text | `string` |
    /// | `Capture(n)` | group `n`'s text, `None` when it did not participate | `string \| undefined` |
    /// | `Position` | the match's code unit offset in the subject | `number` |
    /// | `Source` | the whole subject string | `string` |
    ///
    /// The callback may nonetheless have annotated a parameter differently (its
    /// contextual type is only a *hint*), so each rendering is routed through
    /// `rendered_at_type` to the declared parameter type. A callback whose
    /// parameter types are not recoverable keeps the natural rendering.
    fn regex_replacer_argument_texts(
        &self,
        args: &[smelt_hir::RegexReplaceArg],
        callback: &Operand,
        by_text: bool,
    ) -> Result<Vec<String>, EmitError> {
        let param_tys = match self.mir.types.get(self.operand_ty(callback)?) {
            Some(Type::Function(function)) => function.params.clone(),
            _ => Vec::new(),
        };
        let string_ty = self.existing_type_id(Type::String);
        let float_ty = self.existing_type_id(Type::Float);
        let optional_string_ty = string_ty.and_then(|inner| {
            self.existing_type_id(Type::Optional(inner, smelt_hir::Absence::Undefined))
        });
        let mut texts = Vec::with_capacity(args.len());
        for (index, arg) in args.iter().enumerate() {
            let (natural_text, natural_ty) = match arg {
                smelt_hir::RegexReplaceArg::Matched => (
                    RustExpr::chain(if by_text {
                        "smelt_pattern.clone()"
                    } else {
                        "smelt_match.group_owned(0).unwrap_or_default()"
                    }),
                    string_ty,
                ),
                smelt_hir::RegexReplaceArg::Capture(group) => (
                    RustExpr::chain(format!("smelt_match.group_owned({group})")),
                    optional_string_ty,
                ),
                smelt_hir::RegexReplaceArg::Position => (
                    RustExpr::chain(if by_text {
                        "smelt_units_to_number(smelt_index)"
                    } else {
                        "smelt_match.index()"
                    }),
                    float_ty,
                ),
                smelt_hir::RegexReplaceArg::Source => (
                    RustExpr::chain(if by_text {
                        "smelt_haystack.clone()"
                    } else {
                        "smelt_match.input_owned()"
                    }),
                    string_ty,
                ),
            };
            let text = match (natural_ty, param_tys.get(index)) {
                (Some(source), Some(&target)) if source != target => {
                    self.rendered_at_type(&natural_text, source, target, &self.render_scope())?
                }
                _ => natural_text,
            };
            texts.push(text.into_string());
        }
        Ok(texts)
    }

    /// Coerce a replacer callback's answer to the `JsString` it substitutes.
    ///
    /// A callback returning a string is used as is, and one that may return none
    /// answers the text of its absence; any other answer is erased and converted
    /// with JavaScript's ToString (`undefined` is the text `undefined`, which a
    /// string extraction would read as empty).
    fn regex_replacement_as_js_string(
        &self,
        call_expr: String,
        callback: &Operand,
    ) -> Result<String, EmitError> {
        let return_ty = match self.mir.types.get(self.operand_ty(callback)?) {
            Some(Type::Function(function)) => function.return_ty,
            _ => return Ok(call_expr),
        };
        match self.mir.types.get(return_ty) {
            Some(Type::String) => return Ok(call_expr),
            Some(Type::Optional(inner, smelt_hir::Absence::Undefined))
                if matches!(self.mir.types.get(*inner), Some(Type::String)) =>
            {
                return Ok(format!(
                    "({call_expr}).unwrap_or_else(|| smelt_text!(\"undefined\").clone())"
                ));
            }
            _ => {}
        }
        let erased = self.erase_rendered(&RustExpr::opaque(call_expr), return_ty)?;
        Ok(format!(
            "smelt_erased_to_js_string({erased})",
            erased = erased.looked_at().delimited()
        ))
    }

    /// The parts of `haystack` between the matches of `pattern`, a `RegExp`:
    /// ECMA-262 `@@split`.
    pub(super) fn regex_split_expr(
        &self,
        pattern: &Operand,
        haystack: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let regexp_text = self.regexp_operand_expr(pattern)?;
        let haystack_text = self.string_like_operand_expr(haystack, "regex split")?;
        Ok(regexp_text.postfix(format!(
            ".split_string({haystack_text})",
            haystack_text = haystack_text.looked_at().delimited()
        )))
    }

    /// `receiver.match(pattern)` / `receiver.search(pattern)` on an erased
    /// receiver: the runtime's `smelt_erased_pattern_call`, which answers the
    /// string method for a string and the receiver's own member otherwise,
    /// and returns what that member throws. Both operands cross the erased
    /// boundary their call already is.
    pub(super) fn erased_pattern_call_text(
        &self,
        method: smelt_hir::ErasedPatternMethod,
        receiver: &Operand,
        pattern: &Operand,
        callee: &str,
    ) -> Result<RustExpr, EmitError> {
        let receiver_text =
            self.erase_rendered(&self.operand_expr(receiver)?, self.operand_ty(receiver)?)?;
        let pattern_text =
            self.erase_rendered(&self.operand_expr(pattern)?, self.operand_ty(pattern)?)?;
        Ok(RustExpr::atom(format!(
            "smelt_erased_pattern_call({receiver}, {name:?}, {pattern}, {callee:?})",
            receiver = receiver_text.looked_at().delimited(),
            name = method.text(),
            pattern = pattern_text.delimited()
        )))
    }

    /// Converts JavaScript `String.prototype.match(RegExp)` to an optional match array.
    pub(super) fn regex_find_expr(
        &self,
        pattern: &Operand,
        haystack: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let haystack_text = self.string_like_operand_expr(haystack, "regex find")?;
        // The frontend types `String.prototype.match` `string[] | null` only
        // where the regex is statically GLOBAL; that answer is the list of
        // whole matches, which `match_all_strings` builds directly.
        if let Some(Type::Optional(inner, _)) = self.mir.types.get(dest_ty)
            && let Some(Type::List(item)) = self.mir.types.get(*inner)
            && self.mir.types.get(*item).is_some_and(Type::is_text)
        {
            return self.on_regexp(pattern, haystack, |regexp| {
                regexp.postfix(format!(
                    ".match_all_strings({haystack_text}).map(SmeltList::from)",
                    haystack_text = haystack_text.looked_at().delimited()
                ))
            });
        }
        // Everywhere else `SmeltRegExp::match_string` answers the typed
        // `Option<SmeltMatch>` the frontend declares (the same value `exec`
        // answers), so the present arm needs no projection. As for `exec`,
        // only an erased result slot takes the explicit adapter.
        let call = self.on_regexp(pattern, haystack, |regexp| {
            regexp.postfix(format!(
                ".match_string({haystack_text})",
                haystack_text = haystack_text.looked_at().delimited()
            ))
        })?;
        if self.optional_inner_is_erased_boundary(dest_ty) {
            return Ok(call.postfix(self.carrier_format(
                self.carrier()?,
                format_args!(".map(SmeltMatch::into_smelt_unknown)"),
            )));
        }
        Ok(call)
    }

    /// Converts JavaScript `RegExp.prototype.exec` to a concrete match result.
    ///
    /// The runtime `exec` returns a typed `Option<SmeltMatch>`. The frontend
    /// types the result as `Optional(SmeltMatch)`, so consumer reads (`m[0]`,
    /// `m.index`, `m.input`, `m.groups.name`) stay typed against the concrete
    /// match value. The optional-erasing seam is only taken when the *result
    /// slot itself* is an erased boundary (`Optional(Unknown)`), e.g. the throwaway
    /// null-check `exec` behind `RegExp.prototype.test`, where a single explicit
    /// `SmeltMatch::into_smelt_unknown` adapter erases the match.
    pub(super) fn regex_exec_expr(
        &self,
        regex: &Operand,
        haystack: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let haystack_text = self.string_like_operand_expr(haystack, "regex exec")?;
        let call = self.on_regexp(regex, haystack, |regexp| {
            regexp.postfix(format!(
                ".exec({haystack_text})",
                haystack_text = haystack_text.looked_at().delimited()
            ))
        })?;
        if self.optional_inner_is_erased_boundary(dest_ty) {
            return Ok(call.postfix(self.carrier_format(
                self.carrier()?,
                format_args!(".map(SmeltMatch::into_smelt_unknown)"),
            )));
        }
        Ok(call)
    }

    /// Converts `regex.test(haystack)` on a concrete receiver to a `bool`.
    ///
    /// `SmeltRegExp::test` is the runtime's own method and already carries the
    /// stateful semantics: it runs the same search `exec` does, so a `/g` or
    /// `/y` receiver reads and advances its `lastIndex`. What it does NOT do is
    /// build a match object — which is what the previous lowering did, and then
    /// erased that object to `SmeltUnknown` purely to compare it against
    /// `null`, at two avoidable erasures per call site.
    pub(super) fn regex_test_expr(
        &self,
        regex: &Operand,
        haystack: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let haystack_text = self.string_like_operand_expr(haystack, "regex test")?;
        self.on_regexp(regex, haystack, |regexp| {
            regexp.read_in_place().postfix(format!(
                ".test({haystack_text})",
                haystack_text = haystack_text.looked_at().delimited()
            ))
        })
    }

    /// Converts JavaScript `String.prototype.matchAll` to concrete match results.
    ///
    /// Mirrors [`Self::regex_exec_expr`]: `match_all_indices` yields typed
    /// `SmeltMatch` values. The frontend types the result as
    /// `List(SmeltMatch)`, so the concrete values flow to consumer reads
    /// untouched; the explicit `SmeltMatch::into_smelt_unknown` adapter is only
    /// applied when the list element slot is the erased `List(Unknown)`
    /// boundary.
    pub(super) fn regex_match_all_expr(
        &self,
        regex: &Operand,
        haystack: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let haystack_text = self.string_like_operand_expr(haystack, "regex matchAll")?;
        let call = self.on_regexp(regex, haystack, |regexp| {
            regexp.postfix(format!(
                ".match_all_indices({haystack_text})",
                haystack_text = haystack_text.looked_at().delimited()
            ))
        })?;
        if self.list_item_is_erased_boundary(dest_ty) {
            return Ok(RustExpr::atom_on(&call, self.carrier_format(self.carrier()?, format_args!(
                "{call}.into_iter().map(SmeltMatch::into_smelt_unknown).collect::<Vec<_>>()", call = call.tight()
            ))));
        }
        Ok(call)
    }

    /// Returns whether an `Optional(T)` destination erases `T` to `SmeltUnknown`.
    fn optional_inner_is_erased_boundary(&self, dest_ty: TypeId) -> bool {
        matches!(
            self.mir.types.get(dest_ty),
            Some(Type::Optional(inner, _))
                if matches!(
                    self.mir.types.get(*inner),
                    Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
                )
        )
    }

    /// Returns whether a `List(T)` destination erases `T` to `SmeltUnknown`.
    fn list_item_is_erased_boundary(&self, dest_ty: TypeId) -> bool {
        matches!(
            self.mir.types.get(dest_ty),
            Some(Type::List(inner))
                if matches!(
                    self.mir.types.get(*inner),
                    Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
                )
        )
    }

    /// Render a value as a `SmeltRegExp`.
    pub(super) fn regexp_operand_expr(&self, operand: &Operand) -> Result<RustExpr, EmitError> {
        let text = self.operand_expr(operand)?;
        match self.mir.types.get(self.operand_ty(operand)?) {
            Some(Type::Class { name, .. }) if self.is_regexp_class_symbol(*name)? => {
                Ok(text.read_in_place())
            }
            Some(Type::String | Type::PyStr) => Ok(RustExpr::atom(format!(
                "SmeltRegExp::new({text}, String::new())",
                text = text.delimited()
            ))),
            // An absent pattern (`s.match(patterns[width])` with an optional
            // lookup) is `new RegExp(undefined)` in JavaScript: the empty
            // pattern, which matches at index 0. A present one converts as its
            // own type does.
            Some(Type::Optional(inner, _))
                if matches!(self.mir.types.get(*inner), Some(Type::Class { name, .. }) if self.is_regexp_class_symbol(*name).unwrap_or(false))
                    || matches!(self.mir.types.get(*inner), Some(Type::String | Type::PyStr)) =>
            {
                let present =
                    if matches!(self.mir.types.get(*inner), Some(Type::String | Type::PyStr)) {
                        "SmeltRegExp::new(smelt_pattern, String::new())"
                    } else {
                        "smelt_pattern"
                    };
                Ok(RustExpr::atom(format!(
                    "match {text} {{ Some(smelt_pattern) => {present}, None => SmeltRegExp::new(String::new(), String::new()) }}",
                    text = text.delimited()
                )))
            }
            Some(Type::Unknown | Type::Union(_) | Type::TypeParam { .. }) => {
                let scrutinee = self.erased_to_inspect(&text, self.operand_ty(operand)?)?;
                // The prelude `SmeltFromUnknown` impl is the single inverse of
                // the `SmeltRegExp` erasure adapter, so `source`, `flags` AND
                // the writable `lastIndex` all survive the round trip.
                Ok(RustExpr::loose(self.carrier_format(
                    self.carrier()?,
                    format_args!(
                        "<SmeltRegExp as SmeltFromUnknown>::smelt_from_unknown({scrutinee})",
                        scrutinee = scrutinee.delimited()
                    ),
                )))
            }
            _ => Ok(RustExpr::atom(format!(
                "SmeltRegExp::new({text}.to_string(), String::new())",
                text = text.tight()
            ))),
        }
    }

    /// Checks that every operand has string type.
    pub(super) fn require_string_operands(
        &self,
        operands: &[&Operand],
        context: &str,
    ) -> Result<(), EmitError> {
        for operand in operands {
            if !matches!(
                self.mir.types.get(self.operand_ty(operand)?),
                Some(Type::String | Type::PyStr)
            ) && self.string_like_operand_expr(operand, context).is_err()
            {
                return Err(EmitError::new(format!(
                    "{context} requires string operands"
                )));
            }
        }
        Ok(())
    }

    /// Renders the JavaScript `ToString` coercion of an owned erased value.
    ///
    /// `scrutinee_text` must be an owned `SmeltUnknown` expression (the match
    /// arms consume string payloads). The mapping mirrors JS primitive string
    /// coercion; structured values use the platform object placeholder.
    ///
    /// `js_text` picks the result type: a `JsString` (the erased string
    /// payload moves out; other values are coerced to `String` text and
    /// transcoded) or a Rust `String` for a host API that takes UTF-8.
    pub(super) fn js_string_coercion_match_expr(
        &self,
        scrutinee_text: &RustExpr,
        absent: AbsentSpelling,
        js_text: bool,
    ) -> Result<RustExpr, EmitError> {
        let null_text = absent.null_text();
        // A `URLSearchParams` overrides `toString` in the spec: `String(params)`
        // and `${params}` are its QUERY STRING, not `[object Object]`. The
        // erased record narrows back to the concrete list (the origin registry,
        // else its own pairs) and answers `to_text()`, so the encoding rule
        // lives in one place. Gated on the params prelude being emitted at all:
        // the fetch types are pay-for-use, and this match is not.
        let params_arm = if self.context.demand().has(Need::UrlSearchParams) {
            "SmeltUnknown::Object(value) if value.contains_key(\"__smelt_urlsearchparams\") => <SmeltUrlSearchParams as SmeltFromUnknown>::smelt_from_unknown(SmeltUnknown::Object(value)).to_text(),"
        } else {
            ""
        };
        // A `URL` overrides `toString` the same way: it is the `href`, which
        // the erased record carries as a data property.
        let url_arm = if self.context.demand().has(Need::Url) {
            "SmeltUnknown::Object(value) if value.contains_key(\"__smelt_url\") => <SmeltUrl as SmeltFromUnknown>::smelt_from_unknown(SmeltUnknown::Object(value)).href(),"
        } else {
            ""
        };
        // A typed-array VIEW overrides `toString` too: it IS
        // `Array.prototype.toString`, so `String(view)` and `${view}` are the
        // joined elements. The concrete face answers this from its own
        // `to_js_string`; this is the same rule for a view that has crossed
        // into `SmeltUnknown`, so the two faces cannot disagree about one
        // value. Byte STORAGE has no elements and is deliberately not here.
        // Gated on the byte prelude being emitted at all, like the params arm
        // above.
        let byte_view_arm = if self.context.demand().has(Need::Unknown) {
            self.carrier_format(self.carrier()?, format_args!(
                "SmeltUnknown::Object(smelt_value) if {is_view}(&SmeltUnknown::Object(smelt_value.clone())) => {elements}(&SmeltUnknown::Object(smelt_value)).unwrap_or_default().into_iter().map(|smelt_element| match smelt_element {{ SmeltUnknown::Number(smelt_element) => smelt_element.to_string(), _ => String::new() }}).collect::<Vec<_>>().join(\",\"),",
                is_view = smelt_stdlib::runtime_symbols::byte_buffer::IS_VIEW,
                elements = smelt_stdlib::runtime_symbols::byte_buffer::ELEMENTS,
            ))
        } else {
            String::new()
        };
        let undefined_text = absent.text();
        // A JavaScript string answers its erased payload itself; every other
        // value is coerced through the `String` text below.
        let (match_scrutinee, open, close) = if js_text {
            (
                RustExpr::path("smelt_value"),
                format!(
                    "match {scrutinee_text} {{ SmeltUnknown::String(smelt_text) => smelt_text, smelt_value => JsString::from(",
                    scrutinee_text = scrutinee_text.delimited()
                ),
                ") }".to_owned(),
            )
        } else {
            (scrutinee_text.clone(), String::new(), String::new())
        };
        Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
            "{open}match {match_scrutinee} {{ {params_arm} {url_arm} {byte_view_arm} SmeltUnknown::Null => \"{null_text}\".to_owned(), SmeltUnknown::Undefined => \"{undefined_text}\".to_owned(), SmeltUnknown::Bool(smelt_value) => smelt_value.to_string(), SmeltUnknown::Number(smelt_value) => smelt_number_to_string(smelt_value), {smelt_bigint_arm}SmeltUnknown::String(smelt_value) => smelt_value.to_string(), SmeltUnknown::Symbol(smelt_value) => smelt_symbol_to_string(&smelt_value), SmeltUnknown::Object(smelt_value) if smelt_value.contains_key(\"{SMELT_REGEXP}\") => smelt_regexp_literal(&smelt_value), SmeltUnknown::Array(smelt_values) => smelt_erased_to_js_string(&SmeltUnknown::Array(smelt_values)).to_string_lossy(), SmeltUnknown::Object(smelt_object) => smelt_erased_object_to_string(&smelt_object), SmeltUnknown::Function(_) => \"function () {{ [native code] }}\".to_owned(), SmeltUnknown::Promise(_) => \"[object Promise]\".to_owned() }}{close}", smelt_bigint_arm = self.optional_tag_arms(bigint::TagReading::Text), match_scrutinee = match_scrutinee.delimited()
        ))))
    }

    /// `String(value)` for a concrete union, optional or not, or for a value with
    /// two absences, as one `match` over the absences and the arms; `None` for
    /// any other operand, and for one with an arm that has no typed string
    /// conversion.
    ///
    /// A hand port matches the enum. Erasing it to `SmeltUnknown` first, which
    /// the general path does for every union, gives the same text but routes
    /// typed data through the dynamic carrier for no reason. An arm whose
    /// conversion is not modeled here (a record, a user class) keeps the
    /// general path for the whole union.
    fn matched_text(&self, operand: &Operand) -> Result<Option<RustExpr>, EmitError> {
        let ty = self.operand_ty(operand)?;
        let held = |ty| match self.mir.types.get(ty) {
            Some(Type::Optional(held, _)) => Some(*held),
            _ => None,
        };
        let inner = held(ty);
        if inner.and_then(held).is_none()
            && self.concrete_union_members(inner.unwrap_or(ty)).is_none()
        {
            return Ok(None);
        }
        self.matched_text_of(&self.operand_borrow_expr(operand)?.looked_at(), ty)
    }

    /// [`Self::matched_text`] of the value of type `ty` that `value` is a reference to.
    fn matched_text_of(&self, value: &RustExpr, ty: TypeId) -> Result<Option<RustExpr>, EmitError> {
        let mut layer = ty;
        let mut arms = Vec::new();
        let (mut open, mut close) = (String::new(), String::new());
        while let Some(Type::Optional(inner, _)) = self.mir.types.get(layer) {
            arms.push(format!(
                "{open}None{close} => {}",
                self.text_literal(self.absent_text_of(layer)).delimited()
            ));
            open.push_str("Some(");
            close.push(')');
            layer = *inner;
        }
        if let Some(members) = self.concrete_union_members(layer) {
            let enum_name = self.union_name(layer);
            for (index, member) in members.iter().enumerate() {
                let Some(conversion) = self.union_arm_text(*member)? else {
                    return Ok(None);
                };
                arms.push(format!(
                    "{open}{enum_name}::M{index}(smelt_union_arm){close} => {conversion}"
                ));
            }
        } else {
            let Some(text) = self.held_text(layer)? else {
                return Ok(None);
            };
            arms.push(format!("{open}smelt_union_arm{close} => {text}"));
        }
        Ok(Some(RustExpr::atom(format!(
            "match {} {{ {} }}",
            value.delimited(),
            arms.join(", ")
        ))))
    }

    /// The text of a value of type `ty`, neither an optional nor a union, held by
    /// reference as `smelt_union_arm`; `None` when its conversion is not modeled.
    fn held_text(&self, ty: TypeId) -> Result<Option<String>, EmitError> {
        if let Some(text) = self.union_arm_text(ty)? {
            return Ok(Some(text));
        }
        let text = self.object_string_text(&RustExpr::path("smelt_union_arm"), ty)?;
        Ok(text.map(|text| {
            if self.indexes_utf16() {
                self.text_from_string(&text.into_string())
            } else {
                text.into_string()
            }
        }))
    }

    /// `String(value)` of the value of any type `ty` that `smelt_union_arm` is a
    /// reference to.
    pub(super) fn text_of_held(&self, ty: TypeId) -> Result<String, EmitError> {
        let value = RustExpr::path("smelt_union_arm");
        let is_split = matches!(
            self.mir.types.get(ty),
            Some(Type::Optional(..) | Type::Union(_))
        );
        let typed = if is_split {
            self.matched_text_of(&value, ty)?.map(RustExpr::into_string)
        } else {
            self.held_text(ty)?
        };
        if let Some(text) = typed {
            return Ok(text);
        }
        let copy = self.erase_rendered(&value.cloned_value(), ty)?;
        self.js_string_coercion_match_expr(&copy, self.absent_spelling(), self.indexes_utf16())
            .map(RustExpr::into_string)
    }

    /// The text of a union arm of type `member`, held by reference as
    /// `smelt_union_arm`; `None` when its conversion is not modeled.
    fn union_arm_text(&self, member: TypeId) -> Result<Option<String>, EmitError> {
        let number_to_string = smelt_stdlib::runtime_symbols::number_text::NUMBER_TO_STRING_FN;
        let conversion = match self.mir.types.get(member) {
            Some(Type::String | Type::PyStr) => {
                return Ok(Some("smelt_union_arm.clone()".to_owned()));
            }
            // The text of a `T` is that of its erased copy.
            Some(Type::TypeParam { .. }) => {
                let copy =
                    self.erase_rendered(&RustExpr::path("smelt_union_arm").cloned_value(), member)?;
                let text = self.js_string_coercion_match_expr(
                    &copy,
                    self.absent_spelling(),
                    self.indexes_utf16(),
                )?;
                return Ok(Some(text.into_string()));
            }
            Some(Type::Bool | Type::BigInt) => "smelt_union_arm.to_string()".to_owned(),
            Some(Type::Int | Type::FixedInt(_)) => {
                format!("{number_to_string}(*smelt_union_arm as f64)")
            }
            Some(Type::Float) => format!("{number_to_string}(*smelt_union_arm)"),
            Some(Type::Symbol) => "smelt_union_arm.to_js_string().to_string()".to_owned(),
            Some(Type::List(item)) if self.is_plain_text_item(*item) => {
                let Some(joined) =
                    self.object_string_text(&RustExpr::path("smelt_union_arm"), member)?
                else {
                    return Ok(None);
                };
                joined.into_string()
            }
            Some(Type::Class { name, .. }) => match self.stdlib_class_of_symbol(*name)? {
                Some(smelt_stdlib::StdlibClass::Url) => "smelt_union_arm.href()".to_owned(),
                Some(class) if class.is_object_handle() => "smelt_union_arm.to_string()".to_owned(),
                Some(smelt_stdlib::StdlibClass::UrlSearchParams) => {
                    "smelt_union_arm.to_text()".to_owned()
                }
                Some(smelt_stdlib::StdlibClass::RegExp) => {
                    Self::regexp_literal_expr(&RustExpr::path("smelt_union_arm")).into_string()
                }
                _ => return Ok(None),
            },
            _ => return Ok(None),
        };
        Ok(Some(if self.indexes_utf16() {
            self.text_from_string(&conversion)
        } else {
            conversion
        }))
    }

    /// Statically known strings are emitted directly. Unknown values use the
    /// same JavaScript-style primitive coercion as string joining; structured
    /// unknown values use the platform object placeholder.
    pub(super) fn string_like_operand_expr(
        &self,
        operand: &Operand,
        _context: &str,
    ) -> Result<RustExpr, EmitError> {
        if let Some(text) = self.matched_text(operand)? {
            return Ok(text);
        }
        let operand_ty = self.operand_ty(operand)?;
        // Every arm below answers a Rust `String` except the ones that already
        // hold this body's string type: a string operand, and the erased
        // coercion, which picks its result type itself.
        let answers_text = match self.mir.types.get(operand_ty) {
            Some(
                Type::String
                | Type::PyStr
                | Type::Unknown
                | Type::Union(_)
                | Type::TypeParam { .. }
                | Type::Never,
            )
            | None => true,
            Some(Type::Optional(inner, _)) => self.mir.types.get(*inner).is_some_and(Type::is_text),
            _ => false,
        };
        if self.indexes_utf16()
            && let Some(absence) = self.mir.types.get(operand_ty).and_then(Type::bare_absence)
        {
            return Ok(RustExpr::js_string_literal(
                self.absent_spelling().text_for(absence),
            ));
        }
        let text = self.string_like_operand_rust_text(operand)?;
        if self.indexes_utf16() && !answers_text {
            return Ok(RustExpr::chain(self.text_from_string(&text.into_string())));
        }
        Ok(text)
    }

    /// What `Object.prototype.toString` answers for `value`, a record of type `ty`: the
    /// tag its class gives it, or that of what it is. A Rust `String`.
    fn object_text(&self, value: &RustExpr, ty: TypeId) -> Result<RustExpr, EmitError> {
        if let Some(tag) = self.class_tag_expr(value, ty)? {
            return Ok(RustExpr::atom(format!(
                "format!(\"[object {{}}]\", {})",
                tag.delimited()
            )));
        }
        Ok(match self.mir.types.get(ty) {
            Some(Type::Class { name, .. }) => RustExpr::string_literal(&self.class_tag_text(*name)),
            _ => RustExpr::chain("\"[object Object]\".to_owned()"),
        })
    }

    /// What `Object.prototype.toString` answers for an instance of `class`, which
    /// declares no tag of its own: that of the host class it is or extends, if any.
    fn class_tag_text(&self, class: Symbol) -> String {
        let mut link = class;
        while let Some(declared) = crate::classes::find_class(self.mir, link)
            && let Some(base) = declared.base
        {
            link = base;
        }
        let host = self
            .symbol_name(link)
            .ok()
            .filter(|_| crate::classes::find_class(self.mir, link).is_none())
            .and_then(smelt_stdlib::host_object_by_class);
        format!(
            "[object {}]",
            host.map_or("Object", |entry| entry.to_string_tag)
        )
    }

    /// The string form of the object `value` of type `ty`, as JavaScript's
    /// `ToString` gives it; `None` when `ty` is not one of the modelled object
    /// types. A Rust `String`.
    pub(super) fn object_string_text(
        &self,
        value: &RustExpr,
        ty: TypeId,
    ) -> Result<Option<RustExpr>, EmitError> {
        let text = match self.mir.types.get(ty) {
            // A type the crate holds as the erased carrier (`string & { tag }`)
            // stringifies as the value it holds: a `String` object is its text.
            Some(Type::Class { .. }) if self.renders_erased(ty)? => self
                .js_string_coercion_match_expr(
                    &value.cloned_value(),
                    self.absent_spelling(),
                    false,
                )?,
            Some(Type::Class { name, .. }) if self.is_regexp_class_symbol(*name)? => {
                Self::regexp_literal_expr(value)
            }
            // A typed-array VIEW stringifies as its joined elements, because
            // `TypedArray.prototype.toString` is `Array.prototype.toString`;
            // byte STORAGE has no elements and keeps the object tag, which for
            // it is `[object ArrayBuffer]`.
            Some(Type::Class { name, .. })
                if self.stdlib_class_of_symbol(*name)?
                    == Some(smelt_stdlib::StdlibClass::TypedArray) =>
            {
                value.read_in_place().postfix(".to_js_string()")
            }
            // Storage keeps the object tag, and the tag is the VALUE's class
            // name rather than a fixed word: `SharedArrayBuffer` shares this
            // Rust type and stringifies as `[object SharedArrayBuffer]`.
            Some(Type::Class { name, .. })
                if self.stdlib_class_of_symbol(*name)?
                    == Some(smelt_stdlib::StdlibClass::ArrayBuffer) =>
            {
                RustExpr::atom(format!(
                    "format!(\"[object {{}}]\", {}.class_name())",
                    value.tight()
                ))
            }
            Some(Type::Class { .. }) if self.is_object_handle_type(ty) => {
                value.read_in_place().postfix(".to_string()")
            }
            // `URL` and `URLSearchParams` define their own `toString`: the
            // `href` and the urlencoded query.
            Some(Type::Class { name, .. })
                if self.stdlib_class_of_symbol(*name)? == Some(smelt_stdlib::StdlibClass::Url) =>
            {
                value.postfix(".href()")
            }
            Some(Type::Class { name, .. })
                if self.stdlib_class_of_symbol(*name)?
                    == Some(smelt_stdlib::StdlibClass::UrlSearchParams) =>
            {
                value.postfix(".to_text()")
            }
            // A `DataView` has no elements to join, so it keeps its tag too.
            Some(Type::Class { name, .. })
                if self.stdlib_class_of_symbol(*name)?
                    == Some(smelt_stdlib::StdlibClass::DataView) =>
            {
                RustExpr::chain("\"[object DataView]\".to_owned()")
            }
            // `Array.prototype.toString` is `join(",")`, with each element's
            // own string form (`join_item_text`); a set and a map keep their
            // tags, and any other object is `[object Object]`. (A class with a
            // `toString` of its own is called by the frontend before here.)
            Some(Type::List(item_ty)) => RustExpr::atom(format!(
                "{items}.iter().map(|smelt_item| {{ {item} }}).collect::<Vec<String>>().join(\",\")",
                items = list_read_expr(value).tight(),
                item = self.join_item_text(*item_ty, 0)?,
            )),
            Some(Type::Tuple(_)) => RustExpr::atom(format!(
                "{{ let smelt_item = {value}; {item} }}",
                value = value.looked_at().delimited(),
                item = self.join_item_text(ty, 0)?,
            )),
            Some(Type::Set(_)) => RustExpr::chain("\"[object Set]\".to_owned()"),
            // An object of erased values may carry its own `toString` (an
            // object literal's method), which `ToPrimitive` calls with the
            // object as `this` (`smelt_erased_object_to_string`).
            Some(Type::Dict(key_ty, _))
                if self.map_op_uses_smelt_record(ty, *key_ty)
                    && self.dict_holds_erased_values(ty) =>
            {
                RustExpr::atom(format!(
                    "smelt_erased_object_to_string(&{}.shared_object())",
                    value.tight()
                ))
            }
            Some(Type::Dict(_, _)) if self.dict_may_convert_itself(ty) => {
                self.dict_string_text(value, ty)?
            }
            Some(Type::Dict(_, _) | Type::Class { .. }) => self.object_text(value, ty)?,
            Some(Type::JsMap(_, _)) => RustExpr::chain("\"[object Map]\".to_owned()"),
            Some(Type::Future(_)) => RustExpr::chain("\"[object Promise]\".to_owned()"),
            Some(Type::Generator { is_async, .. }) => RustExpr::string_literal(if *is_async {
                "[object AsyncGenerator]"
            } else {
                "[object Generator]"
            }),
            Some(Type::GeneratorResult { .. }) => RustExpr::chain("\"[object Object]\".to_owned()"),
            // The source of a function is not kept: the text of an erased one.
            Some(Type::Function(_)) => {
                RustExpr::chain("\"function () { [native code] }\".to_owned()")
            }
            _ => return Ok(None),
        };
        Ok(Some(text))
    }

    /// Whether a record of type `ty` may hold the function `ToPrimitive` calls:
    /// an object literal whose members are functions, in a program that
    /// declares such a member.
    pub(super) fn dict_may_convert_itself(&self, ty: TypeId) -> bool {
        fn may_be_function(types: &smelt_hir::TypeInterner, ty: TypeId) -> bool {
            match types.get(ty) {
                Some(Type::Unknown | Type::Function(_)) => true,
                Some(Type::Optional(inner, _)) => may_be_function(types, *inner),
                Some(Type::Union(arms)) => arms.iter().any(|arm| may_be_function(types, *arm)),
                _ => false,
            }
        }
        self.mir.objects_convert_themselves
            && matches!(
                self.mir.types.get(ty),
                Some(Type::Dict(_, value_ty)) if may_be_function(&self.mir.types, *value_ty)
            )
    }

    /// The string of the record `value`, which may convert itself, as a Rust
    /// `String`: its erased form answers `ToPrimitive` with the record as `this`.
    fn dict_string_text(&self, value: &RustExpr, ty: TypeId) -> Result<RustExpr, EmitError> {
        let erased = self.erase_rendered(&value.cloned_value(), ty)?;
        Ok(RustExpr::chain(format!(
            "smelt_erased_to_js_string({erased}).to_string_lossy()",
            erased = erased.looked_at().delimited()
        )))
    }

    /// The string form of the primitive `value` of type `ty`: a number
    /// takes JavaScript's rule (`1e+21`, `0` for `-0`), not Rust's `Display`.
    pub(super) fn primitive_string_text(&self, value: &str, ty: TypeId) -> String {
        let number_to_string = smelt_stdlib::runtime_symbols::number_text::NUMBER_TO_STRING_FN;
        match self.mir.types.get(ty) {
            Some(Type::Float) => format!("{number_to_string}({value})"),
            Some(Type::Int) => format!("{number_to_string}({value} as f64)"),
            Some(Type::Symbol) => format!("{value}.to_js_string().to_string()"),
            _ => format!("{value}.to_string()"),
        }
    }

    /// [`Self::string_like_operand_expr`]'s value as a Rust `String`, except
    /// for an operand that is already a string or is erased (see there).
    pub(super) fn string_like_operand_rust_text(
        &self,
        operand: &Operand,
    ) -> Result<RustExpr, EmitError> {
        match self.mir.types.get(self.mir.types.stored(self.operand_ty(operand)?)) {
            Some(Type::String | Type::PyStr) => match operand {
                Operand::Move(place @ Place::Local(_))
                    if !self.move_reads_through_reference(place)? =>
                {
                    self.place_expr(place)
                }
                Operand::Move(Place::Field { .. }) => self.operand_expr(operand),
                Operand::Copy(place) | Operand::Move(place) => {
                    Ok(self.place_expr(place)?.cloned_value())
                }
                Operand::Const(_) => self.operand_expr(operand),
            },
            Some(Type::Bool | Type::Variants(_)) => {
                Ok(self.operand_expr(operand)?.postfix(".to_string()"))
            }
            // `str(n)` of a Python `int` is its decimal digits.
            Some(Type::PyInt | Type::PyValue) => {
                Ok(self.operand_expr(operand)?.postfix(".to_string()"))
            }
            // `String(10n)` is `"10"`: a bigint's string form has no `n`.
            Some(Type::BigInt) => Ok(RustExpr::atom(format!(
                "({}).to_string()",
                self.bigint_ref_expr(operand)?.delimited()
            ))),
            // `String(Symbol('d'))` is `"Symbol(d)"`. (Implicit conversion, a
            // template or `+`, throws a TypeError in JavaScript; the frontend
            // only routes the explicit `String(..)` spelling here.)
            Some(Type::Symbol) => Ok(RustExpr::atom(format!(
                "({}).to_js_string().to_string()",
                self.operand_expr(operand)?.read_in_place().delimited()
            ))),
            Some(Type::PropKey) => Ok(RustExpr::atom(format!(
                "({}).to_string()",
                self.operand_expr(operand)?.delimited()
            ))),
            // A NUMBER goes through JavaScript's own rule, which parts company
            // with Rust's `Display` at both ends of the range (`1e+21`, `1e-7`).
            // `Int` is included because a source `number` that Smelt typed as
            // an integer is still a JavaScript number: `String(x)` must not
            // depend on which of the two Smelt inferred, and a JS number is an
            // `f64` in any case.
            Some(Type::Int | Type::FixedInt(_)) => Ok(RustExpr::chain(format!(
                "{fn_name}({text} as f64)",
                fn_name = smelt_stdlib::runtime_symbols::number_text::NUMBER_TO_STRING_FN,
                text = self.operand_expr(operand)?.as_cast_operand(),
            ))),
            Some(Type::Float) => Ok(RustExpr::chain(format!(
                "{fn_name}({text})",
                fn_name = smelt_stdlib::runtime_symbols::number_text::NUMBER_TO_STRING_FN,
                text = self.operand_expr(operand)?.delimited(),
            ))),
            Some(
                Type::Unknown
                | Type::IndexedAccess { .. }
                | Type::Union(_)
                | Type::TypeParam { .. }
                // Never reached: the match reads the stored type.
                | Type::Mapped(_),
            ) => {
                let operand_ty = self.mir.types.stored(self.operand_ty(operand)?);
                // A type parameter this scope spells as a real Rust generic
                // (`impl<T> Box<T>`) is a `T`, not the carrier: it crosses into
                // the erased coercion through its `IntoSmeltUnknown` bound.
                // Matching `SmeltUnknown` arms against the `T` itself did not
                // compile (E0308, `String(this.value)` in a generic class).
                let text = if matches!(self.mir.types.get(operand_ty), Some(Type::TypeParam { .. }))
                    && !self.renders_erased(operand_ty)?
                {
                    self.erase(operand)?
                } else {
                    self.erased_to_inspect(&self.operand_expr(operand)?, operand_ty)?
                };
                Ok(self.js_string_coercion_match_expr(
                    &text,
                    self.absent_spelling(),
                    self.indexes_utf16(),
                )?)
            }
            // An absent value stringifies as its WORD, not as the empty
            // string: `String(null)` is `"null"`, `String(undefined)` is
            // `"undefined"` in JavaScript and `str(None)` is `"None"` in
            // Python. `Never` is unreachable code and keeps the empty
            // placeholder.
            Some(Type::None(absence)) => Ok(RustExpr::string_literal(
                self.absent_spelling().text_for(*absence),
            )),
            Some(Type::Never) => Ok(RustExpr::atom(self.text_empty())),
            Some(
                Type::Class { .. }
                | Type::List(_)
                | Type::Tuple(_)
                | Type::Set(_)
                | Type::Dict(..)
                | Type::JsMap(..)
                | Type::Future(_)
                | Type::Function(_)
                | Type::Generator { .. }
                | Type::GeneratorResult { .. },
            ) => self
                .object_string_text(&self.operand_expr(operand)?, self.operand_ty(operand)?)?
                .ok_or_else(|| EmitError::new("object type without a string form")),
            // `T | null | undefined` (`Option<Option<T>>`) stringifies through
            // its erased value, whose tag says which absent word it is.
            Some(Type::Optional(..))
                if matches!(
                    smelt_hir::type_normalize::peel_optional(&self.mir.types, self.operand_ty(operand)?),
                    (base, true, true) if !self.is_bare_absent(base)
                ) =>
            {
                let erased = self.erase(operand)?;
                self.js_string_coercion_match_expr(&erased, self.absent_spelling(), false)
            }
            // An ABSENT optional stringifies as the language's absent word, not
            // as the empty string: `unwrap_or_default()` answered `""` for
            // every `${maybeString}` in the corpus.
            Some(Type::Optional(inner, _))
                if self.mir.types.get(*inner).is_some_and(Type::is_text) =>
            {
                Ok({
                    let receiver = self.operand_expr(operand)?;
                    receiver.postfix(format!(
                        ".unwrap_or_else(|| {})",
                        self.text_literal(self.absent_text_of(self.operand_ty(operand)?))
                            .delimited()
                    ))
                })
            }
            Some(Type::Optional(inner, _)) if self.has_dynamic_shape(*inner) => {
                let text = self.operand_expr(operand)?;
                // A concrete-union `Option` payload stores a tagged enum, so each
                // present value projects back to `SmeltUnknown` before the erased
                // string-coercion match.
                // A real Rust generic payload (`Option<V>` inside `impl<V>`)
                // erases through its absence policy, or its `IntoSmeltUnknown`
                // bound where it has none.
                let payload = RustExpr::path("smelt_value");
                let by_policy = if let Some(Type::TypeParam { name }) = self.mir.types.get(*inner) {
                    self.erased_by_policy(*name, &payload)?
                } else {
                    None
                };
                let scrutinee = if let Some(erased) = by_policy {
                    erased
                } else if self.concrete_union_members(*inner).is_none()
                    && !self.renders_erased(*inner)?
                {
                    RustExpr::path("smelt_value").postfix(
                        self.carrier_format(self.carrier()?, format_args!(".into_smelt_unknown()")),
                    )
                } else {
                    self.erased_to_inspect(&RustExpr::bound("smelt_value"), *inner)?
                };
                // The absent arm carries no runtime tag, so it takes the
                // language's absent word; the present arms still distinguish
                // `null` from `undefined`, which the tag does know.
                let absent_text = self.absent_text_of(self.operand_ty(operand)?);
                let null_text = self.absent_spelling().null_text();
                let undefined_text = self
                    .absent_spelling()
                    .text_for(smelt_hir::Absence::Undefined);
                Ok(text.postfix(self.carrier_format(self.carrier()?, format_args!(
                    ".map_or_else(|| \"{absent_text}\".to_owned(), |smelt_value| match {scrutinee} {{ SmeltUnknown::Null => \"{null_text}\".to_owned(), SmeltUnknown::Undefined => \"{undefined_text}\".to_owned(), SmeltUnknown::Bool(smelt_value) => smelt_value.to_string(), SmeltUnknown::Number(smelt_value) => smelt_number_to_string(smelt_value), {smelt_bigint_arm}SmeltUnknown::String(smelt_value) => smelt_value.to_string(), SmeltUnknown::Symbol(smelt_value) => smelt_symbol_to_string(&smelt_value), SmeltUnknown::Array(smelt_values) => smelt_erased_to_js_string(&SmeltUnknown::Array(smelt_values)).to_string_lossy(), SmeltUnknown::Object(smelt_object) => smelt_erased_object_to_string(&smelt_object), SmeltUnknown::Function(_) => \"function () {{ [native code] }}\".to_owned(), SmeltUnknown::Promise(_) => \"[object Promise]\".to_owned() }})", smelt_bigint_arm = self.optional_tag_arms(bigint::TagReading::Text), scrutinee = scrutinee.delimited()
                ))))
            }
            // An optional PRIMITIVE stringifies its value or the absent word.
            // This is the `${maybeNumber}` / `${maybeFlag}` shape, and it used
            // to fall into the placeholder below and render nothing at all.
            Some(Type::Optional(inner, _))
                if matches!(
                    self.mir.types.get(*inner),
                    Some(
                        Type::Bool
                            | Type::Int
                            | Type::FixedInt(_)
                            | Type::Float
                            | Type::BigInt
                            | Type::PyInt
                            | Type::PyValue
                            | Type::Variants(_)
                            | Type::PropKey
                            | Type::Symbol
                    )
                ) =>
            {
                Ok({
                    let receiver = self.operand_expr(operand)?;
                    receiver.postfix(format!(
                        ".map_or_else(|| {:?}.to_owned(), |smelt_value| {present})",
                        self.absent_text_of(self.operand_ty(operand)?),
                        present = self.primitive_string_text("smelt_value", *inner),
                    ))
                })
            }
            // An optional absent value (`null | undefined`): each arm is its
            // own absent value's word.
            Some(Type::Optional(inner, _))
                if matches!(self.mir.types.get(*inner), Some(Type::None(_))) =>
            {
                Ok({
                    let receiver = self.operand_expr(operand)?;
                    receiver.postfix(format!(
                        ".map_or_else(|| {:?}.to_owned(), |_| {:?}.to_owned())",
                        self.absent_text_of(self.operand_ty(operand)?),
                        self.absent_text_of(*inner)
                    ))
                })
            }
            Some(Type::Optional(inner, _))
                if let Some(present) =
                    self.object_string_text(&RustExpr::path("smelt_value"), *inner)? =>
            {
                Ok(self.operand_expr(operand)?.postfix(format!(
                    ".map_or_else(|| {:?}.to_owned(), |smelt_value| {present})",
                    self.absent_text_of(self.operand_ty(operand)?),
                    present = present.delimited(),
                )))
            }
            // An optional whose payload has no string form modelled here keeps
            // the empty placeholder for the PRESENT arm, as the bare payload
            // does below, but the absent arm is the word.
            Some(Type::Optional(..)) => Ok({
                let receiver = self.operand_expr(operand)?;
                receiver.postfix(format!(
                    ".map_or_else(|| {:?}.to_owned(), |_| String::new())",
                    self.absent_text_of(self.operand_ty(operand)?)
                ))
            }),
            None => Ok(RustExpr::atom(self.text_empty())),
        }
    }

    /// Converts a string character lookup operation to Rust text.
    pub(super) fn string_char_at_expr(
        &self,
        operand: &Operand,
        index: &Operand,
    ) -> Result<RustExpr, EmitError> {
        if !matches!(
            self.mir.types.get(self.operand_ty(operand)?),
            Some(Type::String | Type::PyStr)
        ) || !matches!(
            self.mir.types.get(self.operand_ty(index)?),
            Some(Type::Int | Type::Float)
        ) {
            return Err(EmitError::new(
                "string charAt requires a string receiver and numeric index",
            ));
        }
        // Read by borrow: the read only looks, and an owned clone of the
        // receiver would copy the whole string per character read.
        // A negative index reads nothing; NaN reads index 0, as `as usize` does.
        let receiver = self.operand_borrow_expr(operand)?;
        Ok(RustExpr::atom(format!(
            "{{ let smelt_index = {index} as f64; if smelt_index < 0.0 {{ None }} else {{ {char_at} }} }}.unwrap_or_default()",
            index = self.operand_expr(index)?.as_cast_operand(),
            char_at = self
                .string_char_at_text(&receiver.parenthesized_if_needed(), "smelt_index as usize"),
        )))
    }

    /// Converts a string character-code lookup operation to Rust text.
    pub(super) fn string_char_code_at_expr(
        &self,
        operand: &Operand,
        index: &Operand,
    ) -> Result<RustExpr, EmitError> {
        if !matches!(
            self.mir.types.get(self.operand_ty(operand)?),
            Some(Type::String | Type::PyStr)
        ) || !matches!(
            self.mir.types.get(self.operand_ty(index)?),
            Some(Type::Int | Type::Float)
        ) {
            return Err(EmitError::new(
                "string charCodeAt requires a string receiver and numeric index",
            ));
        }
        // Read by borrow, as `string_char_at_expr` does: a scanning loop
        // (`for (i..) url.charCodeAt(i)`, Hono's `getPath` on every request)
        // copied the whole string once per character. When every byte up to
        // and including `index` is ASCII, the character at `index` IS that
        // byte, so the code is read directly instead of decoding the prefix
        // character by character; any other string takes the decoding path,
        // which is exactly the previous text. The closure keeps a borrowed
        // receiver's temporaries alive for the whole read.
        let code_at = self.string_code_unit_at_text("smelt_text", "smelt_index");
        let receiver = self.operand_borrow_expr(operand)?;
        // A JavaScript receiver is read through its `JsStr` view, which a
        // `JsString` or a view (at any reference depth) both give.
        let (text_type, text) = if self.indexes_utf16() {
            (
                "JsStr<'_>",
                format!("SmeltJsText::as_js_str(&{})", receiver.tight()),
            )
        } else {
            ("&str", format!("&{}", receiver.tight()))
        };
        Ok(RustExpr::atom(format!(
            "(|smelt_text: {text_type}, smelt_index: f64| if smelt_index < 0.0 {{ f64::NAN }} else {{ let smelt_index = smelt_index as usize; {code_at} }})({text}, {} as f64)",
            self.operand_expr(index)?.as_cast_operand(),
        )))
    }

    /// Converts `s.codePointAt(i)` to an `Option<f64>`: the code point starting
    /// at index `i` (a whole surrogate pair in a JavaScript body), `None` past
    /// either end.
    pub(super) fn string_code_point_at_expr(
        &self,
        operand: &Operand,
        index: &Operand,
    ) -> Result<RustExpr, EmitError> {
        if !matches!(
            self.mir.types.get(self.operand_ty(operand)?),
            Some(Type::String | Type::PyStr)
        ) || !matches!(
            self.mir.types.get(self.operand_ty(index)?),
            Some(Type::Int | Type::Float)
        ) {
            return Err(EmitError::new(
                "string codePointAt requires a string receiver and numeric index",
            ));
        }
        let receiver = self.operand_borrow_expr(operand)?.parenthesized_if_needed();
        let code_point = self.string_code_point_at_text(&receiver, "smelt_index as usize");
        Ok(RustExpr::atom(format!(
            "{{ let smelt_index = {index} as f64; if smelt_index < 0.0 {{ None }} else {{ {code_point}.map(f64::from) }} }}",
            index = self.operand_expr(index)?.as_cast_operand(),
        )))
    }

    /// Converts a string containment operation to Rust text.
    ///
    /// Mirrors `String.prototype.includes(needle, position?)`. When `from_index`
    /// is present the search starts at that position: JavaScript truncates the
    /// position toward zero and clamps it into `[0, length]`, so the emitted code
    /// takes the character prefix at that position (matching the char-based
    /// convention shared with `string_search_expr` and the other string helpers)
    /// and searches the remaining suffix. A `position` past the end can only match
    /// the empty needle, which `str::contains` handles for free.
    ///
    /// The erased-value fast paths only apply when no `position` is given; the
    /// positional form coerces a non-String haystack to a string before matching.
    pub(super) fn string_contains_expr(
        &self,
        haystack: &Operand,
        needle: &Operand,
        from_index: Option<&Operand>,
    ) -> Result<RustExpr, EmitError> {
        let haystack_ty = self.operand_ty(haystack)?;
        let needle_ty = self.operand_ty(needle)?;
        if from_index.is_none() && self.mir.types.get(haystack_ty) == Some(&Type::Unknown) {
            return Ok({
                let receiver = self.operand_expr(haystack)?;
                receiver.postfix(format!(
                    ".includes({})",
                    self.operand_expr(needle)?.delimited()
                ))
            });
        }
        // Other erased haystacks (unscoped type parameters, unions, `never`,
        // erased classes) reach here through specialization; erase the value to
        // the runtime `SmeltUnknown` boundary and use the same `.includes`
        // helper as the plain-`Unknown` fast path above.
        if from_index.is_none()
            && (matches!(
                self.mir.types.get(haystack_ty),
                Some(Type::Union(_) | Type::TypeParam { .. } | Type::Never)
            ) || self.is_erased_class_type(haystack_ty))
        {
            let erased_haystack =
                self.erase_rendered(&self.operand_expr(haystack)?.cloned_value(), haystack_ty)?;
            return Ok(erased_haystack.postfix(format!(
                ".includes({})",
                self.operand_expr(needle)?.delimited()
            )));
        }
        if from_index.is_none()
            && self.mir.types.get(needle_ty) == Some(&Type::Unknown)
            && self.mir.types.get(haystack_ty).is_some_and(Type::is_text)
        {
            let erased_haystack = self.erase_rendered(
                &self.operand_expr(haystack)?.cloned_value(),
                self.type_id(Type::String)?,
            )?;
            return Ok(erased_haystack.postfix(format!(
                ".includes({})",
                self.operand_expr(needle)?.delimited()
            )));
        }
        if !matches!(
            self.mir.types.get(needle_ty),
            Some(Type::String | Type::PyStr)
        ) {
            return Err(EmitError::new(format!(
                "string contains needle must be a string, got {}",
                Self::type_text_for(self.mir, needle_ty)
                    .unwrap_or_else(|_error| format!("{needle_ty:?}"))
            )));
        }
        if let Some(from_index_operand) = from_index {
            // A non-string haystack (e.g. an erased value reaching the
            // positional form through specialization) coerces through the
            // shared `value_at_type` conversion; genuinely unconvertible
            // shapes still produce that helper's honest error.
            let haystack_text = if matches!(
                self.mir.types.get(haystack_ty),
                Some(Type::String | Type::PyStr)
            ) {
                self.operand_expr(haystack)?
            } else {
                self.value_at_type(haystack, self.type_id(Type::String)?)?
            };
            let needle_text = self.operand_expr(needle)?;
            let index_text = self.value_at_type(from_index_operand, self.type_id(Type::Float)?)?;
            if self.indexes_utf16() {
                return Ok(RustExpr::atom(format!(
                    "{{ let smelt_haystack = {haystack_text}; let smelt_from = ({index_text} as i64).max(0) as usize; smelt_haystack.index_of({needle_text}, smelt_from).is_some() }}",
                    haystack_text = haystack_text.named_for_a_look().delimited(),
                    index_text = index_text.as_cast_operand(),
                    needle_text = needle_text.looked_at().delimited()
                )));
            }
            return Ok(RustExpr::atom(format!(
                "{{ let smelt_haystack = {haystack_text}; let smelt_from = ({index_text} as i64).max(0) as usize; let smelt_prefix_bytes = {prefix_bytes}; smelt_haystack.get(smelt_prefix_bytes..).map_or(false, |smelt_suffix| smelt_suffix.contains({needle_text})) }}",
                prefix_bytes = self.string_byte_of_text("smelt_haystack", "smelt_from"),
                haystack_text = haystack_text.named_for_a_look().delimited(),
                index_text = index_text.as_cast_operand(),
                needle_text = needle_text.looked_at().delimited(),
            )));
        }
        if !matches!(
            self.mir.types.get(haystack_ty),
            Some(Type::String | Type::PyStr)
        ) {
            return Err(EmitError::new(format!(
                "string contains haystack must be a string, got {}",
                Self::type_text_for(self.mir, haystack_ty)
                    .unwrap_or_else(|_error| format!("{haystack_ty:?}"))
            )));
        }
        Ok({
            let receiver = self.operand_expr(haystack)?.read_in_place();
            receiver.postfix(format!(
                ".contains({})",
                self.operand_expr(needle)?.looked_at().delimited()
            ))
        })
    }

    /// Converts a string slice operation to Rust text, under the bound rule
    /// `kind` (see [`smelt_hir::StringSliceKind`]).
    pub(super) fn string_slice_expr(
        &self,
        operand: &Operand,
        start: Option<&Operand>,
        end: Option<&Operand>,
        kind: smelt_hir::StringSliceKind,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        self.validate_optional_numeric_index(start, "string slice start index")?;
        self.validate_optional_numeric_index(end, "string slice end index")?;
        let result = if kind != smelt_hir::StringSliceKind::Slice {
            self.string_substring_expr(operand, start, end, kind)?
        } else if matches!(
            self.mir.types.get(self.operand_ty(operand)?),
            Some(Type::String | Type::PyStr)
        ) {
            // Read by borrow: slicing only looks at the receiver, and its
            // length is measured once for both bounds.
            let operand_expr = self.operand_borrow_expr(operand)?;
            let len_source = RustExpr::path(SMELT_STRING_LEN);
            let start_text = self.slice_start_expr(start, &len_source)?;
            let len_expr = self.slice_len_expr_from_len(&len_source, start, end)?;
            RustExpr::atom(format!(
                "{{ let {SMELT_STRING_LEN} = {len}; {slice} }}",
                len = self.string_len_text(&operand_expr.parenthesized_if_needed()),
                slice = self.string_slice_text(
                    &operand_expr.parenthesized_if_needed(),
                    start_text.as_str(),
                    len_expr.as_str(),
                ),
            ))
        } else {
            let operand_expr = self.string_like_operand_expr(operand, "string slice")?;
            let receiver_text = SMELT_STRING;
            let len_source = RustExpr::path(SMELT_STRING_LEN);
            let start_text = self.slice_start_expr(start, &len_source)?;
            let len_expr = self.slice_len_expr_from_len(&len_source, start, end)?;
            RustExpr::atom(format!(
                "{{ let {receiver_text} = {operand_expr}; let {SMELT_STRING_LEN} = {len}; {slice} }}",
                len = self.string_len_text(receiver_text),
                slice =
                    self.string_slice_text(receiver_text, start_text.as_str(), len_expr.as_str()),
                operand_expr = operand_expr.named_for_a_look().delimited(),
            ))
        };
        if matches!(
            self.mir.types.get(dest_ty),
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
        ) {
            self.erase_rendered(&result, self.type_id(Type::String)?)
        } else {
            Ok(result)
        }
    }

    /// Render `substring(start, end)` or `substr(start, length)` over a string
    /// operand: each bound is `ToIntegerOrInfinity`'d (NaN is 0) and clamped,
    /// `substring` swaps reversed bounds, and `substr` counts a negative start
    /// from the end and takes at most `length` units.
    fn string_substring_expr(
        &self,
        operand: &Operand,
        start: Option<&Operand>,
        end: Option<&Operand>,
        kind: smelt_hir::StringSliceKind,
    ) -> Result<RustExpr, EmitError> {
        let operand_expr = self.string_like_operand_expr(operand, "string substring")?;
        let bound = |given: Option<&Operand>, absent: &str| -> Result<String, EmitError> {
            Ok(match given {
                Some(bound) => format!(
                    "{{ let smelt_bound = {} as f64; if smelt_bound.is_nan() {{ 0.0 }} else {{ smelt_bound.trunc() }} }}",
                    self.operand_expr(bound)?.as_cast_operand()
                ),
                None => absent.to_owned(),
            })
        };
        let start_text = bound(start, "0.0_f64")?;
        let (from, count) = if kind == smelt_hir::StringSliceKind::Substr {
            let length_text = bound(end, "f64::INFINITY")?;
            (
                format!(
                    "{{ let smelt_start = {start_text}; if smelt_start < 0.0 {{ (smelt_len + smelt_start).max(0.0) }} else {{ smelt_start.min(smelt_len) }} }}"
                ),
                format!("{length_text}.clamp(0.0, smelt_len - smelt_from)"),
            )
        } else {
            let end_text = bound(end, "smelt_len")?;
            (
                format!("{start_text}.clamp(0.0, smelt_len).min({end_text}.clamp(0.0, smelt_len))"),
                format!(
                    "{start_text}.clamp(0.0, smelt_len).max({end_text}.clamp(0.0, smelt_len)) - smelt_from"
                ),
            )
        };
        Ok(RustExpr::atom(format!(
            "{{ let smelt_text = {operand_expr}; let smelt_len = {len} as f64; let smelt_from = {from}; let smelt_count = {count}; {slice} }}",
            len = self.string_len_text("smelt_text"),
            slice =
                self.string_slice_text("smelt_text", "smelt_from as usize", "smelt_count as usize"),
            operand_expr = operand_expr.named_for_a_look().delimited(),
        )))
    }

    /// The pieces of `haystack.split(text)`.
    pub(super) fn text_split_expr(
        &self,
        haystack_text: &RustExpr,
        separator_text: &RustExpr,
    ) -> RustExpr {
        let looked_at = haystack_text.named_for_a_look();
        let haystack = looked_at.delimited();
        // `JsStr::split` answers JavaScript's cases itself: an empty separator
        // splits into code units, and only `"".split("")` is empty.
        RustExpr::atom(if self.indexes_utf16() {
            format!(
                "{{ let smelt_haystack = {haystack}; smelt_haystack.split({separator}, usize::MAX) }}",
                separator = separator_text.borrowed_value().delimited()
            )
        } else {
            format!(
                "{{ let smelt_haystack = {haystack}; let smelt_separator = {separator}; if smelt_separator.is_empty() {{ if smelt_haystack.is_empty() {{ Vec::new() }} else {{ {units} }} }} else {{ smelt_haystack.split(&smelt_separator).map(str::to_owned).collect::<Vec<_>>() }} }}",
                separator = separator_text.delimited(),
                units = self.string_units_text("smelt_haystack")
            )
        })
    }

    /// Converts a string split operation to Rust text.
    ///
    /// JavaScript accepts both literal strings and `RegExp` separator values.
    /// Preserve RegExp flags and matching behavior instead of stringifying the
    /// separator pattern.
    pub(super) fn string_split_expr(
        &self,
        haystack: &Operand,
        separator: &Operand,
        limit: Option<&Operand>,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let haystack_text = self.string_like_operand_expr(haystack, "string split")?;
        let split_items = if matches!(
            self.mir.types.get(self.operand_ty(separator)?),
            Some(Type::Class { name, .. }) if self.is_regexp_class_symbol(*name)?
        ) {
            let regex_text = self.regexp_operand_expr(separator)?;
            format!(
                "{regex_text}.split_string({haystack_text})",
                regex_text = regex_text.tight(),
                haystack_text = haystack_text.looked_at().delimited()
            )
        } else if matches!(
            self.mir.types.get(self.operand_ty(separator)?),
            Some(Type::Unknown | Type::Union(_) | Type::TypeParam { .. })
        ) && self
            .concrete_union_members(self.operand_ty(separator)?)
            .is_none()
        {
            let separator_unknown = self
                .erased_to_inspect(&self.operand_expr(separator)?, self.operand_ty(separator)?)?;
            self.carrier_format(self.carrier()?, format_args!(
                "{{ let smelt_haystack = {haystack_text}; let smelt_pattern = {separator_unknown}; if let Some(smelt_regexp) = smelt_held_regexp(&smelt_pattern) {{ smelt_regexp.split_string(&smelt_haystack) }} else {{ match smelt_pattern {{ SmeltUnknown::Undefined => vec![smelt_haystack], smelt_separator_unknown => {{ let smelt_separator = match smelt_separator_unknown {{ SmeltUnknown::Null => \"null\".to_owned(), SmeltUnknown::Undefined => \"undefined\".to_owned(), SmeltUnknown::Bool(smelt_value) => smelt_value.to_string(), SmeltUnknown::Number(smelt_value) => smelt_number_to_string(smelt_value), {smelt_bigint_arm}SmeltUnknown::String(smelt_value) => smelt_value.to_string(), SmeltUnknown::Symbol(smelt_value) => smelt_symbol_to_string(&smelt_value), SmeltUnknown::Array(smelt_values) => smelt_erased_to_js_string(&SmeltUnknown::Array(smelt_values)).to_string_lossy(), SmeltUnknown::Object(smelt_object) => smelt_erased_object_to_string(&smelt_object), SmeltUnknown::Function(_) => \"function () {{ [native code] }}\".to_owned(), SmeltUnknown::Promise(_) => \"[object Promise]\".to_owned() }}; {split} }} }} }} }}", split = if self.indexes_utf16() {
                    "smelt_haystack.split(&JsString::from(smelt_separator), usize::MAX)".to_owned()
                } else {
                    format!("if smelt_separator.is_empty() {{ if smelt_haystack.is_empty() {{ Vec::new() }} else {{ {} }} }} else {{ smelt_haystack.split(&smelt_separator).map(str::to_owned).collect::<Vec<_>>() }}", self.string_units_text("smelt_haystack"))
                }, smelt_bigint_arm = self.optional_tag_arms(bigint::TagReading::Text), haystack_text = haystack_text.delimited(), separator_unknown = separator_unknown.delimited()
            ))
        } else {
            self.pattern_split_expr(haystack, separator)?.into_string()
        };
        let result = RustExpr::from(if let Some(limit_operand) = limit {
            let limit_text = self.operand_expr(limit_operand)?;
            match self.mir.types.get(self.operand_ty(limit_operand)?) {
                Some(Type::None(_)) => Ok(split_items),
                Some(Type::Int | Type::Float) => Ok(format!(
                    "{{ let mut smelt_parts = {split_items}; let smelt_limit = {limit_text} as f64; if !smelt_limit.is_finite() || smelt_limit == 0.0 {{ smelt_parts.truncate(0); }} else if smelt_limit.is_sign_positive() {{ smelt_parts.truncate(smelt_limit.floor() as usize); }} smelt_parts }}",
                    limit_text = limit_text.as_cast_operand()
                )),
                Some(Type::Optional(inner, _))
                    if matches!(self.mir.types.get(*inner), Some(Type::Int | Type::Float)) =>
                {
                    Ok(format!(
                        "{{ let mut smelt_parts = {split_items}; if let Some(smelt_split_limit) = {limit_text} {{ let smelt_limit = smelt_split_limit as f64; if !smelt_limit.is_finite() || smelt_limit == 0.0 {{ smelt_parts.truncate(0); }} else if smelt_limit.is_sign_positive() {{ smelt_parts.truncate(smelt_limit.floor() as usize); }} }} smelt_parts }}",
                        limit_text = limit_text.delimited()
                    ))
                }
                Some(Type::Optional(inner, _))
                    if matches!(
                        self.mir.types.get(*inner),
                        Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
                    ) =>
                {
                    // A concrete-union `Option` payload stores a tagged enum, so
                    // project each present value back to `SmeltUnknown` before
                    // matching the erased number arm.
                    let limit_scrutinee = if self.concrete_union_members(*inner).is_some() {
                        self.carrier_format(
                            self.carrier()?,
                            format_args!(
                                "{limit_text}.map(|smelt_value| smelt_value.into_smelt_unknown())",
                                limit_text = limit_text.tight()
                            ),
                        )
                    } else {
                        limit_text.into_string()
                    };
                    Ok(self.carrier_format(self.carrier()?, format_args!(
                        "{{ let mut smelt_parts = {split_items}; if let Some(smelt_split_limit) = match {limit_scrutinee} {{ Some(SmeltUnknown::Number(smelt_value)) => Some(smelt_value), Some(SmeltUnknown::Null) | None => None, _ => None }} {{ if !smelt_split_limit.is_finite() || smelt_split_limit == 0.0 {{ smelt_parts.truncate(0); }} else if smelt_split_limit.is_sign_positive() {{ smelt_parts.truncate(smelt_split_limit.floor() as usize); }} }} smelt_parts }}"
                    )))
                }
                Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_)) => {
                    let limit_scrutinee =
                        self.erased_to_inspect(&limit_text, self.operand_ty(limit_operand)?)?;
                    Ok(self.carrier_format(self.carrier()?, format_args!(
                        "{{ let mut smelt_parts = {split_items}; if let Some(smelt_split_limit) = match {limit_scrutinee} {{ SmeltUnknown::Number(smelt_value) => Some(smelt_value), SmeltUnknown::Null | SmeltUnknown::Undefined => None, _ => None }} {{ if !smelt_split_limit.is_finite() || smelt_split_limit == 0.0 {{ smelt_parts.truncate(0); }} else if smelt_split_limit.is_sign_positive() {{ smelt_parts.truncate(smelt_split_limit.floor() as usize); }} }} smelt_parts }}", limit_scrutinee = limit_scrutinee.delimited()
                    )))
                }
                _ => Err(EmitError::new(
                    "string split limit must be numeric or optional numeric",
                )),
            }
        } else {
            Ok(split_items)
        }?);
        if matches!(
            self.mir.types.get(dest_ty),
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
        ) {
            Ok(self.erase_string_array_expr(&result)?)
        } else {
            Ok(result)
        }
    }

    /// Converts a string into a list of one-character strings.
    pub(super) fn string_chars_expr(
        &self,
        haystack: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let haystack_text = self
            .string_like_operand_expr(haystack, "string chars")?
            .read_in_place();
        let text = if self.indexes_utf16() {
            RustExpr::atom_on(
                &haystack_text,
                format!(
                    "{haystack_text}.code_point_strings()",
                    haystack_text = haystack_text.tight()
                ),
            )
        } else {
            RustExpr::atom_on(
                &haystack_text,
                format!(
                    "{haystack_text}.chars().map(|smelt_ch| smelt_ch.to_string()).collect::<Vec<_>>()",
                    haystack_text = haystack_text.tight()
                ),
            )
        };
        if let Some(Type::List(item_ty)) = self.mir.types.get(dest_ty)
            && self
                .mir
                .types
                .get(*item_ty)
                .is_none_or(|candidate| !candidate.is_text())
        {
            let item_text = self.rendered_at_type(
                &RustExpr::bound("smelt_value"),
                self.type_id(self.text_type())?,
                *item_ty,
                &self.render_scope(),
            )?;
            return Ok(RustExpr::atom_on(
                &text,
                format!(
                    "{text}.into_iter().map(|smelt_value| {item_text}).collect::<Vec<_>>()",
                    text = text.tight(),
                    item_text = item_text.delimited()
                ),
            ));
        }
        Ok(text)
    }

    /// Whether a list element of type `ty` is a primitive, or one of several,
    /// whose text a joined list spells without the erased carrier.
    fn is_plain_text_item(&self, ty: TypeId) -> bool {
        let is_primitive = |arm: TypeId| {
            matches!(
                self.mir.types.get(arm),
                Some(
                    Type::String
                        | Type::Variants(_)
                        | Type::PyStr
                        | Type::Bool
                        | Type::Int
                        | Type::FixedInt(_)
                        | Type::Float
                )
            )
        };
        is_primitive(ty)
            || self.concrete_union_members(ty).is_some_and(|members| {
                members.iter().all(|member| {
                    is_primitive(*member)
                        || matches!(
                            self.mir.types.get(*member),
                            Some(Type::BigInt | Type::Symbol)
                        )
                })
            })
    }

    /// Rust text stringifying one join element of a union of primitives, bound by
    /// reference as `smelt_item`: a `match` over the enum. `None` for any other type.
    fn join_union_item_text(
        &self,
        item_ty: TypeId,
        depth: usize,
    ) -> Result<Option<String>, EmitError> {
        let Some(members) = self
            .concrete_union_members(item_ty)
            .filter(|_| self.is_plain_text_item(item_ty))
        else {
            return Ok(None);
        };
        let enum_name = self.union_name(item_ty);
        let mut arms = Vec::new();
        for (index, member) in members.iter().enumerate() {
            let text = match self.mir.types.get(*member) {
                Some(Type::BigInt) => "smelt_item.to_string()".to_owned(),
                Some(Type::Symbol) => "smelt_item.to_js_string().to_string()".to_owned(),
                _ => self.join_item_text(*member, depth.saturating_add(1))?,
            };
            arms.push(format!("{enum_name}::M{index}(smelt_item) => {text}"));
        }
        Ok(Some(format!("match smelt_item {{ {} }}", arms.join(", "))))
    }

    /// Rust text stringifying one tagged, union or type-parameter join element, bound by reference
    /// as `smelt_item`: each runtime arm of `String(item)` for the element type.
    fn join_erased_item_text(&self, item_ty: TypeId) -> Result<String, EmitError> {
        Ok(self.carrier_format(self.carrier()?, format_args!(
            "match {item} {{ SmeltUnknown::Null | SmeltUnknown::Undefined => String::new(), SmeltUnknown::Bool(smelt_value) => smelt_value.to_string(), SmeltUnknown::Number(smelt_value) => smelt_number_to_string(smelt_value), {smelt_bigint_arm}SmeltUnknown::String(smelt_value) => smelt_value.to_string(), SmeltUnknown::Symbol(smelt_value) => smelt_symbol_to_string(&smelt_value), SmeltUnknown::Array(smelt_values) => smelt_erased_to_js_string(&SmeltUnknown::Array(smelt_values.clone())).to_string_lossy(), SmeltUnknown::Object(smelt_object) => smelt_erased_object_to_string(&smelt_object), SmeltUnknown::Function(_) => \"function () {{ [native code] }}\".to_owned(), SmeltUnknown::Promise(_) => \"[object Promise]\".to_owned() }}",
            smelt_bigint_arm = self.optional_tag_arms(bigint::TagReading::Text),
            item = if matches!(self.mir.types.get(item_ty), Some(Type::Union(_) | Type::TypeParam { .. } | Type::Class { .. })) {
                format!("({})", self.erase_rendered(&RustExpr::path("smelt_item").cloned_value(), item_ty)?.delimited())
            } else {
                "smelt_item".to_owned()
            },
        )))
    }

    /// Rust text that stringifies one array element bound BY REFERENCE as
    /// `smelt_item`, as `Array.prototype.join` does: `String(item)`, except
    /// that `null` and `undefined` are the empty string. Evaluates to a Rust
    /// `String`.
    ///
    /// This is the element rule of JavaScript `ToString` for an array too
    /// (`Array.prototype.toString` is `join(",")`), so a nested array joins its
    /// own elements: `` `${[[1, 2], [3]]}` `` is `1,2,3`. A `Set` and a `Map`
    /// are `[object Set]` and `[object Map]`; a record or class instance is
    /// `[object Object]`. `depth` bounds the recursion through nested element
    /// types and is not a value depth.
    pub(super) fn join_item_text(
        &self,
        item_ty: TypeId,
        depth: usize,
    ) -> Result<String, EmitError> {
        let number_to_string = smelt_stdlib::runtime_symbols::number_text::NUMBER_TO_STRING_FN;
        if depth > 32 {
            return Err(EmitError::new(
                "array element type nests too deeply to stringify",
            ));
        }
        Ok(match self.mir.types.get(item_ty) {
            Some(Type::String | Type::PyStr) if self.indexes_utf16() => {
                "smelt_item.to_string_lossy()".to_owned()
            }
            Some(Type::String | Type::PyStr) => "smelt_item.clone()".to_owned(),
            Some(Type::Bool | Type::Variants(_)) => "smelt_item.to_string()".to_owned(),
            Some(Type::Int | Type::FixedInt(_)) => {
                format!("{number_to_string}(*smelt_item as f64)")
            }
            // A hole of a TypeScript `number[]` (`smelt_number_hole`) joins as
            // the empty string, as `undefined` does: `[1, , 3].join()` is `1,,3`.
            Some(Type::Float) if self.indexes_utf16() => format!(
                "if smelt_is_number_hole(*smelt_item) {{ String::new() }} else {{ {number_to_string}(*smelt_item) }}"
            ),
            Some(Type::Float) => format!("{number_to_string}(*smelt_item)"),
            Some(Type::None(_) | Type::Never) => "String::new()".to_owned(),
            Some(Type::Union(_))
                if let Some(text) = self.join_union_item_text(item_ty, depth)? =>
            {
                text
            }
            // Any other union element (`(number | Item)[]`) stringifies each value at
            // its runtime arm: erase it to the tagged value and take the same
            // `String(item)` arms an `unknown` element does.
            Some(Type::Unknown | Type::Union(_) | Type::TypeParam { .. }) => {
                self.join_erased_item_text(item_ty)?
            }
            Some(Type::Class { .. }) if self.renders_erased(item_ty)? => {
                self.join_erased_item_text(item_ty)?
            }
            // The closure parameter rebinds `smelt_item` to the present value.
            Some(Type::Optional(inner, _)) => format!(
                "smelt_item.as_ref().map_or_else(String::new, |smelt_item| {{ {item} }})",
                item = self.join_item_text(*inner, depth.saturating_add(1))?,
            ),
            Some(Type::List(inner)) => format!(
                "{items}.iter().map(|smelt_item| {{ {item} }}).collect::<Vec<String>>().join(\",\")",
                items = list_read_expr(&RustExpr::path("smelt_item")).tight(),
                item = self.join_item_text(*inner, depth.saturating_add(1))?,
            ),
            Some(Type::Tuple(items)) => {
                let parts = items
                    .iter()
                    .enumerate()
                    .map(|(index, item)| {
                        Ok(format!(
                            "{{ let smelt_item = &smelt_item.{index}; {item} }}",
                            item = self.join_item_text(*item, depth.saturating_add(1))?
                        ))
                    })
                    .collect::<Result<Vec<_>, EmitError>>()?;
                format!("[{}].join(\",\")", parts.join(", "))
            }
            Some(Type::Set(_)) => "\"[object Set]\".to_owned()".to_owned(),
            Some(Type::JsMap(_, _)) => "\"[object Map]\".to_owned()".to_owned(),
            Some(Type::Dict(_, _)) if self.dict_may_convert_itself(item_ty) => self
                .dict_string_text(&RustExpr::path("smelt_item"), item_ty)?
                .into_string(),
            Some(Type::Dict(_, _) | Type::Class { .. }) => self
                .object_text(&RustExpr::path("smelt_item"), item_ty)?
                .into_string(),
            _ => {
                return Err(EmitError::new(
                    "array join over an element type with no modelled string form",
                ));
            }
        })
    }

    /// The text of `join` over the items of a list that is not made.
    fn chain_join_expr(
        &self,
        chain: &ListChain,
        item_ty: TypeId,
        separator: &RustExpr,
    ) -> Result<RustExpr, EmitError> {
        let is_text = self.mir.types.get(item_ty).is_some_and(Type::is_text);
        let looked_at = separator.looked_at();
        let between = looked_at.delimited();
        let texts = if is_text {
            chain.items.clone()
        } else {
            let lent = if chain.is_lent {
                ""
            } else {
                "let smelt_item = &smelt_item; "
            };
            let text = self.join_item_text(item_ty, 0)?;
            format!("{}.map(|smelt_item| {{ {lent}{text} }})", chain.items)
        };
        Ok(chain.answering(&if self.indexes_utf16() {
            let converts = if is_text { "" } else { ".map(JsString::from)" };
            format!("JsString::join({texts}{converts}, {between})")
        } else {
            let copies = if is_text && chain.is_lent {
                ".cloned()"
            } else {
                ""
            };
            format!("{texts}{copies}.collect::<Vec<_>>().join({between})")
        }))
    }

    /// Converts a string join operation to Rust text.
    pub(super) fn string_join_expr(
        &self,
        items: &Operand,
        separator: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let items_ty = self.operand_ty(items)?;
        // Lowering hands `join` a list (a tuple, an erased or a narrowed
        // receiver is made one first), so any other operand is a lowering bug:
        // an empty string would silently stand in for the joined elements.
        let Some(Type::List(item_ty)) = self.mir.types.get(items_ty) else {
            return Err(EmitError::new("array join operand must be a list"));
        };
        let separator_text = self.string_like_operand_expr(separator, "string join")?;
        if let Some(chain) = self.chain_of(items)? {
            return self.chain_join_expr(&chain, *item_ty, &separator_text);
        }
        let items_text = list_read_expr(&self.operand_borrow_expr(items)?);
        if self.mir.types.get(*item_ty).is_some_and(Type::is_text) {
            if self.indexes_utf16() {
                return Ok(RustExpr::chain(format!(
                    "JsString::join({items_text}.iter(), {separator_text})",
                    items_text = items_text.tight(),
                    separator_text = separator_text.looked_at().delimited()
                )));
            }
            return Ok(items_text.postfix(format!(
                ".join({separator_text})",
                separator_text = separator_text.looked_at().delimited()
            )));
        }
        let item_text = self.join_item_text(*item_ty, 0)?;
        let releases = match items.local() {
            Some(local) => self.element_read_releases(local)?,
            None => false,
        };
        if releases {
            // An element's own `toString` may change the list: each element is
            // read when its turn comes, with no borrow held while it converts.
            // One removed meanwhile is `undefined`, which joins as nothing.
            let list_text = self.operand_expr(items)?;
            self.context.note_emitted_need(Need::ListWalks);
            let texts = format!(
                "smelt_array.visit_slots().map(|(_, smelt_slot)| smelt_slot.as_ref().map_or_else(String::new, |smelt_item| {{ {item_text} }}))"
            );
            let joined = if self.indexes_utf16() {
                format!(
                    "JsString::join({texts}.map(JsString::from), {separator_text})",
                    separator_text = separator_text.looked_at().delimited()
                )
            } else {
                format!(
                    "{texts}.collect::<Vec<_>>().join({separator_text})",
                    separator_text = separator_text.looked_at().delimited()
                )
            };
            return Ok(RustExpr::atom(format!(
                "{{ let smelt_array = {list}; let smelt_text = {joined}; smelt_text }}",
                list = list_text.named_for_a_look().delimited()
            )));
        }
        if self.indexes_utf16() {
            return Ok(RustExpr::chain(format!(
                "JsString::join({items_text}.iter().map(|smelt_item| JsString::from({{ {item_text} }})), {separator_text})",
                items_text = items_text.tight(),
                separator_text = separator_text.looked_at().delimited()
            )));
        }
        Ok(RustExpr::atom_on(
            &items_text,
            format!(
                "{items_text}.iter().map(|smelt_item| {{ {item_text} }}).collect::<Vec<_>>().join({separator_text})",
                items_text = items_text.tight(),
                separator_text = separator_text.looked_at().delimited()
            ),
        ))
    }
}
