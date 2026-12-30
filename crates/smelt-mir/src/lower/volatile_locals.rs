//! Which locals can change while one expression is being evaluated.
//!
//! [`LoweringCtx::lower_expr`] answers a local read with the place itself, and
//! the statement that consumes the operand reads it later, after every sibling
//! operand has been lowered. For most locals nothing can happen in between. For
//! these it can, and JavaScript fixes the value where the read is evaluated, so
//! `pair(x, bump())` with a `bump` that writes `x` passes the old `x`:
//!
//! * a local a closure writes, at any nesting depth: any later call can run it;
//! * in a closure body, a capture of such a local, since a sibling closure holds
//!   the same cell;
//! * a local one operand reads and a later one writes: `pair(a, a++)`, where the
//!   write is a statement of an [`ExprKind::Block`] operand. The object, the key
//!   and the value of an assignment are such operands: `xs[i] = (i = 2, 7)`
//!   writes the element the old `i` names ([`operand_order`](super::operand_order)).
//!
//! Reads of these are snapshotted into a temporary at the point of evaluation.
//! A collection an operation changes in place is read where it is changed, so that
//! the change reaches the local; it is snapshotted too when a later operand can
//! replace it: `xs.push((xs = [], 4))` pushes onto the old list, which the
//! snapshot is another handle on. A module global is held the same way.
//!
//! The optimizer's [`TempCopyForwarding`](crate::opt::TempCopyForwarding) removes
//! every snapshot nothing can invalidate, so this costs nothing when the operands
//! around it are plain.
//!
//! A field or element read is the same lazy place, but any call can reach the
//! object through another name, so no set of locals answers it. Such a read is
//! snapshotted when a LATER sibling operand can run code: `pair(c.n, inc())`. A
//! field nothing in the crate can write cannot change, so its read stays a
//! place; a keyed write with a non-literal key (`o[k] = v`) or an
//! `Object.assign` can write any field of a receiver of the target's type (of
//! any receiver when the target is wholly erased). A member read of an erased
//! value throws when the value is absent, and does so before the sibling runs, so
//! it is snapshotted whatever its name. So does a call through a field nothing has
//! set yet (`this.q.f(g())`), and only a record made of a further one of its kind
//! has such a field ([`passes::unset_fields`](super::passes::unset_fields)).
//! A read that can run a getter ([`Getters`](crate::getters::Getters)) counts as
//! running code. It is snapshotted ahead of a later sibling that runs code or reads
//! state a getter can write, and does so before the operation:
//! `show(level.value, reads)` runs the getter, then reads the `reads` it wrote. A
//! constant or `"a" + n` after it is the same whenever it is made.
//! Two such reads side by side stay in place, where they run in order. One whose
//! value a statement discards (`level.value;`) is snapshotted too: no operation
//! would read the place. So do a read that can throw and a read of an untyped value
//! after it (`a.x === b.x`), when both answer untyped values: an operation takes
//! such an operand once, in order.
//!
//! A runtime-modelled op can change its receiver's state without running source
//! code: `re.test(s)` moves `re.lastIndex` (the op table's `updates_state`
//! fact). A field read of a value of that receiver's type is snapshotted when a
//! LATER sibling contains such an op on a value of the same type:
//! `log(re.lastIndex, re.test(s))`. The rule is keyed by type, as the field
//! write rule is, and touches no other read. A function that contains such an op
//! writes the fields of that type, like one that assigns them.
//!
//! `a && b` and `a || b` between booleans evaluate `b` only when `a` does not
//! decide. As one operation they evaluate both, which nothing can tell while `b`
//! only reads; one whose `b` can run code or throw is lowered as a branch
//! ([`VolatileLocals::is_branch`]).
//!
//! A `for` loop evaluates its iterable once and reads it again before every
//! turn, so the statements of the loop are its later siblings. An iterable that
//! is a local the loop itself writes ([`written_by_loop`]) is held in a temporary:
//! `for (const v of level) { level = next; }` walks the first `level`. The
//! temporary is another handle on the same list, so a push inside the loop is
//! still seen. A loop that leaves its iterable alone reads it in place.
//!
//! [`LoweringCtx::lower_expr`]: super::context::LoweringCtx

use std::collections::{HashMap, HashSet};

use smelt_hir::{
    BinOp, BlockId, Body, BodyId, ClosureExpr, ExprId, ExprKind, ItemId, LocalId, PatternId,
    PrimitiveCastOp, Span, Stmt, Symbol, Type, TypeId, TypeInterner, UnaryOp,
    collect_required_records, leads_back_to_itself,
};

use super::erased_receivers::ErasedReceivers;
use super::operand_order::{OperandGroups, Writes, expr_at, locals_read, operand_groups};
use crate::getter_names::ReadKey;
use crate::getters::Getters;

