//! The type arguments calls state, walked apart from the types values have.
//!
//! [`TypeArguments`] says what a callee's type parameters are at one call. It
//! names types without a value being held at them, so it is not one of the
//! positions [`crate::type_positions`] lists: what the program defines and
//! decides from the types it holds must not depend on it. A pass that rewrites
//! the program's types rewrites the stated ones through this module, where a
//! type it has to add is mentioned, not spelled
//! ([`TypeInterner::set_mentioning`]).
//!
//! A frontend states the arguments of the signature the source resolved, by
//! parameter name; lowering finds the function that signature runs. The two
//! lists can differ: the frontend adds parameters the source does not have (an
//! implicit parameter for `any`), and the source can instantiate an overload.
//! [`align_type_arguments`] writes each call's arguments in its callee's order,
//! with a reason for each one the source does not state, so every later reader
//! can take the list as it is and the validator can check it.

use std::collections::{HashMap, HashSet};

use smelt_hir::{Symbol, Type, TypeArguments, TypeId, TypeInterner, TypeParamDef};

use crate::{BasicBlock, Callee, FuncId, Mir, MirFunction, Rvalue, Terminator};

impl Rvalue {
    /// The type arguments this operation states for the item it calls by name;
    /// `None` for one that calls none.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "recognises the rvalues that call an item by name; no other carries type arguments"
    )]
    #[must_use]
    pub const fn type_args(&self) -> Option<&TypeArguments> {
        match self {
            Self::BoundMethod { type_args, .. }
            | Self::UnionMethod { type_args, .. }
            | Self::OptionalMethod { type_args, .. }
            | Self::StaticDispatch { type_args, .. } => Some(type_args),
            _ => None,
        }
    }

    /// [`Self::type_args`], to rewrite.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "recognises the rvalues that call an item by name; no other carries type arguments"
    )]
    const fn type_args_mut(&mut self) -> Option<&mut TypeArguments> {
        match self {
            Self::BoundMethod { type_args, .. }
            | Self::UnionMethod { type_args, .. }
            | Self::OptionalMethod { type_args, .. }
            | Self::StaticDispatch { type_args, .. } => Some(type_args),
            _ => None,
        }
    }
}

/// What rewrites one list of type arguments, told the callee where the call
/// names one function.
type RewriteStated<'run> = &'run mut dyn FnMut(&mut TypeArguments, Option<FuncId>);

/// Give `rewrite` every list of type arguments stated in `blocks`.
fn for_each_stated(blocks: &mut [BasicBlock], rewrite: RewriteStated<'_>) {
    for block in blocks {
        for value in block
            .statements
            .iter_mut()
            .filter_map(crate::Statement::value_mut)
        {
            if let Some(type_args) = value.type_args_mut() {
                rewrite(type_args, None);
            }
        }
        if let Some(Terminator::Call { callee, .. }) = &mut block.terminator {
            match callee {
                Callee::Static(function, type_args) => rewrite(type_args, Some(*function)),
                Callee::Op(op, _) => {
                    if let Some(type_args) = op.type_args_mut() {
                        rewrite(type_args, None);
                    }
                }
                Callee::Indirect(_) | Callee::Builtin(_) | Callee::BaseInit(_) => {}
            }
        }
    }
}

/// Rewrite every type argument stated in `function`'s body.
pub fn map_type_arguments(function: &mut MirFunction, map: impl FnMut(TypeId) -> TypeId) {
    map_stated_types(&mut function.blocks, map);
}

/// Rewrite every type argument stated in `blocks`.
#[expect(
    clippy::redundant_pub_crate,
    reason = "shared with the lowering passes, and with no other crate"
)]
pub(crate) fn map_stated_types(blocks: &mut [BasicBlock], mut map: impl FnMut(TypeId) -> TypeId) {
    for_each_stated(blocks, &mut |type_args, _| {
        type_args.map(&mut map);
    });
}

