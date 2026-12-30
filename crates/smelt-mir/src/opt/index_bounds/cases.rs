//! [`super::zone`] on the cases it shares with its `AnTT` model
//! (`proofs/cases/zones.json`, format in `docs/antt-proofs.md`), and its
//! incremental closure against the full one.

#![expect(
    clippy::panic,
    clippy::panic_in_result_fn,
    reason = "a case file that does not follow its format is a failed test"
)]

use std::collections::HashMap;

use proptest::prelude::*;
use proptest::test_runner::RngSeed;
use serde_json::Value;
use smelt_hir::BinOp;

use super::shrink::{Operation, cut, middle, shrink};
use super::transfer::assume_comparison;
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
        if let Some(made) = step.get("make") {
            let operation = match made[2].as_str() {
                Some("%") => Operation::Remainder,
                Some("/") => Operation::Quotient,
                Some(">>") => Operation::Shift,
                Some("&") => Operation::Mask,
                other => panic!("unknown operator: {other:?}"),
            };
            let (left, right) = (self.operand(&made[1]), self.operand(&made[3]));
            return shrink(zone, self.var(&made[0]), operation, left, right);
        }
        if let Some(halved) = step.get("middle") {
            let var = self.var(&halved[0]);
            let ends = (self.operand(&halved[1]), self.operand(&halved[2]));
            let known = middle(zone, var, Operation::Shift, ends.0, ends.1);
            zone.forget(var);
            return known.into_iter().try_for_each(|added| zone.assume(added));
        }
        if let Some(copied) = step.get("int32") {
            return cut(zone, self.var(&copied[0]), self.operand(&copied[1]));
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
        assume_comparison(
            zone,
            tested,
            self.operand(&guard[0]),
            self.operand(&guard[2]),
        )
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

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 500,
        rng_seed: RngSeed::Fixed(0x5e17),
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// Adding facts one by one, each closed over its two ends only, gives the
    /// table that closing over every variable gives, and the same contradictions.
    #[test]
    fn closing_over_the_ends_of_a_fact_is_enough(
        facts in prop::collection::vec((0..5_usize, 0..5_usize, -3..9_i64), 1..12),
    ) {
        let mut zone = Zone::anything(5);
        for (left, right, most) in facts {
            let added = fact(left, right, Some(most));
            let mut expected = zone.clone();
            expected.insert(added);
            let expected = expected.closed();
            let reached = zone.assume(added);
            prop_assert_eq!(expected.is_some(), reached.is_ok());
            let Some(closed) = expected else {
                break;
            };
            prop_assert_eq!(&closed, &zone);
        }
    }

    /// Every fact about a half holds of the half that JavaScript computes, from
    /// whatever is known of the two numbers: `slack` is how much less that is
    /// than all there is to know.
    #[test]
    fn the_middle_is_where_its_facts_say(
        (left, right) in (-9..9_i64, -9..9_i64),
        (above, below) in (-3..4_i64, -3..4_i64),
        slack in prop::array::uniform4(0..4_i64),
    ) {
        let mut zone = Zone::anything(4);
        for known in [
            fact(1, 2, Some(left.saturating_sub(right).saturating_add(slack[0]))),
            fact(2, 1, Some(right.saturating_sub(left).saturating_add(slack[1]))),
            fact(ZERO, 1, Some(slack[2].saturating_sub(left))),
            fact(ZERO, 2, Some(slack[3].saturating_sub(right))),
        ] {
            prop_assert!(zone.assume(known).is_ok());
        }
        let sum: i64 = [left, above, right, below].iter().sum();
        for (operation, half) in [
            (Operation::Shift, sum.div_euclid(2)),
            (Operation::Quotient, sum.saturating_div(2)),
        ] {
            let values = [0, left, right, half];
            for known in middle(&zone, 3, operation, (1, above), (2, below)) {
                let distance = values[known.left].saturating_sub(values[known.right]);
                prop_assert!(known.bound.is_none_or(|most| distance <= most), "{known:?}");
            }
        }
    }
}