/// The volatile locals of every HIR body; see the module docs.
#[derive(Debug, Default)]
pub(super) struct VolatileLocals {
    /// Volatile locals by owning body.
    by_body: HashMap<BodyId, HashSet<LocalId>>,
    /// Field and element reads a later sibling can invalidate, by owning body.
    early_reads: HashMap<BodyId, HashSet<ExprId>>,
    /// Reads of a local or a module global whose object a later sibling can
    /// replace, by owning body.
    replaced: HashMap<BodyId, HashSet<ExprId>>,
    /// The `&&` and `||` whose right side must not run needlessly, by body.
    branches: HashMap<BodyId, HashSet<ExprId>>,
    /// The types whose members are read off an erased value.
    erased: ErasedReceivers,
    /// The members a getter can answer.
    getters: Getters,
}

impl VolatileLocals {
    /// Computes the volatile locals of every body of `krate`, whose files are in
    /// the language `language` names. `converting` is
    /// [`crate::Mir::objects_convert_themselves`].
    pub(super) fn of(
        krate: &smelt_hir::Crate,
        language: impl Fn(Span) -> smelt_hir::Language,
        converting: bool,
    ) -> Self {
        let bodies: HashMap<BodyId, &Body> =
            krate.bodies.iter().map(|body| (body.id, body)).collect();
        let written = closure_written_captures(&krate.bodies, &bodies);
        let mut by_body: HashMap<BodyId, HashSet<LocalId>> = HashMap::new();
        for body in &krate.bodies {
            let mut volatile = HashSet::new();
            for closure in closures_of(body) {
                let writes = written.get(&closure.body);
                volatile.extend(
                    closure
                        .captures
                        .iter()
                        .filter(|capture| {
                            capture
                                .body_local
                                .is_some_and(|local| writes.is_some_and(|set| set.contains(&local)))
                        })
                        .map(|capture| capture.source_local),
                );
            }
            by_body.insert(body.id, volatile);
        }
        spread_into_captures(&krate.bodies, &mut by_body);
        let groups: HashMap<BodyId, OperandGroups> = krate
            .bodies
            .iter()
            .map(|body| {
                (
                    body.id,
                    operand_groups(&krate.types, body, &language, converting),
                )
            })
            .collect();
        let no_groups = OperandGroups::new();
        let groups_of = |body: &Body| groups.get(&body.id).unwrap_or(&no_groups);
        let reassigned = reassigned_globals(krate);
        let getters = GetterReads {
            types: &krate.types,
            getters: Getters::of_hir(krate),
            converting,
        };
        let mut replaced = HashMap::new();
        for body in &krate.bodies {
            let volatile = by_body.entry(body.id).or_default();
            let later = LaterWrites::of(body, &getters, groups_of(body), volatile, &reassigned);
            volatile.extend(later.locals);
            replaced.insert(body.id, later.replaced);
        }
        let assigned_fields = assigned_fields(krate);
        let erased = ErasedReceivers::of_hir(krate);
        let endless = endless_records(krate);
        let no_locals = HashSet::new();
        let early_reads = krate
            .bodies
            .iter()
            .map(|body| {
                let siblings = Siblings {
                    groups: groups_of(body),
                    volatile: by_body.get(&body.id).unwrap_or(&no_locals),
                };
                let rules = ReadRules {
                    assigned_fields: &assigned_fields,
                    erased: &erased,
                    endless: &endless,
                };
                let mut reads = early_reads(body, siblings, krate, rules, &getters);
                reads.extend(discarded_getters(body, &krate.types, &getters, &erased));
                (body.id, reads)
            })
            .collect();
        let branches = krate
            .bodies
            .iter()
            .map(|body| (body.id, branches(body, &getters, &erased)))
            .collect();
        Self {
            by_body,
            early_reads,
            replaced,
            branches,
            erased,
            getters: getters.getters,
        }
    }

    /// The members a getter can answer.
    pub(super) const fn getters(&self) -> &Getters {
        &self.getters
    }

    /// The types whose members are read off an erased value.
    pub(super) const fn erased_receivers(&self) -> &ErasedReceivers {
        &self.erased
    }

    /// Whether `local` of `body` is volatile.
    pub(super) fn contains(&self, body: BodyId, local: LocalId) -> bool {
        self.by_body
            .get(&body)
            .is_some_and(|locals| locals.contains(&local))
    }

    /// Whether `expr` of `body` is a read a later sibling can invalidate.
    pub(super) fn is_early_read(&self, body: BodyId, expr: ExprId) -> bool {
        self.early_reads
            .get(&body)
            .is_some_and(|reads| reads.contains(&expr))
    }

    /// Whether `expr` of `body` reads an object a later sibling can replace.
    pub(super) fn is_replaced(&self, body: BodyId, expr: ExprId) -> bool {
        self.replaced
            .get(&body)
            .is_some_and(|reads| reads.contains(&expr))
    }

    /// Whether `expr` of `body` is an `&&` or `||` to lower as a branch.
    pub(super) fn is_branch(&self, body: BodyId, expr: ExprId) -> bool {
        self.branches
            .get(&body)
            .is_some_and(|branches| branches.contains(&expr))
    }
}

