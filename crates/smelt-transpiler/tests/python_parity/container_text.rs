//! `print`, `str` and `repr` of containers.

use crate::common::TestResult;
use crate::verified_program;

/// Behaviour, against `CPython`: the text of a set or a dict whose items are
/// floats, tuples, `None` or class instances, alone, inside other containers,
/// through a type parameter and as an exception's argument; and of an empty
/// set.
#[test]
fn text_of_sets_and_dicts_of_any_item() -> TestResult {
    verified_program("set_and_dict_text")?;
    Ok(())
}
