//! Large list, set and dictionary literals of constants.
//!
//! Written one entry after the other, each text of a literal is a piece of code of its
//! own, and `rustc` needs time that grows with the square of their number: 35 seconds for
//! a dictionary of 1,000 texts. So a literal with many entries is an array of plain data
//! and one loop over it:
//!
//! ```text
//! SmeltRecord::from_iter({
//!     static SMELT_ENTRIES: [(&str, f64); 300] = [("amp", 38.0), ("lt", 60.0), ..];
//!     thread_local! { static SMELT_BUILT: OnceCell<&'static [(JsString, f64)]> = .. }
//!     SMELT_BUILT.with(|..| ..).iter().cloned()
//! })
//! ```
//!
//! A JavaScript text is built once and shared by every evaluation, as the text of a
//! single literal is (`smelt_text!`). A Python text is a `String`, which every evaluation
//! copies anyway, so those and the numbers come straight from the array.

use super::*;
use crate::rust::RustExpr;

/// The most entries a literal has while it is written entry by entry. Up to here the two
/// forms take `rustc` the same time, and the entries are easier to read in their place.
const MOST_WRITTEN_OUT: usize = 16;

/// How one part of every entry (the items, the keys or the values) is stored in the array.
struct Column {
    /// The type in the array.
    stored: String,
    /// The part of each entry, as the array spells it.
    cells: Vec<String>,
    /// What is written before and after a stored part to make the value of it; `None` when
    /// the stored part is the value.
    made_by: Option<(&'static str, &'static str)>,
    /// Whether the value is a text that every evaluation shares.
    is_shared: bool,
}

