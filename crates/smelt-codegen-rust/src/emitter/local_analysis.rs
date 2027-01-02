//! Local dataflow and mutability analysis: whether a MIR local needs a mutable Rust binding, its assignment/use ordering, and rvalue-level in-place mutation and mutable-borrow queries.

use smelt_mir::flow_graph::{FlowGraph, LocalSet};

use super::core::flow_successors;
use super::taken_captures::StatementPlace;
use super::*;
use smelt_hir::FunctionType;

impl FunctionEmitter<'_> {
    /// The function's [`LocalWriteIndex`], built on first use.
    pub(super) fn local_write_index(&self) -> &LocalWriteIndex {
        self.caches
            .local_write_index
            .get_or_init(|| self.build_local_write_index())
    }

    /// Adds to `index` the closures that `value`, computed at `place`, writes in
    /// place of their variables.
    fn note_callbacks_in_place(
        &self,
        value: &Rvalue,
        place: StatementPlace,
        index: &mut LocalWriteIndex,
    ) {
        // A text is searched with its replacer written at each match.
        let repeats = matches!(value, Rvalue::RegexReplaceCallback { .. });
        for callback in local_use::inlined_callback_operands(value) {
            if let Some(local) = callback.local() {
                index
                    .callbacks_in_place
                    .entry(self.closure_source_local(local))
                    .or_default()
                    .push((!repeats).then_some(place));
            }
        }
    }

    /// Scan every block once and record the write facts the per-local
    /// mutability queries need (see [`LocalWriteIndex`]).
    fn build_local_write_index(&self) -> LocalWriteIndex {
        let mut index = LocalWriteIndex::default();
        for block in &self.function.blocks {
            for (at, statement) in block.statements.iter().enumerate() {
                if let Some(value) = statement.value() {
                    let place = StatementPlace {
                        block: block.id,
                        statement: at,
                    };
                    self.note_callbacks_in_place(value, place, &mut index);
                }
                match statement {
                    Statement::Assign { dest, value } => {
                        if let Rvalue::Closure { id, .. } = value
                            && let Some(closure) = self
                                .mir
                                .closures
                                .get(usize::try_from(id.0).unwrap_or(usize::MAX))
                        {
                            index.shared_capture_locals.extend(
                                closure
                                    .captures
                                    .iter()
                                    .filter(|capture| {
                                        // A binding that can be unassigned when
                                        // captured is shared with the closure,
                                        // which reads the same `SmeltBinding`.
                                        self.closure_capture_needs_shared_access(closure, capture)
                                            || self
                                                .function
                                                .locals
                                                .get(capture.source_local.index())
                                                .is_some_and(|decl| {
                                                    decl.init == smelt_mir::LocalInit::MaybeUnbound
                                                })
                                    })
                                    .map(|capture| capture.source_local),
                            );
                        }
                        bump_u32(&mut index.writes, *dest);
                        index.last_write_block.insert(*dest, block.id);
                        bump_usize(&mut index.assignments, *dest);
                        index.assign_blocks.entry(*dest).or_default().push(block.id);
                        // The rvalue's own mutation of a local is only judged
                        // for OTHER locals: a statement whose destination is
                        // the local itself is decided by the
                        // predeclared-in-a-loop rule alone.
                        for mutated in self.rvalue_mutable_locals(value) {
                            if mutated != *dest {
                                index.mutated.insert(mutated);
                            }
                        }
                    }
                    // It reaches the object through the handle, whose binding
                    // needs no `mut`.
                    Statement::AssignPlace {
                        value: Rvalue::StoreBack(changed),
                        ..
                    } if self.is_handle(&self.function.locals, changed) => {}
                    Statement::AssignPlace { place, .. } => {
                        if let Place::Local(local) = place {
                            bump_u32(&mut index.writes, *local);
                            index.last_write_block.insert(*local, block.id);
                            bump_usize(&mut index.assignments, *local);
                        }
                        if let Place::Local(candidate)
                        | Place::Field {
                            base: candidate, ..
                        }
                        | Place::Index {
                            base: candidate, ..
                        } = place
                        {
                            let reaches_inside = !matches!(place, Place::Local(_))
                                && self.is_written_through(*candidate);
                            if !reaches_inside {
                                index.mutated.insert(*candidate);
                            }
                        }
                    }
                    // An `IndexMap` is borrowed mutably through its entry
                    // accessor, exactly like an `Index` assignment target. The
                    // bound `current` follows the same predeclared-in-a-loop
                    // rule as a single `Assign` destination.
                    Statement::DictEntryUpdate { base, current, .. } => {
                        bump_u32(&mut index.writes, *current);
                        index.last_write_block.insert(*current, block.id);
                        bump_usize(&mut index.assignments, *current);
                        index
                            .assign_blocks
                            .entry(*current)
                            .or_default()
                            .push(block.id);
                        if self.dict_entry_update_needs_mut_base(*base) {
                            index.mutated.insert(*base);
                        }
                    }
                    Statement::StorageLive(local) => {
                        index.storage_live.insert(*local);
                    }
                }
            }
            if let Some(Terminator::Call {
                callee: Callee::Op(value, _),
                ..
            }) = &block.terminator
            {
                let place = StatementPlace {
                    block: block.id,
                    statement: block.statements.len(),
                };
                self.note_callbacks_in_place(value, place, &mut index);
            }
            if let Some(
                Terminator::Call {
                    unwind: Some(handler),
                    ..
                }
                | Terminator::Await {
                    unwind: Some(handler),
                    ..
                },
            ) = &block.terminator
                && let Some(local) = handler.exception_local
            {
                index.unwind_written.insert(local);
            }
            if let Some(Terminator::Call {
                callee: Callee::Op(op, Some(_)),
                ..
            }) = &block.terminator
            {
                for mutated in self.rvalue_mutable_locals(op) {
                    index.mutated.insert(mutated);
                }
            }
            // An operation that can raise (Python's `d.pop(k)`) borrows its
            // receiver mutably only where the container's own methods take
            // `&mut self`: a dict that is an `IndexMap`.
            if let Some(Terminator::Call {
                callee: Callee::Op(op, None),
                ..
            }) = &block.terminator
                && let Some(root) = written_binding(op)
                && let Ok(decl) = self.local_decl(root)
                && matches!(self.mir.types.get(decl.ty), Some(Type::Dict(..)))
                && !self.is_written_through(root)
            {
                index.mutated.insert(root);
            }
            // The return of a constructor writes the `stack` of the error it made.
            if let Some(Terminator::Return(made)) = &block.terminator
                && let Some((made_error, _)) = self.filled_error_stack(made)
                && !self.is_written_through(made_error)
            {
                index.mutated.insert(made_error);
            }
            if let Some(Terminator::Call {
                callee: Callee::Static(function_id, _),
                args,
                ..
            }) = &block.terminator
                && let Some(callee) = self
                    .mir
                    .functions
                    .get(usize::try_from(function_id.0).unwrap_or(usize::MAX))
            {
                for (arg, param) in args.iter().zip(&callee.params) {
                    if let Some(local) = self.local_lent_mutably_by(arg)
                        && self.parameter_needs_mutable_reference_in(callee, *param)
                    {
                        index.mutated.insert(local);
                    }
                }
            }
            if let Some(Terminator::Call {
                callee: Callee::Indirect(callee),
                args,
                ..
            }) = &block.terminator
            {
                index.mutated.extend(self.locals_lent_mutably(callee, args));
            }
        }
        index.repeat_reachable = repeat_reachable_blocks(self.function);
        index
    }

    /// Test hook: the locals written twice on some path.
    #[cfg(test)]
    pub(crate) fn assigned_again(&self) -> Vec<LocalId> {
        let again = locals_assigned_again(self.function);
        let locals = (0..self.function.locals.len()).filter_map(|id| u32::try_from(id).ok());
        locals
            .map(LocalId)
            .filter(|local| again.contains(*local))
            .collect()
    }

    /// Test hook: the indexed repeat-reachable blocks next to the per-block
    /// reference predicates' answer, both sorted.
    #[cfg(test)]
    pub(crate) fn repeat_reachable_against_reference(
        &self,
    ) -> (Vec<smelt_mir::BlockId>, Vec<smelt_mir::BlockId>) {
        let mut indexed: Vec<_> = self
            .local_write_index()
            .repeat_reachable
            .iter()
            .copied()
            .collect();
        indexed.sort_by_key(|block| block.0);
        let reference = self
            .function
            .blocks
            .iter()
            .map(|block| block.id)
            .filter(|block| {
                self.block_can_repeat(*block, &mut BlockIdSet::default())
                    || self.block_is_reached_from_repeating_region(*block)
            })
            .collect();
        (indexed, reference)
    }

    /// The locals an rvalue mutates in place, borrows mutably, or captures
    /// into a closure that needs shared access to them.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "single-shape recogniser: beyond `written_binding`, only a mutable-borrowing callback and a closure capture need a local mutable"
    )]
    fn rvalue_mutable_locals(&self, value: &Rvalue) -> Vec<LocalId> {
        let mut locals = Vec::new();
        if let Some(root) = written_binding(value)
            && !self.is_written_through(root)
        {
            locals.push(root);
        }
        match value {
            Rvalue::DictAssign { target, .. } | Rvalue::ListCallback { list: target, .. } => {
                if let Some(local) = target.local()
                    && self.rvalue_borrows_local_mutably(value, local)
                {
                    locals.push(local);
                }
            }
            Rvalue::Closure { id, .. } => {
                if let Some(closure) = self
                    .mir
                    .closures
                    .get(usize::try_from(id.0).unwrap_or(usize::MAX))
                {
                    locals.extend(
                        closure
                            .captures
                            .iter()
                            .filter(|capture| {
                                self.closure_capture_needs_shared_access(closure, capture)
                            })
                            .map(|capture| capture.source_local),
                    );
                }
            }
            Rvalue::ClosureCall { callee, args } => {
                locals.extend(self.locals_lent_mutably(callee, args));
            }
            _ => {}
        }
        locals
    }

    /// Whether `local` holds a container whose own methods write through a cell
    /// it shares: writing into it takes a shared reference, and no `mut`.
    pub(super) fn is_written_through(&self, local: LocalId) -> bool {
        self.local_decl(local)
            .is_ok_and(|decl| match self.mir.types.get(decl.ty) {
                Some(Type::Set(_) | Type::JsMap(..)) => true,
                Some(Type::Dict(key_ty, _)) => {
                    self.dict_uses_smelt_record(*key_ty) || self.dict_uses_js_key_map(*key_ty)
                }
                _ => false,
            })
    }

    /// The local whose binding a `&mut` borrow of the argument `arg` borrows
    /// mutably: the local itself, or the base of a field of a struct held by
    /// value (`&mut box_.items` borrows `box_`). A field of a reference record
    /// or class is reached through its shared cell, which needs no `mut`.
    fn local_lent_mutably_by(&self, arg: &Operand) -> Option<LocalId> {
        match arg.place()? {
            Place::Local(local) => Some(*local),
            Place::Field { base, .. } => {
                let base_ty = self.local_decl(*base).ok()?.ty;
                match self.mir.types.get(base_ty) {
                    Some(Type::Class { name, .. }) if self.context.is_reference_class(*name) => {
                        None
                    }
                    Some(Type::Class { .. }) => Some(*base),
                    _ => None,
                }
            }
            Place::Index { .. } | Place::Global { .. } => None,
        }
    }

    /// The locals a call of the function value `callee` passes to its `&mut`
    /// parameters (`FunctionType::mutable_params`).
    pub(super) fn locals_lent_mutably(&self, callee: &Operand, args: &[Operand]) -> Vec<LocalId> {
        let callee_ty = self.operand_ty(callee).ok();
        let Some(Type::Function(function)) = callee_ty.and_then(|ty| self.mir.types.get(ty)) else {
            return Vec::new();
        };
        args.iter()
            .enumerate()
            .filter(|(index, _)| self.param_passed_by_mut_ref(function, *index))
            .filter_map(|(_, arg)| arg.local())
            .collect()
    }

    /// Whether `local` is written by more than `writes` statements or mutated
    /// in place: the binding a conditional's two arms fold into
    /// (`let x = if c { a } else { b };`, two writes) needs `mut` exactly then.
    pub(super) fn local_written_beyond(&self, local: LocalId, writes: u32) -> bool {
        let index = self.local_write_index();
        index.writes.get(&local).copied().unwrap_or(0) > writes || index.mutated.contains(&local)
    }

    /// Returns whether the first Rust binding for `local` must be mutable.
    pub(super) fn local_binding_needs_mut(&self, local: LocalId) -> bool {
        // A parameter emitted as `&mut T` needs a mutable binding when it is
        // reborrowed into another mutable callback. Other structural values do
        // not need unconditional `mut`; the assignment and mutation analysis
        // below handles their actual writes.
        if self.function.params.contains(&local) && self.parameter_needs_mutable_reference(local) {
            return true;
        }
        if self.predeclared_locals.contains(&local)
            && (self.predeclared_local_needs_default(local).unwrap_or(true)
                || self
                    .local_may_be_used_before_assignment(local)
                    .unwrap_or(true))
        {
            return true;
        }
        if self.local_may_be_assigned_after_assignment(local) {
            return true;
        }
        if self.local_assignment_count(local) > 1 {
            return true;
        }
        let index = self.local_write_index();
        // Written by a statement AND by an unwind edge: a `finally`'s thrown
        // value is initialized before its `try` and overwritten when a throw
        // reaches the handler. (A `catch` binding is written by its unwind
        // edges alone, which all bind it once in their own handler code.)
        if index.unwind_written.contains(&local) && self.local_assignment_count(local) > 0 {
            return true;
        }
        // Written in place, borrowed mutably, captured for shared access, or
        // passed to a parameter emitted as `&mut T` (see `LocalWriteIndex`).
        if index.mutated.contains(&local) {
            return true;
        }
        // The repeating-region rule only forces `mut` when the binding's `let`
        // lives OUTSIDE the repeating region and is therefore reassigned across
        // iterations. A binding that reaches this point is assigned exactly
        // once (multi-assignment locals already returned `true` above via
        // `local_assignment_count`), so the only shape that still needs `mut`
        // is a *predeclared* local — one hoisted to function scope, whose `let`
        // sits outside the loop. A non-predeclared local instead emits its
        // `let` inline at the assignment site, re-running as a fresh binding
        // each iteration, and needs no `mut`.
        //
        // `block_is_reached_from_repeating_region` is deliberately kept
        // alongside `block_can_repeat`: the structured emitter can place a
        // MIR-diverging assignment textually inside `loop { .. }`, and Rust's
        // definite-assignment rules reject assigning an immutable hoisted local
        // from a loop body even when control flow always exits.
        // Under-approximating here would turn warnings into E0384/E0596 errors
        // in the generated crate, so the rule stays conservative.
        //
        // `block_can_repeat(b) || block_is_reached_from_repeating_region(b)`
        // is exactly "b lies on a cycle or is reachable from one", which the
        // index precomputes once ([`LocalWriteIndex::repeat_reachable`]):
        // asking it per assignment walked the rest of the function each time.
        self.predeclared_locals.contains(&local)
            && index.assign_blocks.get(&local).is_some_and(|blocks| {
                blocks
                    .iter()
                    .any(|block| index.repeat_reachable.contains(block))
            })
    }

    /// The function type a local's value carries in the EMITTED Rust, when the
    /// local receives the result of a call to a generated function.
    ///
    /// A generic callee's DECLARED return type keeps its type parameters, and the
    /// emitted signature spells the callback ABI from those: `make<T>(x: T) => (v:
    /// T) => boolean` is emitted as `fn make<T>(x: T) -> Rc<dyn Fn(&T) -> bool>`.
    /// The MIR type of the destination local is the INSTANTIATED return type,
    /// `(v: number) => boolean`, which has lost that provenance — asking
    /// [`FunctionEmitter::callback_param_is_shared_reference`] about `f64` answers
    /// "by value" while the value in hand is an `Rc<dyn Fn(&f64) -> bool>` (E0308).
    ///
    /// A call through such a local asks this instead, so the ABI question is
    /// answered where the ABI was decided — by the callee's own declaration —
    /// rather than by a substituted copy of it. Only the ABI question: argument
    /// coercion still runs against the local's own (instantiated) MIR types, which
    /// are the ones that describe the values.
    ///
    /// Restricted to a callee the crate emitted with REAL generics. That is the
    /// only case where the rendered ABI can disagree with MIR: such a callee spells
    /// its return from its own type parameters and the call site monomorphizes
    /// them, so the provenance is lost. A callee that erased its generics renders
    /// its return in MIR's own vocabulary, the destination's MIR type describes the
    /// value it actually holds, and the ordinary rendered-value adapter — which
    /// runs precisely because the two TypeIds differ there — has already fixed the
    /// shape. Firing on that case instead OVER-borrowed an already-adapted value.
    ///
    /// `None` whenever the local is not the destination of a static call, the
    /// callee erased its generics, or its declared return is not a function type;
    /// and when the call site already adapted the returned callable to the
    /// instantiated ABI ([`Self::bridged_callable_return`]), since the local's
    /// MIR type then describes the value it holds.
    pub(super) fn emitted_call_result_function_type(&self, local: LocalId) -> Option<FunctionType> {
        let (static_call, func_id, args) =
            self.function
                .blocks
                .iter()
                .find_map(|block| match &block.terminator {
                    Some(Terminator::Call {
                        callee: static_call @ Callee::Static(func_id, _),
                        args,
                        dest,
                        ..
                    }) if *dest == local => Some((static_call, *func_id, args)),
                    _ => None,
                })?;
        let callee = self
            .mir
            .functions
            .get(usize::try_from(func_id.0).unwrap_or(usize::MAX))?;
        if !self.context.is_generic_function(callee.id) {
            return None;
        }
        let dest_ty = self.local_decl(local).ok()?.ty;
        let source_ty = self
            .call_emitted_source_ty(static_call, args, dest_ty)
            .ok()?;
        if self
            .bridged_callable_return(static_call, args, (source_ty, dest_ty))
            .ok()?
            .is_some()
        {
            return None;
        }
        // A call whose instantiated return is a DIFFERENT function type from
        // the destination's (`isNot(isString)` instantiated at an erased `T`,
        // stored in a slot typed by the overload instance it is consumed at)
        // is adapted to the destination by the rendered-value adapter, which
        // builds an `Rc<dyn Fn(..)>` in the destination's own ABI.
        if let (Some(Type::Function(source)), Some(Type::Function(dest))) =
            (self.mir.types.get(source_ty), self.mir.types.get(dest_ty))
            && (source.params != dest.params || source.return_ty != dest.return_ty)
        {
            return None;
        }
        let signature_key = self.emitted_signature_key(callee).ok()?;
        let return_ty = self.emitted_function_return_type(&signature_key)?;
        match self.mir.types.get(return_ty) {
            Some(Type::Function(function)) => Some(function.clone()),
            _ => None,
        }
    }

    /// The DECLARED function type of a class's function-typed field, for a
    /// callee operand that reads one.
    ///
    /// A field read on a GENERIC class hands the call site the field's type with
    /// the class's type arguments already substituted, which erases the one
    /// thing the callee's ABI depends on: whether the declaration wrote a bare
    /// type parameter in that position. `class Chain<T> { next: (value: T) =>
    /// Chain<T> }` is emitted as `Rc<dyn Fn(&T) -> Chain<T>>`, because
    /// `param_type_is_by_shared_reference` answers TRUE for a type parameter —
    /// the ABI has to be the callee's, and only its declaration knows it. Rust
    /// instantiates that slot at `Fn(&f64)` for a `Chain<number>`, while MIR
    /// tells the call site the parameter is `f64`, which the same predicate
    /// answers FALSE for, so the argument was packed by value against a slot
    /// spelled `&`. That is E0308, and it is the `&(SmeltUnknown, RouterRoute)`
    /// family recorded in `hono-round30-types.md` (in git history).
    ///
    /// The rule: SUBSTITUTING A TYPE PARAMETER AT A CALL SITE DOES NOT CHANGE
    /// HOW THE CALLEE IS CALLED. The value is still rendered at the substituted
    /// type — that is what it has to be coerced to — but the ABI is asked of the
    /// declaration. The sibling [`Self::emitted_call_result_function_type`]
    /// answers the same question for a local that received a generic call's
    /// result.
    ///
    /// A temporary copied from a field holds the slot's function, and answers as
    /// the field does.
    ///
    /// `None` for anything else — a local holding a closure, an erased callee, a
    /// non-class base — which leaves the substituted types in charge as before.
    /// A non-generic class answers with a parameter list identical to the
    /// substituted one, so the lookup changes nothing where there is nothing to
    /// substitute.
    pub(super) fn class_field_declared_function_type(
        &self,
        callee: &Operand,
    ) -> Option<FunctionType> {
        let (base, field) = self.callee_slot_field(callee)?;
        let base_ty = self.local_decl(base).ok()?.ty;
        // A temporary that cannot hold the slot as it is was given the function
        // at its own type (`slot_copy_at_local_abi`).
        if callee.local().is_some() && self.slot_is_erased_apart(base_ty, field, callee).ok()? {
            return None;
        }
        let Type::Class { name, .. } = self.mir.types.get(base_ty)? else {
            return None;
        };
        // `Type::Class` names a generated NOMINAL type, which is a class or an
        // interface record: both carry function-typed slots and both are
        // instantiated at their type arguments, so both have a declaration to
        // ask. Hono reaches this through the interface side — `Router<T>`
        // declares `add(method, path, handler: T)` and is instantiated at
        // `Router<[unknown, RouterRoute]>`.
        // A slot a nested ancestor level stores is declared there
        // (`record_slot_abi`), at that level's own type parameters.
        let storing_class = self.nested_slot_level(*name, field).unwrap_or(*name);
        let declared_ty = crate::classes::find_class(self.mir, storing_class)
            .and_then(|class| {
                self.class_fields(class)
                    .into_iter()
                    .find(|candidate| candidate.name == field)
                    .map(|candidate| candidate.ty)
            })
            .or_else(|| {
                let interface = self
                    .mir
                    .interfaces
                    .iter()
                    .find(|interface| interface.name == *name)?;
                interface
                    .fields
                    .iter()
                    .find(|candidate| candidate.name == field)
                    .map(|candidate| candidate.ty)
            })?;
        let Type::Function(declared_function) = self.mir.types.get(declared_ty)? else {
            return None;
        };
        Some(declared_function.clone())
    }

    /// Count direct assignments to a MIR local (binding a dict entry's value
    /// to `current` counts as one).
    pub(super) fn local_assignment_count(&self, local: LocalId) -> usize {
        self.local_write_index()
            .assignments
            .get(&local)
            .copied()
            .unwrap_or(0)
    }

    /// Returns whether the first MIR access to a local reads the previous value.
    pub(super) fn local_first_access_is_read(&self, local: LocalId) -> bool {
        for block in &self.function.blocks {
            for statement in &block.statements {
                match statement {
                    Statement::Assign { dest, value } => {
                        if value.reads_local(local) {
                            return true;
                        }
                        if *dest == local {
                            return false;
                        }
                    }
                    Statement::AssignPlace { place, value } => {
                        if place.target_reads_local(local) || value.reads_local(local) {
                            return true;
                        }
                        if matches!(place, Place::Local(candidate) if *candidate == local) {
                            return false;
                        }
                    }
                    // Evaluation order: container, key and seed are read first,
                    // then `current` is bound, then the stored rvalue runs.
                    Statement::DictEntryUpdate {
                        base,
                        index,
                        default,
                        current,
                        value,
                    } => {
                        if *base == local || index.reads_local(local) || default.reads_local(local)
                        {
                            return true;
                        }
                        if *current == local {
                            return false;
                        }
                        if value.reads_local(local) {
                            return true;
                        }
                    }
                    Statement::StorageLive(_) => {}
                }
            }
            if block
                .terminator
                .as_ref()
                .is_some_and(|terminator| terminator.reads_local(local))
            {
                return true;
            }
        }
        false
    }

    /// Return whether some control-flow path writes to `local` after it already
    /// has a value. Immutable Rust locals can be initialized from sibling
    /// branches, but any second assignment on one path requires `mut`.
    pub(super) fn local_may_be_assigned_after_assignment(&self, local: LocalId) -> bool {
        // The walk below can only answer `true` at a write, so a local with no
        // statement write (a call destination, say) is answered from
        // the index without walking every path of the function.
        let index = self.local_write_index();
        let Some(writes) = index.writes.get(&local) else {
            return false;
        };
        let assigned = self.function.params.contains(&local);
        // One write that no path can reach twice cannot be a second assignment,
        // and answering here keeps this lookup from walking the whole function
        // for every local of a straight-line body.
        if *writes == 1
            && !assigned
            && index
                .last_write_block
                .get(&local)
                .is_some_and(|block| !index.repeat_reachable.contains(block))
        {
            return false;
        }
        index
            .assigned_again
            .get_or_init(|| locals_assigned_again(self.function))
            .contains(local)
    }

    /// Returns whether evaluating `value` mutates `local` in-place.
    ///
    /// The receiver may be an index place rather than a bare local
    /// (`base[key].push(x)`, the form `smelt_mir::opt::DictEntryInPlaceMutation`
    /// produces): that mutates the CONTAINER in place, so the container is the
    /// local whose binding must be mutable.
    pub(super) fn rvalue_mutates_local(&self, value: &Rvalue, local: LocalId) -> bool {
        written_binding(value) == Some(local)
    }
}

