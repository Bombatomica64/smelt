//! How a module is asked for.

/// What asks for a module. A package may have a file for each
/// (`"exports": { "import": .., "require": .. }`), so which file a specifier
/// names depends on it as it does on the file it is written in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[expect(
    clippy::exhaustive_enums,
    reason = "JavaScript has these two ways; each place that resolves says what it does for both"
)]
pub enum AskedBy {
    /// An `import` or `export .. from`, or `import(..)`.
    Import,
    /// `require(..)`, as a call or in an `import x = require(..)`.
    Require,
}
