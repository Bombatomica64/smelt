//! What the branches a run took say of the locals of a body.
//!
//! One forward fixpoint per body. The facts at a point are what is known of the locals
//! there, and for each boolean local what its being `true` or `false` would prove
//! (`%2 = %0 == none` proves `%0` present when `%2` is false). A branch on that local
//! turns the second kind into the first. At a join a fact survives when every incoming
//! edge has it; an edge on which the boolean cannot have the value in question has every
//! fact about it ([`Implied::Unreachable`]), which is what carries `a !== null && b !==
//! null` through the join its short circuit makes. A write to a local drops what was
//! known of it.
//!
//! What is known, and which test proves it, is the analysis' own ([`Known`], [`Test`]).

use std::collections::{HashMap, HashSet, VecDeque};

use smelt_hir::{PrimitiveCastOp, UnaryOp};

use crate::definite_assignment::yield_edges;
use crate::{
    BasicBlock, BlockId, Constant, LocalId, MirBody, Operand, Rvalue, Statement, Terminator,
};

/// What is known of the locals at a point, by default nothing.
pub(crate) trait Known: Clone + Default + PartialEq {
    /// Drops what was known of `local`, which is written here.
    fn forget(&mut self, local: LocalId);
    /// Adds what `more` knows: both hold.
    fn add(&mut self, more: &Self);
    /// Keeps what holds whichever of `self` and `other` does.
    fn meet(&mut self, other: &Self);
}

/// What single statements prove.
pub(crate) trait Test<'mir> {
    /// What is known of the locals.
    type Known: Known;
    /// What `value` being `outcome` proves, `None` when it is no test.
    fn proves(&self, value: &'mir Rvalue, outcome: bool) -> Option<Self::Known>;
    /// What `local` being truthy proves of itself.
    fn truthy(&self, _local: LocalId) -> Option<Self::Known> {
        None
    }
    /// What is known of `dest` once `value` is stored there.
    fn stored(&self, _dest: LocalId, _value: &Rvalue) -> Self::Known {
        Self::Known::default()
    }
    /// What `scrutinee` being `label` proves.
    fn labelled(&self, _scrutinee: &Operand, _label: &'mir Constant) -> Self::Known {
        Self::Known::default()
    }
}

/// What a boolean local's having one value would prove.
#[derive(Debug, Clone, PartialEq)]
enum Implied<K> {
    /// The local cannot have that value here, so anything follows.
    Unreachable,
    /// This.
    Known(K),
}

/// A boolean local, and the value it is taken to have.
type Outcome = (LocalId, bool);

/// The facts at one point.
#[derive(Debug, Clone, Default, PartialEq)]
struct Facts<K> {
    /// What is known.
    now: K,
    /// For a boolean local and a value of it, what that value would prove.
    when: HashMap<Outcome, Implied<K>>,
}

impl<K: Known> Facts<K> {
    /// Drops what was known of `local`, which is written here.
    fn forget(&mut self, local: LocalId) {
        self.now.forget(local);
        self.when.retain(|(tested, _), _| *tested != local);
        for implied in self.when.values_mut() {
            if let Implied::Known(known) = implied {
                known.forget(local);
            }
        }
    }

    /// The facts on an edge that writes `defines`.
    fn without(&self, defines: Option<LocalId>) -> Self {
        let mut kept = self.clone();
        if let Some(local) = defines {
            kept.forget(local);
        }
        kept
    }

    /// The facts on the edge taken when `condition` is `value`.
    fn assuming(&self, condition: LocalId, value: bool) -> Self {
        let mut taken = self.clone();
        if let Some(Implied::Known(known)) = self.when.get(&(condition, value)) {
            taken.now.add(known);
        }
        taken
    }

    /// What `key` would prove here, what is known anyway included.
    fn implied(&self, key: Outcome) -> Implied<K> {
        match self.when.get(&key) {
            Some(Implied::Unreachable) => Implied::Unreachable,
            Some(Implied::Known(known)) => {
                let mut all = self.now.clone();
                all.add(known);
                Implied::Known(all)
            }
            None => Implied::Known(self.now.clone()),
        }
    }

    /// Keeps only what one more incoming edge also knows; answers whether `self`
    /// changed.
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
                    (Implied::Known(mut left), Implied::Known(right)) => {
                        left.meet(&right);
                        Implied::Known(left)
                    }
                };
                (key, met)
            })
            .collect();
        let mut now = self.now.clone();
        now.meet(&incoming.now);
        let met = Self { now, when };
        let changed = *self != met;
        *self = met;
        changed
    }
}

