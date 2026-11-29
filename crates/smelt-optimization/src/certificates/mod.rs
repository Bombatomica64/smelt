//! Independent certificate checkers.
//!
//! Each checker is deliberately simple and shares no code with any solver in this
//! crate except the rational type [`crate::arith::Rat`] and the plain JSON data
//! types of [`crate::json`]. The game and tropical checkers port Agent A's
//! `tools/check_certificates.py`, the component shared with the Go implementation.
//! A solver's output is trusted only after its checker accepts it; the tests run
//! every solver output through these functions.

pub mod games;
pub mod lp;
pub mod tropical;
