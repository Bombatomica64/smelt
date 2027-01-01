//! How a container becomes one of another type, decided before it is written.
//!
//! A step is one layer: what its items become is asked of
//! [`FunctionEmitter::convert`] when they are written, so a type that holds
//! itself needs no plan that does.

use smelt_hir::{Type, TypeId};

use super::super::FunctionEmitter;
use super::super::render_scope::RenderScope;
use super::conversion::Conversion;
use crate::EmitError;
use crate::runtime_demand::Need;
use crate::rust::RustExpr;
use crate::thrown::ERROR_BOX;

/// How a container of one type becomes one of another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum ContainerStep {
    /// A list at another item type.
    List(ListStep),
    /// A promise, seen at another type of its value.
    Future,
    /// A set, member by member in insertion order.
    Set,
    /// A step of an iterator: what it yields, or what it completes with.
    IteratorStep,
    /// A generator, the same state machine seen at other types.
    Generator,
    /// A tuple, item by item.
    Tuple,
    /// A list of a tuple's items.
    TupleToList,
    /// A list that holds the value alone.
    ListOfOne,
    /// A tuple of a list's first items.
    ListToTuple,
    /// A list of a dictionary's values.
    DictToList,
    /// A dictionary of a list's items by their index.
    ListToDict,
    /// A dictionary of erased values that is a live view of a typed one.
    LiveDict,
    /// A dictionary of erased values, which may store a getter, read as a
    /// typed one.
    GetterDict,
    /// A dictionary, entry by entry.
    DictEntries,
}

/// How a list becomes one of another item type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum ListStep {
    /// Both store erased items: the same buffer under the other name.
    Alias {
        /// Whether the items are of a type parameter that is erased here
        /// ([`crate::erased_list_alias`]).
        generic: bool,
    },
    /// It is one already: both store erased items.
    Itself,
    /// A list of erased items linked to the typed one ([`crate::list_links`]).
    LinkedToErased,
    /// A typed list linked to the one of erased items.
    LinkedFromErased,
    /// Two lists of the same objects at two types, linked.
    LinkedObjects,
    /// Two lists of the same functions at two types, linked.
    LinkedFunctions,
    /// Its items convert to themselves: two types stored alike.
    Renamed,
    /// A new list of the converted items, with the identity of the first.
    Copied,
}

