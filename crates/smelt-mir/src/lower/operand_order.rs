//! The order in which one operation evaluates its operands.
//!
//! Every rule of [`volatile_locals`](super::volatile_locals) asks the same
//! question: what can a LATER sibling do to a value an earlier one reads. The
//! siblings are the children of an expression, and the operands of an
//! assignment. JavaScript evaluates the object and the key of `o.xs[i] = v`
//! before `v`. Python evaluates `v` first, then the object and the key, except
//! in `xs[i] += v`, which has to read `xs[i]` to begin with.

use std::collections::{HashMap, HashSet};

use smelt_hir::{Body, Expr, ExprId, ExprKind, Language, LocalId, Span, Stmt, Type, TypeInterner};

use super::volatile_locals::assigned_local;

/// The expression at `id` of `body`.
pub(super) fn expr_at(body: &Body, id: ExprId) -> Option<&Expr> {
    body.exprs.get(usize::try_from(id.0).ok()?)
}

/// The operands of each expression and assignment of one body, each group in the
/// order it is evaluated.
pub(super) type OperandGroups = Vec<Vec<ExprId>>;

/// The operands of every expression and assignment of `body`, each in the order
/// they are evaluated. `language` names the language of the file a span is in,
/// `types` holds their types,
/// and `converting` is [`crate::Mir::objects_convert_themselves`].
pub(super) fn operand_groups(
    types: &TypeInterner,
    body: &Body,
    language: impl Fn(Span) -> Language,
    converting: bool,
) -> OperandGroups {
    let of_expressions = body
        .exprs
        .iter()
        .flat_map(|expr| expression_operands(types, body, &expr.kind, converting));
    let of_assignments = body.stmts.iter().filter_map(|stmt| {
        let (Stmt::Assign { target, value }
        | Stmt::WhileUpdate {
            update_target: target,
            update_value: value,
            ..
        }) = stmt
        else {
            return None;
        };
        let place = place_operands(body, *target);
        let span = expr_at(body, *target)?.span;
        Some(
            if language(span) == Language::Python && !is_augmented(body, *target, *value) {
                std::iter::once(*value).chain(place).collect()
            } else {
                place.into_iter().chain([*value]).collect()
            },
        )
    });
    of_expressions
        .chain(of_assignments)
        .filter(|operands| operands.len() > 1)
        .collect()
}

/// The operands of the expression `kind`, in groups whose later members run
/// after its earlier ones are read.
///
/// A binary operator evaluates both of its operands before it converts either
/// to a primitive, the left one first. A conversion may call a method of the
/// program, so a value the operator reads after it, or whose storage is still
/// borrowed while it runs, is the earlier member of a group it ends.
fn expression_operands(
    types: &TypeInterner,
    body: &Body,
    kind: &ExprKind,
    converting: bool,
) -> OperandGroups {
    let ExprKind::BinOp { lhs, rhs, .. } = kind else {
        return vec![kind.child_exprs()];
    };
    let (left, left_conversion) = converted_value(body, *lhs);
    let (right, right_conversion) = converted_value(body, *rhs);
    let mut groups = vec![vec![left, right]];
    if !converting {
        return groups;
    }
    let mut runs_after = |value: ExprId, conversion: Option<ExprId>| {
        groups.extend(conversion.map(|run| vec![value, run]));
    };
    runs_after(right, left_conversion);
    // An operand is handed to its own conversion, and the left one is used
    // before the right one converts, so only a borrow can outlive the read.
    if !answers_an_owned_value(types, body, left) {
        runs_after(left, left_conversion);
        runs_after(left, right_conversion);
    }
    if !answers_an_owned_value(types, body, right) {
        runs_after(right, right_conversion);
    }
    groups
}

/// The value `operand` converts and the conversion, when it is an object
/// conversion; the operand itself otherwise.
fn converted_value(body: &Body, operand: ExprId) -> (ExprId, Option<ExprId>) {
    if let Some(ExprKind::PrimitiveCast { op, operand: value }) =
        expr_at(body, operand).map(|found| &found.kind)
        && op.converts_objects()
    {
        return (*value, Some(operand));
    }
    (operand, None)
}

