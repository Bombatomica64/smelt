//! Tests whose answer the type of the value gives (`smelt_hir::type_tests`),
//! and the bodies at a binding they decide (`lowering/decls/overload_bodies.rs`).

use super::*;
use serde_json::Value;
use smelt_hir::{Stmt, type_tests};

/// The functions a case is written as: the predicate and what it calls.
#[derive(Default)]
struct Written {
    /// Their source, innermost first.
    source: String,
    /// How many there are.
    count: usize,
}

impl Written {
    /// `test` as an expression over `value`.
    fn expression(&mut self, test: &Value) -> Result<String, String> {
        if let Some(literal) = test.as_bool() {
            return Ok(literal.to_string());
        }
        if test == "it" {
            return Ok("value".to_owned());
        }
        let (kind, inner) = test
            .as_object()
            .and_then(|test| test.iter().next())
            .ok_or_else(|| format!("no test: {test}"))?;
        let part = |index: usize| inner.get(index).ok_or_else(|| format!("no part: {inner}"));
        Ok(match kind.as_str() {
            "member" => {
                let name = part(1)?.as_str().ok_or("a member has a name")?;
                format!("{}.{name}", self.expression(part(0)?)?)
            }
            "not" => format!("!({})", self.expression(inner)?),
            "kind" => format!("(typeof {} === 'function')", self.expression(inner)?),
            "and" | "or" => {
                let operator = if kind == "and" { "&&" } else { "||" };
                let (first, second) = (self.expression(part(0)?)?, self.expression(part(1)?)?);
                format!("({first} {operator} {second})")
            }
            "within" => {
                let given = self.expression(part(0)?)?;
                format!("{}({given})", self.function(part(1)?)?)
            }
            other => return Err(format!("unknown test `{other}`")),
        })
    }

    /// `test` as the statements of a body.
    fn body(&mut self, test: &Value) -> Result<String, String> {
        let Some(ways) = test.get("choose").and_then(Value::as_array) else {
            return Ok(format!("return {};", self.expression(test)?));
        };
        let [condition, taken, other] = ways.as_slice() else {
            return Err(format!("a choice has three parts: {test}"));
        };
        let condition = self.expression(condition)?;
        let (taken, other) = (self.body(taken)?, self.body(other)?);
        Ok(format!("if ({condition}) {{ {taken} }} {other}"))
    }

    /// The name of a function that answers `test`.
    fn function(&mut self, test: &Value) -> Result<String, String> {
        let body = self.body(test)?;
        let name = format!("asked{}", self.count);
        self.count += 1;
        self.source
            .extend(["function ", &name, "(value: any): any { ", &body, " }\n"]);
        Ok(name)
    }
}

/// The type a case names, in TypeScript.
fn spelled(of: &str) -> Result<&'static str, String> {
    Ok(match of {
        "number" => "number",
        "string" => "string",
        "boolean" => "boolean",
        "function" => "() => number",
        "promise" => "Promise<number>",
        "list" => "number[]",
        "object" => "{ id: number }",
        "undefined" => "undefined",
        other => return Err(format!("unknown type `{other}`")),
    })
}

/// What a definition of a case takes its value from, in TypeScript: the argument
/// `given`, an element of `items`, or another variable.
fn taken_from(source: &Value) -> Result<String, String> {
    if let Some(ways) = source.get("either").and_then(Value::as_array) {
        let [first, second] = ways.as_slice() else {
            return Err(format!("there are two ways: {source}"));
        };
        return Ok(format!(
            "(at > 0 ? {} : {})",
            taken_from(first)?,
            taken_from(second)?
        ));
    }
    Ok(match source.as_str().ok_or("a source is a name")? {
        "given" => "given".to_owned(),
        // What a function of the program answers may be anything that is missing or not.
        "read" => "answered(items, at)".to_owned(),
        "part" => "items[at]".to_owned(),
        name => format!("{name}Held"),
    })
}

/// The statements that define the variables of a case, and the name of the one
/// that is tested: the argument, unless the case defines it.
fn defined(case: &Value, of: &str) -> Result<(String, &'static str), String> {
    let Some(definitions) = case.get("definitions").and_then(Value::as_array) else {
        return Ok((String::new(), "given"));
    };
    let mut names = Vec::new();
    let mut statements = String::new();
    for definition in definitions {
        let name = definition.get(0).and_then(Value::as_str).ok_or("a name")?;
        let value = taken_from(definition.get(1).ok_or("a source")?)?;
        if names.contains(&name) {
            statements.extend([name, "Held = ", &value, ";\n"]);
        } else {
            names.push(name);
            statements.extend(["let ", name, "Held: ", of, " = ", &value, ";\n"]);
        }
    }
    Ok((statements, "itHeld"))
}

