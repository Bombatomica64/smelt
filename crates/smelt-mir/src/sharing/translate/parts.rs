//! The parts of variables that a program reads and writes on their own.
//!
//! A record that is no handle, and a tuple, hold their fields and items in the
//! variable itself. A field of a handle is behind it: whoever else has the handle
//! keeps the field, so it is no part here. That also leaves out every type with a
//! `Drop`, out of which Rust moves no field (E0509): the generated ones are handles.

use smelt_hir::{Language, Symbol, Type, TypeId};

use super::{Name, Path, Translation, is_handle, place_ty};
use crate::{BodyOwner, Constant, LocalId, Mir, Operand, Place, Rvalue, Statement};

/// A part of what a name holds.
pub(super) type Part = (Name, Path);

/// An operation that only reads a part of a variable.
pub(super) struct PartRead<'mir> {
    /// The operand it reads it from.
    pub operand: &'mir Operand,
    /// The part.
    pub part: Part,
    /// Its type.
    pub ty: TypeId,
}

/// Whether the body of `owner` is TypeScript: a read of a field of a Python class
/// can run code.
pub(super) fn is_script(mir: &Mir, owner: BodyOwner) -> bool {
    let language = match owner {
        BodyOwner::Function(id) => mir.function(id).map(|function| function.language),
        BodyOwner::Closure(id) => mir.closure(id).map(|closure| closure.language),
    };
    language == Some(Language::TypeScript)
}

impl Translation<'_, '_> {
    /// The part of the value of a name that `place` is. `None` where no name of the
    /// model holds it: it is behind a handle, or reading it runs code.
    pub(super) fn part_at(&mut self, place: &Place) -> Option<Part> {
        let (local, path) = self.within(place)?;
        Some((self.named(local)?, path))
    }

    /// Whether `local` is a temporary that only names a part of a variable: the
    /// generated code reads the part wherever it is used, and has no variable for it.
    pub(super) fn names_field(&self, local: LocalId) -> bool {
        self.field_named(local).is_some()
    }

    /// The variable that holds what is at `place`, and the way to it there.
    fn within(&self, place: &Place) -> Option<(LocalId, Path)> {
        let (base, inner) = match place {
            Place::Local(local) => {
                return Some(
                    self.field_named(*local)
                        .unwrap_or_else(|| (*local, Path::new())),
                );
            }
            Place::Field { base, field } => (*base, self.field_in(*base, *field)?),
            Place::Index { base, index, .. } => {
                let Operand::Const(Constant::Int(item)) = index.as_ref() else {
                    return None;
                };
                let ty = self.body.local_decl(*base)?.ty;
                self.item_type(ty, usize::try_from(*item).ok()?)?;
                (*base, usize::try_from(*item).ok()?)
            }
            Place::Global { .. } => return None,
        };
        let (local, mut path) = self.within(&Place::Local(base))?;
        path.push(inner);
        Some((local, path))
    }

    /// The part of a variable that the temporary `local` names, if it does.
    fn field_named(&self, local: LocalId) -> Option<(LocalId, Path)> {
        let (base, field) = *self.fields?.get(&local)?;
        let (root, path) = self.within(&Place::Field { base, field })?;
        // A variable that something else can write has no name in the model.
        let is_closed = self.closed.get(root.index()).copied().flatten().is_some();
        (!is_closed).then_some((root, path))
    }

    /// The number of `field` in what `base` holds, if it is only a place there.
    fn field_in(&self, base: LocalId, field: Symbol) -> Option<usize> {
        let ty = self.body.local_decl(base)?.ty;
        let mir = self.source.mir;
        let is_place = self.is_script
            && !is_handle(mir, self.source.shared, ty)
            && self.source.stored.are_places(&mir.types, ty, field);
        is_place.then(|| usize::try_from(field.0).ok()).flatten()
    }

    /// The type of the item of a tuple of type `ty` at `index`.
    fn item_type(&self, ty: TypeId, index: usize) -> Option<TypeId> {
        match self.source.mir.types.get(ty) {
            Some(Type::Tuple(items)) => items.get(index).copied(),
            _ => None,
        }
    }

    /// The item of a tuple that `value` reads.
    pub(super) fn item_read<'v>(&mut self, value: &'v Rvalue) -> Option<PartRead<'v>> {
        let Rvalue::TupleIndex {
            tuple: operand,
            index,
        } = value
        else {
            return None;
        };
        let place = operand.place()?;
        let tuple = place_ty(self.source.mir, self.body, place)?;
        let ty = self.item_type(tuple, *index)?;
        let (name, mut path) = self.part_at(place)?;
        path.push(*index);
        Some(PartRead {
            operand,
            part: (name, path),
            ty,
        })
    }

    /// What `value` reads, if it only reads a part of a variable.
    pub(super) fn value_read<'v>(&mut self, value: &'v Rvalue) -> Option<PartRead<'v>> {
        let Rvalue::Use(operand) = value else {
            return self.item_read(value);
        };
        let place = operand.place()?;
        Some(PartRead {
            operand,
            ty: place_ty(self.source.mir, self.body, place)?,
            part: self.part_at(place)?,
        })
    }

    /// Looks at the guards that the generated code goes through to `read`.
    pub(super) fn reads_part(&mut self, read: &PartRead<'_>, looks: &mut Vec<Part>) {
        if let Some(place) = read.operand.place() {
            place.read_locals(&mut |local| self.reads_through(local, looks));
        }
    }

    /// The part that `statement` gives another value, whatever the old one is. A
    /// handle that is put back is the one the part holds, and the generated code may
    /// leave that out.
    pub(super) fn part_replaced(&mut self, statement: &Statement) -> Option<Part> {
        let Statement::AssignPlace { place, value } = statement else {
            return None;
        };
        let is_whole = matches!(place, Place::Local(_));
        (!is_whole && !matches!(value, Rvalue::StoreBack(_)))
            .then(|| self.part_at(place))
            .flatten()
    }
}
