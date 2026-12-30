//! What the pass answers for TypeScript sources.

use std::collections::HashSet;

use super::table::{Handed, Least, Obstacle, Program, Table};
use super::translate::Outside;
use crate::sharing::Facts;
use crate::testing::{fail, optimized};
use crate::{BodyOwner, Constant, LocalId, LocalKind, Mir, Operand, Rvalue, Statement};
use smelt_hir::BinOp;

/// The answer for `mir`, an application.
fn table_of(mir: &Mir) -> Table {
    let none: HashSet<smelt_hir::Symbol> = HashSet::new();
    Table::of(mir, &none, false, Least::Sites).unwrap_or_else(|| fail("no answer".to_owned()))
}

/// The answer for `source`, an application.
fn answer(source: &str) -> (Mir, Table) {
    let mir = optimized(source);
    let table = table_of(&mir);
    (mir, table)
}

/// The obstacle of every copy the answer keeps in `source`.
fn obstacles(source: &str) -> Vec<Obstacle> {
    obstacles_in(&optimized(source))
}

/// The obstacle of every copy the answer keeps in `mir`.
fn obstacles_in(mir: &Mir) -> Vec<Obstacle> {
    let table = table_of(mir);
    mir.bodies()
        .filter_map(|body| table.row(body.owner))
        .flat_map(|row| row.handed.values())
        .filter_map(|handed| match handed {
            Handed::Copy(witness) => Some(witness.obstacle),
            Handed::Borrow | Handed::Move => None,
        })
        .collect()
}

/// Whether each parameter of the functions of `source` owns what it is given.
fn owned_parameters(source: &str) -> Vec<bool> {
    let (mir, table) = answer(source);
    let functions = mir.functions.iter();
    functions
        .filter_map(|function| Some((function, table.row(BodyOwner::Function(function.id))?)))
        .flat_map(|(function, row)| {
            let params = function.params.iter();
            params.map(|param| !row.lent.contains(param))
        })
        .collect()
}

/// Whether the variable `wanted` of a function of `mir` is a reference.
fn is_lent(mir: &Mir, wanted: &str) -> bool {
    let named = |kind: &LocalKind| matches!(kind, LocalKind::UserBinding(symbol) if mir.symbols.get(*symbol) == Some(wanted));
    let table = table_of(mir);
    let found = mir.functions.iter().find_map(|function| {
        let row = table.row(BodyOwner::Function(function.id))?;
        let mut locals = function.locals.iter().zip(0..);
        let (_, index) = locals.find(|(decl, _)| named(&decl.kind))?;
        Some(row.lent.contains(&LocalId(index)))
    });
    found.unwrap_or_else(|| fail(format!("no `{wanted}`")))
}

/// Every statement of the functions of `mir`.
fn statements(mir: &mut Mir) -> impl Iterator<Item = &mut Statement> {
    let blocks = mir.functions.iter_mut().flat_map(|it| &mut it.blocks);
    blocks.flat_map(|block| &mut block.statements)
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
    let asked = "function text<T>(value: T): boolean { return typeof value === 'string'; }
    function f(items: string[]): boolean { return text(items); }";
    assert_eq!(obstacles(asked), []);
    let again = "function text<T>(value: T): boolean { return typeof value === 'string'; }
    function f(items: string[]): string[] { return text(items) ? [] : items; }";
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

/// A set read for the last time gives its items up, so a function that makes a
/// list of them takes the set, and so does a map; the values of a record and of a
/// map of texts are only read.
#[test]
fn a_collection_that_gives_its_items_up_is_taken() {
    let made = "function items(held: Set<string>): string[] { return [...held]; }
    function f(held: Set<string>): string[] { return items(held); }";
    assert_eq!(owned_parameters(made), [true, true]);
    let map = "function items(held: Map<number, string>): string[] { return [...held.values()]; }";
    assert_eq!(owned_parameters(map), [true]);
    let record =
        "function items(held: Record<string, string>): string[] { return Object.values(held); }
    function f(held: Record<string, string>): string[] { return items(held); }";
    assert_eq!(owned_parameters(record), [false, false]);
    let texts =
        "function items(held: Map<string, string>): string[] { return [...held.values()]; }";
    assert_eq!(owned_parameters(texts), [false]);
}

/// The text on the left of `+` grows, and the one on the right is read.
#[test]
fn a_text_that_is_added_to_is_taken() {
    let joined = "function join(left: string, right: string): string { return left + right; }";
    assert_eq!(owned_parameters(joined), [true, false]);
}

/// The members given to a function are converted with it, so the record they come
/// from is taken as the function is.
#[test]
fn the_members_given_to_a_function_are_taken() {
    let given = "function named(call: () => number, members: Record<string, number>): unknown {
        return Object.assign(call, members);
    }";
    assert_eq!(owned_parameters(given), [true, true]);
}

