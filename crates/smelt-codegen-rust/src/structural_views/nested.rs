//! Properties that hold another record.
//!
//! ```ts
//! interface Link { id: number; next?: Link }
//! class Cell { next?: Cell; constructor(public id: number) {} }
//! const a = new Cell(1); a.next = a;
//! const link: Link = a;
//! link.next === link;         // true
//! link.next!.id = 5; a.id;    // 5
//! ```
//!
//! `link` is `a`, and so is `link.next`. A `Cell` stores its `next` as a `Cell`, so
//! the accessor hands out a view of the cell it finds there: the same conversion
//! `link` itself went through, and one more reference to the object. Nothing is
//! copied, which is why a ring has an end.
//!
//! Whether a `Cell` is a `Link` then depends on whether its `next` is one, which
//! `smelt_hir::record_views::seen_as` decides over all the pairs together. The plan
//! needs every such pair as an edge of its own ([`add_edges`]): the view of `next` is
//! only there if a `Cell` implements the trait.
//!
//! A `Link` that is no `Cell` can be written there. The field cannot hold it and it is
//! kept beside the object (`crate::stray_storage`), as any other such value is.
//!
//! A list, a map or a tuple of records is not read this way: its elements are, but the
//! container around them would be a new one at each read. Such a record is converted
//! as before.

use std::collections::{BTreeSet, HashMap, HashSet};

use smelt_hir::record_views::{Slot, nested_records, seen_as, slot_of};
use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::Mir;

use super::code::answered_type;
use super::{
    Subclasses, ViewedField, lends_as_base, reachable, record_instance, record_type_params,
    shares_state, view_instance,
};
use crate::EmitError;
use crate::emitter::{EmitContext, FunctionEmitter};
use crate::generic_bindings::{CalleeTypeParamBindings, substituted_type_id_interning};
use crate::runtime_demand::Need;

/// How an object of the first type of `pair` answers the properties of the second,
/// `None` when it is no such record.
fn slots(mir: &Mir, (held, wanted): (TypeId, TypeId)) -> Option<Vec<Slot>> {
    let (
        Some(Type::Class { name, args }),
        Some(Type::Class {
            name: seen,
            args: asked,
        }),
    ) = (mir.types.get(held), mir.types.get(wanted))
    else {
        return None;
    };
    let instance = record_instance(mir, *name, *seen).filter(shares_state)?;
    let lent = |cell: &Symbol| lends_as_base(mir, *cell, *name, *seen);
    if !Subclasses::of(mir).descendants(*name).iter().all(lent) {
        return None;
    }
    let params = record_type_params(mir, *name);
    let mut own = CalleeTypeParamBindings::unbound(params.clone());
    for (param, bound) in params.iter().zip(args) {
        own.state(*param, *bound);
    }
    let here = |ty: TypeId| substituted_type_id_interning(mir, ty, &own);
    let at = instance.args.iter().map(|ty| here(*ty));
    if at.collect::<Option<Vec<_>>>()? != *asked {
        return None;
    }
    instance
        .fields
        .iter()
        .map(|field| {
            if field.code.is_some() {
                return Some(Slot::Stored);
            }
            // What it has none of is kept beside it, which `super::absent_edges_refused`
            // has the last word on.
            let Some(stored) = field.held else {
                return Some(Slot::Stored);
            };
            Some(slot_of(&mir.types, here(stored)?, here(field.wanted)?))
        })
        .collect()
}

/// The pairs of records a property stored at `held` and seen at `wanted` is answered
/// through: the record it holds as the one it is read as, and those that a read of one
/// of its own properties arrives at. `None` when it is not answered so.
fn pairs(mir: &Mir, held: TypeId, wanted: TypeId) -> Option<Vec<(TypeId, TypeId)>> {
    seen_as(nested_records(&mir.types, held, wanted)?, |pair| {
        slots(mir, pair)
    })
}

/// Whether a property stored at `held` is read at `wanted` as a view of the record it
/// holds.
pub(super) fn is_answered(mir: &Mir, held: TypeId, wanted: TypeId) -> bool {
    pairs(mir, held, wanted).is_some()
}

/// The pairs of record names that the properties of an object built as `source` need
/// when it is seen as `target`.
pub(super) fn names(mir: &Mir, source: Symbol, target: Symbol) -> HashSet<(Symbol, Symbol)> {
    names_at(mir, source, target, |field| field.held)
}

/// [`names`] of the records its getters answer. The object is seen as `target`
/// without them too: such a record is then converted at each read.
fn computed_names(mir: &Mir, source: Symbol, target: Symbol) -> HashSet<(Symbol, Symbol)> {
    names_at(mir, source, target, |field| {
        answered_type(mir, source, field)
    })
}

