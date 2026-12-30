//! Which reads of an optional value a presence test proves.
//!
//! Lowering reads a narrowed optional and an asserted one the same way, a
//! whole read of the optional at its payload type (`%3 = move %0` with `%0:
//! Nullable<T>` and `%3: T`):
//!
//! ```ts
//! v === null ? other : v   // narrowed: the branch proves `v` is present
//! v!                       // asserted: nothing does
//! ```
//!
//! The two differ when the value is absent. The first read never runs then;
//! the second hands `null` or `undefined` on, which a payload type cannot hold.
//! This analysis tells them apart from the control flow, so a backend may
//! unwrap the first kind.
//!
//! # The dataflow
//!
//! That of [`crate::branch_facts`], where what is known is which absent values the
//! optionals are not.
//!
//! What proves presence: a test against the absent value the optional's type
//! has (`x === undefined` says nothing about a `T | null`), a loose test
//! against either, truthiness, and a test for a kind of value that `null` and
//! `undefined` are not: `v instanceof C`, `Array.isArray(v)`, `typeof v ===
//! "string"`, and Python's `isinstance`, which `None` passes for no class it can
//! name here. That such a test fails says nothing. `typeof v === "object"` is
//! none of them, since `null` passes it. A write to a local drops what was known
//! of it, and one of a value whose type has no absent value proves it present. A local that a closure can write is never known present.
//!
//! The fact is kept for each absent value apart. An optional holding both
//! (`v?: T | null`) is two optionals deep and is present once both are ruled
//! out: by one test, or by `v !== null` and `v !== undefined`.

use std::collections::{BTreeMap, HashMap, HashSet};

use smelt_hir::{Absence, BinOp, Language, Type, TypeId, UnknownKind};

use crate::branch_facts::{At, BranchFacts, Known, Test};
use crate::opt::shared_locals::SharedLocals;
use crate::{BlockId, BodyOwner, LocalId, Mir, MirBody, Operand, Rvalue, Statement};

/// The optional locals some read asserts present without proof, by body.
#[derive(Debug, Default)]
pub struct AssertedOptionals {
    /// Bodies with no such local are left out.
    by_body: HashMap<BodyOwner, HashSet<LocalId>>,
}

impl AssertedOptionals {
    /// Analyses every body of `mir`.
    #[must_use]
    pub fn compute(mir: &Mir) -> Self {
        let mut by_body = HashMap::new();
        let mut computed = None;
        for body in mir.bodies() {
            let candidates = payload_reads(mir, body.view());
            if candidates.is_empty() {
                continue;
            }
            let shared = computed.get_or_insert_with(|| SharedLocals::of(mir));
            let asserted = asserted(mir, body, &candidates, shared);
            if !asserted.is_empty() {
                by_body.insert(body.owner, asserted);
            }
        }
        Self { by_body }
    }

    /// Whether some read of the optional `local` of `owner` at its payload
    /// type has no presence test proving it.
    #[must_use]
    pub fn contains(&self, owner: BodyOwner, local: LocalId) -> bool {
        self.by_body
            .get(&owner)
            .is_some_and(|locals| locals.contains(&local))
    }
}

/// The locals among `candidates` with a payload read in `body` that nothing proves.
fn asserted(
    mir: &Mir,
    body: MirBody<'_>,
    candidates: &HashSet<LocalId>,
    shared: &SharedLocals,
) -> HashSet<LocalId> {
    let tests = Tests::of(mir, body, candidates, shared);
    let mut asserted: HashSet<LocalId> = candidates.difference(&tests.tracked).copied().collect();
    let known = BranchFacts::of(body, tests);
    for block in body.blocks {
        known.walk(block, &mut |at, present| {
            if let At::Statement(statement) = at
                && let Some(local) = payload_read(mir, body.view(), statement)
                && !present.is_present(mir, body, local)
            {
                asserted.insert(local);
            }
        });
    }
    asserted
}

/// The reads of one optional that a presence test proves, in one body.
pub(crate) struct ProvenReads {
    /// Where each read is, by block and statement.
    pub(crate) at: Vec<(BlockId, usize)>,
    /// The blocks the optional is known present on entry to.
    pub(crate) present_in: HashSet<BlockId>,
}

