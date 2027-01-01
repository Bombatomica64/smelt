//! The generic decision: a function keeps a type parameter unless a use in its
//! body needs the erased value.

use std::collections::HashSet;

use super::*;
use crate::emitter::plan::{RepresentationPlan, references};
use crate::type_param_uses::UseReason;
use crate::{CrateKind, SettledProgram};
use smelt_mir::BodyOwner;

/// What the plan of `source` decided, by the names of functions and parameters.
struct Decided {
    /// The settled program.
    mir: Mir,
    /// Its plan.
    plan: RepresentationPlan,
}

impl Decided {
    /// Lower `source` and decide it.
    fn of(source: &str) -> Self {
        let mut ctx = HirCtx::new();
        assert!(to_hir(source, FileId(0), &mut ctx).is_ok(), "HIR: {source}");
        let Ok(mut mir) = smelt_mir::lower_hir(&ctx.krate) else {
            panic!("MIR lowering failed: {source}");
        };
        smelt_mir::opt::optimize(&mut mir);
        let Ok(settled) = SettledProgram::of(&mir) else {
            panic!("settling failed: {source}");
        };
        let settled_mir = settled.mir().clone();
        let views = settled.planned_views();
        let found = references(&settled_mir, &views.views, CrateKind::Library);
        let Ok(plan) =
            RepresentationPlan::decide(&settled_mir, views, found, crate::CrateKind::Library)
        else {
            panic!("planning failed: {source}");
        };
        Self {
            mir: settled.mir().clone(),
            plan,
        }
    }

    /// The text of `symbol`.
    fn name(&self, symbol: smelt_hir::Symbol) -> String {
        self.mir.symbols.get(symbol).unwrap_or("?").to_owned()
    }

    /// `function<A, B>` for each generic function, sorted.
    fn generics(&self) -> Vec<String> {
        let mut named: Vec<String> = self
            .mir
            .functions
            .iter()
            .filter_map(|function| {
                let lifted = self.plan.generics().lifted().get(&function.id)?;
                let mut params: Vec<String> = lifted.iter().map(|name| self.name(*name)).collect();
                params.sort();
                Some(format!(
                    "{}<{}>",
                    self.name(function.name),
                    params.join(", ")
                ))
            })
            .collect();
        named.sort();
        named
    }

    /// Each use that keeps a type parameter erased: its function and
    /// parameter, the reason, whether it is in a closure, and the operand's type
    /// where one is to blame.
    fn uses(&self) -> Vec<(String, UseReason, Option<(bool, String)>)> {
        self.mir
            .functions
            .iter()
            .flat_map(|function| {
                self.plan
                    .generics()
                    .uses()
                    .of(function.id)
                    .iter()
                    .map(move |used| (function, used))
            })
            .map(|(function, used)| {
                let place = used.site.and_then(|site| {
                    let body = self.mir.body(site.owner)?;
                    let ty = body.locals.get(site.operand?.index())?.ty;
                    let in_closure = matches!(site.owner, BodyOwner::Closure(_));
                    Some((in_closure, format!("{:?}", self.mir.types.get(ty)?)))
                });
                let owner = format!("{}.{}", self.name(function.name), self.name(used.param));
                (owner, used.reason, place)
            })
            .collect()
    }
}

/// Every order of `items`.
fn orders<'item>(items: &[&'item str]) -> Vec<Vec<&'item str>> {
    if items.is_empty() {
        return vec![Vec::new()];
    }
    let mut all = Vec::new();
    for (index, first) in items.iter().enumerate() {
        let rest: Vec<&str> = items
            .iter()
            .enumerate()
            .filter(|(other, _)| *other != index)
            .map(|(_, item)| *item)
            .collect();
        for mut order in orders(&rest) {
            order.insert(0, first);
            all.push(order);
        }
    }
    all
}

