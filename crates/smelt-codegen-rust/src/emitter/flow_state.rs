//! Per-emitter control-flow emission state.
//!
//! Structured block emission keeps a little state across its recursion: two
//! recursion-depth counters that stop a cyclic region from recursing forever,
//! whether the most recently emitted region tail diverges, and the stack of
//! pending loop-body JOIN stops. It belongs to one emitter: a closure body,
//! rendered by its own emitter in the middle of its parent's recursion, must
//! not see or write its parent's counters and divergence register.
//!
//! [`ControlFlowState`] is owned by one [`FunctionEmitter`], so none of that
//! sharing exists: a join stop belongs to the emitter that registered it, and
//! the depth counters are held through RAII [`DepthGuard`]s that cannot be left
//! incremented by an early `?`.
//!
//! It also keeps the stack of generated Rust loops whose bodies are being
//! emitted ([`ControlFlowState::open_loop`]). A region walker only knows its
//! own loop's continue and break targets; an edge that leaves several loops at
//! once (a source `continue outer` / `break outer`) has to name the loop it
//! targets, so such an edge becomes a labelled `continue 'smelt_loop_N` /
//! `break 'smelt_loop_N`, and the label is written onto the loop only when
//! some edge used it.
//!
//! A loop may also carry an EXIT JOIN (`FunctionEmitter::loop_exit_join`): the
//! block where edges that leave the loop early (a `catch` arm out of the
//! body, a jump past the loop's own exit) meet its normal exit again. An edge
//! reaching it from inside the loop becomes `break 'smelt_exit_N`, out of a
//! labelled block that wraps the loop and the code from its exit up to the
//! join, which is then emitted once after that block.
//!
//! The same stack discipline holds for the labelled blocks around a `try`
//! body ([`ControlFlowState::open_catch`], see `catch_region`): while one is
//! open an edge to its `catch` block is `break 'smelt_try_N`. Rust requires a
//! `continue`/`break` written inside a labelled block to name its loop, so
//! those jumps are labelled even for the innermost loop when such a block was
//! opened inside it ([`ControlFlowState::innermost_loop_needs_label`]).
//!
//! **Falling off the end.** A `catch` block or a join is written once, after
//! the body whose paths share it, so whatever falls off the end of that body
//! runs it. A path may therefore fall off only when that text is what it runs
//! next; every other path has to leave by a jump. The end of a loop's body is
//! the one place where the next iteration needs no jump, and it is the end only
//! while nothing is still to be written after it in that body
//! ([`ControlFlowState::body_continues_after`]).

use std::cell::{Cell, RefCell};
use std::collections::HashSet;

/// How a rendered region ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum Flow {
    /// Control can continue after the rendered region.
    #[default]
    FallsThrough,
    /// The rendered region's structural tail is a `return`, `throw` or
    /// `unreachable!()`: nothing after it is reachable.
    Diverges,
}

impl Flow {
    /// The flow of a region that diverges exactly when `diverges` holds.
    pub(crate) const fn from_diverges(diverges: bool) -> Self {
        if diverges {
            Self::Diverges
        } else {
            Self::FallsThrough
        }
    }

    /// Whether the region diverges.
    pub(crate) const fn diverges(self) -> bool {
        matches!(self, Self::Diverges)
    }
}

/// A pending loop-body join: a branch walker reaching `join` ends its arm
/// there, and the caller emits the join once after the `if` (see
/// `FunctionEmitter::emit_loop_branch_at_join`).
#[derive(Clone, Copy, Debug)]
struct LoopJoinStop {
    /// The join block.
    join: smelt_mir::BlockId,
    /// The continue target of the loop the join belongs to.
    loop_context: smelt_mir::BlockId,
}

