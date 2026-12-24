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
//! is the same
//! `SmeltList<SmeltUnknown>` as an `unknown[]`, and a typed list passed to it
//! is linked the same way. So is one passed to a callee that has a Rust generic
//! where the call cannot pin it and passes erased values. Which calls erase is
//! decided per call (`emitter::call_decision`), so the representation plan asks
//! [`settle`] after that and holds the answer ([`SettledLinks`]):
//! every rendering choice reads one demand, and a program that writes no link
//! renders its lists exactly as before. An erased list narrowed back to a
//! typed element is the typed list it is linked to
//! (`smelt_narrow_linked_list`), so a list a callee hands back, or
//! an `unknown[]` asserted back to `number[]`, is the caller's array.
//!
//! # Functions as elements
//!
//! A function crosses as an erased adapter that records the typed callable it
//! wraps (`smelt_register_function_origin`), so converting it back answers the
//! same `Rc`. The link's runtime narrows elements through `SmeltFromUnknown`,
//! which no runtime impl can give `Rc<dyn Fn(..)>` (the adapter of a function
//! erased code wrote depends on the signature), so the program implements it for
//! each function type inside a linked element.
//!
//! # Two typed element types
//!
//! `Dog[]` at an `Animal[]` slot, `number[]` at `(number | null)[]`: two typed
//! buffers of one array, linked by the same runtime, with nothing erased. What
//! happens at a slot is a [`Crossing`], decided by
//! `FunctionEmitter::crossed_list` from the element types and from who else
//! holds the list (`crate::list_holders`). A link needs the way back: a
//! conversion of each element the wide side may hold to the narrow side's, or
//! the `TypeError` a use of it throws there.
//!
//! # Which lists pay
//!
//! A store, a push and an indexed read of a linked list go through the group
//! (`set_index`, `push_item`, `item`). They do where the list's ELEMENT TYPE is
//! one some list is linked at ([`SettledLinks::elements`]): a `number[]` loop
//! beside a linked `Dog[]` is emitted as if nothing were linked.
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
//! [`program_links_lists`] and [`settle`].

#![expect(
    clippy::redundant_pub_crate,
    reason = "link planning is shared by the runtime demand and the function emitter"
)]

use std::collections::HashSet;

use smelt_hir::{Type, TypeId};
use smelt_mir::{LocalDecl, Mir};

use crate::EmitError;
use crate::emitter::{CallDecisions, EmitContext, FunctionEmitter};

use crate::list_holders::{Holders, ListHolders};
use crate::rust::RustExpr;

/// Whether `source` (a list's element type) is an element a link can carry
/// to an `unknown[]` slot whose element type is `target`: the slot's element
/// is `unknown` itself, and the source element is one [`links_source`] admits.
/// Asked before the program's unions have a representation, so a list of them
/// is left to [`settle`].
pub(crate) fn links_elements(mir: &Mir, source: TypeId, target: TypeId) -> bool {
    matches!(mir.types.get(target), Some(Type::Unknown))
        && !matches!(mir.types.get(source), Some(Type::Union(_)))
        && links_source(mir, source)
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

/// The element types of every list the program hands to an erased-element
/// slot: an `unknown[]` slot ([`program_links_lists`]), one of a union with no
/// enum (`FunctionEmitter::list_items_are_erased`), or a `T[]` parameter of a
/// call that erases its callee's `T` (see the module comment).
fn elements_at_erased_slots(
    mir: &Mir,
    context: &EmitContext,
    calls: &CallDecisions,
) -> Result<HashSet<TypeId>, EmitError> {
    let mut elements = HashSet::new();
    let Some(host) = mir.functions.first() else {
        return Ok(elements);
    };
    let emitter = FunctionEmitter::for_generated_item(mir, context, host, HashSet::new())?;
    crate::classify::for_each_value_flow_into_parts(mir, |source, slot| {
        for_each_list_slot(mir, source, slot, &mut |from, to_list, to| {
            // A type parameter's slot is the call's question, asked below.
            if !matches!(mir.types.get(to), Some(Type::TypeParam { .. }))
                && emitter.is_erased_list_slot(to_list)
                && emitter.links_element(from)
            {
                elements.insert(from);
            }
        });
    });
    for (callee_id, args) in crate::emitter::erased_calls(calls) {
        let Some(callee) = mir.function(callee_id) else {
            continue;
        };
        for (parameter, arg) in callee.params.iter().zip(args) {
            let Some(slot) = local_ty(&callee.locals, *parameter) else {
                continue;
            };
            for_each_list_slot(mir, arg, slot, &mut |from, _, to| {
                let own = matches!(mir.types.get(to), Some(Type::TypeParam { name })
                    if callee.type_params.iter().any(|declared| declared.name == *name));
                if own && emitter.links_element(from) {
                    elements.insert(from);
                }
            });
        }
    }
    Ok(elements)
}

/// Visit the list slot a list of type `source` lands in at `slot`: the slot
/// itself, or the list arms of a union (`PropertyKey | T[]`) that has no arm of
/// exactly `source`. `visit` gets the source element, the slot's list type and
/// its element.
fn for_each_list_slot(
    mir: &Mir,
    source: TypeId,
    slot: TypeId,
    visit: &mut impl FnMut(TypeId, TypeId, TypeId),
) {
    let list = present(mir, source);
    let place = present(mir, slot);
    let Some(Type::List(from)) = mir.types.get(list) else {
        return;
    };
    match mir.types.get(place) {
        Some(Type::List(to)) => visit(*from, place, *to),
        Some(Type::Union(arms)) if !arms.contains(&list) => {
            for arm in arms {
                for_each_list_slot(mir, list, *arm, visit);
            }
        }
        _ => {}
    }
}

/// `ty` without its optional wrappers.
fn present(mir: &Mir, mut ty: TypeId) -> TypeId {
    while let Some(Type::Optional(inner, _)) = mir.types.get(ty) {
        ty = *inner;
    }
    ty
}

/// How a list reaches a slot whose element type has another TypeScript type,
/// with the reason. Only [`Self::Linked`] costs anything while the program runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Crossing {
    /// Both element types are one Rust type: the same list.
    SameType,
    /// The callee only reads it: a converted copy for the call.
    OnlyRead,
    /// Nobody else holds it: converted, and the first list is gone.
    Moved,
    /// Someone else may hold it: a second view of the array.
    Linked,
    /// One side's elements are erased, and `FunctionEmitter::links_list_to_unknown`
    /// does not link the pair (a generic's `T[]` at `unknown[]`): a copy.
    Erased,
    /// Someone else may hold it, and an element of the slot's type has no way
    /// back to the list's: a copy, whose writes the list does not see.
    NoWayBack,
}

