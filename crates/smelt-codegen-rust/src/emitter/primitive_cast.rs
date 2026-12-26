//! Primitive casts: `Number(x)`, `String(x)`, `Boolean(x)` and their list forms,
//! at each source type.

use super::*;
use crate::rust::RustExpr;

/// The `char` of the `f64` code point `smelt_code`: the spec's `RangeError` for
/// a value that is no code point becomes U+FFFD here.
const CODE_POINT_CHAR: &str = "if smelt_code.fract() == 0.0 && (0.0..=1_114_111.0).contains(&smelt_code) { char::from_u32(smelt_code as u32).unwrap_or(char::REPLACEMENT_CHARACTER) } else { char::REPLACEMENT_CHARACTER }";

/// The code unit `code` names when it is one exactly, with nothing to truncate
/// or wrap.
fn exact_code_unit(code: f64) -> Option<u16> {
    // A whole `f64` displays without a fraction.
    code.to_string().parse().ok()
}

impl FunctionEmitter<'_> {
    /// Converts a primitive source-language cast operation to Rust text.
    /// `String.fromCharCode` / `String.fromCodePoint` over rendered list text
    /// (a `SmeltList<f64>` of codes).
    ///
    /// `fromCharCode`: each number through `ToUint16` (truncate, wrap modulo
    /// 2^16, non-finite is 0) as one UTF-16 code unit; a lone surrogate has no
    /// Rust `String` spelling and decodes to U+FFFD. `fromCodePoint`: each
    /// number is one code point; the spec's `RangeError` for a non-integer or
    /// out-of-range value becomes U+FFFD here.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "sub-dispatch: callers route only the two code-list conversions here; any other op is an internal error"
    )]
    fn primitive_cast_list_expr(
        &self,
        op: smelt_hir::PrimitiveCastOp,
        list_text: &RustExpr,
        _operand_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        match op {
            // A JavaScript string holds the code units as given, lone halves
            // included; a Rust `String` cannot, so it replaces them.
            smelt_hir::PrimitiveCastOp::FromCharCodes => Ok(RustExpr::atom(format!(
                "{{ let smelt_units: Vec<u16> = {list_text}.borrow().iter().map(|smelt_code| {{ let smelt_code = *smelt_code; if smelt_code.is_finite() {{ smelt_code.trunc().rem_euclid(65536.0) as u16 }} else {{ 0 }} }}).collect(); {} }}",
                if self.indexes_utf16() {
                    "JsString::from(smelt_units)"
                } else {
                    "String::from_utf16_lossy(&smelt_units)"
                },
                list_text = list_text.tight()
            ))),
            smelt_hir::PrimitiveCastOp::FromCodePoints => Ok(RustExpr::atom_on(
                &list_text,
                format!(
                    "{list_text}.borrow().iter().map(|smelt_code| {{ let smelt_code = *smelt_code; {CODE_POINT_CHAR} }}).collect::<String>()",
                    list_text = list_text.tight()
                ),
            )),
            _ => Err(EmitError::new("not a code-list conversion")),
        }
    }

    /// The string of the numbers `codes`, without a list in between:
    /// `JsString::from_units(&[(code % 65536.0) as i64 as u16])`.
    pub(super) fn string_from_codes_expr(
        &self,
        kind: smelt_hir::TextCodeKind,
        codes: &[Operand],
    ) -> Result<RustExpr, EmitError> {
        let utf16 = self.indexes_utf16();
        if codes.is_empty() {
            return Ok(RustExpr::chain(if utf16 {
                "JsString::new()"
            } else {
                "String::new()"
            }));
        }
        if kind == smelt_hir::TextCodeKind::CodeUnit {
            let units = self.code_units_expr(codes)?;
            return Ok(RustExpr::atom(if utf16 {
                format!("JsString::from_units(&{units})", units = units.tight())
            } else {
                format!("String::from_utf16_lossy(&{units})", units = units.tight())
            }));
        }
        let float = self.type_id(Type::Float)?;
        let points = codes
            .iter()
            .map(|code| Ok(self.value_at_type(code, float)?.into_string()))
            .collect::<Result<Vec<_>, EmitError>>()?
            .join(", ");
        let text = format!(
            "[{points}].into_iter().map(|smelt_code: f64| {CODE_POINT_CHAR}).collect::<String>()"
        );
        Ok(RustExpr::atom(if utf16 {
            format!("JsString::from({text})")
        } else {
            text
        }))
    }

    /// The array of the code units `codes`: `[(code % 65536.0) as i64 as u16]`.
    ///
    /// A code unit is ECMAScript `ToUint16`: the remainder keeps the value
    /// modulo 2^16 and in range of the integer conversion, which truncates
    /// toward zero and answers 0 for `NaN` (what an infinite code leaves); the
    /// last cast wraps a negative one.
    pub(super) fn code_units_expr(&self, codes: &[Operand]) -> Result<RustExpr, EmitError> {
        let float = self.type_id(Type::Float)?;
        let mut units = Vec::with_capacity(codes.len());
        for code in codes {
            units.push(
                if let Operand::Const(Constant::Float(constant)) = code
                    && let Some(unit) = exact_code_unit(*constant)
                {
                    unit.to_string()
                } else {
                    let value = self.value_at_type(code, float)?;
                    format!("({} % 65536.0) as i64 as u16", value.as_binary_operand())
                },
            );
        }
        Ok(RustExpr::atom(format!("[{}]", units.join(", "))))
    }

    /// Converts a primitive cast to Rust text.
    ///
    /// The arms of [`Self::primitive_cast_rust_expr`] build a Rust `String`
    /// for most string results; a JavaScript string destination takes that
    /// text through `JsString::from`. The arms that already answer this
    /// body's string type (a string operand, and everything
    /// `string_like_operand_expr` renders) are left as they are.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "single-shape recognisers: only a few casts have a symbol spelling or answer a Rust `String`"
    )]
    pub(super) fn primitive_cast_expr(
        &self,
        op: smelt_hir::PrimitiveCastOp,
        operand: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        // `+` and the numeric operators ask an object for its primitive before
        // they convert it (`smelt_object_to_primitive`).
        if op.converts_objects() {
            // The answer is read off the erased value, which a typed `T` that
            // is missing does not have.
            let primitive = RustExpr::chain(format!(
                "smelt_erased_to_primitive({value}, \"{hint}\")",
                value = self.converted_operand_expr(operand)?.delimited(),
                hint = if op == smelt_hir::PrimitiveCastOp::ToPrimitive {
                    "default"
                } else {
                    "number"
                },
            ));
            return if self.mir.types.get(dest_ty) == Some(&Type::String) {
                self.js_string_coercion_match_expr(&primitive, self.absent_spelling(), true)
            } else {
                Ok(primitive)
            };
        }
        if op == smelt_hir::PrimitiveCastOp::ToJsNumber
            && let Some(number) = self.converted_number_expr(operand)?
        {
            return Ok(number);
        }
        let to_js_text = self.mir.types.get(dest_ty) == Some(&Type::String);
        let operand_ty = self.operand_ty(operand)?;
        if to_js_text
            && op == smelt_hir::PrimitiveCastOp::ToString
            && let Some(Type::Optional(inner, _)) = self.mir.types.get(operand_ty)
            && self.mir.types.get(*inner) == Some(&Type::String)
        {
            let operand_expr = self.operand_expr(operand)?;
            return Ok(operand_expr.postfix(format!(
                ".unwrap_or_else(|| {})",
                RustExpr::js_string_literal(self.absent_text_of(operand_ty)).delimited()
            )));
        }
        // The truthiness of a lifted type parameter value is that of its
        // erased copy (`emitter::generic_scrutinee`).
        if op == smelt_hir::PrimitiveCastOp::ToBool
            && let Some(copy) = self.lifted_param_copy(operand)?
        {
            let unknown_ty = self.type_id(Type::Unknown)?;
            return self.value_truthy_expr(&copy, unknown_ty);
        }
        // A symbol's string is `Symbol(<description>)`, and every symbol is
        // truthy. (`Number(sym)` throws; the frontend never routes it here.)
        if self.mir.types.get(operand_ty) == Some(&Type::Symbol) {
            match op {
                smelt_hir::PrimitiveCastOp::ToString if to_js_text => {
                    let operand_expr = self.operand_expr(operand)?;
                    return Ok(operand_expr.postfix(".to_js_string()"));
                }
                smelt_hir::PrimitiveCastOp::ToBool => return Ok(RustExpr::path("true")),
                _ => {}
            }
        }
        // `String(array)` is `Array.prototype.toString`: the elements joined
        // with `,`, each by its own type's string form (holes and nullish
        // elements as empty text, nested arrays recursively). It is the same
        // typed rule a template literal and `+` apply
        // (`string_like_operand_rust_text`), so the array is read at its own
        // element type rather than erased first.
        if op == smelt_hir::PrimitiveCastOp::ToString
            && matches!(
                self.mir.types.get(operand_ty),
                Some(Type::List(_) | Type::Tuple(_) | Type::Set(_))
            )
        {
            let text = self.string_like_operand_rust_text(operand)?;
            return Ok(if to_js_text {
                RustExpr::chain(format!("JsString::from({})", text.delimited()))
            } else {
                text
            });
        }
        // `Number(object)` is `ToNumber(ToPrimitive(object))`: the object's
        // string form read as a number. An array's is `join(",")`, so `[5]` is
        // `5`, `[]` is `0` and `[1, 2]` is `NaN`; `[object Object]` is `NaN`. A
        // `Date` converts through its time value, and an object that converts
        // itself has already answered its primitive.
        if op == smelt_hir::PrimitiveCastOp::ToJsNumber
            && matches!(
                self.mir.types.get(operand_ty),
                Some(
                    Type::List(_)
                        | Type::Tuple(_)
                        | Type::Set(_)
                        | Type::JsMap(..)
                        | Type::Dict(..)
                        | Type::Class { .. }
                )
            )
            && !self.is_erased_class_type(operand_ty)
            && self
                .date_handle_expr(&RustExpr::path("smelt_date"), operand_ty)
                .is_none()
        {
            let joined = self.string_like_operand_rust_text(operand)?;
            let text = if self.indexes_utf16() {
                RustExpr::chain(format!("JsString::from({})", joined.delimited()))
            } else {
                joined
            };
            return Ok(self.js_number_from_string_expr(&text));
        }
        let text = self.primitive_cast_rust_expr(op, operand, dest_ty)?;
        let answers_rust_string = match op {
            smelt_hir::PrimitiveCastOp::FromCharCodes => !self.indexes_utf16(),
            smelt_hir::PrimitiveCastOp::FromCodePoints => true,
            smelt_hir::PrimitiveCastOp::ToString => match self.mir.types.get(operand_ty) {
                Some(
                    Type::Bool
                    | Type::Int
                    | Type::Float
                    | Type::FixedInt(_)
                    | Type::BigInt
                    | Type::PyStr,
                ) => true,
                Some(Type::Optional(inner, _)) => matches!(
                    self.mir.types.get(*inner),
                    Some(Type::Bool | Type::Int | Type::Float | Type::PyStr)
                ),
                _ => self
                    .date_handle_expr(&RustExpr::path("smelt_date"), operand_ty)
                    .is_some(),
            },
            _ => false,
        };
        if to_js_text && answers_rust_string {
            return Ok(RustExpr::chain(format!(
                "JsString::from({text})",
                text = text.delimited()
            )));
        }
        Ok(text)
    }

    /// [`Self::primitive_cast_expr`] before a JavaScript string destination
    /// is given its type.
    fn primitive_cast_rust_expr(
        &self,
        op: smelt_hir::PrimitiveCastOp,
        operand: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        // A lifted type parameter value converts as its erased copy does
        // (`emitter::generic_scrutinee`). One bounded by `Date` has the handle.
        let declared_ty = self.operand_ty(operand)?;
        let is_date = self
            .date_handle_expr(&RustExpr::path("smelt_date"), declared_ty)
            .is_some();
        let copy = if is_date {
            None
        } else {
            self.lifted_param_copy(operand)?
        };
        let operand_ty = if copy.is_some() {
            self.type_id(Type::Unknown)?
        } else {
            declared_ty
        };
        let operand_type = self
            .mir
            .types
            .get(operand_ty)
            .ok_or_else(|| EmitError::new("primitive cast operand has unknown type"))?;
        let dest_type = self
            .mir
            .types
            .get(dest_ty)
            .ok_or_else(|| EmitError::new("primitive cast destination has unknown type"))?;
        // A test some types answer without a look at the value still reads it.
        if matches!(op, smelt_hir::PrimitiveCastOp::ToBool) && self.reads_stray_property(operand)? {
            return self.value_truthy_expr(&self.operand_expr(operand)?, operand_ty);
        }
        // A concrete union stores a tagged `SmeltUnion…` enum, but the erased JS
        // coercion arms below (`Type::Union(_)`) match over `SmeltUnknown`
        // discriminants. Project a concrete-union operand back to its erased value
        // so those arms see the `SmeltUnknown` shape they expect. Non-concrete
        // unions are already stored erased, so this is a no-op for them.
        let operand_expr = match copy {
            Some(erased) => erased,
            None => self.erase_concrete_union_expr(&self.operand_expr(operand)?, operand_ty)?,
        };
        if let Some(text) = self.fixed_int_cast_expr(op, dest_type, operand_type, &operand_expr) {
            return Ok(text);
        }
        // `String.fromCharCode(...view)` / `fromCodePoint(...view)` over a
        // typed array: the view's elements, as numbers, are the code list, so
        // the list arms below apply to them unchanged.
        if matches!(
            op,
            smelt_hir::PrimitiveCastOp::FromCharCodes | smelt_hir::PrimitiveCastOp::FromCodePoints
        ) && matches!(dest_type, Type::String | Type::PyStr)
            && self.is_typed_array_view_class_type(operand_ty)?
        {
            let elements = RustExpr::atom(format!(
                "SmeltList::from({operand_expr}.to_elements())",
                operand_expr = operand_expr.tight()
            ));
            return self.primitive_cast_list_expr(op, &elements, operand_ty);
        }
        // A concrete `Date` (`SmeltDate`) converts through its time value:
        // `+d` / `d.getTime()` is the number, `String(d)` the date string, and
        // a date object is always truthy.
        if let Some(handle) = self.date_handle_expr(&operand_expr, operand_ty) {
            match (op, dest_type) {
                (
                    smelt_hir::PrimitiveCastOp::ToFloat | smelt_hir::PrimitiveCastOp::ToJsNumber,
                    Type::Float,
                ) => return Ok(handle.postfix(".get_time()")),
                (smelt_hir::PrimitiveCastOp::ToInt, Type::Int) => {
                    return Ok(RustExpr::opaque(format!(
                        "{handle}.get_time() as i64",
                        handle = handle.tight()
                    )));
                }
                (smelt_hir::PrimitiveCastOp::ToBool, Type::Bool) => {
                    return Ok(RustExpr::path("true"));
                }
                (smelt_hir::PrimitiveCastOp::ToString, Type::String | Type::PyStr) => {
                    return self.date_to_string_expr(smelt_hir::DateStringStyle::Full, operand);
                }
                _ => {}
            }
        }
        if matches!(
            (op, dest_type),
            (
                smelt_hir::PrimitiveCastOp::ToFloat | smelt_hir::PrimitiveCastOp::ToJsNumber,
                Type::Float
            )
        ) && let Some(number) = self.optional_js_number_expr(&operand_expr, operand_ty)?
        {
            return Ok(number);
        }
        // A bigint converts without ever being rounded through anything but its
        // own nearest `f64` (`Number(2n ** 64n)`), and prints without its `n`
        // (`String(10n)` is `"10"`).
        if matches!(operand_type, Type::BigInt) {
            let value = self.bigint_ref_expr(operand)?;
            match (op, dest_type) {
                (smelt_hir::PrimitiveCastOp::ToBool, Type::Bool) => {
                    return Ok(RustExpr::loose(format!(
                        "!::num_traits::Zero::is_zero({value})",
                        value = value.delimited()
                    )));
                }
                (
                    smelt_hir::PrimitiveCastOp::ToFloat | smelt_hir::PrimitiveCastOp::ToJsNumber,
                    Type::Float,
                ) => {
                    return Ok(RustExpr::chain(format!(
                        "smelt_bigint_to_number({value})",
                        value = value.delimited()
                    )));
                }
                (smelt_hir::PrimitiveCastOp::ToString, Type::String | Type::PyStr) => {
                    return Ok(RustExpr::atom(format!(
                        "({value}).to_string()",
                        value = value.delimited()
                    )));
                }
                _ => {}
            }
        }
        match (op, dest_type, operand_type) {
            (smelt_hir::PrimitiveCastOp::ToBool, Type::Bool, Type::Bool)
            | (smelt_hir::PrimitiveCastOp::ToInt, Type::Int, Type::Int)
            | (smelt_hir::PrimitiveCastOp::ToFloat, Type::Float, Type::Float)
            | (smelt_hir::PrimitiveCastOp::ToJsNumber, Type::Float, Type::Float)
            | (smelt_hir::PrimitiveCastOp::ToString, Type::String | Type::PyStr, Type::String | Type::PyStr) => {
                Ok(operand_expr)
            }
            (smelt_hir::PrimitiveCastOp::ToBool, Type::Bool, Type::PyInt | Type::PyValue) => {
                Ok(RustExpr::chain(format!("({operand_expr}).truthy()", operand_expr = operand_expr.delimited())))
            }
            (smelt_hir::PrimitiveCastOp::BoolBesideInt, Type::PyInt, Type::Bool) if !self.context.demand().has(Need::IntBools) => {
                Ok(RustExpr::chain(format!("{}::from({operand_expr})", crate::py_int::PY_INT_TYPE, operand_expr = operand_expr.delimited())))
            }
            (smelt_hir::PrimitiveCastOp::BoolAtInt | smelt_hir::PrimitiveCastOp::BoolBesideInt, Type::PyInt, Type::Bool) => {
                Ok(RustExpr::chain(format!("{}::Bool({operand_expr})", crate::py_int::PY_INT_TYPE, operand_expr = operand_expr.delimited())))
            }
            (smelt_hir::PrimitiveCastOp::ToInt, Type::PyInt, Type::Bool) => {
                Ok(RustExpr::chain(format!("{}::from({operand_expr})", crate::py_int::PY_INT_TYPE, operand_expr = operand_expr.delimited())))
            }
            (smelt_hir::PrimitiveCastOp::ToInt, Type::PyInt, Type::PyInt) if self.context.demand().has(Need::IntBools) => {
                Ok(RustExpr::chain(format!("({operand_expr}).plain()", operand_expr = operand_expr.delimited())))
            }
            (smelt_hir::PrimitiveCastOp::ToInt, Type::PyInt, Type::PyInt) => {
                Ok(operand_expr.cloned_value())
            }
            (smelt_hir::PrimitiveCastOp::ToString, Type::PyStr, Type::PyInt | Type::PyValue) => {
                Ok(RustExpr::chain(format!("({operand_expr}).to_string()", operand_expr = operand_expr.delimited())))
            }
            (smelt_hir::PrimitiveCastOp::ToBool, Type::Bool, Type::Int) => {
                Ok(RustExpr::loose(format!("{operand_expr} != 0", operand_expr = operand_expr.as_binary_operand())))
            }
            // A bare literal has no type of its own to call `is_nan` on.
            (smelt_hir::PrimitiveCastOp::ToBool, Type::Bool, Type::Float)
                if let Ok(number) = operand_expr.delimited().parse::<f64>() =>
            {
                let truthy = number != 0.0 && !number.is_nan();
                Ok(RustExpr::path(if truthy { "true" } else { "false" }))
            }
            (smelt_hir::PrimitiveCastOp::ToBool, Type::Bool, Type::Float) => Ok(RustExpr::atom(format!(
                "{{ let smelt_number = {operand_expr}; smelt_number != 0.0 && !smelt_number.is_nan() }}", operand_expr = operand_expr.delimited()
            ))),
            (smelt_hir::PrimitiveCastOp::ToBool, Type::Bool, Type::String | Type::PyStr) => {
                Ok(RustExpr::loose(format!("!{operand_expr}.is_empty()", operand_expr = operand_expr.tight())))
            }
            (smelt_hir::PrimitiveCastOp::ToBool, Type::Bool, Type::Union(_))
                if self.union_is_constantly_truthy(operand_ty) =>
            {
                Ok(RustExpr::path("true"))
            }
            (
                smelt_hir::PrimitiveCastOp::ToBool,
                Type::Bool,
                Type::Unknown | Type::Union(_) | Type::TypeParam { .. } | Type::Never,
            ) => Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                "match {operand_expr} {{ SmeltUnknown::Null | SmeltUnknown::Undefined => false, SmeltUnknown::Bool(smelt_value) => smelt_value, SmeltUnknown::Number(smelt_value) => smelt_value != 0.0 && !smelt_value.is_nan(), SmeltUnknown::String(smelt_value) => !smelt_value.is_empty(), {smelt_bigint_arm}SmeltUnknown::Symbol(_) | SmeltUnknown::Array(_) | SmeltUnknown::Object(_) | SmeltUnknown::Function(_) | SmeltUnknown::Promise(_) => true }}", smelt_bigint_arm = self.optional_tag_arms(bigint::TagReading::Truth), operand_expr = operand_expr.delimited()
            )))),
            (smelt_hir::PrimitiveCastOp::ToBool, Type::Bool, Type::Class { .. }) => {
                Ok(RustExpr::path("true"))
            }
            (smelt_hir::PrimitiveCastOp::ToBool, Type::Bool, Type::Optional(inner, _)) => {
                self.optional_truthy_expr(&operand_expr, *inner)
            }
            (smelt_hir::PrimitiveCastOp::ToBool, Type::Bool, Type::Function(_)) => {
                Ok(RustExpr::path("true"))
            }
            // Every object is truthy, collections included: `!obj` on a
            // `Record<K, V>` (rendered as a map) is `false`, never `true`.
            // Same rule as `value_truthy_expr`.
            (
                smelt_hir::PrimitiveCastOp::ToBool,
                Type::Bool,
                Type::List(_)
                | Type::Tuple(_)
                | Type::Dict(_, _)
                | Type::JsMap(_, _)
                | Type::Set(_)
                | Type::Future(_)
                | Type::Generator { .. }
                | Type::GeneratorResult { .. },
            ) => Ok(RustExpr::path("true")),
            (smelt_hir::PrimitiveCastOp::ToInt, Type::Int, Type::Bool) => {
                Ok(RustExpr::loose(format!("if {operand_expr} {{ 1_i64 }} else {{ 0_i64 }}", operand_expr = operand_expr.delimited())))
            }
            (smelt_hir::PrimitiveCastOp::ToInt, Type::Int, Type::Float) => {
                Ok(RustExpr::loose(format!("({operand_expr} as f64).trunc() as i64", operand_expr = operand_expr.as_cast_operand())))
            }
            (smelt_hir::PrimitiveCastOp::ToInt, Type::Int, Type::String | Type::PyStr) => Ok(RustExpr::atom_on(&operand_expr, format!(
                "{operand_expr}.parse::<i64>().expect(\"int() parse failed\")", operand_expr = operand_expr.tight()
            ))),
            (smelt_hir::PrimitiveCastOp::ToFloat, Type::Float, Type::Bool) => {
                Ok(RustExpr::loose(format!("if {operand_expr} {{ 1.0 }} else {{ 0.0 }}", operand_expr = operand_expr.delimited())))
            }
            (smelt_hir::PrimitiveCastOp::ToFloat, Type::Float, Type::Int) => {
                Ok(RustExpr::atom(format!("({operand_expr} as f64)", operand_expr = operand_expr.as_cast_operand())))
            }
            (smelt_hir::PrimitiveCastOp::ToFloat, Type::Float, Type::String | Type::PyStr) => Ok(RustExpr::atom_on(&operand_expr, format!(
                "{operand_expr}.parse::<f64>().expect(\"float() parse failed\")", operand_expr = operand_expr.tight()
            ))),
            (
                smelt_hir::PrimitiveCastOp::FromCharCodes | smelt_hir::PrimitiveCastOp::FromCodePoints,
                Type::String | Type::PyStr,
                Type::List(_),
            ) => self.primitive_cast_list_expr(op, &operand_expr, operand_ty),
            (smelt_hir::PrimitiveCastOp::ParseFloat, Type::Float, Type::String | Type::PyStr) => Ok(RustExpr::chain(format!(
                "smelt_parse_float(&{operand_expr})", operand_expr = operand_expr.tight()
            ))),
            (
                smelt_hir::PrimitiveCastOp::ToFloat,
                Type::Float,
                Type::Unknown | Type::Union(_) | Type::TypeParam { .. } | Type::Never,
            ) => Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                "match {operand_expr} {{ {smelt_boxed_arm}SmeltUnknown::Number(smelt_value) => smelt_value, SmeltUnknown::Object(smelt_value) => match smelt_value.get(\"{SMELT_DATE}\") {{ Some(SmeltUnknown::Number(smelt_value)) => smelt_value, _ => f64::NAN }}, SmeltUnknown::String(smelt_value) => smelt_js_string_to_number(&smelt_value), SmeltUnknown::Bool(smelt_value) => if smelt_value {{ 1.0 }} else {{ 0.0 }}, {smelt_bigint_arm}SmeltUnknown::Null => 0.0, SmeltUnknown::Undefined | SmeltUnknown::Symbol(_) | SmeltUnknown::Array(_) | SmeltUnknown::Function(_) | SmeltUnknown::Promise(_) => f64::NAN }}", smelt_boxed_arm = self.boxed_primitive_arm(bigint::TagReading::Number), smelt_bigint_arm = self.optional_tag_arms(bigint::TagReading::Number), operand_expr = operand_expr.delimited()
            )))),
            (smelt_hir::PrimitiveCastOp::ToFloat, Type::Float, Type::Class { .. })
                if self.is_erased_class_type(operand_ty) =>
            {
                Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                    "match {operand_expr} {{ {smelt_boxed_arm}SmeltUnknown::Number(smelt_value) => smelt_value, SmeltUnknown::Object(smelt_value) => match smelt_value.get(\"{SMELT_DATE}\") {{ Some(SmeltUnknown::Number(smelt_value)) => smelt_value, _ => f64::NAN }}, SmeltUnknown::String(smelt_value) => smelt_js_string_to_number(&smelt_value), SmeltUnknown::Bool(smelt_value) => if smelt_value {{ 1.0 }} else {{ 0.0 }}, {smelt_bigint_arm}SmeltUnknown::Null => 0.0, SmeltUnknown::Undefined | SmeltUnknown::Symbol(_) | SmeltUnknown::Array(_) | SmeltUnknown::Function(_) | SmeltUnknown::Promise(_) => f64::NAN }}", smelt_boxed_arm = self.boxed_primitive_arm(bigint::TagReading::Number), smelt_bigint_arm = self.optional_tag_arms(bigint::TagReading::Number), operand_expr = operand_expr.delimited()
                ))))
            }
            (smelt_hir::PrimitiveCastOp::ToJsNumber, Type::Float, Type::Bool) => {
                Ok(RustExpr::loose(format!("if {operand_expr} {{ 1.0 }} else {{ 0.0 }}", operand_expr = operand_expr.delimited())))
            }
            (smelt_hir::PrimitiveCastOp::ToJsNumber, Type::Float, Type::Int) => {
                Ok(RustExpr::atom(format!("({operand_expr} as f64)", operand_expr = operand_expr.as_cast_operand())))
            }
            (smelt_hir::PrimitiveCastOp::ToJsNumber, Type::Float, Type::String | Type::PyStr) => {
                Ok(self.js_number_from_string_expr(&operand_expr))
            }
            (
                smelt_hir::PrimitiveCastOp::ToJsNumber,
                Type::Float,
                Type::Unknown | Type::Union(_) | Type::TypeParam { .. } | Type::Never,
            ) => self.js_number_from_unknown_expr(&operand_expr),
            (smelt_hir::PrimitiveCastOp::ToJsNumber, Type::Float, Type::Class { .. })
                if self.is_erased_class_type(operand_ty) =>
            {
                self.js_number_from_unknown_expr(&operand_expr)
            }
            // Python's `str(True)` is `True`; JavaScript's `String(true)` is
            // `true`. A body's language decides.
            (smelt_hir::PrimitiveCastOp::ToString, Type::String | Type::PyStr, Type::Bool)
                if self.absent_spelling() == AbsentSpelling::None =>
            {
                Ok(RustExpr::loose(format!(
                    "if {operand_expr} {{ \"True\".to_owned() }} else {{ \"False\".to_owned() }}", operand_expr = operand_expr.delimited()
                )))
            }
            (smelt_hir::PrimitiveCastOp::ToString, Type::String | Type::PyStr, Type::Bool) => {
                Ok(operand_expr.postfix(".to_string()"))
            }
            // `String(x)` and `x.toString()` on a NUMBER follow JavaScript's
            // own rule, which parts company with Rust's `Display` at both ends
            // of the range (`1e+21`, `1e-7`). An `Int` is still a JavaScript
            // number, and a JS number is an `f64`, so both widths go through
            // the one helper rather than depending on which Smelt inferred.
            // Python's `str(int)` is the exact decimal digits and `str(float)`
            // is `repr(float)` (`12.0`); a body's language decides.
            (smelt_hir::PrimitiveCastOp::ToString, Type::String | Type::PyStr, Type::Int)
                if self.absent_spelling() == AbsentSpelling::None =>
            {
                Ok(operand_expr.postfix(".to_string()"))
            }
            (smelt_hir::PrimitiveCastOp::ToString, Type::String | Type::PyStr, Type::Float)
                if self.absent_spelling() == AbsentSpelling::None =>
            {
                Ok(RustExpr::chain(format!(
                    "{fn_name}({operand_expr})",
                    fn_name = smelt_stdlib::runtime_symbols::number_text::PY_FLOAT_REPR_FN, operand_expr = operand_expr.delimited(),
                )))
            }
            (smelt_hir::PrimitiveCastOp::ToString, Type::String | Type::PyStr, Type::Int) => Ok(RustExpr::chain(format!(
                "{fn_name}({operand_expr} as f64)",
                fn_name = smelt_stdlib::runtime_symbols::number_text::NUMBER_TO_STRING_FN, operand_expr = operand_expr.as_cast_operand(),
            ))),
            (smelt_hir::PrimitiveCastOp::ToString, Type::String | Type::PyStr, Type::Float) => Ok(RustExpr::chain(format!(
                "{fn_name}({operand_expr})",
                fn_name = smelt_stdlib::runtime_symbols::number_text::NUMBER_TO_STRING_FN, operand_expr = operand_expr.delimited(),
            ))),
            // `String(x)` on an absent optional is the language's absent WORD,
            // not the empty string. `unwrap_or_default()` answered `""`, so
            // `String(undefined)` printed nothing where Node prints
            // `undefined`.
            (smelt_hir::PrimitiveCastOp::ToString, Type::String | Type::PyStr, Type::Optional(inner, _))
                if matches!(
                    self.mir.types.get(*inner),
                    Some(Type::Bool | Type::Int | Type::Float | Type::String | Type::PyStr)
                ) =>
            {
                // The PRESENT arm stringifies the inner value the way that type
                // stringifies on its own, so a `number | undefined` holding
                // `1e21` prints what `String(1e21)` does.
                let python = self.absent_spelling() == AbsentSpelling::None;
                let present = match self.mir.types.get(*inner) {
                    Some(Type::Int) if python => "smelt_value.to_string()".to_owned(),
                    Some(Type::Float) if python => format!(
                        "{fn_name}(smelt_value)",
                        fn_name = smelt_stdlib::runtime_symbols::number_text::PY_FLOAT_REPR_FN,
                    ),
                    Some(Type::Int) => format!(
                        "{fn_name}(smelt_value as f64)",
                        fn_name = smelt_stdlib::runtime_symbols::number_text::NUMBER_TO_STRING_FN,
                    ),
                    Some(Type::Float) => format!(
                        "{fn_name}(smelt_value)",
                        fn_name = smelt_stdlib::runtime_symbols::number_text::NUMBER_TO_STRING_FN,
                    ),
                    _ => "smelt_value.to_string()".to_owned(),
                };
                Ok(operand_expr.postfix(format!(
                    ".map_or_else(|| {:?}.to_owned(), |smelt_value| {present})",
                    self.absent_text_of(self.operand_ty(operand)?),
                )))
            }
            (smelt_hir::PrimitiveCastOp::ToString, Type::String | Type::PyStr, _) => {
                self.string_like_operand_expr(operand, "String")
            }
            (_, Type::Bool, _) => Ok(RustExpr::path("false")),
            (_, Type::Int, _) => Ok(RustExpr::path("0_i64")),
            (_, Type::Float, _) => Ok(RustExpr::path("0.0")),
            (_, Type::String, _) => Ok(RustExpr::atom("JsString::new()")),
            (_, Type::PyStr, _) => Ok(RustExpr::atom("String::new()")),
            (_, Type::Unknown | Type::Union(_) | Type::Never, _) => self.erase(operand),
            _ => self.default_value(dest_ty),
        }
    }

    /// Emit JavaScript numeric conversion for a Rust string expression: the
    /// shared `smelt_string_to_number` runtime helper (ECMA-262
    /// `StringToNumber`), the one string-to-number rule every emit site uses.
    fn js_number_from_string_expr(&self, operand_expr: &RustExpr) -> RustExpr {
        string_to_number_call(operand_expr, self.indexes_utf16())
    }

    /// Emit JavaScript numeric conversion for an erased runtime value.
    fn js_number_from_unknown_expr(&self, operand_expr: &RustExpr) -> Result<RustExpr, EmitError> {
        let string_conversion = self.js_number_from_string_expr(&RustExpr::path("smelt_value"));
        Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
            "match {operand_expr} {{ {smelt_boxed_arm}SmeltUnknown::Number(smelt_value) => smelt_value, SmeltUnknown::Object(smelt_value) => match smelt_value.get(\"{SMELT_DATE}\") {{ Some(SmeltUnknown::Number(smelt_value)) => smelt_value, _ => f64::NAN }}, SmeltUnknown::String(smelt_value) => {string_conversion}, SmeltUnknown::Bool(smelt_value) => if smelt_value {{ 1.0 }} else {{ 0.0 }}, {smelt_bigint_arm}SmeltUnknown::Null => 0.0, SmeltUnknown::Undefined | SmeltUnknown::Symbol(_) | SmeltUnknown::Array(_) | SmeltUnknown::Function(_) | SmeltUnknown::Promise(_) => f64::NAN }}", smelt_boxed_arm = self.boxed_primitive_arm(bigint::TagReading::Number), smelt_bigint_arm = self.optional_tag_arms(bigint::TagReading::Number), operand_expr = operand_expr.delimited(), string_conversion = string_conversion.delimited()
        ))))
    }
}