/// A generated Rust loop whose body is being emitted.
#[derive(Clone, Copy, Debug)]
struct OpenLoop {
    /// The MIR block heading the loop; it names the loop's label.
    header: smelt_mir::BlockId,
    /// The block an iteration ends at: the header, or the latch whose
    /// statements close each iteration before the header runs again.
    continue_target: smelt_mir::BlockId,
    /// Whether `continue_target` is a latch (its statements are emitted at the
    /// end of the body, so a labelled `continue` must run them first).
    has_latch: bool,
    /// The block the loop exits to, when it has a single structural exit.
    break_block: Option<smelt_mir::BlockId>,
    /// The block where the loop's early exits rejoin its normal exit, past
    /// `break_block` (see the module docs).
    exit_join: Option<smelt_mir::BlockId>,
    /// Whether some edge jumped to this loop by label.
    labelled: bool,
    /// Whether some edge jumped to `exit_join` (so the exit block is written).
    exit_join_used: bool,
}

/// An edge that leaves more than one generated loop: see
/// [`ControlFlowState::enclosing_loop_jump`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LoopJump {
    /// Start the next iteration of the loop headed by `header`, after running
    /// the statements of `latch` when the loop has one.
    Continue {
        /// The loop's header.
        header: smelt_mir::BlockId,
        /// The latch block whose statements run before the jump.
        latch: Option<smelt_mir::BlockId>,
        /// Whether the jump names the loop (it is not the innermost one).
        labelled: bool,
    },
    /// Leave the loop headed by `header`.
    Break {
        /// The loop's header.
        header: smelt_mir::BlockId,
        /// Whether the jump names the loop (it is not the innermost one).
        labelled: bool,
    },
    /// Leave the loop headed by `header` straight to its exit join: the end
    /// of the labelled block around the loop and its exit region. Always
    /// labelled, since a block can only be left by name.
    BreakToExitJoin {
        /// The loop's header.
        header: smelt_mir::BlockId,
    },
}

impl LoopJump {
    /// The same jump, naming its loop by label.
    fn labelled(self) -> Self {
        match self {
            Self::Continue { header, latch, .. } => Self::Continue {
                header,
                latch,
                labelled: true,
            },
            Self::Break { header, .. } => Self::Break {
                header,
                labelled: true,
            },
            Self::BreakToExitJoin { header } => Self::BreakToExitJoin { header },
        }
    }

    /// The rendered jump statement (`continue 'smelt_loop_N;`, `break;`).
    pub(crate) fn statement(self) -> String {
        match self {
            Self::Continue {
                header,
                labelled: true,
                ..
            } => format!("    continue {};\n", loop_label(header)),
            Self::Continue {
                labelled: false, ..
            } => "    continue;\n".to_owned(),
            Self::Break {
                header,
                labelled: true,
            } => format!("    break {};\n", loop_label(header)),
            Self::Break {
                labelled: false, ..
            } => "    break;\n".to_owned(),
            Self::BreakToExitJoin { header } => format!("    break {};\n", exit_label(header)),
        }
    }

    /// The latch whose statements run before a `continue`, if any.
    pub(crate) fn latch(self) -> Option<smelt_mir::BlockId> {
        match self {
            Self::Continue { latch, .. } => latch,
            Self::Break { .. } | Self::BreakToExitJoin { .. } => None,
        }
    }
}

/// The Rust label of the generated loop headed by `header`.
pub(crate) fn loop_label(header: smelt_mir::BlockId) -> String {
    format!("'smelt_loop_{}", header.0)
}

/// The Rust label of the block around the loop headed by `header` and the
/// region from its exit up to its exit join.
pub(crate) fn exit_label(header: smelt_mir::BlockId) -> String {
    format!("'smelt_exit_{}", header.0)
}

/// The Rust label of the block around the `try` body whose `catch` block is
/// `handler`.
pub(crate) fn try_label(handler: smelt_mir::BlockId) -> String {
    format!("'smelt_try_{}", handler.0)
}

/// The Rust label of the block around that `try` body and its `catch` block.
pub(crate) fn catch_label(handler: smelt_mir::BlockId) -> String {
    format!("'smelt_catch_{}", handler.0)
}

