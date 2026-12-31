//! The value of a generic function with no type argument chosen.
//!
//! A generic function read as a value is one instance of its declaration, and
//! the frontend writes the wrapper closure at that instance:
//!
//! ```text
//! const present = <T>(v: T | undefined): T => v!;
//! const numbers: (v?: number) => number = present;  // closure(f64?) -> f64
//! const words: (v?: string) => string = present;    // closure(string?) -> string
//! ```
//!
//! JavaScript has one function there. Once erased, both are that function, and
//! untyped code hands it any value: an erased value built from `numbers` would
//! turn a string into `NaN`. So each such function also gets the wrapper at its
//! declared types with every type parameter erased
//! ([`smelt_mir::Mir::declared_item_values`]).

#![expect(
    clippy::redundant_pub_crate,
    reason = "the preparation of a program asks for a settled copy, outside this private module"
)]

use std::borrow::Cow;

use smelt_hir::{
    FunctionType, Rewrite, Type, TypeArgumentValue, TypeArguments, TypeId, TypeInterner, rewritten,
};
use smelt_mir::{
    Callee, ClosureId, DeclaredValue, LocalDecl, LocalId, Mir, MirClosure, MirFunction, Terminator,
};

/// The call a function item's wrapper makes: the item and where its answer goes.
struct ForwardedCall<'mir> {
    /// The function item.
    item: &'mir MirFunction,
    /// The local the call writes.
    answer: LocalId,
}

/// A function item's wrapper at the item's own types.
struct DeclaredWrapper {
    /// The wrapper; its result is what the item's body answers.
    closure: MirClosure,
    /// The local its call writes.
    answer: LocalId,
}

/// Add the declared value of each generic function item read at an instance
/// (module docs). Idempotent.
pub fn settle_declared_values(mir: &mut Mir) {
    for (key, wrapper) in declared_values(mir) {
        let Ok(index) = u32::try_from(mir.closures.len()) else {
            return;
        };
        let id = ClosureId(index);
        let (value, ty) = erased_wrapper(&mut mir.types, wrapper);
        mir.closures.push(MirClosure { id, ..value });
        mir.declared_item_values
            .insert(key, DeclaredValue { closure: id, ty });
    }
}

/// `mir` with its declared values settled: borrowed when it needs none.
pub(crate) fn settled(mir: &Mir) -> Cow<'_, Mir> {
    if declared_values(mir).is_empty() {
        return Cow::Borrowed(mir);
    }
    let mut copy = mir.clone();
    settle_declared_values(&mut copy);
    Cow::Owned(copy)
}

/// The wrapper of each item of `mir` that still needs its declared value, at
/// the item's own types, with the item's key.
fn declared_values(mir: &Mir) -> Vec<(usize, DeclaredWrapper)> {
    let mut found: Vec<(usize, DeclaredWrapper)> = Vec::new();
    for closure in &mir.closures {
        let Some(key) = closure.function_item_key else {
            continue;
        };
        let is_known = mir.declared_item_values.contains_key(&key)
            || found.iter().any(|(existing, _)| *existing == key);
        if is_known {
            continue;
        }
        if let Some(wrapper) = declared_value(mir, closure) {
            found.push((key, wrapper));
        }
    }
    found
}

/// The wrapper `closure` at the declared types of its item, or `None` when the
/// item is not generic and the closure is at them already, or when it wraps the
/// item at another shape (`item_value_at_rest_signature` of the frontend), which
/// is no instance of it.
///
/// The frontend leaves the wrapper of `<T>(items: T[]) => T | undefined` at the
/// declared types: the value it is stored as is still at an instance.
fn declared_value(mir: &Mir, closure: &MirClosure) -> Option<DeclaredWrapper> {
    let call = forwarded_call(mir, closure)?;
    let item = call.item;
    let has_item_shape = item.rest == closure.rest && item.params.len() == closure.params.len();
    let declared = param_types(&item.locals, &item.params)?;
    let is_declared = declared == param_types(&closure.locals, &closure.params)?
        && item.return_ty == answered(mir, item, closure.return_ty);
    let is_generic = || {
        let mentions = |ty: TypeId| mir.types.mentions_type_param(ty);
        declared.iter().copied().any(mentions) || mentions(item.return_ty)
    };
    if !has_item_shape || (is_declared && !is_generic()) {
        return None;
    }
    let mut wrapper = closure.clone();
    for (local, ty) in closure.params.iter().zip(&declared) {
        retype(&mut wrapper, *local, *ty);
    }
    wrapper.return_ty = item.return_ty;
    Some(DeclaredWrapper {
        closure: wrapper,
        answer: call.answer,
    })
}

