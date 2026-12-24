//! A typed list at a slot of another typed element: which [`Crossing`] it is,
//! and the way back of an element (`crate::list_links`, "Two typed element
//! types").

use super::*;
use crate::list_holders::Holders;
use crate::list_links::Crossing;
use crate::rust::RustExpr;
use smelt_hir::Absence;
use smelt_hir::type_normalize::peel_optional;

/// The conversion of one element between two linked lists.
struct Way {
    /// The element as `Ok(..)`, or the `TypeError` of one the other side
    /// cannot hold.
    text: RustExpr,
    /// Whether the other side can hold every element.
    total: bool,
}

impl Way {
    /// `text`, which every element takes.
    fn total(text: impl Into<String>) -> Self {
        Self {
            text: RustExpr::atom(text.into()),
            total: true,
        }
    }
}

impl FunctionEmitter<'_> {
    /// `list`, a list of `source_item`s, at the list type `target` rendered in
    /// `scope`; `element` converts one `smelt_value` there. `operand` is the
    /// list in MIR, where the caller has it.
    pub(super) fn crossed_list(
        &self,
        list: &RustExpr,
        (operand, source_item): (Option<&Operand>, TypeId),
        target: TypeId,
        element: &RustExpr,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let target_item = self.list_element_ty(target)?;
        let (crossing, back) = self.list_crossing(operand, source_item, target, scope)?;
        let from = self.rust_type(source_item, false, &self.render_scope().substitution())?;
        let to = self.rust_type(target_item, false, &scope.substitution())?;
        EmitContext::note_list_crossing(
            self.mir.symbols.get(self.function.name).unwrap_or_default(),
            (from.as_str(), to.as_str()),
            crossing,
        );
        Ok(match (crossing, back) {
            (Crossing::SameType, _) => RustExpr::atom(format!(
                "Into::<SmeltList<_>>::into({list})",
                list = list.delimited()
            )),
            (Crossing::Linked, Some(back)) => {
                self.context.note_emitted_need(Need::ListGroups);
                for (item, text) in [(source_item, &from), (target_item, &to)] {
                    let generic = self.mentions_type_param(item);
                    self.context.note_linked_element(text.as_str(), generic);
                }
                let linked = RustExpr::chain(format!(
                    "smelt_list_link::<{from}, {to}>({list}.into(), |smelt_value| {element}, |smelt_value| {back})",
                    list = list.tight(),
                    element = element.delimited(),
                    back = back.text.delimited(),
                ));
                self.bridged_list(&linked, source_item, target_item)?
            }
            _ => RustExpr::atom(format!(
                "{{ let smelt_l: SmeltList<_> = {list}.into(); SmeltList::with_id(smelt_l.id(), smelt_l.into_iter().map(|smelt_value| {element}).collect::<Vec<_>>()) }}",
                list = list.tight(),
                element = element.delimited()
            )),
        })
    }

    /// `linked`, the view at `to` just linked to a list of `narrow`s, with a
    /// conversion of its own to every view the program may have made of that
    /// list whose elements can reach it, and `narrow` cannot hold: `"s"`
    /// written through the `(number | string)[]` of a `number[]` is in its
    /// `unknown[]` as well. A bridge between views the array has not is
    /// nothing at run time.
    pub(super) fn bridged_list(
        &self,
        linked: &RustExpr,
        narrow: TypeId,
        to: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let Some(links) = self.context.list_links() else {
            return Ok(linked.clone());
        };
        let value = RustExpr::path("smelt_value");
        let own = self.render_scope();
        let to_erased = self.renders_erased(to)?;
        let mut bridges = String::new();
        // A bridge is needed where neither end converts to `narrow` whole.
        if to_erased
            || self
                .way_across(&value, to, narrow)?
                .is_some_and(|way| !way.total)
        {
            if !to_erased && links.erased.contains(&narrow) && self.list_erases_live(to) {
                bridges.push_str(&self.erased_bridge(to)?);
            }
            let to_text = self.rust_type(to, false, &own.substitution())?;
            for other in links.linked_with(narrow) {
                if other == to
                    || self
                        .way_across(&value, other, narrow)?
                        .is_none_or(|way| way.total)
                {
                    continue;
                }
                if to_erased {
                    if self.list_erases_live(other) {
                        bridges.push_str(&self.erased_bridge(other)?);
                    }
                    continue;
                }
                let other_text = self.rust_type(other, false, &own.substitution())?;
                if let (Some(there), Some(back)) = (
                    self.way_across(&value, other, to)?,
                    self.way_across(&value, to, other)?,
                ) && other_text.as_str() != to_text.as_str()
                {
                    bridges.push_str(&format!(
                        "smelt_list_bridge::<{other_text}, {to_text}, _>(&smelt_linked, |smelt_value| {there}, |smelt_value| {back}); ",
                        there = there.text.delimited(),
                        back = back.text.delimited(),
                    ));
                }
            }
        }
        if bridges.is_empty() {
            return Ok(linked.clone());
        }
        Ok(RustExpr::atom(format!(
            "{{ let smelt_linked = {linked}; {bridges}smelt_linked }}",
            linked = linked.delimited()
        )))
    }

    /// The bridge between the views of `smelt_linked` at `item` and at the
    /// erased element.
    fn erased_bridge(&self, item: TypeId) -> Result<String, EmitError> {
        let element = self.erase_rendered(&RustExpr::path("smelt_value"), item)?;
        let text = self.rust_type(item, false, &self.render_scope().substitution())?;
        Ok(format!(
            "smelt_list_bridge_unknown::<{text}, _>(&smelt_linked, {expected:?}, |smelt_value| {element}); ",
            expected = self.js_type_name(item),
            element = element.delimited()
        ))
    }

    /// Whether the list `operand` holds reaches a slot of the list type
    /// `target` with nobody else left to see it.
    pub(super) fn converts_held_list(&self, operand: &Operand, target: TypeId) -> bool {
        self.context.list_links().is_some_and(|links| {
            links.holders.at(self.list_body, operand, target) == Holders::Moved
        })
    }

    /// Whether a list of `source_item`s that others hold is the same array at
    /// the list type `target`.
    pub(super) fn shares_list(
        &self,
        source_item: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<bool, EmitError> {
        Ok(matches!(
            self.list_crossing(None, source_item, target, scope)?.0,
            Crossing::Linked | Crossing::SameType
        ))
    }

    /// Whether a list of type `source` is the same array at the list type
    /// `target`, whoever else holds it.
    pub(super) fn list_fits(&self, source: TypeId, target: TypeId) -> Result<bool, EmitError> {
        let (Some(&Type::List(from)), Some(&Type::List(to))) =
            (self.mir.types.get(source), self.mir.types.get(target))
        else {
            return Ok(false);
        };
        Ok(self.linked_way_back(from, to)?.is_some())
    }

    /// How a list of `source_item`s reaches `target`, and an element's way back
    /// where it is linked.
    fn list_crossing(
        &self,
        operand: Option<&Operand>,
        source_item: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<(Crossing, Option<Way>), EmitError> {
        let target_item = self.list_element_ty(target)?;
        let own = self.render_scope();
        let from = self.rust_type(source_item, false, &own.substitution())?;
        let to = self.rust_type(target_item, false, &scope.substitution())?;
        if from == to {
            return Ok((Crossing::SameType, None));
        }
        let holders = operand
            .zip(self.context.list_links())
            .map_or(Holders::Shared, |(list, links)| {
                links.holders.at(self.list_body, list, target)
            });
        match holders {
            // A view of the array that holds what this list cannot is the one
            // the callee reads.
            Holders::ReadOnly
                if !self
                    .context
                    .list_links()
                    .is_some_and(|links| links.elements.contains(from.as_str())) =>
            {
                return Ok((Crossing::OnlyRead, None));
            }
            Holders::Moved => return Ok((Crossing::Moved, None)),
            Holders::ReadOnly | Holders::Shared => {}
        }
        if self.renders_erased(source_item)? || self.renders_erased(target_item)? {
            return Ok((Crossing::Erased, None));
        }
        // The way back is written at this item's scope, where the target's
        // element must be the type the slot has.
        if to != self.rust_type(target_item, false, &own.substitution())? {
            return Ok((Crossing::NoWayBack, None));
        }
        let back = self.linked_way_back(source_item, target_item)?;
        Ok(if back.is_some() {
            (Crossing::Linked, back)
        } else {
            (Crossing::NoWayBack, None)
        })
    }

    /// The Rust element types of a link between a list of `from`s and one of
    /// `to`s; `None` when they are one type or a link cannot carry them.
    pub(crate) fn linked_element_types(
        &self,
        from: TypeId,
        to: TypeId,
    ) -> Result<Option<[String; 2]>, EmitError> {
        let own = self.render_scope();
        let types = [
            self.rust_type(from, false, &own.substitution())?
                .into_string(),
            self.rust_type(to, false, &own.substitution())?
                .into_string(),
        ];
        Ok((types[0] != types[1] && self.linked_way_back(from, to)?.is_some()).then_some(types))
    }

    /// The Rust element types of a link between a list of `element`s and its
    /// erased view.
    pub(crate) fn erased_link_types(&self, element: TypeId) -> Result<[String; 2], EmitError> {
        let own = self.render_scope();
        Ok([
            self.rust_type(element, false, &own.substitution())?
                .into_string(),
            crate::rust::RustType::erased().into_string(),
        ])
    }

    /// Whether every element of a list of `from`s is one a list of `to`s holds.
    pub(super) fn widens_whole(&self, from: TypeId, to: TypeId) -> Result<bool, EmitError> {
        Ok(self
            .way_across(&RustExpr::path("smelt_value"), from, to)?
            .is_some_and(|way| way.total))
    }

    /// Whether some list is linked at the Rust type of `item`, one of `elements`.
    pub(crate) fn is_grouped(
        &self,
        elements: &HashSet<String>,
        item: TypeId,
    ) -> Result<bool, EmitError> {
        let own = self.render_scope();
        Ok(elements.contains(self.rust_type(item, false, &own.substitution())?.as_str()))
    }

    /// Whether a use of a list of `item`s goes through its group: some list of
    /// the program is linked at this element type, or at one the type parameter
    /// in `item` may stand for.
    pub(super) fn uses_list_group(&self, item: TypeId) -> Result<bool, EmitError> {
        let Some(links) = self.context.list_links() else {
            return Ok(false);
        };
        if links.elements.is_empty() {
            return Ok(false);
        }
        let own = self.render_scope();
        let grouped = links
            .elements
            .contains(self.rust_type(item, false, &own.substitution())?.as_str())
            || self.mentions_spelled_type_param(item, &own);
        if grouped {
            self.context.note_emitted_need(Need::ListGroups);
        }
        Ok(grouped)
    }

    /// Whether `item` mentions a type parameter.
    fn mentions_type_param(&self, item: TypeId) -> bool {
        let mut params = HashSet::new();
        crate::generic_bindings::collect_type_param_occurrences(self.mir, item, &mut params);
        !params.is_empty()
    }

    /// Whether `item` mentions a type parameter `scope` does not spell.
    fn mentions_unspelled_type_param(&self, item: TypeId, scope: &RenderScope) -> bool {
        let mut params = HashSet::new();
        crate::generic_bindings::collect_type_param_occurrences(self.mir, item, &mut params);
        params.iter().any(|name| !scope.spells(*name))
    }

    /// Whether `item` mentions a type parameter `scope` spells.
    fn mentions_spelled_type_param(&self, item: TypeId, scope: &RenderScope) -> bool {
        match self.mir.types.get(item) {
            Some(Type::TypeParam { name }) => scope.spells(*name),
            Some(other) => other
                .children()
                .any(|child| self.mentions_spelled_type_param(child, scope)),
            None => false,
        }
    }

    /// `smelt_value`, an element of type `to`, back at the type `from`, as the
    /// `Result` a link asks for. `None` when either direction would lose part
    /// of an element: a link rebuilds a buffer whole after a bulk write, so it
    /// may carry only conversions that are each other's inverse. `None` too for
    /// the `(T | U)[]` a callee answers, whose element type only Rust's
    /// inference knows here: a link has to spell both.
    fn linked_way_back(&self, from: TypeId, to: TypeId) -> Result<Option<Way>, EmitError> {
        let own = self.render_scope();
        if self.mentions_unspelled_type_param(from, &own)
            || self.mentions_unspelled_type_param(to, &own)
        {
            return Ok(None);
        }
        let value = RustExpr::path("smelt_value");
        if self.way_across(&value, from, to)?.is_none() {
            return Ok(None);
        }
        self.way_across(&value, to, from)
    }

    /// `value` of type `from` at `to`, as `Ok(..)`, or the `TypeError` where
    /// `to` cannot hold it. `None` when a value would arrive changed.
    fn way_across(
        &self,
        value: &RustExpr,
        from: TypeId,
        to: TypeId,
    ) -> Result<Option<Way>, EmitError> {
        let own = self.render_scope();
        let held = value.delimited().to_owned();
        if self.rust_type(from, false, &own.substitution())?
            == self.rust_type(to, false, &own.substitution())?
        {
            return Ok(Some(Way::total(format!("Ok({held})"))));
        }
        if self.renders_erased(from)? || self.renders_erased(to)? {
            return Ok(None);
        }
        let from_layers = peel_optional(&self.mir.types, from);
        let to_layers = peel_optional(&self.mir.types, to);
        if from_layers.0 != from || to_layers.0 != to {
            return self.absences_across(value, from_layers, to, to_layers);
        }
        let types = &self.mir.types;
        let converted = |total: bool| {
            Ok::<_, EmitError>(Some(Way {
                text: RustExpr::atom(format!(
                    "Ok({})",
                    self.rendered_at_type(value, from, to, &own)?.delimited()
                )),
                total,
            }))
        };
        match (types.get(from), types.get(to)) {
            (Some(Type::Class { .. }), Some(Type::Class { .. })) => {
                if let Some(downcast) = self.polymorphic_downcast_expr(from, to)? {
                    return Ok(Some(Way {
                        total: false,
                        text: RustExpr::atom(format!(
                            "{{ let smelt_struct_value = {held}; {downcast}.ok_or_else(|| smelt_list_foreign({expected:?}, {actual:?})) }}",
                            expected = self.js_type_name(to),
                            actual = self.js_type_name(from),
                        )),
                    }));
                }
                // A record is seen at another record type through a view, and
                // some pairs have one in one direction only (`{ v: int32 }` as
                // `{ v: number }`): an object made at the wide type then has no
                // way to be the narrow one, and the lists stay two.
                if self.polymorphic_downcast_expr(to, from)?.is_some()
                    || self.sees_in_place(from, to)
                {
                    return converted(true);
                }
                Ok(None)
            }
            (Some(&Type::List(from_item)), Some(&Type::List(to_item))) => {
                // The inner lists are linked in turn, and hold what they hold.
                if self.linked_way_back(from_item, to_item)?.is_some() {
                    return converted(true);
                }
                Ok(None)
            }
            (Some(Type::Tuple(from_items)), Some(Type::Tuple(to_items)))
                if from_items.len() == to_items.len() =>
            {
                let mut items = String::new();
                let mut total = true;
                for (index, (from_item, to_item)) in from_items.iter().zip(to_items).enumerate() {
                    let place = RustExpr::path(format!("smelt_tuple.{index}"));
                    let Some(item) = self.way_across(&place, *from_item, *to_item)? else {
                        return Ok(None);
                    };
                    total &= item.total;
                    items.push_str(&format!("({item})?, ", item = item.text.tight()));
                }
                Ok(Some(Way {
                    text: RustExpr::atom(format!(
                        "{{ let smelt_tuple = {held}; (move || Ok(({items})))() }}"
                    )),
                    total,
                }))
            }
            _ => {
                let arms = |ty| self.concrete_union_members(ty).map(<[TypeId]>::to_vec);
                let (from_arms, to_arms) = (arms(from), arms(to));
                if from_arms.is_none() && to_arms.is_none() {
                    return Ok(None);
                }
                let from_members = from_arms.unwrap_or_else(|| vec![from]);
                let to_members = to_arms.unwrap_or_else(|| vec![to]);
                let inside = |inner: &[TypeId], outer: &[TypeId]| {
                    inner.iter().all(|member| outer.contains(member))
                };
                // Into the wider side an arm is injected; out of it, an arm the
                // narrow side has not raises `smelt_throw_union_arm`, which the
                // link takes as this element's error.
                let injected = inside(&from_members, &to_members);
                if injected || inside(&to_members, &from_members) {
                    return converted(injected);
                }
                self.erased_arm_way(value, (from, &from_members), (to, &to_members))
            }
        }
    }

    /// Whether one of a union's `members` is a type parameter held erased here.
    fn erases_an_arm(&self, members: &[TypeId]) -> Result<bool, EmitError> {
        for member in members {
            if matches!(self.mir.types.get(*member), Some(Type::TypeParam { .. }))
                && self.renders_erased(*member)?
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Whether a link of lists of `item`s reads an erased arm back
    /// ([`Self::erased_arm_way`]), which the erased link's runtime does.
    pub(crate) fn reads_erased_arm(&self, item: TypeId) -> Result<bool, EmitError> {
        let base = peel_optional(&self.mir.types, item).0;
        self.concrete_union_members(base)
            .map_or(Ok(false), |members| self.erases_an_arm(members))
    }

    /// [`Self::way_across`] between a callee's own union whose type-parameter
    /// arm this call erases (`(T | number)[]` as `SmeltUnionN<SmeltUnknown>`)
    /// and the caller's: that arm takes any value, and gives one back that the
    /// other side's arms may not hold.
    fn erased_arm_way(
        &self,
        value: &RustExpr,
        (from, from_members): (TypeId, &[TypeId]),
        (to, to_members): (TypeId, &[TypeId]),
    ) -> Result<Option<Way>, EmitError> {
        let own = self.render_scope();
        if self.erases_an_arm(to_members)? {
            return Ok(Some(Way::total(format!(
                "Ok({})",
                self.rendered_at_type(value, from, to, &own)?.delimited()
            ))));
        }
        let known = |member: &TypeId| {
            to_members.contains(member)
                || matches!(self.mir.types.get(*member), Some(Type::TypeParam { .. }))
        };
        if !self.erases_an_arm(from_members)? || !from_members.iter().all(known) {
            return Ok(None);
        }
        let mut params = HashSet::new();
        crate::generic_bindings::collect_type_param_occurrences(self.mir, from, &mut params);
        let outer = self.context.union_return.replace(Some(UnionReturn {
            declared: from,
            bindings: CalleeTypeParamBindings::all_erased(params),
        }));
        let read = self.rendered_at_type(value, from, to, &own);
        self.context.union_return.replace(outer);
        Ok(Some(Way {
            text: RustExpr::atom(format!(
                "{{ let smelt_whole = {held}.clone().into_smelt_unknown(); smelt_list_same_element({read}, &smelt_whole, {expected:?}) }}",
                held = value.tight(),
                read = read?.delimited(),
                expected = self.js_type_name(to),
            )),
            total: false,
        }))
    }

    /// [`Self::way_across`] where a side may be absent: each absent value lands
    /// on the one of `to` with its name, or is one `to` cannot hold.
    fn absences_across(
        &self,
        value: &RustExpr,
        (from_base, from_undefined, from_null): (TypeId, bool, bool),
        to: TypeId,
        (to_base, to_undefined, to_null): (TypeId, bool, bool),
    ) -> Result<Option<Way>, EmitError> {
        let from_absent = from_undefined || from_null;
        let payload = if from_absent {
            RustExpr::path("smelt_value")
        } else {
            value.clone()
        };
        let Some(present) = self.way_across(&payload, from_base, to_base)? else {
            return Ok(None);
        };
        let total = present.total && (!from_undefined || to_undefined) && (!from_null || to_null);
        let present = match (to_undefined, to_null) {
            (false, false) => present.text,
            (true, true) => present
                .text
                .postfix(".map(|smelt_held| Some(Some(smelt_held)))"),
            _ => present.text.postfix(".map(Some)"),
        };
        let absent = |absence: Absence, held: bool| {
            Ok::<_, EmitError>(if held {
                format!("Ok({})", self.absent_value_at(to, absence)?.delimited())
            } else {
                format!(
                    "Err(smelt_list_foreign({expected:?}, {actual:?}))",
                    expected = self.js_type_name(to_base),
                    actual = absence.js_text()
                )
            })
        };
        let undefined = absent(Absence::Undefined, to_undefined)?;
        let null = absent(Absence::Null, to_null)?;
        let held = value.delimited().to_owned();
        let present = present.delimited().to_owned();
        let text = match (from_undefined, from_null) {
            (false, false) => RustExpr::atom(present),
            (true, false) => RustExpr::atom(format!(
                "match {held} {{ None => {undefined}, Some(smelt_value) => {present} }}"
            )),
            (false, true) => RustExpr::atom(format!(
                "match {held} {{ None => {null}, Some(smelt_value) => {present} }}"
            )),
            (true, true) => RustExpr::atom(format!(
                "match {held} {{ None => {undefined}, Some(None) => {null}, Some(Some(smelt_value)) => {present} }}"
            )),
        };
        Ok(Some(Way { text, total }))
    }
}
