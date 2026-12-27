//! Array-likes: values with a `length` and numbered properties.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: `Array.from` iterates what is iterable and reads
/// anything else by its `length`, with gaps as `undefined`; a literal in a slot
/// of type `ArrayLike<T>` has the length it states; `for...of` and spread take
/// neither.
///
/// On the same source: a literal that writes every element is a typed list, so
/// nothing of the function is erased.
#[test]
fn array_likes() -> TestResult {
    let program = verified_program("array_likes", &[])?;
    let written = generated_fn(&program, "written_out")?;
    ensure(
        !written.contains("SmeltUnknown") && !written.contains("smelt_array_from"),
        format!("a literal with every element must be a typed list:\n{written}"),
    )
}
