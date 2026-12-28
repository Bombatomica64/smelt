//! What the pass answers for TypeScript sources.

use std::collections::HashSet;

use super::table::{Handed, Least, Obstacle, Table};
use crate::opt::testing::{fail, optimized};

/// The obstacle of every copy the answer keeps in `source`, an application.
fn obstacles(source: &str) -> Vec<Obstacle> {
    let mir = optimized(source);
    let none: HashSet<smelt_hir::Symbol> = HashSet::new();
    let table =
        Table::of(&mir, &none, false, Least::Sites).unwrap_or_else(|| fail("no answer".to_owned()));
    mir.bodies()
        .filter_map(|body| table.row(body.owner))
        .flat_map(|row| row.handed.values())
        .filter_map(|handed| match handed {
            Handed::Copy(witness) => Some(witness.obstacle),
            Handed::Borrow | Handed::Move => None,
        })
        .collect()
}

/// An operation that writes into a value and gives it back takes it: the variable
/// is not used again.
#[test]
fn a_record_that_is_spread_into_is_not_copied() {
    let spread = "function f(a: Record<string, number>, b: Record<string, number>) {
        return { ...a, ...b };
    }";
    assert_eq!(obstacles(spread), []);
    let assigned = "function f(b: Record<string, number>) {
        const made: Record<string, number> = { x: 1 };
        return Object.assign(made, b);
    }";
    assert_eq!(obstacles(assigned), []);
}

/// It is copied where the variable is used again: two names hold it.
#[test]
fn a_record_that_is_given_back_and_used_is_copied() {
    let used = "function f(b: Record<string, number>) {
        const made: Record<string, number> = { x: 1 };
        const same = Object.assign(made, b);
        return [made, same];
    }";
    assert_eq!(obstacles(used), [Obstacle::UsedAgain]);
}
