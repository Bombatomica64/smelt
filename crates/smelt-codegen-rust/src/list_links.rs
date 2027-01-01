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
//! (`smelt_typed_array_list`), so a list a callee hands back, or
//! an `unknown[]` asserted back to `number[]`, is the caller's array.
//!
//! # Erased arrays read at a type
//!
//! ```ts
//! function kept(o: any) { const l: number[] = o.xs; o.xs = [0]; l.push(5); return [o, l]; }
//! ```
//!
//! An array that was erased first (parsed, or written as an `any`) has a
//! `Vec<SmeltUnknown>` and no typed list. Reading it at `number[]` makes one,
//! linked to it the other way round, so the two directions are one rule: a
//! list at another element type is the same array. The array may hold a value
//! the element type cannot hold (a string at `number[]`). Typed code reads its
//! conversion, as `o.xs[0] as number` does, and the array keeps the value until
//! typed code writes that slot. [`lists_read_from_erased`] says which
//! programs read one.
//!
//! A list that is only compared (`expect(chunk(xs, 2)).toEqual(..)`) is copied,
//! and so are the lists of a dictionary that is: no write can happen before it
//! is gone (`smelt_mir::lists_only_compared`).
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

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::{LocalDecl, Mir, MirFunction};

use crate::EmitError;
use crate::classify::SlotOwner;
use crate::emitter::{CallDecisions, EmitContext, FunctionEmitter};
use crate::reachable_types::ReachableTypes;
use crate::runtime_demand::Need;

use crate::rust::RustExpr;

/// Whether `source` (a list's element type) is an element a link can carry
/// to an `unknown[]` slot whose element type is `target`: the slot's element
/// is `unknown` itself, and the source element is one [`links_source`] admits.
/// Asked before the program's unions have a representation, so a list of them
/// is left to [`settle`].
pub(crate) fn links_elements(mir: &Mir, source: TypeId, target: TypeId) -> bool {
    matches!(mir.types.get(target), Some(Type::Unknown))
        && !matches!(mir.types.get(source), Some(Type::Union(_)))
        && links_source(mir, source, |_| false)
}

/// Whether a list of `source`s at a slot whose elements are `target`s is the
/// same array there because its elements are the same OBJECTS at another type:
/// a record of the program and a dictionary of its fields (a live record's
/// typed view, `crate::dict_adoption`), in either direction, or lists,
/// optionals or tuples of them. Each converts to the object the other one stands for,
/// both ways, so the link (`SmeltList::into_linked_list`) hands every element
/// across without copying it. Two record types are not: a value built as the
/// narrower one has no way to be the wider one.
pub(crate) fn shares_elements(mir: &Mir, source: TypeId, target: TypeId) -> bool {
    match (mir.types.get(source), mir.types.get(target)) {
        (Some(Type::Class { name, .. }), Some(Type::Dict(key, _)))
        | (Some(Type::Dict(key, _)), Some(Type::Class { name, .. })) => {
            matches!(mir.types.get(*key), Some(Type::String))
                && crate::dict_adoption::adoptable(mir, *name)
        }
        (Some(Type::List(from)), Some(Type::List(to))) => shares_elements(mir, *from, *to),
        (Some(Type::Optional(from, held)), Some(Type::Optional(to, wanted))) => {
            held == wanted && shares_elements(mir, *from, *to)
        }
        // A tuple is written item by item both ways.
        (Some(Type::Tuple(from)), Some(Type::Tuple(to))) => {
            from != to
                && from.len() == to.len()
                && from
                    .iter()
                    .zip(to)
                    .all(|(held, wanted)| held == wanted || shares_item(mir, *held, *wanted))
        }
        _ => false,
    }
}

/// One generic record or class at two lists of type arguments, where `source` and `target`
/// are that, or optionals or lists of it.
pub(crate) fn one_record_at_two(
    mir: &Mir,
    source: TypeId,
    target: TypeId,
) -> Option<(TypeId, TypeId)> {
    match (mir.types.get(source)?, mir.types.get(target)?) {
        (Type::Class { name: from, .. }, Type::Class { name: to, .. }) => {
            (from == to && source != target).then_some((source, target))
        }
        (Type::List(from), Type::List(to)) => one_record_at_two(mir, *from, *to),
        (Type::Optional(from, held), Type::Optional(to, wanted)) if held == wanted => {
            one_record_at_two(mir, *from, *to)
        }
        _ => None,
    }
}

