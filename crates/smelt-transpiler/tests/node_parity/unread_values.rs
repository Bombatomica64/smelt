//! Values nothing reads.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// A value nothing reads is not computed, unless computing it does something: a
/// getter (of a class, of an object literal, behind an interface or an `any`),
/// a loose test, a missing value whose property is read. A value a handler, a
/// closure, a loop's next turn, a generator's `finally` or the code after an
/// `await` reads is read.
///
/// Layout, on the same source: `copies` binds no alias of its list.
#[test]
fn unread_values() -> TestResult {
    let program = verified_program("unread_values", &[])?;
    for gone in ["let alias", "let stored", "let strict", "rewritten"] {
        ensure(
            !program.contains(gone),
            format!("nothing reads `{gone}`:\n{program}"),
        )?;
    }
    for kept in ["let computed", "let loose"] {
        ensure(
            program.contains(kept),
            format!("computing `{kept}` does something:\n{program}"),
        )?;
    }
    Ok(())
}
