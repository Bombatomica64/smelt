//! Difference bounds: what is known about a few integers, as facts
//! `x - y <= c`.
//!
//! A [`Zone`] is a table with the best known `c` for each pair of variables,
//! kept *closed*: a bound that follows from two others through a third variable
//! (`x - y <= a` and `y - z <= b` give `x - z <= a + b`) is in the table too, so
//! a question is one look-up. Variable [`ZERO`] is the constant zero, which makes
//! `x <= c` the fact `x - ZERO <= c`.
//!
//! The model of this file in `proofs/src` is proved in AnTT (`docs/antt-proofs.md`);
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
        (Some(a), Some(b)) => Some(a.min(b)),
        (known, None) | (None, known) => known,
    }
}

/// The bound that holds where either does (the model's `join`).
fn join(left: Bound, right: Bound) -> Bound {
    left.zip(right).map(|(a, b)| a.max(b))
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
        Self::table(size, |x, y| (x == y).then_some(0))
    }

    /// The table with `entry(x, y)` at each pair.
    fn table(size: usize, entry: impl Fn(Var, Var) -> Bound) -> Self {
        let pairs = (0..size).flat_map(|x| (0..size).map(move |y| (x, y)));
        Self {
            size,
            bounds: pairs.map(|(x, y)| entry(x, y)).collect(),
        }
    }

    /// The best known `c` of `x - y <= c` (the model's `entry`).
    pub(super) fn bound(&self, x: Var, y: Var) -> Bound {
        let row = x.checked_mul(self.size)?;
        *self.bounds.get(row.checked_add(y)?)?
    }

    /// Whether `x - y <= c` holds in every state (the model's `implies`).
    pub(super) fn implies(&self, x: Var, y: Var, c: i64) -> bool {
        self.bound(x, y).is_some_and(|bound| bound <= c)
    }

    /// Whether `0 <= index` and `index < len` (the model's `in_bounds`).
    pub(super) fn in_bounds(&self, index: Var, len: Var) -> bool {
        self.implies(ZERO, index, 0) && self.implies(index, len, -1)
    }

    /// Adds the bounds that go through `pivot` (the model's `relax`).
    fn relax(&mut self, pivot: Var) {
        *self = Self::table(self.size, |x, y| {
            let through = plus(self.bound(x, pivot), self.bound(pivot, y));
            meet(self.bound(x, y), through)
        });
    }

    /// Closes over `pivots`, and finds out whether a state is left: a variable
    /// below itself is a contradiction (the model's `settle`).
    fn settle(&mut self, pivots: impl IntoIterator<Item = Var>) -> Reached {
        for pivot in pivots {
            self.relax(pivot);
        }
        if (0..self.size).any(|x| self.bound(x, x).is_some_and(i64::is_negative)) {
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
        if bound.is_none_or(|c| self.implies(left, right, c)) {
            return Ok(());
        }
        *self = self.with(added);
        self.settle([left, right])
    }

    /// The table with `added` in it, not closed (the model's `insert`).
    pub(super) fn with(&self, added: Fact) -> Self {
        Self::table(self.size, |x, y| {
            let known = self.bound(x, y);
            if (x, y) == (added.left, added.right) {
                meet(known, added.bound)
            } else {
                known
            }
        })
    }

    /// `x` now has some unknown value (the model's `forget`). The table is
    /// closed, so what `x` said about the others stays.
    pub(super) fn forget(&mut self, x: Var) {
        *self = Self::table(self.size, |i, j| {
            if i == j {
                Some(0)
            } else if i == x || j == x {
                None
            } else {
                self.bound(i, j)
            }
        });
    }

    /// `x = y + d` for some `d` with `d <= most` and `-d <= least` (the model's
    /// `move`, in `Sum`; its `assign` is `d = c`). `y` may be `x`.
    pub(super) fn assign(&mut self, x: Var, y: Var, most: Bound, least: Bound) -> Reached {
        if x == y {
            // Each fact that names `x` moves with it.
            *self = Self::table(self.size, |i, j| match (i == x, j == x) {
                (true, false) => plus(self.bound(i, j), most),
                (false, true) => plus(self.bound(i, j), least),
                (true, true) | (false, false) => self.bound(i, j),
            });
            return Ok(());
        }
        self.forget(x);
        self.assume(fact(x, y, most))?;
        self.assume(fact(y, x, least))
    }

    /// What holds in every state of either (the model's `merge`). The larger of
    /// two closed tables is closed.
    pub(super) fn merge(&self, other: &Self) -> Self {
        Self::table(self.size, |x, y| join(self.bound(x, y), other.bound(x, y)))
    }

    /// `self`, with each bound that `next` breaks moved up to the first of
    /// `thresholds` that holds in `next`, or dropped.
    ///
    /// The result is not closed, and must be kept as it is for the next
    /// widening: closing derives dropped bounds again, and repeating that need
    /// not end. [`Self::closed`] gives the state to work with.
    pub(super) fn widen(&self, next: &Self, thresholds: &[i64]) -> Self {
        Self::table(self.size, |x, y| {
            let (old, new) = (self.bound(x, y)?, next.bound(x, y)?);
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