/// The `&&` and `||` of `body` whose right side can run code or throw.
fn branches(body: &Body, getters: &GetterReads<'_>, erased: &ErasedReceivers) -> HashSet<ExprId> {
    let mut runs_code = HashMap::new();
    let mut throws = HashMap::new();
    (0..)
        .map(ExprId)
        .zip(&body.exprs)
        .filter_map(|(id, expr)| {
            let ExprKind::BinOp {
                op: BinOp::And | BinOp::Or,
                rhs,
                ..
            } = expr.kind
            else {
                return None;
            };
            Some((id, rhs))
        })
        .filter(|(_, rhs)| {
            can_run_code(body, getters, *rhs, &mut runs_code)
                || can_throw(body, getters.types, erased, *rhs, &mut throws)
        })
        .map(|(id, _)| id)
        .collect()
}

/// Whether evaluating `id` can throw without running source code: an op of it is
/// fallible, or is a read that checks its value. `memo` is as in
/// [`reads_global`].
fn can_throw(
    body: &Body,
    types: &TypeInterner,
    erased: &ErasedReceivers,
    id: ExprId,
    memo: &mut HashMap<ExprId, bool>,
) -> bool {
    if let Some(known) = memo.get(&id) {
        return *known;
    }
    let answer = expr_kind(body, id).is_some_and(|kind| {
        kind.is_fallible()
            || is_checked_read(body, types, erased, kind)
            || children(kind)
                .into_iter()
                .any(|child| can_throw(body, types, erased, child, memo))
    });
    memo.insert(id, answer);
    answer
}

/// Whether `kind` reads a value through a check that fails for some: a member of
/// an erased value, a value that has to be present, or one taken as a narrower
/// type than it is held at.
fn is_checked_read(
    body: &Body,
    types: &TypeInterner,
    erased: &ErasedReceivers,
    kind: &ExprKind,
) -> bool {
    if let ExprKind::Field { receiver, .. } | ExprKind::Index { receiver, .. } = kind {
        return expr_type(body, *receiver)
            .is_some_and(|ty| erased.member_read_can_throw(types, ty));
    }
    if let ExprKind::TypeAssert { value } = kind {
        return matches!(
            expr_type(body, *value).and_then(|ty| types.get(ty)),
            Some(Type::Optional(..) | Type::Unknown | Type::Union(_))
        );
    }
    matches!(
        kind,
        ExprKind::PresentValue { .. } | ExprKind::UnknownCast { .. }
    )
}

/// The type of the expression at `id` of `body`.
fn expr_type(body: &Body, id: ExprId) -> Option<TypeId> {
    body.exprs
        .get(usize::try_from(id.0).ok()?)
        .map(|expr| expr.ty)
}

/// The direct child expressions of `kind`, in evaluation order.
fn children(kind: &ExprKind) -> Vec<ExprId> {
    kind.child_exprs()
}

/// The kind of the expression at `id` of `body`.
fn expr_kind(body: &Body, id: ExprId) -> Option<&ExprKind> {
    expr_at(body, id).map(|expr| &expr.kind)
}

/// Whether evaluating `id` can run source code or store, given what `memo` knows:
/// it does so itself, a child does, or it is handed a function it can call.
fn can_run_code(
    body: &Body,
    getters: &GetterReads<'_>,
    id: ExprId,
    memo: &mut HashMap<ExprId, bool>,
) -> bool {
    if let Some(known) = memo.get(&id) {
        return *known;
    }
    let Some(kind) = expr_kind(body, id) else {
        return false;
    };
    let takes_function = |child: &ExprId| {
        usize::try_from(child.0)
            .ok()
            .and_then(|index| body.exprs.get(index))
            .is_some_and(|expr| matches!(getters.types.get(expr.ty), Some(Type::Function(_))))
    };
    let kids = children(kind);
    let answer = kind.runs_code_or_stores()
        || getters.may_run(body, kind)
        || getters.may_convert_object(body, kind)
        || (!matches!(
            kind,
            ExprKind::ListLit(_) | ExprKind::DictLit(_) | ExprKind::TupleLit(_)
        ) && kids.iter().any(takes_function))
        || kids
            .into_iter()
            .any(|child| can_run_code(body, getters, child, memo));
    memo.insert(id, answer);
    answer
}

/// Whether the operand `id` is still read by the operation itself, after its
/// siblings: a constant, a local nothing else writes, or a member of one that is
/// not among the `held` reads. Any other operand has its value before that.
fn is_read_in_place(
    body: &Body,
    id: ExprId,
    volatile: &HashSet<LocalId>,
    held: &HashSet<ExprId>,
) -> bool {
    let is_settled = |operand: ExprId| {
        let kind = expr_kind(body, operand);
        if let Some(ExprKind::Local(local)) = kind {
            !volatile.contains(local)
        } else {
            matches!(
                kind,
                Some(ExprKind::Literal(_) | ExprKind::Item(..) | ExprKind::Closure(_))
            )
        }
    };
    if let Some(ExprKind::Field { receiver, .. }) = expr_kind(body, id) {
        is_settled(*receiver) && !held.contains(&id)
    } else if let Some(ExprKind::Index { receiver, index }) = expr_kind(body, id) {
        is_settled(*receiver) && is_settled(*index) && !held.contains(&id)
    } else {
        is_settled(id)
    }
}

