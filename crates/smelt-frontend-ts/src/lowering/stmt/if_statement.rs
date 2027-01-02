//! An `if` statement, and what its guard proves for the statements after it.

use crate::SmeltError;
use crate::lowering::ModuleBuilder;
use oxc::ast::ast::{IfStatement, Statement};
use smelt_hir::{BlockId, Body, Stmt};

impl ModuleBuilder<'_> {
    /// Lower an `if` into `block`, each branch through `lower_branch`.
    ///
    /// The bodies an `if` may stand in differ only in how they lower a
    /// statement: a callback written out as a loop turns a `return` into the
    /// next round. What the guard proves, in the branches and after them, is
    /// the same in all of them.
    pub(in crate::lowering) fn if_statement(
        &mut self,
        if_stmt: &IfStatement<'_>,
        body: &mut Body,
        block: BlockId,
        lower_branch: impl Fn(&mut Self, &Statement<'_>, &mut Body) -> Result<BlockId, SmeltError>,
    ) -> Result<(), SmeltError> {
        let cond = self.condition_expression(&if_stmt.test, body)?;
        let then_narrowing = self.guard_narrowing(&if_stmt.test, body);
        let mut branches = vec![&if_stmt.consequent];
        branches.extend(&if_stmt.alternate);
        let mut join = self.open_join(&branches);
        // Assignments performed only within this branch are flow facts
        // for the branch, not for statements reached from either path.
        let then_block = self.with_narrowing(Some(then_narrowing.unwrap_or_default()), |this| {
            let then_block = lower_branch(this, &if_stmt.consequent, body)?;
            this.end_branch(&mut join, Some(&if_stmt.consequent), body);
            Ok::<_, SmeltError>(then_block)
        })?;
        let else_narrowing = self.inverse_guard_narrowing(&if_stmt.test, body);
        let else_block = self.with_narrowing(Some(else_narrowing.unwrap_or_default()), |this| {
            let alternate = if_stmt.alternate.as_ref();
            let else_block = alternate
                .map(|branch| lower_branch(this, branch, body))
                .transpose()?;
            this.end_branch(&mut join, alternate, body);
            Ok::<_, SmeltError>(else_block)
        })?;
        self.close_join(join, body);
        body.push_stmt_to_block(
            block,
            Stmt::If {
                cond,
                then_block,
                else_block,
            },
        );
        if if_stmt.alternate.is_none()
            && Self::statement_must_exit(&if_stmt.consequent)
            && let Some(narrowing) = self.inverse_guard_narrowing(&if_stmt.test, body)
        {
            #[expect(
                clippy::iter_over_hash_type,
                reason = "keyed inserts into the narrowing scope"
            )]
            for (name, target) in narrowing {
                self.apply_narrowing(name, target);
            }
        }
        // Default-initialization idiom `if (x == null) { x = <value>; }`:
        // both paths leave `x` non-null (the not-taken path by the nullish
        // guard's inverse, the taken path by the reassignment), so narrow
        // `x` to its non-null type after the `if`. This runs alongside the
        // must-exit case above (a reassigning branch does not exit) and lets
        // later reads/writes such as `x[i] = ...` see the concrete list.
        if if_stmt.alternate.is_none()
            && let Some((name, non_null_ty)) = self.optional_none_inverse_guard(&if_stmt.test, body)
            && Self::branch_reassigns_to_nonnull(&if_stmt.consequent, &name)
        {
            self.apply_narrowing(name, non_null_ty);
        }
        // Branch-join narrowing for the two-armed form
        // `if (cond) { x = <nonnull>; } else { x = <nonnull>; }`: both
        // arms leave `x` non-null on their respective paths, so `x` is
        // non-null after the join regardless of which arm ran. Narrow
        // every optional local that is reassigned to a non-null value at
        // the top level of *both* arms to its non-null type; this lets
        // later reads/writes see the concrete type instead of the
        // declared `Optional<T>` (e.g. `fromIndex?: number` reassigned in
        // both arms then indexed as `f64`).
        if let Some(alternate) = &if_stmt.alternate {
            for name in Self::branch_top_level_assigned_names(&if_stmt.consequent) {
                if Self::branch_reassigns_to_nonnull(&if_stmt.consequent, &name)
                    && Self::branch_reassigns_to_nonnull(alternate, &name)
                    && let Some(non_null_ty) = self.optional_local_nonnull_type(&name, body)
                {
                    self.apply_narrowing(name, non_null_ty);
                }
            }
        }
        Ok(())
    }
}
