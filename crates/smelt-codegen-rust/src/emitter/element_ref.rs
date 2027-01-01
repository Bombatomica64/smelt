//! List element reads rendered the way a hand port reads them: in place where
//! nothing can write the list meanwhile, as a copy whose borrow ends early
//! where something can.
//!
//! The total read `xs.borrow().get(i).cloned().unwrap_or_else(|| missing)`
//! copies the element (for a record, an allocation per field per read) and its
//! `Ref` guard lives to the end of the Rust statement. A hand port of
//! `sumBy(items, getValue)` takes `items: &[T]` and calls `get_value(&items[i])`:
//! no copy. [`smelt_mir::list_borrow`] decides, per body and list, which of two
//! renderings every element read of the list gets:
//!
//! - [`ElementBorrow::Hold`]: no statement reading an element runs code that
//!   may write the list. A read whose every use borrows the value
//!   ([`FunctionEmitter::operand_borrow_expr`]'s contract: a `&T` argument, a
//!   comparison, a `&self` receiver) renders as `(*xs.element_ref(i, || missing))`,
//!   a `&T` view under the very borrow the copying read held for the same
//!   statement. Other reads keep the copying form.
//! - [`ElementBorrow::Release`]: some statement reads an element and runs code
//!   that may write the list (a callback pushing to the array it reads, through
//!   the argument it is handed or a captured alias). Every read of the list
//!   renders as `({ let smelt_element = <copying read>; smelt_element })`: the
//!   block's `let` drops the `Ref` before the statement goes on, so the code it
//!   runs may borrow the list mutably, as JavaScript lets it.
//!
//! Requirements, checked on valid source by the node-parity hazard fixture and
//! the borrow-form tests:
//!
//! - behaviour: both forms answer the value the copying read answers, the
//!   missing value past the end included; the release form additionally lets a
//!   write in the statement's own code land instead of panicking "already
//!   borrowed", and a later read observes it (the loop re-reads `length`).
//! - types: the view has the element's own type `T` and the block yields a `T`,
//!   so nothing is erased or converted and every consumer's type is unchanged.
//!
//! Only a plain `List` local is rewritten. A list read through shared closure
//! storage or a maybe-unbound binding keeps its own receiver path; synthetic
//! emitters with no MIR body key keep the copying form.
//!
//! # Element locals
//!
//! A local bound to an element read, `const item = arr[i]`, is the hand port's
//! `let item = &arr[i]` when the program's cheapest answer makes it a reference
//! ([`smelt_mir::sharing::References::views`]) and the Rust binding allows it
//! ([`FunctionEmitter::element_views`]). The local is then declared as a guard,
//! `Ref<'_, T>`, assigned `Ref::map(arr.borrow(), |list| &list[i])`, and every
//! read of it is the place `(*item)`: a borrow use lends `&(*item)`, a use needing
//! a `T` copies out of it (`(*item).clone()`, never a move). A read that may
//! answer a missing value needs a guard that can hold one, `SmeltElementRef`.
//!
//! Where the list is written later on, the answer says where the view is no
//! longer used ([`smelt_mir::sharing::LoanEnd`]), and
//! [`FunctionEmitter::give_back_after`] writes `drop(item);` there.
//!
//! Requirements, checked by the `list_element_local_view` node-parity fixture
//! and the analysis tests:
//!
//! - behaviour: `(*item)` is the element the copying read would have copied,
//!   or the missing value past the end; the guard lives until it is dropped, the
//!   local is assigned again or the frame ends, and the answer allows no write of
//!   the list until then.
//! - types: `(*item)` has the element's own type `T`; every consumer sees the
//!   type it saw before.

use std::collections::BTreeSet;

use super::*;
use crate::runtime_demand::Need;
use crate::rust::{RustExpr, RustType};
use smelt_mir::IndexBounds;
use smelt_mir::list_borrow::ElementBorrow;
use smelt_mir::sharing::LoanEnd;

