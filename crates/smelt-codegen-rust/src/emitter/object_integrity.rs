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
use smelt_hir::{IntegrityOp, PropertyChange, PropertyLookup, Type, TypeId};
use smelt_mir::Operand;

use super::call::RenderedCall;
use super::operators::identity::Identity;
use super::{EmitError, FunctionEmitter};
use crate::runtime_demand::Need;

impl FunctionEmitter<'_> {
    /// The `Option<usize>` identity of the object `text` (of type `ty`)
    /// holds, for the integrity table: the id it has once erased.
    fn integrity_id_text(&self, text: &RustExpr, ty: TypeId) -> Result<RustExpr, EmitError> {
        let some = |id: &RustExpr| RustExpr::chain(format!("Some({})", id.delimited()));
        if self.renders_erased(ty)? {
            return Ok(RustExpr::chain(format!(
                "smelt_unknown_integrity_id(&{text})",
                text = text.tight()
            )));
        }
        if let Some(Type::Optional(inner, _)) = self.mir.types.get(ty) {
            let inner_id = self.integrity_id_text(&RustExpr::path("smelt_present"), *inner)?;
            return Ok(text.postfix(format!(
                ".as_ref().and_then(|smelt_present| {})",
                inner_id.delimited()
            )));
        }
        if let Some(&Type::Class { name, .. }) = self.mir.types.get(ty)
            && self.is_reference_class_type(ty)
        {
            let id =
                crate::function_identity::reference_object_id(self.context, name, &text.tight());
            return Ok(some(&RustExpr::atom(id)));
        }
        Ok(match self.identity(ty) {
            Some(identity @ (Identity::ObjectId | Identity::IdField)) => {
                some(&self.write_identity(&identity, text)?)
            }
            _ if self.is_undecided_type(ty) => {
                RustExpr::atom(text.postfix(".smelt_integrity_id()").into_string())
            }
            _ if self.is_reference_type(ty) => RustExpr::chain(format!(
                "smelt_unknown_integrity_id(&{})",
                self.erase_rendered(&text.cloned_value(), ty)?.tight()
            )),
            _ => RustExpr::path("None::<usize>"),
        })
    }

    /// The method of a union's enum, of `members`, that answers the identity of the object
    /// its value holds, for the integrity table; empty where no object has a level.
    pub(super) fn union_integrity_id_method(
        &self,
        members: &[TypeId],
    ) -> Result<String, EmitError> {
        if !self.context.demand().has(Need::ObjectIntegrity) {
            return Ok(String::new());
        }
        let value = RustExpr::path("value");
        let mut arms = String::new();
        for (index, member) in members.iter().enumerate() {
            let id = match self.mir.types.get(*member) {
                Some(Type::String | Type::Float | Type::Int | Type::Bool | Type::None(_)) => {
                    arms.push_str(&format!("            Self::M{index}(_) => None,\n"));
                    continue;
                }
                Some(
                    Type::List(_)
                    | Type::Dict(..)
                    | Type::Class { .. }
                    | Type::Optional(..)
                    | Type::Union(_)
                    | Type::TypeParam { .. },
                ) => self.integrity_id_text(&value, *member)?,
                _ => RustExpr::chain(format!(
                    "smelt_unknown_integrity_id(&{})",
                    self.erase_rendered(&value.cloned_value(), *member)?.tight()
                )),
            };
            arms.push_str(&format!(
                "            Self::M{index}(value) => {},\n",
                id.delimited()
            ));
        }
        Ok(format!(
            "    fn smelt_integrity_id(&self) -> Option<usize> {{\n        match self {{\n{arms}        }}\n    }}\n"
        ))
    }

    /// Whether only the value says what a value of type `ty` is: one of a union, or of
    /// a type parameter.
    fn is_undecided_type(&self, ty: TypeId) -> bool {
        matches!(
            self.mir.types.get(ty),
            Some(Type::Union(_) | Type::TypeParam { .. })
        )
    }

    /// The identity of `operand` for the integrity table.
    fn integrity_id_expr(&self, operand: &Operand) -> Result<RustExpr, EmitError> {
        let text = self.operand_expr(operand)?;
        self.integrity_id_text(&text, self.operand_ty(operand)?)
    }

    /// `operand` erased, when only the value says what object it is, or when the object
    /// is a typed array, whose elements no level protects.
    fn integrity_erased_text(&self, operand: &Operand) -> Result<Option<RustExpr>, EmitError> {
        let ty = self.operand_ty(operand)?;
        if self.renders_erased(ty)? {
            return Ok(Some(self.operand_borrow_expr(operand)?));
        }
        let asks_the_value = self.is_undecided_type(ty)
            || self.is_typed_array_view_class_type(ty)?
            || matches!(
                self.mir.types.get(ty),
                Some(Type::Optional(..) | Type::Function(_))
            );
        asks_the_value.then(|| self.erase(operand)).transpose()
    }

    /// Whether the object `operand` holds has an own property, and whether it
    /// has a writable one (`(has_properties, has_writable)` as Rust `bool`
    /// texts), for the integrity tests.
    fn integrity_property_facts(&self, operand: &Operand) -> Result<(String, String), EmitError> {
        let ty = self.operand_ty(operand)?;
        let text = self.operand_expr(operand)?;
        Ok(match self.mir.types.get(ty) {
            // The entries of a map or a set, and the time of a date, are no properties.
            Some(Type::JsMap(..) | Type::Set(_)) => ("false".to_owned(), "false".to_owned()),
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
            Some(Type::Class { name, .. }) if self.stdlib_class_of_symbol(*name)?.is_some() => {
                ("false".to_owned(), "false".to_owned())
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
        if let Some(erased) = self.integrity_erased_text(object)? {
            return Ok(RustExpr::chain(format!(
                "smelt_unknown_integrity_raise(&{}, {})",
                erased.tight(),
                op.code()
            )));
        }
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
        // What was defined of each property counts too, and the runtime knows it.
        let erased = match self.integrity_erased_text(object)? {
            None if self.context.demand().has(Need::DefineProperties) => Some(self.erase(object)?),
            erased => erased,
        };
        if let Some(erased) = erased {
            return Ok(RustExpr::chain(format!(
                "smelt_unknown_integrity_test(&{}, {})",
                erased.tight(),
                op.code()
            )));
        }
        let id = self.integrity_id_expr(object)?;
        let (has_properties, has_writable) = self.integrity_property_facts(object)?;
        Ok(RustExpr::chain(format!(
            "smelt_integrity_test({id}, {code}, {has_properties}, {has_writable})",
            id = id.delimited(),
            code = op.code()
        )))
    }

    /// The guard a property change of `object` takes: `?` propagates the
    /// `TypeError` its integrity level raises. What the change is to an object that has
    /// a level, and what the error says, is asked only of one that has.
    pub(super) fn integrity_guard_call(
        &self,
        object: &Operand,
        change: PropertyChange,
        args: &[Operand],
    ) -> Result<(RenderedCall, TypeId), EmitError> {
        let ty = self.operand_ty(object)?;
        let held = self.operand_borrow_expr(object)?;
        let refusal = if matches!(self.mir.types.get(ty), Some(Type::List(_))) {
            format!(
                "smelt_refused_list_change(smelt_level, {}.len(), {})",
                held.tight(),
                self.list_change_text(change, args)?
            )
        } else {
            self.refused_property_text((object, ty), change, args)?
        };
        let guard = format!(
            "smelt_integrity_guard({id}, |smelt_level| {refusal})",
            id = self.integrity_id_text(&held, ty)?.delimited(),
        );
        Ok((
            RenderedCall::propagating(RustExpr::atom(guard)),
            self.type_id(Type::UNDEFINED)?,
        ))
    }

    /// The `SmeltListChange` that `change` with `args` is.
    fn list_change_text(
        &self,
        change: PropertyChange,
        args: &[Operand],
    ) -> Result<String, EmitError> {
        let numbers = args
            .iter()
            .filter(|arg| !self.is_list_operand(arg))
            .map(|arg| {
                let number = self.operand_expr(arg)?;
                Ok(
                    if self.mir.types.get(self.operand_ty(arg)?) == Some(&Type::Float) {
                        number.into_string()
                    } else {
                        format!("{} as f64", number.as_cast_operand())
                    },
                )
            })
            .collect::<Result<Vec<_>, EmitError>>()?
            .join(", ");
        let added = |count: usize| -> Result<String, EmitError> {
            let mut text = count.to_string();
            for list in args.iter().filter(|arg| self.is_list_operand(arg)) {
                text.push_str(&format!(
                    " + {}.len()",
                    self.operand_borrow_expr(list)?.tight()
                ));
            }
            Ok(text)
        };
        let named = match change {
            PropertyChange::Write => format!("Write({numbers})"),
            PropertyChange::Delete => format!("Delete({numbers})"),
            PropertyChange::Push(count) => format!("Push({})", added(count)?),
            PropertyChange::Unshift(count) => format!("Unshift({})", added(count)?),
            PropertyChange::Pop => "Pop".to_owned(),
            PropertyChange::Shift => "Shift".to_owned(),
            PropertyChange::Splice(count) => format!("Splice({numbers}, {})", added(count)?),
            PropertyChange::Reorder => "Reorder".to_owned(),
            PropertyChange::Fill => format!("Fill({numbers})"),
            PropertyChange::CopyWithin => format!("CopyWithin({numbers})"),
            PropertyChange::Resize => format!("Resize({numbers})"),
            PropertyChange::Define | PropertyChange::Redefine | _ => {
                return Err(EmitError::new("a list has no such change"));
            }
        };
        Ok(format!("SmeltListChange::{named}"))
    }

    /// Whether `operand` is a list.
    fn is_list_operand(&self, operand: &Operand) -> bool {
        self.operand_ty(operand)
            .is_ok_and(|ty| matches!(self.mir.types.get(ty), Some(Type::List(_))))
    }

    /// The message when an object that is no list refuses a write or a delete of the
    /// property `args` names. Whether it has the property is known of a dictionary and
    /// of a property a class declares; any other object is asked once it is erased.
    fn refused_property_text(
        &self,
        (object, ty): (&Operand, TypeId),
        change: PropertyChange,
        args: &[Operand],
    ) -> Result<String, EmitError> {
        let [key] = args else {
            return Err(EmitError::new("a change of a property names one key"));
        };
        let (code, lacking) = if change == PropertyChange::Delete {
            (2_u8, 3_u8)
        } else {
            (0, 1)
        };
        let key_text = self.changed_key_text(key)?;
        if matches!(change, PropertyChange::Define | PropertyChange::Redefine) {
            let definition = if change == PropertyChange::Define {
                4_u8
            } else {
                5
            };
            return Ok(format!(
                "smelt_refused_change(smelt_level, {definition}, {key_text}, \"\")"
            ));
        }
        let name = self.operand_string_literal(key);
        let typed = match self.mir.types.get(ty) {
            Some(Type::Dict(..)) => true,
            Some(Type::Class { .. }) => name.is_some() && !self.renders_erased(ty)?,
            _ => false,
        };
        if !typed {
            let erased = if self.renders_erased(ty)? {
                self.operand_borrow_expr(object)?
            } else {
                self.erase(object)?
            };
            return Ok(format!(
                "smelt_unknown_refused_change(smelt_level, &{}, {code}, {key_text})",
                erased.tight()
            ));
        }
        let made = if let Some(Type::Class { name: owner, .. }) = self.mir.types.get(ty)
            && let Some(field) = &name
            && crate::classes::find_class(self.mir, *owner).is_some_and(|class| {
                crate::class_proto::setter_of(self.mir, class, field).is_some()
            }) {
            // The setter takes the value.
            "3".to_owned()
        } else {
            let has = self.dict_contains_key_expr(object, key, PropertyLookup::Own)?;
            match &*has.tight() {
                "true" => code.to_string(),
                "false" => lacking.to_string(),
                test => format!("if {test} {{ {code} }} else {{ {lacking} }}"),
            }
        };
        let holder = self.integrity_holder_text(&self.operand_borrow_expr(object)?, ty)?;
        Ok(format!(
            "smelt_refused_change(smelt_level, {made}, {key_text}, {holder})"
        ))
    }

    /// The statements that refuse to copy the property `smelt_key` to `target`, a
    /// dictionary of type `ty` that may be frozen; `None` where none ever is. `target`
    /// may borrow the cell a closure captured, so each statement reads it once.
    pub(super) fn refused_copy_text(
        &self,
        target: &str,
        ty: TypeId,
    ) -> Result<Option<String>, EmitError> {
        let Some(Type::Dict(key, _)) = self.mir.types.get(ty) else {
            return Ok(None);
        };
        if !self.context.demand().has(Need::ObjectIntegrity)
            || !self.map_op_uses_smelt_record(ty, *key)
        {
            return Ok(None);
        }
        let key_text = self.property_key_to_string_expr(&RustExpr::path("smelt_key"), *key)?;
        let text = if self.indexes_utf16() {
            format!("&{}.to_string_lossy()", key_text.tight())
        } else {
            format!("&{}", key_text.tight())
        };
        Ok(Some(format!(
            "let smelt_held_id = {target}.id; if let Err(smelt_refused) = smelt_integrity_guard(Some(smelt_held_id), |smelt_level| smelt_refused_change(smelt_level, if {target}.contains_key(&smelt_key) {{ 0 }} else {{ 1 }}, {text}, \"#<Object>\")) {{ smelt_panic_throw(smelt_refused); }}"
        )))
    }

    /// The `&str` of a changed key.
    fn changed_key_text(&self, key: &Operand) -> Result<String, EmitError> {
        if let Some(name) = self.operand_string_literal(key) {
            return Ok(format!("{name:?}"));
        }
        let text =
            self.property_key_to_string_expr(&self.operand_expr(key)?, self.operand_ty(key)?)?;
        Ok(if self.indexes_utf16() {
            format!("&{}.to_string_lossy()", text.tight())
        } else {
            format!("&{}", text.tight())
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
