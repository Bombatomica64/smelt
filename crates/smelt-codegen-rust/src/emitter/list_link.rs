//! The emitter's side of `crate::list_links`: when a list conversion links
//! rather than copies.

use smelt_mir::program_code::Scope;

use super::*;
use crate::runtime_prelude;
use crate::rust::RustExpr;
use crate::stored_shapes::keyed_erasure;

/// The `SmeltFromUnknown` impls of the function types a linked list holds
/// (`crate::list_links`, "Functions as elements"): the extraction every other
/// site inlines, once per callable type, so a tuple or a nested list of
/// functions converts through the trait too. So are those a kept value holds
/// (`crate::stray_storage`), and those of a container an erased call hands a
/// method.
///
/// Where an untyped container is a view of the typed one, each also gets the erased form the view shows.
pub(crate) fn emit_linked_function_impls(
    mir: &Mir,
    context: &EmitContext,
) -> Result<String, EmitError> {
    let mut output = String::new();
    let Some(host) = mir.functions.first() else {
        return Ok(output);
    };
    let host_emitter = FunctionEmitter::for_generated_item(mir, context, host, HashSet::new())?;
    let scope = RenderScope::lexical(HashSet::new());
    // Only a linked list asks an element its kind.
    let kind = if context.demand().has(Need::ListLinks) {
        "    const LIST_ITEM_KIND: &'static str = \"function\";\n"
    } else {
        ""
    };
    output.push_str(&context.stored_shapes().impls_text(context, kind));
    // Two source signatures may share one Rust type, which takes one impl.
    let mut written = HashSet::new();
    let mut functions = context.linked_functions().iter().collect::<Vec<_>>();
    functions.sort_unstable_by_key(|function| function.0);
    for function in functions {
        if context.stored_shapes().serve(mir, context, *function)? {
            continue;
        }
        let target = host_emitter
            .rust_type(*function, false, &TypeSubstitution::erased())?
            .into_string();
        if !written.insert(target.clone()) {
            continue;
        }
        let extracted = host_emitter.extract_rendered(
            &RustExpr::path("value").given_up(),
            *function,
            &scope,
        )?;
        output.push_str(&format!(
            "impl SmeltFromUnknown for {target} {{\n{kind}    fn smelt_from_unknown(value: SmeltUnknown) -> Self {{ {extracted} }}\n}}\n",
            extracted = extracted.delimited(),
        ));
    }
    if runtime_prelude::flag(context, "shared_erasure") == Some(true) {
        let linked = context.linked_functions();
        let mut erased = HashSet::new();
        let held = held_types(mir);
        for index in 0..mir.types.all().len() {
            let Ok(ty) = u32::try_from(index).map(TypeId) else {
                continue;
            };
            if !linked.contains(&ty) && !is_container_of_functions(mir, ty, linked)
                || context.stored_shapes().serve(mir, context, ty)?
            {
                continue;
            }
            // A field that may be absent erases what it holds itself.
            if absent_erasure(mir, ty).is_some() && !held.contains(&ty) {
                continue;
            }
            let target = host_emitter
                .rust_type(ty, false, &TypeSubstitution::erased())?
                .into_string();
            if !erased.insert(target.clone()) {
                continue;
            }
            if crate::runtime_demand::can_hold_a_container(mir, ty) {
                context.note_emitted_need(Need::SharedContainers);
            }
            let value = match container_erasure(mir, context, ty) {
                Some(composed) => composed,
                None => host_emitter.erase_rendered(&RustExpr::path("self"), ty)?,
            };
            output.push_str(&format!(
                "impl SmeltSharedErasure for {target} {{\n    fn smelt_shared_erasure(self) -> SmeltUnknown {{ {value} }}\n}}\n",
                value = value.delimited(),
            ));
        }
    }
    Ok(output)
}

/// Puts back how the list conversions being rendered treat their elements when
/// dropped ([`FunctionEmitter::converts_for`]).
pub(super) struct ConversionGuard<'a> {
    /// The emitter's record of it.
    cell: &'a std::cell::Cell<bool>,
    /// What it held before.
    previous: bool,
}

