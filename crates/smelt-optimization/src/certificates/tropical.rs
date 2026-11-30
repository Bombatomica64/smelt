//! Tropical certificate checks: a port of `check_tropical` from Agent A's
//! `tools/check_certificates.py`.
//!
//! Every row is evaluated at `x`. For each `-inf` coordinate `i`, the certificate is
//! Min's row choice at each coordinate reachable from `i`; following it (and every
//! finite `B` entry from a row), every reachable cycle must have negative weight
//! `Σ(-A_rk) + Σ B_rj`. A solution finite at `i` would give a nonnegative cycle by
//! telescoping, so `x_i = -inf` in every solution.

use std::collections::BTreeMap;

use crate::arith::Rat;
use crate::json::{TropEntry, TropicalInstance, TropicalResult};

/// `max_j (row_j + x_j)` over finite terms; `None` is `-inf`.
fn row_max(row: &[TropEntry], x: &[TropEntry]) -> Option<Rat> {
    let mut best: Option<Rat> = None;
    for pair in row.iter().zip(x) {
        if let (TropEntry::Finite(a), TropEntry::Finite(xi)) = pair {
            let term = a + xi;
            if best.as_ref().is_none_or(|b| term > *b) {
                best = Some(term);
            }
        }
    }
    best
}

/// A node of the certificate graph: a coordinate or a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Node {
    /// Coordinate (Min vertex).
    Coord(usize),
    /// Row (Max vertex).
    Row(usize),
}

/// Weighted edges reachable from coordinate `start` with Min fixed to `tau`.
fn certificate_graph(
    inst: &TropicalInstance,
    tau: &BTreeMap<usize, usize>,
    start: usize,
) -> Result<BTreeMap<(Node, Node), Rat>, String> {
    let mut seen = vec![Node::Coord(start)];
    let mut stack = vec![Node::Coord(start)];
    let mut weights = BTreeMap::new();
    while let Some(node) = stack.pop() {
        let next: Vec<(Node, Rat)> = match node {
            Node::Coord(k) => {
                let row = tau.get(&k).copied().filter(|&r| r < inst.m);
                let finite = row.and_then(|r| inst.a[r][k].finite());
                match (row, finite) {
                    (Some(r), Some(a)) => vec![(Node::Row(r), -a)],
                    _ => return Err(format!("cert {start}: no finite row at {k}")),
                }
            }
            Node::Row(r) => (0..inst.n)
                .filter_map(|j| inst.b[r][j].finite().map(|b| (Node::Coord(j), b)))
                .collect(),
        };
        for (target, weight) in next {
            weights.insert((node, target), weight);
            if !seen.contains(&target) {
                seen.push(target);
                stack.push(target);
            }
        }
    }
    Ok(weights)
}

/// Whether some cycle in the weighted graph has nonnegative weight (max-plus
/// Floyd–Warshall).
fn has_nonnegative_cycle(weights: &BTreeMap<(Node, Node), Rat>) -> bool {
    let mut nodes: Vec<Node> = weights.keys().flat_map(|(p, q)| [*p, *q]).collect();
    nodes.sort();
    nodes.dedup();
    let mut best: BTreeMap<(Node, Node), Rat> = weights.clone();
    for &k in &nodes {
        for &p in &nodes {
            for &q in &nodes {
                let (Some(pk), Some(kq)) = (best.get(&(p, k)), best.get(&(k, q))) else {
                    continue;
                };
                let through = pk + kq;
                if best.get(&(p, q)).is_none_or(|current| through > *current) {
                    best.insert((p, q), through);
                }
            }
        }
    }
    nodes
        .iter()
        .any(|&p| best.get(&(p, p)).is_some_and(|w| !w.is_negative()))
}

/// Checks a tropical outcome; returns every violated condition.
///
/// # Errors
/// The list of violations.
pub fn check_tropical(inst: &TropicalInstance, out: &TropicalResult) -> Result<(), Vec<String>> {
    let shape_ok = inst.a.len() == inst.m
        && inst.b.len() == inst.m
        && inst.a.iter().chain(&inst.b).all(|row| row.len() == inst.n)
        && out.x.len() == inst.n;
    if !shape_ok {
        return Err(vec!["shape mismatch".to_owned()]);
    }
    let mut errors = Vec::new();
    for r in 0..inst.m {
        if let Some(lhs) = row_max(&inst.a[r], &out.x)
            && row_max(&inst.b[r], &out.x).is_none_or(|rhs| lhs > rhs)
        {
            errors.push(format!("row {r} violated"));
        }
    }
    for i in (0..inst.n).filter(|&i| out.x[i] == TropEntry::NegInf) {
        let tau: BTreeMap<usize, usize> = out
            .certificates
            .get(&i.to_string())
            .map(|m| {
                m.iter()
                    .filter_map(|(key, v)| key.parse().ok().map(|k| (k, *v)))
                    .collect()
            })
            .unwrap_or_default();
        match certificate_graph(inst, &tau, i) {
            Ok(weights) if has_nonnegative_cycle(&weights) => {
                errors.push(format!("cert {i}: nonnegative cycle"));
            }
            Ok(_) => {}
            Err(e) => errors.push(e),
        }
    }
    let status = if out.x.contains(&TropEntry::NegInf) {
        "infeasible"
    } else {
        "feasible"
    };
    if out.status != status {
        errors.push("status inconsistent with x".to_owned());
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}
