//! The value that a `Map` has for a key, read where it is.
//!
//! `const order = orders.get(id)` copies the value. A hand port writes
//! `let order = orders.get(&id)` and has a reference to it, or nothing. Where the
//! cheapest answer makes the local a view ([`smelt_mir::sharing::References::views`]),
//! as it does an element of a list (`emitter::element_ref`), it is declared
//! `Option<Ref<'_, V>>` and given `orders.get_ref(&id)`. The local that has the value
//! where it is there, `order` after `if (order === undefined) return`, is a
//! reference to it ([`FunctionEmitter::part_references`]).
//!
//! The program has a `V | undefined` where the generated code has no `Option<V>`. So
//! the local is a view only if each use of it is one of these three:
//!
//! - a test whether the value is there: `order === undefined`, `!order`;
//! - the value, given to a local that is bound as a reference to it;
//! - the value, given to a function that takes it by reference: `total(order)`.
//!
//! Any other local keeps its copy, and nothing borrows the `Map` for longer than the
//! lookup.
//!
//! Requirements, checked by the `map_value_in_place` node-parity fixture:
//!
//! - behaviour: the value is the one the copying read would have copied; the answer
//!   allows no write of the `Map` until the last use, after which the guard is
//!   dropped (`emitter::element_ref`).
//! - types: the reference is to a `V`, so every use sees the type it saw before.

use super::absent_value::PRESENT_AFTER_NARROWING;
use super::*;
use crate::generic_inspection::{absent_only_locals, operand_absence};
use crate::runtime_demand::Need;
use crate::rust::RustExpr;
use smelt_mir::sharing::View;

/// The value taken out of a local that may hold none, where it is there.
struct Present<'a> {
    /// The local.
    local: LocalId,
    /// What JavaScript says where it is not, if nothing has asked before.
    message: Option<&'a smelt_hir::AbsentMessage>,
}

/// The read `value` is of a local that may hold nothing, if it is one.
fn present_of(value: &Rvalue) -> Option<Present<'_>> {
    let (operand, message) = if let Rvalue::PresentValue {
        value: optional,
        message,
    } = value
    {
        (optional, Some(message))
    } else if let Rvalue::Use(operand) = value {
        (operand, None)
    } else {
        return None;
    };
    Some(Present {
        local: operand.local()?,
        message,
    })
}

