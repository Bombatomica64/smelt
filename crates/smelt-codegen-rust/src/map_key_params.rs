//! The type parameters that key a map, or a Python set.
//!
//! A `SmeltJsMap<K, V>` compares its keys by JavaScript key equality, so what
//! reads or writes one at a type parameter `K` needs `K: SmeltKey`. A
//! class or interface needs it for a parameter one of its fields keys a map
//! by, and so does what is generic over a parameter it hands to such a type:
//! `class Defaults<K, V> extends Registry<K, V>`, a field `held: Registry<K, V>`,
//! a function that holds a `Registry<K, V>`.

#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal module: `pub(crate)` states the visibility the items really have"
)]

use smelt_hir::{Step, Symbol, Type, TypeId, TypeParamDef};
use smelt_mir::{Mir, MirClass, MirInterface};

use crate::generic_bindings::type_param_occurs;

/// Whether an instance of `class` keys a map by its type parameter `name`.
pub(crate) fn class_type_param_used_as_map_key(mir: &Mir, class: &MirClass, name: Symbol) -> bool {
    KeySearch::new(mir).class(class, name)
}

/// Whether a value of `interface` keys a map by its type parameter `name`.
pub(crate) fn interface_type_param_used_as_map_key(
    mir: &Mir,
    interface: &MirInterface,
    name: Symbol,
) -> bool {
    KeySearch::new(mir).interface(interface, name)
}

/// Whether a value of type `ty` keys a map by the type parameter `name`: in
/// the key of a map anywhere in `ty`, or as the argument of a class or
/// interface that keys a map by that parameter of its own.
pub(crate) fn type_param_in_dict_key(mir: &Mir, ty: TypeId, name: Symbol) -> bool {
    KeySearch::new(mir).ty(ty, name)
}

/// The type a container of Python's `collections`, the class `owner` at `args`,
/// is keyed by. It hashes its keys as a `dict` does.
pub(crate) fn python_key(mir: &Mir, owner: Symbol, args: &[TypeId]) -> Option<TypeId> {
    let class = mir
        .symbols
        .get(owner)
        .and_then(smelt_stdlib::typescript_stdlib_class)?;
    matches!(
        class,
        smelt_stdlib::StdlibClass::PyCounter
            | smelt_stdlib::StdlibClass::PyDefaultDict
            | smelt_stdlib::StdlibClass::PyOrderedDict
    )
    .then(|| args.first().copied())?
}

/// One search, which visits each parameter of a declaration once: a class may
/// hold a value of its own type.
struct KeySearch<'a> {
    /// The program searched.
    mir: &'a Mir,
    /// The declarations and parameters already visited.
    visited: Vec<(Symbol, Symbol)>,
    /// Whether a set of a type parameter asks its members for their key: a
    /// Python one does. In JavaScript they meet erased.
    sets_find_by_key: bool,
}

impl<'a> KeySearch<'a> {
    /// A search of `mir` that has visited nothing.
    fn new(mir: &'a Mir) -> Self {
        Self {
            mir,
            visited: Vec::new(),
            sets_find_by_key: crate::stdlib::is_python(mir),
        }
    }

    /// Record the visit of parameter `name` of `owner`; `false` for a second.
    fn enters(&mut self, owner: Symbol, name: Symbol) -> bool {
        let fresh = !self.visited.contains(&(owner, name));
        if fresh {
            self.visited.push((owner, name));
        }
        fresh
    }

    /// [`class_type_param_used_as_map_key`].
    fn class(&mut self, class: &'a MirClass, name: Symbol) -> bool {
        self.enters(class.name, name)
            && (class.fields.iter().any(|field| self.ty(field.ty, name))
                || class
                    .base
                    .is_some_and(|base| self.nominal(base, &class.base_args, name)))
    }

    /// [`interface_type_param_used_as_map_key`].
    fn interface(&mut self, interface: &'a MirInterface, name: Symbol) -> bool {
        self.enters(interface.name, name)
            && (interface.fields.iter().any(|field| self.ty(field.ty, name))
                || interface
                    .extends
                    .iter()
                    .any(|heritage| self.nominal(heritage.parent, &heritage.args, name)))
    }

    /// [`type_param_in_dict_key`].
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "a walk names the types it is about"
    )]
    fn ty(&mut self, ty: TypeId, name: Symbol) -> bool {
        let mir = self.mir;
        mir.types.search(ty, |_, kind| match kind {
            Type::Dict(key, value) | Type::JsMap(key, value) => {
                if type_param_occurs(mir, *key, name) {
                    Step::Found
                } else {
                    Step::Each(vec![*value])
                }
            }
            Type::Set(member) if self.sets_find_by_key => {
                Step::found(type_param_occurs(mir, *member, name))
            }
            Type::Class { name: owner, args } => Step::found_or_into(
                python_key(mir, *owner, args).is_some_and(|key| type_param_occurs(mir, key, name))
                    || self.nominal(*owner, args, name),
            ),
            _ => Step::Into,
        })
    }

    /// Whether the declaration `owner`, at the type arguments `args`, keys a
    /// map by a parameter whose argument names `name`.
    fn nominal(&mut self, owner: Symbol, args: &[TypeId], name: Symbol) -> bool {
        let mir = self.mir;
        let named = |params: &'a [TypeParamDef]| {
            params
                .iter()
                .zip(args)
                .filter(|(_, arg)| type_param_occurs(mir, **arg, name))
                .map(|(param, _)| param.name)
                .collect::<Vec<_>>()
        };
        if let Some(class) = mir.class_named(owner) {
            return named(&class.type_params)
                .into_iter()
                .any(|param| self.class(class, param));
        }
        mir.interface_named(owner).is_some_and(|interface| {
            named(&interface.type_params)
                .into_iter()
                .any(|param| self.interface(interface, param))
        })
    }
}
