//! Difference bounds: what is known about a few integers, as facts
//! `x - y <= c`.
//!
//! A [`Zone`] is a table with the best known `c` for each pair of variables,
//! kept *closed*: a bound that follows from two others through a third variable
//! (`x - y <= a` and `y - z <= b` give `x - z <= a + b`) is in the table too, so
//! a question is one look-up. Variable [`ZERO`] is the constant zero, which makes
//! `x <= c` the fact `x - ZERO <= c`.
//!
//! The model of this file in `proofs/src` is proved in `AnTT` (`docs/antt-proofs.md`);
//! each function here names its counterpart. The model's integers have no size.
//! Here a sum that leaves `i64` gives no fact, which only forgets.

/// A variable: a row and a column of the table.
pub(super) type Var = usize;

/// The variable that is always zero.
pub(super) const ZERO: Var = 0;

/// The best known `c` of `x - y <= c`, or `None` when nothing is known.
pub(super) type Bound = Option<i64>;

/// `x + y` as a bound (the model's `plus`).
pub(super) fn plus(left: Bound, right: Bound) -> Bound {
    left?.checked_add(right?)
}

/// The stronger of two bounds that both hold (the model's `meet`).
fn meet(left: Bound, right: Bound) -> Bound {
    match (left, right) {
        (Some(one), Some(other)) => Some(one.min(other)),
        (known, None) | (None, known) => known,
    }
}

/// The bound that holds where either does (the model's `join`).
fn join(left: Bound, right: Bound) -> Bound {
    left.zip(right).map(|(one, other)| one.max(other))
}

/// The fact `x - y <= c`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Fact {
    /// `x`.
    pub(super) left: Var,
    /// `y`.
    pub(super) right: Var,
    /// `c`; `None` says nothing.
    pub(super) bound: Bound,
}

/// `x - y <= bound`.
pub(super) const fn fact(left: Var, right: Var, bound: Bound) -> Fact {
    Fact { left, right, bound }
}

/// The states some integers can be in; see the module documentation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Zone {
    /// Number of variables, [`ZERO`] included.
    size: usize,
    /// The bound of `x - y` at `x * size + y`.
    bounds: Vec<Bound>,
}

/// A contradiction: no run reaches this point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Unreachable;

/// What a step answers: whether a run can be past it.
pub(super) type Reached = Result<(), Unreachable>;

impl Zone {
    /// Nothing known about `size` variables (the model's `anything`).
    pub(super) fn anything(size: usize) -> Self {
        Self::table(size, |left, right| (left == right).then_some(0))
    }

    /// The table with `entry(left, right)` at each pair.
    fn table(size: usize, entry: impl Fn(Var, Var) -> Bound) -> Self {
        let pairs = (0..size).flat_map(|left| (0..size).map(move |right| (left, right)));
        Self {
            size,
            bounds: pairs.map(|(left, right)| entry(left, right)).collect(),
        }
    }

    /// The best known `c` of `left - right <= c` (the model's `entry`).
    pub(super) fn bound(&self, left: Var, right: Var) -> Bound {
        let row = left.checked_mul(self.size)?;
        *self.bounds.get(row.checked_add(right)?)?
    }

    /// Whether `left - right <= most` holds in every state (the model's `implies`).
    pub(super) fn implies(&self, left: Var, right: Var, most: i64) -> bool {
        self.bound(left, right).is_some_and(|bound| bound <= most)
    }

    /// Whether `0 <= index` and `index < len` (the model's `in_bounds`).
    pub(super) fn in_bounds(&self, index: Var, len: Var) -> bool {
        self.implies(ZERO, index, 0) && self.implies(index, len, -1)
    }

    /// Whether `0 <= index` and `index < len` for a constant index (the model's
    /// `constant_in_bounds`).
    pub(super) fn constant_in_bounds(&self, index: i64, len: Var) -> bool {
        index >= 0
            && index
                .checked_neg()
                .and_then(|least| least.checked_sub(1))
                .is_some_and(|most| self.implies(ZERO, len, most))
    }

    /// The bounds of `var - y` for each `y`.
    fn row(&self, var: Var) -> &[Bound] {
        self.bounds.chunks(self.size).nth(var).unwrap_or_default()
    }

