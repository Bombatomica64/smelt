//! Statement, block, and control-flow terminator lowering.
//!
//! These [`LoweringCtx`] methods drive the block cursor: they lower the
//! statements of a HIR block in order, translate each [`HirStmt`] variant, and
//! build the basic-block CFG for structured control flow (`if`, `while`,
//! `while`-with-update, `for`, `match`, and `try`/`catch`/`finally`). Each
//! control-flow lowerer allocates the MIR blocks it needs, wires their
//! terminators, and leaves `current_block` pointing at the join/continuation
//! block so the caller can keep appending statements.

use std::collections::HashMap;

use smelt_hir::{
    DictProjectionOp, ExprId, ExprKind, LocalId as HirLocalId, Span, Stmt as HirStmt, TypeId,
};

use crate::{
    BlockId, Callee, Constant, ExceptionHandler, GeneratorCleanup, HirOrigin, LocalDecl, LocalId,
    LocalKind, NegativeIndex, Operand, Place, Rvalue, Statement, Terminator,
};

use super::context::LoweringCtx;
use super::ranges::LoopRange;
use super::scope::{ControlScope, FinallyClause, LabelScope, LoopExit, LoopTargets, Protected};
use super::{LowerError, LoweredFunction, lower_literal_as};

/// The collection a `for` loop walks: the fields of
/// `smelt_hir::ExprKind::CollectionIterator`.
struct CollectionWalk {
    /// What each item is: a key, a value or an entry.
    op: DictProjectionOp,
    /// Whether the collection is a set rather than a map.
    set: bool,
    /// Whether a change of size during the loop raises.
    checked: bool,
    /// The collection.
    collection: ExprId,
}

/// Where a `for` loop puts each item.
struct LoopItem {
    /// The local an item is assigned to.
    local: LocalId,
    /// The item's type, when the loop's target destructures it.
    splits: Option<TypeId>,
}

/// A count a loop keeps.
struct LoopCounter {
    /// The local holding it.
    counter: LocalId,
    /// One, in the count's type.
    step: Constant,
}

/// Where a `for` loop reads its items.
enum LoopSource {
    /// The elements of a list, by position.
    List {
        /// The local holding the list.
        local: LocalId,
        /// The list's type where the loop reads it. A narrowed value keeps the
        /// wider type in its local.
        ty: TypeId,
    },
    /// The numbers of a Python `range`, one after the other.
    Range(LoopRange),
    /// The count of turns taken, as `enumerate` hands it out.
    Counter(LocalId),
    /// `xs.keys()`: the positions of a list.
    Positions {
        /// The count of turns taken; `None` where the loop's own position is it.
        count: Option<LoopCounter>,
        /// The list whose positions they are.
        inner: Box<Self>,
    },
    /// `enumerate(inner)`: the count and the item.
    Enumerated {
        /// The count, in the type the pair holds it; `None` where the loop's own
        /// position is it.
        count: Option<LoopCounter>,
        /// The type of a pair.
        item_ty: TypeId,
        /// What is enumerated.
        inner: Box<Self>,
    },
    /// `zip(left, right)`: an item of each.
    Zipped {
        /// The type of a pair.
        item_ty: TypeId,
        /// The first of each pair.
        left: Box<Self>,
        /// The second of each pair.
        right: Box<Self>,
    },
}

/// The object a `for...in` lists the keys of.
struct EnumeratedObject {
    /// Holds the object while the loop runs.
    local: LocalId,
    /// The object, as an expression.
    object: ExprId,
    /// What the keys are listed from: the object, or a conversion of it.
    dict: ExprId,
    /// The conversions, from the outermost in.
    views: Vec<ExprId>,
    /// How many properties a record had lost when the loop began; `None` for an
    /// object that does not count them.
    since: Option<LocalId>,
}

impl LoopSource {
    /// The lists the loop reads by position, which all must have an item left.
    fn lists(&self) -> Vec<LocalId> {
        match self {
            Self::List { local: list, .. } => vec![*list],
            Self::Range(_) | Self::Counter(_) => Vec::new(),
            Self::Positions { inner, .. } | Self::Enumerated { inner, .. } => inner.lists(),
            Self::Zipped { left, right, .. } => {
                let mut lists = left.lists();
                lists.extend(right.lists());
                lists
            }
        }
    }

    /// The ranges the loop walks, which all must have a number left.
    fn ranges(&self) -> Vec<LocalId> {
        match self {
            Self::Range(range) => vec![range.local],
            Self::List { .. } | Self::Counter(_) => Vec::new(),
            Self::Positions { inner, .. } | Self::Enumerated { inner, .. } => inner.ranges(),
            Self::Zipped { left, right, .. } => {
                let mut ranges = left.ranges();
                ranges.extend(right.ranges());
                ranges
            }
        }
    }

    /// The counts to advance on every turn, with the step of each.
    fn counters(&self) -> Vec<(LocalId, Constant)> {
        match self {
            Self::List { .. } | Self::Range(_) | Self::Counter(_) => Vec::new(),
            Self::Positions { count, inner } | Self::Enumerated { count, inner, .. } => {
                let own = count.iter().map(|own| (own.counter, own.step.clone()));
                own.chain(inner.counters()).collect()
            }
            Self::Zipped { left, right, .. } => {
                let mut counters = left.counters();
                counters.extend(right.counters());
                counters
            }
        }
    }
}