/// The pairs the properties of an object built as `source` are read through when it is
/// seen as `target`, `held` being the type it has one at.
fn names_at(
    mir: &Mir,
    source: Symbol,
    target: Symbol,
    held: impl Fn(&ViewedField) -> Option<TypeId>,
) -> HashSet<(Symbol, Symbol)> {
    let name = |ty| match mir.types.get(ty) {
        Some(Type::Class { name, .. }) => Some(*name),
        _ => None,
    };
    record_instance(mir, source, target)
        .into_iter()
        .flat_map(|instance| instance.fields)
        .filter_map(|field| pairs(mir, held(&field)?, field.wanted))
        .flatten()
        .filter_map(|(own, seen)| Some((name(own)?, name(seen)?)))
        .collect()
}

/// Which record types an object is seen as, by position.
struct Reach {
    /// By each type, the ones its values are handed to.
    onward: HashMap<usize, Vec<usize>>,
    /// The reverse.
    back: HashMap<usize, Vec<usize>>,
}

impl Reach {
    /// Along `edges`.
    fn of(edges: &BTreeSet<(usize, usize)>) -> Self {
        let (mut onward, mut back) = (HashMap::new(), HashMap::new());
        for (from, to) in edges {
            let onward_of: &mut Vec<usize> = onward.entry(*from).or_default();
            onward_of.push(*to);
            let back_of: &mut Vec<usize> = back.entry(*to).or_default();
            back_of.push(*from);
        }
        Self { onward, back }
    }

    /// The pairs of `edges` between which an object passes `edge`.
    fn across(&self, edge: (usize, usize)) -> Vec<(usize, usize)> {
        let further = reachable([edge.1], &self.onward);
        reachable([edge.0], &self.back)
            .into_iter()
            .flat_map(|cell| further.iter().map(move |seen| (cell, *seen)))
            .filter(|(cell, seen)| cell != seen)
            .collect()
    }

    /// Whether an object of the first type is seen as the second.
    fn has(&self, (from, to): (usize, usize)) -> bool {
        reachable([from], &self.onward).contains(&to)
    }
}

/// Every record type of the program by position in the plan.
pub(super) struct Records<'plan, 'mir> {
    /// The program.
    pub(super) mir: &'mir Mir,
    /// The types in order.
    pub(super) order: &'plan [Symbol],
    /// Where each one is.
    pub(super) position: &'plan HashMap<Symbol, usize>,
    /// The classes below each class.
    pub(super) subclasses: &'plan Subclasses<'mir>,
}

impl Records<'_, '_> {
    /// The edges the properties of an object built as `pair.0` need when it is seen as
    /// `pair.1`: each record they hold, and each class below that one, whose instances
    /// may be there.
    fn needed(&self, pair: (usize, usize)) -> Vec<(usize, usize)> {
        self.edges_of(pair, names)
    }

    /// The edges by which the records its getters answer are views too.
    fn wished(&self, pair: (usize, usize)) -> Vec<(usize, usize)> {
        self.edges_of(pair, computed_names)
    }

    /// The edges for the pairs `names_of` answers for the types of `pair`.
    fn edges_of(
        &self,
        pair: (usize, usize),
        names_of: impl Fn(&Mir, Symbol, Symbol) -> HashSet<(Symbol, Symbol)>,
    ) -> Vec<(usize, usize)> {
        let (Some(source), Some(target)) = (self.order.get(pair.0), self.order.get(pair.1)) else {
            return Vec::new();
        };
        names_of(self.mir, *source, *target)
            .into_iter()
            .flat_map(|(held, wanted)| {
                std::iter::once(held)
                    .chain(self.subclasses.descendants(held))
                    .map(move |cell| (cell, wanted))
            })
            .filter_map(|(cell, wanted)| {
                Some((*self.position.get(&cell)?, *self.position.get(&wanted)?))
            })
            .collect()
    }

    /// Add to `edges` those the properties of its objects need, until all are there.
    /// Answers whether any was missing.
    pub(super) fn add_edges(&self, edges: &mut BTreeSet<(usize, usize)>) -> bool {
        let given = edges.len();
        let mut pending: Vec<(usize, usize)> = edges.iter().copied().collect();
        let mut asked: HashSet<(usize, usize)> = HashSet::new();
        while !pending.is_empty() {
            let reach = Reach::of(edges);
            let missing: BTreeSet<(usize, usize)> = pending
                .into_iter()
                .flat_map(|edge| reach.across(edge))
                .filter(|pair| asked.insert(*pair))
                .flat_map(|pair| self.needed(pair).into_iter().chain(self.wished(pair)))
                .filter(|pair| !reach.has(*pair))
                .collect();
            edges.extend(missing.iter().copied());
            pending = missing.into_iter().collect();
        }
        edges.len() > given
    }

