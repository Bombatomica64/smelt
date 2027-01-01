//! Lvalue (place) lowering for assignment targets.
//!
//! Only a handful of expression kinds denote assignable MIR [`Place`]s: locals,
//! field, optional-field and index, optional-index projections, tuple indexing, a
//! module global read as a whole (through a copy stored back), and the transparent
//! `TypeAssert`/`UnknownCast` wrappers. [`LoweringCtx::lower_place`] handles
//! those; every other [`ExprKind`] is a value expression and is rejected there.

use smelt_hir::{ExprId, ExprKind, Type};

use crate::{Constant, GlobalProjection, Operand, Place};

use super::context::LoweringCtx;
use super::{LowerError, LoweredPlace, LoweredPlaceBase, PlaceWritebacks, WritebackTarget};

impl LoweringCtx<'_> {
    /// Lowers an lvalue expression to a MIR place for assignment targets.
    ///
    /// Only a handful of expression kinds form assignable places; the wildcard
    /// arm rejects everything else.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every expression kind not named here is a value, never a place"
    )]
    pub(super) fn lower_place(&mut self, expr_id: ExprId) -> Result<LoweredPlace, LowerError> {
        let expr = self.hir_expr(expr_id)?.clone();
        match &expr.kind {
            ExprKind::Local(local) => {
                let local_id = self.locals.get(local).copied().ok_or_else(|| {
                    self.error("assignment references an unknown local", Some(expr.span))
                })?;
                Ok((Place::Local(local_id), PlaceWritebacks::new()))
            }
            ExprKind::Field { receiver, field } => {
                // A write THROUGH a module-level mutable global must name the
                // cell, not a copy read out of it: `materialize_operand_local`
                // below would lower the receiver to a `GlobalGet`, whose clone
                // shares the store for a handle type and deep-copies for a
                // value type, so the write would be correct for one and
                // silently lost for the other. See
                // `hono-h6-place-global.md` (in git history).
                if let Some(base) = self.mutable_global_receiver(*receiver) {
                    if !self.global_writes_in_place(*receiver)? {
                        let (copy, writebacks) =
                            self.global_receiver_copy(base, *receiver, expr.span)?;
                        return Ok((
                            Place::Field {
                                base: copy,
                                field: *field,
                            },
                            writebacks,
                        ));
                    }
                    return Ok((
                        Place::Global {
                            base,
                            projection: GlobalProjection::Field(*field),
                        },
                        PlaceWritebacks::new(),
                    ));
                }
                let (base, writebacks) = self.place_base_local(*receiver, expr.span)?;
                Ok((
                    Place::Field {
                        base,
                        field: *field,
                    },
                    writebacks,
                ))
            }
            ExprKind::Index { receiver, index } => {
                if let Some(base) = self.mutable_global_receiver(*receiver)
                    && !self.global_writes_in_place(*receiver)?
                {
                    let (copy, writebacks) =
                        self.global_receiver_copy(base, *receiver, expr.span)?;
                    let index_operand = self.lower_expr(*index)?;
                    return Ok((
                        Place::Index {
                            base: copy,
                            index: Box::new(index_operand),
                            negative: self.negative_index_policy(expr.span),
                            bounds: self.element_bounds(expr_id),
                        },
                        writebacks,
                    ));
                }
                if let Some(base) = self.mutable_global_receiver(*receiver) {
                    // The index is lowered here, BEFORE the cell is borrowed at
                    // emission time, which is what keeps `cache[cache_key()] =
                    // v` from double-borrowing the `RefCell` at runtime.
                    let index_operand = self.lower_expr(*index)?;
                    return Ok((
                        Place::Global {
                            base,
                            projection: GlobalProjection::Index {
                                index: Box::new(index_operand),
                                negative: self.negative_index_policy(expr.span),
                            },
                        },
                        PlaceWritebacks::new(),
                    ));
                }
                let (base, writebacks) = self.place_base_local(*receiver, expr.span)?;
                let index_operand = self.lower_expr(*index)?;
                Ok((
                    Place::Index {
                        base,
                        index: Box::new(index_operand),
                        negative: self.negative_index_policy(expr.span),
                        bounds: self.element_bounds(expr_id),
                    },
                    writebacks,
                ))
            }
            ExprKind::TupleIndex { tuple, index } => {
                // A tuple is a value: a written element reaches the field or
                // the entry that holds the tuple through the writeback.
                // The assertion of a narrowed optional one is seen through: the
                // write goes to the optional place it unwraps.
                let (base, writebacks) = match self.hir_expr(*tuple)?.kind {
                    ExprKind::TypeAssert { value } if self.asserts_present(*tuple, value)? => {
                        self.narrowed_receiver_base(value, expr.span)?
                    }
                    _ => self.place_base_local(*tuple, expr.span)?,
                };
                let tuple_index = i64::try_from(*index).map_err(|_error| {
                    self.error("tuple index does not fit in MIR integer", Some(expr.span))
                })?;
                Ok((
                    Place::Index {
                        base,
                        index: Box::new(Operand::Const(Constant::Int(tuple_index))),
                        // A tuple index is a resolved, non-negative position; the
                        // policy never applies, so record the language's anyway.
                        negative: self.negative_index_policy(expr.span),
                        bounds: crate::IndexBounds::Total,
                    },
                    writebacks,
                ))
            }
            // A write through a receiver whose HIR type is still optional.
            //
            // `tsc` has already proved the receiver present at this write —
            // `let parts: number[] | undefined; parts = []; parts[i] = v` is
            // accepted only because the assignment narrows `parts` to
            // `number[]`, and `parts![i] = v` says so outright. The frontend's
            // narrowing does not always reach the write target, so the target
            // can arrive as `OptionalField` / `OptionalIndex`. A hand-written
            // Rust team would bind the unwrapped receiver and assign through it,
            // which is exactly what `narrowed_receiver_base` builds: a temporary
            // of the INNER type, whose `Rvalue::Use` of an optional operand emits
            // the narrowing unwrap, then an ordinary field or index projection on
            // it.
            ExprKind::OptionalField { receiver, field } => {
                let (base, writebacks) = self.narrowed_receiver_base(*receiver, expr.span)?;
                Ok((
                    Place::Field {
                        base,
                        field: *field,
                    },
                    writebacks,
                ))
            }
            ExprKind::OptionalIndex {
                receiver, index, ..
            } => {
                let (base, writebacks) = self.narrowed_receiver_base(*receiver, expr.span)?;
                let index_operand = self.lower_expr(*index)?;
                Ok((
                    Place::Index {
                        base,
                        index: Box::new(index_operand),
                        negative: self.negative_index_policy(expr.span),
                        bounds: crate::IndexBounds::Total,
                    },
                    writebacks,
                ))
            }
            ExprKind::TypeAssert { value }
            | ExprKind::UnknownCast { value, .. }
            | ExprKind::MethodReceiver {
                receiver: value, ..
            }
            | ExprKind::PresentValue { value, .. } => self.lower_place(*value),
            // The whole binding of a module-level mutable global as a write
            // root: an in-place operation on it (`(erased as number[]).push(3)`)
            // runs on a copy read out of the cell, which is stored back after,
            // exactly as a write through one of its fields does
            // (`global_receiver_copy`). For a shared handle (a list, a live
            // erased view) the copy names the same storage.
            ExprKind::GlobalGet { item } if self.global_ids.contains_key(item) => {
                let base = self.global_ids.get(item).copied().ok_or_else(|| {
                    self.error("assignment references an unknown global", Some(expr.span))
                })?;
                let (copy, writebacks) = self.global_receiver_copy(base, expr_id, expr.span)?;
                Ok((Place::Local(copy), writebacks))
            }
            // Every other expression kind produces a value, not an assignable
            // place.
            _ => Err(self.error(
                format!(
                    "only local, field, and index expressions can be assigned, not `{}`",
                    Self::expr_kind_name(&expr.kind)
                ),
                Some(expr.span),
            )),
        }
    }

    /// [`Self::lower_place`] for a place that is read as well as written: the
    /// inner projection of a nested write (`buckets[a]` in `buckets[a][b] = v`).
    ///
    /// `Place::Global` names an entry of a map global inside its cell, which
    /// can be assigned but not read. Such an entry is rooted at a copy of the
    /// global instead. A map is a shared handle, so the copy names the same
    /// storage and nothing has to be committed back.
    fn lower_read_place(&mut self, expr_id: ExprId) -> Result<LoweredPlace, LowerError> {
        let expr = self.hir_expr(expr_id)?.clone();
        if let ExprKind::TypeAssert { value }
        | ExprKind::UnknownCast { value, .. }
        | ExprKind::PresentValue { value, .. } = &expr.kind
        {
            return self.lower_read_place(*value);
        }
        let (ExprKind::Field { receiver, .. } | ExprKind::Index { receiver, .. }) = &expr.kind
        else {
            return self.lower_place(expr_id);
        };
        let (place, writebacks) = self.lower_place(expr_id)?;
        let Place::Global { projection, .. } = place else {
            return Ok((place, writebacks));
        };
        let global = self.lower_expr(*receiver)?;
        let global_ty = self.hir_expr(*receiver)?.ty;
        let copy = self.materialize_operand_local(global, global_ty, expr.span)?;
        let rooted = match projection {
            GlobalProjection::Field(field) => Place::Field { base: copy, field },
            GlobalProjection::Index { index, negative } => Place::Index {
                base: copy,
                index,
                negative,
                bounds: self.element_bounds(expr_id),
            },
        };
        Ok((rooted, writebacks))
    }

    /// [`Self::lower_read_place`] for the receiver of an in-place collection
    /// method. A named property of a map global keeps its `Place::Global`: the
    /// caller reads it as any read of it is (`lower_mutation_receiver`).
    pub(super) fn lower_mutated_place(
        &mut self,
        expr_id: ExprId,
    ) -> Result<LoweredPlace, LowerError> {
        if matches!(self.hir_expr(expr_id)?.kind, ExprKind::Field { .. }) {
            self.lower_place(expr_id)
        } else {
            self.lower_read_place(expr_id)
        }
    }

    /// The local a place projection is rooted at, plus any writeback the root
    /// needs.
    ///
    /// A plain local receiver (`x[i] = v`) is its own root and needs nothing. A
    /// PROJECTED receiver (`a.b[i] = v`, `a.b.c[i] = v`) has to be copied into a
    /// temporary, because a MIR place is rooted at a local -- and that copy is
    /// exactly the silent-wrong-value bug H31 names: for a value representation
    /// the write lands in the copy and never reaches `a`. So the projection is
    /// returned alongside the temporary as a writeback for the caller to replay
    /// after the write, the same contract [`Self::lower_mutation_receiver`] uses
    /// for `a.b.push(x)`. Recursing through [`Self::lower_place`] rather than
    /// [`Self::lower_expr`] is what makes depth work: each level contributes its
    /// own entry, and `PlaceWritebacks` documents the replay order.
    ///
    /// A receiver that is not a projection at all (a call, a `new`, a literal)
    /// keeps the ordinary materialize-a-value path: there is nowhere to commit
    /// it back to, and nothing observes it.
    fn place_base_local(
        &mut self,
        receiver: ExprId,
        span: smelt_hir::Span,
    ) -> Result<LoweredPlaceBase, LowerError> {
        let receiver_expr = self.hir_expr(receiver)?.clone();
        if let Some(erased) = self.asserted_erased_list(receiver)? {
            return self.place_base_local(erased, span);
        }
        // `record[key].field = v` writes into the entry, or throws when there is
        // none: root at the entry's place and commit the written value to it.
        if let ExprKind::PresentValue { value, message } = &receiver_expr.kind {
            // An entry of a record is checked and read in one step; another
            // receiver is held in a local first.
            let (held, mut writebacks) = if self.record_entry_lookup(*value)?.is_some() {
                self.lower_read_place(*value)?
            } else {
                let (base, writebacks) = self.place_base_local(*value, span)?;
                (Place::Local(base), writebacks)
            };
            let present = self.place_source_call_op(
                receiver_expr.ty,
                span,
                crate::Rvalue::PresentValue {
                    value: Operand::Copy(held.clone()),
                    message: message.clone(),
                },
            )?;
            let local = self.materialize_operand_local(present, receiver_expr.ty, span)?;
            writebacks.push((WritebackTarget::Place(held), local));
            return Ok((local, writebacks));
        }
        // The transparent wrappers (`TypeAssert`, `UnknownCast`) are deliberately
        // NOT here. `bucket![0] = 9` roots at the local `bucket`, whose declared
        // type is still `T[] | undefined`, and an optional-typed place base has
        // no index-write spelling -- the write was silently discarded. Their
        // `lower_expr` does the narrowing the write needs, so a wrapped receiver
        // keeps the materialize-a-value path. `OptionalField`/`OptionalIndex`
        // are here: `lower_place` roots those at a temporary of the INNER type
        // (`narrowed_receiver_base`), which is a place base a write can use.
        if !matches!(
            receiver_expr.kind,
            ExprKind::Field { .. }
                | ExprKind::Index { .. }
                | ExprKind::TupleIndex { .. }
                | ExprKind::OptionalField { .. }
                | ExprKind::OptionalIndex { .. }
        ) || self.is_bound_property(&receiver_expr.kind)?
        {
            let receiver_operand = self.lower_expr(receiver)?;
            let local = self.materialize_operand_local(receiver_operand, receiver_expr.ty, span)?;
            return Ok((local, PlaceWritebacks::new()));
        }
        let (place, mut writebacks) = self.lower_read_place(receiver)?;
        if let Place::Local(local) = place {
            return Ok((local, writebacks));
        }
        // `h.p.x += 1` reads and writes one object: the getter `p` runs once, for
        // whichever half is lowered first.
        let runs_once = self.may_run_accessor(&receiver_expr.kind)?;
        let answered = self.exprs.get(&receiver).and_then(Operand::local);
        if runs_once && let Some(local) = answered {
            writebacks.push((WritebackTarget::Place(place), local));
            return Ok((local, writebacks));
        }
        let local = self.read_place_into_temp(&place, receiver_expr.ty, span)?;
        if runs_once {
            let answer = Operand::Copy(Place::Local(local));
            self.exprs.insert(receiver, answer);
        }
        writebacks.push((WritebackTarget::Place(place), local));
        Ok((local, writebacks))
    }

    /// The erased value the list `receiver` is asserted from
    /// (`(er as number[])[0] = v`, or `er` after `Array.isArray(er)`).
    ///
    /// Its elements are written through the erased array: the assertion answers a
    /// converted copy of them, and JavaScript has one array.
    fn asserted_erased_list(&self, receiver: ExprId) -> Result<Option<ExprId>, LowerError> {
        let expr = self.hir_expr(receiver)?;
        let (ExprKind::TypeAssert { value } | ExprKind::UnknownCast { value, .. }) = expr.kind
        else {
            return Ok(None);
        };
        let is_list = matches!(self.krate.types.get(expr.ty), Some(Type::List(_)));
        let value_ty = self.hir_expr(value)?.ty;
        if is_list && matches!(self.krate.types.get(value_ty), Some(Type::Unknown)) {
            return Ok(Some(value));
        }
        self.asserted_erased_list(value)
    }

    /// What the read of the element `expr_id` answers when there is none
    /// ([`smelt_hir::Body::required_elements`]).
    pub(super) fn element_bounds(&self, expr_id: ExprId) -> crate::IndexBounds {
        self.body
            .required_elements
            .get(&expr_id.0)
            .map_or(crate::IndexBounds::Total, |message| {
                crate::IndexBounds::Required(message.clone())
            })
    }

    /// A temporary holding the value at `place`. A read of an element that has
    /// to be there can throw, so inside a `try` it reaches the handler.
    pub(super) fn read_place_into_temp(
        &mut self,
        place: &Place,
        ty: smelt_hir::TypeId,
        span: smelt_hir::Span,
    ) -> Result<crate::LocalId, LowerError> {
        let bounded = match place {
            Place::Field { base, field } => self
                .type_param_bound(self.mir_local(*base)?.ty)
                .map(|bound| self.bound_read(Operand::Copy(Place::Local(*base)), bound, *field)),
            Place::Local(_) | Place::Index { .. } | Place::Global { .. } => None,
        };
        let value = bounded.unwrap_or_else(|| crate::Rvalue::Use(Operand::Copy(place.clone())));
        if place.requires_element() {
            let read = self.place_callback_op(ty, span, value)?;
            return self.materialize_operand_local(read, ty, span);
        }
        let local = self.push_temp(ty, span);
        self.block_mut()?
            .statements
            .push(crate::Statement::Assign { dest: local, value });
        Ok(local)
    }

    /// Whether `assertion` is the present value of the optional `value`.
    fn asserts_present(&self, assertion: ExprId, value: ExprId) -> Result<bool, LowerError> {
        let value_ty = self.hir_expr(value)?.ty;
        let present = smelt_hir::type_normalize::peel_optional(&self.krate.types, value_ty).0;
        Ok(present != value_ty && present == self.hir_expr(assertion)?.ty)
    }

    /// Materializes an assignment receiver whose type is still optional, as a
    /// local of the INNER type, and returns that local for use as a place base
    /// together with the writebacks the roots need.
    ///
    /// The temporary is typed with the optional's inner type, so the
    /// `Rvalue::Use` that fills it converts an `Optional<T>` operand to `T`
    /// through the emitter's narrowing unwrap. A receiver that is not optional
    /// keeps its own type and goes through the ordinary root, so this is safe to
    /// call for any receiver.
    ///
    /// The receiver is rooted through [`Self::place_base_local`], not through
    /// `lower_expr`: a PROJECTED optional receiver
    /// (`this.branches[b].leaves[k] = leaf`) would otherwise be read as a value
    /// -- `tmp.as_ref().map(|v| v.leaves.clone())` -- and the write would land
    /// in that clone. Rooting it at a place makes each level of the projection
    /// commit back through its own place (H31).
    ///
    /// The unwrap ITSELF gets a writeback: the inner value is a copy of what the
    /// optional holds, so it is stored back into the optional place afterwards
    /// (the emitter re-wraps an inner-typed operand for an optional
    /// destination). A shared handle needs no such store (`PlaceWritebacks`);
    /// for a plain value it is the difference between keeping and losing the
    /// write.
    fn narrowed_receiver_base(
        &mut self,
        receiver: ExprId,
        span: smelt_hir::Span,
    ) -> Result<LoweredPlaceBase, LowerError> {
        let (base, mut writebacks) = self.place_base_local(receiver, span)?;
        let receiver_ty = self.hir_expr(receiver)?.ty;
        let inner_ty = smelt_hir::type_normalize::peel_optional(&self.krate.types, receiver_ty).0;
        if inner_ty == receiver_ty {
            return Ok((base, writebacks));
        }
        // Always a FRESH temporary: reusing the optional local as the place base
        // would keep the optional type on it, and the projection needs the
        // unwrapped value.
        let local = self.push_temp(inner_ty, span);
        self.block_mut()?.statements.push(crate::Statement::Assign {
            dest: local,
            value: crate::Rvalue::Use(Operand::Copy(Place::Local(base))),
        });
        writebacks.push((WritebackTarget::Place(Place::Local(base)), local));
        Ok((local, writebacks))
    }

    /// Whether a write through the global `receiver` reads lands in the cell
    /// itself (`Place::Global`): only a map global (`Type::Dict`, a
    /// `SmeltRecord`/`Map` in Rust) has an in-cell write the emitter spells.
    /// Not when evaluating the key or the value can put another map into the
    /// global: the write goes to the map the global held before.
    fn global_writes_in_place(&self, receiver: ExprId) -> Result<bool, LowerError> {
        let ty = self.hir_expr(receiver)?.ty;
        Ok(matches!(self.krate.types.get(ty), Some(Type::Dict(..)))
            && !self.volatile_locals.is_replaced(self.body.id, receiver))
    }

    /// A copy of the global `receiver` reads, as a write root, with the
    /// writeback that stores it back into the global's cell.
    ///
    /// The write through a class instance, a list or any other non-map global
    /// (`_counter.value = 5`, `items[0] = x`) then lowers exactly as through a
    /// local -- plain fields, descriptor setters, index writes -- and a copy
    /// that is a plain value is committed afterwards (`PlaceWritebacks`).
    fn global_receiver_copy(
        &mut self,
        global: u32,
        receiver: ExprId,
        span: smelt_hir::Span,
    ) -> Result<LoweredPlaceBase, LowerError> {
        let receiver_ty = self.hir_expr(receiver)?.ty;
        let operand = self.lower_expr(receiver)?;
        let copy = self.materialize_operand_local(operand, receiver_ty, span)?;
        Ok((copy, vec![(WritebackTarget::Global(global), copy)]))
    }

    /// The MIR global index when `receiver` reads a module-level mutable global.
    ///
    /// Returns `None` for every other receiver, so the ordinary
    /// materialize-a-local path runs unchanged. Only a DIRECT read of the
    /// binding qualifies: a nested projection (`cache[a][b] = v`) has an inner
    /// receiver that is itself an `Index`, which is not a `GlobalGet` and is
    /// rooted at a temporary by [`Self::place_base_local`]: the write is
    /// committed back into the cell, so it lands whether or not the inner value
    /// shares its storage.
    fn mutable_global_receiver(&self, receiver: ExprId) -> Option<u32> {
        let expr = self.hir_expr(receiver).ok()?;
        match &expr.kind {
            ExprKind::GlobalGet { item } => self.global_ids.get(item).copied(),
            _ => None,
        }
    }

    /// The variant name of an `ExprKind`, for a diagnostic that has to say which
    /// expression it refused.
    ///
    /// `Debug` on an `ExprKind` prints the whole subtree, which is unreadable in
    /// a diagnostic, so this keeps just the leading variant name — enough to tell
    /// a reader (or the next round) which shape reached a rejection site.
    fn expr_kind_name(kind: &ExprKind) -> String {
        let rendered = format!("{kind:?}");
        match rendered.split_once(|ch: char| !ch.is_ascii_alphanumeric()) {
            Some((name, _)) => name.to_owned(),
            None => rendered,
        }
    }
}