/// Which functions are generic does not depend on where they are declared: a
/// chain that loses its parameter at the end (`keep` stores its set), one that
/// does not, and a group that calls itself around.
#[test]
fn the_order_of_the_functions_decides_nothing() {
    let erased_chain = [
        "const kept: unknown[] = [];\nfunction keep(values: Set<unknown>): void { kept.push(values); }",
        "function last<T>(items: Set<T>): number { keep(items); items.clear(); return items.size; }",
        "function middle<T>(items: Set<T>): number { return last(items) + items.size; }",
        "export function start<T>(items: Set<T>): number { return middle(items) + items.size; }",
    ];
    let around = [
        "function even<T>(items: T[], n: number): T[] { return n === 0 ? items : odd(items, n - 1); }",
        "function odd<T>(items: T[], n: number): T[] { return n === 0 ? items : third(items, n - 1); }",
        "function third<T>(items: T[], n: number): T[] { return n === 0 ? items : even(items, n - 1); }",
        "export function use(): number { return even([1], 3).length; }",
    ];
    for (items, expected) in [
        (erased_chain, Vec::<&str>::new()),
        (around, vec!["even<T>", "odd<T>", "third<T>"]),
    ] {
        for order in orders(&items) {
            let source = order.join("\n");
            assert_eq!(Decided::of(&source).generics(), expected, "{source}");
        }
    }
}

/// One function of a group that calls itself around keeps the set: the whole
/// group erases, however far from it a function is, and what only calls into
/// the group with a set of its own does not.
#[test]
fn a_group_that_calls_itself_around_is_decided_together() {
    let decided = Decided::of(
        "const kept: unknown[] = [];\nfunction keep(values: Set<unknown>): void { kept.push(values); }\n\
         function a<T>(items: Set<T>, n: number): Set<T> { return n === 0 ? items : b(items, n - 1); }\n\
         function b<T>(items: Set<T>, n: number): Set<T> { return n === 0 ? items : c(items, n - 1); }\n\
         function c<T>(items: Set<T>, n: number): Set<T> { keep(items); return n === 0 ? items : a(items, n - 1); }\n\
         export function outside<T>(item: T, n: number): number { return a(new Set([item]), n).size; }\n",
    );
    assert_eq!(decided.generics(), ["outside<T>"]);
}

/// A `yield` hands a value out whole, whatever the caller may send back. One
/// that yields the caller's list as an erased list hands out one linked to it;
/// a set would be a copy.
#[test]
fn a_generator_that_yields_its_parameter_is_generic() {
    let decided = Decided::of(
        "export function* some<T>(items: T[], n: number): Generator<T, number, boolean | undefined> {\n\
         \x20 for (const item of items) { if (yield item) return n; }\n\
         \x20 return 0;\n}\n\
         export function* pairs<T>(items: T[]): Generator<T[]> { yield items.slice(0, 2); }\n\
         export function* both<T>(items: T[]): Generator<T> { yield* some(items, 1); yield* items; }\n\
         export function* loose<T>(items: T[]): Generator<unknown[]> { yield items; }\n\
         export function* copied<T>(items: Set<T>): Generator<Set<unknown>> { yield items; }\n",
    );
    assert_eq!(
        decided.generics(),
        ["both<T>", "loose<T>", "pairs<T>", "some<T>"]
    );
}

/// Each use is recorded for the parameter it is of, in the body it is in, with
/// the operand to blame: an unrelated erased value erases nothing.
#[test]
fn a_use_is_recorded_for_the_parameter_it_is_of() {
    let decided = Decided::of(
        "export function mixed<A, B, C>(a: A, bs: B[], c: C, loose: unknown): C {\n\
         \x20 const same = (other: A): boolean => [other, a].join() === \"\";\n\
         \x20 console.log(typeof loose, same(a), bs.length);\n\
         \x20 return c;\n}\n",
    );
    assert_eq!(decided.generics(), ["mixed<B, C>"]);
    let uses = decided.uses();
    assert_eq!(uses.len(), 1, "{uses:?}");
    let Some((owner, reason, Some((in_closure, operand)))) = uses.first() else {
        panic!("no operand: {uses:?}");
    };
    assert_eq!((owner.as_str(), *reason), ("mixed.A", UseReason::Inspected));
    assert!(*in_closure, "the text is written in the arrow: {uses:?}");
    assert!(operand.starts_with("List("), "the joined list: {operand}");
}

