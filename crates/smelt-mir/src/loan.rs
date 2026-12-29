//! May a value read out of cells that others share be read in place?
//!
//! `const item = items[i]` copies the element, because `items` is a list that
//! other names reach. A hand port writes `let item = &items[i]` where nothing
//! writes the list for as long as `item` is used, and gives the borrow back
//! after the last use. This module is that rule, and only that: what a
//! statement may write, and which cells the value is behind, its callers say.
//!
//! The value in place keeps the cells on the way to it borrowed at each point
//! where it is still live. So no such point may write one of them, in its own
//! code or in code it calls, nor wait while other code runs. A point where the
//! value is dead may do anything: the borrow is gone by then.
//!
//! Which kinds of write end the loan is a parameter ([`Point::ends`]).
//! `Loan` in `proofs/src` proves the rule (`docs/antt-proofs.md`).

/// A statement or a terminator, as the rule sees it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Point {
    /// It reads the value anew: what was live before it is not the same value.
    pub reads: bool,
    /// It uses the value.
    pub uses: bool,
    /// It may write a cell the value is behind, or other code may while it
    /// waits.
    pub ends: bool,
    /// The points that may run next, those of a throw included.
    pub next: Vec<usize>,
}

/// The points at which the value may still be used.
#[must_use]
pub fn live(points: &[Point]) -> Vec<bool> {
    let mut before: Vec<Vec<usize>> = vec![Vec::new(); points.len()];
    for (index, point) in points.iter().enumerate() {
        for next in &point.next {
            if let Some(from) = before.get_mut(*next) {
                from.push(index);
            }
        }
    }
    let mut found = vec![false; points.len()];
    let mut pending: Vec<usize> = Vec::new();
    let mut mark = |at: usize, open: &mut Vec<usize>| {
        if let Some(seen) = found.get_mut(at)
            && !std::mem::replace(seen, true)
        {
            open.push(at);
        }
    };
    for (index, point) in points.iter().enumerate() {
        if point.uses {
            mark(index, &mut pending);
        }
    }
    while let Some(index) = pending.pop() {
        for from in before.get(index).into_iter().flatten() {
            if points.get(*from).is_some_and(|point| !point.reads) {
                mark(*from, &mut pending);
            }
        }
    }
    found
}

/// The first point that ends the loan while the value is live, if any: without
/// one, the value may be read in place. `live` is what [`live`] answers.
#[must_use]
pub fn ended_at(points: &[Point], live: &[bool]) -> Option<usize> {
    points
        .iter()
        .zip(live)
        .position(|(point, is_live)| *is_live && point.ends)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One case of `proofs/cases/loans.json`, as points.
    fn points(case: &serde_json::Value) -> Vec<Point> {
        let numbers = |value: &serde_json::Value| -> Vec<u64> {
            value
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(serde_json::Value::as_u64)
                .collect()
        };
        let ends = numbers(&case["ends"]);
        case["points"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|point| {
                let mut told = Point {
                    next: numbers(&point[1])
                        .into_iter()
                        .filter_map(|next| usize::try_from(next).ok())
                        .collect(),
                    ..Point::default()
                };
                for action in point[0].as_array().into_iter().flatten() {
                    match action.as_str() {
                        Some("read") => told.reads = true,
                        Some("use") => told.uses = true,
                        Some("wait") => told.ends = true,
                        _ => {
                            told.ends |= numbers(&action["write"])
                                .iter()
                                .any(|kind| ends.contains(kind));
                        }
                    }
                }
                told
            })
            .collect()
    }

    #[test]
    fn the_loan_answers_the_shared_cases() {
        let text = include_str!("../../../proofs/cases/loans.json");
        let cases: Vec<serde_json::Value> = serde_json::from_str(text)
            .ok()
            .and_then(|file: serde_json::Value| file.get("cases")?.as_array().cloned())
            .unwrap_or_default();
        assert_ne!(cases.len(), 0, "the shared cases are a list");
        for case in &cases {
            let points = points(case);
            let answer = if ended_at(&points, &live(&points)).is_none() {
                "place"
            } else {
                "copy"
            };
            assert_eq!(case["answer"], answer, "{}", case["name"]);
        }
    }
}
