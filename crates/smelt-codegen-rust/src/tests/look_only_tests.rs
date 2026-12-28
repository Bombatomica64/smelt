//! An operation that only looks at its operand reads it where it is: no copy is
//! made to be dropped right after. The answers are observed by the
//! `values_looked_at_last` node-parity fixture.

use super::{emitted_function_body, source_for};

/// Each value's type and an operation that only looks at the value `v`.
const LOOKS: &[(&str, &str)] = &[
    ("string", "v.toUpperCase()"),
    ("string", "v.toLowerCase()"),
    ("string", "v.trim()"),
    ("string", "v.trimStart()"),
    ("string", "v.trimEnd()"),
    ("string", "v.startsWith('a')"),
    ("string", "v.endsWith('a')"),
    ("string", "v.includes('a')"),
    ("string", "v.split(':')"),
    ("string", "[...v]"),
    ("string", "v.isWellFormed()"),
    ("string", "v.slice(1)"),
    ("string", "v.substring(1, 3)"),
    ("string", "v.search(/a/)"),
    ("string", "v.replace('a', 'b')"),
    ("string", "encodeURIComponent(v)"),
    ("string", "'<' + v"),
    ("string", "v < 'b'"),
    ("string", "v === 'b'"),
    ("string", "!v"),
    ("unknown[]", "v.join('-')"),
    ("unknown[]", "v.flat(2)"),
    ("string[]", "new Set(v)"),
    ("number[]", "v.reduce((sum, item) => sum + item, 0)"),
    ("Record<string, unknown>", "Object.keys(v)"),
    ("Record<string, unknown>", "Object.entries(v)"),
    ("unknown", "v instanceof Date"),
    ("unknown", "v instanceof Error"),
    ("unknown", "v instanceof Promise"),
    ("unknown", "!v"),
    ("unknown", "v === undefined"),
    ("unknown", "v == null"),
    ("unknown", "Number.isNaN(v)"),
    ("string | number[]", "typeof v === 'string'"),
];

/// Read twice, the first look is not the last: it would copy if the operation
/// asked for a value of its own.
#[test]
fn an_operation_that_only_looks_copies_nothing() {
    let copying: Vec<String> = LOOKS
        .iter()
        .filter_map(|(ty, look)| {
            let source = source_for(&format!(
                "export function look(v: {ty}): number {{
  const one = {look};
  const other = {look};
  return one === other ? 1 : 2;
}}"
            ));
            let body = emitted_function_body(&source, "fn look(");
            (body.contains("v.clone()") || body.contains("(*v).clone()"))
                .then(|| format!("{ty}: {look}\n{body}"))
        })
        .collect();
    assert!(copying.is_empty(), "{}", copying.join("\n\n"));
}
