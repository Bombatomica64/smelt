//! Typed lists that cross into erased generics, and lists lent `&mut`.

use crate::common::{TestResult, ensure};
use crate::{build_fixture, run_in_zone, verified_program, verify_node_parity};

/// Behaviour, against Node: a typed list passed to a generic function that
/// keeps its type parameter erased is the caller's array (`crate::list_links`):
/// pushes, an index store, `reverse`, `splice` and `length` through the
/// callee, writes from both sides interleaved while the callee keeps the
/// array, one array kept by two callees, the array handed back typed again
/// (`same(g) === g` and a push through it), a callback pushing into the typed
/// side while the callee iterates, a typed `sort` seen by the callee, a list
/// held in a record's field, and lists of records and strings.
///
/// Type preservation, on the same source: each caller list keeps its typed
/// element (`SmeltList<f64>`), every crossing is a link, and the copy that
/// rebuilt the list element by element is gone.
#[test]
fn erased_generic_list_identity() -> TestResult {
    let program = verified_program("erased_generic_list_identity", &[])?;
    for expected in [
        "let mut nums: SmeltList<f64>",
        "pub(crate) fn keep(mut items: SmeltList<SmeltUnknown>)",
        "into_linked_unknown_list(\"number\"",
        "smelt_typed_array_list(",
    ] {
        ensure(
            program.contains(expected),
            format!("expected `{expected}` in the generated program:\n{program}"),
        )?;
    }
    ensure(
        !program.contains("smelt_mut_arg_0: SmeltList<SmeltUnknown> = nums.clone().into_iter()"),
        format!("a crossing still copies the list:\n{program}"),
    )
}

/// A documented Smelt divergence, not Node parity: Node prints `3` twice,
/// keeping the string in the caller's `number[]`. Smelt's typed list holds
/// numbers, so the erased side keeps the string and the typed side's next use
/// throws the catchable `TypeError` naming both kinds, as a union arm the
/// static type excludes does (`union_arm_typed_assignment_throws`).
#[test]
fn erased_generic_list_foreign_value_throws() -> TestResult {
    let (_, project) = build_fixture("erased_generic_list_foreign_value", &[])?;
    run_in_zone(
        &project,
        "erased_generic_list_foreign_value",
        smelt_stdlib::NODE_PROFILE_TIMEZONE,
        "erased side 3\ntyped side threw true Smelt list cast: expected number, got string\n",
    )
}

/// Behaviour, against Node: a typed read directly inside a `try`, after erased
/// code put a string in the list, lands in that `try` (`catch`, `finally`, a
/// nested `try`, a loop whose call comes on the back edge, a closure call, an
/// `await`, a field, an erased store). Each case uses the element as a number,
/// so Node throws a `TypeError` there too.
/// Type preservation, on the same source: the lists stay `SmeltList<f64>`, and
/// the check reports its error as a `Result`, never through a caught panic.
#[test]
fn list_read_in_try() -> TestResult {
    let program = verified_program("list_read_in_try", &[])?;
    for expected in ["match smelt_list_check(&xs)", "items: SmeltList<f64>"] {
        ensure(
            program.contains(expected),
            format!("expected `{expected}` in the generated program:\n{program}"),
        )?;
    }
    ensure(
        !program.contains("smelt_catch_panic(|| smelt_list_check"),
        format!("a list check runs under `smelt_catch_panic`:\n{program}"),
    )
}

/// The same documented divergence as `erased_generic_list_foreign_value_throws`,
/// for every kind of read: Node keeps the string and goes on, Smelt throws, and
/// the `try` the read stands in catches it. A list that is only compared,
/// inspected for its kind or stored is not read, so nothing throws.
#[test]
fn list_foreign_read_in_try() -> TestResult {
    let (_, project) = build_fixture("list_foreign_read_in_try", &[])?;
    let caught = [
        "index",
        "length",
        "cell",
        "optional index",
        "optional length",
        "destructure",
        "spread",
        "spread call",
        "for of",
        "entries",
        "map",
        "set",
        "sort",
        "push",
        "pop",
        "condition",
        "template",
        "nested join",
        "nested string",
        "nested flat",
        "json",
        "clone",
        "field",
        "undefined at null",
    ]
    .map(|read| format!("{read} caught\n"))
    .concat();
    run_in_zone(
        &project,
        "list_foreign_read_in_try",
        smelt_stdlib::NODE_PROFILE_TIMEZONE,
        &format!("{caught}identity kept true object true false\nstored kept 2\n"),
    )
}