/// The rvalue `statement` assigns to the compiler temporary `temp`, if it is an
/// `Assign` of it.
///
/// The single-assignment scans over temporaries count these. A temporary is
/// never the target of an `AssignPlace` (a projected write names a container,
/// a whole-binding one a user binding), and the scalar `current` a fused
/// `DictEntryUpdate` binds is the entry's value rather than a forwarded rvalue,
/// so neither is an assignment these scans could follow.
pub(super) fn temp_assigned_value(statement: &Statement, temp: LocalId) -> Option<&Rvalue> {
    match statement {
        Statement::Assign { dest, value } if *dest == temp => Some(value),
        Statement::Assign { .. }
        | Statement::AssignPlace { .. }
        | Statement::DictEntryUpdate { .. }
        | Statement::StorageLive(_) => None,
    }
}

impl FunctionEmitter<'_> {
    /// Returns whether rendering an rvalue needs a mutable borrow of `local`.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "single-shape recogniser: only an object spread target and a list of callbacks borrow their local mutably"
    )]
    pub(super) fn rvalue_borrows_local_mutably(&self, value: &Rvalue, local: LocalId) -> bool {
        match value {
            Rvalue::DictAssign { target, .. } if target.local() == Some(local) => {
                let Ok(target_ty) = self.operand_ty(target) else {
                    return false;
                };
                let Some(Type::Dict(key_ty, _)) = self.mir.types.get(target_ty) else {
                    return false;
                };
                // Only an `IndexMap` extends through a mutable receiver.
                !self.dict_uses_smelt_record(*key_ty) && !self.dict_uses_js_key_map(*key_ty)
            }
            Rvalue::ListCallback { list, .. } if list.local() == Some(local) => {
                let Ok(list_ty) = self.operand_ty(list) else {
                    return false;
                };
                matches!(
                    self.mir.types.get(list_ty),
                    Some(Type::List(item)) if matches!(self.mir.types.get(*item), Some(Type::Function(_)))
                )
            }
            _ => false,
        }
    }

    /// Whether a predeclared shared-capture local can have its cell created at
    /// its one assignment instead of being seeded at function entry.
    ///
    /// A captured local lives in an `Rc<RefCell<T>>` that closures clone. Creating
    /// that cell at entry around `T`'s default would build (and drop) a whole
    /// placeholder instance per call for a class, only to overwrite it a few
    /// statements later. When the local has exactly one write, a plain `Assign` in
    /// a block that cannot repeat (so it runs at most once and the cell is never
    /// re-created under a closure that already shares it), is not a parameter or
    /// an unwind target, and the definite-assignment walk finds no read before it,
    /// the cell is declared uninitialized and the assignment creates it. Rust's
    /// own initialization check then guards the emitted code as well.
    pub(super) fn capture_cell_created_at_assignment(
        &self,
        local: LocalId,
    ) -> Result<bool, EmitError> {
        if self.function.params.contains(&local) || self.is_base_initializer_receiver(local) {
            return Ok(false);
        }
        let index = self.local_write_index();
        if index.unwind_written.contains(&local)
            || index.writes.get(&local).copied().unwrap_or(0) != 1
            || index.assignments.get(&local).copied().unwrap_or(0) != 1
        {
            return Ok(false);
        }
        let Some([block]) = index.assign_blocks.get(&local).map(Vec::as_slice) else {
            return Ok(false);
        };
        if index.repeat_reachable.contains(block) {
            return Ok(false);
        }
        Ok(!self.local_may_be_used_before_assignment(local)?)
    }

    /// The closure each local holds, computed once per function.
    pub(super) fn closure_definitions(&self) -> &HashMap<LocalId, smelt_mir::ClosureId> {
        self.caches
            .closure_definitions
            .get_or_init(|| closure_definitions(self.function))
    }

    /// Whether `operand`, read in a body with the locals `locals`, is a handle
    /// that shares its storage (`shared_storage`). An [`Rvalue::StoreBack`] of any
    /// other value writes the object it is stored into.
    pub(super) fn is_handle(&self, locals: &[LocalDecl], operand: &Operand) -> bool {
        operand
            .local()
            .and_then(|local| crate::classify::declared_local_type(locals, local))
            .is_some_and(|ty| smelt_mir::shared_storage::is_shared_handle(&self.mir.types, ty))
    }

    /// Whether `operand` is the getter of an object literal's property
    /// (`Rvalue::AccessorFunction`), not a function value the property holds.
    pub(super) fn is_literal_getter(&self, operand: &Operand) -> bool {
        let getters = self.caches.literal_getters.get_or_init(|| {
            self.function
                .blocks
                .iter()
                .flat_map(|block| &block.statements)
                .filter_map(|statement| {
                    if let Statement::Assign {
                        dest,
                        value:
                            Rvalue::AccessorFunction {
                                half: smelt_hir::AccessorHalf::Get,
                                ..
                            },
                    } = statement
                    {
                        Some(*dest)
                    } else {
                        None
                    }
                })
                .collect()
        });
        operand
            .local()
            .is_some_and(|local| getters.contains(&local))
    }

    /// Returns whether `local` may be read before a real MIR assignment.
    pub(super) fn local_may_be_used_before_assignment(
        &self,
        local: LocalId,
    ) -> Result<bool, EmitError> {
        if let Some(found) = self.caches.use_before_assignment.get() {
            return Ok(found.contains(&local));
        }
        let found = self.locals_used_before_assignment()?;
        Ok(self
            .caches
            .use_before_assignment
            .get_or_init(|| found)
            .contains(&local))
    }

    /// The locals some path from the entry reads before assigning them.
    ///
    /// One forward pass to the least fixpoint over the set of locals each
    /// block may start with unassigned (a union at joins), so a function of
    /// `n` blocks and locals is not walked once per local. A parameter starts
    /// assigned; a call's result is assigned on every edge out of it.
    fn locals_used_before_assignment(&self) -> Result<HashSet<LocalId>, EmitError> {
        let mut entry_state = LocalSet::all(self.function.locals.len());
        for param in &self.function.params {
            entry_state.remove(*param);
        }
        // Blocks are revisited in reverse postorder, so each is stepped once
        // all its forward predecessors are, and only a loop's back edges
        // send the walk round again.
        let graph = FlowGraph::of_terminators(&self.function.blocks, self.function.entry.index());
        let order: Vec<smelt_mir::BlockId> = graph
            .reverse_post_order()
            .into_iter()
            .filter_map(|index| Some(self.function.blocks.get(index)?.id))
            .collect();
        let position: HashMap<smelt_mir::BlockId, usize> = order
            .iter()
            .enumerate()
            .map(|(index, block)| (*block, index))
            .collect();
        let mut states: HashMap<smelt_mir::BlockId, LocalSet> = HashMap::new();
        states.insert(self.function.entry, entry_state);
        let mut pending: std::collections::BTreeSet<usize> = std::collections::BTreeSet::new();
        pending.extend(position.get(&self.function.entry).copied());
        let mut found = HashSet::new();
        while let Some(at) = pending.pop_first() {
            let Some(block_id) = order.get(at).copied() else {
                continue;
            };
            let Some(mut state) = states.get(&block_id).cloned() else {
                continue;
            };
            let block = self.block(block_id)?;
            let mut read = |unassigned: &LocalSet, local: LocalId| {
                if unassigned.contains(local) {
                    found.insert(local);
                }
            };
            for statement in &block.statements {
                match statement {
                    Statement::Assign { dest, value } => {
                        value.read_locals(|local| read(&state, local));
                        state.remove(*dest);
                    }
                    Statement::AssignPlace { place, value } => {
                        if !matches!(place, Place::Local(_)) {
                            place.read_locals(&mut |local| read(&state, local));
                        }
                        value.read_locals(|local| read(&state, local));
                        if let Place::Local(target) = place {
                            state.remove(*target);
                        }
                    }
                    Statement::DictEntryUpdate {
                        base,
                        index,
                        default,
                        current,
                        value,
                    } => {
                        read(&state, *base);
                        index.read_locals(&mut |local| read(&state, local));
                        default.read_locals(&mut |local| read(&state, local));
                        state.remove(*current);
                        value.read_locals(&mut |local| read(&state, local));
                    }
                    Statement::StorageLive(_) => {}
                }
            }
            let Some(terminator) = &block.terminator else {
                continue;
            };
            terminator.read_locals(|local| read(&state, local));
            if let Terminator::Call { dest, .. } | Terminator::Await { dest, .. } = terminator {
                state.remove(*dest);
            }
            for successor in terminator.successors() {
                let changed = if let Some(known) = states.get_mut(&successor) {
                    known.union(&state)
                } else {
                    states.insert(successor, state.clone());
                    true
                };
                if changed {
                    pending.extend(position.get(&successor).copied());
                }
            }
        }
        Ok(found)
    }
}

