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
//! it is snapshotted whatever its name.
//! A property read on a string-keyed record of erased values can itself run a
//! getter, so it counts as running code and is snapshotted ahead of a later
//! sibling that runs code, or reads a module global or a volatile local. A read
//! of a class's getter is the same when the getter runs code or stores
//! ([`Getters`]); one that only reads is a lazy place like any other field.
//!
//! A runtime-modelled op can change its receiver's state without running source
//! code: `re.test(s)` moves `re.lastIndex` (the op table's `updates_state`
//! fact). A field read of a value of that receiver's type is snapshotted when a
//! LATER sibling contains such an op on a value of the same type:
//! `log(re.lastIndex, re.test(s))`. The rule is keyed by type, as the field
//! write rule is, and touches no other read.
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
    BinOp, BlockId, Body, BodyId, ClosureExpr, ExprId, ExprKind, Item, ItemId, LocalId, PatternId,
    Span, Stmt, Symbol, Type, TypeInterner,
};

use super::erased_receivers::ErasedReceivers;
use super::operand_order::{OperandGroups, Writes, expr_at, locals_read, operand_groups};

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
}

impl VolatileLocals {
    /// Computes the volatile locals of every body of `krate`, whose files are in
    /// the language `language` names.
    pub(super) fn of(
        krate: &smelt_hir::Crate,
        language: impl Fn(Span) -> smelt_hir::Language,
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
            .map(|body| (body.id, operand_groups(body, &language)))
            .collect();
        let no_groups = OperandGroups::new();
        let no_locals = HashSet::new();
        let groups_of = |body: &Body| groups.get(&body.id).unwrap_or(&no_groups);
        let reassigned = reassigned_globals(krate);
        let getters = Getters::of(krate);
        let mut replaced = HashMap::new();
        for body in &krate.bodies {
            let volatile = by_body.entry(body.id).or_default();
            let later = LaterWrites::of(
                body,
                &krate.types,
                &getters,
                groups_of(body),
                &CallWrites {
                    shared: volatile,
                    reassigned: &reassigned,
                },
            );
            volatile.extend(later.locals);
            replaced.insert(body.id, later.replaced);
        }
        let assigned_fields = assigned_fields(krate);
        let erased = ErasedReceivers::of_hir(krate);
        let facts = ReadFacts {
            krate,
            assigned_fields: &assigned_fields,
            erased: &erased,
            getters: &getters,
        };
        let early_reads = krate
            .bodies
            .iter()
            .map(|body| {
                (
                    body.id,
                    early_reads(
                        body,
                        groups_of(body),
                        &facts,
                        by_body.get(&body.id).unwrap_or(&no_locals),
                    ),
                )
            })
            .collect();
        let branches = krate
            .bodies
            .iter()
            .map(|body| (body.id, branches(body, &krate.types, &getters, &erased)))
            .collect();
        Self {
            by_body,
            early_reads,
            replaced,
            branches,
            erased,
        }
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
fn branches(
    body: &Body,
    types: &TypeInterner,
    getters: &Getters,
    erased: &ErasedReceivers,
) -> HashSet<ExprId> {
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
            can_run_code(body, types, getters, *rhs, &mut runs_code)
                || can_throw(body, types, erased, *rhs, &mut throws)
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
fn expr_type(body: &Body, id: ExprId) -> Option<smelt_hir::TypeId> {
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
    types: &TypeInterner,
    getters: &Getters,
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
            .is_some_and(|expr| matches!(types.get(expr.ty), Some(Type::Function(_))))
    };
    let kids = children(kind);
    let answer = kind.runs_code_or_stores()
        || read_may_run_accessor(body, types, getters, kind)
        || (!matches!(
            kind,
            ExprKind::ListLit(_) | ExprKind::DictLit(_) | ExprKind::TupleLit(_)
        ) && kids.iter().any(takes_function))
        || kids
            .into_iter()
            .any(|child| can_run_code(body, types, getters, child, memo));
    memo.insert(id, answer);
    answer
}

/// The getters the classes of the crate declare, by name.
#[derive(Debug, Default)]
struct Getters {
    /// Every getter. What a read of one answers can change whenever code runs.
    names: HashSet<Symbol>,
    /// The getters whose body runs code or stores, so that a read of one can
    /// change what a later sibling reads.
    acting: HashSet<Symbol>,
}

impl Getters {
    /// The getters of `krate`. Runs to a fixpoint, since a getter can read
    /// another one.
    fn of(krate: &smelt_hir::Crate) -> Self {
        let bodies: Vec<(Symbol, &Body)> = krate
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Class(class) => Some(&class.descriptors),
                _ => None,
            })
            .flatten()
            .filter_map(|descriptor| {
                let getter = usize::try_from(descriptor.getter?.0).ok()?;
                let Some(Item::Function(function)) = krate.items.get(getter) else {
                    return None;
                };
                let id = function.body?;
                let body = krate.bodies.iter().find(|body| body.id == id)?;
                Some((descriptor.name, body))
            })
            .collect();
        let mut found = Self {
            names: bodies.iter().map(|(name, _)| *name).collect(),
            acting: HashSet::new(),
        };
        loop {
            let before = found.acting.len();
            for (name, body) in &bodies {
                if found.acts(body, &krate.types) {
                    found.acting.insert(*name);
                }
            }
            if found.acting.len() == before {
                return found;
            }
        }
    }