impl Mir {
    /// The types that the program names, with all that they are made of. A type that is
    /// in the table and not here is one a pass only asked about.
    #[must_use]
    pub fn named_types(&mut self) -> HashSet<TypeId> {
        let mut pending = Vec::new();
        self.visit_types(&mut |ty| pending.push(ty));
        self.map_type_arguments(|_, ty| {
            pending.push(ty);
            ty
        });
        let mut named = HashSet::new();
        while let Some(ty) = pending.pop() {
            if named.insert(ty)
                && let Some(kind) = self.types.get(ty)
            {
                pending.extend(kind.children());
            }
        }
        named
    }

    /// Rewrite every type argument the program states, with access to the type
    /// table, where a type `map` adds is mentioned.
    pub fn map_type_arguments(&mut self, mut map: impl FnMut(&mut TypeInterner, TypeId) -> TypeId) {
        let types = &mut self.types;
        let before = types.set_mentioning(true);
        let mut rewrite = |type_args: &mut TypeArguments, _| type_args.map(|ty| map(types, ty));
        for function in &mut self.functions {
            for_each_stated(&mut function.blocks, &mut rewrite);
        }
        for closure in &mut self.closures {
            for_each_stated(&mut closure.blocks, &mut rewrite);
        }
        self.types.set_mentioning(before);
    }

    /// State one type argument per type parameter of the callee, in its order,
    /// at every static call. A pass that changes the type parameters a function
    /// declares runs it again.
    pub fn align_type_arguments(&mut self) {
        let generic: HashMap<FuncId, Vec<TypeParamDef>> = self
            .functions
            .iter()
            .map(|function| (function.id, self.own_type_params(function)))
            .filter(|(_, params)| !params.is_empty())
            .map(|(id, params)| (id, params.to_vec()))
            .collect();
        let (types, symbols) = (&self.types, &self.symbols);
        let mut align = |type_args: &mut TypeArguments, callee: Option<FuncId>| {
            if let Some(target) = callee {
                *type_args = generic.get(&target).map_or_else(
                    || TypeArguments::Each(Vec::new()),
                    |params| type_args.for_params(params, types, symbols),
                );
            }
        };
        for function in &mut self.functions {
            for_each_stated(&mut function.blocks, &mut align);
        }
        for closure in &mut self.closures {
            for_each_stated(&mut closure.blocks, &mut align);
        }
    }
}

/// Substitute type parameters through `ty`, interning every rewritten layer.
///
/// Mirrors the emitter's read-only `substitute_type_params_in_type`, except
/// that this side may intern: a substituted layer that does not exist yet is
/// added rather than silently answering the unsubstituted type.
#[expect(
    clippy::redundant_pub_crate,
    reason = "shared by lowering and the stray property analysis, and by no other crate"
)]
pub(crate) fn substitute_and_intern(
    types: &mut TypeInterner,
    ty: TypeId,
    substitutions: &HashMap<Symbol, TypeId>,
) -> TypeId {
    let Some(kind) = types.get(ty).cloned() else {
        return ty;
    };
    if let Type::TypeParam { name } = kind {
        return substitutions.get(&name).copied().unwrap_or(ty);
    }
    let Some(substituted) =
        kind.try_map_children(|child| Some(substitute_and_intern(types, child, substitutions)))
    else {
        return ty;
    };
    types.intern(substituted)
}

/// [`substitute_and_intern`] through a shared reference.
#[expect(
    clippy::redundant_pub_crate,
    reason = "shared with the index of the program, and with no other crate"
)]
pub(crate) fn substitute_late(
    types: &TypeInterner,
    ty: TypeId,
    substitutions: &HashMap<Symbol, TypeId>,
) -> TypeId {
    let Some(kind) = types.get(ty) else {
        return ty;
    };
    if let Type::TypeParam { name } = kind {
        return substitutions.get(name).copied().unwrap_or(ty);
    }
    match kind.try_map_children(|child| Some(substitute_late(types, child, substitutions))) {
        Some(stated) if stated != *kind => types.intern_late(stated),
        _ => ty,
    }
}