/// A local bound as a view of an element.
pub(super) struct ElementView {
    /// The lists it is given elements of.
    lists: BTreeSet<LocalId>,
    /// The values assigned to it that are copies.
    copied: HashSet<*const Rvalue>,
    /// Whether the guard may have to hold a value of its own: a missing one, or a
    /// copy.
    may_hold: bool,
    /// Whether it is the value a `Map` has for a key, or nothing
    /// (`emitter::looked_up`).
    is_looked_up: bool,
    /// Whether it is a plain reference to the item a loop took from an iterator
    /// (`emitter::list_chain`).
    is_walked: bool,
}

/// The views given back at one statement.
#[derive(Default)]
pub(super) struct GivenBack {
    /// Those no longer used when it starts.
    before: Vec<LocalId>,
    /// Those it is the last to use.
    after: Vec<LocalId>,
    /// Whether it has been written.
    written: std::cell::Cell<bool>,
}

/// What an emitter is rendering.
#[derive(Clone, Copy, Default)]
pub(super) enum RenderedStatement {
    /// Nothing, or something between two statements.
    #[default]
    None,
    /// The statement or terminator that defines this local, if it defines one.
    Defining(Option<LocalId>),
}

/// Puts back the statement being rendered when dropped
/// ([`FunctionEmitter::enter_statement`]).
pub(super) struct StatementGuard<'a> {
    /// The emitter's record of it.
    cell: &'a std::cell::Cell<RenderedStatement>,
    /// What it held before.
    previous: RenderedStatement,
}

impl Drop for StatementGuard<'_> {
    fn drop(&mut self) {
        self.cell.set(self.previous);
    }
}

