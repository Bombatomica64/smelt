//! Callbacks, conversions and getters that change the collection they are
//! called over.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: a callback that adds to, removes from, stores into
/// or empties the list an array method runs it on. The method reads the length
/// once, reads an element when its turn comes and skips a removed index (`map`,
/// `filter`, `some`, `every`, `reduce`, `reduceRight`, `flatMap`, `forEach`)
/// or reads it as `undefined` (`find` and its kin); `Array.from(xs, f)`,
/// `for..of` and `entries()` go on while the list has an element; `sort`
/// orders a copy and stores it back.
///
/// Type preservation, on the same source: the lists stay `SmeltList<f64>`, and
/// a released walk reads them through `visit_slots`/`visit_entries`.
#[test]
fn callbacks_change_their_list() -> TestResult {
    let program = verified_program("callbacks_change_their_list", &[])?;
    for expected in [
        ": SmeltList<f64> = ",
        ".visit_slots()",
        ".visit_entries()",
        ".iterate_entries()",
    ] {
        ensure(
            program.contains(expected),
            format!("expected `{expected}` in the generated program:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: an element whose own `toString`, `toJSON` or getter
/// changes the list it is read from, in a template, `String(..)`, `join`,
/// `JSON.stringify`, a store, a `push` and a destructuring.
#[test]
fn conversions_change_their_list() -> TestResult {
    verified_program("conversions_change_their_list", &[]).map(drop)
}

/// Behaviour, against Node: `for..of` and `forEach` over a `Map` and a `Set`
/// whose body adds, deletes and replaces entries: an added entry is visited, a
/// deleted one is not. `forEach` takes an inline or a named callback of one,
/// two or three parameters.
///
/// Type preservation, on the same source: a named callback is called with the
/// value and the key at their own types, and a generic function that walks a
/// `Map<string, T>` keeps its `T`.
#[test]
fn callbacks_change_their_collection() -> TestResult {
    let program = verified_program("callbacks_change_their_collection", &[])?;
    ensure(
        program.contains("let mut __for_each_entry: (JsString, f64)"),
        format!("the entries of a `Map<string, number>` are not typed:\n{program}"),
    )?;
    ensure(
        program.contains("(m: &SmeltJsMap<JsString, T>, keep: &F0) -> SmeltList<T>"),
        format!("the generic walk of a `Map` lost its type parameter:\n{program}"),
    )
}

/// Behaviour, against Node: a function that assigns or changes a variable of
/// its caller, called with that variable, a field or an element of it, on it,
/// or through it. The argument is the value from before the call.
///
/// Type preservation, on the same source: the value read before the call is
/// bound at the variable's own type.
#[test]
fn callbacks_change_captured_variables() -> TestResult {
    let program = verified_program("callbacks_change_captured_variables", &[])?;
    ensure(
        program.contains(": f64 = (*smelt_capture_n.borrow());"),
        format!("the variable is not read before the call:\n{program}"),
    )
}

/// Behaviour, against Node: a field read through one name of an object, in a
/// statement that stores into the same object through another: in the closure,
/// function or method it calls, or itself. The other name is a second
/// variable or parameter, a wider type, a list's element or a field.
///
/// On the same source: the read lets go of the object at once, and one in a
/// statement that stores nothing stays as it was.
#[test]
fn aliased_record_reads() -> TestResult {
    let program = verified_program("aliased_record_reads", &[])?;
    for expected in [
        "{ let smelt_field = w.0.borrow().n.clone(); smelt_field }",
        "+ v.0.borrow().n.clone();",
    ] {
        ensure(
            program.contains(expected),
            format!("expected `{expected}` in the generated program:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: a parameter that closures capture is one variable,
/// whoever writes it and when: the function, a closure, or a closure nested
/// deeper whose own parameters have the same names. In functions, methods,
/// static, async and generator methods, and constructors.
///
/// Type preservation, on the same source: an alias of the capture names the
/// parameter's one cell and holds no copy of its value.
#[test]
fn captured_parameter_cells() -> TestResult {
    let program = verified_program("captured_parameter_cells", &[])?;
    ensure(
        program.contains(
            "let smelt_capture_smelt_captured_closure_arg_0 = smelt_capture_closure_arg_0.clone();",
        ),
        format!("the closure does not share the parameter's cell:\n{program}"),
    )
}

/// A callback that cannot reach the list keeps the walk that borrows it once
/// for the whole method, and the program carries none of the walks that do not.
#[test]
fn callbacks_that_only_read_keep_the_borrow() -> TestResult {
    let program = verified_program("callbacks_read_their_list", &[])?;
    for expected in [
        ".iter().enumerate().map(",
        ".filter_map(|(smelt_index, smelt_item)|",
        ".iter().enumerate().fold(",
        ".iter().enumerate().find_map(",
        ".any(|(smelt_index, smelt_item)|",
    ] {
        ensure(
            program.contains(expected),
            format!("expected `{expected}` in the generated program:\n{program}"),
        )?;
    }
    for released in ["visit_slots", "visit_entries", "iterate_entries"] {
        ensure(
            !program.contains(released),
            format!("`{released}` in a program whose callbacks reach no list:\n{program}"),
        )?;
    }
    Ok(())
}

/// Rule: a list read from a record or an object is the list that is stored there,
/// so a push through its name writes nothing back.
///
/// Behaviour, against Node: the name may hold a list from one of two places, and
/// the place may hold another list by the time of the push.
#[test]
fn a_push_through_a_name_leaves_the_place_it_was_read_from() -> TestResult {
    verified_program("list_read_then_pushed", &[]).map(drop)
}
