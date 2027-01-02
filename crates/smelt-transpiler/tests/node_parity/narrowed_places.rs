//! Places a test or an assignment narrowed: what an operator, a conversion or a
//! print reads there.

use crate::common::{TestResult, ensure, generated_fn};
use crate::{verified_program, verify_decided_difference, verify_node_parity};

/// `o.v += 1`, `o.v++` and the other compound writes read the place at the type
/// the tests around it leave, for a property, an element, an entry, a private and
/// a static field and a module variable. `o.v += 1` on a `number | string` that
/// holds `3` printed `31`.
///
/// Type preservation, on the same source: the narrowed write adds two numbers
/// and erases nothing.
#[test]
fn a_compound_write_reads_the_narrowed_type() -> TestResult {
    let program = verified_program("narrowed_property_writes", &[])?;
    let function = generated_fn(&program, "add")?;
    ensure(
        !function.contains("SmeltUnknown"),
        format!("`add` adds numbers:\n{function}"),
    )?;
    verify_node_parity("narrowed_place_writes")?;
    verify_node_parity("narrowed_absent_writes")?;
    verify_node_parity("narrowed_write_order")
}

/// A union read whole at one place and narrowed to an arm at another, in either
/// order, also where functions declare types of the same names and read them
/// before they are declared.
///
/// Type preservation, on the same source: each narrowed read takes its one arm.
#[test]
fn a_union_read_whole_still_narrows_elsewhere() -> TestResult {
    let program = verified_program("whole_then_narrowed_reads", &[])?;
    for (name, arms) in [
        ("whole_first", ["Line"].as_slice()),
        ("narrowed_first", ["Text", "Dot"].as_slice()),
    ] {
        let function = generated_fn(&program, name)?;
        ensure(
            arms.iter()
                .all(|arm| function.contains(&format!(": {arm};"))),
            format!("`{name}` reads {arms:?} as themselves:\n{function}"),
        )?;
    }
    Ok(())
}

/// After `o.v = "s"` TypeScript reads `o.v` as a string. Another name of the same
/// object may have stored a number or a list there since: `String()`, a template,
/// `console.log`, `===` and a slot of the declared type take whatever is there.
#[test]
fn a_reassigned_place_reads_as_what_it_holds() -> TestResult {
    verify_node_parity("reassigned_reads")?;
    verify_node_parity("reassigned_object_reads")
}

/// `xs[o.v]` after `o.v = 1`: whatever takes the element, the index is a number.
///
/// Type preservation, on the same source: nothing is erased to find an element.
#[test]
fn a_reassigned_place_finds_an_element() -> TestResult {
    let program = verified_program("narrowed_read_indexes", &[])?;
    let function = generated_fn(&program, "logged")?;
    ensure(
        function.contains(": f64 = match") && !function.contains("SmeltUnknown"),
        format!("the index is read as a number:\n{function}"),
    )
}

/// A place a test or an assignment narrowed, then changed through a second name,
/// reads what is there now wherever any value of the declared type will do: a
/// property, an optional one, a generic record's, a list element,
/// an entry and a private field. Where nothing changed it, `o[0] + 1` adds numbers.
///
/// Type preservation, on the same source: no read erases the value it hands on.
#[test]
fn a_tested_place_reads_as_what_it_holds() -> TestResult {
    let program = verified_program("narrowed_read_places", &[])?;
    for name in ["property", "generic", "listed", "entry", "add"] {
        let function = generated_fn(&program, name)?;
        ensure(
            !function.contains("SmeltUnknown"),
            format!("`{name}` erases nothing:\n{function}"),
        )?;
    }
    verify_node_parity("narrowed_read_uses")?;
    verify_node_parity("narrowed_read_equality")
}

/// `console.log(xs[i])`, with and without `!`, after a test found a number and a
/// second name stored a text: it prints the text, for a list as for a record,
/// whose key is written either way. `xs[0].toFixed(1)` needs the number and throws a
/// `TypeError`.
///
/// Type preservation, on the same source: nothing is erased to be printed.
#[test]
fn a_tested_element_prints_as_what_it_holds() -> TestResult {
    let program = verified_program("narrowed_read_printing", &[])?;
    for name in ["list", "record", "dotted"] {
        let function = generated_fn(&program, name)?;
        ensure(
            !function.contains("SmeltUnknown"),
            format!("`{name}` erases nothing:\n{function}"),
        )?;
    }
    Ok(())
}

