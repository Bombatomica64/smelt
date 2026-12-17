//! Rejoining the two continuations of a throwing call or `await`.
//!
//! A call or `await` with an unwind edge (`try { x = f() } catch { .. }`) is
//! emitted as a `match` over the result: the `Ok` arm continues at the call's
//! normal successor and the `Err` arm(s) at the `catch` block. Both paths
//! usually meet again right after the `try` statement. Emitting each arm "to
//! the end of the function" renders that common tail once PER ARM, and the
//! panic-routed `Err` arm makes it three copies per `try`: `n` sequential
//! `expect(() => ..).toThrow()` assertions (each a `try`) rendered the rest of
//! the test `3^n` times — 616 MB of Rust for Hono's `utils/cookie.test.ts`.
//!
//! The rejoin point is the nearest common post-dominator of the two
//! successors over the paths that do not `throw` (`post_dominance`): a path
//! that throws leaves the region through its own `return Err(..)`, so a
//! handler whose unmatched case rethrows still rejoins after its `try`. When
//! the surrounding emission region can end an arm there, each arm is emitted
//! only up to it and the tail once after the `match`, exactly as a structured
//! `if`/`else` is.
//!
//! This is the shape of a `catch` block that one edge enters, and of one that
//! `catch_region` cannot open. A `catch` block several edges enter is written
//! once by `catch_region`, and its calls never ask for a join here.

use super::*;
use control_flow::{Continuation, RegionExit};

