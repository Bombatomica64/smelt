//! Which `console` calls print their arguments without looking for a format.

use crate::format_compact;
use crate::testing::{fail, optimized};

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
        ("text = next(text);", "text = '%s';"),
        ("text += '.'", "text += '%'"),
        ("let state = 'idle'", "let state = '%'"),
    ] {
        assert!(plain.contains(from), "{from}");
        assert!(!is_printed(&plain.replace(from, to)), "{to}");
    }
}

#[test]
fn a_caught_value_is_any_text() {
    for thrown in ["throw text;", "raise(text);"] {
        assert!(!is_printed(&format!(
            "function raise(text: string): void {{ if (text !== '') throw text; }}
export function f(text: string): void {{
  try {{ {thrown} }} catch (caught) {{ console.log(caught, 1); }}
}}
"
        )));
    }
}

#[test]
fn a_function_another_module_can_call_is_given_any_text() {
    let private = "function log(name: string): void { console.log(name, 1); }\nlog('a');\n";
    assert!(is_printed(private));
    assert!(!is_printed(&format!("export {private}")));
    // An argument left out is `undefined`.
    assert!(is_printed(
        "function log(name?: string): void { console.log(name, 1); }\nlog();\n"
    ));
    // As a value it is called with whatever its caller has.
    assert!(!is_printed(&format!(
        "{private}export function all(names: string[]): void {{ names.forEach(log); }}\n"
    )));
}

/// Code that is not followed calls the methods of an object it has. It gives them any
/// text, and changes none that they give.
#[test]
fn what_a_method_gives_is_its_own_wherever_it_is_called() {
    let program = |given: &str| {
        format!(
            "class Dog {{
  tag(): string {{ return 'dog'; }}
  same(name: string): string {{ return name; }}
}}
const dog = new Dog();
const erased: any = dog;
erased.same(erased.tag());
console.log({given}, 1);
"
        )
    };
    assert!(is_printed(&program("dog.tag()")));
    assert!(!is_printed(&program("dog.same('a')")));
}

/// A variable of type `unknown` holds what the program puts there, and an object that
/// is there may have any text as its own.
#[test]
fn a_value_of_unknown_type_is_followed() {
    let program = |given: &str| {
        format!(
            "function show(value: unknown): string {{ return String(value); }}
function same(value: unknown): unknown {{ return value; }}
const many: unknown[] = ['a', 1];
console.log(show(same({given})), show(many[0]));
"
        )
    };
    for plain in ["1", "'text'", "null", "many[1]"] {
        assert!(is_printed(&program(plain)), "{plain}");
    }
    for other in ["'100%'", "{ toString() { return '%d'; } }", "['%s']"] {
        assert!(!is_printed(&program(other)), "{other}");
    }
    let outside = "export function log(value: unknown): void { console.log(value, 1); }\n";
    assert!(!is_printed(outside));
}

/// A text of `plain.json`.
#[derive(serde::Deserialize)]
#[serde(rename_all = "lowercase")]
enum Shape {
    /// One written in the program.
    Text(String),
    /// One after the other.
    Both(Box<(Source, Source)>),
    /// Characters of it.
    Part(Box<Source>),
}

/// Where a definition of `plain.json` takes its text from; `None` is elsewhere.
type Source = Option<Named>;

/// A variable, or a text made of some.
#[derive(serde::Deserialize)]
#[serde(untagged)]
enum Named {
    /// The variable of this name.
    Variable(String),
    /// A text.
    Made(Shape),
}

/// A case of `plain.json`.
#[derive(serde::Deserialize)]
struct Case {
    /// Its name.
    name: String,
    /// The assignments of its program.
    definitions: Vec<(String, Source)>,
    /// The first argument of its call.
    asked: String,
    /// `printed` or `formatted`.
    answer: String,
}

/// The file `plain.json`.
#[derive(serde::Deserialize)]
struct Cases {
    /// Its cases.
    cases: Vec<Case>,
}

/// `source` in TypeScript.
fn written(source: &Source) -> String {
    match source {
        None => "given".to_owned(),
        Some(Named::Variable(name)) => name.clone(),
        Some(Named::Made(Shape::Text(text))) => format!("{text:?}"),
        Some(Named::Made(Shape::Both(both))) => {
            format!("({} + {})", written(&both.0), written(&both.1))
        }
        Some(Named::Made(Shape::Part(whole))) => format!("{}.slice(n)", written(whole)),
    }
}

/// The program of `case`. Its assignments run in any order: each is under a test of
/// its own in a loop.
fn program(case: &Case) -> String {
    let mut names: Vec<&str> = case.definitions.iter().map(|one| one.0.as_str()).collect();
    names.push(&case.asked);
    names.sort_unstable();
    names.dedup();
    let mut lines = vec![
        "export function f(given: string, n: number, order: number[]): void {".to_owned(),
        format!("  let {} = '';", names.join(" = '', ")),
        "  for (const next of order) {".to_owned(),
    ];
    for (index, (name, source)) in case.definitions.iter().enumerate() {
        let text = written(source);
        lines.push(format!("    if (next === {index}) {name} = {text};"));
    }
    lines.push(format!("  }}\n  console.log({}, n);\n}}\n", case.asked));
    lines.join("\n")
}

/// The shared cases of `proofs/cases/plain.json`, which `AnTT` runs on the model that
/// `proofs/src/Plain.antt` proves.
#[test]
fn the_calls_that_print_are_those_of_the_shared_cases() {
    let text = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../proofs/cases/plain.json"
    ));
    let file: Cases = serde_json::from_str(text).unwrap_or_else(|error| fail(error.to_string()));
    for case in &file.cases {
        let source = program(case);
        let answer = if is_printed(&source) {
            "printed"
        } else {
            "formatted"
        };
        assert_eq!(case.answer, answer, "{}:\n{source}", case.name);
    }
}