impl FunctionEmitter<'_> {
    /// How element reads of the list local `base` borrow in this body, or
    /// `None` when the emitter renders no analysed body.
    fn element_borrow(&self, base: LocalId) -> Option<ElementBorrow> {
        let body = self.list_body?;
        Some(
            self.context
                .list_borrow_facts(self.mir)
                .element_borrow(body, base),
        )
    }

    /// How an array method may borrow the list it walks while it calls
    /// `callback` ([`smelt_mir::list_borrow::ListBorrowFacts::walk_borrow`]).
    ///
    /// A frame-owned `Vec` has no shared borrow, and no code but the frame's
    /// can name it. A callback that is no local is not traced: it releases.
    pub(super) fn walk_borrow(&self, list: &Operand, callback: &Operand) -> ElementBorrow {
        if list
            .local()
            .is_some_and(|local| self.local_is_vec_list(local))
        {
            return ElementBorrow::Hold;
        }
        let borrow = match (self.list_body, callback.local()) {
            (Some(body), Some(called)) => self
                .context
                .list_borrow_facts(self.mir)
                .walk_borrow(body, called),
            _ => ElementBorrow::Release,
        };
        if borrow == ElementBorrow::Release {
            self.context.note_emitted_need(Need::ListWalks);
        }
        borrow
    }

    /// Whether every element read of the list local `base` must end its
    /// borrow before its statement goes on ([`ElementBorrow::Release`]).
    /// A list local emitted as a plain `Vec<T>` (`vec_list_locals`) has no
    /// shared borrow to hold or release: only its frame names it, so its reads
    /// keep the `Vec` indexing.
    pub(super) fn element_read_releases(&self, base: LocalId) -> Result<bool, EmitError> {
        Ok(!self.local_is_vec_list(base)
            && matches!(
                self.mir.types.get(self.local_decl(base)?.ty),
                Some(Type::List(_))
            )
            && self.element_borrow(base) == Some(ElementBorrow::Release))
    }

    /// `read`, an element read of a list whose reads release their borrow,
    /// scoped so its `Ref` guard ends with the block. Parenthesized, so the
    /// block never opens a statement (`{ .. }.len()` would parse as a block
    /// statement followed by `.len()`).
    pub(super) fn released_element_read(read: &RustExpr) -> RustExpr {
        RustExpr::atom(format!(
            "({{ let smelt_element = {}; smelt_element }})",
            read.delimited()
        ))
    }

    /// Render the statement or terminator that defines `dest` until the guard
    /// is dropped; see [`Self::read_is_released`].
    pub(super) fn enter_statement(&self, dest: Option<LocalId>) -> StatementGuard<'_> {
        StatementGuard {
            previous: self.statement.replace(RenderedStatement::Defining(dest)),
            cell: &self.statement,
        }
    }

    /// The local the statement being rendered defines, if it defines one.
    pub(super) const fn defined_local(&self) -> Option<LocalId> {
        match self.statement.get() {
            RenderedStatement::Defining(dest) => dest,
            RenderedStatement::None => None,
        }
    }

    /// Whether the statement being rendered may store into the object `place`
    /// reads a field of, through this name or another, so that the read must
    /// end its borrow of the object's cell before the statement goes on
    /// ([`smelt_mir::list_borrow::ListBorrowFacts::stored_reads`]).
    pub(super) fn read_is_released(&self, place: &Place) -> bool {
        let Place::Field { base, field } = place else {
            return false;
        };
        let (Some(body), RenderedStatement::Defining(dest)) =
            (self.list_body, self.statement.get())
        else {
            return false;
        };
        self.context
            .list_borrow_facts(self.mir)
            .stored_reads(body, dest)
            .is_some_and(|reads| reads.contains(&(*base, *field)))
            && self.place_is_reference_class_field(place)
    }

    /// `read`, a field read of an object that may be stored into, scoped so
    /// the guard ends with the block.
    pub(super) fn released_field_read(read: &RustExpr) -> RustExpr {
        RustExpr::loose(format!(
            "{{ let smelt_field = {}; smelt_field }}",
            read.delimited()
        ))
        .owned()
    }

    /// `(*xs.element_ref(i, || missing))` for an element read of a plain list
    /// whose reads may hold the borrow and whose copy may allocate, or `None`.
    /// Only for a read whose every use borrows the value (see the module docs).
    pub(super) fn list_element_ref_expr(
        &self,
        place: &Place,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Place::Index {
            base,
            index,
            negative,
            bounds,
        } = place
        else {
            return Ok(None);
        };
        let Some(Type::List(item_ty)) = self.mir.types.get(self.local_decl(*base)?.ty) else {
            return Ok(None);
        };
        if let Some((item, is_lent)) = self.walked_chain_item(*base)? {
            return Ok(Some(if is_lent {
                RustExpr::chain("(*smelt_item)")
            } else {
                item
            }));
        }
        if self.local_is_vec_list(*base)
            || self.element_borrow(*base) != Some(ElementBorrow::Hold)
            || self.has_columns(*item_ty)
            || !self.copy_costs(*item_ty)
            || self.place_reads_through_shared_capture(place)
            || self.local_is_maybe_unbound(*base)?
        {
            return Ok(None);
        }
        let list = self.local_value(*base)?;
        let at = self.normalized_read_index_expr(&list.postfix(".len()"), index, *negative)?;
        Ok(Some(match bounds {
            IndexBounds::ProvenInBounds => list.postfix(format!(".borrow()[{}]", at.delimited())),
            IndexBounds::Required(_) => {
                let missing = self.missing_element(bounds, *item_ty)?;
                RustExpr::chain(format!(
                    "(*{}.borrow().get({}).unwrap_or_else(|| {}))",
                    list.tight(),
                    at.delimited(),
                    missing.delimited()
                ))
            }
            IndexBounds::Total => {
                let view = self.element_view_expr(*base, index, *negative, bounds, *item_ty)?;
                RustExpr::chain(format!("(*{})", view.tight()))
            }
        }))
    }

    /// The view of the slot an element read of the list local `base` names:
    /// `Ref::map(xs.borrow(), |list| &list[i])`, or `xs.element_ref(i, ||
    /// missing)` where a read past the end answers a value the view must hold.
    fn element_view_expr(
        &self,
        base: LocalId,
        index: &Operand,
        negative: NegativeIndex,
        bounds: &IndexBounds,
        item_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let base_text = self.local_value(base)?;
        let normalized =
            self.normalized_read_index_expr(&base_text.postfix(".len()"), index, negative)?;
        if self.has_columns(item_ty) {
            return self.row_view((&base_text, &normalized), bounds, item_ty);
        }
        let index_text = normalized.delimited();
        if *bounds == IndexBounds::ProvenInBounds {
            return Ok(RustExpr::chain(format!(
                "::std::cell::Ref::map({}.borrow(), |smelt_list| &smelt_list[{index_text}])",
                base_text.tight()
            )));
        }
        let missing = self.missing_element(bounds, item_ty)?;
        if matches!(bounds, IndexBounds::Required(_)) {
            return Ok(RustExpr::chain(format!(
                "::std::cell::Ref::map({}.borrow(), |smelt_list| smelt_list.get({index_text}).unwrap_or_else(|| {}))",
                base_text.tight(),
                missing.delimited()
            )));
        }
        Ok(base_text.postfix(format!(
            ".element_ref({index_text}, || {missing})",
            missing = missing.delimited()
        )))
    }

    /// Whether `local` is bound as a view of its list's slot rather than a
    /// copy of the element (see the module docs).
    pub(super) fn is_element_view(&self, local: LocalId) -> bool {
        self.element_views().contains_key(&local)
    }

    /// Whether `local` refers to an item that a loop takes from an iterator
    /// (`emitter::list_chain`).
    pub(super) fn is_walked_view(&self, local: LocalId) -> bool {
        self.element_views()
            .get(&local)
            .is_some_and(|view| view.is_walked)
    }

    /// Whether `local` is bound as a view of the value a `Map` has for a key, or
    /// nothing: it holds an optional guard, and not a value of its type.
    pub(super) fn is_looked_up(&self, local: LocalId) -> bool {
        self.element_views()
            .get(&local)
            .is_some_and(|view| view.is_looked_up)
    }

    /// Whether some local is bound as a view of an element of `list`.
    pub(super) fn views_an_element_of(&self, list: LocalId) -> bool {
        self.element_views()
            .values()
            .any(|view| view.lists.contains(&list))
    }

    /// Whether reading `place` reads through an element view binding: the
    /// view itself or a projection off it. Such a place is behind the guard,
    /// so a move out of it copies.
    pub(super) fn place_reads_element_view(&self, place: &Place) -> bool {
        match place {
            Place::Local(local)
            | Place::Field { base: local, .. }
            | Place::Index { base: local, .. } => self.is_element_view(*local),
            Place::Global { .. } => false,
        }
    }

    /// Whether the view `local` gives its guard back before the local is
    /// assigned again or the frame ends.
    pub(super) fn is_given_back(&self, local: LocalId) -> bool {
        self.given_back()
            .values()
            .any(|at| at.before.contains(&local) || at.after.contains(&local))
    }

    /// Writes the end of the views that are no longer used when `at` starts: a
    /// statement, or the callee of the call or the target of the jump its block
    /// consists of.
    pub(super) fn give_back_before<T>(&self, at: &T, out: &mut String) -> Result<(), EmitError> {
        let Some(ends) = self.given_back().get(&std::ptr::from_ref(at).cast()) else {
            return Ok(());
        };
        ends.written.set(true);
        self.give_back(&ends.before, out)
    }

    /// Writes the end of the views that `statement`, just written, is the last
    /// to use.
    pub(super) fn give_back_after(
        &self,
        statement: &Statement,
        out: &mut String,
    ) -> Result<(), EmitError> {
        match self.given_back().get(&std::ptr::from_ref(statement).cast()) {
            Some(at) => self.give_back(&at.after, out),
            None => Ok(()),
        }
    }

    /// Whether the statements `then` and `else_`, one of which runs, may be written as
    /// one: the views they are the last to use are the same, and none ends before.
    pub(super) fn give_back_alike(&self, then: &Statement, else_: &Statement) -> bool {
        let [ends, others] = [then, else_].map(|statement| {
            self.given_back()
                .get(&std::ptr::from_ref(statement).cast())
                .map_or((&[][..], &[][..]), |at| (&at.before[..], &at.after[..]))
        });
        ends == others && ends.0.is_empty()
    }

    /// Writes the end of the views that `then` and `else_`, just written as one
    /// ([`Self::give_back_alike`]), are the last to use.
    pub(super) fn give_back_after_either(
        &self,
        then: &Statement,
        else_: &Statement,
        out: &mut String,
    ) -> Result<(), EmitError> {
        self.give_back_before(then, out)?;
        self.give_back_before(else_, out)?;
        self.give_back_after(then, out)
    }

    /// Writes `drop(view);` for each of `views`.
    fn give_back(&self, views: &[LocalId], out: &mut String) -> Result<(), EmitError> {
        for view in views {
            out.push_str(&format!("    drop({});\n", self.local_name(*view)?));
        }
        Ok(())
    }

    /// Refuses a body in which some view was to be given back at a statement
    /// that was folded into another: its guard would meet a write of the list.
    /// The program is then written again with the elements of this body copied.
    pub(super) fn check_given_back(&self) -> Result<(), EmitError> {
        if self.given_back().values().all(|at| at.written.get()) {
            Ok(())
        } else {
            if let Some(body) = self.list_body {
                self.context.copy_elements_of(body);
            }
            Err(EmitError::new(
                "a view of a list element is not given back before the list may be written",
            ))
        }
    }

    /// Where the views of this body are given back.
    fn given_back(&self) -> &HashMap<*const (), GivenBack> {
        self.given_back.get_or_init(|| {
            let mut found: HashMap<*const (), GivenBack> = HashMap::new();
            let Some(body) = self.body_views() else {
                return found;
            };
            for (local, end) in body.ends.iter().copied() {
                let (block, statement) = match end {
                    LoanEnd::After(block, statement) => (block, statement),
                    LoanEnd::Before(block) => (block, 0),
                };
                let view = self.element_views().get(&local);
                if view.is_none_or(|view| view.is_walked) {
                    continue;
                }
                let Some(ending) = self.function.blocks.get(block) else {
                    continue;
                };
                let at = match (ending.statements.get(statement), &ending.terminator) {
                    (Some(at), _) => std::ptr::from_ref(at).cast(),
                    (None, Some(Terminator::Call { callee, .. })) => {
                        std::ptr::from_ref(callee).cast()
                    }
                    (None, Some(Terminator::Goto(target))) => std::ptr::from_ref(target).cast(),
                    _ => continue,
                };
                let ends = found.entry(at).or_default();
                match end {
                    LoanEnd::After(..) => ends.after.push(local),
                    LoanEnd::Before(_) => ends.before.push(local),
                }
            }
            found
        })
    }

    /// The declared type of an element view binding, `Ref<'_, T>` or
    /// `SmeltElementRef<'_, T>`; `None` for any other local.
    pub(super) fn element_view_type(
        &self,
        local: LocalId,
        ty: TypeId,
    ) -> Result<Option<RustType>, EmitError> {
        let Some(view) = self.element_views().get(&local) else {
            return Ok(None);
        };
        if view.is_looked_up {
            let Some(Type::Optional(held, _)) = self.mir.types.get(ty) else {
                return Err(EmitError::new("a value looked up is always there"));
            };
            return Ok(Some(RustType::raw(format!(
                "Option<::std::cell::Ref<'_, {}>>",
                self.rendered_type(*held)?
            ))));
        }
        if view.is_walked {
            return Ok(Some(RustType::raw(format!("&{}", self.rendered_type(ty)?))));
        }
        if self.has_columns(ty) {
            let record = self.rendered_type(ty)?;
            return Ok(Some(RustType::raw(format!("SmeltRow<'_, {record}>"))));
        }
        let guard = if view.may_hold {
            "SmeltElementRef"
        } else {
            "::std::cell::Ref"
        };
        Ok(Some(RustType::raw(format!(
            "{guard}<'_, {}>",
            self.rendered_type(ty)?
        ))))
    }

    /// The value an element view binding is assigned by `local = xs[i]`: the view
    /// of the slot. `None` for any other local.
    pub(super) fn element_view_definition(
        &self,
        local: LocalId,
        value: &Rvalue,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Some(view) = self.element_views().get(&local) else {
            return Ok(None);
        };
        if view.is_looked_up {
            return self.looked_up_definition(value).map(Some);
        }
        let Rvalue::Use(read) = value else {
            return Ok(None);
        };
        let Some(Place::Index {
            base,
            index,
            negative,
            bounds,
        }) = read.place()
        else {
            return Ok(None);
        };
        if let Some((item, is_lent)) = self.walked_chain_item(*base)? {
            return Ok(Some(if is_lent { item } else { item.lent() }));
        }
        let ty = self.local_decl(local)?.ty;
        if view.copied.contains(&std::ptr::from_ref(value)) {
            let copy = self.local_value_expr(local, value, ty)?;
            return Ok(Some(RustExpr::atom(format!(
                "SmeltElementRef::Missing({})",
                copy.delimited()
            ))));
        }
        let slot = self.element_view_expr(*base, index, *negative, bounds, ty)?;
        Ok(Some(if view.may_hold && *bounds != IndexBounds::Total {
            RustExpr::atom(format!("SmeltElementRef::Slot({})", slot.delimited()))
        } else {
            slot
        }))
    }

    /// What the cheapest answer refers to in this body. None in a body whose views
    /// could not be given back in time ([`Self::check_given_back`]).
    pub(super) fn body_views(&self) -> Option<&smelt_mir::sharing::BodyViews> {
        let body = self.list_body?;
        if self.context.copies_elements(body) {
            return None;
        }
        self.context.views(body.into())
    }

    /// The element locals of this body bound as views, with their lists.
    ///
    /// [`smelt_mir::sharing`] answers for the program: every use only looks at the
    /// value or copies it, and nothing writes, rebinds or moves the list while the
    /// local refers to it. The Rust binding adds its own conditions
    /// ([`Self::binds_element_view`]):
    ///
    /// - the copy is worth saving (`copy_costs`), and the list is a
    ///   `SmeltList`, not a frame-owned `Vec<T>` (`vec_list_locals`);
    /// - neither binding lives in shared closure storage or a maybe-unbound
    ///   binding, which have read paths of their own;
    /// - the list's binding is declared before the view's, so it outlives the
    ///   guard: the list is a parameter or a capture, or a hoisted binding with a
    ///   lower id (hoisted declarations are emitted in id order), or the view is
    ///   declared at its definition, after the list;
    /// - no call takes the local by `&mut`, which a view cannot lend.
    fn element_views(&self) -> &HashMap<LocalId, ElementView> {
        self.element_views.get_or_init(|| {
            let views = self.body_views().into_iter().flat_map(|body| &body.views);
            views
                .filter_map(|(local, view)| {
                    let is_looked_up = self.binds_looked_up(*local, view).unwrap_or(false);
                    let binds = |list: &LocalId| self.binds_element_view(*local, *list);
                    // A row stands for an element, never for a missing one or a copy.
                    let is_whole = self
                        .local_decl(*local)
                        .is_ok_and(|decl| self.has_columns(decl.ty))
                        && (!view.copied.is_empty() || self.element_read_answers_missing(*local));
                    if is_whole {
                        return None;
                    }
                    (is_looked_up || view.lists.iter().all(|list| binds(list).unwrap_or(false)))
                        .then_some((local, view, is_looked_up))
                })
                .map(|(local, view, is_looked_up)| {
                    let places = view.copied.iter();
                    let copied: HashSet<_> = places
                        .filter_map(|(row, statement)| {
                            let block = self.function.blocks.get(*row)?;
                            block.statements.get(*statement)?.value()
                        })
                        .map(std::ptr::from_ref)
                        .collect();
                    let held = ElementView {
                        lists: view.lists.clone(),
                        may_hold: !copied.is_empty() || self.element_read_answers_missing(*local),
                        copied,
                        is_looked_up,
                        is_walked: (view.lists.iter())
                            .any(|list| self.walk_of_chain(*list).is_some()),
                    };
                    (*local, held)
                })
                .collect()
        })
    }

    /// Whether some element read that defines `local` answers a missing value
    /// where there is no element: it is not proven in bounds, and does not throw.
    fn element_read_answers_missing(&self, local: LocalId) -> bool {
        self.assigned_to(local).any(|value| {
            matches!(value, Rvalue::Use(read) if matches!(
                read.place(),
                Some(Place::Index { bounds: IndexBounds::Total, .. })
            ))
        })
    }

    /// The Rust-side conditions on binding `local` as a view of `list`'s slot
    /// (see [`Self::element_views`]).
    fn binds_element_view(&self, local: LocalId, list: LocalId) -> Result<bool, EmitError> {
        let Some(Type::List(item_ty)) = self.mir.types.get(self.local_decl(list)?.ty) else {
            return Ok(false);
        };
        if self.walk_of_chain(list).is_some() {
            // The item is bound in the loop, so a variable declared in front of it
            // takes a copy.
            return Ok(self.local_decl(local)?.ty == *item_ty
                && self.copy_costs(*item_ty)
                && self.assigned_to(local).count() == 1
                && !self.predeclared_locals.contains(&local)
                && !self.local_uses_shared_capture_storage(local)
                && !self.local_is_maybe_unbound(local)?
                && !self.lends_mutably(local));
        }
        Ok(self.local_decl(local)?.ty == *item_ty
            && !self.local_is_vec_list(list)
            && self.copy_costs(*item_ty)
            && self.can_hold_a_view(local, list)?)
    }

    /// Whether the variable of `local` can hold a guard of what `list` holds: both
    /// are plain bindings, that of `list` lasts longer, and no call takes `local` by
    /// `&mut`.
    pub(super) fn can_hold_a_view(&self, local: LocalId, list: LocalId) -> Result<bool, EmitError> {
        if self.local_uses_shared_capture_storage(local)
            || self.local_uses_shared_capture_storage(list)
            // Read out of a cell, the list is a borrow that ends with the statement.
            || self.local_binding(list)?.shared_cell().is_some()
            || self.local_is_maybe_unbound(local)?
            || self.local_is_maybe_unbound(list)?
            || self.local_may_be_used_before_assignment(local)?
        {
            return Ok(false);
        }
        Ok(self.outlives(list, local) && !self.lends_mutably(local))
    }

    /// Declares up front each list that would only be refused a view for being declared
    /// after it: the hoisted declarations are in the order of the locals, and the list has
    /// to be dropped last ([`Self::outlives`]).
    ///
    /// Only a list that statements alone assign, as every other local declared up front:
    /// a call or an `await` declares its answer where it is given.
    pub(super) fn predeclare_viewed_lists(&mut self) {
        let views = self.body_views().into_iter().flat_map(|body| &body.views);
        let hoisted = views.filter(|(local, _)| {
            self.predeclared_locals.contains(local)
                && self
                    .local_decl(**local)
                    .is_ok_and(|it| self.copy_costs(it.ty))
        });
        let lists: Vec<LocalId> = hoisted
            .flat_map(|(local, view)| view.lists.range(..*local))
            .filter(|list| !self.function.params.contains(list) && !self.local_is_vec_list(**list))
            .filter(|list| self.definitions_of(**list).next().is_some())
            .filter(|list| !self.is_an_answer(**list))
            .copied()
            .collect();
        self.predeclared_locals.extend(lists);
    }

    /// Whether a call or an `await` of this body gives `local` its value.
    fn is_an_answer(&self, local: LocalId) -> bool {
        let mut ends = self
            .function
            .blocks
            .iter()
            .filter_map(|block| block.terminator.as_ref());
        ends.any(|end| {
            matches!(end, Terminator::Call { dest, .. } | Terminator::Await { dest, .. } if *dest == local)
        })
    }

    /// Whether the variable of `base` is there wherever that of `local` is, a
    /// reference to what it holds. A view gives its list back when it is dropped, so
    /// it has to be dropped first.
    pub(super) fn outlives(&self, base: LocalId, local: LocalId) -> bool {
        let closure = self.closure.and_then(|id| self.mir.closure(id));
        let mut captures = closure.into_iter().flat_map(|it| &it.captures);
        if self.function.params.contains(&base)
            // It is bound where the closure is made.
            || captures.any(|it| it.target_local == Some(base))
            || !self.predeclared_locals.contains(&local)
        {
            return true;
        }
        let is_view = self
            .body_views()
            .is_some_and(|body| body.views.contains_key(&local));
        if self.predeclared_locals.contains(&base) {
            return !is_view || base.0 < local.0;
        }
        let mut definitions = self.definitions_of(base);
        !is_view && definitions.any(|(place, _)| place.block == self.function.entry)
    }

    /// Whether some call of this body may take `local` by `&mut`: a static
    /// callee whose parameter needs the mutable-reference ABI, a class member
    /// (its receiver may be `&mut self`), a builtin, or a function value whose
    /// type marks the parameter mutable or is not known.
    pub(super) fn lends_mutably(&self, local: LocalId) -> bool {
        let found = self.caches.mutably_lent.get_or_init(|| {
            let blocks = self.function.blocks.iter();
            blocks
                .flat_map(|block| self.lent_mutably_in(block))
                .collect()
        });
        found.contains(&local)
    }

    /// The locals that some call in `block` may take by `&mut`.
    fn lent_mutably_in(&self, block: &BasicBlock) -> Vec<LocalId> {
        let by_value = |(callee, args)| self.lent_to_value(callee, args);
        let calls = block.statements.iter().filter_map(|it| match it.value() {
            Some(Rvalue::ClosureCall { callee, args }) => Some((callee, args.as_slice())),
            _ => None,
        });
        let mut lent: Vec<LocalId> = calls.flat_map(by_value).collect();
        if let Some(Terminator::Call { callee, args, .. }) = &block.terminator {
            match callee {
                Callee::Static(func, _) => {
                    let target = self.function_by_id(*func);
                    let writes = |index: usize| {
                        target.is_none_or(|it| {
                            !matches!(it.origin, HirOrigin::Body(_))
                                || it.params.get(index).is_none_or(|param| {
                                    self.parameter_needs_mutable_reference_in(it, *param)
                                })
                        })
                    };
                    let given = args.iter().enumerate();
                    lent.extend(
                        given
                            .filter(|(index, _)| writes(*index))
                            .filter_map(|(_, arg)| arg.local()),
                    );
                }
                Callee::Indirect(value) => lent.extend(self.lent_to_value(value, args)),
                Callee::Builtin(_) | Callee::Op(..) | Callee::BaseInit(_) => {
                    lent.extend(args.iter().filter_map(Operand::local));
                }
            }
        }
        lent
    }

    /// The locals among `args` that the function value `callee` may take by `&mut`.
    fn lent_to_value(&self, callee: &Operand, args: &[Operand]) -> Vec<LocalId> {
        let decl = callee.local().and_then(|local| self.local_decl(local).ok());
        let signature = decl.and_then(|it| match self.mir.types.get(it.ty) {
            Some(Type::Function(function)) => Some(function),
            _ => None,
        });
        let writes = |index| signature.is_none_or(|it| self.param_passed_by_mut_ref(it, index));
        let given = args.iter().enumerate();
        given
            .filter(|(index, _)| writes(*index))
            .filter_map(|(_, arg)| arg.local())
            .collect()
    }

    /// Whether a view that replaces the copy of a value of type `ty` saves work.
    pub(super) fn copy_costs(&self, ty: TypeId) -> bool {
        smelt_mir::sharing::copy_costs(&self.mir.types, ty)
    }
}