/// Whether `id` reads a member of an erased value, or of a record of them, and
/// its answer is held erased too.
fn is_erased_read(body: &Body, types: &TypeInterner, erased: &ErasedReceivers, id: ExprId) -> bool {
    let is_erased = |ty: TypeId| erased.member_read_can_throw(types, ty);
    let Some(ExprKind::Field { receiver, .. } | ExprKind::Index { receiver, .. }) =
        expr_kind(body, id)
    else {
        return false;
    };
    expr_type(body, id).is_some_and(is_erased)
        && expr_type(body, *receiver).is_some_and(|ty| {
            is_erased(ty)
                || matches!(types.get(ty), Some(Type::Dict(_, value)) if is_erased(*value))
        })
}

/// Whether the value of `id` depends on something a getter can write: a volatile
/// local, a module global, a field or an element, or what an object holds. A
/// constant, and an operation on constants and on unshared locals of immutable
/// types, do not; nor does a cast or a literal that only takes an object's handle.
fn reads_state(
    body: &Body,
    types: &TypeInterner,
    volatile: &HashSet<LocalId>,
    id: ExprId,
    memo: &mut HashMap<ExprId, bool>,
) -> bool {
    if let Some(known) = memo.get(&id) {
        return *known;
    }
    let Some(kind) = expr_kind(body, id) else {
        return false;
    };
    let answer = if let ExprKind::Local(local) = kind {
        volatile.contains(local)
    } else if matches!(kind, ExprKind::Closure(_)) {
        false
    } else if matches!(
        kind,
        ExprKind::GlobalGet { .. }
            | ExprKind::Field { .. }
            | ExprKind::OptionalField { .. }
            | ExprKind::Index { .. }
    ) {
        true
    } else {
        let takes_handle = matches!(
            kind,
            ExprKind::ListLit(_)
                | ExprKind::DictLit(_)
                | ExprKind::TupleLit(_)
                | ExprKind::TypeAssert { .. }
                | ExprKind::UnknownCast { .. }
                | ExprKind::UnknownIs { .. }
        );
        children(kind).into_iter().any(|child| {
            !takes_handle
                && matches!(expr_kind(body, child), Some(ExprKind::Local(_)))
                && expr_type(body, child).is_none_or(|ty| !is_immutable(types, ty))
                || reads_state(body, types, volatile, child, memo)
        })
    };
    memo.insert(id, answer);
    answer
}

/// Whether a value of type `ty` never changes once it is made.
fn is_immutable(types: &TypeInterner, ty: TypeId) -> bool {
    match types.get(ty) {
        Some(Type::Optional(inner, _)) => is_immutable(types, *inner),
        Some(Type::Union(members)) => members.iter().all(|member| is_immutable(types, *member)),
        other => matches!(
            other,
            Some(
                Type::Bool
                    | Type::Int
                    | Type::PyInt
                    | Type::Float
                    | Type::BigInt
                    | Type::String
                    | Type::PyStr
                    | Type::None(_)
                    | Type::Function(_)
            )
        ),
    }
}

/// Which fields the statements of the crate can write.
#[derive(Debug, Default)]
struct FieldWrites {
    /// Fields written by name: `o.n = v`, or `o["n"] = v` with a literal key.
    names: HashSet<String>,
    /// Receiver types a write whose field is not known statically
    /// (`o[key] = v`, `Object.assign(o, src)`) can reach: any field of a value
    /// of such a type can change.
    any_field_of: HashSet<TypeId>,
    /// Such a write into a wholly erased value, which can be any object.
    any_field_of_anything: bool,
}

impl FieldWrites {
    /// Whether the field named `name` of a receiver of type `receiver` can be
    /// written.
    fn may_write(&self, types: &TypeInterner, receiver: TypeId, name: &str) -> bool {
        self.any_field_of_anything
            || self.names.contains(name)
            || self.any_field_of.contains(&receiver)
            || matches!(types.get(receiver), Some(Type::Unknown)) && !self.any_field_of.is_empty()
    }

    /// Records a write of the field named `name`, into any receiver.
    fn named_field(&mut self, name: &str) {
        if !self.names.contains(name) {
            self.names.insert(name.to_owned());
        }
    }

    /// Records a write of unknown field into a receiver of type `receiver`.
    fn any_field(&mut self, types: &TypeInterner, receiver: TypeId) {
        if matches!(
            types.get(receiver),
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
        ) {
            self.any_field_of_anything = true;
        } else {
            self.any_field_of.insert(receiver);
        }
    }
}

