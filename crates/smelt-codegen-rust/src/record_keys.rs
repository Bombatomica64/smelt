//! The type parameters a Python program uses only at record keys.
//!
//! A Python `dict[str, int]` is a `SmeltRecord<String, _>`, and so is one keyed
//! by an integer, a boolean or a tuple of these. A generic class or function
//! that holds a `dict[K, V]` has to spell the same container, or its dict could
//! not be read as the `dict[str, int]` it is. Which container that is depends on
//! what `K` stands for, so it is decided over the whole program: when every
//! instantiation of `K` is a record key, `dict[K, V]` is a `SmeltRecord<K, V>`
//! and `K` carries the bounds a record key needs ([`RecordKeys::bounds`]), which each of
//! those instantiations meets. A `K` that also stands for another type keeps the
//! `SmeltJsMap` a generic key has everywhere else. A `Counter[K]`, a
//! `defaultdict[K, V]` and an `OrderedDict[K, V]` ask the same of their keys.
//!
//! JavaScript spells its objects and its `Map`s differently, so only a program
//! written in Python is planned.
#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-visible items are shared with the runtime demand and the emitter"
)]

use std::collections::HashSet;

use smelt_hir::{Language, Symbol, Type, TypeId, TypeInterner};
use smelt_mir::shared_storage::{dict_key_uses_js_key_map, dict_key_uses_smelt_record};
use smelt_mir::{Callee, Mir, Operand, Terminator};

use crate::generic_bindings::{
    TypeParamBinding, collect_bindings_from_types_in_scope, literal_type,
};
use crate::reachable_types::ReachableTypes;

/// The Rust bounds of a type parameter that keys a `SmeltRecord`.
const KEY_BOUNDS: &str = "Eq + ::std::hash::Hash + SmeltPropertyKey";
/// The same where a set or a container of `collections` is keyed by a type
/// parameter too.
const COLLECTION_KEY_BOUNDS: &str = "Eq + ::std::hash::Hash + SmeltPropertyKey + SmeltKey";

/// The program's type parameters that stand only for record keys and end up
/// keying a dict (module docs).
#[derive(Debug, Default)]
pub(crate) struct RecordKeys {
    /// Those that key a dict, or are given for one that does.
    keys: HashSet<Symbol>,
    /// Whether a set or a container of `collections` is keyed by a type parameter.
    keys_a_collection: bool,
}

impl RecordKeys {
    /// Decides `mir`'s record-key type parameters.
    pub(crate) fn of(mir: &Mir) -> Self {
        let in_python = mir
            .functions
            .iter()
            .all(|function| function.language == Language::Python);
        let mut keys = HashSet::new();
        let mut collection_keys = HashSet::new();
        for ty in mir.types.all() {
            if let Type::Dict(key, _) = ty {
                key_params(&mir.types, *key, &mut keys);
            }
            if let Type::Set(member) = ty {
                key_params(&mir.types, *member, &mut collection_keys);
            }
            if let Type::Class { name, args } = ty
                && let Some(key) = crate::map_key_params::python_key(mir, *name, args)
            {
                key_params(&mir.types, key, &mut collection_keys);
            }
        }
        if !in_python || keys.is_empty() {
            return Self::default();
        }
        let given = Instantiations::of(mir);
        given.spread_to_sources(&mir.types, &mut keys);
        given.keep_record_keys(&mir.types, &mut keys);
        Self {
            keys,
            keys_a_collection: !collection_keys.is_empty(),
        }
    }

    /// The Rust bounds of a parameter that keys a `SmeltRecord`.
    pub(crate) const fn bounds(&self) -> &'static str {
        if self.keys_a_collection {
            COLLECTION_KEY_BOUNDS
        } else {
            KEY_BOUNDS
        }
    }

    /// Whether `name` keys a `SmeltRecord` and so carries [`Self::bounds`].
    pub(crate) fn contains(&self, name: Symbol) -> bool {
        self.keys.contains(&name)
    }

    /// Whether a dict keyed by `key_ty` is a `SmeltRecord`.
    pub(crate) fn use_smelt_record(&self, types: &TypeInterner, key_ty: TypeId) -> bool {
        is_record_key(types, key_ty, &self.keys)
    }

    /// Whether a dict keyed by `key_ty` is a `SmeltJsMap`.
    pub(crate) fn use_js_key_map(&self, types: &TypeInterner, key_ty: TypeId) -> bool {
        !self.use_smelt_record(types, key_ty) && dict_key_uses_js_key_map(types, key_ty)
    }
}

