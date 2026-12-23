//! The faults this generator found in Smelt that are not fixed yet.
//!
//! The generator leaves the shape of each out, or no other fault would show.
//! `known_faults_still_fail` compiles each: when one is fixed it fails, so the
//! entry and the rule in [`crate::render`] that names it are removed together.

/// A program Smelt gets wrong.
pub(crate) struct Fault {
    /// What is wrong.
    pub(crate) what: &'static str,
    /// The smallest program that shows it.
    pub(crate) program: &'static str,
}

/// Every known fault.
pub(crate) const FAULTS: [&Fault; 4] = [
    &DO_TEST_NOT_REACHED,
    &DO_LEAVES,
    &LIST_PARAMETER_ASSIGNED,
    &CALLBACK_WRITES_LIST,
];

/// The same shape as [`DO_LEAVES`], ending in `continue`.
pub(crate) const DO_TEST_NOT_REACHED: Fault = Fault {
    what: "`continue` at the end of a `do` body skips the test, so the loop never ends",
    program: "let i: number = 0; do { i++; continue; } while (i < 2 && i < 3); console.log(i);",
};

/// See [`DO_TEST_NOT_REACHED`].
pub(crate) const DO_LEAVES: Fault = Fault {
    what: "a `do` body that always leaves makes Rust that reads an unassigned variable",
    program: "let i: number = 0; do { i++; break; } while (i < 2 && i < 3); console.log(i);",
};

/// Assigning a list parameter that is also changed in place.
pub(crate) const LIST_PARAMETER_ASSIGNED: Fault = Fault {
    what: "a list parameter that is assigned and changed in place makes Rust of the wrong type",
    program: "function f(xs: number[]): number { xs = []; xs.push(1); return xs.length; }\n\
              console.log(f([]));",
};

/// Changing a list from the callback of one of its own methods.
pub(crate) const CALLBACK_WRITES_LIST: Fault = Fault {
    what: "a callback that writes the list its method walks stops with a borrow error",
    program: "const xs: number[] = [1, 2];\n\
              const set = (n: number): number => { xs[0] = 9; return n; };\n\
              console.log(xs.filter((x) => x < set(5)).length);",
};