/// What the program's links need once the generics are decided. Part of the
/// representation plan (`emitter::plan`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SettledLinks {
    /// Whether some list at an erased-element slot is linked, or one of a
    /// callee's union whose type-parameter arm a call erases.
    pub(crate) links: bool,
    /// The function types inside the linked elements. A function's erasure
    /// records the typed callable it wraps, so each converts back to the same
    /// `Rc`; the program gives them the inbound conversion the link's runtime
    /// asks of an element (`emitter::emit_linked_function_impls`).
    pub(crate) functions: HashSet<TypeId>,
    /// The Rust types of the elements some list is linked at.
    pub(crate) elements: HashSet<String>,
    /// The typed elements some list is linked at with an erased view.
    pub(crate) erased: HashSet<TypeId>,
    /// The typed elements a list read out of an erased value is linked at with
    /// the array it was read from (`crate::list_narrows`).
    pub(crate) narrowed: HashSet<TypeId>,
    /// The typed elements two lists are linked at, each pair once.
    pub(crate) typed: HashSet<(TypeId, TypeId)>,
    /// Who else holds each list the program hands on.
    pub(crate) holders: ListHolders,
}

impl SettledLinks {
    /// The elements a list of `item`s is linked at, but for the erased one.
    pub(crate) fn linked_with(&self, item: TypeId) -> Vec<TypeId> {
        let mut found: Vec<TypeId> = self
            .typed
            .iter()
            .filter_map(|&(from, to)| {
                if from == item {
                    Some(to)
                } else {
                    (to == item).then_some(from)
                }
            })
            .collect();
        found.sort_unstable_by_key(|ty| ty.0);
        found
    }
}

