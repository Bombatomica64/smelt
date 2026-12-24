//! The cases of `proofs/cases/int32.json`, asked of [`Int32Prover`].
//!
//! `AnTT` runs the same file on the model of the prover that it proves sound
//! (`docs/antt-proofs.md`), so a rule that changes here and not there, or the
//! other way round, fails one of the two.

use std::collections::HashMap;

use serde_json::Value;
use smelt_hir::{
    BinOp, Body, Expr, ExprId, ExprKind, FileId, IntWidth, Literal, LocalId, NumericExtremaOp,
    PrimitiveCastOp, Span, Type, TypeId, TypeInterner, UnaryOp,
};

use super::{INT32_MAX, INT32_MIN, Int32Prover, counter_range};

/// The range of a proven whole number.
type Range = (i128, i128);

/// The body of one case, built operand by operand.
struct Case {
    /// The expressions so far.
    body: Body,
    /// The types they have.
    types: TypeInterner,
    /// `number`.
    float: TypeId,
    /// `int32`.
    int32: TypeId,
    /// The int32 locals a test names.
    names: HashMap<String, LocalId>,
    /// What is known of the locals that stand for the other operands.
    known: HashMap<LocalId, Range>,
    /// How many locals there are.
    locals: u32,
}

/// `[lo, hi]`, or `None` for `null`.
fn range(value: &Value) -> Result<Option<Range>, String> {
    if value.is_null() {
        return Ok(None);
    }
    let ends: (i64, i64) =
        serde_json::from_value(value.clone()).map_err(|error| format!("{value}: {error}"))?;
    Ok(Some((ends.0.into(), ends.1.into())))
}

/// The text under `key`.
fn text<'a>(case: &'a Value, key: &str) -> Result<&'a str, String> {
    case.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("no text `{key}`"))
}

/// What is under `key`.
fn field<'a>(case: &'a Value, key: &str) -> Result<&'a Value, String> {
    case.get(key).ok_or_else(|| format!("no `{key}`"))
}

impl Case {
    /// A case with no expression yet.
    fn new() -> Self {
        let mut types = TypeInterner::default();
        let float = types.intern(Type::Float);
        let int32 = types.intern(Type::FixedInt(IntWidth::I32));
        Self {
            body: Body::new(None, Span::new(FileId(0), 0, 0)),
            types,
            float,
            int32,
            names: HashMap::new(),
            known: HashMap::new(),
            locals: 0,
        }
    }

    /// Adds an expression. The prover reads no type but that of a local.
    fn push(&mut self, kind: ExprKind, ty: TypeId) -> Result<ExprId, String> {
        let id = u32::try_from(self.body.exprs.len()).map_err(|error| error.to_string())?;
        self.body.exprs.push(Expr {
            kind,
            ty,
            span: Span::new(FileId(0), 0, 0),
        });
        Ok(ExprId(id))
    }

    /// A new local.
    const fn local(&mut self) -> LocalId {
        let local = LocalId(self.locals);
        self.locals = self.locals.saturating_add(1);
        local
    }

    /// The int32 local that a case calls `name`.
    fn named(&mut self, name: &str) -> LocalId {
        if let Some(local) = self.names.get(name) {
            return *local;
        }
        let local = self.local();
        self.names.insert(name.to_owned(), local);
        local
    }

    /// An operand: a local's name, an integer, a range, or `null` for a
    /// `number` of which nothing is known.
    fn operand(&mut self, value: &Value) -> Result<ExprId, String> {
        if let Some(name) = value.as_str() {
            let local = self.named(name);
            // A counter is a `number`.
            if self.known.contains_key(&local) {
                return self.push(ExprKind::Local(local), self.float);
            }
            let operand = self.push(ExprKind::Local(local), self.int32)?;
            let read = ExprKind::PrimitiveCast {
                op: PrimitiveCastOp::ToFloat,
                operand,
            };
            return self.push(read, self.float);
        }
        if value.is_i64() {
            let number = value.as_f64().ok_or("not a number")?;
            return self.push(ExprKind::Literal(Literal::Float(number)), self.float);
        }
        let local = self.local();
        if let Some(known) = range(value)? {
            self.known.insert(local, known);
        }
        self.push(ExprKind::Local(local), self.float)
    }

    /// A test: `[op, ...]`, `true`, `false` or `"opaque"`.
    fn test(&mut self, value: &Value) -> Result<ExprId, String> {
        if let Some(constant) = value.as_bool() {
            return self.push(ExprKind::Literal(Literal::Bool(constant)), self.float);
        }
        if value.as_str() == Some("opaque") {
            let local = self.local();
            return self.push(ExprKind::Local(local), self.float);
        }
        let parts = value.as_array().map_or(&[][..], Vec::as_slice);
        let kind = match parts {
            [Value::String(sign), operand] if sign == "!" => ExprKind::UnaryOp {
                op: UnaryOp::Not,
                operand: self.test(operand)?,
            },
            [Value::String(sign), cond, then_expr, else_expr] if sign == "?" => {
                ExprKind::Conditional {
                    cond: self.test(cond)?,
                    then_expr: self.test(then_expr)?,
                    else_expr: self.test(else_expr)?,
                }
            }
            [Value::String(sign), lhs, rhs] if sign == "&&" || sign == "||" => ExprKind::BinOp {
                op: if sign == "&&" { BinOp::And } else { BinOp::Or },
                lhs: self.test(lhs)?,
                rhs: self.test(rhs)?,
            },
            [Value::String(sign), lhs, rhs] => ExprKind::BinOp {
                op: match sign.as_str() {
                    "<" => BinOp::Lt,
                    "<=" => BinOp::Lte,
                    ">" => BinOp::Gt,
                    ">=" => BinOp::Gte,
                    "==" => BinOp::JsStrictEq,
                    "!=" => BinOp::JsStrictNotEq,
                    _ => return Err(format!("unknown comparison `{sign}`")),
                },
                lhs: self.operand(lhs)?,
                rhs: self.operand(rhs)?,
            },
            _ => return Err(format!("unknown test {value}")),
        };
        self.push(kind, self.float)
    }

