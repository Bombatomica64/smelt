//! A write at a computed key of an object whose class has accessors.
//!
//! ```ts
//! class Box { n = 1; set twice(v: number) { this.n = v / 2; } }
//! function put(box: Box, key: "n" | "twice", v: number) { box[key] = v; }
//! ```
//!
//! A setter is a function of the class, not a slot of the object, so the key is compared
//! with the name of each before the write, and the write of one that matches is the
//! write `box.twice = v`. One with only a getter refuses the write: that throws here,
//! where a `try` around it has its handler. What is left names a field.

use std::collections::HashMap;

use smelt_hir::type_normalize::peel_optional;
use smelt_hir::{
    AbsentMessage, BinOp, Crate, ExprKind, FileId, Item, Language, Span, Symbol, Type,
    TypeArguments, TypeId,
};

use super::context::language_of;
use super::{LowerError, LoweringCtx};
use crate::{BlockId, Callee, Constant, Operand, Place, Rvalue, Statement, Terminator};

/// Whether `krate` may write a property with only a getter at a computed key: a class
/// has one, in JavaScript, and an object of a class is indexed.
pub(super) fn has_getter_alone(krate: &Crate, languages: &HashMap<FileId, Language>) -> bool {
    let is_indexed = krate.bodies.iter().any(|body| {
        body.exprs.iter().any(|expr| {
            let ExprKind::Index { receiver, .. } = expr.kind else {
                return false;
            };
            let object = usize::try_from(receiver.0)
                .ok()
                .and_then(|at| body.exprs.get(at));
            let held = object.and_then(|own| krate.types.get(own.ty));
            matches!(held, Some(Type::Class { .. }))
        })
    });
    is_indexed
        && krate.items.iter().any(|item| {
            let Item::Class(class) = item else {
                return false;
            };
            let mut own = class.descriptors.iter();
            language_of(languages, class.span) != Language::Python
                && own.any(|found| !found.is_static && found.setter.is_none())
        })
}

