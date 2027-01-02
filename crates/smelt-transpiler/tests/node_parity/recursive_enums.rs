//! A type alias that is part of itself through its containers: `Json`.
//!
//! Such an alias had no Rust type of its own, so what it held was untyped, and most
//! programs that walk one were refused. It is one enum now, named as the alias, whose
//! list and dictionary arms hold the enum again.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Checks that `program` declares the enum `name` with the arms `expected`, in any order.
fn ensure_enum(program: &str, name: &str, expected: &[&str]) -> TestResult {
    let mut arms: Vec<&str> = program
        .lines()
        .skip_while(|line| *line != format!("pub enum {name} {{"))
        .skip(1)
        .take_while(|line| *line != "}")
        .filter_map(|arm| arm.trim().split_once('(')?.1.strip_suffix("),"))
        .collect();
    arms.sort_unstable();
    let mut held = expected.to_vec();
    held.sort_unstable();
    ensure(
        arms == held,
        format!("`{name}` holds {arms:?} and not {held:?}:\n{program}"),
    )
}

/// What `type Json = null | boolean | number | string | Json[] | { [key: string]: Json }`
/// holds: its `null` stays outside the enum.
const JSON: [&str; 5] = [
    "bool",
    "f64",
    "JsString",
    "SmeltList<Option<Json>>",
    "SmeltRecord<JsString, Option<Json>>",
];

/// Behaviour, against Node: a `Json` is parsed, cloned, compared, summed, written to at
/// two depths, printed and made into a text again.
#[test]
fn a_json_value_is_walked_by_its_arms() -> TestResult {
    ensure_enum(
        &verified_program("recursive_json_walks", &[])?,
        "Json",
        &JSON,
    )
}

/// Behaviour, against Node: a `Json` in a field, an optional field, a list, a `Map`, a
/// type argument, a sort and a template; a list stored in two places stays one list.
#[test]
fn a_json_value_stands_in_every_place() -> TestResult {
    ensure_enum(
        &verified_program("recursive_json_places", &[])?,
        "Json",
        &JSON,
    )
}

/// Behaviour, against Node: a `Json` through a class, a generator, an `async` function, a
/// rest pattern, spreads, `Object.fromEntries`, a replacer and `structuredClone`.
#[test]
fn a_json_value_goes_through_every_call() -> TestResult {
    ensure_enum(
        &verified_program("recursive_json_flows", &[])?,
        "Json",
        &JSON,
    )
}

/// Behaviour, against Node: an alias recursive through a `Map` and a `Set`, and one
/// through functions and lists.
#[test]
fn an_alias_holds_itself_in_maps_sets_and_functions() -> TestResult {
    let program = verified_program("recursive_alias_containers", &[])?;
    ensure_enum(
        &program,
        "Graph",
        &[
            "SmeltJsMap<JsString, Option<Graph>>",
            "SmeltJsSet<Option<Graph>>",
        ],
    )?;
    ensure_enum(
        &program,
        "Lazy",
        &[
            "JsString",
            "SmeltList<Lazy>",
            "::std::rc::Rc<dyn Fn() -> Lazy>",
        ],
    )
}

/// Behaviour, against Node: recursion beside literal types, through an object type in
/// place, `reduce` with the alias as an item, and lists that grow while they are linked.
#[test]
fn an_alias_holds_itself_beside_literals() -> TestResult {
    let program = verified_program("recursive_alias_literals", &[])?;
    ensure_enum(&program, "Nested", &["f64", "SmeltList<Nested>"])?;
    ensure_enum(&program, "Css", &["JsString", "SmeltList<Css>"])
}

/// Behaviour, against Node: a value of one recursive alias goes where another one with more
/// arms is expected, in an assignment, a call, an overload, a type argument and a list, and
/// is compared with it.
#[test]
fn a_recursive_alias_goes_into_a_wider_one() -> TestResult {
    let program = verified_program("recursive_alias_two_aliases", &[])?;
    ensure_enum(&program, "A", &["f64", "SmeltList<A>"])?;
    ensure_enum(&program, "B", &["f64", "JsString", "SmeltList<B>"])
}

