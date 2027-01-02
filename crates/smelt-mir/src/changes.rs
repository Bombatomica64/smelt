//! What a step of a program may change, stated once for every analysis.
//!
//! An analysis that keeps a fact past a step has to know what the step writes. One
//! that forgets a case keeps a fact that no longer holds, and the program gives a
//! wrong result. So no analysis lists the cases itself: [`Statement::changes`] and
//! [`Terminator::changes`] name all of them, from the facts of the op table, and have
//! no arm for "anything else". A new operation does not compile until it says what it
//! changes.
//!
//! ```text
//! row.done = true;        // Property(row, done)
//! names[i].push(x);       // Property(names[i], any)
//! row = next(row);        // Variable(row), and what `next` does
//! ```
//!
//! These are the changes that the step makes itself. The program code that it runs (a
//! function it calls, a getter, a `toString`, what runs while it waits at an `await`)
//! may change any object, and any variable that a closure shares:
//! [`ProgramCode::site_may_run`](crate::program_code::ProgramCode::site_may_run) says
//! whether a step runs any. An object can have several names, so a change through one
//! is a change of every name that may hold the same object.
//!
//! `proofs/src/Changes.antt` proves that a fact which reads none of the changes still
//! holds after the step, and so along every way through the program.

use smelt_hir::TypeId;

use crate::int_bools::place_ty;
use crate::stray_properties::PropertyKey;
use crate::{
    BasicBlock, BuiltinFn, Callee, GlobalProjection, LocalId, Mir, MirBody, Operand, Place, Rvalue,
    Statement, Terminator,
};

/// One thing that a step writes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Change<'mir> {
    /// The variable holds another value.
    Variable(LocalId),
    /// The global holds another value.
    Global(u32),
    /// The object here has another value under this key, or is a list or a set with
    /// other items.
    Property(Target<'mir>, PropertyKey<'mir>),
    /// An object that no operand of the step names as the written one: the bytes that
    /// a view shares, a date, the place where a regular expression goes on.
    Unnamed,
}

/// What holds an object that a step writes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Target<'mir> {
    /// A variable.
    Local(LocalId),
    /// A global.
    Global(u32),
    /// A part of another object; never a whole variable.
    Part(&'mir Place),
}

impl<'mir> Target<'mir> {
    /// The holder that `place` names.
    const fn of(place: &'mir Place) -> Self {
        if let Place::Local(local) = place {
            Self::Local(*local)
        } else {
            Self::Part(place)
        }
    }

    /// The variable, where one holds the object itself.
    #[must_use]
    pub const fn local(self) -> Option<LocalId> {
        if let Self::Local(local) = self {
            Some(local)
        } else {
            None
        }
    }

    /// The declared type of the object, where the program says one.
    #[must_use]
    pub fn ty(self, mir: &Mir, body: MirBody<'_>) -> Option<TypeId> {
        match self {
            Self::Local(local) => body.local_decl(local).map(|decl| decl.ty),
            Self::Global(global) => mir.global(global).map(|found| found.ty),
            Self::Part(place) => place_ty(mir, body, place),
        }
    }
}

impl Change<'_> {
    /// The variable whose own storage this writes: another value for it, or for a part
    /// of the value it holds.
    #[must_use]
    pub const fn written_local(self) -> Option<LocalId> {
        match self {
            Self::Variable(local)
            | Self::Property(
                Target::Local(local)
                | Target::Part(
                    Place::Local(local)
                    | Place::Field { base: local, .. }
                    | Place::Index { base: local, .. },
                ),
                _,
            ) => Some(local),
            Self::Property(Target::Part(Place::Global { .. }) | Target::Global(_), _)
            | Self::Global(_)
            | Self::Unnamed => None,
        }
    }
}

impl Place {
    /// What a store into this place changes.
    #[must_use]
    pub const fn stored(&self) -> Change<'_> {
        match self {
            Self::Local(local) => Change::Variable(*local),
            Self::Field { base, field } => {
                Change::Property(Target::Local(*base), PropertyKey::Field(*field))
            }
            Self::Index { base, index, .. } => {
                Change::Property(Target::Local(*base), PropertyKey::of_index(index))
            }
            Self::Global { base, projection } => Change::Property(
                Target::Global(*base),
                match projection {
                    GlobalProjection::Field(field) => PropertyKey::Field(*field),
                    GlobalProjection::Index { index, .. } => PropertyKey::of_index(index),
                },
            ),
        }
    }
}

