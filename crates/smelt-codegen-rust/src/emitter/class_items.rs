//! A class at a constructor type, and the class read as an object, as one value.
//!
//! ```text
//! const known: (new () => object)[] = [Shape];
//! known[0] === Shape;                  // true
//! ```
//!
//! At a constructor type a class is a function that constructs it, so that a call
//! through the slot is typed. Everywhere else it is an object without a type, its
//! class value. The identity of the function names the class value
//! (`smelt_class_identity`), so the function erases to the class itself.
//!
//! Only for a class that the program reads as an object somewhere: nothing can be
//! compared with the class value of another one, and what code without types can do
//! to the statics of a class is asked of those reads ([`crate::untyped_fields`]).

use std::collections::HashMap;

use smelt_hir::{StaticMember, Symbol, TypeId};
use smelt_mir::{ClosureId, Mir, MirClosure, Operand, Place, Rvalue};

use super::{EmitContext, FunctionEmitter};
use crate::EmitError;

/// The classes of a program that it reads as an object, each with the closure
/// such a read constructs through and its type, where one has it.
#[derive(Debug, Default)]
pub(super) struct ClassConstructors(HashMap<Symbol, Option<(ClosureId, TypeId)>>);

impl ClassConstructors {
    /// Those of `mir`.
    fn of(mir: &Mir) -> Self {
        let mut found = HashMap::new();
        for body in mir.bodies() {
            for value in body.blocks.iter().flat_map(smelt_mir::BasicBlock::values) {
                if let Rvalue::ClassValue { class, constructor } = value {
                    let known: &mut Option<_> = found.entry(*class).or_default();
                    if known.is_none() {
                        *known = constructor.as_ref().and_then(|made| created(body, made));
                    }
                } else if let Rvalue::StaticDispatch {
                    class,
                    member: StaticMember::ClassValue,
                    ..
                } = value
                {
                    found.entry(*class).or_default();
                }
            }
        }
        // A class made at each evaluation of its declaration has no one value.
        found.retain(|class, _| {
            crate::classes::find_class(mir, *class).is_some_and(|known| known.statics_of.is_none())
        });
        Self(found)
    }
}

/// The closure that `body` creates in the local `operand` reads, and its type.
fn created(body: smelt_mir::MirBody<'_>, operand: &Operand) -> Option<(ClosureId, TypeId)> {
    let (Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local))) = operand else {
        return None;
    };
    let ty = body.locals.get(usize::try_from(local.0).ok()?)?.ty;
    let mut statements = body.blocks.iter().flat_map(|block| &block.statements);
    let made = statements.find(|statement| statement.defs() == Some(*local))?;
    let Rvalue::Closure { id, captures } = made.value()? else {
        return None;
    };
    captures.is_empty().then_some((*id, ty))
}

impl EmitContext {
    /// Whether `closure` is the value of a class that `mir` reads as an object.
    pub(super) fn is_class_value(&self, mir: &Mir, closure: &MirClosure) -> bool {
        let known = self
            .class_constructors
            .get_or_init(|| ClassConstructors::of(mir));
        (closure.class_item).is_some_and(|class| known.0.contains_key(&class))
    }
}

impl FunctionEmitter<'_> {
    /// The class value that the closure `id`, a `ty`, stands for; `None` where it is
    /// not the value of a class, or nothing reads that class as an object.
    ///
    /// It constructs through what a read of the class does. Where no read has a
    /// constructor (`this` in a static method), it constructs through the closure.
    pub(in crate::emitter) fn class_item_value(
        &self,
        id: ClosureId,
        ty: TypeId,
    ) -> Result<Option<String>, EmitError> {
        let closure = self.mir_closure(id)?;
        if !self.context.is_class_value(self.mir, closure) {
            return Ok(None);
        }
        let Some(class) = closure.class_item else {
            return Ok(None);
        };
        let constructor = (self.context.class_constructors.get())
            .and_then(|known| known.0.get(&class).copied().flatten());
        let (made, made_ty) = constructor.unwrap_or((id, ty));
        let length = self.static_length_of(closure)?.unwrap_or(0);
        let called = self.erased_item_text(made, made_ty, length)?;
        let value = self.class_value_through(class, &crate::rust::RustExpr::atom(called))?;
        Ok(Some(value.into_string()))
    }

    /// Keeps the class value of the closure `id`, the value of the item `key`,
    /// where the item's accessors find it.
    pub(in crate::emitter) fn keep_class_item(
        &self,
        key: usize,
        id: ClosureId,
        ty: TypeId,
    ) -> Result<(), EmitError> {
        let accessors = &self.context.minted.function_item_accessors;
        if accessors.borrow().contains_key(&key) {
            return Ok(());
        }
        if !(self.context).is_class_value(self.mir, self.mir_closure(id)?) {
            return Ok(());
        }
        let _module_level = super::HoistedModuleItemScope::enter(self);
        // Taken before the value is made: a constructor that is an erased callable
        // itself asks for the class value again.
        accessors.borrow_mut().insert(key, String::new());
        if let Some(value) = self.class_item_value(id, ty)? {
            accessors.borrow_mut().insert(key, value);
        }
        Ok(())
    }

    /// The closure `id`, the value of a function item, at `ty`, spelled where the
    /// item's own accessors may name it: an erased callable is not read through its
    /// accessor, which asks for the class value.
    pub(in crate::emitter) fn item_wrapper_text(
        &self,
        id: ClosureId,
        ty: TypeId,
    ) -> Result<crate::rust::RustExpr, EmitError> {
        let text = self.closure_expr_for_type(id, ty)?;
        let closure = self.mir_closure(id)?;
        if let Some(key) = closure.function_item_key
            && self.context.is_class_value(self.mir, closure)
            && let accessors = self
                .context
                .minted
                .function_item_erased_fn_accessors
                .borrow()
            && let Some(own) = accessors.get(&key)
        {
            return Ok(crate::rust::RustExpr::loose(own.clone()));
        }
        Ok(text)
    }
}
