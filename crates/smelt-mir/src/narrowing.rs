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
//! One forward fixpoint per body. The facts at a point are the locals known
//! present there, and for each boolean local what its being `true` or `false`
//! would prove (`%2 = %0 == none` proves `%0` when `%2` is false). A branch on
//! that local turns the second kind into the first. At a join a fact survives
//! when every incoming edge has it; an edge on which the boolean cannot have
//! the value in question has every fact about it ([`Implied::Unreachable`]),
//! which is what carries `a !== null && b !== null` through the join its
//! short circuit makes.
//!
//! What proves presence: a test against the absent value the optional's type
//! has (`x === undefined` says nothing about a `T | null`), a loose test
//! against either, truthiness, and Python's `isinstance`, which `None` passes for
//! no class it can name here. A write to a local drops what was known of
//! it. A local that a closure can write is never known present.
//!
//! An optional holding both absences (`T | null | undefined`) is two optionals
//! deep, and its reads at the payload are not of the shape above.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use smelt_hir::{Absence, BinOp, Language, PrimitiveCastOp, Type, UnaryOp};

use crate::definite_assignment::yield_edges;
use crate::opt::shared_locals::SharedLocals;
use crate::{
    BasicBlock, BlockId, BodyOwner, Constant, LocalId, Mir, MirBody, Operand, Rvalue, Statement,
    Terminator,
};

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
            let tests = Tests::of(mir, body, &candidates, shared);
            let asserted = tests.asserted(&candidates);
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
    let candidates = payload_reads(mir, body.view());
    if candidates.is_empty() {
        return BTreeMap::new();
    }
    let tests = Tests::of(mir, body, &candidates, shared);
    let entry = tests.at_entry();
    let mut proven: BTreeMap<LocalId, ProvenReads> = BTreeMap::new();
    for (block, reached) in body.blocks.iter().zip(&entry) {
        let Some(at_entry) = reached else { continue };
        let mut position = 0_usize;
        tests.step(
            block,
            at_entry.clone(),
            &mut |statement, facts| {
                if let Some(local) = payload_read(mir, body.view(), statement)
                    && facts.present.contains(&local)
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
            },
            &mut |_, _| {},
        );
    }
    for (block, reached) in body.blocks.iter().zip(&entry) {
        for local in reached.iter().flat_map(|facts| &facts.present) {
            if let Some(reads) = proven.get_mut(local) {
                reads.present_in.insert(block.id);
            }
        }
    }
    proven
}

/// The optional a statement reads at its payload type, if it does.
fn payload_read(mir: &Mir, body: crate::Body<'_>, statement: &Statement) -> Option<LocalId> {
    let Statement::Assign {
        dest,
        value: Rvalue::Use(operand),
    } = statement
    else {
        return None;
    };
    let source = operand.local()?;
    let Some(Type::Optional(payload, _)) = mir.types.get(body.local_decl(source)?.ty) else {
        return None;
    };
    (body.local_decl(*dest)?.ty == *payload).then_some(source)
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

/// What a boolean local's having one value would prove present.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Implied {
    /// The local cannot have that value here, so anything follows.
    Unreachable,
    /// These locals are present.
    Present(HashSet<LocalId>),
}

/// A boolean local, and the value it is taken to have.
type Outcome = (LocalId, bool);

/// What is known at one program point.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Facts {
    /// Optional locals known to hold a value.
    present: HashSet<LocalId>,
    /// For a boolean local and a value of it, what that value would prove.
    when: HashMap<Outcome, Implied>,
}

impl Facts {
    /// Drops what was known of `local`, which is written here.
    fn forget(&mut self, local: LocalId) {
        self.present.remove(&local);
        self.when.retain(|(tested, _), _| *tested != local);
        for implied in self.when.values_mut() {
            if let Implied::Present(locals) = implied {
                locals.remove(&local);
            }
        }
    }

    /// The facts on the edge taken when `condition` is `value`.
    fn assuming(&self, condition: LocalId, value: bool) -> Self {
        let mut taken = self.clone();
        if let Some(Implied::Present(locals)) = self.when.get(&(condition, value)) {
            taken.present.extend(locals);
        }
        taken
    }

    /// What `key` would prove here, the unconditional facts included.
    fn implied(&self, key: Outcome) -> Implied {
        match self.when.get(&key) {
            Some(Implied::Unreachable) => Implied::Unreachable,
            Some(Implied::Present(locals)) => {
                Implied::Present(locals.union(&self.present).copied().collect())
            }
            None => Implied::Present(self.present.clone()),
        }
    }

    /// Keeps only what one more incoming edge also knows; answers whether
    /// `self` changed.
    fn meet(&mut self, incoming: &Self) -> bool {
        let keys: HashSet<Outcome> = self
            .when
            .keys()
            .chain(incoming.when.keys())
            .copied()
            .collect();
        let when = keys
            .into_iter()
            .map(|key| {
                let met = match (self.implied(key), incoming.implied(key)) {
                    (Implied::Unreachable, other) | (other, Implied::Unreachable) => other,
                    (Implied::Present(left), Implied::Present(right)) => {
                        Implied::Present(left.intersection(&right).copied().collect())
                    }
                };
                (key, met)
            })
            .collect();
        let met = Self {
            present: self
                .present
                .intersection(&incoming.present)
                .copied()
                .collect(),
            when,
        };
        let changed = *self != met;
        *self = met;
        changed
    }
}

