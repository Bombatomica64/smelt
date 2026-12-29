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
//! `let item = &arr[i]` when the analysis answers
//! [`smelt_mir::list_borrow::ElementLocalVerdict::View`] (every use only looks
//! at the value; nothing writes, rebinds or moves the list from the definition
//! until it runs again) and the Rust binding allows it
//! ([`FunctionEmitter::element_views`]). The local is then declared
//! `SmeltElementRef<'_, T>`, assigned `arr.element_ref(i, || missing)`, and
//! every read of it is the place `(*item)`: a borrow use lends `&(*item)`, a
//! use needing a `T` copies out of it (`(*item).clone()`, never a move).
//!
//! Where the list is written later on, the analysis says after which statement
//! the view is no longer used ([`smelt_mir::list_borrow::LoanEnd`]), and
//! [`FunctionEmitter::give_back_after`] writes `drop(item);` there.
//!
//! Requirements, checked by the `list_element_local_view` node-parity fixture
//! (and its planted defect: forcing a view over a released local panics
//! "already borrowed") and the analysis tests:
//!
//! - behaviour: `(*item)` is the element the copying read would have copied,
//!   or the missing value past the end; the guard lives until the local is
//!   assigned again or the frame ends, which is exactly the range the analysis
//!   checked, so no write of the list can meet it.
//! - types: `(*item)` has the element's own type `T`; every consumer sees the
//!   type it saw before.

use super::*;
use crate::runtime_demand::Need;
use crate::rust::{RustExpr, RustType};
use smelt_mir::IndexBounds;
use smelt_mir::list_borrow::{ElementBorrow, LoanEnd};

