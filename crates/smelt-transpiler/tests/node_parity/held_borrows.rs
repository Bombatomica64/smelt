//! Fields of shared objects used where they are.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: an operation on a field finds the value the field
/// held when it was read. That includes an argument that gives the field
/// another array, a getter, a `toString` that writes the object while its list
/// is joined, an object pushed into its own list, and two names for one object.
///
/// On the same source: a push or a read makes no second handle on the list,
/// also through a field of a field. Where the argument may replace the field,
/// the handle stays.
#[test]
fn field_used_in_place() -> TestResult {
    let program = verified_program("field_used_in_place", &[])?;
    for name in ["add", "set_at", "first", "push_to"] {
        let body = generated_fn(&program, name)?;
        ensure(
            !body.contains("items.clone()"),
            format!("`{name}` must use the field in place:\n{body}"),
        )?;
    }
    let refill = generated_fn(&program, "add_refill")?;
    ensure(
        refill.contains("items.clone()"),
        format!("the argument may replace the field, so its array is kept:\n{refill}"),
    )
}
