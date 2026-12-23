//! [`super::zone`] on the cases it shares with its `AnTT` model
//! (`proofs/cases/zones.json`, format in `docs/antt-proofs.md`), and its
//! incremental closure against the full one.

#![expect(
    clippy::panic,
    clippy::panic_in_result_fn,
    reason = "a case file that does not follow its format is a failed test"
)]

use std::collections::HashMap;

use serde_json::Value;
use smelt_hir::BinOp;

use super::transfer::comparison_facts;
use super::zone::{Fact, Reached, Unreachable, Var, ZERO, Zone, fact};

/// The numbers of a case's variables.
struct Names(HashMap<String, Var>);

impl Names {
    /// Numbers every name of `case`; the operators and keys it also collects
    /// are variables nothing is known about.
    fn of(case: &Value) -> Self {
        fn collect(value: &Value, names: &mut HashMap<String, Var>) {
            match value {
                Value::String(name) => {
                    let next = names.len();
                    names.entry(name.clone()).or_insert(next);
                }
                Value::Array(items) => items.iter().for_each(|item| collect(item, names)),
                Value::Object(fields) => fields.values().for_each(|field| collect(field, names)),
                Value::Null | Value::Bool(_) | Value::Number(_) => {}
            }
        }
        let mut names = HashMap::from([("zero".to_owned(), ZERO)]);
        collect(case, &mut names);
        Self(names)
    }

    /// The number of the variable `value` names.
    fn var(&self, value: &Value) -> Var {
        value
            .as_str()
            .and_then(|name| self.0.get(name))
            .copied()
            .unwrap_or_else(|| panic!("not a variable: {value}"))
    }

    /// `[x, y, c]` as `x - y <= c`.
    fn fact(&self, value: &Value) -> Fact {
        fact(
            self.var(&value[0]),
            self.var(&value[1]),
            Some(integer(&value[2])),
        )
    }

    /// A guard's operand: a variable, an integer, or `[variable, offset]`.
    fn operand(&self, value: &Value) -> (Var, i64) {
        match value {
            Value::Array(_) => (self.var(&value[0]), integer(&value[1])),
            Value::Number(_) => (ZERO, integer(value)),
            Value::Null | Value::Bool(_) | Value::String(_) | Value::Object(_) => {
                (self.var(value), 0)
            }
        }
    }

    /// Runs one entry of `then`.
    fn step(&self, step: &Value, zone: &mut Zone) -> Reached {
        if let Some(assumed) = step.get("assume") {
            return zone.assume(self.fact(assumed));
        }
        if let Some(assigned) = step.get("assign") {
            let Fact { left, right, bound } = self.fact(assigned);
            return zone.assign(left, right, bound, bound.and_then(i64::checked_neg));
        }
        if let Some(forgotten) = step.get("forget") {
            zone.forget(self.var(forgotten));
            return Ok(());
        }
        let Some(guard) = step.get("guard") else {
            panic!("unknown step: {step}");
        };
        let op = match guard[1].as_str() {
            Some("<") => BinOp::Lt,
            Some("<=") => BinOp::Lte,
            Some(">") => BinOp::Gt,
            Some(">=") => BinOp::Gte,
            Some("==") => BinOp::JsStrictEq,
            Some("!=") => BinOp::JsStrictNotEq,
            other => panic!("unknown operator: {other:?}"),
        };
        let holds = guard[3] == Value::Bool(true);
        let tested = if holds { Some(op) } else { op.negated() }
            .unwrap_or_else(|| panic!("no negation of {op:?}"));
        comparison_facts(tested, self.operand(&guard[0]), self.operand(&guard[2]))
            .into_iter()
            .flatten()
            .try_for_each(|known| zone.assume(known))
    }

    /// The state after one path's `facts` and `then`.
    fn path(&self, path: &Value) -> Result<Zone, Unreachable> {
        let mut zone = Zone::anything(self.0.len());
        for known in items(&path["facts"]) {
            zone.assume(self.fact(known))?;
            assert_closed(&zone, path);
        }
        for step in path.get("then").map_or_else(Default::default, items) {
            self.step(step, &mut zone)?;
            assert_closed(&zone, path);
        }
        Ok(zone)
    }
}

/// The items of a JSON list.
fn items(value: &Value) -> &[Value] {
    value
        .as_array()
        .unwrap_or_else(|| panic!("not a list: {value}"))
}

/// A JSON integer.
fn integer(value: &Value) -> i64 {
    value
        .as_i64()
        .unwrap_or_else(|| panic!("not an `i64`: {value}"))
}

/// Every operation leaves a table that closing does not change.
#[track_caller]
fn assert_closed(zone: &Zone, context: &Value) {
    assert_eq!(zone.closed().as_ref(), Some(zone), "not closed: {context}");
}

#[test]
fn zones_answer_the_shared_cases() {
    // Tests run in the package folder.
    let path = "../../proofs/cases/zones.json";
    let text = std::fs::read_to_string(path).unwrap_or_else(|error| panic!("{path}: {error}"));
    let file: Value = serde_json::from_str(&text).unwrap_or_else(|error| panic!("{path}: {error}"));
    let cases = file.get("cases").map_or_else(Default::default, items);
    assert!(!cases.is_empty(), "zones.json has no cases");
    for case in cases {
        let names = Names::of(case);
        let paths = case
            .get("join")
            .map_or_else(|| std::slice::from_ref(case), items);
        let end = paths
            .iter()
            .filter_map(|each| names.path(each).ok())
            .reduce(|merged, next| merged.merge(&next));
        let answer = end.as_ref().map_or("unreachable", |zone| {
            assert_closed(zone, case);
            let Fact { left, right, bound } = names.fact(&case["query"]);
            if bound.is_some_and(|most| zone.implies(left, right, most)) {
                "proved"
            } else {
                "unproved"
            }
        });
        assert_eq!(case["answer"], answer, "{case}");
    }
}

/// Adding facts one by one, each closed over its two ends only, gives the table
/// that closing over every variable gives, and the same contradictions.
#[test]
fn closing_over_the_ends_of_a_fact_is_enough() {
    const SIZE: usize = 5;
    // A linear congruential generator: the same programs on every run.
    let mut seed: u64 = 1;
    let mut next = |below: u64| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33).checked_rem(below).unwrap_or(0)
    };
    let mut contradictions = 0_usize;
    for _ in 0..500_u32 {
        let mut zone = Zone::anything(SIZE);
        for _ in 0..12_u32 {
            let mut var = || usize::try_from(next(5)).unwrap_or(ZERO);
            let (left, right) = (var(), var());
            let most = i64::try_from(next(12)).unwrap_or(0).saturating_sub(3);
            let full = zone.with(fact(left, right, Some(most))).closed();
            let reached = zone.assume(fact(left, right, Some(most)));
            assert_eq!(
                full.is_some(),
                reached.is_ok(),
                "{left} - {right} <= {most}"
            );
            let Some(expected) = full else {
                contradictions = contradictions.saturating_add(1);
                break;
            };
            assert_eq!(expected, zone, "{left} - {right} <= {most}");
        }
    }
    assert!(contradictions > 0, "no program had a contradiction");
}
