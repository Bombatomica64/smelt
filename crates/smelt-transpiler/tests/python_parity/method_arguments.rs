//! Which parameter each argument of a call reaches, and when it runs.

use std::fs;

use crate::common::{TempProject, TestResult, ensure, ensure_build_prints};
use crate::verified_program;

/// Behaviour, against `CPython`: a keyword binds the parameter of its name for
/// every way of calling a method, and a call through a protocol or a union
/// reads the default of the method it reaches. The program stays typed.
#[test]
fn a_method_keyword_reaches_its_parameter() -> TestResult {
    let program = verified_program("method_keyword_arguments")?;
    ensure(
        program.contains("second: Option<SmeltPyInt>"),
        "a defaulted parameter is no longer an optional of its type",
    )
}

/// Behaviour, against `CPython`: arguments run left to right as written, after
/// the receiver, also where they bind the parameters in another order.
#[test]
fn arguments_run_in_the_order_written() -> TestResult {
    verified_program("argument_order").map(drop)
}

/// Behaviour, against `CPython`: `**kwargs` is a dictionary of the callee's own,
/// also when the call unpacks one, and `dict.update` takes keywords.
#[test]
fn keywords_make_a_new_dictionary() -> TestResult {
    verified_program("keywords_into_dicts").map(drop)
}

/// Behaviour, against `CPython`: a default that calls a function or constructs
/// an instance runs where its function or class is defined, not at the first
/// call that leaves the argument out.
#[test]
fn a_default_runs_at_its_definition() -> TestResult {
    verified_program("default_evaluation").map(drop)
}

/// Behaviour, against `CPython`: keywords of an exception constructor reach
/// `__init__`, through `super().__init__` and `cls` too, and stay out of `args`.
#[test]
fn an_exception_constructor_takes_keywords() -> TestResult {
    verified_program("exception_keyword_arguments").map(drop)
}

/// Behaviour: a keyword reaches the function or class it names through the
/// module that defines it (`helpers.area(height=4, width=5)`).
#[test]
fn a_keyword_reaches_a_member_of_an_imported_module() -> TestResult {
    let helpers = "class Meter:
    def __init__(self, start: int = 0, step: int = 1) -> None:
        self.start = start
        self.step = step


def area(width: int, height: int = 10) -> int:
    return width * 100 + height
";
    let main = "import helpers

print(helpers.area(2, height=3), helpers.area(height=4, width=5), helpers.area(6))
meter = helpers.Meter(step=2)
print(meter.start, meter.step, helpers.Meter(1, step=3).step)
";
    ensure_prints(
        &[("helpers.py", helpers), ("main.py", main)],
        "203 504 610\n0 2 3\n",
        "keywords of a module's members",
    )
}

/// Behaviour: a keyword reaches a method of a generic class, whose parameters
/// are declared at the class's own `T`.
#[test]
fn a_keyword_reaches_a_method_of_a_generic_class() -> TestResult {
    let main = "from typing import Generic, TypeVar

T = TypeVar('T')


class Bag(Generic[T]):
    def __init__(self) -> None:
        self.items: list[T] = []

    def put(self, item: T, times: int = 1) -> None:
        for _ in range(times):
            self.items.append(item)

    def put_all(self, items: list[T], twice: bool = False) -> int:
        return len(items) * (2 if twice else 1)


bag: Bag[int] = Bag()
bag.put(3, times=2)
bag.put(item=4)
print(len(bag.items), bag.put_all([1, 2], twice=True))
";
    ensure_prints(
        &[("main.py", main)],
        "3 4\n",
        "keywords of a generic class's method",
    )
}

/// Checks what the program of these source files prints; `main.py` is its entry.
fn ensure_prints(files: &[(&str, &str)], expected: &str, label: &str) -> TestResult {
    let project = TempProject::new()?;
    let root = project.path();
    fs::create_dir_all(root.join("src"))?;
    for (name, source) in files {
        fs::write(root.join("src").join(name), source)?;
    }
    fs::write(
        root.join("Smelt.toml"),
        "[project]\nname = \"keywords\"\nversion = \"0.1.0\"\n\n[sources]\nentries = [\"src/main.py\"]\n\n[output]\ntarget = \"./dist\"\ncrate-name = \"keywords\"\nbuild = false\n",
    )?;
    ensure_build_prints(root, expected, label)
}

/// Behaviour, against `CPython`: a parameter that takes `None` and has another default
/// (`timeout: float | None = 30`, `value: Any = "x"`) holds the `None` it is given, and the
/// default only where the argument is left out: functions, methods, constructors, dataclasses,
/// callbacks, `*args` and `**options`.
#[test]
fn a_default_beside_none() -> TestResult {
    verified_program("defaults_beside_none").map(drop)
}