/// A place in a block.
#[derive(Debug, Clone, Copy)]
pub(crate) enum At<'mir> {
    /// Before this statement.
    Statement(&'mir Statement),
    /// Before the terminator.
    End(&'mir Terminator),
}

/// What is known on entry to a block, `None` for one no edge reaches.
type Entry<K> = Option<Facts<K>>;

/// Is handed a place, with what is known there.
type Visit<'own, 'mir, K> = dyn FnMut(At<'mir>, &K) + 'own;

/// Is handed a block an edge goes to, with the facts it carries.
type Edge<'own, K> = dyn FnMut(BlockId, Facts<K>) + 'own;

/// The facts of one body.
pub(crate) struct BranchFacts<'mir, T: Test<'mir>> {
    /// The body.
    body: MirBody<'mir>,
    /// What its statements prove.
    test: T,
    /// The facts on entry to each block.
    entry: Vec<Entry<T::Known>>,
}

impl<'mir, T: Test<'mir>> BranchFacts<'mir, T> {
    /// Those of `body`.
    pub(crate) fn of(body: MirBody<'mir>, test: T) -> Self {
        let mut entry: Vec<Entry<T::Known>> = vec![None; body.blocks.len()];
        if let Some(slot) = entry.get_mut(body.entry.index()) {
            *slot = Some(Facts::default());
        }
        let mut found = Self { body, test, entry };
        let mut queue = VecDeque::from([body.entry]);
        while let Some(id) = queue.pop_front() {
            let (Some(block), Some(Some(facts))) = (
                body.blocks.get(id.index()),
                found.entry.get(id.index()).cloned(),
            ) else {
                continue;
            };
            let mut edges = Vec::new();
            found.step(block, facts, &mut |_, _| {}, &mut |target, incoming| {
                edges.push((target, incoming));
            });
            for (target, incoming) in edges {
                let Some(slot) = found.entry.get_mut(target.index()) else {
                    continue;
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
            }
        }
        found
    }

    /// The blocks some edge reaches, with what is known on entry to each.
    pub(crate) fn reached(&self) -> impl Iterator<Item = (&'mir BasicBlock, &T::Known)> {
        let blocks = self.body.blocks.iter().zip(&self.entry);
        blocks.filter_map(|(block, facts)| Some((block, &facts.as_ref()?.now)))
    }

    /// Hands `visit` each place of `block` with what is known there. A block no edge
    /// reaches has none.
    pub(crate) fn walk(&self, block: &'mir BasicBlock, visit: &mut Visit<'_, 'mir, T::Known>) {
        if let Some(Some(facts)) = self.entry.get(block.id.index()) {
            self.step(block, facts.clone(), visit, &mut |_, _| {});
        }
    }

    /// Runs `block` from `facts`: hands `visit` each place with what is known there, and
    /// `edge` the facts each way out carries.
    fn step(
        &self,
        block: &'mir BasicBlock,
        mut facts: Facts<T::Known>,
        visit: &mut Visit<'_, 'mir, T::Known>,
        edge: &mut Edge<'_, T::Known>,
    ) {
        for statement in &block.statements {
            visit(At::Statement(statement), &facts.now);
            for left in yield_edges(statement) {
                edge(left.target, facts.without(left.defines));
            }
            let Some(dest) = statement.defs() else {
                continue;
            };
            let stored = statement.value();
            let proves = stored.map(|value| {
                [true, false].map(|outcome| (outcome, self.proves(value, outcome, &facts)))
            });
            facts.forget(dest);
            if let Some(value) = stored {
                facts.now.add(&self.test.stored(dest, value));
            }
            for (outcome, proof) in proves.into_iter().flatten() {
                let Some(mut implied) = proof else { continue };
                if let Implied::Known(known) = &mut implied {
                    known.forget(dest);
                }
                facts.when.insert((dest, outcome), implied);
            }
        }
        let Some(terminator) = &block.terminator else {
            return;
        };
        visit(At::End(terminator), &facts.now);
        match terminator {
            Terminator::Switch {
                cond,
                then_block,
                else_block,
            } if let Some(condition) = cond.local() => {
                let mut taken = facts.assuming(condition, true);
                if let Some(known) = self.test.truthy(condition) {
                    taken.now.add(&known);
                }
                edge(*then_block, taken);
                edge(*else_block, facts.assuming(condition, false));
            }
            Terminator::Match {
                scrutinee,
                arms,
                default,
            } => {
                for arm in arms {
                    let mut taken = facts.clone();
                    taken.now.add(&self.test.labelled(scrutinee, &arm.label));
                    edge(arm.target, taken);
                }
                if let Some(target) = default {
                    edge(*target, facts);
                }
            }
            Terminator::Goto(_)
            | Terminator::Switch { .. }
            | Terminator::Call { .. }
            | Terminator::Await { .. }
            | Terminator::Return(_)
            | Terminator::Throw(_) => {
                for successor in terminator.edges() {
                    edge(successor.target, facts.without(successor.defines));
                }
            }
        }
    }

    /// What `value` being `outcome` proves, `None` when it is no test.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "the test itself says what any other operation proves"
    )]
    fn proves(
        &self,
        value: &'mir Rvalue,
        outcome: bool,
        facts: &Facts<T::Known>,
    ) -> Option<Implied<T::Known>> {
        let held = |operand: &Operand, is: bool| facts.when.get(&(operand.local()?, is)).cloned();
        let truth = |operand: &Operand, is: bool| {
            let own = operand.local().filter(|_| is);
            own.and_then(|local| self.test.truthy(local))
                .map(Implied::Known)
                .or_else(|| held(operand, is))
        };
        match value {
            Rvalue::Use(Operand::Const(Constant::Bool(constant))) => {
                (*constant != outcome).then_some(Implied::Unreachable)
            }
            Rvalue::Use(operand) => held(operand, outcome),
            Rvalue::Unary {
                op: UnaryOp::Not,
                operand,
            } => truth(operand, !outcome),
            Rvalue::PrimitiveCast {
                op: PrimitiveCastOp::ToBool,
                operand,
            } => truth(operand, outcome),
            _ => self.test.proves(value, outcome).map(Implied::Known),
        }
    }
}