/// The cases of `proofs/cases/type_tests.json`, which `AnTT` runs on the model
/// that `proofs/src/TypeTests.antt` proves.
#[test]
fn the_tests_decided_are_those_of_the_shared_cases() -> Result<(), String> {
    let text = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../proofs/cases/type_tests.json"
    ));
    let file: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    let cases = file
        .get("cases")
        .and_then(Value::as_array)
        .ok_or("no cases")?;
    let mut wrong = Vec::new();
    for case in cases {
        let part = |name: &str| case.get(name).ok_or_else(|| format!("no `{name}`: {case}"));
        let mut written = Written::default();
        let asked = written.function(part("test")?)?;
        let of = spelled(part("of")?.as_str().ok_or("a type has a name")?)?;
        let (statements, tested) = defined(case, of)?;
        let source = format!(
            "function answered<E>(of: E[], at: number): E {{ return of[at]; }}\n{}export function use(given: {of}, items: ({of})[], at: number): number {{\n{statements}if ({asked}({tested})) {{ return 1; }} return 2; }}\n",
            written.source
        );
        let found = decided_in_use(&source)?;
        if found != part("answer")?.as_bool() {
            wrong.push(format!("{}: {found:?}\n{source}", part("name")?));
        }
    }
    ensure!(!cases.is_empty(), "the file has no case");
    ensure!(wrong.is_empty(), "{}", wrong.join("\n"));
    Ok(())
}

/// The answer of the first `if` of the function `use` of `source`.
fn decided_in_use(source: &str) -> Result<Option<bool>, String> {
    let mut ctx = HirCtx::new();
    lower_checked_ok(source, &mut ctx)?;
    let body = function_named(&ctx, "use")
        .and_then(|function| ctx.krate.bodies.get(function.body?.0 as usize))
        .ok_or("`use` has a body")?;
    let condition = body
        .stmts
        .iter()
        .find_map(|stmt| match stmt {
            Stmt::If { cond, .. } => Some(*cond),
            _ => None,
        })
        .ok_or("`use` has an `if`")?;
    Ok(type_tests::decide(&ctx.krate, body, condition))
}

/// What a loop visits, and what a function of the program answers, may be missing,
/// whatever its type says: one was put in the list, or read by the function. What a
/// function given as a parameter answers is of its type.
///
/// Planted defect: a visited item, or an answer, taken for one of its type
/// decides the test.
#[test]
fn an_item_and_an_answer_are_not_decided() -> Result<(), String> {
    for (statements, answer) in [
        (
            "for (const kept of items) { if (there(kept)) { return 1; } }",
            None,
        ),
        (
            "const kept = make(); if (there(kept)) { return 1; }",
            Some(true),
        ),
        ("const kept = made(); if (there(kept)) { return 1; }", None),
        (
            "make = made; const kept = make(); if (there(kept)) { return 1; }",
            None,
        ),
        (
            "const load = () => { given = made(); }; load(); if (there(given)) { return 1; }",
            None,
        ),
        (
            "const kept = given; if (there(kept)) { return 1; }",
            Some(true),
        ),
    ] {
        let source = format!(
            "const there = (value: any): boolean => !!value;\n\
             function made(): number[] {{ return ([] as number[][])[0]; }}\n\
             export function use(given: number[], items: number[][], make: () => number[]): number {{\n\
             {statements} return 2; }}\nconsole.log(made);\n"
        );
        let found = decided_in_use(&source)?;
        ensure!(found == answer, "{found:?} for\n{source}");
    }
    Ok(())
}

/// A closure calls a function its maker was given as the maker would, and one
/// its maker wrote, or may replace, as any other of the program.
///
/// Planted defect: any captured function taken for a given one decides the test
/// of an element the local function reads.
#[test]
fn a_captured_parameter_answers_as_a_parameter() -> Result<(), String> {
    for (before, answer) in [
        ("", Some(true)),
        ("make = () => items[9];", None),
        ("const make = () => items[9];", None),
    ] {
        let param = if before.starts_with("const") {
            "other"
        } else {
            "make"
        };
        let source = format!(
            "const there = (value: any): boolean => !!value;\n\
             export function use(items: number[][], {param}: () => number[]): () => number {{\n\
             {before}\nreturn () => {{ const kept = make(); if (there(kept)) {{ return 1; }} return 2; }}; }}\n"
        );
        let mut ctx = HirCtx::new();
        lower_checked_ok(&source, &mut ctx)?;
        let (body, condition) = ctx
            .krate
            .bodies
            .iter()
            .find_map(|body| {
                body.stmts.iter().find_map(|stmt| match stmt {
                    Stmt::If { cond, .. } => Some((body, *cond)),
                    _ => None,
                })
            })
            .ok_or("the closure has an `if`")?;
        let found = type_tests::decide(&ctx.krate, body, condition);
        ensure!(found == answer, "{found:?} for\n{source}");
    }
    Ok(())
}

