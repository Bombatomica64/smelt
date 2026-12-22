//! A typed list at an erased-element slot is the same array there.
//!
//! # The defect this closes
//!
//! `unknown[]` is `SmeltList<SmeltUnknown>` and a `number[]` is
//! `SmeltList<f64>`: two buffers of two element types. The conversion between
//! them rebuilt the list element by element, a copy that kept only the id, so
//!
//! ```ts
//! function fill(xs: unknown[]) { xs[0] = 42; xs.push(7); }
//! const nums: number[] = [1, 2, 3];
//! fill(nums as unknown[]);   // Node: nums is [42, 2, 3, 7]; the copy: [1, 2, 3]
//! ```
//!
//! # The representation
//!
//! The typed list keeps its `Vec<E>`, and the `unknown[]` value keeps the
//! `Vec<SmeltUnknown>` every `unknown[]` operation already speaks. The
//! conversion LINKS the two (`SmeltList::into_linked_unknown_list`, runtime
//! item `smelt_list_sync`): the erased list takes the typed list's identity,
//! and every access to either buffer first pulls the other's elements across
//! when the other side was written since they were last in step. That is the
//! hand-written answer for "one array seen at two element types" when one of
//! the two is `Vec<SmeltUnknown>`: the typed side keeps direct, typed access,
//! and the dynamic side pays for the conversion, once per write on the other
//! side, not per access.
//!
//! # Erased generics
//!
//! The `T[]` parameter of a generic function whose `T` stays erased
//! (`EmitContext::is_generic_function` false) is the same
//! `SmeltList<SmeltUnknown>` as an `unknown[]`, and a typed list passed to it
//! is linked the same way. Which callees keep their `T` erased is decided by
//! `EmitContext::populate_generic_functions`, after the scan and before any
//! body renders, so the representation plan asks
//! [`calls_link_erased_generic_lists`] then and holds the answer:
//! every rendering choice reads one demand, and a program that writes no link
//! renders its lists exactly as before. An erased list narrowed back to a
//! typed element is the typed list it is linked to
//! (`smelt_narrow_linked_list`), so a list a callee hands back, or
//! an `unknown[]` asserted back to `number[]`, is the caller's array.
//!
//! # Requirements
//!
//! Behavior, for a typed list `t` and its `unknown[]` view `u`:
//!
//! - a write through `u` (index store, `push`, `splice`, `length`) is read
//!   through `t`, and a write through `t` is read through `u`, however long
//!   both are held;
//! - `u === t`, and a second conversion of `t` is the same `u`;
//! - a value `t`'s element type cannot hold, written through `u`, stays in
//!   `u`, and the next use of `t` throws a `TypeError` naming both kinds.
//!
//! Type preservation: `t` keeps its element type and its direct access; `u`
//! is the `unknown[]` the source declares, so no value is erased that the
//! source did not erase. A program without such a conversion emits exactly
//! what it emitted before: the link is a runtime item gated on
//! [`program_links_lists`] and [`calls_link_erased_generic_lists`].

#![expect(
    clippy::redundant_pub_crate,
    reason = "link planning is shared by the runtime demand and the function emitter"
)]

use smelt_hir::{Type, TypeId};
use smelt_mir::{
    BasicBlock, Callee, HirOrigin, LocalDecl, Mir, MirFunction, Operand, Place, Terminator,
};

use crate::emitter::EmitContext;

use crate::rust::RustExpr;

/// Whether `source` (a list's element type) is an element a link can carry
/// to an `unknown[]` slot whose element type is `target`: the slot's element
/// is `unknown` itself, and the source element is one [`links_source`] admits.
pub(crate) fn links_elements(mir: &Mir, source: TypeId, target: TypeId) -> bool {
    matches!(mir.types.get(target), Some(Type::Unknown)) && links_source(mir, source)
}

/// Whether some value flow of the program hands a list of a concrete element
/// type to an `unknown[]` slot (a parameter, a binding, an assertion
/// `xs as unknown[]`, an element of another list): the runtime then carries
/// the link (`Need::ListLinks`).
pub(crate) fn program_links_lists(mir: &Mir) -> bool {
    let mut found = false;
    crate::classify::for_each_value_flow_into_parts(mir, |source, slot| {
        if let (Some(Type::List(from)), Some(Type::List(to))) =
            (mir.types.get(source), mir.types.get(slot))
            && links_elements(mir, *from, *to)
        {
            found = true;
        }
    });
    found
}

/// Whether some static call hands a list of a concrete element type that
/// round-trips through the erased carrier to a `T[]` parameter whose `T` its
/// callee keeps erased: the call links the list (see the module comment).
///
/// Read after `EmitContext::populate_generic_functions`, whose answer it asks.
/// An argument whose type this cannot resolve without rendering (a projection
/// it does not model) answers `false`, so that call keeps the copy.
pub(crate) fn calls_link_erased_generic_lists(mir: &Mir, context: &EmitContext) -> bool {
    let bodies = mir
        .functions
        .iter()
        .map(|function| (function.locals.as_slice(), function.blocks.as_slice()))
        .chain(
            mir.closures
                .iter()
                .map(|closure| (closure.locals.as_slice(), closure.blocks.as_slice())),
        );
    for (locals, blocks) in bodies {
        for block in blocks {
            if block_links_erased_generic_list(mir, context, locals, block) {
                return true;
            }
        }
    }
    false
}

