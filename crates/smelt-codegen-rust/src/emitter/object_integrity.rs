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
use crate::structural_views::instance_of::class_name_text;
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
    /// `TypeError` its integrity level raises. An erased object is asked at run time
    /// what the change is and what the error calls it.
    pub(super) fn integrity_guard_call(
        &self,
        object: &Operand,
        op: IntegrityOp,
        key: &str,
        index: &[Operand],
    ) -> Result<(RenderedCall, TypeId), EmitError> {
        let object_ty = self.operand_ty(object)?;
        let computed = index.first();
        let key_text = match computed {
            Some(key_value) => self.changed_key_text(key_value)?,
            None => format!("{key:?}"),
        };
        let guard = if self.mir.types.get(object_ty) == Some(&Type::Unknown) {
            let target = self.operand_expr(object)?.borrowed_value();
            format!(
                "smelt_unknown_integrity_guard({}, {}, {key_text})",
                target.delimited(),
                op.code()
            )
        } else {
            let held = self.operand_expr(object)?;
            format!(
                "smelt_integrity_guard({id}, {change}, {key_text}, {holder})",
                id = self.integrity_id_text(&held, object_ty)?.delimited(),
                change = self.property_change_text((&held, object_ty), op, key, computed)?,
                holder = self.integrity_holder_text(&held, object_ty)?
            )
        };
        Ok((
            RenderedCall::propagating(RustExpr::atom(guard)),
            self.type_id(Type::UNDEFINED)?,
        ))
    }

    /// The `&str` of a computed key.
    fn changed_key_text(&self, index: &Operand) -> Result<String, EmitError> {
        let index_ty = self.operand_ty(index)?;
        let key = self.property_key_to_string_expr(&self.operand_expr(index)?, index_ty)?;
        Ok(if self.indexes_utf16() {
            format!("&{}.to_string_lossy()", key.tight())
        } else {
            format!("&{}", key.tight())
        })
    }

    /// The code of the change `op` makes to a typed object: adding instead of writing
    /// where a list or a dictionary has no such element yet, and none (3) where a
    /// dictionary has nothing to delete or a class's setter takes the value.
    fn property_change_text(
        &self,
        (object, ty): (&RustExpr, TypeId),
        op: IntegrityOp,
        key: &str,
        computed: Option<&Operand>,
    ) -> Result<String, EmitError> {
        let code = op.code();
        let lacking = if op == IntegrityOp::Delete { 3_u8 } else { 1 };
        let held = object.tight();
        Ok(match (self.mir.types.get(ty), computed) {
            (Some(Type::List(_)), Some(index)) => format!(
                "if ({index}) as f64 >= {held}.len() as f64 {{ {lacking} }} else {{ {code} }}",
                index = self.operand_expr(index)?.delimited()
            ),
            (Some(Type::Dict(key_ty, _)), _)
                if self.map_op_uses_smelt_record(ty, *key_ty)
                    && self.mir.types.get(*key_ty) == Some(&Type::String) =>
            {
                let key_value = match computed {
                    Some(index) => self
                        .property_key_to_string_expr(
                            &self.operand_expr(index)?,
                            self.operand_ty(index)?,
                        )?
                        .tight()
                        .into_owned(),
                    None => format!("JsString::from({key:?})"),
                };
                format!("if {held}.contains_key(&{key_value}) {{ {code} }} else {{ {lacking} }}")
            }
            (Some(Type::Class { name, .. }), None)
                if op == IntegrityOp::Write
                    && crate::classes::find_class(self.mir, *name).is_some_and(|class| {
                        crate::class_proto::setter_of(self.mir, class, key).is_some()
                    }) =>
            {
                "3".to_owned()
            }
            _ => code.to_string(),
        })
    }

    /// The `&str` JavaScript's error calls an object of type `ty` by.
    fn integrity_holder_text(&self, held: &RustExpr, ty: TypeId) -> Result<String, EmitError> {
        let text = held.tight();
        Ok(match self.mir.types.get(ty) {
            Some(Type::List(_)) => "\"[object Array]\"".to_owned(),
            Some(&Type::Class { name, .. }) if self.context.is_polymorphic_class(name) => format!(
                "&format!(\"#<{{}}>\", {})",
                Self::polymorphic_class_name_expr(&text)
            ),
            Some(&Type::Class { name, .. }) if self.mir.has_class(name) => {
                format!("{:?}", format!("#<{}>", self.symbol_source_name(name)?))
            }
            Some(&Type::Class { name, .. }) => {
                class_name_text(self.mir, self.context, (&text, name))?.map_or_else(
                    || "\"#<Object>\"".to_owned(),
                    |class| format!("&format!(\"#<{{}}>\", {class})"),
                )
            }
            _ => "\"#<Object>\"".to_owned(),
        })
    }
}