/// Every field a statement, an `Object.assign` or a runtime-modelled op of the
/// crate can write.
fn assigned_fields(krate: &smelt_hir::Crate) -> FieldWrites {
    let mut writes = FieldWrites::default();
    let ty_of = |body: &Body, id: ExprId| {
        usize::try_from(id.0)
            .ok()
            .and_then(|index| body.exprs.get(index))
            .map(|expr| expr.ty)
    };
    for body in &krate.bodies {
        for stmt in &body.stmts {
            let Stmt::Assign { target, .. } = stmt else {
                continue;
            };
            match expr_kind(body, *target) {
                Some(ExprKind::Field { field, .. }) => {
                    if let Some(name) = krate.symbols.get(*field) {
                        writes.named_field(name);
                    }
                }
                Some(ExprKind::Index { receiver, index })
                    if receiver_has_fields(body, &krate.types, *receiver) =>
                {
                    match expr_kind(body, *index) {
                        Some(ExprKind::Literal(smelt_hir::Literal::String(name))) => {
                            writes.named_field(name);
                        }
                        _ => {
                            if let Some(ty) = ty_of(body, *receiver) {
                                writes.any_field(&krate.types, ty);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        for expr in &body.exprs {
            if let ExprKind::DictAssign { target, .. } = expr.kind
                && let Some(ty) = ty_of(body, target)
            {
                writes.any_field(&krate.types, ty);
            }
            // `Reflect.set(o, k, v)` and `Object.defineProperty(o, k, d)`, of an object
            // seen through its erased view.
            if let ExprKind::ReflectSet { key, .. } = expr.kind {
                if let Some(ExprKind::Literal(smelt_hir::Literal::String(name))) =
                    expr_kind(body, key)
                {
                    writes.named_field(name);
                } else {
                    writes.any_field_of_anything = true;
                }
            }
            writes.any_field_of_anything |= matches!(
                expr.kind,
                ExprKind::DefineProperties { .. } | ExprKind::ReflectDefine { .. }
            );
            // `re.test(s)` writes `re.lastIndex`, in whatever function it is.
            if let Some(ty) = expr
                .kind
                .state_updated_receiver()
                .and_then(|receiver| ty_of(body, receiver))
            {
                writes.any_field_of.insert(ty);
            }
        }
    }
    writes
}

/// Whether a keyed write into `receiver` can land on a named field: anything
/// but a list, tuple or typed array, whose keys are element indices.
fn receiver_has_fields(body: &Body, types: &TypeInterner, receiver: ExprId) -> bool {
    usize::try_from(receiver.0)
        .ok()
        .and_then(|index| body.exprs.get(index))
        .is_none_or(|expr| !matches!(types.get(expr.ty), Some(Type::List(_) | Type::Tuple(_))))
}

/// The receiver types whose runtime-modelled state the subtree at `id` can
/// change (see the module docs), memoized per expression.
fn state_updated_types(
    body: &Body,
    id: ExprId,
    memo: &mut HashMap<ExprId, HashSet<TypeId>>,
) -> HashSet<TypeId> {
    if let Some(known) = memo.get(&id) {
        return known.clone();
    }
    let mut updated = HashSet::new();
    if let Some(kind) = expr_kind(body, id) {
        if let Some(receiver) = kind.state_updated_receiver()
            && let Some(receiver_expr) = usize::try_from(receiver.0)
                .ok()
                .and_then(|index| body.exprs.get(index))
        {
            updated.insert(receiver_expr.ty);
        }
        for child in children(kind) {
            updated.extend(state_updated_types(body, child, memo));
        }
    }
    memo.insert(id, updated.clone());
    updated
}

/// The getters of the program, asked about one HIR expression.
struct GetterReads<'hir> {
    /// The types of the program.
    types: &'hir TypeInterner,
    /// The getters.
    getters: Getters,
    /// Whether an object of the program may convert itself to a primitive.
    converting: bool,
}

impl GetterReads<'_> {
    /// Whether the expression `kind` of `body` takes a value to a primitive or
    /// to its text, and that value may be an object with a member of the
    /// program to call for it.
    fn may_convert_object(&self, body: &Body, kind: &ExprKind) -> bool {
        let converts = matches!(
            kind,
            ExprKind::PrimitiveCast {
                op: PrimitiveCastOp::ToString
                    | PrimitiveCastOp::ToPrimitive
                    | PrimitiveCastOp::ToNumericPrimitive
                    | PrimitiveCastOp::ToJsNumber
                    | PrimitiveCastOp::NumberOfAny,
                ..
            } | ExprKind::UnaryOp {
                op: UnaryOp::Neg,
                ..
            }
        ) || matches!(kind, ExprKind::BinOp { op, .. }
            if !op.is_equality() && !matches!(op, BinOp::And | BinOp::Or));
        self.converting
            && converts
            && kind.child_exprs().into_iter().any(|operand| {
                expr_type(body, operand).is_none_or(|ty| !is_immutable(self.types, ty))
            })
    }

    /// Whether the expression `kind` of `body` is a read that can run a getter.
    fn may_run(&self, body: &Body, kind: &ExprKind) -> bool {
        let (receiver, key) = if let ExprKind::Field { receiver, field }
        | ExprKind::OptionalField { receiver, field } = kind
        {
            (*receiver, ReadKey::Named(*field))
        } else if let ExprKind::Index { receiver, index } = kind {
            let key = ReadKey::of_index(self.types, expr_type(body, *index));
            (*receiver, key)
        } else {
            return false;
        };
        expr_type(body, receiver).is_some_and(|ty| self.getters.read_may_run(self.types, ty, key))
    }
}

/// The operands of one body, and the locals of it that are volatile.
#[derive(Clone, Copy)]
struct Siblings<'a> {
    /// The operands of each operation, in the order they are evaluated.
    groups: &'a [Vec<ExprId>],
    /// The volatile locals.
    volatile: &'a HashSet<LocalId>,
}

/// What decides that a field read cannot wait for a later sibling.
#[derive(Clone, Copy)]
struct ReadRules<'a> {
    /// The fields the program writes.
    assigned_fields: &'a FieldWrites,
    /// The types whose members are read off an erased value.
    erased: &'a ErasedReceivers,
    /// The records whose fields can be read before they are set.
    endless: &'a HashSet<Symbol>,
}

/// The classes and interfaces of `krate` made of a further one of their kind.
#[expect(clippy::wildcard_enum_match_arm, reason = "no other item has fields")]
fn endless_records(krate: &smelt_hir::Crate) -> HashSet<Symbol> {
    let mut required: HashMap<Symbol, Vec<Symbol>> = HashMap::new();
    for item in &krate.items {
        let (name, bases, fields) = match item {
            smelt_hir::Item::Class(class) => {
                let bases = class.base.into_iter().chain(class.extra_bases.clone());
                (class.name, bases.collect(), &class.fields)
            }
            smelt_hir::Item::Interface(interface) => {
                (interface.name, Vec::new(), &interface.fields)
            }
            _ => continue,
        };
        let found = required.entry(name).or_insert(bases);
        for field in fields.iter().filter(|field| !field.optional) {
            collect_required_records(&krate.types, field.ty, found);
        }
    }
    let of = |record: Symbol| required.get(&record).cloned().unwrap_or_default();
    let records = required.keys().copied();
    records
        .filter(|record| leads_back_to_itself(*record, of))
        .collect()
}

/// The reads whose value may go unused, when they can run a getter: a statement
/// of its own (`level.value;`), an arm of one (`on ? a.value : b.value;`), and
/// `!level.value` or `level.value === undefined` over an object, whose answer is
/// known without it. One of a type held erased is looked at.
fn discarded_getters<'a>(
    body: &'a Body,
    types: &'a TypeInterner,
    getters: &'a GetterReads<'_>,
    erased: &'a ErasedReceivers,
) -> impl Iterator<Item = ExprId> + 'a {
    let mut statements = Vec::new();
    let mut ahead: Vec<ExprId> = body
        .stmts
        .iter()
        .filter_map(|stmt| match stmt {
            Stmt::Expr(discarded) => Some(*discarded),
            _ => None,
        })
        .collect();
    while let Some(expr) = ahead.pop() {
        if let Some(ExprKind::Conditional {
            then_expr,
            else_expr,
            ..
        }) = expr_kind(body, expr)
        {
            ahead.extend([*then_expr, *else_expr]);
        } else {
            statements.push(expr);
        }
    }
    let is_object = |value: ExprId| {
        usize::try_from(value.0)
            .ok()
            .and_then(|index| body.exprs.get(index))
            .is_some_and(|expr| {
                !erased.member_read_can_throw(types, expr.ty)
                    && matches!(
                        types.get(expr.ty),
                        Some(
                            Type::Class { .. }
                                | Type::Function(_)
                                | Type::List(_)
                                | Type::Set(_)
                                | Type::Dict(..)
                                | Type::JsMap(..)
                                | Type::Tuple(_)
                        )
                    )
            })
    };
    let tested = body.exprs.iter().flat_map(move |expr| {
        let operands = if let ExprKind::UnaryOp {
            op: UnaryOp::Not,
            operand,
        } = expr.kind
        {
            [Some(operand), None]
        } else if let ExprKind::BinOp { op, lhs, rhs } = expr.kind
            && op.is_equality()
        {
            [Some(lhs), Some(rhs)]
        } else {
            [None, None]
        };
        operands
            .into_iter()
            .flatten()
            .filter(move |operand| is_object(*operand))
    });
    statements.into_iter().chain(tested).filter_map(|unused| {
        let mut read = unused;
        while let Some(ExprKind::TypeAssert { value }) = expr_kind(body, read) {
            read = *value;
        }
        expr_kind(body, read)
            .is_some_and(|kind| getters.may_run(body, kind))
            .then_some(read)
    })
}