/// Per-local write facts for one function, gathered in a single pass.
///
/// Answers the mutability queries from one scan, so emitting a body of `n`
/// locals is not O(n²): a module of a few hundred nested calls would otherwise
/// spend most of its codegen time rescanning blocks.
#[derive(Debug, Default)]
pub(super) struct LocalWriteIndex {
    /// Writes per local: `Assign` destinations, whole-local
    /// `AssignPlace` targets and `DictEntryUpdate` bindings. A local absent
    /// here is never written by a statement.
    writes: HashMap<LocalId, u32>,
    /// The block of each local's last statement write, which for a local written
    /// once is its only one.
    last_write_block: HashMap<LocalId, smelt_mir::BlockId>,
    /// Direct assignments per local.
    assignments: HashMap<LocalId, usize>,
    /// Blocks holding an `Assign` to the local or a `DictEntryUpdate` binding
    /// it, for the predeclared-in-a-loop rule.
    assign_blocks: HashMap<LocalId, Vec<smelt_mir::BlockId>>,
    /// Locals that need a mutable binding wherever they are declared: an
    /// `AssignPlace` target or field/index base, a dict entry-update base, an
    /// in-place mutation root, a mutable borrow, a closure capture needing
    /// shared access, or an argument to a `&mut T` parameter.
    mutated: HashSet<LocalId>,
    /// Locals some closure in the function captures with shared access
    /// (`closure_capture_needs_shared_access`), whatever the closure's own
    /// destination.
    pub(super) shared_capture_locals: HashSet<LocalId>,
    /// The operations that write a closure in place of its variable
    /// ([`local_use::inlined_callback_operands`]), by that variable: where
    /// each is, `None` for one that writes it where it runs more than once.
    pub(super) callbacks_in_place: HashMap<LocalId, Vec<Option<StatementPlace>>>,
    /// Blocks that lie on a CFG cycle or are reachable from one: the blocks
    /// for which `block_can_repeat || block_is_reached_from_repeating_region`
    /// holds (see [`repeat_reachable_blocks`]).
    repeat_reachable: HashSet<smelt_mir::BlockId>,
    /// Locals an unwind edge writes: the handler local of a `Call` or `Await`
    /// terminator, which receives the thrown value.
    unwind_written: HashSet<LocalId>,
    /// Locals some path writes with a statement after it assigned them; see
    /// [`locals_assigned_again`].
    assigned_again: std::cell::OnceCell<LocalSet>,
    /// Locals with a [`Statement::StorageLive`]: a binding declared in a loop
    /// that a closure captures, whose shared capture cell is replaced by a
    /// fresh one each time the declaration runs, so the cell's own Rust
    /// binding is reassigned.
    pub(super) storage_live: HashSet<LocalId>,
}