impl LoweringCtx<'_> {
    /// Lowers the entire function body to MIR.
    pub(super) fn lower(mut self) -> Result<LoweredFunction, LowerError> {
        if let HirOrigin::ClassConstructor { class, .. } = self.function.origin {
            let Some(this) = self.function.locals.first().map(|_| LocalId(0)) else {
                return Err(self.error("constructor is missing synthetic this local", None));
            };
            self.block_mut()?.statements.push(Statement::Assign {
                dest: this,
                value: Rvalue::Struct {
                    class,
                    fields: Vec::new(),
                },
            });
        }
        self.lower_block_stmts(self.body.root)?;

        let root = self.hir_block(self.body.root)?;
        if self.is_terminated()? {
            return Ok(self.finish());
        }

        if let Some(tail) = root.tail {
            let operand = self.lower_expr(tail)?;
            self.leave_with(operand, self.hir_expr(tail)?.ty)?;
        } else if matches!(self.function.origin, HirOrigin::ClassConstructor { .. }) {
            self.terminate(Terminator::Return(Operand::Move(Place::Local(LocalId(0)))))?;
        } else {
            let operand = self.valueless_return_operand()?;
            self.terminate(Terminator::Return(operand))?;
        }

        Ok(self.finish())
    }

    /// Hands the lowered body over with everything lowering made for it.
    fn finish(self) -> LoweredFunction {
        LoweredFunction {
            function: self.function,
            closures: self.closures,
            handler_marks: self.handler_marks,
            closure_handler_marks: self.closure_handler_marks,
            reads: self.reads,
            closure_reads: self.closure_reads,
        }
    }

    /// The operand a value-less `return` yields: the source language's own
    /// absent value.
    ///
    /// Falling off the end of a JavaScript function — or a bare `return;` —
    /// evaluates to `undefined`, never `null`; Python's is `None`, its one
    /// absent value, which is the same absence (`Constant::absence`) spelled
    /// as Python spells it. The return type then decides the Rust value: `()`
    /// for `void`, `None` for an optional, the erased `undefined` tag for
    /// `unknown`. es-toolkit's `cloneDeepWith` guards its customizer with
    /// `if (cloned !== undefined) return cloned;`, so a customizer that falls
    /// through must answer `undefined`, and a `T | null | undefined` function
    /// that falls through must not answer `null`.
    fn valueless_return_operand(&self) -> Result<Operand, LowerError> {
        let span = self.hir_block(self.body.root)?.span;
        Ok(Operand::Const(match self.source_language(span) {
            smelt_hir::Language::TypeScript => Constant::Undefined,
            smelt_hir::Language::Python => Constant::None,
        }))
    }

    /// Lowers all statements in a HIR block.
    pub(super) fn lower_block_stmts(
        &mut self,
        block_id: smelt_hir::BlockId,
    ) -> Result<(), LowerError> {
        let block = self.hir_block(block_id)?;
        let stmt_ids = block.stmts.clone();
        self.lower_stmt_run(&stmt_ids)
    }

    /// Lowers a run of statements of one block, a labelled region
    /// ([`HirStmt::LabelStart`] .. [`HirStmt::LabelEnd`]) as one unit.
    fn lower_stmt_run(&mut self, stmt_ids: &[smelt_hir::StmtId]) -> Result<(), LowerError> {
        let mut index = 0;
        while let Some(stmt_id) = stmt_ids.get(index) {
            if self.is_terminated()? {
                break;
            }
            let stmt = self.hir_stmt(*stmt_id)?.clone();
            index = index.saturating_add(1);
            if let HirStmt::LabelStart { label, loops } = stmt {
                let rest = stmt_ids.get(index..).unwrap_or_default();
                let Some(length) = rest.iter().position(
                    |id| matches!(self.hir_stmt(*id), Ok(HirStmt::LabelEnd(end)) if *end == label),
                ) else {
                    return Err(self.error("a labelled statement has no end marker", None));
                };
                self.lower_labelled(label, loops, rest.get(..length).unwrap_or_default())?;
                index = index.saturating_add(length).saturating_add(1);
                continue;
            }
            self.lower_stmt(&stmt)?;
        }
        Ok(())
    }

    /// Lowers the statements of one labelled region with `break label` (and,
    /// for a labelled loop, `continue label`) in scope, then resumes after it.
    fn lower_labelled(
        &mut self,
        label: smelt_hir::Symbol,
        loops: bool,
        stmt_ids: &[smelt_hir::StmtId],
    ) -> Result<(), LowerError> {
        let span = self.block()?.span;
        let break_target = self.function.push_block(span);
        // The source loop is the LAST statement of the labelled run: whatever
        // the frontend desugars ahead of it (an iterator binding, a copied
        // receiver) precedes it, and a desugaring prelude may itself hold a
        // loop. So the label is announced only right before that statement,
        // and the first loop body it lowers takes it.
        let (prelude, labelled) = if loops {
            let last = stmt_ids
                .iter()
                .rposition(|id| self.hir_stmt(*id).is_ok_and(is_loop_stmt))
                .or_else(|| stmt_ids.len().checked_sub(1))
                .unwrap_or_default();
            stmt_ids.split_at(last)
        } else {
            (stmt_ids, &[][..])
        };
        let enclosing = self.pending_loop_label.take();
        let lowered = self.with_scope(
            ControlScope::Label(LabelScope {
                label,
                break_target,
            }),
            |this| {
                this.lower_stmt_run(prelude)?;
                if !labelled.is_empty() {
                    this.pending_loop_label = Some(label);
                    this.lower_stmt_run(labelled)?;
                    // Unconsumed after a live run means the loop never opened a
                    // body, and a `continue label` inside would find no target.
                    // Dead code after a `return` lowers nothing and is fine.
                    if this.pending_loop_label.take().is_some() && !this.is_terminated()? {
                        return Err(this.error(
                            "a labelled loop lowered without a loop body to carry its label",
                            None,
                        ));
                    }
                }
                this.terminate_if_open(Terminator::Goto(break_target))
            },
        );
        self.pending_loop_label = enclosing;
        lowered?;
        self.switch_to(break_target);
        Ok(())
    }

    /// Starts the variable `dest` a declaration is about to assign.
    ///
    /// A JavaScript declaration that `repeats` (in a loop's body or its head)
    /// starts a new binding each time; a closure that captured the previous
    /// one keeps it. See `Statement::StorageLive`. Python has one binding per
    /// function scope, which its closures share however often the assignment
    /// runs.
    fn start_binding(
        &mut self,
        hir_local: smelt_hir::LocalId,
        dest: LocalId,
        repeats: bool,
    ) -> Result<(), LowerError> {
        let declared_at = self.block()?.span;
        if repeats
            && self.source_language(declared_at) == smelt_hir::Language::TypeScript
            && self.is_captured_by_closure(hir_local)
        {
            self.block_mut()?
                .statements
                .push(Statement::StorageLive(dest));
        }
        Ok(())
    }

    /// Lowers a single HIR statement to MIR.
    pub(super) fn lower_stmt(&mut self, stmt: &HirStmt) -> Result<(), LowerError> {
        match stmt {
            HirStmt::Let { pat, ty, value } => {
                let hir_local = match self.hir_pattern(*pat)? {
                    smelt_hir::Pattern::Binding(hir_local) => *hir_local,
                    smelt_hir::Pattern::Tuple(_) => {
                        let Some(value_expr) = value else {
                            return Err(self.error("a destructuring let needs a value", None));
                        };
                        let span = self.block()?.span;
                        let source = self.push_temp(*ty, span);
                        let lowered = self.lower_expr(*value_expr)?;
                        self.block_mut()?.statements.push(Statement::Assign {
                            dest: source,
                            value: Rvalue::Use(lowered),
                        });
                        return self.bind_tuple_pattern(*pat, source, *ty, self.in_loop());
                    }
                };
                let Some(dest) = self.locals.get(&hir_local).copied() else {
                    return Err(self.error("let pattern references an unknown local", None));
                };
                // An uninitialized `let` binding holds `undefined` in JS, not
                // `null`. When the type is erased to `SmeltUnknown` this distinction
                // is observable: code that later guards the binding with
                // `x !== undefined` (e.g. `truncate`'s regex-separator loop) must
                // see the `Undefined` tag, not `Null`. Typed targets coerce both
                // constants to the same `default_value`, so this only changes the
                // erased case, where `Undefined` is the JS-correct sentinel.
                // A binding declared in its temporal dead zone at its block's
                // entry (`Body::unassigned_lets`) starts a new, unassigned
                // binding; its declaration later assigns it, and a closure read
                // before that is checked (`passes::unbound_bindings`).
                if value.is_none() && self.hir_body_declares_unassigned(hir_local) {
                    return self.start_binding(hir_local, dest, self.in_loop());
                }
                let lowered_value = match value {
                    Some(expr) => {
                        let lowered = self.lower_expr(*expr)?;
                        let info = self.hir_expr(*expr)?;
                        let (from, span) = (info.ty, info.span);
                        self.erased_conversion_in_try(lowered, from, *ty, span)?
                    }
                    None => Operand::Const(Constant::Undefined),
                };
                self.start_binding(hir_local, dest, self.in_loop())?;
                self.block_mut()?.statements.push(Statement::Assign {
                    dest,
                    value: Rvalue::Use(lowered_value),
                });
                Ok(())
            }
            HirStmt::Assign { target, value } => self.lower_assign(*target, *value),
            HirStmt::Expr(expr) => self.lower_discarded(*expr),
            HirStmt::Return(Some(expr)) => {
                let returned = self.lower_expr(*expr)?;
                let info = self.hir_expr(*expr)?;
                let (from, return_span) = (info.ty, info.span);
                // `return x` in a generator completes it with `x`.
                let to = match self.krate.types.get(self.function.return_ty) {
                    Some(smelt_hir::Type::Generator { return_ty, .. })
                        if self.function.is_generator =>
                    {
                        *return_ty
                    }
                    _ => self.function.return_ty,
                };
                let lowered_operand =
                    self.erased_conversion_in_try(returned, from, to, return_span)?;
                // A finalizer runs *after* the return expression is evaluated but
                // *before* the value leaves the function, so it may reassign the
                // very binding the operand names — `try { return x } finally { x = 2 }`
                // must still answer the original `x`. Copy such a value into a temp
                // at the expression's own type first. Constants and compiler temps
                // need no copy (no source statement can name them), which keeps the
                // MIR of every function without this shape unchanged.
                if self.has_pending_finally()
                    && !self.operand_is_finalizer_stable(&lowered_operand)?
                {
                    let expr_info = self.hir_expr(*expr)?;
                    let (ty, span) = (expr_info.ty, expr_info.span);
                    let frozen = self.push_temp(ty, span);
                    self.block_mut()?.statements.push(Statement::Assign {
                        dest: frozen,
                        value: Rvalue::Use(lowered_operand),
                    });
                    return self.lower_return(Operand::Move(Place::Local(frozen)), Some(from));
                }
                self.lower_return(lowered_operand, Some(from))
            }
            HirStmt::Return(None) => {
                let lowered_operand = self.valueless_return_operand()?;
                self.lower_return(lowered_operand, None)
            }
            HirStmt::If {
                cond,
                then_block,
                else_block,
            } => self.lower_if(*cond, *then_block, *else_block),
            HirStmt::Match {
                scrutinee,
                arms,
                default,
            } => self.lower_match(*scrutinee, arms, *default),
            HirStmt::While { cond, body } => self.lower_while(*cond, *body),
            HirStmt::WhileUpdate {
                cond,
                body,
                update_target,
                update_value,
            } => self.lower_while_update(*cond, *body, *update_target, *update_value),
            HirStmt::WhileUpdateBlock { cond, body, update } => {
                self.lower_while_update_block(*cond, *body, *update)
            }
            HirStmt::For {
                pat,
                iter,
                body,
                walk,
            } => self.lower_for(*pat, *iter, *body, *walk),
            HirStmt::Throw(expr) => {
                let lowered_operand = self.lower_expr(*expr)?;
                self.lower_throw(lowered_operand)
            }
            HirStmt::TryCatch {
                body,
                catch_binding,
                catch_body,
                finally_body,
            } => self.lower_try_catch(*body, *catch_binding, *catch_body, *finally_body),
            HirStmt::Managed {
                body,
                caught,
                catch_body,
                leave_body,
            } => self.lower_managed(*body, *caught, *catch_body, *leave_body),
            HirStmt::Break => self.lower_loop_exit(LoopExit::Break),
            HirStmt::Continue => self.lower_loop_exit(LoopExit::Continue),
            HirStmt::BreakLabel(label) => self.lower_label_exit(LoopExit::Break, *label),
            HirStmt::ContinueLabel(label) => self.lower_label_exit(LoopExit::Continue, *label),
            HirStmt::LabelStart { .. } | HirStmt::LabelEnd(_) => {
                Err(self.error("a label marker outside its block's statement run", None))
            }
        }
    }

    /// Lowers `target = value`.
    ///
    /// JavaScript evaluates the object and the key of the target before the
    /// value, Python after it, except in an augmented assignment, which has read
    /// the target already (`operand_order`).
    fn lower_assign(&mut self, target: ExprId, value: ExprId) -> Result<(), LowerError> {
        let target_span = self.hir_expr(target)?.span;
        let early_value = if self.source_language(target_span) == smelt_hir::Language::Python
            && !super::operand_order::is_augmented(self.body, target, value)
        {
            Some(self.lower_assigned_value(target, value)?)
        } else {
            None
        };
        // Inside a `try`, a store through a SETTER is a call that can
        // throw, and the throw has to reach the handler, as a getter
        // read's does (`lower_expr`'s `Field` arm): a place write
        // gave the `try` no throwing call, so its handler was dropped.
        if self.current_exception_handler().is_some()
            && let ExprKind::Field { receiver, field } = self.hir_expr(target)?.kind.clone()
            && let Some((setter, returned)) = self.setter_function_of_field(receiver, field)
        {
            let receiver_operand = self.lower_expr(receiver)?;
            let lowered_value = match early_value {
                Some(lowered) => lowered,
                None => self.lower_assigned_value(target, value)?,
            };
            let span = self.hir_expr(value)?.span;
            let dest = self.push_temp(returned, span);
            let next = self.function.push_block(span);
            self.terminate(Terminator::Call {
                callee: Callee::Static(setter, smelt_hir::TypeArguments::SYNTHESIZED_USE),
                args: vec![receiver_operand, lowered_value],
                dest,
                target: next,
                unwind: self.current_exception_handler(),
            })?;
            self.switch_to(next);
            return Ok(());
        }
        if self.lower_bound_setter(target, value, early_value.as_ref())? {
            return Ok(());
        }
        if early_value.is_none() && self.lower_late_checked_assign(target, value)? {
            return Ok(());
        }
        let (written, writebacks) = self.lower_place(target)?;
        // The store itself says that the function is the property's getter or
        // setter, not a value written to it.
        let stored = if let ExprKind::AccessorFunction {
            half,
            slot,
            function,
        } = self.hir_expr(value)?.kind
        {
            Rvalue::AccessorFunction {
                half,
                slot,
                function: self.lower_expr(function)?,
            }
        } else {
            Rvalue::Use(match early_value {
                Some(lowered) => lowered,
                None => self.lower_assigned_value(target, value)?,
            })
        };
        let place = self.checked_list_store(written, target_span)?;
        let after = self.store_by_accessor(&place, &stored, target_span)?;
        if !self.store_keyed_entry(&place, &stored, target_span)? {
            self.block_mut()?.statements.push(Statement::AssignPlace {
                place: place.clone(),
                value: stored,
            });
        }
        if let Some(after) = after {
            self.terminate(Terminator::Goto(after))?;
            self.switch_to(after);
        }
        // A projected receiver (`a.b[i] = v`) was copied into a
        // temporary to root the place; commit it back or the write is
        // lost for every value representation. See `PlaceWritebacks`.
        self.commit_assignment(&place, writebacks)
    }

    /// The `place` a store writes, checked first when it is an item of a Python
    /// list: Python stores to no item that is not there, where JavaScript makes
    /// the array longer. The value was evaluated before, as Python does.
    pub(super) fn checked_list_store(
        &mut self,
        place: Place,
        span: Span,
    ) -> Result<Place, LowerError> {
        let Place::Index { base, index, .. } = &place else {
            return Ok(place);
        };
        let base_ty = self.mir_local(*base)?.ty;
        if self.source_language(span) != smelt_hir::Language::Python
            || !matches!(
                self.krate.types.get(base_ty),
                Some(smelt_hir::Type::List(_))
            )
        {
            return Ok(place);
        }
        let position = self.finish_fallible_op(
            self.loop_usize_ty,
            span,
            Rvalue::PyListStoreAt {
                list: Operand::Copy(Place::Local(*base)),
                index: (**index).clone(),
            },
        )?;
        Ok(Place::Index {
            base: *base,
            index: Box::new(position),
            negative: NegativeIndex::OutOfRange,
            bounds: crate::IndexBounds::ProvenInBounds,
        })
    }

    /// Lower a store to a property of a type parameter's bound: a call of its setter,
    /// which each class may define again. Answers whether `target` is one; `early`
    /// is the value where it was evaluated already.
    fn lower_bound_setter(
        &mut self,
        target: ExprId,
        value: ExprId,
        early: Option<&Operand>,
    ) -> Result<bool, LowerError> {
        let ExprKind::Field { receiver, field } = self.hir_expr(target)?.kind else {
            return Ok(false);
        };
        let Some(bound) = self.type_param_bound(self.hir_expr(receiver)?.ty) else {
            return Ok(false);
        };
        let Some((method, returned)) = self
            .setter_of_class(bound, field)
            .map(|(_, setter)| (setter.name, setter.return_ty))
        else {
            return Ok(false);
        };
        let receiver_operand = self.lower_expr(receiver)?;
        let given = match early {
            Some(lowered) => lowered.clone(),
            None => self.lower_assigned_value(target, value)?,
        };
        let span = self.hir_expr(value)?.span;
        let store = Rvalue::BoundMethod {
            receiver: receiver_operand,
            bound,
            method,
            type_args: smelt_hir::TypeArguments::SYNTHESIZED_USE,
            args: vec![given],
        };
        self.place_source_call_op(returned, span, store)?;
        Ok(true)
    }

    /// Whether an inlined `finally` clause can be trusted not to change `operand`.
    ///
    /// Constants are immutable and a compiler temporary has no source-level name,
    /// so no statement inside a finalizer can assign to either. A parameter or a
    /// user binding can be reassigned, and so can any field/index projection off
    /// one, so those must be copied before the finalizer runs.
    fn operand_is_finalizer_stable(&self, operand: &Operand) -> Result<bool, LowerError> {
        match operand {
            Operand::Const(_) => Ok(true),
            Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) => {
                Ok(matches!(self.mir_local(*local)?.kind, LocalKind::Temp))
            }
            Operand::Copy(_) | Operand::Move(_) => Ok(false),
        }
    }

    /// Terminates the cursor's block with a throw of `value`: into the
    /// innermost enclosing handler when a `try` encloses the cursor, out of the
    /// function otherwise.
    fn lower_throw(&mut self, value: Operand) -> Result<(), LowerError> {
        match self.current_exception_handler() {
            Some(handler) => {
                if let Some(exception_local) = handler.exception_local {
                    self.block_mut()?.statements.push(Statement::Assign {
                        dest: exception_local,
                        value: Rvalue::Use(value),
                    });
                }
                self.terminate(Terminator::Goto(handler.catch_block))
            }
            None => self.terminate(Terminator::Throw(value)),
        }
    }

    /// Lowers try/catch/finally into explicit catch and cleanup blocks.
    ///
    /// The `try` body and the `catch` body are each lowered inside their own
    /// [`ControlScope::Protected`] region (pushed with [`Self::with_scope`]), so
    /// a throw inside either finds its handler and an early exit finds the
    /// `finally` clause through the one scope stack. The `finally` clause's
    /// exceptional-exit protocol is owned by [`FinallyPlan`].
    pub(super) fn lower_try_catch(
        &mut self,
        body_hir: smelt_hir::BlockId,
        catch_binding: Option<HirLocalId>,
        catch_body_hir: Option<smelt_hir::BlockId>,
        finally_body_hir: Option<smelt_hir::BlockId>,
    ) -> Result<(), LowerError> {
        let try_span = self.hir_block(body_hir)?.span;
        let try_block = self.function.push_block(try_span);
        let after = self.function.push_block(self.block()?.span);
        let finally_mir_block = finally_body_hir
            .map(|block| {
                let span = self.hir_block(block)?.span;
                Ok((block, self.function.push_block(span)))
            })
            .transpose()?;
        let normal_exit = finally_mir_block.map_or(after, |(_, block)| block);
        let catch_mir_block = catch_body_hir
            .map(|block| {
                let span = self.hir_block(block)?.span;
                Ok(self.function.push_block(span))
            })
            .transpose()?;
        let finally = finally_mir_block
            .map(|(hir, block)| FinallyPlan::new(self, hir, block, after, try_span))
            .transpose()?;
        if let Some(plan) = &finally {
            plan.arm(self)?;
        }
        if let Some(caught) = catch_binding
            && let Some(dest) = self.locals.get(&caught).copied()
        {
            self.start_binding(caught, dest, self.in_loop())?;
        }
        self.terminate(Terminator::Goto(try_block))?;

        let clause = finally.as_ref().map(FinallyPlan::clause);
        let catch_handler = catch_mir_block
            .map(|catch_block| {
                let exception_local = catch_binding
                    .map(|local| {
                        self.locals.get(&local).copied().ok_or_else(|| {
                            self.error("catch binding references an unknown local", None)
                        })
                    })
                    .transpose()?;
                Ok(ExceptionHandler {
                    catch_block,
                    exception_local,
                })
            })
            .transpose()?;
        let rethrow_handler = finally.as_ref().map(FinallyPlan::handler);

        // The `try` body: a throw goes to the `catch`, or — without one —
        // straight to the `finally`'s exceptional exit.
        self.switch_to(try_block);
        self.with_scope(
            ControlScope::Protected(Protected {
                handler: catch_handler.or(rethrow_handler),
                finally: clause,
            }),
            |this| {
                this.lower_block_stmts(body_hir)?;
                this.terminate_if_open(Terminator::Goto(normal_exit))
            },
        )?;

        // The `catch` body: still guarded by the `finally`, whose exceptional
        // exit now receives a throw out of the handler itself.
        if let (Some(catch_hir), Some(catch_block)) = (catch_body_hir, catch_mir_block) {
            self.switch_to(catch_block);
            self.with_scope(
                ControlScope::Protected(Protected {
                    handler: rethrow_handler,
                    finally: clause,
                }),
                |this| {
                    this.lower_block_stmts(catch_hir)?;
                    this.terminate_if_open(Terminator::Goto(normal_exit))
                },
            )?;
        }

        // The clause itself is lowered after both regions are popped, so an
        // exit written *inside* it resumes at the next enclosing clause instead
        // of re-entering this one.
        if let Some(plan) = &finally {
            plan.lower_exceptional_entry(self)?;
            plan.lower_clause(self)?;
        }

        self.switch_to(after);
        Ok(())
    }

    /// Lowers the block of a Python `with` or of a `for...of` that closes its
    /// iterator.
    ///
    /// The block is one [`ControlScope::Protected`] region: a throw in it goes
    /// to `catch_body`, and every other way out runs `leave_body`, which an
    /// early exit finds as it finds a `finally` clause. Neither of the two is
    /// in the region, so what either throws goes to the enclosing handler.
    fn lower_managed(
        &mut self,
        body_hir: smelt_hir::BlockId,
        caught: HirLocalId,
        catch_hir: smelt_hir::BlockId,
        leave_hir: smelt_hir::BlockId,
    ) -> Result<(), LowerError> {
        let guarded = self.function.push_block(self.hir_block(body_hir)?.span);
        let after = self.function.push_block(self.block()?.span);
        let leave_block = self.function.push_block(self.hir_block(leave_hir)?.span);
        let catch_block = self.function.push_block(self.hir_block(catch_hir)?.span);
        let exception = self
            .locals
            .get(&caught)
            .copied()
            .ok_or_else(|| self.error("a `with` block binds an unknown local", None))?;
        self.start_binding(caught, exception, self.in_loop())?;
        self.terminate(Terminator::Goto(guarded))?;
        self.switch_to(guarded);
        let region = Protected {
            handler: Some(ExceptionHandler {
                catch_block,
                exception_local: Some(exception),
            }),
            finally: Some(FinallyClause {
                hir: leave_hir,
                cleanup: GeneratorCleanup {
                    block: leave_block,
                    after,
                },
            }),
        };
        self.with_scope(ControlScope::Protected(region), |this| {
            this.lower_block_stmts(body_hir)?;
            this.terminate_if_open(Terminator::Goto(leave_block))
        })?;
        for (hir, block) in [(catch_hir, catch_block), (leave_hir, leave_block)] {
            self.switch_to(block);
            self.lower_block_stmts(hir)?;
            self.terminate_if_open(Terminator::Goto(after))?;
        }
        self.switch_to(after);
        Ok(())
    }

    /// Lowers an expression for its effects alone.
    ///
    /// A conditional is then the `if` a statement would spell
    /// (`signal?.addEventListener(..);` runs the call where the receiver is
    /// present): its arms join no value, so none is converted to their common
    /// type or stored.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "two kinds have a statement form; every other expression is lowered as a value"
    )]
    fn lower_discarded(&mut self, expr: ExprId) -> Result<(), LowerError> {
        if self.exprs.contains_key(&expr) {
            return Ok(());
        }
        let info = self.hir_expr(expr)?.clone();
        let span = info.span;
        match info.kind {
            ExprKind::PyCallBinding {
                step: smelt_hir::PyCallStep::Describe { .. },
                ..
            } if !self.descriptions_are_read => Ok(()),
            ExprKind::Block(block) => {
                let tail = self.hir_block(block)?.tail;
                self.lower_block_stmts(block)?;
                tail.map_or(Ok(()), |value| self.lower_discarded(value))
            }
            ExprKind::Conditional {
                cond,
                then_expr,
                else_expr,
            } => {
                let cond_operand = self.lower_expr(cond)?;
                let then_block = self.function.push_block(span);
                let else_block = self.function.push_block(span);
                self.terminate(Terminator::Switch {
                    cond: cond_operand,
                    then_block,
                    else_block,
                })?;
                self.switch_to(then_block);
                self.lower_discarded(then_expr)?;
                if matches!(self.hir_expr(else_expr)?.kind, ExprKind::Literal(_)) {
                    self.terminate_if_open(Terminator::Goto(else_block))?;
                    self.switch_to(else_block);
                    return Ok(());
                }
                let then_tail = self.current_block;
                self.switch_to(else_block);
                self.lower_discarded(else_expr)?;
                let else_tail = self.current_block;
                // After both arms' own blocks, as the value form does.
                let join = self.function.push_block(span);
                for arm in [then_tail, else_tail] {
                    self.switch_to(arm);
                    self.terminate_if_open(Terminator::Goto(join))?;
                }
                self.switch_to(join);
                Ok(())
            }
            _ => self.lower_expr(expr).map(|_| ()),
        }
    }

    /// Lowers an if statement to MIR with switch terminator.
    pub(super) fn lower_if(
        &mut self,
        cond: ExprId,
        then_hir: smelt_hir::BlockId,
        else_hir: Option<smelt_hir::BlockId>,
    ) -> Result<(), LowerError> {
        let lowered_cond = self.lower_expr(cond)?;
        let then_span = self.hir_block(then_hir)?.span;
        let else_span = if let Some(block) = else_hir {
            self.hir_block(block)?.span
        } else {
            self.block()?.span
        };
        let then_mir = self.function.push_block(then_span);
        let else_mir = self.function.push_block(else_span);
        self.terminate(Terminator::Switch {
            cond: lowered_cond,
            then_block: then_mir,
            else_block: else_mir,
        })?;

        self.switch_to(then_mir);
        self.lower_block_stmts(then_hir)?;

        if let Some(else_block_hir) = else_hir {
            let join = self.function.push_block(self.block()?.span);
            self.terminate_if_open(Terminator::Goto(join))?;

            self.switch_to(else_mir);
            self.lower_block_stmts(else_block_hir)?;
            self.terminate_if_open(Terminator::Goto(join))?;
            self.switch_to(join);
        } else {
            self.terminate_if_open(Terminator::Goto(else_mir))?;
            self.switch_to(else_mir);
        }

        Ok(())
    }

    /// Lowers a loop body at the cursor with the loop's `break`/`continue`
    /// targets in scope, then falls through to `fallthrough` (the header or
    /// latch) unless the body already left.
    fn lower_loop_body(
        &mut self,
        body_hir: smelt_hir::BlockId,
        mut targets: LoopTargets,
        fallthrough: BlockId,
    ) -> Result<(), LowerError> {
        targets.label = self.pending_loop_label.take();
        self.with_scope(ControlScope::Loop(targets), |this| {
            this.lower_block_stmts(body_hir)?;
            this.terminate_if_open(Terminator::Goto(fallthrough))
        })
    }

    /// Lowers a while loop to MIR with switch terminator.
    pub(super) fn lower_while(
        &mut self,
        cond: ExprId,
        body_hir: smelt_hir::BlockId,
    ) -> Result<(), LowerError> {
        let preheader_span = self.block()?.span;
        let header = self.function.push_block(preheader_span);
        self.terminate(Terminator::Goto(header))?;
        self.switch_to(header);
        let body_span = self.hir_block(body_hir)?.span;
        let body_mir = self.function.push_block(body_span);
        let after = self.function.push_block(preheader_span);
        let lowered_cond = self.lower_expr(cond)?;
        self.terminate(Terminator::Switch {
            cond: lowered_cond,
            then_block: body_mir,
            else_block: after,
        })?;

        self.switch_to(body_mir);
        self.lower_loop_body(
            body_hir,
            LoopTargets {
                break_target: after,
                continue_target: header,
                label: None,
            },
            header,
        )?;
        self.switch_to(after);
        Ok(())
    }

    /// Lowers a while loop whose next-condition update must run on `continue`.
    pub(super) fn lower_while_update(
        &mut self,
        cond: ExprId,
        body_hir: smelt_hir::BlockId,
        update_target: ExprId,
        update_value: ExprId,
    ) -> Result<(), LowerError> {
        let preheader_span = self.block()?.span;
        let header = self.function.push_block(preheader_span);
        self.terminate(Terminator::Goto(header))?;
        self.switch_to(header);
        let body_span = self.hir_block(body_hir)?.span;
        let body_mir = self.function.push_block(body_span);
        let latch = self.function.push_block(body_span);
        let after = self.function.push_block(preheader_span);
        let lowered_cond = self.lower_expr(cond)?;
        self.terminate(Terminator::Switch {
            cond: lowered_cond,
            then_block: body_mir,
            else_block: after,
        })?;

        self.switch_to(body_mir);
        self.lower_loop_body(
            body_hir,
            LoopTargets {
                break_target: after,
                continue_target: latch,
                label: None,
            },
            latch,
        )?;

        self.switch_to(latch);
        let (place, writebacks) = self.lower_place(update_target)?;
        let value = self.lower_expr(update_value)?;
        self.block_mut()?.statements.push(Statement::AssignPlace {
            place: place.clone(),
            value: Rvalue::Use(value),
        });
        self.commit_assignment(&place, writebacks)?;
        self.terminate_if_open(Terminator::Goto(header))?;
        self.switch_to(after);
        Ok(())
    }

    /// Lowers a C-style `for` desugaring (while loop with an update *block*).
    ///
    /// The update block is lowered into a dedicated latch block that is the
    /// `continue` target, so a `continue` inside the body runs the update before
    /// re-testing the condition. This is the general fix for C-style `for`
    /// loops: appending the update to the body would let `continue` skip it and
    /// spin forever. A `break` in the update leaves the loop: it is how the test
    /// of a `do`/`while`, which runs in the same place, ends it. Mirrors [`Self::lower_for`]'s `update_block` wiring, but the
    /// latch runs an arbitrary HIR block instead of a fixed index increment.
    pub(super) fn lower_while_update_block(
        &mut self,
        cond: ExprId,
        body_hir: smelt_hir::BlockId,
        update_hir: smelt_hir::BlockId,
    ) -> Result<(), LowerError> {
        let preheader_span = self.block()?.span;
        let header = self.function.push_block(preheader_span);
        self.terminate(Terminator::Goto(header))?;
        self.switch_to(header);
        let body_span = self.hir_block(body_hir)?.span;
        let body_mir = self.function.push_block(body_span);
        let latch = self.function.push_block(body_span);
        let after = self.function.push_block(preheader_span);
        let lowered_cond = self.lower_expr(cond)?;
        self.terminate(Terminator::Switch {
            cond: lowered_cond,
            then_block: body_mir,
            else_block: after,
        })?;

        self.switch_to(body_mir);
        let targets = LoopTargets {
            break_target: after,
            continue_target: latch,
            label: None,
        };
        self.lower_loop_body(body_hir, targets, latch)?;

        self.switch_to(latch);
        self.with_scope(ControlScope::Loop(targets), |this| {
            this.lower_block_stmts(update_hir)
        })?;
        self.terminate_if_open(Terminator::Goto(header))?;
        self.switch_to(after);
        Ok(())
    }

    /// Whether the `for` loop over `pat` and `body` writes the stored local
    /// `local`, whose value it then has to hold (see `volatile_locals`).
    fn loop_writes(
        &self,
        pat: smelt_hir::PatternId,
        body: smelt_hir::BlockId,
        local: LocalId,
    ) -> bool {
        super::volatile_locals::written_by_loop(self.body, pat, body)
            .iter()
            .any(|written| self.locals.get(written) == Some(&local))
    }

    /// Where each item of a `for` loop goes.
    ///
    /// A destructuring target (`for k, v in pairs`) binds each item to a
    /// temporary and splits it into the pattern's locals at the top of the
    /// body; see `bind_tuple_pattern`.
    fn loop_item(
        &mut self,
        pat: smelt_hir::PatternId,
        item_ty: Option<TypeId>,
        span: Span,
    ) -> Result<LoopItem, LowerError> {
        match self.hir_pattern(pat)? {
            smelt_hir::Pattern::Binding(hir_local) => {
                let local =
                    self.locals.get(hir_local).copied().ok_or_else(|| {
                        self.error("for pattern references an unknown local", None)
                    })?;
                Ok(LoopItem {
                    local,
                    splits: None,
                })
            }
            smelt_hir::Pattern::Tuple(_) => {
                let Some(tuple_ty) = item_ty else {
                    return Err(self.error(
                        "a destructuring for target needs a list or set iterable",
                        Some(span),
                    ));
                };
                Ok(LoopItem {
                    local: self.push_temp(tuple_ty, span),
                    splits: Some(tuple_ty),
                })
            }
        }
    }

    /// The local a `for` loop reads its iterable through.
    ///
    /// The loop reads its iterable by place, so the iterable needs a base
    /// it can name. A source `for (const x of a.b)` — or of a call result,
    /// or of `m[k]` — hands back a projection or a value, not a local, and
    /// demanding a local here rejected the program outright
    /// (`for (const child of node.#patterns)` in Hono's trie router). A
    /// hand-written Rust loop over `a.b` binds it first, and so does this:
    /// JavaScript evaluates the iterable expression exactly once and then
    /// iterates that value, so one temporary is both what the semantics ask
    /// for and what the emitter needs. An operand that is a local already
    /// serves as it is, unless the loop writes that local.
    fn iterated_local(
        &mut self,
        pat: smelt_hir::PatternId,
        body: smelt_hir::BlockId,
        iterable: ExprId,
    ) -> Result<LocalId, LowerError> {
        let evaluated = self.lower_expr(iterable)?;
        let read = self.hir_expr(iterable)?;
        let (ty, span) = (read.ty, read.span);
        let operand = match evaluated.local() {
            Some(local) if self.loop_writes(pat, body, local) => {
                let held_ty = self.mir_local(local)?.ty;
                self.assign_temp(held_ty, span, Rvalue::Use(evaluated))?
            }
            _ => evaluated,
        };
        self.materialize_operand_local(operand, ty, span)
    }

    /// Lowers a `for` loop over a `Map`, `Set` or `dict` as a walk over the
    /// positions of the live collection:
    ///
    /// ```text
    /// at = next(collection)
    /// while at < end(collection) { item = collection[at]; <body>; at = next(collection, at) }
    /// ```
    ///
    /// There is no iterator object and no copy of the entries. Entries added
    /// while the loop runs are reached, and deleted ones are not. A `checked`
    /// walk advances with `CheckedCollectionNext`; the pass
    /// `passes::walk_checks` drops the check, and walks the storage itself, where
    /// the loop cannot write the collection.
    fn lower_collection_walk(
        &mut self,
        pat: smelt_hir::PatternId,
        iter: ExprId,
        walk: &CollectionWalk,
        body_hir: smelt_hir::BlockId,
    ) -> Result<(), LowerError> {
        let iter_expr = self.hir_expr(iter)?;
        let span = iter_expr.span;
        let item_ty = match self.krate.types.get(iter_expr.ty) {
            Some(smelt_hir::Type::Generator { yield_ty, .. }) => Some(*yield_ty),
            _ => None,
        };
        let target = self.loop_item(pat, item_ty, span)?;
        let source = self.iterated_local(pat, body_hir, walk.collection)?;
        let collection = || Operand::Copy(Place::Local(source));
        let set = walk.set;
        let position_ty = self.loop_usize_ty;
        // What a checked walk compares against: the size the collection has
        // now, and how many entries the loop has visited.
        let counts = if walk.checked {
            let size = self.push_temp(position_ty, span);
            let seen = self.push_temp(position_ty, span);
            self.block_mut()?.statements.extend([
                Statement::Assign {
                    dest: size,
                    value: Rvalue::Len {
                        operand: collection(),
                    },
                },
                Statement::Assign {
                    dest: seen,
                    value: Rvalue::Use(Operand::Const(Constant::Int(0))),
                },
            ]);
            Some((size, seen))
        } else {
            None
        };
        let at = self.push_temp(position_ty, span);
        self.block_mut()?.statements.push(Statement::Assign {
            dest: at,
            value: Rvalue::CollectionNext {
                set,
                collection: collection(),
                after: None,
                unwritten: false,
            },
        });

        let header = self.function.push_block(self.block()?.span);
        self.terminate(Terminator::Goto(header))?;
        self.switch_to(header);
        let cond = self.assign_temp(
            self.loop_bool_ty,
            span,
            Rvalue::WalkGoesOn {
                position: Operand::Copy(Place::Local(at)),
            },
        )?;
        let body_mir = self.function.push_block(self.hir_block(body_hir)?.span);
        let latch = self.function.push_block(self.block()?.span);
        let after = self.function.push_block(self.block()?.span);
        self.terminate(Terminator::Switch {
            cond,
            then_block: body_mir,
            else_block: after,
        })?;

        self.switch_to(body_mir);
        let item = Rvalue::CollectionAt {
            op: walk.op,
            set,
            collection: collection(),
            index: Operand::Copy(Place::Local(at)),
            unwritten: false,
        };
        if let smelt_hir::Pattern::Binding(hir_local) = self.hir_pattern(pat)? {
            self.start_binding(*hir_local, target.local, true)?;
        }
        // A target annotated with a wider type (`const x: unknown of set`)
        // takes the item through a conversion of its own.
        let target_ty = self.mir_local(target.local)?.ty;
        let value = match item_ty.map(|ty| self.krate.types.stored(ty)) {
            Some(read_ty) if read_ty != target_ty => {
                Rvalue::Use(self.assign_temp(read_ty, span, item)?)
            }
            _ => item,
        };
        self.block_mut()?.statements.push(Statement::Assign {
            dest: target.local,
            value,
        });
        if let Some(pattern_ty) = target.splits {
            self.bind_tuple_pattern(pat, target.local, pattern_ty, true)?;
        }
        self.lower_loop_body(
            body_hir,
            LoopTargets {
                break_target: after,
                continue_target: latch,
                label: None,
            },
            latch,
        )?;

        self.switch_to(latch);
        let position = Operand::Copy(Place::Local(at));
        if let Some((size, seen)) = counts {
            self.block_mut()?.statements.push(Statement::AssignPlace {
                place: Place::Local(seen),
                value: Rvalue::Binary {
                    op: smelt_hir::BinOp::Add,
                    lhs: Operand::Copy(Place::Local(seen)),
                    rhs: Operand::Const(Constant::Int(1)),
                },
            });
            let next = self.push_temp(position_ty, span);
            let advanced = self.function.push_block(self.block()?.span);
            self.terminate(Terminator::Call {
                callee: Callee::Op(
                    Box::new(Rvalue::CheckedCollectionNext {
                        set,
                        collection: collection(),
                        after: position,
                        size: Operand::Copy(Place::Local(size)),
                        seen: Operand::Copy(Place::Local(seen)),
                    }),
                    None,
                ),
                args: Vec::new(),
                dest: next,
                target: advanced,
                unwind: self.current_exception_handler(),
            })?;
            self.switch_to(advanced);
            self.block_mut()?.statements.push(Statement::AssignPlace {
                place: Place::Local(at),
                value: Rvalue::Use(Operand::Copy(Place::Local(next))),
            });
        } else {
            self.block_mut()?.statements.push(Statement::AssignPlace {
                place: Place::Local(at),
                value: Rvalue::CollectionNext {
                    set,
                    collection: collection(),
                    after: Some(position),
                    unwritten: false,
                },
            });
        }
        self.terminate(Terminator::Goto(header))?;
        self.switch_to(after);
        Ok(())
    }

    /// Lowers a for loop to MIR with index-based iteration.
    pub(super) fn lower_for(
        &mut self,
        pat: smelt_hir::PatternId,
        iter: ExprId,
        body_hir: smelt_hir::BlockId,
        walk: smelt_hir::ListWalk,
    ) -> Result<(), LowerError> {
        let iter_expr = self.hir_expr(iter)?;
        let iter_span = iter_expr.span;
        let iter_ty = iter_expr.ty;
        if let ExprKind::CollectionIterator {
            op,
            set,
            checked,
            collection,
        } = iter_expr.kind
        {
            let collection_walk = CollectionWalk {
                op,
                set,
                checked,
                collection,
            };
            return self.lower_collection_walk(pat, iter, &collection_walk, body_hir);
        }
        // The parts of a pair bind straight from the lists they are read in.
        let bound_item = if self.pairs_lists(iter)? {
            None
        } else {
            let item_ty = match self.krate.types.get(iter_ty) {
                Some(smelt_hir::Type::List(item) | smelt_hir::Type::Set(item)) => Some(*item),
                // A tuple whose elements all have one type (`[[k, v], [k, v]]`
                // as a fixed tuple) destructures each element as that type.
                Some(smelt_hir::Type::Tuple(items)) => items
                    .first()
                    .filter(|first| items.iter().all(|item| item == *first))
                    .copied(),
                _ => None,
            };
            Some(self.loop_item(pat, item_ty, iter_span)?)
        };
        let enumerated = self.enumerated_object(iter, pat, body_hir)?;
        // `enumerate(xs)` and `zip(xs, ys)` read their lists as the loop goes on.
        let source = self.loop_source(iter, pat, body_hir)?;
        // The characters of a Python `str` are walked by byte offset.
        if let (LoopSource::List { local: text, ty }, Some(character)) = (&source, &bound_item)
            && self.krate.types.get(*ty) == Some(&smelt_hir::Type::PyStr)
        {
            return self.lower_text_walk(*text, character.local, body_hir, iter_span);
        }
        // The counter is synthesized here and read only as the iterable's
        // index and against its length, so its type is unobservable to the
        // program. A Python body counts in `usize` (0, +1, `.len()`): a
        // hand-written Rust loop's index, never a float. A TypeScript body
        // keeps its `number` counter, which `opt::IntegerRange` retypes to
        // `usize` where it proves the JavaScript semantics unchanged.
        let (counter_ty, zero, step) =
            if self.source_language(iter_span) == smelt_hir::Language::Python {
                (self.loop_usize_ty, Constant::Int(0), Constant::Int(1))
            } else {
                (
                    self.loop_index_ty,
                    Constant::Float(0.0),
                    Constant::Float(1.0),
                )
            };
        // A range keeps its own place, so only a list needs the position.
        let lists = source.lists();
        let position = if lists.is_empty() {
            None
        } else {
            let start = Rvalue::Use(Operand::Const(zero));
            let counter = self.push_temp(counter_ty, iter_span);
            self.block_mut()?.statements.push(Statement::Assign {
                dest: counter,
                value: start,
            });
            Some(LoopCounter { counter, step })
        };

        let header = self.function.push_block(self.block()?.span);
        self.terminate(Terminator::Goto(header))?;
        self.switch_to(header);
        self.block_mut()?.method_walk = walk == smelt_hir::ListWalk::Method;
        let bool_ty = self.loop_bool_ty;
        let header_span = self.block()?.span;
        let mut left = Vec::new();
        let counter = position.as_ref().map(|at| at.counter);
        let counters = position
            .map(|at| (at.counter, at.step))
            .into_iter()
            .chain(source.counters())
            .collect();
        for list in lists {
            let len = self.push_temp(counter_ty, header_span);
            self.block_mut()?.statements.push(Statement::Assign {
                dest: len,
                value: Rvalue::Len {
                    operand: Operand::Copy(Place::Local(list)),
                },
            });
            let below = Rvalue::Binary {
                op: smelt_hir::BinOp::Lt,
                lhs: Operand::Copy(Place::Local(self.list_position(counter)?)),
                rhs: Operand::Copy(Place::Local(len)),
            };
            left.push(self.assign_temp(bool_ty, header_span, below)?);
        }
        for range in source.ranges() {
            let more = Rvalue::PyCollectionOp {
                method: smelt_hir::PyCollectionMethod::RangeHasNext,
                receiver: Operand::Copy(Place::Local(range)),
                args: Vec::new(),
            };
            left.push(self.assign_temp(bool_ty, header_span, more)?);
        }
        let mut within = None;
        for one in left {
            within = Some(match within {
                None => one,
                Some(others) => {
                    let both = Rvalue::Binary {
                        op: smelt_hir::BinOp::And,
                        lhs: others,
                        rhs: one,
                    };
                    self.assign_temp(bool_ty, header_span, both)?
                }
            });
        }
        let cond = within.ok_or_else(|| self.error("internal: a loop walks no sequence", None))?;
        let body_mir = self.function.push_block(self.hir_block(body_hir)?.span);
        let update_block = self.function.push_block(self.block()?.span);
        let after = self.function.push_block(self.block()?.span);
        self.terminate(Terminator::Switch {
            cond,
            then_block: body_mir,
            else_block: after,
        })?;

        let targets = LoopTargets {
            break_target: after,
            continue_target: update_block,
            label: None,
        };

        self.switch_to(body_mir);
        let (
            &LoopSource::List {
                local: iter_local, ..
            },
            Some(target),
        ) = (&source, bound_item)
        else {
            self.bind_loop_source(pat, &source, counter, iter_span)?;
            return self.finish_for(body_hir, counters, targets, header);
        };
        if let smelt_hir::Pattern::Binding(hir_local) = self.hir_pattern(pat)? {
            self.start_binding(*hir_local, target.local, true)?;
        }
        let idx = self.list_position(counter)?;
        // A non-empty tuple whose elements share one type is read by index
        // like an array of those elements (codegen's homogeneous-tuple read,
        // `emitter::place::homogeneous_tuple_item`); a heterogeneous or empty
        // one needs a constant field read per position.
        if matches!(
            self.krate.types.get(iter_ty),
            Some(smelt_hir::Type::Tuple(items))
                if !items.first().is_some_and(|first| items.iter().all(|other| other == first))
        ) {
            self.bind_tuple_element_at(iter_local, idx, target.local, iter_span)?;
        } else {
            self.block_mut()?.statements.push(Statement::Assign {
                dest: target.local,
                value: Rvalue::Use(Operand::Copy(Place::Index {
                    base: iter_local,
                    index: Box::new(Operand::Copy(Place::Local(idx))),
                    // A desugared `for..of` counter only ever runs 0..len, so the
                    // negative rule is unreachable here either way.
                    negative: NegativeIndex::OutOfRange,
                    bounds: crate::IndexBounds::Total,
                })),
            });
        }
        if let Some(tuple_ty) = target.splits {
            self.bind_tuple_pattern(pat, target.local, tuple_ty, true)?;
        }
        if let Some(object) = enumerated {
            self.skip_deleted_key(iter, &object, target.local, update_block)?;
        }
        self.finish_for(body_hir, counters, targets, header)
    }

    /// The object a `for...in` lists the keys of (`iter`), held in a local for
    /// [`Self::skip_deleted_key`]; `None` for any other loop.
    ///
    /// The keys may be listed from a conversion of the object (an array or an
    /// interface instance as a record of erased values), which is a copy: what
    /// the loop deletes, it deletes from the object itself.
    fn enumerated_object(
        &mut self,
        iter: ExprId,
        pat: smelt_hir::PatternId,
        body: smelt_hir::BlockId,
    ) -> Result<Option<EnumeratedObject>, LowerError> {
        let ExprKind::DictProjection {
            op: DictProjectionOp::ForInKeys,
            dict,
        } = self.hir_expr(iter)?.kind
        else {
            return Ok(None);
        };
        let mut views = Vec::new();
        let mut object = dict;
        while let ExprKind::UnknownCast { value, .. } | ExprKind::TypeAssert { value } =
            self.hir_expr(object)?.kind
        {
            views.push(object);
            object = value;
        }
        let local = self.iterated_local(pat, body, object)?;
        let ty = self.mir_local(local)?.ty;
        let counts = matches!(
            self.krate.types.get(ty),
            Some(smelt_hir::Type::Dict(key, _))
                if self.krate.types.get(*key) == Some(&smelt_hir::Type::String)
        );
        let since = if counts {
            let span = self.hir_expr(iter)?.span;
            let count = Rvalue::RemovalCount {
                object: Operand::Copy(Place::Local(local)),
            };
            let count = self.assign_temp(self.loop_usize_ty, span, count)?;
            count.local()
        } else {
            None
        };
        Ok(Some(EnumeratedObject {
            local,
            object,
            dict,
            views,
            since,
        }))
    }

    /// Go on to the next iteration of a `for...in` when `key`, listed as the
    /// loop began, is no longer a property of `object`: JavaScript does not
    /// visit a property deleted before its turn, and visits one that was
    /// deleted and added again.
    ///
    /// `passes::walk_checks` drops the test from a loop that cannot delete.
    fn skip_deleted_key(
        &mut self,
        iter: ExprId,
        object: &EnumeratedObject,
        key: LocalId,
        next: BlockId,
    ) -> Result<(), LowerError> {
        let span = self.hir_expr(iter)?.span;
        let held = Operand::Copy(Place::Local(object.local));
        let erased = self.krate.types.get(self.mir_local(object.local)?.ty)
            == Some(&smelt_hir::Type::Unknown);
        let now = if erased || object.views.is_empty() {
            held
        } else {
            // Convert the object again, as it is now; as far as an erased
            // value, which answers for its own keys without listing them.
            let mut viewed = object.dict;
            for view in &object.views {
                if self.krate.types.get(self.hir_expr(*view)?.ty) == Some(&smelt_hir::Type::Unknown)
                {
                    viewed = *view;
                }
            }
            let saved = self.exprs.clone();
            for view in &object.views {
                self.exprs.remove(view);
            }
            self.exprs.insert(object.object, held);
            let view = self.lower_expr(viewed);
            self.exprs = saved;
            view?
        };
        let kept = self.assign_temp(
            self.loop_bool_ty,
            span,
            Rvalue::EnumeratedKeyKept {
                object: now,
                key: Operand::Copy(Place::Local(key)),
                since: object.since.map(|count| Operand::Copy(Place::Local(count))),
            },
        )?;
        let visit = self.function.push_block(self.block()?.span);
        self.terminate(Terminator::Switch {
            cond: kept,
            then_block: visit,
            else_block: next,
        })?;
        self.switch_to(visit);
        Ok(())
    }

    /// The rest of a `for` loop once its item is bound: the body, then the
    /// latch that advances the counters.
    fn finish_for(
        &mut self,
        body_hir: smelt_hir::BlockId,
        counters: Vec<(LocalId, Constant)>,
        targets: LoopTargets,
        header: BlockId,
    ) -> Result<(), LowerError> {
        let (after, latch) = (targets.break_target, targets.continue_target);
        self.lower_loop_body(body_hir, targets, latch)?;
        self.switch_to(latch);
        for (counter, counter_step) in counters {
            self.block_mut()?.statements.push(Statement::AssignPlace {
                place: Place::Local(counter),
                value: Rvalue::Binary {
                    op: smelt_hir::BinOp::Add,
                    lhs: Operand::Copy(Place::Local(counter)),
                    rhs: Operand::Const(counter_step),
                },
            });
        }
        self.terminate(Terminator::Goto(header))?;
        self.switch_to(after);
        Ok(())
    }

    /// The position a loop that reads a list keeps.
    fn list_position(&self, position: Option<LocalId>) -> Result<LocalId, LowerError> {
        position.ok_or_else(|| self.error("internal: a loop over a list keeps its position", None))
    }

    /// Lowers `for item in text` over the Python `str` held in `text`:
    ///
    /// ```text
    /// at = 0; end = py_str_byte_len text
    /// while at < end { ch = py_str_char_at text[at]; at = at + py_str_byte_len ch; item = ch; <body> }
    /// ```
    ///
    /// The position is a byte offset, which Rust's strings index in one step;
    /// a code point's number would have to be counted from the start each time.
    /// It moves before the body runs, by the character read and not by `item`,
    /// which the body may rebind, so `continue` needs no latch. The end is read
    /// once: a `str` never changes, and `text` is a local the loop does not
    /// write (`lower_for` holds the value otherwise).
    fn lower_text_walk(
        &mut self,
        text: LocalId,
        item: LocalId,
        body_hir: smelt_hir::BlockId,
        span: Span,
    ) -> Result<(), LowerError> {
        let (offset_ty, bool_ty) = (self.loop_usize_ty, self.loop_bool_ty);
        let copy = |local: LocalId| Operand::Copy(Place::Local(local));
        let at = self.push_temp(offset_ty, span);
        self.block_mut()?.statements.push(Statement::Assign {
            dest: at,
            value: Rvalue::Use(Operand::Const(Constant::Int(0))),
        });
        let end = self.push_temp(offset_ty, span);
        self.block_mut()?.statements.push(Statement::Assign {
            dest: end,
            value: Rvalue::PyStrByteLen { text: copy(text) },
        });
        let header = self.function.push_block(self.block()?.span);
        self.terminate(Terminator::Goto(header))?;
        self.switch_to(header);
        let cond = self.push_temp(bool_ty, span);
        self.block_mut()?.statements.push(Statement::Assign {
            dest: cond,
            value: Rvalue::Binary {
                op: smelt_hir::BinOp::Lt,
                lhs: copy(at),
                rhs: copy(end),
            },
        });
        let body_mir = self.function.push_block(self.hir_block(body_hir)?.span);
        let after = self.function.push_block(self.block()?.span);
        self.terminate(Terminator::Switch {
            cond: copy(cond),
            then_block: body_mir,
            else_block: after,
        })?;

        self.switch_to(body_mir);
        let text_ty = self.mir_local(text)?.ty;
        let character = self.push_temp(text_ty, span);
        let width = self.push_temp(offset_ty, span);
        self.block_mut()?.statements.extend([
            Statement::Assign {
                dest: character,
                value: Rvalue::PyStrCharAt {
                    text: copy(text),
                    byte: copy(at),
                },
            },
            Statement::Assign {
                dest: width,
                value: Rvalue::PyStrByteLen {
                    text: copy(character),
                },
            },
            Statement::AssignPlace {
                place: Place::Local(at),
                value: Rvalue::Binary {
                    op: smelt_hir::BinOp::Add,
                    lhs: copy(at),
                    rhs: copy(width),
                },
            },
            Statement::Assign {
                dest: item,
                value: Rvalue::Use(copy(character)),
            },
        ]);
        self.lower_loop_body(
            body_hir,
            LoopTargets {
                break_target: after,
                continue_target: header,
                label: None,
            },
            header,
        )?;
        self.switch_to(after);
        Ok(())
    }

    /// Whether the items of `iter` are made from lists as the loop goes on:
    /// `enumerate(xs)`, `zip(xs, ys)`, `xs.entries()`, `xs.keys()`.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "three expressions pair lists; every other iterable is one list or value"
    )]
    fn pairs_lists(&self, iter: ExprId) -> Result<bool, LowerError> {
        Ok(match self.hir_expr(iter)?.kind {
            ExprKind::ListEnumerate { .. } | ExprKind::ListZip { .. } => true,
            ExprKind::ListProjection { op, list } => {
                op != smelt_hir::ListProjectionOp::Values && self.is_list_expr(list)?
            }
            _ => false,
        })
    }

    /// Whether `expr` is typed as a list.
    fn is_list_expr(&self, expr: ExprId) -> Result<bool, LowerError> {
        Ok(matches!(
            self.krate.types.get(self.hir_expr(expr)?.ty),
            Some(smelt_hir::Type::List(_))
        ))
    }

    /// A count that starts at zero, in the type `ty`.
    fn loop_counter(&mut self, ty: TypeId, span: Span) -> Result<LoopCounter, LowerError> {
        let (zero, step) = match self.krate.types.get(ty) {
            Some(smelt_hir::Type::PyInt) => {
                (Constant::PyInt("0".into()), Constant::PyInt("1".into()))
            }
            Some(smelt_hir::Type::Float) => (Constant::Float(0.0), Constant::Float(1.0)),
            _ => (Constant::Int(0), Constant::Int(1)),
        };
        let counter = self.push_temp(ty, span);
        self.block_mut()?.statements.push(Statement::Assign {
            dest: counter,
            value: Rvalue::Use(Operand::Const(zero)),
        });
        Ok(LoopCounter { counter, step })
    }

    /// What counts the turns of a loop over `inner`, in the type `ty`: `None`
    /// where that is the position it reads the list at, which a TypeScript loop
    /// keeps as a `number` too.
    fn turn_count(
        &mut self,
        inner: &LoopSource,
        ty: TypeId,
        span: Span,
    ) -> Result<Option<LoopCounter>, LowerError> {
        if ty == self.loop_index_ty && matches!(inner, LoopSource::List { .. }) {
            return Ok(None);
        }
        self.loop_counter(ty, span).map(Some)
    }

    /// The local that holds the count of turns: its own, or the loop's position.
    fn turn_local(
        &self,
        count: Option<&LoopCounter>,
        position: Option<LocalId>,
    ) -> Result<LocalId, LowerError> {
        count.map_or_else(|| self.list_position(position), |own| Ok(own.counter))
    }

    /// What a `for` loop over `iter` reads its items from. The lists of
    /// `enumerate` and `zip` are read as the loop goes on, as Python's lazy
    /// iterators and JavaScript's `entries()` read them, not paired up front.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "the pairing expressions are listed; every other iterable is evaluated"
    )]
    fn loop_source(
        &mut self,
        iter: ExprId,
        pat: smelt_hir::PatternId,
        body_hir: smelt_hir::BlockId,
    ) -> Result<LoopSource, LowerError> {
        if let Some(range) = self.loop_range(iter)? {
            return Ok(LoopSource::Range(range));
        }
        let iter_expr = self.hir_expr(iter)?;
        let iter_span = iter_expr.span;
        let iter_ty = iter_expr.ty;
        match iter_expr.kind {
            ExprKind::ListProjection {
                op: smelt_hir::ListProjectionOp::Values,
                list,
            } if self.is_list_expr(list)? => self.loop_source(list, pat, body_hir),
            ExprKind::ListProjection {
                op: smelt_hir::ListProjectionOp::Keys,
                list,
            } if self.is_list_expr(list)? => {
                let inner = self.loop_source(list, pat, body_hir)?;
                let index_ty = match self.krate.types.get(iter_ty) {
                    Some(smelt_hir::Type::List(item)) => *item,
                    _ => return Err(self.error("keys yields a list", Some(iter_span))),
                };
                Ok(LoopSource::Positions {
                    count: self.turn_count(&inner, index_ty, iter_span)?,
                    inner: Box::new(inner),
                })
            }
            ExprKind::ListEnumerate { list }
            | ExprKind::ListProjection {
                op: smelt_hir::ListProjectionOp::Entries,
                list,
            } if self.is_list_expr(list)? => {
                let inner = self.loop_source(list, pat, body_hir)?;
                let item_ty = match self.krate.types.get(iter_ty) {
                    Some(smelt_hir::Type::List(item)) => *item,
                    _ => return Err(self.error("enumerate yields a list", Some(iter_span))),
                };
                let index_ty = match self.krate.types.get(item_ty) {
                    Some(smelt_hir::Type::Tuple(parts))
                        if let &[position, _] = parts.as_slice() =>
                    {
                        position
                    }
                    _ => return Err(self.error("enumerate yields pairs", Some(iter_span))),
                };
                Ok(LoopSource::Enumerated {
                    count: self.turn_count(&inner, index_ty, iter_span)?,
                    item_ty,
                    inner: Box::new(inner),
                })
            }
            ExprKind::ListZip { left, right } => {
                let item_ty = match self.krate.types.get(iter_ty) {
                    Some(smelt_hir::Type::List(item)) => *item,
                    _ => return Err(self.error("zip yields a list", Some(iter_span))),
                };
                Ok(LoopSource::Zipped {
                    item_ty,
                    left: Box::new(self.loop_source(left, pat, body_hir)?),
                    right: Box::new(self.loop_source(right, pat, body_hir)?),
                })
            }
            _ => {
                let iter_local = self.iterated_local(pat, body_hir, iter)?;
                Ok(LoopSource::List {
                    local: iter_local,
                    ty: iter_ty,
                })
            }
        }
    }

    /// Bind `pat` to the item of `source` at the loop's position: each part of
    /// a pair straight from where it is read, or the pair itself to one name.
    fn bind_loop_source(
        &mut self,
        pat: smelt_hir::PatternId,
        source: &LoopSource,
        idx: Option<LocalId>,
        span: Span,
    ) -> Result<(), LowerError> {
        if let smelt_hir::Pattern::Tuple(parts) = self.hir_pattern(pat)?.clone()
            && let [first, second] = parts.as_slice()
        {
            match source {
                LoopSource::Enumerated { count, inner, .. } => {
                    let turn = self.turn_local(count.as_ref(), idx)?;
                    self.bind_loop_source(*first, &LoopSource::Counter(turn), idx, span)?;
                    return self.bind_loop_source(*second, inner, idx, span);
                }
                LoopSource::Zipped { left, right, .. } => {
                    self.bind_loop_source(*first, left, idx, span)?;
                    return self.bind_loop_source(*second, right, idx, span);
                }
                LoopSource::List { .. }
                | LoopSource::Range(_)
                | LoopSource::Counter(_)
                | LoopSource::Positions { .. } => {}
            }
        }
        let value = self.loop_source_item(source, idx, span)?;
        match self.hir_pattern(pat)?.clone() {
            smelt_hir::Pattern::Binding(hir_local) => {
                let dest = self.locals.get(&hir_local).copied().ok_or_else(|| {
                    self.error("for pattern references an unknown local", Some(span))
                })?;
                self.start_binding(hir_local, dest, true)?;
                self.block_mut()?
                    .statements
                    .push(Statement::Assign { dest, value });
                Ok(())
            }
            smelt_hir::Pattern::Tuple(_) => {
                let item_ty = self.loop_source_ty(source, idx, span)?;
                let item = self.push_temp(item_ty, span);
                self.block_mut()?
                    .statements
                    .push(Statement::Assign { dest: item, value });
                self.bind_tuple_pattern(pat, item, item_ty, true)
            }
        }
    }

    /// The type of the items of `source`.
    fn loop_source_ty(
        &self,
        source: &LoopSource,
        idx: Option<LocalId>,
        span: Span,
    ) -> Result<TypeId, LowerError> {
        match source {
            LoopSource::Range(range) => Ok(range.item_ty),
            LoopSource::Enumerated { item_ty, .. } | LoopSource::Zipped { item_ty, .. } => {
                Ok(*item_ty)
            }
            LoopSource::Counter(counter) => Ok(self.mir_local(*counter)?.ty),
            LoopSource::Positions { count, .. } => {
                Ok(self.mir_local(self.turn_local(count.as_ref(), idx)?)?.ty)
            }
            LoopSource::List { ty, .. } => match self.krate.types.get(*ty) {
                Some(smelt_hir::Type::List(item)) => Ok(*item),
                _ => Err(self.error("a paired iterable must be a list", Some(span))),
            },
        }
    }

    /// The item of `source` at the loop's position.
    fn loop_source_item(
        &mut self,
        source: &LoopSource,
        idx: Option<LocalId>,
        span: Span,
    ) -> Result<Rvalue, LowerError> {
        let pair = match source {
            LoopSource::Counter(counter) => {
                return Ok(Rvalue::Use(Operand::Copy(Place::Local(*counter))));
            }
            LoopSource::Positions { count, .. } => {
                let turn = self.turn_local(count.as_ref(), idx)?;
                return Ok(Rvalue::Use(Operand::Copy(Place::Local(turn))));
            }
            LoopSource::List { local: list, .. } => {
                return Ok(Rvalue::Use(Operand::Copy(Place::Index {
                    base: *list,
                    index: Box::new(Operand::Copy(Place::Local(self.list_position(idx)?))),
                    negative: NegativeIndex::OutOfRange,
                    bounds: crate::IndexBounds::Total,
                })));
            }
            LoopSource::Range(range) => {
                return Ok(Rvalue::PyCollectionOp {
                    method: smelt_hir::PyCollectionMethod::RangeNext,
                    receiver: Operand::Copy(Place::Local(range.local)),
                    args: Vec::new(),
                });
            }
            LoopSource::Enumerated { count, inner, .. } => {
                let turn = self.turn_local(count.as_ref(), idx)?;
                [&LoopSource::Counter(turn), &**inner]
            }
            LoopSource::Zipped { left, right, .. } => [&**left, &**right],
        };
        let mut parts = Vec::with_capacity(2);
        for part in pair {
            let part_ty = self.loop_source_ty(part, idx, span)?;
            let value = self.loop_source_item(part, idx, span)?;
            parts.push(self.assign_temp(part_ty, span, value)?);
        }
        Ok(Rvalue::Tuple(parts))
    }

    /// Binds `dest` to element `index` of the tuple in `tuple`, for a `for..of`
    /// over a tuple.
    ///
    /// A Rust tuple has no runtime-indexed read: each element is its own field
    /// with its own type. The counter is compared against each position in
    /// turn (`index == 0`, `index == 1`, ...); the matching branch reads that
    /// field with a constant `tuple_index` into a temporary of the element's
    /// type and assigns it to `dest`, whose type is the union of the element
    /// types the checker gives the loop variable (the assignment converts each
    /// element into its arm, as `const w: A | B = t[0]` does). Each iteration
    /// reads the tuple's CURRENT element, as JavaScript's array iterator does,
    /// so a write to a later element inside the body is seen. The last
    /// position needs no test: the loop runs only while `index < length`.
    /// Every branch writes one temporary of `dest`'s type, and the block where
    /// they join assigns it to `dest` once: the loop variable keeps a single
    /// assignment site, as a list's does, so a closure in the body captures
    /// this iteration's value rather than a cell every branch writes.
    fn bind_tuple_element_at(
        &mut self,
        tuple: LocalId,
        index: LocalId,
        dest: LocalId,
        span: Span,
    ) -> Result<(), LowerError> {
        let bool_ty = self.loop_bool_ty;
        let local_ty = |local: LocalId| {
            usize::try_from(local.0)
                .ok()
                .and_then(|slot| self.function.locals.get(slot))
                .map(|decl| decl.ty)
        };
        let (Some(dest_ty), Some(tuple_ty)) = (local_ty(dest), local_ty(tuple)) else {
            return Err(self.error("internal: a for..of binding has no declaration", Some(span)));
        };
        // The element types are the tuple local's own type: one field each.
        let element_types = match self.krate.types.get(tuple_ty) {
            Some(smelt_hir::Type::Tuple(items)) => items.clone(),
            _ => return Err(self.error("internal: a tuple for..of over a non-tuple", Some(span))),
        };
        let chosen = self.push_temp(dest_ty, span);
        let join = self.function.push_block(span);
        let last = element_types.len().saturating_sub(1);
        // The position in the counter's own type: `usize` for a Python loop,
        // `number` otherwise (`lower_for`).
        let usize_counter = self
            .function
            .locals
            .get(usize::try_from(index.0).unwrap_or(usize::MAX))
            .is_some_and(|decl| decl.ty == self.loop_usize_ty);
        for (position, element_ty) in element_types.iter().copied().enumerate() {
            let read_block = if position < last {
                let read_block = self.function.push_block(span);
                let next_test = self.function.push_block(span);
                let matches = self.push_temp(bool_ty, span);
                let position_constant = if usize_counter {
                    Constant::Int(i64::try_from(position).unwrap_or(i64::MAX))
                } else {
                    Constant::Float(f64::from(u32::try_from(position).unwrap_or(u32::MAX)))
                };
                self.block_mut()?.statements.push(Statement::Assign {
                    dest: matches,
                    value: Rvalue::Binary {
                        op: smelt_hir::BinOp::Eq,
                        lhs: Operand::Copy(Place::Local(index)),
                        rhs: Operand::Const(position_constant),
                    },
                });
                self.terminate(Terminator::Switch {
                    cond: Operand::Copy(Place::Local(matches)),
                    then_block: read_block,
                    else_block: next_test,
                })?;
                self.switch_to(read_block);
                Some(next_test)
            } else {
                None
            };
            let element = self.push_temp(element_ty, span);
            self.block_mut()?.statements.push(Statement::Assign {
                dest: element,
                value: Rvalue::TupleIndex {
                    tuple: Operand::Copy(Place::Local(tuple)),
                    index: position,
                },
            });
            self.block_mut()?.statements.push(Statement::Assign {
                dest: chosen,
                value: Rvalue::Use(Operand::Move(Place::Local(element))),
            });
            self.terminate(Terminator::Goto(join))?;
            match read_block {
                Some(next_test) => self.switch_to(next_test),
                None => break,
            }
        }
        if element_types.is_empty() {
            self.terminate(Terminator::Goto(join))?;
        }
        self.switch_to(join);
        if !element_types.is_empty() {
            self.block_mut()?.statements.push(Statement::Assign {
                dest,
                value: Rvalue::Use(Operand::Move(Place::Local(chosen))),
            });
        }
        Ok(())
    }

    /// Splits the tuple in `source` (of type `source_ty`) into the locals a
    /// tuple pattern binds, element by element, nested patterns included.
    ///
    /// Each binding is a `tuple_index` read of its position, so `k, v = pair`
    /// and `for k, v in pairs` bind exactly what indexing the tuple would.
    fn bind_tuple_pattern(
        &mut self,
        pat: smelt_hir::PatternId,
        source: LocalId,
        source_ty: TypeId,
        repeats: bool,
    ) -> Result<(), LowerError> {
        let smelt_hir::Pattern::Tuple(items) = self.hir_pattern(pat)?.clone() else {
            return Err(self.error("internal: a tuple binding needs a tuple pattern", None));
        };
        let Some(smelt_hir::Type::Tuple(item_types)) = self.krate.types.get(source_ty).cloned()
        else {
            return Err(self.error("a destructured value must be a tuple", None));
        };
        if item_types.len() != items.len() {
            return Err(self.error("a tuple pattern must bind every element", None));
        }
        for (index, (item, item_ty)) in items.into_iter().zip(item_types).enumerate() {
            let value = Rvalue::TupleIndex {
                tuple: Operand::Copy(Place::Local(source)),
                index,
            };
            match self.hir_pattern(item)?.clone() {
                smelt_hir::Pattern::Binding(hir_local) => {
                    let dest = self.locals.get(&hir_local).copied().ok_or_else(|| {
                        self.error("tuple pattern references an unknown local", None)
                    })?;
                    self.start_binding(hir_local, dest, repeats)?;
                    self.block_mut()?
                        .statements
                        .push(Statement::Assign { dest, value });
                }
                smelt_hir::Pattern::Tuple(_) => {
                    let span = self.block()?.span;
                    let nested = self.push_temp(item_ty, span);
                    self.block_mut()?.statements.push(Statement::Assign {
                        dest: nested,
                        value,
                    });
                    self.bind_tuple_pattern(item, nested, item_ty, repeats)?;
                }
            }
        }
        Ok(())
    }

    /// Lowers a match expression to MIR with match terminator.
    pub(super) fn lower_match(
        &mut self,
        scrutinee: ExprId,
        arms: &[smelt_hir::MatchArm],
        default: Option<smelt_hir::BlockId>,
    ) -> Result<(), LowerError> {
        let lowered_scrutinee = self.lower_expr(scrutinee)?;
        // An arm's label is carried as the scrutinee is: `case 1:` on a Python
        // `int` is a Python `int` constant.
        let scrutinee_ty = self.hir_expr(scrutinee)?.ty;
        let span = self.block()?.span;
        let mut mir_arms = Vec::new();
        let mut arm_blocks = Vec::new();
        let mut targets_by_hir_block = HashMap::new();

        for arm in arms {
            let target = *targets_by_hir_block
                .entry(arm.body)
                .or_insert_with(|| self.function.push_block(span));
            mir_arms.push(crate::MatchArm {
                label: lower_literal_as(&arm.label, self.krate.types.get(scrutinee_ty)),
                target,
            });
            if !arm_blocks
                .iter()
                .any(|(_, hir_block): &(BlockId, smelt_hir::BlockId)| *hir_block == arm.body)
            {
                arm_blocks.push((target, arm.body));
            }
        }

        // Allocate the shared join (continuation) block *after* the arm blocks so
        // that its block id is higher than every arm *and* the default (whether a
        // real source `default:` arm or a synthesized empty one). The Rust emitter
        // treats a `goto` to a lower-id block as a loop back-edge (following it
        // only when the target provably terminates, else emitting a fallthrough
        // return). The join is a forward continuation, never a back-edge; giving
        // it an id higher than every arm target and the default keeps every `goto join` a forward edge so the
        // post-`switch` tail is always emitted. Allocating it first (as before)
        // made the tail of a no-`default` switch whose arms end in a call/branch
        // (so no join can be hoisted) look like an unterminating back-edge, and
        // the whole post-switch tail was silently dropped.
        let default_target = if let Some(default_body) = default {
            Some(
                *targets_by_hir_block
                    .entry(default_body)
                    .or_insert_with(|| self.function.push_block(span)),
            )
        } else {
            // Reserve an empty default block now so it ranks below `join`; its
            // `goto join` terminator is filled in once `join` exists.
            Some(self.function.push_block(span))
        };

        let join = self.function.push_block(span);

        if default.is_none()
            && let Some(target) = default_target
        {
            self.terminate_block(target, Terminator::Goto(join))?;
        }
        self.terminate(Terminator::Match {
            scrutinee: lowered_scrutinee,
            arms: mir_arms,
            default: default_target,
        })?;

        let default_already_lowered = default.is_some_and(|default_block| {
            arm_blocks
                .iter()
                .any(|(_, hir_block): &(BlockId, smelt_hir::BlockId)| *hir_block == default_block)
        });

        for (target, hir_block) in arm_blocks {
            self.switch_to(target);
            self.lower_block_stmts(hir_block)?;
            self.terminate_if_open(Terminator::Goto(join))?;
        }

        if let (Some(target), Some(default_block)) = (default_target, default)
            && !default_already_lowered
        {
            self.switch_to(target);
            self.lower_block_stmts(default_block)?;
            self.terminate_if_open(Terminator::Goto(join))?;
        }

        self.switch_to(join);
        Ok(())
    }
}