    /// Whether running `body` runs further code or stores outside its locals.
    fn acts(&self, body: &Body, types: &TypeInterner) -> bool {
        body.exprs.iter().any(|expr| {
            expr.kind.runs_code_or_stores() || read_may_run_accessor(body, types, self, &expr.kind)
        }) || body.stmts.iter().any(|stmt| {
            matches!(stmt, Stmt::Assign { target, .. }
                if !matches!(expr_kind(body, *target), Some(ExprKind::Local(_))))
        })
    }
}

/// Whether `kind` is a property read that can run a getter that acts: one a
/// class declares, or a field or element read on a string-keyed record of erased
/// values, where an object literal stores its `get` and the read calls it. A read of a wholly erased value is
/// not counted: an erased object rarely carries a getter, and counting it would
/// add an erased temporary to every read ahead of one.
fn read_may_run_accessor(
    body: &Body,
    types: &TypeInterner,
    getters: &Getters,
    kind: &ExprKind,
) -> bool {
    if let ExprKind::Field { field, .. } = kind
        && getters.acting.contains(field)
    {
        return true;
    }
    let (ExprKind::Field { receiver, .. } | ExprKind::Index { receiver, .. }) = kind else {
        return false;
    };
    let Some(receiver_expr) = usize::try_from(receiver.0)
        .ok()
        .and_then(|index| body.exprs.get(index))
    else {
        return false;
    };
    match types.get(receiver_expr.ty) {
        Some(Type::Dict(key, value)) => {
            matches!(types.get(*key), Some(Type::String | Type::PyStr))
                && matches!(types.get(*value), Some(Type::Unknown))
        }
        _ => false,
    }
}

/// Whether evaluating `id` reads a module global, itself or in a child.
///
/// `memo` holds the answer for every expression already asked, so asking it of
/// each expression of a body visits every expression once instead of once per
/// enclosing expression.
fn reads_global(body: &Body, id: ExprId, memo: &mut HashMap<ExprId, bool>) -> bool {
    if let Some(known) = memo.get(&id) {
        return *known;
    }
    let answer = expr_kind(body, id).is_some_and(|kind| {
        matches!(kind, ExprKind::GlobalGet { .. })
            || children(kind)
                .into_iter()
                .any(|child| reads_global(body, child, memo))
    });
    memo.insert(id, answer);
    answer
}

/// Whether evaluating `id` reads one of `locals`, itself or in a child. `memo` is
/// as in [`reads_global`].
fn reads_local(
    body: &Body,
    locals: &HashSet<LocalId>,
    id: ExprId,
    memo: &mut HashMap<ExprId, bool>,
) -> bool {
    if let Some(known) = memo.get(&id) {
        return *known;
    }
    let answer = expr_kind(body, id).is_some_and(|kind| {
        matches!(kind, ExprKind::Local(local) if locals.contains(local))
            || children(kind)
                .into_iter()
                .any(|child| reads_local(body, locals, child, memo))
    });
    memo.insert(id, answer);
    answer
}

/// Which fields the statements of the crate can write.
#[derive(Debug, Default)]
struct FieldWrites {
    /// Fields written by name: `o.n = v`, or `o["n"] = v` with a literal key.
    names: HashSet<String>,
    /// Receiver types a write whose field is not known statically
    /// (`o[key] = v`, `Object.assign(o, src)`) can reach: any field of a value
    /// of such a type can change.
    any_field_of: HashSet<smelt_hir::TypeId>,
    /// Such a write into a wholly erased value, which can be any object.
    any_field_of_anything: bool,
}