/// A `try` whose labelled blocks are being emitted.
#[derive(Debug)]
struct OpenCatch {
    /// The `catch` block.
    handler: smelt_mir::BlockId,
    /// Whether the `try` body is being emitted, so an edge to `handler` is a
    /// jump; afterwards the `catch` block itself is.
    raising: bool,
    /// How many loops were open when the blocks opened, while the text being
    /// written is inside one of them; `None` otherwise.
    loops: Option<usize>,
    /// Locals bound inside the blocks and read outside the block that binds
    /// them: declared ahead of it and assigned inside.
    escapes: HashSet<smelt_mir::LocalId>,
}

/// One `try` pushed by [`ControlFlowState::open_catch`], popped on drop.
pub(crate) struct OpenCatchScope<'a> {
    /// The state whose stack this scope pushed onto.
    state: &'a ControlFlowState,
}

impl OpenCatchScope<'_> {
    /// The `try` body is written and the `catch` block comes next, inside the
    /// outer labelled block when `enclosed`.
    pub(crate) fn leave_try(&self, enclosed: bool) {
        if let Some(open) = self.state.open_catches.borrow_mut().last_mut() {
            open.raising = false;
            if !enclosed {
                open.loops = None;
            }
        }
    }
}

impl Drop for OpenCatchScope<'_> {
    /// Pop the `try`.
    fn drop(&mut self) {
        self.state.open_catches.borrow_mut().pop();
    }
}

/// One open loop pushed by [`ControlFlowState::open_loop`]. Closing it with
/// [`OpenLoopScope::close`] pops it and labels the loop when an edge used the
/// label; dropping it unclosed (an early `?`) only pops it.
pub(crate) struct OpenLoopScope<'a> {
    /// The state whose loop stack this scope pushed onto.
    state: &'a ControlFlowState,
    /// The byte offset in the output buffer where the loop's opening line
    /// (`    loop {` / `    while cond {`) starts.
    opened_at: usize,
    /// Whether [`OpenLoopScope::close`] already popped the loop.
    closed: bool,
}

impl OpenLoopScope<'_> {
    /// Pop the loop and, when some edge jumped to it by label, write the label
    /// in front of its opening keyword in `out` (the buffer it was opened in).
    ///
    /// Answers the exit join some edge jumped to: the labelled block around
    /// the loop is then OPEN in `out`, and the caller emits the loop's exit
    /// region up to that join, closes the block, and continues at the join.
    pub(crate) fn close(mut self, out: &mut String) -> Option<smelt_mir::BlockId> {
        self.closed = true;
        let open = self.state.open_loops.borrow_mut().pop()?;
        if self.state.beside_step.get() == Some(open.header) {
            self.state.beside_step.set(None);
            out.push_str("    }\n");
        }
        if open.labelled {
            let indent = out[self.opened_at..]
                .bytes()
                .take_while(|byte| *byte == b' ')
                .count();
            out.insert_str(
                self.opened_at.saturating_add(indent),
                &format!("{}: ", loop_label(open.header)),
            );
        }
        let join = open.exit_join.filter(|_| open.exit_join_used)?;
        out.insert_str(
            self.opened_at,
            &format!("    {}: {{\n", exit_label(open.header)),
        );
        Some(join)
    }
}

impl Drop for OpenLoopScope<'_> {
    /// Pop the loop if [`OpenLoopScope::close`] was not reached.
    fn drop(&mut self) {
        if !self.closed {
            self.state.open_loops.borrow_mut().pop();
        }
    }
}

