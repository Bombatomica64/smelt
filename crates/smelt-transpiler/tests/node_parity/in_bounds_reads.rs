//! List reads and stores proven in bounds (`docs/in-bounds-reads.md`) at run time.

use std::process::Command;

use crate::common::{TestResult, ensure, smelt_bin::smelt_bin, workspace_root};
use crate::verified_program;

/// Behaviour, against Node: a read emitted as `xs.borrow()[i]` lets go of the
/// list before anything writes it: the function or callback that receives the
/// element, a later argument, a `pop` in the same expression, or a method of the
/// same list. A borrow still held there panics when the program runs.
///
/// The fixture is only worth its name while its reads are proven, so each
/// function has to keep the marks counted here. The ones with none read a list
/// that a callee shortens through a record, past its new end.
#[test]
fn proven_reads_under_writes() -> TestResult {
    let program = verified_program("proven_reads_under_writes", &[])?;
    ensure(
        program.contains(".borrow()["),
        format!("no read is emitted as an index:\n{program}"),
    )?;

    ensure_marks(
        "proven_reads_under_writes",
        &[
            ("fn replace_numbers", 1),
            ("fn replace_boxes", 1),
            ("fn follow", 1),
            ("fn follow_and_store", 2),
            ("fn push_as_argument", 1),
            ("fn push_box_as_argument", 1),
            ("fn add_popped", 1),
            ("fn add_popped_box", 2),
            ("fn use_numbers", 1),
            ("fn use_boxes", 1),
            ("fn grow_by_own_elements", 5),
            ("fn grow_by_own_boxes", 5),
            ("fn map_while", 1),
            ("fn read_stored", 0),
            ("fn read_held", 0),
            ("fn read_apart", 1),
        ],
    )
}

/// Behaviour, against Node: a callback of a list method (`filter`, `some`,
/// `find`, `forEach`, `map`) shortens the list it runs on, by its name, by
/// another name or through a second function, and an index read follows both in
/// the callback and after the method.
///
/// The marks are those of the reads that stand right behind their guard; a mark
/// on one behind the write would panic when the program runs. `for_each_direct`
/// has its callback inlined, so it also counts the callback's guarded read and
/// the read of the element the callback is given. The closures listed are the
/// callbacks that read by index. `untouched` keeps both reads: its list is out
/// of the callback's reach.
#[test]
fn proven_reads_under_callbacks() -> TestResult {
    verified_program("proven_reads_under_callbacks", &[])?;
    ensure_marks(
        "proven_reads_under_callbacks",
        &[
            ("fn filter_direct", 1),
            ("fn some_direct", 1),
            ("fn find_direct", 1),
            ("fn for_each_direct", 3),
            ("fn map_direct", 1),
            ("fn filter_alias", 1),
            ("fn some_alias", 1),
            ("fn find_alias", 1),
            ("fn for_each_alias", 1),
            ("fn map_alias", 1),
            ("fn filter_callee", 1),
            ("fn some_callee", 1),
            ("fn find_callee", 1),
            ("fn for_each_callee", 1),
            ("fn map_callee", 1),
            ("fn own_list", 1),
            ("fn two_names", 1),
            ("fn given_callback", 1),
            ("fn third_parameter", 1),
            ("fn beside_argument", 1),
            ("fn untouched", 2),
            ("closure ClosureId(0)", 1),
            ("closure ClosureId(1)", 1),
            ("closure ClosureId(2)", 1),
            ("closure ClosureId(3)", 1),
            ("closure ClosureId(4)", 1),
            ("closure ClosureId(7)", 1),
            ("closure ClosureId(10)", 1),
            ("closure ClosureId(11)", 1),
            ("closure ClosureId(13)", 1),
        ],
    )
}

/// Behaviour, against Node: a bounds test kept in a flag that a closure sets
/// before the read says nothing about the read. A mark there would panic.
#[test]
fn index_guard_in_a_shared_flag() -> TestResult {
    verified_program("index_guard_in_a_shared_flag", &[])?;
    ensure_marks("index_guard_in_a_shared_flag", &[("fn outer", 0)])
}

