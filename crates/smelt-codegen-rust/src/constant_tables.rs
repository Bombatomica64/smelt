//! The module tables that never change, as a type whose lookups are a `match`
//! ([`smelt_mir::constant_tables`]).
//!
//! ```text
//! pub(crate) struct SmeltTable_PRECEDENCE_2;
//! impl SmeltTable_PRECEDENCE_2 {
//!     fn get(self, key: &JsString) -> Option<f64> { .. match key { "||" => 1.0, .. } }
//! }
//! ```
//!
//! It answers the lookups of the container it stands for (`get`, `contains_key`,
//! `contains`) by the same names, so the code that looks a key up is written the same way
//! for both.
#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-visible items are shared with the crate root and the emitter"
)]

use smelt_hir::Type;
use smelt_mir::constant_tables::{ConstantTable, TableKey};
use smelt_mir::{Constant, Mir};

use crate::EmitError;
use crate::emitter::{self, EmitContext, FunctionEmitter};
use crate::rust::CodeWriter;

/// The name of the type that stands for the table `global`.
pub(crate) fn type_name(mir: &Mir, global: u32) -> String {
    let cell = crate::globals::global_static_name(mir, global);
    cell.replacen("SMELT_GLOBAL_", "SmeltTable_", 1)
}

/// Writes the type of every constant table of `mir`.
pub(crate) fn emit(
    mir: &Mir,
    context: &EmitContext,
    writer: &mut CodeWriter,
) -> Result<(), EmitError> {
    for (index, global) in (0_u32..).zip(&mir.globals) {
        if let Some(table) = context.constant_tables().get(index) {
            emit_table(mir, context, writer, index, (global.ty, table))?;
        }
    }
    Ok(())
}

/// Writes the type of one table, a container of type `ty`.
fn emit_table(
    mir: &Mir,
    context: &EmitContext,
    writer: &mut CodeWriter,
    index: u32,
    (ty, table): (smelt_hir::TypeId, &ConstantTable),
) -> Result<(), EmitError> {
    let name = type_name(mir, index);
    let (key_ty, value_ty) = match mir.types.get(ty) {
        Some(Type::Dict(key, value) | Type::JsMap(key, value)) => (*key, Some(*value)),
        Some(Type::Set(key)) => (*key, None),
        _ => return Err(EmitError::new("internal: a constant table is no container")),
    };
    let key = FunctionEmitter::type_text_for_with_context(mir, context, key_ty)?;
    let mut arms = Vec::new();
    for (entry, value) in &table.entries {
        let pattern = match entry {
            TableKey::Text(units) => {
                // The text, for whoever reads the code.
                let text = String::from_utf16_lossy(units);
                let codes: Vec<String> = units.iter().map(ToString::to_string).collect();
                (format!("[{}]", codes.join(", ")), format!(" // {text:?}"))
            }
            TableKey::Whole(number) => (number.to_string(), String::new()),
        };
        arms.push((pattern, value.as_ref()));
    }
    let matched = match table.entries.keys().next() {
        Some(TableKey::Whole(_)) => "*key as i64",
        _ => "SmeltJsText::as_js_str(key).units()",
    };
    let is_whole = matches!(table.entries.keys().next(), Some(TableKey::Whole(_)));
    writer.line("/// The entries of a source constant that nothing changes.");
    writer.line("#[derive(Clone, Copy)]");
    writer.line("#[allow(non_camel_case_types)]");
    writer.line(format!("pub(crate) struct {name};"));
    writer.line("#[allow(dead_code)]");
    writer.line(format!("impl {name} {{"));
    let (signature, missing) = match value_ty {
        Some(entry_ty) => {
            let value = FunctionEmitter::type_text_for_with_context(mir, context, entry_ty)?;
            (format!("get(self, key: &{key}) -> Option<{value}>"), "None")
        }
        None => (format!("contains(self, key: &{key}) -> bool"), "false"),
    };
    writer.line(format!("    pub(crate) fn {signature} {{"));
    if is_whole {
        writer.line(format!(
            "        if key.fract() != 0.0 {{ return {missing}; }}"
        ));
    }
    writer.line(format!("        match {matched} {{"));
    for ((pattern, comment), value) in arms {
        let answer = match value {
            Some(constant) => format!("Some({})", value_text(constant, context)?),
            None => "true".to_owned(),
        };
        writer.line(format!("            {pattern} => {answer},{comment}"));
    }
    writer.line(format!("            _ => {missing},"));
    writer.line("        }");
    writer.line("    }");
    if value_ty.is_some() {
        writer.line(format!(
            "    pub(crate) fn contains_key(self, key: &{key}) -> bool {{ self.get(key).is_some() }}"
        ));
    }
    writer.line("}");
    Ok(())
}

/// The value of an entry, owned.
fn value_text(value: &Constant, context: &EmitContext) -> Result<String, EmitError> {
    Ok(emitter::literals::constant_expr(value, true, context)?
        .delimited()
        .to_owned())
}
