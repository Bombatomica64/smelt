//! The parity suites of `smelt-transpiler`, built without the compiler, and which of
//! their tests an edit of the runtime concerns.
//!
//! The suites stay in `crates/smelt-transpiler/tests`, where CI builds and runs
//! them. There, an edit to any compiler crate recompiles them too, because they
//! are targets of a package that depends on it. As targets of this package they
//! depend on no compiler crate, so the same edit leaves them fresh, and they run
//! the `smelt` that `SMELT_BIN` names (`tests/common/smelt_bin.rs`).
//! `scripts/parity.sh` builds that binary first.
//!
//! A dependency on a frontend, `smelt-hir`, `smelt-mir`, `smelt-codegen-rust` or
//! `smelt-transpiler` would undo the crate.
//!
//! # Which tests an edit of the runtime concerns
//!
//! A program that never ran the code an edit changes prints what it printed before:
//! it runs the same code up to the first changed function it enters, and it enters
//! none. That holds for a function which starts to run because of the edit too, since
//! an edited function has to call it. So each test's program is recorded with the
//! functions it ran ([`records`], [`trace`]); [`edit`] finds the functions an edit
//! changes, directly or through a type, a constant or a macro they read; and
//! `scripts/parity.sh changed` runs the tests where the two meet.
//!
//! Whether the edited runtime still compiles is another question: an item that no longer
//! does breaks programs that never run it. The tests that contain such an item run, and
//! `scripts/check_runtime_needs.py` compiles the runtime by itself. A function that
//! neither has is named in the output, and the check then does not count as passed.
//!
//! No record shows a program whose output depends on a memory address ([`edit`]), so CI
//! decides that.

pub mod edit;
pub mod records;
pub mod trace;
