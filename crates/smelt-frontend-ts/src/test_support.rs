//! TypeScript test-framework detection helpers.
//!
//! These helpers deliberately model public test APIs as frontend-known names.
//! The first lowering phase only needs to stop treating framework symbols as
//! user runtime imports; native Rust test emission is layered on top later.
/// Vitest-compatible module specifiers recognized by Smelt's test lowering.
const VITEST_COMPATIBLE_MODULES: &[&str] = &["vitest", "@effect/vitest", "@fast-check/vitest"];

/// The other test libraries whose calls the lowering gives a meaning of its own.
const ASSERTION_LIBRARIES: &[&str] = &["chai", "fast-check"];

/// Names imported from Vitest-compatible modules that are test-framework APIs.
const VITEST_BUILTIN_NAMES: &[&str] = &[
    "describe",
    "it",
    "test",
    "expect",
    "expectTypeOf",
    "beforeAll",
    "afterAll",
    "beforeEach",
    "afterEach",
];

/// Public type-test API roots that are erased after static lowering.
const TYPE_TEST_BUILTIN_NAMES: &[&str] = &["expectTypeOf", "expectType", "assertType"];

/// Return whether `module` is a Vitest-compatible framework import source.
#[must_use]
pub fn is_vitest_compatible_module(module: &str) -> bool {
    VITEST_COMPATIBLE_MODULES.contains(&module)
}

/// Return whether `module` is a test library Smelt models, so that the code of
/// its package is not read.
#[must_use]
pub fn is_modelled_test_library(module: &str) -> bool {
    is_vitest_compatible_module(module) || ASSERTION_LIBRARIES.contains(&module)
}

/// The Vitest public API names, for a module that has them in scope as globals.
///
/// Vitest's `globals: true` (the default in many projects, including Hono's
/// `vitest.config.ts`) injects these names into every test file instead of
/// requiring an import. A test file that uses `describe`/`expect` without
/// importing them is therefore not a broken file: it is the same host module,
/// reached through the other half of its published surface.
#[must_use]
pub const fn vitest_builtin_names() -> &'static [&'static str] {
    VITEST_BUILTIN_NAMES
}

/// Return whether `name` is a supported Vitest public API builtin.
#[must_use]
pub fn is_vitest_builtin_name(name: &str) -> bool {
    VITEST_BUILTIN_NAMES.contains(&name)
}

/// Return whether `name` is one of the framework's test-case registrations
/// (`it`, `test`), whose callback the runner calls after the test file's
/// module body has finished, never while it runs.
#[must_use]
pub fn is_test_case_name(name: &str) -> bool {
    matches!(name, "it" | "test")
}

/// Return whether the runner calls the callback of the framework function
/// `name` once: a suite, a test case, and the hooks around a whole suite.
#[must_use]
pub fn runs_callback_once(name: &str) -> bool {
    is_test_case_name(name) || matches!(name, "describe" | "beforeAll" | "afterAll")
}

/// Return whether `name` is a supported type-test-only assertion API.
#[must_use]
pub fn is_type_test_builtin_name(name: &str) -> bool {
    TYPE_TEST_BUILTIN_NAMES.contains(&name)
}
