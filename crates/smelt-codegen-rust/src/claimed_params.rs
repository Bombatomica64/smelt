//! Values a function only claims to be of a type parameter.
//!
//! `cloneDeepWithImpl<T>(value: any, .., answer: (value: any) => any): T`
//! returns what the callback answered: `T` is what the source says of that
//! value, and nothing checked it. A caller that keeps its own `T` would convert
//! the result to the type its caller chose, which loses what does not fit there
//! (`{ a: number }` that holds the `null` the callback gave). So a function
//! that hands such a callback to an erased function that claims its result
//! stays erased too, and passes the value on as it is.
//!
//! Without a callback of that kind the callee has only the values it was given,
//! and what it makes of them is of the types they had.
//!
//! What is claimed is read from the bodies and the calls between them, before
//! anything is decided; whether the callee is erased is the decision's part
//! (`crate::emitter`, `generic_decision`).
#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-visible items are shared with the emitter"
)]

use std::collections::{BTreeMap, HashSet};

use smelt_hir::{Symbol, Type, TypeArgumentValue, TypeArguments, TypeId};
use smelt_mir::{
    BodyOwner, Callee, FuncId, LocalDecl, LocalId, Mir, MirBody, MirFunction, Operand, Rvalue,
    Statement, Terminator,
};

use crate::generic_bindings::type_param_occurs;
use crate::generic_lifting::{is_absent_constant, type_mentions_erasure, type_mentions_unknown};
use crate::type_param_uses::{base_local, closures_made, slot_ty};

/// A call that gives a slot of the caller's parameter what the callee returns
/// as one of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ClaimedResult {
    /// The caller's parameter.
    pub(crate) param: Symbol,
    /// The function called.
    pub(crate) callee: FuncId,
    /// The parameter of the callee its result is of.
    pub(crate) returned: Symbol,
}

/// For each function, the calls whose result may only be claimed to be of one
/// of its type parameters.
pub(crate) fn claimed_results(mir: &Mir) -> BTreeMap<FuncId, Vec<ClaimedResult>> {
    let mut claimed: HashSet<(FuncId, Symbol)> = HashSet::new();
    let mut results: BTreeMap<FuncId, Vec<ClaimedResult>> = BTreeMap::new();
    for function in &mir.functions {
        for param in &function.type_params {
            if claims_values(mir, function, param.name) {
                claimed.insert((function.id, param.name));
            }
        }
        let calls = bodies(mir, function)
            .flat_map(|body| results_taken(mir, function, body))
            .collect::<Vec<_>>();
        if !calls.is_empty() {
            results.insert(function.id, calls);
        }
    }
    // A result handed on is claimed by the function that hands it on too.
    loop {
        let known = claimed.len();
        for (function, calls) in &results {
            for call in calls {
                if claimed.contains(&(call.callee, call.returned)) {
                    claimed.insert((*function, call.param));
                }
            }
        }
        if claimed.len() == known {
            break;
        }
    }
    for calls in results.values_mut() {
        calls.retain(|call| claimed.contains(&(call.callee, call.returned)));
    }
    results.retain(|_, calls| !calls.is_empty());
    results
}

/// Whether `function` puts a value that is none of its type parameter `param`
/// where a type says one is.
fn claims_values(mir: &Mir, function: &MirFunction, param: Symbol) -> bool {
    bodies(mir, function).any(|body| claims(mir, function, body, param))
}

/// Whether `function` claims a value to be of its type parameter `param` and is
/// given a callback that may answer any value, so that the value may be what
/// the callback answered.
pub(crate) fn claims_an_answer(mir: &Mir, function: &MirFunction, param: Symbol) -> bool {
    function
        .params
        .iter()
        .filter_map(|given| function.locals.get(given.index()))
        .any(|given| answers_erased(mir, given.ty))
        && claims_values(mir, function, param)
}

/// The body of `function` and those of the closures in it.
fn bodies<'mir>(
    mir: &'mir Mir,
    function: &'mir MirFunction,
) -> impl Iterator<Item = MirBody<'mir>> {
    let mut seen = HashSet::new();
    let mut pending = vec![function.as_mir_body()];
    std::iter::from_fn(move || {
        let body = pending.pop()?;
        for id in closures_made(body.blocks) {
            if seen.insert(id) {
                pending.extend(mir.body(BodyOwner::Closure(id)));
            }
        }
        Some(body)
    })
}

/// Whether `body`, of `function`, puts a value that is none of `param` where
/// its type says one is.
fn claims(mir: &Mir, function: &MirFunction, body: MirBody<'_>, param: Symbol) -> bool {
    let slots = Slots {
        mir,
        locals: body.locals,
        param,
    };
    body.blocks.iter().any(|block| {
        let returned = match &block.terminator {
            Some(Terminator::Return(value)) => returned_ty(mir, function, body.owner)
                .is_some_and(|ty| slots.claimed_at(ty, &slots.types_read([value]))),
            _ => false,
        };
        returned
            || block.statements.iter().any(|statement| {
                let (Statement::Assign { value, .. } | Statement::AssignPlace { value, .. }) =
                    statement
                else {
                    return false;
                };
                slot_ty(mir, body.locals, statement).is_some_and(|ty| slots.filled_by(ty, value))
            })
    })
}