/// One program per reason a container or an absent value of `T` can be lost
/// for, each next to a twin in which nobody can tell.
#[test]
fn a_seam_erases_only_where_somebody_can_tell() {
    let keep = "const kept: unknown[] = [];\nfunction keep(values: unknown[]): void { kept.push(values); }\n\
                function keepSet(values: Set<unknown>): void { kept.push(values); }\n\
                function count(values: unknown[]): number { return values.length; }\n\
                class Shelf<V> { held: Set<V>; constructor(held: Set<V>) { this.held = held; } }\n";
    for (body, reason) in [
        (
            "f<T>(items: Set<T>): void { keepSet(items); }",
            Some(UseReason::CopiedIntoArgument),
        ),
        ("f<T>(items: T[]): void { keep(items); }", None),
        ("f<T>(items: Set<T>): number { return count(items); }", None),
        ("f<T>(item: T): void { keep([item]); }", None),
        (
            "f<T>(items: Set<T>): Set<unknown> { return items; }",
            Some(UseReason::CopiedIntoErased),
        ),
        ("f<T>(items: T[]): unknown { return items; }", None),
        ("f<T>(items: Set<T>): unknown { return items; }", None),
        ("f<T>(item: T): unknown { return item; }", None),
        (
            "f<T>(items: Set<T>, loose: unknown): Set<T> { items.clear(); return loose as Set<T>; }",
            Some(UseReason::RebuiltFromErased),
        ),
        (
            "f<T>(items: T[], loose: unknown): T[] { items.pop(); return loose as T[]; }",
            None,
        ),
        (
            "f<T>(item: T, loose: unknown): T { return loose === 1 ? item : (loose as T); }",
            None,
        ),
        // A string in a `SmeltList<T>` could not be read back.
        (
            "f<T>(items: T[]): number { const loose: unknown[] = items; loose.push('x'); return items.length; }",
            Some(UseReason::FilledFromAnotherType),
        ),
        (
            "f<T>(items: T[]): number { const loose: unknown[] = items; loose[0] = 1; return items.length; }",
            Some(UseReason::FilledFromAnotherType),
        ),
        (
            "f<T>(items: T[], more: T): number { const loose: unknown[] = items; loose.push(more); return items.length; }",
            None,
        ),
        // A tuple that is only taken apart is no object anybody sees.
        (
            "f<T>(loose: unknown): T { const [item] = loose as [T, number]; return item; }",
            None,
        ),
        (
            "f<T>(loose: unknown): [T, number] { const pair = loose as [T, number]; return pair; }",
            Some(UseReason::RebuiltFromErased),
        ),
        // The instance holds the set at its own type, or erased.
        (
            "f<T>(items: Set<T>): Shelf<T> { return new Shelf(items); }",
            None,
        ),
        (
            "f<T>(items: Set<T>): Shelf<unknown> { return new Shelf<unknown>(items); }",
            Some(UseReason::CopiedIntoArgument),
        ),
        ("f<T>(item?: T): T { return item as T; }", None),
        ("f<T>(item: T | null): T { return item as T; }", None),
        (
            "f<T>(other: T, item?: T): T { return item === undefined ? other : item; }",
            None,
        ),
    ] {
        let source = format!("{keep}export function {body}\n");
        let decided = Decided::of(&source);
        let uses: Vec<UseReason> = decided
            .uses()
            .into_iter()
            .map(|(_, used, _)| used)
            .collect();
        assert_eq!(uses.first().copied(), reason, "{body}");
        assert_eq!(decided.generics().is_empty(), reason.is_some(), "{body}");
    }
}

/// The type parameter that holds an argument list is a tuple of the caller's.
/// An erased function gives its arguments as one list, which is no such tuple.
#[test]
fn an_argument_list_is_not_taken_from_an_erased_list() {
    let decided = Decided::of(
        "export function forwards<A extends unknown[], R>(run: (...args: A) => R): (...args: A) => R {\n\
         \x20 return (...args: A): R => run(...args);\n}\n\
         export function gathers<A extends unknown[], R>(run: (...args: A) => R): (...args: unknown[]) => R {\n\
         \x20 return (...args: unknown[]): R => run(...(args.concat([1]) as A));\n}\n",
    );
    assert_eq!(
        decided.generics().first().map(String::as_str),
        Some("forwards<A, R>")
    );
    assert!(
        !decided
            .generics()
            .iter()
            .any(|name| name.starts_with("gathers<A")),
        "{:?}",
        decided.generics()
    );
}

