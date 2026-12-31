//! The parts of variables that a program reads and writes on their own.
//!
//! A record that is no handle, and a tuple, hold their fields and items in the
//! variable itself. A field of a handle is behind it: whoever else has the handle
//! keeps the field, so it is no part here. That also leaves out every type with a
//! `Drop`, out of which Rust moves no field (E0509): the generated ones are handles.

use std::collections::HashSet;

use smelt_hir::{Language, Symbol, Type, TypeId};

use super::{
    Name, Path, Translation, is_handle, named_element, named_value, peel_optional, place_ty,
    yield_edges,
};
use crate::{BodyOwner, Constant, LocalId, Mir, Operand, Place, Rvalue, Statement, Terminator};

/// A part of what a name holds.
pub(super) type Part = (Name, Path);

/// A read of an item of a tuple: the operand, the item, and its type.
type ItemRead<'mir> = (&'mir Operand, usize, TypeId);

/// A read of what a `Map` had for a key: the local that holds it or nothing, the
/// operand, and the type of the value.
type PresentRead<'mir> = (LocalId, &'mir Operand, TypeId);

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

    /// The variable that holds what is at `place`, and the way to it there.
    fn within(&self, place: &Place) -> Option<(LocalId, Path)> {
        Some(match place {
            Place::Local(local) => return Some((*local, Path::new())),
            Place::Field { base, field } => (*base, vec![self.field_in(*base, *field)?]),
            Place::Index { base, index, .. } => {
                let Operand::Const(Constant::Int(item)) = index.as_ref() else {
                    return None;
                };
                let ty = self.body.local_decl(*base)?.ty;
                self.item_type(ty, usize::try_from(*item).ok()?)?;
                (*base, vec![usize::try_from(*item).ok()?])
            }
            Place::Global { .. } => return None,
        })
    }

    /// The number of `field` in what `base` holds, if it is only a place there.
    pub(super) fn field_in(&self, base: LocalId, field: Symbol) -> Option<usize> {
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

    /// The operand that `value` reads an item of a tuple out of, the item, and its
    /// type.
    fn item_of<'v>(&self, value: &'v Rvalue) -> Option<ItemRead<'v>> {
        let Rvalue::TupleIndex {
            tuple: operand,
            index,
        } = value
        else {
            return None;
        };
        let place = operand.place()?;
        let tuple = place_ty(self.source.mir, self.body, place)?;
        Some((operand, *index, self.item_type(tuple, *index)?))
    }

    /// The item of a tuple that `value` reads.
    pub(super) fn item_read<'v>(&mut self, value: &'v Rvalue) -> Option<PartRead<'v>> {
        let (operand, index, ty) = self.item_of(value)?;
        let (name, mut path) = self.part_at(operand.place()?)?;
        path.push(index);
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

    /// The locals that are given nothing but the value a `Map` has for a key.
    pub(super) fn looked_up(&self) -> HashSet<LocalId> {
        let mut found = HashSet::new();
        let mut others = HashSet::new();
        for statement in self.body.blocks.iter().flat_map(|block| &block.statements) {
            let given = statement.assigned_local().zip(statement.value());
            match given {
                Some((dest, value))
                    if named_value(self.source, self.body, dest, value).is_some() =>
                {
                    found.insert(dest);
                }
                _ => others.extend(statement.defs()),
            }
        }
        found.retain(|local| !others.contains(local));
        found
    }

    /// The local that `value` takes the value out of, where it is there, and the
    /// operand and the type: `value` is what a `Map` had for a key, or a check that
    /// any local that may hold nothing holds something.
    fn present_of<'v>(&self, value: &'v Rvalue) -> Option<PresentRead<'v>> {
        let (Rvalue::Use(operand) | Rvalue::PresentValue { value: operand, .. }) = value else {
            return None;
        };
        let local = operand.local()?;
        let checked = || {
            let ty = self.body.local_decl(local)?.ty;
            let held = peel_optional(&self.source.mir.types, ty).0;
            (held != ty && matches!(value, Rvalue::PresentValue { .. })).then_some(held)
        };
        let held = self.found_at(operand.place()?).or_else(checked)?;
        Some((local, operand, held))
    }

    /// The type of the value that a `Map` had for a key, where `place` holds that value
    /// or nothing.
    pub(super) fn found_at(&self, place: &Place) -> Option<TypeId> {
        let Place::Local(local) = place else {
            return None;
        };
        let holder = self.looked_up.get(local)?;
        let (held, ..) = peel_optional(&self.source.mir.types, self.body.local_decl(*holder)?.ty);
        Some(held)
    }

    /// What [`Self::present_of`] answers, as a read of the whole variable: what it holds
    /// is that value.
    pub(super) fn present_read<'v>(&mut self, value: &'v Rvalue) -> Option<PartRead<'v>> {
        let (local, operand, ty) = self.present_of(value)?;
        Some(PartRead {
            operand,
            part: self.part_at(&Place::Local(local))?,
            ty,
        })
    }

    /// Whether `dest = value` gives `dest` what a variable of the model holds, or a
    /// part of it, as it is.
    fn names_part(&self, dest: LocalId, value: &Rvalue) -> bool {
        if let Some((local, _, ty)) = self.present_of(value)
            && self.body.local_decl(dest).is_some_and(|decl| decl.ty == ty)
        {
            return self.is_open(local);
        }
        let (read, ty) = if let Rvalue::Use(operand) = value {
            let ty = operand
                .place()
                .and_then(|place| place_ty(self.source.mir, self.body, place));
            (Some(operand), ty)
        } else {
            self.item_of(value).map(|(it, _, ty)| (it, ty)).unzip()
        };
        let within = read
            .and_then(Operand::place)
            .and_then(|place| self.within(place));
        let Some((root, _)) = within else {
            return false;
        };
        ty.is_some() && ty == self.body.local_decl(dest).map(|decl| decl.ty) && self.is_open(root)
    }

    /// Whether the body alone decides what is in `local`.
    fn is_open(&self, local: LocalId) -> bool {
        self.closed.get(local.index()).is_some_and(Option::is_none)
    }

    /// The locals that can be references: the body alone gives each its values, and
    /// each time an element of a list, or each time a part of a variable. The two
    /// are different types in the generated code.
    pub(super) fn references(&self) -> HashSet<LocalId> {
        let mut elements = HashSet::new();
        let mut parts = HashSet::new();
        let mut others: HashSet<LocalId> = self.body.params.iter().copied().collect();
        for block in self.body.blocks {
            for statement in &block.statements {
                match statement.assigned_local().zip(statement.value()) {
                    Some((dest, value))
                        if named_element(self.source, self.body, dest, value).is_some()
                            || named_value(self.source, self.body, dest, value).is_some() =>
                    {
                        elements.insert(dest);
                    }
                    Some((dest, value)) if self.names_part(dest, value) => {
                        parts.insert(dest);
                    }
                    _ => others.extend(statement.defs()),
                }
                others.extend(yield_edges(statement).iter().filter_map(|it| it.defines));
            }
            let edges = block.terminator.iter().flat_map(Terminator::edges);
            others.extend(edges.filter_map(|edge| edge.defines));
        }
        let found = elements.symmetric_difference(&parts).copied();
        found
            .filter(|local| !others.contains(local) && self.is_open(*local))
            .collect()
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