    /// Adds the bounds that go through `pivot` (the model's `relax`).
    fn relax(&mut self, pivot: Var) {
        // As they were: a row reads both bounds before it is written.
        let onwards: Vec<(Var, Bound)> = self
            .row(pivot)
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, bound)| bound.is_some())
            .collect();
        for row in self.bounds.chunks_mut(self.size) {
            let Some(first @ Some(_)) = row.get(pivot).copied() else {
                continue;
            };
            for (right, second) in &onwards {
                if let Some(known) = row.get_mut(*right) {
                    *known = meet(*known, plus(first, *second));
                }
            }
        }
    }

    /// Closes over `pivots`, and finds out whether a state is left: a variable
    /// below itself is a contradiction (the model's `settle`).
    fn settle(&mut self, pivots: impl IntoIterator<Item = Var>) -> Reached {
        for pivot in pivots {
            self.relax(pivot);
        }
        if (0..self.size).any(|var| self.bound(var, var).is_some_and(i64::is_negative)) {
            return Err(Unreachable);
        }
        Ok(())
    }

    /// `added` holds from here on (the model's `assume`).
    ///
    /// The table was closed, so a new shortest path takes the new fact once: the
    /// two ends of it are the only pivots to close over.
    pub(super) fn assume(&mut self, added: Fact) -> Reached {
        let Fact { left, right, bound } = added;
        if bound.is_none_or(|most| self.implies(left, right, most)) {
            return Ok(());
        }
        self.insert(added);
        self.settle([left, right])
    }

    /// `left - right` is not `apart` from here on (the model's `differ`): where one
    /// side of `apart` is already excluded, the other is left.
    pub(super) fn differ(&mut self, left: Var, right: Var, apart: i64) -> Reached {
        let other = apart.checked_neg();
        let below = self.implies(left, right, apart);
        let above = other.is_some_and(|most| self.implies(right, left, most));
        if below {
            self.assume(fact(left, right, apart.checked_sub(1)))?;
        }
        if above {
            self.assume(fact(
                right,
                left,
                other.and_then(|most| most.checked_sub(1)),
            ))?;
        }
        Ok(())
    }

    /// Puts `added` into the table without closing it (the model's `insert`).
    pub(super) fn insert(&mut self, added: Fact) {
        let mut rows = self.bounds.chunks_mut(self.size);
        let place = rows
            .nth(added.left)
            .and_then(|row| row.get_mut(added.right));
        if let Some(known) = place {
            *known = meet(*known, added.bound);
        }
    }

    /// `var` now has some unknown value (the model's `forget`). The table is
    /// closed, so what `var` said about the others stays.
    pub(super) fn forget(&mut self, var: Var) {
        for (left, row) in self.bounds.chunks_mut(self.size).enumerate() {
            if left == var {
                row.fill(None);
            }
            if let Some(known) = row.get_mut(var) {
                *known = (left == var).then_some(0);
            }
        }
    }

    /// `var = from + d` for some `d` with `d <= most` and `-d <= least` (the
    /// model's `move`, in `Sum`; its `assign` is `d = c`). `from` may be `var`.
    pub(super) fn assign(&mut self, var: Var, from: Var, most: Bound, least: Bound) -> Reached {
        if var == from {
            // Each fact that names `var` moves with it.
            *self = Self::table(self.size, |left, right| match (left == var, right == var) {
                (true, false) => plus(self.bound(left, right), most),
                (false, true) => plus(self.bound(left, right), least),
                (true, true) | (false, false) => self.bound(left, right),
            });
            return Ok(());
        }
        self.forget(var);
        self.assume(fact(var, from, most))?;
        self.assume(fact(from, var, least))
    }

    /// What holds in every state of either (the model's `merge`). The larger of
    /// two closed tables is closed.
    pub(super) fn merge(&self, other: &Self) -> Self {
        Self::table(self.size, |left, right| {
            join(self.bound(left, right), other.bound(left, right))
        })
    }

    /// `self`, with each bound that `next` breaks moved up to the first of
    /// `thresholds` that holds in `next`, or dropped.
    ///
    /// The result is not closed, and must be kept as it is for the next
    /// widening: closing derives dropped bounds again, and repeating that need
    /// not end. [`Self::closed`] gives the state to work with.
    pub(super) fn widen(&self, next: &Self, thresholds: &[i64]) -> Self {
        Self::table(self.size, |left, right| {
            let (old, new) = (self.bound(left, right)?, next.bound(left, right)?);
            if new <= old {
                return Some(old);
            }
            thresholds.iter().copied().find(|bound| *bound >= new)
        })
    }

    /// The closed table with the same states, if there is one (the model's
    /// `settle` with every pivot).
    pub(super) fn closed(&self) -> Option<Self> {
        let mut closed = self.clone();
        closed.settle(0..self.size).is_ok().then_some(closed)
    }
}