/// Whether the read `expr` answers a value of its own and leaves no storage
/// borrowed: a member of an erased value, which the runtime copies out.
fn answers_an_owned_value(types: &TypeInterner, body: &Body, expr: ExprId) -> bool {
    let Some(ExprKind::Field { receiver, .. } | ExprKind::Index { receiver, .. }) =
        expr_at(body, expr).map(|found| &found.kind)
    else {
        return false;
    };
    expr_at(body, *receiver).is_some_and(|found| types.get(found.ty) == Some(&Type::Unknown))
}

/// Whether `target = value` stores what it computed from the target itself
/// (`xs[i] += 1`): the two share the object they read.
pub(super) fn is_augmented(body: &Body, target: ExprId, value: ExprId) -> bool {
    let mut place = place_operands(body, target);
    place.truncate(1);
    let Some(root) = place.first() else {
        return false;
    };
    let mut shared = false;
    body.visit_run(
        Vec::new(),
        vec![value],
        |expr| shared |= expr == *root,
        |_| {},
    );
    shared
}

/// What evaluating the place `target` reads before the value is stored: its
/// root object, then each key on the way. Empty for a plain local.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other expression is the root of the place"
)]
fn place_operands(body: &Body, target: ExprId) -> Vec<ExprId> {
    let mut keys = Vec::new();
    let mut place = target;
    while let Some(expr) = expr_at(body, place) {
        place = match &expr.kind {
            ExprKind::TypeAssert { value }
            | ExprKind::UnknownCast { value, .. }
            | ExprKind::PresentValue { value, .. } => *value,
            ExprKind::Field { receiver, .. }
            | ExprKind::OptionalField { receiver, .. }
            | ExprKind::TupleIndex {
                tuple: receiver, ..
            } => *receiver,
            ExprKind::Index { receiver, index }
            | ExprKind::OptionalIndex {
                receiver, index, ..
            } => {
                keys.push(*index);
                *receiver
            }
            _ => break,
        };
    }
    if place != target {
        keys.push(place);
    }
    keys.reverse();
    keys
}

/// What evaluating each expression of one body writes, computed once each.
pub(super) struct Writes<'hir> {
    /// The body the expressions belong to.
    body: &'hir Body,
    /// Whether an expression holds a statement at any depth.
    holds_statement: HashMap<ExprId, bool>,
}

impl<'hir> Writes<'hir> {
    /// Nothing known yet about `body`.
    pub(super) fn of(body: &'hir Body) -> Self {
        Self {
            body,
            holds_statement: HashMap::new(),
        }
    }

    /// The locals evaluating `expr` assigns as a whole itself. What a closure
    /// writes is not one of these: it makes the local volatile.
    pub(super) fn locals(&mut self, expr: ExprId) -> HashSet<LocalId> {
        let mut written = HashSet::new();
        if self.holds_statement(expr) {
            self.body.visit_statements(Vec::new(), vec![expr], |stmt| {
                written.extend(assigned_local(self.body, stmt));
            });
        }
        written
    }

    /// Whether `expr` holds a statement: almost no expression does, and only
    /// one that does is searched for writes.
    fn holds_statement(&mut self, expr: ExprId) -> bool {
        if let Some(known) = self.holds_statement.get(&expr) {
            return *known;
        }
        let kind = expr_at(self.body, expr).map(|found| &found.kind);
        let answer = kind.is_some_and(|kind| {
            matches!(kind, ExprKind::Block(_))
                || kind
                    .child_exprs()
                    .into_iter()
                    .any(|child| self.holds_statement(child))
        });
        self.holds_statement.insert(expr, answer);
        answer
    }
}

/// The locals of `written` that evaluating `expr` reads.
pub(super) fn locals_read(
    body: &Body,
    expr: ExprId,
    written: &HashSet<LocalId>,
) -> HashSet<LocalId> {
    let mut read = HashSet::new();
    if !written.is_empty() {
        body.visit_run(
            Vec::new(),
            vec![expr],
            |id| {
                if let Some(ExprKind::Local(local)) = expr_at(body, id).map(|found| &found.kind)
                    && written.contains(local)
                {
                    read.insert(*local);
                }
            },
            |_| {},
        );
    }
    read
}