/// Control-flow emission state owned by one emitter; see the module docs.
#[derive(Debug, Default)]
pub(crate) struct ControlFlowState {
    /// Recursion depth of `FunctionEmitter::emit_block`.
    block_depth: Cell<usize>,
    /// Recursion depth of `FunctionEmitter::emit_block_until_goto`.
    until_depth: Cell<usize>,
    /// How the most recently emitted terminator ends.
    ///
    /// Every structured emission ends by emitting its continuation block last
    /// (a hoisted match join, the block after an `if`, or — when all arms
    /// diverge — the final diverging arm itself), so the last terminator
    /// emitted always corresponds to the structural tail of the rendered
    /// region. Region emitters that need the answer read it through
    /// [`ControlFlowState::last_flow`] right after the region; the MIR CFG can
    /// retain a phantom fall-through edge the structured emitter never
    /// renders, so `block_eventually_terminates` alone under-reports it.
    last_flow: Cell<Flow>,
    /// Pending loop-body join stops, innermost last.
    loop_join_stops: RefCell<Vec<LoopJoinStop>>,
    /// Set when a walker reached a pending join from a DIFFERENT loop context
    /// (from inside a nested generated loop, or a forward join region), where
    /// ending the arm would be wrong; the join-based attempt is then discarded.
    loop_join_violation: Cell<bool>,
    /// Generated Rust loops whose bodies are being emitted, innermost last.
    open_loops: RefCell<Vec<OpenLoop>>,
    /// `try` statements whose labelled blocks are being emitted, innermost
    /// last.
    open_catches: RefCell<Vec<OpenCatch>>,
    /// The other labelled blocks being written (around a loop and the code up
    /// to its exit join, around a branch), each as the number of loops open
    /// where it opened.
    labelled_blocks: RefCell<Vec<usize>>,
    /// The list and the index of the item the loop header just written bound
    /// (`let Some(smelt_item) = ..`), until the statement after it reads it.
    walked_item: Cell<Option<(smelt_mir::LocalId, smelt_mir::LocalId)>>,
    /// The header of the loop that is written next, if it stands in the `else` of the step that
    /// runs its turns in pieces.
    beside_step: Cell<Option<smelt_mir::BlockId>>,
}

impl ControlFlowState {
    /// An `else` is open, for the loop that `header` heads: closing that loop closes it.
    pub(crate) fn open_beside_step(&self, header: smelt_mir::BlockId) {
        self.beside_step.set(Some(header));
    }

    /// The loop header just written bound `list[index]`, or the statement that
    /// may read the bound item is over (`None`).
    pub(crate) fn walk_item(&self, item: Option<(smelt_mir::LocalId, smelt_mir::LocalId)>) {
        self.walked_item.set(item);
    }

    /// Whether `list[index]` is the item the loop header just bound.
    pub(crate) fn is_walked_item(
        &self,
        list: smelt_mir::LocalId,
        index: smelt_mir::LocalId,
    ) -> bool {
        self.walked_item.get() == Some((list, index))
    }
}

/// One labelled block entered by [`ControlFlowState::enter_labelled_block`],
/// left on drop.
pub(crate) struct LabelledBlockScope<'a> {
    /// The state whose stack this scope pushed onto.
    state: &'a ControlFlowState,
}

impl Drop for LabelledBlockScope<'_> {
    /// Leave the block.
    fn drop(&mut self) {
        self.state.labelled_blocks.borrow_mut().pop();
    }
}

/// Holds one level of a recursion-depth counter and releases it on drop.
pub(crate) struct DepthGuard<'a> {
    /// The counter this guard incremented.
    depth: &'a Cell<usize>,
}

impl Drop for DepthGuard<'_> {
    /// Release the level this guard holds.
    fn drop(&mut self) {
        self.depth.set(self.depth.get().saturating_sub(1));
    }
}

/// Enter one level of `depth`, or answer `None` when it already exceeds
/// `limit` (the caller then surrenders instead of recursing).
fn enter(depth: &Cell<usize>, limit: usize) -> Option<DepthGuard<'_>> {
    let current = depth.get();
    if current > limit {
        return None;
    }
    depth.set(current.saturating_add(1));
    Some(DepthGuard { depth })
}

/// A pending join stop registered by
/// [`ControlFlowState::push_loop_join_stop`]; popping it and restoring the
/// enclosing violation flag happen on drop.
pub(crate) struct LoopJoinScope<'a> {
    /// The state whose stop stack this scope pushed onto.
    state: &'a ControlFlowState,
    /// The enclosing attempt's violation flag, restored on drop.
    previous_violation: bool,
    /// Whether [`LoopJoinScope::finish`] already restored the state.
    finished: bool,
}

impl LoopJoinScope<'_> {
    /// Pop the stop and answer whether any walker reached it from a different
    /// loop context while it was pending.
    pub(crate) fn finish(mut self) -> bool {
        self.finished = true;
        self.restore()
    }

    /// Pop the stop, restore the enclosing violation flag, and answer this
    /// scope's own violation.
    fn restore(&self) -> bool {
        self.state.loop_join_stops.borrow_mut().pop();
        self.state
            .loop_join_violation
            .replace(self.previous_violation)
    }
}