/// Generates [`Rvalue::changes`] from the op table's `mutates`, `property`,
/// `updates_state` and `stores` facts.
macro_rules! define_rvalue_changes {
    ($(
        $name:ident $({ $($field:ident : $kind:tt $(@ $role:tt)?),* $(,)? })?
        $($fact:ident $fact_value:tt)*
        => $display:tt;
    )*) => {
        impl Rvalue {
            /// Calls `visit` with everything that evaluating this writes itself.
            #[expect(
                unused_variables,
                reason = "each arm binds every field; a fact reads the ones it needs"
            )]
            pub fn changes<'mir>(&'mir self, mut visit: impl FnMut(Change<'mir>)) {
                match self {
                    $(
                        Self::$name $({ $($field,)* })? => {
                            let mutated: Option<&Operand> = smelt_hir::op_mutates!($($fact $fact_value)*);
                            if let Some(place) = mutated.and_then(Operand::place) {
                                let key: Option<&Operand> = smelt_hir::op_property!($($fact $fact_value)*);
                                let key = key.map_or(PropertyKey::Computed, PropertyKey::of_index);
                                visit(Change::Property(Target::of(place), key));
                            }
                            let state: Option<&Operand> = smelt_hir::op_updates_state!($($fact $fact_value)*);
                            if state.is_some() || smelt_hir::op_stores!($($fact $fact_value)*) {
                                visit(Change::Unnamed);
                            }
                        }
                    )*
                    // The entry that is missing gets a list, and the list an item.
                    Self::DictEntryPush { entry, .. } => {
                        if let Some(place) = entry.place() {
                            visit(place.stored());
                            visit(Change::Property(Target::of(place), PropertyKey::Computed));
                        }
                    }
                    Self::GlobalSet { global, .. } | Self::GlobalTextPush { global, .. } => {
                        visit(Change::Global(*global));
                    }
                    // What program code does that these run is not theirs.
                    Self::Use(..)
                    | Self::StoreBack(..)
                    | Self::GeneratorYield { .. }
                    | Self::List(..)
                    | Self::Set(..)
                    | Self::Dict(..)
                    | Self::Tuple(..)
                    | Self::Binary { .. }
                    | Self::Unary { .. }
                    | Self::UnionMethod { .. }
                    | Self::BoundMethod { .. }
                    | Self::BoundField { .. }
                    | Self::Struct { .. }
                    | Self::ExternalClassInstance { .. }
                    | Self::Closure { .. }
                    | Self::GlobalGet { .. }
                    | Self::Await(..) => {}
                }
            }
        }
    };
}

smelt_hir::for_each_op!(define_rvalue_changes);

impl Rvalue {
    /// Whether the body waits here while other code runs.
    #[must_use]
    pub const fn suspends(&self) -> bool {
        matches!(self, Self::Await(_) | Self::GeneratorYield { .. })
    }
}

impl Statement {
    /// Calls `visit` with everything that this statement writes itself.
    pub fn changes<'mir>(&'mir self, mut visit: impl FnMut(Change<'mir>)) {
        if let Some(value) = self.value() {
            value.changes(&mut visit);
        }
        match self {
            // A turn of a loop starts with a variable of its own.
            Self::Assign { dest: local, .. } | Self::StorageLive(local) => {
                visit(Change::Variable(*local));
            }
            Self::AssignPlace { place, .. } => visit(place.stored()),
            Self::DictEntryUpdate {
                base,
                index,
                current,
                ..
            } => {
                visit(Change::Property(
                    Target::Local(*base),
                    PropertyKey::of_index(index),
                ));
                visit(Change::Variable(*current));
            }
        }
    }

    /// The object in a variable that this statement stores a part of, and the part; an
    /// operation that changes an object in place is no such store.
    #[must_use]
    pub const fn stores_part(&self) -> Option<(LocalId, PropertyKey<'_>)> {
        let stored = match self {
            Self::AssignPlace { place, .. } => place.stored(),
            Self::DictEntryUpdate { base, index, .. } => {
                return Some((*base, PropertyKey::of_index(index)));
            }
            Self::Assign { .. } | Self::StorageLive(_) => return None,
        };
        if let Change::Property(Target::Local(base), key) = stored {
            Some((base, key))
        } else {
            None
        }
    }
}

impl BuiltinFn {
    /// Calls `visit` with everything that a call with `args` writes.
    fn changes<'mir>(self, args: &'mir [Operand], mut visit: impl FnMut(Change<'mir>)) {
        match self {
            Self::ConsoleLog { .. }
            | Self::ConsoleWrite
            | Self::ConsoleErrorWrite
            | Self::PanicThrow
            | Self::ListedPrototypeMembers => {}
            Self::AddPrototypeMember | Self::RemovePrototypeMember | Self::ErasedListWriteBack => {
                for place in args.iter().filter_map(Operand::place) {
                    visit(Change::Property(Target::of(place), PropertyKey::Computed));
                }
                visit(Change::Unnamed);
            }
        }
    }
}

impl Terminator {
    /// The operation that this carries, as one that can throw is.
    #[must_use]
    pub const fn operation(&self) -> Option<&Rvalue> {
        match self {
            Self::Call {
                callee: Callee::Op(value, _),
                ..
            } => Some(value),
            Self::Call { .. }
            | Self::Goto(_)
            | Self::Await { .. }
            | Self::Switch { .. }
            | Self::Match { .. }
            | Self::Return(_)
            | Self::Throw(_) => None,
        }
    }

    /// Calls `visit` with everything that this terminator writes itself, on any of its
    /// edges: the answer of a call, and what a handler catches.
    pub fn changes<'mir>(&'mir self, mut visit: impl FnMut(Change<'mir>)) {
        if let Some(value) = self.operation() {
            value.changes(&mut visit);
        }
        if let Self::Call {
            callee: Callee::Builtin(builtin),
            args,
            ..
        } = self
        {
            builtin.changes(args, &mut visit);
        }
        match self {
            Self::Call { dest, unwind, .. } | Self::Await { dest, unwind, .. } => {
                visit(Change::Variable(*dest));
                if let Some(local) = unwind.and_then(|handler| handler.exception_local) {
                    visit(Change::Variable(local));
                }
            }
            Self::Goto(_)
            | Self::Switch { .. }
            | Self::Match { .. }
            | Self::Return(_)
            | Self::Throw(_) => {}
        }
    }
}

impl BasicBlock {
    /// Calls `visit` with everything that the statements and the terminator of this
    /// write themselves.
    pub fn changes<'mir>(&'mir self, mut visit: impl FnMut(Change<'mir>)) {
        for statement in &self.statements {
            statement.changes(&mut visit);
        }
        if let Some(terminator) = &self.terminator {
            terminator.changes(&mut visit);
        }
    }
}

#[cfg(test)]
mod tests;