impl LoweringCtx<'_> {
    /// Runs the setter of the object of `place` that its key names, with `value`, or
    /// throws where the property has only a getter. The cursor is left where the key names
    /// no accessor. Answers the block to go on in after either, or `None` when no accessor
    /// can be meant.
    pub(super) fn store_by_accessor(
        &mut self,
        place: &Place,
        value: &Rvalue,
        span: Span,
    ) -> Result<Option<BlockId>, LowerError> {
        let (Place::Index { base, index, .. }, Rvalue::Use(given)) = (place, value) else {
            return Ok(None);
        };
        let object = self.mir_local(*base)?.ty;
        let key = self.held_type(index)?;
        let (Some(&Type::Class { name, .. }), Some(Type::String)) = (
            self.krate.types.get(object),
            key.and_then(|ty| self.krate.types.get(ty)),
        ) else {
            return Ok(None);
        };
        if self.source_language(span) == Language::Python {
            return Ok(None);
        }
        let held = self.held_type(given)?;
        let accessors: Vec<_> = self
            .accessors_of(name)
            .into_iter()
            .filter_map(|(field, text)| {
                let Some((item, setter)) = self.setter_of_class(name, field) else {
                    // A subclass may have a field of that name.
                    let refuses = self.getter_of_class(name, field).is_some();
                    return refuses.then_some((field, text, None));
                };
                let takes = setter.params.last()?.ty;
                let fits = held.is_none_or(|ty| self.may_hold(takes, ty));
                let id = self.item_functions.get(&item).copied()?;
                fits.then_some((field, text, Some((id, setter.return_ty))))
            })
            .collect();
        if accessors.is_empty() {
            return Ok(None);
        }
        let after = self.function.push_block(span);
        for (field, text, setter) in accessors {
            let named = Rvalue::Binary {
                op: BinOp::JsStrictEq,
                lhs: (**index).clone(),
                rhs: Operand::Const(Constant::String(text.clone())),
            };
            let cond = self.assign_temp(self.loop_bool_ty, span, named)?;
            let then_block = self.function.push_block(span);
            let else_block = self.function.push_block(span);
            self.terminate(Terminator::Switch {
                cond,
                then_block,
                else_block,
            })?;
            self.switch_to(then_block);
            match (setter, self.current_exception_handler()) {
                (None, _) => {
                    self.refuse_write(name, &text, span)?;
                    self.terminate(Terminator::Goto(after))?;
                }
                // Inside a `try` the setter is a call that can throw into its handler.
                (Some((function, returned)), Some(unwind)) => {
                    let dest = self.push_temp(returned, span);
                    self.terminate(Terminator::Call {
                        callee: Callee::Static(function, TypeArguments::SYNTHESIZED_USE),
                        args: vec![Operand::Copy(Place::Local(*base)), given.clone()],
                        dest,
                        target: after,
                        unwind: Some(unwind),
                    })?;
                }
                (Some(_), None) => {
                    self.block_mut()?.statements.push(Statement::AssignPlace {
                        place: Place::Field { base: *base, field },
                        value: value.clone(),
                    });
                    self.terminate(Terminator::Goto(after))?;
                }
            }
            self.switch_to(else_block);
        }
        Ok(Some(after))
    }

    /// Throws the `TypeError` of a write of `property` of a `class`, which has only a
    /// getter.
    fn refuse_write(
        &mut self,
        class: Symbol,
        property: &str,
        span: Span,
    ) -> Result<(), LowerError> {
        let spelled = self.krate.names.get(class);
        let owner = spelled.or_else(|| self.krate.symbols.get(class));
        let message = format!(
            "Cannot set property {property} of #<{}> which has only a getter",
            owner.unwrap_or_default()
        );
        // The value that is not there is what throws.
        let Some(nothing) = self.refused_ty else {
            return Err(self.error("a getter without a setter was not counted", Some(span)));
        };
        let absent = Rvalue::Use(Operand::Const(Constant::Undefined));
        let value = self.assign_temp(nothing, span, absent)?;
        let refused = Rvalue::PresentValue {
            value,
            message: AbsentMessage {
                message,
                null: None,
                searched: None,
            },
        };
        self.place_source_call_op(self.loop_bool_ty, span, refused)
            .map(drop)
    }

    /// The type of what the local of `operand` holds. A constant and a part have none
    /// here.
    fn held_type(&self, operand: &Operand) -> Result<Option<TypeId>, LowerError> {
        operand
            .local()
            .map(|local| Ok(self.mir_local(local)?.ty))
            .transpose()
    }

    /// The properties with an accessor that an instance of `class` has, its own and the
    /// inherited ones, each with its name in the source.
    fn accessors_of(&self, class: Symbol) -> Vec<(Symbol, String)> {
        let mut found: Vec<(Symbol, String)> = Vec::new();
        for own in self.class_mro(class) {
            let declared = self.krate.items.iter().find_map(|item| {
                let Item::Class(one) = item else {
                    return None;
                };
                (one.name == own).then_some(one)
            });
            for descriptor in declared.into_iter().flat_map(|one| &one.descriptors) {
                let name = descriptor.name;
                if descriptor.is_static || found.iter().any(|(known, _)| *known == name) {
                    continue;
                }
                let spelled = self.krate.names.get(name);
                if let Some(text) = spelled.or_else(|| self.krate.symbols.get(name)) {
                    found.push((name, text.to_owned()));
                }
            }
        }
        found
    }

    /// Whether a value of type `value` can be one of type `slot`: one is without a type,
    /// or they have an arm in common.
    fn may_hold(&self, slot: TypeId, value: TypeId) -> bool {
        let (ours, theirs) = (self.arms_of(slot), self.arms_of(value));
        ours.iter().any(|arm| {
            let is_open = |ty: &TypeId| {
                matches!(
                    self.krate.types.get(*ty),
                    Some(Type::Unknown | Type::TypeParam { .. })
                )
            };
            is_open(arm) || theirs.iter().any(|other| other == arm || is_open(other))
        })
    }

    /// The types a present value of type `ty` can have.
    fn arms_of(&self, ty: TypeId) -> Vec<TypeId> {
        let held = peel_optional(&self.krate.types, ty).0;
        match self.krate.types.get(held) {
            Some(Type::Union(arms)) => arms.iter().flat_map(|arm| self.arms_of(*arm)).collect(),
            _ => vec![held],
        }
    }
}
