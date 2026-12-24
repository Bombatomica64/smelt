//! Structured control flow: blocks, statements and terminators, with assignment,
//! call, switch and loop emission in the child modules.

use super::catch_region::RegionStart;
use super::flow_state::{Flow, LoopJump};
use super::*;
use crate::emitter::union::union_name;
use crate::rust::RustExpr;

mod assign;
mod calls;
mod cfg_paths;
mod loop_exit_join;
mod loops;
mod switch;

/// Describes how the successor blocks of a terminator must be rendered.
///
/// Structured emission has exactly two contexts. At the top level a successor is
/// simply the next region and is emitted with [`FunctionEmitter::emit_block`].
/// Inside a generated Rust `loop`, the same successor may instead be the loop
/// header — a back edge, which must render as `continue` — or the loop's exit
/// block, which must render as `break`.
///
/// A `try`/`catch` in a loop body reaches the loop header from inside the
/// `Ok`/`Err` continuations of the throwing-call and throwing-`await` emitters,
/// so hardcoding `emit_block` there would re-emit the whole loop header and
/// body inside the arm, recursively, until the block-depth cap
/// (`ControlFlowState::enter_block`) stopped it. Threading this enum through
/// is what turns those back edges into `continue`.
pub(super) enum Continuation<'a> {
    /// Emit the successor as an ordinary structured region.
    Block,
    /// Emit the successor as part of the body of an enclosing generated `loop`.
    InLoop {
        /// The loop header; an edge to it is a back edge and renders as `continue`.
        continue_target: smelt_mir::BlockId,
        /// The loop's exit block; an edge to it renders as `break`.
        break_target: Option<smelt_mir::BlockId>,
        /// Blocks already rendered on the current path, to stop unstructured cycles.
        visited: &'a BlockIdSet,
    },
    /// Emit the successor inside a Rust closure body.
    ///
    /// Closure bodies are rendered by their own recursive emitter
    /// ([`FunctionEmitter::emit_closure_block_inner`]) because a closure block can
    /// end as a Rust tail expression and its `Return` handling differs. Routing
    /// the throwing-terminator emitters through this variant lets a closure body
    /// reuse them verbatim instead of growing a second copy of their coercion
    /// logic that could drift.
    Closure {
        /// Blocks currently on the closure emitter's emission stack.
        active: &'a [smelt_mir::BlockId],
        /// Block at which emission stops (the enclosing loop header, if any).
        stop: Option<smelt_mir::BlockId>,
        /// Whether emission is inside a generated `loop`, which forces a MIR
        /// `Return` to render as an explicit `return` rather than a tail value.
        in_loop: bool,
    },
    /// Emit the successor as part of a forward region that ends at a join block.
    ///
    /// This is the non-loop sibling of [`Continuation::InLoop`]: an `if`/`else`
    /// arm or a `finally` cleanup region is also emitted "until a goto to a stop
    /// target", but that stop target is a forward join the caller emits once
    /// *after* the region, not a loop header. An edge to it therefore renders as
    /// nothing (the region simply ends), never as `continue` — which outside a
    /// loop is rustc E0268.
    Region {
        /// The join block at which the region ends; an edge to it renders nothing.
        stop: smelt_mir::BlockId,
        /// Blocks already rendered on the current path, to stop unstructured cycles.
        visited: &'a BlockIdSet,
    },
}

/// What the stop block of an [`FunctionEmitter::emit_block_until_goto`] region
/// means, and therefore how edges leaving the region are rendered.
///
/// The same region emitter serves two structurally different shapes, and the
/// difference decides whether `continue`/`break` are legal Rust at all:
///
/// * [`RegionExit::LoopBody`] — the region is the body of a generated `loop`.
///   The stop block is the loop header, so an edge to it is the back edge and
///   renders as `continue`; an edge to `break_block` renders as `break`.
/// * [`RegionExit::Join`] — the region is a forward arm (an `if`/`else` branch,
///   a `finally` cleanup) that ends at a join block the caller emits once after
///   the region. There is no enclosing loop, so an edge to the stop block just
///   ends the region and no edge may render as `continue` or `break`.
///
/// Carrying the break target *inside* the loop variant is what makes the two
/// shapes impossible to confuse: a loop region cannot be described without its
/// exit, and a join region cannot name one.
#[derive(Clone, Copy)]
pub(super) enum RegionExit {
    /// The region is a generated `loop` body.
    LoopBody {
        /// The loop's exit block; an edge to it renders as `break`. `None` when
        /// the caller reached this region through a path that has no single
        /// structural exit block (the loop is still there, so `continue` stays
        /// legal; there is simply no edge that renders as `break`).
        break_block: Option<smelt_mir::BlockId>,
    },
    /// The region is a forward arm ending at the caller's join block.
    Join,
}

impl RegionExit {
    /// Returns the loop exit block, or `None` for a forward join region.
    ///
    /// Region emission shares one body for both shapes; this adapts the variant
    /// back to the `Option<BlockId>` break target that shared body threads
    /// through to the loop-only helpers.
    pub(super) fn break_target(self) -> Option<smelt_mir::BlockId> {
        match self {
            Self::LoopBody { break_block } => break_block,
            Self::Join => None,
        }
    }