/// Decide the program's links (see [`SettledLinks`]): an element is linked when
/// it round-trips through the erased carrier, its functions included.
pub(crate) fn settle(
    mir: &Mir,
    context: &EmitContext,
    calls: &CallDecisions,
) -> Result<SettledLinks, EmitError> {
    let mut settled = SettledLinks {
        links: false,
        functions: HashSet::new(),
        elements: HashSet::new(),
        erased: HashSet::new(),
        narrowed: HashSet::new(),
        typed: HashSet::new(),
        holders: ListHolders::of(mir, context),
    };
    let Some(host) = mir.functions.first() else {
        return Ok(settled);
    };
    let emitter = FunctionEmitter::for_generated_item(mir, context, host, HashSet::new())?;
    settled.narrowed = crate::list_narrows::written_elements(mir, context)
        .into_iter()
        .filter(|element| emitter.links_element(*element) && emitter.list_erases_live(*element))
        .collect();
    let mut elements = elements_at_erased_slots(mir, context, calls)?;
    elements.extend(&settled.narrowed);
    for element in elements {
        let mut functions = HashSet::new();
        collect_function_types(mir, element, &mut functions);
        if crate::emitter::record_coercion::type_round_trips_with(mir, context, element, &functions)
        {
            settled.links = true;
            settled.elements.extend(emitter.erased_link_types(element)?);
            settled.erased.insert(element);
            settled.functions.extend(functions);
        } else {
            settled.narrowed.remove(&element);
        }
    }
    // A list handed to a callee that only reads it is linked too once lists of
    // its element are: another view may hold what this one cannot, and the
    // callee's may be able to.
    loop {
        let grouped = settled.elements.len();
        for (from, to) in typed_pairs(mir, &settled.holders, |item| {
            emitter.is_grouped(&settled.elements, item)
        })? {
            if let Some(types) = emitter.linked_element_types(from, to)? {
                settled.links |= emitter.reads_erased_arm(from)? || emitter.reads_erased_arm(to)?;
                settled.elements.extend(types);
                settled.typed.insert(if from.0 < to.0 {
                    (from, to)
                } else {
                    (to, from)
                });
            }
        }
        if settled.elements.len() == grouped {
            break;
        }
    }
    Ok(settled)
}

/// The element types of every list some value flow of the program hands to a
/// list slot of another element type, at any depth of the two types, where
/// someone else may hold the list, or lists of its element are `grouped`.
fn typed_pairs(
    mir: &Mir,
    holders: &ListHolders,
    grouped: impl Fn(TypeId) -> Result<bool, EmitError>,
) -> Result<HashSet<(TypeId, TypeId)>, EmitError> {
    let mut failed = None;
    let mut found = HashSet::new();
    let mut seen = HashSet::new();
    crate::classify::for_each_typed_flow(mir, true, |body, operand, source, slot| {
        let (source, slot) = (present(mir, source), present(mir, slot));
        // A converted list needs no link, and the lists inside it still do.
        let pair = match (mir.types.get(source), mir.types.get(slot)) {
            (Some(Type::List(from)), Some(Type::List(to))) => {
                let shared = match holders.at(Some(body), operand, slot) {
                    Holders::Shared => Ok(true),
                    Holders::ReadOnly => grouped(*from),
                    Holders::Moved => Ok(false),
                };
                match shared {
                    Ok(true) => (source, slot),
                    Ok(false) => (*from, *to),
                    Err(error) => {
                        failed.get_or_insert(error);
                        return;
                    }
                }
            }
            _ => (source, slot),
        };
        let records = crate::classify::DeclaredRecords(mir);
        smelt_mir::value_flow::list_element_pairs(mir, &records, pair, &mut seen, &mut found);
    });
    failed.map_or(Ok(found), Err)
}

/// The function types a value of type `ty` holds in its own representation: a
/// tuple's items, a nested list's elements, a union's arms. A class converts by
/// its own impl, and a function's parameters by its adapter.
fn collect_function_types(mir: &Mir, ty: TypeId, functions: &mut HashSet<TypeId>) {
    match mir.types.get(ty) {
        Some(Type::Function(_)) => {
            functions.insert(ty);
        }
        Some(Type::Class { .. }) | None => {}
        Some(other) => {
            for child in other.children() {
                collect_function_types(mir, child, functions);
            }
        }
    }
}

/// Whether a list element of type `source` is one a link carries: a concrete
/// element (an erased or generic one already shares its representation), with
/// no type parameter inside it. A union is concrete when it has an enum, which
/// `FunctionEmitter::links_element` asks.
pub(crate) fn links_source(mir: &Mir, source: TypeId) -> bool {
    if matches!(
        mir.types.get(source),
        Some(Type::Unknown | Type::TypeParam { .. } | Type::None(_)) | None
    ) {
        return false;
    }
    let mut params = HashSet::new();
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

/// The erased-element list `list` at a typed element, linked to it: `element`
/// converts one `smelt_value` there and `erase` one back (`None`: the element's
/// own impl does), and `expected` is the element's JavaScript kind.
pub(crate) fn narrowed_list_expr(
    list: &RustExpr,
    expected: &str,
    element: &RustExpr,
    erase: Option<&RustExpr>,
) -> RustExpr {
    let list = list.delimited();
    let expected = expected.escape_default();
    let element = element.delimited();
    RustExpr::atom(match erase {
        None => {
            format!("smelt_list_narrowed({list}, \"{expected}\", |smelt_value| {element})")
        }
        Some(erase) => format!(
            "smelt_list_narrowed_with({list}, \"{expected}\", |smelt_value| {element}, |smelt_value| {erase})",
            erase = erase.delimited()
        ),
    })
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
