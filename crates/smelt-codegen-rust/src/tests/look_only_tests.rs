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
    ("string", "v.repeat(2)"),
    ("string", "v.padStart(5, '0')"),
    ("string", "v.padEnd(5)"),
    ("string", "v.charAt(0)"),
    ("string", "v[0]"),
    ("string", "v.at(-1)"),
    ("string", "v.charCodeAt(0)"),
    ("string", "v.codePointAt(0)"),
    ("string", "v.indexOf('a')"),
    ("string", "v.indexOf('a', 1)"),
    ("string", "v.lastIndexOf('a')"),
    ("string", "v.includes('a', 1)"),
    ("string", "v.localeCompare('a')"),
    ("string", "v.normalize('NFC')"),
    ("string", "v.replaceAll('a', 'b')"),
    ("string", "v.replace(/a/g, 'b')"),
    ("string", "v.replace(/a/g, (found) => found + '!')"),
    ("string", "v.split(/a/)"),
    ("string", "v.match(/a/)"),
    ("string", "/a/.test(v)"),
    ("string", "/a/.exec(v)"),
    ("string", "v.substr(1, 2)"),
    ("string", "v.length"),
    ("string", "`<${v}>`"),
    ("string", "Number(v)"),
    ("string", "parseInt(v, 10)"),
    ("string", "parseFloat(v)"),
    ("string", "JSON.stringify(v)"),
    ("string", "JSON.parse(v)"),
    ("string", "decodeURI(v)"),
    ("string", "TABLE[v]"),
    ("string", "v in TABLE"),
    ("'one' | 'two'", "FIXED[v]"),
    ("unknown[]", "v.join('-')"),
    ("number[]", "v.join('-')"),
    ("string[]", "v.join('-')"),
    ("string[]", "v.slice(1)"),
    ("string[]", "v.concat(['b'])"),
    ("string[]", "[...v, 'b']"),
    ("string[]", "v.includes('a')"),
    ("string[]", "v.indexOf('a')"),
    ("string[]", "v.length"),
    ("string[]", "v.map((item) => item.length)"),
    ("string[]", "v.filter((item) => item !== '')"),
    ("string[]", "v.some((item) => item !== '')"),
    ("string[]", "v.find((item) => item !== '')"),
    ("string[][]", "v.flat()"),
    ("number[]", "Math.max(...v)"),
    ("number[]", "v.toSorted((a, b) => a - b)"),
    ("number[]", "v.toReversed()"),
    ("Map<string, number>", "v.get('a')"),
    ("Map<string, number>", "v.has('a')"),
    ("Map<string, number>", "v.size"),
    ("Map<string, number>", "[...v.keys()]"),
    ("Map<string, number>", "[...v.values()]"),
    ("Map<string, number>", "[...v]"),
    ("Set<string>", "v.has('a')"),
    ("Set<string>", "[...v]"),
    ("Set<string>", "v.size"),
    ("Set<string>", "new Set(v)"),
    ("Date", "v.getTime()"),
    ("Date", "v.toISOString()"),
    ("RegExp", "v.source"),
    ("RegExp", "v.test('a')"),
    ("Record<string, number>", "Object.values(v)"),
    ("Record<string, number>", "v['a']"),
    ("Record<string, number>", "'a' in v"),
    ("Record<string, number>", "Object.hasOwn(v, 'a')"),
    ("Record<string, number>", "({ ...v, b: 1 })"),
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
    ("unknown", "typeof v"),
    ("unknown", "Array.isArray(v)"),
    ("unknown", "JSON.stringify(v)"),
    ("unknown", "(v as any).a"),
    ("unknown", "(v as any)[0]"),
    ("unknown", "(v as any).match(/a/)"),
    ("unknown", "Object.is(v, 1)"),
    ("unknown", "v === 1"),
    ("string | number[]", "v.length"),
    ("string | undefined", "v === 'a'"),
    ("string | undefined", "v === undefined"),
    ("string | undefined", "!v"),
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
                "const TABLE: Record<string, number> = {{ a: 1 }};
const FIXED = {{ one: 1, two: 2 }};
export function look(v: {ty}): number {{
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