/// [`calls_link_erased_generic_lists`] for the call ending one block.
fn block_links_erased_generic_list(
    mir: &Mir,
    context: &EmitContext,
    locals: &[LocalDecl],
    block: &BasicBlock,
) -> bool {
    let Some(Terminator::Call {
        callee: Callee::Static(id, _),
        args,
        ..
    }) = &block.terminator
    else {
        return false;
    };
    let Some(callee) = usize::try_from(id.0)
        .ok()
        .and_then(|index| mir.functions.get(index))
    else {
        return false;
    };
    if callee.params.len() != args.len() || keeps_own_type_params(mir, context, callee) {
        return false;
    }
    callee.params.iter().zip(args).any(|(param, arg)| {
        let Some(Type::List(target_item)) = local_ty(&callee.locals, *param)
            .and_then(|ty| mir.types.get(ty))
        else {
            return false;
        };
        let own = matches!(mir.types.get(*target_item), Some(Type::TypeParam { name })
            if callee.type_params.iter().any(|param| param.name == *name));
        own && operand_ty(mir, locals, arg).is_some_and(|source| {
            matches!(mir.types.get(source), Some(Type::List(source_item))
                if links_source(mir, *source_item)
                    && crate::emitter::record_coercion::type_round_trips_unknown(mir, context, *source_item))
        })
    })
}

/// Whether `function` emits its own type parameters as Rust generics, the
/// crate-wide decision its call sites render against.
fn keeps_own_type_params(mir: &Mir, context: &EmitContext, function: &MirFunction) -> bool {
    crate::generic_lifting::may_declare_own_generics(mir, function)
        && !matches!(function.origin, HirOrigin::ClassConstructor { .. })
        && context.is_generic_function(function.id)
}

/// Whether a list element of type `source` is one a link carries: a concrete
/// element (an erased, generic or union element already shares, or chooses,
/// its own representation), with no type parameter inside it.
pub(crate) fn links_source(mir: &Mir, source: TypeId) -> bool {
    if matches!(
        mir.types.get(source),
        Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_) | Type::None(_)) | None
    ) {
        return false;
    }
    let mut params = std::collections::HashSet::new();
    crate::generic_bindings::collect_type_param_occurrences(mir, source, &mut params);
    params.is_empty()
}

/// The declared type of `local`.
fn local_ty(locals: &[LocalDecl], local: smelt_mir::LocalId) -> Option<TypeId> {
    usize::try_from(local.0)
        .ok()
        .and_then(|index| locals.get(index))
        .map(|decl| decl.ty)
}

/// The static type of an argument: a local, a declared field of a record or
/// class local, or an element of a list local. `None` for any other shape.
fn operand_ty(mir: &Mir, locals: &[LocalDecl], operand: &Operand) -> Option<TypeId> {
    match operand.place()? {
        Place::Local(local) => local_ty(locals, *local),
        Place::Field { base, field } => {
            let Some(Type::Class { name, .. }) = mir.types.get(local_ty(locals, *base)?) else {
                return None;
            };
            crate::classes::find_class(mir, *name)?
                .fields
                .iter()
                .find(|declared| declared.name == *field)
                .map(|declared| declared.ty)
        }
        Place::Index { base, .. } => match mir.types.get(local_ty(locals, *base)?) {
            Some(Type::List(item)) => Some(*item),
            _ => None,
        },
        Place::Global { .. } => None,
    }
}

/// The linked conversion of the typed list `list` to an erased-element list,
/// with the element's JavaScript kind `expected` (the `TypeError` a value of
/// another kind written through the erased side raises) and the element
/// erasure `element` (an expression of `smelt_value`).
pub(crate) fn linked_list_expr(list: &RustExpr, expected: &str, element: &RustExpr) -> RustExpr {
    RustExpr::atom(format!(
        "{{ let smelt_l: SmeltList<_> = {list}.into(); smelt_l.into_linked_unknown_list(\"{expected}\", |smelt_value| {element}) }}",
        expected = expected.escape_default(),
        list = list.tight(),
        element = element.delimited()
    ))
}

/// The erased-element list `list` at a typed element: the typed list it is
/// linked to, else its elements converted by `element` (an expression of
/// `smelt_value`) under its identity.
pub(crate) fn linked_typed_list_expr(list: &RustExpr, element: &RustExpr) -> RustExpr {
    RustExpr::atom(format!(
        "smelt_narrow_linked_list({list}, |smelt_value| {element})",
        list = list.delimited(),
        element = element.delimited()
    ))
}
