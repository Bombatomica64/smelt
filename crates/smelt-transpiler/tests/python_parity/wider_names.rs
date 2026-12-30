//! A typed container that is given a value of another type through a wider name.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against `CPython`: `append`, `extend`, `insert`, `+=`, `a[k] = v`,
/// `add`, `update` and `setdefault` through an `Any` keep a value the declared
/// type does not have. `print`, `len`, `in`, `==` and iteration through a name
/// of any type see it; reading that one item as an `int` raises a `TypeError`,
/// caught around a call and directly in a `try`, while the items beside it are
/// read; and once the value is replaced or removed the container is the typed
/// one again.
///
/// Type preservation: the functions over `list[int]` keep `SmeltPyInt` items.
///
/// Planted defect (2026-12-27, restored after): without the handler's unwind
/// edge on the reads (`ForeignValues::wide_stores` false) the `TypeError` of a
/// read written directly in a `try` leaves the program.
#[test]
fn values_through_a_wider_name() -> TestResult {
    let program = verified_program("values_through_a_wider_name")?;
    for name in ["first", "total", "direct", "item"] {
        let body = generated_fn(&program, name)?;
        ensure(
            body.contains("SmeltPyInt") && !body.contains("SmeltPyValue"),
            format!("`{name}` lost the type of its items:\n{body}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against `CPython`: the same in a module variable, a field, a
/// container inside another and a tuple; two `Any` names of one list, and a
/// `list[int]` and a `list[Any]` name of one list, see each other's changes.
///
/// Type preservation: a program that stores nothing through a wider name does
/// not carry the second storage.
#[test]
fn wider_names_of_nested_containers() -> TestResult {
    drop(verified_program("wider_names_of_nested_containers")?);
    let typed = verified_program("text_of_changed_parameters")?;
    ensure(
        !typed.contains("SmeltPyCell") && !typed.contains("smelt_py_stray"),
        "a program with typed names only carries the storage of wider ones",
    )
}

/// Behaviour, against `CPython`: a `dict[str, int]` read as a `dict[str, Any]`
/// through an `Any`, and the other way round, is one dictionary: an entry
/// stored, changed in place or removed under either name is seen under both,
/// and the two are the same object. The same for a set. An entry of another
/// type raises only where the narrower name needs it.
///
/// Planted defect: a read at another type that copies the entries (no
/// `smelt_py_shared_at` in `from_py_value`) prints the dictionary without them.
#[test]
fn two_types_on_one_dictionary() -> TestResult {
    let program = verified_program("two_types_on_one_dictionary")?;
    let body = generated_fn(&program, "bump")?;
    ensure(
        body.contains("SmeltRecord<String, SmeltPyInt>"),
        format!("`bump` lost the type of its entries:\n{body}"),
    )
}

/// Behaviour, against `CPython`: while a `list[int]` holds a `str`, `insert`,
/// `extend`, `remove`, `pop`, `reverse`, `del`, `clear`, `index`, a slice,
/// `copy()`, `list()`, `[*xs]`, `+` and `*` work, and a list they answer holds
/// the `str` too. The same for a `dict[str, int]` (`copy`, `update`,
/// `setdefault`, `pop`, `popitem`, the views) and a `set[int]` (its operators
/// and the methods that do the same).
///
/// Planted defect: without the dynamic form of an operation
/// (`wide_operation::dynamic_form` answering `None`) the first slice raises.
#[test]
fn typed_operations_beside_another_type() -> TestResult {
    drop(verified_program("typed_operations_beside_another_type")?);
    Ok(())
}

/// Behaviour, against `CPython`: an item of another type that is only printed,
/// turned into text, compared or thrown away needs no `int`: `print(xs[2])`,
/// `for x in xs: print(x)`, `xs.pop()`, `d.get(k)`, `del d[k]` and the walks of
/// a dictionary show it.
///
/// Planted defect: without the wider type of such a variable
/// (`shown_values::keep_strays`) the first loop raises at the `str`.
#[test]
fn shown_items_of_another_type() -> TestResult {
    drop(verified_program("shown_items_of_another_type")?);
    Ok(())
}

/// Behaviour, against `CPython`: a loop over a `list[int]` runs up to the item of
/// another type and raises there, also when the item, or more items, come while it
/// runs.
///
/// Structure: a loop that uses its items asks for each once
/// (`let Some(..) = xs.get_index(..) else { break }`), not for the length too.
///
/// Planted defect: `get_index` without the look at the wider list answers the
/// typed items only, and the loop ends without a `TypeError`.
#[test]
fn loops_beside_another_type() -> TestResult {
    let program = verified_program("loops_beside_another_type")?;
    let body = generated_fn(&program, "total")?;
    if !body.contains("else { break };") || body.contains(".len()") {
        return Err(format!("the loop asks for the length:\n{body}").into());
    }
    Ok(())
}

/// Behaviour, against `CPython`: `isinstance` on an item of a `list[int | str]` that an
/// `Any` also names. Before, the item was typed as an `Any`, which has no arms to test,
/// and the program was refused.
#[test]
fn wider_names_of_unions() -> TestResult {
    verified_program("wider_names_of_unions").map(drop)
}