/// Whether the program hands a list of records to a slot of the same records at other type
/// arguments, where each is seen in place (`views`): the two are one array, and what
/// either side adds to it reaches the other.
pub(crate) fn program_retargets_lists(
    mir: &Mir,
    views: &crate::structural_views::StructuralViews,
) -> bool {
    let crossed: HashSet<Symbol> = views
        .erased_instances()
        .filter_map(|ty| match mir.types.get(ty) {
            Some(Type::Class { name, .. }) => Some(*name),
            _ => None,
        })
        .collect();
    let mut found = false;
    crate::classify::for_each_value_flow_into_parts(mir, |source, slot| {
        let (held, wanted) = (present(mir, source), present(mir, slot));
        let (Some(Type::List(from)), Some(Type::List(to))) =
            (mir.types.get(held), mir.types.get(wanted))
        else {
            return;
        };
        let Some((_, seen)) = one_record_at_two(mir, *from, *to) else {
            return;
        };
        let Some(Type::Class { name, .. }) = mir.types.get(seen) else {
            return;
        };
        // A slot over a type parameter is at other arguments only where it is erased.
        found |= (views.retargets(*name) || views.sees_class_whole(*name))
            && (crossed.contains(name) || !holds_type_parameter(mir, seen));
    });
    found
}

/// Whether an item of a tuple is the same object at both types: as
/// [`shares_elements`], or a function and the erased value a class at that
/// function type holds (`crate::function_arguments`), which answer each other's
/// function.
fn shares_item(mir: &Mir, source: TypeId, target: TypeId) -> bool {
    let is_erased = |ty: TypeId| {
        matches!(
            mir.types.get(ty),
            Some(Type::Unknown | Type::TypeParam { .. })
        )
    };
    let is_function = |ty: TypeId| matches!(mir.types.get(ty), Some(Type::Function(_)));
    is_erased(source) && is_function(target)
        || is_function(source) && is_erased(target)
        || shares_elements(mir, source, target)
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
/// call that erases its callee's `T` (see the module comment): a function's by
/// its decision, a function value's always, since a closure has no Rust generic.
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
    let bodies = mir
        .functions
        .iter()
        .map(|function| (&function.locals, &function.blocks))
        .chain(
            mir.closures
                .iter()
                .map(|closure| (&closure.locals, &closure.blocks)),
        );
    for (locals, blocks) in bodies {
        crate::classify::for_each_function_value_argument(
            mir,
            (locals, blocks),
            |argument, slot| {
                let Some(source) = argument.local().and_then(|local| local_ty(locals, local))
                else {
                    return;
                };
                for_each_list_slot(mir, source, slot, &mut |from, _, to| {
                    if matches!(mir.types.get(to), Some(Type::TypeParam { .. }))
                        && emitter.links_element(from)
                    {
                        elements.insert(from);
                    }
                });
            },
        );
    }
    for function in &mir.functions {
        elements_of_type_parameters(mir, context, function, Crossing::Out, &mut elements)?;
    }
    for (callee_id, spelled, args) in crate::emitter::erased_calls(calls) {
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
                let links = emitter.links_element(from)
                    || holds_type_parameter(mir, from)
                        && links_source(mir, from, |name| spelled.contains(&name));
                if own && links {
                    elements.insert(from);
                }
            });
        }
    }
    Ok(elements)
}

/// Whether `ty` is or holds a type parameter.
fn holds_type_parameter(mir: &Mir, ty: TypeId) -> bool {
    crate::generic_bindings::visit_type_params(mir, ty, &mut |_| true)
}