impl Drop for ConversionGuard<'_> {
    fn drop(&mut self) {
        self.cell.set(self.previous);
    }
}

/// The erased form of `self`, a container of type `ty`: a live view of it (for a `Map`
/// and a `Set`, see [`keyed_erasure`]) that shows what it holds in that value's own erased
/// form. `None` for a function, a tuple and a dictionary whose keys are no
/// JavaScript strings, which the emitter writes whole.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "only the containers with a live view, and an optional one, are composed"
)]
fn container_erasure(mir: &Mir, context: &EmitContext, ty: TypeId) -> Option<RustExpr> {
    let shared = "SmeltSharedErasure::smelt_shared_erasure";
    let has_live_keyed = runtime_prelude::has_live_containers(context.demand());
    Some(RustExpr::chain(match mir.types.get(ty)? {
        Type::List(_) => format!("self.into_live_smelt_unknown_with({shared})"),
        Type::Set(_) => keyed_erasure("self", 1, has_live_keyed),
        Type::JsMap(..) => keyed_erasure("self", 2, has_live_keyed),
        Type::Dict(key, _) if matches!(mir.types.get(*key), Some(Type::String)) => {
            "self.into_live_smelt_unknown_with(|value| value.clone().smelt_shared_erasure())"
                .to_owned()
        }
        Type::Optional(..) => format!("self.map_or({}, {shared})", absent_erasure(mir, ty)?),
        _ => return None,
    }))
}

/// The erased form of the absent value of the optional type `ty`; `None` when
/// `ty` is no optional.
pub(in crate::emitter) fn absent_erasure(mir: &Mir, ty: TypeId) -> Option<&'static str> {
    if let Some(Type::Optional(_, absence)) = mir.types.get(ty) {
        return Some(match absence {
            smelt_hir::Absence::Undefined => "SmeltUnknown::Undefined",
            smelt_hir::Absence::Null | smelt_hir::Absence::Declined => "SmeltUnknown::Null",
        });
    }
    None
}

/// The types some container of the program holds: a list's or a set's items, a
/// map's or a dictionary's keys and values, a tuple's positions, the value of an
/// optional.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "only the containers hold values of other types"
)]
fn held_types(mir: &Mir) -> HashSet<TypeId> {
    let mut held = HashSet::new();
    for ty in mir.types.all() {
        match ty {
            Type::List(item) | Type::Set(item) | Type::Optional(item, _) => {
                held.insert(*item);
            }
            Type::JsMap(key, value) | Type::Dict(key, value) => {
                held.extend([*key, *value]);
            }
            Type::Tuple(items) => held.extend(items.iter().copied()),
            _ => {}
        }
    }
    held
}

/// Whether `ty` is a container of functions of the set `linked`: like a function
/// it has no `IntoSmeltUnknown`, and it converts from an erased value where they
/// do. A record or a union has its own.
pub(in crate::emitter) fn is_container_of_functions(
    mir: &Mir,
    ty: TypeId,
    linked: &HashSet<TypeId>,
) -> bool {
    let holds =
        |part: TypeId| linked.contains(&part) || is_container_of_functions(mir, part, linked);
    match mir.types.get(ty) {
        Some(Type::List(item) | Type::Set(item) | Type::Optional(item, _)) => holds(*item),
        Some(Type::JsMap(key, value) | Type::Dict(key, value)) => holds(*key) || holds(*value),
        Some(Type::Tuple(items)) => items.iter().any(|item| holds(*item)),
        _ => false,
    }
}