/// The call text that converts the string expression `text` with the
/// JavaScript rule, for an emit site that builds its code with `format!`.
///
/// `js_text` says whether `text` is a JavaScript string (`JsString`) or a Rust
/// `String`/`&str`.
pub(super) fn string_to_number_call(text: &RustExpr, js_text: bool) -> RustExpr {
    use smelt_stdlib::runtime_symbols::number_text::{JS_STRING_TO_NUMBER_FN, STRING_TO_NUMBER_FN};
    let function = if js_text {
        JS_STRING_TO_NUMBER_FN
    } else {
        STRING_TO_NUMBER_FN
    };
    RustExpr::atom(format!("{function}({})", text.borrowed_value().delimited()))
}

impl FunctionEmitter<'_> {
    /// `ToNumber` of `operand` when it may be an object of the program that
    /// converts itself: the runtime asks it for its primitive. `None` for any
    /// other operand, whose type says how it becomes a number.
    pub(super) fn converted_number_expr(
        &self,
        operand: &Operand,
    ) -> Result<Option<RustExpr>, EmitError> {
        if !self.may_convert_itself(self.operand_ty(operand)?) {
            return Ok(None);
        }
        let erased = self.converted_operand_expr(operand)?;
        Ok(Some(RustExpr::chain(self.carrier_format(
            self.carrier()?,
            format_args!("smelt_unknown_to_number(&{})", erased.tight()),
        ))))
    }

    /// The erased value of `operand`, for a conversion that may call a method
    /// of the program. That method may write what `operand` was read from, so a
    /// read that borrows its storage ends before the conversion starts.
    pub(super) fn converted_operand_expr(&self, operand: &Operand) -> Result<RustExpr, EmitError> {
        let erased = self.erase(operand)?;
        let borrows = match operand {
            Operand::Const(_) => false,
            Operand::Copy(place) | Operand::Move(place) => match place {
                Place::Local(local) => self.local_shared_cell(*local)?.is_some(),
                Place::Field { base, .. } | Place::Index { base, .. } => {
                    self.local_shared_cell(*base)?.is_some()
                        || !self.renders_erased(self.local_decl(*base)?.ty)?
                }
                Place::Global { .. } => true,
            },
        };
        if !borrows || !self.may_convert_itself(self.operand_ty(operand)?) {
            return Ok(erased);
        }
        Ok(RustExpr::atom(format!(
            "{{ let smelt_operand = {}; smelt_operand }}",
            erased.delimited()
        )))
    }

    /// Whether a value of `ty` may be an object only the running program knows
    /// the conversion of, in a program where an object converts itself.
    pub(super) fn may_convert_itself(&self, ty: TypeId) -> bool {
        fn may_be_erased_object(emitter: &FunctionEmitter<'_>, ty: TypeId) -> bool {
            match emitter.mir.types.get(emitter.mir.types.stored(ty)) {
                Some(Type::Unknown | Type::TypeParam { .. } | Type::IndexedAccess { .. }) => true,
                Some(Type::Optional(inner, _)) => may_be_erased_object(emitter, *inner),
                Some(Type::Union(arms)) => arms.iter().any(|arm| {
                    matches!(emitter.mir.types.get(*arm), Some(Type::Class { .. }))
                        || may_be_erased_object(emitter, *arm)
                }),
                _ => emitter.is_erased_class_type(ty),
            }
        }
        self.mir.objects_convert_themselves
            && self.indexes_utf16()
            && may_be_erased_object(self, ty)
    }

    /// `Number(value)` of an optional value of type `ty`: each absent layer is
    /// its own number (`null` is `0`, `undefined` is `NaN`), and the present
    /// value converts as its type does. `None` for a type that is not optional,
    /// or whose present value is an object, which converts through its text.
    fn optional_js_number_expr(
        &self,
        value: &RustExpr,
        ty: TypeId,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Some(Type::Optional(inner, _)) = self.mir.types.get(ty) else {
            return Ok(None);
        };
        let absent = self.absent_number_text(ty);
        if self.mir.types.get(*inner) == Some(&Type::Float) {
            return Ok(Some(value.postfix(format!(".unwrap_or({absent})"))));
        }
        let present = RustExpr::path("smelt_value");
        let number = match self.mir.types.get(*inner) {
            Some(Type::Optional(..)) => match self.optional_js_number_expr(&present, *inner)? {
                Some(number) => number,
                None => return Ok(None),
            },
            Some(Type::Int) => RustExpr::opaque("smelt_value as f64"),
            Some(Type::Bool) => RustExpr::loose("if smelt_value { 1.0 } else { 0.0 }"),
            Some(Type::BigInt) => RustExpr::chain("smelt_bigint_to_number(&smelt_value)"),
            Some(Type::String | Type::PyStr) => self.js_number_from_string_expr(&present),
            Some(Type::Unknown | Type::Union(_) | Type::TypeParam { .. } | Type::Never) => {
                let erased = self.erase_concrete_union_expr(&present, *inner)?;
                self.js_number_from_unknown_expr(&erased)?
            }
            _ if self.is_erased_class_type(*inner) => self.js_number_from_unknown_expr(&present)?,
            _ => match self.date_handle_expr(&present, *inner) {
                Some(date) => date.postfix(".get_time()"),
                None => return Ok(None),
            },
        };
        Ok(Some(value.postfix(format!(
            ".map_or({absent}, |smelt_value| {number})",
            number = number.delimited()
        ))))
    }

    /// The JavaScript number an absent optional of type `ty` converts to:
    /// `Number(null)` is `0`, `Number(undefined)` is `NaN`.
    fn absent_number_text(&self, ty: TypeId) -> &'static str {
        match self.optional_absence(ty) {
            smelt_hir::Absence::Null => "0.0",
            smelt_hir::Absence::Undefined => "f64::NAN",
        }
    }
}