/// Add to `elements` those of every list the body of `function` or a closure in
/// it hands to an erased-element slot ([`elements_at_erased_slots`]) or, for a
/// crossing `way` in, takes from a list of erased items
/// ([`lists_read_from_erased`]), where only the body can tell: an element
/// that holds a type parameter the function has as a Rust generic, and a slot
/// of an instance that holds its class's parameter erased.
fn elements_of_type_parameters(
    mir: &Mir,
    context: &EmitContext,
    function: &MirFunction,
    way: Crossing,
    elements: &mut HashSet<TypeId>,
) -> Result<(), EmitError> {
    let mut emitter = FunctionEmitter::new(mir, context, function)?;
    emitter.apply_crate_generic_decision();
    let declares = emitter.declares_type_params();
    let mut add = |source: TypeId, slot: TypeId, owner: SlotOwner| {
        for_each_list_slot(mir, source, slot, &mut |from, to_list, to| {
            if way == Crossing::In {
                if declares
                    && emitter.is_erased_list_slot(present(mir, source))
                    && holds_type_parameter(mir, to)
                    && emitter.links_element(to)
                {
                    elements.insert(to);
                }
                return;
            }
            let held = held_by_instance(mir, owner, to);
            let erased = match (mir.types.get(to), held) {
                (_, Some(held)) => emitter.renders_erased(held).unwrap_or(false),
                // Another function's: its call's question (`erased_calls`).
                (Some(Type::TypeParam { .. }), _) if owner.is_declaration() => false,
                _ => emitter.is_erased_list_slot(to_list),
            };
            let is_open = held.is_some() || declares && holds_type_parameter(mir, from);
            if erased && is_open && emitter.links_element(from) {
                elements.insert(from);
            }
        });
    };
    crate::type_param_uses::for_each_body_of(mir, function, |locals, blocks, return_ty| {
        crate::classify::for_each_value_flow_in(mir, (locals, blocks), return_ty, &mut add);
        crate::classify::for_each_function_value_argument(
            mir,
            (locals, blocks),
            |argument, slot| {
                if let Some(source) = argument.local().and_then(|local| local_ty(locals, local)) {
                    // Its type is written in this body, and so are its slots.
                    add(source, slot, SlotOwner::Body);
                }
            },
        );
    });
    Ok(())
}

/// The type the instance a slot belongs to has for `item`, where that is a type
/// parameter of the instance's class: `unknown` for the `V` of `items: V[]` in
/// a `Box<unknown>`.
fn held_by_instance(mir: &Mir, owner: SlotOwner, item: TypeId) -> Option<TypeId> {
    let (SlotOwner::Instance(instance), Some(Type::TypeParam { name })) =
        (owner, mir.types.get(item))
    else {
        return None;
    };
    let Some(Type::Class { name: class, args }) = mir.types.get(instance) else {
        return None;
    };
    crate::structural_views::record_type_params(mir, *class)
        .iter()
        .zip(args)
        .find_map(|(param, arg)| (param == name).then_some(*arg))
}

/// The lists a program reads out of erased values ([`lists_read_from_erased`]).
#[derive(Default)]
struct ReadLists {
    /// The element types of every list the program reads out of an erased value
    /// (`const l: number[] = o.xs`, `JSON.parse(text) as { rows: Row[] }`), or out
    /// of a list of erased items (`const l: number[] = anys`), and of those a typed
    /// function takes or answers across an erased slot.
    elements: HashSet<TypeId>,
    /// Whether an array of the program may be a typed list and a list of erased
    /// items at once: an erased value is read as a list of erased items, and some
    /// list of the program is a typed one.
    ///
    /// ```ts
    /// function cut(b: unknown) { if (Array.isArray(b)) b.splice(0, 1); }
    /// const nums: number[] = [3, 1]; cut(nums);   // nums is [1]
    /// ```
    ///
    /// `b` is an `any[]` past the test. The runtime makes a buffer of erased items
    /// for it (`SmeltArray::storage`), which only the link keeps in step with
    /// `nums`. How `nums` came to be erased is not asked: a generic, a callback, a
    /// container and a record each hand it over in their own way.
    as_erased_items: bool,
}

/// The lists that `mir` reads out of erased values.
fn lists_read_from_erased(mir: &Mir, context: &EmitContext) -> Result<ReadLists, EmitError> {
    let Some(host) = mir.functions.first() else {
        return Ok(ReadLists::default());
    };
    let emitter = FunctionEmitter::for_generated_item(mir, context, host, HashSet::new())?;
    let erased = |ty: TypeId| emitter.renders_erased(present(mir, ty)).unwrap_or(false);
    let mut elements = elements_crossing_from(mir, &erased);
    let is_typed_list = |ty: TypeId| {
        matches!(mir.types.get(ty), Some(Type::List(item))
            if !emitter.stores_erased_without_a_scope(*item))
    };
    let as_erased_items = elements
        .iter()
        .any(|item| emitter.stores_erased_without_a_scope(*item))
        && ReachableTypes::of(mir).ids().any(is_typed_list);
    crate::classify::for_each_value_flow_into_parts(mir, |source, slot| {
        for_each_list_slot(mir, source, slot, &mut |from, _, to| {
            // A slot of a type parameter is its own body's question
            // ([`elements_of_type_parameters`]).
            // Nothing is ever read from a list of `never`, which is `[]`.
            if !matches!(mir.types.get(from), Some(Type::Never))
                && emitter.stores_erased_without_a_scope(from)
                && !holds_type_parameter(mir, to)
            {
                elements.insert(to);
            }
        });
    });
    elements.retain(|element| !emitter.stores_erased_without_a_scope(*element));
    for function in &mir.functions {
        elements_of_type_parameters(mir, context, function, Crossing::In, &mut elements)?;
    }
    Ok(ReadLists {
        elements,
        as_erased_items,
    })
}

