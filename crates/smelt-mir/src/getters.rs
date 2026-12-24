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
    /// The interfaces and object shapes of the program.
    interfaces: HashSet<Symbol>,
    /// Each class with the name of a getter an instance of it or of a subclass
    /// has, and each interface with the name of a property an object literal
    /// computes. A host class is here only when a class of the program extends it.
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
        let interfaces = krate.items.iter().filter_map(|item| {
            if let smelt_hir::Item::Interface(interface) = item {
                Some(interface.name)
            } else {
                None
            }
        });
        Self::of(
            &classes.collect::<Vec<_>>(),
            interfaces.collect(),
            &krate.accessor_fields,
        )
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
        Self::of(
            &classes.collect::<Vec<_>>(),
            mir.interfaces.iter().map(|shape| shape.name).collect(),
            &mir.accessor_fields,
        )
    }

    /// Those `classes` declare or inherit, and the `computed` properties of the
    /// `interfaces`.
    fn of(
        classes: &[DeclaredGetters],
        interfaces: HashSet<Symbol>,
        computed: &[(Symbol, Symbol)],
    ) -> Self {
        let declared: HashSet<(Symbol, Symbol)> = classes
            .iter()
            .flat_map(|(class, _, getters)| getters.iter().map(|name| (*class, *name)))
            .collect();
        let names = declared.iter().map(|(_, name)| *name).collect();
        let edges = || {
            classes
                .iter()
                .flat_map(|(class, bases, _)| bases.iter().map(|base| (*class, *base)))
        };
        let inherited = along(
            declared.clone(),
            &edges()
                .map(|(class, base)| (base, class))
                .collect::<Vec<_>>(),
        );
        // A value of a class can be an instance of a subclass that has the getter.
        let overriding = along(declared, &edges().collect::<Vec<_>>());
        Self {
            interfaces,
            members: inherited
                .into_iter()
                .chain(overriding)
                .chain(computed.iter().copied())
                .collect(),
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
        if let Some(Type::Class { name: owner, .. }) = types.get(present) {
            return member.is_some_and(|name| {
                self.members.contains(&(*owner, name))
                    || self.interfaces.contains(owner) && self.names.contains(&name)
            });
        }
        if let Some(Type::Dict(key, value)) = types.get(present) {
            return matches!(types.get(*key), Some(Type::String | Type::PyStr))
                && matches!(types.get(*value), Some(Type::Unknown));
        }
        false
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

/// `getters`, and each handed on from the first class of an edge to the second,
/// as far as the edges lead.
fn along(
    mut getters: HashSet<(Symbol, Symbol)>,
    edges: &[(Symbol, Symbol)],
) -> HashSet<(Symbol, Symbol)> {
    let mut fresh: Vec<_> = getters.iter().copied().collect();
    while let Some((owner, name)) = fresh.pop() {
        for (_, next) in edges.iter().filter(|(from, _)| *from == owner) {
            if getters.insert((*next, name)) {
                fresh.push((*next, name));
            }
        }
    }
    getters
}
