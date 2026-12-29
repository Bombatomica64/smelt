//! Which variables of a program can be enums.

use smelt_frontend_ts::{FrontendOptions, HirCtx, to_hir_with_options};
use smelt_hir::FileId;
use smelt_ts_types::{SourceInput, analyze};

use super::LiteralVariants;
use crate::testing::fail;
use crate::{LocalId, LocalKind, Mir, lower_hir, opt};

/// What every program starts with.
const MODE: &str = "type Mode = 'fast' | 'slow';\n";

/// `source` after [`MODE`], lowered with the checker's facts and optimized.
fn program(source: &str) -> Mir {
    const PATH: &str = "src/main.ts";
    let source = format!("{MODE}{source}");
    let facts = analyze(vec![SourceInput::new(PATH, source.as_str())])
        .unwrap_or_else(|error| fail(error.to_string()));
    let mut ctx = HirCtx::new();
    let options = FrontendOptions {
        ts_facts: Some(&facts),
        ..FrontendOptions::default()
    };
    let lowered = to_hir_with_options(&source, FileId(0), PATH, &mut ctx, options);
    assert!(lowered.is_ok(), "HIR: {lowered:?}");
    let mut mir = lower_hir(&ctx.krate).unwrap_or_else(|errors| fail(format!("MIR: {errors:?}")));
    opt::optimize(&mut mir);
    mir
}

/// The enums of every variable named `name`, each its texts put together with a `|`,
/// or `string`.
fn answers(mir: &Mir, name: &str) -> Vec<String> {
    let variants = LiteralVariants::of(mir);
    let spelled = |texts: Option<&[String]>| {
        texts.map_or_else(|| "string".to_owned(), |texts| texts.join("|"))
    };
    let mut found = Vec::new();
    for body in mir.bodies() {
        for (local, index) in body.locals.iter().zip(0_u32..) {
            let (LocalKind::UserBinding(symbol)
            | LocalKind::Param {
                symbol: Some(symbol),
            }) = local.kind
            else {
                continue;
            };
            if mir.symbols.get(symbol) == Some(name) {
                found.push(spelled(variants.of_local(body.owner, LocalId(index))));
            }
        }
    }
    for function in &mir.functions {
        if mir.symbols.get(function.name) == Some(name) {
            found.push(spelled(variants.of_answer(function.id)));
        }
    }
    found
}

/// Asserts that every variable `name` of `source` has the enum `expected`.
fn check(source: &str, name: &str, expected: &str) {
    let found = answers(&program(source), name);
    assert!(!found.is_empty(), "no `{name}` in\n{source}");
    for answer in found {
        assert_eq!(answer, expected, "`{name}` in\n{source}");
    }
}

#[test]
fn texts_of_the_union_make_an_enum() {
    let source = "export function f(n: number): void {
  let mode: Mode = 'fast';
  if (n > 1) mode = 'slow';
  console.log(mode, n);
}
";
    check(source, "mode", "fast|slow");
    // The same with a value from elsewhere, at each way one can come in.
    for (from, to) in [
        ("'slow';", "String(n) as Mode;"),
        ("'slow';", "JSON.parse('\"other\"');"),
        ("'slow';", "('sl' + 'ow') as Mode;"),
        ("'slow';", "(n as unknown) as Mode;"),
    ] {
        assert!(source.contains(from), "{from}");
        check(&source.replace(from, to), "mode", "string");
    }
}

#[test]
fn a_variable_declared_a_string_stays_one() {
    check(
        "export function f(mode: Mode): void { let text: string = mode; if (mode === 'fast') text = 'other'; console.log(text); }\n",
        "text",
        "string",
    );
    check(
        "export function f(n: number): void { const text = n > 1 ? 'fast' : 'slow'; console.log(text, text); }\n",
        "text",
        "string",
    );
}

#[test]
fn a_caller_outside_the_program_gives_the_enum() {
    let source = "export function f(mode: Mode): Mode { return mode; }\n";
    check(source, "mode", "fast|slow");
    check(source, "f", "fast|slow");
    // A call in the program that hands on any text.
    let cast = format!("{source}export function g(text: string): void {{ f(text as Mode); }}\n");
    check(&cast, "mode", "string");
    check(&cast, "f", "string");
}

#[test]
fn a_function_called_as_a_value_is_given_any_text() {
    check(
        "function show(mode: Mode): void { console.log(mode, 1); }
export function all(modes: any[]): void { modes.forEach(show); }
",
        "mode",
        "string",
    );
}

#[test]
fn an_absent_value_stands_beside_the_enum() {
    check(
        "export function f(n: number): void {
  let mode: Mode | null = null;
  if (n > 1) mode = 'slow';
  console.log(mode, n);
}
",
        "mode",
        "fast|slow",
    );
}