/// The proven payload reads of `body`, by the optional they read.
pub(crate) fn proven_reads(
    mir: &Mir,
    body: MirBody<'_>,
    shared: &SharedLocals,
) -> BTreeMap<LocalId, ProvenReads> {
    let mut candidates = payload_reads(mir, body.view());
    // What acts on the answer unwraps one optional.
    candidates.retain(|local| {
        body.local_decl(*local)
            .is_some_and(|decl| absences(mir, decl.ty).1.len() == 1)
    });
    if candidates.is_empty() {
        return BTreeMap::new();
    }
    let known = BranchFacts::of(body, Tests::of(mir, body, &candidates, shared));
    let mut proven: BTreeMap<LocalId, ProvenReads> = BTreeMap::new();
    for block in body.blocks {
        let mut position = 0_usize;
        known.walk(block, &mut |at, present| {
            let At::Statement(statement) = at else { return };
            if let Some(local) = payload_read(mir, body.view(), statement)
                && present.is_present(mir, body, local)
            {
                proven
                    .entry(local)
                    .or_insert_with(|| ProvenReads {
                        at: Vec::new(),
                        present_in: HashSet::new(),
                    })
                    .at
                    .push((block.id, position));
            }
            position = position.saturating_add(1);
        });
    }
    for (block, present) in known.reached() {
        for (local, reads) in &mut proven {
            if present.is_present(mir, body, *local) {
                reads.present_in.insert(block.id);
            }
        }
    }
    proven
}

/// The optional a statement reads at its payload type, if it does.
fn payload_read(mir: &Mir, body: crate::Body<'_>, statement: &Statement) -> Option<LocalId> {
    let dest = statement.assigned_local()?;
    let Some(Rvalue::Use(operand)) = statement.value() else {
        return None;
    };
    let source = operand.local()?;
    let (payload, own) = absences(mir, body.local_decl(source)?.ty);
    (!own.is_empty() && body.local_decl(dest)?.ty == payload).then_some(source)
}

/// The type `ty` has once no absent value is left, and the absent values of the
/// optionals around it.
fn absences(mir: &Mir, ty: TypeId) -> (TypeId, Vec<Absence>) {
    let mut payload = ty;
    let mut own = Vec::new();
    while let Some(Type::Optional(inner, absence)) = mir.types.get(payload) {
        payload = *inner;
        own.push(*absence);
    }
    (payload, own)
}

/// Every optional local `body` reads at its payload type.
fn payload_reads(mir: &Mir, body: crate::Body<'_>) -> HashSet<LocalId> {
    body.blocks
        .iter()
        .flat_map(|block| &block.statements)
        .filter_map(|statement| payload_read(mir, body, statement))
        .collect()
}

/// The locals whose one definition is an absent constant, with that constant's
/// absence: the other side of a comparison lowered through a temporary.
fn absent_temps(body: crate::Body<'_>, language: Language) -> HashMap<LocalId, Absence> {
    let counts = body.assignment_counts();
    body.blocks
        .iter()
        .flat_map(|block| &block.statements)
        .filter_map(|statement| {
            let Statement::Assign {
                dest,
                value: Rvalue::Use(Operand::Const(constant)),
            } = statement
            else {
                return None;
            };
            let absence = constant.absence(language)?;
            (counts.get(dest) == Some(&1)).then_some((*dest, absence))
        })
        .collect()
}

/// An optional local, and an absent value it is not.
type Absent = (LocalId, Absence);

/// The absent values that optional locals are known not to be.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct RuledOut(HashSet<Absent>);

impl RuledOut {
    /// That `local` is neither absent value.
    fn both(local: LocalId) -> Self {
        Self(HashSet::from([
            (local, Absence::Null),
            (local, Absence::Undefined),
        ]))
    }

    /// Whether every absent value of the type of `local` is ruled out.
    fn is_present(&self, mir: &Mir, body: MirBody<'_>, local: LocalId) -> bool {
        body.local_decl(local).is_some_and(|decl| {
            let (_, own) = absences(mir, decl.ty);
            own.iter().all(|absent| self.0.contains(&(local, *absent)))
        })
    }
}

impl Known for RuledOut {
    fn forget(&mut self, local: LocalId) {
        self.0.retain(|(absent, _)| *absent != local);
    }

    fn add(&mut self, more: &Self) {
        self.0.extend(&more.0);
    }

    fn meet(&mut self, other: &Self) {
        self.0.retain(|absent| other.0.contains(absent));
    }
}

/// The presence tests of one body.
struct Tests<'mir> {
    /// The program.
    mir: &'mir Mir,
    /// The body.
    body: MirBody<'mir>,
    /// Its source language: Python has one absent value.
    language: Language,
    /// The optional locals facts are kept for.
    tracked: HashSet<LocalId>,
    /// See [`absent_temps`].
    absent_temps: HashMap<LocalId, Absence>,
}

impl<'mir> Tests<'mir> {
    /// The tests of `body` on the optionals `candidates`.
    fn of(
        mir: &'mir Mir,
        body: MirBody<'mir>,
        candidates: &HashSet<LocalId>,
        shared: &SharedLocals,
    ) -> Self {
        let (writable, language) = match body.owner {
            BodyOwner::Function(id) => (
                shared.of_function(id.index()),
                mir.function(id)
                    .map_or(Language::TypeScript, |function| function.language),
            ),
            BodyOwner::Closure(id) => (
                shared.of_closure(id.index()),
                mir.closure(id)
                    .map_or(Language::TypeScript, |closure| closure.language),
            ),
        };
        Self {
            mir,
            body,
            language,
            tracked: candidates
                .iter()
                .copied()
                .filter(|local| !writable.is_some_and(|written| written.contains(local)))
                .collect(),
            absent_temps: absent_temps(body.view(), language),
        }
    }