/// The element types of the lists read out of a value of a type `erased` holds
/// for ([`lists_read_from_erased`]).
pub(crate) fn elements_crossing_from(
    mir: &Mir,
    erased: &impl Fn(TypeId) -> bool,
) -> HashSet<TypeId> {
    let mut crossings = Crossings {
        mir,
        elements: HashSet::new(),
        seen: HashSet::new(),
    };
    crate::classify::for_each_erased_flow(mir, erased, |source, slot| {
        match (source.is_none_or(erased), erased(slot)) {
            (true, false) => crossings.visit(slot, Crossing::In),
            (false, true) => {
                if let Some(typed) = source {
                    crossings.visit(typed, Crossing::Out);
                }
            }
            _ => {}
        }
    });
    crossings.elements
}

/// Which way a value crosses the erased boundary.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Crossing {
    /// An erased value read at a type.
    In,
    /// A typed value handed to an erased slot.
    Out,
}

impl Crossing {
    /// The way a function's parameters cross when the function crosses this way.
    const fn turned(self) -> Self {
        match self {
            Self::In => Self::Out,
            Self::Out => Self::In,
        }
    }
}

/// The element types of the lists that cross into typed code.
struct Crossings<'mir> {
    /// The program whose types and records are walked.
    mir: &'mir Mir,
    /// The element types found so far.
    elements: HashSet<TypeId>,
    /// The types already walked, each once per way (a record may hold itself).
    seen: HashSet<(TypeId, Crossing)>,
}

impl Crossings<'_> {
    /// Collect the lists inside a value of type `ty` that crosses `way`.
    fn visit(&mut self, ty: TypeId, way: Crossing) {
        if !self.seen.insert((ty, way)) {
            return;
        }
        match self.mir.types.get(ty) {
            Some(Type::Function(function)) => {
                for param in &function.params {
                    self.visit(*param, way.turned());
                }
                self.visit(function.return_ty, way);
            }
            Some(Type::Class { name, .. }) => {
                for field in crate::classify::record_fields(self.mir, *name) {
                    self.visit(field.ty, way);
                }
            }
            Some(other) => {
                if let (Type::List(element), Crossing::In) = (other, way) {
                    self.elements.insert(*element);
                }
                for child in other.children() {
                    self.visit(child, way);
                }
            }
            None => {}
        }
    }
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

/// What the program's links need once the generics are decided. Part of the
/// representation plan (`emitter::plan`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SettledLinks {
    /// Whether some list at an erased-element slot is linked.
    pub(crate) links: bool,
    /// Whether some list of functions is linked at a slot whose functions have
    /// another Rust type ([`links_functions_at_other_types`]).
    pub(crate) function_lists: bool,
    /// The function types inside the linked elements, and inside what is kept
    /// beside an object (`crate::stray_storage`), and inside the containers a
    /// call of an erased value may hand a method
    /// (`class_proto::method_containers`), and inside the containers a live
    /// object holds (`emitter::live_view`). A function's erasure records the
    /// typed callable it wraps, so each converts back to the same `Rc`; the
    /// program gives them the inbound conversion the link's runtime asks of an
    /// element (`emitter::emit_linked_function_impls`).
    pub(crate) functions: HashSet<TypeId>,
}

impl SettledLinks {
    /// What the links need of the runtime.
    pub(crate) fn needs(&self) -> impl Iterator<Item = Need> {
        [
            (self.links, Need::ListLinks),
            (self.function_lists, Need::FunctionListLinks),
        ]
        .into_iter()
        .filter_map(|(is_needed, need)| is_needed.then_some(need))
    }
}

