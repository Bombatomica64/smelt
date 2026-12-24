//! The emitter's side of `crate::list_links`: when a list conversion links
//! rather than copies.

use super::*;
use crate::rust::RustExpr;

/// The `SmeltFromUnknown` impls of the function types a linked list holds
/// (`crate::list_links`, "Functions as elements"): the extraction every other
/// site inlines, once per callable type, so a tuple or a nested list of
/// functions converts through the trait too.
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
    // Two source signatures may share one Rust type, which takes one impl.
    let mut written = HashSet::new();
    let mut functions = context
        .linked_functions()
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
    functions.sort_unstable_by_key(|function| function.0);
    for function in functions {
        let target = host_emitter
            .rust_type(*function, false, &TypeSubstitution::erased())?
            .into_string();
        if !written.insert(target.clone()) {
            continue;
        }
        let extracted =
            host_emitter.extract_rendered(&RustExpr::path("value"), *function, &scope)?;
        output.push_str(&format!(
            "impl SmeltFromUnknown for {target} {{\n    const LIST_ITEM_KIND: &'static str = \"function\";\n    fn smelt_from_unknown(value: SmeltUnknown) -> Self {{ {extracted} }}\n}}\n",
            extracted = extracted.delimited(),
        ));
    }
    Ok(output)
}