/// Whether `ty` is a record key when each of `params` is one.
fn is_record_key(types: &TypeInterner, ty: TypeId, params: &HashSet<Symbol>) -> bool {
    match types.get(ty) {
        Some(Type::TypeParam { name }) => params.contains(name),
        Some(Type::Tuple(items)) => {
            (1..=6).contains(&items.len())
                && items.iter().all(|item| is_record_key(types, *item, params))
        }
        _ => dict_key_uses_smelt_record(types, ty),
    }
}

/// Adds the type parameters the key type `ty` is made of: itself, or the
/// members of a tuple.
fn key_params(types: &TypeInterner, ty: TypeId, found: &mut HashSet<Symbol>) {
    match types.get(ty) {
        Some(Type::TypeParam { name }) => {
            found.insert(*name);
        }
        Some(Type::Tuple(items)) => {
            for item in items {
                key_params(types, *item, found);
            }
        }
        _ => {}
    }
}

/// What the program gives for each type parameter. `None` stands for a type
/// the call does not say.
#[derive(Default)]
struct Instantiations {
    /// Each parameter with a type given for it.
    given: Vec<(Symbol, Option<TypeId>)>,
}

impl Instantiations {
    /// Reads them off every class type the program spells and every call of a
    /// generic function.
    fn of(mir: &Mir) -> Self {
        let mut found = Self::default();
        for ty in ReachableTypes::of(mir).ids() {
            if let Some(Type::Class { name, args }) = mir.types.get(ty)
                && let Some(class) = crate::classes::find_class(mir, *name)
            {
                for (at, param) in class.type_params.iter().enumerate() {
                    found.add(param.name, args.get(at).copied());
                }
            }
        }
        for body in mir.bodies() {
            for block in body.blocks {
                if let Some(Terminator::Call {
                    callee: Callee::Static(target, _),
                    args,
                    dest,
                    ..
                }) = &block.terminator
                {
                    found.add_call(mir, *target, &body, args, *dest);
                }
            }
        }
        found
    }

    /// Records that `ty` is given for `param`.
    fn add(&mut self, param: Symbol, ty: Option<TypeId>) {
        self.given.push((param, ty));
    }

    /// Records what one call of `target` gives for its own type parameters.
    fn add_call(
        &mut self,
        mir: &Mir,
        target: smelt_mir::FuncId,
        body: &smelt_mir::MirBody<'_>,
        args: &[Operand],
        dest: smelt_mir::LocalId,
    ) {
        let Some(function) = mir.function(target) else {
            return;
        };
        if function.type_params.is_empty() {
            return;
        }
        let names: Vec<Symbol> = function
            .type_params
            .iter()
            .map(|param| param.name)
            .collect();
        let slots = function.params.iter().zip(args).filter_map(|(param, arg)| {
            let slot = function.as_mir_body().local_decl(*param)?.ty;
            let given = match arg {
                Operand::Const(literal) => literal_type(mir, Language::Python, literal),
                Operand::Copy(_) | Operand::Move(_) => {
                    smelt_mir::int_bools::operand_ty(mir, *body, arg)
                }
            };
            Some((slot, given))
        });
        let (declared, actual): (Vec<_>, Vec<_>) = slots
            .chain([(
                function.return_ty,
                body.local_decl(dest).map(|local| local.ty),
            )])
            .unzip();
        let everywhere = mir
            .types
            .all()
            .iter()
            .filter_map(|ty| {
                if let Type::TypeParam { name } = ty {
                    Some(*name)
                } else {
                    None
                }
            })
            .collect();
        let bindings = collect_bindings_from_types_in_scope(
            mir,
            &names,
            &declared,
            &actual,
            &everywhere,
            &|_| false,
        );
        for name in names {
            self.add(
                name,
                match bindings.get(name) {
                    Some(TypeParamBinding::Concrete(ty)) => Some(ty),
                    _ => None,
                },
            );
        }
    }

    /// Adds to `keys` every parameter given, bare or in a tuple, for one of
    /// them: its values become keys there.
    fn spread_to_sources(&self, types: &TypeInterner, keys: &mut HashSet<Symbol>) {
        let mut before = 0;
        while keys.len() != before {
            before = keys.len();
            for (param, given) in &self.given {
                if let Some(ty) = given
                    && keys.contains(param)
                {
                    key_params(types, *ty, keys);
                }
            }
        }
    }

    /// Drops from `keys` every parameter given something that is not a record
    /// key, until none is.
    fn keep_record_keys(&self, types: &TypeInterner, keys: &mut HashSet<Symbol>) {
        let mut before = usize::MAX;
        while keys.len() != before {
            before = keys.len();
            for (param, given) in &self.given {
                if !given.is_some_and(|ty| is_record_key(types, ty, keys)) {
                    keys.remove(param);
                }
            }
        }
    }
}
