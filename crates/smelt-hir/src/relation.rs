//! A yes-or-no question about two types that are part of themselves.
//!
//! Whether every `A` of `type A = number | A[]` is a `B` of `type B = string | number | B[]`
//! comes back to the same two types one list further in. Asked again from inside itself the
//! question has no new answer: the two relate as far as everything else does. What was
//! answered with that assumption falls with it, so a pair that does not relate takes back
//! every pair accepted inside it; a refusal needed no assumption and stays.

use std::collections::HashSet;

use crate::{Type, TypeId, TypeInterner};

/// Two types compared.
type Pair = (TypeId, TypeId);

/// The pairs one question has answered.
#[derive(Debug, Default)]
pub struct Relation {
    /// The pairs that relate, in the order asked.
    held: Vec<Pair>,
    /// The members of `held`.
    accepted: HashSet<Pair>,
    /// The pairs that do not relate, whatever they were asked inside of.
    refused: HashSet<Pair>,
}

impl Relation {
    /// The answer about `pair` if it has one, and otherwise `None`: the caller finds it and
    /// tells [`Self::close`].
    pub fn open(&mut self, pair: Pair) -> Option<bool> {
        if self.accepted.contains(&pair) {
            return Some(true);
        }
        if self.refused.contains(&pair) {
            return Some(false);
        }
        self.held.push(pair);
        self.accepted.insert(pair);
        None
    }

    /// Records what the caller found about `pair`, and answers it.
    pub fn close(&mut self, pair: Pair, relates: bool) -> bool {
        if !relates {
            let opened = self.held.iter().rposition(|held| *held == pair);
            for assumed in self.held.drain(opened.unwrap_or(0)..) {
                self.accepted.remove(&assumed);
            }
            self.refused.insert(pair);
        }
        relates
    }

    /// What `relates` answers about `pair`, asked once where the question can come back to
    /// it: a cycle passes through two unions that are part of themselves, each
    /// maybe absent, or through a type parameter whose bound mentions it.
    pub fn ask(
        &mut self,
        types: &TypeInterner,
        pair: Pair,
        relates: impl FnOnce(&mut Self) -> bool,
    ) -> bool {
        let is_param = |ty| matches!(types.get(ty), Some(Type::TypeParam { .. }));
        let is_recursive = |mut ty| {
            while let Some(Type::Optional(present, _)) = types.get(ty) {
                ty = *present;
            }
            types.is_part_of_itself(ty)
        };
        if !(is_recursive(pair.0) && is_recursive(pair.1) || is_param(pair.0) || is_param(pair.1)) {
            return relates(self);
        }
        if let Some(known) = self.open(pair) {
            return known;
        }
        let answer = relates(self);
        self.close(pair, answer)
    }
}

#[cfg(test)]
#[expect(
    clippy::expect_used,
    reason = "a test fails where its own types are wrong"
)]
mod tests {
    use std::collections::HashMap;

    use serde_json::Value;

    use super::*;

    /// Each pair of a case by its name, with what it needs.
    type Pairs<'case> = HashMap<&'case str, (Pair, &'case Value)>;

    /// Whether what a pair of `proofs/cases/relations.json` needs holds.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "a walk names the types it is about"
    )]
    fn holds(relation: &mut Relation, pairs: &Pairs<'_>, needs: &Value) -> bool {
        match needs {
            Value::Bool(known) => *known,
            Value::String(name) => {
                let (pair, needs) = pairs[name.as_str()];
                if let Some(known) = relation.open(pair) {
                    return known;
                }
                let relates = holds(relation, pairs, needs);
                relation.close(pair, relates)
            }
            _ if needs[0] == "all" => {
                holds(relation, pairs, &needs[1]) && holds(relation, pairs, &needs[2])
            }
            _ => holds(relation, pairs, &needs[1]) || holds(relation, pairs, &needs[2]),
        }
    }

    /// The shared cases of `proofs/cases/relations.json`, which `AnTT` runs on the model that
    /// `proofs/src/Relate.antt` is about.
    #[test]
    fn the_answers_are_those_of_the_shared_cases() {
        let text = include_str!("../../../proofs/cases/relations.json");
        let cases: Value = serde_json::from_str(text).expect("the cases are JSON");
        for case in cases["cases"].as_array().expect("a list of cases") {
            let pairs: Pairs<'_> = (0..)
                .zip(case["pairs"].as_object().expect("the pairs by name"))
                .map(|(at, (name, needs))| (name.as_str(), ((TypeId(at), TypeId(at)), needs)))
                .collect();
            let mut relation = Relation::default();
            for ask in case["asks"].as_array().expect("the questions") {
                assert_eq!(
                    holds(&mut relation, &pairs, &ask[0]),
                    ask[1] == "relates",
                    "{} of {}",
                    ask[0],
                    case["name"]
                );
            }
        }
    }
}