/// A value of a type parameter answers whether it is `null` where it is, and so is
/// lent to a function that only asks that.
#[test]
fn a_value_that_is_asked_for_its_absence_is_lent() {
    let asked = "function rank<T>(value: T): number {
        return value === null ? 1 : value == undefined ? 2 : 0;
    }";
    assert_eq!(owned_parameters(asked), [false]);
    let by_tag = "function rank(value: any): number {
        return value === null ? 1 : value === undefined ? 2 : 0;
    }";
    assert_eq!(owned_parameters(by_tag), [false]);
}

/// A generic function holds the value it is given as it is: a caller that uses the
/// value again lends it.
#[test]
fn a_value_is_lent_to_a_generic_function() {
    let read = "function first<T>(items: T[]): number { return items.length; }
    function f(items: string[]): string[] { return first(items) > 1 ? [] : items; }";
    assert_eq!(obstacles(read), []);
    let erased = "function same<T>(value: T): boolean { return value == null; }
    function f(item: string | number[]): string | number[] { return same(item) ? 'x' : item; }";
    assert_eq!(obstacles(erased), [Obstacle::UsedAgain]);
}

/// An item that a list may lack is copied when it is read. One that is there stays in
/// its list until a use needs it whole. A number costs nothing to copy.
#[test]
fn an_item_a_list_may_lack_is_copied() {
    let sure = "function f(xs: string[]) { const a = xs[0]; return a; }";
    let unsure = "function f(xs: string[]) { const [a] = xs; return a; }";
    let stored = "function f(xs: string[], o: { a?: string }) { [o.a] = xs; }";
    let number = "function f(xs: number[]) { const [a] = xs; return a; }";
    assert_eq!(obstacles(sure), [Obstacle::Referred]);
    assert_eq!(obstacles(unsure), [Obstacle::Container]);
    assert_eq!(obstacles(stored), [Obstacle::Container]);
    assert_eq!(obstacles(number), []);
}

/// A plain record of two texts, and a function that keeps a text.
const PAIR: &str = "type Pair = { left: string; right: string };
    function keep(into: string[], text: string): void { into.push(text); }\n";

/// The text of a field is handed on where nothing uses that field again, whatever
/// is done with the ones beside it.
#[test]
fn a_field_leaves_its_record_while_the_one_beside_it_is_used() {
    let beside = format!(
        "{PAIR}function f(into: string[], p: Pair): number {{
            const left = p.left;
            keep(into, p.right);
            return left.length + left.length;
        }}"
    );
    assert_eq!(obstacles(&beside), []);
    let same = format!(
        "{PAIR}function f(into: string[], p: Pair): number {{
            const left = p.left;
            keep(into, p.left);
            return left.length + left.length;
        }}"
    );
    assert_eq!(obstacles(&same), [Obstacle::UsedAgain]);
}

/// The record is whole again once the field has another value.
#[test]
fn a_field_leaves_its_record_before_it_is_stored_again() {
    let given = |stored: &str| {
        format!(
            "{PAIR}function f(into: string[], all: Pair[], n: number): void {{
                const p: Pair = {{ left: `l${{n}}`, right: `r${{n}}` }};
                keep(into, p.left);
                {stored}
                all.push(p);
            }}"
        )
    };
    assert_eq!(obstacles(&given("p.left = `m${n}`;")), []);
    assert_eq!(
        obstacles(&given("p.right = `m${n}`;")),
        [Obstacle::UsedAgain]
    );
}

/// `p.left = <something that looks at p.left>` needs the value the field has until
/// then. TypeScript is lowered with the read in a statement of its own, so the store
/// is written by hand.
#[test]
fn a_field_is_there_for_the_value_stored_into_it() {
    let source = format!(
        "{PAIR}function f(into: string[], all: Pair[], n: number): void {{
            const p: Pair = {{ left: `l${{n}}`, right: `r${{n}}` }};
            keep(into, p.left);
            p.left = `m${{n}}`;
            all.push(p);
        }}"
    );
    let mut mir = optimized(&source);
    assert_eq!(obstacles_in(&mir), []);
    for statement in statements(&mut mir) {
        if let Statement::AssignPlace { place, value } = statement {
            *value = Rvalue::Binary {
                op: BinOp::Add,
                lhs: Operand::Const(Constant::Float(1.0)),
                rhs: Operand::Copy(place.clone()),
            };
        }
    }
    assert_eq!(obstacles_in(&mir), [Obstacle::UsedAgain]);
}

