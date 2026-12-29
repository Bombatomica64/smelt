//! JSON data a TypeScript module imports (`import pkg from "./package.json"`).
//!
//! Such a file is a module that says `export =` of its value, which is what
//! TypeScript (`resolveJsonModule`), Node and `require` take it for. JSON is all
//! but an expression of TypeScript, so the module's text is that statement and
//! the rest of the compiler reads it as any other source. Two things an object
//! means otherwise, and are written as TypeScript has them: a key that comes
//! twice has its last value, where the first one stands, and `__proto__` is a
//! property like the others.

use std::path::Path;

use indexmap::IndexMap;
use serde_json::value::RawValue;

/// Whether the file at `path` holds JSON.
pub(crate) fn is_json(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
}

/// The module that a JSON file with the text `json` is. Text that is no JSON
/// stays as it is, for the type checker to say what is wrong with it.
pub(crate) fn module_text(json: &str) -> String {
    let written = json.trim_start_matches('\u{feff}').trim();
    let value = expression(written).unwrap_or_else(|_| written.to_owned());
    format!("export = {value};\n")
}

/// The JSON value `json` as an expression of TypeScript.
fn expression(json: &str) -> serde_json::Result<String> {
    if json.starts_with('[') {
        let elements: Vec<&RawValue> = serde_json::from_str(json)?;
        let written = elements
            .into_iter()
            .map(|element| expression(element.get()))
            .collect::<serde_json::Result<Vec<_>>>()?;
        return Ok(format!("[{}]", written.join(", ")));
    }
    if json.starts_with('{') {
        // A key inserted again keeps its place and takes the new value.
        let properties: IndexMap<String, &RawValue> = serde_json::from_str(json)?;
        let written = properties
            .into_iter()
            .map(|(key, value)| {
                let name = serde_json::to_string(&key)?;
                let meant = expression(value.get())?;
                Ok(if key == "__proto__" {
                    format!("[{name}]: {meant}")
                } else {
                    format!("{name}: {meant}")
                })
            })
            .collect::<serde_json::Result<Vec<_>>>()?;
        return Ok(format!("{{{}}}", written.join(", ")));
    }
    let _: &RawValue = serde_json::from_str(json)?;
    Ok(json.to_owned())
}

#[cfg(test)]
mod tests {
    use super::module_text;

    #[test]
    fn a_json_module_means_what_the_json_does() {
        let text = |json: &str| module_text(json);
        assert_eq!(
            text(
                "\u{feff}{ \"a\": 1.50, \"b\": [1e400, { \"a\": null, \"a\": \"\\n\" }], \"a\": 2 }\n"
            ),
            "export = {\"a\": 2, \"b\": [1e400, {\"a\": \"\\n\"}]};\n"
        );
        assert_eq!(
            text("{\"__proto__\": {\"x\": true}}"),
            "export = {[\"__proto__\"]: {\"x\": true}};\n"
        );
        assert_eq!(text("{ \"a\": }"), "export = { \"a\": };\n");
    }
}
