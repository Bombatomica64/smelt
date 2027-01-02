//! Emission of Python `str` methods with `CPython`'s own rules
//! (`Rvalue::PyStrCall`, see `smelt_hir::PyStrOp`).
//!
//! Each method is one call of the runtime's `py_str.rs` helper of the same
//! name, which works in code points as CPython does. The receiver and every
//! text operand are borrowed; position and count operands are machine
//! integers the frontend already converted (bounds saturated, as CPython
//! clamps them). A method that can raise answers a `Result`, and its call is
//! a fallible call terminator, so the `ValueError`/`TypeError` reaches an
//! enclosing `except`.
//!
//! Behavioural requirement: `CPython` 3.14's results, checked by the parity
//! fixture `python_str_methods`. Type-preservation requirement: a `str` stays
//! `String`, a position or count is a machine `i64` the frontend converts to a
//! Python `int`, and a split is a `SmeltList<String>`.

use super::call::RenderedCall;
use super::*;
use crate::rust::RustExpr;
use smelt_hir::PyStrOp;

impl FunctionEmitter<'_> {
    /// The UTF-8 length of the Python `str` `text`, a `usize`
    /// (`Rvalue::PyStrByteLen`).
    pub(super) fn py_str_byte_len_expr(&self, text: &Operand) -> Result<RustExpr, EmitError> {
        Ok(self.operand_borrow_expr(text)?.postfix(".len()"))
    }

    /// The one-character `String` at the byte offset `byte` of the Python
    /// `str` `text` (`Rvalue::PyStrCharAt`).
    pub(super) fn py_str_char_at_expr(
        &self,
        text: &Operand,
        byte: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let byte_text = self.operand_expr(byte)?;
        Ok(self.operand_borrow_expr(text)?.postfix(format!(
            "[{}..].chars().next().map(String::from).unwrap_or_default()",
            byte_text.delimited()
        )))
    }

    /// Python's `text[start:end]` (`Rvalue::PyStrSlice`); an omitted end is
    /// the largest `i64`, which clamps to the text as `CPython`'s does.
    pub(super) fn py_str_slice_expr(
        &self,
        text: &Operand,
        start: Option<&Operand>,
        end: Option<&Operand>,
    ) -> Result<RustExpr, EmitError> {
        let bound = |given: Option<&Operand>, omitted: &str| -> Result<String, EmitError> {
            given.map_or_else(
                || Ok(omitted.to_owned()),
                |operand| Ok(self.operand_expr(operand)?.delimited().into()),
            )
        };
        Ok(RustExpr::chain(format!(
            "smelt_py_str_slice({}, {}, {})",
            self.operand_borrow_expr(text)?.looked_at().delimited(),
            bound(start, "0")?,
            bound(end, "i64::MAX")?,
        )))
    }

    /// The call of a Python `str` method: a `Result` for one that can raise
    /// (`PyStrOp::can_raise`), the value otherwise.
    pub(super) fn py_str_call_expr(
        &self,
        op: PyStrOp,
        args: &[Operand],
    ) -> Result<RustExpr, EmitError> {
        let arg = |index: usize| {
            args.get(index).ok_or_else(|| {
                EmitError::new(format!("str.{}() is missing operand {index}", op.name()))
            })
        };
        let text = |index: usize| -> Result<String, EmitError> {
            let given = self.operand_borrow_expr(arg(index)?)?;
            // A literal is a `&str` as it is.
            Ok(given
                .string_literal_token()
                .map_or_else(|| given.looked_at().into_string(), str::to_owned))
        };
        let number = |index: usize| -> Result<String, EmitError> {
            Ok(self.operand_expr(arg(index)?)?.delimited().into())
        };
        let call = match op {
            PyStrOp::Title => format!("smelt_py_str_title({})", text(0)?),
            PyStrOp::AsciiEscape => format!("smelt_py_str_ascii_escape({})", text(0)?),
            PyStrOp::Capitalize => format!("smelt_py_str_capitalize({})", text(0)?),
            PyStrOp::CaseFold => format!("caseless::default_case_fold_str({})", text(0)?),
            PyStrOp::SwapCase => format!("smelt_py_str_swapcase({})", text(0)?),
            PyStrOp::ZFill => format!("smelt_py_str_zfill({}, {})", text(0)?, number(1)?),
            PyStrOp::Center | PyStrOp::LJust | PyStrOp::RJust => {
                let side = if op == PyStrOp::LJust {
                    'l'
                } else if op == PyStrOp::RJust {
                    'r'
                } else {
                    'c'
                };
                format!(
                    "smelt_py_str_pad({}, {}, {}, {side:?})",
                    text(0)?,
                    number(1)?,
                    text(2)?
                )
            }
            PyStrOp::StartsWith | PyStrOp::EndsWith => {
                let method = if op == PyStrOp::StartsWith {
                    "starts_with"
                } else {
                    "ends_with"
                };
                let affix = arg(1)?;
                let has = if matches!(
                    self.mir.types.get(self.operand_ty(affix)?),
                    Some(Type::List(_))
                ) {
                    let affixes = list_read_expr(&self.operand_borrow_expr(affix)?);
                    format!(
                        "{}.iter().any(|smelt_affix| smelt_part.{method}(smelt_affix.as_str()))",
                        affixes.tight()
                    )
                } else {
                    format!("smelt_part.{method}({})", text(1)?)
                };
                format!(
                    "smelt_py_str_part({}, {}, {}).is_some_and(|smelt_part| {has})",
                    text(0)?,
                    number(2)?,
                    number(3)?
                )
            }
            PyStrOp::Count => format!(
                "smelt_py_str_count({}, {}, {}, {})",
                text(0)?,
                text(1)?,
                number(2)?,
                number(3)?
            ),
            PyStrOp::Find | PyStrOp::RFind => format!(
                "smelt_py_str_find({}, {}, {}, {}, {})",
                text(0)?,
                text(1)?,
                number(2)?,
                number(3)?,
                op == PyStrOp::RFind
            ),
            PyStrOp::Index | PyStrOp::RIndex => format!(
                "smelt_py_str_index({}, {}, {}, {}, {})",
                text(0)?,
                text(1)?,
                number(2)?,
                number(3)?,
                op == PyStrOp::RIndex
            ),
            PyStrOp::SplitWhitespace | PyStrOp::RSplitWhitespace => format!(
                "SmeltList::from(smelt_py_str_split_whitespace({}, {}, {}))",
                text(0)?,
                number(1)?,
                op == PyStrOp::RSplitWhitespace
            ),
            PyStrOp::Split | PyStrOp::RSplit => format!(
                "smelt_py_str_split({}, {}, {}, {}).map(SmeltList::from)",
                text(0)?,
                text(1)?,
                number(2)?,
                op == PyStrOp::RSplit
            ),
            PyStrOp::Replace => format!(
                "smelt_py_str_replace({}, {}, {}, {})",
                text(0)?,
                text(1)?,
                text(2)?,
                number(3)?
            ),
            PyStrOp::StripChars | PyStrOp::LStripChars | PyStrOp::RStripChars => {
                let side = if op == PyStrOp::LStripChars {
                    'l'
                } else if op == PyStrOp::RStripChars {
                    'r'
                } else {
                    'b'
                };
                format!(
                    "smelt_py_str_strip_chars({}, {}, {side:?})",
                    text(0)?,
                    text(1)?
                )
            }
            PyStrOp::Partition | PyStrOp::RPartition => format!(
                "smelt_py_str_partition({}, {}, {})",
                text(0)?,
                text(1)?,
                op == PyStrOp::RPartition
            ),
            PyStrOp::SplitLines => format!(
                "SmeltList::from(smelt_py_str_splitlines({}, {}))",
                text(0)?,
                number(1)?
            ),
            PyStrOp::ExpandTabs => {
                format!("smelt_py_str_expandtabs({}, {})", text(0)?, number(1)?)
            }
        };
        Ok(RustExpr::chain(call))
    }

    /// A raising Python `str` method as a fallible call, with the type it
    /// answers.
    pub(super) fn py_str_fallible_call(
        &self,
        op: PyStrOp,
        args: &[Operand],
    ) -> Result<(RenderedCall, TypeId), EmitError> {
        let answer = if matches!(op, PyStrOp::Index | PyStrOp::RIndex) {
            self.type_id(Type::Int)?
        } else if matches!(op, PyStrOp::Split | PyStrOp::RSplit) {
            let text = self.type_id(Type::PyStr)?;
            self.type_id(Type::List(text))?
        } else if matches!(op, PyStrOp::Partition | PyStrOp::RPartition) {
            let text = self.type_id(Type::PyStr)?;
            self.type_id(Type::Tuple(vec![text, text, text]))?
        } else {
            self.type_id(Type::PyStr)?
        };
        Ok((
            RenderedCall::propagating(self.py_str_call_expr(op, args)?),
            answer,
        ))
    }

    /// Python's `format(value, spec)` over an `int`, a `float`, a `str` or a
    /// value of no static type:
    /// the runtime's `py_format.rs` helper for the value's type. `spec` is the
    /// Rust `&str` expression of the spec: a literal, or a borrow of the text
    /// a dynamic spec built.
    pub(super) fn py_format_call(
        &self,
        value: &Operand,
        spec: &str,
    ) -> Result<(RenderedCall, TypeId), EmitError> {
        let helper = match self.mir.types.get(self.operand_ty(value)?) {
            Some(Type::PyInt) => format!(
                "smelt_py_format_int({}, {spec})",
                self.py_int_ref_expr(value)?.delimited()
            ),
            Some(Type::Float) => format!(
                "smelt_py_format_float({}, {spec})",
                self.operand_expr(value)?.delimited()
            ),
            Some(Type::PyStr) => format!(
                "smelt_py_format_str({}, {spec})",
                self.operand_borrow_expr(value)?.looked_at().delimited()
            ),
            Some(Type::PyValue) => format!(
                "smelt_py_value_format({}, {spec})",
                self.operand_borrow_expr(value)?.looked_at().delimited()
            ),
            _ => {
                return Err(EmitError::new(
                    "a Python format spec needs an int, a float or a str",
                ));
            }
        };
        Ok((
            RenderedCall::propagating(RustExpr::chain(helper)),
            self.type_id(Type::PyStr)?,
        ))
    }
}