/// Behaviour, against Node: a constant index behind a test of the length reads
/// its element, and stays total where the test no longer holds or says too little.
#[test]
fn constant_index_behind_a_length_test() -> TestResult {
    verified_program("constant_index_behind_a_length_test", &[])?;
    ensure_marks(
        "constant_index_behind_a_length_test",
        &[
            ("fn first", 1),
            ("fn early", 1),
            ("fn pair", 2),
            ("fn second", 1),
            ("fn wanted", 1),
            ("fn past", 0),
            ("fn either", 0),
            ("fn cut", 0),
            ("fn cut_through_alias", 0),
            ("fn cut_in_callback", 0),
        ],
    )
}

/// Behaviour, against Node: stores at an element, at the end and past it, by one
/// name and by two, with values that shorten the list, and the reads after them.
/// A mark on a store that appends, or on a read whose list a store outgrew, would
/// panic when the program runs.
#[test]
fn in_bounds_stores() -> TestResult {
    verified_program("in_bounds_stores", &[])?;
    ensure_marks(
        "in_bounds_stores",
        &[
            ("fn fill", 1),
            ("fn reverse", 4),
            ("fn shift", 2),
            ("fn append", 0),
            ("fn append_at_length", 0),
            ("fn inclusive", 0),
            ("fn gap", 0),
            ("fn grown", 0),
            ("fn kept", 2),
            ("fn grown_by_alias", 0),
            ("fn value_cuts", 0),
            ("fn value_pops", 0),
            ("fn running_sum", 3),
            ("fn texts", 2),
            ("fn grid", 2),
            ("fn columns", 3),
            ("fn made_and_past", 0),
            ("fn made_and_cut", 0),
            ("fn made_too_small", 0),
            ("fn made_from_negative", 0),
        ],
    )
}

/// Behaviour, against Node: indexes made by `%`, `&`, `>>`, `>>>` and a rounded
/// `/`, with operands of both signs, a divisor of 0 and values past int32.
#[test]
fn shrunk_indexes() -> TestResult {
    verified_program("shrunk_indexes", &[])?;
    ensure_marks(
        "shrunk_indexes",
        &[
            ("fn by_constant", 1),
            ("fn negative_remainder", 0),
            ("fn one_too_many", 0),
            ("fn by_length", 0),
            ("fn below_dividend", 1),
            ("fn masked", 1),
            ("fn mask_too_wide", 0),
            ("fn negative_mask", 0),
            ("fn halves", 3),
            ("fn fraction", 0),
            ("fn negative_halves", 0),
            ("fn counts", 1),
            ("fn past_int32", 1),
            ("fn in_place", 2),
        ],
    )
}

/// Behaviour, against Node: stores in range by the length a list was made with,
/// by a second counter, by the middle of two bounds and by a remainder, with
/// lengths that are fractions, negative, `NaN`, `-0` and too large.
#[test]
fn in_range_stores() -> TestResult {
    verified_program("in_range_stores", &[])?;
    ensure_marks("in_range_stores", &[])
}

/// Behaviour, against Node: a store in range into a list that an `unknown[]`
/// holds too is seen by both names.
#[test]
fn linked_list_stores() -> TestResult {
    verified_program("linked_list_stores", &[])?;
    ensure_marks("linked_list_stores", &[])
}

/// Checks how many reads and stores of each body of a fixture are proven in bounds. A body
/// is named as the MIR text heads it: `fn NAME` or `closure ClosureId(N)`.
fn ensure_marks(fixture: &str, expected: &[(&str, usize)]) -> TestResult {
    let path = workspace_root()?.join(format!(
        "crates/smelt-transpiler/tests/fixtures/node-parity/{fixture}.ts"
    ));
    let dump = Command::new(smelt_bin()?)
        .arg("dump-mir")
        .arg(path)
        .output()?;
    let mir = String::from_utf8(dump.stdout)?;
    for (name, marks) in expected {
        let body = mir
            .split("\n\n")
            .find(|chunk| chunk.trim_start().starts_with(&format!("{name} ")))
            .unwrap_or_default();
        ensure(
            body.matches("!inb").count() == *marks,
            format!("`{name}` must have {marks} proven reads and stores:\n{body}"),
        )?;
    }
    Ok(())
}