/// The `finally` clause of one `try`, and the only writer of its
/// exceptional-exit protocol.
///
/// A `finally` runs on the EXCEPTIONAL exit too: a throw (or a rejected
/// `await`) out of the `try` body when there is no `catch`, or out of the
/// `catch` body, runs the clause and then rethrows the same value. The handler
/// stores the value in `thrown` and raises `pending`, then joins the one
/// `finally` block the normal exit uses; the clause's end rethrows when the
/// flag is up. The clause is emitted once, so its statements are not
/// duplicated per exit. Before, only the normal and `return` exits ran it, so
/// `try { await race } finally { clearTimeout(t) }` left the timer armed when
/// the race rejected.
///
/// The protocol, in the order the methods must be called:
/// 1. [`Self::arm`] at the `try` entry clears `thrown` and `pending` (both are
///    read at the clause's end on every path into it);
/// 2. the guarded regions throw into [`Self::handler`];
/// 3. [`Self::lower_exceptional_entry`] fills that handler block: raise the
///    flag, join the clause;
/// 4. [`Self::lower_clause`] lowers the clause and its exit: rethrow when the
///    flag is up, continue after the `try` otherwise.
struct FinallyPlan {
    /// The clause's HIR block.
    hir: smelt_hir::BlockId,
    /// The MIR block the clause is lowered into (the normal exit's target).
    block: BlockId,
    /// The continuation after the whole `try` statement.
    after: BlockId,
    /// The exceptional exit's handler block.
    handler_block: BlockId,
    /// The local holding the thrown value while the clause runs.
    thrown: LocalId,
    /// Its type: the erased `thrown_ty`, or a Python body's exception type.
    thrown_ty: TypeId,
    /// Whether the clause was entered by a throw (and must rethrow).
    pending: LocalId,
    /// The `try` body's span, for the synthesized rethrow block.
    span: Span,
}