/// What the body `owner`, of `function` or a closure in it, returns.
fn returned_ty(mir: &Mir, function: &MirFunction, owner: BodyOwner) -> Option<TypeId> {
    match owner {
        BodyOwner::Function(_) => Some(function.return_ty),
        BodyOwner::Closure(id) => mir
            .closures
            .get(id.index())
            .map(|closure| closure.return_ty),
    }
}

/// The slots of one body, for one type parameter.
struct Slots<'a> {
    /// The program.
    mir: &'a Mir,
    /// The body's locals.
    locals: &'a [LocalDecl],
    /// The type parameter.
    param: Symbol,
}

impl Slots<'_> {
    /// The type of `local`.
    fn ty(&self, local: LocalId) -> Option<TypeId> {
        self.locals.get(local.index()).map(|decl| decl.ty)
    }

    /// Whether `value` claims to be of the parameter in a slot of type `slot`.
    /// Making a closure claims nothing: what its body returns may.
    fn filled_by(&self, slot: TypeId, value: &Rvalue) -> bool {
        if matches!(value, Rvalue::Closure { .. }) {
            return false;
        }
        let mut read = Vec::new();
        value.reads(|operand| read.extend(self.types_read([operand])));
        self.claimed_at(slot, &read)
    }

    /// The type of the local each of `operands` reads, `None` for a constant
    /// or a global. An absent value is no read: it claims nothing.
    fn types_read<'o>(
        &self,
        operands: impl IntoIterator<Item = &'o Operand>,
    ) -> Vec<Option<TypeId>> {
        operands
            .into_iter()
            .filter(|operand| !is_absent_constant(operand))
            .map(|operand| base_local(operand).and_then(|local| self.ty(local)))
            .collect()
    }

    /// Whether a slot of type `slot` holds the parameter while nothing `read`
    /// does. A container made of plain values holds none yet.
    fn claimed_at(&self, slot: TypeId, read: &[Option<TypeId>]) -> bool {
        if !type_param_occurs(self.mir, slot, self.param) {
            return false;
        }
        let payload = smelt_hir::type_normalize::peel_optional(&self.mir.types, slot).0;
        let bare = matches!(self.mir.types.get(payload), Some(Type::TypeParam { .. }));
        let known = || read.iter().copied().flatten();
        !known().any(|ty| type_param_occurs(self.mir, ty, self.param))
            && (bare && !read.is_empty()
                || known().any(|ty| type_mentions_erasure(self.mir, ty, self.param)))
    }
}

/// Whether `ty` is a function, optional or not, whose result may be any value.
fn answers_erased(mir: &Mir, ty: TypeId) -> bool {
    let payload = smelt_hir::type_normalize::peel_optional(&mir.types, ty).0;
    matches!(mir.types.get(payload), Some(Type::Function(function))
        if type_mentions_unknown(mir, function.return_ty))
}

/// The calls in `body`, of `function`, whose result is of one of its type
/// parameters because it is of one of the callee's, and that hand the callee a
/// callback that answers any value.
fn results_taken(mir: &Mir, function: &MirFunction, body: MirBody<'_>) -> Vec<ClaimedResult> {
    let mut taken = Vec::new();
    for block in body.blocks {
        let Some(Terminator::Call {
            callee: Callee::Static(id, stated),
            args,
            dest,
            ..
        }) = &block.terminator
        else {
            continue;
        };
        let Some(callee) = mir.function(*id) else {
            continue;
        };
        // Where the source states no type, the result's own slot says it; an
        // erased one says that it may be any.
        let dest_ty = body.locals.get(dest.index()).map(|decl| decl.ty);
        let answered = args
            .iter()
            .filter_map(base_local)
            .filter_map(|local| body.locals.get(local.index()))
            .any(|decl| answers_erased(mir, decl.ty));
        if !answered {
            continue;
        }
        for param in &function.type_params {
            taken.extend(
                callee
                    .type_params
                    .iter()
                    .filter(|own| {
                        type_param_occurs(mir, callee.return_ty, own.name)
                            && given_at(mir, callee, stated, own.name)
                                .or(dest_ty)
                                .is_some_and(|ty| {
                                    type_param_occurs(mir, ty, param.name)
                                        || type_mentions_unknown(mir, ty)
                                })
                    })
                    .map(|own| ClaimedResult {
                        param: param.name,
                        callee: *id,
                        returned: own.name,
                    }),
            );
        }
    }
    taken
}

/// What a call of `callee` states its type parameter `name` to be, if it does.
fn given_at(
    mir: &Mir,
    callee: &MirFunction,
    stated: &TypeArguments,
    name: Symbol,
) -> Option<TypeId> {
    let aligned = stated.for_params(mir.own_type_params(callee), &mir.types, &mir.symbols);
    match aligned.of(name)? {
        TypeArgumentValue::Resolved(ty) => Some(ty),
        TypeArgumentValue::Unresolved(_) => None,
    }
}