/// The field and element reads of `body` followed by a sibling that can run code,
/// the discarded ones that can run a getter,
/// and those that run a getter ahead of one that runs code or reads state.
fn early_reads(
    body: &Body,
    siblings: Siblings<'_>,
    krate: &smelt_hir::Crate,
    rules: ReadRules<'_>,
    getters: &GetterReads<'_>,
) -> HashSet<ExprId> {
    let types = &krate.types;
    // One memo per question, each keyed by expression within this body and
    // holding a property of that expression's subtree alone (it runs code, it
    // reads state, the receiver types it updates). None depends on
    // where the expression sits among its siblings, so an answer is the same
    // whichever sibling asks first; the ordering rules below combine them.
    let mut memo = HashMap::new();
    let mut state_memo = HashMap::new();
    let mut seen_memo = HashMap::new();
    let mut reads = HashSet::new();
    for operands in siblings.groups {
        let mut later_runs_code = false;
        let mut later_runs_beyond_reads = false;
        let mut later_sees_getter = false;
        let mut later_updates_state: HashSet<TypeId> = HashSet::new();
        for &child in operands.iter().rev() {
            let is_lazy_read = match expr_kind(body, child) {
                Some(ExprKind::Field { receiver, field }) => {
                    let receiver_ty = usize::try_from(receiver.0)
                        .ok()
                        .and_then(|index| body.exprs.get(index))
                        .map(|receiver_expr| receiver_expr.ty);
                    // One that can throw throws before the later sibling runs.
                    receiver_ty.is_some_and(|ty| rules.erased.member_read_can_throw(types, ty))
                        || expr_type(body, child).is_some_and(|ty| {
                            matches!(types.get(ty), Some(Type::Class { name, .. })
                                if rules.endless.contains(name))
                        })
                        || krate.symbols.get(*field).is_some_and(|name| {
                            receiver_ty
                                .is_some_and(|ty| rules.assigned_fields.may_write(types, ty, name))
                        })
                }
                Some(ExprKind::Index { .. }) => true,
                _ => false,
            };
            // A callable read stays a place: the call it feeds decides the ABI and
            // the throw analysis from it, as for every function-typed local.
            let is_callable = usize::try_from(child.0)
                .ok()
                .and_then(|index| body.exprs.get(index))
                .is_some_and(|read| matches!(types.get(read.ty), Some(Type::Function(_))));
            let is_erased = is_erased_read(body, types, rules.erased, child);
            let overtaken = if is_erased {
                later_runs_beyond_reads
            } else {
                later_runs_code
            };
            if overtaken && is_lazy_read && !is_callable {
                reads.insert(child);
            }
            // A getter runs where it is read, ahead of what a later sibling does
            // or reads before the operation; so does one that answers a function,
            // called (`lower_called_value` keeps the receiver) or passed on.
            if later_sees_getter
                && expr_kind(body, child).is_some_and(|kind| getters.may_run(body, kind))
            {
                reads.insert(child);
            }
            // A field read of a value whose state a later op changes.
            if let Some(ExprKind::Field { receiver, .. }) = expr_kind(body, child)
                && let Some(receiver_expr) = usize::try_from(receiver.0)
                    .ok()
                    .and_then(|index| body.exprs.get(index))
                && later_updates_state.contains(&receiver_expr.ty)
            {
                reads.insert(child);
            }
            let runs_code = can_run_code(body, getters, child, &mut memo);
            let in_place = is_read_in_place(body, child, siblings.volatile, &reads);
            later_runs_beyond_reads |= runs_code && !(is_erased && in_place);
            later_sees_getter |= !in_place
                && (runs_code
                    || reads_state(body, types, siblings.volatile, child, &mut seen_memo));
            later_runs_code |= runs_code;
            later_updates_state.extend(state_updated_types(body, child, &mut state_memo));
        }
    }
    reads
}

