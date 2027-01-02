//! A base's `__init__` runs on the instance being made.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// A base's `__init__` reaches the subclass's methods, class and identity, and
/// a constructor runs its class's `__init__` without looking for another.
#[test]
fn a_base_init_runs_on_the_instance_being_made() -> TestResult {
    let sources = verified_program("init_on_the_instance")?;
    ensure(
        sources.contains("fn __init__(&self, scale: SmeltPyInt, name: String)"),
        "the `__init__` of a class whose base's needs the instance is not a method",
    )?;
    ensure(
        !sources.contains(").__init__("),
        "a constructor's `__init__` looks for an override",
    )
}

/// `Base.__init__(self)` is `super().__init__()` where that is the one base, and
/// `self.__init__()` on a finished instance asks the class of that.
#[test]
fn an_init_is_called_by_its_name() -> TestResult {
    verified_program("initializers_called_by_name").map(drop)
}
