//! Values of no static type: `Any` and `object`.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against `CPython`: an `int`, `float`, `bool`, `str`, `None` and a
/// large `int` in an `Any` slot, printed, formatted (with a spec too), compared, tested for
/// truth, added, ordered and raising; a list, a dict, an instance and a
/// function stored as themselves, so a later change shows through both names;
/// an instance of a subclass; a dataclass field; and a value read back at a
/// declared type, which raises `TypeError` where that type cannot hold it.
///
/// Type preservation: a dynamic value is the Python value and never the erased
/// JavaScript one, and the typed names around it keep their types.
///
/// Planted defect (2026-12-22, restored after): a container converted by kind
/// on its way into the slot loses the item appended afterwards.
#[test]
fn dynamic_values() -> TestResult {
    let program = verified_program("any_values")?;
    for name in [
        "scalars",
        "arithmetic",
        "objects",
        "functions",
        "reads",
        "make",
    ] {
        let body = generated_fn(&program, name)?;
        ensure(
            !body.contains("nknown"),
            format!("a dynamic value reached the erased runtime:\n{body}"),
        )?;
    }
    let body = generated_fn(&program, "containers")?;
    ensure(
        !body.contains("nknown"),
        format!("a container reached the erased runtime:\n{body}"),
    )?;
    for typed in ["SmeltList<SmeltPyInt>", "SmeltPyValue"] {
        ensure(body.contains(typed), format!("missing `{typed}`:\n{body}"))?;
    }
    Ok(())
}

/// A generic function called with `T = Any` is instantiated at the Python
/// value itself: `first(items)` of a `list[Any]` never touches the erased
/// runtime.
#[test]
fn dynamic_values_in_generic_functions() -> TestResult {
    let program = verified_program("any_generics")?;
    let body = generated_fn(&program, "instantiated")?;
    ensure(
        body.contains("SmeltPyValue") && !body.contains("nknown"),
        format!("a call with `T = Any` crosses the erased runtime:\n{body}"),
    )
}

/// Behaviour, against `CPython`: a `deque`, `Counter`, `defaultdict` and
/// `OrderedDict` held as themselves (their own `repr`, a later change seen,
/// a `deque` unequal to a list and a mapping equal to its dict); a builtin and
/// a user exception; an enum member; a generator read back and advanced; a
/// union's live member; and list, dict and tuple displays, conditionals and
/// `or`/`and` whose slot or operand has no static type.
///
/// Type preservation: every display keeps its own item types and goes into the
/// slot as itself.
#[test]
fn dynamic_objects() -> TestResult {
    let program = verified_program("any_objects")?;
    let body = generated_fn(&program, "collections")?;
    ensure(
        body.contains("SmeltPyDeque<SmeltPyInt>") && !body.contains("nknown"),
        format!("a collection held in a dynamic slot lost its type:\n{body}"),
    )
}

/// Behaviour, against `CPython`: `isinstance` with each builtin type, a class,
/// a class above it through one or several bases, a generic class, an
/// exception and a tuple of types; class patterns with fields; and literal
/// patterns, which compare as `==` does.
///
/// Type preservation: a value read after the test is a checked read at the
/// tested type and never touches the erased runtime.
///
/// Planted defect (2026-12-22, restored after): an instance that names only its
/// own class fails the tests against the classes above it.
#[test]
fn dynamic_instances() -> TestResult {
    let program = verified_program("any_instances")?;
    for name in ["total", "where_", "literal", "described"] {
        let body = generated_fn(&program, name)?;
        ensure(
            !body.contains("nknown"),
            format!("a tested value reached the erased runtime:\n{body}"),
        )?;
    }
    let body = generated_fn(&program, "where_")?;
    ensure(
        body.contains("smelt_py_value_read::<Point>("),
        format!("a matched instance is not read as its class:\n{body}"),
    )
}

/// A dynamic value handed through a generic class or function comes back as the
/// same Python value: an `int` is no `float`, `True` no number, and a list and a
/// function are the objects that went in.
///
/// Type preservation: `Stack(Generic[T])` is a Rust generic, so an `Any` in it
/// stays a `SmeltPyValue` and never crosses the erased runtime.
#[test]
fn dynamic_values_carried_by_generics() -> TestResult {
    let program = verified_program("any_carried")?;
    let body = generated_fn(&program, "carried")?;
    ensure(
        body.contains("Stack<SmeltPyValue>")
            && !body.contains("smelt_py_value_into_erased(")
            && !body.contains("smelt_py_value_into_js("),
        format!("a value of this program crosses the erased runtime:\n{body}"),
    )
}