impl FunctionEmitter<'_> {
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

    /// Whether a list of type `source`, rendered in the emitted item's own
    /// scope, converted to a list of `target_item`s is narrowed back through
    /// its link (`smelt_narrow_linked_list`): the program carries
    /// links, `source`'s element renders erased, and the target element is one
    /// a link carries. An erased list that no typed list is linked to converts
    /// element by element, as it always did.
    pub(super) fn narrows_list_through_link(&self, source: TypeId, target_item: TypeId) -> bool {
        self.context.demand().has(Need::ListLinks)
            && self.links_element(target_item)
            && self.list_items_are_erased(source, &self.render_scope())
            && self.list_erases_live(target_item)
    }

    /// The erased-element list `list` at a list of `item`s, each `smelt_value`
    /// converted by `element`: linked to it where the program writes such a
    /// list (`crate::list_narrows`), else a list of its own.
    pub(super) fn narrowed_list(
        &self,
        list: &RustExpr,
        item: TypeId,
        element: &RustExpr,
    ) -> Result<RustExpr, EmitError> {
        Ok(match self.narrowed_link(item)? {
            Some((expected, erase)) => {
                crate::list_links::narrowed_list_expr(list, &expected, element, erase.as_ref())
            }
            None => crate::list_links::linked_typed_list_expr(list, element),
        })
    }

    /// The JavaScript kind of an `item` and the erasure of one `smelt_value`
    /// (`None`: its own impl), where a list of them read out of an erased value is linked to it.
    pub(super) fn narrowed_link(
        &self,
        item: TypeId,
    ) -> Result<Option<(String, Option<RustExpr>)>, EmitError> {
        let linked = self
            .context
            .list_links()
            .is_some_and(|links| links.narrowed.contains(&item));
        if !linked {
            return Ok(None);
        }
        let erase = match self.mir.types.get(item) {
            Some(Type::Bool | Type::Int | Type::Float | Type::String) => None,
            _ => Some(self.erase_rendered(&RustExpr::path("smelt_value"), item)?),
        };
        Ok(Some((self.js_type_name(item).to_string(), erase)))
    }

    /// Whether a link carries a list of `item`s: `crate::list_links::links_source`,
    /// and a union only when it has an enum (one without is stored erased, so
    /// its list is an erased-element list already).
    pub(crate) fn links_element(&self, item: TypeId) -> bool {
        crate::list_links::links_source(self.mir, item)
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
        target_item: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let linked = crate::list_links::linked_list_expr(list, &self.js_type_name(item), element);
        self.bridged_list(&linked, item, target_item)
    }

    /// The check of `list` before a use of it inside a `try`
    /// ([`Rvalue::ListCheck`]). A list of an element type no list is linked at
    /// holds only its own elements, so its check answers `Ok(())`; so does one
    /// kept in a plain `Vec`.
    pub(super) fn list_check_call(
        &self,
        list: &Operand,
    ) -> Result<(call::RenderedCall, TypeId), EmitError> {
        // A check of one element names it: `xs[i]`.
        let (list, element) = match list.place() {
            Some(Place::Index {
                base,
                index,
                negative,
                ..
            }) => (
                &Operand::Copy(Place::Local(*base)),
                Some((index, *negative)),
            ),
            _ => (list, None),
        };
        let place = self.operand_borrow_expr(list)?;
        let ty = self.operand_ty(list)?;
        let linked = !list
            .local()
            .is_some_and(|local| self.local_is_vec_list(local))
            && match self
                .mir
                .types
                .get(crate::classify::strip_optionals(self.mir, ty))
            {
                Some(&Type::List(item)) => self.uses_list_group(item)?,
                _ => false,
            };
        let is_list = |id| matches!(self.mir.types.get(id), Some(Type::List(_)));
        let is_optional_list = matches!(
            self.mir.types.get(ty),
            Some(Type::Optional(inner, _)) if is_list(*inner)
        );
        let check_of = |held: &RustExpr| -> Result<String, EmitError> {
            Ok(match element {
                None => format!("smelt_list_check({})", held.delimited()),
                Some((index, negative)) => format!(
                    "smelt_list_check_item({}, {})",
                    held.delimited(),
                    self.normalized_read_index_expr(&held.postfix(".len()"), index, negative)?
                        .delimited()
                ),
            })
        };
        let text = if linked && is_list(ty) {
            RustExpr::chain(check_of(&RustExpr::atom(format!("&{}", place.tight())))?)
        } else if linked && is_optional_list && element.is_none() {
            place.postfix(".as_ref().map_or(Ok(()), smelt_list_check)")
        } else if linked && is_optional_list {
            place.postfix(format!(
                ".as_ref().map_or(Ok(()), |smelt_list| {})",
                check_of(&RustExpr::path("smelt_list"))?
            ))
        } else {
            RustExpr::atom("Ok::<(), Box<dyn ::std::error::Error>>(())")
        };
        Ok((call::RenderedCall::propagating_in_place(text), self.none_ty))
    }

    /// The statement appending `item` (bound first, see the push emitters) to
    /// the list `list`, whose mutable borrow is `list_mut`: the buffer's own
    /// `push`, or, where the program links a list of this element type
    /// `item_ty` (`crate::list_links`), `push_item`, which keeps the other views
    /// in step by that one element.
    pub(super) fn push_statement(
        &self,
        list: &RustExpr,
        list_mut: &RustExpr,
        item: &RustExpr,
        item_ty: TypeId,
    ) -> Result<String, EmitError> {
        Ok(if self.writes_through_group(list, item_ty)? {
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
        })
    }

    /// Whether a write of `list`, a list of `item_ty`s, goes through its group,
    /// where another view may hold an element this one cannot.
    pub(super) fn writes_through_group(
        &self,
        list: &RustExpr,
        item_ty: TypeId,
    ) -> Result<bool, EmitError> {
        // A plain `Vec` list is never linked: it is not shared with anything
        // (`vec_list_locals`).
        Ok(!list.is_plain_vec() && self.uses_list_group(item_ty)?)
    }

    /// `list` as the elements an operation hands to code one at a time (its
    /// `.iter()`): its buffer, or, where the program links a list of `item_ty`s,
    /// `elements`, which meets a value this list cannot hold only where the
    /// operation reaches it.
    pub(super) fn walked_elements(
        &self,
        list: &RustExpr,
        item_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        if self.writes_through_group(list, item_ty)? {
            return Ok(list.postfix(".elements()"));
        }
        Ok(list_read_expr(list))
    }

    /// The elements of `list` a search for one of its `item_ty`s compares, and
    /// the pattern binding each as `smelt_item`: nothing is handed to code, and
    /// a value the list cannot hold equals none of them.
    pub(super) fn searched_elements(
        &self,
        list: &RustExpr,
        item_ty: TypeId,
    ) -> Result<(RustExpr, &'static str), EmitError> {
        if self.writes_through_group(list, item_ty)? {
            return Ok((list.postfix(".elements().held()"), "(_, smelt_item)"));
        }
        Ok((list_read_expr(list).postfix(".iter()"), "smelt_item"))
    }

    /// The statement of an `xs.pop()`, `xs.shift()` or `xs.splice(..)` whose
    /// answer nobody reads, where the program links lists like `xs`: no element is looked at, so one
    /// this view cannot hold leaves without a throw. `None` for anything else.
    pub(super) fn discarded_list_item(&self, local: LocalId) -> Result<Option<String>, EmitError> {
        if !matches!(self.local_decl(local)?.kind, LocalKind::Temp)
            || self.local_assignment_count(local) != 1
            || self.local_has_uses(local)
        {
            return Ok(None);
        }
        let statements = || {
            self.function
                .blocks
                .iter()
                .flat_map(|block| &block.statements)
        };
        let spliced = statements().find_map(|statement| match statement {
            Statement::Assign {
                dest,
                value:
                    Rvalue::ListSplice {
                        list,
                        start,
                        delete_count,
                        items,
                        mutate: true,
                    },
            } if *dest == local => Some((list, start, delete_count.as_ref(), items)),
            _ => None,
        });
        if let Some((list, start, delete_count, items)) = spliced {
            let list_ty = self.operand_ty(list)?;
            let Some(&Type::List(item)) = self.mir.types.get(list_ty) else {
                return Ok(None);
            };
            if !self.writes_through_group(&self.operand_expr(list)?, item)? {
                return Ok(None);
            }
            let answer = list::SpliceAnswer::Dropped;
            let text = self.list_splice_expr(list, start, delete_count, items, answer, list_ty)?;
            return Ok(Some(format!("{};", text.delimited())));
        }
        let taken = self
            .function
            .blocks
            .iter()
            .flat_map(|block| &block.statements)
            .find_map(|statement| match statement {
                Statement::Assign {
                    dest,
                    value:
                        Rvalue::ListPop {
                            list,
                            raises_when_empty: false,
                        },
                } if *dest == local => Some((list, true)),
                Statement::Assign {
                    dest,
                    value: Rvalue::ListShift { list },
                } if *dest == local => Some((list, false)),
                _ => None,
            });
        let Some((list, last)) = taken else {
            return Ok(None);
        };
        let (Some(base), Some(&Type::List(item))) =
            (list.local(), self.mir.types.get(self.operand_ty(list)?))
        else {
            return Ok(None);
        };
        let text = self.local_value(base)?;
        Ok(self
            .writes_through_group(&text, item)?
            .then(|| format!("{}.drop_item({last});", text.tight())))
    }

    /// The element of `list` at `index`, as an `Option`: read from its buffer,
    /// or, where the program links a list of `item_ty`s, through the group
    /// (`get_index`), which asks the other views for this one element.
    pub(super) fn list_item_read(
        &self,
        list: &RustExpr,
        index: &str,
        item_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        if self.writes_through_group(list, item_ty)? {
            return Ok(list.postfix(format!(".get_index({index})")));
        }
        Ok(list_read_expr(list).postfix(format!(".get({index}).cloned()")))
    }
}
