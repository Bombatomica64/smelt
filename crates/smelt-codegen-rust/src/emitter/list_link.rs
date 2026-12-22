//! The emitter's side of `crate::list_links`: when a list conversion links
//! rather than copies.

use super::*;
use crate::rust::RustExpr;

impl FunctionEmitter<'_> {
    /// Whether a list of `source_item`s converted to the list type `target`,
    /// rendered in `scope`, is linked to it (`crate::list_links`): the program
    /// carries the link, `target`'s element renders as the erased carrier
    /// (`unknown`, or a type parameter `scope` does not spell: the `T[]` of a
    /// generic that keeps `T` erased), and each source element round-trips
    /// through the erased carrier (the live view's rule,
    /// [`Self::list_erases_live`]).
    pub(super) fn links_list_to_unknown(
        &self,
        source_item: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> bool {
        self.context.demand().has(Need::ListLinks)
            && crate::list_links::links_source(self.mir, source_item)
            && self.list_items_render_as_unknown(target, scope)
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
            && crate::list_links::links_source(self.mir, target_item)
            && self.list_items_render_as_unknown(source, &self.render_scope())
            && self.list_erases_live(target_item)
    }

    /// The linked conversion of `list`, whose elements are `item`s, to an
    /// erased-element list; `element` erases one `smelt_value`.
    pub(super) fn linked_list(
        &self,
        list: &RustExpr,
        item: TypeId,
        element: &RustExpr,
    ) -> RustExpr {
        crate::list_links::linked_list_expr(list, &self.js_type_name(item), element)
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
        if self.context.demand().has(Need::ListLinks) && !list.is_plain_vec() {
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