/// Behaviour, against Node: erased code writes `undefined`, `null` or another
/// record into a list of records. The write goes through, and the first typed
/// read of a missing record throws into the `try` it stands in.
/// Type preservation, on the same source: the list keeps its record type.
#[test]
fn list_missing_record_in_try() -> TestResult {
    let program = verified_program("list_missing_record_in_try", &[])?;
    ensure(
        program.contains("users: SmeltList<User>"),
        format!("the list lost its element type:\n{program}"),
    )
}

/// Behaviour, against Node: `undefined` written by erased code, or a slot it
/// left empty, is held by an element type that has a place for it and throws at
/// the typed use of one that has none.
/// Type preservation, on the same source: each list keeps its element type.
#[test]
fn list_undefined_element() -> TestResult {
    let program = verified_program("list_undefined_element", &[])?;
    for expected in ["xs: &mut SmeltList<JsString>", "SmeltList<SmeltList<f64>>"] {
        ensure(
            program.contains(expected),
            format!("expected `{expected}` in the generated program:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: a function hands its own list parameter to a callee
/// of a wider list, in a `try` and to a callee that throws, and the writes made
/// before the throw are the caller's.
#[test]
fn list_param_to_wider_callee() -> TestResult {
    let program = verified_program("list_param_to_wider_callee", &[])?;
    ensure(
        program.contains("fn both(mut xs: &mut SmeltList<f64>)"),
        format!("the caller's list lost its element type:\n{program}"),
    )
}

/// Behaviour, against Node: `structuredClone`, `JSON.stringify`, `flat`,
/// `String` and a spread, each right after erased code wrote to the list, see
/// the write.
#[test]
fn list_whole_reads_after_link() -> TestResult {
    verified_program("list_whole_reads_after_link", &[]).map(drop)
}

/// Behaviour, against Node: a list held in a field of a record or a class
/// local, passed to a generic function that lifts `T`, is pushed in place.
/// Type preservation, on the same source: the callee keeps its Rust generic
/// and the field is borrowed `&mut` from a `mut` binding, never copied.
#[test]
fn list_field_borrowed_mutably() -> TestResult {
    let program = verified_program("list_field_borrowed_mutably", &[])?;
    for expected in [
        "fn push_via<T:",
        "let mut box_: Box_",
        "push_via(&mut box_.items, 5.0)",
        "push_via(&mut bag.items,",
    ] {
        ensure(
            program.contains(expected),
            format!("expected `{expected}` in the generated program:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: every mutator applied to a typed list through a
/// cast (`(nums as unknown[]).push(7)`), through a generic that keeps its `T`
/// erased, and through an `unknown[]` parameter, with arguments and
/// comparators that read the same list; then the same on the list itself. An
/// argument that reads the list while it is mutably borrowed panics.
///
/// Type preservation, on the same source: the caller's list stays
/// `SmeltList<f64>`, and a comparator that reads no list sorts in place, with
/// no copy.
#[test]
fn list_mutators_through_links() -> TestResult {
    let program = verified_program("list_mutators_through_links", &[])?;
    for expected in [
        "SMELT_GLOBAL_NUMS_0: ::std::cell::RefCell<SmeltList<f64>>",
        "into_linked_unknown_list(\"number\"",
        "smelt_sorted.sort_by(",
        "items.borrow_mut().sort_by(",
    ] {
        ensure(
            program.contains(expected),
            format!("expected `{expected}` in the generated program:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: lists of functions, of tuples holding a function,
/// of lists of functions, of functions with an optional parameter and of
/// throwing functions, passed to generics that keep `T` erased: pushes from
/// both sides, `reverse`, the list handed back, `===` and `indexOf` of a
/// function read back, and a function erased code wrote.
///
/// Type preservation, on the same source: every caller list keeps its callable
/// type, and a function comes back through its recorded origin, one conversion
/// per callable type.
#[test]
fn function_list_identity() -> TestResult {
    let program = verified_program("function_list_identity", &[])?;
    for expected in [
        "let mut handlers: SmeltList<::std::rc::Rc<dyn Fn(f64) -> f64>>",
        "routes: SmeltList<(::std::rc::Rc<dyn Fn(f64) -> f64>, JsString)>",
        "groups: SmeltList<SmeltList<::std::rc::Rc<dyn Fn(f64) -> f64>>>",
        "into_linked_unknown_list(\"function\"",
    ] {
        ensure(
            program.contains(expected),
            format!("expected `{expected}` in the generated program:\n{program}"),
        )?;
    }
    ensure(
        program
            .matches("impl SmeltFromUnknown for ::std::rc::Rc<dyn Fn(f64) -> f64>")
            .count()
            == 1,
        format!("one inbound conversion per callable type:\n{program}"),
    )
}

/// Behaviour, against Node: an inner list of a linked list is the same array
/// on both sides, written through either.
/// Type preservation, on the same source: the outer list stays `number[][]`.
#[test]
fn nested_list_identity() -> TestResult {
    let program = verified_program("nested_list_identity", &[])?;
    ensure(
        program.contains("let rows: SmeltList<SmeltList<f64>>"),
        format!("the nested list lost its type:\n{program}"),
    )
}

/// Behaviour, against Node: hono's `compose(middleware)`, a list of tuples
/// holding a `Function`, passed where the element is a union, and lists of
/// `Error` and `Function` mutated through `unknown[]` and a generic.
/// Type preservation, on the same source: the tuple keeps its shape, and only
/// the `Function` and the `unknown` the source declares are erased.
#[test]
fn carrier_element_list_identity() -> TestResult {
    let program = verified_program("carrier_element_list_identity", &[])?;
    ensure(
        program.contains(
            "let mut list: SmeltList<((SmeltUnknown, SmeltUnknown), SmeltRecord<JsString, JsString>)>",
        ),
        format!("the tuple list lost its type:\n{program}"),
    )
}

/// Behaviour, against Node: lists of `Date`, `bigint`, `symbol`, `RegExp`,
/// `Map`, `Set` and `Uint8Array`, pushed to by a generic that keeps `T` erased
/// while the caller pushes too; an element read back is the same object.
/// Type preservation, on the same source: each list keeps its element type.
#[test]
fn host_element_list_identity() -> TestResult {
    let program = verified_program("host_element_list_identity", &[])?;
    for expected in [
        "dates: SmeltList<SmeltDate>",
        "into_linked_unknown_list(\"bigint\"",
    ] {
        ensure(
            program.contains(expected),
            format!("expected `{expected}` in the generated program:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: `unshift` and `splice` through a cast, on fields
/// and elements, with spreads of lists of another element type, strings and
/// sets, and with elements narrower than the list's.
/// Type preservation, on the same source: the cast list stays `number[]`.
#[test]
fn list_insert_forms() -> TestResult {
    let program = verified_program("list_insert_forms", &[])?;
    ensure(
        program.contains("nums: SmeltList<f64>"),
        format!("the cast list lost its type:\n{program}"),
    )
}

/// Behaviour, against Node: a comparator that reads the list being sorted,
/// through its parameters, an object's `toString` or an index.
/// Type preservation, on the same source: the lists keep their element types,
/// and a comparator of scalars still sorts in place.
#[test]
fn list_sort_reading_comparators() -> TestResult {
    let program = verified_program("list_sort_reading_comparators", &[])?;
    for expected in ["nodes: SmeltList<", "ranks.borrow_mut().sort_by("] {
        ensure(
            program.contains(expected),
            format!("expected `{expected}` in the generated program:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: a typed list handed to a slot whose type is a union
/// with a list arm (`PropertyKey | T[]`, `string | unknown[] | null`, an
/// optional), or to an `unknown` the callee narrows to a list, is the caller's
/// array; a callee with its own Rust generic included.
/// Type preservation, on the same source: the callee stays generic and each
/// caller list keeps its element type.
#[test]
fn union_arm_list_identity() -> TestResult {
    let program = verified_program("union_arm_list_identity", &[])?;
    for expected in [
        "fn grow<T: ",
        "names: SmeltList<JsString>",
        "flags: SmeltList<bool>",
    ] {
        ensure(
            program.contains(expected),
            format!("expected `{expected}` in the generated program:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: the same in a program where the union slot is the
/// only reason to link lists, so finding it decides whether the program does.
/// Type preservation, on the same source: the list keeps its element type.
#[test]
fn union_arm_list_alone() -> TestResult {
    let program = verified_program("union_arm_list_alone", &[])?;
    ensure(
        program.contains("names: SmeltList<JsString>"),
        format!("the list lost its type:\n{program}"),
    )
}

/// Behaviour, against Node: lists whose element is a union the source spells
/// (scalars, records, a list arm, an optional union), written through a generic
/// and through `unknown[]`.
/// Type preservation, on the same source: the lists keep the union's enum.
#[test]
fn union_element_list_identity() -> TestResult {
    let program = verified_program("union_element_list_identity", &[])?;
    ensure(
        program.contains("shapes: SmeltList<SmeltUnion"),
        format!("the union list lost its type:\n{program}"),
    )
}

/// Behaviour, against Node: an inner list that already holds `unknown` is the
/// same array through every handle of the list that holds it.
/// Type preservation, on the same source: the outer list stays `unknown[][]`,
/// a list of lists.
#[test]
fn erased_inner_list_identity() -> TestResult {
    let program = verified_program("erased_inner_list_identity", &[])?;
    for expected in [
        "rows: SmeltList<SmeltList<SmeltUnknown>>",
        "smelt_value.into_shared_unknown()",
    ] {
        ensure(
            program.contains(expected),
            format!("expected `{expected}` in the generated program:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: record lists inside a value an `unknown` parameter
/// walks are linked where the callee narrows them, empty ones included.
/// Linking asks only what the element type is called: building an empty record
/// to find out threw a `TypeError` the program never caused.
///
/// Type preservation, on the same source: the caller's list keeps its records.
#[test]
fn record_list_mapped_through_unknown() -> TestResult {
    let program = verified_program("record_list_mapped_through_unknown", &[])?;
    ensure(
        program.contains("SMELT_GLOBAL_USERS_0: ::std::cell::RefCell<SmeltList<User>>"),
        format!("`users` stays a list of `User`:\n{program}"),
    )
}

/// Behaviour, against Node: a record list and a number list handed on in one
/// `...args: unknown[]` are each linked where they are narrowed, and a
/// comparator reads the caller's records through them.
///
/// Type preservation, on the same source: the caller's list keeps its records.
#[test]
fn record_list_compared_through_unknown() -> TestResult {
    let program = verified_program("record_list_compared_through_unknown", &[])?;
    ensure(
        program.contains("source: SmeltList<Person>"),
        format!("`source` stays a list of `Person`:\n{program}"),
    )
}

/// Behaviour, against Node: a typed list given to a generic function that is a
/// value (`const add = <T>(list: T[], item: T) => ..` in a block) is the caller's
/// array there too, also when the value is kept in a list or called in a `try`.
///
/// Type preservation, on the same source: the caller's list keeps its element type.
#[test]
fn a_generic_function_value_writes_the_callers_list() -> TestResult {
    let program = verified_program("generic_function_value_list", &[])?;
    ensure(
        program.contains("numbers: SmeltList<f64>"),
        "the caller's list holds numbers",
    )
}

/// Behaviour, against Node: an array, `Map`, `Set`, dictionary or tuple inside
/// other containers is the same object through `any`, however deep it is. Before,
/// the second one inside an array was a copy, and a write to it was lost.
#[test]
fn a_container_inside_another_is_the_same_through_any() -> TestResult {
    verify_node_parity("nested_containers_as_any")?;
    verify_node_parity("nested_containers_through_generic")?;
    verify_node_parity("shared_tuple_nested")
}
