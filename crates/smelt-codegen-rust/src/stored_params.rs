//! Which types have a value of a type parameter in them.
//!
//! `fn(T) -> T` names a parameter and holds none of its values: it takes one and
//! gives one when it is called. So does a record all of whose fields are such
//! functions, or name no parameter (`{ make?: (value: Date) => T; count: number }`).
//! What `undefined` found past the end of a list can be in is what holds a value
//! ([`crate::missing_flow`]).
#![expect(
    clippy::redundant_pub_crate,
    reason = "the walk of missing values asks this"
)]

use std::collections::HashSet;

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::Mir;

use crate::generic_bindings::collect_type_param_occurrences;

/// What a missing value is one of: a type parameter, or nothing the types say, as
/// in an erased place.
pub(crate) type Kind = Option<Symbol>;

/// The type parameters a value of type `ty` is of, or has values of in it, and
/// `None` where it can have an erased one.
pub(crate) fn stored_kinds(mir: &Mir, ty: TypeId) -> HashSet<Kind> {
    let mut stored = HashSet::new();
    Stored {
        mir,
        open: Vec::new(),
    }
    .add(ty, &mut stored);
    stored
}

/// Whether a value of type `ty` can be, or have in it, a function: one of its type
/// says so, or it is a record or an erased value.
pub(crate) fn may_hold_function(mir: &Mir, ty: TypeId) -> bool {
    match mir.types.get(ty) {
        Some(Type::Function(_) | Type::Class { .. } | Type::Unknown | Type::Mapped(_)) | None => {
            true
        }
        Some(other) => other.children().any(|child| may_hold_function(mir, child)),
    }
}

/// The walk over the fields of records.
struct Stored<'mir> {
    /// The program.
    mir: &'mir Mir,
    /// The records whose fields are being read.
    open: Vec<Symbol>,
}

impl Stored<'_> {
    /// Add the type parameters whose values a value of type `ty` has in it.
    fn add(&mut self, ty: TypeId, stored: &mut HashSet<Kind>) {
        match self.mir.types.get(ty) {
            Some(Type::TypeParam { name }) => {
                stored.insert(Some(*name));
            }
            Some(Type::Unknown) => {
                stored.insert(None);
            }
            Some(Type::Function(_)) | None => {}
            Some(Type::Class { name, args }) => self.add_record(*name, args, stored),
            Some(other) => {
                for child in other.children() {
                    self.add(child, stored);
                }
            }
        }
    }

    /// [`Self::add`] for the record `name` at the type arguments `args`.
    fn add_record(&mut self, name: Symbol, args: &[TypeId], stored: &mut HashSet<Kind>) {
        // The fields of a class another one extends are not all it has, and a
        // record met again in its own fields can have its arguments swapped there.
        if self.open.contains(&name) {
            return;
        }
        if !self.declares_all_fields(name) {
            let mut named = HashSet::new();
            for arg in args {
                collect_type_param_occurrences(self.mir, *arg, &mut named);
            }
            stored.extend(named.into_iter().map(Some));
            stored.insert(None);
            return;
        }
        self.open.push(name);
        let mut own = HashSet::new();
        for field in crate::classify::record_fields(self.mir, name) {
            self.add(field.ty, &mut own);
        }
        let declared = crate::structural_views::record_type_params(self.mir, name);
        for param in own {
            let given = declared
                .iter()
                .position(|candidate| Some(*candidate) == param)
                .map(|at| args.get(at));
            match given {
                Some(Some(arg)) => self.add(*arg, stored),
                // A default the record's name leaves out, or a parameter of the
                // function a class is declared in.
                Some(None) | None => {
                    stored.insert(param);
                }
            }
        }
        self.open.pop();
    }

    /// Whether the fields of the record `name` are all an object of it has.
    fn declares_all_fields(&self, name: Symbol) -> bool {
        (self.mir.has_class(name) || self.mir.has_interface(name))
            && !self
                .mir
                .classes
                .iter()
                .any(|class| class.base == Some(name) || class.extra_bases.contains(&name))
    }
}