    /// Returns the [`Continuation`] the throwing-call and throwing-`await`
    /// emitters must use for a region ending at `stop`.
    ///
    /// A throwing terminator splits the region into `Ok`/`Err` arms whose
    /// successors are emitted through [`FunctionEmitter::emit_continuation`].
    /// Those successors live in exactly the region described by `self`, so the
    /// continuation has to agree with it: inside a loop body an edge to `stop`
    /// is the back edge (`continue`), inside a forward arm it is the end of the
    /// arm (nothing at all).
    pub(super) fn continuation(
        self,
        stop: smelt_mir::BlockId,
        visited: &BlockIdSet,
    ) -> Continuation<'_> {
        match self {
            Self::LoopBody { break_block } => Continuation::InLoop {
                continue_target: stop,
                break_target: break_block,
                visited,
            },
            Self::Join => Continuation::Region { stop, visited },
        }
    }
}

impl FunctionEmitter<'_> {
    /// Emits a basic block's statements and terminator.
    ///
    /// Emission recurses once per successor, so a straight-line function of
    /// `n` blocks is `n` frames deep. The guard below only exists to stop a
    /// cyclic region from recursing forever, so it scales with the function: a
    /// fixed cap would refuse any long straight-line body. The stack grows on
    /// demand so a long body cannot overflow it instead.
    pub(super) fn emit_block(&self, block: &BasicBlock, out: &mut String) -> Result<(), EmitError> {
        // The innermost loop's own header, latch and exit are jumps here too: a
        // walker that ends an iteration itself never asks for the block, and
        // emitting it would write the loop again inside its own body.
        if self.emit_open_catch_jump(block.id, out) {
            return Ok(());
        }
        if let Some(jump) = self.flow.open_loop_jump(block.id) {
            return self.emit_loop_jump(jump, out);
        }
        let limit = self.function.blocks.len().saturating_mul(2).max(16);
        // Past this structural bound emission is re-entering a cycle it did
        // not structure. Writing a default `return` in place of the rest of the
        // body would be a silent miscompile, so it is an error.
        let Some(_depth) = self.flow.enter_block(limit) else {
            return Err(
                self.unstructured_control_flow(format!("block emission exceeds {limit} levels"))
            );
        };
        stacker::maybe_grow(256 * 1024, 4 * 1024 * 1024, || {
            self.emit_block_body(block, out)
        })
    }

    /// Emits `block` as a whole structured region and answers how its rendered
    /// tail ends.
    ///
    /// The answer is the [`Flow`] the region's last emitted terminator recorded
    /// (see `flow_state::ControlFlowState`); callers that need it take it from
    /// here instead of reading the emitter's register after the fact.
    pub(super) fn emit_region_flow(
        &self,
        block: &BasicBlock,
        out: &mut String,
    ) -> Result<Flow, EmitError> {
        self.emit_block(block, out)?;
        Ok(self.flow.last_flow())
    }

    /// Emits a `while` loop headed by `block`, then the region after it at
    /// `else_block`. The body runs from `then_block` up to the header, or up to
    /// `latch_block`, whose statements then close each iteration.
    fn emit_while_region(
        &self,
        block: &BasicBlock,
        cond: &str,
        cond_statement_idx: usize,
        then_block: smelt_mir::BlockId,
        latch_block: Option<smelt_mir::BlockId>,
        else_block: smelt_mir::BlockId,
        out: &mut String,
    ) -> Result<(), EmitError> {
        let then = self.block(then_block)?;
        let latch = latch_block.map(|latch| self.block(latch)).transpose()?;
        let else_ = self.block(else_block)?;
        let loop_declared = self.declared_scope();
        let exit_join = self.loop_exit_join(block.id, else_block, None);
        let open_loop = self.flow.open_loop(
            block.id,
            latch_block,
            Some(else_block),
            exit_join,
            out.len(),
        );
        self.open_while_loop(block, cond, cond_statement_idx, out)?;
        self.emit_block_until_goto(
            then,
            latch_block.unwrap_or(block.id),
            RegionExit::LoopBody {
                break_block: Some(else_block),
            },
            out,
        )?;
        if let Some(latch) = latch {
            for statement in &latch.statements {
                self.emit_statement(statement, out)?;
            }
        }
        out.push_str("    }\n");
        let used_join = open_loop.close(out);
        loop_declared.close();
        let next = self.emit_loop_exit_region(used_join, else_block, out)?;
        self.emit_block(
            if next == else_block {
                else_
            } else {
                self.block(next)?
            },
            out,
        )
    }

    /// Emits a basic block after recursion-depth accounting has been applied.
    fn emit_block_body(&self, block: &BasicBlock, out: &mut String) -> Result<(), EmitError> {
        if self.emit_catch_region(block, RegionStart::Block, &Continuation::Block, out)? {
            return Ok(());
        }
        if let Some(plan) = self.enumeration().filter(|plan| plan.header == block.id)
            && let Some(Terminator::Switch {
                then_block,
                else_block,
                ..
            }) = &block.terminator
        {
            let scope = self.declared_scope();
            let open = self
                .flow
                .open_loop(block.id, None, Some(*else_block), None, out.len());
            out.push_str(&format!(
                "    for ({}, {}) in {}.borrow().iter().enumerate() {{\n",
                self.local_name(plan.index)?,
                self.local_name(plan.item)?,
                self.local_value(plan.list)?.tight()
            ));
            self.emit_block_until_goto(
                self.block(*then_block)?,
                block.id,
                RegionExit::LoopBody {
                    break_block: Some(*else_block),
                },
                out,
            )?;
            out.push_str("    }\n");
            let _ = open.close(out);
            scope.close();
            return self.emit_block(self.block(*else_block)?, out);
        }
        if let Some((cond, repeat_block, exit_block, repeat_when_true)) =
            self.do_while_body(block)?
        {
            let repeated = self.block(repeat_block)?;
            let exit = self.block(exit_block)?;
            let loop_declared = self.declared_scope();
            let exit_join = self.loop_exit_join(block.id, exit_block, None);
            let open_loop =
                self.flow
                    .open_loop(block.id, None, Some(exit_block), exit_join, out.len());
            out.push_str("    loop {\n");
            for statement in &block.statements {
                self.emit_statement_for_block(block, statement, out)?;
            }
            if repeat_when_true {
                out.push_str(&format!("    if !({cond}) {{ break; }}\n"));
            } else {
                out.push_str(&format!("    if {cond} {{ break; }}\n"));
            }
            self.emit_block_until_goto(
                repeated,
                block.id,
                RegionExit::LoopBody {
                    break_block: Some(exit_block),
                },
                out,
            )?;
            out.push_str("    }\n");
            let used_join = open_loop.close(out);
            loop_declared.close();
            let next = self.emit_loop_exit_region(used_join, exit_block, out)?;
            return self.emit_block(
                if next == exit_block {
                    exit
                } else {
                    self.block(next)?
                },
                out,
            );
        }

        if let Some((cond, then_block, else_block, cond_statement_idx)) =
            self.while_header(block)?
        {
            return self.emit_while_region(
                block,
                &cond,
                cond_statement_idx,
                then_block,
                None,
                else_block,
                out,
            );
        }

        if let Some((cond, then_block, latch_block, else_block, cond_statement_idx)) =
            self.while_header_with_latch(block)?
        {
            return self.emit_while_region(
                block,
                &cond,
                cond_statement_idx,
                then_block,
                Some(latch_block),
                else_block,
                out,
            );
        }

        if self.heads_natural_loop(block) {
            return match self.emit_natural_loop(block, None, out)? {
                Some(next) => self.emit_block(self.block(next)?, out),
                None => Ok(()),
            };
        }

        for statement in &block.statements {
            self.emit_statement_for_block(block, statement, out)?;
        }
        self.emit_block_terminator(block, out)
    }

    /// Emits the terminator of `block`, whose statements are written, and the
    /// region after it.
    pub(super) fn emit_block_terminator(
        &self,
        block: &BasicBlock,
        out: &mut String,
    ) -> Result<(), EmitError> {
        if self.emit_catch_region(block, RegionStart::Terminator, &Continuation::Block, out)?
            || self.emit_raising_switch(block, &Continuation::Block, out)?
        {
            return Ok(());
        }
        let Some(terminator) = &block.terminator else {
            return Err(EmitError::new("basic block has no terminator"));
        };
        self.emit_terminator(block.id, terminator, out)
    }

    /// Emits a statement unless it is a dead narrowing cast before an unknown return.
    pub(super) fn emit_statement_for_block(
        &self,
        block: &BasicBlock,
        statement: &Statement,
        out: &mut String,
    ) -> Result<(), EmitError> {
        if self.statement_is_dead_unknown_return_cast(block, statement)? {
            return Ok(());
        }
        self.emit_statement(statement, out)
    }

    /// Returns whether a statement only narrows an unknown value immediately returned as unknown.
    fn statement_is_dead_unknown_return_cast(
        &self,
        block: &BasicBlock,
        statement: &Statement,
    ) -> Result<bool, EmitError> {
        if self.mir.types.get(self.function.return_ty) != Some(&Type::Unknown) {
            return Ok(false);
        }
        let Statement::Assign {
            dest,
            value: Rvalue::UnknownCast { value, .. },
        } = statement
        else {
            return Ok(false);
        };
        if self.mir.types.get(self.operand_ty(value)?) != Some(&Type::Unknown) {
            return Ok(false);
        }
        Ok(matches!(
            &block.terminator,
            Some(Terminator::Return(
                Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local))
            )) if local == dest
        ))
    }

    /// Emits a single statement.
    pub(super) fn emit_statement(
        &self,
        statement: &Statement,
        out: &mut String,
    ) -> Result<(), EmitError> {
        if statement
            .defs()
            .is_some_and(|local| self.enumeration().is_some_and(|plan| plan.replaces(local)))
        {
            return Ok(());
        }
        let _type_param_free = self.trial_boundary_for_statement(statement)?;
        match statement {
            Statement::Assign { dest, value } => {
                // A member read a later erased call invokes snapshots its
                // receiver first, while the base is live.
                if let Some(snapshot) = self.receiver_snapshot_statement(*dest)? {
                    out.push_str(&snapshot);
                }
                // The payload of a `throw` is built at the throw site instead of
                // being staged in a temporary; see `emitter::throw`.
                if self.is_folded_throw_payload(*dest) {
                    return Ok(());
                }
                let local = self.local_decl(*dest)?;
                let name = self.local_name(*dest)?;
                if matches!(value, Rvalue::Closure { .. })
                    && (!self.closure_binding_is_read(*dest)?
                        || self.borrowed_selector(*dest)?.is_some())
                {
                    return Ok(());
                }
                // Discarding the result of Map.set must not leave a second
                // handle alive until the end of the function.
                if let Rvalue::DictSet {
                    dict,
                    key,
                    value: stored,
                } = value
                    && self.discarded_map_result(*dest)?
                {
                    if let Some((insert, _)) = self.dict_insert(dict, key, stored, local.ty)? {
                        out.push_str(&format!("    {insert};\n"));
                    }
                    return Ok(());
                }
                // An append to a module variable, and the store in front of one,
                // leave no value (`smelt_mir::opt::AppendInPlace`).
                if let Rvalue::GlobalTextPush { global, piece } = value {
                    let append = self.global_text_push_statement(*global, piece)?;
                    out.push_str(&format!("    {append}\n"));
                    self.mark_local_declared(*dest);
                    return Ok(());
                }
                if let Rvalue::GlobalSet {
                    global,
                    value: stored,
                } = value
                    && matches!(self.mir.types.get(local.ty), Some(Type::None(_)))
                    && !matches!(
                        self.mir.types.get(self.global_ty(*global)?),
                        Some(Type::None(_))
                    )
                {
                    let text = self.value_at_type(stored, self.global_ty(*global)?)?;
                    out.push_str(&format!(
                        "    {};\n",
                        self.global_store_text(*global, &text)
                    ));
                    self.mark_local_declared(*dest);
                    return Ok(());
                }
                // A UNIT-typed slot read is a touch: it only forces the slot's
                // lazy initializer (the module body touching a lifted binding at
                // its declaration so the initializer runs in source order; see
                // the frontend's `force_module_slot_init`). Touch the cell
                // without cloning or binding its value.
                // (A slot that itself holds a unit value keeps the ordinary
                // read.)
                if let Rvalue::GlobalGet { global } = value
                    && matches!(self.mir.types.get(local.ty), Some(Type::None(_)))
                    && !matches!(
                        self.mir.types.get(self.global_ty(*global)?),
                        Some(Type::None(_))
                    )
                {
                    out.push_str(&format!(
                        "    {};\n",
                        self.global_touch_expr(*global).delimited()
                    ));
                    self.mark_local_declared(*dest);
                    return Ok(());
                }
                // A `Function`-typed `ClosureCall` result whose only consumer
                // erases it back to `SmeltUnknown` is re-rendered at the erase
                // site; the typed-callback binding would be a dead store that
                // re-evaluates the call. Suppress it (mirrors the call-terminator
                // path in `emit_call_terminator_statement`).
                if matches!(value, Rvalue::ClosureCall { .. })
                    && self.function_call_result_dead_when_erased(*dest)?
                {
                    self.mark_local_declared(*dest);
                    return Ok(());
                }
                // A `typeof` whose destination was narrowed to `&'static str`
                // skips the owned copy entirely -- the borrowed spelling IS the
                // value. See `emitter::typeof_str_locals`.
                #[expect(
                    clippy::wildcard_enum_match_arm,
                    reason = "a few rvalue shapes have a destination-specific rendering; every other rvalue renders through `rvalue_expr_for_dest`"
                )]
                let rendered_value = match value {
                    Rvalue::UnknownCast { .. }
                        if let Some(projection) = self.union_projection(*dest) =>
                    {
                        self.project_union_field(projection)?
                    }
                    // A base initializer copy is handed its instance: the
                    // constructor's allocation of `this` becomes the receiver.
                    Rvalue::Struct { .. } if self.is_base_initializer_receiver(*dest) => {
                        crate::base_init::BASE_INIT_RECEIVER.to_owned()
                    }
                    Rvalue::TypeofValue {
                        value: typeof_operand,
                    } if self.local_is_static_typeof_str(*dest) => {
                        self.typeof_str_expr(typeof_operand)?.into_string()
                    }
                    Rvalue::StringFromCodes { codes, .. }
                        if self.code_unit_locals.contains_key(dest) =>
                    {
                        self.code_units_expr(codes)?.into_string()
                    }
                    _ if self.local_is_vec_list(*dest) => {
                        self.local_value_expr(*dest, value, local.ty)?.into_string()
                    }
                    // The absent side of an absence test of a lifted type
                    // parameter value: never read, and no `T` can hold it
                    // (`emitter::generic_scrutinee`).
                    Rvalue::Use(Operand::Const(Constant::None | Constant::Undefined))
                        if self.is_absence_probe_temp(*dest)? =>
                    {
                        Self::absence_probe_placeholder().to_owned()
                    }
                    // An element local bound as a view of its list's slot
                    // (`emitter::element_ref`).
                    _ => match self.element_view_definition(*dest, value)? {
                        Some(view) => view.into_string(),
                        None => self.rvalue_expr_for_dest(value, local.ty)?.into_string(),
                    },
                };
                if self.local_is_maybe_unbound(*dest)? {
                    // Declared up front as `SmeltBinding<T>`; an assignment fills it.
                    return self.emit_binding_assignment(
                        *dest,
                        &RustExpr::from(rendered_value),
                        out,
                    );
                }
                if self.deferred_capture_cells.borrow().contains(dest) {
                    // The cell was declared without a value; its one
                    // assignment creates it (see `capture_cell_created_at_assignment`).
                    out.push_str(&format!(
                        "    smelt_capture_{name} = ::std::rc::Rc::new(::std::cell::RefCell::new({rendered_value}));\n"
                    ));
                    return Ok(());
                }
                if self.is_local_declared(*dest)
                    && (!matches!(local.kind, LocalKind::Temp)
                        || self.mutable_locals.contains(dest)
                        || self.predeclared_locals.contains(dest)
                        || self.flow.escapes_catch(*dest))
                {
                    let assignment = self.assignment_place_expr(&Place::Local(*dest))?;
                    out.push_str(&format!(
                        "    {assignment} = {rendered_value};\n",
                        assignment = assignment.delimited()
                    ));
                    return Ok(());
                }
                let mutability = if name != "_" && self.local_binding_needs_mut(*dest) {
                    "mut "
                } else {
                    ""
                };
                let annotation = if matches!(self.mir.types.get(local.ty), Some(Type::Function(_)))
                    && (self.local_binding_needs_mut(*dest)
                        || self.predeclared_locals.contains(dest)
                        || self.mutable_locals.contains(dest))
                {
                    format!(": {}", self.rendered_type(local.ty)?)
                } else if matches!(self.mir.types.get(local.ty), Some(Type::Function(_))) {
                    String::new()
                } else if matches!(self.function.origin, HirOrigin::ClassConstructor { .. })
                    && name == "this"
                {
                    ": Self".to_owned()
                } else {
                    format!(": {}", self.local_declaration_type(*dest, local.ty)?)
                };
                if self.local_uses_shared_capture_storage(*dest) {
                    // Annotate the cell with the local's declared type, exactly as
                    // the two sibling capture-cell emitters do (the predeclaration
                    // path in `function_item.rs` and the `AssignPlace` path below). An
                    // unannotated `RefCell::new(Default::default())` has nothing to
                    // infer `T` from at the declaration, and a captured local that
                    // is only *read* in this body (`let func: DebounceFunction<any>`
                    // assigned in a sibling `beforeEach`, read by an arrow) leaves
                    // it unsolved — E0282 in the generated crate.
                    out.push_str(&format!(
                        "    let smelt_capture_{name}: ::std::rc::Rc<::std::cell::RefCell<{}>> = ::std::rc::Rc::new(::std::cell::RefCell::new({rendered_value}));\n",
                        self.capture_cell_type(*dest, local.ty)?
                    ));
                } else {
                    out.push_str(&format!(
                        "    let {mutability}{name}{annotation} = {rendered_value};\n",
                    ));
                }
                self.mark_local_declared(*dest);
                Ok(())
            }
            Statement::AssignPlace { place, value } => {
                self.emit_assign_place_statement(place, value, out)
            }
            Statement::DictEntryUpdate {
                base,
                index,
                default,
                current,
                value,
            } => self.emit_dict_entry_update_statement(*base, index, default, *current, value, out),
            Statement::StorageLive(local) => self.emit_storage_live(*local, out),
        }
    }

    /// Emits a block terminator.
    pub(super) fn emit_terminator(
        &self,
        current: smelt_mir::BlockId,
        terminator: &Terminator,
        out: &mut String,
    ) -> Result<(), EmitError> {
        // Default to "falls through"; the diverging arms below and any nested
        // emission set this to reflect the structural tail (the last terminator
        // emitted wins, which is always the region's continuation).
        self.flow.record(Flow::FallsThrough);
        match terminator {
            Terminator::Goto(target) => {
                // An edge to an open generated loop's header, latch or exit is
                // that loop's `continue`/`break` (labelled when it is not the
                // innermost). Any other edge to a block that dominates this one
                // is a back edge no loop was opened for: re-emitting a tail that
                // terminates is fine, but a cycle that does not is an error,
                // since a default `return` would silently replace the rest of
                // the function. Dominance is what tells a back edge: a lower
                // block id does not (lowering allocates a statement's join
                // before the blocks inside it), nor does the target reaching
                // this block (it does by going round an enclosing loop).
                if let Some(jump) = self.flow.open_loop_jump(*target) {
                    return self.emit_loop_jump(jump, out);
                }
                if self.dominates(*target, current) {
                    if self.block_eventually_terminates(*target, &mut BlockIdSet::default())? {
                        return self.emit_block(self.block(*target)?, out);
                    }
                    return Err(self.unstructured_control_flow(format!(
                        "the edge from block {} back to block {} closes a cycle no loop was opened for",
                        current.0, target.0
                    )));
                }
                self.emit_block(self.block(*target)?, out)
            }
            Terminator::Call {
                callee,
                args,
                dest,
                target,
                unwind,
            } => {
                if let Some(handler) = unwind {
                    return self.emit_throwing_call_terminator(
                        callee,
                        args,
                        *dest,
                        *target,
                        *handler,
                        &Continuation::Block,
                        out,
                    );
                }
                {
                    let _type_param_free = self.trial_boundary_for_call(terminator, *dest)?;
                    self.emit_call_terminator_statement(callee, args, *dest, out)?;
                }
                self.emit_block(self.block(*target)?, out)
            }
            Terminator::Await {
                future,
                dest,
                target,
                unwind,
            } => {
                if let Some(handler) = unwind {
                    return self.emit_throwing_await_terminator(
                        future,
                        *dest,
                        *target,
                        *handler,
                        &Continuation::Block,
                        out,
                    );
                }
                self.emit_await_terminator_statement(future, *dest, out)?;
                self.emit_block(self.block(*target)?, out)
            }
            Terminator::Switch {
                cond,
                then_block,
                else_block,
            } => self.emit_switch(current, cond, *then_block, *else_block, true, out),
            Terminator::Match {
                scrutinee,
                arms,
                default,
            } => self.emit_match(Some(current), scrutinee, arms, *default, out),
            Terminator::Return(operand) => self.emit_return_terminator(operand, out),
            Terminator::Throw(operand) => {
                // Shared with the closure-body emitter so the two throw paths
                // cannot drift; see `emitter::throw`.
                out.push_str(&self.throw_terminator_text(operand)?);
                self.flow.record(Flow::Diverges);
                Ok(())
            }
        }
    }

    /// Emits the region reached after a terminator, honoring loop context.
    ///
    /// This is the single place that decides whether an edge is an inline region,
    /// a `continue`, or a `break`, so the throwing-call and throwing-`await`
    /// emitters behave identically at the top level and inside a loop body.
    pub(super) fn emit_continuation(
        &self,
        target: smelt_mir::BlockId,
        continuation: &Continuation<'_>,
        out: &mut String,
    ) -> Result<(), EmitError> {
        match continuation {
            Continuation::Block => self.emit_block(self.block(target)?, out),
            Continuation::InLoop {
                continue_target,
                break_target,
                visited,
            } => {
                if target == *continue_target {
                    out.push_str(&self.flow.innermost_continue());
                    self.flow.record(Flow::Diverges);
                    return Ok(());
                }
                if Some(target) == *break_target {
                    out.push_str(&self.flow.innermost_break());
                    self.flow.record(Flow::Diverges);
                    return Ok(());
                }
                // Each arm of the emitted `match` is its own path, so it gets its
                // own copy of the visited set: a join block legitimately reached
                // from both the `Ok` and the `Err` arm is not a cycle, and sharing
                // one set would make the second arm collapse to a wrong `continue`.
                self.emit_loop_branch_inner(
                    self.block(target)?,
                    *continue_target,
                    *break_target,
                    out,
                    &mut (*visited).clone(),
                )
            }
            Continuation::Closure {
                active,
                stop,
                in_loop,
            } => {
                // Each arm of the emitted `match` is its own path, so it gets its
                // own copy of the emission stack for the same reason the loop case
                // copies its visited set: a block legitimately reached from both
                // the `Ok` and the `Err` arm is not a recursive cycle, and sharing
                // one stack would make the second arm emit the closure emitter's
                // "not structured yet" panic instead of its real continuation.
                let mut arm_active = active.to_vec();
                self.emit_closure_block_inner(
                    self.block(target)?,
                    out,
                    &mut arm_active,
                    *stop,
                    *in_loop,
                )
            }
            Continuation::Region { stop, visited } => {
                // Reaching the region's join block ends this arm: the join is
                // emitted once by the caller after the whole region, so the arm
                // contributes nothing and, having no enclosing loop, must not
                // render `continue` (E0268).
                if target == *stop {
                    self.flow.record(Flow::FallsThrough);
                    return Ok(());
                }
                // Each arm of the emitted `match` is its own path and so gets its
                // own copy of the visited set, exactly as the loop case does.
                self.emit_block_until_goto_inner(
                    self.block(target)?,
                    *stop,
                    RegionExit::Join,
                    out,
                    &mut (*visited).clone(),
                )
            }
        }
    }

    /// The error for a function body whose control flow the structured
    /// emitter cannot render faithfully, naming the function and `detail`.
    pub(super) fn unstructured_control_flow(&self, detail: String) -> EmitError {
        let name = self.symbol_name(self.function.name).unwrap_or("<unnamed>");
        EmitError::new(format!(
            "control flow of `{name}` could not be structured: {detail}"
        ))
    }
}