#[test]
fn a_record_that_is_kept_while_its_field_is_used_is_copied_once() {
    let whole = format!(
        "{PAIR}function f(into: Pair[], p: Pair): number {{
            const left = p.left;
            into.push(p);
            return left.length + left.length;
        }}"
    );
    assert_eq!(obstacles(&whole).len(), 1);
}

#[test]
fn the_items_of_a_tuple_leave_it_one_by_one() {
    let swapped = "function f(p: [string, string]): [string, string] {
        const [a, b] = p;
        return [b, a];
    }";
    assert_eq!(obstacles(swapped), []);
    let twice = "function f(p: [string, string]): [string, string] {
        const [a] = p;
        return [a, p[0]];
    }";
    assert_eq!(obstacles(twice), [Obstacle::UsedAgain]);
}

/// What is behind a handle stays there: whoever else has the handle reads it. That
/// also covers every type with a `Drop`, whose fields Rust does not let go (E0509).
#[test]
fn a_field_behind_a_handle_is_copied() {
    let source =
        format!("{PAIR}function f(into: string[], p: Pair): void {{ keep(into, p.right); }}");
    let mir = optimized(&source);
    let handles: HashSet<smelt_hir::Symbol> = mir
        .classes
        .iter()
        .map(|class| class.name)
        .chain(mir.interfaces.iter().map(|it| it.name))
        .filter(|name| mir.symbols.get(*name) == Some("Pair"))
        .collect();
    assert_eq!(handles.len(), 1);
    let model = Program::of(&mir, &handles, false, &Facts::of(&mir, &handles)).model;
    let kept: Vec<Outside> = model.outside.iter().map(|(_, reason)| *reason).collect();
    assert_eq!(kept, [Outside::Container]);
}

/// The two records of a union, and what `body` does with each `event` of a list.
fn of_each_event(body: &str) -> String {
    format!(
        "interface Paid {{ kind: 'paid'; amount: number; tags: string[] }}
        interface Left {{ kind: 'left'; after: number; tags: string[] }}
        function f(events: (Paid | Left)[]) {{
            let total = 0;
            const kept: Paid[] = [];
            for (const event of events) {{ {body} }}
            return [total, kept.length];
        }}"
    )
}

/// A union that is narrowed to read a number of the arm is looked at where it is.
#[test]
fn a_union_that_is_narrowed_to_read_a_field_is_lent() {
    let read = of_each_event(
        "if (event.kind === 'paid') { total += event.amount; } else { total += event.after; }",
    );
    assert_eq!(obstacles(&read), []);
}

/// It is copied where the arm itself is kept.
#[test]
fn a_union_that_is_narrowed_to_keep_the_arm_is_copied() {
    let kept = of_each_event("if (event.kind === 'paid') { kept.push(event); }");
    assert_eq!(obstacles(&kept).len(), 1);
}

/// The text goes on into another one that is made of it, so one copy is needed: where
/// that is made, and not where the name is bound.
#[test]
fn a_copy_is_made_where_the_value_is_kept() {
    let source =
        "export function f(into: string[], pairs: [string, string][], last: string): void {
        for (const pair of pairs) { const name = pair[0]; into.push(name + last); }
    }";
    assert!(is_lent(&optimized(source), "name"));
}

/// A name owns what the program moves to it. Where it copies, the name refers to the
/// variable instead: a copy that no one counts would be made.
#[test]
fn a_name_that_the_program_copies_to_is_lent() {
    let source = "type Pair = { left: string; right: string };
        function made(left: string): Pair { return { left, right: left }; }
        export function f(text: string): number {
            const p = made(text);
            return p.left.length + p.left.length + p.right.length;
        }";
    let mut mir = optimized(source);
    assert!(!is_lent(&mir, "p"));
    for statement in statements(&mut mir) {
        if let Statement::Assign {
            value: Rvalue::Use(read),
            ..
        } = statement
            && let Operand::Move(place) = read
        {
            *read = Operand::Copy(place.clone());
        }
    }
    assert!(is_lent(&mir, "p"));
}