/// `d[k] ?? 7`, `||` and `&&` after a test found the entry or the item, where a
/// second name removed it since: they choose by `undefined`, as Node does.
#[test]
fn a_tested_entry_that_is_gone_takes_the_default() -> TestResult {
    verify_node_parity("narrowed_read_removed")
}

/// `o.v += 1` after a test that found a number, where another name put a text
/// there since: every operator is the one of the member the place holds, as in
/// JavaScript (`"4" + 1` is `"41"`, `"4" - 1` is `3`).
#[test]
fn a_compound_write_uses_the_member_the_place_holds() -> TestResult {
    verify_node_parity("narrowed_compound_operators")?;
    verify_node_parity("narrowed_object_appends")
}

/// `Base | Derived` in a compound write and in text: a `Derived` has the rule of
/// `Derived`, whichever of the two the union names first.
#[test]
fn a_subclass_arm_uses_its_own_conversions() -> TestResult {
    verify_node_parity("subclass_union_arms")
}

/// `o.v++` on a `bigint` where another name stored a number adds to that number.
/// Where it stored text, the step gives a number that `bigint | string` has no
/// arm for: a `TypeError`, as for every write of a value outside the declared
/// type. It did not compile.
#[test]
fn a_bigint_step_uses_the_member_the_place_holds() -> TestResult {
    verify_node_parity("bigint_steps")?;
    verify_decided_difference("bigint_text_step")
}

/// `static size: number | string = 1` has storage of its declared type: it had
/// the type of `1`, and a later `C.size = "4"` stored the number `4`.
#[test]
fn a_mutable_static_holds_its_declared_type() -> TestResult {
    verify_node_parity("static_declared_types")
}

/// A union member compared with a primitive, and turned into text.
#[test]
fn a_union_member_compares_and_converts() -> TestResult {
    verify_node_parity("union_member_text")?;
    verify_node_parity("tuple_element_reads")
}

/// A test of the first element of a tuple narrows the second: the number is added
/// to, and not written after the text of the other tuple. Tuples and objects with
/// members named by numbers that nothing tests are read as they are declared.
#[test]
fn an_element_tells_the_tuples_of_a_union_apart() -> TestResult {
    verify_node_parity("tuples_told_apart_by_an_element")
}

/// `==` and `===` over a union with a `symbol` arm: each arm keeps its own rule,
/// and a symbol equals itself alone.
///
/// Type preservation, on the same source: no comparison erases its operands.
#[test]
fn a_union_with_a_symbol_arm_compares_by_arm() -> TestResult {
    let program = verified_program("loose_equality_symbols", &[])?;
    let function = generated_fn(&program, "compare")?;
    ensure(
        !function.contains("smelt_js_loose_eq") && !function.contains("js_strict_eq"),
        format!("the comparisons are typed:\n{function}"),
    )
}

/// Behaviour, against Node: after an `if`, a `switch`, a loop or a `try` that
/// assigns a narrowed local, and at the start of a loop's next pass, the local
/// is what any path left there, not what it was narrowed to before. A block's
/// own local of the same name is another one.
///
/// Type preservation: a local only given values of the type it is narrowed to
/// keeps it, so a number stays a number.
#[test]
fn a_narrowed_local_is_what_any_branch_left() -> TestResult {
    let program = verified_program("joined_narrowings", &[])?;
    let keeps = generated_fn(&program, "keeps")?;
    ensure(
        !keeps.contains("SmeltUnknown") && !keeps.contains("SmeltUnion"),
        format!("`keeps` counts in numbers alone:\n{keeps}"),
    )
}

/// Behaviour, against Node: a loop that gives each item, or a part of a
/// destructured value, to a narrowed local leaves any value of its declared type
/// there.
///
/// Type preservation: what the head of a loop reads once keeps the narrowed type,
/// whatever the body assigns after it.
#[test]
fn a_narrowed_local_is_what_a_loop_visits() -> TestResult {
    let program = verified_program("reassigned_targets", &[])?;
    for name in ["visited", "spelled"] {
        let body = program
            .split_once(&format!("fn {name}("))
            .and_then(|(_, rest)| rest.split_once("\n}"))
            .map(|(body, _)| body)
            .ok_or_else(|| format!("no function `{name}` in:\n{program}"))?;
        ensure(
            !body.contains("SmeltUnknown"),
            format!("`{name}` erases what its loop visits in:\n{body}"),
        )?;
    }
    Ok(())
}
