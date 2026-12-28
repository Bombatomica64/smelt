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

/// What a statement evaluates and runs.
#[derive(Debug, Default)]
pub struct StmtParts {
    /// The expressions the statement itself evaluates, assignment targets
    /// included.
    pub exprs: Vec<ExprId>,
    /// The blocks it runs.
    pub blocks: Vec<BlockId>,
}

impl Stmt {
    /// The expressions the statement itself evaluates, assignment targets
    /// included, and the blocks it runs.
    #[must_use]
    pub fn parts(&self) -> StmtParts {
        let (exprs, blocks) = match self {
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
            Self::Managed {
                body,
                catch_body,
                leave_body,
                ..
            } => (Vec::new(), vec![*body, *catch_body, *leave_body]),
            Self::Break
            | Self::Continue
            | Self::LabelStart { .. }
            | Self::LabelEnd(_)
            | Self::BreakLabel(_)
            | Self::ContinueLabel(_) => (Vec::new(), Vec::new()),
        };
        StmtParts { exprs, blocks }
    }
}

impl Body {
    /// Calls `visit` on every statement that running `blocks` and evaluating
    /// `exprs` can run, at any depth, each once.
    pub fn visit_statements(
        &self,
        blocks: Vec<BlockId>,
        exprs: Vec<ExprId>,
        mut visit: impl FnMut(&Stmt),
    ) {
        self.visit_run(blocks, exprs, |_| {}, &mut visit);
    }

    /// Calls `expr` on every expression and `stmt` on every statement that
    /// running `blocks` and evaluating `exprs` can evaluate or run, at any
    /// depth, each once.
    pub fn visit_run(
        &self,
        mut blocks: Vec<BlockId>,
        mut exprs: Vec<ExprId>,
        mut on_expr: impl FnMut(ExprId),
        mut on_stmt: impl FnMut(&Stmt),
    ) {
        let mut seen_blocks = HashSet::new();
        let mut seen_exprs = HashSet::new();
        loop {
            if let Some(id) = exprs.pop() {
                if !seen_exprs.insert(id) {
                    continue;
                }
                on_expr(id);
                let kind = &self.exprs[id.0 as usize].kind;
                if let ExprKind::Block(block) = kind {
                    blocks.push(*block);
                } else {
                    exprs.extend(kind.child_exprs());
                }
            } else if let Some(id) = blocks.pop() {
                if !seen_blocks.insert(id) {
                    continue;
                }
                let block = &self.blocks[id.0 as usize];
                exprs.extend(block.tail);
                for stmt in &block.stmts {
                    let stmt = &self.stmts[stmt.0 as usize];
                    on_stmt(stmt);
                    let parts = stmt.parts();
                    exprs.extend(parts.exprs);
                    blocks.extend(parts.blocks);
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
