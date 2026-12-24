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
pub(crate) const FAULTS: [&Fault; 8] = [
    &LIST_PARAMETER_ASSIGNED,
    &CATCH_THROWS_FOR_NOTHING,
    &FINALLY_RETURNS,
    &PARAMETER_IN_CELL,
    &PARAMETER_ASSIGNED_LATER,
    &FIELD_FROM_ALIAS,
    &CAPTURED_RECORD_ENTRY,
    &ARGUMENT_FROM_ALIAS,
];

/// Assigning a list parameter that is also changed in place.
pub(crate) const LIST_PARAMETER_ASSIGNED: Fault = Fault {
    what: "a list parameter that is assigned and changed in place makes Rust of the wrong type",
    program: "function f(xs: number[]): number { xs = []; xs.push(1); return xs.length; }\n\
              console.log(f([]));",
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

/// A closure whose parameter is assigned after another closure that reads it.
pub(crate) const PARAMETER_ASSIGNED_LATER: Fault = Fault {
    what: "a closure reads the argument, not what its parameter was assigned after it",
    program: "function g(): void {\n\
              const f = (a: number): number => {\n\
              const h = (b: number): number => a;\n\
              a = a + 1;\n\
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

/// Passing a closure a field of an object it changes under another name.
pub(crate) const ARGUMENT_FROM_ALIAS: Fault = Fault {
    what: "a field passed to a closure that writes the object by another name stops with a borrow error",
    program: "interface One { n: number }\n\
              function g(): void {\n\
              const v: One = { n: 1 };\n\
              const w: One = v;\n\
              const f = (a: number): number => { v.n = 5; return a; };\n\
              console.log(f(w.n));\n\
              }\n\
              g();",
};
