//! Where a program observes the class an instance was constructed as, other
//! than by asking `instanceof`.
//!
//! Two operations do:
//!
//! - `console.log(x)` prints the constructor's name, for `x` itself and for
//!   every instance inside it;
//! - `x.constructor` is the class value.
//!
//! Python's `type(x).__name__` and `x.__class__.__name__` are lowered to
//! `instanceof` tests, which [`crate::class_identity`] reads itself.
//!
//! What an operation observes follows from its operand's static type. A slot
//! typed `unknown`, or by a type parameter, may hold an instance of any class.
//! A slot typed as a class or an interface may hold an instance of another
//! class that reaches it ([`crate::class_upcasts`]), whose own fields print
//! too.
#![expect(
    clippy::redundant_pub_crate,
    reason = "the identity plan of the crate reads the observed classes"
)]

use std::collections::{HashMap, HashSet};

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::{
    BasicBlock, BuiltinFn, Callee, GlobalProjection, LocalDecl, Mir, Operand, Place, Read, Rvalue,
    Statement, Terminator,
};

use crate::class_upcasts::Stored;
use crate::place_types::{operand_ty, owner_ty};

/// The static classes of the instances whose constructed class a program
/// observes.
#[derive(Default)]
pub(crate) struct ObservedClasses {
    /// The classes the observed operands' types name.
    named: HashSet<Symbol>,
    /// Whether an observed operand may hold an instance of any class.
    any: bool,
    /// The types already walked.
    walked: HashSet<TypeId>,
    /// The classes whose fields are already walked.
    opened: HashSet<Symbol>,
    /// The other record types stored at a slot of each.
    stored: HashMap<Symbol, Vec<Symbol>>,
}

impl ObservedClasses {
    /// The classes `mir` observes, where `stored` are the instances held at a
    /// type other than their own.
    pub(crate) fn of(mir: &Mir, stored: &Stored) -> Self {
        let mut observed = Self::default();
        for (held, slot) in stored.upcasts.iter().chain(&stored.conforming) {
            observed.stored.entry(*slot).or_default().push(*held);
        }
        for function in &mir.functions {
            observed.scan(mir, &function.locals, &function.blocks);
        }
        for closure in &mir.closures {
            observed.scan(mir, &closure.locals, &closure.blocks);
        }
        observed
    }

    /// Whether the program observes an instance whose static type is `class`.
    pub(crate) fn holds(&self, class: Symbol) -> bool {
        self.any || self.named.contains(&class)
    }

    /// The observations of one body.
    fn scan(&mut self, mir: &Mir, locals: &[LocalDecl], blocks: &[BasicBlock]) {
        for block in blocks {
            for statement in &block.statements {
                statement.reads(|read| {
                    if let Read::Operand(operand) = read {
                        self.constructor_read(mir, locals, operand);
                    }
                });
                if let Statement::Assign {
                    value: Rvalue::ConsoleText { value, .. },
                    ..
                } = statement
                    && let Some(ty) = operand_ty(mir, locals, value)
                {
                    self.everything_in(mir, ty);
                }
            }
            if let Some(terminator) = &block.terminator {
                terminator.reads(|operand| self.constructor_read(mir, locals, operand));
                self.printed(mir, locals, terminator);
            }
        }
    }

    /// What `console.log` prints.
    fn printed(&mut self, mir: &Mir, locals: &[LocalDecl], terminator: &Terminator) {
        if let Terminator::Call {
            callee: Callee::Builtin(BuiltinFn::ConsoleLog { .. }),
            args,
            ..
        } = terminator
        {
            for ty in args.iter().filter_map(|arg| operand_ty(mir, locals, arg)) {
                self.everything_in(mir, ty);
            }
        }
    }

    /// `x.constructor`, on the instance itself.
    fn constructor_read(&mut self, mir: &Mir, locals: &[LocalDecl], operand: &Operand) {
        if let Some(place) = operand.place()
            && let Place::Field { field, .. }
            | Place::Global {
                projection: GlobalProjection::Field(field),
                ..
            } = place
            && mir.symbols.get(*field) == Some("constructor")
            && let Some(owner) = owner_ty(mir, locals, place)
        {
            self.value_of(mir, owner);
        }
    }

    /// A value of type `ty` itself, whichever arm it is.
    fn value_of(&mut self, mir: &Mir, ty: TypeId) {
        match mir.types.get(ty) {
            Some(Type::Class { name, .. }) => {
                self.named.insert(*name);
            }
            Some(Type::Unknown | Type::TypeParam { .. }) => self.any = true,
            Some(Type::Optional(inner, _)) => self.value_of(mir, *inner),
            Some(Type::Union(arms)) => {
                for arm in arms {
                    self.value_of(mir, *arm);
                }
            }
            _ => {}
        }
    }

    /// A value of type `ty` and every value inside it.
    fn everything_in(&mut self, mir: &Mir, ty: TypeId) {
        if !self.walked.insert(ty) {
            return;
        }
        let Some(held) = mir.types.get(ty) else {
            return;
        };
        self.value_of(mir, ty);
        // A function prints as its name: what it takes and answers is not in it.
        if matches!(held, Type::Function(_)) {
            return;
        }
        for part in held.children() {
            self.everything_in(mir, part);
        }
        if let Type::Class { name, .. } = held {
            self.fields_of(mir, *name);
        }
    }

    /// The fields of an instance held at `slot`: those the slot's type has, and
    /// those of each class stored there, at any number of steps (a `Puppy`
    /// stored at `Dog`, and that `Dog` at `Animal`).
    fn fields_of(&mut self, mir: &Mir, slot: Symbol) {
        if !self.opened.insert(slot) {
            return;
        }
        for field in crate::classify::record_fields(mir, slot) {
            self.everything_in(mir, field.ty);
        }
        for held in self.stored.get(&slot).cloned().unwrap_or_default() {
            self.fields_of(mir, held);
        }
    }
}