    /// Whether `value` is of a type that has no absent value.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "what any other operation gives may be absent"
    )]
    fn stores_present(&self, value: &Rvalue) -> bool {
        match value {
            Rvalue::Use(Operand::Const(constant)) => constant.absence(self.language).is_none(),
            Rvalue::Use(operand) => operand
                .local()
                .and_then(|local| self.body.local_decl(local))
                .is_some_and(|decl| self.has_no_absence(decl.ty)),
            // Each makes an object.
            Rvalue::List(_)
            | Rvalue::Set(_)
            | Rvalue::Tuple(_)
            | Rvalue::Dict(_)
            | Rvalue::Closure { .. } => true,
            _ => false,
        }
    }

    /// Whether no value of type `ty` is `null` or `undefined`, whatever its
    /// type parameters stand for.
    fn has_no_absence(&self, ty: TypeId) -> bool {
        match self.mir.types.get(ty) {
            Some(
                Type::Bool
                | Type::Int
                | Type::Float
                | Type::String
                | Type::List(_)
                | Type::Set(_)
                | Type::JsMap(..)
                | Type::Dict(..)
                | Type::Class { .. }
                | Type::Function(_),
            ) => true,
            Some(Type::Union(arms)) => arms.iter().all(|arm| self.has_no_absence(*arm)),
            _ => false,
        }
    }

    /// The optional `operand` reads, if facts are kept for it.
    fn tracked(&self, operand: &Operand) -> Option<LocalId> {
        operand.local().filter(|local| self.tracked.contains(local))
    }

    /// The absent value `operand` always is.
    fn absence_of(&self, operand: &Operand) -> Option<Absence> {
        match operand {
            Operand::Const(constant) => constant.absence(self.language),
            Operand::Copy(_) | Operand::Move(_) => {
                self.absent_temps.get(&operand.local()?).copied()
            }
        }
    }
}

impl<'mir> Test<'mir> for Tests<'mir> {
    type Known = RuledOut;

    fn truthy(&self, local: LocalId) -> Option<RuledOut> {
        self.tracked.contains(&local).then(|| RuledOut::both(local))
    }

    fn stored(&self, dest: LocalId, value: &Rvalue) -> RuledOut {
        if self.tracked.contains(&dest) && self.stores_present(value) {
            RuledOut::both(dest)
        } else {
            RuledOut::default()
        }
    }

    fn proves(&self, value: &Rvalue, outcome: bool) -> Option<RuledOut> {
        if let Rvalue::PyValueInstance { value: tested, .. }
        | Rvalue::InstanceOf { value: tested, .. } = value
        {
            return self.tracked(tested).filter(|_| outcome).map(RuledOut::both);
        }
        if let Rvalue::UnknownIs {
            value: tested,
            kind,
        } = value
        {
            return self
                .tracked(tested)
                .filter(|_| outcome && excludes_absence(*kind))
                .map(RuledOut::both);
        }
        let Rvalue::Binary { op, lhs, rhs } = value else {
            return None;
        };
        let strict = matches!(
            op,
            BinOp::StrictEq | BinOp::JsStrictEq | BinOp::StrictNotEq | BinOp::JsStrictNotEq
        );
        let equal = matches!(op, BinOp::Eq | BinOp::StrictEq | BinOp::JsStrictEq);
        if !(strict || equal || *op == BinOp::NotEq) {
            return None;
        }
        let (local, absent) = match (self.tracked(lhs), self.tracked(rhs)) {
            (Some(local), None) => (local, self.absence_of(rhs)?),
            (None, Some(local)) => (local, self.absence_of(lhs)?),
            (Some(_), Some(_)) | (None, None) => return None,
        };
        (outcome != equal).then(|| {
            if strict {
                RuledOut(HashSet::from([(local, absent)]))
            } else {
                RuledOut::both(local)
            }
        })
    }
}

/// Whether neither `null` nor `undefined` is of the runtime kind `kind`.
/// `typeof null` is `"object"`.
const fn excludes_absence(kind: UnknownKind) -> bool {
    match kind {
        UnknownKind::Null | UnknownKind::Undefined | UnknownKind::Object => false,
        UnknownKind::Bool
        | UnknownKind::Number
        | UnknownKind::BigInt
        | UnknownKind::String
        | UnknownKind::Symbol
        | UnknownKind::Function
        | UnknownKind::Array
        | UnknownKind::Promise => true,
    }
}

#[cfg(test)]
mod tests;