/// Every closure expression of `body`.
fn closures_of(body: &Body) -> impl Iterator<Item = &ClosureExpr> {
    body.exprs.iter().filter_map(|expr| match &expr.kind {
        ExprKind::Closure(closure) => Some(closure),
        _ => None,
    })
}

/// The local a statement of `body` assigns as a whole, if it does.
pub(super) fn assigned_local(body: &Body, stmt: &Stmt) -> Option<LocalId> {
    let (Stmt::Assign { target, .. }
    | Stmt::WhileUpdate {
        update_target: target,
        ..
    }) = stmt
    else {
        return None;
    };
    let index = usize::try_from(target.0).ok()?;
    match body.exprs.get(index)?.kind {
        ExprKind::Local(local) => Some(local),
        _ => None,
    }
}

/// Every local a `for` loop over `pattern` and `block` writes as a whole: the
/// ones its target binds, and the ones a statement of the loop assigns or binds,
/// at any depth, the statements inside its expressions included. A write
/// by a closure is not one of these: it makes the local volatile.
pub(super) fn written_by_loop(body: &Body, pattern: PatternId, block: BlockId) -> HashSet<LocalId> {
    let mut written: HashSet<LocalId> = body.pattern_locals(pattern).into_iter().collect();
    body.visit_statements(vec![block], Vec::new(), |stmt| {
        if let Stmt::Let { pat, .. } | Stmt::For { pat, .. } = stmt {
            written.extend(body.pattern_locals(*pat));
        } else if let Stmt::TryCatch { catch_binding, .. } = stmt {
            written.extend(*catch_binding);
        } else if let Stmt::Managed { caught, .. } = stmt {
            written.insert(*caught);
        } else {
            written.extend(assigned_local(body, stmt));
        }
    });
    written
}

