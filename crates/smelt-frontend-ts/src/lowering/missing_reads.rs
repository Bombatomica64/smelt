//! Functions that may answer an element that is not there.
//!
//! `function first<T>(items: T[]): T { return items[0]; }` is typed `T`, yet
//! JavaScript answers `undefined` for an empty list. While `T` is open the
//! `undefined` can be kept; once a value of the function is written at
//! `string[] => string` it has nowhere to go. A function read as a value is
//! therefore one instance of its declaration only when its body cannot answer
//! such an element. What a typed read past the end should be is undecided
//! (`docs/null-and-undefined.md`, "Open").
//!
//! The backend asks the same of a whole program after lowering, with the guards
//! of each read in view. Here a read in any form counts, which costs a function
//! value its types and never an answer.

use smelt_hir::{BodyId, ExprKind, Function, Item, ItemId};

use super::{HashSet, ModuleBuilder};

/// The functions and bodies a search has met.
#[derive(Default)]
struct Searched {
    /// Functions whose bodies are searched or waiting to be.
    items: HashSet<ItemId>,
    /// Bodies still to search.
    waiting: Vec<BodyId>,
}

impl ModuleBuilder<'_> {
    /// Whether `function` may answer an element of one of its type parameters
    /// that is not there: its result names one, and its body, a closure it
    /// creates or a function it names reads an element at one.
    pub(in crate::lowering) fn may_answer_missing_element(&self, function: &Function) -> bool {
        if !self.type_mentions_type_param(function.return_ty) {
            return false;
        }
        let mut searched = Searched::default();
        let Some(body) = function.body else {
            return true;
        };
        searched.waiting.push(body);
        while let Some(next) = searched.waiting.pop() {
            if self.body_reads_element(next, &mut searched) {
                return true;
            }
        }
        false
    }

    /// Whether `body` itself reads an element at a type parameter. The bodies
    /// it leads to are left in `searched`.
    fn body_reads_element(&self, body: BodyId, searched: &mut Searched) -> bool {
        let Some(found) = usize::try_from(body.0)
            .ok()
            .and_then(|index| self.ctx.krate.bodies.get(index))
        else {
            return true;
        };
        found.exprs.iter().any(|expr| match &expr.kind {
            ExprKind::Index { .. } => self.type_mentions_type_param(expr.ty),
            ExprKind::Closure(closure) => {
                searched.waiting.push(closure.body);
                false
            }
            ExprKind::Item(item, _) => self.leads_to_unknown_body(*item, searched),
            _ => false,
        })
    }

    /// Whether `item` is a generic function whose body is not lowered yet. The
    /// body of one that is lowered waits in `searched`.
    fn leads_to_unknown_body(&self, item: ItemId, searched: &mut Searched) -> bool {
        let Item::Function(function) = self.item_ref(item) else {
            return false;
        };
        if !self.type_mentions_type_param(function.return_ty) || !searched.items.insert(item) {
            return false;
        }
        match function.body {
            Some(body) => {
                searched.waiting.push(body);
                false
            }
            None => true,
        }
    }
}