impl FunctionEmitter<'_> {
    /// The block where a throwing terminator's normal successor `target` and
    /// its `catch` block rejoin, when `continuation` can stop both arms there.
    ///
    /// `None` keeps per-arm emission: no common post-dominator, a loop
    /// continuation (whose arms own `continue`/`break` edges), or a join the
    /// enclosing region cannot reach before its own end.
    pub(super) fn throwing_continuation_join(
        &self,
        target: smelt_mir::BlockId,
        catch_block: smelt_mir::BlockId,
        continuation: &Continuation<'_>,
    ) -> Option<smelt_mir::BlockId> {
        let mut normal_chain = Vec::new();
        let mut next = Some(target);
        while let Some(block) = next {
            if normal_chain.contains(&block) {
                break;
            }
            normal_chain.push(block);
            next = self.immediate_post_dominator_past_throws(block);
        }
        let mut seen = Vec::new();
        let mut catch_next = Some(catch_block);
        let join = loop {
            let block = catch_next?;
            if normal_chain.contains(&block) {
                break block;
            }
            if seen.contains(&block) {
                return None;
            }
            seen.push(block);
            catch_next = self.immediate_post_dominator_past_throws(block);
        };
        // Blocks an arm must not reach except THROUGH the join: the region's
        // end, and (in a closure) every block already on the emission path.
        let exits: Vec<smelt_mir::BlockId> = match continuation {
            Continuation::Block => Vec::new(),
            Continuation::InLoop { .. } => return None,
            Continuation::Region { stop, .. } => {
                if join == *stop {
                    return None;
                }
                vec![*stop]
            }
            Continuation::Closure { active, stop, .. } => {
                if active.contains(&join) || *stop == Some(join) {
                    return None;
                }
                active.iter().copied().chain(*stop).collect()
            }
        };
        for arm in [target, catch_block] {
            if arm != join
                && exits.iter().any(|exit| {
                    self.block_reaches_target_avoiding(
                        arm,
                        *exit,
                        &[join],
                        &mut BlockIdSet::default(),
                    )
                })
            {
                return None;
            }
        }
        Some(join)
    }

    /// Whether the shared tail starting at `join` reads `local`.
    ///
    /// The tail is emitted after the `match`, outside every arm, so a call
    /// result the `Ok` arm binds is out of scope there unless it is declared
    /// before the `match`. A path that reaches the tail without binding it
    /// (a `catch` that rethrows) diverges, so a declaration without an
    /// initializer is definitely assigned wherever the tail reads it.
    pub(super) fn join_tail_reads_local(&self, join: smelt_mir::BlockId, local: LocalId) -> bool {
        let mut pending = vec![join];
        let mut visited = BlockIdSet::default();
        while let Some(block_id) = pending.pop() {
            if !visited.insert(block_id) {
                continue;
            }
            let Ok(block) = self.block(block_id) else {
                continue;
            };
            let mut reads = false;
            for statement in &block.statements {
                statement.read_locals(|read| reads |= read == local);
            }
            if let Some(terminator) = &block.terminator {
                terminator.read_locals(|read| reads |= read == local);
                pending.extend(control_flow::control_flow_successors(terminator));
            }
            if reads {
                return true;
            }
        }
        false
    }

    /// The declaration of a throwing terminator's destination ahead of its
    /// `match`, when the shared tail after the `match` reads it (see
    /// [`Self::join_tail_reads_local`]). The `Ok` arm then assigns it.
    pub(super) fn throwing_dest_predeclaration(
        &self,
        dest: LocalId,
        declared_type: Option<&str>,
    ) -> Result<String, EmitError> {
        let name = self.local_name(dest)?;
        let mutability = if self.local_binding_needs_mut(dest) {
            "mut "
        } else {
            ""
        };
        Ok(match declared_type {
            Some(type_text) => format!("    let {mutability}{name}: {type_text};\n"),
            None => format!("    let {mutability}{name};\n"),
        })
    }

    /// Emit the arms' shared tail, starting at `join`, once, in the region the
    /// throwing terminator itself was emitted in.
    pub(super) fn emit_throwing_continuation_tail(
        &self,
        join: smelt_mir::BlockId,
        continuation: &Continuation<'_>,
        out: &mut String,
    ) -> Result<(), EmitError> {
        match continuation {
            Continuation::Block => self.emit_block(self.block(join)?, out),
            Continuation::Region { stop, visited } => self.emit_block_until_goto_inner(
                self.block(join)?,
                *stop,
                RegionExit::Join,
                out,
                &mut (*visited).clone(),
            ),
            Continuation::Closure {
                active,
                stop,
                in_loop,
            } => self.emit_closure_block_inner(
                self.block(join)?,
                out,
                &mut active.to_vec(),
                *stop,
                *in_loop,
            ),
            // `join` is still a pending loop-body join here, where reaching
            // it ends the walk: `loop_join_attempt` emits the tail once the
            // join is popped.
            Continuation::InLoop { .. } => Ok(()),
        }
    }

    /// The block where a throwing terminator's normal successor `target` and
    /// its `catch` block rejoin inside the body of the loop `continuation`
    /// continues (`None` for any other continuation): their nearest common
    /// post-dominator within the loop region (`loop_region_join`).
    ///
    /// Without it each arm of the `match` over the result emitted the rest of
    /// the loop body, so `n` sequential `try`/`catch` statements in a loop
    /// body rendered it `3^n` times.
    pub(super) fn throwing_loop_join(
        &self,
        target: smelt_mir::BlockId,
        catch_block: smelt_mir::BlockId,
        continuation: &Continuation<'_>,
    ) -> Option<smelt_mir::BlockId> {
        let Continuation::InLoop {
            continue_target,
            break_target,
            ..
        } = continuation
        else {
            return None;
        };
        self.loop_region_join(&[target, catch_block], *continue_target, *break_target)
    }

    /// Run `emit` (which writes into the buffer it is handed) with `join`
    /// registered as a pending join of the loop `continuation` continues, so
    /// every arm ends there, then emit the tail from `join` once; answer
    /// whether it succeeded without an arm
    /// reaching the join from another loop context (a nested loop or forward
    /// region, where ending the arm would skip code). On `false` nothing
    /// emitted is kept and the declarations are as before.
    pub(super) fn loop_join_attempt(
        &self,
        join: smelt_mir::BlockId,
        continuation: &Continuation<'_>,
        emit: impl FnOnce(&mut String) -> Result<(), EmitError>,
        buffer: &mut String,
    ) -> Result<bool, EmitError> {
        let Continuation::InLoop {
            continue_target,
            break_target,
            visited,
        } = continuation
        else {
            return Ok(false);
        };
        let declared = self.declared_scope();
        let join_scope = self.flow.push_loop_join_stop(join, *continue_target);
        let emitted = emit(buffer);
        let violated = join_scope.finish();
        emitted?;
        if violated {
            declared.close();
            buffer.clear();
            return Ok(false);
        }
        declared.keep();
        self.emit_loop_branch_inner(
            self.block(join)?,
            *continue_target,
            *break_target,
            buffer,
            &mut (*visited).clone(),
        )?;
        Ok(true)
    }
}
