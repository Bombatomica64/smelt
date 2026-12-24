//! Shapes the random programs (`smelt-codegen-rust/tests/random_programs`) found
//! wrong.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Rule: an entry updated in place borrows from the guard of the cell its
/// dictionary is shared in, so the guard is named and outlives it.
///
/// Behaviour, against Node: counting and grouping into a record or `Map` that a
/// closure writes, replaces or updates itself.
#[test]
fn captured_record_entries() -> TestResult {
    let program = verified_program("captured_record_entries", &[])?;
    ensure(
        program.contains("smelt_owner = smelt_capture_counts.borrow_mut();"),
        format!("the shared record is not updated in place:\n{program}"),
    )
}

/// Rule: a closure answers a `Result` when its type says it may throw, which is
/// what its callers read.
///
/// Behaviour, against Node: a `catch` that throws after a `try` that cannot, and
/// a `finally` that leaves whatever was thrown.
#[test]
fn closures_that_cannot_throw() -> TestResult {
    verified_program("closures_that_cannot_throw", &[]).map(drop)
}

/// Rule: a field has the type its declaration gives it wherever it is read, above
/// its class too.
///
/// Behaviour, against Node: fields typed by an initializer, a parameter property
/// or a base, of a class declared later in the module, a function or a block.
#[test]
fn fields_of_later_classes() -> TestResult {
    let program = verified_program("fields_of_later_classes", &[])?;
    // `String(holder.reader!)` erases the reader itself, so the program has
    // conversions; no field and no value read from one is erased.
    let erased: Vec<&str> = program
        .split_once(smelt_codegen_rust::PRELUDE_END_MARKER)
        .map_or(program.as_str(), |(_, text)| text)
        .lines()
        .map(str::trim)
        .filter(|line| {
            line.ends_with(": SmeltUnknown,")
                || (line.starts_with("let ")
                    && (line.contains(": SmeltUnknown =") || line.ends_with(": SmeltUnknown;")))
        })
        .collect();
    ensure(
        erased.is_empty(),
        format!("a field of a later class is erased: {erased:?}"),
    )
}

/// Rule: a class evaluated in a function shares every binding its members use,
/// whatever its type, and the class value is one object.
///
/// Behaviour, against Node: members that make instances and write lists, records,
/// maps and sets of the function.
#[test]
fn classes_in_functions() -> TestResult {
    verified_program("classes_in_functions", &[]).map(drop)
}

/// Rule: unary minus answers a `bigint` for a `bigint` and a number for anything
/// else, and its operand is present wherever TypeScript lets it be negated.
///
/// Behaviour, against Node: `r.value` after its `done` test, optional and
/// nullable fields, `~` on a `bigint` that may be absent, and conversions of
/// text, a boolean and a `Date`.
#[test]
fn negated_values() -> TestResult {
    verified_program("negated_values", &[]).map(drop)
}

/// Rule: a method that changes a collection takes any place that holds one, and
/// its arguments are read before the object is borrowed for the change.
///
/// Behaviour, against Node: `add`, `set` and `delete` on fields of a class and an
/// interface, with arguments read from the same object, through an alias, from
/// `this`, a nested object and a closure.
#[test]
fn collections_in_objects() -> TestResult {
    verified_program("collections_in_objects", &[]).map(drop)
}