/// A type parameter bounded by `Date` reads its date through `DateLike`.
#[test]
fn a_date_bound_answers_the_operations_of_a_date() {
    let source = source_for(
        "export function later<D extends Date>(date: D): string {\n\
         \x20 date.setHours(date.getHours() + 1);\n  return date.toISOString();\n}\n",
    );
    assert!(source.contains("fn later<D: DateLike"), "{source}");
}

#[test]
fn a_thrown_payload_does_not_cost_a_function_its_generics() {
    let source = source_for(
        r#"
export function firstOf<T>(items: T[], size: number): T[] {
    if (size <= 0) {
        throw new Error("size must be positive");
    }
    return items;
}
"#,
    );
    assert!(source.contains("fn first_of<T"), "{source}");
    assert!(source.contains("items: SmeltList<T>"), "{source}");
}

/// A body that writes the text of a list of `T` reads its items and loses its
/// generics.
///
/// The body used to be `value === null`, then `value === other`. Erased copies
/// of the values answer both and keep `T` generic (`crate::generic_inspection`;
/// pinned by `scalar_inspection_of_a_type_param_keeps_it_generic`), so this
/// test asks what no copy of a bare value answers.
#[test]
fn inspecting_a_type_parameter_still_demotes_the_function() {
    let source = source_for(
        r"
export function isSame<T>(value: T, other: T): boolean {
    return value === other;
}
export function textOf<T>(values: T[]): string {
    return values.join();
}
",
    );
    assert!(source.contains("fn is_same<T"), "{source}");
    assert!(source.contains("fn text_of("), "{source}");
}

#[test]
fn a_pure_passthrough_keeps_its_generics() {
    let source = source_for(
        r"
export function identity<T>(value: T): T {
    return value;
}
",
    );
    assert!(source.contains("fn identity<T"), "{source}");
}

#[test]
fn a_throwing_call_in_a_body_with_no_error_channel_panics_instead() {
    let source = source_for(
        r#"
function risky(n: number): number {
    if (n < 0) {
        throw new Error("negative");
    }
    return n;
}
const values = [1, 2].map((n) => risky(n));
console.log(values);
"#,
    );
    assert!(
        source.contains("risky(") && source.contains('?'),
        "{source}"
    );
}

#[test]
fn an_async_closure_with_an_early_return_pins_its_block_type() {
    let source = source_for(
        r"
const pick = async (items: number[]): Promise<number> => {
    for (const item of items) {
        if (item > 1) {
            return item;
        }
    }
    return 2;
};
pick([1, 2]);
",
    );
    assert!(source.contains("let smelt_async_value: f64"), "{source}");
}

/// The callback's result is `unknown` in its slot, which says nothing about
/// `T`: the number is passed as a number.
#[test]
fn a_callback_that_answers_unknown_leaves_the_call_typed() {
    let source = source_for(
        r"
function check<T>(value: T, pred: (item: T) => unknown): boolean {
    return Boolean(pred(value));
}
console.log(check(2, x => x > 0));
",
    );
    assert!(source.contains("fn check<T: "), "{source}");
    assert!(source.contains("check(2.0, "), "{source}");
}

#[test]
fn what_a_callback_answers_is_no_value_of_the_parameter() {
    let decided = Decided::of(
        r#"
function rebuild<T>(value: any, answer?: (value: any) => any): T {
    const given = answer?.(value);
    if (given !== undefined) return given;
    if (typeof value !== "object" || value === null) return value;
    const built: any = {};
    for (const key of Object.keys(value)) built[key] = rebuild(value[key], answer);
    return built;
}
function replaced<T>(value: T, answer: (value: any) => any): T {
    return rebuild(value, answer);
}
function again<T>(value: T, answer: (value: any) => any): T {
    return replaced(value, answer);
}
function copied<T>(value: T): T {
    return rebuild(value);
}
function direct<T>(value: T, answer: (value: T) => any): T {
    return answer(value);
}
function asked<T>(value: T, answer: (value: T) => any): T {
    const given = answer(value);
    return given === undefined ? asked(value, answer) : given;
}
function handed<T>(value: T, answer: (value: T) => any): T {
    return asked(value, answer);
}
console.log(replaced({ a: 1 }, () => undefined), again(1, () => undefined), handed(1, () => null), copied(2), direct(1, () => null));
"#,
    );
    assert_eq!(decided.generics(), ["copied<T>"]);
    let claimed: Vec<_> = decided
        .uses()
        .into_iter()
        .filter(|(_, reason, _)| *reason == UseReason::Claimed)
        .map(|(param, _, _)| param)
        .collect();
    assert_eq!(claimed, ["handed.T"]);
}