/// The blocks of `function` that lie on a cycle, or are reachable from a block
/// that does.
fn repeat_reachable_blocks(function: &MirFunction) -> HashSet<smelt_mir::BlockId> {
    // `flow_successors`: a `yield` inside a `try` resumes into its handler or
    // cleanup block, which the emitter inlines at the `yield`, so a handler
    // that continues an enclosing loop lies on that loop's cycle.
    let targets = |block| {
        flow_successors(block)
            .into_iter()
            .map(smelt_mir::BlockId::index)
    };
    let successors = function.blocks.iter().map(|block| targets(block).collect());
    let graph = FlowGraph::new(function.entry.index(), successors.collect());
    let cyclic = graph.on_cycle().into_iter().enumerate();
    let starts = cyclic.filter_map(|(block, is_cyclic)| is_cyclic.then_some(block));
    graph
        .post_order(starts)
        .into_iter()
        .filter_map(|index| Some(function.blocks.get(index)?.id))
        .collect()
}

/// The locals of `function` that a statement on some path writes after an
/// earlier statement of that path, or the call (a parameter), assigned them.
///
/// One walk for all of them: the locals assigned on some path into each block
/// grow until they settle, and a write of one already among them is a second.
fn locals_assigned_again(function: &MirFunction) -> LocalSet {
    let mut again = LocalSet::default();
    let mut on_entry: Vec<Option<LocalSet>> = vec![None; function.blocks.len()];
    let mut parameters = LocalSet::default();
    for param in &function.params {
        parameters.insert(*param);
    }
    if let Some(entry) = on_entry.get_mut(function.entry.index()) {
        *entry = Some(parameters);
    }
    let mut pending = vec![function.entry];
    while let Some(id) = pending.pop() {
        let Some(block) = function.blocks.get(id.index()) else {
            continue;
        };
        let Some(mut assigned) = on_entry.get(id.index()).cloned().flatten() else {
            continue;
        };
        for statement in &block.statements {
            if let Statement::Assign { dest: written, .. }
            | Statement::AssignPlace {
                place: Place::Local(written),
                ..
            }
            | Statement::DictEntryUpdate {
                current: written, ..
            } = statement
            {
                if assigned.contains(*written) {
                    again.insert(*written);
                }
                assigned.insert(*written);
            }
        }
        for successor in block.terminator.iter().flat_map(Terminator::successors) {
            let Some(entry) = on_entry.get_mut(successor.index()) else {
                continue;
            };
            let grew = if let Some(known) = entry {
                known.union(&assigned)
            } else {
                *entry = Some(assigned.clone());
                true
            };
            if grew {
                pending.push(successor);
            }
        }
    }
    again
}

/// Add one to `local`'s write count.
fn bump_u32(counts: &mut HashMap<LocalId, u32>, local: LocalId) {
    let count = counts.entry(local).or_default();
    *count = count.saturating_add(1);
}

/// Add one to `local`'s assignment count.
fn bump_usize(counts: &mut HashMap<LocalId, usize>, local: LocalId) {
    let count = counts.entry(local).or_default();
    *count = count.saturating_add(1);
}
