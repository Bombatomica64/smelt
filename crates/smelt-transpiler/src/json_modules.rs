//! JSON data a TypeScript module imports (`import pkg from "./package.json"`).
//!
//! Such a file is a module that says `export =` of its value, which is what
//! TypeScript (`resolveJsonModule`), Node and `require` take it for. JSON is an
//! expression of TypeScript, so the module's text is that statement and the rest
//! of the compiler reads it as any other source.

use std::path::Path;

/// Whether the file at `path` holds JSON.
pub(crate) fn is_json(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
}

/// The module that a JSON file with the text `json` is.
pub(crate) fn module_text(json: &str) -> String {
    format!("export = {};\n", json.trim_start_matches('\u{feff}').trim())
}
