//! Values bound at module level: the type read off an initializer, and what a
//! module body evaluates (a value nothing reads is not built, an effect always
//! runs).

use crate::common::{TestResult, ensure, generated_fn};
use crate::{verified_program, verify_node_parity_with};

/// Behaviour, against Node: `const s = new Stack<number>()` at module level is
/// read and called by functions with no annotation on `s`.
///
/// Type preservation, on the same source: the variable has the instance's type.
#[test]
fn inferred_class_instances() -> TestResult {
    let program = verified_program("inferred_class_instances", &[])?;
    ensure(
        program.contains("Stack<f64>") && program.contains("Pair<JsString, f64>"),
        format!("a module variable lost its type arguments:\n{program}"),
    )
}

/// Behaviour, against Node: `const E = Color` is the enum, read by member, by
/// number and by name.
#[test]
fn enum_values() -> TestResult {
    verified_program("enum_values", &[]).map(drop)
}

/// Behaviour, against Node: an object literal inside an entry of `new Map([..])`
/// or an item of `new Set([..])` is the record the type argument names.
///
/// Type preservation, on the same source: the map holds records.
#[test]
fn entry_literals() -> TestResult {
    let program = verified_program("entry_literals", &[])?;
    ensure(
        program.contains("SmeltJsMap<JsString, Item>"),
        format!("the map does not hold records:\n{program}"),
    )
}

/// Behaviour, against Node: the calls, class instances, conversions and errors
/// in initializers nothing reads run once each, in source order.
///
/// Emission, on the same source: tables, regexes, symbols and numbers that no
/// statement of the module body reads are not built there.
#[test]
fn unread_module_values() -> TestResult {
    let program = verified_program("unread_module_values", &[])?;
    let module_body = generated_fn(&program, "main")?;
    for name in [
        "limit",
        "half",
        "names",
        "escapes",
        "digits",
        "counted",
        "mark",
        "unused_numbers",
        "unused_nested",
        "unused_map",
        "unused_set",
        "unused_text",
        "unused_arrow",
    ] {
        for binding in [format!("let {name}:"), format!("let {name} =")] {
            ensure(
                !module_body.contains(&binding),
                format!("`{binding}` builds a value nothing reads:\n{module_body}"),
            )?;
        }
    }
    Ok(())
}

/// Behaviour, against Node: a module `let` nothing assigns again, whose
/// initializer calls a function declared below it, is made once.
///
/// The source types each one `any` or `unknown`, so their slots are dynamic.
#[test]
fn unassigned_let_is_made_once() -> TestResult {
    verified_program("unassigned_let_is_made_once", &[]).map(drop)
}

/// Behaviour, against Node: an object declared at module level is one object,
/// whoever reads it: the module body, a function, a function held by another
/// object, a list of functions, an importer. A write through any of them is
/// seen by the others, and `===` holds between them.
#[test]
fn one_module_value() -> TestResult {
    verified_program(
        "one_module_value",
        &[
            "destructured.ts",
            "erased.ts",
            "exported.ts",
            "function_member.ts",
            "instances.ts",
            "library_objects.ts",
            "list_of_functions.ts",
            "lists.ts",
            "made_by_calls.ts",
            "nested_bindings.ts",
            "read_by_a_function.ts",
            "read_erased.ts",
            "read_exported.ts",
            "read_lists.ts",
            "read_state.ts",
            "records_and_maps.ts",
            "recursive_records.ts",
            "state.ts",
            "typed_store.ts",
            "untyped_members.ts",
            "untyped_settings.ts",
            "untyped_store.ts",
            "written_state.ts",
        ],
    )
    .map(drop)
}

/// Behaviour, against Node: `re.lastIndex` answers what it is where it is read,
/// before a later call that matches with the same `re`.
#[test]
fn last_index_across_calls() -> TestResult {
    verified_program("last_index_across_calls", &[]).map(drop)
}

/// Behaviour, against Node: an exported constant holds what its declared or
/// asserted type does, not only what its literal shows. A string goes into an
/// `unknown[]` of numbers, a property into an `any` object, by an importer,
/// through a default or a namespace import, and the declaring module sees it.
#[test]
fn constants_that_change() -> TestResult {
    verified_program("constants_that_change", &["annotated.ts", "asserted.ts"]).map(drop)
}

/// Behaviour, against Node: a `Map` made at module level is spread, walked and
/// written like any other, and one of untyped values is spread.
#[test]
fn module_maps() -> TestResult {
    verified_program("module_maps", &["maps.ts"]).map(drop)
}

/// `export { count as default }` exports the variable, which changes, and
/// `export default total` the value it has then.
#[test]
fn listed_default_export() -> TestResult {
    verify_node_parity_with("listed_default_export", &["counter.ts", "copied.ts"])
}
