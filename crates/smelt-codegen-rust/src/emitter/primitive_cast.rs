//! What the casts of [`super::operators`] are written with: strings of code
//! units, a string read as a number, and an object asked for its primitive.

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
    /// The string of the list of numbers `codes` (a `SmeltList<f64>`), as this
    /// body's string type: of code points when `is_points`, else of code units.
    ///
    /// `fromCharCode` takes each number through `ToUint16` (truncate, wrap modulo
    /// 2^16, non-finite is 0) as one UTF-16 code unit. A JavaScript string holds
    /// them as given, lone halves included; a Rust `String` cannot, so it replaces
    /// them. `fromCodePoint` takes each number as one code point; the spec's
    /// `RangeError` for a non-integer or out-of-range value becomes U+FFFD here.
    pub(super) fn string_of_code_list(&self, is_points: bool, codes: &RustExpr) -> RustExpr {
        if is_points {
            let text = RustExpr::atom_on(
                codes,
                format!(
                    "{}.borrow().iter().map(|smelt_code| {{ let smelt_code = *smelt_code; {CODE_POINT_CHAR} }}).collect::<String>()",
                    codes.tight()
                ),
            );
            return if self.indexes_utf16() {
                RustExpr::chain(self.text_from_string(text.delimited()))
            } else {
                text
            };
        }
        RustExpr::atom(format!(
            "{{ let smelt_units: Vec<u16> = {}.borrow().iter().map(|smelt_code| {{ let smelt_code = *smelt_code; if smelt_code.is_finite() {{ smelt_code.trunc().rem_euclid(65536.0) as u16 }} else {{ 0 }} }}).collect(); {} }}",
            codes.tight(),
            if self.indexes_utf16() {
                "JsString::from(smelt_units)"
            } else {
                "String::from_utf16_lossy(&smelt_units)"
            },
        ))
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
    /// `ToNumber` of `operand`, a value that may be an object of the program that
    /// converts itself ([`Self::may_convert_itself`]): the runtime asks it for
    /// its primitive.
    pub(super) fn write_converted_number(&self, operand: &Operand) -> Result<RustExpr, EmitError> {
        let erased = self.converted_operand_expr(operand)?;
        Ok(RustExpr::chain(self.carrier_format(
            self.carrier()?,
            format_args!(
                "smelt_unknown_to_number({})",
                erased.looked_at().delimited()
            ),
        )))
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
}