impl FieldWrites {
    /// Whether the field named `name` of a receiver of type `receiver` can be
    /// written.
    fn may_write(&self, types: &TypeInterner, receiver: smelt_hir::TypeId, name: &str) -> bool {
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
    fn any_field(&mut self, types: &TypeInterner, receiver: smelt_hir::TypeId) {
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

/// Every field a statement or `Object.assign` of the crate can write.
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
    memo: &mut HashMap<ExprId, HashSet<smelt_hir::TypeId>>,
) -> HashSet<smelt_hir::TypeId> {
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

/// What the crate says about its field reads.
struct ReadFacts<'a> {
    /// The crate.
    krate: &'a smelt_hir::Crate,
    /// The fields it writes.
    assigned_fields: &'a FieldWrites,
    /// The types whose members are read off an erased value.
    erased: &'a ErasedReceivers,
    /// Its getters.
    getters: &'a Getters,
}

/// The field and element reads of `body` followed by a sibling that can run code.
fn early_reads(
    body: &Body,
    groups: &[Vec<ExprId>],
    facts: &ReadFacts<'_>,
    volatile: &HashSet<LocalId>,
) -> HashSet<ExprId> {
    let &ReadFacts {
        krate,
        assigned_fields,
        erased,
        getters,
    } = facts;
    let types = &krate.types;
    // One memo per question, each keyed by expression within this body and
    // holding a property of that expression's subtree alone (it runs code, it
    // reads a module global, the receiver types it updates). None depends on
    // where the expression sits among its siblings, so an answer is the same
    // whichever sibling asks first; the ordering rules below combine them.
    let mut memo = HashMap::new();
    let mut global_memo = HashMap::new();
    let mut local_memo = HashMap::new();
    let mut state_memo = HashMap::new();
    let mut reads = HashSet::new();
    for siblings in groups {
        let mut later_runs_code = false;
        let mut later_reads_global = false;
        let mut later_reads_volatile = false;
        let mut later_updates_state: HashSet<smelt_hir::TypeId> = HashSet::new();
        for &child in siblings.iter().rev() {
            // A read that can run a getter happens where it is evaluated: ahead
            // of a later sibling that runs code, or that reads a module global or a
            // volatile local (those reads are taken at their own point, so a lazy
            // read placed after one would run the getter too late).
            if (later_runs_code || later_reads_global || later_reads_volatile)
                && expr_kind(body, child)
                    .is_some_and(|kind| read_may_run_accessor(body, types, getters, kind))
            {
                reads.insert(child);
            }
            later_reads_global |= reads_global(body, child, &mut global_memo);
            later_reads_volatile |= reads_local(body, volatile, child, &mut local_memo);
            let is_lazy_read = match expr_kind(body, child) {
                Some(ExprKind::Field { receiver, field }) => {
                    let receiver_ty = usize::try_from(receiver.0)
                        .ok()
                        .and_then(|index| body.exprs.get(index))
                        .map(|receiver_expr| receiver_expr.ty);
                    // One that can throw throws before the later sibling runs.
                    receiver_ty.is_some_and(|ty| erased.member_read_can_throw(types, ty))
                        || getters.names.contains(field)
                        || krate.symbols.get(*field).is_some_and(|name| {
                            receiver_ty.is_some_and(|ty| assigned_fields.may_write(types, ty, name))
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
            if later_runs_code && is_lazy_read && !is_callable {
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
            later_runs_code |= can_run_code(body, types, getters, child, &mut memo);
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

/// What a call can write besides its arguments.
struct CallWrites<'a> {
    /// The locals a closure shares.
    shared: &'a HashSet<LocalId>,
    /// The globals the crate stores into.
    reassigned: &'a HashSet<ItemId>,
}

/// What the later siblings of one body's operands write.
struct LaterWrites {
    /// The locals an operand reads and a later one assigns.
    locals: HashSet<LocalId>,
    /// The operands that name a local or a module global a later one can assign.
    replaced: HashSet<ExprId>,
}

impl LaterWrites {
    /// The writes of `body`, whose operands are `groups`.
    fn of(
        body: &Body,
        types: &TypeInterner,
        getters: &Getters,
        groups: &[Vec<ExprId>],
        call: &CallWrites<'_>,
    ) -> Self {
        let &CallWrites { shared, reassigned } = call;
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
                later_runs_code |= can_run_code(body, types, getters, operand, &mut runs_code);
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
