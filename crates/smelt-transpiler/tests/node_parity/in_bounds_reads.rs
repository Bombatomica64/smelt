//! List reads proven in bounds (`docs/in-bounds-reads.md`) at run time.

use std::process::Command;

use crate::common::{TestResult, ensure};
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
            ("fn follow_and_store", 1),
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
/// The marks are those of the reads that stand right behind their guard. A mark
/// on one behind the write would panic when the program runs.
#[test]
fn proven_reads_under_callbacks() -> TestResult {
    let _ = verified_program("proven_reads_under_callbacks", &[])?;
    ensure_marks("proven_reads_under_callbacks", &[("fn filter_direct", 1)])
}

/// Checks how many reads of each body of a fixture are proven in bounds. A body
/// is named as the MIR text heads it: `fn NAME` or `closure ClosureId(N)`.
fn ensure_marks(fixture: &str, expected: &[(&str, usize)]) -> TestResult {
    let path = format!(
        "{}/tests/fixtures/node-parity/{fixture}.ts",
        env!("CARGO_MANIFEST_DIR")
    );
    let dump = Command::new(env!("CARGO_BIN_EXE_smelt"))
        .args(["dump-mir", &path])
        .output()?;
    let mir = String::from_utf8(dump.stdout)?;
    for (name, marks) in expected {
        let body = mir
            .split("\n\n")
            .find(|chunk| chunk.trim_start().starts_with(&format!("{name} ")))
            .unwrap_or_default();
        ensure(
            body.matches("!inb").count() == *marks,
            format!("`{name}` must have {marks} proven reads:\n{body}"),
        )?;
    }
    Ok(())
}