impl Drop for LoopJoinScope<'_> {
    /// Restore the state if [`LoopJoinScope::finish`] was not reached.
    fn drop(&mut self) {
        if !self.finished {
            self.restore();
        }
    }
}

impl ControlFlowState {
    /// Enter one level of block emission, or `None` past `limit`.
    pub(crate) fn enter_block(&self, limit: usize) -> Option<DepthGuard<'_>> {
        enter(&self.block_depth, limit)
    }

    /// Enter one level of until-goto region emission, or `None` past `limit`.
    pub(crate) fn enter_until(&self, limit: usize) -> Option<DepthGuard<'_>> {
        enter(&self.until_depth, limit)
    }

    /// Record how the terminator just emitted ends.
    pub(crate) fn record(&self, flow: Flow) {
        self.last_flow.set(flow);
    }

    /// How the most recently emitted terminator ends.
    pub(crate) fn last_flow(&self) -> Flow {
        self.last_flow.get()
    }

    /// Register a pending join stop for the duration of the returned scope.
    pub(crate) fn push_loop_join_stop(
        &self,
        join: smelt_mir::BlockId,
        loop_context: smelt_mir::BlockId,
    ) -> LoopJoinScope<'_> {
        self.loop_join_stops
            .borrow_mut()
            .push(LoopJoinStop { join, loop_context });
        LoopJoinScope {
            state: self,
            previous_violation: self.loop_join_violation.replace(false),
            finished: false,
        }
    }

    /// The loop context `block` was registered under as a pending join, if it
    /// is one (innermost registration wins).
    fn registered_join_context(&self, block: smelt_mir::BlockId) -> Option<smelt_mir::BlockId> {
        self.loop_join_stops
            .borrow()
            .iter()
            .rev()
            .find(|stop| stop.join == block)
            .map(|stop| stop.loop_context)
    }

    /// Whether `block` is a pending join (so the current arm must END there);
    /// reaching it from a context other than `loop_context` records a
    /// violation.
    pub(crate) fn loop_join_stop_hit(
        &self,
        block: smelt_mir::BlockId,
        loop_context: Option<smelt_mir::BlockId>,
    ) -> bool {
        let Some(context) = self.registered_join_context(block) else {
            return false;
        };
        if loop_context != Some(context) {
            self.loop_join_violation.set(true);
        }
        true
    }

    /// Push the labelled blocks of the `try` whose `catch` block is
    /// `handler`, for as long as the returned scope lives. `escapes` are the
    /// locals declared ahead of them.
    pub(crate) fn open_catch(
        &self,
        handler: smelt_mir::BlockId,
        escapes: HashSet<smelt_mir::LocalId>,
    ) -> OpenCatchScope<'_> {
        self.open_catches.borrow_mut().push(OpenCatch {
            handler,
            raising: true,
            loops: Some(self.open_loops.borrow().len()),
            escapes,
        });
        OpenCatchScope { state: self }
    }

    /// Whether `block` is the `catch` block of a `try` body being emitted, so
    /// an edge to it is `break 'smelt_try_N`.
    pub(crate) fn catch_is_open(&self, block: smelt_mir::BlockId) -> bool {
        self.open_catches
            .borrow()
            .iter()
            .any(|open| open.raising && open.handler == block)
    }

    /// The `catch` blocks of the `try` bodies being emitted.
    pub(crate) fn raising_catches(&self) -> Vec<smelt_mir::BlockId> {
        self.open_catches
            .borrow()
            .iter()
            .filter(|open| open.raising)
            .map(|open| open.handler)
            .collect()
    }

    /// Whether `local` is declared ahead of an open `try`, so a binding of it
    /// inside assigns that declaration instead of shadowing it.
    pub(crate) fn escapes_catch(&self, local: smelt_mir::LocalId) -> bool {
        self.open_catches
            .borrow()
            .iter()
            .any(|open| open.escapes.contains(&local))
    }

    /// Whether a jump to the innermost loop has to name it: it is written
    /// inside a labelled block opened in that loop's body (E0695).
    fn innermost_loop_needs_label(&self, loops: usize) -> bool {
        self.open_catches
            .borrow()
            .iter()
            .any(|open| open.loops == Some(loops))
            || self.labelled_blocks.borrow().contains(&loops)
    }

    /// Record that the text written while the returned scope lives is inside a
    /// labelled block, so a jump to the loop around the block names that loop.
    pub(crate) fn enter_labelled_block(&self) -> LabelledBlockScope<'_> {
        self.labelled_blocks
            .borrow_mut()
            .push(self.open_loops.borrow().len());
        LabelledBlockScope { state: self }
    }

    /// Whether text of the innermost loop's body, which iterates at
    /// `continue_target`, follows the region being written: it is inside the
    /// labelled block opened in that body, or ahead of a join
    /// pending there.
    pub(crate) fn body_continues_after(&self, continue_target: smelt_mir::BlockId) -> bool {
        self.innermost_loop_needs_label(self.open_loops.borrow().len())
            || self
                .loop_join_stops
                .borrow()
                .iter()
                .any(|stop| stop.loop_context == continue_target)
    }

    /// The jump that ends an iteration of the innermost loop (`continue;`).
    pub(crate) fn innermost_continue(&self) -> String {
        self.innermost_jump("continue")
    }

    /// The jump that leaves the innermost loop (`break;`).
    pub(crate) fn innermost_break(&self) -> String {
        self.innermost_jump("break")
    }

    /// `keyword` to the innermost loop, naming it where Rust requires.
    fn innermost_jump(&self, keyword: &str) -> String {
        let mut loops = self.open_loops.borrow_mut();
        let depth = loops.len();
        match loops.last_mut() {
            Some(open) if self.innermost_loop_needs_label(depth) => {
                open.labelled = true;
                format!("    {keyword} {};\n", loop_label(open.header))
            }
            _ => format!("    {keyword};\n"),
        }
    }

    /// Every pending join block.
    pub(crate) fn pending_joins(&self) -> Vec<smelt_mir::BlockId> {
        self.loop_join_stops
            .borrow()
            .iter()
            .map(|stop| stop.join)
            .collect()
    }

    /// Push a generated loop whose opening line starts at byte `opened_at` of
    /// the output buffer, for as long as the returned scope lives.
    ///
    /// `continue_target` is where an iteration ends (the header, or `latch`
    /// when the loop closes each iteration with a latch block's statements);
    /// `break_block` is the loop's exit, when it has one; `exit_join` is where
    /// its early exits rejoin that exit, when that is past it.
    pub(crate) fn open_loop(
        &self,
        header: smelt_mir::BlockId,
        latch: Option<smelt_mir::BlockId>,
        break_block: Option<smelt_mir::BlockId>,
        exit_join: Option<smelt_mir::BlockId>,
        opened_at: usize,
    ) -> OpenLoopScope<'_> {
        self.open_loops.borrow_mut().push(OpenLoop {
            header,
            continue_target: latch.unwrap_or(header),
            has_latch: latch.is_some(),
            break_block,
            exit_join,
            labelled: false,
            exit_join_used: false,
        });
        OpenLoopScope {
            state: self,
            opened_at,
            closed: false,
        }
    }

    /// The labelled jump an edge to `target` needs when `target` ends an
    /// iteration of, or exits, an open loop OTHER than the innermost one.
    ///
    /// Edges to the innermost loop's own targets are the region walker's
    /// plain `continue`/`break` and are left to it; so is a block that is also
    /// one of the innermost loop's targets. Otherwise the innermost-out search
    /// finds the nearest enclosing loop the edge ends or leaves, marks it as
    /// labelled, and answers the jump. A walker that ignored this re-entered
    /// the enclosing loop's header as straight-line code and closed the cycle
    /// with a bare `continue` of the INNER loop: a source `continue outer`
    /// then skipped the outer update and never terminated.
    pub(crate) fn enclosing_loop_jump(&self, target: smelt_mir::BlockId) -> Option<LoopJump> {
        let mut loops = self.open_loops.borrow_mut();
        let (innermost, enclosing) = loops.split_last_mut()?;
        if target == innermost.continue_target
            || target == innermost.header
            || Some(target) == innermost.break_block
        {
            return None;
        }
        // The innermost loop's exit join is no plain target of its walker:
        // reaching it leaves the labelled block, whichever loop is innermost.
        if Some(target) == innermost.exit_join {
            innermost.exit_join_used = true;
            return Some(LoopJump::BreakToExitJoin {
                header: innermost.header,
            });
        }
        let (index, jump) = Self::jump_into(enclosing, target)?;
        if let Some(open) = enclosing.get_mut(index) {
            Self::mark_used(open, jump);
        }
        Some(LoopJump::labelled(jump))
    }

    /// Record that `jump` named `open`: its loop label, or its exit block.
    fn mark_used(open: &mut OpenLoop, jump: LoopJump) {
        if matches!(jump, LoopJump::BreakToExitJoin { .. }) {
            open.exit_join_used = true;
        } else {
            open.labelled = true;
        }
    }

    /// The jump an edge to `target` needs when it ends an iteration of, or
    /// leaves, ANY open loop, the innermost included (as a plain
    /// `continue`/`break`); `None` when `target` belongs to no open loop.
    pub(crate) fn open_loop_jump(&self, target: smelt_mir::BlockId) -> Option<LoopJump> {
        let mut loops = self.open_loops.borrow_mut();
        let innermost = loops.len().checked_sub(1)?;
        let (index, jump) = Self::jump_into(&loops[..], target)?;
        if index == innermost
            && !matches!(jump, LoopJump::BreakToExitJoin { .. })
            && !self.innermost_loop_needs_label(loops.len())
        {
            return Some(jump);
        }
        if let Some(open) = loops.get_mut(index) {
            Self::mark_used(open, jump);
        }
        Some(LoopJump::labelled(jump))
    }

    /// The nearest loop of `loops` (innermost last) that `target` ends an
    /// iteration of or leaves, with its index and the unlabelled jump.
    fn jump_into(loops: &[OpenLoop], target: smelt_mir::BlockId) -> Option<(usize, LoopJump)> {
        loops.iter().enumerate().rev().find_map(|(index, open)| {
            let jump = if target == open.continue_target {
                LoopJump::Continue {
                    header: open.header,
                    latch: open.has_latch.then_some(open.continue_target),
                    labelled: false,
                }
            } else if target == open.header {
                // Straight to the header: Rust's `continue` re-runs it
                // without the latch statements, as the edge does.
                LoopJump::Continue {
                    header: open.header,
                    latch: None,
                    labelled: false,
                }
            } else if Some(target) == open.break_block {
                LoopJump::Break {
                    header: open.header,
                    labelled: false,
                }
            } else if Some(target) == open.exit_join {
                LoopJump::BreakToExitJoin {
                    header: open.header,
                }
            } else {
                return None;
            };
            Some((index, jump))
        })
    }

    /// Whether `block` heads, or ends an iteration of, the innermost open
    /// loop, so that a cycle closing on it is that loop's own `continue`.
    pub(crate) fn is_innermost_loop_continue(&self, block: smelt_mir::BlockId) -> bool {
        self.open_loops
            .borrow()
            .last()
            .is_some_and(|open| block == open.header || block == open.continue_target)
    }

    /// Every header, continue target and exit block of the open loops: the
    /// blocks a cycle must not cross to count as a loop nested inside them.
    pub(crate) fn open_loop_boundaries(&self) -> Vec<smelt_mir::BlockId> {
        self.open_loops
            .borrow()
            .iter()
            .flat_map(|open| {
                [
                    Some(open.header),
                    Some(open.continue_target),
                    open.break_block,
                    open.exit_join,
                ]
            })
            .flatten()
            .collect()
    }

    /// Whether a generated loop is open around the code being emitted.
    pub(crate) fn in_open_loop(&self) -> bool {
        !self.open_loops.borrow().is_empty()
    }
}