/// Returns successor blocks for MIR terminators that continue execution.
pub(super) fn control_flow_successors(terminator: &Terminator) -> Vec<smelt_mir::BlockId> {
    match terminator {
        Terminator::Goto(target) => vec![*target],
        Terminator::Call { target, unwind, .. } | Terminator::Await { target, unwind, .. } => {
            unwind
                .iter()
                .map(|handler| handler.catch_block)
                .chain(std::iter::once(*target))
                .collect()
        }
        Terminator::Switch {
            then_block,
            else_block,
            ..
        } => vec![*then_block, *else_block],
        Terminator::Match { arms, default, .. } => {
            let mut successors = arms.iter().map(|arm| arm.target).collect::<Vec<_>>();
            if let Some(default_block) = default {
                successors.push(*default_block);
            }
            successors
        }
        Terminator::Return(_) | Terminator::Throw(_) => Vec::new(),
    }
}

impl FunctionEmitter<'_> {
    /// The operand a `return` reads. A narrowed temporary returned as
    /// `unknown` returns the erased value it was cast from, as the same tagged
    /// value; its cast statement is not emitted
    /// (`statement_is_dead_unknown_return_cast`, same condition). Every return
    /// kind reads the source, a fallible or async one included: reading the
    /// temporary there read an unassigned local.
    fn returned_operand<'a>(&'a self, returned: &'a Operand) -> Result<&'a Operand, EmitError> {
        if self.mir.types.get(self.function.return_ty) != Some(&Type::Unknown) {
            return Ok(returned);
        }
        let Some(local) = returned.local() else {
            return Ok(returned);
        };
        match self.single_assignment_unknown_cast_source(local) {
            Some(source)
                if self.mir.types.get(self.operand_ty(source)?) == Some(&Type::Unknown) =>
            {
                Ok(source)
            }
            Some(_) | None => Ok(returned),
        }
    }
}

