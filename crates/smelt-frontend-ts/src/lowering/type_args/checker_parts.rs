//! Which part of an instantiated checker type stands for each type parameter.
//!
//! The lowered types cannot say whether a parameter is `any` or `unknown`: both
//! lower to the erased type. The checker's can, part by part.

use std::collections::{HashMap, HashSet};
use std::mem::discriminant;

use smelt_ts_model::{TsTypeFacts, TsTypeId, TsTypeKind, model::TsSignature};

use crate::lowering::checker_types::{argument_type, checker_type_children};

/// The part of `actual` that stands for each type parameter of the generic
/// function type `declared`, by the parameter's name. A parameter in several
/// places takes the first, and the result only answers for one no parameter
/// has, as TypeScript infers it.
pub(super) fn type_param_parts(
    facts: &TsTypeFacts,
    declared: TsTypeId,
    actual: TsTypeId,
) -> HashMap<&str, TsTypeId> {
    let mut parts = Parts {
        facts,
        found: HashMap::new(),
        seen: HashSet::new(),
    };
    parts.pair(declared, actual);
    parts.found
}

/// The walk of [`type_param_parts`].
struct Parts<'facts> {
    /// The checker's types.
    facts: &'facts TsTypeFacts,
    /// What stands for each type parameter met so far.
    found: HashMap<&'facts str, TsTypeId>,
    /// The pairs already walked: checker types are cyclic.
    seen: HashSet<(TsTypeId, TsTypeId)>,
}

impl<'facts> Parts<'facts> {
    /// Pair the parts of `declared` with those of `actual`.
    fn pair(&mut self, declared: TsTypeId, actual: TsTypeId) {
        if !self.seen.insert((declared, actual)) {
            return;
        }
        let (Some(own), Some(given)) = (self.kind(declared), self.kind(actual)) else {
            return;
        };
        match (own, given) {
            (TsTypeKind::TypeParameter { name, .. }, _) => {
                self.found.entry(name).or_insert(actual);
            }
            (TsTypeKind::Union { members, .. }, _) => self.pair_union(members, actual, given),
            // `any` in place of a larger type stands for each of its parts.
            (_, TsTypeKind::Any) => {
                for part in self.parts_of(declared) {
                    self.pair(part, actual);
                }
            }
            (TsTypeKind::Object(object), TsTypeKind::Object(instance)) => {
                if let ([signature], [taken]) = (
                    object.call_signatures.as_slice(),
                    instance.call_signatures.as_slice(),
                ) {
                    self.pair_signature(signature, taken);
                }
                for property in &object.properties {
                    if let Some(taken) = instance
                        .properties
                        .iter()
                        .find(|taken| taken.name == property.name)
                    {
                        self.pair(property.ty, taken.ty);
                    }
                }
            }
            (TsTypeKind::Named { symbol, .. }, TsTypeKind::Named { symbol: other, .. })
                if symbol != other => {}
            _ if discriminant(own) == discriminant(given) => {
                let instance = checker_type_children(self.facts, actual);
                for (part, taken) in checker_type_children(self.facts, declared)
                    .into_iter()
                    .zip(instance)
                {
                    self.pair(part, taken);
                }
            }
            _ => {}
        }
    }

    /// Pair a union: each arm with a shape takes the member of that shape, and
    /// a bare parameter what is left.
    fn pair_union(&mut self, arms: &[TsTypeId], actual: TsTypeId, given: &TsTypeKind) {
        let mut left = match given {
            TsTypeKind::Union { members, .. } => members.clone(),
            _ => vec![actual],
        };
        left.retain(|member| !arms.contains(member));
        let (bare, shaped): (Vec<_>, Vec<_>) = arms
            .iter()
            .partition(|arm| matches!(self.kind(**arm), Some(TsTypeKind::TypeParameter { .. })));
        for &arm in shaped {
            let shape = self.kind(arm).map(discriminant);
            if let Some(index) = left
                .iter()
                .position(|member| self.kind(*member).map(discriminant) == shape)
            {
                self.pair(arm, left.remove(index));
            } else if matches!(given, TsTypeKind::Any) {
                self.pair(arm, actual);
            }
        }
        if let ([param], [rest]) = (bare.as_slice(), left.as_slice()) {
            self.pair(**param, *rest);
        }
    }

    /// Pair a signature's parameters by the arguments they take, then its result.
    /// A parameter of type `never` takes none, and says nothing of the other's.
    fn pair_signature(&mut self, declared: &TsSignature, actual: &TsSignature) {
        let arguments = declared.parameters.len().max(actual.parameters.len());
        for index in 0..arguments {
            if let Some(own) = argument_type(self.facts, declared, index)
                && let Some(given) = argument_type(self.facts, actual, index)
                && !matches!(self.kind(given), Some(TsTypeKind::Never))
            {
                self.pair(own, given);
            }
        }
        self.pair(declared.return_type, actual.return_type);
    }

    /// Every type directly inside `id`, its signatures' included.
    fn parts_of(&self, id: TsTypeId) -> Vec<TsTypeId> {
        let mut parts = Vec::new();
        if let Some(TsTypeKind::Object(object)) = self.kind(id) {
            for signature in &object.call_signatures {
                parts.extend(signature.parameters.iter().map(|param| param.ty));
                parts.push(signature.return_type);
            }
        }
        parts.extend(checker_type_children(self.facts, id));
        parts
    }

    /// The kind of `id`.
    fn kind(&self, id: TsTypeId) -> Option<&'facts TsTypeKind> {
        self.facts.types.get(id).map(|ty| &ty.kind)
    }
}