/// Receives a statement and what is known before it.
type Visit<'visit> = dyn FnMut(&Statement, &Facts) + 'visit;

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

    /// What is known on entry to each block, `None` for one no edge reaches.
    fn at_entry(&self) -> Vec<Option<Facts>> {
        let blocks = self.body.blocks;
        let mut entry: Vec<Option<Facts>> = vec![None; blocks.len()];
        if let Some(slot) = entry.get_mut(self.body.entry.index()) {
            *slot = Some(Facts::default());
        }
        let mut queue = VecDeque::from([self.body.entry]);
        while let Some(id) = queue.pop_front() {
            let (Some(block), Some(Some(facts))) =
                (blocks.get(id.index()), entry.get(id.index()).cloned())
            else {
                continue;
            };
            self.step(block, facts, &mut |_, _| {}, &mut |target, incoming| {
                let Some(slot) = entry.get_mut(target.index()) else {
                    return;
                };
                let changed = if let Some(known) = slot {
                    known.meet(&incoming)
                } else {
                    *slot = Some(incoming);
                    true
                };
                if changed && !queue.contains(&target) {
                    queue.push_back(target);
                }
            });
        }
        entry
    }

    /// The locals among `candidates` with an unproven payload read.
    fn asserted(&self, candidates: &HashSet<LocalId>) -> HashSet<LocalId> {
        let blocks = self.body.blocks;
        let entry = self.at_entry();
        let mut asserted: HashSet<LocalId> =
            candidates.difference(&self.tracked).copied().collect();
        for (block, reached) in blocks.iter().zip(entry) {
            // A block no edge reaches never reads anything.
            let Some(at_entry) = reached else { continue };
            self.step(
                block,
                at_entry,
                &mut |statement, facts| {
                    if let Some(local) = payload_read(self.mir, self.body.view(), statement)
                        && !facts.present.contains(&local)
                    {
                        asserted.insert(local);
                    }
                },
                &mut |_, _| {},
            );
        }
        asserted
    }

    /// Runs one block from `facts`: hands `visit` each statement with the
    /// facts before it, and `edge` the facts each way out carries.
    fn step(
        &self,
        block: &BasicBlock,
        mut facts: Facts,
        visit: &mut Visit<'_>,
        edge: &mut dyn FnMut(BlockId, Facts),
    ) {
        for statement in &block.statements {
            visit(statement, &facts);
            for (target, defines) in yield_edges(statement) {
                edge(target, without(&facts, defines));
            }
            let Some(dest) = statement.defs() else {
                continue;
            };
            let proves = statement
                .value()
                .map(|value| [true, false].map(|outcome| self.proves(value, outcome, &facts)));
            facts.forget(dest);
            for (outcome, proof) in [true, false].into_iter().zip(proves.into_iter().flatten()) {
                let Some(mut implied) = proof else { continue };
                if let Implied::Present(locals) = &mut implied {
                    locals.remove(&dest);
                }
                facts.when.insert((dest, outcome), implied);
            }
        }
        let Some(terminator) = &block.terminator else {
            return;
        };
        if let Terminator::Switch {
            cond,
            then_block,
            else_block,
        } = terminator
            && let Some(condition) = cond.local()
        {
            let mut taken = facts.assuming(condition, true);
            // Branching on the optional itself: only a present value is truthy.
            if self.tracked.contains(&condition) {
                taken.present.insert(condition);
            }
            edge(*then_block, taken);
            edge(*else_block, facts.assuming(condition, false));
            return;
        }
        for successor in terminator.edges() {
            edge(successor.target, without(&facts, successor.defines));
        }
    }

    /// What `value` being `outcome` proves, `None` when it is no presence test.
    fn proves(&self, value: &Rvalue, outcome: bool, facts: &Facts) -> Option<Implied> {
        let present = |local: LocalId| Implied::Present(HashSet::from([local]));
        let tracked =
            |operand: &Operand| operand.local().filter(|local| self.tracked.contains(local));
        if let Rvalue::Use(Operand::Const(Constant::Bool(constant))) = value {
            return (*constant != outcome).then_some(Implied::Unreachable);
        }
        if let Rvalue::Use(operand) = value {
            return facts.when.get(&(operand.local()?, outcome)).cloned();
        }
        if let Rvalue::Unary {
            op: UnaryOp::Not,
            operand,
        } = value
        {
            return match tracked(operand) {
                Some(local) => (!outcome).then(|| present(local)),
                None => facts.when.get(&(operand.local()?, !outcome)).cloned(),
            };
        }
        if let Rvalue::PrimitiveCast {
            op: PrimitiveCastOp::ToBool,
            operand,
        } = value
        {
            return match tracked(operand) {
                Some(local) => outcome.then(|| present(local)),
                None => facts.when.get(&(operand.local()?, outcome)).cloned(),
            };
        }
        if let Rvalue::PyValueInstance { value: tested, .. } = value {
            return tracked(tested).filter(|_| outcome).map(present);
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
        let (local, absent) = match (tracked(lhs), tracked(rhs)) {
            (Some(local), None) => (local, self.absence_of(rhs)?),
            (None, Some(local)) => (local, self.absence_of(lhs)?),
            (Some(_), Some(_)) | (None, None) => return None,
        };
        let Some(Type::Optional(_, own)) = self.mir.types.get(self.body.local_decl(local)?.ty)
        else {
            return None;
        };
        let names_it = !strict || *own == absent;
        (names_it && outcome != equal).then(|| present(local))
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

/// `facts` on an edge that writes `defines`.
fn without(facts: &Facts, defines: Option<LocalId>) -> Facts {
    let mut kept = facts.clone();
    if let Some(local) = defines {
        kept.forget(local);
    }
    kept
}

#[cfg(test)]
mod tests;