impl FinallyPlan {
    /// Allocates the clause's handler block and its two protocol locals.
    ///
    /// The thrown value is held at the erased type `lower_hir` interns for a
    /// crate with a `finally` (`thrown_ty`). `lower_hir` derives that from the
    /// same HIR statements this lowers, so a missing type is an internal
    /// inconsistency: it is reported as an error rather than quietly lowering
    /// the clause without its exceptional exit (which would let a throw skip
    /// the cleanup).
    fn new(
        ctx: &mut LoweringCtx<'_>,
        hir: smelt_hir::BlockId,
        block: BlockId,
        after: BlockId,
        span: Span,
    ) -> Result<Self, LowerError> {
        let Some((unknown_ty, name)) = ctx.thrown_ty else {
            return Err(ctx.error(
                "internal error: a `finally` clause was lowered without the crate's \
                 pending-thrown type",
                Some(span),
            ));
        };
        let thrown_ty = match (ctx.source_language(span), ctx.py_thrown_ty) {
            (smelt_hir::Language::Python, Some(py_thrown_ty)) => py_thrown_ty,
            _ => unknown_ty,
        };
        let thrown = ctx.function.push_local(LocalDecl {
            ty: thrown_ty,
            kind: LocalKind::UserBinding(name),
            span,
            init: crate::LocalInit::Definite,
        });
        let pending = ctx.push_temp(ctx.loop_bool_ty, span);
        let handler_block = ctx.function.push_block(span);
        Ok(Self {
            hir,
            block,
            after,
            handler_block,
            thrown,
            thrown_ty,
            pending,
            span,
        })
    }

