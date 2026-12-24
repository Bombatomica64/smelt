//! Which member reads can run a getter.
//!
//! A read of a class member declared `get x()` (a Python property) calls its
//! function, whether the class declares the getter or inherits it. An interface
//! stores a getter of the object literal or the class instance behind it, and
//! runs it on each read. An object literal with a `get` and no declared type is a
//! string-keyed record of erased values, and a read of any member of such a
//! record can call it.
//!
//! A read of a wholly erased value is not counted: an erased object rarely
//! carries a getter, and counting it would add an erased temporary to every read
//! ahead of one.

#![expect(
    clippy::redundant_pub_crate,
    reason = "read by the lowering and by the optimizer, outside this private module"
)]

use std::collections::HashSet;

use smelt_hir::{Symbol, Type, TypeId, TypeInterner};

use crate::{Body, Mir, Operand, Place};

/// The getters of one program.
#[derive(Debug, Default)]
pub(crate) struct Getters {
    /// The classes of the program.
    classes: HashSet<Symbol>,
    /// Each class with the name of a getter its instances have, and each
    /// interface with the name of a property an object literal computes.
    members: HashSet<(Symbol, Symbol)>,
    /// The name of every class getter. An interface property of that name can be
    /// answered by one.
    names: HashSet<Symbol>,
}

/// A class, its bases and the names of the instance getters it declares.
type DeclaredGetters = (Symbol, Vec<Symbol>, Vec<Symbol>);

impl Getters {
    /// Those of `krate`.
    pub(crate) fn of_hir(krate: &smelt_hir::Crate) -> Self {
        let classes = krate.items.iter().filter_map(|item| {
            let smelt_hir::Item::Class(class) = item else {
                return None;
            };
            let getters = class
                .descriptors
                .iter()
                .filter(|member| member.getter.is_some() && !member.is_static)
                .map(|member| member.name);
            Some((class.name, class.program_bases(), getters.collect()))
        });
        Self::of(classes.collect(), &krate.accessor_fields)
    }

    /// Those of `mir`.
    pub(crate) fn of_mir(mir: &Mir) -> Self {
        let classes = mir.classes.iter().map(|class| {
            let getters = class
                .descriptors
                .iter()
                .filter(|member| member.getter.is_some() && !member.is_static)
                .map(|member| member.name);
            let bases = class.base.iter().chain(&class.extra_bases).copied();
            (class.name, bases.collect(), getters.collect())
        });
        Self::of(classes.collect(), &mir.accessor_fields)
    }

    /// Those `classes` declare or inherit, and the `computed` interface properties.
    fn of(classes: Vec<DeclaredGetters>, computed: &[(Symbol, Symbol)]) -> Self {
        let mut members: HashSet<(Symbol, Symbol)> = classes
            .iter()
            .flat_map(|(class, _, getters)| getters.iter().map(|name| (*class, *name)))
            .collect();
        let names = members.iter().map(|(_, name)| *name).collect();
        // Each round hands the getters one class further down.
        loop {
            let inherited = classes
                .iter()
                .flat_map(|(class, bases, _)| {
                    members
                        .iter()
                        .filter(|(owner, _)| bases.contains(owner))
                        .map(|(_, name)| (*class, *name))
                        .collect::<Vec<_>>()
                })
                .filter(|getter| !members.contains(getter))
                .collect::<Vec<_>>();
            if inherited.is_empty() {
                break;
            }
            members.extend(inherited);
        }
        members.extend(computed);
        Self {
            classes: classes.into_iter().map(|(class, ..)| class).collect(),
            members,
            names,
        }
    }

    /// Whether a read of `member` of a value of type `receiver` can run a getter;
    /// `None` is a member whose name is computed.
    pub(crate) fn read_may_run(
        &self,
        types: &TypeInterner,
        receiver: TypeId,
        member: Option<Symbol>,
    ) -> bool {
        let present = smelt_hir::type_normalize::peel_optional(types, receiver).0;
        match types.get(present) {
            Some(Type::Class { name: owner, .. }) => member.is_some_and(|name| {
                self.members.contains(&(*owner, name))
                    || !self.classes.contains(owner) && self.names.contains(&name)
            }),
            Some(Type::Dict(key, value)) => {
                matches!(types.get(*key), Some(Type::String | Type::PyStr))
                    && matches!(types.get(*value), Some(Type::Unknown))
            }
            _ => false,
        }
    }

    /// Whether reading `operand` in `body` can run a getter.
    pub(crate) fn operand_may_run(
        &self,
        types: &TypeInterner,
        body: Body<'_>,
        operand: &Operand,
    ) -> bool {
        let (Operand::Copy(place) | Operand::Move(place)) = operand else {
            return false;
        };
        let (base, member) = match place {
            Place::Field { base, field } => (*base, Some(*field)),
            Place::Index { base, .. } => (*base, None),
            Place::Local(_) | Place::Global { .. } => return false,
        };
        body.local_decl(base)
            .is_some_and(|decl| self.read_may_run(types, decl.ty, member))
    }
}