impl FunctionEmitter<'_> {
    /// An iterator over the values of a literal with the given `entries`, whose parts have
    /// the types `slots`: the items of a list or a set, the keys and values of a
    /// dictionary. `None` for a literal that is written entry by entry: one with few
    /// entries, or with one that is more than a text, a number or a boolean.
    pub(super) fn constant_entries<const PARTS: usize>(
        &self,
        entries: &[[&Operand; PARTS]],
        slots: [TypeId; PARTS],
    ) -> Result<Option<RustExpr>, EmitError> {
        if entries.len() <= MOST_WRITTEN_OUT {
            return Ok(None);
        }
        let mut columns = Vec::with_capacity(PARTS);
        for (part, slot) in slots.into_iter().enumerate() {
            let operands = entries.iter().filter_map(|entry| entry.get(part).copied());
            let Some(column) = self.constant_column(operands, slot)? else {
                return Ok(None);
            };
            columns.push(column);
        }
        let rows = (0..entries.len())
            .map(|row| {
                together(
                    columns
                        .iter()
                        .filter_map(|column| column.cells.get(row).cloned()),
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        let stored = together(columns.iter().map(|column| column.stored.clone()));
        let array = format!(
            "static SMELT_ENTRIES: [{stored}; {}] = [{rows}];",
            entries.len()
        );
        if columns.iter().all(|column| column.made_by.is_none()) {
            return Ok(Some(RustExpr::atom(format!(
                "{{ {array} SMELT_ENTRIES.iter().copied() }}"
            ))));
        }
        let names = || (0..PARTS).map(|part| format!("smelt_part_{part}"));
        let values = together(names().zip(&columns).map(|(name, column)| {
            column.made_by.map_or_else(
                || name.clone(),
                |(open, close)| format!("{open}{name}{close}"),
            )
        }));
        let made = format!(
            "SMELT_ENTRIES.iter().map(|&{}| {values})",
            together(names())
        );
        if !columns.iter().any(|column| column.is_shared) {
            return Ok(Some(RustExpr::atom(format!("{{ {array} {made} }}"))));
        }
        let mut types = Vec::with_capacity(PARTS);
        for slot in slots {
            types.push(self.rendered_type(slot)?.to_string());
        }
        // Never freed, like the text of a single literal: a destructor that runs when the
        // thread ends can still evaluate this one.
        Ok(Some(RustExpr::atom(format!(
            "{{ {array} thread_local! {{ static SMELT_BUILT: ::std::cell::OnceCell<&'static [{}]> = const {{ ::std::cell::OnceCell::new() }}; }} \
             SMELT_BUILT.with(|smelt_built| *smelt_built.get_or_init(|| {made}.collect::<Vec<_>>().leak())).iter().cloned() }}",
            together(types)
        ))))
    }

    /// The array column of `operands`, all of them values of type `slot`. `None` unless
    /// each is a constant of exactly that type and the type is plain data or a text.
    fn constant_column<'operand>(
        &self,
        operands: impl Iterator<Item = &'operand Operand>,
        slot: TypeId,
    ) -> Result<Option<Column>, EmitError> {
        let mut constants = Vec::new();
        for operand in operands {
            let Operand::Const(constant) = operand else {
                return Ok(None);
            };
            if self.operand_ty(operand)? != slot {
                return Ok(None);
            }
            constants.push(constant);
        }
        match self.mir.types.get(slot) {
            Some(ty) if ty.is_text() => Ok(self.text_column(&constants)),
            Some(Type::PyInt) => Ok(small_int_column(&constants)),
            Some(Type::Float | Type::Int | Type::Bool | Type::Variants(_)) => {
                let mut cells = Vec::with_capacity(constants.len());
                for constant in constants {
                    let text = constant_expr(constant, self.indexes_utf16(), self.context)?;
                    cells.push(text.delimited().to_owned());
                }
                Ok(Some(Column {
                    stored: self.rendered_type(slot)?.to_string(),
                    cells,
                    made_by: None,
                    is_shared: false,
                }))
            }
            _ => Ok(None),
        }
    }

    /// The column of `texts`. A JavaScript text with a lone surrogate is no Rust text, so
    /// a column that has one holds the `SmeltLiteral`s of the runtime.
    fn text_column(&self, texts: &[&Constant]) -> Option<Column> {
        let has_units = texts
            .iter()
            .any(|text| matches!(text, Constant::StringUnits(_)));
        let cells = texts
            .iter()
            .map(|text| {
                if let Constant::String(value) = text {
                    return Some(if has_units {
                        format!("SmeltLiteral::Text({value:?})")
                    } else {
                        format!("{value:?}")
                    });
                }
                let Constant::StringUnits(units) = text else {
                    return None;
                };
                let listed: Vec<_> = units.iter().map(|unit| format!("0x{unit:04X}")).collect();
                Some(format!("SmeltLiteral::Units(&[{}])", listed.join(", ")))
            })
            .collect::<Option<Vec<_>>>()?;
        let is_shared = self.indexes_utf16();
        let (stored, made_by) = match (is_shared, has_units) {
            (true, false) => ("&str", ("JsString::from(", ")")),
            (true, true) => ("SmeltLiteral", ("smelt_new_literal_text(", ").clone()")),
            (false, false) => ("&str", ("", ".to_owned()")),
            (false, true) => return None,
        };
        Some(Column {
            stored: stored.to_owned(),
            cells,
            made_by: Some(made_by),
            is_shared,
        })
    }
}

/// The column of Python integers, `None` when one of them does not fit an `i64`.
fn small_int_column(numbers: &[&Constant]) -> Option<Column> {
    let cells = numbers
        .iter()
        .map(|number| {
            let Constant::PyInt(digits) = number else {
                return None;
            };
            digits.parse::<i64>().ok().map(|small| small.to_string())
        })
        .collect::<Option<Vec<_>>>()?;
    Some(Column {
        stored: "i64".to_owned(),
        cells,
        made_by: Some(("SmeltPyInt::Small(", ")")),
        is_shared: false,
    })
}

/// The parts of one entry: the only one as it is, two as a pair.
fn together(written: impl IntoIterator<Item = String>) -> String {
    let parts: Vec<_> = written.into_iter().collect();
    match parts.as_slice() {
        [only] => only.clone(),
        _ => format!("({})", parts.join(", ")),
    }
}
