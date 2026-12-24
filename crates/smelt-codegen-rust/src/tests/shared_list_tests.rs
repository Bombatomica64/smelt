//! Which lists of a program pay for one array being seen at two element types
//! (`crate::list_links`), read from the generated text. What the links do is
//! pinned by the parity fixtures of `smelt-transpiler`.

use super::source_for;

/// Two classes and a loop over a `number[]` beside them.
const DECLARATIONS: &str = r"
class Animal { name = 'a'; }
class Dog extends Animal { tricks = 1; }
function add(xs: Animal[]): void { xs.push(new Animal()); }
export function sums(xs: number[], n: number): number {
  let total = 0;
  for (let i = 0; i < xs.length; i++) { total += xs[i]; }
  xs[0] = total;
  xs.push(n);
  xs.pop();
  xs.length = n;
  try { total += xs[1]; } catch { total = 0; }
  return total;
}
";

/// The generated function named `name` of `source`.
fn function<'a>(source: &'a str, name: &str) -> &'a str {
    let start = source
        .find(&format!("fn {name}("))
        .unwrap_or_else(|| panic!("no `{name}` in:\n{source}"));
    let rest = &source[start..];
    let end = rest.find("\n}\n").unwrap_or(rest.len());
    &rest[..end]
}

/// Cost requirement: a link is paid for by element type. A `number[]` loop in a
/// program that links only `Dog[]` to `Animal[]` is the text it is in a program
/// that links nothing.
#[test]
fn a_list_of_another_element_type_pays_nothing() {
    let plain = source_for(&format!(
        "{DECLARATIONS}\nexport function use(xs: Animal[]): void {{ add(xs); }}"
    ));
    let linked = source_for(&format!(
        "{DECLARATIONS}\nexport function use(xs: Dog[]): void {{ add(xs); }}"
    ));
    assert!(!plain.contains("smelt_list_link"), "{plain}");
    assert!(
        linked.contains("smelt_list_link::<Dog, Animal>"),
        "{linked}"
    );
    let loop_text = function(&plain, "sums");
    assert!(loop_text.contains("xs"), "no `sums` in:\n{plain}");
    assert_eq!(loop_text, function(&linked, "sums"));
}

/// Cost requirement: the runtime asks whether a list is linked only at the
/// element types some list is linked at, so any other list is read as in a
/// program without links. A type parameter may stand for any type, and so may
/// an element of an erased view.
#[test]
fn only_the_linked_element_types_ask_for_their_group() {
    let test = |program: &str| {
        let source = source_for(&format!("{DECLARATIONS}\n{program}"));
        let start = source
            .find("fn smelt_list_may_link<T: 'static>() -> bool {")
            .unwrap_or_else(|| panic!("no `smelt_list_may_link` in:\n{source}"));
        source[start..]
            .lines()
            .next()
            .unwrap_or_default()
            .to_owned()
    };
    let typed = test("export function use(xs: Dog[]): void { add(xs); }");
    for linked in ["TypeId::of::<Animal>()", "TypeId::of::<Dog>()"] {
        assert!(typed.contains(linked), "{typed}");
    }
    assert!(!typed.contains("f64"), "{typed}");
    let generic = test(
        "export function grow<T>(xs: T[], x: T | null): void { const wide: (T | null)[] = xs; wide.push(x); }",
    );
    assert!(generic.ends_with("{ true }"), "{generic}");
    let erased = test(
        "export function use(xs: Dog[], ns: number[]): void { add(xs); (ns as unknown[]).push(1); }",
    );
    assert!(erased.ends_with("{ true }"), "{erased}");
}

/// No link where nobody could tell: the callee only reads the list, or the list
/// was built on the spot.
#[test]
fn a_list_only_read_or_moved_is_not_linked() {
    let source = source_for(
        r"
class Animal { name = 'a'; }
class Dog extends Animal { tricks = 1; }
function first(xs: Animal[]): string { return xs[0].name; }
function made(): Animal[] { const dogs: Dog[] = [new Dog()]; return dogs; }
export function main(dogs: Dog[]): string { return first(dogs) + made()[0].name; }
",
    );
    assert!(!source.contains("smelt_list_link"), "{source}");
}

/// A callee that writes the list gets a view of it, however it is reached.
#[test]
fn a_list_somebody_else_writes_is_linked() {
    let source = source_for(
        r"
class Animal { name = 'a'; }
class Dog extends Animal { tricks = 1; }
export function main(dogs: Dog[]): number {
  const add = (xs: Animal[]): void => { xs.push(new Animal()); };
  add(dogs);
  return dogs.length;
}
",
    );
    assert!(
        source.contains("smelt_list_link::<Dog, Animal>"),
        "{source}"
    );
}

/// Nor where the list built on the spot is held in an optional, chosen by a
/// branch, while one a caller holds is linked there too.
#[test]
fn an_optional_list_is_linked_only_when_somebody_holds_it() {
    let program = |list: &str| {
        source_for(&format!(
            r"
class Animal {{ name = 'a'; }}
class Dog extends Animal {{ tricks = 1; }}
export function main(dogs: Dog[], some: boolean): Animal[] | undefined {{
  const chosen: Dog[] | undefined = some ? {list} : undefined;
  return chosen;
}}
"
        ))
    };
    let built = program("[new Dog()]");
    assert!(!built.contains("smelt_list_link::<"), "{built}");
    let held = program("dogs");
    assert!(held.contains("smelt_list_link::<Dog, Animal>"), "{held}");
}

/// Behaviour the text decides: the value of an assignment to a module variable
/// is the list assigned, so it has two names however it was built.
#[test]
fn the_value_of_a_module_assignment_is_the_list_assigned() {
    let source = source_for(
        r"
class Animal { name = 'a'; }
class Dog extends Animal { tricks = 1; }
let kept: Animal[] = [];
export function main(): number {
  const built: Dog[] = [new Dog()];
  const dogs: Dog[] = (kept = built);
  kept.push(new Animal());
  return dogs.length;
}
",
    );
    assert!(
        source.contains("smelt_list_link::<Dog, Animal>"),
        "{source}"
    );
}

/// A link needs a way back for a value made at the wide type. A record has none
/// where only the narrow type is seen at the wide one through a view, at any
/// depth of the element, so such lists stay copies; two records the program sees
/// at each other are one array.
#[test]
fn records_without_a_view_back_are_not_linked() {
    let program = |wide: &str, element: &str, value: &str| {
        source_for(&format!(
            r"
interface Narrow {{ a: number; b?: string; }}
interface Wide {{ {wide} }}
export function other(row: Wide): Narrow {{ return row; }}
export function main(rows: {n}[]): number {{
  const seen: {w}[] = rows;
  seen.push({value});
  return rows.length;
}}
",
            n = element.replace('_', "Narrow"),
            w = element.replace('_', "Wide"),
        ))
    };
    for (element, value) in [
        ("_", "{ a: 1 }"),
        ("(_ | null)", "null"),
        ("_[]", "[{ a: 1 }]"),
        ("[_, number]", "[{ a: 1 }, 2]"),
    ] {
        let one_way = program("a: number;", element, value);
        assert!(
            !one_way.contains("smelt_list_link::<"),
            "{element}:\n{one_way}"
        );
    }
    let both_ways = program("a: number; b?: string;", "_", "{ a: 1 }");
    assert!(
        both_ways.contains("smelt_list_link::<Narrow, Wide>"),
        "{both_ways}"
    );
}
