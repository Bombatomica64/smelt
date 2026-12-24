//! The faults this generator found in Smelt that are not fixed yet.
//!
//! The generator leaves the shape of each out, or no other fault would show.
//! `known_faults_still_fail` compiles each: when one is fixed it fails, so the
//! entry and the rule in [`crate::render`] that names it are removed together.

/// A program Smelt gets wrong.
#[expect(dead_code, reason = "no fault is open")]
pub(crate) struct Fault {
    /// What is wrong.
    pub(crate) what: &'static str,
    /// The smallest program that shows it.
    pub(crate) program: &'static str,
}

/// Every known fault.
pub(crate) const FAULTS: [&Fault; 0] = [];