impl FunctionEmitter<'_> {
    /// What returning `operand` settles the body's promise, of a `target`, with:
    /// the awaited promise and its type. `None` when it is no promise, or this
    /// body hands promises out (`Self::settles_returns`).
    ///
    /// An erased value may be a promise (`async (): Promise<string> =>
    /// host.load()` with `host: any`), so it is awaited where the body answers a
    /// concrete type; where it answers an erased one, whoever awaits it does.
    pub(super) fn settled_return(
        &self,
        operand: &Operand,
        target: TypeId,
    ) -> Result<Option<(RustExpr, TypeId)>, EmitError> {
        if !self.settles_returns {
            return Ok(None);
        }
        let operand_ty = self.operand_ty(operand)?;
        if self.returns_possible_promise(operand_ty)
            && self.rendered_type(target)?.as_str() != "SmeltUnknown"
        {
            let awaited = format!(
                "smelt_await_flatten({}).await?",
                self.operand_expr(operand)?.delimited()
            );
            return Ok(Some((RustExpr::chain(awaited), operand_ty)));
        }
        if let Some(&Type::Future(settled_ty)) = self.mir.types.get(operand_ty) {
            let awaited = self.operand_expr(operand)?.postfix(".await?");
            return Ok(Some((awaited, settled_ty)));
        }
        if !self.holds_promise(operand_ty) {
            return Ok(None);
        }
        let settled = self.settled_at(&self.operand_expr(operand)?, operand_ty, target)?;
        Ok(Some((settled, target)))
    }

    /// Whether a value of `ty` is a promise on some ways and another value on
    /// the others (`number | Promise<number>`, `Promise<number> | undefined`).
    fn holds_promise(&self, ty: TypeId) -> bool {
        let is_promise = |arm: TypeId| matches!(self.mir.types.get(arm), Some(Type::Future(_)));
        match self.mir.types.get(ty) {
            Some(Type::Optional(present, _)) => {
                is_promise(*present) || self.holds_promise(*present)
            }
            _ => self
                .concrete_union_members(ty)
                .is_some_and(|members| members.iter().copied().any(is_promise)),
        }
    }

    /// `value`, of type `ty`, as a `target` once it is settled: the promise it
    /// may be is awaited, and any other value is the answer itself.
    fn settled_at(
        &self,
        value: &RustExpr,
        ty: TypeId,
        target: TypeId,
    ) -> Result<RustExpr, EmitError> {
        if let Some(&Type::Future(settled_ty)) = self.mir.types.get(ty) {
            let awaited = value.clone().postfix(".await?");
            return self.rendered_at_type(&awaited, settled_ty, target, &self.render_scope());
        }
        if !self.holds_promise(ty) {
            return self.rendered_at_type(value, ty, target, &self.render_scope());
        }
        let held = RustExpr::atom("smelt_settled");
        let arms = if let Some(&Type::Optional(present, absence)) = self.mir.types.get(ty) {
            format!(
                "Some(smelt_settled) => {}, None => {}",
                self.settled_at(&held, present, target)?.delimited(),
                self.absent_value_at(target, absence)?.delimited()
            )
        } else {
            let name = union_name(ty);
            self.concrete_union_members(ty)
                .unwrap_or_default()
                .iter()
                .enumerate()
                .map(|(index, member)| {
                    let settled = self.settled_at(&held, *member, target)?;
                    Ok(format!(
                        "{name}::M{index}(smelt_settled) => {}",
                        settled.delimited()
                    ))
                })
                .collect::<Result<Vec<_>, EmitError>>()?
                .join(", ")
        };
        Ok(RustExpr::atom(format!(
            "match {} {{ {arms} }}",
            value.delimited()
        )))
    }

    /// A `return`, with the adoption and wrapping the function kind asks of it.
    fn emit_return_terminator(
        &self,
        returned: &Operand,
        out: &mut String,
    ) -> Result<(), EmitError> {
        let body_return_ty = self.body_return_ty();
        let operand = self.returned_operand(returned)?;
        if let Some((settled, settled_ty)) = self.settled_return(operand, body_return_ty)? {
            self.binding_uses.record_early_return();
            if body_return_ty == self.none_ty {
                out.push_str(&format!(
                    "    {};\n    return Ok(());\n",
                    settled.delimited()
                ));
            } else {
                let value = self.rendered_at_type(
                    &settled,
                    settled_ty,
                    body_return_ty,
                    &self.render_scope(),
                )?;
                out.push_str(&format!("    return Ok({});\n", value.delimited()));
            }
            return Ok(());
        }
        if matches!(self.function.origin, HirOrigin::ClassConstructor { .. }) {
            if self.function.can_throw {
                self.binding_uses.record_early_return();
                out.push_str(&format!(
                    "    return Ok({});\n",
                    self.operand_expr(operand)?.delimited()
                ));
            } else {
                out.push_str(&format!(
                    "    return {};\n",
                    self.operand_expr(operand)?.delimited()
                ));
            }
        } else if body_return_ty == self.none_ty {
            // A `void`/`None` return still evaluates its operand for
            // side effects when one is present. The Rust output type is
            // `Result<(), _>` whenever the function is fallible *or*
            // async (async lowering always produces a `Result` output),
            // so wrap the terminator in `Ok(())` in both those cases.
            if !matches!(
                operand,
                Operand::Const(Constant::None | Constant::Undefined)
            ) && !self.is_bare_absent(self.operand_ty(operand)?)
            {
                out.push_str(&format!(
                    "    {};\n",
                    self.operand_expr(operand)?.delimited()
                ));
            }
            if self.function.can_throw || self.function.is_async {
                self.binding_uses.record_early_return();
                if self.function.is_generator {
                    out.push_str(&format!("    return Ok::<(), {ERROR_BOX}>(());\n"));
                } else {
                    out.push_str("    return Ok(());\n");
                }
            } else {
                out.push_str("    return;\n");
            }
        } else if self.function.can_throw || self.function.is_async {
            // Fallible and async functions both return `Result<T, _>` in
            // Rust, so the returned value must be wrapped in `Ok(..)`.
            // Async is the addition here: an `async fn` desugars to a
            // future whose `Output` is `Result<T, _>` even when the
            // source body never throws, so a bare `return value;` would
            // mismatch the `Result` output (E0308).
            if let Operand::Const(constant @ (Constant::None | Constant::Undefined)) = operand
                && self.has_plain_default_value(body_return_ty)
            {
                // The constant's own absent value at the return type: an
                // erased return carries its tag (`undefined` for a body that
                // falls through), which the type's default (`SmeltUnknown::Null`)
                // did not.
                let absence = constant
                    .absence(self.function.language)
                    .unwrap_or(smelt_hir::Absence::Undefined);
                let value = self.absent_value_at(body_return_ty, absence)?;
                if self.function.is_generator {
                    let return_ty_text = self.rendered_type(body_return_ty)?;
                    self.binding_uses.record_early_return();
                    out.push_str(&format!(
                        "    return Ok::<{return_ty_text}, {ERROR_BOX}>({value});\n",
                        value = value.delimited()
                    ));
                } else {
                    self.binding_uses.record_early_return();
                    out.push_str(&format!(
                        "    return Ok({value});\n",
                        value = value.delimited()
                    ));
                }
            } else {
                let value = self.value_at_type(operand, body_return_ty)?;
                if self.function.is_generator {
                    let return_ty_text = self.rendered_type(body_return_ty)?;
                    self.binding_uses.record_early_return();
                    out.push_str(&format!(
                        "    return Ok::<{return_ty_text}, {ERROR_BOX}>({value});\n",
                        value = value.delimited()
                    ));
                } else {
                    self.binding_uses.record_early_return();
                    out.push_str(&format!(
                        "    return Ok({value});\n",
                        value = value.delimited()
                    ));
                }
            }
        } else {
            out.push_str(&format!(
                "    return {};\n",
                self.value_at_type(operand, body_return_ty)?.delimited()
            ));
        }
        self.flow.record(Flow::Diverges);
        Ok(())
    }
}
