//! An int32 record under a type that says `number`: the one place that allows it.
//!
//! `show(cursor)`, with `show(p: { column: number })`, gives the record a
//! second name through which any number could be stored, so it is refused. It is
//! allowed where the name is only read. That is a question about one body: a
//! name that is written, passed on, stored or captured is not only read, and
//! neither is one used in a way this module does not know. No call is followed.
//!
//! The generated code converts the record, so the second name is a copy, taken
//! where the name is bound. While it can be read, its body must not change an
//! int32 record either: the copy would keep the old value. A change made by
//! another function that the body calls is not looked for.

use std::collections::HashSet;

use smelt_hir::{
    BinOp, Body, BodyId, BodyKind, ExprId, ExprKind, Item, LocalId, PrimitiveCastOp, Stmt, Type,
};

use super::records::{Records, is_scalar};
use super::{ModuleBuilder, expr_at};

/// The parameters that the functions called directly only read.
pub(super) type ReadOnlyParameters = HashSet<(BodyId, LocalId)>;

impl ModuleBuilder<'_> {
    /// The parameters that are only read, of the functions that the bodies from
    /// `first_body` on call by name.
    pub(super) fn int32_read_only_parameters(
        &self,
        first_body: usize,
        records: &Records,
    ) -> ReadOnlyParameters {
        let krate = &self.ctx.krate;
        let mut found = HashSet::new();
        let mut seen = HashSet::new();
        for body in krate.bodies.iter().skip(first_body) {
            for expr in &body.exprs {
                let ExprKind::Call { callee, .. } = &expr.kind else {
                    continue;
                };
                let ExprKind::Item(item, _) = expr_at(body, *callee).kind else {
                    continue;
                };
                if let Some(Item::Function(function)) = krate.items.get(item.0 as usize)
                    && let Some(id) = function.body
                    && seen.insert(id)
                    && let Some(called) = krate.bodies.get(id.0 as usize)
                    && matches!(called.kind(), BodyKind::Sync)
                    && !self.changes_an_int32_record(called, records)
                {
                    found.extend(
                        function
                            .params
                            .iter()
                            .filter(|param| self.only_read(called, param.local))
                            .map(|param| (id, param.local)),
                    );
                }
            }
        }
        found
    }

    /// Whether the variable `local` is only read, in a body that changes no
    /// int32 record.
    pub(super) fn int32_read_only_variable(
        &self,
        body: &Body,
        local: LocalId,
        records: &Records,
    ) -> bool {
        self.only_read(body, local) && !self.changes_an_int32_record(body, records)
    }

    /// Whether every use of `name` only reads it, or a part of it.
    fn only_read(&self, body: &Body, name: LocalId) -> bool {
        // The names and the expressions through which the record is reached.
        let mut names = vec![name];
        let mut reached: HashSet<ExprId> = HashSet::new();
        loop {
            let known = (names.len(), reached.len());
            for (index, expr) in body.exprs.iter().enumerate() {
                let id = ExprId(u32::try_from(index).unwrap_or(u32::MAX));
                match &expr.kind {
                    ExprKind::Local(local) if names.contains(local) => {
                        reached.insert(id);
                    }
                    ExprKind::Lambda { .. } => return false,
                    ExprKind::Closure(closure)
                        if closure
                            .captures
                            .iter()
                            .any(|capture| names.contains(&capture.source_local)) =>
                    {
                        return false;
                    }
                    _ => {}
                }
                for (place, operand) in expr.kind.child_exprs().into_iter().enumerate() {
                    if reached.contains(&operand) {
                        if !self.reads_int32_operand(body, id, place) {
                            return false;
                        }
                        if self
                            .ctx
                            .krate
                            .types
                            .get(expr.ty)
                            .is_none_or(|ty| !is_scalar(ty))
                        {
                            reached.insert(id);
                        }
                    }
                }
            }
            for block in &body.blocks {
                if block.tail.is_some_and(|tail| reached.contains(&tail)) {
                    return false;
                }
            }
            for statement in &body.stmts {
                match statement {
                    Stmt::Let {
                        pat,
                        value: Some(value),
                        ..
                    }
                    | Stmt::For {
                        pat, iter: value, ..
                    } if reached.contains(value) => {
                        for local in body.pattern_locals(*pat) {
                            if !names.contains(&local) {
                                names.push(local);
                            }
                        }
                    }
                    Stmt::Assign { target, value }
                    | Stmt::WhileUpdate {
                        update_target: target,
                        update_value: value,
                        ..
                    } if reached.contains(value)
                        || Self::int32_written_record(body, *target)
                            .is_some_and(|record| reached.contains(&record)) =>
                    {
                        return false;
                    }
                    Stmt::Return(Some(value))
                    | Stmt::Throw(value)
                    | Stmt::Match {
                        scrutinee: value, ..
                    } if reached.contains(value) => {
                        return false;
                    }
                    _ => {}
                }
            }
            if (names.len(), reached.len()) == known {
                return true;
            }
        }
    }

    /// Whether the expression `id` only reads its operand number `place`, or
    /// comes to a part of it.
    fn reads_int32_operand(&self, body: &Body, id: ExprId, place: usize) -> bool {
        match &expr_at(body, id).kind {
            ExprKind::Field { .. }
            | ExprKind::OptionalField { .. }
            | ExprKind::Index { .. }
            | ExprKind::OptionalIndex { .. }
            | ExprKind::Len { .. }
            | ExprKind::CollectionLen { .. }
            | ExprKind::TupleIndex { .. }
            | ExprKind::ListProjection { .. }
            | ExprKind::DictProjection { .. }
            | ExprKind::UnaryOp { .. }
            | ExprKind::TypeAssert { .. } => true,
            ExprKind::Conditional { .. } => place == 0,
            // `p === undefined`; two records are compared by identity, which a
            // copy does not have.
            ExprKind::BinOp { op, lhs, rhs } => {
                !matches!(op, BinOp::And | BinOp::Or)
                    && [lhs, rhs].into_iter().any(|side| {
                        matches!(
                            self.ctx.krate.types.get(expr_at(body, *side).ty),
                            Some(Type::None(_))
                        )
                    })
            }
            _ => false,
        }
    }

    /// The record that an assignment to `target` writes; `None` for a variable.
    fn int32_written_record(body: &Body, target: ExprId) -> Option<ExprId> {
        match &expr_at(body, target).kind {
            ExprKind::PrimitiveCast {
                op: PrimitiveCastOp::ToFloat,
                operand,
            } => Self::int32_written_record(body, *operand),
            kind => kind.child_exprs().first().copied(),
        }
    }

    /// Whether the body assigns a member or an element of something that holds
    /// an int32, or changes such a container.
    fn changes_an_int32_record(&self, body: &Body, records: &Records) -> bool {
        let holds = |value: ExprId| records.holds(&self.ctx.krate.types, expr_at(body, value).ty);
        body.stmts.iter().any(|statement| {
            matches!(
                statement,
                Stmt::Assign { target, .. } | Stmt::WhileUpdate { update_target: target, .. }
                    if Self::int32_written_record(body, *target).is_some_and(holds)
            )
        }) || body.exprs.iter().any(|expr| {
            matches!(
                expr.kind,
                ExprKind::ListPush { .. }
                    | ExprKind::ListInsert { .. }
                    | ExprKind::ListExtend { .. }
                    | ExprKind::ListUnshift { .. }
                    | ExprKind::ListSplice { mutate: true, .. }
                    | ExprKind::ListFill { .. }
                    | ExprKind::ListCopyWithin { .. }
                    | ExprKind::ListReverse { .. }
                    | ExprKind::ListSort { .. }
                    | ExprKind::ListPop { .. }
                    | ExprKind::ListRemove { .. }
                    | ExprKind::ListClear { .. }
                    | ExprKind::SetAdd { .. }
                    | ExprKind::SetRemove { .. }
                    | ExprKind::SetClear { .. }
                    | ExprKind::SetUpdate { .. }
                    | ExprKind::DictSet { .. }
                    | ExprKind::DictSetDefault { .. }
                    | ExprKind::DictRemoveKey { .. }
                    | ExprKind::DictPop { .. }
                    | ExprKind::DictPopItem { .. }
                    | ExprKind::DictClear { .. }
                    | ExprKind::DictUpdate { .. }
                    | ExprKind::DictAssign { .. }
            ) && expr.kind.child_exprs().first().is_some_and(|operand| {
                // `Object.assign` changes the record behind its erased view.
                let mut changed = *operand;
                while let ExprKind::TypeAssert { value } = expr_at(body, changed).kind {
                    changed = value;
                }
                holds(changed)
            })
        })
    }
}
