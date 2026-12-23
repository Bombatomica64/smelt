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
pub(crate) const FAULTS: [&Fault; 9] = [
    &DO_TEST_NOT_REACHED,
    &DO_LEAVES,
    &LIST_PARAMETER_ASSIGNED,
    &CALLBACK_WRITES_LIST,
    &ARGUMENT_READS_CELL,
    &ARM_LEAVES_BEFORE_LOOP,
    &LOOP_TEST_BRANCHES,
    &LOOP_TEST_CALLS,
    &FINALLY_RETURNS,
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

/// Passing a closure a value it changes.
pub(crate) const ARGUMENT_READS_CELL: Fault = Fault {
    what: "an argument that reads a variable the callee writes stops with a borrow error",
    program: "let v: number = 1;\n\
              const f = (a: number): number => { v = 7; return a; };\n\
              console.log(f(v));",
};

/// Code after an `if` one arm of which leaves.
pub(crate) const ARM_LEAVES_BEFORE_LOOP: Fault = Fault {
    what: "a loop after an `if` whose `else` leaves disappears, with all that follows it",
    program: "function f(x: number): void {\n\
              if (x > 1) { const y: number = x; } else { return; }\n\
              for (const q of [1, 2]) { const v: number = q; }\n\
              console.log(x);\n\
              }\n\
              f(2);",
};

/// A loop condition with a branch inside an operand.
pub(crate) const LOOP_TEST_BRANCHES: Fault = Fault {
    what: "`(a || b) && c` as a loop condition makes Rust that reads an unassigned variable",
    program: "function f(x: number): void {\n\
              let i: number = 0;\n\
              while ((x > 5 || x > 1) && i < 2) { i++; }\n\
              console.log(i);\n\
              }\n\
              f(2);",
};

/// A loop condition that calls before it branches.
pub(crate) const LOOP_TEST_CALLS: Fault = Fault {
    what: "a call left of `&&` in a loop condition makes Rust that assigns a constant twice",
    program: "function k(a: number): number { return a; }\n\
              function f(): void {\n\
              let i: number = 0;\n\
              while (0 <= k(0) && i < 1) { i++; }\n\
              console.log(i);\n\
              }\n\
              f();",
};

/// A closure whose `finally` returns.
pub(crate) const FINALLY_RETURNS: Fault = Fault {
    what: "a closure whose `catch` throws and `finally` returns makes Rust of the wrong type",
    program: "const f = (): number => {\n\
              try { } catch (e) { throw new Error(\"x\"); } finally { return 1; }\n\
              };\n\
              console.log(f());",
};
