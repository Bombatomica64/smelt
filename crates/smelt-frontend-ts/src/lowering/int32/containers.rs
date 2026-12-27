//! Where the operations on lists, sets, maps and tuples put their operands.
//!
//! Each operand is stored into the container the operation changes, handed on
//! in the result, given to a callback, or only looked at. An operation that is
//! not named here is an unknown one ([`Slot::Unstated`]).

use smelt_hir::{Body, DictProjectionOp, ExprId, ExprKind, ListCallbackOp, Type, TypeId};

use super::{Int32Place, ModuleBuilder, Slot};

/// The part of a container that a value is stored as.
#[derive(Debug, Clone, Copy)]
enum Part {
    /// An element of a list or a set.
    Item,
    /// A key of a map.
    Key,
    /// A value of a map.
    Value,
}

impl ModuleBuilder<'_> {
    /// The slot of what is stored as a `part` of a container of type `ty`.
    fn int32_part_slot(&self, ty: TypeId, part: Part) -> Slot {
        let types = &self.ctx.krate.types;
        let container = smelt_hir::type_normalize::peel_optional(types, ty).0;
        let stored = match (types.get(container), part) {
            (Some(Type::List(item) | Type::Set(item)), Part::Item) => Some(*item),
            (Some(Type::Dict(key, _) | Type::JsMap(key, _)), Part::Key) => Some(*key),
            (Some(Type::Dict(_, value) | Type::JsMap(_, value)), Part::Value) => Some(*value),
            _ => None,
        };
        stored.map_or(Slot::Among(ty), |stored| {
            Slot::Of(stored, Int32Place::Variable("it".to_owned()))
        })
    }

    /// Where the container operation `id` puts each of its operands, in the
    /// order of [`ExprKind::child_exprs`]; `None` for any other expression.
    #[expect(
        clippy::too_many_lines,
        reason = "one table, with a row for each kind of operation"
    )]
    pub(super) fn int32_container_slots(&self, body: &Body, id: ExprId) -> Option<Vec<Slot>> {
        let expr = super::expr_at(body, id);
        let types = &self.ctx.krate.types;
        let ty_of = |operand: ExprId| super::expr_at(body, operand).ty;
        let into = |container: ExprId, part: Part| self.int32_part_slot(ty_of(container), part);
        let resulting = |part: Part| self.int32_part_slot(expr.ty, part);
        // A value that the result is, or holds.
        let kept = Slot::Among(expr.ty);
        // A container that gives its parts to the result.
        let taken_from = |container: ExprId| {
            let ty = smelt_hir::type_normalize::peel_optional(types, ty_of(container)).0;
            Slot::Gives {
                parts: types
                    .get(ty)
                    .map_or_else(Vec::new, |shape| shape.children().collect()),
                into: expr.ty,
            }
        };
        let taken_as = |container: ExprId, part: Part| Slot::Gives {
            parts: match self.int32_part_slot(ty_of(container), part) {
                Slot::Of(stored, _) | Slot::Among(stored) => vec![stored],
                _ => Vec::new(),
            },
            into: expr.ty,
        };
        let read_rest = |mut slots: Vec<Slot>| {
            slots.resize(expr.kind.child_exprs().len(), Slot::Read);
            slots
        };
        let item_of = |list: ExprId| match self.int32_part_slot(ty_of(list), Part::Item) {
            Slot::Of(item, _) | Slot::Among(item) => item,
            _ => ty_of(list),
        };
        let slots = match &expr.kind {
            ExprKind::ListPush { list, .. } | ExprKind::SetAdd { set: list, .. } => {
                vec![Slot::Read, into(*list, Part::Item)]
            }
            ExprKind::ListInsert { list, .. } => {
                vec![Slot::Read, Slot::Read, into(*list, Part::Item)]
            }
            ExprKind::ListExtend { list: into, .. }
            | ExprKind::SetUpdate { set: into, .. }
            | ExprKind::DictUpdate { dict: into, .. } => {
                vec![Slot::Read, Slot::Among(ty_of(*into))]
            }
            ExprKind::ListUnshift { list, items } => std::iter::once(Slot::Read)
                .chain(items.iter().map(|item| {
                    if item.spread {
                        Slot::Among(ty_of(*list))
                    } else {
                        into(*list, Part::Item)
                    }
                }))
                .collect(),
            ExprKind::ListSplice {
                list,
                delete_count,
                items,
                ..
            } => std::iter::once(taken_from(*list))
                .chain(vec![Slot::Read; 1 + usize::from(delete_count.is_some())])
                .chain(items.iter().map(|item| {
                    if item.spread {
                        Slot::Among(ty_of(*list))
                    } else {
                        into(*list, Part::Item)
                    }
                }))
                .collect(),
            ExprKind::ListFill { list, .. } => {
                read_rest(vec![taken_from(*list), into(*list, Part::Item)])
            }
            ExprKind::ListWith { list, .. } => {
                vec![taken_from(*list), Slot::Read, resulting(Part::Item)]
            }
            // The result holds elements of every operand.
            ExprKind::ListConcat { .. } | ExprKind::ListZip { .. } | ExprKind::SetBinary { .. } => {
                expr.kind
                    .child_exprs()
                    .into_iter()
                    .map(taken_from)
                    .collect()
            }
            // The result holds elements of the first; the rest are positions.
            ExprKind::ListSlice { .. }
            | ExprKind::ListFlat { .. }
            | ExprKind::ListRepeat { .. }
            | ExprKind::ListCopy { .. }
            | ExprKind::ListReversed { .. }
            | ExprKind::ListReverse { .. }
            | ExprKind::ListCopyWithin { .. }
            | ExprKind::ListProjection { .. }
            | ExprKind::ListEnumerate { .. }
            | ExprKind::ListRandomChoice { .. }
            | ExprKind::ListIterator { .. }
            | ExprKind::ListPop { .. }
            | ExprKind::ListShift { .. }
            | ExprKind::ListToSet { .. }
            | ExprKind::ListPairsToDict { .. }
            | ExprKind::ListToTuple { .. }
            | ExprKind::TupleToList { .. }
            | ExprKind::TupleToSet { .. }
            | ExprKind::TupleSlice { .. }
            | ExprKind::SetCopy { .. }
            | ExprKind::SetProjection { .. }
            | ExprKind::DictCopy { .. }
            | ExprKind::CollectionAt { .. }
            | ExprKind::DictPopItem { .. }
            | ExprKind::OptionalField { .. }
            | ExprKind::OptionalIndex { .. } => read_rest(
                expr.kind
                    .child_exprs()
                    .into_iter()
                    .take(1)
                    .map(taken_from)
                    .collect(),
            ),
            ExprKind::TupleIndex { tuple, index } => vec![match types.get(ty_of(*tuple)) {
                Some(Type::Tuple(items)) => Slot::Gives {
                    parts: items.get(*index).copied().into_iter().collect(),
                    into: expr.ty,
                },
                _ => taken_from(*tuple),
            }],
            ExprKind::DictProjection { op, dict: from }
            | ExprKind::CollectionIterator {
                op,
                collection: from,
                ..
            } => vec![match op {
                DictProjectionOp::Values => taken_as(*from, Part::Value),
                DictProjectionOp::Keys => taken_as(*from, Part::Key),
                _ => taken_from(*from),
            }],
            // The rest is a key and what the result is when it is missing.
            ExprKind::DictGet { dict, default, .. } | ExprKind::DictPop { dict, default, .. } => {
                let mut slots = vec![taken_as(*dict, Part::Value), Slot::Read];
                slots.extend(default.map(|_| kept));
                slots
            }
            ExprKind::DictSet { dict, .. } => {
                vec![Slot::Read, into(*dict, Part::Key), into(*dict, Part::Value)]
            }
            ExprKind::DictSetDefault { dict, .. } => {
                vec![
                    taken_as(*dict, Part::Value),
                    into(*dict, Part::Key),
                    into(*dict, Part::Value),
                ]
            }
            // The result is the operand itself, a copy of it or an element.
            ExprKind::PresentValue { value, .. }
            | ExprKind::StructuredClone { operand: value, .. } => {
                vec![Slot::Gives {
                    parts: vec![ty_of(*value)],
                    into: expr.ty,
                }]
            }
            // They look at their operands, or drop elements.
            ExprKind::ListContains { .. }
            | ExprKind::ListSearch { .. }
            | ExprKind::ListIndex { .. }
            | ExprKind::ListCount { .. }
            | ExprKind::ListRemove { .. }
            | ExprKind::ListClear { .. }
            | ExprKind::ListFromLength { .. }
            | ExprKind::ListWithCapacity { .. }
            | ExprKind::ArrayLength { .. }
            | ExprKind::SetContains { .. }
            | ExprKind::SetRemove { .. }
            | ExprKind::SetClear { .. }
            | ExprKind::SetDisjoint { .. }
            | ExprKind::SetRelation { .. }
            | ExprKind::TupleContains { .. }
            | ExprKind::DictContainsKey { .. }
            | ExprKind::RemovalCount { .. }
            | ExprKind::EnumeratedKeyKept { .. }
            | ExprKind::DictRemoveKey { .. }
            | ExprKind::DictClear { .. }
            | ExprKind::WalkGoesOn { .. }
            | ExprKind::CollectionNext { .. }
            | ExprKind::CheckedCollectionNext { .. }
            | ExprKind::Len { .. }
            | ExprKind::IsEmpty { .. }
            | ExprKind::StringJoin { .. } => read_rest(Vec::new()),
            ExprKind::ListCallback { op, list, .. } => {
                let given = vec![Some(item_of(*list)), None, Some(ty_of(*list))];
                let (list, returned) = match op {
                    // The result holds what the callback returns.
                    ListCallbackOp::Map | ListCallbackOp::FlatMap => (Slot::Read, Some(expr.ty)),
                    ListCallbackOp::Filter | ListCallbackOp::Find | ListCallbackOp::FindLast => {
                        (taken_from(*list), None)
                    }
                    ListCallbackOp::FindIndex
                    | ListCallbackOp::FindLastIndex
                    | ListCallbackOp::Some
                    | ListCallbackOp::Every
                    | ListCallbackOp::ForEach => (Slot::Read, None),
                };
                vec![list, Slot::Callback { given, returned }]
            }
            ExprKind::ListFromLengthMap { .. } => vec![
                Slot::Read,
                Slot::Callback {
                    given: Vec::new(),
                    returned: Some(expr.ty),
                },
            ],
            // The first call takes the initial value, or the first element.
            ExprKind::ListReduce { list, initial, .. } => {
                let callback = Slot::Callback {
                    given: vec![
                        Some(expr.ty),
                        Some(item_of(*list)),
                        None,
                        Some(ty_of(*list)),
                    ],
                    returned: Some(expr.ty),
                };
                match initial {
                    Some(_) => vec![Slot::Read, kept, callback],
                    None => vec![taken_from(*list), callback],
                }
            }
            ExprKind::ListSort {
                list,
                comparator,
                key,
                ..
            } => {
                let item = item_of(*list);
                let compared = Slot::Callback {
                    given: vec![Some(item), Some(item)],
                    returned: None,
                };
                let mut slots = vec![taken_from(*list)];
                slots.extend(comparator.iter().chain(key).map(|_| compared.clone()));
                slots
            }
            ExprKind::ListSorted { list, key, .. } => {
                let keyed = Slot::Callback {
                    given: vec![Some(item_of(*list))],
                    returned: None,
                };
                std::iter::once(taken_from(*list))
                    .chain(key.map(|_| keyed))
                    .collect()
            }
            _ => return None,
        };
        Some(slots)
    }
}