impl FunctionEmitter<'_> {
    /// Render, until the guard is dropped, the conversion of a value to the
    /// type `ty` of the local the current statement defines. A list or a
    /// dictionary that is only compared ([`smelt_mir::lists_only_compared`]) copies its
    /// lists, at every depth: nothing can write them or the arrays they were
    /// read from before the comparison, unless a value inside outlives them
    /// (`crate::list_links::converts_in_place`).
    pub(super) fn converts_for(&self, ty: TypeId) -> ConversionGuard<'_> {
        let copies = self.context.demand().has(Need::ListLinks)
            && self.list_body.is_some()
            && self.defined_local().is_some_and(|dest| {
                self.compared_lists
                    .get_or_init(|| {
                        let scope = Scope {
                            types: &self.mir.types,
                            locals: &self.function.locals,
                            language: self.function.language,
                        };
                        let code = self.context.program_code(self.mir);
                        smelt_mir::lists_only_compared(self.function.body(), scope, code)
                    })
                    .contains(&dest)
            })
            && crate::list_links::converts_in_place(self.mir, ty);
        ConversionGuard {
            previous: self.copies_elements.replace(copies),
            cell: &self.copies_elements,
        }
    }

    /// Whether a list of `source_item`s converted to the list type `target`,
    /// rendered in `scope`, is linked to it (`crate::list_links`): the program
    /// carries the link, `target`'s element renders as the erased carrier
    /// ([`Self::list_items_are_erased`]), and each source element round-trips
    /// through the erased carrier (the live view's rule,
    /// [`Self::list_erases_live`]).
    pub(super) fn links_list_to_unknown(
        &self,
        source_item: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> bool {
        self.context.demand().has(Need::ListLinks)
            && self.links_element(source_item)
            && self.list_items_are_erased(target, scope)
            && self.list_erases_live(source_item)
    }

    /// Whether an erased array is read at the element type `item` as the same
    /// array (`crate::list_links`, "Erased arrays read at a type").
    pub(super) fn has_erased_array_link(&self, item: TypeId) -> bool {
        !self.copies_elements.get()
            && self.context.demand().has(Need::ListLinks)
            && !self.stores_erased_without_a_scope(item)
    }

    /// How an erased array is read at the element type `item`, rendered in
    /// `scope`, as the same array. `None` copies: the program carries no link,
    /// or an `item` cannot be erased.
    pub(super) fn erased_array_link(
        &self,
        item: TypeId,
        scope: &RenderScope,
    ) -> Result<Option<coercion::ErasedArrayLink>, EmitError> {
        if !self.has_erased_array_link(item) {
            return Ok(None);
        }
        let unknown = self.type_id(Type::Unknown)?;
        Ok(self
            .list_element_at(item, unknown, scope)
            .ok()
            .map(|erase| coercion::ErasedArrayLink { erase }))
    }

    /// The list `list` of erased items as one of `wanted` items linked to it,
    /// each item converted by `item`, an expression of `smelt_value`. `None`
    /// when a `wanted` item cannot be erased.
    pub(super) fn list_linked_from_erased(
        &self,
        list: &RustExpr,
        wanted: TypeId,
        item: &RustExpr,
        scope: &RenderScope,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Some(link) = self.erased_array_link(wanted, scope)? else {
            return Ok(None);
        };
        let placed = match self.type_id(Type::List(wanted)) {
            Ok(target) => self.placed_items(target, wanted, item.as_str(), scope)?,
            Err(_) => None,
        };
        Ok(Some(RustExpr::atom(link.list_expr(
            list.delimited(),
            item.as_str(),
            placed,
        ))))
    }

    /// Whether a link carries a list of `item`s: `crate::list_links::links_source`
    /// with the type parameters the item being written declares, and a union
    /// only when it has an enum (one without is stored erased, so its list is
    /// an erased-element list already).
    pub(crate) fn links_element(&self, item: TypeId) -> bool {
        let own = self.current_function_type_params();
        crate::list_links::links_source(self.mir, item, |name| own.contains(&name))
            && (!matches!(self.mir.types.get(item), Some(Type::Union(_)))
                || self.concrete_union_members(item).is_some())
    }

    /// Whether a list of type `list_ty`, rendered in `scope`, stores the erased
    /// carrier per element: `unknown`, a type parameter `scope` does not spell,
    /// or a union with no enum of its own (`[Function, unknown] | [Function]`).
    pub(super) fn list_items_are_erased(&self, list_ty: TypeId, scope: &RenderScope) -> bool {
        self.list_items_render_as_unknown(list_ty, scope)
            || matches!(self.mir.types.get(list_ty), Some(Type::List(item))
                if matches!(self.mir.types.get(*item), Some(Type::Union(_)))
                    && self.concrete_union_members(*item).is_none())
    }

    /// Whether `item` is stored as the erased carrier in every scope:
    /// `unknown`, `never` (`args as []`), a union with no enum of its own, a
    /// type with no Rust form. A type parameter depends on the scope.
    pub(crate) fn stores_erased_without_a_scope(&self, item: TypeId) -> bool {
        !matches!(self.mir.types.get(item), Some(Type::TypeParam { .. }))
            && self
                .without_erasure_records(|| self.renders_erased(item))
                .unwrap_or(false)
    }

    /// [`Self::list_items_are_erased`] at the emitted item's own scope.
    pub(crate) fn is_erased_list_slot(&self, list_ty: TypeId) -> bool {
        self.list_items_are_erased(list_ty, &self.render_scope())
    }

    /// The linked conversion of `list`, whose elements are `item`s, to an
    /// erased-element list; `element` erases one `smelt_value`.
    pub(super) fn linked_list(
        &self,
        list: &RustExpr,
        item: TypeId,
        element: &RustExpr,
    ) -> RustExpr {
        let kind = match self.mir.types.get(item) {
            // What a type argument is called is known where it is given.
            Some(Type::TypeParam { name }) if let Ok(spelled) = self.symbol_name(*name) => format!(
                "<{} as SmeltFromUnknown>::LIST_ITEM_KIND",
                crate::names::type_param(spelled)
            ),
            _ => format!("{:?}", self.js_type_name(item)),
        };
        crate::list_links::linked_list_expr(list, &kind, element)
    }

    /// The check of `list` before a use of it inside a `try`
    /// ([`Rvalue::ListCheck`]). A list no erased view can be linked to holds
    /// only its own elements, so its check answers `Ok(())`: every list of a
    /// program without links, and one kept in a plain `Vec`.
    pub(super) fn list_check_call(
        &self,
        list: &Operand,
    ) -> Result<(call::RenderedCall, TypeId), EmitError> {
        let linked = self.context.demand().has(Need::ListLinks)
            && !list
                .local()
                .is_some_and(|local| self.local_is_vec_list(local));
        let place = self.operand_borrow_expr(list)?;
        let ty = self.operand_ty(list)?;
        let is_list = |id| matches!(self.mir.types.get(id), Some(Type::List(_)));
        let is_optional_list = matches!(
            self.mir.types.get(ty),
            Some(Type::Optional(inner, _)) if is_list(*inner)
        );
        let text = if linked && is_list(ty) {
            RustExpr::chain(format!("smelt_list_check(&{})", place.tight()))
        } else if linked && is_optional_list {
            place.postfix(".as_ref().map_or(Ok(()), smelt_list_check)")
        } else {
            RustExpr::atom("Ok::<(), Box<dyn ::std::error::Error>>(())")
        };
        Ok((call::RenderedCall::propagating_in_place(text), self.none_ty))
    }

    /// The statement appending `item` (bound first, see the push emitters) to
    /// the list `list`, whose mutable borrow is `list_mut`: the buffer's own
    /// `push`, or, in a program that links typed lists to erased views
    /// (`crate::list_links`), `push_item`, which keeps a linked view in step
    /// by that one element.
    pub(super) fn push_statement(
        &self,
        list: &RustExpr,
        list_mut: &RustExpr,
        item: &RustExpr,
    ) -> String {
        // A plain `Vec` list is never linked to an erased view: it is not
        // shared with anything (`vec_list_locals`).
        if self.context.demand().has(Need::LinkedLists) && !list.is_plain_vec() {
            format!(
                "let smelt_push_item = {item}; {list}.push_item(smelt_push_item);",
                item = item.delimited(),
                list = list.tight()
            )
        } else {
            format!(
                "let smelt_push_item = {item}; {list_mut}.push(smelt_push_item);",
                item = item.delimited(),
                list_mut = list_mut.tight()
            )
        }
    }
}