/// Whether the program hands a list of functions to a slot whose functions have
/// another Rust type.
///
/// ```ts
/// class Bus { on<T>(all: ((x: T) => void)[], next: (x: T) => void) { all.push(next); } }
/// const on = bus.on.bind(bus);
/// on(listeners, (n: number) => {});
/// ```
///
/// A function value has no Rust generic, so its `T` is erased and each listener
/// is wrapped. The array is the caller's all the same: what `on` pushes, the
/// caller reads. A slot or a result that spells a type parameter is its call's
/// question, and only a call that erases it gives it another type.
fn links_functions_at_other_types(
    mir: &Mir,
    context: &EmitContext,
    calls: &CallDecisions,
) -> Result<bool, EmitError> {
    let Some(host) = mir.functions.first() else {
        return Ok(false);
    };
    let emitter = FunctionEmitter::for_generated_item(mir, context, host, HashSet::new())?;
    let mut found = false;
    let mut note = |source: TypeId, slot: TypeId, is_erased: bool| {
        for_each_list_slot(mir, source, slot, &mut |from, _, to| {
            found = found
                || links_functions(mir, from, to)
                    && (is_erased || ![from, to].iter().any(|ty| holds_type_parameter(mir, *ty)))
                    && emitter.same_rust_repr(from, to).is_ok_and(|same| !same);
        });
    };
    crate::classify::for_each_value_flow_into_parts(mir, |source, slot| {
        note(source, slot, false);
    });
    let functions = mir
        .functions
        .iter()
        .map(|function| (&function.locals, &function.blocks));
    let closures = mir
        .closures
        .iter()
        .map(|closure| (&closure.locals, &closure.blocks));
    for (locals, blocks) in functions.chain(closures) {
        crate::classify::for_each_function_value_argument(
            mir,
            (locals, blocks),
            |argument, slot| {
                if let Some(source) = argument.local().and_then(|local| local_ty(locals, local)) {
                    note(source, slot, true);
                }
            },
        );
    }
    for (callee_id, _, args) in crate::emitter::erased_calls(calls) {
        let Some(callee) = mir.function(callee_id) else {
            continue;
        };
        for (parameter, arg) in callee.params.iter().zip(args) {
            if let Some(slot) = local_ty(&callee.locals, *parameter) {
                note(arg, slot, true);
            }
        }
    }
    Ok(found)
}

/// Whether a list of `source`s at a slot of `target`s is one array of functions,
/// each wrapped to be called through the other type.
pub(crate) fn links_functions(mir: &Mir, source: TypeId, target: TypeId) -> bool {
    source != target
        && matches!(
            (mir.types.get(source), mir.types.get(target)),
            (Some(Type::Function(_)), Some(Type::Function(_)))
        )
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
        function_lists: links_functions_at_other_types(mir, context, calls)?,
        functions: HashSet::new(),
    };
    // A value kept beside its object's cell (`crate::stray_storage`) comes back
    // from there erased. One over a type parameter converts where the parameter
    // is in scope.
    for ty in context.strays().kept_types(mir) {
        collect_function_types(mir, ty, &mut settled.functions);
    }
    if context.demand().has(Need::Unknown)
        && crate::emitter::live_view::hands_to_erased_calls(mir, |_| true)
    {
        for ty in crate::class_proto::method_containers(mir) {
            collect_function_types(mir, ty, &mut settled.functions);
        }
    }
    // A list, dictionary, map or set of functions a record holds comes with it
    // when the record is made from an erased value, and is the same container
    // through a live object's erased view (`emitter::live_view`).
    if context.demand().has(Need::Unknown) {
        let records = mir
            .interfaces
            .iter()
            .flat_map(|interface| crate::classes::effective_interface_fields(mir, interface));
        let instances = mir
            .classes
            .iter()
            .flat_map(|class| crate::classes::effective_class_fields(mir, class));
        for held in records
            .chain(instances)
            .filter(|field| field.visibility.is_own_property())
            .map(|field| field.ty)
        {
            if matches!(
                mir.types.get(present(mir, held)),
                Some(Type::List(_) | Type::Dict(..) | Type::JsMap(..) | Type::Set(_))
            ) {
                collect_function_types(mir, held, &mut settled.functions);
            }
        }
    }
    settled
        .functions
        .retain(|function| links_source(mir, *function, |_| false));
    let mut elements = elements_at_erased_slots(mir, context, calls)?;
    let read = lists_read_from_erased(mir, context)?;
    // Such a list converts its elements in place, whatever they are.
    settled.links = !read.elements.is_empty() || read.as_erased_items;
    elements.extend(read.elements);
    for element in elements {
        let mut functions = HashSet::new();
        collect_function_types(mir, element, &mut functions);
        if crate::emitter::record_coercion::type_round_trips_with(mir, context, element, &functions)
        {
            settled.links = true;
            settled.functions.extend(functions);
        }
    }
    Ok(settled)
}