/// Behaviour, against `CPython`: `+=`, `-=`, `*=` and `/=` on a value of no
/// static type. A `list`, `deque`, `Counter` or `set` changes in place under
/// every name it has, a typed one included, a bounded `deque` keeps its bound
/// and a `Counter` only its positive counts; a `tuple`, a `str` and a number
/// are rebound; every other pair raises `CPython`'s error and changes nothing.
///
/// Type preservation: a typed container goes into the slot as itself.
///
/// Planted defect (2026-12-22, restored after): a `deque` without its in-place
/// operators raises the `TypeError` of `deque + list` at the first `+=`.
#[test]
fn dynamic_in_place_operators() -> TestResult {
    let program = verified_program("any_in_place")?;
    for (name, container) in [
        ("lists", "SmeltList<SmeltPyInt>"),
        ("deques", "SmeltPyDeque<SmeltPyInt>"),
        ("counters", "SmeltPyCounter<String>"),
        ("sets", "SmeltPrimSet<SmeltPyInt>"),
        ("floats", "SmeltJsSet<f64>"),
    ] {
        let body = generated_fn(&program, name)?;
        ensure(
            body.contains(container) && !body.contains("nknown"),
            format!("`{name}` lost the type of its container:\n{body}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against `CPython`: every binary and unary operator between values
/// of no static type, builtin and of a class with reflected and in-place
/// methods, and the text of the `TypeError` where neither side takes the other.
#[test]
fn operators_of_values_of_no_static_type() -> TestResult {
    for name in ["any_operators", "any_operators_of_classes"] {
        verified_program(name)?;
    }
    Ok(())
}

/// Behaviour, against `CPython`: `reversed` and `json` of a value of no static
/// type, and `json.loads` into one.
#[test]
fn reversed_and_json_of_values_of_no_static_type() -> TestResult {
    verified_program("any_reversed_and_json").map(drop)
}

/// Behaviour, against `CPython`: a `%` template whose values are known only when
/// it runs: a tuple held under a name, a `*` width, a template under a name.
#[test]
fn percent_templates_at_run_time() -> TestResult {
    verified_program("percent_templates_at_run_time").map(drop)
}

/// Behaviour, against `CPython`: `{**a, **b}`, `a | b` and `a |= b` of
/// dictionaries, their order, their copies, and the one that `|=` keeps; at a
/// name, a field and an entry.
#[test]
fn dictionaries_made_of_others() -> TestResult {
    verified_program("dicts_made_of_dicts").map(drop)
}

/// Behaviour, against `CPython`: `update`, `pop`, `setdefault`, `popitem`,
/// `clear` and `|=` of a dictionary at a name, a field, an entry, a module
/// variable and the answer of a call, each evaluated once.
#[test]
fn dictionaries_changed_in_place() -> TestResult {
    verified_program("dict_updates").map(drop)
}

/// Behaviour, against `CPython`: `update` with a mapping, pairs, a generator,
/// keywords and a value of no static type, of a `dict`, an `OrderedDict`, a
/// `defaultdict` and a `Counter`, which adds counts.
#[test]
fn updates_of_every_mapping() -> TestResult {
    verified_program("mapping_updates").map(drop)
}

/// `template % row` with a tuple of any length formats its items, counted when
/// it runs.
#[test]
fn percent_of_any_length_tuples() -> TestResult {
    verified_program("percent_of_any_length_tuples").map(drop)
}

/// Behaviour, against `CPython`: `json` reads into and writes from values whose type
/// says little, and a parameter without an annotation takes any value.
#[test]
fn json_of_any_shape() -> TestResult {
    verified_program("json_of_any_shape").map(drop)
}

/// A value of no static type is called, as a function, an instance and what is no function.
#[test]
fn any_values_called() -> TestResult {
    verified_program("any_values_called").map(drop)
}

/// `int` and `float` of a value of no static type: by what it holds, by the method its
/// class writes, or the `TypeError` of `CPython`.
#[test]
fn int_and_float_of_any() -> TestResult {
    verified_program("int_and_float_of_any").map(drop)
}

/// A typed container given as one of any values is the caller's own.
#[test]
fn containers_of_any_given() -> TestResult {
    verified_program("containers_of_any_given").map(drop)
}

/// Behaviour, against `CPython`: `json.dumps` writes a named tuple held in an `Any` as the
/// tuple it is.
#[test]
fn json_of_dynamic_named_tuples() -> TestResult {
    verified_program("json_of_dynamic_named_tuples").map(drop)
}

/// Behaviour, against `CPython`: the items of an exception's `args` and the
/// `value` of a `StopIteration` are what was raised or returned, in a slot of a
/// type, in a test, in `==` and as a key, for an exception of the program, a
/// builtin one and one that the runtime raises. A generic function used to
/// print another number for the value of a generator.
#[test]
fn exception_argument_values() -> TestResult {
    verified_program("exception_argument_values").map(drop)
}

/// Behaviour, against `CPython`: the number in the `args` of an `OSError` is an `int`,
/// compared with one and used in arithmetic, and a `Path` it is about stays a `Path`.
/// The number used to be a text.
#[test]
fn system_error_arguments() -> TestResult {
    verified_program("system_error_arguments").map(drop)
}