/// The function `name` that does `steps` of a case with its container: a list,
/// which is linked where it is kept as `unknown[]`, or a set, which is copied.
fn case_function(name: &str, steps: &serde_json::Value, is_set: bool) -> String {
    let (container, read, push, inspect) = if is_set {
        (
            "Set",
            "size += items.size;",
            "for (const item of items) items.add(item);",
            "for (const item of items) size += String(item).length;",
        )
    } else {
        (
            "Array",
            "size += items.length;",
            "items.push(...items);",
            "size += items.join().length;",
        )
    };
    let body: String = steps
        .as_array()
        .into_iter()
        .flatten()
        .map(|step| match step.as_str() {
            Some("read") => format!("    {read}\n"),
            Some("push") => format!("    {push}\n"),
            Some("inspect") => format!("    {inspect}\n"),
            Some("keep") => "    kept.push(items);\n".to_owned(),
            _ => format!("    {}(items);\n", step[0].as_str().unwrap_or_default()),
        })
        .collect();
    format!("export function {name}<T>(items: {container}<T>): void {{\n{body}}}\n")
}

/// A list that may hold an element read past its end costs a function its parameter
/// where it hands the list to one that asks what an item holds, not where that one only
/// measures it.
///
/// Planted defect: a call that never counts makes `asked` generic.
#[test]
fn a_list_with_a_missing_element_is_not_handed_to_one_that_inspects() {
    let decided = Decided::of(
        r"
let size = 0;
function inspects<T>(items: T[]): void { size += items.join().length; }
function measures<T>(items: T[]): void { size += items.length; }
export function asked<T>(items: T[]): void { inspects(items); items.push(items[0]); }
export function measured<T>(items: T[]): void { measures(items); items.push(items[0]); }
export function filled<T>(items: T[]): void { inspects(items); items.push(...items); }
",
    );
    let generics = decided.generics();
    assert!(!generics.contains(&"asked<T>".to_owned()), "{generics:?}");
    for name in ["measured<T>", "filled<T>"] {
        assert!(generics.contains(&name.to_owned()), "{name}: {generics:?}");
    }
}

/// The cases that the model of the decision answers too
/// (`proofs/src/Generics.antt`), each as a program.
#[test]
fn a_function_is_generic_as_its_proof_says() {
    let cases: serde_json::Value =
        serde_json::from_str(include_str!("../../../../proofs/cases/generics.json"))
            .unwrap_or_default();
    let mut answers = HashSet::new();
    let mut wrong = Vec::new();
    for case in cases
        .get("cases")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
    {
        let field = |name: &str| case.get(name).unwrap_or(&serde_json::Value::Null);
        let is_set = field("container") == "set";
        let kept = if is_set { "Set<unknown>" } else { "unknown[]" };
        let mut program = format!("let size = 0;\nconst kept: {kept}[] = [];\n");
        for (name, steps) in field("does").as_object().into_iter().flatten() {
            program.push_str(&case_function(name, steps, is_set));
        }
        let asked = format!("{}<T>", field("ask").as_str().unwrap_or_default());
        let generic = Decided::of(&program).generics().contains(&asked);
        let answer = if generic { "generic" } else { "erased" };
        if *field("answer") != answer {
            wrong.push(format!("{}: {answer}\n{program}", field("name")));
        }
        answers.insert(answer);
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert_eq!(answers, HashSet::from(["generic", "erased"]));
}