/// [`collect_function_types`], as a set.
pub(crate) fn function_types(mir: &Mir, ty: TypeId) -> HashSet<TypeId> {
    let mut functions = HashSet::new();
    collect_function_types(mir, ty, &mut functions);
    functions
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

/// Whether converting a value of type `ty` converts every list inside it now, so
/// that copying their elements leaves nothing behind that outlives the value. A
/// function converts its lists when it is called, and it is the same function
/// however often it is converted.
pub(crate) fn converts_in_place(mir: &Mir, ty: TypeId) -> bool {
    !reaches_a_function(mir, ty, &mut HashSet::new())
}

/// Whether a value of type `ty` holds a function, its records' fields included,
/// or a value that may.
fn reaches_a_function(mir: &Mir, ty: TypeId, seen: &mut HashSet<TypeId>) -> bool {
    if !seen.insert(ty) {
        return false;
    }
    match mir.types.get(ty) {
        Some(Type::Function(_) | Type::TypeParam { .. } | Type::Unknown) | None => true,
        Some(Type::Class { name, args }) => {
            args.iter().any(|arg| reaches_a_function(mir, *arg, seen))
                || crate::classify::record_fields(mir, *name)
                    .iter()
                    .any(|field| reaches_a_function(mir, field.ty, seen))
        }
        Some(other) => other
            .children()
            .any(|child| reaches_a_function(mir, child, seen)),
    }
}

/// Whether a list element of type `source` is one a link carries: a concrete
/// element (an erased one already shares its representation), whose type
/// parameters are all Rust generics where the link is written, as `spelled`
/// says: their bounds convert an element both ways. A union is concrete when it has an enum, which
/// `FunctionEmitter::links_element` asks.
pub(crate) fn links_source(mir: &Mir, source: TypeId, spelled: impl Fn(Symbol) -> bool) -> bool {
    !matches!(
        mir.types.get(source),
        Some(Type::Unknown | Type::None(_)) | None
    ) && !crate::generic_bindings::visit_type_params(mir, source, &mut |name| !spelled(name))
}

/// The declared type of `local`.
fn local_ty(locals: &[LocalDecl], local: smelt_mir::LocalId) -> Option<TypeId> {
    usize::try_from(local.0)
        .ok()
        .and_then(|index| locals.get(index))
        .map(|decl| decl.ty)
}

/// The linked conversion of the typed list `list` to an erased-element list,
/// with the element's JavaScript kind `expected`, an expression (the `TypeError`
/// a value of another kind written through the erased side raises), and the element
/// erasure `element` (an expression of `smelt_value`).
pub(crate) fn linked_list_expr(list: &RustExpr, expected: &str, element: &RustExpr) -> RustExpr {
    RustExpr::atom(format!(
        "{{ let smelt_l: SmeltList<_> = {list}.into(); smelt_l.into_linked_unknown_list({expected}, |smelt_value| {element}) }}",
        list = list.tight(),
        element = element.delimited()
    ))
}

/// The list `list` at a slot whose elements are the same objects at another
/// record type ([`shares_elements`]), or the same functions at another type
/// ([`links_functions`]), as `link` (the runtime's method) says: `forward` and
/// `back` (expressions of `smelt_value`) convert one element each way.
pub(crate) fn linked_both_ways_expr(
    link: &str,
    list: &RustExpr,
    forward: &RustExpr,
    back: &RustExpr,
) -> RustExpr {
    RustExpr::atom(format!(
        "{{ let smelt_l: SmeltList<_> = {list}.into(); smelt_l.{link}(|smelt_value| {forward}, |smelt_value| {back}) }}",
        list = list.tight(),
        forward = forward.delimited(),
        back = back.delimited()
    ))
}