/// What the body of `item` answers, where a call of it gives a `ty`: an `async`
/// function's body answers what its promise settles with.
fn answered(mir: &Mir, item: &MirFunction, ty: TypeId) -> TypeId {
    match mir.types.get(ty) {
        Some(Type::Future(settled)) if item.is_async && !item.is_generator => *settled,
        _ => ty,
    }
}

/// The closure of `declared` with every type parameter erased, and its function
/// type.
fn erased_wrapper(types: &mut TypeInterner, declared: DeclaredWrapper) -> (MirClosure, TypeId) {
    let DeclaredWrapper {
        closure: mut wrapper,
        answer,
    } = declared;
    for decl in &mut wrapper.locals {
        decl.ty = erased(types, decl.ty);
    }
    wrapper.return_ty = erased(types, wrapper.return_ty);
    let returned = wrapper.return_ty;
    retype(&mut wrapper, answer, returned);
    let unknown = types.intern(Type::Unknown);
    for block in &mut wrapper.blocks {
        if let Some(Terminator::Call {
            callee: Callee::Static(_, TypeArguments::Each(arguments)),
            ..
        }) = &mut block.terminator
        {
            for argument in arguments {
                argument.value = TypeArgumentValue::Resolved(unknown);
            }
        }
    }
    let ty = types.intern(Type::Function(FunctionType {
        rest: wrapper.rest,
        required_params: wrapper.required_params,
        is_async: wrapper.is_async,
        may_throw: wrapper.can_throw,
        ..FunctionType::new(
            param_types(&wrapper.locals, &wrapper.params).unwrap_or_default(),
            wrapper.return_ty,
        )
    }));
    (wrapper, ty)
}

/// `ty` with every type parameter erased, interned.
fn erased(types: &mut TypeInterner, ty: TypeId) -> TypeId {
    let made = rewritten(types, ty, |types, part, kind| {
        let stored = types.stored(part);
        if stored != part {
            let made = erased(types, stored);
            return Rewrite::To(if made == stored { part } else { made });
        }
        let is_param = matches!(kind, Type::TypeParam { .. });
        Rewrite::to_or_parts(is_param.then(|| types.intern(Type::Unknown)))
    });
    made.unwrap_or(ty)
}

/// The one call of the wrapper `closure`.
fn forwarded_call<'mir>(mir: &'mir Mir, closure: &MirClosure) -> Option<ForwardedCall<'mir>> {
    closure
        .blocks
        .iter()
        .find_map(|block| match &block.terminator {
            Some(Terminator::Call {
                callee: Callee::Static(id, _),
                dest,
                ..
            }) => Some(ForwardedCall {
                item: mir.functions.get(id.index())?,
                answer: *dest,
            }),
            _ => None,
        })
}

/// The types of `params`, locals of `locals`.
fn param_types(locals: &[LocalDecl], params: &[LocalId]) -> Option<Vec<TypeId>> {
    params
        .iter()
        .map(|local| Some(locals.get(local.index())?.ty))
        .collect()
}

/// Give `local` of `wrapper` the type `ty`.
fn retype(wrapper: &mut MirClosure, local: LocalId, ty: TypeId) {
    if let Some(decl) = wrapper.locals.get_mut(local.index()) {
        decl.ty = ty;
    }
}