/// A constant that holds a test answers as the test does, and so does the test of an item
/// a loop visits where a missing one answers alike. A variable that is assigned again, and
/// a list whose items may be functions, are not decided.
///
/// Planted defect: the first value of a variable taken for all its values decides the third
/// case, and an item taken for a text the last.
#[test]
fn a_test_held_by_a_constant_is_decided() -> Result<(), String> {
    for (statements, answer) in [
        (
            "const key = keys[at]; const isCall = typeof key === 'function'; if (isCall) { return 1; }",
            Some(false),
        ),
        (
            "const key = keys[at]; const isCall = typeof key === 'function'; const isName = !isCall; if (isName) { return 1; }",
            Some(true),
        ),
        (
            "const key = keys[at]; let isCall = typeof key === 'function'; isCall = at > 0; if (isCall) { return 1; }",
            None,
        ),
        (
            "for (const key of keys) { if (typeof key === 'function') { return 1; } }",
            Some(false),
        ),
        ("const key = keys[at]; if (key) { return 1; }", None),
        (
            "const key = either[at]; const isCall = typeof key === 'function'; if (isCall) { return 1; }",
            None,
        ),
    ] {
        let source = format!(
            "export function use(keys: string[], either: (string | (() => number))[], at: number): number {{\n\
             {statements} return 2; }}\n"
        );
        let found = decided_in_use(&source)?;
        ensure!(found == answer, "{found:?} for\n{source}");
    }
    Ok(())
}

/// What a closure assigns is no definition the body shows.
#[test]
fn a_variable_a_closure_assigns_is_not_decided() -> Result<(), String> {
    for (assigned, answer) in [("kept = items[at];", None), ("return given;", Some(true))] {
        let source = format!(
            "export function use(given: number[], items: number[][], at: number): number {{\n\
             let kept: number[] = given;\nconst load = () => {{ {assigned} }};\nload();\n\
             if (kept) {{ return 1; }} return 2; }}\n"
        );
        let found = decided_in_use(&source)?;
        ensure!(found == answer, "{found:?} for\n{source}");
    }
    Ok(())
}

/// The function item named `name`.
fn function_named<'a>(ctx: &'a HirCtx, name: &str) -> Option<&'a Function> {
    ctx.krate.items.iter().find_map(|item| match item {
        Item::Function(function) if ctx.krate.symbols.get(function.name) == Some(name) => {
            Some(function)
        }
        _ => None,
    })
}

/// `attempt`, whose return is a type only at a binding of `R`, called with
/// `argument`.
fn attempt_called_with(argument: &str) -> Result<HirCtx, String> {
    let source = format!(
        r"
interface Parcel {{ id: number }}
const isLater = (value: any): value is Promise<any> => {{
  if (!value) return false;
  return typeof value.then === 'function';
}};
function attempt<R>(work: () => R): R extends Promise<any> ? Promise<[undefined, Awaited<R>]> : [undefined, R] {{
  const made = work();
  if (isLater(made)) {{
    return made.then((value) => [undefined, value]) as R extends Promise<any> ? Promise<[undefined, Awaited<R>]> : [undefined, R];
  }}
  return [undefined, made] as R extends Promise<any> ? Promise<[undefined, Awaited<R>]> : [undefined, R];
}}
export const answer = attempt({argument});
"
    );
    let mut ctx = HirCtx::new();
    lower_checked_ok(&source, &mut ctx)?;
    Ok(ctx)
}

#[test]
fn a_conditional_return_is_a_type_in_the_body_at_a_binding() -> Result<(), String> {
    let ctx = attempt_called_with("() => 3")?;
    let bound = function_named(&ctx, "attempt_at_0").ok_or("`attempt` has a body at `number`")?;
    let Some(Type::Tuple(items)) = ctx.krate.types.get(bound.return_ty) else {
        return Err("it returns the pair".to_owned());
    };
    let last = items.last().and_then(|item| ctx.krate.types.get(*item));
    ensure!(
        last == Some(&Type::Float),
        "the pair holds a number: {last:?}"
    );
    Ok(())
}

/// A record may hold a `then` its type does not declare, so the test stays, and
/// with it the general body.
#[test]
fn a_record_that_may_be_a_promise_has_no_body_of_its_own() -> Result<(), String> {
    let ctx = attempt_called_with("(): Parcel => ({ id: 1 })")?;
    ensure!(
        function_named(&ctx, "attempt_at_0").is_none(),
        "the test of a record is not decided"
    );
    Ok(())
}
