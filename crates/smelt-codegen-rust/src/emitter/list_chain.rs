//! List methods in a row, written as the one iterator chain of a hand port.
//!
//! ```text
//! %2 = list_filter %0, %1        { let smelt_step_1 = f;
//! %4 = list_map %2, %3             let smelt_step_2 = g;
//! %5 = len %4                      xs.borrow().iter().filter(|&smelt_item| (smelt_step_1)(..))
//!                                      .map(|smelt_item| (smelt_step_2)(..)).count() }
//! ```
//!
//! [`smelt_mir::list_chains`] says which lists need not be made. The statement that
//! makes one is not written; the one that uses it starts from [`ListChain::items`]
//! in place of `list.borrow().iter()`. A `for` loop over one takes its items from the
//! iterator too, and needs no index.
//!
//! The items are those the list would have: a number list keeps the holes `map` leaves
//! and has none after `filter`.

use super::*;
use crate::rust::RustExpr;
use smelt_hir::{FunctionType, ListCallbackOp};
use smelt_mir::list_borrow::ElementBorrow;
use smelt_mir::list_chains::{ChainWalk, ListChains};

/// An iterator over the items a list would have.
pub(super) struct ListChain {
    /// The statements that bind the callbacks, in the order of the source.
    pub(super) steps: String,
    /// The iterator.
    pub(super) items: String,
    /// Whether it gives references to the items of a list that exists.
    pub(super) is_lent: bool,
    /// What the iterator gives beside an item.
    beside: Beside,
    /// Whether the iterator borrows a handle on the list that `steps` binds, as it
    /// does where the first callback may write the list.
    pub(super) borrows_handle: bool,
    /// Whether an item may be the hole of a `number[]`.
    pub(super) has_holes: bool,
    /// How many callbacks are bound.
    count: usize,
}

/// What an iterator gives beside an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Beside {
    /// Nothing.
    Nothing,
    /// The index: `(smelt_index, smelt_item)`.
    Index,
    /// The index, and nothing in place of an item that is gone by then:
    /// `(smelt_index, smelt_slot)`.
    IndexOfSlot,
}

impl ListChain {
    /// `answer`, an expression over [`Self::items`], after the callbacks are bound.
    pub(super) fn answering(&self, answer: &str) -> RustExpr {
        RustExpr::atom(if self.borrows_handle {
            // The value is there before the handle goes.
            format!(
                "{{ {}let smelt_value = {answer}; smelt_value }}",
                self.steps
            )
        } else {
            format!("{{ {}{answer} }}", self.steps)
        })
    }

    /// An iterator over the items themselves.
    pub(super) fn owned_items(&self) -> String {
        let copies = if self.is_lent { ".cloned()" } else { "" };
        format!("{}{copies}", self.items)
    }
}

