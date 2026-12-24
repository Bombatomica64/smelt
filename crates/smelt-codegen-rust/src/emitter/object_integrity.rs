//! Emission of object integrity levels: `Object.preventExtensions`, `seal`,
//! `freeze`, the `isExtensible`/`isSealed`/`isFrozen` tests, and the guard a
//! property change takes in a crate that sets integrity levels.
//!
//! The level lives in the runtime's identity-keyed table (`SMELT_INTEGRITY`),
//! so every value names its object by the identity its handle carries: a
//! list's `id`, a reference record's cell identity, an erased object's `id`.
//! A value with no object identity (a primitive, `undefined`) answers `None`,
//! which the runtime reads as frozen and sealed, never extensible, and never
//! refused a change. A record class whose level is set or tested is a
//! reference class (`classify::collect_integrity_triggers`), so it has one.

use crate::rust::RustExpr;
use smelt_hir::{IntegrityOp, Type, TypeId};
use smelt_mir::Operand;

use super::call::RenderedCall;
use super::{EmitError, FunctionEmitter};

impl FunctionEmitter<'_> {
    /// The `Option<usize>` identity of the object `text` (of type `ty`)
    /// holds, for the integrity table.
    fn integrity_id_text(&self, text: &RustExpr, ty: TypeId) -> Result<RustExpr, EmitError> {
        Ok(match self.mir.types.get(ty) {
            Some(Type::List(_)) => {
                RustExpr::chain(format!("Some({text}.id())", text = text.tight()))
            }
            Some(Type::Unknown) => RustExpr::chain(format!(
                "smelt_unknown_integrity_id(&{text})",
                text = text.tight()
            )),
            Some(Type::Class { name, .. }) if self.is_reference_class_type(ty) => {
                RustExpr::chain(format!(
                    "Some({})",
                    crate::function_identity::reference_object_id(
                        self.context,
                        *name,
                        &text.tight()
                    )
                ))
            }
            // A typed dictionary of an object literal (`{ n: 1 }` read as a
            // `Record<string, number>`) is a `SmeltRecord` with its own id.
            Some(Type::Dict(key, _)) if self.map_op_uses_smelt_record(ty, *key) => {
                RustExpr::chain(format!("Some({text}.id)", text = text.tight()))
            }
            Some(Type::JsMap(..)) => {
                RustExpr::chain(format!("Some({text}.id)", text = text.tight()))
            }
            Some(Type::Optional(inner, _)) => {
                let inner_id = self.integrity_id_text(&RustExpr::path("smelt_present"), *inner)?;
                RustExpr::chain(format!(
                    "{text}.as_ref().and_then(|smelt_present| {inner_id})",
                    text = text.tight(),
                    inner_id = inner_id.delimited()
                ))
            }
            _ => RustExpr::path("None::<usize>"),
        })
    }

    /// The identity of `operand` for the integrity table.
    fn integrity_id_expr(&self, operand: &Operand) -> Result<RustExpr, EmitError> {
        let text = self.operand_expr(operand)?;
        self.integrity_id_text(&text, self.operand_ty(operand)?)
    }

    /// Whether the object `operand` holds has an own property, and whether it
    /// has a writable one (`(has_properties, has_writable)` as Rust `bool`
    /// texts), for the integrity tests.
    fn integrity_property_facts(&self, operand: &Operand) -> Result<(String, String), EmitError> {
        let ty = self.operand_ty(operand)?;
        let text = self.operand_expr(operand)?;
        Ok(match self.mir.types.get(ty) {
            // An array's own properties that freezing and sealing change are
            // its elements; Node answers `Object.isFrozen(Object
            // .preventExtensions([]))` with `true` though `length` stays
            // writable, and the tests follow Node.
            Some(Type::List(_)) => {
                let has = format!("!{text}.borrow().is_empty()", text = text.tight());
                (has.clone(), has)
            }
            Some(Type::Dict(key, _)) if self.map_op_uses_smelt_record(ty, *key) => {
                let has = format!("{text}.len() > 0", text = text.tight());
                (has.clone(), has)
            }
            Some(Type::Unknown) => {
                let has = format!(
                    "smelt_unknown_has_own_property(&{text})",
                    text = text.tight()
                );
                (has.clone(), has)
            }
            Some(Type::Class { name, .. }) => {
                let has = crate::classes::find_class(self.mir, *name).is_none_or(|class| {
                    self.class_fields(class)
                        .iter()
                        .any(|field| field.visibility.is_own_property())
                });
                (has.to_string(), has.to_string())
            }
            _ => ("true".to_owned(), "true".to_owned()),
        })
    }

    /// `Object.preventExtensions`/`seal`/`freeze` of `object`: raise its level.
    pub(super) fn integrity_set_expr(
        &self,
        object: &Operand,
        op: IntegrityOp,
    ) -> Result<RustExpr, EmitError> {
        let id = self.integrity_id_expr(object)?;
        Ok(RustExpr::chain(format!(
            "smelt_integrity_raise({id}, {code})",
            id = id.delimited(),
            code = op.code()
        )))
    }

    /// `Object.isExtensible`/`isSealed`/`isFrozen` of `object`.
    pub(super) fn integrity_test_expr(
        &self,
        object: &Operand,
        op: IntegrityOp,
    ) -> Result<RustExpr, EmitError> {
        let id = self.integrity_id_expr(object)?;
        let (has_properties, has_writable) = self.integrity_property_facts(object)?;
        Ok(RustExpr::chain(format!(
            "smelt_integrity_test({id}, {code}, {has_properties}, {has_writable})",
            id = id.delimited(),
            code = op.code()
        )))
    }

    /// The guard a property change of `object` takes: `?` propagates the
    /// `TypeError` its integrity level raises. A write at an `index` at or
    /// past a list's length adds an element.
    pub(super) fn integrity_guard_call(
        &self,
        object: &Operand,
        op: IntegrityOp,
        key: &str,
        index: &[Operand],
    ) -> Result<(RenderedCall, TypeId), EmitError> {
        let id = self.integrity_id_expr(object)?;
        let object_ty = self.operand_ty(object)?;
        let (code, key_text) = match (index.first(), self.mir.types.get(object_ty)) {
            (Some(written), Some(Type::List(_))) => {
                let index_text = self.operand_expr(written)?;
                let list = self.operand_expr(object)?;
                (
                    format!(
                        "if ({index_text}) as f64 >= {list}.len() as f64 {{ 1 }} else {{ {code} }}",
                        index_text = index_text.delimited(),
                        list = list.tight(),
                        code = op.code()
                    ),
                    format!(
                        "&smelt_number_to_string(({index_text}) as f64)",
                        index_text = index_text.delimited()
                    ),
                )
            }
            // A write through an erased object adds the property when the
            // object does not have it yet.
            (None, Some(Type::Unknown)) if op == IntegrityOp::Write => {
                let object_text = self.operand_expr(object)?;
                (
                    format!(
                        "match &{object_text} {{ SmeltUnknown::Object(smelt_object) if !smelt_object.contains_key({key:?}) => 1, _ => 0 }}",
                        object_text = object_text.tight()
                    ),
                    format!("{key:?}"),
                )
            }
            _ => (op.code().to_string(), format!("{key:?}")),
        };
        Ok((
            RenderedCall::propagating(RustExpr::atom(format!(
                "smelt_integrity_guard({id}, {code}, {key_text})",
                id = id.delimited()
            ))),
            self.type_id(Type::UNDEFINED)?,
        ))
    }
}
