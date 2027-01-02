//! What an operation of a list, a dictionary or an optional value moves where:
//! the part of [`super::carrier_use`] about the containers.
//!
//! Each of these operations is written over the container's own Rust type and
//! asks nothing of a value of a type parameter it holds. What can need the
//! erased runtime is only a value that changes its type on the way: an item
//! into the list, an entry out of the dictionary, an argument of a callback.
//! A receiver that is not a container itself (a value of a type parameter, a
//! union) is answered through the erased value.

use smelt_hir::{DictProjectionOp, ListCallbackOp, ListProjectionOp, UnaryOp};
use smelt_mir::MirListSpliceItem;

use super::carrier_use::Moves;
use super::coercion::{ContainerStep, Conversion, RecordStep};
use super::*;

impl FunctionEmitter<'_> {
    /// `ty` without the absent value it may hold.
    pub(super) fn present(&self, ty: TypeId) -> TypeId {
        smelt_hir::type_normalize::peel_optional(&self.mir.types, ty).0
    }

    /// The type of what a list of type `ty` holds, its own absence excluded: a
    /// receiver that may be absent is not the list.
    fn item_of(&self, ty: TypeId) -> Option<TypeId> {
        match self.mir.types.get(ty) {
            Some(Type::List(item)) => Some(*item),
            _ => None,
        }
    }

    /// The types of the key and the value of a dictionary of type `ty`.
    fn entry_of(&self, ty: TypeId) -> Option<(TypeId, TypeId)> {
        match self.mir.types.get(ty) {
            Some(Type::Dict(key, value)) => Some((*key, *value)),
            _ => None,
        }
    }

    /// The types of the two parts of a pair of type `ty`.
    fn pair_of(&self, ty: TypeId) -> Option<(TypeId, TypeId)> {
        match self.mir.types.get(ty) {
            Some(Type::Tuple(parts)) => match parts[..] {
                [first, second] => Some((first, second)),
                _ => None,
            },
            _ => None,
        }
    }

    /// A value of type `source` as the answer of an operation whose result goes
    /// to a `slot`: present there, or not used where nothing is asked about the
    /// slot. What is absent already in the container is absent in the
    /// answer.
    fn answer(&self, source: TypeId, slot: TypeId) -> Moves {
        if self.is_asked_about(slot) {
            vec![(self.present(source), self.present(slot))]
        } else {
            Moves::new()
        }
    }

    /// The values the list operation `value`, whose result goes to a `slot`,
    /// moves; `None` for one that needs the erased runtime.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "`moves_of` names every operation and sends the ones of a list here"
    )]
    #[expect(clippy::too_many_lines, reason = "one arm for each list operation")]
    pub(super) fn list_moves(
        &self,
        value: &Rvalue,
        slot: TypeId,
    ) -> Result<Option<Moves>, EmitError> {
        let ty = |operand: &Operand| self.operand_ty(operand);
        let is_python = self.function.language == smelt_hir::Language::Python;
        Ok(match value {
            // The list, or a new one of its items.
            Rvalue::ListSlice { list, .. }
            | Rvalue::ListReverse { list }
            | Rvalue::ListReversed { list }
            | Rvalue::ListCopyWithin { list, .. }
            | Rvalue::ListResize { list, .. }
            | Rvalue::ListClear { list }
            | Rvalue::ListRepeat { list, .. }
            | Rvalue::PyListDeleteAt { list, .. }
            | Rvalue::PythonSliceDelete { list, .. }
            | Rvalue::PythonStepSlice { sequence: list, .. } => {
                let own = ty(list)?;
                self.item_of(own).map(|_| self.answer(own, slot))
            }
            Rvalue::ListFromLength { .. } => self.item_of(slot).map(|_| Moves::new()),
            Rvalue::ListFlat { list, depth: None } => self
                .item_of(ty(list)?)
                .filter(|inner| self.item_of(*inner).is_some())
                .map(|inner| self.answer(inner, slot)),

            // An item out of it.
            Rvalue::ListPop { list, .. }
            | Rvalue::ListShift { list }
            | Rvalue::PyListPopAt { list, .. } => {
                self.item_of(ty(list)?).map(|item| self.answer(item, slot))
            }

            // Items into it.
            Rvalue::ListSplice { list, items, .. } | Rvalue::ListUnshift { list, items } => {
                self.spliced(ty(list)?, items, slot)?
            }
            Rvalue::ListExtend { list, other } => {
                let own = ty(list)?;
                self.item_of(own)
                    .and(self.item_of(ty(other)?))
                    .map(|_| Ok::<_, EmitError>(vec![(ty(other)?, own)]))
                    .transpose()?
            }
            Rvalue::ListInsert { list, item, .. }
            | Rvalue::ListWith {
                list, value: item, ..
            }
            | Rvalue::ListFill {
                list, value: item, ..
            } => {
                let own = ty(list)?;
                match self.item_of(own) {
                    Some(held) => {
                        let mut moves = self.answer(own, slot);
                        moves.push((ty(item)?, held));
                        Some(moves)
                    }
                    None => None,
                }
            }

            // Python's `==` of a type parameter is its type argument's.
            Rvalue::ListRemove { list, .. } | Rvalue::ListCount { list, .. } if is_python => {
                self.item_of(ty(list)?).map(|_| Moves::new())
            }

            // In the order a function of the program gives. Without one,
            // JavaScript compares the texts of the items, and it asks each
            // whether it is `undefined`.
            Rvalue::ListSort { .. } if self.sort_asks_its_items(value) => None,
            Rvalue::ListSort {
                list,
                comparator: Some(by),
                key: None,
                ..
            } => self.ordered_by(ty(list)?, by, 2, slot)?,
            Rvalue::ListSort {
                list,
                comparator: None,
                key: Some(by),
                ..
            }
            | Rvalue::ListSorted {
                list,
                key: Some(by),
                ..
            } => self.ordered_by(ty(list)?, by, 1, slot)?,

            // By the rule of its items' own type, which no type parameter has.
            Rvalue::ListSort {
                list,
                comparator: None,
                key: None,
                ..
            }
            | Rvalue::ListSorted {
                list, key: None, ..
            } if is_python => {
                let own = ty(list)?;
                self.item_of(own)
                    .filter(|item| !self.is_generic(*item))
                    .map(|_| self.answer(own, slot))
            }

            Rvalue::ListIterator { op, list } => {
                match (op, self.item_of(ty(list)?), self.mir.types.get(slot)) {
                    (
                        ListProjectionOp::Values,
                        Some(item),
                        Some(Type::Generator { yield_ty, .. }),
                    ) => Some(vec![(item, *yield_ty)]),
                    _ => None,
                }
            }
            Rvalue::TupleToList { tuple } => {
                match (self.mir.types.get(ty(tuple)?), self.item_of(slot)) {
                    (Some(Type::Tuple(parts)), Some(item)) => {
                        Some(parts.iter().map(|part| (*part, item)).collect())
                    }
                    _ => None,
                }
            }

            // Beside their positions, or the items of another list.
            Rvalue::ListEnumerate { list } => {
                match (
                    self.item_of(ty(list)?),
                    self.item_of(slot).and_then(|pair| self.pair_of(pair)),
                ) {
                    (Some(item), Some((_, held))) => Some(vec![(item, held)]),
                    _ => None,
                }
            }
            Rvalue::ListZip { left, right } => {
                match (
                    self.item_of(ty(left)?),
                    self.item_of(ty(right)?),
                    self.item_of(slot).and_then(|pair| self.pair_of(pair)),
                ) {
                    (Some(one), Some(other), Some((first, second))) => {
                        Some(vec![(one, first), (other, second)])
                    }
                    _ => None,
                }
            }

            Rvalue::ListCallback {
                op, list, callback, ..
            } => self.visited(*op, ty(list)?, callback, slot)?,
            Rvalue::ListReduce {
                list,
                initial,
                callback,
                ..
            } => {
                let first = initial.as_ref().map(ty).transpose()?;
                self.folded(ty(list)?, first, callback, slot)?
            }
            _ => None,
        })
    }

    /// The items `items` spliced into a list of type `own`, and the list that
    /// goes to a `slot`.
    fn spliced(
        &self,
        own: TypeId,
        items: &[MirListSpliceItem],
        slot: TypeId,
    ) -> Result<Option<Moves>, EmitError> {
        let Some(held) = self.item_of(own) else {
            return Ok(None);
        };
        let mut moves = self.answer(own, slot);
        for item in items {
            let given = self.operand_ty(&item.value)?;
            if item.spread && self.item_of(given).is_none() {
                return Ok(None);
            }
            moves.push((given, if item.spread { own } else { held }));
        }
        Ok(Some(moves))
    }

    /// The parameters of the function value `callback` and what it returns;
    /// `None` for one with a rest parameter, which takes its arguments as a list.
    fn callback_types(
        &self,
        callback: &Operand,
    ) -> Result<Option<(Vec<TypeId>, TypeId)>, EmitError> {
        Ok(match self.mir.types.get(self.operand_ty(callback)?) {
            Some(Type::Function(signature)) if signature.rest.is_none() => {
                Some((signature.params.clone(), signature.return_ty))
            }
            _ => None,
        })
    }

    /// A list of type `own` ordered by the function `by`, which takes `taken` of
    /// its items, as the answer at a `slot`.
    fn ordered_by(
        &self,
        own: TypeId,
        by: &Operand,
        taken: usize,
        slot: TypeId,
    ) -> Result<Option<Moves>, EmitError> {
        let (Some(item), Some((params, returned))) = (self.item_of(own), self.callback_types(by)?)
        else {
            return Ok(None);
        };
        if self.is_generic(returned) {
            return Ok(None);
        }
        let mut moves = self.answer(own, slot);
        moves.extend(params.into_iter().take(taken).map(|param| (item, param)));
        Ok(Some(moves))
    }

    /// The arguments `given` to a callback that takes `params`, `None` standing
    /// for the position, which is a number; or `None` for a callback that takes
    /// the position as something of a type parameter.
    fn given(&self, params: &[TypeId], given: &[Option<TypeId>]) -> Option<Moves> {
        let mut moves = Moves::new();
        for (param, source) in params.iter().zip(given) {
            match source {
                Some(source_ty) => moves.push((*source_ty, *param)),
                None if self.is_generic(*param) => return None,
                None => {}
            }
        }
        Some(moves)
    }

    /// The items of a list of type `own` given to `callback`, and what `op`
    /// answers at a `slot`.
    fn visited(
        &self,
        op: ListCallbackOp,
        own: TypeId,
        callback: &Operand,
        slot: TypeId,
    ) -> Result<Option<Moves>, EmitError> {
        let (Some(item), Some((params, returned))) =
            (self.item_of(own), self.callback_types(callback)?)
        else {
            return Ok(None);
        };
        let Some(mut moves) = self.given(&params, &[Some(item), None, Some(own)]) else {
            return Ok(None);
        };
        match op {
            ListCallbackOp::Map => match self.item_of(slot) {
                Some(made) => moves.push((returned, made)),
                None => return Ok(None),
            },
            ListCallbackOp::FlatMap if self.item_of(returned).is_some() => {
                moves.extend(self.answer(returned, slot));
            }
            ListCallbackOp::FlatMap => return Ok(None),
            ListCallbackOp::ForEach => {}
            ListCallbackOp::Filter
            | ListCallbackOp::Find
            | ListCallbackOp::FindLast
            | ListCallbackOp::FindIndex
            | ListCallbackOp::FindLastIndex
            | ListCallbackOp::Some
            | ListCallbackOp::Every => {
                // Whether a value of a type parameter is truthy is asked of it.
                if self.is_generic(returned) || !self.truth(returned)?.is_typed() {
                    return Ok(None);
                }
                let answered = if op == ListCallbackOp::Filter {
                    own
                } else {
                    item
                };
                moves.extend(self.answer(answered, slot));
            }
        }
        Ok(Some(moves))
    }

    /// The items of a list of type `own` folded by `callback` from a value of
    /// type `first`, or from the first item.
    fn folded(
        &self,
        own: TypeId,
        first: Option<TypeId>,
        callback: &Operand,
        slot: TypeId,
    ) -> Result<Option<Moves>, EmitError> {
        let (Some(item), Some((params, returned))) =
            (self.item_of(own), self.callback_types(callback)?)
        else {
            return Ok(None);
        };
        let Some(mut moves) = self.given(&params, &[Some(slot), Some(item), None, Some(own)])
        else {
            return Ok(None);
        };
        moves.extend([(first.unwrap_or(item), slot), (returned, slot)]);
        Ok(Some(moves))
    }

    /// The values the dictionary operation `value`, whose result goes to a
    /// `slot`, moves; `None` for one that needs the erased runtime.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "`moves_of` names every operation and sends the ones of a dictionary here"
    )]
    pub(super) fn dict_moves(
        &self,
        value: &Rvalue,
        slot: TypeId,
    ) -> Result<Option<Moves>, EmitError> {
        let ty = |operand: &Operand| self.operand_ty(operand);
        Ok(match value {
            // A Python value of no static type is compared as itself.
            Rvalue::DictContainsKey { dict, key, .. }
                if let Some((own, _)) = self.entry_of(ty(dict)?)
                    && self.is_untyped_key_of(key, own)? =>
            {
                Some(Vec::new())
            }
            Rvalue::DictContainsKey { dict, key, .. }
            | Rvalue::EnumeratedKeyKept {
                object: dict, key, ..
            }
            | Rvalue::DictRemoveKey { dict, key, .. } => self
                .entry_of(ty(dict)?)
                .map(|(own, _)| Ok::<_, EmitError>(vec![(ty(key)?, own)]))
                .transpose()?,
            // Its answer is the dictionary, of the one type.
            Rvalue::DictSet {
                dict,
                key,
                value: put,
            } => match self.entry_of(ty(dict)?) {
                Some((own, held)) => Some(vec![(ty(key)?, own), (ty(put)?, held)]),
                None => None,
            },
            Rvalue::DictGet { dict, key, default } | Rvalue::DictPop { dict, key, default } => {
                match self.entry_of(ty(dict)?) {
                    Some((own, held)) => {
                        let mut moves = self.answer(held, slot);
                        moves.push((ty(key)?, own));
                        if let Some(other) = default {
                            moves.push((ty(other)?, slot));
                        }
                        Some(moves)
                    }
                    None => None,
                }
            }
            Rvalue::DictProjection { op, dict } => {
                match (op, self.entry_of(ty(dict)?), self.item_of(slot)) {
                    (DictProjectionOp::Values, Some((_, held)), Some(item)) => {
                        Some(vec![(held, item)])
                    }
                    (DictProjectionOp::Entries, Some((own, held)), Some(item)) => self
                        .pair_of(item)
                        .map(|(first, second)| vec![(own, first), (held, second)]),
                    _ => None,
                }
            }
            Rvalue::DictCopy { dict } | Rvalue::DictClear { dict } => {
                let own = ty(dict)?;
                self.entry_of(own).map(|_| self.answer(own, slot))
            }
            Rvalue::DictEntryPush { entry, item, .. } => self
                .item_of(ty(entry)?)
                .map(|held| Ok::<_, EmitError>(vec![(ty(item)?, held)]))
                .transpose()?,
            Rvalue::DictPopItem { dict } => match (self.entry_of(ty(dict)?), self.pair_of(slot)) {
                (Some((own, held)), Some((first, second))) => {
                    Some(vec![(own, first), (held, second)])
                }
                _ => None,
            },
            Rvalue::DictUpdate { dict, other } => {
                self.merged(ty(dict)?, std::slice::from_ref(other), slot)?
            }
            Rvalue::DictAssign {
                target, sources, ..
            } => self.merged(ty(target)?, sources, slot)?,
            Rvalue::ListPairsToDict { list } => {
                match (
                    self.item_of(ty(list)?).and_then(|pair| self.pair_of(pair)),
                    self.entry_of(slot),
                ) {
                    (Some((first, second)), Some((own, held))) => {
                        Some(vec![(first, own), (second, held)])
                    }
                    _ => None,
                }
            }
            _ => None,
        })
    }

    /// The values that `conversion` of a `source` to a `target` converts one by
    /// one; `None` for one that is no copy or view of a container's parts.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "any other conversion is no copy of parts"
    )]
    pub(super) fn parts_moved(
        &self,
        conversion: &Conversion,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<Option<Moves>, EmitError> {
        let Conversion::Container(step) = conversion else {
            return Ok(match conversion {
                Conversion::Record(RecordStep::DictView) => self.dict_view_moves(source, target),
                Conversion::Record(RecordStep::OfEntries) => {
                    self.record_of_entries_moves(source, target)?
                }
                _ => None,
            });
        };
        let types = &self.mir.types;
        let (Some(from), Some(to)) = (types.get(source), types.get(target)) else {
            return Ok(None);
        };
        Ok(match (step, from, to) {
            (ContainerStep::Tuple, Type::Tuple(held), Type::Tuple(wanted)) => {
                Some(held.iter().copied().zip(wanted.iter().copied()).collect())
            }
            (ContainerStep::Set, Type::Set(held), Type::Set(wanted)) => {
                Some(vec![(*held, *wanted)])
            }
            (ContainerStep::TupleToList, Type::Tuple(held), Type::List(item)) => {
                Some(held.iter().map(|part| (*part, *item)).collect())
            }
            // A list that is too short gives the default of its items.
            (ContainerStep::ListToTuple, Type::List(item), Type::Tuple(wanted))
                if crate::stdlib::is_python(self.mir) && self.default_is_typed(*item) =>
            {
                Some(wanted.iter().map(|part| (*item, *part)).collect())
            }
            // Under the positions, which are numbers.
            (ContainerStep::ListToDict, Type::List(item), Type::Dict(key, held)) => {
                Some(vec![(self.type_id(Type::Int)?, *key), (*item, *held)])
            }
            (ContainerStep::DictEntries, ..) => self.entries_moved(source, target, scope)?,
            _ => None,
        })
    }

    /// The keys and the values of the dictionary `source` as those of the dictionary
    /// `target`.
    fn entries_moved(
        &self,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<Option<Moves>, EmitError> {
        let (Some((own, held)), Some((key, item))) = (self.entry_of(source), self.entry_of(target))
        else {
            return Ok(None);
        };
        // JavaScript writes the text of a key of another type.
        let is_plain = (own == key || self.function.language == smelt_hir::Language::Python)
            && self.kept_entry_at(own, held, item, scope)?.is_none();
        Ok(is_plain.then(|| vec![(own, key), (held, item)]))
    }

    /// The dictionaries `sources` merged into one of type `own`, which goes to a
    /// `slot`.
    fn merged(
        &self,
        own: TypeId,
        sources: &[Operand],
        slot: TypeId,
    ) -> Result<Option<Moves>, EmitError> {
        let scope = self.render_scope();
        let mut moves = self.answer(own, slot);
        for source in sources {
            // Entries under keys of another type are converted one by one from
            // the erased view of their dictionary.
            let given = self.operand_ty(source)?;
            if given != own {
                match self.entries_moved(given, own, &scope)? {
                    Some(converted) => moves.extend(converted),
                    None => return Ok(None),
                }
            }
        }
        Ok(self.entry_of(own).map(|_| moves))
    }

    /// The values the set operation `value`, whose result goes to a `slot`,
    /// moves; `None` for one that needs the erased runtime.
    ///
    /// A set tells its members apart by the key trait of their own Rust type.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "`moves_of` names every operation and sends the ones of a set here"
    )]
    pub(super) fn set_moves(
        &self,
        value: &Rvalue,
        slot: TypeId,
    ) -> Result<Option<Moves>, EmitError> {
        let ty = |operand: &Operand| self.operand_ty(operand);
        let member_of = |set: TypeId| match self.mir.types.get(set) {
            Some(Type::Set(member)) => Some(*member),
            _ => None,
        };
        Ok(match value {
            Rvalue::Set(items) => self
                .element_of(slot)
                .map(|member| {
                    items
                        .iter()
                        .map(|item| Ok((ty(item)?, member)))
                        .collect::<Result<Moves, EmitError>>()
                })
                .transpose()?,
            Rvalue::SetAdd { set, item } => member_of(ty(set)?)
                .map(|member| {
                    let mut moves = self.answer(ty(set)?, slot);
                    moves.push((ty(item)?, member));
                    Ok::<_, EmitError>(moves)
                })
                .transpose()?,
            // One that may be absent is looked up where it is present.
            Rvalue::SetContains { set, item } => member_of(ty(set)?)
                .map(|member| Ok::<_, EmitError>(vec![(self.present(ty(item)?), member)]))
                .transpose()?,
            Rvalue::SetRemove { set, item, .. } => member_of(ty(set)?)
                .map(|member| Ok::<_, EmitError>(vec![(ty(item)?, member)]))
                .transpose()?,
            // Between sets of one type.
            Rvalue::SetClear { set }
            | Rvalue::SetCopy { set }
            | Rvalue::SetProjection { set, .. }
            | Rvalue::SetUpdate { set, .. }
            | Rvalue::SetBinary { left: set, .. }
            | Rvalue::SetDisjoint { left: set, .. }
            | Rvalue::SetRelation { left: set, .. } => member_of(ty(set)?).map(|_| Moves::new()),
            Rvalue::ListToSet { list } => match (self.item_of(ty(list)?), member_of(slot)) {
                (Some(item), Some(member)) => Some(vec![(item, member)]),
                _ => None,
            },
            _ => None,
        })
    }

    /// The values the operation `value` of an optional value or a record, whose
    /// result goes to a `slot`, moves; `None` for one that needs the erased
    /// runtime.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "`moves_of` names every operation and sends the ones of an optional here"
    )]
    pub(super) fn optional_moves(
        &self,
        value: &Rvalue,
        slot: TypeId,
    ) -> Result<Option<Moves>, EmitError> {
        let ty = |operand: &Operand| self.operand_ty(operand);
        Ok(match value {
            Rvalue::OptionalIndex {
                receiver, index, ..
            } => {
                let holder = self.present(ty(receiver)?);
                match (self.item_of(holder), self.entry_of(holder)) {
                    (Some(item), _) => Some(self.answer(item, slot)),
                    (None, Some((own, held))) => {
                        let mut moves = self.answer(held, slot);
                        moves.push((ty(index)?, own));
                        Some(moves)
                    }
                    (None, None) => None,
                }
            }
            Rvalue::OptionalField { receiver, field } => self
                .structural_record_fields(self.present(ty(receiver)?))
                .and_then(|fields| fields.into_iter().find(|found| found.name == *field))
                .map(|found| self.answer(self.present(found.ty), slot)),
            // A type parameter that may itself be absent is asked whether it is.
            // An item that is not there is absent, whatever its type says.
            Rvalue::OptionalCoalesce { optional, fallback } => {
                let own = ty(optional)?;
                let held = self.present(own);
                let is_item = matches!(optional.place(), Some(Place::Index { .. }))
                    && !self.has_dynamic_shape(own);
                ((held != own || is_item) && !self.may_hold_absent(held))
                    .then(|| Ok::<_, EmitError>(vec![(held, slot), (ty(fallback)?, slot)]))
                    .transpose()?
            }
            Rvalue::RecordSpread {
                entries, copies, ..
            } => self.spread(entries, copies, slot)?,
            // A value of a type parameter is asked by its tag.
            Rvalue::Unary {
                op: UnaryOp::Not,
                operand,
            } => self.truth(ty(operand)?)?.is_typed().then(Moves::new),
            Rvalue::IsEmpty { operand, .. } => matches!(
                self.mir.types.get(ty(operand)?),
                Some(Type::List(_) | Type::Dict(..) | Type::Set(_))
            )
            .then(Moves::new),
            _ => None,
        })
    }

    /// The properties of a new record of type `slot`: `entries`, and the ones
    /// `copies` names, which its source may lack.
    fn spread(
        &self,
        entries: &[(Symbol, Operand)],
        copies: &[(Symbol, Operand)],
        slot: TypeId,
    ) -> Result<Option<Moves>, EmitError> {
        let Some(declared) = self.structural_record_fields(slot) else {
            return Ok(None);
        };
        // Any other property takes its default value.
        let is_whole = declared.iter().all(|field| {
            entries
                .iter()
                .chain(copies)
                .any(|(name, _)| *name == field.name)
                || self.default_is_typed(field.ty)
        });
        if !is_whole {
            return Ok(None);
        }
        let mut moves = Moves::new();
        for (name, value) in entries {
            let Some(field) = declared.iter().find(|field| field.name == *name) else {
                return Ok(None);
            };
            moves.push((self.operand_ty(value)?, field.ty));
        }
        for (name, source) in copies {
            let own = self
                .structural_record_fields(self.operand_ty(source)?)
                .and_then(|fields| fields.into_iter().find(|field| field.name == *name));
            let wanted = declared.iter().find(|field| field.name == *name);
            let (Some(from), Some(to)) = (own, wanted) else {
                return Ok(None);
            };
            moves.push((from.ty, to.ty));
        }
        Ok(Some(moves))
    }
}