impl FunctionEmitter<'_> {
    /// Which lists of the program are handed on item by item.
    fn list_chains(&self) -> &ListChains {
        self.context.list_chains(self.mir)
    }

    /// Whether `list` is not made: what uses it takes its items as they come.
    pub(super) fn is_passed_on(&self, list: LocalId) -> bool {
        self.list_body
            .is_some_and(|body| self.list_chains().is_passed_on(body.into(), list))
    }

    /// The loop that `header` starts, if it takes the items of such a list.
    pub(super) fn chain_walk(&self, header: smelt_mir::BlockId) -> Option<&ChainWalk> {
        self.list_chains().walk(self.list_body?.into(), header)
    }

    /// The loop over the items of `list`.
    pub(super) fn walk_of_chain(&self, list: LocalId) -> Option<&ChainWalk> {
        let mut walks = self.list_chains().walks_of(self.list_body?.into());
        walks.find(|walk| walk.list == list)
    }

    /// Whether an iterator stands for the variable of `local`.
    pub(super) fn is_replaced_by_chain(&self, local: LocalId) -> bool {
        self.list_body.is_some_and(|body| {
            let mut walks = self.list_chains().walks_of(body.into());
            self.is_passed_on(local) || walks.any(|walk| walk.replaces(local))
        })
    }

    /// The items of `list`, if it is not made.
    pub(super) fn chain_of(&self, list: &Operand) -> Result<Option<ListChain>, EmitError> {
        let Some(local) = list.local().filter(|local| self.is_passed_on(*local)) else {
            return Ok(None);
        };
        let Some(Rvalue::ListCallback {
            op,
            list: before,
            callback,
            ..
        }) = self.assigned_to(local).next()
        else {
            return Err(EmitError::new(
                "a list handed on is not made by a list method",
            ));
        };
        let dest_ty = self.local_decl(local)?.ty;
        self.chain_through(*op, before, callback, dest_ty).map(Some)
    }

    /// The items of the list that the method `op` of `list` answers, a list of the type
    /// `dest_ty`.
    pub(super) fn chain_through(
        &self,
        op: ListCallbackOp,
        list: &Operand,
        callback: &Operand,
        dest_ty: TypeId,
    ) -> Result<ListChain, EmitError> {
        let item_type = |list_ty: TypeId| match self.mir.types.get(list_ty) {
            Some(Type::List(item_ty)) => Ok(*item_ty),
            _ => Err(EmitError::new("a list method walks a list")),
        };
        let item_ty = item_type(self.operand_ty(list)?)?;
        let dest_item_ty = item_type(dest_ty)?;
        let before = match self.chain_of(list)? {
            Some(chain) => chain,
            None => self.items_of_list(op, list, callback, item_ty)?,
        };
        let Some(Type::Function(function_ty)) = self.mir.types.get(self.operand_ty(callback)?)
        else {
            return Err(EmitError::new("list callback must be a function"));
        };
        let count = before.count.saturating_add(1);
        let name = format!("smelt_step_{count}");
        let steps = format!(
            "{}let {name} = {}; ",
            before.steps,
            self.called_callback_expr(callback)?.delimited()
        );
        // `filter` looks at an item and hands it on.
        let is_given = !before.is_lent && op != ListCallbackOp::Filter;
        let arguments = self.item_arguments(function_ty, item_ty, (is_given, before.is_lent))?;
        let call = self.callback_answer(&name, function_ty, &arguments);
        let has_index = before.beside != Beside::Nothing || function_ty.params.len() > 1;
        let items = if has_index && before.beside == Beside::Nothing {
            format!("{}.enumerate()", before.items)
        } else {
            before.items
        };
        let (step, is_lent) = match op {
            ListCallbackOp::Filter => {
                let kept = self.callback_truth(&call, function_ty)?;
                let test = if before.has_holes {
                    format!("!smelt_is_number_hole(*smelt_item) && {}", kept.delimited())
                } else {
                    kept.into_string()
                };
                let step = match (has_index, before.is_lent) {
                    (false, true) => format!(".filter(|&smelt_item| {test})"),
                    (false, false) => format!(".filter(|smelt_item| {test})"),
                    (true, true) => format!(
                        ".filter(|&(smelt_index, smelt_item)| {test}).map(|(_, smelt_item)| smelt_item)"
                    ),
                    (true, false) => format!(
                        ".filter(|&(smelt_index, ref smelt_item)| {test}).map(|(_, smelt_item)| smelt_item)"
                    ),
                };
                (step, before.is_lent)
            }
            ListCallbackOp::Map | ListCallbackOp::FlatMap => {
                let (method, answer) = if op == ListCallbackOp::Map {
                    let value = self.mapped_value(&call, function_ty, dest_item_ty)?;
                    // A hole stays one, and is not given to the callback.
                    let keeps_holes =
                        before.has_holes && self.mir.types.get(dest_item_ty) == Some(&Type::Float);
                    let answer = if keeps_holes {
                        format!(
                            "if smelt_is_number_hole({item}) {{ {hole} }} else {{ {value} }}",
                            item = if is_given {
                                "smelt_item"
                            } else {
                                "*smelt_item"
                            },
                            hole = self.element_missing_value(dest_item_ty)?.delimited(),
                            value = value.delimited()
                        )
                    } else {
                        value.into_string()
                    };
                    ("map", answer)
                } else {
                    (
                        "flat_map",
                        self.flattened_answer(call, function_ty, dest_item_ty)?,
                    )
                };
                let step = if before.beside == Beside::IndexOfSlot {
                    format!(
                        ".{method}(|(smelt_index, smelt_slot)| match smelt_slot {{ Some(smelt_item) => {{ {answer} }}, None => {missing} }})",
                        missing = self.removed_element_value(dest_item_ty)?.delimited()
                    )
                } else if has_index {
                    format!(".{method}(|(smelt_index, smelt_item)| {{ {answer} }})")
                } else {
                    format!(".{method}(|smelt_item| {{ {answer} }})")
                };
                (step, false)
            }
            ListCallbackOp::ForEach
            | ListCallbackOp::Find
            | ListCallbackOp::FindIndex
            | ListCallbackOp::FindLast
            | ListCallbackOp::FindLastIndex
            | ListCallbackOp::Some
            | ListCallbackOp::Every => {
                return Err(EmitError::new("this list method answers no list"));
            }
        };
        Ok(ListChain {
            steps,
            items: format!("{items}{step}"),
            is_lent,
            beside: Beside::Nothing,
            borrows_handle: before.borrows_handle,
            // `filter` skips them.
            has_holes: op != ListCallbackOp::Filter && self.may_hold_holes(dest_item_ty),
            count,
        })
    }

    /// The items of `list`, which exists, for the `callback` of its method `op`. Every
    /// read of a chain from a list, and of its length, is in this one place.
    ///
    /// Where the callback may write the list, each item is read when its turn comes, as
    /// the one method does.
    fn items_of_list(
        &self,
        op: ListCallbackOp,
        list: &Operand,
        callback: &Operand,
        item_ty: TypeId,
    ) -> Result<ListChain, EmitError> {
        if self.walk_borrow(list, callback) == ElementBorrow::Hold {
            let read = self.operand_borrow_expr(list)?;
            return Ok(ListChain {
                steps: String::new(),
                beside: Beside::Nothing,
                borrows_handle: false,
                items: format!("{}.iter()", list_read_expr(&read).tight()),
                is_lent: true,
                has_holes: self.may_hold_holes(item_ty),
                count: 0,
            });
        }
        let handle = self.operand_expr(list)?;
        // The list `map` answers keeps the place of an item that is gone by then.
        let (walk, beside) = if op == ListCallbackOp::Map {
            ("visit_slots", Beside::IndexOfSlot)
        } else {
            ("visit_entries", Beside::Index)
        };
        Ok(ListChain {
            steps: format!(
                "let smelt_array = {}; ",
                handle.named_for_a_look().delimited()
            ),
            items: format!("smelt_array.{walk}()"),
            is_lent: false,
            beside,
            borrows_handle: true,
            has_holes: self.may_hold_holes(item_ty),
            count: 0,
        })
    }

    /// The list that the method `op` of `list` answers, where `list` itself is not
    /// made. `None` where it is.
    pub(super) fn collected_chain(
        &self,
        op: ListCallbackOp,
        list: &Operand,
        callback: &Operand,
        dest_ty: TypeId,
    ) -> Result<Option<RustExpr>, EmitError> {
        let answers_list = matches!(
            op,
            ListCallbackOp::Map | ListCallbackOp::Filter | ListCallbackOp::FlatMap
        );
        if !answers_list || !list.local().is_some_and(|local| self.is_passed_on(local)) {
            return Ok(None);
        }
        let chain = self.chain_through(op, list, callback, dest_ty)?;
        Ok(Some(chain.answering(&format!(
            "{}.collect::<Vec<_>>()",
            chain.owned_items()
        ))))
    }

    /// The arguments for a callback that takes an item and maybe its index: of the item
    /// `smelt_item` itself if it `is_given`, of a reference to one otherwise. It is an
    /// item of a list that exists if it `is_lent`.
    pub(super) fn item_arguments(
        &self,
        function_ty: &FunctionType,
        item_ty: TypeId,
        (is_given, is_lent): (bool, bool),
    ) -> Result<String, EmitError> {
        let mut arguments = Vec::new();
        if self.has_columns(item_ty) && !function_ty.params.is_empty() {
            arguments.push(
                Self::walked_row(if is_lent {
                    ElementBorrow::Hold
                } else {
                    ElementBorrow::Release
                })
                .to_owned(),
            );
        } else if let Some(param_ty) = function_ty.params.first().copied() {
            let item = RustExpr::path("smelt_item");
            let by_reference = self.callback_param_is_shared_reference(function_ty, 0, param_ty);
            arguments.push(if by_reference && item_ty == param_ty {
                if is_given {
                    "&smelt_item"
                } else {
                    "smelt_item"
                }
                .to_owned()
            } else {
                let value = if is_given { item } else { item.cloned_value() };
                let argument =
                    self.rendered_at_type(&value, item_ty, param_ty, &self.render_scope())?;
                if by_reference {
                    format!("&({})", argument.delimited())
                } else {
                    argument.into_string()
                }
            });
        }
        if let Some(param_ty) = function_ty.params.get(1).copied() {
            arguments.push(self.callback_index_expr(param_ty)?.into_string());
        }
        Ok(arguments.join(", "))
    }

    /// The callbacks of the loop over `list`, bound in front of it.
    pub(super) fn bind_walked_chain(
        &self,
        list: LocalId,
        out: &mut String,
    ) -> Result<(), EmitError> {
        if self.walk_of_chain(list).is_some()
            && let Some(chain) = self.chain_of(&Operand::Copy(Place::Local(list)))?
        {
            out.push_str(&format!("    {}\n", chain.steps.trim_end()));
        }
        Ok(())
    }

    /// Opens the loop of `header` over the items of a list that is not made, and answers
    /// whether it is one.
    pub(super) fn open_chain_walk(
        &self,
        header: smelt_mir::BlockId,
        out: &mut String,
    ) -> Result<bool, EmitError> {
        let Some(walk) = self.chain_walk(header) else {
            return Ok(false);
        };
        let Some(chain) = self.chain_of(&Operand::Copy(Place::Local(walk.list)))? else {
            return Ok(false);
        };
        out.push_str(&format!("    for smelt_item in {} {{\n", chain.items));
        Ok(true)
    }

    /// The item that the loop over `list` just bound, if `list` is not made: the
    /// reference to it, or the item.
    pub(super) fn walked_chain_item(
        &self,
        list: LocalId,
    ) -> Result<Option<(RustExpr, bool)>, EmitError> {
        if self.walk_of_chain(list).is_none() {
            return Ok(None);
        }
        let chain = self.chain_of(&Operand::Copy(Place::Local(list)))?;
        Ok(chain.map(|chain| (RustExpr::path("smelt_item"), chain.is_lent)))
    }
}