#[test]
fn a_smaller_union_goes_into_a_larger_one() {
    let source = "type Any = 'fast' | 'slow' | 'off';
export function f(mode: Mode, n: number): void {
  let wide: Any = mode;
  if (n > 1) wide = 'off';
  console.log(wide, n);
}
";
    check(source, "mode", "fast|slow");
    check(source, "wide", "fast|off|slow");
}

/// Two aliases of one union are one enum, named by the first of them.
#[test]
fn a_union_is_named_by_an_alias() {
    let mir = program(
        "type Also = 'slow' | 'fast';
export function f(mode: Mode, also: Also): boolean { return mode === also; }
",
    );
    assert_eq!(answers(&mir, "mode"), answers(&mir, "also"));
    let texts = ["fast".to_owned(), "slow".to_owned()];
    assert_eq!(LiteralVariants::of(&mir).name(&texts), Some("Also"));
}

/// Any text may come in, and one that passed the tests is one of the union.
#[test]
fn a_tested_text_goes_into_the_enum() {
    let source = "export function f(given: string, n: number): void {
  let mode: Mode = 'fast';
  if (given === 'fast' || given === 'slow') mode = given;
  console.log(mode, n);
}
";
    check(source, "mode", "fast|slow");
    check(source, "given", "string");
    let stored = "if (given === 'fast' || given === 'slow') mode = given;";
    for (step, expected) in [
        ("if (given !== 'slow') return; mode = given;", "fast|slow"),
        (
            "if (given !== 'fast' && given !== 'slow') throw new Error(given); mode = given;",
            "fast|slow",
        ),
        (
            "switch (given) { case 'fast': case 'slow': mode = given; }",
            "fast|slow",
        ),
        // A text the union does not have.
        (
            "if (given === 'fast' || given === 'other') mode = given as Mode;",
            "string",
        ),
        // Written after the test.
        (
            "if (given === 'slow') { given = String(n); mode = given as Mode; }",
            "string",
        ),
        // One way to the store has no test.
        (
            "if (given === 'slow' || n > 1) mode = given as Mode;",
            "string",
        ),
        (
            "if (given === 'slow') console.log(n); mode = given as Mode;",
            "string",
        ),
        (
            "switch (given) { case 'fast': console.log(n); default: mode = given as Mode; }",
            "string",
        ),
        // A closure writes it between the test and the store.
        (
            "const other = (): void => { given = String(n); }; if (given === 'slow') { other(); mode = given; }",
            "string",
        ),
    ] {
        check(&source.replace(stored, step), "mode", expected);
    }
}

/// `const` without a type, of a value a test narrowed.
#[test]
fn a_tested_variable_hands_on_its_union() {
    check(
        "export function g(mode: Mode): void { let kept = mode; if (mode === 'fast') kept = mode; console.log(kept, 1); }
",
        "kept",
        "fast|slow",
    );
}

/// A generic function that makes a value of its parameter's type by a cast.
#[test]
fn a_generic_body_can_bring_another_text() {
    let source =
        "function pick<T>(value: unknown, or: T): T { return value === 1 ? or : value as T; }
export function f(mode: Mode, given: unknown): void {
  const mine: Mode = pick(given, mode);
  console.log(mine, 1);
}
";
    check(source, "mine", "string");
}

/// A captured variable is one variable: a closure that stores any text there makes it a
/// string on both sides.
#[test]
fn a_captured_variable_has_one_type() {
    let source = "export function f(n: number): void {
  let mode: Mode = 'fast';
  const change = (): void => { mode = 'slow'; };
  change();
  console.log(mode, n);
}
";
    check(source, "mode", "fast|slow");
    let cast = source.replace("mode = 'slow'", "mode = String(n) as Mode");
    check(&cast, "mode", "string");
}

/// A value of texts written in the program, stored in a variable of a union.
#[test]
fn written_texts_have_the_union_they_go_to() {
    let source = "export function f(n: number): void {
  const picked = n > 1 ? 'fast' : 'slow';
  let mode: Mode = picked;
  if (n > 2) mode = 'fast';
  console.log(picked, mode);
}
";
    check(source, "picked", "fast|slow");
    // The other way round, its texts are given to a string.
    check(
        &source.replace("mode: Mode", "mode: string"),
        "picked",
        "string",
    );
}

/// `a ?? b` is one of its two values.
#[test]
fn a_fallback_goes_into_the_enum() {
    let source = "export function f(given: Mode | undefined, text: string): void {
  let mode: Mode = given ?? 'slow';
  if (text === 'x') mode = 'fast';
  console.log(mode, text);
}
";
    check(source, "mode", "fast|slow");
    check(&source.replace("'slow'", "text as Mode"), "mode", "string");
}
