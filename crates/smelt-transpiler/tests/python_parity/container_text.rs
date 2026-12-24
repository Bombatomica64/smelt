//! `print`, `str` and `repr` of containers.

use crate::common::TestResult;
use crate::{verified_program, verify_python_parity};

/// Behaviour, against `CPython`: the text of a set or a dict whose items are
/// floats, tuples, `None` or class instances, alone, inside other containers,
/// through a type parameter and as an exception's argument; and of an empty
/// set.
#[test]
fn text_of_sets_and_dicts_of_any_item() -> TestResult {
    verified_program("set_and_dict_text")?;
    Ok(())
}

/// `str` of an optional is that of the value it holds, in an f-string, `%` and
/// `format` as well, and `None` where it holds none; inside a container it is
/// the `repr`.
#[test]
fn an_optional_has_the_text_of_its_value() -> TestResult {
    verify_python_parity("optional_text")
}