    /// The clause as the guarded regions see it on the scope stack.
    const fn clause(&self) -> FinallyClause {
        FinallyClause {
            hir: self.hir,
            cleanup: GeneratorCleanup {
                block: self.block,
                after: self.after,
            },
        }
    }

    /// The exception handler the guarded regions throw into.
    const fn handler(&self) -> ExceptionHandler {
        ExceptionHandler {
            catch_block: self.handler_block,
            exception_local: Some(self.thrown),
        }
    }

    /// Clears the protocol locals at the `try` entry (cursor's block).
    fn arm(&self, ctx: &mut LoweringCtx<'_>) -> Result<(), LowerError> {
        // A Python exception local has no `undefined`; it starts as an
        // exception of no class and no arguments, which no path observes.
        let cleared = if Some(self.thrown_ty) == ctx.py_thrown_ty {
            Rvalue::PyExceptionNew {
                classes: Vec::new(),
                args: Vec::new(),
            }
        } else {
            Rvalue::Use(Operand::Const(Constant::Undefined))
        };
        let statements = &mut ctx.block_mut()?.statements;
        statements.push(Statement::Assign {
            dest: self.thrown,
            value: cleared,
        });
        statements.push(Statement::Assign {
            dest: self.pending,
            value: Rvalue::Use(Operand::Const(Constant::Bool(false))),
        });
        Ok(())
    }