    /// Whether an object built as `pair.0` has an answer for every property of
    /// `pair.1`.
    fn answers(&self, pair: (usize, usize)) -> bool {
        self.order
            .get(pair.0)
            .zip(self.order.get(pair.1))
            .is_some_and(|(cell, seen)| view_instance(self.mir, *cell, *seen).is_some())
    }

    /// Take out of `edges` those that hand an object to a type that it does not answer
    /// for, or whose accessors need a pair that is not there (any more). An object
    /// built as `X` and seen as `S` is seen as every type an `S` is.
    pub(super) fn drop_unanswered(&self, edges: &mut BTreeSet<(usize, usize)>) {
        loop {
            let reach = Reach::of(edges);
            let refused = edges.iter().copied().find(|edge| {
                reach.across(*edge).into_iter().any(|pair| {
                    !self.answers(pair)
                        || self.needed(pair).into_iter().any(|next| !reach.has(next))
                })
            });
            let Some(edge) = refused else {
                return;
            };
            edges.remove(&edge);
        }
    }
}

/// The type parameters `ty` names.
pub(crate) fn params_of(mir: &Mir, ty: TypeId) -> HashSet<Symbol> {
    let mut found = HashSet::new();
    crate::generic_bindings::visit_type_params(mir, ty, &mut |name| {
        found.insert(name);
        false
    });
    found
}

/// `value`, an owned record of type `held`, as a view of the type `wanted`.
pub(super) fn view_text(
    mir: &Mir,
    context: &EmitContext,
    value: &str,
    (held, wanted): (TypeId, TypeId),
) -> Result<String, EmitError> {
    let (Some(Type::Class { name, .. }), Some(Type::Class { name: seen, .. })) =
        (mir.types.get(held), mir.types.get(wanted))
    else {
        return Err(EmitError::new("a nested view is of no record"));
    };
    let target = super::scoped_type_text(mir, context, wanted, &params_of(mir, held))?;
    let args = target
        .find('<')
        .and_then(|start| target.get(start..))
        .unwrap_or_default();
    super::upcast_handle_expr(context, *name, *seen, args, value)
}

/// `value`, an owned view of the type `wanted`, as a `Result`: the record of type
/// `held` it is, or it erased when it is another object.
pub(super) fn own_record_text(
    mir: &Mir,
    context: &EmitContext,
    value: &str,
    pair: (TypeId, TypeId),
) -> Result<String, EmitError> {
    let own = own_record_option(mir, context, pair)?;
    Ok(format!(
        "{{ let smelt_struct_value = {value}; match {own} {{ Some(smelt_own) => Ok(smelt_own), None => Err(IntoSmeltUnknown::into_smelt_unknown(smelt_struct_value)) }} }}"
    ))
}

/// `value`, an owned view of the type `wanted`, stored at `held` where the program
/// writes no other object through the view.
///
/// Another object is one the plan of the writes (`crate::stray_storage`) missed. It
/// is converted by the erased runtime; a program without that one stops, as for any
/// write no statement makes ([`super::unwritten_text`]).
pub(super) fn stored_record_text(
    mir: &Mir,
    context: &EmitContext,
    value: &str,
    (wanted, held): (TypeId, TypeId),
    held_text: &str,
) -> Result<String, EmitError> {
    if context.demand().has(Need::Unknown) {
        let own = own_record_text(mir, context, value, (wanted, held))?;
        return Ok(format!(
            "{own}.unwrap_or_else(smelt_view_store::<{held_text}>)"
        ));
    }
    let own = own_record_option(mir, context, (wanted, held))?;
    Ok(format!(
        "{{ let smelt_struct_value = {value}; match {own} {{ Some(smelt_own) => smelt_own, None => ::std::unreachable!(\"no statement writes another object through this view\") }} }}"
    ))
}

/// `smelt_struct_value`, an owned view of the type `wanted`, as an `Option` of the
/// record of type `held` it is.
fn own_record_option(
    mir: &Mir,
    context: &EmitContext,
    (wanted, held): (TypeId, TypeId),
) -> Result<String, EmitError> {
    let host = mir
        .functions
        .first()
        .ok_or_else(|| EmitError::new("a program with a view has no function"))?;
    let item = FunctionEmitter::for_generated_item(mir, context, host, params_of(mir, held))?;
    Ok(item
        .structural_view_downcast_expr(wanted, held)?
        .unwrap_or_else(|| "None".to_owned()))
}
