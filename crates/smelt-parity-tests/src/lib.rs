//! The parity suites of `smelt-transpiler`, built without the compiler.
//!
//! The suites stay in `crates/smelt-transpiler/tests`, where CI builds and runs
//! them. There, an edit to any compiler crate recompiles them too, because they
//! are targets of a package that depends on it. As targets of this package they
//! depend on no compiler crate, so the same edit leaves them fresh, and they run
//! the `smelt` that `SMELT_BIN` names (`tests/common/smelt_bin.rs`).
//! `scripts/parity.sh` builds that binary first.
//!
//! A dependency on a frontend, `smelt-hir`, `smelt-mir`, `smelt-codegen-rust` or
//! `smelt-transpiler` would undo the crate. The library itself holds nothing.