/// A local bound as a view of an element.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct ElementView {
    /// The list the element is in.
    list: LocalId,
    /// Whether the read may answer a missing value, which the view then holds.
    may_miss: bool,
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
        if self.local_is_vec_list(*base)
            || self.element_borrow(*base) != Some(ElementBorrow::Hold)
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
        bounds: &smelt_mir::IndexBounds,
        item_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let base_text = self.local_value(base)?;
        let index_text =
            self.normalized_read_index_expr(&base_text.postfix(".len()"), index, negative)?;
        let index_text = index_text.delimited();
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

    /// Whether some local is bound as a view of an element of `list`.
    pub(super) fn views_an_element_of(&self, list: LocalId) -> bool {
        self.element_views().values().any(|view| view.list == list)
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
    /// statement, or the callee of the call its block consists of.
    pub(super) fn give_back_before<T>(&self, at: &T, out: &mut String) -> Result<(), EmitError> {
        let Some(at) = self.given_back().get(&std::ptr::from_ref(at).cast()) else {
            return Ok(());
        };
        at.written.set(true);
        self.give_back(&at.before, out)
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
            let Some(body) = self.list_body.filter(|_| !self.element_views().is_empty()) else {
                return found;
            };
            for (local, end) in self.context.list_borrow_facts(self.mir).loan_ends(body) {
                let (block, statement) = match end {
                    LoanEnd::After(block, statement) => (block, statement),
                    LoanEnd::Before(block) => (block, 0),
                };
                if !self.is_element_view(local) {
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
        let guard = if view.may_miss {
            "SmeltElementRef"
        } else {
            "::std::cell::Ref"
        };
        Ok(Some(RustType::raw(format!(
            "{guard}<'_, {}>",
            self.rendered_type(ty)?
        ))))
    }

    /// The value an element view binding is assigned at its one definition
    /// `local = xs[i]`: the view of the slot. `None` for any other assignment.
    pub(super) fn element_view_definition(
        &self,
        local: LocalId,
        value: &Rvalue,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Rvalue::Use(
            Operand::Copy(Place::Index {
                base,
                index,
                negative,
                bounds,
            })
            | Operand::Move(Place::Index {
                base,
                index,
                negative,
                bounds,
            }),
        ) = value
        else {
            return Ok(None);
        };
        if self.element_views().get(&local).map(|view| view.list) != Some(*base) {
            return Ok(None);
        }
        let Some(Type::List(item_ty)) = self.mir.types.get(self.local_decl(*base)?.ty) else {
            return Ok(None);
        };
        self.element_view_expr(*base, index, *negative, bounds, *item_ty)
            .map(Some)
    }

    /// The element locals of this body bound as views, with their lists.
    ///
    /// [`smelt_mir::list_borrow`] answers the program-level questions: every
    /// use only looks at the value, and nothing writes, rebinds or moves the
    /// list while the local lives. The Rust binding adds its own:
    ///
    /// - the copy is worth saving (`copy_costs`), and the list is a
    ///   `SmeltList`, not a frame-owned `Vec<T>` (`vec_list_locals`);
    /// - neither binding lives in shared closure storage or a maybe-unbound
    ///   binding, which have read paths of their own;
    /// - the list's binding is declared before the view's, so it outlives the
    ///   guard: the list is a parameter, or a hoisted binding with a lower id
    ///   (hoisted declarations are emitted in id order), or the view is
    ///   declared at its definition, after the list;
    /// - no call takes the local by `&mut`, which a view cannot lend.
    fn element_views(&self) -> &HashMap<LocalId, ElementView> {
        self.element_views.get_or_init(|| {
            let Some(body) = self.list_body else {
                return HashMap::new();
            };
            // The facts are a whole-program analysis computed on first
            // request; a body with no element read (`x = list[i]`) has no
            // element local, so it never asks for them.
            if !self.body_reads_an_element() || self.context.copies_elements(body) {
                return HashMap::new();
            }
            let facts = self.context.list_borrow_facts(self.mir);
            facts
                .element_locals()
                .iter()
                .filter(|local| {
                    local.body == body
                        && facts.element_view(body, local.local) == Some(local.list)
                        && self
                            .binds_element_view(local.local, local.list)
                            .unwrap_or(false)
                        // Written through a handle: the object's own cell.
                        && (!local.writes_fields
                            || self
                                .local_decl(local.local)
                                .is_ok_and(|decl| self.is_reference_class_type(decl.ty)))
                })
                .map(|local| {
                    let view = ElementView {
                        list: local.list,
                        may_miss: self.element_read_answers_missing(local.local),
                    };
                    (local.local, view)
                })
                .collect()
        })
    }

    /// Whether the element read that defines `local` answers a missing value
    /// where there is no element: it is not proven in bounds, and does not throw.
    fn element_read_answers_missing(&self, local: LocalId) -> bool {
        self.function
            .blocks
            .iter()
            .flat_map(|block| &block.statements)
            .filter(|statement| statement.defs() == Some(local))
            .any(|statement| {
                matches!(
                    statement.value(),
                    Some(Rvalue::Use(
                        Operand::Copy(Place::Index {
                            bounds: IndexBounds::Total,
                            ..
                        }) | Operand::Move(Place::Index {
                            bounds: IndexBounds::Total,
                            ..
                        })
                    ))
                )
            })
    }

    /// Whether some statement of this body reads a list element as its whole
    /// value: the only shape an element local is defined by.
    fn body_reads_an_element(&self) -> bool {
        self.function.blocks.iter().any(|block| {
            block.statements.iter().any(|statement| {
                matches!(
                    statement.value(),
                    Some(Rvalue::Use(
                        Operand::Copy(Place::Index { .. }) | Operand::Move(Place::Index { .. })
                    ))
                )
            })
        })
    }

    /// The Rust-side conditions on binding `local` as a view of `list`'s slot
    /// (see [`Self::element_views`]).
    fn binds_element_view(&self, local: LocalId, list: LocalId) -> Result<bool, EmitError> {
        let Some(Type::List(item_ty)) = self.mir.types.get(self.local_decl(list)?.ty) else {
            return Ok(false);
        };
        if self.local_decl(local)?.ty != *item_ty
            || self.local_is_vec_list(list)
            || !self.copy_costs(*item_ty)
            || self.local_uses_shared_capture_storage(local)
            || self.local_uses_shared_capture_storage(list)
            || self.local_is_maybe_unbound(local)?
            || self.local_is_maybe_unbound(list)?
            || self.local_may_be_used_before_assignment(local)?
        {
            return Ok(false);
        }
        let list_outlives_view = self.function.params.contains(&list)
            || !self.predeclared_locals.contains(&local)
            || (self.predeclared_locals.contains(&list) && list.0 < local.0);
        Ok(list_outlives_view && !self.lends_mutably(local))
    }

    /// Whether some call of this body may take `local` by `&mut`: a static
    /// callee whose parameter needs the mutable-reference ABI, a class member
    /// (its receiver may be `&mut self`), a builtin, or a function value whose
    /// type marks the parameter mutable or is not known.
    fn lends_mutably(&self, local: LocalId) -> bool {
        let names = |operand: &Operand| operand.local() == Some(local);
        let lends_to_value = |value: &Operand, args: &[Operand]| {
            let value_type = value
                .local()
                .and_then(|value_local| self.local_decl(value_local).ok())
                .and_then(|decl| {
                    if let Some(Type::Function(function)) = self.mir.types.get(decl.ty) {
                        Some(function)
                    } else {
                        None
                    }
                });
            args.iter().enumerate().any(|(index, arg)| {
                names(arg)
                    && value_type
                        .is_none_or(|function| self.param_passed_by_mut_ref(function, index))
            })
        };
        self.function.blocks.iter().any(|block| {
            let statement_lends = block.statements.iter().any(|statement| {
                matches!(
                    statement.value(),
                    Some(Rvalue::ClosureCall { callee, args }) if lends_to_value(callee, args)
                )
            });
            let terminator_lends = match &block.terminator {
                Some(Terminator::Call { callee, args, .. }) => match callee {
                    Callee::Static(func, _) => args.iter().enumerate().any(|(index, arg)| {
                        names(arg)
                            && self.function_by_id(*func).is_none_or(|target| {
                                !matches!(target.origin, HirOrigin::Body(_))
                                    || target.params.get(index).is_none_or(|param| {
                                        self.parameter_needs_mutable_reference_in(target, *param)
                                    })
                            })
                    }),
                    Callee::Indirect(value) => lends_to_value(value, args),
                    Callee::Builtin(_) | Callee::Op(..) | Callee::BaseInit(_) => {
                        args.iter().any(names)
                    }
                },
                _ => false,
            };
            statement_lends || terminator_lends
        })
    }

    /// Whether a view that replaces the copy of a value of type `ty` saves work.
    /// Copying a record copies each field, and copying a counted handle (a
    /// string, a collection, a function, an erased value, an instance) writes
    /// its count twice and leaves a drop behind. A number, a boolean or an
    /// absence is copied for less than a guard costs. A type parameter may be
    /// instantiated at a record.
    fn copy_costs(&self, ty: TypeId) -> bool {
        match self.mir.types.get(ty) {
            Some(Type::TypeParam { .. }) => true,
            Some(
                Type::Class { .. }
                | Type::String
                | Type::Unknown
                | Type::List(_)
                | Type::Set(_)
                | Type::Dict(..)
                | Type::JsMap(..)
                | Type::Function(_),
            ) => true,
            Some(Type::Tuple(items) | Type::Union(items)) => {
                items.iter().any(|item| self.copy_costs(*item))
            }
            Some(Type::Optional(inner, _)) => self.copy_costs(*inner),
            _ => false,
        }
    }
}
