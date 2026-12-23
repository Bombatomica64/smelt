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

    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/node-parity/proven_reads_under_writes.ts"
    );
    let dump = Command::new(env!("CARGO_BIN_EXE_smelt"))
        .args(["dump-mir", fixture])
        .output()?;
    let mir = String::from_utf8(dump.stdout)?;
    for (name, marks) in [
        ("replace_numbers", 1),
        ("replace_boxes", 1),
        ("follow", 1),
        ("follow_and_store", 1),
        ("push_as_argument", 1),
        ("push_box_as_argument", 1),
        ("add_popped", 1),
        ("add_popped_box", 2),
        ("use_numbers", 1),
        ("use_boxes", 1),
        ("grow_by_own_elements", 5),
        ("grow_by_own_boxes", 5),
        ("map_while", 1),
        ("read_stored", 0),
        ("read_held", 0),
        ("read_apart", 1),
    ] {
        let body = mir
            .split("\n\n")
            .find(|chunk| chunk.trim_start().starts_with(&format!("fn {name} ")))
            .unwrap_or_default();
        ensure(
            body.matches("!inb").count() == marks,
            format!("`{name}` must have {marks} proven reads:\n{body}"),
        )?;
    }
    Ok(())
}
