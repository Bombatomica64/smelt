//! Feature unification for the Smelt workspace, managed by `cargo hakari`.
//!
//! No code: every workspace member depends on this crate, whose dependency list
//! (generated into its `Cargo.toml`) fixes one feature set per third-party crate,
//! so `cargo build -p X`, `cargo build --workspace` and test builds share each
//! dependency's build instead of compiling it once per feature set.

#![forbid(unsafe_code)]