    /// The prover, on the expressions so far.
    const fn prover(&self) -> Int32Prover<'_> {
        Int32Prover {
            body: &self.body,
            types: &self.types,
            refined: &self.known,
        }
    }

    /// The range the prover gives the operation of `case`, and the one it states.
    fn operation(&mut self, case: &Value) -> Result<(Option<Range>, Option<Range>), String> {
        let left = self.operand(field(case, "left")?)?;
        let binary = |op, rhs| ExprKind::BinOp { op, lhs: left, rhs };
        let kind = match text(case, "op")? {
            "neg" => ExprKind::UnaryOp {
                op: UnaryOp::Neg,
                operand: left,
            },
            "join" => ExprKind::Conditional {
                cond: left,
                then_expr: left,
                else_expr: self.operand(field(case, "right")?)?,
            },
            sign @ ("larger" | "smaller") => ExprKind::NumericExtrema {
                op: if sign == "larger" {
                    NumericExtremaOp::Max
                } else {
                    NumericExtremaOp::Min
                },
                args: vec![left, self.operand(field(case, "right")?)?],
                spread: None,
            },
            "add" => binary(BinOp::Add, self.operand(field(case, "right")?)?),
            "sub" => binary(BinOp::Sub, self.operand(field(case, "right")?)?),
            "mul" => binary(BinOp::Mul, self.operand(field(case, "right")?)?),
            "rem" => binary(BinOp::Rem, self.operand(field(case, "right")?)?),
            "and" => binary(BinOp::BitAnd, self.operand(field(case, "right")?)?),
            "shr" => binary(BinOp::Shr, self.operand(field(case, "shift")?)?),
            "ushr" => binary(BinOp::UShr, self.operand(field(case, "shift")?)?),
            other => return Err(format!("unknown operation `{other}`")),
        };
        let whole = self.push(kind, self.float)?;
        Ok((
            self.prover().interval(whole).ok(),
            range(field(case, "result")?)?,
        ))
    }

    /// The range of a counter, and the one `case` states.
    fn counter(case: &Value) -> Result<(Option<Range>, Option<Range>), String> {
        let start = range(field(case, "left")?)?.ok_or("no range to start in")?;
        let moves = |way: &str| {
            field(case, way)?
                .as_bool()
                .ok_or_else(|| "not true or false".to_owned())
        };
        let found = counter_range(start, moves("up")?, moves("down")?);
        Ok((Some(found), range(field(case, "result")?)?))
    }

    /// The range the test of `case` leaves a local, and the one it states.
    fn narrowing(&mut self, case: &Value) -> Result<(Option<Range>, Option<Range>), String> {
        for (name, ends) in case
            .get("before")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
        {
            let local = self.named(name);
            self.known.extend(range(ends)?.map(|ends| (local, ends)));
        }
        let test = self.test(field(case, "test")?)?;
        let local = self.named(text(case, "local")?);
        let taken = field(case, "taken")?.as_bool().ok_or("no `taken`")?;
        let mut refined = HashMap::new();
        self.prover().refine_from(test, taken, &mut refined);
        let found = refined
            .get(&local)
            .copied()
            .or_else(|| self.known.get(&local).copied())
            .unwrap_or((INT32_MIN, INT32_MAX));
        Ok((Some(found), range(field(case, "range")?)?))
    }
}

/// Every case of the file gets the answer it states.
#[test]
fn the_prover_answers_the_shared_cases() -> Result<(), String> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/",
        "../../proofs/cases/int32.json"
    );
    let source = std::fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))?;
    let file: Value = serde_json::from_str(&source).map_err(|error| error.to_string())?;
    let cases = field(&file, "cases")?.as_array().ok_or("no cases")?;
    let mut wrong = Vec::new();
    for case in cases {
        let mut asked = Case::new();
        let (found, stated) = if case.get("test").is_some() {
            asked.narrowing(case)?
        } else if text(case, "op")? == "counter" {
            Case::counter(case)?
        } else {
            asked.operation(case)?
        };
        if found != stated {
            let name = text(case, "name")?;
            wrong.push(format!("{name}: {found:?}, not {stated:?}"));
        }
    }
    if cases.is_empty() {
        return Err("the file has no case".to_owned());
    }
    if wrong.is_empty() {
        Ok(())
    } else {
        Err(wrong.join("\n"))
    }
}