/// Behaviour, against Node: the same where the wider alias also allows `undefined`, so a
/// dictionary keeps `null` and `undefined` apart when printed and in `JSON.stringify`.
#[test]
fn a_wider_alias_keeps_both_absences() -> TestResult {
    let program = verified_program("recursive_alias_wider", &[])?;
    ensure_enum(&program, "Json", &JSON)?;
    ensure_enum(
        &program,
        "Loose",
        &[
            "bool",
            "f64",
            "JsString",
            "SmeltList<Option<Option<Loose>>>",
            "SmeltRecord<JsString, Option<Option<Loose>>>",
        ],
    )
}

/// Behaviour, against Node: a value 200,000 levels deep, of lists and objects by turns, is
/// built, walked and freed without running out of stack.
#[test]
fn a_deep_value_needs_no_stack() -> TestResult {
    ensure_enum(
        &verified_program("recursive_alias_deep", &[])?,
        "Json",
        &JSON,
    )
}

/// Behaviour, against Node: `{ ...value }` of a union keeps the properties of the arm that
/// is an object. They were lost without an error.
#[test]
fn a_spread_of_a_union_keeps_its_properties() -> TestResult {
    verified_program("spread_of_a_union", &[]).map(drop)
}

/// Behaviour, against Node: an element past the end and a key that is not there are
/// `undefined` beside a stored `null`, where the place they go to has room for both.
#[test]
fn a_missing_element_is_not_a_stored_null() -> TestResult {
    let program = verified_program("missing_element_of_a_nullable_list", &[])?;
    ensure(
        !program.contains("SmeltUnknown"),
        format!("the absences went through an untyped value:\n{program}"),
    )
}

/// Behaviour, against Node: a record that holds functions and itself is called and walked.
/// The functions take any value, so its parts stay untyped, as those of a union that is not
/// part of itself do.
#[test]
fn an_alias_holds_itself_beside_functions() -> TestResult {
    verified_program("recursive_alias_of_functions", &[]).map(drop)
}

/// Behaviour, against Node: `{}` in a slot of `string | File | { .. }` is an object. Read
/// back from an untyped value it was a `File`.
#[test]
fn an_object_beside_a_host_class_is_no_instance_of_it() -> TestResult {
    let program = verified_program("host_objects_beside_records", &[])?;
    ensure_enum(
        &program,
        "Dot",
        &["JsString", "SmeltBlob", "SmeltRecord<JsString, Dot>"],
    )
}

/// Behaviour, against Node: aliases that hold themselves in a tuple, alone, beside a number, in
/// a list and through each other.
#[test]
fn an_alias_holds_itself_in_a_tuple() -> TestResult {
    let program = verified_program("recursive_alias_tuples", &[])?;
    ensure_enum(&program, "Pair", &["f64", "SmeltNested<(Pair, Pair)>"])?;
    ensure_enum(&program, "Link", &["SmeltNested<(f64, Option<Link>)>"])?;
    ensure_enum(&program, "L", &["SmeltList<L>"])?;
    ensure_enum(&program, "Tree", &["(f64, SmeltList<Tree>)"])
}

/// Behaviour, against Node: a write into such a tuple is seen by each name of it.
#[test]
fn a_write_into_a_tuple_of_an_alias_is_shared() -> TestResult {
    verified_program("recursive_alias_tuple_writes", &[]).map(drop)
}

/// Behaviour, against Node: a chain of 200,000 tuples is built, walked and freed, also by the end of the program.
#[test]
fn a_chain_of_tuples_is_walked_and_freed() -> TestResult {
    verified_program("recursive_alias_long_tuples", &[]).map(drop)
}
