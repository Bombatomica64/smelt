//! The shared cases of `proofs/cases/receiver.json`, which `AnTT` runs on the model
//! that `proofs/src/Receiver.antt` proves right.

use serde_json::Value;

use super::{Graph, Node, UNKNOWN};

/// The node named `name`: a new one when no fact named it before.
fn node(names: &mut Vec<String>, name: &str) -> Node {
    let known = names.iter().position(|seen| seen == name);
    known.unwrap_or_else(|| {
        let new = names.len();
        names.push(name.to_owned());
        new
    })
}

/// The texts of a JSON list.
fn texts(list: &Value) -> Vec<&str> {
    let items = list.as_array().into_iter().flatten();
    items.filter_map(Value::as_str).collect()
}

/// The names of the frames that clear the channel in the program that `facts` tells.
fn cleared(facts: &Value) -> Result<Vec<String>, String> {
    let mut names = vec!["code that is not known".to_owned()];
    let mut graph = Graph::default();
    for fact in facts.as_array().into_iter().flatten() {
        match *texts(fact).as_slice() {
            ["stored", from, to] => {
                let edge = (node(&mut names, from), node(&mut names, to));
                graph.flows.push(edge);
            }
            ["calls", body, callee] => {
                let edge = (node(&mut names, body), node(&mut names, callee));
                graph.calls.push(edge);
            }
            ["asks", body] => graph.calls.push((node(&mut names, body), UNKNOWN)),
            ["takes", body] => graph.takers.push(node(&mut names, body)),
            ["wraps", body] => graph.wrappers.push(node(&mut names, body)),
            ["exposed", place] => graph.exposed.push(node(&mut names, place)),
            _ => return Err(format!("`{fact}` is no fact")),
        }
    }
    graph.size = names.len();
    let clearing = names.into_iter().zip(graph.clearing());
    Ok(clearing
        .filter_map(|(name, clears)| clears.then_some(name))
        .collect())
}

/// How many cases are answered right, and the others.
type Answers = (usize, Vec<String>);

/// How many cases the rule answers as the file does, and those it does not.
fn answered() -> Result<Answers, String> {
    let text = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../proofs/cases/receiver.json"
    ));
    let file: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    let cases = file.get("cases").and_then(Value::as_array);
    let (mut right, mut wrong) = (0_usize, Vec::new());
    for case in cases.ok_or("no cases")? {
        let part = |name: &str| case.get(name).ok_or_else(|| format!("no `{name}`: {case}"));
        let found = cleared(part("facts")?)?;
        if found == texts(part("clears")?) {
            right = right.saturating_add(1);
        } else {
            wrong.push(format!("{found:?} clear in {case}"));
        }
    }
    Ok((right, wrong))
}

#[test]
fn the_model_and_the_rule_clear_the_same_frames() {
    assert_eq!(answered(), Ok((15, Vec::new())));
}
