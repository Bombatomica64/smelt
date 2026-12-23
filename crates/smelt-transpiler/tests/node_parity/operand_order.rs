//! What a write names, and when: its object and its key are evaluated before
//! the value, and an object changed in place is not written back to its place.

use crate::common::{TestResult, ensure, generated_fn, generated_method};
use crate::verified_program;

/// Behaviour, against Node: a write and a call that changes its receiver use
/// the object and the key named before the value and the arguments run, over
/// lists, records, fields, maps, sets, module bindings and nested receivers,
/// whether the later write is an expression, a branch or a closure's.
/// `xs[i] = (i = 2, 7)` used to write `xs[2]`, and `xs.push((xs = [], 4))` to
/// push onto the new list.
///
/// Type preservation, on the same source: a write whose operands nothing later
/// writes (`plain`) copies none of them.
#[test]
fn assignment_order() -> TestResult {
    let program = verified_program("assignment_order", &[])?;
    let plain = generated_fn(&program, "plain")?;
    ensure(
        !plain.lines().any(|line| {
            line.contains("_smelt_tmp_") && (line.ends_with("= xs;") || line.ends_with("= i;"))
        }) && !plain.contains("xs.clone()"),
        format!("a write nothing disturbs holds a copy:\n{plain}"),
    )
}

/// Behaviour, against Node: a list, a record, a map, a set and an object
/// changed in place through a field, an element, a record entry, a union or a
/// module binding leave the field alone, so it keeps what the value or an
/// argument put there. A tuple's own write still reaches its field. The old
/// object used to be stored back over the new one.
///
/// Type preservation, on the same source: only the tuple of `tuples` is stored
/// back, and the class whose list changes in place stays a shared handle, so
/// an erased view of it sees the change.
#[test]
fn shared_receivers() -> TestResult {
    let program = verified_program("shared_receivers", &[])?;
    for (name, text) in [
        ("calls", generated_method(&program, "calls")?),
        ("writes", generated_method(&program, "writes")?),
        ("add", generated_method(&program, "add")?),
        ("through", generated_fn(&program, "through")?),
    ] {
        ensure(
            ![
                "items", "names", "seen", "inner", "grid", "maybe", "node", "rec",
            ]
            .iter()
            .any(|field| text.contains(&format!(".{field} = "))),
            format!("`{name}` stores a shared object back into its field:\n{text}"),
        )?;
    }
    let tuples = generated_method(&program, "tuples")?;
    ensure(
        tuples.contains(".pair = ") && tuples.contains(".nested = "),
        format!("a written tuple is not stored back into its field:\n{tuples}"),
    )?;
    for class in ["Bag", "Shelf"] {
        ensure(
            program.contains(&format!("struct {class}(::std::rc::Rc<")),
            format!("`{class}` changes in place but is no handle:\n{program}"),
        )?;
    }
    Ok(())
}