    /// Fills the handler block: raise the flag and join the clause.
    fn lower_exceptional_entry(&self, ctx: &mut LoweringCtx<'_>) -> Result<(), LowerError> {
        ctx.switch_to(self.handler_block);
        ctx.block_mut()?.statements.push(Statement::Assign {
            dest: self.pending,
            value: Rvalue::Use(Operand::Const(Constant::Bool(true))),
        });
        ctx.terminate(Terminator::Goto(self.block))
    }

    /// Lowers the clause into its block, then its exit: a rethrow of the
    /// pending value when the flag is up, the code after the `try` otherwise.
    ///
    /// An abrupt exit inside the clause (`return`, `break`, its own `throw`)
    /// wins over a pending throw, as it does in JavaScript and Python: such a
    /// path is already terminated and gets no rethrow edge.
    fn lower_clause(&self, ctx: &mut LoweringCtx<'_>) -> Result<(), LowerError> {
        ctx.switch_to(self.block);
        ctx.lower_block_stmts(self.hir)?;
        if ctx.is_terminated()? {
            return Ok(());
        }
        let rethrow_block = ctx.function.push_block(self.span);
        ctx.terminate(Terminator::Switch {
            cond: Operand::Copy(Place::Local(self.pending)),
            then_block: rethrow_block,
            else_block: self.after,
        })?;
        ctx.switch_to(rethrow_block);
        ctx.lower_throw(Operand::Copy(Place::Local(self.thrown)))
    }
}

/// Whether `stmt` is an iteration statement, the kind a `continue label` can
/// target.
const fn is_loop_stmt(stmt: &HirStmt) -> bool {
    matches!(
        stmt,
        HirStmt::While { .. }
            | HirStmt::WhileUpdate { .. }
            | HirStmt::WhileUpdateBlock { .. }
            | HirStmt::For { .. }
    )
}