/// Every local `body` assigns as a whole, anywhere.
fn assigned_locals(body: &Body) -> HashSet<LocalId> {
    body.stmts
        .iter()
        .filter_map(|stmt| assigned_local(body, stmt))
        .collect()
}

/// Every module global an expression of the crate stores into.
fn reassigned_globals(krate: &smelt_hir::Crate) -> HashSet<ItemId> {
    krate
        .bodies
        .iter()
        .flat_map(|body| &body.exprs)
        .filter_map(|expr| match &expr.kind {
            ExprKind::GlobalSet { item, .. } => Some(*item),
            _ => None,
        })
        .collect()
}

/// What the later siblings of one body's operands write.
struct LaterWrites {
    /// The locals an operand reads and a later one assigns.
    locals: HashSet<LocalId>,
    /// The operands that name a local or a module global a later one can assign.
    replaced: HashSet<ExprId>,
}

impl LaterWrites {
    /// The writes of `body`, whose operands are `groups`. A call can write the
    /// locals `shared` with a closure and the `reassigned` globals.
    fn of(
        body: &Body,
        getters: &GetterReads<'_>,
        groups: &[Vec<ExprId>],
        shared: &HashSet<LocalId>,
        reassigned: &HashSet<ItemId>,
    ) -> Self {
        let mut found = Self {
            locals: HashSet::new(),
            replaced: HashSet::new(),
        };
        let mut writes = Writes::of(body);
        let mut runs_code = HashMap::new();
        for siblings in groups {
            let mut later = HashSet::new();
            let mut later_runs_code = false;
            for &operand in siblings.iter().rev() {
                found.locals.extend(locals_read(body, operand, &later));
                let is_replaced = match expr_kind(body, operand) {
                    Some(ExprKind::Local(local)) => {
                        later.contains(local) || later_runs_code && shared.contains(local)
                    }
                    Some(ExprKind::GlobalGet { item }) => {
                        later_runs_code && reassigned.contains(item)
                    }
                    _ => false,
                };
                if is_replaced {
                    found.replaced.insert(operand);
                }
                later.extend(writes.locals(operand));
                later_runs_code |= can_run_code(body, getters, operand, &mut runs_code);
            }
        }
        found
    }
}

/// Per closure body, the capture locals a call of it can write: assigned there,
/// or written by a closure it creates. Runs to a fixpoint, since a write can sit
/// any number of closures deep.
fn closure_written_captures(
    all: &[Body],
    bodies: &HashMap<BodyId, &Body>,
) -> HashMap<BodyId, HashSet<LocalId>> {
    let mut written: HashMap<BodyId, HashSet<LocalId>> = all
        .iter()
        .map(|body| (body.id, assigned_locals(body)))
        .collect();
    loop {
        let mut changed = false;
        for body in all {
            for closure in closures_of(body) {
                let Some(inner) = bodies
                    .get(&closure.body)
                    .and_then(|inner| written.get(&inner.id))
                else {
                    continue;
                };
                let reached: Vec<LocalId> = closure
                    .captures
                    .iter()
                    .filter(|capture| {
                        capture
                            .body_local
                            .is_some_and(|local| inner.contains(&local))
                    })
                    .map(|capture| capture.source_local)
                    .collect();
                if let Some(outer) = written.get_mut(&body.id) {
                    for local in reached {
                        changed |= outer.insert(local);
                    }
                }
            }
        }
        if !changed {
            return written;
        }
    }
}

/// Marks a closure's capture volatile when the local it captures is. Runs to a
/// fixpoint because a capture can be captured again.
fn spread_into_captures(all: &[Body], by_body: &mut HashMap<BodyId, HashSet<LocalId>>) {
    loop {
        let mut changed = false;
        for body in all {
            for closure in closures_of(body) {
                let reached: Vec<LocalId> = closure
                    .captures
                    .iter()
                    .filter(|capture| {
                        by_body
                            .get(&body.id)
                            .is_some_and(|set| set.contains(&capture.source_local))
                    })
                    .filter_map(|capture| capture.body_local)
                    .collect();
                let inner = by_body.entry(closure.body).or_default();
                for local in reached {
                    changed |= inner.insert(local);
                }
            }
        }
        if !changed {
            return;
        }
    }
}
