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

/// A question asked of a value of a type parameter converts it: a function that
/// asks one takes the value, and its caller, which is done with it, hands it over.
#[test]
fn a_value_of_a_type_parameter_is_handed_to_who_asks_what_it_is() {
    let asked = "function missing<T>(value: T): boolean { return value === undefined; }
    function f(text: string[]): boolean { return missing(text); }";
    assert_eq!(obstacles(asked), []);
    let again = "function missing<T>(value: T): boolean { return value === undefined; }
    function f(text: string[]): string[] { return missing(text) ? [] : text; }";
    assert_eq!(obstacles(again), [Obstacle::UsedAgain]);
}

/// A class that is a value hands out its static methods, and who calls them
/// through it holds no answer: they take their arguments as values.
#[test]
fn the_static_methods_of_a_class_that_is_a_value_take_their_arguments() {
    let called = "class Text { static size(text: string[]): number { return text.length; } }
    function f(text: string[]): string[] { return Text.size(text) > 1 ? [] : text; }";
    assert_eq!(obstacles(called), []);
    let held = format!("{called}\nconst held: unknown = Text; console.log(typeof held);");
    assert_eq!(obstacles(&held), [Obstacle::Signature]);
}

/// A write through a value of no known type may put another value in the
/// variable, so whoever lent it would not see the write.
#[test]
fn an_untyped_value_that_is_written_through_is_no_shared_container() {
    let written = "function set(held: any): void { held.name = 1; }
    function f(held: any): unknown { set(held); return held; }";
    assert_eq!(obstacles(written), [Obstacle::UsedAgain]);
}