impl FunctionEmitter<'_> {
    /// How a value of the container type `source` becomes one of `target`, a
    /// container of the same kind; `None` for any other pair.
    pub(super) fn same_container_step(
        &self,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<Option<ContainerStep>, EmitError> {
        let types = &self.mir.types;
        let (Some(from), Some(to)) = (types.get(source), types.get(target)) else {
            return Ok(None);
        };
        Ok(Some(match (from, to) {
            (Type::Future(_), Type::Future(_)) => ContainerStep::Future,
            (Type::List(held), Type::List(wanted))
                if held != wanted || self.call_rebinds(*held, scope) =>
            {
                ContainerStep::List(self.list_step(source, target, scope)?)
            }
            (Type::Set(held), Type::Set(wanted))
                if held != wanted || self.call_rebinds(*held, scope) =>
            {
                ContainerStep::Set
            }
            (Type::GeneratorResult { .. }, Type::GeneratorResult { .. }) => {
                ContainerStep::IteratorStep
            }
            (
                Type::Generator {
                    is_async: false, ..
                },
                Type::Generator {
                    is_async: false, ..
                },
            ) if self.collected_container_type(source, scope)?
                != self.collected_container_type(target, scope)? =>
            {
                ContainerStep::Generator
            }
            (Type::Tuple(held), Type::Tuple(wanted)) if held.len() == wanted.len() => {
                ContainerStep::Tuple
            }
            _ => return Ok(None),
        }))
    }

    /// Whether `source` and `target` are tuples of items stored alike, so that a
    /// list of the one is a list of the other: `[T, Params]` of a class whose
    /// `T` is erased here, at `[unknown, Params]`.
    pub(super) fn is_one_tuple(
        &self,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<bool, EmitError> {
        let types = &self.mir.types;
        let (Some(Type::Tuple(held)), Some(Type::Tuple(wanted))) =
            (types.get(source), types.get(target))
        else {
            return Ok(false);
        };
        if held.len() != wanted.len() {
            return Ok(false);
        }
        for (from, to) in held.iter().zip(wanted) {
            if self.convert(types.stored(*from), types.stored(*to), scope)? != Conversion::Same {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// How the list type `source`, read in this function's own scope, becomes
    /// the list type `target` of another item type.
    fn list_step(
        &self,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<ListStep, EmitError> {
        let types = &self.mir.types;
        let (Some(&Type::List(held)), Some(&Type::List(wanted))) =
            (types.get(source), types.get(target))
        else {
            return Ok(ListStep::Copied);
        };
        // Two item types may share one erased Rust type. The source's items
        // are of the emitted function's own scope, the target's of the slot's.
        if self.list_items_render_as_unknown(source, &self.render_scope())
            && self.list_items_render_as_unknown(target, scope)
        {
            return Ok(ListStep::Alias {
                generic: crate::erased_list_alias::leaves_erased_generic(types.get(held)),
            });
        }
        if self.links_list_to_unknown(held, target, scope) {
            return Ok(ListStep::LinkedToErased);
        }
        let renamed = !self.boxes_nested_list(held, wanted)
            && self.convert(types.stored(held), types.stored(wanted), scope)? == Conversion::Same;
        let is_erased = self.list_items_are_erased(source, &self.render_scope());
        if is_erased && (self.stores_erased_without_a_scope(wanted) || renamed) {
            return Ok(ListStep::Itself);
        }
        if (is_erased || self.stores_erased_without_a_scope(held))
            && !self.stores_erased_without_a_scope(wanted)
            && !renamed
            && self.has_erased_array_link(wanted)
        {
            return Ok(ListStep::LinkedFromErased);
        }
        if self.context.demand().has(Need::RecordListLinks)
            && (crate::list_links::shares_elements(self.mir, held, wanted)
                || self.is_same_object(held, wanted))
        {
            return Ok(ListStep::LinkedObjects);
        }
        if self.context.demand().has(Need::FunctionListLinks)
            && !renamed
            && crate::list_links::links_functions(self.mir, held, wanted)
        {
            return Ok(ListStep::LinkedFunctions);
        }
        Ok(if renamed {
            ListStep::Renamed
        } else {
            ListStep::Copied
        })
    }

    /// Whether a list item of type `held`, itself a list, is erased by its
    /// storage type where `wanted` items are stored erased
    /// ([`Self::nested_list_boxed`]). A union with an enum is no erased value:
    /// the item goes into its arm.
    pub(super) fn boxes_nested_list(&self, held: TypeId, wanted: TypeId) -> bool {
        matches!(self.mir.types.get(held), Some(Type::List(_)))
            && self.has_dynamic_shape(wanted)
            && self.concrete_union_members(wanted).is_none()
            && !self.nested_list_has_its_own_erasure(held)
    }

    /// How a value of the type `source` becomes one of `target`, a container
    /// of another kind or two dictionaries; `None` for any other pair.
    pub(super) fn cross_container_step(
        &self,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<Option<ContainerStep>, EmitError> {
        let types = &self.mir.types;
        let (Some(from), Some(to)) = (types.get(source), types.get(target)) else {
            return Ok(None);
        };
        Ok(Some(match (from, to) {
            (Type::Tuple(_), Type::List(_)) => ContainerStep::TupleToList,
            (Type::List(_), Type::Tuple(_)) => ContainerStep::ListToTuple,
            (Type::Dict(..), Type::List(_)) => ContainerStep::DictToList,
            (Type::List(_), Type::Dict(..)) => ContainerStep::ListToDict,
            (_, Type::List(item))
                if !matches!(from, Type::List(_) | Type::Set(_))
                    && matches!(
                        types.get(*item),
                        Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
                    ) =>
            {
                ContainerStep::ListOfOne
            }
            _ if self.rebuilds_entries(source, target, scope) => ContainerStep::DictEntries,
            _ => return Ok(None),
        }))
    }

    /// How a dictionary becomes one of other values that is still that object;
    /// `None` for any other pair.
    pub(super) fn dict_view_step(
        &self,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Option<ContainerStep> {
        let types = &self.mir.types;
        let (Type::Dict(held_key, held), Type::Dict(wanted_key, wanted)) =
            (types.get(source)?, types.get(target)?)
        else {
            return None;
        };
        // The store of its live erased view: a write through the slot is the
        // caller's.
        let named = matches!(
            (types.get(*held_key), types.get(*wanted_key)),
            (Some(Type::String), Some(Type::String | Type::PropKey))
                | (Some(Type::PropKey), Some(Type::PropKey))
        );
        if named && types.get(*wanted) == Some(&Type::Unknown) && self.dict_erases_live(*held) {
            return Some(ContainerStep::LiveDict);
        }
        let keyed =
            |key: TypeId| types.get(key) == Some(&Type::String) || self.is_prop_key_record_key(key);
        (types.get(*held) == Some(&Type::Unknown)
            && keyed(*held_key)
            && keyed(*wanted_key)
            && (self.context.demand().has(Need::AccessorDicts)
                || self.shares_dictionaries_of(*wanted))
            && types.get(*wanted) != Some(&Type::Unknown)
            && self.rebuilds_entries(source, target, scope))
        .then_some(ContainerStep::GetterDict)
    }

    /// Whether `source` and `target` are dictionaries that are stored apart, so
    /// that one takes the converted entries of the other.
    pub(super) fn rebuilds_entries(
        &self,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> bool {
        let types = &self.mir.types;
        let (Some(from), Some(to)) = (types.get(source), types.get(target)) else {
            return false;
        };
        let (
            Type::Dict(held_key, held) | Type::JsMap(held_key, held),
            Type::Dict(wanted_key, wanted) | Type::JsMap(wanted_key, wanted),
        ) = (from, to)
        else {
            return false;
        };
        held_key != wanted_key
            || held != wanted
            || self.call_rebinds(source, scope)
            || self.map_backing_differs(from, to)
    }
}

/// The writing of each step.
impl FunctionEmitter<'_> {
    /// Write the container `value` of the first of `ends` as one of the second,
    /// a type of a slot read in `scope`.
    ///
    /// # Errors
    /// When an item cannot be converted.
    pub(super) fn write_container_step(
        &self,
        step: ContainerStep,
        value: &RustExpr,
        ends: (TypeId, TypeId),
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let (source, target) = ends;
        let types = &self.mir.types;
        let unexpected = || {
            EmitError::new(format!(
                "internal: {step:?} was chosen for two types it is not about"
            ))
        };
        let (from, to) = types
            .get(source)
            .zip(types.get(target))
            .ok_or_else(unexpected)?;
        let item = RustExpr::bound("smelt_value");
        Ok(match (step, from, to) {
            (ContainerStep::List(list), Type::List(held), Type::List(wanted)) => {
                self.write_list_step(list, value, (*held, *wanted), scope)?
            }
            (ContainerStep::Future, Type::Future(held), Type::Future(wanted)) => {
                let awaited = self.rendered_at_type(
                    &RustExpr::bound("smelt_future_value"),
                    *held,
                    *wanted,
                    scope,
                )?;
                // The same promise, seen at the other type: an adapter that
                // awaited it would settle some turns later.
                RustExpr::chain(format!(
                    "{}.smelt_seen_as(move |smelt_future_value| Ok::<_, {ERROR_BOX}>({}))",
                    value.read_in_place().tight(),
                    awaited.delimited()
                ))
            }
            (ContainerStep::Set, Type::Set(held), Type::Set(wanted)) => {
                if let Some(seen) = self.write_seen(value, &[(*held, *wanted)], scope)? {
                    return Ok(seen);
                }
                let member = self.rendered_at_type(&item, *held, *wanted, scope)?;
                RustExpr::opaque(format!(
                    "{}.iter().map(|smelt_value| {}).collect::<{}>()",
                    value.tight(),
                    member.delimited(),
                    self.collected_container_type(target, scope)?
                ))
            }
            (
                ContainerStep::IteratorStep,
                &Type::GeneratorResult {
                    yield_ty: held,
                    return_ty: result,
                },
                &Type::GeneratorResult {
                    yield_ty: wanted,
                    return_ty: wanted_result,
                },
            ) => {
                let yielded = self.rendered_at_type(&item, held, wanted, scope)?;
                let outcome = self.completion_at_type(&item, result, wanted_result, scope)?;
                RustExpr::atom(format!(
                    "match {} {{ SmeltGeneratorResult::Yielded(smelt_value) => SmeltGeneratorResult::Yielded({}), SmeltGeneratorResult::Complete(smelt_value) => SmeltGeneratorResult::Complete({}) }}",
                    value.delimited(),
                    yielded.delimited(),
                    outcome.delimited()
                ))
            }
            (ContainerStep::Generator, ..) => {
                self.write_generator_step(value, (from, to), scope)?
            }
            (ContainerStep::Tuple, Type::Tuple(held), Type::Tuple(wanted)) => {
                self.write_tuple_step(value, source, (held, wanted), scope)?
            }
            (ContainerStep::TupleToList, Type::Tuple(held), Type::List(wanted)) => {
                read_items_once(value, |base| {
                    let items = held
                        .iter()
                        .enumerate()
                        .map(|(index, part)| {
                            let read = RustExpr::tuple_field(base, index);
                            self.rendered_at_type(&read, *part, *wanted, scope)
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    Ok(RustExpr::atom(format!(
                        "SmeltList::with_id(smelt_next_object_id(), vec![{}])",
                        items.join(", ")
                    )))
                })?
            }
            (ContainerStep::ListOfOne, _, Type::List(wanted)) => {
                let only = self.rendered_at_type(value, source, *wanted, scope)?;
                RustExpr::atom(format!("SmeltList::from(vec![{}])", only.delimited())).smelt_list()
            }
            (ContainerStep::ListToTuple, Type::List(held), Type::Tuple(wanted)) => {
                self.write_list_as_tuple(value, *held, wanted, scope)?
            }
            (ContainerStep::DictToList, Type::Dict(_, held), Type::List(wanted)) => {
                let converted = self.rendered_at_type(&item, *held, *wanted, scope)?;
                RustExpr::atom_on(
                    &value,
                    format!(
                        "{}.into_iter().map(|(_, smelt_value)| {}).collect::<SmeltList<_>>()",
                        value.tight(),
                        converted.delimited()
                    ),
                )
            }
            (ContainerStep::ListToDict, Type::List(held), Type::Dict(key, wanted)) => {
                let index = if types.get(*key).is_some_and(Type::is_text) {
                    "smelt_index.to_string()".to_owned()
                } else {
                    let position = RustExpr::cast("smelt_index as i64");
                    self.rendered_at_type(&position, self.type_id(Type::Int)?, *key, scope)?
                        .into_string()
                };
                let converted = self.rendered_at_type(&item, *held, *wanted, scope)?;
                RustExpr::opaque(format!(
                    "{}.into_iter().enumerate().map(|(smelt_index, smelt_value)| ({index}, {})).collect::<{}>()",
                    value.tight(),
                    converted.delimited(),
                    self.collected_container_type(target, scope)?
                ))
            }
            (ContainerStep::LiveDict, Type::Dict(held_key, held), Type::Dict(wanted_key, _)) => {
                self.write_live_dict(value, (*held_key, *held), *wanted_key)?
            }
            (ContainerStep::GetterDict, _, Type::Dict(key, wanted)) => {
                self.write_getter_dict(value, ends, (*key, *wanted), scope)?
            }
            (ContainerStep::DictEntries, ..) => self.write_dict_entries(value, ends, scope)?,
            _ => return Err(unexpected()),
        })
    }

    /// Write a list of `held` items as one of `wanted` items.
    fn write_list_step(
        &self,
        step: ListStep,
        value: &RustExpr,
        (held, wanted): (TypeId, TypeId),
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        // The value may be a bare `Vec` (an inlined `[...list, ...args]`), which
        // `into` makes a list, and leaves a list as it is.
        let list = value.cloned_value();
        let renamed = |same: &RustExpr| {
            RustExpr::atom(format!("Into::<SmeltList<_>>::into({})", same.delimited()))
        };
        match step {
            ListStep::Alias { generic: true } => {
                return Ok(crate::erased_list_alias::list_alias_expr(&list));
            }
            ListStep::Alias { generic: false } | ListStep::Renamed => return Ok(renamed(&list)),
            ListStep::Itself => return Ok(list),
            ListStep::LinkedToErased
            | ListStep::LinkedFromErased
            | ListStep::LinkedObjects
            | ListStep::LinkedFunctions
            | ListStep::Copied => {}
        }
        let item = if self.boxes_nested_list(held, wanted) {
            self.nested_list_boxed(held)?
        } else {
            self.list_element_at(held, wanted, scope)?
        };
        let linked = match step {
            ListStep::LinkedToErased => Some(self.linked_list(&list, held, &item)),
            ListStep::LinkedFromErased => {
                self.list_linked_from_erased(&list, wanted, &item, scope)?
            }
            ListStep::LinkedObjects | ListStep::LinkedFunctions => {
                Some(crate::list_links::linked_both_ways_expr(
                    if step == ListStep::LinkedObjects {
                        "into_linked_list"
                    } else {
                        "into_linked_function_list"
                    },
                    &list,
                    &item,
                    &self.list_element_at(wanted, held, &self.render_scope())?,
                ))
            }
            ListStep::Copied | ListStep::Alias { .. } | ListStep::Itself | ListStep::Renamed => {
                None
            }
        };
        Ok(linked.unwrap_or_else(|| {
            RustExpr::atom(format!(
                "{{ let smelt_l: SmeltList<_> = {}.into(); SmeltList::with_id(smelt_l.id(), smelt_l.into_iter().map(|smelt_value| {}).collect::<Vec<_>>()) }}",
                list.tight(),
                item.delimited()
            ))
        }))
    }

    /// Write a generator at another generator type: the same state machine
    /// (`SmeltGenerator::adapt`), what is sent in converted to its own types and
    /// what comes out to the wanted ones.
    fn write_generator_step(
        &self,
        value: &RustExpr,
        ends: (&Type, &Type),
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let (
            &Type::Generator {
                yield_ty: held_yield,
                return_ty: held_return,
                next_ty: held_next,
                ..
            },
            &Type::Generator {
                yield_ty: wanted_yield,
                return_ty: wanted_return,
                next_ty: wanted_next,
                ..
            },
        ) = ends
        else {
            return Err(EmitError::new("internal: two generators were expected"));
        };
        let item = RustExpr::bound("smelt_value");
        let adapters = [
            (wanted_next, held_next),
            (wanted_return, held_return),
            (held_yield, wanted_yield),
            (held_return, wanted_return),
        ]
        .into_iter()
        .map(|(from, to)| {
            let converted = self.completion_at_type(&item, from, to, scope)?;
            Ok(format!(
                "|smelt_value: {}| {}",
                self.collected_container_type(from, scope)?,
                converted.delimited()
            ))
        })
        .collect::<Result<Vec<_>, EmitError>>()?;
        Ok(RustExpr::chain(format!(
            "{}.adapt({})",
            value.parenthesized_if_needed(),
            adapters.join(", ")
        )))
    }

    /// Write the tuple `value` of the type `source` item by item.
    fn write_tuple_step(
        &self,
        value: &RustExpr,
        source: TypeId,
        (held, wanted): (&[TypeId], &[TypeId]),
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        read_items_once(value, |base| {
            let items = held
                .iter()
                .zip(wanted)
                .enumerate()
                .map(|(index, (from, to))| {
                    let read = RustExpr::tuple_field(base, index);
                    self.rendered_at_type(&read, *from, *to, &self.part_scope(source, index, scope))
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok(tuple_of(&items))
        })
    }

    /// Write a list of `held` items as a tuple: each position read out of the
    /// list, or the item type's default past its end.
    fn write_list_as_tuple(
        &self,
        value: &RustExpr,
        held: TypeId,
        wanted: &[TypeId],
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let items = wanted
            .iter()
            .enumerate()
            .map(|(index, to)| {
                let read = RustExpr::chain(format!(
                    "smelt_tuple_values.get({index}).cloned().unwrap_or({})",
                    self.absent_value_at(held, smelt_hir::Absence::Undefined)?
                        .delimited()
                ));
                self.rendered_at_type(&read, held, *to, scope)
            })
            .collect::<Result<Vec<_>, _>>()?;
        if wanted.is_empty() {
            return Ok(RustExpr::atom(crate::stdlib::empty_tuple(self.mir)));
        }
        Ok(RustExpr::atom(format!(
            "{{ let smelt_tuple_values = {}.to_vec(); {} }}",
            value.tight(),
            tuple_of(&items).delimited()
        )))
    }

    /// Write a typed JavaScript dictionary, its key and value types `held`, as
    /// the store of its live erased view (`dict_erases_live`).
    fn write_live_dict(
        &self,
        value: &RustExpr,
        (key, held): (TypeId, TypeId),
        wanted_key: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let erase = Self::dict_live_erase_closure(
            &self.erase_rendered(&RustExpr::bound("smelt_value"), held)?,
        );
        let owned = value.cloned_value();
        let named = |ty| self.mir.types.get(ty) == Some(&Type::String);
        let text = match (named(key), named(wanted_key)) {
            (true, true) => format!("{}.smelt_live_unknown_record({erase})", owned.tight()),
            (true, false) => format!(
                "SmeltPropKeyRecord::smelt_live_from({}, {erase})",
                owned.delimited()
            ),
            (false, _) => format!("{}.smelt_live_unknown({erase})", owned.tight()),
        };
        Ok(RustExpr::opaque(
            self.carrier_format(self.carrier()?, format_args!("{text}")),
        ))
    }

    /// Write a dictionary of erased values as a typed one: one the
    /// program can write is that object, one that stores a getter is viewed (`SmeltAccessorObject` in the runtime), so each read
    /// runs the getter, and any other is rebuilt.
    fn write_getter_dict(
        &self,
        value: &RustExpr,
        ends: (TypeId, TypeId),
        (key, wanted): (TypeId, TypeId),
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let item = self.extract_rendered(&RustExpr::bound("smelt_value"), wanted, scope)?;
        let of_view = |view: &str| {
            if self.is_prop_key_record_key(key) {
                format!("SmeltPropKeyRecord::smelt_of_view({view})")
            } else {
                view.to_owned()
            }
        };
        let object = format!("{}.shared_object()", value.read_in_place().tight());
        if let Some(shared) = self.shared_dictionary_text(&object, item.as_str(), wanted) {
            return Ok(RustExpr::chain(self.carrier_format(
                self.carrier()?,
                format_args!("{}", of_view(&shared)),
            )));
        }
        let view = self.accessor_view_text(
            "smelt_source.shared_object()",
            &format!("move |smelt_value: SmeltUnknown| {}", item.delimited()),
            wanted,
        )?;
        let rebuilt = self.write_dict_entries(&RustExpr::path("smelt_source"), ends, scope)?;
        let Some(viewing) = view else {
            return Err(EmitError::new(
                "internal: a getter dictionary was chosen in a program without one",
            ));
        };
        let viewed = of_view("smelt_view");
        Ok(RustExpr::atom(self.carrier_format(
            self.carrier()?,
            format_args!(
                "{{ let smelt_source = {}; match {viewing} {{ Some(smelt_view) => {viewed}, None => {} }} }}",
                value.cloned_value().delimited(),
                rebuilt.delimited()
            ),
        )))
    }

    /// Write a dictionary of the entries of another, each key and value
    /// converted.
    pub(super) fn write_dict_entries(
        &self,
        value: &RustExpr,
        (source, target): (TypeId, TypeId),
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let types = &self.mir.types;
        let (
            Some(from @ (Type::Dict(held_key, held) | Type::JsMap(held_key, held))),
            Some(Type::Dict(key, wanted) | Type::JsMap(key, wanted)),
        ) = (types.get(source), types.get(target))
        else {
            return Err(EmitError::new("internal: two dictionaries were expected"));
        };
        if matches!(
            (from, types.get(target)),
            (Type::JsMap(..), Some(Type::JsMap(..)))
        ) && let Some(seen) =
            self.write_seen(value, &[(*held_key, *key), (*held, *wanted)], scope)?
        {
            return Ok(seen);
        }
        let kept = if matches!(from, Type::Dict(..)) {
            self.kept_entry_at(*held_key, *held, *wanted, scope)?
        } else {
            None
        };
        let named = Self::entry_key(kept.as_ref());
        let key_text = if types.get(*key).is_some_and(Type::is_text) {
            self.property_key_to_string_expr(&named, *held_key)?
        } else {
            self.rendered_at_type(&named, *held_key, *key, &self.part_scope(source, 0, scope))?
        };
        let item = self.rendered_at_type(
            &RustExpr::bound("smelt_value"),
            *held,
            *wanted,
            &self.part_scope(source, 1, scope),
        )?;
        let collected = self.collected_container_type(target, scope)?;
        if let Some(stray) = kept {
            return Ok(RustExpr::opaque(format!(
                "{}.smelt_carried().map(|(smelt_key, smelt_value)| ({}, match smelt_value {{ Ok(smelt_value) => {}, Err(smelt_stray) => {} }})).collect::<{collected}>()",
                value.tight(),
                key_text.delimited(),
                item.delimited(),
                stray.delimited()
            )));
        }
        Ok(RustExpr::opaque(format!(
            "{}.into_iter().map(|(smelt_key, smelt_value)| ({}, {})).collect::<{collected}>()",
            value.tight(),
            key_text.delimited(),
            item.delimited()
        )))
    }

    /// The `Map` or `Set` `value` as the same one at other types, each of `parts`
    /// a type it holds and the one it is seen at (`runtime/seen_container.rs`).
    /// `None` where one of them does not cross the erased carrier as it is: the
    /// entries are then converted to a container of their own. So they are where one is a
    /// record seen in place, which the erased carrier would copy, and in a Python
    /// body, where a type argument is invariant: no handle there is one at other types.
    fn write_seen(
        &self,
        value: &RustExpr,
        parts: &[(TypeId, TypeId)],
        scope: &RenderScope,
    ) -> Result<Option<RustExpr>, EmitError> {
        if crate::runtime_prelude::flag(self.context, "live_containers") != Some(true)
            || self.function.language == smelt_hir::Language::Python
            || !parts
                .iter()
                .all(|(held, wanted)| self.crosses_whole(*held, *wanted))
            || parts
                .iter()
                .any(|(held, wanted)| self.holds_seen_record(*held, *wanted))
        {
            return Ok(None);
        }
        let crossings = |types: &[TypeId], is_held: bool| -> Result<String, EmitError> {
            let each = types
                .iter()
                .map(|ty| self.seen_crossing_text(*ty, is_held, scope))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(match each.as_slice() {
                [only] => only.clone(),
                several => format!("({})", several.join(", ")),
            })
        };
        let (held, wanted): (Vec<_>, Vec<_>) = parts.iter().copied().unzip();
        Ok(Some(RustExpr::chain(format!(
            "{}.smelt_seen_at({}, {})",
            value.cloned_value().tight(),
            crossings(&held, true)?,
            crossings(&wanted, false)?
        ))))
    }

    /// Whether a value of type `held` read through the erased carrier at `wanted`
    /// is that value.
    ///
    /// An instance of a class is one only at its own class: read as an interface, or as
    /// a class it extends, it is a copy. So a pair in which only that can be meant, a
    /// class of one side among the records that the other side does not have, is not
    /// whole.
    pub(in crate::emitter) fn crosses_whole(&self, held: TypeId, wanted: TypeId) -> bool {
        let converts = |ty: TypeId| {
            super::record::type_round_trips_with(
                self.mir,
                self.context,
                ty,
                &std::collections::HashSet::new(),
            )
        };
        let has = |ty: TypeId, is_wanted: &dyn Fn(&Type) -> bool| {
            crate::classes::type_holds(
                self.mir,
                ty,
                crate::classes::NominalStorage::Opaque,
                is_wanted,
            )
        };
        // A record of `one` that `other` does not have, of any kind or of a class.
        let alone = |one: TypeId, other: TypeId, of_class: bool| {
            has(one, &|part| {
                matches!(part, Type::Class { name, .. } if !of_class || self.mir.has_class(*name))
                    && !has(other, &|own| own == part)
            })
        };
        let differs = alone(held, wanted, false) && alone(wanted, held, false);
        let has_class = alone(held, wanted, true) || alone(wanted, held, true);
        converts(held) && converts(wanted) && !(differs && has_class)
    }

    /// How a value of type `ty` crosses to the erased carrier and back: a
    /// `SmeltSeenCrossing`, or the two functions of one where the container `is_held`
    /// at that type. The container then says what the type is: a union of a generic
    /// item is named here at arguments the value was not built with.
    fn seen_crossing_text(
        &self,
        ty: TypeId,
        is_held: bool,
        scope: &RenderScope,
    ) -> Result<String, EmitError> {
        // The conversion that the type has itself copies a list, so one that stays the
        // array it is read from is written out.
        let holds_link = self
            .find_component(ty, |part| {
                matches!(part, Type::List(item) if self.has_erased_array_link(*item)).then_some(())
            })
            .is_some();
        let erase = self
            .element_erasure_closure(ty, "smelt_value")?
            .or_else(|| holds_link.then(|| SHARED_ERASURE.to_owned()));
        if is_held {
            return Ok(match erase {
                Some(own) => format!("({own}, {})", self.element_restores(&[ty], scope)?),
                None => format!("({SHARED_ERASURE}, SmeltFromUnknown::smelt_from_unknown)"),
            });
        }
        let seen = self.rust_type(ty, false, &scope.substitution())?;
        Ok(match erase {
            Some(own) => format!(
                "SmeltSeenCrossing::<{seen}>::new({own}, {})",
                self.element_restores(&[ty], scope)?
            ),
            None => format!("SmeltSeenCrossing::<{seen}>::of()"),
        })
    }
}

/// The erasure that a type has itself: a view of what the value shares.
const SHARED_ERASURE: &str = "SmeltSharedErasure::smelt_shared_erasure";

/// `parts` as a tuple.
pub(in crate::emitter) fn tuple_of(parts: &[RustExpr]) -> RustExpr {
    let items = parts.join(", ");
    RustExpr::atom(if parts.len() == 1 {
        format!("({items},)")
    } else {
        format!("({items})")
    })
}

/// What `write` makes of the items of the tuple `value`, which it reads once
/// each: a call is bound first, so that it runs once and moves its arguments
/// once.
fn read_items_once(
    value: &RustExpr,
    write: impl FnOnce(&RustExpr) -> Result<RustExpr, EmitError>,
) -> Result<RustExpr, EmitError> {
    if value.is_trivial_place() {
        return write(value);
    }
    let written = write(&RustExpr::bound("smelt_tuple_src"))?;
    Ok(RustExpr::atom(format!(
        "{{ let smelt_tuple_src = {}; {} }}",
        value.delimited(),
        written.delimited()
    )))
}
