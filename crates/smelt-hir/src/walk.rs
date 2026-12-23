//! Every statement a block or an expression can run.
//!
//! A statement does not only sit in the block of a loop or a branch: `f(i++)`
//! is an [`ExprKind::Block`] whose statement is the write. A question such as
//! "does this loop write that variable" has to look in both, so both are walked
//! here, once. A closure's body is another [`Body`] and is not entered: it runs
//! when it is called, not where it is written.

use std::collections::HashSet;

use crate::body::{Body, Pattern, Stmt};
use crate::expr::ExprKind;
use crate::ids::{BlockId, ExprId, LocalId, PatternId};

impl ExprKind {
    /// The direct child expressions, in evaluation order.
    #[must_use]
    pub fn child_exprs(&self) -> Vec<ExprId> {
        let mut found = Vec::new();
        // Mapped only to visit the children; the copy is dropped.
        drop(self.clone().try_map_child_exprs(&mut |child| {
            found.push(child);
            Ok::<_, std::convert::Infallible>(child)
        }));
        found
    }
}

impl Stmt {
    /// The expressions the statement itself evaluates, assignment targets
    /// included, and the blocks it runs.
    #[must_use]
    pub fn parts(&self) -> (Vec<ExprId>, Vec<BlockId>) {
        match self {
            Self::Let { value, .. } | Self::Return(value) => {
                (value.iter().copied().collect(), Vec::new())
            }
            Self::Assign { target, value } => (vec![*target, *value], Vec::new()),
            Self::Expr(value) | Self::Throw(value) => (vec![*value], Vec::new()),
            Self::If {
                cond,
                then_block,
                else_block,
            } => (
                vec![*cond],
                std::iter::once(*then_block).chain(*else_block).collect(),
            ),
            Self::While { cond, body } => (vec![*cond], vec![*body]),
            Self::WhileUpdate {
                cond,
                body,
                update_target,
                update_value,
            } => (vec![*cond, *update_target, *update_value], vec![*body]),
            Self::WhileUpdateBlock { cond, body, update } => (vec![*cond], vec![*body, *update]),
            Self::For { iter, body, .. } => (vec![*iter], vec![*body]),
            Self::Match {
                scrutinee,
                arms,
                default,
            } => (
                vec![*scrutinee],
                arms.iter().map(|arm| arm.body).chain(*default).collect(),
            ),
            Self::TryCatch {
                body,
                catch_body,
                finally_body,
                ..
            } => (
                Vec::new(),
                std::iter::once(*body)
                    .chain(*catch_body)
                    .chain(*finally_body)
                    .collect(),
            ),
            Self::Break
            | Self::Continue
            | Self::LabelStart { .. }
            | Self::LabelEnd(_)
            | Self::BreakLabel(_)
            | Self::ContinueLabel(_) => (Vec::new(), Vec::new()),
        }
    }
}

impl Body {
    /// Calls `visit` on every statement that running `blocks` and evaluating
    /// `exprs` can run, at any depth, each once.
    pub fn visit_statements(
        &self,
        mut blocks: Vec<BlockId>,
        mut exprs: Vec<ExprId>,
        visit: &mut dyn FnMut(&Stmt),
    ) {
        let mut seen_blocks = HashSet::new();
        let mut seen_exprs = HashSet::new();
        loop {
            if let Some(id) = exprs.pop() {
                if !seen_exprs.insert(id) {
                    continue;
                }
                match &self.exprs[id.0 as usize].kind {
                    ExprKind::Block(block) => blocks.push(*block),
                    kind => exprs.extend(kind.child_exprs()),
                }
            } else if let Some(id) = blocks.pop() {
                if !seen_blocks.insert(id) {
                    continue;
                }
                let block = &self.blocks[id.0 as usize];
                exprs.extend(block.tail);
                for stmt in &block.stmts {
                    let stmt = &self.stmts[stmt.0 as usize];
                    visit(stmt);
                    let (own_exprs, own_blocks) = stmt.parts();
                    exprs.extend(own_exprs);
                    blocks.extend(own_blocks);
                }
            } else {
                return;
            }
        }
    }

    /// Every local the pattern binds.
    #[must_use]
    pub fn pattern_locals(&self, pattern: PatternId) -> Vec<LocalId> {
        match &self.patterns[pattern.0 as usize] {
            Pattern::Binding(local) => vec![*local],
            Pattern::Tuple(items) => items
                .iter()
                .flat_map(|item| self.pattern_locals(*item))
                .collect(),
        }
    }
}
