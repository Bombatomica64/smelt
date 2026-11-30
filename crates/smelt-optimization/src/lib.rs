//! Exact linear programming, certificates, games and tropical feasibility.
//!
//! This crate implements, in exact rational arithmetic, the results of the paper
//! *Strongly polynomial linear programming* (November 24, 2026) that are practical
//! to run, together with reference backends used for differential testing. It is a
//! library for LP-backed static analysis (Farkas-based invariant validation,
//! ranking-function synthesis); nothing in the transpiler uses it yet.
//!
//! See `README.md` next to this crate's manifest for what is faithful to the
//! paper's proofs, what is a reference implementation, and the known limits.
//!
//! * [`arith`]: rationals with operation and bit-length instrumentation.
//! * [`linalg`]: fraction-free elimination, rank, null spaces, projections.
//! * [`lp`]: the LP form, [`lp::LpBackend`] and the reference simplex.
//! * [`prices`]: Theorem 2's market (the proven one-expert-per-hypothesis form).
//! * [`paper`]: Theorem 1's certificate pipeline over a side oracle (uses [`prices`]).
//! * [`certificates`]: standalone checkers for every outcome (port of the shared checker).
//! * [`fixed_point`]: Theorem 8 on top of [`prices`] and a value-iteration reference.
//! * [`games`]: discounted, mean-payoff, parity and reachability games.
//! * [`tropical`]: Corollary 12 through mean-payoff games, with a brute-force reference.
//! * [`json`], [`interop`]: the shared fixture/certificate format and its glue.

#![expect(
    clippy::indexing_slicing,
    reason = "dense exact linear algebra indexes vectors whose lengths are validated once \
              at construction (matrix shape, problem dimensions); every index is a loop \
              bound over those dimensions"
)]
#![expect(
    clippy::arithmetic_side_effects,
    reason = "scalar arithmetic is on arbitrary-precision rationals and integers, which \
              cannot overflow; machine-integer arithmetic is on indices bounded by the \
              problem dimensions"
)]
#![expect(
    clippy::many_single_char_names,
    reason = "the LP, game and linear-algebra code keeps the paper's notation (A, b, c, x, y, \
              m, n, h, v, w); renaming would make it harder to check against the proofs"
)]
#![expect(
    clippy::type_complexity,
    reason = "matrices, sparse rows and edge lists are nested vectors of exact rationals; \
              the nesting is the data's shape"
)]
#![cfg_attr(
    test,
    expect(
        clippy::expect_used,
        reason = "tests state the invariant they rely on in each expect"
    )
)]

pub mod arith;
pub mod certificates;
pub mod fixed_point;
pub mod games;
pub mod interop;
pub mod json;
pub mod linalg;
pub mod lp;
pub mod paper;
pub mod prices;
pub mod tropical;
