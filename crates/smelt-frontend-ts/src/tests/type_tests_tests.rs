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
            .push_str(&format!("function {name}(value: any): any {{ {body} }}\n"));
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
        let source = format!(
            "{}export function use(given: {of}): number {{ if ({asked}(given)) {{ return 1; }} return 2; }}\n",
            written.source
        );
        let mut ctx = HirCtx::new();
        lower_checked_ok(&source, &mut ctx)?;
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
        let found = type_tests::decide(&ctx.krate, body, condition);
        if found != part("answer")?.as_bool() {
            wrong.push(format!("{}: {found:?}\n{source}", part("name")?));
        }
    }
    ensure!(!cases.is_empty(), "the file has no case");
    ensure!(wrong.is_empty(), "{}", wrong.join("\n"));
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
