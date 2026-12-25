//! Which `console` calls print their arguments without looking for a format.

use crate::format_compact;
use crate::opt::testing::{fail, optimized};

/// The call a program that is `source` makes of `console.log` with `text` first.
fn is_printed(source: &str) -> bool {
    let dump = format_compact(&optimized(source));
    match (
        dump.contains("@console_log("),
        dump.contains("@console_log_format("),
    ) {
        (printed, false) => printed,
        (false, true) => false,
        (true, true) => fail(format!("both kinds of call:\n{dump}")),
    }
}

/// Asserts what is known of the text `expression`, in a function of `given: string`,
/// `n: number` and `day: Date` that another module can call.
fn check(expression: &str, printed: bool) {
    let source = format!(
        "export function f(given: string, n: number, day: Date): void {{\n  const text = {expression};\n  console.log(text, n);\n}}\n"
    );
    assert_eq!(is_printed(&source), printed, "{expression}");
}

#[test]
fn a_text_made_of_plain_ones_is_plain() {
    for expression in [
        "`${n}: ${n > 1}`",
        "'a' + n",
        "n.toString(16)",
        "n.toFixed(2)",
        "typeof given",
        "day.toISOString()",
        "crypto.randomUUID()",
        "btoa(given)",
        "`<${n}>`.toUpperCase().slice(1, 3)",
        "'ab'.padStart(n, '-').repeat(2).trim()",
        "['a', String(n)].join('-')",
        "'a-b'.split('-').join('+')",
        "n > 1 ? 'many' : 'one'",
        "'a b'.replace(given, '_')",
        "'e\\u0301'.normalize('NFC')",
    ] {
        check(expression, true);
    }
}

#[test]
fn a_text_from_elsewhere_or_with_a_percent_sign_is_not() {
    for expression in [
        "given",
        "`${given}: `",
        "'a' + given",
        "'10' + '%'",
        "given.toUpperCase()",
        "'a'.padEnd(n, '%')",
        "'a b'.replace('a', given)",
        "['a', given].join('-')",
        "['a', 'b'].join('%')",
        "n > 1 ? 'many' : given",
        "atob('JQ==')",
        "encodeURIComponent('a b')",
        // A fullwidth percent sign becomes `%`.
        "'\\uff05s'.normalize('NFKC')",
    ] {
        check(expression, false);
    }
}

#[test]
fn a_text_follows_the_variables_it_goes_through() {
    let plain = "let state = 'idle';
function next(name: string): string { return `${name}!`; }
export function f(n: number): void {
  state = n > 1 ? 'busy' : state;
  let text = next(state);
  const more = () => { text = next(text); };
  more();
  for (let i = 0; i < n; i++) { text += '.'; }
  console.log(text, n);
}
";
    assert!(is_printed(plain));
    // One value from elsewhere, at each place it can come in.
    for (from, to) in [
        ("'busy'", "'100%'"),
        ("`${name}!`", "`${name}%`"),
        ("text = next(text);", "text = next('%s');"),
        ("text += '.'", "text += '%'"),
        ("let state = 'idle'", "export let state = 'id%le'"),
    ] {
        assert!(plain.contains(from), "{from}");
        assert!(!is_printed(&plain.replace(from, to)), "{to}");
    }
}

#[test]
fn a_function_another_module_can_call_is_given_any_text() {
    let private = "function log(name: string): void { console.log(name, 1); }\nlog('a');\n";
    assert!(is_printed(private));
    assert!(!is_printed(&format!("export {private}")));
    // As a value it is called with whatever its caller has.
    assert!(!is_printed(&format!(
        "{private}export function all(names: string[]): void {{ names.forEach(log); }}\n"
    )));
}