impl FunctionEmitter<'_> {
    /// Whether `local`, `view` by the answer, is bound as a view of the value that
    /// a `Map` has for a key.
    pub(super) fn binds_looked_up(&self, local: LocalId, view: &View) -> Result<bool, EmitError> {
        let Some(Type::Optional(held, absence)) = self.mir.types.get(self.local_decl(local)?.ty)
        else {
            return Ok(false);
        };
        if !view.copied.is_empty()
            || !self.copy_costs(*held)
            || self.holds_function(*held)
            // An absent value has a form of its own there.
            || matches!(self.mir.types.get(*held), Some(Type::TypeParam { .. }))
            // A Python dict seen at a wider type holds its values as another type.
            || crate::stdlib::has_python(self.mir)
            || self.renders_erased(*held)?
            || self
                .absence_unwrapped(*held, *absence, &self.render_scope())?
                .is_some()
        {
            return Ok(false);
        }
        for value in self.assigned_to(local) {
            let Rvalue::DictGet { dict, key, .. } = value else {
                return Ok(false);
            };
            let map = self.mir.types.get(self.operand_ty(dict)?);
            if !matches!(map, Some(Type::JsMap(wanted, _)) if self.operand_ty(key)? == *wanted) {
                return Ok(false);
            }
        }
        for map in &view.lists {
            if !self.can_hold_a_view(local, *map)? {
                return Ok(false);
            }
        }
        self.only_asks_for_the_value(local, *held)
    }

    /// Whether every use of `local` tests whether it holds a value, of type `held`, or
    /// gives the value to a reference or to a function that takes one.
    fn only_asks_for_the_value(&self, local: LocalId, held: TypeId) -> Result<bool, EmitError> {
        let absent = absent_only_locals(&self.function.locals, &self.function.blocks);
        // Every object is true.
        let is_object = matches!(
            self.mir.types.get(held),
            Some(Type::Class { .. } | Type::List(_) | Type::Set(_) | Type::JsMap(..))
        );
        for block in &self.function.blocks {
            for statement in &block.statements {
                let mut is_read = false;
                statement.read_locals(&mut |read| is_read |= read == local);
                if !is_read {
                    continue;
                }
                let allowed = match (statement.assigned_local(), statement.value()) {
                    (Some(_), Some(Rvalue::Binary { op, lhs, rhs })) => {
                        op.is_equality()
                            && [lhs, rhs]
                                .into_iter()
                                .any(|operand| operand_absence(operand, &absent).is_some())
                    }
                    (Some(_), Some(Rvalue::Unary { op, .. })) => {
                        is_object && *op == smelt_hir::UnaryOp::Not
                    }
                    (Some(dest), Some(value)) => {
                        present_of(value).is_some()
                            && self.refers_to_the_value(dest, local, held)?
                    }
                    _ => false,
                };
                if !allowed {
                    return Ok(false);
                }
            }
            let mut is_read = false;
            if let Some(terminator) = &block.terminator {
                terminator.read_locals(&mut |read| is_read |= read == local);
                if is_read && !self.only_gives_the_value(terminator, local, held)? {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }

    /// Whether `terminator`, which reads `local`, calls a function that takes the value,
    /// of type `held`, by reference wherever it is given `local`.
    fn only_gives_the_value(
        &self,
        terminator: &Terminator,
        local: LocalId,
        held: TypeId,
    ) -> Result<bool, EmitError> {
        let Terminator::Call {
            callee: Callee::Static(callee, _),
            args,
            ..
        } = terminator
        else {
            return Ok(false);
        };
        let Some(function) = self.function_by_id(*callee) else {
            return Ok(false);
        };
        let required = function.required_params.unwrap_or(function.params.len());
        for (index, arg) in args.iter().enumerate() {
            let mut is_read = false;
            arg.read_locals(&mut |read| is_read |= read == local);
            if !is_read {
                continue;
            }
            let Some(param) = function.params.get(index) else {
                return Ok(false);
            };
            if arg.local() != Some(local)
                || index >= required
                || function.rest == Some(index)
                || self.function_local_decl(function, *param)?.ty != held
                || !self.lends_parameter(function, *param)
            {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// The argument `arg`, a local that may hold nothing, for the parameter `param` of
    /// `function`, which takes the value, of type `target`, by reference: the value
    /// where the local has it. The call only looks at it (`sharing`), so a reference to
    /// it may be used afterwards. `None` for any other argument or parameter.
    ///
    /// A type that `undefined` is a value of (`unknown`) is given that instead of nothing.
    pub(super) fn present_argument(
        &self,
        (function, param): (&MirFunction, Option<LocalId>),
        arg: &Operand,
        target: TypeId,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Some(local) = arg.local() else {
            return Ok(None);
        };
        let Some(Type::Optional(held, absence)) = self.mir.types.get(self.local_decl(local)?.ty)
        else {
            return Ok(None);
        };
        if *held != target || !param.is_some_and(|it| self.lends_parameter(function, it)) {
            return Ok(None);
        }
        let borrowed = if self.is_looked_up(local) {
            ".as_deref()"
        } else if self.is_plain_binding(local)? && !self.is_element_view(local) {
            ".as_ref()"
        } else {
            return Ok(None);
        };
        let holder = self.local_value(local)?;
        let scope = self.callee_parameter_render_scope(function);
        let ending = self
            .absence_unwrapped(target, *absence, &scope)?
            .map_or_else(
                || PRESENT_AFTER_NARROWING.to_owned(),
                |absent| format!(".unwrap_or(&{})", absent.tight()),
            );
        let value = holder.postfix(format!("{borrowed}{ending}"));
        Ok(Some(RustExpr::reference(value.into_string())))
    }

    /// Whether `dest` is bound as a reference to the value, of type `held`, that
    /// `local` holds.
    fn refers_to_the_value(
        &self,
        dest: LocalId,
        local: LocalId,
        held: TypeId,
    ) -> Result<bool, EmitError> {
        let is_answered = self
            .body_views()
            .is_some_and(|body| body.references.contains(&dest));
        let mut given = self.assigned_to(dest).map(present_of);
        Ok(is_answered
            && self.local_decl(dest)?.ty == held
            && given.all(|value| value.is_some_and(|it| it.local == local))
            && self.can_be_a_reference(dest)?
            && self.outlives(local, dest)
            && self
                .views_through(dest)
                .iter()
                .all(|view| self.outlives(local, *view)))
    }

    /// The value that a local bound as a view is given by `value`: a key looked up.
    pub(super) fn looked_up_definition(&self, value: &Rvalue) -> Result<RustExpr, EmitError> {
        let Rvalue::DictGet { dict, key, .. } = value else {
            return Err(EmitError::new("a view of a value is given no lookup"));
        };
        let key_ty = self.operand_ty(key)?;
        self.context.note_emitted_need(Need::MapViews);
        let wanted = self.dict_key_reference_expr(key, key_ty)?;
        let map = self.operand_borrow_expr(dict)?;
        Ok(map.postfix(format!(".get_ref({})", wanted.delimited())))
    }

    /// The local that `dest = value` takes the value out of, where it is there and
    /// the local may hold none, and the reference to it.
    pub(super) fn present_reference(
        &self,
        dest: LocalId,
        value: &Rvalue,
    ) -> Result<Option<(LocalId, RustExpr)>, EmitError> {
        let Some(present) = present_of(value) else {
            return Ok(None);
        };
        let wanted = self.local_decl(dest)?.ty;
        let mut held = self.local_decl(present.local)?.ty;
        let mut reference = self.local_value(present.local)?;
        let mut borrowed = if self.is_element_view(present.local) {
            ".as_deref()"
        } else {
            ".as_ref()"
        };
        // `null` and `undefined` may each be a layer of its own.
        while let Some(Type::Optional(inner, absence)) = self.mir.types.get(held)
            && held != wanted
        {
            let unwrapped = self.absence_unwrapped(*inner, *absence, &self.render_scope())?;
            if unwrapped.is_some() {
                return Ok(None);
            }
            let ending = present.message.map_or_else(
                || PRESENT_AFTER_NARROWING.to_owned(),
                |message| {
                    let text = message.of(*absence);
                    format!(".unwrap_or_else(|| smelt_throw_absent({text:?}))")
                },
            );
            reference = reference.postfix(format!("{borrowed}{ending}"));
            held = *inner;
            borrowed = ".as_ref()";
        }
        if held != wanted || wanted == self.local_decl(present.local)?.ty {
            return Ok(None);
        }
        Ok(Some((
            present.local,
            RustExpr::reference(reference.into_string()),
        )))
    }
}
