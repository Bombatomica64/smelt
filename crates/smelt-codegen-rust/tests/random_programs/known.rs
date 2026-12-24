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
pub(crate) const FAULTS: [&Fault; 12] = [
    &DO_CONTINUES,
    &LIST_PARAMETER_ASSIGNED,
    &CALLBACK_WRITES_LIST,
    &ARGUMENT_READS_CELL,
    &ARM_LEAVES_BEFORE_LOOP,
    &LOOP_TEST_BRANCHES,
    &LOOP_TEST_CALLS,
    &CATCH_THROWS_FOR_NOTHING,
    &FINALLY_RETURNS,
    &PARAMETER_IN_CELL,
    &FIELD_FROM_ALIAS,
    &CAPTURED_RECORD_ENTRY,
];

/// A `continue` in a `do`.
pub(crate) const DO_CONTINUES: Fault = Fault {
    what: "`continue` in a `do` skips the test, so the loop never ends",
    program: "let i: number = 0; do { i++; continue; } while (i < 2 && i < 3); console.log(i);",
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
    what: "an argument that reads what the callee writes stops with a borrow error",
    program: "function g(): void {\n\
              const v: { n: number } = { n: 1 };\n\
              const f = (a: number): number => { v.n = 5; return a; };\n\
              console.log(f(v.n));\n\
              }\n\
              g();",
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

/// A closure that throws from a `catch` nothing reaches.
pub(crate) const CATCH_THROWS_FOR_NOTHING: Fault = Fault {
    what: "a closure whose empty `try` has a `catch` that throws makes Rust of the wrong type",
    program: "function g(): void {\n\
              const f = (): number => {\n\
              try { } catch (e) { throw new Error(\"x\"); }\n\
              return 1;\n\
              };\n\
              console.log(f());\n\
              }\n\
              g();",
};

/// A closure that throws from `catch` and returns from `finally`.
pub(crate) const FINALLY_RETURNS: Fault = Fault {
    what: "a closure whose `catch` throws and `finally` returns makes Rust of the wrong type",
    program: "function g(): void {\n\
              const f = (): number => {\n\
              try { console.log(2); } catch (e) { throw new Error(\"x\"); } finally { return 1; }\n\
              };\n\
              console.log(f());\n\
              }\n\
              g();",
};

/// A closure whose parameter is assigned in a block or by a closure inside, with
/// another closure reading it.
pub(crate) const PARAMETER_IN_CELL: Fault = Fault {
    what: "a closure inside one that assigns its parameter in a branch reads the argument",
    program: "function g(): void {\n\
              const f = (a: number): number => {\n\
              for (let i = 0; i < 2; i++) { if (i > 0) { a++; } }\n\
              const h = (b: number): number => a + b;\n\
              return h(0);\n\
              };\n\
              console.log(f(5));\n\
              }\n\
              g();",
};

/// Storing in a field what another name of the object holds.
pub(crate) const FIELD_FROM_ALIAS: Fault = Fault {
    what: "assigning a field from an alias of its object stops with a borrow error",
    program: "interface Item { n: number; s: string; xs: number[]; o?: number }\n\
              function g(): void {\n\
              let v: Item = { n: 0, s: \"\", xs: [] };\n\
              let w: Item = v;\n\
              w.n = v.n;\n\
              }\n\
              g();",
};

/// An entry made in a record that a closure captures.
pub(crate) const CAPTURED_RECORD_ENTRY: Fault = Fault {
    what: "an entry updated in a record a closure writes makes Rust that borrows a temporary",
    program: "function g(): void {\n\
              let r: Record<string, number> = {};\n\
              const f = (): void => { r[\"c\"] = 1; };\n\
              f();\n\
              r[\"a\"] = (r[\"a\"] ?? 0) + 1;\n\
              console.log(r[\"a\"] ?? 9);\n\
              }\n\
              g();",
};
